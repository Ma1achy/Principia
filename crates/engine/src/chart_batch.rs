//! The CPU batch's numerical solves (design `principia_chart_composition.md` § 7.2, § 7.3): a pair of axes with no
//! closed inverse is inverted per pixel in f64, by Newton from a fixed list of starts, and each sample carries its
//! branch, its convergence and a tag. One core serves both a registered numerical pair ([`area_perimeter_pair`]) and the
//! general solve of a typed combination ([`spec_forward`]); they differ in what they are labelled, not in how they solve.
//!
//! **A pixel's answer is a function of the pixel.** Quads resolve in any order, so no start, tie-break or seed reads a
//! neighbour: [`solve_pixel`] takes the target and nothing else, and the same pixels in any order give the same bits.
//! Only [`mark_seams`] reads neighbours, and only to report: it never changes a root.
//!
//! **The rule** ([`Rule`]): every start is run to the end; the roots that converge, wrapped to their period and kept in
//! the rule's half, are the candidates; the chosen one is the nearest to the slice centre, and within `tie` of a tie the
//! one on the branch with the lower word. Don't take "the first start that converges": which start wins then changes
//! across Newton's basin boundaries, a seam of the solver and not of the chart, and the branch would record noise.
//!
//! **The branch** is the sign of the map's determinant at the root (0 positive, 1 negative): intrinsic to the root, so it
//! reads the same whichever start found it. A fold of the map is where the determinant changes sign, so it is where the
//! branch changes; the rule's own flip (the equidistant curve) is a seam too. [`mark_seams`] marks a pixel whose branch
//! differs from a 4-neighbour's. The determinant is from central differences, which near a fold are noise, so a root
//! whose `JᵀJ` is ill-conditioned is tagged [`Cause::Degenerate`] and never given a branch.
//!
//! **Failures are tagged and kept.** A pixel with no root, an ill-conditioned one, a non-finite one or a root whose
//! round trip `F(inverse(x))` misses `x` by more than the tolerance has `ic: None` and a [`Cause`]: present in the
//! batch, never dropped, and blank to the viewer.
//!
//! The plan is unclear here; chose the slopes as central differences of `F` (the solver's Newton step needs only an
//! approximate Jacobian, and a root is judged by its residual), to be replaced by the exact slopes where they exist.
//! The plan is unclear here; chose a joint 2-to-2 solve over two latent coordinates for the general solve too, the
//! expression's axis against the chart's other axis, since a chart is a pair of axes; a sector of four coordinates
//! solves over its first two.

use kernel::chart::lock_solve::{
    central_difference, solve, Criterion, Damping, Failure, Map, Spec, Status, Target,
};
use kernel::decode::{decode, Ic, Latent as Controls};
use kernel::encode::encode;
use kernel::generated::links::Defaults;

use crate::chart_authoring::registry::{Registry, RowError};
use crate::chart_authoring::validate::{AxisInverse, ValidatedSpec};
use crate::contract::sim_config::{Latent, SimConfig};
use crate::field::{Cancel, Cpu, Field, FieldBackend, FieldError, IcSource, Marcher, Stored};
use kernel::decode::degenerate::Degenerate;
use kernel::stage::decode::DecodeOut;

/// A pair's forward: the two axis values of a state, `None` where either is not finite or undefined.
pub type Forward<'a> = dyn Fn(&Ic<f64>) -> Option<[f64; 2]> + 'a;

/// The word of a pixel with no branch (a failure).
pub const NO_BRANCH: u32 = u32::MAX;

/// The branch rule of a solve (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// The rule in words, as the label shows it.
    pub text: &'static str,
    /// The chart point the chosen root is nearest to: the slice's centre.
    pub centre: [f64; 2],
    /// Two roots whose distances to the centre differ by at most this are tied: the lower branch word wins.
    pub tie: f64,
    /// A coordinate's period, 0 for none: a root is wrapped into `(−period/2, period/2]` before it is judged.
    pub period: [f64; 2],
    /// A coordinate whose cosine must be positive at a root, the other half being its mirror image's.
    pub right_half: Option<usize>,
}

