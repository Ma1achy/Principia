//! Contour sets evaluated on the chart's decode (principia_lines.md §4): each expression at every node of a grid over the
//! figure, one decode a node, then its levels and the lines at them ([`render::lines::contour`]).
//!
//! **The route is the picture's.** A node decodes as the field's march decodes a sample there: the anchor's chart at f32
//! ([`Held`]), the figure's rectangle of the anchor's plane as its window, the plane's repeats reduced, f64 from there
//! on. Don't decode the view's own plane instead: its `z₀` rounded to f32 is another chart's than the anchor's once the
//! figure is a few million times smaller than the plane, and the lines would slide off the picture. Don't read the
//! quads' records either: they are f32, a texel apart, and change with every refinement.
//!
//! **No value.** A node the picture draws as no system (a decode tagged with a reason, or not finite once narrowed to the
//! record's f32) has no value for any variable, nor has one past the square of a chart defined on `[0, 1]²` for that
//! chart's own axes, so no line enters either.
//!
//! **Where a line is.** Each vertex is solved on the decode along its cell's edge, so on it the expression holds its level
//! to rounding, whatever the grid; a coarser grid misses small features, and never moves a line.
//!
//! **A registered primitive** is written in brackets by its name in the registry, `[m₁/m₀]` or `[γ₀]`: its forward on the
//! same state. It is only drawn: a line reaches no key, no record and no score.
//!
//! **A blend** ([`BlendSource`]) has two charts: an expression that names a chart's axes or a latent control is drawn once
//! for each end, that end's values in it, at the end's share; any other once, on the blend's own state. Don't draw one
//! line of the share-weighted sum `(1 − s)·h_A + s·h_B`: it lies on neither end's ruler.
//!
//! **Domain** (pitfalls §10): one frame, the chart, the window, the held `L_z` and the links held fixed.

use kernel::chart::{Chart as _, Latent};
use kernel::decode::{Degenerate, Ic};
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use kernel::shape::{shape_vec, weighted_jacobi};
use render::lines::contour::{set_levels, Grid, Tracer, Value};
use render::lines::expr::Expr;
use render::lines::model::ContourSet;
use render::lines::polyline::Pt;

use std::sync::LazyLock;

use crate::chart_authoring::registry::{
    angular_momentum, energy, inertia, kinetic, potential, Extension, Registry, COUNT, LATENT_ROWS,
};
use crate::computed_axes::chart::ChartAxes;
use crate::computed_axes::{edge_axis, LinearWindow, Side};
use crate::contract::sim_config::{Links, Plane, SimConfig, Window};
use crate::field::chart::{Decode, Held};
use crate::field::FieldError;
use crate::first_slice::narrow;
use crate::path::anchor::state_at;
use crate::path::blend::{Blend, End, Leaves, Pixel};
use crate::path::{Map, View};
use crate::pool::Pool;
use crate::quadtree::repeat::Repeats;

/// The variables' names, as an expression writes them, in the order its values are held: the chart's axes (`h` and `v` in
/// the units of the figure's rulers) and raw coordinates, the eight latent controls, then the starting state, bodies
/// counted from 1.
///
/// The plan is unclear here; chose radians for every angle but a chart's own axis, because the functions `atan2` and
/// `acos` give radians, and `h` and `v` must read what the ruler does.
#[rustfmt::skip]
pub const NAMES: &[&str] = &[
    "h", "v", "s", "t",
    "z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "z_μ1", "z_μ2",
    "E", "K", "U", "Lz", "I", "virial",
    "m1", "m2", "m3",
    "r12", "r13", "r23",
    "area",
    "α", "β", "θ", "φ",
    "γ1", "γ2", "γ3",
    "Eb12", "Eb13", "Eb23",
];

/// How many variables an expression over the starting state may name: [`NAMES`], then the registry's rows.
pub const VARIABLES: usize = NAMES.len() + COUNT;

