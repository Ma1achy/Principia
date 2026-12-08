//! The symmetry filter's maths (composition design § 10.4, § 6.6): a chart's declared symmetries, the partner check, the
//! mask, and the optional "mirror pairs counted once" statistic. The filter is display only: it reads a frame and writes a
//! mask, and never touches the sim key, the payload or a computed statistic.
//!
//! **Declared, extensible.** A chart declares a list of [`Symmetry`] entries ([`Declaration`], on
//! [`ChartSpec::symmetries`](super::registry::ChartSpec)): the mirror `(x, y) → (x, −y)` of positions and momenta
//! together, and body swaps. The filter works on the group the list generates ([`Declaration::elements`]), so a new
//! entry is data, not a change here. A swap is declared wherever it can be exact; whether it is exact at a pixel is the
//! partner check's to say, because a swap of unequal masses has no partner on the chart and so blanks nothing.
//!
//! **The partner check** ([`partners`]). For a pixel `u` and a group element `g`: form `g·D(φ(u))`, take it through
//! signed `C` (translation, rotation and scale removed, no mirror step), and ask the frame's `place` for the chart
//! points showing that state. A point counts only where the frame's domain holds it and the block residual of its
//! decode against `C(g·D(φ(u)))` is within `ε_phys`. Never the encode contract's `C` or `Enc`: their mirror makes
//! `C(x) = C(Π·x)`, so every pixel would be its own partner. The partner may lie outside the view; the domain, not
//! the view, decides.
//!
//! **The canonical representative** ([`precedes`], [`mask`]). The order is on chart points in the frame's window
//! coordinates, row first (`v`), then column (`u`): a strict total order of the point alone, so it is unchanged by pan,
//! zoom and the picture's size, and it depends on the window's in-plane rotation. A pixel is blanked iff an equivalent
//! point strictly precedes it, so the least member of every orbit is kept, whatever the orbit's size (a mirror with
//! swaps has more than two members) and however many points a fold returns. A self-partner, a partner within
//! `distinct` of the pixel itself, precedes nothing and is kept. The relation is symmetric by construction: the group
//! is closed under inverses, and [`one_kept_per_pair`] checks that no pair has both members blanked.
//!
//! Don't blank by the chart's own coordinate map (`(θ, π − φ)` on the shape sphere, `η ≥ 0` on the plane) in place of the
//! partner check: that blanks a pixel whose partner is not a start of this chart, as when a fixed velocity is not its
//! own mirror image.
//!
//! **The statistic** ([`Statistic`]). The default counts every computed start. "Mirror pairs counted once" is an
//! option, off by default, that counts the kept pixels only and says so wherever it is used ([`Statistic::statement`],
//! [`sidecar`]).

use std::collections::BTreeSet;

use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{Chart, ValidationResult};
use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::encode::place::{
    blocks, ChartMap, Nearest, Place, Placement, Reading, Settings, Status,
};
use kernel::generated::links::{Defaults, LinkParams};

use crate::blend_place::place_blend;
use crate::path::anchor::{LOCK_TOLERANCE, SOLVE_TOLERANCE};
use crate::path::blend::{Blend, Leaves, Pixel as BlendPixel};

/// The starting points a partner's solve is run from: the pixel itself and a 3 × 3 lattice of the unit square.
pub type Seeds = [[f64; 2]; 10];

/// What `place` answers for [`Seeds`].
pub type Placed = Placement<10>;

/// One declared symmetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symmetry {
    /// The mirror of the whole system, positions and velocities: `(x, y) → (x, −y)`.
    Mirror,
    /// The relabelling of bodies `a` and `b` (0-based).
    Swap(usize, usize),
}

/// A group element: a body permutation and whether the mirror is applied after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Element {
    /// Body `i` of the image is body `perm[i]` of the state.
    pub perm: [usize; 3],
    /// Whether the mirror is applied.
    pub mirror: bool,
}

impl Element {
    /// The identity.
    pub fn identity() -> Element {
        Element {
            perm: [0, 1, 2],
            mirror: false,
        }
    }

    /// The element a declared symmetry is.
    pub fn of(s: Symmetry) -> Element {
        match s {
            Symmetry::Mirror => Element {
                mirror: true,
                ..Element::identity()
            },
            Symmetry::Swap(a, b) => {
                let mut perm = [0, 1, 2];
                perm.swap(a, b);
                Element {
                    perm,
                    mirror: false,
                }
            }
        }
    }

    /// `self` first, then `next`.
    pub fn then(self, next: Element) -> Element {
        Element {
            perm: std::array::from_fn(|i| self.perm[next.perm[i]]),
            mirror: self.mirror != next.mirror,
        }
    }

    /// The image of `ic`: the bodies permuted, then every `y` negated if the mirror is in.
    pub fn apply(&self, ic: &Ic<f64>) -> Ic<f64> {
        let flip = |v: [f64; 2]| if self.mirror { [v[0], -v[1]] } else { v };
        Ic {
            m: self.perm.map(|k| ic.m[k]),
            r: self.perm.map(|k| flip(ic.r[k])),
            p: self.perm.map(|k| flip(ic.p[k])),
        }
    }

    /// The element that undoes this one.
    pub fn inverse(&self) -> Element {
        let mut perm = [0; 3];
        for (i, &k) in self.perm.iter().enumerate() {
            perm[k] = i;
        }
        Element {
            perm,
            mirror: self.mirror,
        }
    }
}

/// A chart's declared symmetries: a list that takes a new entry with no change to the filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declaration(Vec<Symmetry>);

/// A declaration the filter cannot read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadSwap(pub usize, pub usize);

impl std::fmt::Display for BadSwap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a swap of bodies {} and {} names no two bodies",
            self.0, self.1
        )
    }
}