/// Why a pixel has no written sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// No start reached a root: the target is off the map's image.
    NoRoot,
    /// The best root's `JᵀJ` is ill-conditioned: the map is singular there and the branch unreadable.
    Degenerate,
    /// The map or its slopes are not finite at the chosen root.
    NonFinite,
    /// `F(inverse(x))` misses `x` by more than the tolerance.
    RoundTrip,
}

/// A sample's tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// A root was written.
    Solved,
    /// None was, and why.
    Failed(Cause),
}

/// A pixel's record: the sample, its branch and its convergence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    /// The axis values asked for.
    pub target: [f64; 2],
    /// The tag.
    pub tag: Tag,
    /// The chosen root, in the two latent coordinates solved for, wrapped.
    pub x: Option<[f64; 2]>,
    /// The written state.
    pub ic: Option<Ic<f64>>,
    /// The branch: the sign of the determinant at the root (0 positive, 1 negative), else [`NO_BRANCH`].
    pub branch: u32,
    /// How many distinct roots were candidates.
    pub candidates: u32,
    /// The chosen root's accepted steps (or the best start's, on a failure).
    pub iterations: u32,
    /// The chosen root's `‖F(x) − target‖` (or the best start's).
    pub residual: f64,
    /// `F(inverse(x)) − x`, the largest component over `max(1, |x|)`, in units of `f64::EPSILON`.
    pub round_trip: f64,
    /// Whether a 4-neighbour is on another branch ([`mark_seams`]).
    pub seam: bool,
}

/// What is solved: the map from two latent coordinates to two axis values, its rule and its settings.
pub struct Problem<'a> {
    /// The pair's forward.
    pub forward: &'a Forward<'a>,
    /// The slice: the eight controls, the two solved for overwritten.
    pub slice: Latent,
    /// The two coordinates solved for.
    pub coords: [usize; 2],
    /// The fixed starts, in order.
    pub starts: &'a [[f64; 2]],
    /// The branch rule.
    pub rule: Rule,
    /// The round-trip tolerance, in `f64::EPSILON`.
    pub round_trip_eps: f64,
    /// The central-difference step of the slopes.
    pub step: f64,
}

/// The solver's settings: a root is a point with `‖F − target‖` at or below the residual tolerance, which is tighter
/// than the round-trip check made after, so a root the solver accepts is not then refused by the check.
pub fn spec() -> Spec<f64> {
    Spec::new(
        200,
        1e-13,
        1e-9,
        1e-12,
        Damping {
            initial: 1e-3,
            increase: 10.0,
            decrease: 0.1,
            ceiling: 1e12,
        },
    )
}

/// The state at coordinates `x`: the slice's other controls held.
fn state(p: &Problem, x: [f64; 2]) -> Option<Ic<f64>> {
    let mut z = p.slice;
    z[p.coords[0]] = x[0];
    z[p.coords[1]] = x[1];
    let ic = decode::<Defaults, f64>(&Controls::new(z)).ic;
    let finite =
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .all(|v| v.is_finite());
    finite.then_some(ic)
}

fn value(p: &Problem, x: [f64; 2]) -> Option<[f64; 2]> {
    let v = (p.forward)(&state(p, x)?)?;
    (v[0].is_finite() && v[1].is_finite()).then_some(v)
}

struct Chart<'a, 'b>(&'a Problem<'b>);

impl Map<f64, 2> for Chart<'_, '_> {
    fn value(&self, x: [f64; 2]) -> Option<[f64; 2]> {
        value(self.0, x)
    }

    fn jacobian(&self, x: [f64; 2]) -> Option<[[f64; 2]; 2]> {
        central_difference(|q| value(self.0, q), x, self.0.step)
    }
}

/// `x` wrapped into `(−period/2, period/2]`.
fn wrap(x: f64, period: f64) -> f64 {
    if period > 0.0 {
        let w = x - period * ((x / period) + 0.5).floor();
        if w <= -0.5 * period {
            w + period
        } else {
            w
        }
    } else {
        x
    }
}

/// The branch word at `x`: the sign of the determinant.
fn branch_at(p: &Problem, x: [f64; 2]) -> Option<u32> {
    let j = Chart(p).jacobian(x)?;
    let det = j[0][0] * j[1][1] - j[1][0] * j[0][1];
    det.is_finite().then_some(u32::from(det < 0.0))
}