static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::standard);

/// The registered primitives an expression may name: those with a forward.
pub fn primitives() -> impl Iterator<Item = &'static str> {
    REGISTRY
        .rows()
        .iter()
        .filter(|row| row.forward.is_some())
        .map(|row| row.name)
}

/// The variable `name` is, as an expression writes it.
fn variable(name: &str) -> Option<usize> {
    let word = |name: &str| NAMES.iter().position(|n| *n == name);
    let Some(row) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) else {
        return word(name);
    };
    // Don't read a latent control by its row's forward: that inverts the default links, whatever the chart's are.
    if LATENT_ROWS.contains(&row) {
        return word(row);
    }
    let k = REGISTRY.rows().iter().position(|r| r.name == row)?;
    REGISTRY.rows()[k].forward.map(|_| NAMES.len() + k)
}

/// Parses an expression over [`NAMES`] and the registered primitives.
pub fn parse(src: &str) -> Result<Expr, String> {
    Expr::parse_with(src, &variable)
}

/// Where `name` is in [`NAMES`].
const fn index(name: &str) -> usize {
    let mut i = 0;
    loop {
        let (a, b) = (NAMES[i].as_bytes(), name.as_bytes());
        let mut k = 0;
        while a.len() == b.len() && k < a.len() && a[k] == b[k] {
            k += 1;
        }
        if k == b.len() {
            return i;
        }
        i += 1;
    }
}

const LATENT: usize = index("z_α");
const Z_BETA: usize = index("z_β");
const STATE: usize = index("E");
const M: usize = index("m1");
const R: usize = index("r12");
const AREA: usize = index("area");
const SHAPE: usize = index("α");
const GAMMA: usize = index("γ1");
const BINDING: usize = index("Eb12");

/// The starting state's angles that jump by a turn across a seam.
fn seamed(i: usize) -> bool {
    match NAMES.get(i) {
        Some(name) => matches!(*name, "β" | "θ"),
        None => {
            let row = &REGISTRY.rows()[i - NAMES.len()];
            row.angle_like && row.extension == Extension::Periodic
        }
    }
}

/// The pairs, in the order the variables name them.
fn pairs() -> [(usize, usize); 3] {
    [(0, 1), (0, 2), (1, 2)]
}

/// Which variables the expressions being evaluated read.
pub type Wanted = [bool; VARIABLES];

/// What the variables are read from at a point `at` of the figure, `[0, 1]²`, `t` up.
pub trait Source: Sync {
    /// Writes the variables `wanted` names at `at`; `false` where the point is no system, which has no value at all.
    /// One the point has no value of is NaN.
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool;

