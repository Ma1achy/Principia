//! What the Chart builder shows of a chart before it is applied: the share of a view the chart forbids, the admissible
//! region cell by cell, the boundary's constraints, what the slice holds fixed, and a small quick render. All of it is
//! CPU-side and reads the chart through `Chart::validate` and `Chart::decode`; nothing here is a second chart.
//!
//! **A draft is validated by the authoring layer first** ([`build`]): the axes become a `ChartSpec`, `validate_spec`
//! refuses what it refuses (parallel directions, one quantity twice, a warp an axis does not offer) and
//! `resolve_spec` names the chart the pair lowers to. A pair that lowers to a chart this module does not construct at
//! its default parameters is refused in words, never approximated.
//!
//! **Forbidden in view** ([`forbidden_grid`]): a uniform grid of cell centres over the view's window, each asked of
//! `validate(u, v)`. Anything but `Valid` counts: `Project`, `Clamp` and `Reject` all report a point outside the chart's
//! feasible region. The view the egui layer leaves is `[0,1]²`; the count past it, by each axis's extension type, is the
//! classifier's, which is not built here.
//!
//! **The quick render** ([`quick_render`]) is the prebake's uniform job at a small size: the chart's decode at each cell
//! centre of the view, `kernel::driver::march`'s march from the narrowed record at the horizon's validated loop
//! values, each cell's outcome class. A cell the chart forbids has none, and the job stops between cells when asked.

use kernel::chart::invariant::Invariant;
use kernel::chart::mixed::{Alpha, Quantity, ZMu1};
use kernel::chart::{admit_statistic, AxisMeta};
pub use kernel::chart::{Axis as ChartAxis, Statistic, StatisticRefused};
pub use kernel::chart::{Chart, Constraint, MassSimplex, ValidationResult};
use kernel::chart::{EuclidPlane, InvariantLE, Latent as LatentChart, Mixed};
use kernel::generated::links::Defaults;
use ledger::constants::{
    BURRAU_VIEW_HALF, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
    WINDOW_SQUARE_CENTRE,
};

use crate::chart_authoring::axis::AxisKind;
use crate::chart_authoring::descriptor::{Authored, ChartKind};
use crate::chart_authoring::lowering::{resolve_spec, Label, Lowering};
use crate::chart_authoring::one_d::OneD;
use crate::chart_authoring::registry::{AxisSpec, ChartSpec, Primitive, Registry};
pub use crate::chart_authoring::registry::{Constraints, Extension, PairMap, Warp};
use crate::chart_authoring::validate::{validate as validate_chart, validate_spec};
use crate::contract::sim_config::{Latent, Window, LATENT_DIM};
use crate::first_slice::{narrow, outcome, uniforms, HeggieRk4, Outcome};

/// How many cells of a grid a chart forbids, and the cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// The cells `validate` does not pass.
    pub forbidden: usize,
    /// All the cells.
    pub total: usize,
}

impl Count {
    /// The forbidden share, `0` for a grid of no cells.
    pub fn fraction(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.forbidden as f64 / self.total as f64
        }
    }
}

/// The chart point of cell `(x, y)` of a `size = [w, h]` grid over `window`: the window's point at the cell centre,
/// `y` up.
pub fn cell_point(window: &Window, size: [usize; 2], x: usize, y: usize) -> [f64; 2] {
    window.at(
        (x as f64 + 0.5) / size[0] as f64,
        (y as f64 + 0.5) / size[1] as f64,
    )
}

/// What `valid` says of each cell of a `size` grid over `window`, row by row from the bottom: `Some(constraint)` for a
/// cell it fails, `None` for a cell it passes.
pub fn forbidden_grid(
    window: &Window,
    size: [usize; 2],
    validate: impl Fn(f64, f64) -> ValidationResult,
) -> Vec<Option<Constraint>> {
    (0..size[0] * size[1])
        .map(|i| {
            let [u, v] = cell_point(window, size, i % size[0], i / size[0]);
            match validate(u, v) {
                ValidationResult::Valid => None,
                ValidationResult::Project { failed, .. }
                | ValidationResult::Clamp { failed, .. }
                | ValidationResult::Reject { failed } => Some(failed),
            }
        })
        .collect()
}

