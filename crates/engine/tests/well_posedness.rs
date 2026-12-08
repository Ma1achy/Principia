//! The chart authoring layer (`engine::chart_authoring`; chart_decoder_contract § "The four axis kinds", Part 5;
//! lowering contract Part 5; render_gui_spec §G7; TASK-M2-14):
//! - `well_posedness_*` (REQ-CHART-011): 2 swept + 6 frozen and 1 swept + annotation + 7 frozen are accepted; a
//!   double-written block, an under-determined block, a direction written twice, a pin in a curve's tied blocks, a
//!   chart with no swept axis and a declared flag the axes contradict are each refused.
//! - `validator_invariant_downstream_*` (REQ-CHART-006): an invariant axis whose dependency set is not upstream of its
//!   sector is refused; `(L_z, E)` solves jointly.
//! - `pe_axis_refused_by_validator` (REQ-CHART-070): a `PE` axis is refused, chart_reference §2.1 writing no warp for it.
//! - `chart_descriptors_*` (REQ-CHART-014, REQ-CHART-012): every registered chart returns its descriptors and passes;
//!   the shape sphere's spherical map bijective (R-544) and its exponential map's cap bijective, inside one hemisphere
//!   or straddling the equator (R-503, R-544; REQ-CHART-075), the full-range Burrau (Euclid) chart `DoubleCover`
//!   (R-157); `E` and `L_z` are
//!   `conserved_along_flow`, `K` is not; each curve's tangent is its embed's derivative.
//! - `physical_axis_nonlinear` (REQ-CHART-035): a physical-quantity axis makes the chart nonlinear, and the decode path
//!   then calls `Φ`.
//! - `validate_before_resolve` (REQ-SYS-013): resolve takes only a validated chart, and an invalid one is refused first.

use std::cell::Cell;
use std::f64::consts::FRAC_PI_4;

use engine::chart_authoring::axis::{no_blocks, union, within, COORDINATES};
use engine::chart_authoring::charts::{
    nu_embed, nu_tangent, theta_embed, theta_tangent, NU_CURVE, THETA_CURVE,
};
use engine::chart_authoring::{
    resolve, validate, Authored, AxisDescriptor, AxisKind, Block, ChartDescriptor, ChartKind,
    Convention, Coupling, CurvePoint, Frozen, InvariantMeta, InvariantQuantity, Refusal, Residual,
    Solve, ValidatedChart,
};
use kernel::chart::invariant::Invariant;
use kernel::chart::mixed::{Alpha, Coordinate, PRhoX, ZMu1, ZQ0, ZQ2, ZQ3};
use kernel::chart::physical::{AxisE, MixedEnergy, MixedMassRatio};
use kernel::chart::{
    Axis, BlockTouch, Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartOut,
    EuclidPlane, Float, InvariantLE, InvariantLK, Latent, MassSimplex, Mixed, ShapeMap,
    ShapeSphere, SystemImage, ValidationResult,
};
use kernel::chart::{Mapped, Mapping};
use kernel::decode::{self, Decoded};
use kernel::generated::links::{Defaults, LinkParams};
use validation::negative_control;

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A chart whose descriptor is the test's, and whose `Φ` counts its calls: the validator reads only the descriptor.
#[derive(Clone, Debug)]
struct Probe {
    descriptor: ChartDescriptor,
    calls: Cell<u32>,
}

impl Chart for Probe {
    type Param = f64;

    /// `z = (u, v, 0.1, …)`, counted.
    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.calls.set(self.calls.get() + 1);
        let c = <F as From<f64>>::from(0.1);
        ChartOut {
            z: decode::Latent::new([u, v, c, c, c, c, c, c]),
        }
    }

    fn name(&self) -> &str {
        "Probe"
    }

    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        ValidationResult::Valid
    }
}

impl Authored for Probe {
    fn descriptor(&self) -> ChartDescriptor {
        self.descriptor.clone()
    }
}

/// The probe with `axes`, `slice` and `conventions`, its flags declared as the axes imply them, no curve.
fn probe(axes: [AxisDescriptor; 2], slice: Vec<Frozen>, conventions: Vec<Convention>) -> Probe {
    Probe {
        descriptor: ChartDescriptor {
            annotation: axes.iter().any(|a| a.is_annotation()),
            has_feasibility_boundary: axes.iter().any(|a| a.invariant_meta().is_some()),
            axes,
            slice,
            conventions,
            system_image: SystemImage::Bijective,
            coupling: Coupling::none(),
        },
        calls: Cell::new(0),
    }
}

/// Every coordinate but `except`, frozen.
fn frozen_but(except: &[Coordinate]) -> Vec<Frozen> {
    COORDINATES
        .into_iter()
        .filter(|c| !except.contains(c))
        .map(Frozen::Coordinate)
        .collect()
}

fn axis(c: Coordinate) -> AxisDescriptor {
    AxisDescriptor::coordinate("z", c)
}

/// `z_α` and `z_q0` swept, the other six frozen.
fn two_six() -> Probe {
    probe(
        [axis(Coordinate::ZAlpha), axis(Coordinate::ZQ0)],
        frozen_but(&[Coordinate::ZAlpha, Coordinate::ZQ0]),
        vec![],
    )
}

/// An annotation axis and `z_μ1`, the other seven frozen.
fn one_annotation_seven() -> Probe {
    probe(
        [AxisDescriptor::annotation("m"), axis(Coordinate::ZMu1)],
        frozen_but(&[Coordinate::ZMu1]),
        vec![],
    )
}

/// A derived axis in `block` with its residual pinning `pins`.
fn derived(block: Block, pins: u32) -> AxisDescriptor {
    AxisDescriptor::derived(
        "derived",
        block,
        None,
        Residual {
            pins,
            statement: "the test's",
        },
    )
}

/// The upstream blocks every momentum invariant reads.
fn config_mass() -> BlockTouch {
    union(Block::Config.only(), Block::Mass.only())
}

fn invariant(q: InvariantQuantity, sector: Block, depends_on: BlockTouch) -> AxisDescriptor {
    AxisDescriptor::invariant("invariant", InvariantMeta::new(q, sector, depends_on))
}

fn seed() -> Convention {
    Convention {
        block: Block::Momentum,
        pins: 2,
        statement: "seed",
    }
}

// ── Checks ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `chart` passes, `swept` swept and `frozen` frozen, labelled `label`.
fn check_accepted<C: Authored>(
    chart: C,
    swept: u32,
    frozen: u32,
    label: &str,
) -> ValidatedChart<C> {
    let name = chart.name().to_owned();
    match validate(chart, None) {
        Ok(v) => {
            assert_eq!(
                (v.swept(), v.frozen()),
                (swept, frozen),
                "{name}: swept and frozen"
            );
            assert_eq!(v.label(), label, "{name}: the label");
            v
        }
        Err(r) => panic!("{name} is refused: {r}"),
    }
}

/// `chart` is refused with `expected`.
fn check_refused<C: Authored>(chart: C, expected: Refusal) {
    let name = chart.name().to_owned();
    match validate(chart, None) {
        Err(r) => {
            assert_eq!(r, expected, "{name}: another refusal");
            assert!(r.to_string().starts_with("refused"), "the message: {r}");
        }
        Ok(_) => panic!("{name} is not refused: expected {expected}"),
    }
}

// ── REQ-CHART-011 ──────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn well_posedness_two_swept_six_frozen_accepted() {
    check_accepted(two_six(), 2, 6, "2-swept chart");
    // Two kind-2 axes in one block, each the other's residual, and a kind-2 axis setting its control.
    check_accepted(
        probe(
            [derived(Block::Mass, 0), derived(Block::Mass, 0)],
            frozen_but(&[Coordinate::ZMu1, Coordinate::ZMu2]),
            vec![],
        ),
        2,
        6,
        "2-swept chart",
    );
    check_accepted(
        probe(
            [
                AxisDescriptor::derived(
                    "α",
                    Block::Config,
                    Some(Coordinate::ZAlpha),
                    Residual {
                        pins: 0,
                        statement: "z_β frozen",
                    },
                ),
                axis(Coordinate::ZMu2),
            ],
            frozen_but(&[Coordinate::ZAlpha, Coordinate::ZMu2]),
            vec![],
        ),
        2,
        6,
        "2-swept chart",
    );
    // A residual pinning the leftover itself: m₀ with m₁ = m₂.
    check_accepted(
        probe(
            [derived(Block::Mass, 1), axis(Coordinate::ZQ3)],
            frozen_but(&[Coordinate::ZMu1, Coordinate::ZMu2, Coordinate::ZQ3]),
            vec![],
        ),
        2,
        6,
        "2-swept chart",
    );
}

negative_control!(
    well_posedness_two_swept_six_frozen_accepted,
    "an under-determined chart in place of the 2 + 6 fixture is refused",
    expected = "is refused",
    {
        check_accepted(
            probe(
                [axis(Coordinate::ZAlpha), axis(Coordinate::ZQ0)],
                frozen_but(&[Coordinate::ZAlpha, Coordinate::ZQ0, Coordinate::ZQ1]),
                vec![],
            ),
            2,
            6,
            "2-swept chart",
        );
    }
);

#[test]
fn well_posedness_one_swept_annotation_seven_frozen_accepted() {
    let v = check_accepted(
        one_annotation_seven(),
        1,
        7,
        "1-swept family rendered in 2D",
    );
    assert!(v.descriptor().annotation);
    // The annotation axis on either side.
    let mut flipped = one_annotation_seven();
    flipped.descriptor.axes.reverse();
    check_accepted(flipped, 1, 7, "1-swept family rendered in 2D");
}

negative_control!(
    well_posedness_one_swept_annotation_seven_frozen_accepted,
    "the 1 + 7 fixture with its annotation flag undeclared is refused",
    expected = "is refused",
    {
        let mut chart = one_annotation_seven();
        chart.descriptor.annotation = false;
        check_accepted(chart, 1, 7, "1-swept family rendered in 2D");
    }
);

#[test]
fn well_posedness_double_written_refused() {
    let config = Block::Config.only();
    // A frozen coordinate beside both of its block's axes.
    check_refused(
        probe(
            [axis(Coordinate::ZAlpha), axis(Coordinate::ZBeta)],
            frozen_but(&[Coordinate::ZBeta]),
            vec![],
        ),
        Refusal::DoubleWritten {
            blocks: config,
            pinned: 3,
            dof: 2,
        },
    );
    // A kind-2 axis whose residual pins a DOF the other axis writes.
    check_refused(
        probe(
            [derived(Block::Config, 1), axis(Coordinate::ZBeta)],
            frozen_but(&[Coordinate::ZAlpha, Coordinate::ZBeta]),
            vec![],
        ),
        Refusal::DoubleWritten {
            blocks: config,
            pinned: 3,
            dof: 2,
        },
    );
    // Two invariants and a full rest start in the momenta.
    let lz = invariant(InvariantQuantity::Lz, Block::Momentum, config_mass());
    let e = invariant(InvariantQuantity::E, Block::Momentum, config_mass());
    let rest = Convention {
        block: Block::Momentum,
        pins: 4,
        statement: "rest",
    };
    check_refused(
        probe(
            [lz, e],
            frozen_but(&[
                Coordinate::ZQ0,
                Coordinate::ZQ1,
                Coordinate::ZQ2,
                Coordinate::ZQ3,
            ]),
            vec![rest],
        ),
        Refusal::DoubleWritten {
            blocks: Block::Momentum.only(),
            pinned: 6,
            dof: 4,
        },
    );
    // A kind-2 axis setting its control `z_α`, which the slice holds too, `z_β` held by nothing.
    check_refused(
        probe(
            [
                AxisDescriptor::derived(
                    "α",
                    Block::Config,
                    Some(Coordinate::ZAlpha),
                    Residual {
                        pins: 0,
                        statement: "the slice",
                    },
                ),
                axis(Coordinate::ZQ0),
            ],
            frozen_but(&[Coordinate::ZBeta, Coordinate::ZQ0]),
            vec![],
        ),
        Refusal::DependentDirections {
            what: "z[0] by α".to_owned(),
        },
    );
    // The counts balance, but `z_α` is written by an axis and the slice, `z_β` by neither.
    check_refused(
        probe(
            [axis(Coordinate::ZAlpha), axis(Coordinate::ZQ0)],
            frozen_but(&[Coordinate::ZBeta, Coordinate::ZQ0]),
            vec![],
        ),
        Refusal::DependentDirections {
            what: "z[0] by z".to_owned(),
        },
    );
}

negative_control!(
    well_posedness_double_written_refused,
    "the well-posed 2 + 6 fixture is not refused",
    expected = "is not refused",
    check_refused(
        two_six(),
        Refusal::DoubleWritten {
            blocks: Block::Config.only(),
            pinned: 3,
            dof: 2,
        },
    )
);

#[test]
fn well_posedness_under_determined_refused() {
    // `z_μ2` held by nothing.
    check_refused(
        probe(
            [axis(Coordinate::ZAlpha), axis(Coordinate::ZQ0)],
            frozen_but(&[Coordinate::ZAlpha, Coordinate::ZQ0, Coordinate::ZMu2]),
            vec![],
        ),
        Refusal::UnderDetermined {
            blocks: Block::Mass.only(),
            pinned: 1,
            dof: 2,
        },
    );
    // A kind-2 axis whose residual pins nothing, nothing else in its block.
    check_refused(
        probe(
            [derived(Block::Mass, 0), axis(Coordinate::ZQ0)],
            frozen_but(&[Coordinate::ZMu1, Coordinate::ZMu2, Coordinate::ZQ0]),
            vec![],
        ),
        Refusal::UnderDetermined {
            blocks: Block::Mass.only(),
            pinned: 1,
            dof: 2,
        },
    );
    // Two invariants without the seed.
    check_refused(
        probe(
            [
                invariant(InvariantQuantity::Lz, Block::Momentum, config_mass()),
                invariant(InvariantQuantity::E, Block::Momentum, config_mass()),
            ],
            frozen_but(&[
                Coordinate::ZQ0,
                Coordinate::ZQ1,
                Coordinate::ZQ2,
                Coordinate::ZQ3,
            ]),
            vec![],
        ),
        Refusal::UnderDetermined {
            blocks: Block::Momentum.only(),
            pinned: 2,
            dof: 4,
        },
    );
}