    /// Whether the variable `i` is an angle that jumps by a turn across a seam, where no line belongs.
    fn jumps(&self, i: usize) -> bool {
        seamed(i)
    }
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// The angle of `(x, y)` in a turn from 0, as the shape sphere's ruler and the encode's `β` have it.
fn turn(y: f64, x: f64) -> f64 {
    let a = libm::atan2(y, x);
    if a < 0.0 {
        a + 2.0 * core::f64::consts::PI
    } else {
        a
    }
}

/// Whether the picture draws this decode as a system: untagged, and finite as the f32 record holds it.
fn is_system(ic: &Ic<f64>, tag: Option<Degenerate>) -> bool {
    let n = narrow(ic);
    tag.is_none()
        && n.m
            .iter()
            .chain(n.r.iter().flatten())
            .chain(n.p.iter().flatten())
            .all(|x| x.is_finite())
}

/// The starting-state variables of `ic`.
fn read_state(ic: &Ic<f64>, wanted: &Wanted, out: &mut [f64; VARIABLES]) {
    if !wanted[STATE..].contains(&true) {
        return;
    }
    out[STATE..M].copy_from_slice(&[
        energy(ic),
        kinetic(ic),
        potential(ic),
        angular_momentum(ic),
        inertia(ic),
        2.0 * kinetic(ic) / -potential(ic),
    ]);
    out[M..R].copy_from_slice(&ic.m);
    for (k, &(i, j)) in pairs().iter().enumerate() {
        let d = sub(ic.r[j], ic.r[i]);
        let r = libm::hypot(d[0], d[1]);
        out[R + k] = r;
        if wanted[BINDING + k] {
            let (mi, mj) = (ic.m[i], ic.m[j]);
            let w = [0, 1].map(|x| ic.p[j][x] / mj - ic.p[i][x] / mi);
            out[BINDING + k] = 0.5 * (mi * mj / (mi + mj)) * dot(w, w) - mi * mj / r;
        }
    }
    let side = |i: usize, j: usize| sub(ic.r[j], ic.r[i]);
    // The plan is unclear here; chose the area without its sign because the name says no orientation, and `φ` carries it.
    out[AREA] = 0.5 * cross(side(0, 1), side(0, 2)).abs();
    if wanted[SHAPE..GAMMA].contains(&true) {
        let (rho, lambda) = weighted_jacobi(ic.r, ic.m);
        let n = shape_vec(rho, lambda);
        out[SHAPE..GAMMA].copy_from_slice(&[
            libm::atan2(
                libm::hypot(lambda[0], lambda[1]),
                libm::hypot(rho[0], rho[1]),
            ),
            turn(cross(rho, lambda), dot(rho, lambda)),
            turn(n[1], n[0]),
            libm::atan2(libm::hypot(n[0], n[1]), n[2]),
        ]);
    }
    if wanted[GAMMA..BINDING].contains(&true) {
        for i in 0..3 {
            let (a, b) = (side(i, (i + 1) % 3), side(i, (i + 2) % 3));
            out[GAMMA + i] = libm::atan2(cross(a, b).abs(), dot(a, b));
        }
    }
    let primitives = REGISTRY.rows().iter().zip(NAMES.len()..);
    for (row, i) in primitives.filter(|(_, i)| wanted[*i]) {
        out[i] = row.forward.map_or(f64::NAN, |forward| forward(ic));
    }
}

/// A chart's own coordinates: its axes as the figure's rulers read them, and its latent controls.
///
/// The plan is unclear here (a tilted chart's axes "show how they have turned", and its rulers read no tilt); chose the
/// rulers' untilted numbers for `h`, `v`, `s` and `t`, so the grid's lines stay on the ticks.
enum Own {
    /// The latent chart, with `[a, b]` of each axis's number `a + b·x` along the plane's coordinate `x`.
    Latent {
        chart: Box<Latent<f64>>,
        axes: [Option<[f64; 2]>; 2],
    },
    /// A registered chart; `default_links` says whether the encode below inverts its links.
    Chart {
        axes: Box<ChartAxes>,
        default_links: bool,
    },
    /// A chart whose coordinates are not known here.
    Unknown,
}

impl Own {
    /// Whether the variable `i` jumps by a turn across a seam. `z_β` does where it is encoded from the state, as `β`
    /// less a quarter turn; on the latent chart it is the plane's own coordinate, which runs on past a turn.
    fn jumps(&self, i: usize) -> bool {
        seamed(i) || (i == Z_BETA && matches!(self, Own::Chart { .. }))
    }

    fn latent(plane: &Plane) -> Self {
        let window = LinearWindow::latent(plane);
        Own::Latent {
            chart: Box::new(Latent {
                z0: plane.z0,
                q1: plane.q1,
                q2: plane.q2,
            }),
            axes: [Side::Bottom, Side::Left]
                .map(|side| edge_axis(&window, side, 1).ok().and_then(|e| e.linear)),
        }
    }