/// The count of a [`forbidden_grid`].
pub fn count(grid: &[Option<Constraint>]) -> Count {
    Count {
        forbidden: grid.iter().filter(|c| c.is_some()).count(),
        total: grid.len(),
    }
}

/// The constraints a grid's failures name, each once, in the order first met.
pub fn failed_constraints(grid: &[Option<Constraint>]) -> Vec<Constraint> {
    let mut seen = Vec::new();
    for c in grid.iter().flatten() {
        if !seen.contains(c) {
            seen.push(*c);
        }
    }
    seen
}

/// A constraint as the boundary reads (chart_reference §5.1's layers 2 and 3).
pub fn describe(constraint: Constraint) -> &'static str {
    match constraint {
        Constraint::LzEParabola => "|L_z| ≤ √(2I(E − U))",
        Constraint::KNonNegative => "K ≥ 0",
        Constraint::KAboveLzBound => "K ≥ L_z²/2I",
        Constraint::MassPositive => "mᵢ > 0",
        Constraint::MassSum => "Σmᵢ = 1",
        Constraint::MassBuffer => "mᵢ ≥ ε_m",
        Constraint::ShapeTheta => "θ ∈ [0, 2π)",
        Constraint::ShapePhi => "φ ∈ [0, π]",
        Constraint::BurrauNu => "0 < ν < 1",
        Constraint::AxisDomain => "each axis inside its domain",
        Constraint::BurrauTheta => "0 < θ < π/2",
        Constraint::Triangle => "each side ≤ the other two's sum",
        Constraint::DecodedMassPositive => "decoded masses > 0",
        Constraint::ComAtOrigin => "centre of mass at the origin",
        Constraint::MomentumZero => "total momentum 0",
    }
}

/// One axis of a draft.
#[derive(Clone, Debug, PartialEq)]
pub enum Axis {
    /// A latent direction `q`.
    Latent(Latent),
    /// A physical quantity by its registry name, over `range`.
    Physical {
        /// The registry row's name.
        quantity: String,
        /// The values the axis spans.
        range: [f64; 2],
    },
    /// A Burrau dimension: Euclid's `(m, n)`.
    Burrau {
        /// Euclid's `m`.
        m: u32,
        /// Euclid's `n`.
        n: u32,
    },
}

/// What a draft composes over its two axes (§ 2): each axis's warp and extension, then the pair map and the
/// constraints, hold `E` and hold `L_z`. Every field at its default is the plain chart of two axes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composition {
    /// Each axis's warp.
    pub warps: [Warp; 2],
    /// Each axis's extension; `None` for the row's natural one.
    pub extensions: [Option<Extension>; 2],
    /// The pair map.
    pub pair_map: PairMap,
    /// The constraints.
    pub constraints: Constraints,
    /// The axis that is annotation-only, for a 1D chart: one swept axis, the other's coordinate unread
    /// ([`crate::chart_authoring::one_d`]). `None` is the 2D chart.
    pub annotation: Option<ChartAxis>,
}

/// A chart under construction: its two axes, what is composed over them, and the slice centre `z₀` the other directions
/// are held at.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// The horizontal then the vertical axis.
    pub axes: [Axis; 2],
    /// The warps, extensions, holds, pair map and constraints.
    pub composition: Composition,
    /// The slice centre.
    pub z0: Latent,
}

impl Composition {
    /// Whether `other` composes the same, comparing numbers by their bits.
    fn same(&self, other: &Composition) -> bool {
        let warp = |a: &Warp, b: &Warp| match (a, b) {
            (Warp::Power(x), Warp::Power(y)) => x.to_bits() == y.to_bits(),
            _ => a == b,
        };
        let held = |a: Option<f64>, b: Option<f64>| a.map(f64::to_bits) == b.map(f64::to_bits);
        warp(&self.warps[0], &other.warps[0])
            && warp(&self.warps[1], &other.warps[1])
            && self.extensions == other.extensions
            && self.pair_map == other.pair_map
            && held(self.constraints.hold_e, other.constraints.hold_e)
            && held(self.constraints.hold_lz, other.constraints.hold_lz)
            && self.annotation == other.annotation
    }
}