impl Declaration {
    /// No symmetry declared: the filter blanks nothing.
    pub fn none() -> Self {
        Declaration(Vec::new())
    }

    /// The declaration of `list`, refusing a swap of a body with itself or of a body that does not exist.
    pub fn new(list: &[Symmetry]) -> Result<Self, BadSwap> {
        let mut d = Declaration::none();
        for &s in list {
            d.push(s)?;
        }
        Ok(d)
    }

    /// Declares one more symmetry.
    pub fn push(&mut self, s: Symmetry) -> Result<(), BadSwap> {
        if let Symmetry::Swap(a, b) = s {
            if a == b || a > 2 || b > 2 {
                return Err(BadSwap(a, b));
            }
        }
        if !self.0.contains(&s) {
            self.0.push(s);
        }
        Ok(())
    }

    /// The entries, in the order declared.
    pub fn list(&self) -> &[Symmetry] {
        &self.0
    }

    /// Every non-identity element of the group the entries generate.
    pub fn elements(&self) -> Vec<Element> {
        let generators: Vec<Element> = self.0.iter().map(|&s| Element::of(s)).collect();
        let mut seen = BTreeSet::from([Element::identity()]);
        let mut frontier = vec![Element::identity()];
        while let Some(e) = frontier.pop() {
            for &g in &generators {
                let n = e.then(g);
                if seen.insert(n) {
                    frontier.push(n);
                }
            }
        }
        seen.remove(&Element::identity());
        seen.into_iter().collect()
    }

    /// The statement of what the filter shows once, one per declared entry.
    pub fn statements(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|s| match s {
                Symmetry::Mirror => "mirror pairs shown once".to_owned(),
                Symmetry::Swap(a, b) => {
                    format!("body swaps {}↔{} shown once", a + 1, b + 1)
                }
            })
            .collect()
    }

    /// The declaration a blend's frame has: every symmetry either end declares.
    pub fn union(&self, other: &Declaration) -> Declaration {
        let mut d = self.clone();
        for &s in &other.0 {
            if !d.0.contains(&s) {
                d.0.push(s);
            }
        }
        d
    }
}

/// What the filter needs of a chart, a view of one, or a blend: the state a point shows, whether a point is in the
/// chart's domain, and `place`.
pub trait Frame {
    /// `D(φ(at))`, or `None` where the point shows no state.
    fn state(&self, at: [f64; 2]) -> Option<Ic<f64>>;
    /// Whether `at` is in the chart's domain, the unit square the chart maps and never the view: a point past the square
    /// is an extension of the chart (a wrap, an unfold), not a start the chart owns, so it is never a partner.
    fn in_domain(&self, at: [f64; 2]) -> bool;
    /// `place(state, frame)` from `seeds`.
    fn place(&self, state: &Ic<f64>, seeds: &Seeds, settings: &Settings) -> Placed;
}

/// A kernel chart as a frame, placed by the nearest-point route on its own forward map.
pub struct ChartFrame<C> {
    chart: C,
    domain: Option<Box<dyn Fn([f64; 2]) -> bool>>,
}

impl<C> ChartFrame<C> {
    /// The frame of `chart`, its domain the chart's own `validate`.
    pub fn new(chart: C) -> Self {
        ChartFrame {
            chart,
            domain: None,
        }
    }

    /// The frame with a narrower domain `inside`, on top of the chart's own: a preset that cuts its chart, as region D's
    /// lens cuts the third-body plane's window.
    pub fn within(mut self, inside: impl Fn([f64; 2]) -> bool + 'static) -> Self {
        self.domain = Some(Box::new(inside));
        self
    }
}

impl<C> Frame for ChartFrame<C>
where
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    fn state(&self, at: [f64; 2]) -> Option<Ic<f64>> {
        if !matches!(self.chart.validate(at[0], at[1]), ValidationResult::Valid) {
            return None;
        }
        let ic = self.chart.decode::<Defaults, f64>(at[0], at[1]).ic;
        let finite =
            ic.m.iter()
                .chain(ic.r.iter().flatten())
                .chain(ic.p.iter().flatten())
                .all(|x| x.is_finite());
        finite.then_some(ic)
    }

    fn in_domain(&self, at: [f64; 2]) -> bool {
        at.iter().all(|c| (0.0..=1.0).contains(c))
            && matches!(self.chart.validate(at[0], at[1]), ValidationResult::Valid)
            && self.domain.as_ref().is_none_or(|inside| inside(at))
    }

    fn place(&self, state: &Ic<f64>, seeds: &Seeds, settings: &Settings) -> Placed {
        Nearest(ChartMap::<Defaults, C>::new(&self.chart))
            .place::<Defaults, 10>(state, seeds, settings)
    }
}

/// A blend frame as a frame: the pixel's state is the blend's decode, and its partners are found by the blend's `place`
/// (the end's own answer at `s = 0` and `s = 1`). The frame declares the symmetries either end declares
/// ([`Declaration::union`]); a pixel is blanked only where the partner check passes on the blend, so a symmetry the blend
/// breaks blanks nothing.
pub struct BlendFrame<'a, L, A, B> {
    /// The frame.
    pub blend: &'a Blend,
    /// The resolver of its leaves.
    pub leaves: &'a L,
    /// The two ends' charts, for the exact answer at `s = 0` and `s = 1`.
    pub ends: (&'a A, &'a B),
    /// The step of the blend's central-difference slopes.
    pub step: f64,
}

