//! The field ramp's compactions, ramps and defaults (`render::colour::field_ramp`, `render::colour::defaults`;
//! colour_composition §1.2, §4.1; dd_colouring §3.6, §4 seam 5, §5 test 7; TASK-M7-05):
//! - REQ-COL-039: each compaction form is monotone on its domain; the symlog has `b(x) + b(−x) = 1` and `b(0) = ½`
//!   exactly; `log` styles the −1.0 sentinel instead of ramping it; the forms are R-411's, the debug views' `dbg_log`
//!   and the drift views' symlog; and `compaction.wgsl` computes them on the GPU (`compaction_forms_*`); the ramp kinds
//!   on the GPU agree with their CPU twins (`ramp_kinds_*`);
//! - REQ-COL-016: the default ramp registry returns the stated ramp and polarity per field role, "signed" read from the
//!   declared range as R-400 reads it (`default_ramps_*`);
//! - REQ-COL-032: a field's ledger scale changes, and the view re-styles while the sim buffer stays as it was, read
//!   back (`ledger_scale_restyle_*`): the measure of "the dispatch counter is unchanged" here, as the render loop has
//!   no integrate path whose frame-record counters could move;
//! - REQ-COL-024: FTLE bound as the colour, through a ramp, and as the brightness, each compiles and renders as its CPU
//!   twin has it (`field_either_role_*`).
//!
//! Each test registers its negative control (R-176).

#[path = "support/old_ramp.rs"]
mod old_ramp;

use ledger::constants::{DIVERGING_X0, LOG_FLOORS};
use ledger::gen::numeric::{cyclic_period, End};
use ledger::schema::{Bound, Declaration, Entry, Range, Scale};
use render::assemble::{self, Kind, Node, Occupant, PortType, Shape, Stain, Tier};
use render::codegen::Slot;
use render::colour::combine::{combine, Combiner, LRange};
use render::colour::defaults::{self, DefaultRamp, Resolve, Role};
use render::colour::field_ramp::{
    Compaction, FieldRamp, Invalid, Lut, Map, Polarity, Ramp, Reads, ScalarField, Shown,
    COMPACTION_WGSL, RAMP_WGSL,
};
use render::compositor::LAYER_FORMAT;
use render::frame_record::RenderLoop;
use render::pipeline_cache::FrameInputs;
use render::present::{self, Rgb};
use render::registry::ZERO_SOURCE;
use validation::golden_scene::{render_stain, row_scene, scene, Colouring, Scene};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

fn gpu() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
}

/// The ledger's validated entries.
fn entries() -> Vec<Entry> {
    let l = ledger::payload::ledger();
    ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}"))
}

/// The entry `name`.
fn entry(name: &str) -> Entry {
    entries()
        .into_iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"))
}

/// The sim key the tests read with: `eps_E` and `eps_L` at 2⁻²⁰, a value of the tests' own.
fn sim_key(name: &str) -> Option<f64> {
    match name {
        "eps_E" | "eps_L" => Some(EPS),
        _ => None,
    }
}

const EPS: f64 = 1.0 / 1_048_576.0;

fn resolve() -> Resolve<'static> {
    Resolve { sim_key: &sim_key }
}

// ── REQ-COL-039: the forms ───────────────────────────────────────────────────────────────────────────────────────

/// `n + 1` points from `-hi` to `hi`, logarithmically spaced in magnitude from `lo`, with 0 and both signs.
fn symmetric(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    let mut xs = vec![0.0];
    for k in 0..=n {
        let m = lo * (hi / lo).powf(k as f64 / n as f64);
        xs.push(m);
        xs.push(-m);
    }
    xs.sort_by(f64::total_cmp);
    xs
}

/// `n + 1` points from `lo` to `hi`, evenly spaced.
fn even(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|k| lo + (hi - lo) * k as f64 / n as f64)
        .collect()
}

/// Each form's domain, as dd_colouring §3.6 places it, and whether it is strictly increasing there.
fn forms() -> Vec<(Compaction, Vec<f64>, bool)> {
    let period = cyclic_period();
    let mut log = vec![0.0];
    log.extend(symmetric(1e-9, 1e9, 400).into_iter().filter(|x| *x > 0.0));
    vec![
        // lin: increasing on [lo, hi], clamped beyond, so non-decreasing on ℝ.
        (
            Compaction::Lin { lo: -1.0, hi: 3.0 },
            even(-1.0, 3.0, 400),
            true,
        ),
        (
            Compaction::Lin { lo: -1.0, hi: 3.0 },
            even(-9.0, 9.0, 400),
            false,
        ),
        // log: its domain is x ≥ 0, x < 0 being the styled sentinel.
        (
            Compaction::Log {
                eps: 1.0 / 16_384.0,
            },
            log,
            true,
        ),
        // cyclic: one period, [0, period).
        (
            Compaction::Cyclic { period },
            even(0.0, period * (1.0 - 1e-9), 400),
            true,
        ),
        // diverging: ℝ, at two scales.
        (
            Compaction::Diverging { x0: EPS },
            symmetric(1e-12, 1e9, 400),
            true,
        ),
        (
            Compaction::Diverging { x0: 1.0 },
            symmetric(1e-9, 1e9, 400),
            true,
        ),
        // flag: {0, 1}.
        (Compaction::Flag, vec![0.0, 1.0], true),
    ]
}

/// Each form `place` gives is monotone on its domain, within [0, 1], strictly where `strict`.
fn check_monotone(place: impl Fn(&Compaction, f64) -> f64) {
    for (c, xs, strict) in forms() {
        let bs: Vec<f64> = xs.iter().map(|&x| place(&c, x)).collect();
        for (k, w) in bs.windows(2).enumerate() {
            let ok = if strict { w[1] > w[0] } else { w[1] >= w[0] };
            assert!(
                ok,
                "{c:?} is not monotone at {} → {}: {} then {}",
                xs[k],
                xs[k + 1],
                w[0],
                w[1]
            );
        }
        for (x, b) in xs.iter().zip(&bs) {
            assert!((0.0..=1.0).contains(b), "{c:?} places {x} at {b}");
        }
    }
}

#[test]
fn compaction_forms_monotone_on_their_domains() {
    check_monotone(Compaction::place);
}

negative_control!(
    compaction_forms_monotone_on_their_domains,
    "a form reversed, 1 − b, is caught",
    expected = "is not monotone",
    check_monotone(|c, x| 1.0 - c.place(x))
);

/// The ends and the boundaries of each form: `lin` 0 at `lo` and 1 at `hi`, clamped beyond; `log` 0 at 0 and below
/// its top; `cyclic` 0 at 0 and again at one period; `flag` 1 for any non-zero value.
fn check_ends(c: impl Fn(Compaction, f64) -> f64) {
    let lin = Compaction::Lin { lo: -1.0, hi: 3.0 };
    for (x, b) in [(-1.0, 0.0), (3.0, 1.0), (-2.0, 0.0), (4.0, 1.0), (1.0, 0.5)] {
        assert_eq!(c(lin, x), b, "lin places {x}");
    }
    let log = Compaction::Log { eps: 0.5 };
    assert_eq!(c(log, 0.0), 0.0, "log places 0 at 0");
    assert_eq!(c(log, -0.0), 0.0, "log places −0 at 0");
    assert_eq!(c(log, -1.0), 0.0, "log's x < 0 maps to 0");
    assert!(c(log, 1e300) < 1.0, "log stays below 1");
    let cyclic = Compaction::Cyclic { period: 4.0 };
    for (x, b) in [
        (0.0, 0.0),
        (4.0, 0.0),
        (1.0, 0.25),
        (-1.0, 0.75),
        (9.0, 0.25),
    ] {
        assert_eq!(c(cyclic, x), b, "cyclic places {x}");
    }
    for (x, b) in [
        (0.0, 0.0),
        (-0.0, 0.0),
        (1.0, 1.0),
        (-1.0, 1.0),
        (1e-30, 1.0),
    ] {
        assert_eq!(c(Compaction::Flag, x), b, "flag places {x}");
    }
}

#[test]
fn compaction_forms_ends_and_boundaries() {
    check_ends(|c, x| c.place(x));
}

negative_control!(
    compaction_forms_ends_and_boundaries,
    "a cyclic form that truncates, Rust's `fract` (x − trunc x), places −1 at −0.25",
    expected = "cyclic places -1",
    check_ends(|c, x| match c {
        Compaction::Cyclic { period } => (x / period).fract(),
        _ => c.place(x),
    })
);

/// The symlog's `b(x) + b(−x)` is 1 and `b(0)` ½, both exactly, at each scale and over every magnitude.
fn check_symmetric(place: impl Fn(f64, f64) -> f64) {
    for x0 in [EPS, 1.0, 3.0] {
        assert_eq!(place(x0, 0.0), 0.5, "b(0) at x₀ = {x0}");
        assert_eq!(place(x0, -0.0), 0.5, "b(−0) at x₀ = {x0}");
        for x in symmetric(1e-30, 1e30, 600) {
            let (a, b) = (place(x0, x), place(x0, -x));
            assert_eq!(a + b, 1.0, "b({x}) + b({}) = {a} + {b} at x₀ = {x0}", -x);
        }
    }
}

#[test]
fn compaction_forms_symlog_symmetric_and_centred() {
    check_symmetric(|x0, x| Compaction::Diverging { x0 }.place(x));
}

negative_control!(
    compaction_forms_symlog_symmetric_and_centred,
    "a symlog centred off ½ (½ + ½·g without the sign) is caught",
    expected = "b(",
    check_symmetric(|x0, x| {
        let s = (1.0 + f64::abs(x) / x0).ln();
        0.5 + 0.5 * (1.0 - 1.0 / (1.0 + s)) * if x == 0.0 { 0.0 } else { 1.0 }
    })
);

/// The forms are R-411's: `log` is the debug views' `dbg_log` placement, `1 − 1/(1 + ln(1 + |x|/ε))`, with the
/// field's own ε; `diverging` the drift views' symlog, `s = sign(x)·ln(1 + |x|/x₀)` at `½ + ½·s/(1 + |s|)`, which
/// [`Compaction::place`] forms as `1 − u` below zero, the same value to the last bit or one rounding of 1.
fn check_r411(log: impl Fn(f64, f64) -> f64) {
    for eps in [1.0 / 16_384.0, 1.0 / 1_048_576.0, 0.5] {
        for x in even(0.0, 4.0, 200)
            .into_iter()
            .chain(symmetric(1e-9, 1e9, 100))
        {
            let x = x.abs();
            assert_eq!(
                log(eps, x),
                present::dbg_log_t(x, eps),
                "log at {x}, ε = {eps}: not the debug views' placement"
            );
        }
    }
    for x0 in [EPS, 1.0] {
        for x in symmetric(1e-9, 1e9, 200) {
            let s = x.signum() * (1.0 + x.abs() / x0).ln();
            let want = if x == 0.0 {
                0.5
            } else {
                0.5 + 0.5 * s / (1.0 + s.abs())
            };
            let got = Compaction::Diverging { x0 }.place(x);
            assert!(
                (got - want).abs() <= f64::EPSILON,
                "symlog at {x}, x₀ = {x0}: {got}, the drift views' {want}"
            );
        }
    }
}

#[test]
fn compaction_forms_are_r411s() {
    check_r411(|eps, x| Compaction::Log { eps }.place(x));
}

negative_control!(
    compaction_forms_are_r411s,
    "§3.6's old ranged log, (ln x − ln lo)/(ln hi − ln lo) over [ε, 10⁶], is not R-411's",
    expected = "not the debug views' placement",
    check_r411(|eps, x| ((x.max(eps).ln() - eps.ln()) / (1e6f64.ln() - eps.ln())).clamp(0.0, 1.0))
);

/// The `closure_min` ramp `log` over the given values: −1.0, the sentinel, then the values of [`LOG_VALUES`].
fn log_ramp(c: Compaction) -> FieldRamp {
    FieldRamp::new(
        ScalarField::payload("closure_min").unwrap_or_else(|e| panic!("{e}")),
        c,
        Map::ramp(Ramp::Lut(Lut::Viridis)),
    )
}

/// `closure_min`'s stored values in the sentinel scene: the −1.0 sentinel first, then 0, the floor, and above.
const LOG_VALUES: [f32; 8] = [-1.0, 0.0, 1.1920929e-7, 1e-5, 1e-3, 0.1, 1.0, 2.0];

/// `closure_min`'s floor, its register entry.
fn closure_floor() -> f64 {
    LOG_FLOORS
        .iter()
        .find(|(n, _)| *n == "closure_min")
        .map(|(_, k)| k.number())
        .expect("closure_min's floor")
}