impl Draft {
    /// Whether `other` is the same draft, comparing numbers by their bits. Don't use `==` to decide that a draft is
    /// unchanged: a NaN field is never equal to itself, so a caller keyed on `==` would treat a NaN draft as new on
    /// every frame.
    pub fn same(&self, other: &Draft) -> bool {
        let bits = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
        };
        let axis = |a: &Axis, b: &Axis| match (a, b) {
            (Axis::Latent(p), Axis::Latent(q)) => bits(p, q),
            (
                Axis::Physical {
                    quantity: qa,
                    range: ra,
                },
                Axis::Physical {
                    quantity: qb,
                    range: rb,
                },
            ) => qa == qb && bits(ra, rb),
            (Axis::Burrau { m: ma, n: na }, Axis::Burrau { m: mb, n: nb }) => ma == mb && na == nb,
            _ => false,
        };
        axis(&self.axes[0], &other.axes[0])
            && axis(&self.axes[1], &other.axes[1])
            && bits(&self.z0, &other.z0)
            && self.composition.same(&other.composition)
    }
}

/// The physical quantities an axis may be, by registry name, each with what its inverse holds fixed.
pub fn quantities() -> Vec<(&'static str, &'static str)> {
    Registry::standard()
        .rows()
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                Some(AxisKind::DerivedInBlock | AxisKind::CrossBlockInvariant)
            )
        })
        .map(|r| (r.name, r.holds))
        .collect()
}

/// Euclid's triple `(a, b, c) = (m² − n², 2mn, m² + n²)` at `(m, n)`: `Some` where it is primitive, which is
/// `m > n > 0`, `gcd(m, n) = 1`, `m − n` odd.
pub fn euclid_triple(m: u32, n: u32) -> Option<[u64; 3]> {
    kernel::burrau::euclid(m, n).map(|t| [t.a, t.b, t.c])
}

/// The kernel chart a draft builds.
enum Kernel {
    Latent(LatentChart<f64>),
    Mixed(Mixed<ZMu1, Alpha, f64>),
    InvariantLe(InvariantLE<f64>),
    Euclid(EuclidPlane<f64>),
}

/// Runs `$body` on the chart inside a [`Kernel`].
macro_rules! on_chart {
    ($kernel:expr, $c:ident => $body:expr) => {
        match $kernel {
            Kernel::Latent($c) => $body,
            Kernel::Mixed($c) => $body,
            Kernel::InvariantLe($c) => $body,
            Kernel::Euclid($c) => $body,
        }
    };
}

/// A chart built from a draft.
pub struct Built {
    kernel: Kernel,
    window: Window,
    /// The annotation-only axis of a 1D chart.
    annotation: Option<ChartAxis>,
    /// The latent dimensions neither axis writes.
    pub hidden: Vec<usize>,
    /// What the slice holds fixed, in words.
    pub held: Vec<String>,
    /// The conventions that pin the degrees of freedom the axes leave, in words.
    pub residual: Vec<String>,
    /// Whether the chart is the affine slice or maps through `Φ`.
    pub nonlinear: bool,
}

/// Runs `$body` on the chart a [`Built`] draws: the kernel chart, or the 1D chart over it.
macro_rules! on_drawn {
    ($built:expr, $c:ident => $body:expr) => {
        on_chart!(&$built.kernel, k => match $built.annotation {
            None => {
                let $c = k;
                $body
            }
            Some(annotation) => {
                // The plan is unclear here; chose the square's centre as the annotation coordinate's held value,
                // because on a latent twin it is the slice centre z₀ itself.
                let $c = &OneD {
                    twin: *k,
                    annotation,
                    held: square_centre()[0],
                };
                $body
            }
        })
    };
}