impl<L: Leaves, A: Place, B: Place> Frame for BlendFrame<'_, L, A, B> {
    fn state(&self, at: [f64; 2]) -> Option<Ic<f64>> {
        match self.blend.decode(self.leaves, at) {
            Ok(BlendPixel::State { decoded, .. })
                if blocks(&decoded.ic).iter().all(|c| c.is_finite()) =>
            {
                Some(decoded.ic)
            }
            _ => None,
        }
    }

    fn in_domain(&self, at: [f64; 2]) -> bool {
        at.iter().all(|c| (0.0..=1.0).contains(c)) && self.state(at).is_some()
    }

    fn place(&self, state: &Ic<f64>, seeds: &Seeds, settings: &Settings) -> Placed {
        place_blend::<Defaults, _, _, _, 10>(
            self.blend,
            self.leaves,
            self.ends,
            self.step,
            state,
            seeds,
            settings,
        )
    }
}

/// The settings of the partner check's `place` calls: the lock's tolerance as `ε_phys`, the signed reading, the solver's
/// residual target below it.
pub fn settings() -> Settings {
    Settings {
        solve: Spec::new(
            200,
            SOLVE_TOLERANCE,
            1e-8,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: LOCK_TOLERANCE,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

/// The starting points of a partner's solve: the pixel itself and a 3 × 3 lattice of the unit square, so a swap's
/// partner, which lies far from the pixel, is within reach of some seed.
fn seeds_for(at: [f64; 2]) -> Seeds {
    let lattice = [0.2, 0.5, 0.8];
    let mut seeds: Seeds = [at; 10];
    for (k, seed) in seeds[1..].iter_mut().enumerate() {
        *seed = [lattice[k % 3], lattice[k / 3]];
    }
    seeds
}

/// The chart points that show `g·state`, in the domain and within `ε_phys` of it in the block metric: empty where the
/// symmetry has no partner on the chart (unequal masses for a swap, a velocity that is not its own mirror image for the
/// mirror).
pub fn partners<F: Frame>(
    frame: &F,
    state: &Ic<f64>,
    g: Element,
    at: [f64; 2],
    settings: &Settings,
) -> Vec<[f64; 2]> {
    let image = g.apply(state);
    let placed = frame.place(&image, &seeds_for(at), settings);
    if !matches!(placed.status, Status::Placed) || placed.residual > settings.tolerance {
        return Vec::new();
    }
    placed.points[..placed.count]
        .iter()
        .copied()
        .filter(|&p| frame.in_domain(p))
        .collect()
}

/// The Euclidean distance of two chart points (`sqrt`, which IEEE 754 rounds correctly on every platform).
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Whether chart point `partner` strictly precedes `at` in the canonical order: row (`v`) first, then column (`u`). A
/// point within `distinct` of `at` is `at` itself, and precedes nothing; rows within `distinct` of each other are one row.
pub fn precedes(partner: [f64; 2], at: [f64; 2], distinct: f64) -> bool {
    if distance(partner, at) <= distinct {
        return false;
    }
    // Rows within `distinct` are one row: a swap's image shares its row with the pixel up to rounding, and comparing the
    // bare `v` values would let that rounding, not the column, decide.
    if (partner[1] - at[1]).abs() <= distinct {
        partner[0] < at[0]
    } else {
        partner[1] < at[1]
    }
}

/// The pixels of a view: `width × height` centres over the chart-coordinate rectangle `origin + size`, row by row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The rectangle's `(u, v)` minimum corner.
    pub origin: [f64; 2],
    /// The rectangle's `(u, v)` extent.
    pub size: [f64; 2],
    /// The pixels across.
    pub width: usize,
    /// The pixels up.
    pub height: usize,
}

impl View {
    /// The unit square at `width × height`.
    pub fn unit(width: usize, height: usize) -> Self {
        View {
            origin: [0.0; 2],
            size: [1.0; 2],
            width,
            height,
        }
    }

    /// The chart point at pixel `(i, j)`'s centre.
    pub fn centre(&self, i: usize, j: usize) -> [f64; 2] {
        [
            self.origin[0] + (i as f64 + 0.5) * self.size[0] / self.width as f64,
            self.origin[1] + (j as f64 + 0.5) * self.size[1] / self.height as f64,
        ]
    }

    /// The pixel whose centre is within `tolerance` (chart units) of `at`, if any.
    pub fn pixel_at(&self, at: [f64; 2], tolerance: f64) -> Option<(usize, usize)> {
        let i = ((at[0] - self.origin[0]) / self.size[0] * self.width as f64 - 0.5).round();
        let j = ((at[1] - self.origin[1]) / self.size[1] * self.height as f64 - 0.5).round();
        if i < 0.0 || j < 0.0 || i >= self.width as f64 || j >= self.height as f64 {
            return None;
        }
        let (i, j) = (i as usize, j as usize);
        let c = self.centre(i, j);
        (distance(c, at) <= tolerance).then_some((i, j))
    }
}

/// What the filter says of one pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pixel {
    /// The pixel shows no state: it is not a start, so it is neither kept nor blanked.
    None,
    /// A start the filter keeps.
    Kept,
    /// A start the filter draws transparent: `by` takes it to `partner`, which precedes it.
    Blanked {
        /// The group element that gave the partner.
        by: Element,
        /// The preceding equivalent point, in chart coordinates.
        partner: [f64; 2],
    },
}

/// The filter's mask over a view, built on the CPU, off the sim key.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    /// The view it covers.
    pub view: View,
    /// One entry per pixel, row by row.
    pub pixels: Vec<Pixel>,
    /// The statements the legend and the sidecar carry, one per declared symmetry.
    pub declared: Vec<String>,
}

impl Mask {
    /// The pixel `(i, j)`.
    pub fn at(&self, i: usize, j: usize) -> Pixel {
        self.pixels[j * self.view.width + i]
    }

    /// How many pixels are blanked.
    pub fn blanked(&self) -> usize {
        self.pixels
            .iter()
            .filter(|p| matches!(p, Pixel::Blanked { .. }))
            .count()
    }