    fn of(sim: &SimConfig, plane: &Plane) -> Self {
        match ChartAxes::of(sim) {
            None if sim.chart.id == crate::contract::sim_config::ChartId::Latent => {
                Self::latent(plane)
            }
            None => Own::Unknown,
            Some(axes) => Own::Chart {
                axes: Box::new(axes),
                default_links: sim.links == Links::defaults(),
            },
        }
    }

    /// The chart and latent variables at the chart point `p`, the figure's point `at`, whose state is `ic`.
    ///
    /// The plan is unclear here (`s` and `t` are "the raw chart coordinates in [0, 1]", which a chart drawn over a plane
    /// has none of); chose the figure's own fractions there because they are the only ones in `[0, 1]`.
    fn read(
        &self,
        at: [f64; 2],
        p: [f64; 2],
        ic: &Ic<f64>,
        wanted: &Wanted,
        out: &mut [f64; VARIABLES],
    ) {
        out[..STATE].fill(f64::NAN);
        let latent = wanted[LATENT..STATE].contains(&true);
        match self {
            Own::Latent { chart, axes } => {
                for k in 0..2 {
                    out[k] = axes[k].map_or(f64::NAN, |[a, b]| a + b * p[k]);
                }
                out[2..LATENT].copy_from_slice(&at);
                if latent {
                    out[LATENT..STATE].copy_from_slice(&chart.map::<f64>(p[0], p[1]).z.z);
                }
            }
            Own::Chart {
                axes,
                default_links,
            } => {
                if axes.is_linear() {
                    out[..2].copy_from_slice(&p);
                    out[2..LATENT].copy_from_slice(&at);
                } else if p.iter().all(|x| (0.0..=1.0).contains(x)) {
                    // Past the square `value` holds the edge's number, a plateau no line belongs on.
                    out[0] = axes.value(0, p);
                    out[1] = axes.value(1, p);
                    out[2..LATENT].copy_from_slice(&p);
                }
                // The plan is unclear here; chose no value under links off their default because the encode inverts the
                // default ones only, and another link's control would be the wrong number.
                if latent && *default_links {
                    out[LATENT..STATE].copy_from_slice(&encode::<Defaults, f64>(ic).z.z);
                }
            }
            Own::Unknown => {}
        }
    }
}

/// The variables on the chart a sim key names, over a rectangle of its plane.
pub struct ChartSource {
    held: Held,
    key: SimConfig,
    repeats: Repeats,
    own: Own,
}

impl ChartSource {
    /// The figure that shows `rect = [u₀, v₀, u₁, v₁]` of the plane the quads are cells of, under the sim key `anchor`
    /// they are computed under. An error where the key's chart does not build.
    pub fn new(anchor: &SimConfig, rect: [f64; 4]) -> Result<Self, FieldError> {
        let [u0, v0, u1, v1] = rect;
        let half = |a: f64, b: f64| (b - a) / 2.0;
        let shown = Window {
            centre: [u0 + half(u0, u1), v0 + half(v0, v1)],
            half: [half(u0, u1), half(v0, v1)],
        };
        let key = crate::quadtree::shown_key(anchor, shown);
        let held = Held::of(&key)?;
        held.check_hold(key.chart.lz_star)?;
        Ok(Self {
            own: Own::of(&key, &key.plane),
            repeats: Repeats::of_sim(&key),
            held,
            key,
        })
    }

    /// The state at the figure's point `at`; `None` where the picture draws no system.
    pub fn state(&self, at: [f64; 2]) -> Option<Ic<f64>> {
        let p = self.key.chart.window.at(at[0], at[1]);
        let out = self.held.decode(self.repeats.reduce(p), &self.key).ok()?;
        is_system(&out.ic, out.degenerate).then_some(out.ic)
    }
}

impl Source for ChartSource {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        let Some(ic) = self.state(at) else {
            return false;
        };
        let p = self.key.chart.window.at(at[0], at[1]);
        self.own.read(at, p, &ic, wanted, out);
        read_state(&ic, wanted, out);
        true
    }