/// The ramp styles the −1.0 sentinel, in its WGSL's invalid test and in its CPU twin, and on the GPU draws it as the
/// invalid colour, `#141418` (R-467), while every other value is on the ramp.
fn check_sentinel(h: &GpuHarness, ramp: &FieldRamp) {
    let wgsl = ramp.wgsl();
    assert!(
        wgsl.contains("|| v < 0.0) {"),
        "the ramp's invalid test does not style a negative value:\n{wgsl}"
    );
    assert_eq!(ramp.shown(-1.0, true), Shown::Invalid, "−1.0 is ramped");
    let mut s = row_scene(
        "log_sentinel",
        LOG_VALUES.len() as u32,
        Colouring::View("closure_min"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    for (i, v) in LOG_VALUES.into_iter().enumerate() {
        s.set.sample(i as u32).closure_min(v);
    }
    let image = render_with(h, &s, ramp, None);
    check_image(&s, &image, ramp, "the log ramp");
}

#[test]
fn compaction_forms_log_styles_the_sentinel() {
    let ramp = log_ramp(Compaction::Log {
        eps: closure_floor(),
    });
    assert_eq!(
        ramp.shown(0.0, true),
        Shown::Ramp(0.0),
        "0 is the ramp's start"
    );
    check_sentinel(&gpu(), &ramp);
}

negative_control!(
    compaction_forms_log_styles_the_sentinel,
    "a lin compaction, which ramps −1.0 to its start, is caught",
    expected = "the ramp's invalid test does not style a negative value",
    check_sentinel(&gpu(), &log_ramp(Compaction::Lin { lo: 0.0, hi: 2.0 }))
);

// ── The forms and ramps on the GPU ───────────────────────────────────────────────────────────────────────────────

/// The entry the GPU checks append to the prelude, the compactions and the ramps: each pixel of a `CASE_WIDTH`-wide
/// target evaluates case `i`, `(op, x, k, 0)`, and returns its result's bits.
const ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> cases: array<vec4<u32>>;

const CASE_WIDTH: u32 = 64u;

fn rgb(c: vec3<f32>) -> vec4<u32> { return vec4<u32>(bitcast<vec3<u32>>(c), 0u); }

const C0: vec3<f32> = vec3<f32>(0.1, 0.2, 0.3);
const C1: vec3<f32> = vec3<f32>(0.9, 0.5, 0.0);
const C2: vec3<f32> = vec3<f32>(0.25, 0.75, 1.0);

@fragment
fn t_compaction(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let a = cases[u32(pos.y) * CASE_WIDTH + u32(pos.x)];
    let x = bitcast<f32>(a.y);
    let k = bitcast<f32>(a.z);
    switch a.x {
        case 1u: { return vec4<u32>(bitcast<u32>(compact_log(x, k)), 0u, 0u, 0u); }
        case 2u: { return vec4<u32>(bitcast<u32>(compact_cyclic(x, k)), 0u, 0u, 0u); }
        case 3u: {
            let b = compact_symlog(x, k);
            let c = compact_symlog(-x, k);
            return vec4<u32>(bitcast<u32>(b), bitcast<u32>(c), bitcast<u32>(b + c), 0u);
        }
        case 4u: { return vec4<u32>(bitcast<u32>(compact_flag(x)), 0u, 0u, 0u); }
        case 5u: { return rgb(ramp_lerp(x, C0, C1)); }
        case 6u: { return rgb(ramp_diverging(x, C0, C2, C1)); }
        case 7u: { return rgb(ramp_bands(x, k, 0.25, C1, C0)); }
        default: { return vec4<u32>(0xffffffffu); }
    }
}
";

const CASE_WIDTH: usize = 64;
const LOG: u32 = 1;
const CYCLIC: u32 = 2;
const SYMLOG: u32 = 3;
const FLAG: u32 = 4;
const LERP: u32 = 5;
const DIVERGING: u32 = 6;
const BANDS: u32 = 7;

/// The colours the entry's ramps take, as f32 values.
const C0: Rgb = [0.1f32 as f64, 0.2f32 as f64, 0.3f32 as f64];
const C1: Rgb = [0.9f32 as f64, 0.5, 0.0];
const C2: Rgb = [0.25, 0.75, 1.0];

/// Each case `(op, x, k)` evaluated on the GPU after the prelude, `compaction` and the ramps: its four result words.
fn run(h: &GpuHarness, compaction: &str, cases: &[(u32, f32, f32)]) -> Vec<[u32; 4]> {
    let module = format!(
        "{}\n{compaction}\n{RAMP_WGSL}\n{ENTRY}",
        ledger::gen::prelude::wgsl(Tier::FULL)
    );
    let words: Vec<u32> = cases
        .iter()
        .flat_map(|&(op, x, k)| [op, x.to_bits(), k.to_bits(), 0])
        .collect();
    let rows = cases.len().div_ceil(CASE_WIDTH);
    let kernel = h
        .fragment(
            &module,
            "t_compaction",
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

/// The bound on a GPU form's difference from its f64 twin at f32: WGSL's `log` is within 2⁻²¹ absolute on
/// [0.5, 2] and 3 ULP relative elsewhere (WGSL § "Floating Point Accuracy"), and `b = 1 − 1/(1 + s)` has
/// `|db/ds| ≤ 1`, so the form's error is the log's, a few f32 roundings of `|x|/k` and of the division, each at most
/// 2⁻²⁴ relative: 2⁻¹⁸ covers them with room. Above `|x| = k·2⁶⁴`, where `s` is formed as `ln|x| − ln k`, each log's
/// 3 ULP is of a value up to ~89 in size, but there `s > 44` and `|db/ds| = 1/(1 + s)² < 2⁻¹¹`.
const FORM_BOUND: f64 = 1.0 / 262_144.0;

/// The forms on the GPU: within [`FORM_BOUND`] of their CPU twins; the symlog's `b(x) + b(−x)` exactly 1 and `b(0)`
/// exactly ½ in f32 too.
fn check_gpu_forms(h: &GpuHarness, compaction: &str) {
    let mut cases = Vec::new();
    for x in symmetric(1e-7, 1e7, 60) {
        let x = x as f32;
        cases.push((SYMLOG, x, 1.0));
        cases.push((SYMLOG, x, EPS as f32));
        if x >= 0.0 {
            cases.push((LOG, x, 1.0 / 16_384.0));
        }
        // `x/period` at f32 has a spacing of 2⁻²⁴ of its own size, so `fract` is placed to FORM_BOUND only while
        // the quotient stays within 2⁶, some sixty turns: beyond, the f32 quotient, not the form, decides.
        if x.abs() <= 400.0 {
            cases.push((CYCLIC, x, cyclic_period() as f32));
        }
        cases.push((FLAG, x, 0.0));
    }
    let got = run(h, compaction, &cases);
    for (&(op, x, k), p) in cases.iter().zip(&got) {
        let b = f64::from(f32::from_bits(p[0]));
        let (x, k) = (f64::from(x), f64::from(k));
        let want = match op {
            LOG => Compaction::Log { eps: k }.place(x),
            CYCLIC => Compaction::Cyclic { period: k }.place(x),
            SYMLOG => {
                let (lo, sum) = (f32::from_bits(p[1]), f32::from_bits(p[2]));
                assert_eq!(sum, 1.0, "on the GPU, b({x}) + b({}) = {b} + {lo}", -x);
                if x == 0.0 {
                    assert_eq!(b, 0.5, "on the GPU, b(0) = {b}");
                }
                Compaction::Diverging { x0: k }.place(x)
            }
            _ => Compaction::Flag.place(x),
        };
        // `cyclic` wraps at the period: a value one rounding from it may land at either end.
        let d = (b - want).abs();
        let d = if op == CYCLIC { d.min(1.0 - d) } else { d };
        assert!(
            d <= FORM_BOUND,
            "op {op} at x = {x}, k = {k}: the GPU's {b}, the twin's {want}"
        );
    }
}

#[test]
fn compaction_forms_on_the_gpu_match_the_twins() {
    check_gpu_forms(&gpu(), COMPACTION_WGSL);
}

negative_control!(
    compaction_forms_on_the_gpu_match_the_twins,
    "a GPU symlog formed as ½ + ½·sign(x)·g, not 1 − u below zero, does not sum to 1 exactly",
    expected = "on the GPU, b(",
    check_gpu_forms(
        &gpu(),
        &COMPACTION_WGSL.replace(
            "return select(1.0 - u, u, x >= 0.0);",
            "return 0.5 + sign(x) * (u - 0.5) + 1e-7;"
        )
    )
);

/// `log` and the symlog at the f32 extremes of `|x|/k` (the forms take any finite value): `|x|` near `f32::MAX` over a
/// scale of 2⁻²⁰, where `|x|/k` itself would overflow to +∞, and `|x|` at `k·2⁶⁴` and one f32 step either side of
/// it, where `compaction.wgsl` switches from `ln(1 + |x|/k)` to `ln|x| − ln k`: each GPU value finite, below 1 and
/// within [`FORM_BOUND`] of its twin, the symlog's sum still exactly 1.
fn check_gpu_forms_extremes(h: &GpuHarness, compaction: &str) {
    let mut cases = Vec::new();
    for k in [1.0f32 / 1_048_576.0, 1.0 / 16_384.0, 1.0] {
        let edge = k * 18_446_744_073_709_551_616.0;
        let at = [edge.next_down(), edge, edge.next_up()];
        for x in at.into_iter().chain([1e20, 4e32, 1e36, f32::MAX]) {
            cases.push((LOG, x, k));
            cases.push((SYMLOG, x, k));
            cases.push((SYMLOG, -x, k));
        }
    }
    let got = run(h, compaction, &cases);
    for (&(op, x, k), p) in cases.iter().zip(&got) {
        let b = f32::from_bits(p[0]);
        let (xd, kd) = (f64::from(x), f64::from(k));
        let want = if op == LOG {
            Compaction::Log { eps: kd }.place(xd)
        } else {
            let sum = f32::from_bits(p[2]);
            assert_eq!(sum, 1.0, "on the GPU, b({x}) + b({}) = {sum}", -x);
            Compaction::Diverging { x0: kd }.place(xd)
        };
        assert!(
            b.is_finite() && (0.0..1.0).contains(&b),
            "op {op} at x = {x}, k = {k}: the GPU's {b} is not in [0, 1)"
        );
        assert!(
            (f64::from(b) - want).abs() <= FORM_BOUND,
            "op {op} at x = {x}, k = {k}: the GPU's {b}, the twin's {want}"
        );
    }
}

#[test]
fn compaction_forms_on_the_gpu_hold_at_the_f32_extremes() {
    check_gpu_forms_extremes(&gpu(), COMPACTION_WGSL);
}

negative_control!(
    compaction_forms_on_the_gpu_hold_at_the_f32_extremes,
    "a GPU log formed as ln(1 + |x|/k), whose quotient overflows to +∞ for a huge x, is caught",
    expected = "op 1 at x = ",
    check_gpu_forms_extremes(
        &gpu(),
        &COMPACTION_WGSL.replace(
            "return select(below, above, huge);",
            "return log(1.0 + a / s);"
        )
    )
);

/// The ramp kinds on the GPU agree with their CPU twins (`Ramp::colour`) within f32 rounding of a mix, including at
/// the ends, the diverging ramp's neutral at ½ and the bands' edges.
fn check_gpu_ramps(h: &GpuHarness, ramp: &str) {
    let mut cases = Vec::new();
    for t in even(-0.25, 1.25, 120)
        .into_iter()
        .chain([0.0, 0.5, 1.0, 0.24, 0.26, 0.49])
    {
        let t = t as f32;
        cases.push((LERP, t, 0.0));
        cases.push((DIVERGING, t, 0.0));
        cases.push((BANDS, t, 4.0));
    }
    let module_cases = run_ramps(h, ramp, &cases);
    for (&(op, t, k), p) in cases.iter().zip(&module_cases) {
        let got = [0, 1, 2].map(|c| f64::from(f32::from_bits(p[c])));
        let r = match op {
            LERP => Ramp::Lerp { c0: C0, c1: C1 },
            DIVERGING => Ramp::Diverging {
                lo: C0,
                mid: C2,
                hi: C1,
            },
            _ => Ramp::Bands {
                n: f64::from(k),
                width: 0.25,
                line: C1,
                base: C0,
            },
        };
        let want = r.colour(f64::from(t));
        for c in 0..3 {
            assert!(
                (got[c] - want[c]).abs() <= 1e-6,
                "{} at t = {t}: the GPU's {got:?}, the twin's {want:?}",
                r.name()
            );
        }
    }
    let neutral = run_ramps(h, ramp, &[(DIVERGING, 0.5, 0.0)])[0];
    assert_eq!(
        [0, 1, 2].map(|c| f64::from(f32::from_bits(neutral[c]))),
        C2,
        "the diverging ramp is not its neutral at ½"
    );
}

/// [`run`] with the ramps' WGSL `ramp` in place of `ramp.wgsl`.
fn run_ramps(h: &GpuHarness, ramp: &str, cases: &[(u32, f32, f32)]) -> Vec<[u32; 4]> {
    let module = format!(
        "{}\n{COMPACTION_WGSL}\n{ramp}\n{ENTRY}",
        ledger::gen::prelude::wgsl(Tier::FULL)
    );
    let words: Vec<u32> = cases
        .iter()
        .flat_map(|&(op, x, k)| [op, x.to_bits(), k.to_bits(), 0])
        .collect();
    let rows = cases.len().div_ceil(CASE_WIDTH);
    let kernel = h
        .fragment(
            &module,
            "t_compaction",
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

#[test]
fn ramp_kinds_on_the_gpu_match_the_twins() {
    check_gpu_ramps(&gpu(), RAMP_WGSL);
}

negative_control!(
    ramp_kinds_on_the_gpu_match_the_twins,
    "a diverging ramp whose halves meet at ⅓, not ½, is caught",
    expected = "diverging at t",
    check_gpu_ramps(
        &gpu(),
        &RAMP_WGSL
            .replace("mix(mid, hi, 2.0 * u - 1.0)", "mix(mid, hi, 1.5 * u - 0.5)")
            .replace("mix(lo, mid, 2.0 * u)", "mix(lo, mid, 3.0 * u)")
            .replace("u < 0.5", "u < 0.33333334")
    )
);

// ── REQ-COL-016: the default ramp per field role ─────────────────────────────────────────────────────────────────

/// A field's expected default: its role, ramp, polarity and compaction.
type Want = (Role, Lut, Polarity, Compaction);

/// The run-time values the registry's `lin` ranges are placed at in [`check_placed`]: the measured `(−3, 5)` and a
/// horizon of 1000 steps.
const READS: Reads = Reads {
    u_range: [-3.0, 5.0],
    horizon_steps: 1000,
};

/// A `lin` range read at run time, `lo` and `hi` its ends, `symmetric` for a signed field.
fn read(lo: End, hi: End, symmetric: bool) -> Compaction {
    Compaction::LinRead { lo, hi, symmetric }
}

/// `e` with its name, scale and range replaced: a test's ledger entry.
fn edited(name: &'static str, scale: Scale, lo: Bound, hi: Bound) -> Entry {
    let mut e = entry("ftle");
    e.name = name;
    e.scale = scale;
    e.range = Range { lo, hi };
    e.declaration = Some(Declaration::Cited("a test's range"));
    e
}

/// The defaults the registry must give, by field.
fn wants() -> Vec<(Entry, Want)> {
    use Bound::{Closed, Unbounded};
    let floor = |n: &str| {
        LOG_FLOORS
            .iter()
            .find(|(f, _)| *f == n)
            .map(|(_, k)| k.number())
            .expect("a floor")
    };
    use End::{Fixed, Horizon, Measured};
    let sym = read(Measured, Measured, true);
    let x0 = |n: &str| {
        DIVERGING_X0
            .iter()
            .find(|(f, _)| *f == n)
            .map(|(_, k)| k.number())
            .expect("x₀")
    };
    let tau = cyclic_period();
    let mut out = vec![
        // magnitude / diagnostic: the greyscale, FTLE and diffusion white = high, t_end_step white = low.
        (
            entry("ftle"),
            (
                Role::Magnitude(Polarity::High),
                Lut::Grey,
                Polarity::High,
                read(Measured, Measured, false),
            ),
        ),
        (
            entry("diffusion"),
            (
                Role::Magnitude(Polarity::High),
                Lut::Grey,
                Polarity::High,
                read(Measured, Measured, false),
            ),
        ),
        (
            edited("ensemble_spread", Scale::Lin, Closed(0.0), Unbounded),
            (
                Role::Magnitude(Polarity::High),
                Lut::Grey,
                Polarity::High,
                read(Fixed(0.0), Measured, false),
            ),
        ),
        (
            entry("t_end_step"),
            (
                Role::Magnitude(Polarity::Low),
                Lut::Grey,
                Polarity::Low,
                read(Fixed(0.0), Horizon, false),
            ),
        ),
        // signed: diverging through the neutral; the drifts' x₀ their sim-key floors, E_0's and Lz_0's their own.
        (
            entry("energy_drift"),
            (
                Role::Signed,
                Lut::Coolwarm,
                Polarity::High,
                Compaction::Diverging { x0: EPS },
            ),
        ),
        (
            entry("Lz_drift"),
            (
                Role::Signed,
                Lut::Coolwarm,
                Polarity::High,
                Compaction::Diverging { x0: EPS },
            ),
        ),
        (
            entry("E_0"),
            (
                Role::Signed,
                Lut::Coolwarm,
                Polarity::High,
                Compaction::Diverging { x0: x0("E_0") },
            ),
        ),
        (
            entry("Lz_0"),
            (
                Role::Signed,
                Lut::Coolwarm,
                Polarity::High,
                Compaction::Diverging { x0: x0("Lz_0") },
            ),
        ),
        (
            entry("S"),
            (Role::Signed, Lut::Coolwarm, Polarity::High, sym),
        ),
        (
            entry("C_ty"),
            (Role::Signed, Lut::Coolwarm, Polarity::High, sym),
        ),
        // angles: cyclic, whatever the range (R-423).
        (
            entry("theta"),
            (
                Role::Angle,
                Lut::Twilight,
                Polarity::High,
                Compaction::Cyclic { period: tau },
            ),
        ),
        (
            entry("rho_angle"),
            (
                Role::Angle,
                Lut::Twilight,
                Polarity::High,
                Compaction::Cyclic { period: tau },
            ),
        ),
        // one-signed: sequential, V_0 included (R-403).
        (
            entry("K_0"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                read(Fixed(0.0), Measured, false),
            ),
        ),
        (
            entry("V_0"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                read(Measured, Fixed(0.0), false),
            ),
        ),
        (
            entry("q_mass"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                Compaction::Lin { lo: 0.0, hi: 1.0 },
            ),
        ),
        // declared [0, 4] from `y`'s definition (REQ-PAY-098; R-426), no longer provisional: one-signed.
        (
            entry("mean_y"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                Compaction::Lin { lo: 0.0, hi: 4.0 },
            ),
        ),
        (
            entry("total_substeps"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                Compaction::Lin {
                    lo: 0.0,
                    hi: 4_294_967_295.0,
                },
            ),
        ),
        (
            entry("saturated"),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                Compaction::Flag,
            ),
        ),
    ];
    for f in [
        "d_min",
        "dE_max",
        "dLz_max",
        "closure_min",
        "rho_ratio",
        "r_min_pair_0",
    ] {
        out.push((
            entry(f),
            (
                Role::Sequential,
                Lut::Viridis,
                Polarity::High,
                Compaction::Log { eps: floor(f) },
            ),
        ));
    }
    // An infinite declared end is no end: the measured one stands in, read at run time, as for an unbounded end.
    out.push((
        edited(
            "infinite_hi",
            Scale::Lin,
            Closed(0.0),
            Bound::Open(f64::INFINITY),
        ),
        (
            Role::Sequential,
            Lut::Viridis,
            Polarity::High,
            read(Fixed(0.0), Measured, false),
        ),
    ));
    out.push((
        edited(
            "infinite_ends",
            Scale::Lin,
            Closed(f64::NEG_INFINITY),
            Closed(f64::INFINITY),
        ),
        (Role::Signed, Lut::Coolwarm, Polarity::High, sym),
    ));
    out
}

/// The registry `registry` gives each field its stated default.
fn check_defaults(registry: impl Fn(&Entry, &Resolve) -> Result<DefaultRamp, String>) {
    for (e, (role, lut, polarity, compaction)) in wants() {
        let d = registry(&e, &resolve()).unwrap_or_else(|why| panic!("`{}`: {why}", e.name));
        let got = (d.role, d.ramp, d.polarity, d.compaction);
        let want = (role, Ramp::Lut(lut), polarity, compaction);
        assert!(
            got == want,
            "`{}`'s default is {got:?}, not {want:?}",
            e.name
        );
    }
}

#[test]
fn default_ramps_follow_field_role() {
    check_defaults(defaults::default_ramp);
}

/// The fields whose `lin` range the registry leaves open, each with the fixed range it is placed on at [`READS`]: a
/// measured end `u_range`'s, a step index's top the horizon, a signed field's `[−M, M]`.
const PLACED: [(&str, [f64; 2]); 6] = [
    ("ftle", [-3.0, 5.0]),
    ("diffusion", [-3.0, 5.0]),
    ("S", [-5.0, 5.0]),
    ("K_0", [0.0, 5.0]),
    ("V_0", [-3.0, 0.0]),
    ("t_end_step", [0.0, 1000.0]),
];

/// Each of [`PLACED`]'s defaults, by `registry`, reads its open ends at run time: its WGSL reads `uniforms.u_range` or
/// `ctx.params.horizon_steps` and its header declares `u_range` where it measures, no literal of those values (lowering
/// contract Part 3: no gesture reaches a compiler); its twin places each value as the fixed range would at [`READS`],
/// and, at other reads, where those reads put it.
fn check_placed(registry: impl Fn(&Entry) -> Compaction) {
    let other = Reads {
        u_range: [-1.0, 1.0],
        horizon_steps: 10,
    };
    for (name, [lo, hi]) in PLACED {
        let c = registry(&entry(name));
        let text = c.wgsl("v");
        let measured = text.contains("uniforms.u_range");
        assert!(
            measured || text.contains("ctx.params.horizon_steps"),
            "`{name}`'s range is not read at run time: {text}"
        );
        assert_eq!(
            c.uniforms().contains("@uniform u_range: vec2<f32>"),
            measured,
            "`{name}`'s header: {}",
            c.uniforms()
        );
        let fixed = Compaction::Lin { lo, hi };
        for x in [-4.0, -1.0, 0.0, 0.5, 2.0, 7.0, 600.0] {
            assert_eq!(
                c.place_at(x, READS),
                fixed.place(x),
                "`{name}` at {x} with the reads (−3, 5), 1000"
            );
        }
        assert_ne!(
            (c.place_at(-2.0, other), c.place_at(0.5, other)),
            (fixed.place(-2.0), fixed.place(0.5)),
            "`{name}` is placed the same at other reads"
        );
    }
}

#[test]
fn default_ramps_read_their_open_ends_at_run_time() {
    check_placed(|e| {
        defaults::default_ramp(e, &resolve())
            .unwrap_or_else(|why| panic!("{why}"))
            .compaction
    });
}

negative_control!(
    default_ramps_read_their_open_ends_at_run_time,
    "a registry that bakes the measured range into the source is caught",
    expected = "is not read at run time",
    check_placed(|e| {
        let c = defaults::default_ramp(e, &resolve())
            .unwrap_or_else(|why| panic!("{why}"))
            .compaction;
        let [lo, hi] = PLACED
            .iter()
            .find(|(n, _)| *n == e.name)
            .map(|(_, r)| *r)
            .unwrap_or([0.0, 1.0]);
        match c {
            Compaction::LinRead { .. } => Compaction::Lin { lo, hi },
            c => c,
        }
    })
);

negative_control!(
    default_ramps_follow_field_role,
    "a registry that reads every field's role from its range alone puts FTLE on the diverging ramp",
    expected = "`ftle`'s default is",
    check_defaults(|e, r| {
        let mut e = e.clone();
        if e.name == "ftle" {
            e.name = "ftle_unnamed";
        }
        defaults::default_ramp(&e, r)
    })
);

/// "Signed" is R-400's: a declared range that spans zero, `lo < 0 < hi`, either end possibly unbounded; an end at 0,
/// open or closed, does not span it; a gap is no range and is refused.
fn check_signed(role: impl Fn(&Entry) -> Role) {
    use Bound::{Closed, Open, Unbounded};
    for (lo, hi, want) in [
        (Closed(-1.0), Closed(1.0), Role::Signed),
        (Unbounded, Unbounded, Role::Signed),
        (Unbounded, Closed(1e-30), Role::Signed),
        (Open(-1e-30), Unbounded, Role::Signed),
        (Closed(0.0), Unbounded, Role::Sequential),
        (Open(0.0), Closed(1.0), Role::Sequential),
        (Unbounded, Closed(0.0), Role::Sequential),
        (Unbounded, Open(0.0), Role::Sequential),
        (Closed(1.0), Closed(2.0), Role::Sequential),
    ] {
        let e = edited("signed_probe", Scale::Lin, lo, hi);
        assert_eq!(role(&e), want, "the range {}", e.range);
    }
    let mut gap = edited("gap_probe", Scale::Lin, Unbounded, Unbounded);
    gap.declaration = None;
    assert_eq!(role(&gap), Role::Sequential, "a gap does not span zero");
    let why = defaults::default_ramp(&gap, &resolve()).expect_err("a gap is refused");
    assert!(why.contains("`gap_probe`"), "{why}");
}

#[test]
fn default_ramps_signed_is_the_declared_range() {
    check_signed(defaults::role);
}

negative_control!(
    default_ramps_signed_is_the_declared_range,
    "a role that reads a range ending at 0 as signed is caught",
    expected = "the range",
    check_signed(|e| {
        let touches = |b: Bound| matches!(b, Bound::Closed(v) | Bound::Open(v) if v == 0.0);
        if touches(e.range.lo) || touches(e.range.hi) {
            Role::Signed
        } else {
            defaults::role(e)
        }
    })
);

/// A signed field whose declared ends are both fixed is placed on `[−M, M]`, `M` the larger magnitude, so zero sits at
/// the ramp's neutral: `[−2, 5]` on `[−5, 5]`, `[−5, 2]` on `[−5, 5]`; a sequential one keeps its own ends.
fn check_signed_fixed(compaction: impl Fn(&Entry) -> Compaction) {
    use Bound::Closed;
    for (lo, hi, want) in [
        (-2.0, 5.0, Compaction::Lin { lo: -5.0, hi: 5.0 }),
        (-5.0, 2.0, Compaction::Lin { lo: -5.0, hi: 5.0 }),
        (1.0, 2.0, Compaction::Lin { lo: 1.0, hi: 2.0 }),
    ] {
        let e = edited("fixed_probe", Scale::Lin, Closed(lo), Closed(hi));
        assert_eq!(compaction(&e), want, "the range [{lo}, {hi}]");
    }
}

#[test]
fn default_ramps_signed_fixed_range_is_symmetric() {
    check_signed_fixed(|e| {
        defaults::default_ramp(e, &resolve())
            .unwrap_or_else(|why| panic!("{why}"))
            .compaction
    });
}

negative_control!(
    default_ramps_signed_fixed_range_is_symmetric,
    "a signed range placed on its declared ends, zero off the neutral, is caught",
    expected = "the range [-2, 5]",
    check_signed_fixed(|e| match (e.range.lo, e.range.hi) {
        (Bound::Closed(lo), Bound::Closed(hi)) => Compaction::Lin { lo, hi },
        _ => unreachable!("both ends are closed"),
    })
);

/// The registry refuses a field it can't place, naming it: a categorical field, a vector, a `diverging` field whose
/// sim-key floor the sim key does not give or with no `x₀`, a `log` field with no floor, and an inverted declared
/// `lin` range.
fn check_refusals(sim: &'static dyn Fn(&str) -> Option<f64>) {
    let r = Resolve { sim_key: sim };
    let refused = |e: &Entry, r: &Resolve, why: &str| {
        let got = defaults::default_ramp(e, r)
            .err()
            .unwrap_or_else(|| panic!("`{}` was given a default", e.name));
        assert!(
            got.contains(&format!("`{}`", e.name)) && got.contains(why),
            "`{}` refused for {got}, not {why}",
            e.name
        );
    };
    refused(&entry("state"), &r, "categorical");
    refused(&entry("n"), &r, "vector");
    let mut drift = entry("energy_drift");
    drift.floor = Some("eps_unknown");
    refused(&drift, &r, "sim key does not give");
    refused(
        &edited(
            "no_x0",
            Scale::Diverging,
            Bound::Unbounded,
            Bound::Unbounded,
        ),
        &r,
        "no x₀ of its own",
    );
    refused(
        &edited("no_floor", Scale::Log, Bound::Closed(0.0), Bound::Unbounded),
        &r,
        "no log floor of its own",
    );
    refused(
        &edited(
            "inverted",
            Scale::Lin,
            Bound::Closed(2.0),
            Bound::Closed(1.0),
        ),
        &r,
        "is inverted",
    );
    let mut zero = entry("energy_drift");
    zero.floor = Some("eps_zero");
    refused(&zero, &r, "not a finite positive value");
    let mut inf = entry("energy_drift");
    inf.floor = Some("eps_inf");
    refused(&inf, &r, "not a finite positive value");
    // A degenerate declared range is a range: `range_norm` reads it as 0 (R-72).
    let one = edited(
        "degenerate",
        Scale::Lin,
        Bound::Closed(2.0),
        Bound::Closed(2.0),
    );
    let d = defaults::default_ramp(&one, &r).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(d.compaction, Compaction::Lin { lo: 2.0, hi: 2.0 });
}

/// The sim key of [`check_refusals`]: `eps_zero` is 0, `eps_inf` +∞.
fn refusing_key(name: &str) -> Option<f64> {
    match name {
        "eps_zero" => Some(0.0),
        "eps_inf" => Some(f64::INFINITY),
        _ => None,
    }
}

/// A sim key that gives every parameter, 1: the refusals' control.
#[cfg(feature = "controls")]
fn knows_everything(_: &str) -> Option<f64> {
    Some(1.0)
}

#[test]
fn default_ramps_refuse_what_they_cannot_place() {
    check_refusals(&refusing_key);
}

negative_control!(
    default_ramps_refuse_what_they_cannot_place,
    "a sim key that gives every parameter places the drift whose floor it should not know",
    expected = "`energy_drift` was given a default",
    check_refusals(&knows_everything)
);

// ── Rendering a field ramp ───────────────────────────────────────────────────────────────────────────────────────

/// The stain of `ramp` in its slot: the zero source → the ramp → Replace-L → its style post, if a brightness ramp
/// and `post`, → `OUT`.
fn ramp_stain(ramp: &FieldRamp, post: bool) -> Stain {
    // A ramp of the lookup tables and a lightness are the shipped node; `lerp`, `diverging` and `bands` by their
    // uniforms are the ramp functions' own, which the node has no setting for.
    let node = !matches!(
        &ramp.map,
        Map::Ramp(r) if !matches!(**r, Ramp::Lut(_))
    );
    let occupant = if node {
        ramp.occupant().1
    } else {
        old_ramp::occupant(ramp).1
    };
    let kind = ramp.slot().shape();
    let post = (post && ramp.slot() == Slot::Brightness).then(|| {
        if node {
            ramp.style_post()
        } else {
            old_ramp::style_post(ramp)
        }
    });
    custom_stain(kind, occupant, post)
}

/// The run-time values `s` is drawn with: the measured range of its valid, finite values, written to `u_range` as
/// the measurement does, and its context's horizon.
fn reads(s: &Scene) -> Reads {
    Reads {
        u_range: measured(s),
        horizon_steps: s.context.horizon_steps,
    }
}

/// `ramp` rendered over `s`'s payload with its style post where `post` is `Some(true)` (a colour ramp has none),
/// `u_range` written with [`reads`]' measured range.
fn render_with(h: &GpuHarness, s: &Scene, ramp: &FieldRamp, post: Option<bool>) -> Vec<[f32; 4]> {
    let u_range = reads(s).u_range.to_vec();
    render_stain(
        h.device(),
        h.queue(),
        &ramp_stain(ramp, post.unwrap_or(true)),
        &s.set,
        &s.context,
        &|_, name| (name == "u_range").then(|| u_range.clone()),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The colour `ramp` shows for sample `i` of `s` at the pixel `(x, y)`: a colour ramp's twin, or, for a brightness
/// ramp, Replace-L on white at its lightness (colour_composition §4.1's None-colour row), its styles its post's.
fn want_at(s: &Scene, i: u32, ramp: &FieldRamp, (x, y): (u32, u32)) -> Rgb {
    let (v, gate) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
    let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    ramp.colour_at_reads(v, gate, frag, Invalid::Default, reads(s))
        .unwrap_or_else(|| {
            let Shown::Ramp(b) = ramp.shown_at(v, gate, reads(s)) else {
                unreachable!("a placed sample")
            };
            combine(Combiner::ReplaceL(LRange::DEFAULT), None, Some(b))
        })
}

/// The tolerance of a render against its CPU twin, per linear channel: the LUTs' and OKLab's f32 evaluation against
/// f64, a few 10⁻⁵ (render/tests/prelude.rs bounds each), and the field's own f32 read; 10⁻³ is far below the 1/255
/// step that would show.
const RENDER_TOL: f64 = 1e-3;

/// Each pixel of `image` is `ramp`'s twin for its sample, a styled sample's style included.
fn check_image(s: &Scene, image: &[[f32; 4]], ramp: &FieldRamp, what: &str) {
    let (w, _) = s.size();
    let n = s.set.grid().sample_count();
    let mut checked = 0;
    for i in 0..n {
        for (x, y) in s.pixels(i) {
            let got = image[(y * w + x) as usize];
            let want = want_at(s, i, ramp, (x, y));
            for c in 0..3 {
                assert!(
                    (f64::from(got[c]) - want[c]).abs() <= RENDER_TOL,
                    "{what}: sample {i} ({:?}) at ({x}, {y}) is {got:?}, its twin {want:?}",
                    s.value(i),
                );
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "{what}: no pixel checked");
}

// ── REQ-COL-024: FTLE in either role ─────────────────────────────────────────────────────────────────────────────

/// The FTLE scene: an unstepped sample (NaN), a failed one and six on the field (golden_scene's `ftle`).
fn ftle_scene() -> Scene {
    scene("ftle").unwrap_or_else(|e| panic!("{e}"))
}

/// The measured range of `s`'s valid, finite FTLE values.
fn measured(s: &Scene) -> [f64; 2] {
    let n = s.set.grid().sample_count();
    (0..n)
        .filter_map(|i| s.value(i).ok())
        .filter(|(v, g)| *g && v.is_finite())
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], (v, _)| {
            [lo.min(f64::from(v)), hi.max(f64::from(v))]
        })
}

/// FTLE bound as the colour, by its default (the greyscale) and through viridis, and as the brightness, with its
/// style post when `post`: each assembles, compiles, renders, and is its CPU twin at every pixel, the invalid samples
/// `#141418` in both roles (R-467).
fn check_either_role(h: &GpuHarness, post: bool) {
    let s = ftle_scene();
    let e = entry("ftle");
    let r = resolve();
    let grey = defaults::field_ramp(&e, Slot::Colour, &r).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(
        grey.map,
        Map::ramp(Ramp::Lut(Lut::Grey)),
        "FTLE's default colour is the greyscale"
    );
    let viridis = FieldRamp::new(
        grey.field.clone(),
        grey.compaction,
        Map::ramp(Ramp::Lut(Lut::Viridis)),
    );
    let bright =
        defaults::field_ramp(&e, Slot::Brightness, &r).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(bright.map, Map::Lightness);
    assert!(
        bright.wgsl().contains("fn value(ctx: Ctx) -> f32 {"),
        "{}",
        bright.wgsl()
    );
    let invalid = (0..s.set.grid().sample_count())
        .filter(|&i| {
            bright.shown(
                s.value(i).expect("a value").0,
                s.value(i).expect("a value").1,
            ) == Shown::Invalid
        })
        .count();
    assert!(invalid > 0, "the scene has no invalid FTLE sample");
    for (ramp, what) in [
        (&grey, "FTLE as colour, grey"),
        (&viridis, "FTLE as colour, viridis"),
    ] {
        check_image(&s, &render_with(h, &s, ramp, None), ramp, what);
    }
    check_image(
        &s,
        &render_with(h, &s, &bright, Some(post)),
        &bright,
        "FTLE as brightness",
    );
}

#[test]
fn field_either_role_ftle_as_colour_and_brightness() {
    check_either_role(&gpu(), true);
}

negative_control!(
    field_either_role_ftle_as_colour_and_brightness,
    "the brightness without its style post draws an invalid FTLE as black, not #141418",
    expected = "FTLE as brightness: sample 0",
    check_either_role(&gpu(), false)
);

// ── REQ-COL-032: a ledger scale change re-styles the view with zero recompute (seam 5) ───────────────────────────

/// The re-style scene's `E_0` values, one sample per pixel, a NaN among them.
const E0: [f32; 8] = [-4.0, -1.0, -0.25, 0.0, 0.25, 1.0, 4.0, f32::NAN];

/// The layer's width, one pixel per sample.
const W: u32 = E0.len() as u32;

/// The frame's uniforms.
const INPUTS: FrameInputs = FrameInputs {
    ensemble: 0,
    ensemble_spread: 0.0,
    masses: [1.0, 1.0, 1.0],
    dt_macro: 0.01,
    delta_0: 1e-6,
    n_renorm: 16,
    horizon_steps: 1000,
    delta_sync: 0.125,
};

/// The render loop's rig: the loop, its target, and the sim buffers it reads.
struct Rig {
    h: GpuHarness,
    rl: RenderLoop,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    simstate: wgpu::Buffer,
    bytes: Vec<u8>,
}

fn rig(s: &Scene) -> Rig {
    use wgpu::util::DeviceExt;
    let h = gpu();
    let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    let target = h.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width: W,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LAYER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let bytes = s.set.bytes();
    let buffer = |label: &str, contents: &[u8]| {
        h.device()
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
            })
    };
    let simstate = buffer("simstate", &bytes.simstate);
    let word = buffer("word", &bytes.word);
    rl.set_sim(simstate.clone(), Some(word.clone()));
    Rig {
        h,
        rl,
        target,
        view,
        simstate,
        bytes: bytes.simstate,
    }
}

/// The colour node's key in [`custom_stain`]'s stain: the source is 0, the colour 1.
const COLOUR_KEY: u64 = 1;

impl Rig {
    /// `ramp`'s stain requested and compiled, its `u_range` written with `u_range` where it declares one, then one
    /// frame: its pixels, 8-bit sRGB.
    fn frame(&mut self, ramp: &FieldRamp, u_range: [f64; 2]) -> Vec<[u8; 4]> {
        let stain = ramp_stain(ramp, true);
        let keys: Vec<u64> = (0..stain.nodes().len() as u64).collect();
        self.rl
            .cache()
            .request(&stain, &keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        self.rl.cache().wait();
        assert!(
            self.rl.cache().errors().is_empty(),
            "{:?}",
            self.rl.cache().errors()
        );
        self.again(ramp, u_range)
    }

    /// One more frame of the current stain, `u_range` written where `ramp` declares it, as the measurement writes it
    /// after a pan or zoom: a uniform write, no request and no compile.
    fn again(&mut self, ramp: &FieldRamp, u_range: [f64; 2]) -> Vec<[u8; 4]> {
        if ramp.compaction.uniforms().contains("u_range") {
            self.rl
                .set_param(COLOUR_KEY, "u_range", &u_range)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        self.rl.frame(&INPUTS, &self.view);
        read_texture(&self.h, &self.target)
    }
}

/// `buffer`'s bytes, read back.
fn read_buffer(h: &GpuHarness, buffer: &wgpu::Buffer) -> Vec<u8> {
    let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: buffer.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.device().create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
    h.queue().submit([encoder.finish()]);
    map(h, &staging)
}

fn map(h: &GpuHarness, staging: &wgpu::Buffer) -> Vec<u8> {
    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    h.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let out = slice.get_mapped_range().expect("range").to_vec();
    staging.unmap();
    out
}

/// The target's pixels, 8-bit sRGB.
fn read_texture(h: &GpuHarness, texture: &wgpu::Texture) -> Vec<[u8; 4]> {
    let row = 256u32;
    let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("texture readback"),
        size: u64::from(row),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    h.queue().submit([encoder.finish()]);
    let bytes = map(h, &staging);
    (0..W as usize)
        .map(|x| {
            [
                bytes[x * 4],
                bytes[x * 4 + 1],
                bytes[x * 4 + 2],
                bytes[x * 4 + 3],
            ]
        })
        .collect()
}

/// The 8-bit sRGB encoding of linear `v`.
fn srgb8(v: f64) -> i32 {
    (present::linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as i32
}

/// `pixels` are `ramp`'s twin for [`E0`], one sample per pixel, to one 8-bit step (the layer and the target are 8-bit
/// sRGB).
fn check_pixels(pixels: &[[u8; 4]], ramp: &FieldRamp, u_range: [f64; 2], what: &str) {
    let reads = Reads {
        u_range,
        horizon_steps: INPUTS.horizon_steps,
    };
    for (i, (&v, p)) in E0.iter().zip(pixels).enumerate() {
        let frag = [i as f64 + 0.5, 0.5];
        let want = ramp
            .colour_at_reads(v, true, frag, Invalid::Default, reads)
            .expect("a colour ramp");
        for c in 0..3 {
            assert!(
                (i32::from(p[c]) - srgb8(want[c])).abs() <= 1,
                "{what}: E_0 = {v} draws {p:?}, its twin {want:?}"
            );
        }
    }
}

/// The measured range of [`E0`]'s finite values, `u_range` as the measurement writes it.
fn e0_measured() -> [f64; 2] {
    let finite: Vec<f64> = E0
        .iter()
        .filter(|v| v.is_finite())
        .map(|&v| f64::from(v))
        .collect();
    [
        finite.iter().copied().fold(f64::INFINITY, f64::min),
        finite.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ]
}

/// The `E_0` view built from `e`, its ledger entry, by the default registry.
fn e0_view(e: &Entry) -> FieldRamp {
    defaults::field_ramp(e, Slot::Colour, &resolve()).unwrap_or_else(|why| panic!("{why}"))
}

/// Seam 5: `E_0`'s ledger scale changes from `diverging` to `to`, which R-403 admits for its range (−∞, ∞); the view
/// built from the changed entry re-styles (another compaction, other pixels, each its twin), while the sim buffer
/// stays as it was, read back byte for byte: nothing re-integrates. With `recompute`, the change also rewrites the sim
/// buffer, as a re-integration would. Then a pan or zoom, a new measured range: a `u_range` write re-places the `lin`
/// view with no compile (lowering contract Part 3); with `bake`, the view carries the measured range as literals
/// instead, and the write cannot move it.
///
/// This shows the render side only: the changed entry is a clone of `E_0`'s, built into a view without regenerating
/// the ledger, so the payload schema version, which hashes each entry's `scale` (`ledger::version`), is not consulted.
/// Whether a real ledger scale edit moves that version, and so invalidates every cached payload (caching contract
/// Part 1, "Validity"), against seam 5's "zero recompute", is RQ-297's open question.
fn check_restyle(to: Scale, recompute: bool, bake: bool) {
    let mut s = row_scene("restyle", W, Colouring::View("E_0")).unwrap_or_else(|e| panic!("{e}"));
    for (i, v) in E0.into_iter().enumerate() {
        s.set.sample(i as u32).E_0(v);
    }
    let mut rig = rig(&s);
    let before = entry("E_0");
    assert_eq!(before.scale, Scale::Diverging);
    let m = e0_measured();
    let a = e0_view(&before);
    let pa = rig.frame(&a, m);
    check_pixels(&pa, &a, m, "before");

    let mut after = before.clone();
    after.scale = to;
    let mut b = e0_view(&after);
    if bake {
        if let Compaction::LinRead { .. } = b.compaction {
            let r = m[0].abs().max(m[1].abs());
            b.compaction = Compaction::Lin { lo: -r, hi: r };
        }
    }
    if recompute {
        let fresh: Vec<u8> = rig.bytes.iter().map(|b| b.wrapping_add(1)).collect();
        rig.h.queue().write_buffer(&rig.simstate, 0, &fresh);
    }
    let pb = rig.frame(&b, m);
    assert!(
        a.compaction != b.compaction && pa != pb,
        "the view did not re-style: {:?} → {:?}",
        a.compaction,
        b.compaction
    );
    assert!(
        read_buffer(&rig.h, &rig.simstate) == rig.bytes,
        "the sim buffer changed across the re-style"
    );
    check_pixels(&pb, &b, m, "after");
    assert_eq!(
        rig.rl.cache().compiles(),
        2,
        "the re-style compiled other than its one fragment"
    );
    if to == Scale::Lin {
        let zoomed = [-1.0, 1.0];
        let pc = rig.again(&b, zoomed);
        assert!(pc != pb, "the u_range write did not re-place the view");
        if !bake {
            check_pixels(&pc, &b, zoomed, "after the u_range write");
        }
        assert_eq!(
            rig.rl.cache().compiles(),
            2,
            "the u_range write reached a compiler"
        );
    }
}

#[test]
fn ledger_scale_restyle_zero_recompute() {
    check_restyle(Scale::Lin, false, false);
}

negative_control!(
    ledger_scale_restyle_zero_recompute,
    "a re-style that rewrites the sim buffer, as a re-integration does, is caught",
    expected = "the sim buffer changed across the re-style",
    check_restyle(Scale::Lin, true, false)
);

#[cfg(feature = "controls")]
mod ledger_scale_restyle_unchanged {
    use super::*;
    negative_control!(
        ledger_scale_restyle_zero_recompute,
        "a scale \"change\" to the scale it had does not re-style the view",
        expected = "the view did not re-style",
        check_restyle(Scale::Diverging, false, false)
    );
}

#[cfg(feature = "controls")]
mod ledger_scale_restyle_baked {
    use super::*;
    negative_control!(
        ledger_scale_restyle_zero_recompute,
        "a view whose measured range is baked into its source is not re-placed by a u_range write",
        expected = "the u_range write did not re-place the view",
        check_restyle(Scale::Lin, false, true)
    );
}

// ── The twins at their edges, and every form and ramp assembled in either slot ──────────────────────────────────

/// `closure_min`'s ramp by `c`, mapped by `map`, at `polarity`: a float field whose unset value is `+∞` (RQ-835 (a);
/// payload §1), drawn "not yet".
fn closure_ramp(c: Compaction, map: Map, polarity: Polarity) -> FieldRamp {
    FieldRamp::new(
        ScalarField::payload("closure_min").unwrap_or_else(|e| panic!("{e}")),
        c,
        map,
    )
    .with_polarity(polarity)
}

/// The CPU twins at their edges: a non-finite value is invalid, `−∞` here, while `+∞` is `closure_min`'s unset value,
/// drawn "not yet" (RQ-835 (a)); `lin` does not style a negative value,
/// only `log` does; low polarity reverses the value, in the twin and the WGSL; the bands' edges; the override colour
/// and a lightness's placed sample.
fn check_twin_edges(bands: Ramp) {
    let grey = Map::ramp(Ramp::Lut(Lut::Grey));
    let lin = closure_ramp(
        Compaction::Lin { lo: -2.0, hi: 2.0 },
        grey.clone(),
        Polarity::High,
    );
    assert_eq!(
        lin.shown(f32::NEG_INFINITY, true),
        Shown::Invalid,
        "-inf is invalid"
    );
    assert_eq!(
        lin.shown(f32::INFINITY, true),
        Shown::NotYet,
        "closure_min's unset +inf is not drawn \"not yet\""
    );
    assert_eq!(lin.shown(-1.0, true), Shown::Ramp(0.25), "lin places −1.0");
    let low = closure_ramp(Compaction::Lin { lo: -2.0, hi: 2.0 }, grey, Polarity::Low);
    assert_eq!(low.polarity, Polarity::Low);
    assert_eq!(
        low.shown(-1.0, true),
        Shown::Ramp(0.75),
        "low polarity reverses −1.0"
    );
    assert!(
        low.wgsl().contains(
            "return ramp_grey(1.0 - range_norm(v, -2.0, 2.0, false, vec2<f32>(0.0, 0.0)));"
        ),
        "{}",
        low.wgsl()
    );
    for (t, want, what) in [
        (0.0, [1.0, 0.0, 0.0], "a band's start"),
        (0.0624, [1.0, 0.0, 0.0], "inside a band"),
        (0.0625, [0.0, 0.0, 1.0], "a band's end, fract(n·t) = width"),
        (0.2, [0.0, 0.0, 1.0], "between bands"),
        (0.25, [1.0, 0.0, 0.0], "the next band's start"),
        (1.0, [1.0, 0.0, 0.0], "t = 1, fract 0"),
        (-1.0, [1.0, 0.0, 0.0], "t clamped to 0"),
    ] {
        assert_eq!(bands.colour(t), want, "bands at t = {t}, {what}");
    }
    let magenta = [1.0, 0.0, 1.0];
    let nan = f32::from_bits(0x7fc0_0000);
    assert_eq!(
        lin.colour_at(nan, true, [0.5, 0.5], Invalid::Colour(magenta)),
        Some(magenta),
        "the override colour"
    );
    assert_eq!(
        lin.colour_at(nan, true, [0.5, 0.5], Invalid::Default),
        Some(present::present_invalid()),
        "the default invalid colour, #141418 (R-467)"
    );
    let light = closure_ramp(
        Compaction::Lin { lo: -2.0, hi: 2.0 },
        Map::Lightness,
        Polarity::High,
    );
    assert_eq!(
        light.colour_at(1.0, true, [0.5, 0.5], Invalid::Default),
        None
    );
    assert_eq!(light.slot(), Slot::Brightness);
}

/// Four bands over [0, 1], each the first quarter of its period: red on blue.
const BANDS_4: Ramp = Ramp::Bands {
    n: 4.0,
    width: 0.25,
    line: [1.0, 0.0, 0.0],
    base: [0.0, 0.0, 1.0],
};

#[test]
fn field_ramp_twins_at_their_edges() {
    check_twin_edges(BANDS_4);
}

negative_control!(
    field_ramp_twins_at_their_edges,
    "bands whose width is a third of the period draw the band's end as line",
    expected = "a band's end",
    check_twin_edges(Ramp::Bands {
        n: 4.0,
        width: 0.3,
        line: [1.0, 0.0, 0.0],
        base: [0.0, 0.0, 1.0],
    })
);

/// Each ramp kind's settings are header uniforms (lowering contract Part 3, the swatches; Part 4: no gesture reaches a
/// compiler): declared with the ramp's own values as their defaults, and read by name, so a write of one, here
/// through the draw's params, re-colours FTLE's ramp to the twin of the ramp with that setting, one compile. With
/// `write` off, the setting keeps its default, and the image is the default ramp's, not the twin's.
fn check_ramp_uniforms(h: &GpuHarness, write: bool) {
    let s = ftle_scene();
    let field = ScalarField::payload("ftle").unwrap_or_else(|e| panic!("{e}"));
    // A fixed range wider than the scene's FTLE values, its ends off round numbers, so no sample sits at a band's edge
    // (at t = 1, f32's `n·t` may fall just short of the next band).
    let lin = Compaction::Lin { lo: -9.7, hi: 10.3 };
    let bands = |n: f64, width: f64| Ramp::Bands {
        n,
        width,
        line: [1.0, 0.0, 0.0],
        base: [0.0, 0.0, 1.0],
    };
    let cases: [(Ramp, &str, Vec<f64>, Ramp); 4] = [
        (
            Ramp::Lerp { c0: C0, c1: C1 },
            "RAMP_C1",
            C2.to_vec(),
            Ramp::Lerp { c0: C0, c1: C2 },
        ),
        (
            Ramp::Diverging {
                lo: C0,
                mid: C2,
                hi: C1,
            },
            "RAMP_MID",
            C1.to_vec(),
            Ramp::Diverging {
                lo: C0,
                mid: C1,
                hi: C1,
            },
        ),
        (bands(4.0, 0.25), "RAMP_WIDTH", vec![0.75], bands(4.0, 0.75)),
        (bands(4.0, 0.25), "RAMP_N", vec![1.0], bands(1.0, 0.25)),
    ];
    let u_range = reads(&s).u_range.to_vec();
    for (ramp, name, value, twin) in cases {
        let a = FieldRamp::new(field.clone(), lin, Map::ramp(ramp));
        let text = old_ramp::wgsl(&a);
        let d = render::assemble::Declaration::parse(&text).unwrap_or_else(|e| panic!("{e}"));
        let declared = d
            .uniforms
            .iter()
            .find(|u| u.name == name)
            .unwrap_or_else(|| panic!("{} declares no `{name}`:\n{text}", ramp.name()));
        let own = match (ramp, name) {
            (Ramp::Lerp { c1, .. }, _) => c1.to_vec(),
            (Ramp::Diverging { mid, .. }, _) => mid.to_vec(),
            (Ramp::Bands { width, .. }, "RAMP_WIDTH") => vec![width],
            (Ramp::Bands { n, .. }, _) => vec![n],
            (Ramp::Lut(_), _) => unreachable!("a LUT has no settings"),
        };
        // The header writes each as its f32's shortest literal, so the two agree as f32s.
        let f32s = |v: &[f64]| v.iter().map(|&x| x as f32).collect::<Vec<_>>();
        assert_eq!(
            f32s(&declared.default),
            f32s(&own),
            "`{name}`'s default is not the ramp's own"
        );
        assert!(
            text.contains(&format!("uniforms.{name}")),
            "{} does not read `{name}`:\n{text}",
            ramp.name()
        );
        let draw = |write: bool| {
            render_stain(
                h.device(),
                h.queue(),
                &ramp_stain(&a, true),
                &s.set,
                &s.context,
                &|_, n| {
                    if n == "u_range" {
                        Some(u_range.clone())
                    } else {
                        (write && n == name).then(|| value.clone())
                    }
                },
            )
            .unwrap_or_else(|e| panic!("{e}"))
        };
        let image = draw(write);
        assert!(
            image != draw(false) || !write,
            "writing `{name}` changed no pixel of {}",
            ramp.name()
        );
        let b = FieldRamp::new(field.clone(), lin, Map::ramp(twin));
        check_image(
            &s,
            &image,
            &b,
            &format!("{} with `{name}` written", ramp.name()),
        );
    }
}

#[test]
fn ramp_kinds_settings_are_uniforms() {
    check_ramp_uniforms(&gpu(), true);
}

negative_control!(
    ramp_kinds_settings_are_uniforms,
    "a draw that leaves each setting at its default is not the written ramp's twin",
    expected = "with `RAMP_C1` written",
    check_ramp_uniforms(&gpu(), false)
);

/// Every compaction, every ramp kind and the lightness, each polarity: the ramp's WGSL names its form, its ramp and
/// its polarity in its header, and assembles through the one assembler, a lightness with its style post, its text
/// changed by `edit` first.
fn check_every_kind(edit: impl Fn(String) -> String) {
    let compactions = [
        Compaction::Lin { lo: 0.0, hi: 1.0 },
        Compaction::Log { eps: 0.5 },
        Compaction::Cyclic { period: 2.0 },
        Compaction::Diverging { x0: 0.25 },
        Compaction::Flag,
    ];
    let maps = [
        Map::ramp(Ramp::Lut(Lut::Viridis)),
        Map::ramp(Ramp::Lut(Lut::Magma)),
        Map::ramp(Ramp::Lut(Lut::Twilight)),
        Map::ramp(Ramp::Lut(Lut::Coolwarm)),
        Map::ramp(Ramp::Lut(Lut::Grey)),
        Map::ramp(Ramp::Lerp { c0: C0, c1: C1 }),
        Map::ramp(Ramp::Diverging {
            lo: C0,
            mid: C2,
            hi: C1,
        }),
        Map::ramp(BANDS_4),
        Map::Lightness,
    ];
    for c in compactions {
        for map in &maps {
            for p in [Polarity::High, Polarity::Low] {
                let ramp = closure_ramp(c, map.clone(), p);
                let text = old_ramp::wgsl(&ramp);
                let head: String = text.lines().take(2).collect::<Vec<_>>().join("\n");
                let polarity = if p == Polarity::High { "high" } else { "low" };
                assert!(
                    head.contains(&format!("the `{}`", c.name()))
                        && head.contains(&format!("polarity {polarity}")),
                    "the header does not name the form {} and polarity {polarity}:\n{head}",
                    c.name()
                );
                if let Map::Ramp(r) = map {
                    assert!(
                        head.contains(&format!("`{}`", r.name())),
                        "the header does not name {}:\n{head}",
                        r.name()
                    );
                }
                let kind = ramp.slot().shape();
                let occupant = Occupant::Custom(edit(text));
                let stain = custom_stain(
                    kind,
                    occupant,
                    (kind == Shape::Value).then(|| old_ramp::style_post(&ramp)),
                );
                render::assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| {
                    panic!(
                        "{} · {:?} · {polarity} did not assemble: {e}",
                        c.name(),
                        map
                    )
                });
            }
        }
    }
}

/// The recolour node of `text`, fed by node `from`'s colour and the zero source (0) at each field in-port.
fn recolour_node(text: String, from: usize) -> Node {
    let occupant = Occupant::Custom(text);
    let d = assemble::declaration(Kind::Map, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let shape = assemble::occupant_shape(Kind::Map, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let inputs = assemble::in_ports(Kind::Map, shape, &d, 0)
        .iter()
        .map(|p| Some(if *p == PortType::Vec3 { from } else { 0 }))
        .collect();
    Node {
        kind: Kind::Map,
        occupant,
        inputs,
    }
}

/// The stain of a colour or value `occupant` of the shape `shape`, with `post` after Replace-L. A shape that is
/// neither is put in a node of its own kind, which refuses a ramp's text.
fn custom_stain(shape: Shape, occupant: Occupant, post: Option<String>) -> Stain {
    let node = |kind, occupant, inputs: Vec<Option<usize>>| Node {
        kind,
        occupant,
        inputs,
    };
    let (colour, brightness) = match shape {
        Shape::Colour => (occupant, Occupant::None),
        _ => (Occupant::Custom("fn colour(ctx: Ctx) -> vec3<f32> {\n    handles_validity();\n    return vec3<f32>(1.0);\n}\n".to_owned()), occupant),
    };
    let value_kind = if shape == Shape::Colour {
        Kind::Map
    } else {
        shape.kind()
    };
    let mut nodes = vec![
        node(
            Kind::Source,
            Occupant::Custom(ZERO_SOURCE.to_owned()),
            vec![],
        ),
        node(Kind::Map, colour, vec![Some(0)]),
        node(value_kind, brightness, vec![Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("replace_l".into()),
            vec![Some(1), Some(2)],
        ),
    ];
    let last = match post {
        Some(p) => {
            nodes.push(recolour_node(p, 3));
            4
        }
        None => 3,
    };
    nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
    Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn field_either_role_every_form_and_ramp_assembles() {
    check_every_kind(|t| t);
}

negative_control!(
    field_either_role_every_form_and_ramp_assembles,
    "a ramp calling a library function that does not exist does not assemble",
    expected = "did not assemble",
    check_every_kind(|t| t.replace("compact_symlog(", "compact_symlg("))
);

mod compaction_forms {
    use ledger::constants::{DIVERGING_X0, LOG_FLOORS};
    use ledger::gen;
    use ledger::schema::{Entry, FieldType, Scale};
    use render::assemble::{Kind, Node, Occupant, Shape, Stain, Tier};
    use render::codegen::Slot;
    use render::colour::defaults::{self, Resolve};
    use render::colour::field_ramp::{
        Compaction, FieldRamp, Lut, Map, Polarity, Ramp, Reads, ScalarField, Shown,
        COMPACTION_WGSL, RAMP_WGSL,
    };
    use render::compositor::LAYER_FORMAT;
    use render::frame_record::RenderLoop;
    use render::pipeline_cache::FrameInputs;
    use render::present::{self, Rgb};
    use render::registry::ZERO_SOURCE;
    use validation::golden_scene::{render_stain, row_scene, scene, Colouring, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn gpu() -> GpuHarness {
        GpuHarness::new().expect("a GPU device")
    }

    fn entries() -> Vec<Entry> {
        gen::validate(&ledger::payload::ledger()).unwrap_or_else(|e| panic!("{e}"))
    }

    fn entry(name: &str) -> Entry {
        entries()
            .into_iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no ledger entry `{name}`"))
    }

    // ── the forms, by the requirement's own formulas ────────────────────────────────────────────────────

    /// The f64 rounding of a form's few operations, relative: four roundings of a unit-sized value. A wrong form is off by
    /// far more than this (its controls by more than 10⁻³).
    const F64_ROUNDING: f64 = 4.0 * f64::EPSILON;

    /// the requirement's `log`: `1 − 1/(1 + ln(1 + |x|/ε))`, for `x ≥ 0`.
    fn log_form(x: f64, eps: f64) -> f64 {
        1.0 - 1.0 / (1.0 + (1.0 + x.abs() / eps).ln())
    }

    /// the requirement's symlog: `½ + ½·sign(x)·(1 − 1/(1 + ln(1 + |x|/x₀)))`, `sign(0) = 0`.
    fn symlog_form(x: f64, x0: f64) -> f64 {
        let sign = if x > 0.0 {
            1.0
        } else if x < 0.0 {
            -1.0
        } else {
            0.0
        };
        0.5 + 0.5 * sign * (1.0 - 1.0 / (1.0 + (1.0 + x.abs() / x0).ln()))
    }

    /// Magnitudes, relative to a form's scale, from 10⁻¹² (where `1 + |x|/scale` still resolves in f64) to 10³⁰, eight per
    /// decade, and 0.
    fn magnitudes() -> Vec<f64> {
        let mut xs = vec![0.0];
        xs.extend((-96..=240).map(|k| 10f64.powf(f64::from(k) / 8.0)));
        xs
    }

    /// The forms of `place` against the requirement's formulas: `lin` over its range, clamped; `log` and the symlog at
    /// every magnitude, with their landmarks (`x = ε(e − 1)` gives `b = ½`, `x = x₀(e − 1)` gives `b = ¾`, `x = 0` gives
    /// `b = 0` for `log` and `½` for the symlog, exactly); `cyclic` as `frac(x/period)`, negative `x` included; `flag`
    /// `{0, 1}`.
    fn check_known_answers(place: impl Fn(Compaction, f64) -> f64) {
        let near = |got: f64, want: f64, what: &str| {
            assert!(
                (got - want).abs() <= F64_ROUNDING * want.abs().max(1.0),
                "{what}: the form gives {got}, the requirement's formula {want}"
            );
        };
        let lin = Compaction::Lin { lo: -2.0, hi: 6.0 };
        for (x, want) in [
            (-2.0, 0.0),
            (0.0, 0.25),
            (2.0, 0.5),
            (6.0, 1.0),
            (-9.0, 0.0),
            (9.0, 1.0),
        ] {
            near(place(lin, x), want, &format!("lin [−2, 6] at {x}"));
        }
        for eps in [2f64.powi(-24), 1e-3, 1.0, 37.5] {
            let log = Compaction::Log { eps };
            for m in magnitudes() {
                let x = m * eps;
                near(
                    place(log, x),
                    log_form(x, eps),
                    &format!("log ε = {eps} at {x}"),
                );
            }
            near(
                place(log, eps * (std::f64::consts::E - 1.0)),
                0.5,
                &format!("log ε = {eps} at ε(e − 1)"),
            );
            assert_eq!(
                place(log, 0.0),
                0.0,
                "log ε = {eps}: x = 0 is not b = 0 exactly"
            );
        }
        for x0 in [2f64.powi(-20), 1.0, 1e3] {
            let sym = Compaction::Diverging { x0 };
            for m in magnitudes() {
                for x in [m * x0, -m * x0] {
                    near(
                        place(sym, x),
                        symlog_form(x, x0),
                        &format!("symlog x₀ = {x0} at {x}"),
                    );
                }
            }
            near(
                place(sym, x0 * (std::f64::consts::E - 1.0)),
                0.75,
                &format!("symlog x₀ = {x0} at x₀(e − 1)"),
            );
            near(
                place(sym, -x0 * (std::f64::consts::E - 1.0)),
                0.25,
                &format!("symlog x₀ = {x0} at −x₀(e − 1)"),
            );
            assert_eq!(
                place(sym, 0.0),
                0.5,
                "symlog x₀ = {x0}: b(0) is not ½ exactly"
            );
            assert_eq!(
                place(sym, -0.0),
                0.5,
                "symlog x₀ = {x0}: b(−0) is not ½ exactly"
            );
        }
        let tau = std::f64::consts::TAU;
        let cyc = Compaction::Cyclic { period: tau };
        for (x, want) in [
            (0.0, 0.0),
            (0.25 * tau, 0.25),
            (1.5 * tau, 0.5),
            (-0.25 * tau, 0.75),
            (-2.5 * tau, 0.5),
        ] {
            near(place(cyc, x), want, &format!("cyclic over 2π at {x}"));
        }
        for (x, want) in [(0.0, 0.0), (1.0, 1.0)] {
            assert_eq!(place(Compaction::Flag, x), want, "flag at {x}");
        }
    }

    #[test]
    fn compaction_forms_known_answers() {
        check_known_answers(|c, x| c.place(x));
    }

    negative_control!(
        compaction_forms_known_answers,
        "a symlog with log₁₀ in place of ln is not the requirement's form",
        expected = "symlog x₀",
        check_known_answers(|c, x| match c {
            Compaction::Diverging { x0 } => {
                let s = (1.0 + x.abs() / x0).log10();
                0.5 + 0.5 * x.signum() * (1.0 - 1.0 / (1.0 + s)) * f64::from(u8::from(x != 0.0))
            }
            _ => c.place(x),
        })
    );

    /// Each form monotone on its domain (§5 test 7): `lin` non-decreasing everywhere and increasing inside its range;
    /// `log` increasing on `[0, ∞)`; the symlog increasing on the whole line; `cyclic` increasing within one period; `flag`
    /// 0 below 1. And no form has an `x_max`: `log` and the symlog are below 1 at 10²⁴.
    fn check_monotone(place: impl Fn(Compaction, f64) -> f64) {
        let increasing = |c: Compaction, xs: &[f64], what: &str| {
            for w in xs.windows(2) {
                let (a, b) = (place(c, w[0]), place(c, w[1]));
                assert!(
                    a < b,
                    "{what} is not increasing: b({}) = {a}, b({}) = {b}",
                    w[0],
                    w[1]
                );
            }
        };
        let mags = magnitudes();
        let lin = Compaction::Lin { lo: -1.0, hi: 3.0 };
        let inside: Vec<f64> = (0..=64).map(|k| -1.0 + 4.0 * f64::from(k) / 64.0).collect();
        increasing(lin, &inside, "lin inside its range");
        for w in [-5.0, -1.0, 3.0, 7.0].windows(2) {
            assert!(
                place(lin, w[0]) <= place(lin, w[1]),
                "lin decreases outside its range"
            );
        }
        let scaled: Vec<f64> = mags.iter().map(|m| m * 1e-6).collect();
        increasing(Compaction::Log { eps: 1e-6 }, &scaled, "log on [0, ∞)");
        let mut line: Vec<f64> = mags.iter().rev().map(|m| -m).collect();
        line.extend(mags.iter().skip(1));
        increasing(
            Compaction::Diverging { x0: 1.0 },
            &line,
            "the symlog on the line",
        );
        let tau = std::f64::consts::TAU;
        let turn: Vec<f64> = (0..64).map(|k| tau * f64::from(k) / 64.0).collect();
        increasing(
            Compaction::Cyclic { period: tau },
            &turn,
            "cyclic within a turn",
        );
        let shifted: Vec<f64> = turn.iter().map(|x| x - 2.0 * tau).collect();
        increasing(
            Compaction::Cyclic { period: tau },
            &shifted,
            "cyclic within a turn two turns down",
        );
        increasing(Compaction::Flag, &[0.0, 1.0], "flag");
        for (c, what) in [
            (Compaction::Log { eps: 1e-6 }, "log"),
            (Compaction::Diverging { x0: 1.0 }, "the symlog"),
        ] {
            let top = place(c, 1e24);
            assert!(top < 1.0, "{what} reaches its end at 10²⁴: an x_max");
        }
    }

    #[test]
    fn compaction_forms_monotone_with_no_x_max() {
        check_monotone(|c, x| c.place(x));
    }

    negative_control!(
        compaction_forms_monotone_with_no_x_max,
        "a symlog clamped at an x_max of 10⁶ stops increasing there",
        expected = "the symlog on the line is not increasing",
        check_monotone(|c, x| match c {
            Compaction::Diverging { .. } => c.place(x.clamp(-1e6, 1e6)),
            _ => c.place(x),
        })
    );

    // ── the requirement on the GPU: `compaction.wgsl` itself ─────────────────────────────────────────────────────────────

    /// A compute entry over `compaction.wgsl`: case `i` is `(op, x, k)`, op 0 `log`, 1 the symlog, 2 `cyclic`, 3 `flag`, and
    /// writes the result's bits.
    const ENTRY: &str = r"
    @group(0) @binding(0) var<storage, read> q_op: array<u32>;
    @group(0) @binding(1) var<storage, read> q_x: array<u32>;
    @group(0) @binding(2) var<storage, read> q_k: array<u32>;
    @group(0) @binding(3) var<storage, read_write> q_out: array<u32>;
    @compute @workgroup_size(64)
    fn q_main(@builtin(global_invocation_id) id: vec3<u32>) {
        let i = id.x;
        if i >= arrayLength(&q_out) { return; }
        let x = bitcast<f32>(q_x[i]);
        let k = bitcast<f32>(q_k[i]);
        var b = -1.0;
        switch q_op[i] {
            case 0u: { b = compact_log(x, k); }
            case 1u: { b = compact_symlog(x, k); }
            case 2u: { b = compact_cyclic(x, k); }
            default: { b = compact_flag(x); }
        }
        q_out[i] = bitcast<u32>(b);
    }
    ";

    /// `lib` evaluated on the GPU at each `(op, x, k)`.
    fn gpu_forms(h: &GpuHarness, lib: &str, cases: &[(u32, f32, f32)]) -> Vec<f32> {
        let module = format!("{lib}\n{ENTRY}");
        let ops: Vec<u32> = cases.iter().map(|c| c.0).collect();
        let xs: Vec<u32> = cases.iter().map(|c| c.1.to_bits()).collect();
        let ks: Vec<u32> = cases.iter().map(|c| c.2.to_bits()).collect();
        h.run_wgsl(&module, "q_main", &[&ops, &xs, &ks])
            .into_iter()
            .map(f32::from_bits)
            .collect()
    }

    /// Every positive finite f32 scale: from the least subnormal through 10⁻³⁰ … 10³⁸ (eight per decade) to `f32::MAX`.
    fn f32_magnitudes() -> Vec<f32> {
        let mut xs = vec![f32::from_bits(1), 1e-40];
        xs.extend((-240..=304).map(|k| 10f32.powf(k as f32 / 8.0)));
        xs.push(f32::MAX);
        xs.retain(|x| x.is_finite() && *x > 0.0);
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        xs
    }

    /// `compaction.wgsl` on the GPU (§5 test 7): the symlog's `b(x) + b(−x) = 1` and `b(±0) = ½` exactly in f32 at every
    /// scale; the symlog increasing in order across the line and `log` across `[0, ∞)`, below 1 at every finite f32 up to
    /// `f32::MAX`, a quotient `|x|/scale` past `f32::MAX` included (no `x_max`, and no form forms an infinity, which WGSL
    /// may assume absent: gpu_determinism_note rule 4); `log`'s `b(0) = 0` exactly ('s note); `cyclic` and `flag` as
    /// the formulas give.
    fn check_gpu_forms(h: &GpuHarness, lib: &str) {
        // Every finite magnitude: the forms take any finite `x` (§3.6 gives them no range), so the sweep runs to
        // `f32::MAX` at every scale, past where a naive `|x|/scale` overflows.
        for x0 in [2f32.powi(-20), 1.0, 1e3] {
            let mags = f32_magnitudes();
            let mut cases = vec![(1, 0.0, x0), (1, -0.0, x0)];
            for &m in &mags {
                cases.push((1, m, x0));
                cases.push((1, -m, x0));
            }
            let b = gpu_forms(h, lib, &cases);
            assert_eq!(
                b[0].to_bits(),
                0.5f32.to_bits(),
                "x₀ = {x0}: the symlog's b(0) is {} not ½",
                b[0]
            );
            assert_eq!(
                b[1].to_bits(),
                0.5f32.to_bits(),
                "x₀ = {x0}: the symlog's b(−0) is {} not ½",
                b[1]
            );
            for (k, &m) in mags.iter().enumerate() {
                let (up, down) = (b[2 + 2 * k], b[3 + 2 * k]);
                assert!(
                    (0.5..1.0).contains(&up),
                    "x₀ = {x0}: b({m}) = {up} is outside [½, 1)"
                );
                assert!(
                    up + down == 1.0 && f64::from(up) + f64::from(down) == 1.0,
                    "x₀ = {x0}: the symlog's b({m}) + b(−{m}) = {up} + {down} ≠ 1"
                );
            }
            for w in (0..mags.len()).collect::<Vec<_>>().windows(2) {
                let (a, c) = (b[2 + 2 * w[0]], b[2 + 2 * w[1]]);
                assert!(
                    a <= c,
                    "x₀ = {x0}: the symlog decreases from {} to {}",
                    mags[w[0]],
                    mags[w[1]]
                );
            }
            let top = b[2 + 2 * (mags.len() - 1)];
            assert!(
                top < 1.0,
                "x₀ = {x0}: the symlog reaches 1 at {}: an x_max",
                mags[mags.len() - 1]
            );
            // Across the decades the placement keeps rising: 10³·x₀ is placed below 10³⁰, which an x_max would clamp.
            let at = |x: f32| b[2 + 2 * mags.iter().position(|m| *m >= x).expect("a sweep point")];
            assert!(
                at(1e3 * x0) < at(1e30),
                "x₀ = {x0}: the symlog is flat between 10³·x₀ and 10³⁰"
            );
        }
        for eps in [2f32.powi(-24), 1e-3, 1.0] {
            let mags = f32_magnitudes();
            let mut cases = vec![(0, 0.0, eps)];
            cases.extend(mags.iter().map(|&m| (0, m, eps)));
            let b = gpu_forms(h, lib, &cases);
            assert_eq!(
                b[0].to_bits(),
                0f32.to_bits(),
                "ε = {eps}: log's b(0) is {} not 0",
                b[0]
            );
            for w in b.windows(2) {
                assert!(
                    w[0] <= w[1],
                    "ε = {eps}: log decreases: {} then {}",
                    w[0],
                    w[1]
                );
            }
            assert!(
                *b.last().expect("a value") < 1.0,
                "ε = {eps}: log reaches 1 at {}: an x_max",
                mags[mags.len() - 1]
            );
        }
        let tau = std::f32::consts::TAU;
        let cyc = gpu_forms(
            h,
            lib,
            &[
                (2, 0.25 * tau, tau),
                (2, -0.25 * tau, tau),
                (2, 1.5 * tau, tau),
            ],
        );
        assert_eq!(cyc, [0.25, 0.75, 0.5], "cyclic is not frac(x/period)");
        let flag = gpu_forms(h, lib, &[(3, 0.0, 0.0), (3, 1.0, 0.0)]);
        assert_eq!(flag, [0.0, 1.0], "flag");
    }

    #[test]
    fn compaction_forms_on_the_gpu() {
        check_gpu_forms(&gpu(), COMPACTION_WGSL);
    }

    /// A library whose symlog is the requirement's formula written naively with `sign`, but with its negative half's `x₀`
    /// off by one part in 10³: a symlog that is not symmetric.
    #[cfg(feature = "controls")]
    const ASYMMETRIC: &str = r"
    fn compact_log(x: f32, eps: f32) -> f32 { return 1.0 - 1.0 / (1.0 + log(1.0 + max(x, 0.0) / eps)); }
    fn compact_cyclic(x: f32, period: f32) -> f32 { return fract(x / period); }
    fn compact_flag(x: f32) -> f32 { return select(0.0, 1.0, x != 0.0); }
    fn compact_symlog(x: f32, x0: f32) -> f32 {
        let s = select(x0, 1.001 * x0, x < 0.0);
        return 0.5 + 0.5 * sign(x) * (1.0 - 1.0 / (1.0 + log(1.0 + abs(x) / s)));
    }
    ";

    negative_control!(
        compaction_forms_on_the_gpu,
        "a symlog whose two halves take different x₀ is not symmetric",
        expected = "≠ 1",
        check_gpu_forms(&gpu(), ASYMMETRIC)
    );

    /// `compaction.wgsl` itself with its overflow guard switched off: `log1p_ratio` always takes its `ln(1 + a/s)` side, the
    /// naive `log(1 + |x|/scale)`, whose quotient overflows to +∞ for a large finite `|x|` over a small scale, where the
    /// form reaches 1. Below the overflow it is the shipped library's code unchanged, so on every backend it fails only
    /// where the quotient overflows.
    #[cfg(feature = "controls")]
    fn overflowing() -> String {
        const GUARD: &str = "let huge = a * 5.421010862427522e-20 > s;";
        assert!(
            COMPACTION_WGSL.contains(GUARD),
            "compaction.wgsl's overflow guard is not `{GUARD}`: the control no longer switches it off"
        );
        COMPACTION_WGSL.replace(GUARD, "let huge = a < 0.0;")
    }

    #[cfg(feature = "controls")]
    mod compaction_forms_on_the_gpu_overflow {
        use super::*;
        negative_control!(
            compaction_forms_on_the_gpu,
            "a symlog whose |x|/x₀ overflows at a large finite x reaches 1 there",
            expected = "is outside [½, 1)",
            check_gpu_forms(&gpu(), &overflowing())
        );
    }

    // ── `log` styles the −1.0 sentinel, never ramps it ──────────────────────────────────────────────────

    /// `closure_min`, a `log` field (its ledger scale) with its display floor, on viridis.
    fn closure_min_ramp(c: Compaction) -> FieldRamp {
        FieldRamp::new(
            ScalarField::payload("closure_min").unwrap_or_else(|e| panic!("{e}")),
            c,
            Map::ramp(Ramp::Lut(Lut::Viridis)),
        )
    }

    fn closure_min_floor() -> f64 {
        LOG_FLOORS
            .iter()
            .find(|(n, _)| *n == "closure_min")
            .map(|(_, k)| k.number())
            .expect("closure_min has a display floor")
    }

    /// The stain of `occupant` in the slot `shape` names (the other slot None), Replace-L, and `post` after it, if
    /// any. A shape that is neither colour nor value is put in a node of its own kind, which refuses a ramp's text.
    fn stain(shape: Shape, occupant: Occupant, post: Option<String>) -> Result<Stain, String> {
        let node = |kind, occupant, inputs: Vec<Option<usize>>| Node {
            kind,
            occupant,
            inputs,
        };
        let (colour, brightness) = match shape {
            Shape::Colour => (occupant, Occupant::None),
            _ => (Occupant::Custom("fn colour(ctx: Ctx) -> vec3<f32> {\n    handles_validity();\n    return vec3<f32>(1.0);\n}\n".to_owned()), occupant),
        };
        let value_kind = if shape == Shape::Colour {
            Kind::Map
        } else {
            shape.kind()
        };
        let mut nodes = vec![
            node(
                Kind::Source,
                Occupant::Custom(ZERO_SOURCE.to_owned()),
                vec![],
            ),
            node(Kind::Map, colour, vec![Some(0)]),
            node(value_kind, brightness, vec![Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("replace_l".into()),
                vec![Some(1), Some(2)],
            ),
        ];
        let mut last = 3;
        if let Some(p) = post {
            nodes.push(super::recolour_node(p, 3));
            last = 4;
        }
        nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
        Stain::new(nodes).map_err(|e| e.to_string())
    }

    /// `stain` rendered over `s`, or why it did not render.
    fn render(h: &GpuHarness, s: &Scene, stain: &Stain) -> Result<Vec<[f32; 4]>, String> {
        render_stain(h.device(), h.queue(), stain, &s.set, &s.context, &|_, _| {
            None
        })
    }

    /// Sample `i`'s first pixel in `image` and its fragment position.
    fn pixel(s: &Scene, image: &[[f32; 4]], i: u32) -> (Rgb, [f64; 2]) {
        let (w, _) = s.size();
        let (x, y) = s.pixels(i)[0];
        let p = image[(y * w + x) as usize];
        (
            [0, 1, 2].map(|c| f64::from(p[c])),
            [f64::from(x) + 0.5, f64::from(y) + 0.5],
        )
    }

    /// The tolerance of a rendered linear channel against the colour the requirement gives: the GPU's f32 evaluation of
    /// the LUT and the form, far below the 1/255 sRGB step at which two colours would read apart.
    const RENDER_TOL: f64 = 1.0 / 1024.0;

    fn same(a: Rgb, b: Rgb) -> bool {
        (0..3).all(|c| (a[c] - b[c]).abs() <= RENDER_TOL)
    }

    /// The values the sentinel scene stores: the −1.0 sentinel, another negative value, then 0 and values above the floor.
    const SENTINEL_VALUES: [f32; 6] = [-1.0, -0.5, 0.0, 1e-4, 1e-2, 1.0];

    /// A presentation view's invalid colour, bounded / nothing yet's `#141418` (the requirement clause 2, D4, D14;
    /// colour_composition §1.4), decoded from its 8-bit sRGB code.
    fn present_black() -> Rgb {
        present::srgb8([0x14, 0x14, 0x18])
    }

    /// `occupant` with its WGSL edited by `edit` (`from`, `to`), which must occur in it: a control's wrong occupant.
    fn edited(occupant: Occupant, edit: Option<(&str, &str)>) -> Occupant {
        match (occupant, edit) {
            (Occupant::Custom(src), Some((from, to))) => {
                assert!(src.contains(from), "the occupant has no `{from}`");
                Occupant::Custom(src.replace(from, to))
            }
            (o, _) => o,
        }
    }

    /// `ramp` styles every negative value of `closure_min` as invalid on the CPU and, in its render, a field ramp being a
    /// presentation view, draws it `#141418`, never the hatch, and ramps 0 to
    /// the ramp's start and the rest to their the requirement placements.
    fn check_sentinel(h: &GpuHarness, ramp: &FieldRamp) {
        check_sentinel_edited(h, ramp, None);
    }

    fn check_sentinel_edited(h: &GpuHarness, ramp: &FieldRamp, edit: Option<(&str, &str)>) {
        let eps = closure_min_floor();
        assert_eq!(
            ramp.shown(-1.0, true),
            Shown::Invalid,
            "the CPU twin ramps the −1.0 sentinel"
        );
        let mut s = row_scene(
            "qa_log_sentinel",
            SENTINEL_VALUES.len() as u32,
            Colouring::View("closure_min"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        for (i, v) in SENTINEL_VALUES.into_iter().enumerate() {
            s.set.sample(i as u32).closure_min(v);
        }
        let occupant = ramp.occupant().1;
        let kind = ramp.slot().shape();
        let image = render(
            h,
            &s,
            &stain(kind, edited(occupant, edit), None).unwrap_or_else(|e| panic!("{e}")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        for (i, v) in SENTINEL_VALUES.into_iter().enumerate() {
            let (got, _) = pixel(&s, &image, i as u32);
            let want = if v < 0.0 {
                present_black()
            } else {
                present::ramp_viridis(log_form(f64::from(v), eps))
            };
            assert!(
                same(got, want),
                "closure_min = {v} draws {got:?}, not {want:?} ({})",
                if v < 0.0 {
                    "the sentinel is ramped, not styled"
                } else {
                    "the requirement's placement on viridis"
                }
            );
        }
    }

    #[test]
    fn compaction_forms_closure_min_log_styles_the_sentinel() {
        check_sentinel(
            &gpu(),
            &closure_min_ramp(Compaction::Log {
                eps: closure_min_floor(),
            }),
        );
    }

    negative_control!(
        compaction_forms_closure_min_log_styles_the_sentinel,
        "a flag compaction, which places −1.0 rather than styling it, is caught",
        expected = "the CPU twin ramps the −1.0 sentinel",
        check_sentinel(&gpu(), &closure_min_ramp(Compaction::Flag))
    );

    /// the control: a field ramp that still draws the sentinel in the hatch, as before the requirement, is
    /// caught.
    #[cfg(feature = "controls")]
    mod compaction_forms_log_sentinel_hatched {
        use super::*;
        negative_control!(
            compaction_forms_closure_min_log_styles_the_sentinel,
            "a field ramp drawing closure_min's −1.0 sentinel in the hatch is caught",
            expected = "closure_min = -1 draws",
            check_sentinel_edited(
                &gpu(),
                &closure_min_ramp(Compaction::Log {
                    eps: closure_min_floor(),
                }),
                Some(("PRESENT_INVALID", "debug_invalid(ctx.frag_xy)"))
            )
        );
    }

    // ── the default ramp per field role ─────────────────────────────────────────────────────────────────

    /// The sim key's floors, `eps_E` and `eps_L`, each a positive energy or angular momentum.
    fn sim_key(name: &str) -> Option<f64> {
        matches!(name, "eps_E" | "eps_L").then_some(1e-9)
    }

    fn resolve() -> Resolve<'static> {
        Resolve { sim_key: &sim_key }
    }

    /// The run-time values the registry's open ends are read against (the measured range a field's finite values span,
    /// the read side's `horizon_steps`): a range straddling zero, unequal ends, and a run of 1000 steps.
    const READS: Reads = Reads {
        u_range: [-3.0, 5.0],
        horizon_steps: 1000,
    };

    /// The fields colour_composition §1.2 gives a polarity, by their ledger names: FTLE and diffusion white = high; the
    /// time to the terminal event, `t_end`, stored as `t_end_step` (payload §2; §1.4), white = low / early.
    const NAMED: [(&str, Polarity); 3] = [
        ("ftle", Polarity::High),
        ("diffusion", Polarity::High),
        ("t_end_step", Polarity::Low),
    ];

    /// What §1.2 asks of `e`'s default, as `(ramp, polarity)`: a named magnitude field the greyscale at its polarity; an
    /// angle (a `cyclic` field) the cyclic ramp; a field whose declared range spans zero diverging through a
    /// neutral; every other field sequential; each but the named fields at polarity high.
    fn want(e: &Entry) -> (Lut, Polarity) {
        if let Some((_, p)) = NAMED.iter().find(|(n, _)| *n == e.name) {
            (Lut::Grey, *p)
        } else if e.scale == Scale::Cyclic {
            (Lut::Twilight, Polarity::High)
        } else if e.range_state().spans_zero() {
            (Lut::Coolwarm, Polarity::High)
        } else {
            (Lut::Viridis, Polarity::High)
        }
    }

    /// The ledger's fields a ramp takes: scalar, not categorical.
    fn rampable() -> Vec<Entry> {
        entries()
            .into_iter()
            .filter(|e| {
                !matches!(e.ty, FieldType::Vector { .. })
                    && !matches!(e.scale, Scale::Categorical(_))
            })
            .collect()
    }

    /// Every rampable field's default, but those in `skip`, is §1.2's for its role; a signed field's places zero at the
    /// diverging ramp's centre, which is neutral (achromatic); and the role's polarity orders its ends: the named magnitude
    /// fields' white end is their salient one.
    fn check_defaults(
        registry: impl Fn(&Entry) -> Result<(Lut, Polarity, Compaction), String>,
        skip: &[&str],
    ) {
        let mut checked = 0;
        for e in rampable().iter().filter(|e| !skip.contains(&e.name)) {
            let Ok((lut, polarity, compaction)) = registry(e) else {
                continue;
            };
            let (want_lut, want_polarity) = want(e);
            assert_eq!(
                (lut, polarity),
                (want_lut, want_polarity),
                "`{}`'s default ramp and polarity (scale {:?}, range {:?})",
                e.name,
                e.scale,
                e.range_state()
            );
            if want_lut == Lut::Coolwarm && e.scale != Scale::Log {
                assert_eq!(
                    compaction.place_at(0.0, READS),
                    0.5,
                    "`{}`'s zero is not at the diverging ramp's neutral",
                    e.name
                );
            }
            checked += 1;
        }
        for name in ["E_0", "Lz_0", "energy_drift", "Lz_drift", "theta", "ftle"] {
            assert!(
                skip.contains(&name) || registry(&entry(name)).is_ok(),
                "`{name}` has no default ramp: {:?}",
                registry(&entry(name)).err()
            );
        }
        assert!(checked >= 10, "only {checked} fields have a default");
        // Moreland's cool-warm midpoint is its neutral, (221, 221, 221) in 8-bit sRGB.
        let mid = present::ramp_coolwarm(0.5).map(|c| (present::linear_to_srgb(c) * 255.0).round());
        assert!(
            mid[0] == mid[1] && mid[1] == mid[2],
            "the diverging ramp's centre {mid:?} is not neutral"
        );
    }

    fn registry(e: &Entry) -> Result<(Lut, Polarity, Compaction), String> {
        let d = defaults::default_ramp(e, &resolve())?;
        match d.ramp {
            Ramp::Lut(l) => Ok((l, d.polarity, d.compaction)),
            other => Err(format!("`{}`'s default {other:?} is no LUT", e.name)),
        }
    }

    #[test]
    fn default_ramps_by_field_role() {
        // `t_end_step` is checked on its own, below.
        check_defaults(registry, &["t_end_step"]);
    }

    negative_control!(
        default_ramps_by_field_role,
        "a registry that reads `E_0` as one-signed gives it viridis",
        expected = "`E_0`'s default ramp and polarity",
        check_defaults(
            |e| registry(e).map(|(l, p, c)| if e.name == "E_0" {
                (Lut::Viridis, p, c)
            } else {
                (l, p, c)
            }),
            &["t_end_step"]
        )
    );

    /// The time to the terminal event, `t_end_step`, is a magnitude field (§1.2: "time-to-event (`t_end`) → white =
    /// low / early"): the greyscale, polarity low, so its earliest value is drawn whiter than its latest.
    fn check_t_end(registry: impl Fn(&Entry) -> Result<(Lut, Polarity, Compaction), String>) {
        let e = entry("t_end_step");
        let (lut, polarity, compaction) = registry(&e).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(
            (lut, polarity),
            (Lut::Grey, Polarity::Low),
            "`t_end_step`'s default is not the greyscale, white = early"
        );
        let lum = |x: f64| {
            present::linear_to_oklab(lut.colour(polarity.apply(compaction.place_at(x, READS))))[0]
        };
        assert!(
            lum(0.0) > lum(1000.0),
            "`t_end_step`'s early end is not the brighter"
        );
    }

    #[test]
    fn default_ramps_t_end_white_is_early() {
        check_t_end(registry);
    }

    negative_control!(
        default_ramps_t_end_white_is_early,
        "a t_end at polarity high, white = late, is caught",
        expected = "white = early",
        check_t_end(|e| registry(e).map(|(_, _, c)| (Lut::Grey, Polarity::High, c)))
    );

    /// FTLE and diffusion are greyscale, white = high: their larger value draws whiter.
    fn check_white_high(registry: impl Fn(&Entry) -> Result<(Lut, Polarity, Compaction), String>) {
        for name in ["ftle", "diffusion"] {
            let (lut, polarity, compaction) =
                registry(&entry(name)).unwrap_or_else(|why| panic!("{why}"));
            let lum = |x: f64| {
                present::linear_to_oklab(lut.colour(polarity.apply(compaction.place_at(x, READS))))
                    [0]
            };
            assert!(
                lum(4.0) > lum(-2.0),
                "`{name}`'s high end is not the brighter"
            );
        }
    }

    #[test]
    fn default_ramps_ftle_white_is_high() {
        check_white_high(registry);
    }

    negative_control!(
        default_ramps_ftle_white_is_high,
        "an FTLE at polarity low is caught",
        expected = "`ftle`'s high end is not the brighter",
        check_white_high(|e| registry(e).map(|(l, _, c)| (l, Polarity::Low, c)))
    );

    // ── a ledger scale change re-styles the view, with zero recompute ───────────────────────────────────

    /// `E_0`'s values the re-style draws.
    const E0: [f32; 5] = [-4.0, -0.5, 0.0, 0.5, 4.0];

    /// The measured range of [`E0`], `u_range` as the measurement writes it.
    const E0_RANGE: [f64; 2] = [-4.0, 4.0];

    /// `E_0`'s default colour view from its entry `e`.
    fn e0_view(e: &Entry) -> FieldRamp {
        defaults::field_ramp(e, Slot::Colour, &resolve()).unwrap_or_else(|why| panic!("{why}"))
    }

    /// `E_0`'s entry with its ledger scale changed to `to`, nothing else.
    fn e0_rescaled(to: Scale) -> (Entry, Entry) {
        let before = entry("E_0");
        assert_eq!(before.scale, Scale::Diverging, "`E_0` is diverging");
        let mut after = before.clone();
        after.scale = to;
        (before, after)
    }

    /// `E_0`'s scale changes from `diverging` to `to` in its ledger entry, nothing else: the view built from the changed
    /// entry places its values otherwise and draws other pixels, each as the new form gives it, its measured range
    /// written to `u_range` where it reads one.
    fn check_restyle(h: &GpuHarness, to: Scale) {
        let (before, after) = e0_rescaled(to);
        let (a, b) = (e0_view(&before), e0_view(&after));
        let mut s = row_scene("qa_restyle", E0.len() as u32, Colouring::View("E_0"))
            .unwrap_or_else(|e| panic!("{e}"));
        for (i, v) in E0.into_iter().enumerate() {
            s.set.sample(i as u32).E_0(v);
        }
        let reads = Reads {
            u_range: E0_RANGE,
            horizon_steps: s.context.horizon_steps,
        };
        let draw = |r: &FieldRamp| {
            let occupant = r.occupant().1;
            let kind = r.slot().shape();
            render_stain(
                h.device(),
                h.queue(),
                &stain(kind, occupant, None).unwrap_or_else(|e| panic!("{e}")),
                &s.set,
                &s.context,
                &|_, name| (name == "u_range").then(|| E0_RANGE.to_vec()),
            )
            .unwrap_or_else(|e| panic!("{e}"))
        };
        let (ia, ib) = (draw(&a), draw(&b));
        let mut moved = 0;
        for i in 0..E0.len() as u32 {
            let (pa, _) = pixel(&s, &ia, i);
            let (pb, _) = pixel(&s, &ib, i);
            let x = f64::from(E0[i as usize]);
            let Map::Ramp(ra) = &a.map else {
                panic!("a colour view")
            };
            let Map::Ramp(rb) = &b.map else {
                panic!("a colour view")
            };
            assert!(
                same(pa, ra.colour(a.compaction.place_at(x, reads))),
                "before: E_0 = {x} draws {pa:?}"
            );
            assert!(
                same(pb, rb.colour(b.compaction.place_at(x, reads))),
                "after: E_0 = {x} draws {pb:?}"
            );
            moved += usize::from(!same(pa, pb));
        }
        assert!(
            moved > 0,
            "the view did not re-style: {:?} → {:?}",
            a.compaction,
            b.compaction
        );
    }

    #[test]
    fn ledger_scale_restyle_restyles() {
        check_restyle(&gpu(), Scale::Lin);
    }

    negative_control!(
        ledger_scale_restyle_restyles,
        "a scale \"change\" to the scale it had draws the same pixels",
        expected = "the view did not re-style",
        check_restyle(&gpu(), Scale::Diverging)
    );

    /// `buffer`'s bytes, read back.
    fn read_back(h: &GpuHarness, buffer: &wgpu::Buffer) -> Vec<u8> {
        let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa readback"),
            size: buffer.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = h.device().create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
        h.queue().submit([encoder.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        h.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let out = slice.get_mapped_range().expect("range").to_vec();
        staging.unmap();
        out
    }

    /// `texture`'s one row of `w` 8-bit pixels, read back.
    fn read_texture(h: &GpuHarness, texture: &wgpu::Texture, w: u32) -> Vec<u8> {
        let row = 256u32;
        let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa texture readback"),
            size: u64::from(row),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = h.device().create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        h.queue().submit([encoder.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        h.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let out = slice.get_mapped_range().expect("range")[..(4 * w) as usize].to_vec();
        staging.unmap();
        out
    }

    /// "Zero recompute" within the frame (dd_colouring §2: compaction "never re-integrates"; §4 seam 5): the
    /// render loop draws `E_0`'s view, its scale changes to `lin`, and the loop draws the view built from the changed entry,
    /// a compile and a frame. The frame's pixels change (it re-styled), and the sim buffer the colour pass reads is, read
    /// back, byte for byte what was uploaded: nothing between the two frames recomputed the payload. `recompute` stands in
    /// for a re-style that re-integrates: it rewrites the sim buffer between the frames.
    ///
    /// Whether the ledger edit itself moves the payload schema version, and so invalidates every cached payload (the requirement;
    /// caching contract Part 1, "Validity"), against seam 5's "zero recompute", is the requirement's open question: no assertion
    /// here takes either side of it.
    fn check_sim_buffer(recompute: bool) {
        use wgpu::util::DeviceExt;
        let w = E0.len() as u32;
        let mut s = row_scene("qa_restyle_sim", w, Colouring::View("E_0"))
            .unwrap_or_else(|e| panic!("{e}"));
        for (i, v) in E0.into_iter().enumerate() {
            s.set.sample(i as u32).E_0(v);
        }
        let h = gpu();
        let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, w, 1)
            .unwrap_or_else(|e| panic!("{e}"));
        let target = h.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("qa target"),
            size: wgpu::Extent3d {
                width: w,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let bytes = s.set.bytes();
        let upload = |label: &str, contents: &[u8]| {
            h.device()
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                })
        };
        let simstate = upload("qa simstate", &bytes.simstate);
        let word = upload("qa word", &bytes.word);
        rl.set_sim(simstate.clone(), Some(word));
        let inputs = FrameInputs {
            ensemble: 0,
            ensemble_spread: 0.0,
            masses: [1.0, 1.0, 1.0],
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: s.context.horizon_steps,
            delta_sync: 0.125,
        };
        let readback = read_back(&h, &simstate);
        assert!(
            readback == bytes.simstate,
            "the sim buffer does not read back as uploaded"
        );
        let frame = |rl: &mut RenderLoop, r: &FieldRamp| -> Vec<u8> {
            let occupant = r.occupant().1;
            let kind = r.slot().shape();
            let st = stain(kind, occupant, None).unwrap_or_else(|e| panic!("{e}"));
            let keys: Vec<u64> = (0..st.nodes().len() as u64).collect();
            rl.cache()
                .request(&st, &keys, Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"));
            rl.cache().wait();
            assert!(rl.cache().errors().is_empty(), "{:?}", rl.cache().errors());
            if r.compaction.uniforms().contains("u_range") {
                // The colour node is the stain's second, keyed 1.
                rl.set_param(1, "u_range", &E0_RANGE)
                    .unwrap_or_else(|e| panic!("{e}"));
            }
            rl.frame(&inputs, &view);
            read_texture(&h, &target, w)
        };
        let (before, after) = e0_rescaled(Scale::Lin);
        let pa = frame(&mut rl, &e0_view(&before));
        if recompute {
            let fresh: Vec<u8> = bytes.simstate.iter().map(|b| b.wrapping_add(1)).collect();
            h.queue().write_buffer(&simstate, 0, &fresh);
        }
        let pb = frame(&mut rl, &e0_view(&after));
        assert!(
            pa != pb,
            "the view did not re-style across the scale change"
        );
        assert!(
            read_back(&h, &simstate) == bytes.simstate,
            "the sim buffer changed across the re-style: a recompute"
        );
    }

    #[test]
    fn ledger_scale_restyle_leaves_the_sim_buffer() {
        check_sim_buffer(false);
    }

    negative_control!(
        ledger_scale_restyle_leaves_the_sim_buffer,
        "a re-style that rewrites the sim buffer between its frames, as a re-integration does, is caught",
        expected = "the sim buffer changed across the re-style",
        check_sim_buffer(true)
    );

    // ── FTLE in either role ─────────────────────────────────────────────────────────────────────────────

    /// FTLE on the `ftle` scene, `lin` over `[0, 4]`, as a colour through viridis and as a brightness: each compiles and
    /// renders its field, the colour as `viridis(b)`, the brightness under Replace-L with the colour None as the greyscale
    /// of `b` (colour_composition §4.1's None-colour row), with `b` the requirement's `lin`; the invalid FTLE samples take
    /// `#141418` in the colour role, a field ramp being a presentation view that draws no hatch (the colour role). `swap` binds each to the other's slot instead.
    fn check_either_role(h: &GpuHarness, swap: bool) {
        check_either_role_edited(h, swap, None);
    }

    fn check_either_role_edited(h: &GpuHarness, swap: bool, edit: Option<(&str, &str)>) {
        let s = scene("ftle").unwrap_or_else(|e| panic!("{e}"));
        let field = ScalarField::payload("ftle").unwrap_or_else(|e| panic!("{e}"));
        let lin = Compaction::Lin { lo: 0.0, hi: 4.0 };
        let colour = FieldRamp::new(field.clone(), lin, Map::ramp(Ramp::Lut(Lut::Viridis)));
        let bright = FieldRamp::new(field, lin, Map::Lightness);
        let n = s.set.grid().sample_count();
        for (ramp, what) in [(&colour, "colour"), (&bright, "brightness")] {
            let occupant = ramp.occupant().1;
            // A ramp's text in a node of a kind that does not take its function: a node takes the functions of its
            // own kind alone, so the colour is put in a combiner.
            let kind = match (swap, ramp.slot().shape()) {
                (false, k) => k,
                (true, Shape::Colour) => Shape::Combine,
                (true, _) => Shape::Colour,
            };
            let image = stain(kind, edited(occupant, edit), None)
                .and_then(|st| render(h, &s, &st))
                .unwrap_or_else(|e| panic!("FTLE as {what} did not compile and render: {e}"));
            let mut placed = Vec::new();
            for i in 0..n {
                let (v, valid) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
                let (got, _) = pixel(&s, &image, i);
                let usable = valid && v.is_finite();
                let b = ((f64::from(v) - 0.0) / 4.0).clamp(0.0, 1.0);
                let want = match (what, usable) {
                    ("colour", false) => present_black(),
                    ("colour", true) => present::ramp_viridis(b),
                    (_, true) => present::ramp_grey(b),
                    (_, false) => continue,
                };
                assert!(
                    same(got, want),
                    "FTLE as {what}: sample {i}, ftle = {v}, draws {got:?}, not {want:?}"
                );
                if usable {
                    placed.push(got);
                }
            }
            assert!(
                placed.len() >= 2 && placed.iter().any(|p| !same(*p, placed[0])),
                "FTLE as {what} renders no variation over the field"
            );
        }
    }

    #[test]
    fn field_either_role_ftle() {
        check_either_role(&gpu(), false);
    }

    negative_control!(
        field_either_role_ftle,
        "a ramp bound to the slot its signature does not fit is refused: the one constraint is the output signature",
        expected = "did not compile and render",
        check_either_role(&gpu(), true)
    );

    /// the control: FTLE's colour ramp drawing its invalid samples in the hatch, as before the requirement,
    /// is caught.
    #[cfg(feature = "controls")]
    mod field_either_role_ftle_hatched {
        use super::*;
        negative_control!(
            field_either_role_ftle,
            "FTLE's colour ramp drawing its invalid samples in the hatch is caught",
            expected = "FTLE as colour: sample",
            check_either_role_edited(
                &gpu(),
                false,
                Some(("PRESENT_INVALID", "debug_invalid(ctx.frag_xy)"))
            )
        );
    }

    /// Any field fills either slot by its default (gui_state_contract §4): each named field's default compiles in the
    /// colour slot and in the brightness slot.
    fn check_any_field(h: &GpuHarness, fields: &[&str]) {
        let s = scene("ftle").unwrap_or_else(|e| panic!("{e}"));
        for &name in fields {
            let e = entry(name);
            for slot in [Slot::Colour, Slot::Brightness] {
                let r = defaults::field_ramp(&e, slot, &resolve())
                    .unwrap_or_else(|why| panic!("`{name}` in {slot:?}: {why}"));
                assert_eq!(
                    r.slot(),
                    slot,
                    "`{name}`'s ramp is not for the {slot:?} slot"
                );
                let occupant = r.occupant().1;
                stain(r.slot().shape(), occupant, None)
                    .and_then(|st| render(h, &s, &st))
                    .unwrap_or_else(|e| {
                        panic!("`{name}` in {slot:?} did not compile and render: {e}")
                    });
            }
        }
    }

    #[test]
    fn field_either_role_any_field() {
        check_any_field(
            &gpu(),
            &[
                "ftle",
                "E_0",
                "energy_drift",
                "theta",
                "closure_min",
                "d_min",
                "t_end_step",
            ],
        );
    }

    negative_control!(
        field_either_role_any_field,
        "a vector field has no scalar ramp in either slot",
        expected = "in Colour",
        check_any_field(&gpu(), &["r"])
    );

    /// The diverging fields with no floor read their `x₀` from the register: `E_0`'s and `Lz_0`'s defaults
    /// are the symlog at the register's `x₀`.
    fn check_x0(table: &[(&str, f64)]) {
        for (name, x0) in table {
            let d = defaults::default_ramp(&entry(name), &resolve())
                .unwrap_or_else(|why| panic!("{why}"));
            assert_eq!(
                d.compaction,
                Compaction::Diverging { x0: *x0 },
                "`{name}`'s compaction is not the symlog at its register x₀"
            );
        }
    }

    #[test]
    fn default_ramps_diverging_x0_from_the_register() {
        let table: Vec<(&str, f64)> = DIVERGING_X0.iter().map(|(n, k)| (*n, k.number())).collect();
        assert_eq!(table.len(), 2, "E_0 and Lz_0");
        check_x0(&table);
    }

    negative_control!(
        default_ramps_diverging_x0_from_the_register,
        "an x₀ the register does not hold is caught",
        expected = "not the symlog at its register x₀",
        check_x0(&[("E_0", 2.0)])
    );

    /// The ramp kinds of `ramp.wgsl` hold their ends: `lerp` c0 at 0 and c1 at 1; `diverging` its neutral at ½ exactly.
    fn check_ramps(h: &GpuHarness, lib: &str) {
        let module = format!(
            "{lib}
    @group(0) @binding(0) var<storage, read> q_t: array<u32>;
    @group(0) @binding(1) var<storage, read_write> q_out: array<u32>;
    @compute @workgroup_size(64)
    fn q_main(@builtin(global_invocation_id) id: vec3<u32>) {{
        let i = id.x;
        if i >= arrayLength(&q_out) {{ return; }}
        let t = bitcast<f32>(q_t[i]);
        let c0 = vec3<f32>(0.25, 0.25, 0.25);
        let c1 = vec3<f32>(0.75, 0.75, 0.75);
        let mid = vec3<f32>(0.125, 0.125, 0.125);
        let l = ramp_lerp(t, c0, c1);
        let d = ramp_diverging(t, c0, mid, c1);
        q_out[i] = bitcast<u32>(select(l.x, d.x, i >= 2u));
    }}
    "
        );
        let ts = [0.0f32, 1.0, 0.5, 0.0, 1.0].map(f32::to_bits);
        let out: Vec<f32> = h
            .run_wgsl(&module, "q_main", &[&ts])
            .into_iter()
            .map(f32::from_bits)
            .collect();
        assert_eq!(out[..2], [0.25, 0.75], "lerp's ends");
        assert_eq!(out[2], 0.125, "the diverging ramp is not its neutral at ½");
        assert_eq!(out[3..], [0.25, 0.75], "the diverging ramp's ends");
    }

    #[test]
    fn ramp_kinds_hold_their_ends() {
        check_ramps(&gpu(), RAMP_WGSL);
    }

    negative_control!(
        ramp_kinds_hold_their_ends,
        "a diverging ramp mixing end to end, past no neutral, is caught",
        expected = "not its neutral at ½",
        check_ramps(
            &gpu(),
            "fn ramp_lerp(t: f32, c0: vec3<f32>, c1: vec3<f32>) -> vec3<f32> { return mix(c0, c1, clamp(t, 0.0, 1.0)); }
    fn ramp_diverging(t: f32, lo: vec3<f32>, mid: vec3<f32>, hi: vec3<f32>) -> vec3<f32> { return mix(lo, hi, clamp(t, 0.0, 1.0)); }"
        )
    );
}

// ── stain_lib.wgsl: the functions generated stain code calls by name ─────────────────────────────────────────────

pub(crate) mod stain_lib {
    use super::*;
    use render::colour::stain_lib::{self as twin, Curve, WGSL as LIB};

    /// `text` with `from` replaced by `to`, the mutation of a control.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    pub(crate) fn mutated(text: &str, from: &str, to: &str) -> String {
        assert!(
            text.contains(from),
            "the mutation's target `{from}` is not in the WGSL"
        );
        text.replace(from, to)
    }

    /// Words per case in [`ENTRY`]: the widest call, a 12-site blend, takes 12·3 + 12·3 + 8.
    const STRIDE: usize = 96;
    const WIDTH: usize = 64;

    const ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> cases: array<u32>;

fn arg(i: u32, k: u32) -> f32 { return bitcast<f32>(cases[i * 96u + k]); }
fn v3(i: u32, k: u32) -> vec3<f32> { return vec3<f32>(arg(i, k), arg(i, k + 1u), arg(i, k + 2u)); }

@fragment
fn t_lib(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let i = u32(pos.y) * 64u + u32(pos.x);
    var out = vec4<f32>(0.0);
    BODY
    return bitcast<vec4<u32>>(out);
}
";

    /// Each case, a row of f32 arguments read by `arg(i, k)`, through `body` after the prelude, the colour maps, the
    /// presentation layer, the compactions, the ramps and `lib`: `out`, four f32.
    pub(crate) fn eval(h: &GpuHarness, lib: &str, body: &str, cases: &[Vec<f32>]) -> Vec<[f32; 4]> {
        let module = format!(
            "{}\n{}\n{}\n{COMPACTION_WGSL}\n{RAMP_WGSL}\n{lib}\n{}",
            ledger::gen::prelude::wgsl(Tier::FULL),
            include_str!("../shaders/wgsl/lib/colour_space.wgsl"),
            include_str!("../shaders/wgsl/lib/present.wgsl"),
            ENTRY.replace("BODY", body)
        );
        let rows = cases.len().div_ceil(WIDTH);
        let mut words = Vec::new();
        for c in cases {
            assert!(c.len() <= STRIDE);
            words.extend(c.iter().map(|x| x.to_bits()));
            words.extend(std::iter::repeat_n(0, STRIDE - c.len()));
        }
        words.resize(rows * WIDTH * STRIDE, 0);
        let kernel = h
            .fragment(
                &module,
                "t_lib",
                &[&[], &[], &[BindingKind::Storage]],
                WIDTH as u32,
                rows as u32,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let pixels = kernel
            .draw(&[&[], &[], &[&words]])
            .unwrap_or_else(|e| panic!("{e}"));
        pixels[..cases.len()]
            .iter()
            .map(|p| p.map(f32::from_bits))
            .collect()
    }

    // ── The compaction curves ────────────────────────────────────────────────────────────────────────────────

    const CURVES: [Curve; 5] = [
        Curve::Lin,
        Curve::Log,
        Curve::Cyclic,
        Curve::Diverging,
        Curve::Flag,
    ];

    const COMPACT_BODY: &str = r"
    let x = arg(i, 0u); let lo = arg(i, 1u); let hi = arg(i, 2u); let sc = arg(i, 3u);
    switch u32(arg(i, 4u)) {
        case 0u: { out = vec4<f32>(stain_compact_lin(x, lo, hi, sc), range_norm(x, lo, hi, false, vec2<f32>(0.0)), 0.0, 0.0); }
        case 1u: { out = vec4<f32>(stain_compact_log(x, lo, hi, sc), compact_log(x, sc), 0.0, 0.0); }
        case 2u: { out = vec4<f32>(stain_compact_cyclic(x, lo, hi, sc), compact_cyclic(x, sc), 0.0, 0.0); }
        case 3u: { out = vec4<f32>(stain_compact_diverging(x, lo, hi, sc), compact_symlog(x, sc), 0.0, 0.0); }
        default: { out = vec4<f32>(stain_compact_flag(x, lo, hi, sc), compact_flag(x), 0.0, 0.0); }
    }
";

    /// Pass criterion, written before the run: each `stain_compact_*` equals, bit for bit, the shipped form it wraps
    /// (so nothing shipped changed), and is within 1e-6 (`lin`) or `FORM_BOUND` (the rest, WGSL's `log` accuracy) of
    /// its f64 twin, `cyclic` modulo its wrap, `flag` exactly.
    fn check_compact(lib: &str) {
        let (lo, hi, scale) = (0.5f32, 4.0f32, 0.25f32);
        let xs = [
            -1e3f32, -5.0, -1.0, -0.1, -0.0, 0.0, 1e-6, 0.1, 0.5, 1.0, 2.0, 3.99, 7.0, 1e3,
        ];
        let mut cases = Vec::new();
        for op in 0..CURVES.len() {
            for &x in &xs {
                cases.push(vec![x, lo, hi, scale, op as f32]);
            }
        }
        let got = eval(&gpu(), lib, COMPACT_BODY, &cases);
        for (c, g) in cases.iter().zip(&got) {
            let curve = CURVES[c[4] as usize];
            assert_eq!(
                g[0].to_bits(),
                g[1].to_bits(),
                "{curve:?} at x = {}: the wrapper's {} is not the shipped form's {}",
                c[0],
                g[0],
                g[1]
            );
            let want = twin::compact(curve, c[0].into(), lo.into(), hi.into(), scale.into());
            let mut d = (f64::from(g[0]) - want).abs();
            if curve == Curve::Cyclic {
                d = d.min(1.0 - d);
            }
            let bound = match curve {
                Curve::Lin => 1e-6,
                Curve::Flag => 0.0,
                _ => FORM_BOUND,
            };
            assert!(
                d <= bound,
                "{curve:?} at x = {}: the GPU's {} is not the twin's {want} within {bound}",
                c[0],
                g[0]
            );
        }
    }

    #[test]
    fn stain_compact_curves_match_the_shipped_forms_and_twins() {
        check_compact(LIB);
    }

    negative_control!(
        stain_compact_curves_match_the_shipped_forms_and_twins,
        "a wrapper that passes the shipped log a different scale is no longer the shipped form",
        expected = "is not the shipped form's",
        check_compact(&mutated(
            LIB,
            "{ return compact_log(x, scale); }",
            "{ return compact_log(x, scale * 1.01); }"
        ))
    );

    /// Pass criterion: `lin`, `log`, `diverging` and `flag` never decrease as x rises, to 1e-6 (f32 rounding of the
    /// log), and stay in [0, 1]; `cyclic` is exempt, it wraps.
    fn check_monotone_curves(lib: &str) {
        let xs: Vec<f32> = (0..400).map(|k| -4.0 + k as f32 * 0.03).collect();
        for curve in [Curve::Lin, Curve::Log, Curve::Diverging, Curve::Flag] {
            let op = CURVES.iter().position(|&c| c == curve).unwrap() as f32;
            let cases: Vec<Vec<f32>> = xs.iter().map(|&x| vec![x, -2.0, 6.0, 0.5, op]).collect();
            let got = eval(&gpu(), lib, COMPACT_BODY, &cases);
            for k in 1..got.len() {
                assert!(
                    got[k][0] >= got[k - 1][0] - 1e-6,
                    "{curve:?} is not monotone: {} at x = {} then {} at x = {}",
                    got[k - 1][0],
                    xs[k - 1],
                    got[k][0],
                    xs[k]
                );
            }
            assert!(
                got.iter().all(|g| (0.0..=1.0).contains(&g[0])),
                "{curve:?} leaves [0, 1]"
            );
        }
    }

    #[test]
    fn stain_compact_curves_are_monotone() {
        check_monotone_curves(LIB);
    }

    negative_control!(
        stain_compact_curves_are_monotone,
        "a reversed diverging curve is not monotone",
        expected = "is not monotone",
        check_monotone_curves(&mutated(
            LIB,
            "{ return compact_symlog(x, scale); }",
            "{ return 1.0 - compact_symlog(x, scale); }"
        ))
    );

    // ── gradient ─────────────────────────────────────────────────────────────────────────────────────────────

    const STOPS: [[f64; 4]; 5] = [
        [0.1, 0.9, 0.1, 0.1],
        [0.3, 0.1, 0.8, 0.1],
        [0.3, 0.2, 0.2, 0.9],
        [0.7, 0.9, 0.9, 0.2],
        [0.9, 0.0, 0.0, 0.0],
    ];

    const GRADIENT_BODY: &str = r"
    var stops: array<vec4<f32>, 8>;
    let n = u32(arg(i, 1u));
    for (var k = 0u; k < 8u; k++) { stops[k] = vec4<f32>(arg(i, 2u + 4u * k), arg(i, 3u + 4u * k), arg(i, 4u + 4u * k), arg(i, 5u + 4u * k)); }
    out = vec4<f32>(gradient(stops, n, arg(i, 0u)), 0.0);
";

    fn gradient_case(t: f32, stops: &[[f64; 4]]) -> Vec<f32> {
        let mut c = vec![t, stops.len() as f32];
        for s in stops {
            c.extend(s.map(|v| v as f32));
        }
        c
    }

    /// Pass criterion: at each stop's offset the colour is that stop's, within 1e-6 (the two stops sharing 0.3 make a
    /// step, the earlier one's colour at the offset); before the first and after the last the end colours; everywhere
    /// the GPU is within 1e-6 of the twin.
    fn check_gradient(lib: &str) {
        let ts: Vec<f32> = (-2..=22).map(|k| k as f32 * 0.05).collect();
        let mut cases: Vec<Vec<f32>> = ts.iter().map(|&t| gradient_case(t, &STOPS)).collect();
        let stop_at = cases.len();
        cases.extend([0.1f32, 0.3, 0.7, 0.9].map(|t| gradient_case(t, &STOPS)));
        let got = eval(&gpu(), lib, GRADIENT_BODY, &cases);
        // The offsets the GPU compares are f32, so the twin gets those, not the f64 nearest.
        let stops32 = STOPS.map(|s| s.map(|v| f64::from(v as f32)));
        for (c, g) in cases.iter().zip(&got) {
            let want = twin::gradient(&stops32, f64::from(c[0]));
            for k in 0..3 {
                assert!(
                    (f64::from(g[k]) - want[k]).abs() <= 1e-6,
                    "gradient at t = {}: the GPU's {:?} is not the twin's {want:?}",
                    c[0],
                    &g[..3]
                );
            }
        }
        let at_stops = [
            [0.9, 0.1, 0.1],
            [0.1, 0.8, 0.1],
            [0.9, 0.9, 0.2],
            [0.0, 0.0, 0.0],
        ];
        for (j, want) in at_stops.iter().enumerate() {
            for k in 0..3 {
                assert!(
                    (f64::from(got[stop_at + j][k]) - want[k]).abs() <= 1e-6,
                    "gradient at stop {j}: {:?} is not the stop's colour {want:?}",
                    &got[stop_at + j][..3]
                );
            }
        }
    }

    #[test]
    fn stain_gradient_hits_its_stops_and_matches_the_twin() {
        check_gradient(LIB);
    }

    negative_control!(
        stain_gradient_hits_its_stops_and_matches_the_twin,
        "a mix that stops short of the next stop misses the stop's colour",
        expected = "gradient at t =",
        check_gradient(&mutated(
            LIB,
            "(t - s[i].x) / select(span, 1.0, span == 0.0))",
            "0.9 * (t - s[i].x) / select(span, 1.0, span == 0.0))"
        ))
    );

    // ── monotone_cubic ───────────────────────────────────────────────────────────────────────────────────────

    /// A flat-steep-flat curve strictly inside (0, 1), so the final clamp hides no overshoot: the middle tangent is
    /// the mean of slopes 0.1 and 7, 35 times the first segment's slope.
    const STEEP: [[f64; 2]; 4] = [[0.0, 0.3], [0.5, 0.35], [0.55, 0.7], [1.0, 0.75]];
    const GAMMA: [[f64; 2]; 5] = [
        [0.0, 0.0],
        [0.25, 0.434_388_85],
        [0.5, 0.659_753_96],
        [0.75, 0.841_023_9],
        [1.0, 1.0],
    ];

    const CUBIC_BODY: &str = r"
    var pts: array<vec2<f32>, 8>;
    let n = u32(arg(i, 1u));
    for (var k = 0u; k < 8u; k++) { pts[k] = vec2<f32>(arg(i, 2u + 2u * k), arg(i, 3u + 2u * k)); }
    out = vec4<f32>(monotone_cubic(pts, n, arg(i, 0u)), 0.0, 0.0, 0.0);
";

    fn cubic_case(t: f64, pts: &[[f64; 2]]) -> Vec<f32> {
        let mut c = vec![t as f32, pts.len() as f32];
        for p in pts {
            c.extend(p.map(|v| v as f32));
        }
        c
    }

    /// Pass criterion: the GPU is within 1e-5 of the twin; it passes through every point within 1e-6; and on each
    /// segment it stays between that segment's end values, to 1e-5 (f32 rounding), at 200 samples a segment.
    fn check_monotone_cubic(lib: &str) {
        for pts in [&STEEP[..], &GAMMA[..]] {
            let mut ts = Vec::new();
            for w in pts.windows(2) {
                for k in 0..200 {
                    ts.push((
                        w[0][0],
                        w[1][0],
                        w[0][0] + (w[1][0] - w[0][0]) * f64::from(k) / 200.0,
                    ));
                }
            }
            let mut cases: Vec<Vec<f32>> = ts.iter().map(|t| cubic_case(t.2, pts)).collect();
            let knots_at = cases.len();
            cases.extend(pts.iter().map(|p| cubic_case(p[0], pts)));
            let got = eval(&gpu(), lib, CUBIC_BODY, &cases);
            for (&(a, b, t), g) in ts.iter().zip(&got) {
                let y = f64::from(g[0]);
                let ends: Vec<f64> = pts
                    .iter()
                    .filter(|p| p[0] == a || p[0] == b)
                    .map(|p| p[1])
                    .collect();
                let (lo, hi) = (
                    ends.iter().copied().fold(f64::MAX, f64::min),
                    ends.iter().copied().fold(f64::MIN, f64::max),
                );
                assert!(
                    y >= lo - 1e-5 && y <= hi + 1e-5,
                    "monotone_cubic overshoots at t = {t}: {y} is outside [{lo}, {hi}]"
                );
            }
            for (&(_, _, t), g) in ts.iter().zip(&got) {
                let y = f64::from(g[0]);
                let want = twin::monotone_cubic(pts, f64::from(t as f32));
                assert!(
                    (y - want).abs() <= 1e-5,
                    "monotone_cubic at t = {t}: the GPU's {y} is not the twin's {want}"
                );
            }
            for (j, p) in pts.iter().enumerate() {
                let y = f64::from(got[knots_at + j][0]);
                assert!(
                    (y - p[1]).abs() <= 1e-6,
                    "monotone_cubic at its point {j}, t = {}: {y} is not {}",
                    p[0],
                    p[1]
                );
            }
        }
    }

    #[test]
    fn stain_monotone_cubic_passes_its_points_and_never_overshoots() {
        check_monotone_cubic(LIB);
    }

    negative_control!(
        stain_monotone_cubic_passes_its_points_and_never_overshoots,
        "a cubic whose tangents are not limited overshoots the steep curve",
        expected = "monotone_cubic overshoots",
        check_monotone_cubic(&mutated(LIB, "if (h > 3.0) {", "if (h > 3000.0) {"))
    );

    // ── The invalid colour ───────────────────────────────────────────────────────────────────────────────────

    const INVALID_BODY: &str = r"
    let x = arg(i, 0u);
    var c = vec3<f32>(-1.0);
    if (!is_finite(x)) { c = invalid_colour(arg(i, 1u) != 0.0, v3(i, 2u)); }
    out = vec4<f32>(c, select(0.0, 1.0, is_finite(x)));
";

    /// Pass criterion: a NaN, +∞ and −∞ (sent as bits) draw `INVALID_COLOUR`, #141418 decoded to linear, or the
    /// override's colour where it is on, each channel within 1e-6; a finite value, the largest and the smallest
    /// subnormal among them, is not drawn invalid.
    fn check_invalid(lib: &str) {
        let default = [0x14u8, 0x14, 0x18]
            .map(|b| render::colour::space::srgb_to_linear(f64::from(b) / 255.0));
        let over = [0.25f32, 0.5, 0.75];
        let mut cases = Vec::new();
        for x in [
            f32::NAN,
            f32::from_bits(0x7fa0_0001),
            -f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            1.0,
            f32::MAX,
            f32::from_bits(1),
        ] {
            for on in [0.0f32, 1.0] {
                cases.push(vec![x, on, over[0], over[1], over[2]]);
            }
        }
        let got = eval(&gpu(), lib, INVALID_BODY, &cases);
        for (c, g) in cases.iter().zip(&got) {
            let finite = c[0].is_finite();
            if finite {
                assert!(
                    g[..3] == [-1.0; 3],
                    "{} is finite and drew the invalid colour {:?}",
                    c[0],
                    &g[..3]
                );
                continue;
            }
            let want = if c[1] == 1.0 {
                over.map(f64::from)
            } else {
                default
            };
            for k in 0..3 {
                assert!(
                    (f64::from(g[k]) - want[k]).abs() <= 1e-6,
                    "bits {:#x}, override {}: the invalid colour drawn is {:?}, not {want:?}",
                    c[0].to_bits(),
                    c[1],
                    &g[..3]
                );
            }
            assert_eq!(
                want,
                twin::invalid_colour(c[1] == 1.0, over.map(f64::from)),
                "the twin's invalid colour"
            );
        }
    }

    #[test]
    fn stain_non_finite_input_draws_the_invalid_colour_or_its_override() {
        check_invalid(LIB);
    }

    negative_control!(
        stain_non_finite_input_draws_the_invalid_colour_or_its_override,
        "an override that is read backwards draws the wrong colour",
        expected = "the invalid colour drawn is",
        check_invalid(&mutated(
            LIB,
            "select(INVALID_COLOUR, colour, override_on)",
            "select(colour, INVALID_COLOUR, override_on)"
        ))
    );

    // ── remap_measured ───────────────────────────────────────────────────────────────────────────────────────

    const REMAP_BODY: &str = r"
    out = vec4<f32>(remap_measured(vec2<f32>(arg(i, 0u), arg(i, 1u)), vec2<f32>(arg(i, 2u), arg(i, 3u)), vec2<f32>(arg(i, 4u), arg(i, 5u))), 0.0, 0.0);
";

    /// Pass criterion: each component is stretched over its own range, 0 at its low end and 1 at its high, clamped
    /// beyond, a degenerate range 0, within 1e-6 of the twin.
    fn check_remap(lib: &str) {
        let (lo, hi) = ([-2.0f32, 10.0], [6.0f32, 10.0]);
        let xs = [-5.0f32, -2.0, 0.0, 2.0, 6.0, 9.0, 10.0, 12.0];
        let cases: Vec<Vec<f32>> = xs
            .iter()
            .flat_map(|&a| {
                xs.iter()
                    .map(move |&b| vec![a, b, lo[0], lo[1], hi[0], hi[1]])
            })
            .collect();
        let got = eval(&gpu(), lib, REMAP_BODY, &cases);
        for (c, g) in cases.iter().zip(&got) {
            let want = twin::remap_measured(
                [c[0].into(), c[1].into()],
                lo.map(f64::from),
                hi.map(f64::from),
            );
            for k in 0..2 {
                assert!(
                    (f64::from(g[k]) - want[k]).abs() <= 1e-6,
                    "remap_measured of {:?}: component {k} is {}, not {}",
                    &c[..2],
                    g[k],
                    want[k]
                );
            }
        }
        assert!(
            got[xs.len()][0] == 0.0 && got[4 * xs.len()][0] == 1.0,
            "remap_measured: the ends of the first component are not 0 and 1"
        );
    }

    #[test]
    fn stain_remap_measured_stretches_each_component_over_its_range() {
        check_remap(LIB);
    }

    negative_control!(
        stain_remap_measured_stretches_each_component_over_its_range,
        "a second component stretched over the first's range is caught",
        expected = "remap_measured of",
        check_remap(&mutated(
            LIB,
            "range_norm(x.y, lo.y, hi.y, false",
            "range_norm(x.y, lo.x, hi.x, false"
        ))
    );
}