/// A chart's well-posedness, as the validator counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// The swept axes: 2, or 1 beside an annotation axis.
    pub swept: u32,
    /// The DOF the slice and conventions hold: 6, or 7.
    pub frozen: u32,
    /// Its label: `kernel::chart::family_label`'s.
    pub label: &'static str,
    /// Each axis's block-touch set and annotation flag, which the statistics guard reads.
    pub axes: [AxisMeta; 2],
}

impl Family {
    /// Whether the chart admits `statistic` (`kernel::chart::admit_statistic`): a 1D chart admits statistics per value
    /// along its swept axis only, never a 2D density claim.
    pub fn admit(&self, statistic: Statistic) -> Result<(), StatisticRefused> {
        admit_statistic(self.axes, statistic)
    }
}

impl Built {
    /// `Chart::validate` at the chart point `(u, v)`.
    pub fn validate(&self, u: f64, v: f64) -> ValidationResult {
        on_drawn!(self, c => c.validate(u, v))
    }

    /// The chart's decode at `(u, v)`, the annotation coordinate of a 1D chart unread.
    pub fn decode(&self, u: f64, v: f64) -> kernel::decode::Decoded<f64> {
        on_drawn!(self, c => c.decode::<Defaults, f64>(u, v))
    }

    /// The annotation-only axis of a 1D chart; `None` for a 2D chart.
    pub fn annotation(&self) -> Option<ChartAxis> {
        self.annotation
    }

    /// The well-posedness the validator finds of the chart drawn, or its refusal in words.
    pub fn family(&self) -> Result<Family, String> {
        on_drawn!(self, c => {
            let valid = validate_chart(*c, None).map_err(|r| r.to_string())?;
            Ok(Family {
                swept: valid.swept(),
                frozen: valid.frozen(),
                label: valid.label(),
                axes: valid.descriptor().axes.map(|a| a.meta()),
            })
        })
    }

    /// The grid of a 1D chart's strip, `n` samples along its swept axis and one across; `None` for a 2D chart.
    pub fn strip_size(&self, n: usize) -> Option<[usize; 2]> {
        match self.annotation? {
            ChartAxis::Vertical => Some([n, 1]),
            ChartAxis::Horizontal => Some([1, n]),
        }
    }

    /// The window the draft asks the view to open on: the whole square, or the neighbourhood of a Burrau `(m, n)`.
    pub fn window(&self) -> Window {
        self.window
    }

    /// The chart's name, as `kernel::chart::REGISTRY` lists it.
    pub fn name(&self) -> String {
        on_chart!(&self.kernel, c => c.name().to_owned())
    }
}

/// The unit vector along coordinate `k`.
fn unit_of(k: usize) -> Latent {
    let mut q = [0.0; LATENT_DIM];
    q[k] = 1.0;
    q
}

/// The draft's axis `k` as the authoring layer's, its warp and extension the composition's.
fn spec_axis(axis: &Axis, k: usize, composition: &Composition) -> AxisSpec {
    let mut spec = match axis {
        Axis::Latent(q) => AxisSpec::of(Primitive::Direction(*q)),
        Axis::Physical { quantity, .. } => AxisSpec::pick(quantity),
        Axis::Burrau { .. } => AxisSpec::pick(if k == 1 { "ν" } else { "m" }),
    };
    spec.warp = composition.warps[k];
    spec.extension = composition.extensions[k];
    spec
}

/// The authoring layer's chart of `draft`.
pub fn spec_of(draft: &Draft) -> ChartSpec {
    let c = &draft.composition;
    let mut spec = ChartSpec::new(
        spec_axis(&draft.axes[0], 0, c),
        spec_axis(&draft.axes[1], 1, c),
        draft.z0,
    );
    spec.pair_map = c.pair_map;
    spec.constraints = c.constraints;
    spec
}