    fn jumps(&self, i: usize) -> bool {
        self.own.jumps(i)
    }
}

/// The variables on a blend frame: the starting state the blend's own, the chart and latent variables an end's.
pub struct BlendSource<'a, L> {
    blend: &'a Blend,
    leaves: &'a L,
    end: Option<(&'a View, Own)>,
}

/// The coordinates of a blend's end; a nested blend has none of its own. They are the chart's the end's sim key names: the
/// key has no word for the sphere's exponential map, so an end drawn by it would read the spherical map's axes.
fn own_of(view: &View) -> Own {
    let latent = view.sim.chart.id == crate::contract::sim_config::ChartId::Latent;
    match view.map {
        Map::Latent if latent => Own::latent(&view.sim.plane),
        Map::Kernel(_) if !latent => Own::of(&view.sim, &view.sim.plane),
        _ => Own::Unknown,
    }
}

impl<'a, L: Leaves + Sync> BlendSource<'a, L> {
    /// The blend's own state alone: what an expression that names no chart or latent variable reads.
    pub fn whole(blend: &'a Blend, leaves: &'a L) -> Self {
        Self {
            blend,
            leaves,
            end: None,
        }
    }

    /// The end `end`'s chart and latent variables over the blend's state.
    pub fn at_end(blend: &'a Blend, leaves: &'a L, end: End) -> Self {
        let view = blend.end(end);
        Self {
            blend,
            leaves,
            end: Some((view, own_of(view))),
        }
    }

    /// What `expr` is drawn from on this frame, each with its share of opacity: at an end's share, compared exactly, that
    /// end alone at full strength.
    pub fn passes(blend: &'a Blend, leaves: &'a L, expr: &Expr) -> Vec<(Self, f64)> {
        let s = blend.s();
        if !(0..STATE).any(|i| expr.reads(i)) {
            return vec![(Self::whole(blend, leaves), 1.0)];
        }
        [(End::A, 1.0 - s), (End::B, s)]
            .into_iter()
            .filter(|(_, share)| *share > 0.0)
            .map(|(end, share)| (Self::at_end(blend, leaves, end), share))
            .collect()
    }
}

impl<L: Leaves + Sync> Source for BlendSource<'_, L> {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        let state = |pixel| match pixel {
            Ok(Pixel::State { decoded, .. }) if is_system(&decoded.ic, decoded.degenerate) => {
                Some(decoded.ic)
            }
            _ => None,
        };
        let Some(ic) = state(self.blend.decode(self.leaves, at)) else {
            return false;
        };
        out[..STATE].fill(f64::NAN);
        if let Some((view, own)) = &self.end {
            let address = self.blend.address(at);
            // A latent control off the latent chart is read from the end's own state.
            let own_ic = if wanted[LATENT..STATE].contains(&true) {
                state(state_at(view, self.leaves, address))
            } else {
                Some(ic)
            };
            let Some(own_ic) = own_ic else {
                return false;
            };
            let p = match view.map {
                Map::Latent => address,
                _ => view.sim.chart.window.at(address[0], address[1]),
            };
            own.read(address, p, &own_ic, wanted, out);
        }
        read_state(&ic, wanted, out);
        true
    }

    fn jumps(&self, i: usize) -> bool {
        self.end.as_ref().map_or(seamed(i), |(_, own)| own.jumps(i))
    }
}

/// One line of a set.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub level: f64,
    /// Its points on the figure, `[0, 1]²`, `t` up.
    pub points: Vec<Pt>,
    pub closed: bool,
}

/// What a set draws: its levels, the range of its values in view, and its lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetLines {
    /// `None` where the expression has no value in view.
    pub range: Option<[f64; 2]>,
    pub levels: Vec<f64>,
    pub lines: Vec<Line>,
}

