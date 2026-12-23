//! The shared prelude (`shaders/wgsl/lib/prelude.wgsl`, generated) and the presentation layer
//! (`shaders/wgsl/lib/present.wgsl`, hand-written), compiled for the GPU as a fragment stage and evaluated there against
//! their CPU mirror, `render::present`:
//! - REQ-RENDER-020: the prelude is the layout build step's output, not a hand file, and a custom node calling
//!   `ramp_viridis` compiles and runs (`prelude_generated_*`); the LUT ramps match matplotlib's published tables at
//!   their stops (R-122), and the grey ramp and hue wheel their definitions (`prelude_luts_*`).
//! - REQ-RENDER-084 (R-400; TASK-M1-17): `ramp_coolwarm` matches Moreland's checked-in table at its stops, interpolates
//!   between them as `ramp_viridis` does, and `t = ½` is the table's neutral (`ramp_coolwarm_*`).
//! - REQ-RENDER-021: `range_norm` against the CPU reference, in and out of range, with `auto_range` on and off; out of
//!   range clamps under the fixed range (`range_norm_*`).
//! - REQ-TOOL-009, REQ-TOOL-122: each `dbg_*` helper returns its defined colour for fixture inputs; `dbg_sentinel(-1.0,
//!   p)` is the ramp's colour for −1.0; the absence NaN's bits draw `debug_invalid(p)`, the hatch (R-136)
//!   (`dbg_helpers_*`).
//! - REQ-COL-055: the proposed hatch's pattern and colours, each colour farther in OKLab from every palette entry, every
//!   LUT of colour_composition §7.1 included, than the flat magenta R-16 kept (`dbg_helpers_hatch_*`).
//!
//! Each GPU check takes the WGSL as text, so its control runs the same check on the text with one mutation and shows
//! it fails (pitfalls §9). Each CPU check takes the mirror's function, so its control runs it on a wrong one.

use std::path::Path;

use ledger::constants::{HUE_WHEEL_C, HUE_WHEEL_L};
use ledger::gen::{self, prelude};
use render::present::{self, Rgb};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

use super::palettes;
use palettes::hex;

/// The test entry appended to the prelude and the presentation layer.
const ENTRY: &str = include_str!("prelude_entry.wgsl");

/// `prelude_entry.wgsl`'s target width, in cases per row.
const CASE_WIDTH: usize = 64;

/// A custom colour node (render contract Part 2: custom is an occupant, through the one compile path): it calls the
/// prelude's `ramp_viridis`, as any node may (render_gui_spec §10.1).
const CUSTOM_NODE: &str = r"
fn colour_custom(t: f32) -> vec3<f32> { return ramp_viridis(t); }

@group(2) @binding(0) var<storage, read> custom_t: array<f32>;

@fragment
fn t_custom(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    return vec4<u32>(bitcast<vec3<u32>>(colour_custom(custom_t[u32(pos.x)])), 0u);
}
";

/// The f32 unit roundoff, `2⁻²⁴`.
const U: f64 = f32::EPSILON as f64 / 2.0;

/// The worst-case error of an f32 `srgb_to_linear` on the GPU against the f64 transfer, absolute, for an encoded value
/// in [0, 1], from WGSL's stated accuracies (WGSL § "Floating Point Accuracy"): `pow(x, 2.4)` is inherited from
/// `exp2(2.4 · log2(x))`; for `x = (c + 0.055)/1.055` in [0.04, 1], `log2(x)` lies in [−4.7, 0] and is within
/// `3 · 2⁻²¹` (3 ULP, or `2⁻²¹` absolute on [0.5, 2]), so the exponent is within `7.2e-6` and the result within
/// `ln 2 · 7.2e-6 = 5.0e-6` relative from it; `exp2` adds `3 + 2·|2.4 · log2 x|` ≤ 26 ULP, `3.1e-6`. The input's own
/// rounding (the stop's f32, the interpolation, `+ 0.055` and `/ 1.055`, a few `U`) moves the result by less than
/// `2.4 · 4U = 5.7e-7` relative. The linear segment, `c / 12.92`, is within 2.5 ULP. The value is at most 1, so the
/// absolute bound is the relative one: `8.7e-6`, rounded up to `1e-5`.
const SRGB_DECODE_BOUND: f64 = 1e-5;

/// WGSL's absolute error bound on `cos` and `sin` over [−π, π] (WGSL § "Floating Point Accuracy"): `2⁻¹¹`.
const TRIG_BOUND: f64 = 1.0 / 2048.0;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn read(rel: &str) -> String {
    let path = root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The checked-in prelude, then the presentation layer: the shared library a fragment node is assembled after.
fn library() -> String {
    format!(
        "{}\n{}",
        read(prelude::PATH),
        read("crates/render/shaders/wgsl/lib/present.wgsl")
    )
}

/// The WGSL the GPU checks read, with at most one mutation, a control's: `from` replaced by `to`, which the text must
/// contain.
#[derive(Clone, Copy, Debug)]
struct Text {
    from: &'static str,
    to: &'static str,
}

/// The WGSL as it is.
fn as_is() -> Text {
    Text { from: "", to: "" }
}

/// The WGSL with `from` replaced by `to`: a control's one mutation.
#[cfg(feature = "controls")]
fn mutated(from: &'static str, to: &'static str) -> Text {
    Text { from, to }
}

impl Text {
    fn apply(self, text: String) -> String {
        if self.from.is_empty() {
            return text;
        }
        assert!(
            text.contains(self.from),
            "the mutation's target `{}` is not in the WGSL",
            self.from
        );
        text.replace(self.from, self.to)
    }
}

fn gpu() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
}

/// `source` parsed and validated by naga with every capability; an error panics, rendered against the source.
fn validate(source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
}

/// One case of `prelude_entry.wgsl`: its operation and up to seven argument words.
#[derive(Clone, Copy, Debug)]
struct Case {
    op: u32,
    args: [u32; 7],
}

const RANGE_NORM: u32 = 1;
const RAMP_VIRIDIS: u32 = 2;
const RAMP_TWILIGHT: u32 = 3;
const RAMP_GREY: u32 = 4;
const HUE_WHEEL: u32 = 5;
const DEBUG_INVALID: u32 = 6;
const DBG_CAT: u32 = 7;
const DBG_LIN: u32 = 8;
const DBG_LOG: u32 = 9;
const DBG_FLAG: u32 = 10;
const DBG_HASH: u32 = 11;
const DBG_SENTINEL: u32 = 12;
const SRGB_TO_LINEAR: u32 = 13;
const LINEAR_TO_SRGB: u32 = 14;
const RAMP_COOLWARM: u32 = 15;

fn f(x: f32) -> u32 {
    x.to_bits()
}

fn case(op: u32, args: &[u32]) -> Case {
    let mut a = [0; 7];
    a[..args.len()].copy_from_slice(args);
    Case { op, args: a }
}

