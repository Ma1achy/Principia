//! Slopes of a chart's decode in three tiers, and the flag at each kink site.
//!
//! A chart declares one [`Tier`]: **exact**, its `J_D` columns by the one decode source run at [`Dual`]; **implicit**,
//! its columns by the implicit-function rule where the decode solves for its state (a slope from `J_D`, never from a
//! difference); or **none**, no slope, every sample evaluated on the CPU, still a valid chart. Central differences are
//! the check of an exact or implicit slope, never its source.
//!
//! A kink site is where the decode changes branch and the slope jumps or is undefined: the feasibility boundary, `k = 0`,
//! `warped_k` at `d = 0`, `normalise`'s edges, the exponential map's `r = 0`, the poles, the seed switches, and the
//! ties and clamps of the registry rows' forwards. A tier-1 or
//! tier-2 chart lists its sites in [`Declaration::kinks`], and [`flag`] reads a footprint: it returns the site the
//! footprint meets, so a consumer need not ask whether a point lies exactly on one.
//!
//! The plan is unclear here: it gives the kink sites by name and no geometry. A chart's [`Site`] gives one where it has
//! it, and [`flag`] reads those first. Otherwise [`flag`] takes a site to be met where, in the footprint's 25 grid points,
//! the chart's own `validate` leaves `Valid` or the decode is `degenerate` (the feasibility boundary), an exact slope is
//! not finite or is larger than `1/h` (a slope grows like 1 over the distance to a pole), or the exact slope jumps across
//! the footprint ([`jump`], wherever in it the kink sits). The hit names the kink only where it
//! can be told (see [`Hit`]); a kink no footprint meets is not located.
//!
//! The encode's canonical-form shortcuts (the scale step skipped within `τ_I` of `I = 1`, a zero centre of mass or `ρ_y`)
//! are not kinks: a dual takes its slope through the smooth form (`crate::canon::canonicalise`).
//!
//! Host-only: the SPIR-V build does not take this module.

use crate::chart::{Chart, ValidationResult, REGISTRY};
use crate::dual::Dual;
use crate::generated::links::{LinkParams, Selection};

/// How a chart's slopes are obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// `J_D` by the decode at [`Dual`].
    Exact,
    /// `J_D` by the implicit-function rule.
    Implicit,
    /// No slope: each sample is evaluated on the CPU.
    None,
}

/// A place the decode changes branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kink {
    /// The edge of the feasible set of the targets a chart asks for.
    FeasibilityBoundary,
    /// `k = 0`, where the momentum's scale is a square root of `k`.
    KZero,
    /// `warped_k` at `d = 0`.
    WarpedKAtZeroD,
    /// An edge of the energy normalisation.
    NormaliseEdge,
    /// The exponential map's `r = 0`.
    ExpMapRZero,
    /// A pole of the shape sphere or of an angle's chart.
    Pole,
    /// A switch between two seeds of a construction.
    SeedSwitch,
    /// A `min` or `max` of two values, where they tie.
    OrderSwitch,
    /// A clamp's edge.
    ClampEdge,
}

/// A kink site's own geometry, in the chart's `(u, v)`: whether the footprint of half-width `h` about `(u, v)` meets it.
/// Where a chart has one, [`flag`] reads it first, so a kink whose slope jumps and stays finite is flagged too.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    /// Which kink this is.
    pub kink: Kink,
    /// Whether the square `[u − h, u + h] × [v − h, v + h]` meets the site.
    pub meets: fn(f64, f64, f64) -> bool,
}

/// What a chart declares: its tier and the kink sites it flags. `tier` is `None` until a chart declares one.
#[derive(Clone, Copy, Debug)]
pub struct Declaration {
    /// The chart's registry name ([`REGISTRY`]).
    pub chart: &'static str,
    /// Its slope tier; `None` for a chart that has not declared one.
    pub tier: Option<Tier>,
    /// The kink sites it flags; empty for a tier-3 chart.
    pub kinks: &'static [Kink],
    /// The geometry of those of `kinks` that have one.
    pub sites: &'static [Site],
}

/// The shape sphere's pole and the exponential map's `r = 0`, one point `(½, ½)` of the chart's square: `n = −n₀` on the
/// spherical map, `n = n₀` on the exponential one.
fn sphere_centre(u: f64, v: f64, h: f64) -> bool {
    (u - 0.5).abs() <= h && (v - 0.5).abs() <= h
}