/// One set's expression and its values on the nodes done.
#[derive(Debug)]
struct Sheet {
    expr: Option<Expr>,
    grid: Grid,
    /// The least and greatest value so far. Kept as they come: a look over the whole grid is most of a frame's share.
    range: Option<[f64; 2]>,
    /// Each node's seamed angles, one after another; the same count at every node.
    angles: Vec<f64>,
}

/// A run of nodes' values and seamed angles, one pair a set.
type Run = Vec<(Vec<Option<f64>>, Vec<f64>)>;

/// The sets evaluated over a grid a few nodes at a time, so a caller with no thread of its own keeps its frame rate. The
/// nodes span the figure edge to edge.
#[derive(Debug)]
pub struct Evaluation {
    size: [usize; 2],
    sheets: Vec<Sheet>,
    wanted: Wanted,
    done: usize,
    solving: Option<Solving>,
    /// The lines of the sets solved, in order.
    lines: Vec<SetLines>,
}

/// The figure's point at the grid position `p` of a grid of `size` nodes.
fn point([w, h]: [usize; 2], p: Pt) -> [f64; 2] {
    [p[0] / (w - 1) as f64, p[1] / (h - 1) as f64]
}

impl Evaluation {
    /// `sets` over a grid of `size` nodes, at least two each way. A set whose expression does not read draws nothing.
    pub fn new(sets: &[ContourSet], size: [usize; 2]) -> Self {
        let size = size.map(|n| n.max(2));
        let sheets: Vec<Sheet> = sets
            .iter()
            .map(|set| Sheet {
                expr: parse(&set.expr).ok(),
                grid: Grid {
                    size,
                    values: Vec::new(),
                },
                range: None,
                angles: Vec::new(),
            })
            .collect();
        let wanted = core::array::from_fn(|i| {
            sheets
                .iter()
                .any(|s| s.expr.as_ref().is_some_and(|e| e.reads(i)))
        });
        Self {
            size,
            sheets,
            wanted,
            done: 0,
            solving: None,
            lines: Vec::new(),
        }
    }

    /// The nodes across and up.
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    /// Whether every node is evaluated.
    pub fn is_done(&self) -> bool {
        self.done == self.size[0] * self.size[1]
    }

    /// Evaluates the next `nodes` nodes, row by row; on `pool`'s workers, where there is one, a row's worth each.
    pub fn advance(&mut self, source: &dyn Source, nodes: usize, pool: Option<&Pool>) {
        let all = self.size[0] * self.size[1];
        let (start, end) = (self.done, self.done + nodes.min(all - self.done));
        let runs: Vec<Run> = match pool {
            Some(pool) => {
                let w = self.size[0];
                let run = |k: usize| self.run(source, start + k * w..end.min(start + (k + 1) * w));
                pool.map((end - start).div_ceil(w), |k| {
                    Ok::<_, core::convert::Infallible>(run(k))
                })
                .unwrap_or_else(|e| match e {})
            }
            None => vec![self.run(source, start..end)],
        };
        for (k, run) in runs.into_iter().enumerate() {
            for (sheet, (values, angles)) in self.sheets.iter_mut().zip(run) {
                // The whole grid's room at once: a list that grows copies megabytes in the middle of a frame.
                if start == 0 && k == 0 && !values.is_empty() {
                    sheet.grid.values.reserve_exact(all);
                    sheet
                        .angles
                        .reserve_exact(all * (angles.len() / values.len()));
                }
                for v in values.iter().flatten() {
                    let [lo, hi] = sheet.range.unwrap_or([*v; 2]);
                    sheet.range = Some([lo.min(*v), hi.max(*v)]);
                }
                sheet.grid.values.extend(values);
                sheet.angles.extend(angles);
            }
        }
        self.done = end;
    }