/// Each case evaluated on the GPU by `prelude_entry.wgsl` after the library, `text` applied to the whole module: one
/// draw, a pixel per case, its four result words.
fn run(gpu: &GpuHarness, text: Text, cases: &[Case]) -> Vec<[u32; 4]> {
    let module = text.apply(format!("{}\n{ENTRY}", library()));
    validate(&module);
    let words: Vec<u32> = cases
        .iter()
        .flat_map(|c| {
            [
                c.op, c.args[0], c.args[1], c.args[2], c.args[3], c.args[4], c.args[5], c.args[6],
            ]
        })
        .collect();
    let rows = cases.len().div_ceil(CASE_WIDTH);
    let kernel = gpu
        .fragment(
            &module,
            "t_prelude",
            &[&[], &[], &[BindingKind::Storage]],
            CASE_WIDTH as u32,
            rows as u32,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let pixels = kernel
        .draw(&[&[], &[], &[&words]])
        .unwrap_or_else(|e| panic!("{e}"));
    pixels[..cases.len()].to_vec()
}

/// The pixel centre of case `k`'s pixel, its `@builtin(position).xy`.
fn centre(k: usize) -> [f64; 2] {
    [(k % CASE_WIDTH) as f64 + 0.5, (k / CASE_WIDTH) as f64 + 0.5]
}

fn rgb_of(p: [u32; 4]) -> Rgb {
    [0, 1, 2].map(|c| f64::from(f32::from_bits(p[c])))
}

/// Each channel of the GPU's `got` within `bound[c]` of the CPU's `want`, or a panic naming `what`.
fn check_rgb(what: &str, got: [u32; 4], want: Rgb, bound: Rgb) {
    let g = rgb_of(got);
    for c in 0..3 {
        assert!(
            (g[c] - want[c]).abs() <= bound[c],
            "{what}: the shader's channel {c} is {} and the CPU mirror's {}, beyond the bound {:e}",
            g[c],
            want[c],
            bound[c]
        );
    }
}

/// The largest change in a linear-RGB channel of a LUT ramp per unit `t`: the steepest step between stops times
/// `N − 1`, times the sRGB decode's steepest slope, `2.4/1.055`.
fn ramp_slope(stops: &[Rgb]) -> f64 {
    let step = stops
        .windows(2)
        .flat_map(|w| (0..3).map(move |c| (w[1][c] - w[0][c]).abs()))
        .fold(0.0, f64::max);
    step * (stops.len() - 1) as f64 * 2.4 / 1.055
}

/// The worst-case error of an f32 OKLCH colour on the GPU (`oklch_to_linear(l, c, turns)`) against the f64 one, per
/// channel, its hue already off by up to `dturns` turns: `a` and `b` are off by `c·(2⁻¹¹ + 2π·dturns)` (WGSL's `cos`
/// and `sin` over [−π, π], and the hue); `lms'` by its row of `M₂⁻¹` on them, plus `4U` of its rounding; cubing
/// multiplies that by `3·lms'²` (taken at its largest, the f64 value plus the error), plus `3U` relatively; `M₁⁻¹`
/// sums the three with its absolute coefficients, plus `6U` of each term; and the result's own rounding.
fn oklch_bound(l: f64, c: f64, turns: f64, dturns: f64) -> Rgb {
    let lab_to_lms = [
        [1.0, 0.3963377774, 0.2158037573],
        [1.0, -0.1055613458, -0.0638541728],
        [1.0, -0.0894841775, -1.2914855480],
    ];
    let h = std::f64::consts::TAU * turns;
    let (a, b) = (c * h.cos(), c * h.sin());
    let dab = c * (TRIG_BOUND + std::f64::consts::TAU * dturns) + 2.0 * U;
    let dlms: Vec<f64> = lab_to_lms
        .iter()
        .map(|row| {
            let v = row[0] * l + row[1] * a + row[2] * b;
            let dv = (row[1].abs() + row[2].abs()) * dab + 4.0 * U * (l + a.abs() + b.abs());
            let top = v.abs() + dv;
            3.0 * top * top * dv + 3.0 * U * top * top * top
        })
        .collect();
    present::LMS_TO_LINEAR.map(|row| {
        let lms_top = 1.5;
        (0..3)
            .map(|j| row[j].abs() * (dlms[j] + 6.0 * U * lms_top))
            .sum::<f64>()
            + 4.0 * U
    })
}

fn same(x: f64) -> Rgb {
    [x; 3]
}

// ── prelude_generated (REQ-RENDER-020) ────────────────────────────────────────────────────────────────────────────

/// The checked-in prelude `on_disk` is the layout build step's output: `cargo xtask codegen`'s emitters write it at
/// `prelude::PATH` from the layout table, and its first line says so.
fn check_generated(on_disk: &str) {
    let files = gen::generate(&ledger::layout(), gen::EMITTERS).expect("the layout generates");
    let emitted = files
        .iter()
        .find(|g| g.path.ends_with(prelude::PATH))
        .expect("the emitters write the prelude");
    assert!(
        emitted.contents == on_disk,
        "the checked-in prelude is not the emitters' output: run `cargo xtask codegen`"
    );
    assert!(
        on_disk.starts_with("// Generated by `cargo xtask codegen` from the layout table"),
        "the prelude does not say it is generated"
    );
}

#[test]
fn prelude_generated_by_the_layout_step() {
    check_generated(&read(prelude::PATH));
}

negative_control!(
    prelude_generated_by_the_layout_step,
    "a hand edit to the checked-in prelude must fail the check",
    expected = "is not the emitters' output",
    check_generated(&read(prelude::PATH).replace("ramp_viridis", "ramp_viridis_hand"))
);

/// A custom node calling `ramp_viridis`, appended to the library, `text` applied, compiles (naga and the GPU) and
/// returns the CPU mirror's colour at each of `ts`.
fn check_custom_node(gpu: &GpuHarness, text: Text, ts: &[f32]) {
    let module = text.apply(format!("{}\n{CUSTOM_NODE}", library()));
    validate(&module);
    let kernel = gpu
        .fragment(
            &module,
            "t_custom",
            &[&[], &[], &[BindingKind::Storage]],
            ts.len() as u32,
            1,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let words: Vec<u32> = ts.iter().map(|t| t.to_bits()).collect();
    let pixels = kernel
        .draw(&[&[], &[], &[&words]])
        .unwrap_or_else(|e| panic!("{e}"));
    let slope = ramp_slope(&present::viridis_stops());
    for (&t, &p) in ts.iter().zip(&pixels) {
        let want = present::ramp_viridis(f64::from(t));
        check_rgb(
            &format!("custom node at t = {t}"),
            p,
            want,
            same(SRGB_DECODE_BOUND + slope * 4.0 * U),
        );
    }
}

const CUSTOM_TS: [f32; 6] = [0.0, 0.1, 0.25, 0.5, 0.875, 1.0];

#[test]
fn prelude_generated_custom_node_calling_ramp_viridis_compiles() {
    check_custom_node(&gpu(), as_is(), &CUSTOM_TS);
}

negative_control!(
    prelude_generated_custom_node_calling_ramp_viridis_compiles,
    "a prelude without ramp_viridis must fail to compile the custom node",
    expected = "ramp_viridis",
    check_custom_node(
        &gpu(),
        mutated("fn ramp_viridis(", "fn ramp_viridis_gone("),
        &CUSTOM_TS
    )
);

// ── range_norm (REQ-RENDER-021) ───────────────────────────────────────────────────────────────────────────────────

/// One `range_norm` case: `(x, lo, hi, auto_range, meas)`.
type RangeCase = (f32, f32, f32, bool, [f32; 2]);

/// In and out of the range, auto off and on, an inverted range and a degenerate one.
const RANGE_CASES: [RangeCase; 14] = [
    (5.0, 0.0, 10.0, false, [0.0, 0.0]),
    (2.5, 0.0, 10.0, false, [100.0, 200.0]),
    (0.0, 0.0, 10.0, false, [0.0, 0.0]),
    (10.0, 0.0, 10.0, false, [0.0, 0.0]),
    (-3.0, 0.0, 10.0, false, [0.0, 0.0]),
    (25.0, 0.0, 10.0, false, [-1.0, 100.0]),
    (0.3, 0.0, 1.0, false, [0.0, 0.0]),
    (150.0, 0.0, 10.0, true, [100.0, 200.0]),
    (5.0, 0.0, 10.0, true, [100.0, 200.0]),
    (250.0, 0.0, 10.0, true, [100.0, 200.0]),
    (-0.75, 0.0, 1.0, true, [-1.0, -0.5]),
    (2.0, 10.0, 0.0, false, [0.0, 0.0]),
    (3.0, 4.0, 4.0, false, [0.0, 0.0]),
    (3.0, 0.0, 10.0, true, [7.0, 7.0]),
];

/// The f32 `range_norm`'s worst-case error against the f64 reference: the two subtractions within `U` of their
/// operands' magnitudes, the division within 2.5 ULP (`5U` relative), the clamp exact.
fn range_norm_bound(x: f32, l: f32, h: f32) -> f64 {
    let (x, l, h) = (f64::from(x), f64::from(l), f64::from(h));
    let d = (h - l).abs();
    if d == 0.0 {
        return 0.0;
    }
    (2.0 * U * (x.abs() + l.abs()) + 2.0 * U * (h.abs() + l.abs())) / d + 5.0 * U
}

/// `range_norm` on the GPU, `text` applied, against `reference` for every case.
fn check_range_norm(
    gpu: &GpuHarness,
    text: Text,
    reference: fn(f64, f64, f64, bool, [f64; 2]) -> f64,
) {
    let cases: Vec<Case> = RANGE_CASES
        .iter()
        .map(|&(x, lo, hi, a, m)| {
            case(
                RANGE_NORM,
                &[f(x), f(lo), f(hi), u32::from(a), f(m[0]), f(m[1])],
            )
        })
        .collect();
    let got = run(gpu, text, &cases);
    for (&(x, lo, hi, a, m), p) in RANGE_CASES.iter().zip(got) {
        let want = reference(
            f64::from(x),
            f64::from(lo),
            f64::from(hi),
            a,
            m.map(f64::from),
        );
        let (l, h) = if a { (m[0], m[1]) } else { (lo, hi) };
        let g = f64::from(f32::from_bits(p[0]));
        assert!(
            (g - want).abs() <= range_norm_bound(x, l, h),
            "range_norm({x}, {lo}, {hi}, {a}, {m:?}): the shader gives {g}, the reference {want}"
        );
    }
}

#[test]
fn range_norm_matches_the_cpu_reference() {
    check_range_norm(&gpu(), as_is(), present::range_norm);
}

negative_control!(
    range_norm_matches_the_cpu_reference,
    "a range_norm that ignores auto_range must disagree with the reference",
    expected = "the shader gives",
    check_range_norm(
        &gpu(),
        mutated("let l = select(lo, meas.x, auto_range);", "let l = lo;"),
        present::range_norm
    )
);

/// `range_norm`'s arguments in f64: `(x, lo, hi, auto_range, meas)`.
type RangeArgs = (f64, f64, f64, bool, [f64; 2]);

/// The CPU reference's values on fixture inputs (render_gui_spec §10.1): the fixed range maps linearly and clamps out
/// of range; auto uses `meas` and ignores `lo` and `hi`; a degenerate range reads 0 (R-72).
fn check_range_norm_fixtures(range_norm: fn(f64, f64, f64, bool, [f64; 2]) -> f64) {
    let fixtures: [(RangeArgs, f64); 10] = [
        ((5.0, 0.0, 10.0, false, [100.0, 200.0]), 0.5),
        ((2.5, 0.0, 10.0, false, [0.0, 0.0]), 0.25),
        ((-3.0, 0.0, 10.0, false, [-10.0, 0.0]), 0.0),
        ((25.0, 0.0, 10.0, false, [0.0, 100.0]), 1.0),
        ((150.0, 0.0, 10.0, true, [100.0, 200.0]), 0.5),
        ((5.0, 0.0, 10.0, true, [100.0, 200.0]), 0.0),
        ((250.0, 0.0, 10.0, true, [100.0, 200.0]), 1.0),
        ((2.0, 10.0, 0.0, false, [0.0, 0.0]), 0.8),
        ((3.0, 4.0, 4.0, false, [0.0, 1.0]), 0.0),
        ((3.0, 0.0, 10.0, true, [7.0, 7.0]), 0.0),
    ];
    for ((x, lo, hi, a, m), want) in fixtures {
        let got = range_norm(x, lo, hi, a, m);
        assert!(
            (got - want).abs() < 1e-12,
            "range_norm({x}, {lo}, {hi}, {a}, {m:?}) is {got}, not {want}"
        );
    }
}

#[test]
fn range_norm_fixed_clamps_and_auto_uses_meas() {
    check_range_norm_fixtures(present::range_norm);
}

negative_control!(
    range_norm_fixed_clamps_and_auto_uses_meas,
    "a range_norm that does not clamp must miss the fixtures",
    expected = "not 0",
    check_range_norm_fixtures(|x, lo, hi, _, _| (x - lo) / (hi - lo))
);

// ── prelude_luts (R-122; REQ-RENDER-020) ──────────────────────────────────────────────────────────────────────────

/// A published table: its source, and its length, first and last stops, a middle stop and the sum of every component,
/// as the source writes them.
struct Published {
    source: &'static str,
    len: usize,
    first: Rgb,
    middle: (usize, Rgb),
    last: Rgb,
    sum: f64,
}

/// matplotlib 3.8.0's published tables (`_cm_listed.py`).
const MATPLOTLIB: &str = "matplotlib's published table";

const VIRIDIS: Published = Published {
    source: MATPLOTLIB,
    len: 256,
    first: [0.267004, 0.004874, 0.329415],
    middle: (127, [0.128729, 0.563265, 0.551229]),
    last: [0.993248, 0.906157, 0.143936],
    sum: 331.7005179999998,
};

const TWILIGHT: Published = Published {
    source: MATPLOTLIB,
    len: 510,
    first: [0.8857501584075443, 0.8500092494306783, 0.8879736506427196],
    middle: (
        127,
        [0.38407269378943537, 0.46139018782416635, 0.7309466543290268],
    ),
    last: [0.8857115512284565, 0.8500218611585632, 0.8857253899008712],
    sum: 767.1852642362104,
};

/// `stops` are the published table `p`.
fn check_published(name: &str, stops: &[Rgb], p: &Published) {
    assert_eq!(stops.len(), p.len, "{name}: the data file's stop count");
    let sum: f64 = stops.iter().flatten().sum();
    assert!(
        stops[0] == p.first
            && stops[p.middle.0] == p.middle.1
            && stops[p.len - 1] == p.last
            && (sum - p.sum).abs() < 1e-9,
        "{name}: the data file is not {}",
        p.source
    );
}

/// `lut`'s ramp on the GPU, `text` applied, at every stop `k/(N − 1)`: within the decode's bound of the published
/// stop, decoded; and the CPU mirror's ramp at the stop is the stop, decoded.
fn check_lut_stops(gpu: &GpuHarness, text: Text, op: u32, stops: &[Rgb], name: &str) {
    let last = (stops.len() - 1) as f64;
    let ts: Vec<f32> = (0..stops.len()).map(|k| (k as f64 / last) as f32).collect();
    let cases: Vec<Case> = ts.iter().map(|&t| case(op, &[f(t)])).collect();
    let got = run(gpu, text, &cases);
    let slope = ramp_slope(stops);
    for (k, (&t, p)) in ts.iter().zip(got).enumerate() {
        let want = present::srgb_to_linear3(stops[k]);
        // t = k/(N − 1) rounded to f32 is within U of it, and the shader's x = t·(N − 1) within 2U·(N − 1) of k.
        let dt = 2.0 * U * last;
        check_rgb(
            &format!("{name} at stop {k}"),
            p,
            want,
            same(SRGB_DECODE_BOUND + slope * dt),
        );
        let cpu = present::ramp(stops, f64::from(t));
        assert!(
            (0..3).all(|c| (cpu[c] - want[c]).abs() <= slope * U * last + 1e-15),
            "{name}: the CPU mirror at stop {k} is not the stop"
        );
    }
}

#[test]
fn prelude_luts_viridis_matches_the_published_table_at_its_stops() {
    let stops = present::viridis_stops();
    check_published("viridis", &stops, &VIRIDIS);
    check_lut_stops(&gpu(), as_is(), RAMP_VIRIDIS, &stops, "viridis");
}

negative_control!(
    prelude_luts_viridis_matches_the_published_table_at_its_stops,
    "a viridis stop one off must miss the table",
    expected = "viridis at stop",
    check_lut_stops(
        &gpu(),
        mutated(
            "vec3<f32>(0.128729, 0.563265, 0.551229)",
            "vec3<f32>(0.128729, 0.563265, 0.561229)"
        ),
        RAMP_VIRIDIS,
        &present::viridis_stops(),
        "viridis"
    )
);

#[test]
fn prelude_luts_twilight_matches_the_published_table_at_its_stops() {
    let stops = present::twilight_stops();
    check_published("twilight", &stops, &TWILIGHT);
    check_lut_stops(&gpu(), as_is(), RAMP_TWILIGHT, &stops, "twilight");
}

negative_control!(
    prelude_luts_twilight_matches_the_published_table_at_its_stops,
    "a twilight ramp that skips a stop must miss the table",
    expected = "twilight at stop",
    check_lut_stops(
        &gpu(),
        mutated(
            "let x = clamp(t, 0.0, 1.0) * 509.0;",
            "let x = clamp(t, 0.0, 1.0) * 508.0;"
        ),
        RAMP_TWILIGHT,
        &present::twilight_stops(),
        "twilight"
    )
);

#[test]
fn prelude_luts_data_files_are_the_published_tables() {
    check_published("viridis", &present::viridis_stops(), &VIRIDIS);
    check_published("twilight", &present::twilight_stops(), &TWILIGHT);
}

negative_control!(
    prelude_luts_data_files_are_the_published_tables,
    "a table with one stop changed must not pass as the published one",
    expected = "is not matplotlib's published table",
    {
        let mut stops = present::viridis_stops();
        stops[200][1] += 1e-6;
        check_published("viridis", &stops, &VIRIDIS)
    }
);

/// Between stops the ramps interpolate in sRGB, then decode: the CPU mirror's midpoint between two stops is their
/// mean, decoded; and its ends clamp.
fn check_ramp_between(ramp: fn(&[Rgb], f64) -> Rgb) {
    let stops = present::viridis_stops();
    let last = (stops.len() - 1) as f64;
    for k in [0usize, 63, 200, 254] {
        let got = ramp(&stops, (k as f64 + 0.5) / last);
        let want =
            present::srgb_to_linear3([0, 1, 2].map(|c| (stops[k][c] + stops[k + 1][c]) / 2.0));
        assert!(
            (0..3).all(|c| (got[c] - want[c]).abs() < 1e-12),
            "the ramp between stops {k} and {} is not their sRGB mean, decoded",
            k + 1
        );
    }
    let ends = [
        (ramp(&stops, -0.5), present::srgb_to_linear3(stops[0])),
        (ramp(&stops, 1.5), present::srgb_to_linear3(stops[255])),
    ];
    for (got, want) in ends {
        assert!(got == want, "the ramp does not clamp t to [0, 1]");
    }
}

#[test]
fn prelude_luts_interpolate_in_srgb_and_clamp() {
    check_ramp_between(present::ramp);
}

negative_control!(
    prelude_luts_interpolate_in_srgb_and_clamp,
    "a ramp interpolating in linear RGB must miss the sRGB mean",
    expected = "is not their sRGB mean",
    check_ramp_between(|stops, t| {
        let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
        let k = (x.floor() as usize).min(stops.len() - 2);
        let (a, b) = (
            present::srgb_to_linear3(stops[k]),
            present::srgb_to_linear3(stops[k + 1]),
        );
        [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * (x - k as f64))
    })
);

/// The mirror's named ramps each read their own table: `viridis` and `twilight` are the mirror's `ramp_viridis` and
/// `ramp_twilight`, or a control's stand-ins.
fn check_named_ramps(viridis: fn(f64) -> Rgb, twilight: fn(f64) -> Rgb) {
    let (v, w) = (present::viridis_stops(), present::twilight_stops());
    for t in [0.0, 0.3, 0.5, 0.77, 1.0] {
        assert!(
            close(viridis(t), present::ramp(&v, t)),
            "ramp_viridis({t}) does not read the viridis table"
        );
        assert!(
            close(twilight(t), present::ramp(&w, t)),
            "ramp_twilight({t}) does not read the twilight table"
        );
    }
}

#[test]
fn prelude_luts_named_ramps_read_their_own_tables() {
    check_named_ramps(present::ramp_viridis, present::ramp_twilight);
}

negative_control!(
    prelude_luts_named_ramps_read_their_own_tables,
    "a twilight ramp that reads the viridis table must fail",
    expected = "does not read the twilight table",
    check_named_ramps(present::ramp_viridis, present::ramp_viridis)
);

/// `ramp_grey` and `hue_wheel` on the GPU, `text` applied, against the CPU mirror; and the mirror against their
/// definitions: the grey is OKLab `(t, 0, 0)`, `t³` on every channel, `hue_wheel` OKLCH (0.75, 0.12) at `t` turns,
/// periodic in `t` and in gamut at every hue.
fn check_grey_and_wheel(gpu: &GpuHarness, text: Text) {
    let ts: [f32; 9] = [0.0, 0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9, 1.0];
    let mut cases: Vec<Case> = ts.iter().map(|&t| case(RAMP_GREY, &[f(t)])).collect();
    cases.extend(ts.iter().map(|&t| case(HUE_WHEEL, &[f(t)])));
    cases.extend([1.25f32, -0.3].map(|t| case(HUE_WHEEL, &[f(t)])));
    let got = run(gpu, text, &cases);
    let (l, c) = (HUE_WHEEL_L.number(), HUE_WHEEL_C.number());
    for (k, p) in got.into_iter().enumerate() {
        let t = f64::from(f32::from_bits(cases[k].args[0]));
        if cases[k].op == RAMP_GREY {
            let want = present::ramp_grey(t);
            check_rgb(&format!("ramp_grey({t})"), p, want, same(1e-5));
            assert!(
                want.iter().all(|&v| (v - t * t * t).abs() < 1e-9),
                "ramp_grey({t}) is not OKLab ({t}, 0, 0)"
            );
        } else {
            let want = present::hue_wheel(t);
            check_rgb(
                &format!("hue_wheel({t})"),
                p,
                want,
                oklch_bound(l, c, t, 2.0 * U),
            );
        }
    }
    for k in 0..360 {
        let t = f64::from(k) / 360.0;
        let w = present::hue_wheel(t);
        assert!(
            w.iter().all(|&v| (0.0..=1.0).contains(&v)),
            "hue_wheel({t}) is out of gamut: {w:?}"
        );
        let again = present::hue_wheel(t + 1.0);
        assert!(
            (0..3).all(|ch| (again[ch] - w[ch]).abs() < 1e-9),
            "hue_wheel is not periodic at {t}"
        );
    }
}

#[test]
fn prelude_luts_grey_ramp_and_hue_wheel() {
    check_grey_and_wheel(&gpu(), as_is());
}

negative_control!(
    prelude_luts_grey_ramp_and_hue_wheel,
    "a hue wheel at another chroma must miss the mirror",
    expected = "hue_wheel(",
    check_grey_and_wheel(
        &gpu(),
        mutated(
            "return oklch_to_linear(0.75, 0.12, t);",
            "return oklch_to_linear(0.75, 0.10, t);"
        )
    )
);

/// The colour-space maps the ramps are built on (dd_colouring §3.1). On the GPU, `text` applied: `srgb_to_linear` and
/// `linear_to_srgb` against the CPU mirror over both segments of the transfer, within [`SRGB_DECODE_BOUND`] (the
/// encode's `pow(c, 1/2.4)` is within the same: its `log2` within `3 · 2⁻²⁰` on [0.003, 1], over 2.4, and `exp2`'s
/// 10 ULP). On the CPU, `mirror`: the transfer's fixed points and its value at ½, and OKLab's published values for
/// white and the three primaries, each round-tripping.
fn check_colour_space(gpu: &GpuHarness, text: Text, mirror: fn(f64) -> f64) {
    let encoded: [[f32; 3]; 4] = [
        [0.0, 0.01, 0.04045],
        [0.05, 0.2, 0.5],
        [0.73, 0.9, 1.0],
        [0.03, 0.3, 0.6],
    ];
    let linear: [[f32; 3]; 4] = [
        [0.0, 0.001, 0.0031308],
        [0.004, 0.05, 0.21404114],
        [0.5, 0.8, 1.0],
        [0.002, 0.1, 0.7],
    ];
    let mut cases: Vec<Case> = encoded
        .iter()
        .map(|c| case(SRGB_TO_LINEAR, &c.map(f)))
        .collect();
    cases.extend(linear.iter().map(|c| case(LINEAR_TO_SRGB, &c.map(f))));
    let got = run(gpu, text, &cases);
    for (k, p) in got.into_iter().enumerate() {
        let (input, op): ([f32; 3], fn(f64) -> f64) = if k < encoded.len() {
            (encoded[k], mirror)
        } else {
            (linear[k - encoded.len()], present::linear_to_srgb)
        };
        let want = input.map(|x| op(f64::from(x)));
        check_rgb(
            &format!("the transfer of {input:?}"),
            p,
            want,
            same(SRGB_DECODE_BOUND),
        );
    }
    let fixtures = [
        (0.0, 0.0),
        (1.0, 1.0),
        (0.5, 0.214_041_140_482_232_55),
        (0.04045, 0.04045 / 12.92),
    ];
    for (c, want) in fixtures {
        assert!(
            (mirror(c) - want).abs() < 1e-12,
            "srgb_to_linear({c}) is {}, not {want}",
            mirror(c)
        );
        assert!(
            // The transfer's two segments meet at 0.04045 only to about 1e-8 (sRGB's published constants).
            (present::linear_to_srgb(want) - c).abs() < 1e-7,
            "linear_to_srgb({want}) is not {c}"
        );
    }
    // Ottosson's published OKLab values ("A perceptual color space for image processing", 2020), to their 4 digits.
    let oklab: [(Rgb, Rgb); 4] = [
        ([1.0, 1.0, 1.0], [1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.6280, 0.2249, 0.1258]),
        ([0.0, 1.0, 0.0], [0.8664, -0.2339, 0.1795]),
        ([0.0, 0.0, 1.0], [0.4520, -0.0325, -0.3115]),
    ];
    for (rgb, lab) in oklab {
        let got = present::linear_to_oklab(rgb);
        assert!(
            (0..3).all(|c| (got[c] - lab[c]).abs() < 1e-4),
            "linear_to_oklab({rgb:?}) is {got:?}, not {lab:?}"
        );
        let back = present::oklab_to_linear(got);
        assert!(
            (0..3).all(|c| (back[c] - rgb[c]).abs() < 1e-6),
            "oklab_to_linear does not invert linear_to_oklab at {rgb:?}: {back:?}"
        );
    }
}

#[test]
fn prelude_luts_colour_space_maps() {
    check_colour_space(&gpu(), as_is(), present::srgb_to_linear);
}

negative_control!(
    prelude_luts_colour_space_maps,
    "an encode with the decode's exponent must miss the mirror",
    expected = "the transfer of",
    check_colour_space(
        &gpu(),
        mutated("pow(c, vec3<f32>(1.0 / 2.4))", "pow(c, vec3<f32>(2.4))"),
        present::srgb_to_linear
    )
);

// ── dbg_helpers (REQ-TOOL-009, REQ-TOOL-122) ──────────────────────────────────────────────────────────────────────

/// The six helpers and `debug_invalid` on the GPU, `text` applied, against the CPU mirror, on fixture inputs.
fn check_helpers_gpu(gpu: &GpuHarness, text: Text) {
    let mut cases = Vec::new();
    let mut want: Vec<(String, Rgb, Rgb)> = Vec::new();
    let viridis = present::viridis_stops();
    let slope = ramp_slope(&viridis);
    let push = |cases: &mut Vec<Case>,
                want: &mut Vec<(String, Rgb, Rgb)>,
                c: Case,
                what: String,
                w: Rgb,
                b: Rgb| {
        cases.push(c);
        want.push((what, w, b));
    };
    let (gl, gc) = (HUE_WHEEL_L.number(), HUE_WHEEL_C.number());
    for (i, n) in [
        (0u32, 6u32),
        (5, 6),
        (7, 8),
        (9, 8),
        (0, 9),
        (1, 9),
        (2, 12),
        (8, 12),
        (1000, 1001),
    ] {
        let w = present::dbg_cat(i, n);
        let b = if n <= 8 {
            same(SRGB_DECODE_BOUND)
        } else {
            // The shader's hue is i·round(φ_g·2³²) mod 2³² over 2³², rounded to f32: within (i + 1)·2⁻³² + U turns.
            oklch_bound(
                gl,
                gc,
                present::golden_turns(i),
                (f64::from(i) + 1.0) / 4294967296.0 + U,
            )
        };
        push(
            &mut cases,
            &mut want,
            case(DBG_CAT, &[i, n]),
            format!("dbg_cat({i}, {n})"),
            w,
            b,
        );
    }
    for (x, lo, hi) in [
        (5.0f32, 0.0f32, 10.0f32),
        (-2.0, 0.0, 10.0),
        (12.0, 0.0, 10.0),
        (0.3, 0.25, 0.5),
    ] {
        let w = present::dbg_lin(f64::from(x), f64::from(lo), f64::from(hi));
        let b = same(SRGB_DECODE_BOUND + slope * range_norm_bound(x, lo, hi));
        push(
            &mut cases,
            &mut want,
            case(DBG_LIN, &[f(x), f(lo), f(hi)]),
            format!("dbg_lin({x}, {lo}, {hi})"),
            w,
            b,
        );
    }
    for (x, eps) in [
        (0.0f32, 1e-3f32),
        (1e-3, 1e-3),
        (-0.5, 1e-3),
        (1e6, 1e-6),
        (3e38, 1.0),
    ] {
        let w = present::dbg_log(f64::from(x), f64::from(eps));
        // |x|/eps, 1 + ·, log (3 ULP or 2⁻²¹ absolute), 1 + s, the division and 1 − ·: t within 2⁻¹⁹.
        let b = same(SRGB_DECODE_BOUND + slope * 2f64.powi(-19));
        push(
            &mut cases,
            &mut want,
            case(DBG_LOG, &[f(x), f(eps)]),
            format!("dbg_log({x}, {eps})"),
            w,
            b,
        );
    }
    for v in [false, true] {
        push(
            &mut cases,
            &mut want,
            case(DBG_FLAG, &[u32::from(v)]),
            format!("dbg_flag({v})"),
            present::dbg_flag(v),
            same(SRGB_DECODE_BOUND),
        );
    }
    for v in [0u32, 1, 0xdead_beef, u32::MAX] {
        push(
            &mut cases,
            &mut want,
            case(DBG_HASH, &[v]),
            format!("dbg_hash_u32({v:#x})"),
            present::dbg_hash_u32(v),
            same(SRGB_DECODE_BOUND),
        );
    }
    let nan = f32::from_bits(present::ABSENT_NAN_BITS);
    for x in [-1.0f32, 0.0, 1.0, 3.5, -1e6, nan, 3e38, nan, nan, nan, nan] {
        let k = cases.len();
        let w = present::dbg_sentinel(x, centre(k));
        let b = same(SRGB_DECODE_BOUND + slope * 4.0 * U);
        push(
            &mut cases,
            &mut want,
            case(DBG_SENTINEL, &[f(x)]),
            format!("dbg_sentinel({x}) at {:?}", centre(k)),
            w,
            b,
        );
    }
    for _ in 0..16 {
        let k = cases.len();
        push(
            &mut cases,
            &mut want,
            case(DEBUG_INVALID, &[]),
            format!("debug_invalid({:?})", centre(k)),
            present::debug_invalid(centre(k)),
            same(SRGB_DECODE_BOUND),
        );
    }
    let got = run(gpu, text, &cases);
    for (p, (what, w, b)) in got.into_iter().zip(want) {
        check_rgb(&what, p, w, b);
    }
}

#[test]
fn dbg_helpers_match_the_cpu_mirror_on_the_gpu() {
    check_helpers_gpu(&gpu(), as_is());
}

negative_control!(
    dbg_helpers_match_the_cpu_mirror_on_the_gpu,
    "a dbg_sentinel that tests NaN by value must not draw the hatch",
    expected = "dbg_sentinel(NaN)",
    check_helpers_gpu(
        &gpu(),
        mutated("if (is_absent_nan(x)) {", "if (x == 12345.0) {")
    )
);

/// Each helper's colour for fixture inputs, from its definition (render contract Part 5's renderings, R-72): `mirror`
/// is the CPU mirror, or a control's stand-in for one helper.
struct Mirror {
    dbg_cat: fn(u32, u32) -> Rgb,
    dbg_lin: fn(f64, f64, f64) -> Rgb,
    dbg_log: fn(f64, f64) -> Rgb,
    dbg_flag: fn(bool) -> Rgb,
    pcg: fn(u32) -> u32,
    dbg_hash_u32: fn(u32) -> Rgb,
    dbg_literal: fn(f64) -> f64,
    dbg_sentinel: fn(f32, [f64; 2]) -> Rgb,
}

fn mirror() -> Mirror {
    Mirror {
        dbg_cat: present::dbg_cat,
        dbg_lin: present::dbg_lin,
        dbg_log: present::dbg_log,
        dbg_flag: present::dbg_flag,
        pcg: present::pcg,
        dbg_hash_u32: present::dbg_hash_u32,
        dbg_literal: present::dbg_literal,
        dbg_sentinel: present::dbg_sentinel,
    }
}

fn close(a: Rgb, b: Rgb) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() < 1e-12)
}