use Kink::*;

/// Every chart of [`REGISTRY`], in its order, with its declaration.
pub const DECLARATIONS: [Declaration; 15] = [
    Declaration {
        chart: "Latent",
        tier: Some(Tier::Exact),
        kinks: &[],
        sites: &[],
    },
    Declaration {
        chart: "ShapeSphere",
        tier: Some(Tier::Exact),
        kinks: &[Pole, ExpMapRZero],
        sites: &[
            Site {
                kink: Pole,
                meets: sphere_centre,
            },
            Site {
                kink: ExpMapRZero,
                meets: sphere_centre,
            },
        ],
    },
    Declaration {
        chart: "Burrau",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, KZero, SeedSwitch],
        sites: &[],
    },
    Declaration {
        chart: "EuclidPlane",
        tier: Some(Tier::Exact),
        kinks: &[SeedSwitch, FeasibilityBoundary],
        sites: &[],
    },
    Declaration {
        chart: "BurrauThetaK",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, KZero, SeedSwitch],
        sites: &[],
    },
    Declaration {
        chart: "BurrauThetaLz",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, SeedSwitch],
        sites: &[],
    },
    Declaration {
        chart: "BurrauThetaDeltaM",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, SeedSwitch],
        sites: &[],
    },
    Declaration {
        chart: "InvariantLE",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, NormaliseEdge, WarpedKAtZeroD],
        sites: &[],
    },
    Declaration {
        chart: "InvariantLK",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary, KZero, WarpedKAtZeroD],
        sites: &[],
    },
    Declaration {
        chart: "MassSimplex",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary],
        sites: &[],
    },
    Declaration {
        chart: "Mixed",
        tier: Some(Tier::Exact),
        kinks: &[Pole, KZero, NormaliseEdge],
        sites: &[],
    },
    // Every finite `(ξ, η)` is a system and the decode has no branch: no kink.
    Declaration {
        chart: "ThirdBody",
        tier: Some(Tier::Exact),
        kinks: &[],
        sites: &[],
    },
    Declaration {
        chart: "JacobiAc",
        tier: Some(Tier::Exact),
        kinks: &[],
        sites: &[],
    },
    // The decode has no branch: a velocity is a system at every finite `(p₁, p₂)`, the collision-free line of the plane.
    Declaration {
        chart: "SuvakovPlane",
        tier: Some(Tier::Exact),
        kinks: &[],
        sites: &[],
    },
    // The one branch is the triangle's edge, where `η` leaves 0 as a square root.
    Declaration {
        chart: "SideRatio",
        tier: Some(Tier::Exact),
        kinks: &[FeasibilityBoundary],
        sites: &[],
    },
];

/// The declaration of the chart named `name`.
pub fn declaration(name: &str) -> Option<&'static Declaration> {
    DECLARATIONS.iter().find(|d| d.chart == name)
}

/// The registry names that do not declare exactly one tier in `table`: none when every chart declares one.
pub fn undeclared_in(table: &[Declaration]) -> impl Iterator<Item = &'static str> + '_ {
    REGISTRY.iter().copied().filter(|n| {
        table
            .iter()
            .filter(|d| d.chart == *n && d.tier.is_some())
            .count()
            != 1
    })
}

/// `(m, r, p)` of a decode as 15 numbers: the masses, the positions, the momenta.
pub type Components = [f64; 15];

/// The 15 components of a decoded `(m, r, p)`.
fn components(ic: &crate::decode::Ic<Dual>) -> [Dual; 15] {
    let mut c = [Dual::default(); 15];
    for (i, m) in ic.m.iter().enumerate() {
        c[i] = *m;
    }
    for (i, r) in ic.r.iter().enumerate() {
        c[3 + 2 * i] = r[0];
        c[4 + 2 * i] = r[1];
    }
    for (i, p) in ic.p.iter().enumerate() {
        c[9 + 2 * i] = p[0];
        c[10 + 2 * i] = p[1];
    }
    c
}

/// The decode's value and exact slopes at `(u, v)`: `(value, ∂/∂u, ∂/∂v)`, each of the 15 components, the decode run
/// twice at [`Dual`], one seed per column.
///
/// Pass the chart at the type its caller holds it at. Don't widen an f32-held chart to f64 first: the shape sphere takes
/// π at its parameters' type, so the widened chart is another map, about 1e-7 away in value and slope.
pub fn exact<S, C>(chart: &C, u: f64, v: f64) -> (Components, Components, Components)
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    let cu = components(
        &chart
            .decode::<S, Dual>(Dual::variable(u), Dual::constant(v))
            .ic,
    );
    let cv = components(
        &chart
            .decode::<S, Dual>(Dual::constant(u), Dual::variable(v))
            .ic,
    );
    (cu.map(|c| c.v), cu.map(|c| c.d), cv.map(|c| c.d))
}