struct Candidate {
    x: [f64; 2],
    branch: u32,
    iterations: u32,
    residual: f64,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (du, dv) = (a[0] - b[0], a[1] - b[1]);
    (du * du + dv * dv).sqrt()
}

/// Whether `x` is in the rule's half: a coordinate's cosine positive, read from the wrapped value.
fn in_half(rule: &Rule, x: [f64; 2]) -> bool {
    match rule.right_half {
        // cos x > 0 for a period of 2π is |x| < π/2, a quarter period.
        Some(axis) => rule.period[axis] > 0.0 && x[axis].abs() * 4.0 < rule.period[axis],
        None => true,
    }
}

/// The pixel whose axis values are `target`, solved from the problem's fixed starts (the module's note).
pub fn solve_pixel(p: &Problem, target: [f64; 2]) -> Record {
    let spec = spec();
    let t = Target {
        value: target,
        weight: [1.0, 1.0],
    };
    let map = Chart(p);
    let mut roots: Vec<Candidate> = Vec::new();
    let mut degenerate = false;
    let mut best_miss: Option<(u32, f64)> = None;
    for seed in p.starts {
        let r = solve(&map, &t, *seed, &spec);
        match r.status {
            Status::Converged(Criterion::OnImage) => {
                let x = [
                    wrap(r.x[0], p.rule.period[0]),
                    wrap(r.x[1], p.rule.period[1]),
                ];
                if !in_half(&p.rule, x) || roots.iter().any(|c| dist(c.x, x) < 1e-6) {
                    continue;
                }
                // The wrapped point is a root only if the map really has that period there.
                let Some(v) = value(p, x) else { continue };
                if dist(v, target) > 1e3 * spec.residual_tolerance {
                    continue;
                }
                let Some(branch) = branch_at(p, x) else {
                    continue;
                };
                roots.push(Candidate {
                    x,
                    branch,
                    iterations: r.iterations,
                    residual: r.residual,
                });
            }
            // A singular point of the map that is a root; off the image the same stall is a miss.
            Status::Failed(Failure::IllConditioned) if r.residual <= spec.residual_tolerance => {
                degenerate = true
            }
            _ => {
                if best_miss.is_none_or(|(_, res)| r.residual < res) {
                    best_miss = Some((r.iterations, r.residual));
                }
            }
        }
    }
    let failed = |cause, candidates, iterations, residual| Record {
        target,
        tag: Tag::Failed(cause),
        x: None,
        ic: None,
        branch: NO_BRANCH,
        candidates,
        iterations,
        residual,
        round_trip: f64::NAN,
        seam: false,
    };
    let miss = best_miss.unwrap_or((0, f64::NAN));
    let Some(first) = roots.first() else {
        let cause = if degenerate {
            Cause::Degenerate
        } else {
            Cause::NoRoot
        };
        return failed(cause, 0, miss.0, miss.1);
    };
    let mut best = first;
    for c in &roots[1..] {
        let (dc, db) = (dist(c.x, p.rule.centre), dist(best.x, p.rule.centre));
        if dc < db - p.rule.tie || ((dc - db).abs() <= p.rule.tie && c.branch < best.branch) {
            best = c;
        }
    }
    let n = roots.len() as u32;
    let Some(ic) = state(p, best.x) else {
        return failed(Cause::NonFinite, n, best.iterations, best.residual);
    };
    let Some(v) = (p.forward)(&ic) else {
        return failed(Cause::NonFinite, n, best.iterations, best.residual);
    };
    let miss = (0..2)
        .map(|i| (v[i] - target[i]).abs() / target[i].abs().max(1.0))
        .fold(0.0, f64::max)
        / f64::EPSILON;
    if miss.is_nan() || miss > p.round_trip_eps {
        return failed(Cause::RoundTrip, n, best.iterations, best.residual);
    }
    Record {
        target,
        tag: Tag::Solved,
        x: Some(best.x),
        ic: Some(ic),
        branch: best.branch,
        candidates: n,
        iterations: best.iterations,
        residual: best.residual,
        round_trip: miss,
        seam: false,
    }
}