fn check_helper_fixtures(m: &Mirror) {
    // dbg_cat: Okabe–Ito for n ≤ 8, cycling; the golden angle beyond, OKLCH (0.75, 0.12).
    let okabe_ito = [
        0x000000, 0xE69F00, 0x56B4E9, 0x009E73, 0xF0E442, 0x0072B2, 0xD55E00, 0xCC79A7,
    ];
    for (i, &h) in okabe_ito.iter().enumerate() {
        assert!(
            close((m.dbg_cat)(i as u32, 8), hex(h)),
            "dbg_cat({i}, 8) is not Okabe–Ito's #{h:06X}"
        );
        assert!(
            close((m.dbg_cat)(i as u32 + 8, 6), hex(h)),
            "dbg_cat({}, 6) does not cycle to #{h:06X}",
            i + 8
        );
    }
    let phi = (5f64.sqrt() - 1.0) / 2.0;
    for i in [0u32, 1, 2, 9, 100] {
        let want = present::oklch_to_linear(0.75, 0.12, (f64::from(i) * phi).fract());
        assert!(
            close((m.dbg_cat)(i, 9), want),
            "dbg_cat({i}, 9) is not the golden angle's"
        );
    }
    // dbg_lin: viridis over [lo, hi], clamped.
    for (x, t) in [(5.0, 0.5), (-1.0, 0.0), (11.0, 1.0)] {
        assert!(
            close((m.dbg_lin)(x, 0.0, 10.0), present::ramp_viridis(t)),
            "dbg_lin({x}, 0, 10) is not viridis({t})"
        );
    }
    // dbg_log: 1 − 1/(1 + ln(1 + |x|/eps)) on viridis: 0 at 0, ½ at |x| = eps·(e − 1), the end at ∞.
    let e1 = std::f64::consts::E - 1.0;
    for (x, eps, t) in [
        (0.0, 1e-3, 0.0),
        (1e-3 * e1, 1e-3, 0.5),
        (-2.0 * e1, 2.0, 0.5),
        (f64::INFINITY, 1.0, 1.0),
    ] {
        assert!(
            close((m.dbg_log)(x, eps), present::ramp_viridis(t)),
            "dbg_log({x}, {eps}) is not viridis({t})"
        );
    }
    // dbg_flag: bluish green #009E73 for true, vermillion #D55E00 for false.
    assert!(
        close((m.dbg_flag)(true), hex(0x009E73)),
        "dbg_flag(true) is not #009E73"
    );
    assert!(
        close((m.dbg_flag)(false), hex(0xD55E00)),
        "dbg_flag(false) is not #D55E00"
    );
    // dbg_hash_u32: PCG (Jarzynski and Olano 2020), its low three bytes as sRGB.
    for (v, h) in [
        (0u32, 0x07bb_2fe2u32),
        (1, 0xa8be_ea3c),
        (0xdead_beef, 0x6729_9972),
        (u32::MAX, 0xe62a_4902),
    ] {
        assert_eq!((m.pcg)(v), h, "pcg({v:#x})");
        let bytes = h.to_le_bytes();
        let want = present::srgb8([bytes[0], bytes[1], bytes[2]]);
        assert!(
            close((m.dbg_hash_u32)(v), want),
            "dbg_hash_u32({v:#x}) is not its hash's low bytes"
        );
    }
    // dbg_literal and dbg_sentinel: −1 a quarter along, 0 the middle, 1 three quarters, ±∞ the ends; the absence NaN
    // the hatch, −1.0 its literal value on the ramp.
    for (x, t) in [
        (-1.0, 0.25),
        (0.0, 0.5),
        (1.0, 0.75),
        (3.0, 0.875),
        (f64::INFINITY, 1.0),
        (f64::NEG_INFINITY, 0.0),
    ] {
        assert!(
            ((m.dbg_literal)(x) - t).abs() < 1e-12,
            "dbg_literal({x}) is not {t}"
        );
    }
    for p in [[0.5, 0.5], [4.5, 0.5], [2.5, 3.5], [9.5, 20.5]] {
        let nan = f32::from_bits(present::ABSENT_NAN_BITS);
        assert!(
            close((m.dbg_sentinel)(nan, p), present::debug_invalid(p)),
            "dbg_sentinel(NaN, {p:?}) is not the hatch"
        );
        assert!(
            close((m.dbg_sentinel)(-1.0, p), present::ramp_viridis(0.25)),
            "dbg_sentinel(-1.0, {p:?}) is not the ramp's colour for −1.0"
        );
    }
}