/// [`exact`] at the tunable link parameters `p`, the key's active values: a slope taken at the defaults would be another
/// map's.
pub fn exact_params<S, C>(
    chart: &C,
    u: f64,
    v: f64,
    p: &LinkParams<f64>,
) -> (Components, Components, Components)
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    let p = LinkParams {
        mu_max: Dual::constant(p.mu_max),
        q_max: Dual::constant(p.q_max),
    };
    let column = |u: Dual, v: Dual| components(&chart.decode_params::<S, Dual>(u, v, &p).ic);
    let cu = column(Dual::variable(u), Dual::constant(v));
    let cv = column(Dual::constant(u), Dual::variable(v));
    (cu.map(|c| c.v), cu.map(|c| c.d), cv.map(|c| c.d))
}

/// What tripped [`flag`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A declared [`Site`]'s own geometry.
    Site,
    /// The chart's `validate` left `Valid`, or the decode is degenerate, inside the footprint.
    Branch,
    /// A slope that is not finite or is larger than `1/h` inside the footprint.
    Unbounded,
    /// The exact slope jumps across the footprint ([`line_jumps`]).
    Jump,
}

/// A footprint that meets a kink: what tripped, and which declared kink it is where that can be told. `kink` is the
/// site's own where a [`Site`] tripped, `FeasibilityBoundary` where the chart lists it and `validate` left `Valid` or the
/// decode is `degenerate`, and
/// otherwise the one declared kink without a [`Site`] where there is exactly one; with several it is `None`, because
/// the slopes do not say which of them it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// What tripped.
    pub cause: Cause,
    /// The declared kink it is, where that is known.
    pub kink: Option<Kink>,
}

/// Whether five slope samples at equal spacing `h/2` across a footprint of half-width `h` jump between two of them,
/// wherever in the footprint the jump lies:
///
/// * The third difference `T = s[i+3] − 3·s[i+2] + 3·s[i+1] − s[i]`, `i = 0, 1`, is zero for any slope up to a
///   quadratic, so a stationary point of the slope does not read as a jump, and it does not depend on where the samples
///   sit against the kink. A step `J` between two samples gives `|T| ≥ J` in one of the two windows; a kink exactly on
///   a sample, which takes one side's value, gives `|T| ≥ J/2`.
/// * The range `R = max − min` of the five samples. For a smooth slope of length scale `ℓ` (`g⁽ᵏ⁾ ~ g/ℓᵏ`),
///   `|T| ≈ (h/2)³·|g'''|` and `R ≈ h·|g'|` give `|T|/R ≈ h²/(4ℓ²)`; about a vertex, where a quartic term `b·x⁴` leads
///   a quadratic `a·x²`, it is `¾·b·h²/a ~ (h/ℓ)²`. Either is under ¼ while `h` is under about half of `ℓ`. A step
///   plus a smooth change `S` gives `|T|/R ≥ J/(2(J + S))`.
/// * So a jump is `|T| ≥ R/4`: a quarter against the half that a pure jump gives at worst, so a jump larger than the
///   smooth change across the footprint trips it. The floor `R > 1e-9·max(1, |s|)` bounds it from below by the dual's
///   rounding, about 1e-15 a step over a decode of a few hundred.
///
/// A slope the footprint does not resolve (`h` over about `ℓ/2`, as within a few `h` of a pole, where slopes go like
/// `1/r`) reads as a jump: the flag errs towards flagging.
///
/// Don't compare the spread at `h` with the spread at `h/2` about the same centre: a kink between `h/2` and `h` from
/// the centre lies outside the smaller footprint, and its spread reads as curvature.
pub fn line_jumps(line: &[f64; 5]) -> bool {
    let (lo, hi) = line
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
            (l.min(*x), h.max(*x))
        });
    let scale = line.iter().fold(1.0f64, |m, x| m.max(x.abs()));
    let range = hi - lo;
    let third = |i: usize| (line[i + 3] - 3.0 * line[i + 2] + 3.0 * line[i + 1] - line[i]).abs();
    range > 1e-9 * scale && third(0).max(third(1)) >= 0.25 * range
}

