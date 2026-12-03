//! The fragment's table route (`render::table_route`) against the CPU's backwards table and `place`, on the first
//! slice's three charts (the latent chart, the shape sphere's exponential map, the `(L_z, E)` chart), which have
//! generated forward code and are read here by the nearest-point route.
//!
//! **Setup, stated before any run.** 16 × 16 samples on the chart's square, none on a table node; a table of 64 × 64
//! nodes with 64 × 64 key cells; the fragment's search the `Scan(16)` route; `k = 4` Newton steps where the forward code
//! refines the seed (the count the CPU depth measurement uses). The reference is the CPU table (`Route::Scan(16)` and
//! `Route::Exhaustive`, f64) and `place` on the chart's own f64 forward map, seeded by the exhaustive node.
//!
//! **Criteria, written before the first run** (a value that was not measured is derived from a registered one, never
//! chosen here; the three calibrations are the proposal's, so these are provisional and say so):
//!
//! 1. *The search agrees with the CPU table* (`fragment_table_route_search`): for every sample the fragment's node is as
//!    near the state, measured in f64 on the CPU table's own node values, as the CPU `Scan(16)` answer, within
//!    [`AGREE`]: `d_gpu ≤ d_cpu + AGREE`. The measure is a distance, never a node index: f32 breaks a near tie the other
//!    way. [`AGREE`] is 16 f32 ulps at the blocks' scale, `16·ε₃₂·(1 + ‖q‖∞)`, taken at the worst scale of the fixtures
//!    (4), 3·10⁻⁵. Control: a table off by one node in the pack fails it.
//! 2. *Arm 1 (i), on the image, generated forward code* (`fragment_table_route_on_image`): for every sample not
//!    ill-conditioned, the state residual of the fragment's point, measured in f64 against the state's blocks, is at most
//!    `ε_res = eps_phys·ε₃₂` (the register's `eps_phys` at f32, 7.6·10⁻⁶: the round trip's own tolerance, provisional),
//!    and the error in chart coordinates is at most `ε_res/σ_min(J)`, `J` the chart's exact slopes at the true point. A
//!    sample is ill-conditioned where `ε_res/σ_min(J)` exceeds one node, `1/64`: not held to the bound, counted, reported
//!    beside its `σ_min`. Control: the seed returned unrefined (`k = 0`) fails the residual check; if it passed, the
//!    control is void and the run panics "void".
//! 3. *Arm 1 (ii), off the image* (`fragment_table_route_off_image`): the converged residual is reported as the
//!    projection distance beside `place`'s, never asserted against a bound. Convergence is asserted by first-order
//!    optimality, `‖P r‖/‖r‖ ≤ OPTIMALITY` at every sample whose residual exceeds `ε_res` (a sample at or under it is
//!    binned to arm 1 (i)): [`OPTIMALITY`] is 2⁻¹⁰, a provisional ceiling a step of f32 slopes (an eighth of a node) can
//!    reach. Not read as passing until the metric `W` and the nearest point's definitions are approved.
//!    Control: the unrefined seed fails it.
//! 4. *Arm 2, the table alone* (`fragment_table_route_table_alone`): the difference from `place` is reported in nodes and
//!    labelled; asserted only that the fragment's answer is the CPU table's node (criterion 1's check at `k = 0`).
//!    Control: as 1.
//!
//! 5. *The time reverse* (`fragment_table_route_time_reverse`): the states are the chart's own decodes with every momentum
//!    negated, which no node's forward value matches, so the fragment's search answers by the time reverse. Every sample
//!    must be answered by the reverse (`reversed` set) and, against the reversed block vector, within `ε_res`. Control: the
//!    unreversed states are answered by the direct search and fail the first check.
//!
//! Arm 3, a morph frame, is `engine`'s `fragment_table_route_morph`, which holds the blend.

use ledger::constants::EPS_PHYS;
use render::presets::DecodeChart;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::table_route::{measure, Fault, Offset, Row, Setup};

const SIDE: u32 = 16;
const TABLE: usize = 64;
const SCAN: u32 = 16;
const STEPS: u32 = 4;
/// Criterion 1's slack, in the blocks' metric.
const AGREE: f64 = 3e-5;
/// Criterion 3's first-order optimality ceiling, 2⁻¹⁰.
const OPTIMALITY: f64 = 1.0 / 1024.0;

const CHARTS: [DecodeChart; 3] = [
    DecodeChart::Latent,
    DecodeChart::ShapeSphere,
    DecodeChart::InvariantLE,
];