/// A grid of pixels over a window of axis values: pixel `(i, j)` at the centre of its cell.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// The window's low corner.
    pub lo: [f64; 2],
    /// The window's high corner.
    pub hi: [f64; 2],
}

impl Grid {
    /// Pixel `index`'s axis values, row-major.
    pub fn target(&self, index: usize) -> [f64; 2] {
        let (i, j) = ((index % self.width) as f64, (index / self.width) as f64);
        [
            self.lo[0] + (self.hi[0] - self.lo[0]) * (i + 0.5) / self.width as f64,
            self.lo[1] + (self.hi[1] - self.lo[1]) * (j + 0.5) / self.height as f64,
        ]
    }
}

/// Every pixel of `grid` solved, each by itself, then the seams marked.
pub fn solve_grid(p: &Problem, grid: &Grid) -> Vec<Record> {
    let mut out: Vec<Record> = (0..grid.width * grid.height)
        .map(|k| solve_pixel(p, grid.target(k)))
        .collect();
    mark_seams(&mut out, grid.width);
    out
}

/// Marks a record `seam` where a 4-neighbour is solved on another branch; returns how many it marked. The pass only
/// reports: no root is read from or changed by it.
pub fn mark_seams(records: &mut [Record], width: usize) -> usize {
    let on_branch = |r: &Record| (r.tag == Tag::Solved).then_some(r.branch);
    let marks: Vec<bool> = (0..records.len())
        .map(|k| {
            let Some(b) = on_branch(&records[k]) else {
                return false;
            };
            let (i, j) = (k % width, k / width);
            let mut near = Vec::with_capacity(4);
            if i > 0 {
                near.push(k - 1);
            }
            if i + 1 < width {
                near.push(k + 1);
            }
            if j > 0 {
                near.push(k - width);
            }
            if k + width < records.len() {
                near.push(k + width);
            }
            near.iter()
                .any(|&n| on_branch(&records[n]).is_some_and(|nb| nb != b))
        })
        .collect();
    for (r, m) in records.iter_mut().zip(&marks) {
        r.seam = *m;
    }
    marks.iter().filter(|&&m| m).count()
}

// ── Registered pairs ──────────────────────────────────────────────────────────────────────────────────────────────

/// A registered pair with a joint numerical inverse: its forward, the coordinates it solves for and its rule. A pair is
/// refused by [`check_pair`] with no rule, since a solve with no recorded rule has no branch to report.
#[derive(Clone, Copy, Debug)]
pub struct NumericalPair {
    /// The pair, as an axis shows it.
    pub name: &'static str,
    /// What it solves for.
    pub solves_for: &'static str,
    /// The coordinates solved for.
    pub coords: [usize; 2],
    /// Its forward.
    pub forward: fn(&Ic<f64>) -> Option<[f64; 2]>,
    /// Its starts, fixed.
    pub starts: &'static [[f64; 2]],
    /// Its rule.
    pub rule: Option<Rule>,
}

/// A triangle's `(area, perimeter)`: two triangles share a pair, so the inverse has branches.
fn area_perimeter(ic: &Ic<f64>) -> Option<[f64; 2]> {
    let side = |a: usize, b: usize| {
        let (dx, dy) = (ic.r[a][0] - ic.r[b][0], ic.r[a][1] - ic.r[b][1]);
        (dx * dx + dy * dy).sqrt()
    };
    let cross = (ic.r[1][0] - ic.r[0][0]) * (ic.r[2][1] - ic.r[0][1])
        - (ic.r[2][0] - ic.r[0][0]) * (ic.r[1][1] - ic.r[0][1]);
    Some([0.5 * cross.abs(), side(0, 1) + side(1, 2) + side(2, 0)])
}

/// The rule's text.
pub const AREA_PERIMETER_RULE: &str = "of the roots in z_β ∈ (−π/2, π/2) (the mirror image z_β → π − z_β has the same \
     area and perimeter), the nearest to the slice centre; within a tie, the positive-determinant sheet";