    /// The toggle's reading and the legend: the canonical rule and the declared statements, or "no duplicates in this
    /// chart" where nothing is blanked.
    pub fn legend(&self) -> String {
        if self.blanked() == 0 {
            return "no duplicates in this chart".to_owned();
        }
        format!(
            "{}; canonical choice: the equivalent start with the least row (v), then the least column (u), in the chart's \
             window coordinates",
            self.declared.join(", ")
        )
    }
}

/// The mask of `frame` over `view` under `declaration`: each pixel's state, each group element's partners, a pixel blanked
/// iff a partner strictly precedes it.
pub fn mask<F: Frame>(
    frame: &F,
    declaration: &Declaration,
    view: &View,
    settings: &Settings,
) -> Mask {
    let elements = declaration.elements();
    let mut pixels = Vec::with_capacity(view.width * view.height);
    for j in 0..view.height {
        for i in 0..view.width {
            let at = view.centre(i, j);
            let Some(state) = frame.state(at) else {
                pixels.push(Pixel::None);
                continue;
            };
            let found = elements.iter().find_map(|&g| {
                partners(frame, &state, g, at, settings)
                    .into_iter()
                    .find(|&p| precedes(p, at, settings.distinct))
                    .map(|partner| Pixel::Blanked { by: g, partner })
            });
            pixels.push(found.unwrap_or(Pixel::Kept));
        }
    }
    Mask {
        view: *view,
        pixels,
        declared: declaration.statements(),
    }
}

/// The filter's verdict on the chart point `at`, a function of the point alone: not of the view, its size or the pixel's
/// index.
pub fn verdict<F: Frame>(
    frame: &F,
    elements: &[Element],
    at: [f64; 2],
    settings: &Settings,
) -> Pixel {
    let Some(state) = frame.state(at) else {
        return Pixel::None;
    };
    elements
        .iter()
        .find_map(|&g| {
            partners(frame, &state, g, at, settings)
                .into_iter()
                .find(|&p| precedes(p, at, settings.distinct))
                .map(|partner| Pixel::Blanked { by: g, partner })
        })
        .unwrap_or(Pixel::Kept)
}

/// Whether, in `mask`, every blanked pixel's partner is kept: no pair has both members blanked and none has both kept
/// where the first was blanked. Returns the first pixel that breaks it.
pub fn one_kept_per_pair(mask: &Mask, tolerance: f64) -> Result<(), (usize, usize)> {
    for j in 0..mask.view.height {
        for i in 0..mask.view.width {
            if let Pixel::Blanked { partner, .. } = mask.at(i, j) {
                let kept = mask
                    .view
                    .pixel_at(partner, tolerance)
                    .is_some_and(|(pi, pj)| matches!(mask.at(pi, pj), Pixel::Kept));
                let off_view = mask.view.pixel_at(partner, tolerance).is_none();
                if !kept && !off_view {
                    return Err((i, j));
                }
            }
        }
    }
    Ok(())
}

/// How starts are counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statistic {
    /// Whether mirror pairs (and the declared swaps) are counted once. Off by default: the full count is the statistic.
    pub counted_once: bool,
}

impl Statistic {
    /// The number of starts counted over `mask`: every computed start, or with the option on the kept ones.
    pub fn count(&self, mask: &Mask) -> usize {
        mask.pixels
            .iter()
            .filter(|p| match p {
                Pixel::None => false,
                Pixel::Kept => true,
                Pixel::Blanked { .. } => !self.counted_once,
            })
            .count()
    }

    /// What the count counts, to be shown wherever it is used.
    pub fn statement(&self, mask: &Mask) -> String {
        if self.counted_once {
            format!(
                "starts counted once per equivalent set ({}); the full count is the default",
                mask.declared.join(", ")
            )
        } else {
            "every computed start counted, mirror pairs and swaps included".to_owned()
        }
    }
}