#[test]
fn dbg_helpers_return_their_defined_colours() {
    check_helper_fixtures(&mirror());
}

negative_control!(
    dbg_helpers_return_their_defined_colours,
    "a dbg_sentinel that hatches −1.0 as well must fail",
    expected = "is not the ramp's colour for −1.0",
    check_helper_fixtures(&Mirror {
        dbg_sentinel: |x, p| if x < 0.0 || x.to_bits() == present::ABSENT_NAN_BITS {
            present::debug_invalid(p)
        } else {
            present::ramp_viridis(present::dbg_literal(f64::from(x)))
        },
        ..mirror()
    })
);

/// `golden` is `frac(i·φ_g)`, `φ_g = (√5 − 1)/2` (dd_colouring §3.7), to the rounding of evaluating it in f64:
/// `golden` is the mirror's `golden_turns`, or a control's stand-in. The reference is exact to `i·2⁻⁶⁴`:
/// `frac(i·K/2⁶⁴)` in integers, `K = ⌊φ_g·2⁶⁴⌋`. The bound is the f64 evaluation's error: `i·|φ̂ − φ_g|` from the
/// rounded `φ̂`, half an ulp of the product, and the reference's own error, its rounding to f64 included.
/// `frac(i/φ_g)` and `frac(i·(φ_g + 1))` equal `frac(i·φ_g)` in exact arithmetic (`1/φ_g = 1 + φ_g`), so only a bound
/// this tight tells them apart, and only at some `i`: 11, 22 and 44 separate the second, the larger three the first.
fn check_golden_turns(golden: fn(u32) -> f64) {
    const K: u128 = 0x9E37_79B9_7F4A_7C15;
    let two64 = 2f64.powi(64);
    let phi = (5f64.sqrt() - 1.0) / 2.0;
    // φ̂ ∈ [½, 1) has 53 significant bits, so φ̂·2⁶⁴ is an integer, exactly.
    let phi_err = ((phi * two64) as u128).abs_diff(K) as f64 / two64 + 1.0 / two64;
    for i in [11u32, 22, 44, 1000, 12345, 1_000_003] {
        let reference = ((u128::from(i) * K) % (1u128 << 64)) as f64 / two64;
        let x = f64::from(i) * phi;
        let bound = f64::from(i) * phi_err
            + 2f64.powi(x.log2().floor() as i32 - 53)
            + f64::from(i) / two64
            + 2f64.powi(-54);
        let got = golden(i);
        assert!(
            (got - reference).abs() <= bound,
            "golden_turns({i}) = {got} is not frac(i·φ_g) = {reference} within {bound:e}"
        );
    }
}

#[test]
fn dbg_helpers_golden_turns_is_frac_i_phi() {
    check_golden_turns(present::golden_turns);
}

negative_control!(
    dbg_helpers_golden_turns_is_frac_i_phi,
    "frac(i/φ_g), equal only in exact arithmetic, must miss the f64 bound",
    expected = "is not frac(i·φ_g)",
    check_golden_turns(|i| (f64::from(i) / ((5f64.sqrt() - 1.0) / 2.0)).fract())
);

// ── the hatch (REQ-COL-055; R-132, R-136) ─────────────────────────────────────────────────────────────────────────

/// The proposed hatch: violet `#9B00FF` and cyan `#48FFFF` in diagonal stripes 4 px wide across `x + y`, at the
/// pixel centre; `stripe` is the mirror's stripe function, or a control's.
fn check_hatch_pattern(stripe: fn([f64; 2]) -> usize) {
    let h = prelude::hatch();
    assert_eq!(
        h.colours,
        [[0x9b, 0x00, 0xff], [0x48, 0xff, 0xff]],
        "the hatch colours"
    );
    assert_eq!(h.half_period, 4, "the stripe width");
    for y in -8i32..24 {
        for x in -8i32..24 {
            let want = ((x + y).div_euclid(4)).rem_euclid(2) as usize;
            let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            assert_eq!(stripe(p), want, "the stripe at {p:?}");
        }
    }
}

#[test]
fn dbg_helpers_hatch_pattern() {
    check_hatch_pattern(present::hatch_stripe);
}

negative_control!(
    dbg_helpers_hatch_pattern,
    "stripes along x alone must miss the pattern",
    expected = "the stripe at",
    check_hatch_pattern(|p| (p[0].floor() as i64).div_euclid(4).rem_euclid(2) as usize)
);

// ── the hatch's collision evidence (REQ-COL-055): every LUT of colour_composition §7.1 ─────────────────────────────

/// The fingerprint of each §7.1 table the shared palette list carries (`support/palettes.rs`, `palettes::TABLES`), by
/// name: its source, length, first, middle and last stops and component sum.
const SECTION_7_1_PUBLISHED: [(&str, Published); 7] = [
    (
        "cividis",
        Published {
            source: MATPLOTLIB,
            len: 256,
            first: [0.0, 0.135112, 0.304751],
            middle: (127, [0.485141, 0.482451, 0.470384]),
            last: [0.995737, 0.909344, 0.217772],
            sum: 357.2571600000007,
        },
    ),
    (
        "plasma",
        Published {
            source: MATPLOTLIB,
            len: 256,
            first: [0.050383, 0.029803, 0.527975],
            middle: (127, [0.794549, 0.27577, 0.473117]),
            last: [0.940015, 0.975158, 0.131326],
            sum: 377.82052599999986,
        },
    ),
    (
        "magma",
        Published {
            source: MATPLOTLIB,
            len: 256,
            first: [0.001462, 0.000466, 0.013866],
            middle: (127, [0.709962, 0.212797, 0.477201]),
            last: [0.987053, 0.991438, 0.749504],
            sum: 353.4014399999998,
        },
    ),
    (
        "inferno",
        Published {
            source: MATPLOTLIB,
            len: 256,
            first: [0.001462, 0.000466, 0.013866],
            middle: (127, [0.729909, 0.212759, 0.333861]),
            last: [0.988362, 0.998364, 0.644924],
            sum: 317.14938400000005,
        },
    ),
    (
        "turbo",
        Published {
            source: "Google's published Turbo table (matplotlib's `_turbo_data`)",
            len: 256,
            first: [0.18995, 0.07176, 0.23217],
            middle: (127, [0.63323, 0.99195, 0.23937]),
            last: [0.4796, 0.01583, 0.01055],
            sum: 392.57500000000016,
        },
    ),
    (
        "cool-warm",
        Published {
            source: "Moreland's 33-stop Cool-warm table",
            len: 33,
            first: [0.2298057, 0.298717966, 0.753683153],
            middle: (16, [0.865395197, 0.86541021, 0.865395561]),
            last: [0.705673158, 0.01555616, 0.150232812],
            sum: 66.45168609999999,
        },
    ),
    (
        "principia",
        Published {
            source: "the explorer's eight Principia stops",
            len: 8,
            first: [6.0, 4.0, 35.0],
            middle: (3, [22.0, 120.0, 130.0]),
            last: [240.0, 148.0, 10.0],
            sum: 2281.0,
        },
    ),
];

/// The published fingerprint of the shared table `name`.
fn published(name: &str) -> &'static Published {
    SECTION_7_1_PUBLISHED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, p)| p)
        .unwrap_or_else(|| panic!("{name}: no published fingerprint for the shared table"))
}

#[test]
fn dbg_helpers_hatch_lut_tables_are_the_published_tables() {
    for (name, data, _) in &palettes::TABLES {
        check_published(name, &palettes::table_stops(data), published(name));
    }
}

negative_control!(
    dbg_helpers_hatch_lut_tables_are_the_published_tables,
    "a Turbo table with one stop changed must not pass as the published one",
    expected = "turbo: the data file is not Google's published Turbo table",
    {
        let (name, data, _) = &palettes::TABLES[4];
        let mut stops = palettes::table_stops(data);
        stops[91][1] += 1e-5;
        check_published(name, &stops, published(name))
    }
);

/// The OKLab distance from `c` to the nearest of `palettes`, and its name.
fn nearest(c: Rgb, palettes: &[(String, Rgb)]) -> (f64, String) {
    let lab = present::linear_to_oklab(c);
    palettes
        .iter()
        .map(|(name, p)| {
            let q = present::linear_to_oklab(*p);
            let d = ((lab[0] - q[0]).powi(2) + (lab[1] - q[1]).powi(2) + (lab[2] - q[2]).powi(2))
                .sqrt();
            (d, name.clone())
        })
        .fold((f64::INFINITY, String::new()), |a, b| {
            if b.0 < a.0 {
                b
            } else {
                a
            }
        })
}

/// Each of the hatch's colours `colours` is farther in OKLab from every palette entry than R-16's flat magenta,
/// `#FF00FF`, is from its nearest; the distances are printed, the PR's evidence.
fn check_no_collision(colours: [[u8; 3]; 2]) {
    let palettes = palettes::entries();
    let (magenta, magenta_near) = nearest(hex(0xFF00FF), &palettes);
    eprintln!("flat magenta #FF00FF: {magenta:.3} from {magenta_near}");
    for c in colours {
        let (d, near) = nearest(present::srgb8(c), &palettes);
        eprintln!(
            "hatch #{:02X}{:02X}{:02X}: {d:.3} from {near}",
            c[0], c[1], c[2]
        );
        assert!(
            d > magenta,
            "the hatch colour #{:02X}{:02X}{:02X} is {d:.3} from {near}, no farther than the flat magenta's {magenta:.3}",
            c[0],
            c[1],
            c[2]
        );
    }
}

#[test]
fn dbg_helpers_hatch_collides_with_no_palette_entry() {
    check_no_collision(prelude::hatch().colours);
}

negative_control!(
    dbg_helpers_hatch_collides_with_no_palette_entry,
    "a hatch of body-1 escape's magenta must collide",
    expected = "no farther than the flat magenta's",
    check_no_collision([[0xE0, 0x34, 0xC6], [0x48, 0xFF, 0xFF]])
);

/// The ten LUTs of colour_composition §7.1 (R-16, R-139).
const SECTION_7_1: [&str; 10] = [
    "viridis",
    "cividis",
    "plasma",
    "magma",
    "inferno",
    "twilight",
    "cool-warm",
    "principia",
    "cubehelix",
    "turbo",
];

/// `palettes` samples every LUT of colour_composition §7.1, so the collision check measures against each.
fn check_every_lut(palettes: &[(String, Rgb)]) {
    for lut in SECTION_7_1 {
        let n = palettes
            .iter()
            .filter(|(name, _)| name.starts_with(&format!("{lut} ")))
            .count();
        assert!(
            n > 0,
            "the collision check samples the §7.1 LUT {lut} {n} times"
        );
    }
}