/// The configuration block's `(area, perimeter)`: `z_α` and `z_β` solved for, the other controls held. `z_β` has
/// period 2π and the map has the mirror `z_β → π − z_β`, so four roots share a pair in a period, two of each sheet.
/// The starts are `z_α` in five steps by `z_β` in the right half, fixed and in order. A function, not a `const`: these
/// are the solver's own parameters, not constants of the register.
pub fn area_perimeter_pair() -> NumericalPair {
    NumericalPair {
        name: "(area, perimeter)",
        solves_for: "the configuration block (z_α, z_β)",
        coords: [0, 1],
        forward: area_perimeter,
        starts: &[
            [-1.5, -1.0],
            [-1.5, 0.0],
            [-1.5, 1.0],
            [-0.75, -1.0],
            [-0.75, 0.0],
            [-0.75, 1.0],
            [0.0, -1.0],
            [0.0, 0.0],
            [0.0, 1.0],
            [0.75, -1.0],
            [0.75, 0.0],
            [0.75, 1.0],
            [1.5, -1.0],
            [1.5, 0.0],
            [1.5, 1.0],
        ],
        rule: Some(Rule {
            text: AREA_PERIMETER_RULE,
            centre: [0.0, 0.0],
            tie: 1e-9,
            period: [0.0, std::f64::consts::TAU],
            right_half: Some(1),
        }),
    }
}

/// The registered numerical pairs.
pub fn numerical_pairs() -> [NumericalPair; 1] {
    [area_perimeter_pair()]
}

/// A pair's declarations checked: a rule with its text, and starts.
pub fn check_pair(pair: &NumericalPair) -> Result<(), RowError> {
    let fail = |why| {
        Err(RowError {
            row: pair.name,
            why,
        })
    };
    match pair.rule {
        None => fail("a numerical pair has a branch rule"),
        Some(r) if r.text.is_empty() => fail("a numerical pair's rule is stated"),
        Some(_) if pair.starts.is_empty() => fail("a numerical pair has starts"),
        Some(_) => Ok(()),
    }
}

impl NumericalPair {
    /// The problem this pair poses at `slice`, its forward through `forward` (the pair's own, or a control's).
    pub fn problem<'a>(self, forward: &'a Forward<'a>, slice: Latent) -> Option<Problem<'a>> {
        Some(Problem {
            forward,
            slice,
            coords: self.coords,
            starts: self.starts,
            rule: self.rule?,
            round_trip_eps: round_trip_eps(),
            step: 1e-6,
        })
    }
}

/// The round-trip tolerance of a numerical pair at f64, in `f64::EPSILON` (proposed; `numerical_branch_seam_tolerance`
/// measures it).
pub fn round_trip_eps() -> f64 {
    1024.0
}

// ── The general solve ─────────────────────────────────────────────────────────────────────────────────────────────

/// A validated chart's forward, axis by axis: a typed combination through the registry's rows, a registered row
/// through its forward, a latent direction through the controls. `None` where an axis is a row with no forward.
pub fn spec_forward<'a>(
    registry: &'a Registry,
    spec: &'a ValidatedSpec,
) -> Option<impl Fn(&Ic<f64>) -> Option<[f64; 2]> + 'a> {
    for a in spec.axes() {
        if let AxisInverse::Registered { row, .. } = a {
            registry.row(row)?.forward?;
        }
    }
    Some(move |ic: &Ic<f64>| {
        let axis = |a: &AxisInverse| match a {
            AxisInverse::General(g) => g.expression.eval(registry, ic),
            AxisInverse::Registered { row, .. } => Some((registry.row(row)?.forward?)(ic)),
            AxisInverse::Latent(q) => {
                let z = encode::<Defaults, f64>(ic).z.z;
                Some(z.iter().zip(q).map(|(a, b)| a * b).sum())
            }
        };
        let [h, v] = spec.axes();
        Some([axis(h)?, axis(v)?])
    })
}

/// The two coordinates a validated chart's general solve is over: the typed axis's sector's first two.
pub fn general_coords(spec: &ValidatedSpec) -> Option<[usize; 2]> {
    spec.axes().iter().find_map(|a| match a {
        AxisInverse::General(g) => Some([*g.solves_for.first()?, *g.solves_for.get(1)?]),
        _ => None,
    })
}