    fn run(&self, source: &dyn Source, nodes: core::ops::Range<usize>) -> Run {
        let mut out: Run = vec![(Vec::with_capacity(nodes.len()), Vec::new()); self.sheets.len()];
        let mut vars = [f64::NAN; VARIABLES];
        for n in nodes {
            let at = point(
                self.size,
                [(n % self.size[0]) as f64, (n / self.size[0]) as f64],
            );
            if !source.read(at, &self.wanted, &mut vars) {
                vars.fill(f64::NAN);
            }
            for (sheet, (values, angles)) in self.sheets.iter().zip(&mut out) {
                values.push(sheet.expr.as_ref().and_then(|e| e.eval(&vars)));
                if let Some(e) = &sheet.expr {
                    e.angles(&vars, &|i| source.jumps(i), angles);
                }
            }
        }
        out
    }

    /// Finds the sets' lines, once every node is done, while `more` says so; whether every set has its lines. Call it
    /// again to go on from where it stopped. `held[k]` is set `k`'s held range ([`render::lines::contour::level_range`]).
    ///
    /// `more` is asked after some work, never before it, so every call gets on. Don't ask first: a caller whose time is
    /// always up would never finish. It is asked every row and every cell a line is in, so a call outlasts it by one
    /// cell's solves or the joining of one level. On `pool`'s workers, a level each, a set that is stopped starts over.
    pub fn solve(
        &mut self,
        source: &dyn Source,
        sets: &[ContourSet],
        held: &mut [Option<[f64; 2]>],
        pool: Option<&Pool>,
        more: &(dyn Fn() -> bool + Sync),
    ) -> bool {
        assert!(self.is_done(), "a grid with nodes left");
        while self.lines.len() < self.sheets.len() {
            let k = self.lines.len();
            let sheet = &self.sheets[k];
            let Some(expr) = &sheet.expr else {
                self.lines.push(SetLines::default());
                continue;
            };
            if self.solving.is_none() {
                let Some(range) = sheet.range else {
                    self.lines.push(SetLines::default());
                    continue;
                };
                self.solving = Some(Solving {
                    range,
                    levels: set_levels(&sets[k], &sheet.grid, range, &mut held[k]),
                    level: 0,
                    tracer: Tracer::default(),
                    lines: Vec::new(),
                });
            }
            let solving = self.solving.as_mut().expect("the set in hand");
            let at = Solver {
                source,
                expr,
                sheet,
                wanted: &self.wanted,
            };
            match pool {
                Some(pool) => {
                    let levels = &solving.levels;
                    let per_level = pool
                        .map(levels.len(), |i| {
                            let mut tracer = Tracer::default();
                            let done = more() && at.advance(&mut tracer, levels[i], more);
                            Ok::<_, core::convert::Infallible>(
                                done.then(|| at.join(tracer, levels[i])),
                            )
                        })
                        .unwrap_or_else(|e| match e {});
                    let Some(lines) = per_level.into_iter().collect::<Option<Vec<_>>>() else {
                        return false;
                    };
                    solving.lines = lines.into_iter().flatten().collect();
                }
                None => {
                    while let Some(&level) = solving.levels.get(solving.level) {
                        if !at.advance(&mut solving.tracer, level, more) {
                            return false;
                        }
                        let tracer = core::mem::take(&mut solving.tracer);
                        solving.lines.extend(at.join(tracer, level));
                        solving.level += 1;
                        if !more() {
                            return false;
                        }
                    }
                }
            }
            let done = self.solving.take().expect("the set in hand");
            self.lines.push(SetLines {
                range: Some(done.range),
                levels: done.levels,
                lines: done.lines,
            });
        }
        true
    }

    /// Each set's lines, once [`Evaluation::solve`] has them all.
    pub fn into_lines(self) -> Vec<SetLines> {
        assert_eq!(
            self.lines.len(),
            self.sheets.len(),
            "a set without its lines"
        );
        self.lines
    }

    /// Each set's lines, once every node is done: [`Evaluation::solve`] all at once.
    pub fn finish(
        mut self,
        source: &dyn Source,
        sets: &[ContourSet],
        held: &mut [Option<[f64; 2]>],
        pool: Option<&Pool>,
    ) -> Vec<SetLines> {
        self.solve(source, sets, held, pool, &|| true);
        self.into_lines()
    }
}