/// The exact slopes `(∂/∂u, ∂/∂v)` on the footprint's 5 × 5 grid of spacing `h/2` about `(u, v)`: `grid[i][j]` is at
/// `(u + (i − 2)·h/2, v + (j − 2)·h/2)`.
type Grid = [[(Components, Components); 5]; 5];

fn slope_grid<S, C>(chart: &C, u: f64, v: f64, h: f64) -> Grid
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    core::array::from_fn(|i| {
        core::array::from_fn(|j| {
            let (_, su, sv) = exact::<S, C>(chart, grid_at(u, i, h), grid_at(v, j, h));
            (su, sv)
        })
    })
}

/// The coordinate of grid line `i` about `centre`.
fn grid_at(centre: f64, i: usize, h: f64) -> f64 {
    centre + (i as f64 - 2.0) * 0.5 * h
}

/// [`line_jumps`] on any of the grid's ten lines (five along `u`, five along `v`) for any of the 30 slopes. A kink
/// curve that crosses the footprint crosses the footprint's edge, which is one of those lines.
fn jumps_in(grid: &Grid) -> bool {
    let columns = |k: usize, fixed: usize, pick: fn(&(Components, Components)) -> &Components| {
        core::array::from_fn(|t| pick(&grid[t][fixed])[k])
    };
    let rows = |k: usize, fixed: usize, pick: fn(&(Components, Components)) -> &Components| {
        core::array::from_fn(|t| pick(&grid[fixed][t])[k])
    };
    (0..5).any(|fixed| {
        (0..15).any(|k| {
            line_jumps(&columns(k, fixed, |c| &c.0))
                || line_jumps(&columns(k, fixed, |c| &c.1))
                || line_jumps(&rows(k, fixed, |c| &c.0))
                || line_jumps(&rows(k, fixed, |c| &c.1))
        })
    })
}

/// Whether the exact slope jumps inside the footprint of half-width `h` about `(u, v)` (the note on [`line_jumps`]).
pub fn jump<S, C>(chart: &C, u: f64, v: f64, h: f64) -> bool
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    jumps_in(&slope_grid::<S, C>(chart, u, v, h))
}

/// The one of `declared`'s kinks that has no [`Site`], where there is exactly one.
fn only_unsited(declared: &Declaration) -> Option<Kink> {
    let unsited = |k: &&Kink| !declared.sites.iter().any(|s| s.kink == **k);
    let mut it = declared.kinks.iter().filter(unsited);
    match (it.next(), it.next()) {
        (Some(k), None) => Some(*k),
        _ => None,
    }
}

/// The kink the footprint of half-width `h` about `(u, v)` meets, if any (the module's note): a declared site's own
/// geometry first, then a branch change, a slope that is unbounded, then a jump of the exact slope. Only a chart that
/// declares a kink is searched.
pub fn flag<S, C>(chart: &C, declared: &Declaration, u: f64, v: f64, h: f64) -> Option<Hit>
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    if let Some(site) = declared.sites.iter().find(|s| (s.meets)(u, v, h)) {
        return Some(Hit {
            cause: Cause::Site,
            kink: Some(site.kink),
        });
    }
    declared.kinks.first()?;
    let mut branch = false;
    let mut unbounded = false;
    let grid = slope_grid::<S, C>(chart, u, v, h);
    for (i, column) in grid.iter().enumerate() {
        for (j, (su, sv)) in column.iter().enumerate() {
            let (pu, pv) = (grid_at(u, i, h), grid_at(v, j, h));
            branch |= !matches!(chart.validate(pu, pv), ValidationResult::Valid)
                || chart.decode::<S, f64>(pu, pv).degenerate.is_some();
            unbounded |= su
                .iter()
                .chain(sv)
                .any(|x| !x.is_finite() || x.abs() > 1.0 / h);
        }
    }
    if branch {
        let kink = declared
            .kinks
            .contains(&FeasibilityBoundary)
            .then_some(FeasibilityBoundary);
        return Some(Hit {
            cause: Cause::Branch,
            kink,
        });
    }
    if unbounded {
        return Some(Hit {
            cause: Cause::Unbounded,
            kink: only_unsited(declared),
        });
    }
    jumps_in(&grid).then(|| Hit {
        cause: Cause::Jump,
        kink: only_unsited(declared),
    })
}