#[test]
fn dbg_helpers_hatch_measured_against_every_section_7_1_lut() {
    check_every_lut(&palettes::entries());
}

negative_control!(
    dbg_helpers_hatch_measured_against_every_section_7_1_lut,
    "a palette set without Turbo, where the first proposal's aquamarine collided, must fail",
    expected = "the §7.1 LUT turbo 0 times",
    check_every_lut(
        &palettes::entries()
            .into_iter()
            .filter(|(name, _)| !name.starts_with("turbo "))
            .collect::<Vec<_>>()
    )
);

// ── ramp_coolwarm (REQ-RENDER-084; R-400, R-122; TASK-M1-17) ─────────────────────────────────────────────────────────

/// Moreland's cool-warm table, CoolWarmFloat33, as matplotlib 3.8.0's `_coolwarm_data` (`_cm.py`) transcribes it.
const COOLWARM: Published = Published {
    source: "Moreland's published table",
    len: 33,
    first: [0.2298057, 0.298717966, 0.753683153],
    middle: (16, [0.865395197, 0.86541021, 0.865395561]),
    last: [0.705673158, 0.01555616, 0.150232812],
    sum: 66.45168609999999,
};

/// The render tests' copy of the table, `tests/data/lut/coolwarm.txt`, which the hatch's measurement reads.
fn coolwarm_test_copy() -> Vec<Rgb> {
    palettes::table_stops(include_str!("data/lut/coolwarm.txt"))
}

#[test]
fn ramp_coolwarm_matches_the_published_table_at_its_stops() {
    let stops = present::coolwarm_stops();
    check_published("cool-warm", &stops, &COOLWARM);
    assert_eq!(
        stops,
        coolwarm_test_copy(),
        "the ledger's cool-warm table is not the render tests' copy"
    );
    check_lut_stops(&gpu(), as_is(), RAMP_COOLWARM, &stops, "cool-warm");
}

negative_control!(
    ramp_coolwarm_matches_the_published_table_at_its_stops,
    "a cool-warm ramp reading 32 intervals as 31 misses the table",
    expected = "cool-warm at stop",
    check_lut_stops(
        &gpu(),
        mutated(
            "let x = clamp(t, 0.0, 1.0) * 32.0;",
            "let x = clamp(t, 0.0, 1.0) * 31.0;"
        ),
        RAMP_COOLWARM,
        &present::coolwarm_stops(),
        "cool-warm"
    )
);

/// `ramp_coolwarm` on the GPU, `text` applied, midway between each pair of neighbouring stops and at a quarter past
/// stops 3 and 20: within the decode's bound of the CPU mirror's ramp there, which interpolates in sRGB and then
/// decodes, as `ramp_viridis` does; and the mirror's `ramp_coolwarm` is that ramp over the cool-warm table.
fn check_coolwarm_between(gpu: &GpuHarness, text: Text) {
    let stops = present::coolwarm_stops();
    let last = (stops.len() - 1) as f64;
    let mut ts: Vec<f32> = (0..stops.len() - 1)
        .map(|k| ((k as f64 + 0.5) / last) as f32)
        .collect();
    ts.extend([3.25 / last, 20.25 / last].map(|t| t as f32));
    let cases: Vec<Case> = ts.iter().map(|&t| case(RAMP_COOLWARM, &[f(t)])).collect();
    let got = run(gpu, text, &cases);
    let slope = ramp_slope(&stops);
    for (&t, p) in ts.iter().zip(got) {
        let t = f64::from(t);
        let want = present::ramp(&stops, t);
        assert!(
            close(present::ramp_coolwarm(t), want),
            "the mirror's ramp_coolwarm({t}) does not read the cool-warm table"
        );
        check_rgb(
            &format!("cool-warm between stops at {t}"),
            p,
            want,
            same(SRGB_DECODE_BOUND + slope * 2.0 * U * last),
        );
    }
}

#[test]
fn ramp_coolwarm_interpolates_as_ramp_viridis() {
    check_coolwarm_between(&gpu(), as_is());
}

negative_control!(
    ramp_coolwarm_interpolates_as_ramp_viridis,
    "a cool-warm ramp that snaps to the stop below misses the midpoints",
    expected = "cool-warm between stops",
    check_coolwarm_between(
        &gpu(),
        mutated(
            "return srgb_to_linear(mix(LUT_COOLWARM[k], LUT_COOLWARM[k + 1u], x - f32(k)));",
            "return srgb_to_linear(LUT_COOLWARM[k]);"
        )
    )
);

/// Checks that `ramp(½)` is the table's neutral, stop 16, decoded, a grey whose OKLab chroma is below `1e-4`, on the
/// GPU (`text` applied) and in the mirror.
fn check_neutral(gpu: &GpuHarness, text: Text, ramp: fn(f64) -> Rgb) {
    let stops = present::coolwarm_stops();
    let neutral = present::srgb_to_linear3(stops[16]);
    let lab = present::linear_to_oklab(neutral);
    let chroma = lab[1].hypot(lab[2]);
    assert!(
        chroma < 1e-4,
        "stop 16 is not neutral: OKLab chroma {chroma}"
    );
    assert!(
        close(ramp(0.5), neutral),
        "the mirror's t = ½ is not the table's neutral"
    );
    let got = run(gpu, text, &[case(RAMP_COOLWARM, &[f(0.5)])]);
    check_rgb(
        "cool-warm at t = ½, the neutral",
        got[0],
        neutral,
        same(SRGB_DECODE_BOUND),
    );
}

#[test]
fn ramp_coolwarm_midpoint_is_the_tables_neutral() {
    check_neutral(&gpu(), as_is(), present::ramp_coolwarm);
}

negative_control!(
    ramp_coolwarm_midpoint_is_the_tables_neutral,
    "a mirror placing ½ a stop off the neutral",
    expected = "is not the table's neutral",
    check_neutral(&gpu(), as_is(), |t| present::ramp_coolwarm(t + 0.5 / 32.0))
);

mod prelude_ramps_and_helpers {
    use std::path::Path;

    use ledger::gen::{self, prelude};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    type Rgb = [f64; 3];

    // ── the specification, from the docs ──────────────────────────────────────────────────────────────────────────────

    /// The values the render contract's presentation layer and the hatch proposal
    /// define, and lowering Part 3a's absence NaN.
    #[derive(Clone, Copy, Debug)]
    struct Spec {
        /// Okabe–Ito, 8-bit sRGB, published order.
        okabe_ito: [[u8; 3]; 8],
        /// `dbg_flag(true)`, `dbg_flag(false)`.
        flag: [[u8; 3]; 2],
        /// `dbg_cat`'s golden-angle OKLCH lightness and chroma.
        golden_lc: (f64, f64),
        /// The golden-angle step in turns, `φ_g = (√5 − 1)/2`.
        phi_g: f64,
        /// The hatch's colours, stripe 0 then stripe 1, 8-bit sRGB.
        hatch: [[u8; 3]; 2],
        /// The hatch's stripe width in pixels, across `x + y`.
        hatch_width: i64,
        /// `hue_wheel`'s OKLCH lightness and chroma (render_gui_spec §10.1, as built).
        wheel_lc: (f64, f64),
        /// `range_norm` takes the measured range when `auto` is true.
        auto_selects_meas: bool,
    }

    const SPEC: Spec = Spec {
        okabe_ito: [
            [0x00, 0x00, 0x00],
            [0xE6, 0x9F, 0x00],
            [0x56, 0xB4, 0xE9],
            [0x00, 0x9E, 0x73],
            [0xF0, 0xE4, 0x42],
            [0x00, 0x72, 0xB2],
            [0xD5, 0x5E, 0x00],
            [0xCC, 0x79, 0xA7],
        ],
        flag: [[0x00, 0x9E, 0x73], [0xD5, 0x5E, 0x00]],
        golden_lc: (0.75, 0.12),
        phi_g: 0.618_033_988_749_894_8,
        hatch: [[0x9B, 0x00, 0xFF], [0x48, 0xFF, 0xFF]],
        hatch_width: 4,
        wheel_lc: (0.75, 0.12),
        auto_selects_meas: true,
    };

    /// colour_composition §1.4's outcome-state palette, `#E034C6` (escape body 2, 's name) among it, as the requirements force: the nine sRGB swatches (no "degenerate" `#ECECF0`; triple ejection
    /// `#611597`), then the OKLab-uniform variant's eight chromatic swatches.
    const OUTCOME: [u32; 17] = [
        0x141418, 0xDE2D2D, 0x2EBC4E, 0x3462E0, 0xF29620, 0xF0DE32, 0xE034C6, 0x30C8DC, 0x611597,
        0xE7857A, 0x6EB976, 0x7FA2F2, 0xD99349, 0xB3A841, 0xD486C3, 0x09B9CD, 0xB790E2,
    ];

    /// matplotlib's `_viridis_data`, the stops these tests read, by index (256 stops).
    const VIRIDIS: [(usize, Rgb); 11] = [
        (0, [0.267004, 0.004874, 0.329415]),
        (63, [0.231674, 0.318106, 0.544834]),
        (64, [0.229739, 0.322361, 0.545706]),
        (127, [0.128729, 0.563265, 0.551229]),
        (128, [0.127568, 0.566949, 0.550556]),
        (191, [0.360741, 0.785964, 0.387814]),
        (192, [0.369214, 0.788888, 0.382914]),
        (251, [0.9553, 0.901065, 0.118128]),
        (252, [0.964894, 0.902323, 0.123941]),
        (254, [0.983868, 0.904867, 0.136897]),
        (255, [0.993248, 0.906157, 0.143936]),
    ];

    /// matplotlib's `_twilight_data`, the stops these tests read, by index (510 stops).
    const TWILIGHT: [(usize, Rgb); 6] = [
        (
            0,
            [0.8857501584075443, 0.8500092494306783, 0.8879736506427196],
        ),
        (
            1,
            [0.8837852019553906, 0.8507294054031063, 0.8872322209694989],
        ),
        (
            254,
            [
                0.18739228342697645,
                0.07710209689958833,
                0.21618875376309582,
            ],
        ),
        (
            255,
            [
                0.18488035509396164,
                0.07942573027972388,
                0.21307651648984993,
            ],
        ),
        (
            508,
            [0.8855471481195238, 0.8498717428363158, 0.8833620612117095],
        ),
        (
            509,
            [0.8857115512284565, 0.8500218611585632, 0.8857253899008712],
        ),
    ];

    // ── colour arithmetic (dd_colouring §3.1) ─────────────────────────────────────────────────────────────────────────