/// The set whose lines are being found: those of the levels before `level`, and that level's part done.
#[derive(Debug)]
struct Solving {
    range: [f64; 2],
    levels: Vec<f64>,
    level: usize,
    tracer: Tracer,
    lines: Vec<Line>,
}

/// What a set's lines are solved on.
struct Solver<'a> {
    source: &'a dyn Source,
    expr: &'a Expr,
    sheet: &'a Sheet,
    wanted: &'a Wanted,
}

impl Solver<'_> {
    /// Whether an angle's seam runs through the cell `(i, j)`.
    fn cut(&self, i: usize, j: usize) -> bool {
        let Grid { size, values } = &self.sheet.grid;
        let per = self.sheet.angles.len() / values.len();
        let angle = |i: usize, j: usize, k: usize| self.sheet.angles[(j * size[0] + i) * per + k];
        (0..per).any(|k| {
            let c = [
                angle(i, j, k),
                angle(i + 1, j, k),
                angle(i, j + 1, k),
                angle(i + 1, j + 1, k),
            ];
            let hi = c.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let lo = c.iter().copied().fold(f64::INFINITY, f64::min);
            hi - lo > core::f64::consts::PI
        })
    }

    fn advance(&self, tracer: &mut Tracer, level: f64, more: &dyn Fn() -> bool) -> bool {
        let value = |p: Pt| {
            let mut vars = [f64::NAN; VARIABLES];
            self.source
                .read(point(self.sheet.grid.size, p), self.wanted, &mut vars)
                .then(|| self.expr.eval(&vars))
                .flatten()
        };
        let cut = |i: usize, j: usize| self.cut(i, j);
        let value = Value {
            at: &value,
            steps: self.expr.compares(),
        };
        tracer.advance(&self.sheet.grid, level, &cut, Some(value), more)
    }

    fn join(&self, tracer: Tracer, level: f64) -> Vec<Line> {
        let size = self.sheet.grid.size;
        tracer
            .join()
            .into_iter()
            .map(|(points, closed)| Line {
                level,
                points: points.into_iter().map(|p| point(size, p)).collect(),
                closed,
            })
            .collect()
    }
}

/// The lines of `sets` over a grid of `size` nodes, all at once.
pub fn lines(
    source: &dyn Source,
    sets: &[ContourSet],
    size: [usize; 2],
    held: &mut [Option<[f64; 2]>],
    pool: Option<&Pool>,
) -> Vec<SetLines> {
    let mut evaluation = Evaluation::new(sets, size);
    evaluation.advance(source, usize::MAX, pool);
    evaluation.finish(source, sets, held, pool)
}

/// The lines of `set` on a blend frame: one list for each of [`BlendSource::passes`], with its share of opacity.
/// `held` is the held range of the whole frame's pass or end `A`'s, then end `B`'s.
pub fn blend_lines<L: Leaves + Sync>(
    blend: &Blend,
    leaves: &L,
    set: &ContourSet,
    size: [usize; 2],
    held: &mut [Option<[f64; 2]>; 2],
    pool: Option<&Pool>,
) -> Vec<(f64, SetLines)> {
    let Ok(expr) = parse(&set.expr) else {
        return Vec::new();
    };
    BlendSource::passes(blend, leaves, &expr)
        .into_iter()
        .map(|(source, share)| {
            let b = source
                .end
                .as_ref()
                .is_some_and(|(view, _)| core::ptr::eq(*view, &blend.b));
            let held = &mut held[usize::from(b)..][..1];
            let sets = core::slice::from_ref(set);
            let mut drawn = lines(&source, sets, size, held, pool);
            (share, drawn.remove(0))
        })
        .collect()
}

#[cfg(test)]
mod tests;