/// A latent coordinate's period: `z_β` is an angle, the rest are not periodic.
pub fn coordinate_period(k: usize) -> f64 {
    if k == 1 {
        std::f64::consts::TAU
    } else {
        0.0
    }
}

/// The general solve's rule over `coords` at `slice`: the nearest root to the slice's own values of them, a tie within
/// `1e-9` to the positive-determinant sheet, no half removed.
pub fn general_rule(slice: &Latent, coords: [usize; 2]) -> Rule {
    Rule {
        text: crate::chart_authoring::validate::GENERAL_BRANCH,
        centre: [slice[coords[0]], slice[coords[1]]],
        tie: 1e-9,
        period: [coordinate_period(coords[0]), coordinate_period(coords[1])],
        right_half: None,
    }
}

// ── The field of a CPU batch chart ────────────────────────────────────────────────────────────────────────────────

/// A numerical chart as the field draws it: the pair, the slice its other controls are held at, and the axis window
/// `[0, 1]²` of the plane maps onto.
#[derive(Clone, Copy, Debug)]
pub struct BatchChart {
    /// The pair whose inverse is solved per pixel.
    pub pair: NumericalPair,
    /// The eight controls; the two the pair solves for are overwritten.
    pub slice: Latent,
    /// The axis values of the plane point `(0, 0)`.
    pub lo: [f64; 2],
    /// The axis values of the plane point `(1, 1)`.
    pub hi: [f64; 2],
}

impl BatchChart {
    /// The axis values of the plane point `uv`.
    pub fn target(&self, uv: [f64; 2]) -> [f64; 2] {
        [
            self.lo[0] + (self.hi[0] - self.lo[0]) * uv[0],
            self.lo[1] + (self.hi[1] - self.lo[1]) * uv[1],
        ]
    }

    pub(crate) fn solve(&self, uv: [f64; 2]) -> Option<Record> {
        let forward = self.pair.forward;
        let f: &Forward = &forward;
        let p = self.pair.problem(f, self.slice)?;
        Some(solve_pixel(&p, self.target(uv)))
    }

    /// A pixel's start as the march takes it. A pixel with no root has no start: it reads as a decode failure, the
    /// kernel's label for a target the chart cannot realise, and keeps its tag in the batch's records.
    fn start(&self, rec: &Record) -> DecodeOut<f64> {
        let mut z = self.slice;
        let x = rec.x.filter(|_| rec.tag == Tag::Solved);
        if let Some(x) = x {
            z[self.pair.coords[0]] = x[0];
            z[self.pair.coords[1]] = x[1];
        }
        let d = decode::<Defaults, f64>(&Controls::new(z));
        DecodeOut {
            ic: d.ic,
            descriptor: d.descriptor,
            degenerate: x.map_or(Some(Degenerate::InvariantInfeasible), |_| d.degenerate),
        }
    }
}

/// A CPU batch chart's field: each pixel's outcome, and the batch's record of how its start was found.
#[derive(Clone, Debug)]
pub struct BatchField {
    /// The outcome of each pixel, marched from the solved start.
    pub field: Field,
    /// Each pixel's solve: its branch, tag and seam mark.
    pub solved: Vec<Record>,
    /// Each pixel's stored record: the descriptor of its start and its march's end.
    pub stored: Vec<crate::field::record::Record>,
    /// What the records' read side needs.
    pub read: kernel::payload::ReadParams,
    /// The march's uniforms ([`Stored::echo`]).
    pub echo: Option<std::sync::Arc<crate::uniform_echo::Echo>>,
}

/// The field of `chart` over `sim.chart.window`, `size` pixels: every pixel solved on the pool (a pixel's answer is a
/// function of the pixel), the seams marked, and each start marched through the field's one march. Nothing past the
/// start differs from the latent chart's field, so a GPU backend takes the same starts as a buffer and marches them.
pub fn field(
    sim: &SimConfig,
    chart: &BatchChart,
    size: [usize; 2],
) -> Result<BatchField, FieldError> {
    Ok(field_until(sim, chart, size, None)?.expect("a job with no cancel flag is never cancelled"))
}