/// The spec as the registered charts are matched against it. Only the registered `(z_μ1, α)` maps the range typed
/// linearly, so a linear warp on its `α` axis is the registered chart itself, and `Warp::Feasibility` is that chart
/// with the range kept to where `α` exists ([`reach`]). Don't match the registry on the spec as typed: any non-default
/// warp sends the pair to the CPU batch and the linear option could not be drawn. Don't rewrite any other pair: a
/// linear warp there is refused, and rewriting would build the warped chart behind the linear label.
fn registered_spec(spec: &ChartSpec) -> ChartSpec {
    let mut spec = spec.clone();
    let mu_alpha = match &spec.axes[..] {
        [h, v] => {
            let mu = match &h.primitive {
                Primitive::Direction(q) => *q == unit_of(6),
                Primitive::Pick(name) => name == "z_μ1",
                _ => false,
            };
            mu && matches!(&v.primitive, Primitive::Pick(name) if name == "α")
        }
        _ => false,
    };
    if mu_alpha {
        for axis in &mut spec.axes {
            if matches!(axis.primitive, Primitive::Pick(_)) && axis.warp == Warp::Linear {
                axis.warp = Warp::Feasibility;
            }
        }
    }
    spec
}

/// Why a pair is refused: the refusal's name and its words, both the validator's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The refusal's variant, as the validator names it.
    pub name: String,
    /// Its reason.
    pub text: String,
}

/// What the validator says of `draft`: the labels of a pair that runs, each in the words the lowering gives it, or the
/// refusal. The one place the preview reads them, so neither is written twice.
pub fn explain(draft: &Draft) -> Result<Vec<String>, Refused> {
    let valid =
        validate_spec(&Registry::standard(), &registered_spec(&spec_of(draft))).map_err(|r| {
            let debug = format!("{r:?}");
            let end = debug
                .find(|c: char| !c.is_alphanumeric())
                .unwrap_or(debug.len());
            Refused {
                name: debug[..end].to_owned(),
                text: r.to_string(),
            }
        })?;
    let mut labels = resolve_spec(&valid).labels;
    let one_swept = build(draft, false)
        .and_then(|b| b.family())
        .is_ok_and(|f| f.swept == 1);
    if one_swept {
        labels.push(Label::OneSwept);
    }
    Ok(labels.iter().map(ToString::to_string).collect())
}

/// The held-fixed lines and the residual conventions of a kernel chart's descriptor.
fn held_of<C: Authored>(chart: &C) -> (Vec<String>, Vec<String>, bool) {
    let d = chart.descriptor();
    let held: Vec<String> = d
        .slice
        .iter()
        .map(|f| match f {
            crate::chart_authoring::Frozen::Coordinate(c) => format!("{c:?}"),
            crate::chart_authoring::Frozen::Held { quantity, .. } => (*quantity).to_owned(),
            crate::chart_authoring::Frozen::Complement { dof, .. } => {
                format!("z₀ along the other {dof}")
            }
        })
        .collect();
    let residual = d
        .conventions
        .iter()
        .map(|c| c.statement.to_owned())
        .collect();
    (held, residual, d.kind() == ChartKind::Nonlinear)
}

/// `(m, n)`'s chart point on the Euclid plane: `m` along the log axis, `ν = n/m` along the linear one.
fn euclid_point(m: u32, n: u32, plane: &EuclidPlane<f64>) -> [f64; 2] {
    let [m_lo, m_hi] = plane.m_range;
    let [nu_lo, nu_hi] = plane.nu_range;
    let u = libm::log(f64::from(m) / m_lo) / libm::log(m_hi / m_lo);
    let v = (f64::from(n) / f64::from(m) - nu_lo) / (nu_hi - nu_lo);
    [u, v]
}