/// `ε_res` at f32.
fn eps_res() -> f64 {
    EPS_PHYS.number() * f64::from(f32::EPSILON)
}

fn setup(chart: DecodeChart, steps: u32, offset: Offset, fault: Fault) -> Setup {
    Setup {
        chart,
        side: SIDE,
        table: TABLE,
        keys: TABLE,
        scan: SCAN,
        steps,
        offset,
        fault,
        depth: None,
    }
}

fn run(chart: DecodeChart, steps: u32, offset: Offset, fault: Fault) -> Vec<Row> {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    measure(
        &setup(chart, steps, offset, fault),
        Some((gpu.device(), gpu.queue())),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

fn check_search(fault: Fault) {
    for chart in CHARTS {
        let rows = run(chart, 0, Offset::On, fault);
        let mut worst = f64::NEG_INFINITY;
        let mut same = 0;
        for (q, r) in rows.iter().enumerate() {
            worst = worst.max(r.node_distance - r.cpu_distance);
            same += usize::from((r.node_distance - r.cpu_distance).abs() <= f64::EPSILON);
            assert!(
                r.node_distance <= r.cpu_distance + AGREE,
                "{chart:?} sample {q}: the fragment's node is {:e} from the state, the CPU table's {:e}: over {AGREE:e}",
                r.node_distance,
                r.cpu_distance
            );
        }
        println!(
            "fragment_table_route_search {chart:?}: worst d_gpu − d_cpu {worst:.2e} (criterion {AGREE:e}); same distance {same} of {}",
            rows.len()
        );
    }
}

#[test]
fn fragment_table_route_search() {
    check_search(Fault::None);
}

negative_control!(
    fragment_table_route_search,
    "a table off by one node in the pack must fail the search's agreement with the CPU table",
    expected = "the fragment's node is",
    check_search(Fault::OffByOneNode)
);

/// Arm 1 (i): criterion 2 at `steps` Newton steps.
fn check_on_image(steps: u32) {
    let eps = eps_res();
    for chart in CHARTS {
        let rows = run(chart, steps, Offset::On, Fault::None);
        let (mut worst_res, mut worst_pos, mut ill) = (0.0f64, 0.0f64, 0);
        for (q, r) in rows.iter().enumerate() {
            let bound = eps / r.sigma_min;
            if bound.is_nan() || bound > 1.0 / TABLE as f64 {
                ill += 1;
                println!(
                    "fragment_table_route_on_image {chart:?} sample {q}: ill-conditioned, σ_min(J) = {:.3e}",
                    r.sigma_min
                );
                continue;
            }
            let position =
                ((r.point[0] - r.truth[0]).powi(2) + (r.point[1] - r.truth[1]).powi(2)).sqrt();
            worst_res = worst_res.max(r.residual);
            worst_pos = worst_pos.max(position / bound);
            assert!(
                r.residual <= eps,
                "{chart:?} sample {q}: the state residual {:e} is over ε_res {eps:e}",
                r.residual
            );
            assert!(
                position <= bound,
                "{chart:?} sample {q}: the chart point is {position:e} off, over ε_res/σ_min(J) = {bound:e}"
            );
        }
        assert!(
            ill < rows.len(),
            "{chart:?}: every sample is ill-conditioned, so nothing was held to the bound"
        );
        if steps > 0 {
            println!(
                "fragment_table_route_on_image {chart:?}: worst residual {worst_res:.2e} (ε_res {eps:.2e}); worst position error {worst_pos:.2e} of its bound; ill-conditioned {ill} of {}",
                rows.len()
            );
        }
    }
}

#[test]
fn fragment_table_route_on_image() {
    check_on_image(STEPS);
}

negative_control!(
    fragment_table_route_on_image,
    "the seed returned unrefined must fail the residual check; a control that passes is void",
    expected = "the state residual",
    {
        let passed = std::panic::catch_unwind(|| check_on_image(0)).is_ok();
        assert!(
            !passed,
            "void: the unrefined seed meets ε_res, so the control proves nothing"
        );
        check_on_image(0)
    }
);

/// Arm 1 (ii): criterion 3 at `steps` Newton steps.
fn check_off_image(steps: u32) {
    let eps = eps_res();
    for chart in CHARTS {
        let rows = run(chart, steps, Offset::Off, Fault::None);
        let (mut worst_opt, mut dist, mut binned, mut tested) = (0.0f64, 0.0f64, 0, 0);
        for (q, r) in rows.iter().enumerate() {
            if r.residual <= eps {
                binned += 1;
                continue;
            }
            tested += 1;
            dist = dist.max((r.residual - r.place_residual).abs());
            worst_opt = worst_opt.max(r.optimality);
            assert!(
                r.optimality <= OPTIMALITY,
                "{chart:?} sample {q}: first-order optimality {:e} is over {OPTIMALITY:e}",
                r.optimality
            );
        }
        println!(
            "fragment_table_route_off_image {chart:?}: tested {tested}, binned to on-image {binned}; worst optimality {worst_opt:.2e} (ceiling {OPTIMALITY:.2e}); worst |‖r‖ − place's| {dist:.2e} (reported, not asserted)"
        );
    }
}

#[test]
fn fragment_table_route_off_image() {
    check_off_image(STEPS);
}

negative_control!(
    fragment_table_route_off_image,
    "the unrefined seed must fail first-order optimality",
    expected = "first-order optimality",
    check_off_image(0)
);

/// Arm 2: the table alone, its difference from `place` reported in nodes and labelled; the answer is asserted to be the
/// CPU table's node.
fn check_table_alone(fault: Fault) {
    for chart in CHARTS {
        let rows = run(chart, 0, Offset::On, fault);
        let mut worst = 0.0f64;
        for (q, r) in rows.iter().enumerate() {
            let d = ((r.point[0] - r.place_point[0]).powi(2)
                + (r.point[1] - r.place_point[1]).powi(2))
            .sqrt();
            worst = worst.max(d * TABLE as f64);
            assert!(
                r.node_distance <= r.cpu_distance + AGREE,
                "{chart:?} sample {q}: the table alone's node is {:e} from the state, the CPU table's {:e}",
                r.node_distance,
                r.cpu_distance
            );
        }
        println!(
            "fragment_table_route_table_alone {chart:?} (no forward code, labelled, none asserted): worst distance from place {worst:.2} nodes"
        );
    }
}

#[test]
fn fragment_table_route_table_alone() {
    check_table_alone(Fault::None);
}

negative_control!(
    fragment_table_route_table_alone,
    "a table off by one node must fail the table alone's agreement with the CPU table",
    expected = "the table alone's node is",
    check_table_alone(Fault::OffByOneNode)
);

/// Criterion 5 on `offset`'s states.
fn check_time_reverse(offset: Offset) {
    let eps = eps_res();
    for chart in CHARTS {
        let rows = run(chart, STEPS, offset, Fault::None);
        for (q, r) in rows.iter().enumerate() {
            assert!(
                r.reversed,
                "{chart:?} sample {q}: the fragment did not answer by the time reverse"
            );
            assert!(
                r.residual <= eps,
                "{chart:?} sample {q}: the time-reverse residual {:e} is over ε_res {eps:e}",
                r.residual
            );
        }
        println!(
            "fragment_table_route_time_reverse {chart:?}: {} of {} samples answered by the reverse, worst residual {:.2e}",
            rows.iter().filter(|r| r.reversed).count(),
            rows.len(),
            rows.iter().map(|r| r.residual).fold(0.0, f64::max)
        );
    }
}

#[test]
fn fragment_table_route_time_reverse() {
    check_time_reverse(Offset::Reversed);
}

negative_control!(
    fragment_table_route_time_reverse,
    "states that are not time reverses must not be answered by the reverse search",
    expected = "did not answer by the time reverse",
    check_time_reverse(Offset::On)
);

// ── The module validates without a GPU ──────────────────────────────────────────────────────────────────────────────

fn validates(view: &str, chart: DecodeChart) -> Result<(), String> {
    let source = render::presets::module(view, render::bind::ViewOutput::Words, chart)?;
    let module = naga::front::wgsl::parse_str(&source).map_err(|e| e.emit_to_string(&source))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map(|_| ())
    .map_err(|e| e.emit_to_string(&source))
}

fn check_module(broken: bool) {
    for chart in DecodeChart::ALL {
        let mut view = render::presets::table_route::probe(0, SCAN, STEPS)
            .view()
            .to_owned();
        if broken {
            view = view.replace("tbl_find_one(q, scan)", "tbl_find_none(q, scan)");
        }
        if let Err(e) = validates(&view, chart) {
            panic!("the table route's module does not validate on {chart:?}: {e}");
        }
    }
}

#[test]
fn fragment_table_route_module() {
    check_module(false);
}

negative_control!(
    fragment_table_route_module,
    "a call to a function the module does not define must fail validation",
    expected = "does not validate",
    check_module(true)
);