negative_control!(
    well_posedness_under_determined_refused,
    "the well-posed 2 + 6 fixture is not refused",
    expected = "is not refused",
    check_refused(
        two_six(),
        Refusal::UnderDetermined {
            blocks: Block::Mass.only(),
            pinned: 1,
            dof: 2,
        },
    )
);

/// A latent chart on `q1`, `q2` (`z₀` at 0).
fn latent(q1: [f64; 8], q2: [f64; 8]) -> Latent<f64> {
    Latent {
        z0: [0.0; 8],
        q1,
        q2,
    }
}

/// `ê_k`.
fn e(k: usize) -> [f64; 8] {
    std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })
}

#[test]
fn well_posedness_latent_directions() {
    let s = 0.5f64.sqrt();
    let oblique = [s, 0.0, s, 0.0, 0.0, 0.0, 0.0, 0.0];
    let other = [0.0, s, 0.0, -s, 0.0, 0.0, 0.0, 0.0];
    check_accepted(latent(oblique, other), 2, 6, "2-swept chart");
    check_accepted(latent(e(0), oblique), 2, 6, "2-swept chart");
    // Not parallel by one ulp.
    let near = oblique.map(|x| 2.0 * x);
    let mut off = near;
    off[2] = off[2].next_up();
    check_accepted(latent(oblique, off), 2, 6, "2-swept chart");
    // Parallel, of either sign and at subnormal scale.
    for q2 in [
        near,
        oblique.map(|x| -3.0 * x),
        [1e-323, 0.0, 1e-323, 0.0, 0.0, 0.0, 0.0, 0.0],
    ] {
        check_refused(
            latent(oblique, q2),
            Refusal::DependentDirections {
                what: "q₁ and q₂, parallel".to_owned(),
            },
        );
    }
    // Exactly parallel where the products' mantissas differ (`1·9 = 3·3`), with negative components, and across the
    // subnormal and normal ranges; one ulp off each is not.
    let tiny = f64::from_bits(1);
    let small = f64::MIN_POSITIVE;
    let mut pairs = vec![
        ([1.0, 3.0], [3.0, 9.0]),
        ([1.0, -3.0], [-3.0, 9.0]),
        ([tiny, small], [2.0 * tiny, 2.0 * small]),
        ([small, tiny], [3.0 * small, 3.0 * tiny]),
    ];
    for (pair, parallel) in pairs.drain(..).flat_map(|(x, y)| {
        let mut skew = y;
        skew[1] = skew[1].next_up();
        [((x, y), true), ((x, skew), false)]
    }) {
        let (x, y) = pair;
        let q = |p: [f64; 2]| [p[0], p[1], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let chart = latent(q(x), q(y));
        if parallel {
            check_refused(
                chart,
                Refusal::DependentDirections {
                    what: "q₁ and q₂, parallel".to_owned(),
                },
            );
        } else {
            check_accepted(chart, 2, 6, "2-swept chart");
        }
    }
    // Exactly parallel across a subnormal and a normal product (`2⁻¹⁰⁷⁴·2⁷⁴ = 2⁻¹⁰⁰⁰·1`), and not parallel where the odd
    // mantissas differ at equal exponents (`1·5` against `3·3`).
    check_refused(
        latent(
            [tiny, 2f64.powi(-1000), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [1.0, 2f64.powi(74), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        Refusal::DependentDirections {
            what: "q₁ and q₂, parallel".to_owned(),
        },
    );
    check_accepted(
        latent(
            [1.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [3.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        2,
        6,
        "2-swept chart",
    );
    // Products equal in magnitude, opposite in sign: `1·9` and `3·(−3)`, not parallel.
    check_accepted(
        latent(
            [1.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [-3.0, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        2,
        6,
        "2-swept chart",
    );
    check_refused(
        latent(e(3), e(3).map(|x| -2.0 * x)),
        Refusal::DependentDirections {
            what: "z[3] by q₂".to_owned(),
        },
    );
    // A zero direction pins nothing.
    let all = union(config_mass(), Block::Momentum.only());
    check_refused(
        latent([0.0; 8], e(1)),
        Refusal::UnderDetermined {
            blocks: all,
            pinned: 7,
            dof: 8,
        },
    );
    let mut nan = oblique;
    nan[7] = f64::NAN;
    check_refused(
        latent(nan, e(1)),
        Refusal::NonFiniteDirection { axis: "q₁" },
    );
    // A direction inside the coordinates the slice holds.
    check_refused(
        probe(
            [
                AxisDescriptor::raw_latent("q", [1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
                axis(Coordinate::ZMu1),
            ],
            frozen_but(&[Coordinate::ZQ1, Coordinate::ZMu1]),
            vec![],
        ),
        Refusal::DependentDirections {
            what: "q, inside the coordinates written".to_owned(),
        },
    );
}

negative_control!(
    well_posedness_latent_directions,
    "an independent oblique plane is not refused as parallel",
    expected = "is not refused",
    check_refused(
        latent(e(0), e(1)),
        Refusal::DependentDirections {
            what: "q₁ and q₂, parallel".to_owned(),
        },
    )
);

/// A chart with the `ν` curve and `other`, a rest start where `other` leaves the momenta free, its coupling declared
/// as the axes imply.
fn curved(other: AxisDescriptor, slice: Vec<Frozen>, conventions: Vec<Convention>) -> Probe {
    let ties = config_mass();
    let both = other.touches();
    let mut chart = probe(
        [AxisDescriptor::curve("ν", ties, NU_CURVE), other],
        slice,
        conventions,
    );
    chart.descriptor.coupling = Coupling {
        ties,
        collisions: BlockTouch {
            config: both.config,
            momentum: false,
            mass: both.mass,
        },
    };
    chart
}

fn rest() -> Convention {
    Convention {
        block: Block::Momentum,
        pins: 4,
        statement: "rest",
    }
}

#[test]
fn well_posedness_curve_group() {
    // The embed pins configuration and mass; a mass axis there collides and is flagged.
    let v = check_accepted(
        curved(derived(Block::Mass, 0), vec![], vec![rest()]),
        2,
        6,
        "2-swept chart",
    );
    assert_eq!(v.descriptor().coupling.collisions, Block::Mass.only());
    check_accepted(
        curved(AxisDescriptor::annotation("m"), vec![], vec![rest()]),
        1,
        7,
        "1-swept family rendered in 2D",
    );
    // A coordinate the slice holds in the tied blocks, or a residual pinning there, double-writes them.
    let tied = config_mass();
    check_refused(
        curved(
            AxisDescriptor::annotation("m"),
            vec![Frozen::Coordinate(Coordinate::ZAlpha)],
            vec![rest()],
        ),
        Refusal::DoubleWritten {
            blocks: tied,
            pinned: 5,
            dof: 4,
        },
    );
    check_refused(
        curved(derived(Block::Mass, 1), vec![], vec![rest()]),
        Refusal::DoubleWritten {
            blocks: tied,
            pinned: 5,
            dof: 4,
        },
    );
    // A direction across a tied block and an untied one: its tied part collides, its untied part pins one DOF.
    let mut across = e(6);
    across[2] = 1.0;
    let v = check_accepted(
        curved(
            AxisDescriptor::raw_latent("q", across),
            vec![
                Frozen::Coordinate(Coordinate::ZQ1),
                Frozen::Coordinate(Coordinate::ZQ2),
                Frozen::Coordinate(Coordinate::ZQ3),
            ],
            vec![],
        ),
        2,
        6,
        "2-swept chart",
    );
    assert_eq!(v.descriptor().coupling.collisions, Block::Mass.only());
    // The momenta still need pinning.
    check_refused(
        curved(AxisDescriptor::annotation("m"), vec![], vec![]),
        Refusal::UnderDetermined {
            blocks: Block::Momentum.only(),
            pinned: 0,
            dof: 4,
        },
    );
}

negative_control!(
    well_posedness_curve_group,
    "a curve chart holding no slice pin in its tied blocks is not refused",
    expected = "is not refused",
    check_refused(
        curved(AxisDescriptor::annotation("m"), vec![], vec![rest()]),
        Refusal::DoubleWritten {
            blocks: config_mass(),
            pinned: 5,
            dof: 4,
        },
    )
);

#[test]
fn well_posedness_flags_refused() {
    let mut chart = two_six();
    chart.descriptor.annotation = true;
    check_refused(
        chart,
        Refusal::Flag {
            flag: "annotation",
            declared: "true".to_owned(),
            implied: "false".to_owned(),
        },
    );
    let mut chart = two_six();
    chart.descriptor.has_feasibility_boundary = true;
    check_refused(
        chart,
        Refusal::Flag {
            flag: "has_feasibility_boundary",
            declared: "true".to_owned(),
            implied: "false".to_owned(),
        },
    );
    // An invariant chart that does not declare its boundary.
    let mut chart = InvariantLE(invariant_params()).descriptor();
    chart.has_feasibility_boundary = false;
    check_refused(
        Probe {
            descriptor: chart,
            calls: Cell::new(0),
        },
        Refusal::Flag {
            flag: "has_feasibility_boundary",
            declared: "false".to_owned(),
            implied: "true".to_owned(),
        },
    );
    // A curve chart declaring no coupling, and one leaving its collision unflagged.
    let mut chart = curved(AxisDescriptor::annotation("m"), vec![], vec![rest()]);
    let implied = chart.descriptor.coupling;
    chart.descriptor.coupling = Coupling::none();
    check_refused(
        chart,
        Refusal::Flag {
            flag: "coupling",
            declared: format!("{:?}", Coupling::none()),
            implied: format!("{implied:?}"),
        },
    );
    let mut chart = curved(derived(Block::Mass, 0), vec![], vec![rest()]);
    let implied = chart.descriptor.coupling;
    chart.descriptor.coupling.collisions = no_blocks();
    let declared = chart.descriptor.coupling;
    check_refused(
        chart,
        Refusal::Flag {
            flag: "coupling",
            declared: format!("{declared:?}"),
            implied: format!("{implied:?}"),
        },
    );
    // A chart with no curve declaring a coupling: two axes in one block are no collision there.
    let mut chart = probe(
        [derived(Block::Mass, 0), derived(Block::Mass, 0)],
        frozen_but(&[Coordinate::ZMu1, Coordinate::ZMu2]),
        vec![],
    );
    chart.descriptor.coupling.collisions = Block::Mass.only();
    check_refused(
        chart,
        Refusal::Flag {
            flag: "coupling",
            declared: format!(
                "{:?}",
                Coupling {
                    ties: no_blocks(),
                    collisions: Block::Mass.only()
                }
            ),
            implied: format!("{:?}", Coupling::none()),
        },
    );
}

negative_control!(
    well_posedness_flags_refused,
    "a chart declaring its flags as its axes imply is not refused",
    expected = "is not refused",
    check_refused(
        two_six(),
        Refusal::Flag {
            flag: "annotation",
            declared: "true".to_owned(),
            implied: "false".to_owned(),
        },
    )
);

#[test]
fn well_posedness_no_swept_axis_refused() {
    check_refused(
        probe(
            [
                AxisDescriptor::annotation("a"),
                AxisDescriptor::annotation("b"),
            ],
            frozen_but(&[]),
            vec![],
        ),
        Refusal::NoSweptAxis,
    );
}

negative_control!(
    well_posedness_no_swept_axis_refused,
    "the 1 + 7 fixture, one axis swept, is not refused",
    expected = "is not refused",
    check_refused(one_annotation_seven(), Refusal::NoSweptAxis)
);

// ── REQ-CHART-006 ──────────────────────────────────────────────────────────────────────────────────────────────────

/// An invariant `q` into `sector`, reading `depends_on`, beside `z_q0`, with the rest pinned around it.
fn invariant_chart(sector: Block, depends_on: BlockTouch) -> Probe {
    let inv = invariant(InvariantQuantity::E, sector, depends_on);
    let mut slice = frozen_but(&[Coordinate::ZQ0]);
    // The invariant pins one DOF of its sector: free the sector's first coordinate.
    let first = COORDINATES
        .into_iter()
        .find(|&c| Block::of(c) == sector && c != Coordinate::ZQ0)
        .unwrap();
    slice.retain(|f| *f != Frozen::Coordinate(first));
    probe([inv, axis(Coordinate::ZQ0)], slice, vec![])
}

#[test]
fn validator_invariant_downstream_refused() {
    let mass = Block::Mass.only();
    let config = Block::Config.only();
    let momentum = Block::Momentum.only();
    for (sector, depends_on) in [
        (Block::Config, union(mass, momentum)),
        (Block::Config, config),
        (Block::Mass, config),
        (Block::Mass, mass),
        (Block::Momentum, union(config_mass(), momentum)),
    ] {
        check_refused(
            invariant_chart(sector, depends_on),
            Refusal::InvariantNotDownstream {
                axis: "invariant",
                sector,
                depends_on,
            },
        );
    }
    // Downstream: accepted.
    for (sector, depends_on) in [
        (Block::Config, mass),
        (Block::Momentum, config_mass()),
        (Block::Momentum, config),
        (Block::Mass, no_blocks()),
    ] {
        check_accepted(invariant_chart(sector, depends_on), 2, 6, "2-swept chart");
    }
}

negative_control!(
    validator_invariant_downstream_refused,
    "an invariant downstream of its dependencies is not refused",
    expected = "is not refused",
    check_refused(
        invariant_chart(Block::Config, Block::Mass.only()),
        Refusal::InvariantNotDownstream {
            axis: "invariant",
            sector: Block::Config,
            depends_on: Block::Mass.only(),
        },
    )
);

fn invariant_params() -> Invariant<f64> {
    Invariant {
        z_cfg: [0.3, -0.5],
        z_mass: [0.2, 0.1],
        k_max: 1.0,
        gamma_k: 2.0,
    }
}

/// `chart` validates with the solves `expected`.
fn check_solves<C: Authored>(chart: C, expected: &[Solve]) {
    let name = chart.name().to_owned();
    let v = validate(chart, None).unwrap_or_else(|r| panic!("{name} is refused: {r}"));
    assert_eq!(v.solves(), expected, "{name}'s solves");
}

#[test]
fn validator_invariant_downstream_joint_solve() {
    let joint = [Solve {
        sector: Block::Momentum,
        axes: vec![Axis::Horizontal, Axis::Vertical],
        joint: true,
    }];
    check_solves(InvariantLE(invariant_params()), &joint);
    check_solves(InvariantLK(invariant_params()), &joint);
    check_solves(
        burrau([0.1, 0.9]),
        &[Solve {
            sector: Block::Momentum,
            axes: vec![Axis::Vertical],
            joint: false,
        }],
    );
    check_solves(latent(e(0), e(5)), &[]);
    // An invariant in each of two sectors: two solves, neither joint, in the decoder's order. The validator reads only
    // the descriptor, and a `PE` axis is refused (`pe_axis_refused_by_validator`), so the config invariant is a `K`.
    check_solves(
        two_sectors(InvariantQuantity::K),
        &[
            Solve {
                sector: Block::Config,
                axes: vec![Axis::Vertical],
                joint: false,
            },
            Solve {
                sector: Block::Momentum,
                axes: vec![Axis::Horizontal],
                joint: false,
            },
        ],
    );
    // The `(L_z, E)` chart's axes are both invariants, conserved along the flow.
    let d = InvariantLE(invariant_params()).descriptor();
    for a in &d.axes {
        assert_eq!(a.kind(), Some(AxisKind::CrossBlockInvariant));
        assert!(a.invariant_meta().unwrap().conserved_along_flow());
    }
}

negative_control!(
    validator_invariant_downstream_joint_solve,
    "(L_z, E) read as two separate solves fails",
    expected = "solves",
    check_solves(
        InvariantLE(invariant_params()),
        &[
            Solve {
                sector: Block::Momentum,
                axes: vec![Axis::Horizontal],
                joint: false,
            },
            Solve {
                sector: Block::Momentum,
                axes: vec![Axis::Vertical],
                joint: false,
            },
        ],
    )
);

/// An `E` axis into the momenta beside a `config` axis of `config` into the configuration, reading the masses.
fn two_sectors(config: InvariantQuantity) -> Probe {
    probe(
        [
            invariant(InvariantQuantity::E, Block::Momentum, config_mass()),
            invariant(config, Block::Config, Block::Mass.only()),
        ],
        frozen_but(&[
            Coordinate::ZAlpha,
            Coordinate::ZQ0,
            Coordinate::ZQ1,
            Coordinate::ZQ2,
        ]),
        vec![seed()],
    )
}

// ── REQ-CHART-070 ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A `PE` axis is refused by the well-posedness validator: chart_reference §2.1 writes no warp for it, so no chart
/// offers it (R-471 H2). The same chart with a `K` axis in its place passes, so the refusal is the quantity's.
#[test]
fn pe_axis_refused_by_validator() {
    check_refused(
        two_sectors(InvariantQuantity::PE),
        Refusal::NoWarpWritten { axis: "invariant" },
    );
    let accepted = validate(two_sectors(InvariantQuantity::K), None);
    assert!(accepted.is_ok(), "the K chart is refused: {accepted:?}");
}

negative_control!(
    pe_axis_refused_by_validator,
    "the same chart with a K axis is not refused",
    expected = "is not refused",
    check_refused(
        two_sectors(InvariantQuantity::K),
        Refusal::NoWarpWritten { axis: "invariant" },
    )
);

// ── REQ-CHART-014, REQ-CHART-012 ───────────────────────────────────────────────────────────────────────────────────

fn burrau(nu_range: [f64; 2]) -> Burrau<f64> {
    Burrau {
        nu_range,
        k_max: 1.0,
        gamma_k: 2.0,
    }
}

fn euclid(nu_range: [f64; 2]) -> EuclidPlane<f64> {
    EuclidPlane {
        m_range: [1.0, 32.0],
        nu_range,
    }
}

const THETA: [f64; 2] = [0.2, FRAC_PI_4];

fn theta_k() -> BurrauThetaK<f64> {
    BurrauThetaK {
        theta_range: THETA,
        k_max: 1.0,
        gamma_k: 2.0,
    }
}

fn theta_lz() -> BurrauThetaLz<f64> {
    BurrauThetaLz {
        theta_range: THETA,
        k: 0.5,
        lz_fraction: 0.9,
    }
}

fn delta_m() -> BurrauThetaDeltaM<f64> {
    BurrauThetaDeltaM {
        theta_range: THETA,
        m_target: BurrauThetaDeltaM::equal_masses(),
    }
}

fn shape(map: ShapeMap) -> ShapeSphere<f64> {
    ShapeSphere {
        map,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 0.5,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.1, -0.2],
        z_mom: [0.1, 0.2, -0.1, 0.0],
    }
}

fn simplex() -> MassSimplex<f64> {
    MassSimplex {
        nu0: 0.5,
        eps_m: 1e-4,
    }
}

/// The default Euclid range, `[1/32, 31/32]` (chart_reference §4.5).
const EUCLID_NU: [f64; 2] = [1.0 / 32.0, 31.0 / 32.0];

/// `chart` validates, `swept` swept, with the `system_image` `image`, and returns its descriptor.
fn check_registered<C: Authored>(chart: C, swept: u32, image: SystemImage) -> ChartDescriptor {
    let name = chart.name().to_owned();
    let label = if swept == 2 {
        "2-swept chart"
    } else {
        "1-swept family rendered in 2D"
    };
    let v = check_accepted(chart, swept, 8 - swept, label);
    assert_eq!(v.descriptor().system_image, image, "{name}'s system_image");
    v.descriptor().clone()
}

#[test]
fn chart_descriptors_registered_charts() {
    let bij = SystemImage::Bijective;
    check_registered(latent(e(0), e(6)), 2, bij);
    // The shape sphere's spherical map is bijective, the whole sphere (R-544). The exponential map's value is its
    // cap's (R-503, R-544): about L⁺ at s = 0.5 the cap lies in w ≥ 0; about a point of the equator it straddles, each
    // pixel its own system either way.
    check_registered(shape(ShapeMap::Spherical), 2, bij);
    check_registered(shape(ShapeMap::Exponential), 2, bij);
    let straddling = ShapeSphere {
        n0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        ..shape(ShapeMap::Exponential)
    };
    check_registered(straddling, 2, bij);
    // The full-range Burrau charts are DoubleCover (R-27, R-157); a one-sided range is bijective.
    let euclid_full = check_registered(euclid(EUCLID_NU), 1, SystemImage::DoubleCover);
    assert!(euclid_full.annotation);
    check_registered(euclid([0.5, 0.9]), 1, bij);
    check_registered(burrau(EUCLID_NU), 2, SystemImage::DoubleCover);
    check_registered(burrau([0.05, 0.4]), 2, bij);
    check_registered(theta_k(), 2, bij);
    check_registered(theta_lz(), 2, bij);
    let dm = check_registered(delta_m(), 2, bij);
    assert_eq!(dm.coupling.collisions, Block::Mass.only());
    for chart in [
        check_registered(InvariantLE(invariant_params()), 2, bij),
        check_registered(InvariantLK(invariant_params()), 2, bij),
    ] {
        assert!(chart.has_feasibility_boundary);
    }
    check_registered(simplex(), 2, bij);
    let mixed = check_registered(
        Mixed::<Alpha, PRhoX, f64>::new([0.0; 8], [0.1, 1.4], [-1.0, 1.0]),
        2,
        bij,
    );
    assert_eq!(mixed.kind(), ChartKind::Nonlinear);
    let raw = check_registered(
        Mixed::<ZMu1, ZQ2, f64>::new([0.0; 8], [-1.0, 1.0], [-1.0, 1.0]),
        2,
        bij,
    );
    assert_eq!(raw.kind(), ChartKind::Affine);
    // The physical-quantity mixed-axis charts and a mapped chart (TASK-M2-37): a lone E solves into the momenta, the
    // mass ratio is kind 2 in the masses, and a mapping leaves the descriptor the chart's own.
    let energy = check_registered(
        MixedEnergy::<ZMu1, AxisE, Defaults, f64>::new(
            [0.0; 8],
            [-1.0, 1.0],
            1.0,
            2.0,
            0.0,
            Mapping::Warped,
        ),
        2,
        bij,
    );
    assert!(energy.has_feasibility_boundary);
    let ratio = check_registered(
        MixedMassRatio::<Alpha, Defaults, f64>::new(
            [0.0; 8],
            [0.1, 1.4],
            [0.05, 20.0],
            [0, 1],
            Mapping::Warped,
            &LinkParams::DEFAULT,
        )
        .expect("a realised range"),
        2,
        bij,
    );
    assert_eq!(ratio.axes[1].kind(), Some(AxisKind::DerivedInBlock));
    let mapped = check_registered(
        Mapped::<_, Defaults>::new(
            InvariantLK(invariant_params()),
            [Mapping::Linear, Mapping::Linear],
        ),
        2,
        bij,
    );
    assert_eq!(mapped, InvariantLK(invariant_params()).descriptor());
}

negative_control!(
    chart_descriptors_registered_charts,
    "the shape sphere's spherical map read as n-to-1 with n = 2, R-141's fold, which R-544 removes, fails",
    expected = "system_image",
    {
        check_registered(shape(ShapeMap::Spherical), 2, SystemImage::NToOne(2));
    }
);

/// `descriptor`'s axes are the kernel's own `axes()`.
fn check_kernel_axes(
    name: &str,
    descriptor: &ChartDescriptor,
    kernel: [kernel::chart::AxisMeta; 2],
) {
    assert_eq!(
        descriptor.axes.map(|a| a.meta()),
        kernel,
        "{name}: the descriptor's axes are not the kernel's"
    );
}

#[test]
fn chart_descriptors_agree_with_kernel() {
    let b = burrau(EUCLID_NU);
    check_kernel_axes("Burrau", &b.descriptor(), b.axes());
    let p = euclid(EUCLID_NU);
    check_kernel_axes("EuclidPlane", &p.descriptor(), p.axes());
    check_kernel_axes("BurrauThetaK", &theta_k().descriptor(), theta_k().axes());
    check_kernel_axes("BurrauThetaLz", &theta_lz().descriptor(), theta_lz().axes());
    check_kernel_axes(
        "BurrauThetaDeltaM",
        &delta_m().descriptor(),
        delta_m().axes(),
    );
    let m = Mixed::<Alpha, PRhoX, f64>::new([0.0; 8], [0.1, 1.4], [-1.0, 1.0]);
    check_kernel_axes("Mixed", &m.descriptor(), m.axes());
    // The system images the kernel's charts carry.
    assert_eq!(b.descriptor().system_image, b.system_image());
    assert_eq!(p.descriptor().system_image, p.system_image());
    assert_eq!(
        theta_k().descriptor().system_image,
        theta_k().system_image()
    );
}

negative_control!(
    chart_descriptors_agree_with_kernel,
    "the Euclid plane's axes swapped disagree with the kernel's",
    expected = "are not the kernel's",
    {
        let p = euclid(EUCLID_NU);
        let mut d = p.descriptor();
        d.axes.reverse();
        check_kernel_axes("EuclidPlane", &d, p.axes());
    }
);

/// The quantities whose `conserved_along_flow` is `expected`.
fn check_conserved(quantities: &[InvariantQuantity], expected: bool) {
    for &q in quantities {
        let meta = InvariantMeta::new(q, Block::Momentum, config_mass());
        assert_eq!(
            meta.conserved_along_flow(),
            expected,
            "{q:?}: conserved_along_flow"
        );
        assert_eq!(
            (meta.quantity(), meta.sector(), meta.depends_on()),
            (q, Block::Momentum, config_mass())
        );
    }
}

#[test]
fn chart_descriptors_conserved_along_flow() {
    check_conserved(&[InvariantQuantity::E, InvariantQuantity::Lz], true);
    check_conserved(
        &[
            InvariantQuantity::K,
            InvariantQuantity::KE,
            InvariantQuantity::PE,
        ],
        false,
    );
    // On the registered charts: `(L_z, K)`'s `K` is not.
    let d = InvariantLK(invariant_params()).descriptor();
    let flags = d
        .axes
        .map(|a| a.invariant_meta().unwrap().conserved_along_flow());
    assert_eq!(flags, [true, false]);
}

negative_control!(
    chart_descriptors_conserved_along_flow,
    "K read as conserved fails",
    expected = "conserved_along_flow",
    check_conserved(&[InvariantQuantity::K], true)
);

/// Every axis carries the fields of its kind, and only those.
#[test]
fn chart_descriptors_axis_fields() {
    let d = burrau(EUCLID_NU).descriptor();
    let [nu, k] = d.axes;
    assert_eq!(nu.kind(), Some(AxisKind::CoupledCurve));
    assert!(nu.curve_meta().is_some() && nu.invariant_meta().is_none());
    assert_eq!(nu.touches(), config_mass());
    assert_eq!(k.kind(), Some(AxisKind::CrossBlockInvariant));
    assert!(k.curve_meta().is_none() && k.residual().is_none());
    let m = euclid(EUCLID_NU).descriptor().axes[0];
    assert!(m.is_annotation() && m.kind().is_none() && m.touches().is_empty());
    let s = shape(ShapeMap::Spherical).descriptor();
    for a in s.axes {
        assert_eq!(a.kind(), Some(AxisKind::DerivedInBlock));
        assert_eq!(a.residual().map(|r| r.pins), Some(0));
        assert!(a.is_physical_quantity());
    }
    let l = latent(e(2), e(7)).descriptor();
    assert_eq!(l.axes[0].direction(), Some(e(2)));
    assert_eq!(l.axes[1].touches(), Block::Mass.only());
    assert!(!l.axes[0].is_physical_quantity());
    assert!(!nu.is_physical_quantity());
}

negative_control!(
    chart_descriptors_axis_fields,
    "a curve read as an invariant fails",
    expected = "assertion",
    assert_eq!(
        burrau(EUCLID_NU).descriptor().axes[0].kind(),
        Some(AxisKind::CrossBlockInvariant)
    )
);

fn components(p: CurvePoint) -> [f64; 4] {
    [p.alpha, p.beta, p.mu1, p.mu2]
}

/// Every component of `a` within `tol` of `b`, relative to `b` past 1, else a panic naming `what`.
fn close(a: CurvePoint, b: CurvePoint, tol: f64, what: &str) {
    for (x, y) in components(a).into_iter().zip(components(b)) {
        assert!(
            (x - y).abs() <= tol * y.abs().max(1.0),
            "{what}: the tangent {x} is not the derivative {y}"
        );
    }
}

/// `tangent` is `embed`'s central difference at each of `points`.
fn check_tangent(embed: fn(f64) -> CurvePoint, tangent: fn(f64) -> CurvePoint, points: &[f64]) {
    let h = 1e-6;
    for &x in points {
        let [p, m] = [embed(x + h), embed(x - h)].map(components);
        let d: [f64; 4] = std::array::from_fn(|i| (p[i] - m[i]) / (2.0 * h));
        let numeric = CurvePoint {
            alpha: d[0],
            beta: d[1],
            mu1: d[2],
            mu2: d[3],
        };
        close(tangent(x), numeric, 1e-7, &format!("at {x}"));
    }
}

/// The embed is chart_reference §0.1–§0.2's coordinates of the Burrau system: its closed forms, and its logits give the
/// system's masses back through `softmax(0, μ₁, μ₂)`.
fn check_embed(embed: fn(f64) -> CurvePoint, nus: &[f64]) {
    for &nu in nus {
        let p = embed(nu);
        let want = CurvePoint {
            alpha: (2.0 * nu / (1.0 - nu)).sqrt().atan(),
            beta: 3.0 * FRAC_PI_4 - nu.atan(),
            mu1: (2.0 * nu / (1.0 + nu * nu)).ln(),
            mu2: ((1.0 - nu * nu) / (1.0 + nu * nu)).ln(),
        };
        for (x, y) in components(p).into_iter().zip(components(want)) {
            assert!(
                (x - y).abs() <= 1e-13 * y.abs().max(1.0),
                "at ν = {nu}: the embed's {x} is not {y}"
            );
        }
        let z = 1.0 + p.mu1.exp() + p.mu2.exp();
        let m = [1.0 / z, p.mu1.exp() / z, p.mu2.exp() / z];
        let burrau = kernel::chart::burrau::embed(nu).m;
        for (x, y) in m.into_iter().zip(burrau) {
            assert!(
                (x - y).abs() <= 1e-15,
                "at ν = {nu}: the logits' mass {x} is not {y}"
            );
        }
    }
}

#[test]
fn chart_descriptors_curve_tangent() {
    let nus: Vec<f64> = (1..20).map(|i| i as f64 / 20.0).collect();
    check_tangent(nu_embed, nu_tangent, &nus);
    let thetas: Vec<f64> = (1..=10).map(|i| i as f64 * FRAC_PI_4 / 10.0).collect();
    check_tangent(theta_embed, theta_tangent, &thetas);
    check_embed(nu_embed, &nus);
    for &theta in &thetas {
        assert_eq!(
            theta_embed(theta),
            nu_embed(kernel::chart::burrau_acute::nu_of(theta))
        );
    }
    // The curves the charts carry are these.
    let curve = burrau(EUCLID_NU).descriptor().axes[0].curve_meta().unwrap();
    assert_eq!(curve.parameter, "ν");
    assert_eq!((curve.embed)(0.5), nu_embed(0.5));
    assert_eq!((curve.tangent)(0.5), nu_tangent(0.5));
    let curve = theta_k().descriptor().axes[0].curve_meta().unwrap();
    assert_eq!(curve.parameter, "θ");
    assert_eq!((curve.tangent)(0.5), theta_tangent(0.5));
}

negative_control!(
    chart_descriptors_curve_tangent,
    "the ν tangent taken for the θ curve is not its derivative",
    expected = "is not the derivative",
    check_tangent(theta_embed, nu_tangent, &[0.5])
);

// ── REQ-CHART-035 ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The decode path under check.
type Path<C> = fn(&ValidatedChart<C>, f64, f64) -> Decoded<f64>;

/// A view's plane, other than any chart's own: what a decode path that reads a caller's plane would decode.
#[cfg(feature = "controls")]
fn plane() -> engine::contract::sim_config::Plane {
    engine::contract::sim_config::Plane {
        z0: [0.1, -0.2, 0.05, 0.0, 0.1, -0.1, 0.2, 0.3],
        q1: e(0).map(|x| 0.5 * x),
        q2: e(2).map(|x| 0.5 * x),
    }
}

/// A path that decodes the view's plane whatever the chart: the validated chart is never read.
#[cfg(feature = "controls")]
fn plane_only<C>(_: &ValidatedChart<C>, u: f64, v: f64) -> Decoded<f64> {
    let p = plane();
    Latent {
        z0: p.z0,
        q1: p.q1,
        q2: p.q2,
    }
    .decode::<Defaults, f64>(u, v)
}

/// The probe with its vertical axis `physical`, which is nonlinear, and the affine probe, `z_α` and `z_q0`: the decode
/// path is each validated chart's own map then the decoder, so it calls `Φ` for the first.
fn check_nonlinear(
    path: Path<Probe>,
    physical: AxisDescriptor,
    slice: Vec<Frozen>,
    conventions: Vec<Convention>,
) {
    let (u, v) = (0.3, 0.8);
    let mut chart = two_six();
    chart.descriptor.axes[1] = physical;
    chart.descriptor.slice = slice;
    chart.descriptor.conventions = conventions;
    chart.descriptor.has_feasibility_boundary = physical.invariant_meta().is_some();
    assert!(physical.is_physical_quantity());
    let nonlinear = validate(chart, None).unwrap_or_else(|r| panic!("refused: {r}"));
    assert_eq!(nonlinear.kind(), ChartKind::Nonlinear);
    let out = path(&nonlinear, u, v);
    assert!(
        nonlinear.chart().calls.get() > 0,
        "the decode path did not call Φ"
    );
    let phi = nonlinear.chart().decode::<Defaults, f64>(u, v);
    assert_eq!(out, phi, "the decode path is not Φ's");

    let affine = validate(two_six(), None).unwrap();
    assert_eq!(affine.kind(), ChartKind::Affine);
    let out = path(&affine, u, v);
    let own = affine.chart().decode::<Defaults, f64>(u, v);
    assert_eq!(out, own, "the affine path is not the chart's own map");
}

fn decode_path<C: Authored>(c: &ValidatedChart<C>, u: f64, v: f64) -> Decoded<f64>
where
    f64: From<C::Param>,
{
    c.decode::<Defaults>(u, v)
}

/// `Mixed<z_q0, z_q3>`, affine: its validated decode is its own map (`frozen` with `lerp(h_range, u)` and
/// `lerp(v_range, v)` at `z_q0`, `z_q3`) then the decoder, at every point checked.
fn check_mixed_own_map(path: Path<Mixed<ZQ0, ZQ3, f64>>) {
    let frozen = [0.2, -0.3, 0.0, 0.1, -0.1, 0.0, 0.3, -0.2];
    let m = Mixed::<ZQ0, ZQ3, f64>::new(frozen, [-1.0, 1.5], [0.25, -0.75]);
    let v = validate(m, None).unwrap_or_else(|r| panic!("refused: {r}"));
    assert_eq!(v.kind(), ChartKind::Affine, "Mixed<z_q0, z_q3>'s kind");
    let mut outs = Vec::new();
    for (s, t) in [(0.0, 0.0), (0.2, 0.7), (0.9, 0.1), (1.0, 1.0)] {
        let out = path(&v, s, t);
        assert_eq!(
            out,
            m.decode::<Defaults, f64>(s, t),
            "the validated decode is not the chart's own map at ({s}, {t})"
        );
        outs.push(out);
    }
    assert!(
        outs.windows(2).all(|w| w[0] != w[1]),
        "the map is constant over the points: undiscriminating"
    );
}

#[test]
fn validated_decode_is_the_charts_own_map() {
    check_mixed_own_map(decode_path);
}

negative_control!(
    validated_decode_is_the_charts_own_map,
    "a decode path that reads the view's plane, not the validated chart",
    expected = "is not the chart's own map",
    check_mixed_own_map(plane_only)
);

#[test]
fn physical_axis_nonlinear() {
    // A derived quantity: `β` through its link, `z_β` freed from the slice.
    let beta = AxisDescriptor::derived(
        "β",
        Block::Config,
        Some(Coordinate::ZBeta),
        Residual {
            pins: 0,
            statement: "z_α is the other axis",
        },
    );
    check_nonlinear(
        decode_path,
        beta,
        frozen_but(&[Coordinate::ZAlpha, Coordinate::ZBeta]),
        vec![],
    );
    // An invariant: `E` into the momenta, beside a held `z_q1` and the seed.
    let energy = invariant(InvariantQuantity::E, Block::Momentum, config_mass());
    let slice = frozen_but(&[
        Coordinate::ZAlpha,
        Coordinate::ZQ0,
        Coordinate::ZQ1,
        Coordinate::ZQ2,
    ]);
    check_nonlinear(decode_path, energy, slice, vec![seed()]);
    // A kind-4 axis is nonlinear too, and an annotation axis beside a latent one leaves the chart affine.
    assert_eq!(burrau(EUCLID_NU).descriptor().kind(), ChartKind::Nonlinear);
    assert_eq!(one_annotation_seven().descriptor.kind(), ChartKind::Affine);
}

negative_control!(
    physical_axis_nonlinear,
    "a decode path that never calls Φ misses the physical-quantity axis",
    expected = "did not call Φ",
    check_nonlinear(
        plane_only,
        AxisDescriptor::derived(
            "β",
            Block::Config,
            Some(Coordinate::ZBeta),
            Residual {
                pins: 0,
                statement: "z_α is the other axis",
            },
        ),
        frozen_but(&[Coordinate::ZAlpha, Coordinate::ZBeta]),
        vec![],
    )
);

// ── REQ-SYS-013 ────────────────────────────────────────────────────────────────────────────────────────────────────

/// `chart` reaches resolve, with the uniform needs `(curve_tangent, invariant_targets)`, only once validated; refused
/// under `e_star` where the chart forbids it.
fn check_resolve<C: Authored>(chart: C, needs: (bool, bool), refused: Option<f64>) {
    let name = chart.name().to_owned();
    if let Some(e) = refused {
        let chart = validate(chart, Some(e));
        assert!(
            matches!(chart, Err(Refusal::View(_))),
            "{name} with E* = {e} reaches resolve"
        );
        return;
    }
    let v = validate(chart, None).unwrap_or_else(|r| panic!("{name} is refused: {r}"));
    let r = resolve(&v);
    assert_eq!(r.kind, v.kind());
    assert!(std::ptr::eq(r.chart, v.chart()));
    assert_eq!(
        (r.curve_tangent, r.invariant_targets),
        needs,
        "{name}: the uniforms its kinds demand"
    );
}

#[test]
fn validate_before_resolve() {
    check_resolve(latent(e(0), e(1)), (false, false), None);
    check_resolve(burrau(EUCLID_NU), (true, true), None);
    check_resolve(euclid(EUCLID_NU), (true, false), None);
    check_resolve(InvariantLE(invariant_params()), (false, true), None);
    // An invalid chart never yields the validated chart resolve takes.
    let mut chart = two_six();
    chart.descriptor.slice.pop();
    assert!(validate(chart, None).is_err());
    // A forbidding chart with a target is refused before resolve, Some(0) included (R-25).
    check_resolve(InvariantLE(invariant_params()), (false, true), Some(0.0));
}

negative_control!(
    validate_before_resolve,
    "a chart that allows η_E is not refused under E*",
    expected = "reaches resolve",
    check_resolve(latent(e(0), e(1)), (false, false), Some(0.0))
);

/// The block sets' algebra and the refusals' messages, which name the blocks.
fn check_messages(cases: &[(Refusal, &str)]) {
    for (refusal, text) in cases {
        assert_eq!(refusal.to_string(), *text, "the refusal's message");
    }
}

fn messages() -> Vec<(Refusal, &'static str)> {
    vec![
        (
            Refusal::UnderDetermined {
                blocks: config_mass(),
                pinned: 3,
                dof: 4,
            },
            "refused: {mass, config} is under-determined, 3 of its 4 DOF pinned",
        ),
        (
            Refusal::DoubleWritten {
                blocks: Block::Momentum.only(),
                pinned: 5,
                dof: 4,
            },
            "refused: {momentum} is double-written, 5 pins on its 4 DOF",
        ),
        (
            Refusal::InvariantNotDownstream {
                axis: "E",
                sector: Block::Config,
                depends_on: union(Block::Mass.only(), Block::Momentum.only()),
            },
            "refused: the invariant axis E solves into config but depends on {mass, momentum}, not all upstream of it",
        ),
        (Refusal::NoSweptAxis, "refused: neither axis is swept"),
    ]
}

#[test]
fn well_posedness_block_sets_and_messages() {
    let (mass, config) = (Block::Mass.only(), Block::Config.only());
    // A union of overlapping sets keeps the shared block.
    assert_eq!(union(config_mass(), config), config_mass());
    assert_eq!(union(config_mass(), mass), config_mass());
    assert_eq!(union(no_blocks(), no_blocks()), no_blocks());
    let momentum = Block::Momentum.only();
    assert_eq!(union(momentum, momentum), momentum);
    // Inclusion, a block present on neither side, on the right only, and missing on the right.
    let all = union(config_mass(), momentum);
    for (a, b, inside) in [
        (mass, mass, true),
        (mass, config_mass(), true),
        (config, config_mass(), true),
        (momentum, all, true),
        (mass, all, true),
        (config, union(config, momentum), true),
        (momentum, momentum, true),
        (config_mass(), mass, false),
        (all, config_mass(), false),
        (config, momentum, false),
    ] {
        assert_eq!(within(a, b), inside, "{a:?} within {b:?}");
    }
    check_messages(&messages());
    // Curves are one by their parameter.
    assert_eq!(NU_CURVE, NU_CURVE);
    assert_ne!(NU_CURVE, THETA_CURVE);
    // A kind-2 axis setting a control writes that control's direction.
    let alpha = AxisDescriptor::derived(
        "α",
        Block::Config,
        Some(Coordinate::ZAlpha),
        Residual {
            pins: 0,
            statement: "the slice",
        },
    );
    assert_eq!(alpha.direction(), Some(e(0)));
    assert_eq!(derived(Block::Mass, 0).direction(), None);
}

negative_control!(
    well_posedness_block_sets_and_messages,
    "a message naming the wrong blocks fails",
    expected = "the refusal's message",
    check_messages(&[(
        Refusal::NoSweptAxis,
        "refused: {config} is under-determined, 1 of its 2 DOF pinned"
    )])
);

/// A chart sweeping two kind-4 axes, `ν` and `θ`, both tying configuration and mass, with a rest start.
fn two_curves() -> Probe {
    let ties = config_mass();
    let mut chart = probe(
        [
            AxisDescriptor::curve("ν", ties, NU_CURVE),
            AxisDescriptor::curve("θ", ties, THETA_CURVE),
        ],
        vec![],
        vec![rest()],
    );
    chart.descriptor.coupling = Coupling {
        ties,
        collisions: ties,
    };
    chart
}

#[test]
fn well_posedness_two_curves_refused() {
    // Both embeds pin the same blocks: a double write, though either alone pins them once.
    check_refused(
        two_curves(),
        Refusal::DoubleWritten {
            blocks: config_mass(),
            pinned: 8,
            dof: 4,
        },
    );
    // Overlapping in the masses alone, the configuration held.
    let mut chart = two_curves();
    chart.descriptor.axes[1] = AxisDescriptor::curve("μ", Block::Mass.only(), THETA_CURVE);
    chart.descriptor.coupling.collisions = Block::Mass.only();
    check_refused(
        chart,
        Refusal::DoubleWritten {
            blocks: config_mass(),
            pinned: 6,
            dof: 4,
        },
    );
    // Disjoint tied blocks: each embed pins its own, accepted.
    let mut chart = two_curves();
    chart.descriptor.axes = [
        AxisDescriptor::curve("c", Block::Config.only(), NU_CURVE),
        AxisDescriptor::curve("m", Block::Mass.only(), THETA_CURVE),
    ];
    chart.descriptor.coupling.collisions = no_blocks();
    check_accepted(chart, 2, 6, "2-swept chart");
}

negative_control!(
    well_posedness_two_curves_refused,
    "one curve beside a kind-2 axis in its blocks, the δm strip's shape, is not refused",
    expected = "is not refused",
    check_refused(
        curved(derived(Block::Mass, 0), vec![], vec![rest()]),
        Refusal::DoubleWritten {
            blocks: config_mass(),
            pinned: 8,
            dof: 4,
        },
    )
);

/// Chart descriptors and well-posedness refusals.
/// - `well_posedness_*`: the fixtures 2 swept + 6 frozen and 1 swept + annotation + 7 frozen are
///   accepted, on several block placements and with the annotation axis on either side; a double-written block and an
///   under-determined block are each refused, in each of the ways Part 5 names (slice, residual convention, chart
///   convention, curve embed, annotation axis counted as a DOF); and, exhaustively over every pair of swept
///   coordinates and every subset of frozen coordinates, the validator accepts exactly the one slice that determines
///   all 8 DOF once. A count-only validator (8 pins, whichever) is the exhaustive test's control.
/// - `validator_invariant_downstream_*`: an invariant axis is accepted where every block it
///   depends on is upstream of the sector it solves into, and refused where any is the sector itself or downstream;
///   two invariants swept into one sector (`(L_z, E)`, `(L_z, K)`) solve jointly, one alone does not.
/// - `chart_descriptors_*`: every registered chart returns its descriptors and
///   validates; the shape sphere's spherical map is bijective, the whole sphere, each pixel its own system, its
///   exponential map's cap bijective too, here one straddling the equator; a `ν`-axis
///   chart is `DoubleCover` exactly when its range straddles the leg swap's fixed point `√2 − 1` (chart_reference §4.5,
///   ), the default Euclid range among them;
///   feasibility, coupling and annotation are as each chart's axes say; `E` and `L_z` are `conserved_along_flow`, `K`
///   is not; each axis carries the metadata of its kind.
/// - `physical_axis_nonlinear`: a physical-quantity axis makes the chart nonlinear, and the
///   decode path then goes through `Φ`.
/// - `validate_before_resolve`: every invalid chart, including one under a forbidden energy
///   override (every `Some`, `Some(0)` included), is refused by validation, so resolve, which takes only a
///   validated chart, never sees it; a valid one resolves to its own chart with the uniforms its kinds demand.
///
/// Each test has its negative control.
mod chart_descriptors {
    use std::cell::Cell;

    use engine::chart_authoring::axis::COORDINATES;
    use engine::chart_authoring::{
        resolve, validate, Authored, AxisDescriptor, AxisKind, Block, ChartDescriptor, ChartKind,
        Convention, Coupling, Frozen, InvariantMeta, InvariantQuantity, Refusal, Residual,
        ValidatedChart,
    };
    use engine::contract::sim_config::Plane;
    use kernel::chart::invariant::Invariant;
    use kernel::chart::mixed::{Alpha, Beta, Coordinate, PLambdaY, ZMu2, ZQ0, ZQ3};
    use kernel::chart::{
        BlockTouch, Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartOut,
        EuclidPlane, Float, InvariantLE, InvariantLK, Latent, MassSimplex, Mixed, ShapeMap,
        ShapeSphere, SystemImage, ValidationResult,
    };
    use kernel::decode::{self, Decoded};
    use kernel::generated::links::Defaults;
    use validation::negative_control;

    // ── A chart whose descriptor is the test's ─────────────────────────────────────────────────────────────────────────

    /// A chart carrying a hand-written descriptor, its `Φ` counting its calls and landing far from any plane the tests use.
    #[derive(Clone, Debug)]
    struct Hand {
        d: ChartDescriptor,
        calls: Cell<u32>,
    }

    impl Chart for Hand {
        type Param = f64;

        fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
            self.calls.set(self.calls.get() + 1);
            let k = |x: f64| <F as From<f64>>::from(x);
            ChartOut {
                z: decode::Latent::new([
                    k(0.7) - u * k(0.3),
                    k(-0.4) + v * k(0.2),
                    k(0.25),
                    k(-0.35),
                    k(0.45),
                    k(-0.15),
                    k(-0.6),
                    k(0.55),
                ]),
            }
        }

        fn name(&self) -> &str {
            "Hand"
        }

        fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
            ValidationResult::Valid
        }
    }

    impl Authored for Hand {
        fn descriptor(&self) -> ChartDescriptor {
            self.d.clone()
        }
    }

    fn touch(config: bool, momentum: bool, mass: bool) -> BlockTouch {
        BlockTouch {
            config,
            momentum,
            mass,
        }
    }

    const NONE: BlockTouch = BlockTouch {
        config: false,
        momentum: false,
        mass: false,
    };

    /// The coupling Part 5 implies: the blocks the curve axes tie, and on such a chart the blocks both axes write.
    fn coupling_of(axes: &[AxisDescriptor; 2]) -> Coupling {
        let mut ties = NONE;
        for a in axes {
            if a.kind() == Some(AxisKind::CoupledCurve) {
                let t = a.touches();
                ties = touch(
                    ties.config | t.config,
                    ties.momentum | t.momentum,
                    ties.mass | t.mass,
                );
            }
        }
        let (h, v) = (axes[0].touches(), axes[1].touches());
        let collisions = if ties.is_empty() {
            NONE
        } else {
            touch(
                h.config & v.config,
                h.momentum & v.momentum,
                h.mass & v.mass,
            )
        };
        Coupling { ties, collisions }
    }

    /// A hand chart, its flags declared as Part 5 has them for its axes.
    fn hand(axes: [AxisDescriptor; 2], slice: Vec<Frozen>, conventions: Vec<Convention>) -> Hand {
        Hand {
            d: ChartDescriptor {
                annotation: axes.iter().any(|a| a.is_annotation()),
                has_feasibility_boundary: axes.iter().any(|a| a.invariant_meta().is_some()),
                coupling: coupling_of(&axes),
                axes,
                slice,
                conventions,
                system_image: SystemImage::Bijective,
            },
            calls: Cell::new(0),
        }
    }

    fn z(c: Coordinate) -> AxisDescriptor {
        AxisDescriptor::coordinate("test", c)
    }

    fn freeze(cs: &[Coordinate]) -> Vec<Frozen> {
        cs.iter().copied().map(Frozen::Coordinate).collect()
    }

    fn all_but(except: &[Coordinate]) -> Vec<Coordinate> {
        COORDINATES
            .into_iter()
            .filter(|c| !except.contains(c))
            .collect()
    }

    use Coordinate::{ZAlpha, ZBeta, ZMu1, ZQ1, ZQ2};
    const Z_MU2: Coordinate = Coordinate::ZMu2;
    const Z_Q0: Coordinate = Coordinate::ZQ0;
    const Z_Q3: Coordinate = Coordinate::ZQ3;

    fn config_mass() -> BlockTouch {
        touch(true, false, true)
    }

    fn momentum_convention(pins: u32) -> Convention {
        Convention {
            block: Block::Momentum,
            pins,
            statement: "test: momentum pinned by a chart convention",
        }
    }

    /// A registered curve axis (the Euclid plane's `ν`, over configuration and mass): the validator reads only its
    /// metadata, and the test does not depend on the embed's representation.
    fn curve_axis() -> AxisDescriptor {
        EuclidPlane::<f64> {
            m_range: [1.0, 16.0],
            nu_range: [0.1, 0.9],
        }
        .descriptor()
        .axes
        .into_iter()
        .find(|a| a.kind() == Some(AxisKind::CoupledCurve))
        .expect("the Euclid plane's curve axis")
    }

    /// The validator's verdict on a hand chart, without an energy target.
    fn verdict(c: Hand) -> Result<ValidatedChart<Hand>, Refusal> {
        validate(c, None)
    }

    // ── the two accepted fixtures ───────────────────────────────────────────────────────────────────────

    fn check_accepted(c: Hand, swept: u32, frozen: u32, label: &str) {
        let v = verdict(c).unwrap_or_else(|r| panic!("a well-posed fixture is refused: {r}"));
        assert_eq!(v.swept(), swept, "swept count");
        assert_eq!(v.frozen(), frozen, "frozen count");
        assert_eq!(v.label(), label, "family label");
    }

    /// `(h, v)` swept on raw coordinates, the six others frozen.
    fn two_six(h: Coordinate, v: Coordinate) -> Hand {
        hand([z(h), z(v)], freeze(&all_but(&[h, v])), vec![])
    }

    #[test]
    fn well_posedness_two_swept_six_frozen() {
        // Across blocks, inside one block (config, momentum, mass), and an oblique latent pair with its complement.
        for (h, v) in [
            (ZBeta, Z_MU2),
            (ZAlpha, ZBeta),
            (ZQ1, Z_Q3),
            (ZMu1, Z_MU2),
            (Z_Q0, ZAlpha),
        ] {
            check_accepted(two_six(h, v), 2, 6, "2-swept chart");
        }
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let oblique = Latent {
            z0: [0.0; 8],
            q1: [s, 0.0, 0.0, 0.0, 0.0, 0.0, s, 0.0],
            q2: [0.0, 0.0, 0.0, s, -s, 0.0, 0.0, 0.0],
        };
        let v = validate(oblique, None)
            .unwrap_or_else(|r| panic!("an oblique latent plane is refused: {r}"));
        assert_eq!((v.swept(), v.frozen()), (2, 6));
    }

    negative_control!(
        well_posedness_two_swept_six_frozen,
        "a 2-swept chart freezing only 5 of the other 6 is not well-posed",
        expected = "a well-posed fixture is refused",
        check_accepted(
            hand(
                [z(ZBeta), z(Z_MU2)],
                freeze(&all_but(&[ZBeta, Z_MU2, ZQ2])),
                vec![]
            ),
            2,
            6,
            "2-swept chart",
        )
    );

    #[test]
    fn well_posedness_one_swept_annotation_seven_frozen() {
        let label = "1-swept family rendered in 2D";
        // The annotation axis on either side, the swept axis in each block.
        for c in [ZQ2, ZBeta, ZMu1] {
            check_accepted(
                hand(
                    [AxisDescriptor::annotation("ticks"), z(c)],
                    freeze(&all_but(&[c])),
                    vec![],
                ),
                1,
                7,
                label,
            );
            check_accepted(
                hand(
                    [z(c), AxisDescriptor::annotation("ticks")],
                    freeze(&all_but(&[c])),
                    vec![],
                ),
                1,
                7,
                label,
            );
        }
        // The Euclid shape: annotation beside a curve over config + mass, the momenta pinned by a rest convention.
        check_accepted(
            hand(
                [AxisDescriptor::annotation("m"), curve_axis()],
                vec![],
                vec![momentum_convention(4)],
            ),
            1,
            7,
            label,
        );
        // The annotation axis drives no DOF: no kind, no block, no direction.
        let a = AxisDescriptor::annotation("m");
        assert!(a.is_annotation());
        assert_eq!(a.kind(), None);
        assert!(a.touches().is_empty());
        assert_eq!(a.direction(), None);
    }

    negative_control!(
        well_posedness_one_swept_annotation_seven_frozen,
        "the annotation axis counted as a DOF (only 6 frozen) is not well-posed",
        expected = "a well-posed fixture is refused",
        check_accepted(
            hand(
                [AxisDescriptor::annotation("ticks"), z(ZQ2)],
                freeze(&all_but(&[ZQ2, Z_Q3])),
                vec![],
            ),
            1,
            7,
            "1-swept family rendered in 2D",
        )
    );

    // ── exhaustive "exactly once" ──────────────────────────────────────────────────────────────────────

    /// A pass under check: whether it accepts the chart.
    type Accepts = fn(Hand) -> bool;

    fn real(c: Hand) -> bool {
        verdict(c).is_ok()
    }

    /// (Only the control reads it.)
    #[cfg(feature = "controls")]
    /// A count-only validator: 8 pins in all, whichever DOF they land on. It accepts a coordinate written twice.
    fn count_only(c: Hand) -> bool {
        let swept = c.d.axes.iter().filter(|a| !a.is_annotation()).count();
        swept + c.d.slice.len() == 8
    }

    /// Every swept pair of raw coordinates, and every single swept beside an annotation axis, under every subset of the
    /// eight coordinates frozen: accepted exactly when the frozen set is the swept set's complement.
    fn check_exactly_once(accepts: Accepts) {
        let subsets = |mask: u32| -> Vec<Coordinate> {
            (0..8)
                .filter(|k| mask & (1 << k) != 0)
                .map(|k| COORDINATES[k])
                .collect()
        };
        let mut accepted = 0;
        for (i, &ci) in COORDINATES.iter().enumerate() {
            for (j, &cj) in COORDINATES.iter().enumerate() {
                if i == j {
                    continue;
                }
                let swept = (1u32 << i) | (1u32 << j);
                for mask in 0..256u32 {
                    let ok = accepts(hand([z(ci), z(cj)], freeze(&subsets(mask)), vec![]));
                    let want = mask == !swept & 0xff;
                    assert_eq!(
                    ok, want,
                    "swept z[{i}], z[{j}], frozen mask {mask:08b}: accepted = {ok}, the 8 DOF determined once = {want}"
                );
                    accepted += ok as u32;
                }
            }
            for mask in 0..256u32 {
                let ok = accepts(hand(
                    [AxisDescriptor::annotation("a"), z(ci)],
                    freeze(&subsets(mask)),
                    vec![],
                ));
                let want = mask == !(1u32 << i) & 0xff;
                assert_eq!(
                ok, want,
                "annotation + z[{i}], frozen mask {mask:08b}: accepted = {ok}, the 8 DOF determined once = {want}"
            );
                accepted += ok as u32;
            }
        }
        // 56 ordered pairs and 8 singles, each with exactly one well-posed slice.
        assert_eq!(accepted, 64, "accepted count");
    }

    #[test]
    fn well_posedness_exactly_once_exhaustive() {
        check_exactly_once(real);
    }

    negative_control!(
        well_posedness_exactly_once_exhaustive,
        "a count-only validator accepts a coordinate both swept and frozen",
        expected = "the 8 DOF determined once = false",
        check_exactly_once(count_only)
    );

    // ── a double-written block, refused ─────────────────────────────────────────────────────────────────

    fn double_written_fixtures() -> Vec<(&'static str, Hand)> {
        let mass_derived = |pins| {
            AxisDescriptor::derived(
                "m₀",
                Block::Mass,
                None,
                Residual {
                    pins,
                    statement: "test: hold m₁ = m₂",
                },
            )
        };
        vec![
            (
                "a swept coordinate also frozen",
                hand([z(ZAlpha), z(Z_Q0)], freeze(&COORDINATES), vec![]),
            ),
            (
                "a mass axis with its residual and both mass coordinates frozen",
                hand(
                    [mass_derived(1), z(Z_Q0)],
                    freeze(&[ZAlpha, ZBeta, ZQ1, ZQ2, Z_Q3, ZMu1]),
                    vec![],
                ),
            ),
            (
                "a coordinate written twice, another left free, the block's count balanced",
                hand(
                    [z(Z_Q0), z(ZQ1)],
                    freeze(&[ZAlpha, ZBeta, Z_Q0, ZQ2, ZMu1, Z_MU2]),
                    vec![],
                ),
            ),
            (
                "a momentum convention pinning the whole block beside a momentum axis",
                hand(
                    [z(ZAlpha), z(Z_Q0)],
                    freeze(&[ZBeta, ZMu1, Z_MU2]),
                    vec![momentum_convention(4)],
                ),
            ),
            (
                "a slice pin inside the blocks a curve's embed pins",
                hand(
                    [AxisDescriptor::annotation("m"), curve_axis()],
                    freeze(&[ZAlpha]),
                    vec![momentum_convention(4)],
                ),
            ),
            (
                "both axes on one coordinate",
                hand(
                    [z(ZBeta), z(ZBeta)],
                    freeze(&all_but(&[ZBeta, ZAlpha])),
                    vec![],
                ),
            ),
        ]
    }

    fn check_double_written(what: &str, c: Hand) {
        match verdict(c) {
            Err(Refusal::DoubleWritten { .. } | Refusal::DependentDirections { .. }) => {}
            Err(r) => panic!("{what}: refused, but not as double-written: {r}"),
            Ok(_) => panic!("{what}: not refused"),
        }
    }

    #[test]
    fn well_posedness_double_written_refused_on_hand_built_charts() {
        for (what, c) in double_written_fixtures() {
            check_double_written(what, c);
        }
    }

    negative_control!(
        well_posedness_double_written_refused_on_hand_built_charts,
        "the well-posed 2 + 6 fixture is not double-written",
        expected = "not refused",
        check_double_written("2 + 6", two_six(ZAlpha, Z_Q0))
    );

    // ── an under-determined block, refused ──────────────────────────────────────────────────────────────

    fn check_under_determined(what: &str, c: Hand, block: Block) {
        match verdict(c) {
            Err(Refusal::UnderDetermined { blocks, .. }) => {
                let has = match block {
                    Block::Mass => blocks.mass,
                    Block::Config => blocks.config,
                    Block::Momentum => blocks.momentum,
                };
                assert!(
                    has,
                    "{what}: the refusal names {blocks:?}, not the {block:?} block"
                );
            }
            Err(r) => panic!("{what}: refused, but not as under-determined: {r}"),
            Ok(_) => panic!("{what}: not refused"),
        }
    }

    #[test]
    fn well_posedness_under_determined_refused_on_hand_built_charts() {
        check_under_determined(
            "a mass coordinate left free",
            hand(
                [z(ZAlpha), z(Z_Q0)],
                freeze(&all_but(&[ZAlpha, Z_Q0, Z_MU2])),
                vec![],
            ),
            Block::Mass,
        );
        // A derived-in-block axis under-determines its 2D block: without a residual convention the leftover DOF is free.
        check_under_determined(
            "a derived config axis with no residual convention",
            hand(
                [
                    AxisDescriptor::derived(
                        "θ",
                        Block::Config,
                        None,
                        Residual {
                            pins: 0,
                            statement: "test: nothing pins the leftover",
                        },
                    ),
                    z(Z_Q0),
                ],
                freeze(&[ZQ1, ZQ2, Z_Q3, ZMu1, Z_MU2]),
                vec![],
            ),
            Block::Config,
        );
        check_under_determined(
            "an annotation axis read as a DOF (6 frozen beside it)",
            hand(
                [AxisDescriptor::annotation("a"), z(Z_Q0)],
                freeze(&all_but(&[Z_Q0, ZQ1])),
                vec![],
            ),
            Block::Momentum,
        );
        check_under_determined(
            "a curve with its momenta unpinned",
            hand(
                [AxisDescriptor::annotation("m"), curve_axis()],
                vec![],
                vec![momentum_convention(3)],
            ),
            Block::Momentum,
        );
        // A zero latent direction pins nothing: the plane leaves a DOF free.
        let flat = Latent {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        assert!(
            validate(flat, None).is_err(),
            "a zero latent direction: not refused"
        );
    }

    negative_control!(
        well_posedness_under_determined_refused_on_hand_built_charts,
        "the well-posed 2 + 6 fixture is not under-determined",
        expected = "not refused",
        check_under_determined("2 + 6", two_six(ZAlpha, Z_Q0), Block::Mass)
    );

    // ── Part 5: the declared flags agree with the axes ─────────────────────────────────────────────────

    fn check_flag_refused(what: &str, c: Hand) {
        assert!(
            matches!(verdict(c), Err(Refusal::Flag { .. })),
            "{what}: a misdeclared flag is not refused"
        );
    }

    fn invariant_into_momentum(q: InvariantQuantity) -> AxisDescriptor {
        AxisDescriptor::invariant("inv", InvariantMeta::new(q, Block::Momentum, config_mass()))
    }

    /// `E` into the momenta beside `z_α`: `z_β` and the masses frozen, three momentum DOF by convention.
    fn one_invariant() -> Hand {
        hand(
            [z(ZAlpha), invariant_into_momentum(InvariantQuantity::E)],
            freeze(&[ZBeta, ZMu1, Z_MU2]),
            vec![momentum_convention(3)],
        )
    }

    fn euclid_shape() -> Hand {
        hand(
            [AxisDescriptor::annotation("m"), curve_axis()],
            vec![],
            vec![momentum_convention(4)],
        )
    }

    #[test]
    fn well_posedness_flags_refused_on_hand_built_charts() {
        let mut c = one_invariant();
        c.d.has_feasibility_boundary = false;
        check_flag_refused("an invariant chart without its feasibility boundary", c);
        let mut c = two_six(ZAlpha, Z_Q0);
        c.d.has_feasibility_boundary = true;
        check_flag_refused("a feasibility boundary on a chart with no invariant", c);
        let mut c = euclid_shape();
        c.d.annotation = false;
        check_flag_refused("an annotation chart not declared annotation", c);
        let mut c = two_six(ZAlpha, Z_Q0);
        c.d.annotation = true;
        check_flag_refused("annotation declared with no annotation axis", c);
        let mut c = euclid_shape();
        c.d.coupling = Coupling {
            ties: NONE,
            collisions: NONE,
        };
        check_flag_refused("a curve chart declaring no coupling", c);
        // The well-declared ones pass.
        for c in [one_invariant(), euclid_shape()] {
            verdict(c).unwrap_or_else(|r| panic!("a well-declared chart is refused: {r}"));
        }
    }

    negative_control!(
        well_posedness_flags_refused_on_hand_built_charts,
        "an invariant chart declaring its boundary is well-declared",
        expected = "a misdeclared flag is not refused",
        check_flag_refused("well-declared", one_invariant())
    );

    // ── downstream, and the joint solve ─────────────────────────────────────────────────────────────────

    /// An invariant `E` solved into `sector`, reading `deps`, on an otherwise well-posed chart.
    fn invariant_chart(sector: Block, deps: BlockTouch) -> Hand {
        let inv =
            AxisDescriptor::invariant("E", InvariantMeta::new(InvariantQuantity::E, sector, deps));
        match sector {
            Block::Momentum => hand(
                [z(ZAlpha), inv],
                freeze(&[ZBeta, ZMu1, Z_MU2]),
                vec![momentum_convention(3)],
            ),
            Block::Config => hand(
                [inv, z(Z_Q0)],
                freeze(&[ZBeta, ZQ1, ZQ2, Z_Q3, ZMu1, Z_MU2]),
                vec![],
            ),
            Block::Mass => hand(
                [inv, z(Z_Q0)],
                freeze(&[ZAlpha, ZBeta, ZQ1, ZQ2, Z_Q3, Z_MU2]),
                vec![],
            ),
        }
    }

    fn check_downstream(sector: Block, deps: BlockTouch, downstream: bool) {
        match verdict(invariant_chart(sector, deps)) {
            Ok(_) => assert!(
                downstream,
                "an invariant into {sector:?} reading {deps:?} is accepted though not downstream"
            ),
            Err(Refusal::InvariantNotDownstream { .. }) => assert!(
                !downstream,
                "an invariant into {sector:?} reading {deps:?} is refused though downstream"
            ),
            Err(r) => {
                panic!("an invariant into {sector:?} reading {deps:?}: refused otherwise: {r}")
            }
        }
    }

    #[test]
    fn validator_invariant_downstream_refused_by_block_sets() {
        // The decoder factorises mass × config × momentum (design axiom 2); the invariants solve into the momenta, the
        // configuration and the masses read as fixed (§ "The four axis kinds", kind 3).
        check_downstream(Block::Momentum, config_mass(), true);
        check_downstream(Block::Momentum, touch(true, false, false), true);
        check_downstream(Block::Momentum, touch(false, false, true), true);
        // Its own sector, or a block downstream of it, is not upstream.
        check_downstream(Block::Momentum, touch(false, true, false), false);
        check_downstream(Block::Momentum, touch(true, true, true), false);
        check_downstream(Block::Config, touch(false, true, false), false);
        check_downstream(Block::Config, touch(true, false, false), false);
        check_downstream(Block::Config, touch(true, false, true), false);
        check_downstream(Block::Mass, touch(false, false, true), false);
        check_downstream(Block::Mass, touch(true, false, false), false);
        check_downstream(Block::Mass, touch(false, true, false), false);
    }

    negative_control!(
        validator_invariant_downstream_refused_by_block_sets,
        "E into the momenta reading the momenta is not downstream",
        expected = "refused though downstream",
        check_downstream(Block::Momentum, touch(false, true, false), true)
    );

    fn invariant_params() -> Invariant<f64> {
        Invariant {
            z_cfg: [-0.4, 0.6],
            z_mass: [0.3, -0.2],
            k_max: 2.0,
            gamma_k: 1.5,
        }
    }

    /// Whether the chart's single sector solve is joint, and over how many axes.
    fn check_joint<C: Authored>(c: C, joint: bool) {
        let name = c.name().to_owned();
        let v = validate(c, None).unwrap_or_else(|r| panic!("{name} refused: {r}"));
        let s = v.solves();
        assert_eq!(s.len(), 1, "{name}: one sector solve expected, got {s:?}");
        assert_eq!(s[0].sector, Block::Momentum, "{name}: the sector");
        assert_eq!(
            (s[0].joint, s[0].axes.len()),
            (joint, if joint { 2 } else { 1 }),
            "{name}: joint solve"
        );
    }

    #[test]
    fn validator_invariant_downstream_joint_solve_on_hand_built_charts() {
        check_joint(InvariantLE(invariant_params()), true);
        check_joint(InvariantLK(invariant_params()), true);
        // A hand (L_z, E): both into the momenta, the configuration and masses frozen, the seed's 2 DOF.
        check_joint(
            hand(
                [
                    invariant_into_momentum(InvariantQuantity::Lz),
                    invariant_into_momentum(InvariantQuantity::E),
                ],
                freeze(&[ZAlpha, ZBeta, ZMu1, Z_MU2]),
                vec![momentum_convention(2)],
            ),
            true,
        );
        // One invariant alone is not a joint solve.
        check_joint(one_invariant(), false);
        check_joint(
            Burrau {
                nu_range: [0.1, 0.3],
                k_max: 1.0,
                gamma_k: 2.0,
            },
            false,
        );
    }

    negative_control!(
        validator_invariant_downstream_joint_solve_on_hand_built_charts,
        "a single invariant is not a joint solve",
        expected = "joint solve",
        check_joint(one_invariant(), true)
    );

    // ── the registered charts' descriptors ──────────────────────────────────────────────────────────────

    /// What each registered chart declares, from the corpus: system_image, feasibility, annotation, the blocks its curve
    /// ties and the collisions flagged.
    struct Expect {
        image: SystemImage,
        feasibility: bool,
        annotation: bool,
        ties: BlockTouch,
        collisions: BlockTouch,
        swept: u32,
    }

    fn check_descriptor<C: Authored>(c: C, e: Expect) {
        let name = c.name().to_owned();
        let d = c.descriptor();
        assert_eq!(d.system_image, e.image, "{name}: system_image");
        assert_eq!(
            d.has_feasibility_boundary, e.feasibility,
            "{name}: has_feasibility_boundary"
        );
        assert_eq!(d.annotation, e.annotation, "{name}: annotation");
        assert_eq!(d.coupling.ties, e.ties, "{name}: coupling ties");
        assert_eq!(
            d.coupling.collisions, e.collisions,
            "{name}: coupling collisions"
        );
        let v = validate(c, None)
            .unwrap_or_else(|r| panic!("{name}: a registered chart is refused: {r}"));
        assert_eq!(v.swept(), e.swept, "{name}: swept");
    }

    fn plain(image: SystemImage, feasibility: bool) -> Expect {
        Expect {
            image,
            feasibility,
            annotation: false,
            ties: NONE,
            collisions: NONE,
            swept: 2,
        }
    }

    fn curve(image: SystemImage, feasibility: bool, collisions: BlockTouch) -> Expect {
        Expect {
            image,
            feasibility,
            annotation: false,
            ties: config_mass(),
            collisions,
            swept: 2,
        }
    }

    fn shape(map: ShapeMap) -> ShapeSphere<f64> {
        ShapeSphere {
            map,
            n0: [0.0, 1.0, 0.0],
            e1: [0.0, 0.0, 1.0],
            e2: [1.0, 0.0, 0.0],
            scale: 0.8,
            inertia: 2.0,
            phase: 0.3,
            z_mass: [-0.3, 0.4],
            z_mom: [0.0, -0.2, 0.3, 0.1],
        }
    }

    fn euclid(nu_range: [f64; 2]) -> EuclidPlane<f64> {
        EuclidPlane {
            m_range: [1.0, 16.0],
            nu_range,
        }
    }

    fn euclid_expect(image: SystemImage) -> Expect {
        Expect {
            image,
            feasibility: false,
            annotation: true,
            ties: config_mass(),
            collisions: NONE,
            swept: 1,
        }
    }

    fn burrau(nu_range: [f64; 2]) -> Burrau<f64> {
        Burrau {
            nu_range,
            k_max: 0.5,
            gamma_k: 1.0,
        }
    }

    /// chart_reference §4.5's default Euclid range.
    const FULL: [f64; 2] = [1.0 / 32.0, 31.0 / 32.0];

    #[test]
    fn chart_descriptors_registered() {
        use SystemImage::{Bijective, DoubleCover};
        check_descriptor(
            Latent {
                z0: [0.1; 8],
                q1: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5],
                q2: [0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            plain(Bijective, false),
        );
        // the shape sphere's spherical map is bijective, the whole sphere, each pixel its own system. The
        // exponential map's value is its cap's: `shape`'s n₀ = ŷ lies on the equator and
        // e₁ = ŵ, so its cap straddles it, and with no fold each pixel is its own system: bijective.
        check_descriptor(shape(ShapeMap::Spherical), plain(Bijective, false));
        check_descriptor(shape(ShapeMap::Exponential), plain(Bijective, false));
        // , chart_reference §4.5: a ν-axis chart is DoubleCover where its range straddles √2 − 1, the default
        // range among them; on one side, bijective.
        check_descriptor(euclid(FULL), euclid_expect(DoubleCover));
        check_descriptor(euclid([0.40, 0.43]), euclid_expect(DoubleCover));
        check_descriptor(euclid([0.42, 0.9]), euclid_expect(Bijective));
        check_descriptor(euclid([0.05, 0.41]), euclid_expect(Bijective));
        check_descriptor(burrau(FULL), curve(DoubleCover, true, NONE));
        check_descriptor(burrau([0.42, 0.9]), curve(Bijective, true, NONE));
        // The acute-angle charts fold the swap out: bijective. δm is a mass axis beside a curve tying the masses: a
        // same-block collision, flagged.
        let theta = [0.1, std::f64::consts::FRAC_PI_4];
        check_descriptor(
            BurrauThetaK {
                theta_range: theta,
                k_max: 1.0,
                gamma_k: 2.0,
            },
            curve(Bijective, true, NONE),
        );
        check_descriptor(
            BurrauThetaLz {
                theta_range: theta,
                k: 0.3,
                lz_fraction: 0.5,
            },
            curve(Bijective, true, NONE),
        );
        check_descriptor(
            BurrauThetaDeltaM {
                theta_range: theta,
                m_target: BurrauThetaDeltaM::equal_masses(),
            },
            curve(Bijective, false, touch(false, false, true)),
        );
        check_descriptor(InvariantLE(invariant_params()), plain(Bijective, true));
        check_descriptor(InvariantLK(invariant_params()), plain(Bijective, true));
        check_descriptor(
            MassSimplex {
                nu0: 0.3,
                eps_m: 1e-3,
            },
            plain(Bijective, false),
        );
        check_descriptor(
            Mixed::<Beta, PLambdaY, f64>::new([0.2; 8], [-1.0, 1.0], [-0.5, 0.5]),
            plain(Bijective, false),
        );
        check_descriptor(
            Mixed::<ZQ3, ZMu2, f64>::new([0.0; 8], [-1.0, 1.0], [-1.0, 1.0]),
            plain(Bijective, false),
        );
    }

    negative_control!(
        chart_descriptors_registered,
        "a ν range on one side of √2 − 1 is not DoubleCover",
        expected = "system_image",
        check_descriptor(euclid([0.42, 0.9]), euclid_expect(SystemImage::DoubleCover))
    );

    // ── conserved_along_flow, and each axis's metadata ──────────────────────────────────────────────────

    /// Every invariant axis of the charts: `E` and `L_z` conserved along the flow, `K` not.
    fn check_conserved(axes: &[AxisDescriptor], rule: fn(InvariantQuantity) -> Option<bool>) {
        let mut seen = 0;
        for a in axes {
            if let Some(i) = a.invariant_meta() {
                if let Some(want) = rule(i.quantity()) {
                    assert_eq!(
                        i.conserved_along_flow(),
                        want,
                        "{:?}: conserved_along_flow",
                        i.quantity()
                    );
                    seen += 1;
                }
            }
        }
        assert!(seen >= 5, "too few invariant axes read: {seen}");
    }

    fn part5(q: InvariantQuantity) -> Option<bool> {
        match q {
            InvariantQuantity::E | InvariantQuantity::Lz => Some(true),
            InvariantQuantity::K => Some(false),
            _ => None,
        }
    }

    fn invariant_axes() -> Vec<AxisDescriptor> {
        let mut axes = Vec::new();
        axes.extend(InvariantLE(invariant_params()).descriptor().axes);
        axes.extend(InvariantLK(invariant_params()).descriptor().axes);
        axes.extend(burrau(FULL).descriptor().axes);
        axes.extend(
            BurrauThetaLz {
                theta_range: [0.1, 0.7],
                k: 0.3,
                lz_fraction: 0.5,
            }
            .descriptor()
            .axes,
        );
        for q in [
            InvariantQuantity::E,
            InvariantQuantity::Lz,
            InvariantQuantity::K,
        ] {
            axes.push(invariant_into_momentum(q));
        }
        axes
    }

    #[test]
    fn chart_descriptors_conserved_along_flow_for_every_invariant_axis() {
        check_conserved(&invariant_axes(), part5);
    }

    negative_control!(
        chart_descriptors_conserved_along_flow_for_every_invariant_axis,
        "K read as conserved along the flow",
        expected = "conserved_along_flow",
        check_conserved(&invariant_axes(), |q| match q {
            InvariantQuantity::E | InvariantQuantity::Lz | InvariantQuantity::K => Some(true),
            _ => None,
        })
    );

    /// Which of Part 5's optional metadata (invariant, residual convention, curve) a kind carries.
    type Needs = fn(AxisKind) -> [bool; 3];

    /// Part 5: an invariant axis its invariant metadata, a derived-in-block one its residual convention, a curve its embed
    /// and tangent; a raw latent axis none.
    fn part5_needs(k: AxisKind) -> [bool; 3] {
        [
            k == AxisKind::CrossBlockInvariant,
            k == AxisKind::DerivedInBlock,
            k == AxisKind::CoupledCurve,
        ]
    }

    /// Each axis carries the metadata its kind needs, and none it doesn't (Part 5's list).
    fn check_fields(a: &AxisDescriptor, needs: Needs) {
        let n = a.name();
        let blocks = [a.touches().config, a.touches().momentum, a.touches().mass]
            .iter()
            .filter(|&&b| b)
            .count();
        match a.kind() {
            None => {
                assert!(a.is_annotation(), "{n}: no kind but not annotation-only");
                assert_eq!(blocks, 0, "{n}: an annotation axis touches a block");
            }
            Some(k) => {
                assert!(!a.is_annotation(), "{n}: a {k:?} axis is annotation-only");
                assert!(blocks >= 1, "{n}: a {k:?} axis touches no block");
                let [inv, res, cur] = needs(k);
                assert_eq!(a.invariant_meta().is_some(), inv, "{n}: invariant metadata");
                assert_eq!(a.residual().is_some(), res, "{n}: residual convention");
                assert_eq!(a.curve_meta().is_some(), cur, "{n}: curve metadata");
                match k {
                    AxisKind::RawLatent => {
                        assert!(
                            a.direction().is_some(),
                            "{n}: a raw latent axis without its direction"
                        )
                    }
                    AxisKind::DerivedInBlock => {
                        assert_eq!(blocks, 1, "{n}: a derived-in-block axis outside one block")
                    }
                    AxisKind::CrossBlockInvariant => {
                        let i = a.invariant_meta().unwrap();
                        assert_eq!(
                            a.touches(),
                            i.sector().only(),
                            "{n}: an invariant writes other than its sector"
                        );
                    }
                    AxisKind::CoupledCurve => {
                        assert!(blocks >= 2, "{n}: a curve slaving fewer than two blocks")
                    }
                }
            }
        }
    }

    fn all_registered_axes() -> Vec<AxisDescriptor> {
        let theta = [0.1, 0.7];
        let mut axes = invariant_axes();
        for d in [
            euclid(FULL).descriptor(),
            shape(ShapeMap::Spherical).descriptor(),
            shape(ShapeMap::Exponential).descriptor(),
            BurrauThetaK {
                theta_range: theta,
                k_max: 1.0,
                gamma_k: 2.0,
            }
            .descriptor(),
            BurrauThetaDeltaM {
                theta_range: theta,
                m_target: BurrauThetaDeltaM::equal_masses(),
            }
            .descriptor(),
            MassSimplex {
                nu0: 0.3,
                eps_m: 1e-3,
            }
            .descriptor(),
            Mixed::<Alpha, ZQ0, f64>::new([0.0; 8], [0.2, 1.2], [-1.0, 1.0]).descriptor(),
            Latent {
                z0: [0.0; 8],
                q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                q2: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            }
            .descriptor(),
        ] {
            axes.extend(d.axes);
        }
        axes
    }

    #[test]
    fn chart_descriptors_axis_fields_of_every_registered_axis() {
        let axes = all_registered_axes();
        let kinds: Vec<_> = axes.iter().map(|a| a.kind()).collect();
        for k in [
            None,
            Some(AxisKind::RawLatent),
            Some(AxisKind::DerivedInBlock),
            Some(AxisKind::CrossBlockInvariant),
            Some(AxisKind::CoupledCurve),
        ] {
            assert!(kinds.contains(&k), "no registered axis of kind {k:?} read");
        }
        for a in &axes {
            check_fields(a, part5_needs);
        }
    }

    negative_control!(
        chart_descriptors_axis_fields_of_every_registered_axis,
        "a reading where a derived-in-block axis carries no residual convention",
        expected = "residual convention",
        for a in &all_registered_axes() {
            check_fields(a, |k| {
                [
                    k == AxisKind::CrossBlockInvariant,
                    false,
                    k == AxisKind::CoupledCurve,
                ]
            });
        }
    );

    // ── a physical-quantity axis makes the chart nonlinear ──────────────────────────────────────────────

    fn plane() -> Plane {
        Plane {
            z0: [-0.2, 0.3, 0.1, 0.0, -0.1, 0.2, 0.1, -0.1],
            q1: [0.0, 0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.4],
        }
    }

    /// The decode path under check.
    type Path = fn(&ValidatedChart<Hand>, &Plane, f64, f64) -> Decoded<f64>;

    /// The shipped decode path: the validated chart's own map, then the decoder. It reads no plane; the plane is the
    /// faulty path's, which the check proves the shipped one is not.
    fn shipped(c: &ValidatedChart<Hand>, _: &Plane, u: f64, v: f64) -> Decoded<f64> {
        c.decode::<Defaults>(u, v)
    }

    /// A decode path that always takes the affine slice, never `Φ`.
    fn slice_only(_: &ValidatedChart<Hand>, p: &Plane, u: f64, v: f64) -> Decoded<f64> {
        Latent {
            z0: p.z0,
            q1: p.q1,
            q2: p.q2,
        }
        .decode::<Defaults, f64>(u, v)
    }

    /// `z_β, z_μ2` swept raw (affine); then the vertical axis made a physical quantity: the chart is nonlinear, its decode
    /// goes through `Φ` and lands on `Φ`'s decode, not the plane's.
    fn check_nonlinear(
        path: Path,
        physical: AxisDescriptor,
        slice: Vec<Frozen>,
        conv: Vec<Convention>,
    ) {
        let affine = verdict(two_six(ZBeta, Z_MU2)).unwrap();
        assert_eq!(affine.kind(), ChartKind::Affine, "the raw chart's kind");
        assert_eq!(
            resolve(&affine).kind,
            ChartKind::Affine,
            "the raw chart resolves affine"
        );

        assert!(
            physical.is_physical_quantity(),
            "the axis is a physical quantity"
        );
        let c = hand([z(ZBeta), physical], slice, conv);
        let v = verdict(c).unwrap_or_else(|r| panic!("the physical chart is refused: {r}"));
        assert_eq!(
            v.kind(),
            ChartKind::Nonlinear,
            "a physical-quantity axis's chart kind"
        );
        assert_eq!(
            resolve(&v).kind,
            ChartKind::Nonlinear,
            "it resolves nonlinear"
        );
        for (s, t) in [(0.2, 0.7), (0.9, 0.1)] {
            let before = v.chart().calls.get();
            let out = path(&v, &plane(), s, t);
            assert!(
                v.chart().calls.get() > before,
                "the decode path did not call Φ"
            );
            let phi = Hand {
                d: v.descriptor().clone(),
                calls: Cell::new(0),
            }
            .decode::<Defaults, f64>(s, t);
            assert_eq!(out, phi, "the decode path is not Φ then the decoder");
            assert_ne!(
                out,
                slice_only(&v, &plane(), s, t),
                "Φ's decode equals the plane's: undiscriminating"
            );
        }
    }

    fn mass_ratio() -> AxisDescriptor {
        AxisDescriptor::derived(
            "mass ratio",
            Block::Mass,
            Some(Z_MU2),
            Residual {
                pins: 0,
                statement: "test: z_μ1 held",
            },
        )
    }

    #[test]
    fn physical_axis_nonlinear_on_hand_built_charts() {
        // A derived quantity (a mass ratio) in place of z_μ2, z_μ1 still held.
        check_nonlinear(
            shipped,
            mass_ratio(),
            freeze(&all_but(&[ZBeta, Z_MU2])),
            vec![],
        );
        // An invariant (E into the momenta), the momenta's other three by convention.
        check_nonlinear(
            shipped,
            invariant_into_momentum(InvariantQuantity::E),
            freeze(&[ZAlpha, ZMu1, Z_MU2]),
            vec![momentum_convention(3)],
        );
        // The registered mixed charts: a derived axis is nonlinear, two latent coordinates affine.
        let derived = Mixed::<Alpha, ZQ3, f64>::new([0.0; 8], [0.2, 1.2], [-1.0, 1.0]).descriptor();
        assert_eq!(derived.kind(), ChartKind::Nonlinear, "Mixed<Alpha, ZQ3>");
        let raw = Mixed::<ZQ0, ZQ3, f64>::new([0.0; 8], [-1.0, 1.0], [-1.0, 1.0]).descriptor();
        assert_eq!(raw.kind(), ChartKind::Affine, "Mixed<ZQ0, ZQ3>");
        assert_eq!(
            InvariantLE(invariant_params()).descriptor().kind(),
            ChartKind::Nonlinear,
            "(L_z, E)"
        );
    }

    negative_control!(
        physical_axis_nonlinear_on_hand_built_charts,
        "a decode path that always takes the affine slice",
        expected = "did not call Φ",
        check_nonlinear(
            slice_only,
            mass_ratio(),
            freeze(&all_but(&[ZBeta, Z_MU2])),
            vec![]
        )
    );

    // ── validation before resolution ──────────────────────────────────────────────────────────────────────

    /// A validation pass under check.
    type Pass<C> = fn(C, Option<f64>) -> Result<ValidatedChart<C>, Refusal>;

    /// `chart` under `e_star` never reaches resolve: the pass refuses it, so there is no validated chart to hand over.
    fn check_unreachable<C: Authored>(pass: Pass<C>, chart: C, e_star: Option<f64>) {
        let name = chart.name().to_owned();
        if let Ok(v) = pass(chart, e_star) {
            let _ = resolve(&v);
            panic!("{name} under {e_star:?}: an invalid chart reached resolve");
        }
    }

    fn real_pass<C: Authored>(c: C, e: Option<f64>) -> Result<ValidatedChart<C>, Refusal> {
        validate(c, e)
    }

    /// A pass that drops the view's energy target (only the control reads it).
    #[cfg(feature = "controls")]
    fn no_energy<C: Authored>(c: C, _: Option<f64>) -> Result<ValidatedChart<C>, Refusal> {
        validate(c, None)
    }

    #[test]
    fn validate_before_resolve_on_hand_built_charts() {
        // Ill-posed charts of each kind.
        let mut bad: Vec<Hand> = double_written_fixtures()
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        bad.push(hand(
            [z(ZAlpha), z(Z_Q0)],
            freeze(&all_but(&[ZAlpha, Z_Q0, ZMu1])),
            vec![],
        ));
        bad.push(invariant_chart(Block::Momentum, touch(false, true, false)));
        let mut flag = one_invariant();
        flag.d.has_feasibility_boundary = false;
        bad.push(flag);
        for c in bad {
            check_unreachable(real_pass, c, None);
        }
        // the (L_z, E) and (L_z, K) charts under any energy override, Some(0) included.
        for e in [Some(0.0), Some(-0.0), Some(-1.25), Some(3.0)] {
            check_unreachable(real_pass, InvariantLE(invariant_params()), e);
            check_unreachable(real_pass, InvariantLK(invariant_params()), e);
        }
        // A valid chart resolves to itself, with the uniforms its kinds demand (lowering contract Part 5: "curve tangent /
        // invariant targets if kinds demand").
        let check = |name: &str,
                     kind: ChartKind,
                     tangent: bool,
                     targets: bool,
                     r: (ChartKind, bool, bool)| {
            assert_eq!(
                r,
                (kind, tangent, targets),
                "{name}: resolved (kind, curve tangent, invariant targets)"
            );
        };
        let v =
            validate(InvariantLE(invariant_params()), None).expect("(L_z, E) without an override");
        let r = resolve(&v);
        assert!(
            std::ptr::eq(r.chart, v.chart()),
            "resolve's chart is not the validated one"
        );
        check(
            "(L_z, E)",
            ChartKind::Nonlinear,
            false,
            true,
            (r.kind, r.curve_tangent, r.invariant_targets),
        );
        let v = validate(burrau(FULL), None).unwrap();
        let r = resolve(&v);
        check(
            "(ν, K)",
            ChartKind::Nonlinear,
            true,
            true,
            (r.kind, r.curve_tangent, r.invariant_targets),
        );
        let v = validate(euclid(FULL), None).unwrap();
        let r = resolve(&v);
        check(
            "Euclid",
            ChartKind::Nonlinear,
            true,
            false,
            (r.kind, r.curve_tangent, r.invariant_targets),
        );
        let latent = Latent {
            z0: [0.0; 8],
            q1: [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        };
        // The latent chart allows energy normalisation: an override is no refusal there.
        let v = validate(latent, Some(0.0)).expect("the latent chart under Some(0)");
        let r = resolve(&v);
        check(
            "latent",
            ChartKind::Affine,
            false,
            false,
            (r.kind, r.curve_tangent, r.invariant_targets),
        );
    }

    negative_control!(
        validate_before_resolve_on_hand_built_charts,
        "a validation pass that drops the energy target lets (L_z, E) under Some(0) through",
        expected = "an invalid chart reached resolve",
        check_unreachable(no_energy, InvariantLE(invariant_params()), Some(0.0))
    );
}

/// The shape sphere chart's system image under the spherical map.
/// - `chart_descriptors_spherical_bijective`: the shape sphere chart under the spherical
///   map is the whole sphere, each pixel its own system, so its `system_image` is `Bijective`, whatever its held masses,
///   momenta, `I` and `φ_f`; the descriptor validates. Its control reads the map as 's `NToOne(2)`, which must
///   fail. The exponential map's value is the and is not asserted here.
///
/// Each test has its negative control.
mod spherical_system_image {
    use engine::chart_authoring::{validate, Authored};
    use kernel::chart::{ShapeMap, ShapeSphere, SystemImage};
    use validation::decode_f32_eps::SplitMix;
    use validation::gauge::uniform;
    use validation::negative_control;

    /// A spherical shape-sphere chart with random held values and gauge.
    fn spherical(rng: &mut SplitMix) -> ShapeSphere<f64> {
        ShapeSphere {
            map: ShapeMap::Spherical,
            n0: [0.0, 0.0, 1.0],
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 1.0, 0.0],
            scale: 1.0,
            inertia: uniform(rng, 0.25, 4.0),
            phase: uniform(rng, -3.0, 3.0),
            z_mass: [uniform(rng, -3.0, 3.0), uniform(rng, -3.0, 3.0)],
            z_mom: [0, 1, 2, 3].map(|_| uniform(rng, -2.0, 2.0)),
        }
    }

    /// Every drawn spherical chart reports `want` and validates.
    fn check_spherical(want: SystemImage) {
        let mut rng = SplitMix::new(0x4387);
        for _ in 0..32 {
            let c = spherical(&mut rng);
            let image = c.descriptor().system_image;
            assert_eq!(
                image, want,
                "the spherical map's system_image is {image:?}, not {want:?}"
            );
            if let Err(r) = validate(c, None) {
                panic!("the spherical shape-sphere chart is refused: {r}");
            }
        }
    }

    #[test]
    fn chart_descriptors_spherical_bijective() {
        check_spherical(SystemImage::Bijective);
    }

    negative_control!(
        chart_descriptors_spherical_bijective,
        "the spherical map read as the n-to-1 with n = 2 must fail",
        expected = "system_image",
        check_spherical(SystemImage::NToOne(2))
    );
}