/// The chart of `draft`, or why it is not built: the authoring layer's refusal, or the pair's lowering when this module
/// does not construct it. `around_burrau` opens a Burrau draft on the neighbourhood of its `(m, n)`.
pub fn build(draft: &Draft, around_burrau: bool) -> Result<Built, String> {
    let spec = registered_spec(&spec_of(draft));
    let valid = validate_spec(&Registry::standard(), &spec).map_err(|r| r.to_string())?;
    let lowering = resolve_spec(&valid).lowering;
    let square = Window::SQUARE;
    let hidden_of = |touched: &[usize]| -> Vec<usize> {
        (0..LATENT_DIM).filter(|i| !touched.contains(i)).collect()
    };
    let (kernel, window, hidden) = match (&lowering, &draft.axes) {
        (Lowering::Uniform { z0, q1, q2 }, _) => {
            let hidden = (0..LATENT_DIM)
                .filter(|&i| q1[i] == 0.0 && q2[i] == 0.0)
                .collect();
            let chart = LatentChart {
                z0: *z0,
                q1: *q1,
                q2: *q2,
            };
            (Kernel::Latent(chart), square, hidden)
        }
        (
            Lowering::Registered {
                chart: "InvariantLE",
            },
            _,
        ) => {
            let invariant = Invariant {
                z_cfg: [draft.z0[0], draft.z0[1]],
                z_mass: [draft.z0[6], draft.z0[7]],
                k_max: K_MAX.number(),
                gamma_k: GAMMA_K.number(),
            };
            (
                Kernel::InvariantLe(InvariantLE(invariant)),
                square,
                hidden_of(&[2, 3, 4, 5]),
            )
        }
        (Lowering::Registered { chart: "Mixed" }, [h, v]) if is_mu_alpha(h, v) => {
            let warps = &draft.composition.warps;
            let range = |a: &Axis, k: usize, dflt: [f64; 2]| match a {
                Axis::Physical { quantity, range } => kept_range(quantity, *range, warps[k]),
                Axis::Latent(_) | Axis::Burrau { .. } => dflt,
            };
            let h_range = range(h, 0, [-1.0, 1.0]);
            let v_range = range(v, 1, [0.0, 1.0]);
            (
                Kernel::Mixed(Mixed::new(draft.z0, h_range, v_range)),
                square,
                hidden_of(&[0, 6]),
            )
        }
        (
            Lowering::Registered {
                chart: "EuclidPlane",
            },
            [Axis::Burrau { m, n }, _],
        ) => {
            let plane = EuclidPlane {
                m_range: [EUCLID_M_MIN.number(), EUCLID_M_MAX.number()],
                nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
            };
            let window = if around_burrau {
                let [u, v] = euclid_point(*m, *n, &plane);
                let half = BURRAU_VIEW_HALF.number();
                Window {
                    centre: [u, v],
                    half: [half, half],
                }
            } else {
                square
            };
            (Kernel::Euclid(plane), window, hidden_of(&[]))
        }
        (Lowering::Registered { chart }, _) => {
            return Err(format!("the chart {chart} is not offered here"))
        }
        (Lowering::Cpu { .. }, _) => return Err("no registered chart closes on this pair".into()),
    };
    let (held, residual, nonlinear) = on_chart!(&kernel, c => held_of(c));
    let built = Built {
        kernel,
        window,
        annotation: draft.composition.annotation,
        hidden,
        held,
        residual,
        nonlinear,
    };
    // A 1D chart is a chart of its own, which the validator may refuse where its twin passes: the Euclid plane made
    // 1D on `ν` sweeps nothing.
    if built.annotation.is_some() {
        built.family()?;
    }
    Ok(built)
}

/// The range a physical axis on `quantity` is built over: the typed `range` under the linear option, and under a warp
/// the part of it inside the quantity's domain. Only `α` has a domain here: don't read the domain off the chart's
/// other axis, a latent coordinate's is the whole line.
pub fn kept_range(quantity: &str, range: [f64; 2], warp: Warp) -> [f64; 2] {
    if warp == Warp::Linear || quantity != "α" {
        range
    } else {
        reach(range, <Alpha as Quantity>::DOMAIN)
    }
}