    fn decode(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn encode(c: f64) -> f64 {
        if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    fn from8(c: [u8; 3]) -> Rgb {
        c.map(|x| decode(f64::from(x) / 255.0))
    }

    fn hex(h: u32) -> Rgb {
        from8([(h >> 16) as u8, (h >> 8) as u8, h as u8])
    }

    /// A linear colour as the 8-bit sRGB code it displays as.
    fn to8(c: Rgb) -> [i64; 3] {
        c.map(|x| (encode(x.clamp(0.0, 1.0)) * 255.0).round() as i64)
    }

    fn oklab_to_linear(lab: Rgb) -> Rgb {
        let [l, a, b] = lab;
        let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
        let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
        let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
        let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ]
    }

    fn linear_to_oklab(c: Rgb) -> Rgb {
        let [r, g, b] = c;
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        [
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        ]
    }

    fn oklch(l: f64, c: f64, turns: f64) -> Rgb {
        let h = std::f64::consts::TAU * turns;
        oklab_to_linear([l, c * h.cos(), c * h.sin()])
    }

    fn dist(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (linear_to_oklab(a), linear_to_oklab(b));
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// A published stop, encoded sRGB, from `table`.
    fn stop(table: &[(usize, Rgb)], k: usize) -> Rgb {
        table
            .iter()
            .find(|(i, _)| *i == k)
            .unwrap_or_else(|| panic!("stop {k} is not transcribed here"))
            .1
    }

    /// A LUT ramp of `n` stops at `t` (clamped), linear between stops in the table's sRGB encoding, decoded
    /// (render_gui_spec §10.1, as built).
    fn lut(table: &[(usize, Rgb)], n: usize, t: f64) -> Rgb {
        let x = t.clamp(0.0, 1.0) * (n - 1) as f64;
        let k = (x.floor() as usize).min(n - 2);
        let f = x - k as f64;
        let (a, b) = if f == 0.0 {
            let a = stop(table, k);
            (a, a)
        } else {
            (stop(table, k), stop(table, k + 1))
        };
        [0, 1, 2].map(|c| decode(a[c] + (b[c] - a[c]) * f))
    }

    fn viridis(t: f64) -> Rgb {
        lut(&VIRIDIS, 256, t)
    }

    /// The GPU's colour within half an 8-bit code of `want` in every encoded channel, or a panic naming `what`.
    fn near(what: &str, got: Rgb, want: Rgb) {
        for c in 0..3 {
            let (g, w) = (encode(got[c]), encode(want[c]));
            assert!(
                (g - w).abs() <= 0.5 / 255.0,
                "{what}: channel {c} encodes to {g:.6}, the definition gives {w:.6} (more than half an 8-bit code off); \
                 got {got:?}, want {want:?}"
            );
        }
    }

    /// The GPU's colour displays as exactly the 8-bit sRGB colour `want`, or a panic naming `what`.
    fn exact8(what: &str, got: Rgb, want: [u8; 3]) {
        let want_i = want.map(i64::from);
        assert_eq!(
            to8(got),
            want_i,
            "{what}: displays as {:?}, the definition gives {want_i:?}",
            to8(got)
        );
    }

    // ── the GPU evaluation ─────────────────────────────────────────────────────────────────────────────────────────────

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    fn read(rel: &str) -> String {
        let path = root().join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    const PRESENT: &str = "crates/render/shaders/wgsl/lib/present.wgsl";

    /// The shared library as a fragment node sees it: the checked-in prelude, then the presentation layer.
    fn library() -> String {
        format!("{}\n{}", read(prelude::PATH), read(PRESENT))
    }

    const W: usize = 64;

    /// qa's entries: `qa_case` evaluates case `qa_in[2i], qa_in[2i + 1]` at pixel `i`; `qa_hatch` draws
    /// `debug_invalid` at each pixel's own position; `qa_sentinel` draws `dbg_sentinel(qa_in[0].x as f32, pos)`.
    const ENTRY: &str = r"
    @group(1) @binding(0) var<storage, read> qa_in: array<vec4<u32>>;

    fn qa_rgb(c: vec3<f32>) -> vec4<u32> { return vec4<u32>(bitcast<vec3<u32>>(c), 0u); }
    fn qa_f(w: u32) -> f32 { return bitcast<f32>(w); }

    @fragment
    fn qa_case(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        let i = u32(pos.y) * 64u + u32(pos.x);
        let a = qa_in[2u * i];
        let b = qa_in[2u * i + 1u];
        let x = qa_f(a.y);
        switch a.x {
            case 1u: {
                let t = range_norm(x, qa_f(a.z), qa_f(a.w), b.x != 0u, vec2<f32>(qa_f(b.y), qa_f(b.z)));
                return vec4<u32>(bitcast<u32>(t), 0u, 0u, 0u);
            }
            case 2u: { return qa_rgb(dbg_cat(a.y, a.z)); }
            case 3u: { return qa_rgb(dbg_lin(x, qa_f(a.z), qa_f(a.w))); }
            case 4u: { return qa_rgb(dbg_log(x, qa_f(a.z))); }
            case 5u: { return qa_rgb(dbg_flag(a.y != 0u)); }
            case 6u: { return qa_rgb(dbg_hash_u32(a.y)); }
            case 7u: { return qa_rgb(dbg_sentinel(x, vec2<f32>(qa_f(b.x), qa_f(b.y)))); }
            case 8u: { return qa_rgb(debug_invalid(vec2<f32>(qa_f(b.x), qa_f(b.y)))); }
            case 9u: { return qa_rgb(ramp_viridis(x)); }
            case 10u: { return qa_rgb(ramp_twilight(x)); }
            case 11u: { return qa_rgb(ramp_grey(x)); }
            case 12u: { return qa_rgb(hue_wheel(x)); }
            default: { return vec4<u32>(0xffffffffu); }
        }
    }

    @fragment
    fn qa_hatch(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        return qa_rgb(debug_invalid(pos.xy));
    }

    @fragment
    fn qa_sentinel(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        return qa_rgb(dbg_sentinel(qa_f(qa_in[0].x), pos.xy));
    }
    ";

    const RANGE_NORM: u32 = 1;
    const CAT: u32 = 2;
    const LIN: u32 = 3;
    const LOG: u32 = 4;
    const FLAG: u32 = 5;
    const HASH: u32 = 6;
    const SENTINEL: u32 = 7;
    const INVALID: u32 = 8;
    const VIRIDIS_OP: u32 = 9;
    const TWILIGHT_OP: u32 = 10;
    const GREY_OP: u32 = 11;
    const WHEEL_OP: u32 = 12;

    type Case = [u32; 8];

    fn case(op: u32, a: &[u32], b: &[u32]) -> Case {
        let mut c = [0u32; 8];
        c[0] = op;
        c[1..1 + a.len()].copy_from_slice(a);
        c[4..4 + b.len()].copy_from_slice(b);
        c
    }

    fn fb(x: f32) -> u32 {
        x.to_bits()
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().expect("a GPU device")
    }

    fn module() -> String {
        format!("{}\n{ENTRY}", library())
    }

    /// Draws `entry` over a `w` × `h` target with `words` in `qa_in`; the pixels, row by row.
    fn draw(gpu: &GpuHarness, entry: &str, words: &[u32], w: u32, h: u32) -> Vec<[u32; 4]> {
        let kernel = gpu
            .fragment(
                &module(),
                entry,
                &[&[BindingKind::Uniform], &[BindingKind::Storage]],
                w,
                h,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        kernel
            .draw(&[&[&[0, 0, 0, 0]], &[words]])
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Each case's four result words, evaluated on the GPU.
    fn eval(gpu: &GpuHarness, cases: &[Case]) -> Vec<[u32; 4]> {
        let rows = cases.len().div_ceil(W);
        let mut words: Vec<u32> = cases.iter().flatten().copied().collect();
        words.resize(rows * W * 8, 0);
        let px = draw(gpu, "qa_case", &words, W as u32, rows as u32);
        px[..cases.len()].to_vec()
    }

    fn rgb(p: [u32; 4]) -> Rgb {
        [0, 1, 2].map(|c| f64::from(f32::from_bits(p[c])))
    }

    fn eval_rgb(gpu: &GpuHarness, cases: &[Case]) -> Vec<Rgb> {
        eval(gpu, cases).into_iter().map(rgb).collect()
    }

    // ── a custom node calling the prelude compiles ───────────────────────────────

    /// A custom node, written as a user would, calling the prelude's ramps, value mapping, colour-space map and reserved
    /// rendering, and an entry drawing it.
    const CUSTOM: &str = r"
    fn my_custom_colour(x: f32, lo: f32, hi: f32, frag_xy: vec2<f32>) -> vec3<f32> {
        let t = range_norm(x, lo, hi, false, vec2<f32>(0.0, 1.0));
        let c = 0.25 * ramp_viridis(t) + 0.25 * ramp_twilight(t) + 0.25 * ramp_grey(t) + 0.25 * hue_wheel(t);
        return select(c, debug_invalid(frag_xy), x > hi) + oklab_to_linear(vec3<f32>(0.0, 0.0, 0.0));
    }

    fn my_viridis_only(x: f32) -> vec3<f32> { return ramp_viridis(x); }

    @fragment
    fn my_custom(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        let c = my_custom_colour(pos.x, 0.0, 64.0, pos.xy) + my_viridis_only(pos.x / 64.0);
        return vec4<u32>(bitcast<vec3<u32>>(c), 1u);
    }
    ";

    /// At every tier, `node` after the prelude at that tier and the presentation layer validates with naga and compiles
    /// to a GPU pipeline that draws.
    fn check_custom_node(gpu: &GpuHarness, node: &str) {
        for tier in gen::read::Tier::ALL {
            let source = format!("{}\n{}\n{node}", prelude::wgsl(tier), read(PRESENT));
            let m = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| {
                panic!(
                    "a custom node does not compile at {tier:?}: {}",
                    e.emit_to_string(&source)
                )
            });
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&m)
            .unwrap_or_else(|e| {
                panic!(
                    "a custom node does not compile at {tier:?}: {}",
                    e.emit_to_string(&source)
                )
            });
            let kernel = gpu
                .fragment(&source, "my_custom", &[&[BindingKind::Uniform]], 4, 1)
                .unwrap_or_else(|e| panic!("a custom node does not compile at {tier:?}: {e}"));
            let px = kernel
                .draw(&[&[&[0, 0, 0, 0]]])
                .unwrap_or_else(|e| panic!("{e}"));
            assert!(px.iter().all(|p| p[3] == 1), "the custom node did not draw");
        }
    }

    #[test]
    fn prelude_generated_custom_node_compiles() {
        check_custom_node(&gpu(), CUSTOM);
    }

    negative_control!(
        prelude_generated_custom_node_compiles,
        "a custom node calling a ramp the prelude lacks must not compile",
        expected = "a custom node does not compile",
        check_custom_node(
            &gpu(),
            &CUSTOM.replace("ramp_viridis(x)", "ramp_qa_absent(x)")
        )
    );

    // ── the ramps at the published stops ───────────────────────────────────────────────────────

    /// `ramp_viridis` and `ramp_twilight` at their stops `k/(N − 1)` are the published stops, clamp outside [0, 1], and
    /// `ramp_grey`, `hue_wheel` are their definitions (OKLab `(t, 0, 0)`; OKLCH at `spec.wheel_lc`, hue `t` turns, in
    /// gamut, period 1).
    fn check_ramps(gpu: &GpuHarness, spec: Spec) {
        let vir = [0usize, 63, 64, 127, 128, 191, 192, 251, 252, 254, 255];
        let tw = [0usize, 1, 254, 255, 508, 509];
        let mut cases = Vec::new();
        for k in vir {
            cases.push(case(VIRIDIS_OP, &[fb(k as f32 / 255.0)], &[]));
        }
        for k in tw {
            cases.push(case(TWILIGHT_OP, &[fb(k as f32 / 509.0)], &[]));
        }
        let clamps = [-1.0f32, 2.0];
        for t in clamps {
            cases.push(case(VIRIDIS_OP, &[fb(t)], &[]));
            cases.push(case(TWILIGHT_OP, &[fb(t)], &[]));
        }
        let ts: Vec<f32> = (0..=64).map(|j| j as f32 / 64.0).collect();
        for &t in &ts {
            cases.push(case(GREY_OP, &[fb(t)], &[]));
            cases.push(case(WHEEL_OP, &[fb(t)], &[]));
            cases.push(case(WHEEL_OP, &[fb(t + 1.0)], &[]));
            cases.push(case(WHEEL_OP, &[fb(t - 3.0)], &[]));
        }
        let got = eval_rgb(gpu, &cases);
        let mut it = got.into_iter();
        for k in vir {
            let g = it.next().unwrap();
            near(
                &format!("ramp_viridis at stop {k}"),
                g,
                stop(&VIRIDIS, k).map(decode),
            );
        }
        for k in tw {
            let g = it.next().unwrap();
            near(
                &format!("ramp_twilight at stop {k}"),
                g,
                stop(&TWILIGHT, k).map(decode),
            );
        }
        for t in clamps {
            let k = if t < 0.0 { 0 } else { 1 };
            near(
                &format!("ramp_viridis({t})"),
                it.next().unwrap(),
                stop(&VIRIDIS, [0, 255][k]).map(decode),
            );
            near(
                &format!("ramp_twilight({t})"),
                it.next().unwrap(),
                stop(&TWILIGHT, [0, 509][k]).map(decode),
            );
        }
        let (wl, wc) = spec.wheel_lc;
        for &t in &ts {
            let t = f64::from(t);
            near(
                &format!("ramp_grey({t})"),
                it.next().unwrap(),
                oklab_to_linear([t, 0.0, 0.0]),
            );
            for shift in ["", " + 1", " − 3"] {
                let g = it.next().unwrap();
                near(&format!("hue_wheel({t}{shift})"), g, oklch(wl, wc, t));
                assert!(
                    g.iter().all(|c| (0.0..=1.0).contains(c)),
                    "hue_wheel({t}{shift}) is out of gamut: {g:?}"
                );
            }
        }
    }

    #[test]
    fn prelude_luts_ramps_at_the_published_stops() {
        check_ramps(&gpu(), SPEC);
    }

    negative_control!(
        prelude_luts_ramps_at_the_published_stops,
        "a hue wheel at another lightness must fail",
        expected = "hue_wheel(0)",
        check_ramps(
            &gpu(),
            Spec {
                wheel_lc: (0.7, 0.12),
                ..SPEC
            }
        )
    );

    /// The twilight check's own control: a twilight read at viridis's stops must fail.
    #[cfg(feature = "controls")]
    fn check_twilight_is_not_viridis(gpu: &GpuHarness) {
        let got = eval_rgb(gpu, &[case(TWILIGHT_OP, &[fb(0.0)], &[])]);
        near(
            "ramp_twilight at stop 0",
            got[0],
            stop(&VIRIDIS, 0).map(decode),
        );
    }

    #[cfg(feature = "controls")]
    mod twilight_read_as_viridis {
        use super::*;

        negative_control!(
            prelude_luts_ramps_at_the_published_stops,
            "twilight's first stop is not viridis's",
            expected = "ramp_twilight at stop 0",
            check_twilight_is_not_viridis(&gpu())
        );
    }

    // ── range_norm ─────────────────────────────────────────────────────────────────────────────────────

    /// `range_norm(x, lo, hi, auto, meas)` per the requirement, in f64.
    fn range_norm_ref(x: f64, lo: f64, hi: f64, auto: bool, meas: [f64; 2], spec: Spec) -> f64 {
        let (l, h) = if auto == spec.auto_selects_meas {
            (meas[0], meas[1])
        } else {
            (lo, hi)
        };
        ((x - l) / (h - l)).clamp(0.0, 1.0)
    }

    /// The fixtures: x in and out of range, auto off (fixed, clamped) and on (the measured range, here a CPU min/max over
    /// a synthetic buffer, as at M1), the two ranges always different so the selection shows. Every range's width is a
    /// power of two, so the exact result is representable and the GPU must give it exactly.
    fn check_range_norm(gpu: &GpuHarness, spec: Spec) {
        let synthetic = [-3.0f64, 5.0, 1.0, 13.0, 7.5];
        let meas = [
            synthetic.iter().copied().fold(f64::INFINITY, f64::min),
            synthetic.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ];
        let mut fixtures: Vec<(f64, f64, f64, bool, [f64; 2])> = Vec::new();
        for x in [
            -9.0, -3.0, 0.0, 1.0, 3.0, 4.0, 5.0, 9.0, 13.0, 20.0, 1e30, -1e30,
        ] {
            fixtures.push((x, 0.0, 4.0, false, meas));
            fixtures.push((x, 0.0, 4.0, true, meas));
            fixtures.push((x, -6.0, -2.0, false, [-8.0, 8.0]));
            fixtures.push((x, -6.0, -2.0, true, [-8.0, 8.0]));
        }
        for v in synthetic {
            fixtures.push((v, 100.0, 132.0, true, meas));
        }
        let cases: Vec<Case> = fixtures
            .iter()
            .map(|&(x, lo, hi, auto, m)| {
                case(
                    RANGE_NORM,
                    &[fb(x as f32), fb(lo as f32), fb(hi as f32)],
                    &[u32::from(auto), fb(m[0] as f32), fb(m[1] as f32)],
                )
            })
            .collect();
        for (&(x, lo, hi, auto, m), p) in fixtures.iter().zip(eval(gpu, &cases)) {
            let want = range_norm_ref(x, lo, hi, auto, m, spec);
            let got = f64::from(f32::from_bits(p[0]));
            assert!(
                got == want,
                "range_norm({x}, {lo}, {hi}, auto = {auto}, meas = {m:?}) is {got}, not {want}"
            );
        }
        // The measured extremes map to the ramp's ends under auto.
        let ends = eval(
            gpu,
            &[
                case(
                    RANGE_NORM,
                    &[fb(meas[0] as f32), fb(0.0), fb(1.0)],
                    &[1, fb(meas[0] as f32), fb(meas[1] as f32)],
                ),
                case(
                    RANGE_NORM,
                    &[fb(meas[1] as f32), fb(0.0), fb(1.0)],
                    &[1, fb(meas[0] as f32), fb(meas[1] as f32)],
                ),
            ],
        );
        assert_eq!(
            [f32::from_bits(ends[0][0]), f32::from_bits(ends[1][0])],
            [0.0, 1.0],
            "range_norm under auto does not map the measured min and max to 0 and 1"
        );
    }

    #[test]
    fn range_norm_cpu_reference_vs_shader() {
        check_range_norm(&gpu(), SPEC);
    }

    negative_control!(
        range_norm_cpu_reference_vs_shader,
        "a reference with auto's selection inverted must fail",
        expected = "range_norm(",
        check_range_norm(
            &gpu(),
            Spec {
                auto_selects_meas: false,
                ..SPEC
            }
        )
    );

    // ── the dbg_* helpers ──────────────────────────────────────────────────────────────────

    /// The PCG hash as render contract Part 5 defines it (Jarzynski & Olano 2020, `pcg_hash`).
    fn pcg(v: u32) -> u32 {
        let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }

    /// The hatch's colour at `frag_xy`: stripe `((⌊x⌋ + ⌊y⌋) div width) mod 2`.
    fn hatch_at(spec: Spec, frag_xy: [f64; 2]) -> [u8; 3] {
        let s = frag_xy[0].floor() as i64 + frag_xy[1].floor() as i64;
        spec.hatch[s.div_euclid(spec.hatch_width).rem_euclid(2) as usize]
    }

    /// `dbg_cat`: for `n ≤ 8` the Okabe–Ito cycle at `i mod 8`, exactly; for `n > 8` every class on the golden angle,
    /// OKLCH at `golden_lc`, hue `frac(i·φ_g)` turns, the same colour whatever `n`, in gamut, and adjacent classes
    /// distinct.
    fn check_dbg_cat(gpu: &GpuHarness, spec: Spec) {
        let mut cases = Vec::new();
        let small: Vec<(u32, u32)> = (1..=8u32)
            .flat_map(|n| (0..n).map(move |i| (i, n)))
            .chain((8..24u32).map(|i| (i, 8)))
            .collect();
        for &(i, n) in &small {
            cases.push(case(CAT, &[i, n], &[]));
        }
        let classes: Vec<u32> = (0..64u32)
            .chain([255, 256, 1000, 65_535, 1 << 20])
            .collect();
        for &i in &classes {
            for n in [9u32, 64, 1 << 20] {
                cases.push(case(CAT, &[i, n], &[]));
            }
        }
        let got = eval_rgb(gpu, &cases);
        let mut it = got.into_iter();
        for &(i, n) in &small {
            exact8(
                &format!("dbg_cat({i}, {n})"),
                it.next().unwrap(),
                spec.okabe_ito[(i % 8) as usize],
            );
        }
        let (l, c) = spec.golden_lc;
        let mut previous: Option<[i64; 3]> = None;
        for &i in &classes {
            let want = oklch(l, c, (f64::from(i) * spec.phi_g).fract());
            for n in [9u32, 64, 1 << 20] {
                let g = it.next().unwrap();
                near(&format!("dbg_cat({i}, {n})"), g, want);
                assert!(
                    g.iter().all(|x| (0.0..=1.0).contains(x)),
                    "dbg_cat({i}, {n}) is out of gamut: {g:?}"
                );
                if i < 64 && n == 9 {
                    let now = to8(g);
                    assert_ne!(
                        Some(now),
                        previous,
                        "dbg_cat classes {i} and its predecessor show one colour"
                    );
                    previous = Some(now);
                }
            }
        }
    }

    #[test]
    fn dbg_helpers_cat() {
        check_dbg_cat(&gpu(), SPEC);
    }

    negative_control!(
        dbg_helpers_cat,
        "a golden angle stepping the other way must fail",
        expected = "dbg_cat(1, 9)",
        check_dbg_cat(
            &gpu(),
            Spec {
                phi_g: -SPEC.phi_g + 1.0 - 1e-9,
                ..SPEC
            }
        )
    );

    #[cfg(feature = "controls")]
    mod another_order {
        use super::*;

        negative_control!(
            dbg_helpers_cat,
            "an Okabe–Ito palette in another order must fail",
            expected = "dbg_cat(1, 2)",
            check_dbg_cat(
                &gpu(),
                Spec {
                    okabe_ito: {
                        let mut p = SPEC.okabe_ito;
                        p.swap(1, 2);
                        p
                    },
                    ..SPEC
                }
            )
        );
    }

    #[cfg(feature = "controls")]
    mod another_chroma {
        use super::*;

        negative_control!(
            dbg_helpers_cat,
            "a golden-angle palette at another chroma must fail",
            expected = "dbg_cat(",
            check_dbg_cat(
                &gpu(),
                Spec {
                    golden_lc: (0.75, 0.10),
                    ..SPEC
                }
            )
        );
    }

    /// `dbg_flag`, `dbg_hash_u32`, `dbg_lin` and `dbg_log` return their defined colours on fixture inputs.
    fn check_scalar_helpers(gpu: &GpuHarness, spec: Spec) {
        let hashes = [
            0u32,
            1,
            2,
            0xdead_beef,
            0x7fc0_0000,
            0xffff_ffff,
            0x8000_0000,
        ];
        // dbg_lin on [−2, 6]: the ends, beyond them (clamped), a quarter and the middle.
        let lin = [
            (-2.0f32, 0.0f64),
            (6.0, 1.0),
            (-100.0, 0.0),
            (100.0, 1.0),
            (0.0, 0.25),
            (2.0, 0.5),
        ];
        // dbg_log: s = ln(1 + |x|/eps), t = 1 − 1/(1 + s). x = eps·(e^k − 1) gives t = 1 − 1/(1 + k); the sign is not shown,
        // and only |x|/eps matters.
        let e = std::f64::consts::E;
        let mut logs: Vec<(f32, f32, f64)> = vec![(0.0, 1.0, 0.0), (-0.0, 1.0, 0.0)];
        for eps in [1.0f64, 1e-3, 1e3] {
            for k in [1.0f64, 3.0] {
                let x = eps * (e.powf(k) - 1.0);
                let t = 1.0 - 1.0 / (1.0 + k);
                logs.push((x as f32, eps as f32, t));
                logs.push((-x as f32, eps as f32, t));
            }
        }
        logs.push((1e30, 1.0, 1.0 - 1.0 / (1.0 + (1.0f64 + 1e30).ln())));
        let mut cases = vec![case(FLAG, &[1], &[]), case(FLAG, &[0], &[])];
        cases.extend(hashes.iter().map(|&v| case(HASH, &[v], &[])));
        cases.extend(
            lin.iter()
                .map(|&(x, _)| case(LIN, &[fb(x), fb(-2.0), fb(6.0)], &[])),
        );
        cases.extend(
            logs.iter()
                .map(|&(x, eps, _)| case(LOG, &[fb(x), fb(eps)], &[])),
        );
        let got = eval_rgb(gpu, &cases);
        let mut it = got.into_iter();
        exact8("dbg_flag(true)", it.next().unwrap(), spec.flag[0]);
        exact8("dbg_flag(false)", it.next().unwrap(), spec.flag[1]);
        for v in hashes {
            let h = pcg(v).to_le_bytes();
            exact8(
                &format!("dbg_hash_u32({v:#x})"),
                it.next().unwrap(),
                [h[0], h[1], h[2]],
            );
        }
        for (x, t) in lin {
            near(
                &format!("dbg_lin({x}, −2, 6)"),
                it.next().unwrap(),
                viridis(t),
            );
        }
        for (x, eps, t) in logs {
            near(
                &format!("dbg_log({x}, {eps})"),
                it.next().unwrap(),
                viridis(t),
            );
        }
    }

    #[test]
    fn dbg_helpers_flag_hash_lin_log() {
        check_scalar_helpers(&gpu(), SPEC);
    }

    negative_control!(
        dbg_helpers_flag_hash_lin_log,
        "a flag with green and red swapped must fail",
        expected = "dbg_flag(true)",
        check_scalar_helpers(
            &gpu(),
            Spec {
                flag: [SPEC.flag[1], SPEC.flag[0]],
                ..SPEC
            }
        )
    );

    /// `dbg_hash_u32` shows change: neighbouring words get different colours.
    fn check_hash_changes(gpu: &GpuHarness, step: u32) {
        let vs: Vec<u32> = (0..128u32).map(|k| 0x1234_0000 + k * step).collect();
        let cases: Vec<Case> = vs.iter().map(|&v| case(HASH, &[v], &[])).collect();
        let got: Vec<[i64; 3]> = eval_rgb(gpu, &cases).into_iter().map(to8).collect();
        for w in got.windows(2).zip(vs.windows(2)) {
            assert_ne!(
                w.0[0], w.0[1],
                "dbg_hash_u32 gives {:#x} and {:#x} one colour",
                w.1[0], w.1[1]
            );
        }
    }

    #[test]
    fn dbg_helpers_hash_shows_change() {
        check_hash_changes(&gpu(), 1);
    }

    negative_control!(
        dbg_helpers_hash_shows_change,
        "an unchanged word must show one colour",
        expected = "one colour",
        check_hash_changes(&gpu(), 0)
    );

    /// `dbg_sentinel(x, p)`: the absence NaN's exact bits (`0x7FC00000`, lowering Part 3a) draw the hatch at `p`, the same
    /// as `debug_invalid(p)`; any finite or infinite value, the stored sentinel −1.0 and the failed state's 0.0 among them,
    /// shows its literal value on the viridis ramp at `0.5 + 0.5·x/(1 + |x|)` (render contract Part 5), and
    /// never a hatch colour.
    fn check_sentinel(gpu: &GpuHarness, spec: Spec) {
        let ps: [[f64; 2]; 6] = [
            [0.5, 0.5],
            [4.5, 0.5],
            [2.5, 2.5],
            [7.5, 0.5],
            [17.25, 30.75],
            [100.5, 3.5],
        ];
        let values = [
            -1.0f32,
            0.0,
            -0.0,
            1.0,
            1e-45,
            f32::MAX,
            f32::MIN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        let mut cases = Vec::new();
        for p in ps {
            let pb = [fb(p[0] as f32), fb(p[1] as f32)];
            cases.push(case(SENTINEL, &[0x7fc0_0000], &pb));
            cases.push(case(INVALID, &[], &pb));
            for v in values {
                cases.push(case(SENTINEL, &[fb(v)], &pb));
            }
        }
        let got = eval_rgb(gpu, &cases);
        let mut it = got.into_iter();
        for p in ps {
            let nan = it.next().unwrap();
            let invalid = it.next().unwrap();
            exact8(&format!("dbg_sentinel(NaN, {p:?})"), nan, hatch_at(spec, p));
            assert_eq!(
                to8(nan),
                to8(invalid),
                "dbg_sentinel(NaN, {p:?}) is not debug_invalid({p:?})"
            );
            for v in values {
                let g = it.next().unwrap();
                let x = f64::from(v).clamp(-1e30, 1e30);
                near(
                    &format!("dbg_sentinel({v}, {p:?})"),
                    g,
                    viridis(0.5 + 0.5 * x / (1.0 + x.abs())),
                );
                for h in spec.hatch {
                    assert_ne!(
                        to8(g),
                        h.map(i64::from),
                        "dbg_sentinel({v}) draws a hatch colour (only NaN gets the hatch)"
                    );
                }
            }
        }
        // The fixture the requirement names: −1.0 at a quarter of the ramp (stops 63 and 64), not the hatch.
        let g = eval_rgb(gpu, &[case(SENTINEL, &[fb(-1.0)], &[fb(0.5), fb(0.5)])])[0];
        near("dbg_sentinel(−1.0)", g, viridis(0.25));
    }

    #[test]
    fn dbg_helpers_sentinel() {
        check_sentinel(&gpu(), SPEC);
    }

    negative_control!(
        dbg_helpers_sentinel,
        "a hatch with its stripes swapped must fail",
        expected = "dbg_sentinel(NaN, [0.5, 0.5])",
        check_sentinel(
            &gpu(),
            Spec {
                hatch: [SPEC.hatch[1], SPEC.hatch[0]],
                ..SPEC
            }
        )
    );

    /// The rendered field view: `dbg_sentinel` over a whole target, every pixel reading `bits`. The absence NaN draws the
    /// hatch from each pixel's own position, both colours present; any other value is one flat colour.
    fn check_sentinel_image(gpu: &GpuHarness, bits: u32, spec: Spec) {
        let (w, h) = (32u32, 16u32);
        let px = draw(gpu, "qa_sentinel", &[bits, 0, 0, 0], w, h);
        let mut seen = std::collections::BTreeSet::new();
        for (k, p) in px.iter().enumerate() {
            let xy = [(k as u32 % w) as f64 + 0.5, (k as u32 / w) as f64 + 0.5];
            exact8(
                &format!("the sentinel view at {xy:?}"),
                rgb(*p),
                hatch_at(spec, xy),
            );
            seen.insert(to8(rgb(*p)));
        }
        assert_eq!(seen.len(), 2, "the hatch is not two colours: {seen:?}");
    }

    #[test]
    fn dbg_helpers_sentinel_view_hatches_nan() {
        check_sentinel_image(&gpu(), 0x7fc0_0000, SPEC);
    }

    negative_control!(
        dbg_helpers_sentinel_view_hatches_nan,
        "a view of the stored sentinel −1.0 must not show the hatch",
        expected = "the sentinel view at",
        check_sentinel_image(&gpu(), (-1.0f32).to_bits(), SPEC)
    );

    // ── the hatch, and no collision ───────────────────────────────────────────────────────────────────────

    /// `debug_invalid(frag_xy)` over a whole target draws, at each pixel's own position, the proposal's stripes: `width`
    /// px wide across `x + y`, the two proposed colours exactly.
    fn check_hatch(gpu: &GpuHarness, spec: Spec) {
        let (w, h) = (64u32, 64u32);
        let px = draw(gpu, "qa_hatch", &[0, 0, 0, 0], w, h);
        for (k, p) in px.iter().enumerate() {
            let xy = [(k as u32 % w) as f64 + 0.5, (k as u32 / w) as f64 + 0.5];
            exact8(
                &format!("debug_invalid at {xy:?}"),
                rgb(*p),
                hatch_at(spec, xy),
            );
        }
    }

    #[test]
    fn dbg_helpers_hatch_pattern_on_the_gpu() {
        check_hatch(&gpu(), SPEC);
    }

    negative_control!(
        dbg_helpers_hatch_pattern_on_the_gpu,
        "stripes 2 px wide must fail",
        expected = "debug_invalid at",
        check_hatch(
            &gpu(),
            Spec {
                hatch_width: 2,
                ..SPEC
            }
        )
    );

    /// A published table: its name, its stop count and qa's anchor stops.
    type Table = (&'static str, usize, &'static [(usize, Rgb)]);

    /// colour_composition §7.1's LUTs whose stops are a published table, by name: the table file under
    /// `crates/render/tests/data/lut/` (sRGB-encoded stops in [0, 1], one per line, `#` comments), its stop count, and
    /// stops qa transcribed independently from the source the file names, matplotlib 3.8.0's `_cm_listed.py`
    /// (`_<name>_data`) and `_cm.py` (`_coolwarm_data`, Moreland's table), so that the file is checked against the table
    /// before it is measured. Viridis and twilight are drawn by the prelude's own ramps on the GPU ([`palette`]).
    const TABLES: [Table; 6] = [
        (
            "cividis",
            256,
            &[
                (0, [0.0, 0.135112, 0.304751]),
                (255, [0.995737, 0.909344, 0.217772]),
            ],
        ),
        (
            "plasma",
            256,
            &[
                (0, [0.050383, 0.029803, 0.527975]),
                (71, [0.534952, 0.031217, 0.650165]),
                (72, [0.54057, 0.03495, 0.64864]),
                (255, [0.940015, 0.975158, 0.131326]),
            ],
        ),
        (
            "magma",
            256,
            &[
                (0, [0.001462, 0.000466, 0.013866]),
                (255, [0.987053, 0.991438, 0.749504]),
            ],
        ),
        (
            "inferno",
            256,
            &[
                (0, [0.001462, 0.000466, 0.013866]),
                (255, [0.988362, 0.998364, 0.644924]),
            ],
        ),
        (
            "turbo",
            256,
            &[
                (0, [0.18995, 0.07176, 0.23217]),
                (83, [0.09662, 0.88454, 0.73316]),
                (84, [0.09958, 0.8904, 0.72393]),
                (255, [0.4796, 0.01583, 0.01055]),
            ],
        ),
        (
            "coolwarm",
            33,
            &[
                (0, [0.2298057, 0.298717966, 0.753683153]),
                (16, [0.865395197, 0.86541021, 0.865395561]),
                (32, [0.705673158, 0.01555616, 0.150232812]),
            ],
        ),
    ];

    /// A published table's stops, read from its file and checked against `anchors` and `count`.
    fn table(name: &str, count: usize, anchors: &[(usize, Rgb)]) -> Vec<Rgb> {
        let text = read(&format!("crates/render/tests/data/lut/{name}.txt"));
        let stops: Vec<Rgb> = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
                assert_eq!(v.len(), 3, "{name}: the line {l:?} is not one stop");
                [v[0], v[1], v[2]]
            })
            .collect();
        assert_eq!(
            stops.len(),
            count,
            "{name}: the table has {} stops, the source {count}",
            stops.len()
        );
        for (k, want) in anchors {
            assert_eq!(stops[*k], *want, "{name}: stop {k} is not the source's");
        }
        stops
    }

    /// The Principia palette's eight stops, read from the oracle itself, `principia_colour_explorer.html`'s
    /// `LUT.principia` (colour_composition §7.1), 8-bit sRGB as encoded fractions.
    fn principia_stops() -> Vec<Rgb> {
        let html = read("docs/gui/reference/principia_colour_explorer.html");
        let at = html
            .find("principia:[[")
            .expect("the explorer has no LUT.principia")
            + "principia:[".len();
        let body = &html[at..at + html[at..].find("]]").unwrap() + 1];
        let stops: Vec<Rgb> = body
            .split("],")
            .map(|s| {
                let v: Vec<f64> = s
                    .trim_matches(|c| c == '[' || c == ']')
                    .split(',')
                    .map(|x| x.trim().parse::<f64>().unwrap() / 255.0)
                    .collect();
                [v[0], v[1], v[2]]
            })
            .collect();
        assert_eq!(
            stops.len(),
            8,
            "LUT.principia has {} stops, not eight",
            stops.len()
        );
        stops
    }

    /// Cubehelix's reference, the analytic form with dd_colouring §3.8's parameters (s = 0.5, λ = 1.5, h = 1),
    /// clamped to [0, 1] and read as sRGB-encoded, as the explorer draws it.
    fn cubehelix(t: f64) -> Rgb {
        let phi = std::f64::consts::TAU * (0.5 / 3.0 - 1.5 * t);
        let a = t * (1.0 - t) / 2.0;
        let (c, s) = (phi.cos(), phi.sin());
        [
            t + a * (-0.14861 * c + 1.78277 * s),
            t + a * (-0.29227 * c - 0.90649 * s),
            t + a * (1.97294 * c),
        ]
        .map(|v| v.clamp(0.0, 1.0))
    }

    /// Samples per interval between two stops.
    const PER_INTERVAL: usize = 32;

    /// Every LUT of colour_composition §7.1 that the GPU ramps don't draw, as linear RGB: cividis, plasma, magma, inferno,
    /// Turbo, Cool-warm and the Principia palette at every stop and between each pair of neighbouring stops, mixed both in
    /// the sRGB encoding and in linear light (either way a ramp may draw them), and cubehelix along its analytic curve.
    /// Each entry is named `<lut> …` so a collision names its LUT.
    fn lut_palette() -> Vec<(String, Rgb)> {
        let mut luts: Vec<(&str, Vec<Rgb>)> = TABLES
            .iter()
            .map(|(n, c, a)| (*n, table(n, *c, a)))
            .collect();
        luts.push(("principia", principia_stops()));
        let mut out = Vec::new();
        for (name, stops) in &luts {
            for (k, w) in stops.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                let (la, lb) = (a.map(decode), b.map(decode));
                for j in 0..=PER_INTERVAL {
                    let f = j as f64 / PER_INTERVAL as f64;
                    let enc = [0, 1, 2].map(|c| decode(a[c] + (b[c] - a[c]) * f));
                    let lin = [0, 1, 2].map(|c| la[c] + (lb[c] - la[c]) * f);
                    out.push((format!("{name} stop {k} + {f:.3} (sRGB mix)"), enc));
                    out.push((format!("{name} stop {k} + {f:.3} (linear mix)"), lin));
                }
            }
        }
        let n = 255 * PER_INTERVAL;
        for j in 0..=n {
            let t = j as f64 / n as f64;
            out.push((format!("cubehelix at {t:.5}"), cubehelix(t).map(decode)));
        }
        out
    }

    /// One colour on each §7.1 LUT, as [`lut_palette`] draws it (mid-interval, in the sRGB mix), by the LUT's name.
    fn on_each_lut() -> Vec<(&'static str, Rgb)> {
        let mut v: Vec<(&'static str, Rgb)> = TABLES
            .iter()
            .map(|(n, c, a)| {
                let s = table(n, *c, a);
                let k = c / 3;
                (*n, [0, 1, 2].map(|i| decode((s[k][i] + s[k + 1][i]) / 2.0)))
            })
            .collect();
        let p = principia_stops();
        v.push((
            "principia",
            [0, 1, 2].map(|i| decode((p[3][i] + p[4][i]) / 2.0)),
        ));
        v.push(("cubehelix", cubehelix(0.37).map(decode)));
        v
    }

    /// Every palette entry the requirement names: as the GPU draws them, `dbg_cat`'s Okabe–Ito and golden-angle classes,
    /// `dbg_flag`, viridis, twilight, the grey ramp and the hue wheel, sampled; and the outcome palette with `#E034C6` and
    /// every LUT of colour_composition §7.1 ([`lut_palette`]).
    fn palette(gpu: &GpuHarness) -> Vec<(String, Rgb)> {
        let mut named = Vec::new();
        let mut cases = Vec::new();
        for i in 0..8u32 {
            named.push(format!("dbg_cat({i}, 8)"));
            cases.push(case(CAT, &[i, 8], &[]));
        }
        for i in 0..512u32 {
            named.push(format!("dbg_cat({i}, 512)"));
            cases.push(case(CAT, &[i, 512], &[]));
        }
        for b in 0..2u32 {
            named.push(format!("dbg_flag({b})"));
            cases.push(case(FLAG, &[b], &[]));
        }
        for j in 0..=2048u32 {
            let t = j as f32 / 2048.0;
            for (op, name) in [
                (VIRIDIS_OP, "ramp_viridis"),
                (TWILIGHT_OP, "ramp_twilight"),
                (GREY_OP, "ramp_grey"),
                (WHEEL_OP, "hue_wheel"),
            ] {
                named.push(format!("{name}({t})"));
                cases.push(case(op, &[fb(t)], &[]));
            }
        }
        let mut out: Vec<(String, Rgb)> = named.into_iter().zip(eval_rgb(gpu, &cases)).collect();
        out.extend(
            OUTCOME
                .iter()
                .map(|&h| (format!("outcome #{h:06X}"), hex(h))),
        );
        out.extend(lut_palette());
        out
    }

    /// Each of `hatch`'s colours is farther in OKLab from every palette entry than the flat magenta `#FF00FF` is from
    /// `#E034C6`, the collision the requirement ruled out.
    fn check_no_collision(hatch: [Rgb; 2], palette: &[(String, Rgb)]) {
        let ruled = dist(hex(0xFF00FF), hex(0xE034C6));
        for (k, c) in hatch.iter().enumerate() {
            let (d, name) = palette
                .iter()
                .map(|(n, p)| (dist(*c, *p), n))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap();
            assert!(
                d > ruled,
                "the hatch's colour {k} collides with {name}: {d:.4} in OKLab, no farther than #FF00FF from #E034C6 \
                 ({ruled:.4})"
            );
        }
    }

    #[test]
    fn dbg_helpers_hatch_collides_with_no_palette_entry_on_the_gpu() {
        let gpu = gpu();
        let drawn = eval_rgb(
            &gpu,
            &[
                case(INVALID, &[], &[fb(0.5), fb(0.5)]),
                case(INVALID, &[], &[fb(4.5), fb(0.5)]),
            ],
        );
        check_no_collision([drawn[0], drawn[1]], &palette(&gpu));
    }

    negative_control!(
        dbg_helpers_hatch_collides_with_no_palette_entry_on_the_gpu,
        "the flat magenta the requirement kept must collide",
        expected = "collides with outcome #E034C6",
        check_no_collision([hex(0xFF00FF), hex(0x48FFFF)], &palette(&gpu()))
    );

    /// Each hatch colour is clear of every §7.1 LUT on its own, each LUT measured: the palette has entries named for all
    /// ten (viridis and twilight from the GPU ramps, the rest from [`lut_palette`]), and a colour taken on each LUT is
    /// found to collide with that LUT by name, so no LUT is missing from the measurement or mislabelled.
    fn check_every_lut_measured(hatch: [Rgb; 2], palette: &[(String, Rgb)]) {
        for name in [
            "ramp_viridis",
            "cividis",
            "plasma",
            "magma",
            "inferno",
            "ramp_twilight",
            "coolwarm",
            "principia",
            "cubehelix",
            "turbo",
        ] {
            let n = palette.iter().filter(|(p, _)| p.starts_with(name)).count();
            assert!(n >= 33, "the palette samples {name} {n} times");
        }
        for (name, c) in on_each_lut() {
            let got = std::panic::catch_unwind(|| check_no_collision([c, c], palette));
            let msg = match got {
                Ok(()) => panic!("a colour on {name} is not found to collide with it"),
                Err(e) => e.downcast_ref::<String>().cloned().unwrap_or_default(),
            };
            assert!(
                msg.contains(&format!("collides with {name}")),
                "a colour on {name} is matched elsewhere: {msg}"
            );
        }
        check_no_collision(hatch, palette);
    }

    #[test]
    fn hatch_clear_of_every_colour_composition_lut() {
        let gpu = gpu();
        let drawn = eval_rgb(
            &gpu,
            &[
                case(INVALID, &[], &[fb(0.5), fb(0.5)]),
                case(INVALID, &[], &[fb(4.5), fb(0.5)]),
            ],
        );
        check_every_lut_measured([drawn[0], drawn[1]], &palette(&gpu));
    }

    negative_control!(
        hatch_clear_of_every_colour_composition_lut,
        "the aquamarine #50FFD2 physics review 5406355539 found 0.072 from Turbo must collide with turbo",
        expected = "collides with turbo",
        check_every_lut_measured([hex(0x9B00FF), hex(0x50FFD2)], &palette(&gpu()))
    );
}