/// [`field`], `None` where `cancel` was set before every pixel was marched.
pub fn field_until(
    sim: &SimConfig,
    chart: &BatchChart,
    size: [usize; 2],
    cancel: Option<&Cancel>,
) -> Result<Option<BatchField>, FieldError> {
    field_at(sim, chart, size, None, cancel)
}

/// [`field_until`] with every sample marched to landing `landing` ([`Marcher::at_landing`]), `None` the horizon's.
pub fn field_at(
    sim: &SimConfig,
    chart: &BatchChart,
    size: [usize; 2],
    landing: Option<u32>,
    cancel: Option<&Cancel>,
) -> Result<Option<BatchField>, FieldError> {
    let pool = crate::pool::shared().map_err(|e| FieldError::Pool(e.0))?;
    let quad = crate::first_slice::Quad {
        chart: crate::field::latent(sim),
        window: sim.chart.window,
        size,
    };
    let n = size[0] * size[1];
    let mut solved = pool.map(n, |i| -> Result<Record, FieldError> {
        let uv = crate::field::ensemble::point(&quad, i, 0);
        chart
            .solve(uv)
            .ok_or_else(|| FieldError::Pipeline("the pair has no rule".to_owned()))
    })?;
    mark_seams(&mut solved, size[0]);
    let starts: Vec<DecodeOut<f64>> = solved.iter().map(|r| chart.start(r)).collect();
    let chart = *chart;
    let source: IcSource = std::sync::Arc::new(move |i, copy, uv| {
        if copy == 0 {
            starts[i]
        } else {
            let rec = chart.solve(uv).expect("the pair has a rule");
            chart.start(&rec)
        }
    });
    let marcher = Marcher::with_source(sim, size, false, source)?.at_landing(landing)?;
    let echo = Some(marcher.echo(marcher.top()));
    let Some((outcomes, stored, read)) = Cpu.copies_with(pool, marcher, 0, cancel)? else {
        return Ok(None);
    };
    Ok(Some(BatchField {
        field: Field { size, outcomes },
        solved,
        stored,
        read,
        echo,
    }))
}

/// The field backend of one CPU batch chart: what the app's field service runs when it is started on this chart. The
/// chart is the backend's, as the sim key has no chart id yet; the plane's `[0, 1]²` is the chart's window.
#[derive(Clone, Copy, Debug)]
pub struct Backend(pub BatchChart);

impl Backend {
    /// The registered (area, perimeter) chart at its fixture slice and window.
    pub fn area_perimeter() -> Self {
        Backend(BatchChart {
            pair: area_perimeter_pair(),
            slice: area_perimeter_slice(),
            lo: area_perimeter_window()[0],
            hi: area_perimeter_window()[1],
        })
    }
}

/// The slice the (area, perimeter) chart is shown at: unequal masses `μ₁ = 0.3`, `μ₂ = −0.4`, the other controls 0,
/// the configuration at the origin, where the pair's map folds.
///
/// A function, not a `const`: these are the chart's own view, not constants of the register.
pub fn area_perimeter_slice() -> Latent {
    [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, -0.4]
}

/// The (area, perimeter) window the plane maps onto: `[lo, hi]`, the image of the slice's fold.
pub fn area_perimeter_window() -> [[f64; 2]; 2] {
    [[1.5, 9.8], [3.5, 11.2]]
}

impl FieldBackend for Backend {
    /// Never: the chart is the backend's, not the key's.
    fn skips_outside(&self, _: &SimConfig) -> bool {
        false
    }

    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Ok(field(sim, &self.0, size)?.field)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        let b = field(sim, &self.0, size)?;
        Ok(Stored {
            field: b.field,
            records: b.stored,
            read: b.read,
            steps: None,
            echo: b.echo,
        })
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.stored_at(sim, size, 0, None, cancel)
    }

    /// Copy 0 to landing `landing`; every other copy refused, as the trait's default refuses it.
    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        if copy != 0 {
            return Err(FieldError::NoCopies);
        }
        Ok(
            field_at(sim, &self.0, size, landing, Some(cancel))?.map(|b| Stored {
                field: b.field,
                records: b.stored,
                read: b.read,
                steps: None,
                echo: b.echo,
            }),
        )
    }
}
