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
use kernel::encode::place::{ChartMap, Nearest, Place, Placement, Reading, Settings, Status};
use kernel::generated::links::{Defaults, LinkParams};

use crate::path::anchor::{LOCK_TOLERANCE, SOLVE_TOLERANCE};

/// How many starting points a partner's solve is run from.
pub const SEEDS: usize = 10;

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
    pub const IDENTITY: Element = Element {
        perm: [0, 1, 2],
        mirror: false,
    };

    /// The element a declared symmetry is.
    pub fn of(s: Symmetry) -> Element {
        match s {
            Symmetry::Mirror => Element {
                mirror: true,
                ..Element::IDENTITY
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
        let mut seen = BTreeSet::from([Element::IDENTITY]);
        let mut frontier = vec![Element::IDENTITY];
        while let Some(e) = frontier.pop() {
            for &g in &generators {
                let n = e.then(g);
                if seen.insert(n) {
                    frontier.push(n);
                }
            }
        }
        seen.remove(&Element::IDENTITY);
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
    fn place(
        &self,
        state: &Ic<f64>,
        seeds: &[[f64; 2]; SEEDS],
        settings: &Settings,
    ) -> Placement<SEEDS>;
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

    fn place(
        &self,
        state: &Ic<f64>,
        seeds: &[[f64; 2]; SEEDS],
        settings: &Settings,
    ) -> Placement<SEEDS> {
        Nearest(ChartMap::<Defaults, C>::new(&self.chart))
            .place::<Defaults, SEEDS>(state, seeds, settings)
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
fn seeds_for(at: [f64; 2]) -> [[f64; 2]; SEEDS] {
    let lattice = [0.2, 0.5, 0.8];
    let mut seeds = [at; SEEDS];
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

/// Whether chart point `partner` strictly precedes `at` in the canonical order: row (`v`) first, then column (`u`). A
/// point within `distinct` of `at` is `at` itself, and precedes nothing.
pub fn precedes(partner: [f64; 2], at: [f64; 2], distinct: f64) -> bool {
    let near = (partner[0] - at[0]).hypot(partner[1] - at[1]) <= distinct;
    !near && (partner[1], partner[0]) < (at[1], at[0])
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
        ((c[0] - at[0]).hypot(c[1] - at[1]) <= tolerance).then_some((i, j))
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
    use kernel::encode::place::blocks;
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

    fn computed(mask: &Mask) -> usize {
        mask.pixels.iter().filter(|p| **p != Pixel::None).count()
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
}