/// The export sidecar's lines for the filter and its statistic.
pub fn sidecar(mask: &Mask, statistic: &Statistic) -> String {
    format!(
        "symmetry filter: {}\nstatistic: {}\n",
        mask.legend(),
        statistic.statement(mask)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart_authoring::region_d::{in_lens, RegionD, Velocities};
    use crate::contract::sim_uniforms::SimUniforms;
    use kernel::canon;
    use kernel::chart::{ShapeMap, ShapeSphere};
    use kernel::decode::momentum::controls_at;
    use validation::negative_control;

    /// The spherical shape sphere with masses `z_mass` and the held momentum block `z_mom`.
    fn sphere(z_mass: [f64; 2], z_mom: [f64; 4]) -> ShapeSphere<f64> {
        ShapeSphere {
            map: ShapeMap::Spherical,
            n0: [0.0, 0.0, 1.0],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 1.0, 0.0],
            scale: 1.0,
            inertia: 1.0,
            phase: 0.3,
            z_mass,
            z_mom,
        }
    }

    /// The control `z` whose momentum link gives `q`, by bisection (the link is monotone and odd).
    fn z_of(q: f64) -> f64 {
        let at = |z: f64| controls_at::<Defaults, f64>([z, 0.0, 0.0, 0.0], &LinkParams::DEFAULT)[0];
        let (mut lo, mut hi) = (-8.0, 8.0);
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if at(mid) < q {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    fn mirror() -> Declaration {
        Declaration::new(&[Symmetry::Mirror]).unwrap()
    }

    /// The pixels' states as bits: the payload the filter must leave alone.
    fn payload<F: Frame>(frame: &F, view: &View) -> Vec<u64> {
        let mut out = Vec::new();
        for j in 0..view.height {
            for i in 0..view.width {
                if let Some(ic) = frame.state(view.centre(i, j)) {
                    out.extend(ic.m.iter().map(|x| x.to_bits()));
                    out.extend(ic.r.iter().flatten().map(|x| x.to_bits()));
                    out.extend(ic.p.iter().flatten().map(|x| x.to_bits()));
                }
            }
        }
        out
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Fault {
        None,
        /// A statistic computed from the filtered pixels.
        FilteredStatistic,
        /// The chart's own map, `(s, 1 − t)`, blanks instead of the partner check.
        MapOnly,
        /// The option on by default.
        OptionOnByDefault,
        /// The paired count drops one start from the computed chart.
        DropsAStart,
        /// The sidecar without the statement.
        NoStatement,
        /// A signed field not flipped under the mirror.
        NotFlipped,
        /// The mirror line's row blanked as well: the canonical side off by one row.
        RowOff,
        /// Both members of a pair blanked.
        BothBlanked,
        /// A swap left undeclared.
        SwapUndeclared,
    }

    /// The mask the map's own mirror, `(s, 1 − t)`, gives: every pixel below the line blanked.
    fn map_only(view: &View) -> Mask {
        let pixels = (0..view.height)
            .flat_map(|j| (0..view.width).map(move |i| (i, j)))
            .map(|(i, j)| {
                let at = view.centre(i, j);
                let partner = [at[0], 1.0 - at[1]];
                if partner[1] < at[1] - 1e-9 {
                    Pixel::Blanked {
                        by: Element::of(Symmetry::Mirror),
                        partner,
                    }
                } else {
                    Pixel::Kept
                }
            })
            .collect();
        Mask {
            view: *view,
            pixels,
            declared: mirror().statements(),
        }
    }

    // ── The filter is display only ────────────────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** On the spherical shape sphere at rest, equal masses, mirror declared,
    /// 12 × 11 pixels: the pixels' states (the payload) and the default statistic (the count of computed starts) are the
    /// same bit for bit before and after the mask is built, and `SimUniforms`' sim key bytes are the same; the mask
    /// blanks 60 of the 132 pixels (the rows above the line, the line's 12 kept); a second declared entry changes the
    /// mask with no change to the filter code (`Swap(0, 1)` at equal masses adds partners; checked as `elements`'
    /// growing from 1 to 3).
    fn display_only(fault: Fault) {
        let frame = ChartFrame::new(sphere([0.0; 2], [0.0; 4]));
        let view = View::unit(12, 11);
        let before = (
            payload(&frame, &view),
            SimUniforms::default().sim_key_bytes(),
        );
        let on = mask(&frame, &mirror(), &view, &settings());
        let off = mask(&frame, &Declaration::none(), &view, &settings());
        let after = (
            payload(&frame, &view),
            SimUniforms::default().sim_key_bytes(),
        );
        assert_eq!(
            before, after,
            "the filter changed the payload or the sim key"
        );
        assert_eq!(off.blanked(), 0, "no declaration blanked something");
        assert_eq!(
            on.blanked(),
            60,
            "the mirror blanks the 5 rows above the line"
        );
        let full = Statistic::default();
        let from = if fault == Fault::FilteredStatistic {
            Statistic { counted_once: true }
        } else {
            full
        };
        assert_eq!(
            from.count(&on),
            full.count(&off),
            "the statistic differs between the filter on and off"
        );
        let mut grown = mirror();
        let one = grown.elements().len();
        grown.push(Symmetry::Swap(0, 1)).unwrap();
        assert_eq!(
            (one, grown.elements().len()),
            (1, 3),
            "a new entry did not extend the group"
        );
    }

    #[test]
    fn symmetry_filter_display_only() {
        display_only(Fault::None);
    }

    negative_control!(
        symmetry_filter_display_only,
        "a statistic read from the filtered pixels differs between filter on and off",
        expected = "the statistic differs between the filter on and off",
        display_only(Fault::FilteredStatistic)
    );

    // ── Fixed velocities ──────────────────────────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** The spherical shape sphere, equal masses, mirror declared, 12 × 11
    /// pixels. At fixed `p_ρ = (0.1, 0.1)`, `p_λ = (0, 0)` (measured on the decoded canonical blocks to 1e-9): the signed
    /// `C` of the state's mirror image has a different `p` than the state's (`Π·p ≠ p`, by more than 0.05), and the
    /// filter blanks nothing and reads "no duplicates in this chart". At `p_ρ = (0.1, 0)` the 60 pixels above the line
    /// blank, though in a view of the lower half (`v ≥ ½`) every pixel's partner lies out of the view and in the domain, so
    /// all 66 blank there. A swap of bodies 1, 2 blanks nothing at unequal masses, and on the third-body plane at eq. 3's
    /// near-rest start.
    fn fixed_velocity(fault: Fault) {
        let z = z_of(0.1);
        let view = View::unit(12, 11);
        let skew = ChartFrame::new(sphere([0.0; 2], [z, z, 0.0, 0.0]));
        let at = view.centre(3, 2);
        let state = skew.state(at).unwrap();
        let p_of = |ic: &Ic<f64>| {
            let b = blocks(&canon::canonicalise(ic).ic);
            [b[5], b[6], b[7], b[8]]
        };
        let (p, pm) = (
            p_of(&state),
            p_of(&Element::of(Symmetry::Mirror).apply(&state)),
        );
        for (got, want) in p.iter().zip([0.1, 0.1, 0.0, 0.0]) {
            assert!(
                (got - want).abs() < 1e-9,
                "the fixed momentum is {p:?}, not (0.1, 0.1; 0, 0)"
            );
        }
        let moved = p
            .iter()
            .zip(&pm)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(moved > 0.05, "the mirror image has the same p: {moved}");
        let m = if fault == Fault::MapOnly {
            map_only(&view)
        } else {
            mask(&skew, &mirror(), &view, &settings())
        };
        assert_eq!(
            m.blanked(),
            0,
            "the filter blanked a pixel whose partner is not a start of this chart"
        );
        assert_eq!(m.legend(), "no duplicates in this chart");

        let straight = ChartFrame::new(sphere([0.0; 2], [z, 0.0, 0.0, 0.0]));
        let m = mask(&straight, &mirror(), &view, &settings());
        assert_eq!(
            m.blanked(),
            60,
            "a mirror-symmetric fixed velocity blanks the rows above the line"
        );
        let lower = View {
            origin: [0.0, 0.5],
            size: [1.0, 0.5],
            width: 12,
            height: 11,
        };
        let m = mask(&straight, &mirror(), &lower, &settings());
        assert_eq!(
            m.blanked(),
            12 * 11,
            "a partner out of the view and in the domain did not blank"
        );

        let swap = Declaration::new(&[Symmetry::Swap(0, 1)]).unwrap();
        let unequal = ChartFrame::new(sphere([0.4, -0.3], [0.0; 4]));
        let m = mask(&unequal, &swap, &view, &settings());
        assert_eq!(m.blanked(), 0, "a swap of unequal masses blanked a pixel");
        let eq3 = ChartFrame::new(RegionD::equal(Velocities::Eq3).chart());
        let m = mask(&eq3, &swap, &View::unit(10, 12), &settings());
        assert_eq!(
            m.blanked(),
            0,
            "a swap at eq. 3's near-rest start blanked a pixel"
        );
    }

    #[test]
    fn symmetry_filter_fixed_velocity() {
        fixed_velocity(Fault::None);
    }

    negative_control!(
        symmetry_filter_fixed_velocity,
        "blanking by the map's (s, 1 - t) alone blanks a chart whose velocities are not their own mirror image",
        expected = "the filter blanked a pixel whose partner is not a start of this chart",
        fixed_velocity(Fault::MapOnly)
    );

    // ── The statistic ─────────────────────────────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** The spherical shape sphere at rest, mirror declared, 12 × 11 pixels
    /// (the line is the 12 pixels of row 5): the default statistic counts all 132 starts and `counted_once` is off by
    /// default; with it on, the paired count is `(full + on_line)/2 = 72` exactly; the mask's legend and the sidecar both
    /// say "mirror pairs shown once" and the sidecar says the starts are "counted once".
    fn mirror_pairs(fault: Fault) {
        let frame = ChartFrame::new(sphere([0.0; 2], [0.0; 4]));
        let view = View::unit(12, 11);
        let m = mask(&frame, &mirror(), &view, &settings());
        let default = if fault == Fault::OptionOnByDefault {
            Statistic { counted_once: true }
        } else {
            Statistic::default()
        };
        assert!(!default.counted_once, "the option is on by default");
        let full = default.count(&m);
        assert_eq!(full, 132, "the default statistic did not count every start");
        let on_line = 12;
        let mut paired = Statistic { counted_once: true }.count(&m);
        if fault == Fault::DropsAStart {
            paired -= 1;
        }
        assert_eq!(
            2 * paired,
            full + on_line,
            "the paired count is not half the full count up to the line"
        );
        let mut text = sidecar(&m, &Statistic { counted_once: true });
        if fault == Fault::NoStatement {
            text = text.replace("counted once", "");
        }
        assert!(
            text.contains("mirror pairs shown once"),
            "the sidecar does not state the rule"
        );
        assert!(
            text.contains("counted once"),
            "the sidecar does not state the statistic"
        );
        assert!(
            m.legend().contains("mirror pairs shown once"),
            "the legend does not state the rule"
        );
    }

    #[test]
    fn mirror_pairs_statistic() {
        mirror_pairs(Fault::None);
    }

    mod mirror_pairs_on_by_default {
        use super::*;
        negative_control!(
            mirror_pairs_statistic,
            "the option on by default",
            expected = "the option is on by default",
            mirror_pairs(Fault::OptionOnByDefault)
        );
    }

    mod mirror_pairs_drops_a_start {
        use super::*;
        negative_control!(
            mirror_pairs_statistic,
            "a paired count that drops a start from the computed chart",
            expected = "the paired count is not half the full count up to the line",
            mirror_pairs(Fault::DropsAStart)
        );
    }

    negative_control!(
        mirror_pairs_statistic,
        "the statement missing from the sidecar",
        expected = "the sidecar does not state the statistic",
        mirror_pairs(Fault::NoStatement)
    );

    // ── The mask on a synthetic payload ───────────────────────────────────────────────────────────────────────────

    /// A synthetic record of a start: an outcome class, a body-indexed field and a signed field.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Rec {
        class: u8,
        escaper: usize,
        signed: f64,
    }

    impl Rec {
        /// The record of `g·state` given the record of the state: the class equal, a body index permuted, a signed field
        /// flipped under the mirror.
        fn under(&self, g: Element, flip: bool) -> Rec {
            Rec {
                class: self.class,
                escaper: g.inverse().perm[self.escaper],
                signed: if g.mirror && flip {
                    -self.signed
                } else {
                    self.signed
                },
            }
        }

        fn bits(&self) -> (u8, usize, u64) {
            (self.class, self.escaper, self.signed.to_bits())
        }
    }

    /// The full chart's payload at pixel `(i, j)` of a 9 × 11 view: mirror-symmetric about row 5 by construction, the
    /// signed field odd about it exactly.
    fn full(i: usize, j: usize) -> Rec {
        let d = j.abs_diff(5);
        Rec {
            class: ((i * 7 + d * 3) % 5) as u8,
            escaper: (i + d) % 3,
            signed: (j as f64 - 5.0) * (i as f64 + 1.0),
        }
    }

    /// The full chart rebuilt from the filtered one and its mirror: a blanked pixel takes its partner's record under the
    /// symmetry. `Err` names a pixel with no kept partner.
    fn restore(m: &Mask, flip: bool) -> Result<Vec<Rec>, (usize, usize)> {
        let mut out = Vec::new();
        for j in 0..m.view.height {
            for i in 0..m.view.width {
                out.push(match m.at(i, j) {
                    Pixel::Kept => full(i, j),
                    Pixel::Blanked { by, partner } => {
                        let (pi, pj) = m.view.pixel_at(partner, 1e-9).ok_or((i, j))?;
                        if !matches!(m.at(pi, pj), Pixel::Kept) {
                            return Err((i, j));
                        }
                        full(pi, pj).under(by.inverse(), flip)
                    }
                    Pixel::None => return Err((i, j)),
                });
            }
        }
        Ok(out)
    }

    /// **Criteria, written before the first run.** The third-body plane at exact rest, equal masses, the mirror declared
    /// alone, 9 × 11 pixels, a synthetic payload whose pairs carry mirrored fields: the filtered payload plus its mirror
    /// is the full payload bitwise (class and body index equal, the signed field flipped); the 45 pixels below the line (5 rows) are
    /// blanked and the line's 9 kept, one copy of every pair; no pair has both members blanked.
    fn synthetic(fault: Fault) {
        let frame = ChartFrame::new(RegionD::equal(Velocities::Rest).chart());
        let view = View::unit(9, 11);
        let mut m = mask(&frame, &mirror(), &view, &settings());
        assert_eq!(
            m.blanked(),
            5 * 9,
            "the mirror blanks one copy of every pair"
        );
        if fault == Fault::RowOff {
            // The canonical side one row off: rows 5 to 9 blanked, row 10 kept.
            for (j, to) in [
                (5, Some(5)),
                (6, Some(4)),
                (7, Some(3)),
                (8, Some(2)),
                (9, Some(1)),
                (10, None),
            ] {
                for i in 0..9 {
                    m.pixels[j * 9 + i] = match to {
                        Some(row) => Pixel::Blanked {
                            by: Element::of(Symmetry::Mirror),
                            partner: view.centre(i, row),
                        },
                        None => Pixel::Kept,
                    };
                }
            }
        }
        if fault == Fault::BothBlanked {
            let (i, j) = (2, 8);
            if let Pixel::Blanked { partner, .. } = m.at(i, j) {
                let (pi, pj) = view.pixel_at(partner, 1e-9).unwrap();
                m.pixels[pj * 9 + pi] = Pixel::Blanked {
                    by: Element::of(Symmetry::Mirror),
                    partner: view.centre(i, j),
                };
            }
        }
        one_kept_per_pair(&m, 1e-9).expect("a pair has both members blanked");
        let rebuilt =
            restore(&m, fault != Fault::NotFlipped).expect("a blanked pixel has no kept partner");
        let want: Vec<_> = (0..11)
            .flat_map(|j| (0..9).map(move |i| full(i, j)))
            .collect();
        for (k, (a, b)) in rebuilt.iter().zip(&want).enumerate() {
            assert_eq!(
                a.bits(),
                b.bits(),
                "the restored chart differs at pixel {k}"
            );
        }
    }

    #[test]
    fn symmetry_mask_synthetic() {
        synthetic(Fault::None);
    }

    mod synthetic_not_flipped {
        use super::*;
        negative_control!(
            symmetry_mask_synthetic,
            "a signed field not flipped fails the bitwise restore",
            expected = "the restored chart differs at pixel",
            synthetic(Fault::NotFlipped)
        );
    }

    mod synthetic_row_off {
        use super::*;
        negative_control!(
            symmetry_mask_synthetic,
            "the canonical side off by one row (the line blanked too) fails",
            expected = "a pair has both members blanked",
            synthetic(Fault::RowOff)
        );
    }

    mod synthetic_both_blanked {
        use super::*;
        negative_control!(
            symmetry_mask_synthetic,
            "a pair with both members blanked fails the partner relation's check",
            expected = "a pair has both members blanked",
            synthetic(Fault::BothBlanked)
        );
    }

    // ── The canonical order is of the point ───────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** On the third-body plane at rest with the mirror, the verdict at the 30
    /// chart points of a 6 × 5 sub-view (the lower rows, whose partners are out of it) is the verdict of the same points in the 12 × 11 view: the same kind and the same
    /// element, and a partner within 1e-12 of the other's (the two views compute a pixel's centre by different roundings,
    /// so the points are equal to 1e-16, not bit for bit): the order is on the chart point, so it is unchanged by pan,
    /// zoom and the picture's size. A pixel-index order, which a sub-view
    /// renumbers, does not satisfy it.
    fn order_of_the_point(fault: Fault) {
        let frame = ChartFrame::new(RegionD::equal(Velocities::Rest).chart());
        let big = View::unit(12, 11);
        let small = View {
            origin: [3.0 / 12.0, 6.0 / 11.0],
            size: [6.0 / 12.0, 5.0 / 11.0],
            width: 6,
            height: 5,
        };
        let a = mask(&frame, &mirror(), &big, &settings());
        let mut b = mask(&frame, &mirror(), &small, &settings());
        if fault == Fault::RowOff {
            // The order read as an index into the picture's own pixels: a partner outside the sub-view is not seen.
            for (k, p) in b.pixels.iter_mut().enumerate() {
                if let Pixel::Blanked { partner, .. } = *p {
                    let own = small.pixel_at(partner, 1e-9);
                    let (i, j) = (k % 6, k / 6);
                    if own.is_none_or(|(pi, pj)| (pj, pi) >= (j, i)) {
                        *p = Pixel::Kept;
                    }
                }
            }
        }
        let same = |x: Pixel, y: Pixel| match (x, y) {
            (
                Pixel::Blanked { by, partner },
                Pixel::Blanked {
                    by: by2,
                    partner: p2,
                },
            ) => by == by2 && (partner[0] - p2[0]).abs().max((partner[1] - p2[1]).abs()) < 1e-12,
            (x, y) => x == y,
        };
        for j in 0..5 {
            for i in 0..6 {
                assert!(
                    same(b.at(i, j), a.at(i + 3, j + 6)),
                    "the verdict at a chart point differs between views"
                );
            }
        }
    }

    #[test]
    fn symmetry_canonical_order() {
        order_of_the_point(Fault::None);
    }

    negative_control!(
        symmetry_canonical_order,
        "an order read on the picture's own pixel index changes with the view",
        expected = "the verdict at a chart point differs between views",
        order_of_the_point(Fault::RowOff)
    );

    // ── The group ─────────────────────────────────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** The mirror and the three swaps generate a group of 12 (11 non-identity
    /// elements), the mirror alone 1, a swap alone 1; every element's inverse is an element and undoes it on a state; a
    /// swap of a body with itself or past body 2 is refused.
    fn group(fault: Fault) {
        let all = Declaration::new(&[
            Symmetry::Mirror,
            Symmetry::Swap(0, 1),
            Symmetry::Swap(0, 2),
            Symmetry::Swap(1, 2),
        ])
        .unwrap();
        let elements = all.elements();
        let want = if fault == Fault::SwapUndeclared {
            3
        } else {
            11
        };
        assert_eq!(
            elements.len(),
            want,
            "the generated group has the wrong order"
        );
        let state = Ic {
            m: [0.2, 0.3, 0.5],
            r: [[0.1, 0.2], [0.3, -0.4], [-0.5, 0.6]],
            p: [[1.0, 2.0], [3.0, 4.0], [-5.0, 6.0]],
        };
        for e in &elements {
            assert!(
                elements.contains(&e.inverse()),
                "an inverse is not an element"
            );
            assert_eq!(
                e.inverse().apply(&e.apply(&state)),
                state,
                "an inverse does not undo"
            );
        }
        assert!(
            Declaration::new(&[Symmetry::Swap(1, 1)]).is_err()
                && Declaration::new(&[Symmetry::Swap(0, 3)]).is_err()
        );
    }

    #[test]
    fn symmetry_group_algebra() {
        group(Fault::None);
    }

    negative_control!(
        symmetry_group_algebra,
        "a declaration missing its swaps generates a smaller group",
        expected = "the generated group has the wrong order",
        group(Fault::SwapUndeclared)
    );

    // ── Region D's area ───────────────────────────────────────────────────────────────────────────────────────────

    /// **Criteria, written before the first run.** Region D's preset (the third-body plane at exact rest, equal masses, the
    /// window `ξ ∈ [−½, ½]`, `η ∈ [−√3/2, √3/2]`) with the lens as the chart's domain and the mirror and all three swaps
    /// declared, on 48 × 83 pixels: the area of the kept pixels inside the lens is within `P·h + 4h²` of `π/6 − √3/8`
    /// (0.30709), where `P = ½ + √3/2 + π/3` is the perimeter of D, `h` the larger pixel side (the bound: only the pixels
    /// the boundary cuts can be wrong, at most `P/h + 4` of them, each by at most `h²`). Declaring the mirror alone, the
    /// 1↔2 swap undeclared, leaves twice the area.
    fn region_d_area(swap: bool) -> (f64, f64) {
        let preset = RegionD::equal(Velocities::Rest);
        let frame = ChartFrame::new(preset.chart()).within(|p| {
            // The chart point's plane point, ξ = u − ½ and η = (2v − 1)·√3/2.
            in_lens(p[0] - 0.5, (2.0 * p[1] - 1.0) * 3f64.sqrt() / 2.0)
        });
        let declared = if swap {
            Declaration::new(&[
                Symmetry::Mirror,
                Symmetry::Swap(0, 1),
                Symmetry::Swap(0, 2),
                Symmetry::Swap(1, 2),
            ])
        } else {
            Declaration::new(&[Symmetry::Mirror])
        }
        .unwrap();
        let view = View::unit(48, 83);
        let m = mask(&frame, &declared, &view, &settings());
        let (hu, hv) = (1.0_f64 / 48.0, 3f64.sqrt() / 83.0);
        let mut kept = 0;
        for j in 0..83 {
            for i in 0..48 {
                let c = view.centre(i, j);
                let inside = in_lens(c[0] - 0.5, (2.0 * c[1] - 1.0) * 3f64.sqrt() / 2.0);
                if inside && matches!(m.at(i, j), Pixel::Kept) {
                    kept += 1;
                }
            }
        }
        let h = hu.max(hv);
        let perimeter = 0.5 + 3f64.sqrt() / 2.0 + std::f64::consts::PI / 3.0;
        (kept as f64 * hu * hv, perimeter * h + 4.0 * h * h)
    }

    #[test]
    fn symmetry_region_d_area() {
        let exact = std::f64::consts::PI / 6.0 - 3f64.sqrt() / 8.0;
        let (area, bound) = region_d_area(true);
        println!("region D: area {area:.5} against {exact:.5}, bound {bound:.5}");
        assert!(
            (area - exact).abs() <= bound,
            "the filtered area {area} is not region D's {exact} within {bound}"
        );
    }

    negative_control!(
        symmetry_region_d_area,
        "the mask with the 1↔2 swap undeclared keeps twice region D's area",
        expected = "is not region D's",
        {
            let exact = std::f64::consts::PI / 6.0 - 3f64.sqrt() / 8.0;
            let (area, bound) = region_d_area(false);
            assert!(
                (area - exact).abs() <= bound,
                "the filtered area {area} is not region D's {exact} within {bound}"
            );
        }
    );
}