/// The part of `range` inside the axis's `domain`, each end clamped and the order kept, so a reversed range stays
/// flipped. A range wholly outside the domain clamps both ends to one edge, and the whole domain is used.
///
/// Don't rely on the grid the square is sampled on: a warped axis is feasible at every pixel because of this clamp.
/// A linear axis keeps the range it was typed, and the pixels past the domain are infeasible by design.
fn reach(range: [f64; 2], domain: [f64; 2]) -> [f64; 2] {
    let clamp = |x: f64| x.clamp(domain[0], domain[1]);
    let kept = [clamp(range[0]), clamp(range[1])];
    if kept[0] == kept[1] {
        domain
    } else {
        kept
    }
}

/// Whether the draft's failure inside `[0,1]²` is a decoder bug to warn of (render_gui_spec §G12): it has a
/// physical-quantity axis and every one is warped, so the square is valid by construction. A chart with any such axis
/// linear has infeasible pixels inside the square by design and warns of none.
pub fn warns_in_square(draft: &Draft) -> bool {
    let mut warped = draft
        .axes
        .iter()
        .zip(&draft.composition.warps)
        .filter(|(a, _)| matches!(a, Axis::Physical { .. }))
        .map(|(_, w)| *w != Warp::Linear)
        .peekable();
    warped.peek().is_some() && warped.all(|w| w)
}

/// The cells of `[0,1]²` a chart does not take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square {
    /// How many cells fail.
    pub failing: usize,
    /// The first failing cell in row order from the bottom-left: its `(column, row)` and its point `(s, t)` in the
    /// square.
    pub first: Option<([usize; 2], [f64; 2])>,
}

/// The cells of a `cells × cells` grid over `[0,1]²` that `chart` fails or `forced` fails: a hook for a test to put a
/// failure where the chart has none, since a warped chart has none.
pub fn square_failures(chart: &Built, cells: usize, forced: &dyn Fn(f64, f64) -> bool) -> Square {
    let mut square = Square {
        failing: 0,
        first: None,
    };
    for row in 0..cells {
        for column in 0..cells {
            let (s, t) = (
                (column as f64 + 0.5) / cells as f64,
                (row as f64 + 0.5) / cells as f64,
            );
            let [u, v] = Window::SQUARE.at(s, t);
            if chart.validate(u, v) != ValidationResult::Valid || forced(u, v) {
                square.failing += 1;
                square.first.get_or_insert(([column, row], [s, t]));
            }
        }
    }
    square
}

/// Whether the pair is the registered `(z_μ1, α)`.
fn is_mu_alpha(h: &Axis, v: &Axis) -> bool {
    let mu = |a: &Axis| match a {
        Axis::Latent(q) => *q == unit_of(6),
        Axis::Physical { quantity, .. } => quantity == "z_μ1",
        Axis::Burrau { .. } => false,
    };
    let alpha = |a: &Axis| matches!(a, Axis::Physical { quantity, .. } if quantity == "α");
    mu(h) && alpha(v)
}

/// The window's centre as a chart point, the square's `(½, ½)` read from the register.
pub fn square_centre() -> [f64; 2] {
    [WINDOW_SQUARE_CENTRE.number(); 2]
}

/// The quick render of `chart` over its window: a `size = [w, h]` grid of cell centres, each decoded and marched to
/// `horizon`, row by row from the bottom; `None` for a cell the chart forbids. `keep_going` is asked before each cell: a
/// `false` stops the job, which has no result then.
pub fn quick_render(
    chart: &Built,
    size: [usize; 2],
    horizon: f64,
    keep_going: &dyn Fn() -> bool,
) -> Result<Vec<Option<Outcome>>, String> {
    let key = uniforms(horizon).map_err(|e| e.to_string())?;
    (0..size[0] * size[1])
        .map(|i| {
            if !keep_going() {
                return Err("stopped".to_owned());
            }
            let [u, v] = cell_point(&chart.window, size, i % size[0], i / size[0]);
            if chart.validate(u, v) != ValidationResult::Valid {
                return Ok(None);
            }
            let ic = chart.decode(u, v).ic;
            Ok(Some(outcome::<HeggieRk4>(&narrow(&ic), &key)))
        })
        .collect()
}
