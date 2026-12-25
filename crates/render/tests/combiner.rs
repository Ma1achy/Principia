//! The combiners and `None` as the identity of `combine` (TASK-M7-04; dd_colouring §3.5, §5 unit test 6;
//! colour_composition §4.1; render contract Part 4; R-77):
//! - REQ-COL-038: Replace-L leaves `(a, b_ab)` bit-stable; at the default `L_min = 0`, `L_max = 1` its L is `b`
//!   exactly; a non-default range maps `b = 0` and `b = 1` to `L_min` and `L_max` exactly; Multiply is `rgb·b` in
//!   linear space and preserves channel ratios. Each on the Rust mirror (`render::colour::combine`) and on the WGSL
//!   occupants on the GPU (`combiner_replace_l_*`);
//! - REQ-COL-009: under Replace-L the output's OKLab L is the brightness's, whatever the colour, and the colour gives
//!   the hue and chroma (`combiner_l_ownership_*`);
//! - REQ-COL-023: each of the four colour/brightness combinations, under Replace-L and Multiply, gives the truth
//!   table's result: on the mirror, in the generated `shade()`'s text, and drawn through the assembled stain on the
//!   GPU (`combiner_none_identity_*`).
//!
//! - Keep in gamut, Replace-L's option (`replace_l_chroma_*`): the criteria are at those tests.
//!
//! Every check takes its subject as an argument, and its negative control runs it on a wrong one (R-176).

use ledger::gen::prelude;
use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
use render::codegen;
use render::colour::combine::{self, Combiner, LRange, MID_GREY_L, WHITE};
use render::colour::space;
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

const COLOUR_SPACE: &str = include_str!("../shaders/wgsl/lib/colour_space.wgsl");
/// The combiners read only `inputs` and `input_count` of the stain's context; this is all of it the module defines,
/// so it needs no read side.
const CONTEXT: &str = "struct Ctx {\n    inputs: array<vec4<f32>, 8>,\n    input_count: u32,\n}\n";
const REPLACE_L: &str = include_str!("../shaders/wgsl/frag/combiner/replace_l.wgsl");
const MULTIPLY: &str = include_str!("../shaders/wgsl/frag/combiner/multiply.wgsl");

// ── The cases ────────────────────────────────────────────────────────────────────────────────────────────────────

/// The colours: every sRGB code of a 6-level lattice (0, 51, … 255 per channel), decoded to linear sRGB, so black,
/// white, the greys, the primaries and secondaries and the saturated edges of the cube.
fn colours() -> Vec<[f64; 3]> {
    let levels: Vec<f64> = (0..6)
        .map(|k| space::srgb_to_linear(f64::from(k * 51) / 255.0))
        .collect();
    let mut out = Vec::new();
    for &r in &levels {
        for &g in &levels {
            for &b in &levels {
                out.push([r, g, b]);
            }
        }
    }
    out
}

/// The brightnesses: both ends, values exact in binary and values that are not.
const BRIGHTNESSES: [f64; 10] = [0.0, 0.1, 0.25, 1.0 / 3.0, 0.5, 0.6, 0.75, 0.9, 0.999, 1.0];

/// Non-default lightness ranges.
const RANGES: [LRange; 4] = [
    LRange {
        l_min: 0.2,
        l_max: 0.8,
    },
    LRange {
        l_min: 0.1,
        l_max: 0.7,
    },
    LRange {
        l_min: 0.05,
        l_max: 0.95,
    },
    LRange {
        l_min: 0.35,
        l_max: 0.9,
    },
];

fn f32s(x: [f64; 3]) -> [f32; 3] {
    x.map(|c| c as f32)
}

fn wide(x: [f32; 3]) -> [f64; 3] {
    x.map(f64::from)
}

/// Replace-L's OKLab step, as a subject: `(range, lab, b) → lab`.
type Step<T> = fn(LRange, [T; 3], T) -> [T; 3];

// ── REQ-COL-038 on the mirror ────────────────────────────────────────────────────────────────────────────────────

/// `step` leaves `(a, b_ab)` bit for bit, in f32 and f64, at the default range and the others, for every colour's
/// OKLab and every brightness.
fn check_ab_bit_stable(step32: Step<f32>, step64: Step<f64>) {
    for range in [LRange::DEFAULT].iter().chain(&RANGES) {
        for rgb in colours() {
            let lab = space::linear_to_oklab(rgb);
            let lab32 = space::linear_to_oklab(f32s(rgb));
            for b in BRIGHTNESSES {
                let got = step64(*range, lab, b);
                assert!(
                    got[1].to_bits() == lab[1].to_bits() && got[2].to_bits() == lab[2].to_bits(),
                    "f64: (a, b_ab) not bit-stable: {lab:?} → {got:?} at b = {b}, {range:?}"
                );
                let got = step32(*range, lab32, b as f32);
                assert!(
                    got[1].to_bits() == lab32[1].to_bits()
                        && got[2].to_bits() == lab32[2].to_bits(),
                    "f32: (a, b_ab) not bit-stable: {lab32:?} → {got:?} at b = {b}, {range:?}"
                );
            }
        }
    }
}

#[test]
fn combiner_replace_l_keeps_a_and_b_bit_stable() {
    check_ab_bit_stable(combine::replace_l_lab, combine::replace_l_lab);
}

negative_control!(
    combiner_replace_l_keeps_a_and_b_bit_stable,
    "a step that rounds `a` must not be bit-stable",
    expected = "not bit-stable",
    check_ab_bit_stable(
        |range, lab, b| {
            let [l, ..] = combine::replace_l_lab(range, lab, b);
            [l, (f64::from(lab[1]) * (1.0 + 1e-7)) as f32, lab[2]]
        },
        |range, lab, b| {
            let [l, ..] = combine::replace_l_lab(range, lab, b);
            [l, f64::from(lab[1] as f32), lab[2]]
        }
    )
);

/// `range`'s lightness for every brightness, f32 and f64, against `want(b)`: exactly, bit for bit.
fn check_lightness(range: LRange, want: fn(LRange, f64) -> Option<f64>) {
    for b in BRIGHTNESSES {
        if let Some(w) = want(range, b) {
            let got = combine::replace_l_lab(range, [0.5, 0.1, -0.1], b)[0];
            assert!(
                got.to_bits() == w.to_bits(),
                "f64: L = {got} at b = {b}, {range:?}; want exactly {w}"
            );
            let got = combine::replace_l_lab(range, [0.5f32, 0.1, -0.1], b as f32)[0];
            assert!(
                got.to_bits() == (w as f32).to_bits(),
                "f32: L = {got} at b = {b}, {range:?}; want exactly {}",
                w as f32
            );
        }
    }
}

/// At the defaults, L is b.
fn l_is_b(_: LRange, b: f64) -> Option<f64> {
    Some(b)
}

/// The defaults are R-77's, and at them L is b, exactly, in the mirror and in the WGSL occupant's declared defaults.
fn check_default_l_is_b(range: LRange) {
    assert!(
        range.l_min == 0.0 && range.l_max == 1.0,
        "the default range is {range:?}, not L_min = 0, L_max = 1 (R-77)"
    );
    check_lightness(range, l_is_b);
}

#[test]
fn combiner_replace_l_default_l_is_b() {
    check_default_l_is_b(LRange::DEFAULT);
    check_default_l_is_b(LRange::default());
    let d = assemble::declaration(Kind::Combiner, &Occupant::Named("replace_l".into()))
        .unwrap_or_else(|e| panic!("{e}"));
    let declared = |name: &str| {
        d.uniforms
            .iter()
            .find(|u| u.name == name)
            .map(|u| u.default.clone())
            .unwrap_or_else(|| panic!("replace_l.wgsl declares no `{name}`"))
    };
    check_default_l_is_b(LRange {
        l_min: declared("l_min")[0],
        l_max: declared("l_max")[0],
    });
}

negative_control!(
    combiner_replace_l_default_l_is_b,
    "a default of L_max = 0.95 must miss L = b",
    expected = "not L_min = 0, L_max = 1",
    check_default_l_is_b(LRange {
        l_min: 0.0,
        l_max: 0.95
    })
);

/// `b = 0` gives L_min and `b = 1` gives L_max, exactly; between them L is `L_min + (L_max − L_min)·b` within the
/// rounding of its evaluation.
fn ends(range: LRange, b: f64) -> Option<f64> {
    match b {
        0.0 => Some(range.l_min),
        1.0 => Some(range.l_max),
        _ => None,
    }
}

fn check_range_ends(ranges: &[LRange], lightness: fn(LRange, f64) -> f64) {
    for &range in ranges {
        check_lightness(range, ends);
        for b in BRIGHTNESSES {
            let want = range.l_min + (range.l_max - range.l_min) * b;
            let got = lightness(range, b);
            assert!(
                (got - want).abs() <= 4.0 * f64::EPSILON,
                "L = {got} at b = {b}, {range:?}; the range form gives {want}"
            );
        }
    }
}

fn mirror_lightness(range: LRange, b: f64) -> f64 {
    combine::replace_l_lab(range, [0.5, 0.0, 0.0], b)[0]
}

#[test]
fn combiner_replace_l_range_maps_the_ends() {
    check_range_ends(&RANGES, mirror_lightness);
}

negative_control!(
    combiner_replace_l_range_maps_the_ends,
    "a lightness that ignores the range, L = b, must miss L_min + (L_max − L_min)·b",
    expected = "the range form gives",
    check_range_ends(&RANGES, |_, b| b)
);

/// `multiply` keeps each pair of channels' ratio, within the products' rounding, keeps a zero channel zero, and is
/// `rgb·b` channel by channel: f64 within its rounding, f32 bit for bit.
fn check_ratios(multiply64: fn([f64; 3], f64) -> [f64; 3]) {
    for rgb in colours() {
        for b in BRIGHTNESSES.into_iter().filter(|&b| b > 0.0) {
            let out = multiply64(rgb, b);
            for i in 0..3 {
                for j in 0..3 {
                    if rgb[j] > 0.0 {
                        let (want, got) = (rgb[i] / rgb[j], out[i] / out[j]);
                        assert!(
                            (got - want).abs() <= 4.0 * f64::EPSILON * want,
                            "channel ratio {i}/{j} of {rgb:?} is {want}, after ·{b} {got}"
                        );
                    } else {
                        assert!(
                            out[j] == 0.0,
                            "channel {j} of {rgb:?} is 0, after ·{b} {}",
                            out[j]
                        );
                    }
                }
            }
        }
    }
    for rgb in colours() {
        for b in BRIGHTNESSES.into_iter().filter(|&b| b > 0.0) {
            let out = multiply64(rgb, b);
            for i in 0..3 {
                assert!(
                    (out[i] - rgb[i] * b).abs() <= f64::EPSILON * rgb[i] * b,
                    "{rgb:?}·{b} = {out:?} is not rgb·b in linear space"
                );
            }
            let out32 = combine::multiply(f32s(rgb), b as f32);
            let want32 = f32s(rgb).map(|c| c * b as f32);
            assert!(
                out32.map(f32::to_bits) == want32.map(f32::to_bits),
                "f32: {rgb:?}·{b} = {out32:?}, want {want32:?}"
            );
        }
    }
}

#[test]
fn combiner_replace_l_multiply_preserves_channel_ratios() {
    check_ratios(combine::multiply);
}

negative_control!(
    combiner_replace_l_multiply_preserves_channel_ratios,
    "Multiply in encoded sRGB rather than linear space must break the channel ratios",
    expected = "channel ratio",
    check_ratios(|rgb, b| rgb.map(|c| space::srgb_to_linear(space::linear_to_srgb(c) * b)))
);

// ── REQ-COL-038 on the GPU: the WGSL occupants ───────────────────────────────────────────────────────────────────

/// The test entry appended to the prelude, `colour_space.wgsl` and one combiner file: pixel `i` takes case `i` (the
/// padding pixels repeat the last), eight words: the operation, a colour's three f32 words, `b`, and `L`. Operation 1
/// is Replace-L's OKLab step on the colour as OKLab; 2 the file's `combine` over the colour and `b` as two inputs, `b`
/// in each lane as a value read as grey; 3 the table's composition written here:
/// linear sRGB → OKLab, L ← `L`, → linear sRGB, through the shared library. The combiner's uniforms are a struct at
/// group 1, as the assembler gives a node's.
const ENTRY: &str = r"
struct CombinerUniforms {
    l_min: f32,
    l_max: f32,
    keep_in_gamut: u32,
}
@group(1) @binding(0) var<uniform> uniforms: CombinerUniforms;
@group(2) @binding(0) var<storage, read> cases: array<u32>;

const CASE_WIDTH: u32 = 256u;

@fragment
fn t_combiner(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let i = min(u32(pos.y) * CASE_WIDTH + u32(pos.x), arrayLength(&cases) / 8u - 1u) * 8u;
    let x = bitcast<vec3<f32>>(vec3<u32>(cases[i + 1u], cases[i + 2u], cases[i + 3u]));
    let b = bitcast<f32>(cases[i + 4u]);
    let l = bitcast<f32>(cases[i + 5u]);
    var r = vec3<f32>(0.0);
    switch cases[i] {
        case 1u: { r = OPERATION_STEP; }
        case 2u: {
            var ctx: Ctx;
            ctx.inputs[0] = vec4<f32>(x, 0.0);
            ctx.inputs[1] = vec4<f32>(b, b, b, 0.0);
            ctx.input_count = 2u;
            r = combine(ctx);
        }
        case 3u: { r = oklab_to_linear(vec3<f32>(l, linear_to_oklab(x).yz)); }
        default: {}
    }
    return vec4<u32>(bitcast<vec3<u32>>(r), 0u);
}
";

const CASE_WIDTH: usize = 256;
const STEP: u32 = 1;
const COMBINE: u32 = 2;
const COMPOSITION: u32 = 3;

/// A combiner file under test, and what the entry's operation 1 calls.
#[derive(Clone, Copy)]
struct File<'a> {
    text: &'a str,
    step: &'a str,
}

const REPLACE_L_FILE: File<'static> = File {
    text: REPLACE_L,
    step: "replace_l_lab(x, b)",
};

const MULTIPLY_FILE: File<'static> = File {
    text: MULTIPLY,
    step: "x",
};

/// Each `(op, colour, b, L)` evaluated on the GPU after the prelude, `colour_space.wgsl` and `file`, the combiner's
/// uniforms `range`: one draw, a pixel per case.
fn run(file: File, range: LRange, cases: &[(u32, [f32; 3], f32, f32)]) -> Vec<[f32; 3]> {
    run_at(file, range, false, cases)
}

/// [`run`] with keep in gamut `keep`.
fn run_at(
    file: File,
    range: LRange,
    keep: bool,
    cases: &[(u32, [f32; 3], f32, f32)],
) -> Vec<[f32; 3]> {
    let gpu = GpuHarness::new().expect("a GPU device");
    let module = format!(
        "{}\n{COLOUR_SPACE}\n{CONTEXT}\n{}\n{}",
        prelude::wgsl(Tier::FULL),
        file.text,
        ENTRY.replace("OPERATION_STEP", file.step)
    );
    let words: Vec<u32> = cases
        .iter()
        .flat_map(|&(op, x, b, l)| {
            [
                op,
                x[0].to_bits(),
                x[1].to_bits(),
                x[2].to_bits(),
                b.to_bits(),
                l.to_bits(),
                0,
                0,
            ]
        })
        .collect();
    let uniforms = [
        (range.l_min as f32).to_bits(),
        (range.l_max as f32).to_bits(),
        u32::from(keep),
        0,
    ];
    let width = cases.len().min(CASE_WIDTH);
    let rows = cases.len().div_ceil(CASE_WIDTH);
    let kernel = gpu
        .fragment(
            &module,
            "t_combiner",
            &[&[], &[BindingKind::Uniform], &[BindingKind::Storage]],
            width as u32,
            rows as u32,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let pixels = kernel
        .draw(&[&[], &[&uniforms], &[&words]])
        .unwrap_or_else(|e| panic!("{e}"));
    pixels[..cases.len()]
        .iter()
        .map(|p| [p[0], p[1], p[2]].map(f32::from_bits))
        .collect()
}

/// Every colour's f32 OKLab (the mirror's) with every brightness, as `op` cases.
fn lab_cases(op: u32) -> Vec<(u32, [f32; 3], f32, f32)> {
    let mut out = Vec::new();
    for rgb in colours() {
        let lab = space::linear_to_oklab(f32s(rgb));
        for b in BRIGHTNESSES {
            out.push((op, lab, b as f32, 0.0));
        }
    }
    out
}

/// The WGSL step, `file`'s, at the default range and each other: `(a, b_ab)` bit for bit as given; L the mirror's f32
/// lightness bit for bit at the defaults (so `b`) and at the ends (so L_min, L_max). Between the ends of another range
/// WGSL lets the compiler fuse `L_min·(1 − b) + L_max·b` into a fused multiply-add, which skips one product's rounding:
/// the two evaluations share `1 − b`'s rounding and differ by at most the product's and the sum's, each within
/// `ε·(|L_min| + |L_max|)`, so `2ε·(|L_min| + |L_max|)`.
fn check_gpu_step(file: File) {
    let cases = lab_cases(STEP);
    for range in [LRange::DEFAULT].iter().chain(&RANGES) {
        let got = run(file, *range, &cases);
        for ((_, lab, b, _), g) in cases.iter().zip(&got) {
            assert!(
                g[1].to_bits() == lab[1].to_bits() && g[2].to_bits() == lab[2].to_bits(),
                "GPU: (a, b_ab) not bit-stable: {lab:?} → {g:?} at b = {b}, {range:?}"
            );
            let want = range.lightness(*b);
            let exact = *range == LRange::DEFAULT || *b == 0.0 || *b == 1.0;
            let bound = if exact {
                0.0
            } else {
                2.0 * f64::from(f32::EPSILON) * (range.l_min.abs() + range.l_max.abs())
            };
            assert!(
                (f64::from(g[0]) - f64::from(want)).abs() <= bound,
                "GPU: L = {} at b = {b}, {range:?}; the mirror's is {want}, within {bound}",
                g[0]
            );
        }
    }
}

#[test]
fn combiner_replace_l_wgsl_step() {
    check_gpu_step(REPLACE_L_FILE);
}

negative_control!(
    combiner_replace_l_wgsl_step,
    "a WGSL step that recomputes `a` through the polar form must not be bit-stable",
    expected = "not bit-stable",
    check_gpu_step(File {
        text: REPLACE_L,
        step: "oklch_to_oklab(oklab_to_oklch(replace_l_lab(x, b)))",
    })
);

/// The WGSL `combine`, `file`'s, at `range`, on every colour and brightness, against `compare`: a value outright, bit
/// for bit; or the composition the entry writes through the shared library, linear sRGB → OKLab, L ← the lightness the
/// GPU's own step gives for `b` (checked against the mirror by `combiner_replace_l_wgsl_step`), → linear sRGB, within
/// [`TOL_F32`] in OKLab ([`near_in_oklab`]: the compiler may order the two evaluations differently).
fn check_gpu_combine(file: File, range: LRange, compare: fn([f32; 3], f32) -> Expected) {
    let mut cases = Vec::new();
    for rgb in colours() {
        for b in BRIGHTNESSES {
            cases.push((COMBINE, f32s(rgb), b as f32, 0.0));
        }
    }
    let got = run(file, range, &cases);
    let expected: Vec<Expected> = cases.iter().map(|&(_, x, b, _)| compare(x, b)).collect();
    let composed = if expected.iter().any(|e| matches!(e, Expected::Composition)) {
        let steps: Vec<_> = cases
            .iter()
            .map(|&(_, _, b, _)| (STEP, [0.0; 3], b, 0.0))
            .collect();
        let lightness = run(file, range, &steps);
        let reference: Vec<_> = cases
            .iter()
            .zip(&lightness)
            .map(|(&(_, x, b, _), l)| (COMPOSITION, x, b, l[0]))
            .collect();
        run(file, range, &reference)
    } else {
        Vec::new()
    };
    for (k, ((_, x, b, _), g)) in cases.iter().zip(&got).enumerate() {
        let ok = match expected[k] {
            Expected::Composition => near_in_oklab(*g, composed[k]),
            Expected::Value(v) => g.map(f32::to_bits) == v.map(f32::to_bits),
        };
        assert!(
            ok,
            "GPU combine({x:?}, {b}) = {g:?}; want {:?} ({range:?})",
            match expected[k] {
                Expected::Composition => composed[k],
                Expected::Value(v) => v,
            }
        );
    }
}

#[cfg(feature = "controls")]
/// `text` with `old` replaced by `new`, which it must hold: a control's edit that matched nothing is no control.
fn replaced(text: &str, old: &str, new: &str) -> String {
    assert!(text.contains(old), "the file does not hold `{old}`");
    text.replace(old, new)
}

/// What the GPU's `combine` must give: the composition, or a value.
enum Expected {
    Composition,
    Value([f32; 3]),
}

fn replace_l_expected(_: [f32; 3], _: f32) -> Expected {
    Expected::Composition
}

fn multiply_expected(x: [f32; 3], b: f32) -> Expected {
    Expected::Value(combine::multiply(x, b))
}

#[test]
fn combiner_replace_l_wgsl_converts_sets_l_and_converts_back() {
    for range in [LRange::DEFAULT].iter().chain(&RANGES) {
        check_gpu_combine(REPLACE_L_FILE, *range, replace_l_expected);
    }
}

negative_control!(
    combiner_replace_l_wgsl_converts_sets_l_and_converts_back,
    "Replace-L that keeps the colour's own L must miss the composition at L = b",
    expected = "GPU combine",
    check_gpu_combine(
        File {
            text: &replaced(
                REPLACE_L,
                "    return oklab_to_linear(lab);",
                "    return rgb;",
            ),
            step: "replace_l_lab(x, b)",
        },
        LRange::DEFAULT,
        replace_l_expected
    )
);

#[test]
fn combiner_replace_l_wgsl_multiply_is_rgb_times_b() {
    check_gpu_combine(MULTIPLY_FILE, LRange::DEFAULT, multiply_expected);
}

negative_control!(
    combiner_replace_l_wgsl_multiply_is_rgb_times_b,
    "Multiply in encoded sRGB must miss rgb·b",
    expected = "GPU combine",
    check_gpu_combine(
        File {
            text: "fn combine(ctx: Ctx) -> vec3<f32> { return srgb_to_linear(linear_to_srgb(ctx.inputs[0].xyz) * ctx.inputs[1].x); }",
            step: "x",
        },
        LRange::DEFAULT,
        multiply_expected
    )
);

// ── REQ-COL-009: L-ownership ─────────────────────────────────────────────────────────────────────────────────────

/// The bound on OKLab recovered from a combiner's linear output through the forward map. Ottosson's published
/// matrices (dd_colouring §3.1) are inverses of each other only to their ten decimals, so the f64 round trip is off
/// by their residue, not by f64 rounding: white maps to `b_ab = 3.73·10⁻⁸`. Across an in-gamut output the residue
/// stays below `10⁻⁷`, five orders below an 8-bit display step (`1/255`).
const TOL_LAB: f64 = 1e-7;

/// A Replace-L, as a subject: `(range, colour, b)` to the OKLab colour it gives and that colour as linear sRGB.
type ReplaceL = fn(LRange, [f64; 3], f64) -> ([f64; 3], [f64; 3]);

/// Under `replace_l`, for every colour, brightness and range: the OKLab colour it gives has L = the brightness's
/// lightness and the colour's `(a, b_ab)`, bit for bit, and the output is that OKLab colour as linear sRGB, bit for
/// bit, so its L is the brightness's whatever the colour. Where the output is in gamut, what the display shows
/// unclamped, its OKLab recovered through the forward map is within [`TOL_LAB`] of it. (Out of gamut the display
/// stage's clamp replaces it, and near L = 0 the cube root magnifies the matrices' residue.)
fn check_l_ownership(replace_l: ReplaceL) {
    for range in [LRange::DEFAULT].iter().chain(&RANGES) {
        for b in BRIGHTNESSES {
            let l = range.lightness(b);
            for rgb in colours() {
                let c = space::linear_to_oklab(rgb);
                let (lab, out) = replace_l(*range, rgb, b);
                assert!(
                    lab[0].to_bits() == l.to_bits(),
                    "L = {} for colour {rgb:?} at b = {b}, {range:?}; brightness owns L = {l}",
                    lab[0]
                );
                assert!(
                    lab[1].to_bits() == c[1].to_bits() && lab[2].to_bits() == c[2].to_bits(),
                    "(a, b_ab) = {:?} for colour {rgb:?}, whose own are {:?}",
                    &lab[1..],
                    &c[1..]
                );
                let want = space::oklab_to_linear(lab);
                assert!(
                    out.map(f64::to_bits) == want.map(f64::to_bits),
                    "the output {out:?} is not its OKLab {lab:?} as linear sRGB, {want:?}"
                );
                if out.iter().all(|x| (0.0..=1.0).contains(x)) {
                    let back = space::linear_to_oklab(out);
                    assert!(
                        (back[0] - l).abs() <= TOL_LAB,
                        "the output's L is {} for colour {rgb:?} at b = {b}, {range:?}; brightness owns L = {l}",
                        back[0]
                    );
                }
            }
        }
    }
}

fn mirror_replace_l(range: LRange, rgb: [f64; 3], b: f64) -> ([f64; 3], [f64; 3]) {
    (
        combine::replace_l_oklab(range, rgb, b),
        combine::replace_l(range, rgb, b),
    )
}

#[test]
fn combiner_l_ownership_brightness_owns_l() {
    check_l_ownership(mirror_replace_l);
}

negative_control!(
    combiner_l_ownership_brightness_owns_l,
    "a lightness blended half from the colour's own L must not be owned by the brightness",
    expected = "brightness owns L",
    check_l_ownership(|range, rgb, b| {
        let own = space::linear_to_oklab(rgb)[0];
        let mut lab = combine::replace_l_oklab(range, rgb, b);
        lab[0] = 0.5 * (lab[0] + own);
        (lab, space::oklab_to_linear(lab))
    })
);

/// The same through `combine` with both slots bound: whatever the colour occupant gives, L is the brightness's.
#[test]
fn combiner_l_ownership_through_combine() {
    check_l_ownership(|range, rgb, b| {
        (
            combine::replace_l_oklab(range, rgb, b),
            combine::combine(Combiner::ReplaceL(range), Some(rgb), Some(b)),
        )
    });
}

negative_control!(
    combiner_l_ownership_through_combine,
    "Multiply through combine keeps the colour's own L structure and scales its chroma, so the brightness does not \
     own L nor the colour the hue and chroma",
    expected = "for colour",
    check_l_ownership(|_, rgb, b| {
        let out = combine::combine(Combiner::Multiply, Some(rgb), Some(b));
        (space::linear_to_oklab(out), out)
    })
);

// ── REQ-COL-023: None is the identity of combine ─────────────────────────────────────────────────────────────────

/// One row of the table under `combiner`: the colour and brightness, each present or None, and the result `combine`
/// gives as linear sRGB.
type Combine = fn(Combiner, Option<[f64; 3]>, Option<f64>) -> [f64; 3];

/// Each combination under Replace-L (default range and another) and Multiply, against colour_composition §4.1, bit
/// for bit: C + B → `OKLab(L = B, Cₐ, C_b)` as linear sRGB / `C · B`; C + None → C; None + B → white's OKLab with
/// L = B / `white · B`; None + None → `OKLab(0.6, 0, 0)` under both. White's OKLab is the table's `(·, 0, 0)` within
/// [`TOL_LAB`], the published matrices' residue.
fn check_truth_table(combine: Combine) {
    let mid_grey = space::oklab_to_linear([MID_GREY_L, 0.0, 0.0]);
    let white = space::linear_to_oklab(WHITE);
    assert!(
        white[1].abs() <= TOL_LAB && white[2].abs() <= TOL_LAB,
        "white's OKLab is {white:?}, not (1, 0, 0)"
    );
    let combiners = [
        Combiner::ReplaceL(LRange::DEFAULT),
        Combiner::ReplaceL(RANGES[0]),
        Combiner::Multiply,
    ];
    let same = |got: [f64; 3], want: [f64; 3]| got.map(f64::to_bits) == want.map(f64::to_bits);
    for combiner in combiners {
        let none = combine(combiner, None, None);
        assert!(
            same(none, mid_grey),
            "{combiner:?}: None + None = {none:?}; the table gives the mid-grey {mid_grey:?}"
        );
        for rgb in colours() {
            let got = combine(combiner, Some(rgb), None);
            assert!(
                same(got, rgb),
                "{combiner:?}: C + None = {got:?}; the table gives C = {rgb:?}"
            );
        }
        for b in BRIGHTNESSES {
            let grey = combine(combiner, None, Some(b));
            let want = match combiner {
                Combiner::ReplaceL(range) => {
                    space::oklab_to_linear([range.lightness(b), white[1], white[2]])
                }
                Combiner::Multiply => WHITE.map(|w| w * b),
            };
            assert!(
                same(grey, want),
                "{combiner:?}: None + {b} = {grey:?}; the table gives the greyscale {want:?}"
            );
            for rgb in colours() {
                let got = combine(combiner, Some(rgb), Some(b));
                let want = match combiner {
                    Combiner::ReplaceL(range) => {
                        let c = space::linear_to_oklab(rgb);
                        space::oklab_to_linear([range.lightness(b), c[1], c[2]])
                    }
                    Combiner::Multiply => rgb.map(|c| c * b),
                };
                assert!(
                    same(got, want),
                    "{combiner:?}: {rgb:?} + {b} = {got:?}; the table gives {want:?}"
                );
            }
        }
    }
}

#[test]
fn combiner_none_identity_truth_table() {
    check_truth_table(combine::combine);
}

negative_control!(
    combiner_none_identity_truth_table,
    "a combine that gives black for colour None and brightness None must miss the mid-grey",
    expected = "the table gives the mid-grey",
    check_truth_table(|k, c, b| match (c, b) {
        (None, None) => [0.0; 3],
        _ => combine::combine(k, c, b),
    })
);

/// `statement` for each combination: the combiner on both; the colour as it is; the combiner on white; the mid-grey.
fn check_statements(statement: fn(&str, bool, bool) -> String) {
    let want = [
        (true, true, "var out = n3_combine(rgb, b);"),
        (true, false, "var out = rgb;"),
        (false, true, "var out = n3_combine(vec3<f32>(1.0), b);"),
        (false, false, "var out = ramp_grey(0.6);"),
    ];
    for (colour, brightness, w) in want {
        let got = statement("n3_combine", colour, brightness);
        assert!(
            got.starts_with(w),
            "colour {colour}, brightness {brightness}: `{got}`, want `{w}`"
        );
    }
}

#[test]
fn combiner_none_identity_shade_statement() {
    check_statements(codegen::combine::statement);
}

negative_control!(
    combiner_none_identity_shade_statement,
    "a statement that calls the combiner with a None brightness as 0 must miss `rgb`",
    expected = "want `var out = rgb;`",
    check_statements(|c, colour, brightness| match (colour, brightness) {
        (true, false) => format!("var out = {c}(rgb, 0.0);"),
        _ => codegen::combine::statement(c, colour, brightness),
    })
);

// ── REQ-COL-023 on the GPU: the assembled stain ──────────────────────────────────────────────────────────────────

/// A source of nothing: the colour and brightness below read their uniforms, and a wired source makes them live.
const SOURCE: &str = "fn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }";

/// A colour of its uniforms.
const COLOUR: &str =
    "// @uniform c0: f32 = 0.0\n// @uniform c1: f32 = 0.0\n// @uniform c2: f32 = 0.0\n\
fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(uniforms.c0, uniforms.c1, uniforms.c2); }";

/// A brightness of its uniform.
const BRIGHTNESS: &str =
    "// @uniform v: f32 = 0.0\nfn value(ctx: Ctx) -> f32 { return uniforms.v; }";

/// The entry appended to the assembled stain: pixel 0 is `shade()`'s colour; pixel 1 is the table's result for the
/// same colour and brightness, from the storage words (row, C, B, L), written here through the shared library: row 0
/// C + B under Replace-L, linear → OKLab, L ← L, → linear; row 1 C + B under Multiply, C · B; row 2 C + None, C; row
/// 4 None + B under either combiner, a value being a grey, white · B: with one input Replace-L returns it as it is.
/// Row 5, None + None, is checked in OKLab instead ([`MID_GREY_ROW`]).
const TABLE_ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> table: array<u32>;

@fragment
fn t_table(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    var ctx: Ctx;
    ctx.frag_xy = pos.xy;
    var rgb = shade(ctx);
    if u32(pos.x) == 1u {
        let c = bitcast<vec3<f32>>(vec3<u32>(table[1], table[2], table[3]));
        let b = bitcast<f32>(table[4]);
        let l = bitcast<f32>(table[5]);
        let white = vec3<f32>(1.0);
        switch table[0] {
            case 0u: { rgb = oklab_to_linear(vec3<f32>(l, linear_to_oklab(c).yz)); }
            case 1u: { rgb = c * b; }
            case 2u: { rgb = c; }
            case 4u: { rgb = white * b; }
            default: {}
        }
    }
    return vec4<u32>(bitcast<vec3<u32>>(rgb), 0u);
}
";

/// The stain source → colour, brightness → `combiner` → OUT, the colour and brightness each live or None.
fn table_stain(combiner: &str, colour: bool, brightness: bool) -> Stain {
    let custom = |live: bool, text: &str| {
        if live {
            Occupant::Custom(text.to_owned())
        } else {
            Occupant::None
        }
    };
    Stain::new(vec![
        Node {
            kind: Kind::Source,
            occupant: Occupant::Custom(SOURCE.into()),
            inputs: vec![],
        },
        Node {
            kind: Kind::Map,
            occupant: custom(colour, COLOUR),
            inputs: vec![Some(0)],
        },
        Node {
            kind: Kind::Map,
            occupant: custom(brightness, BRIGHTNESS),
            inputs: vec![Some(0)],
        },
        Node {
            kind: Kind::Combiner,
            occupant: Occupant::Named(combiner.into()),
            inputs: vec![Some(1), Some(2)],
        },
        Node {
            kind: Kind::Out,
            occupant: Occupant::None,
            inputs: vec![Some(3)],
        },
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The table's row None + None, the flat mid-grey. Its `ramp_grey(0.6)` is a constant expression, which the shader
/// compiler may evaluate in another order than a reference written here (the two differed by an ulp on Metal), so the
/// row is checked as OKLab: the GPU's f32 colour, through the f64 forward map, within [`TOL_F32`] of `(0.6, 0, 0)`.
const MID_GREY_ROW: u32 = 5;

/// The bound on an f32 GPU colour's OKLab against the table's: a few f32 ε (`1.19·10⁻⁷`) of the GPU's evaluation
/// (`tests/oklab_transcription.rs` bounds it per map) plus the matrices' residue within [`TOL_LAB`].
const TOL_F32: f64 = 1e-6;

/// Whether two f32 GPU colours, through the f64 forward map, are within [`TOL_F32`] of each other in OKLab: two
/// evaluations of one expression, which the shader compiler may order differently.
fn near_in_oklab(got: [f32; 3], want: [f32; 3]) -> bool {
    let (g, w) = (
        space::linear_to_oklab(wide(got)),
        space::linear_to_oklab(wide(want)),
    );
    (0..3).all(|k| (g[k] - w[k]).abs() <= TOL_F32)
}

/// The table's row for a combination under `combiner`.
fn row(combiner: Combiner, colour: bool, brightness: bool) -> u32 {
    match (combiner, colour, brightness) {
        (Combiner::ReplaceL(_), true, true) => 0,
        (Combiner::Multiply, true, true) => 1,
        (_, true, false) => 2,
        (_, false, true) => 4,
        (_, false, false) => 5,
    }
}

/// Each combination under Replace-L at its default range and under Multiply, drawn: the assembled `shade()`
/// (`combiner_id` the built-in it names) gives the table's result, for a spread of colours and brightnesses: bit for
/// bit where the result is exact arithmetic (`C · B`, `C`, `white · B`), and where it goes through OKLab within
/// [`TOL_F32`] of the reference in OKLab ([`near_in_oklab`]). At the default range L is `b` exactly on the GPU (`combiner_replace_l_wgsl_step`), so the table's L
/// is the storage's `b`.
fn check_gpu_table(combiner_id: fn(Combiner) -> &'static str) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let palette: Vec<[f32; 3]> = colours().into_iter().step_by(23).map(f32s).collect();
    for combiner in [Combiner::ReplaceL(LRange::DEFAULT), Combiner::Multiply] {
        for (colour, brightness) in [(true, true), (true, false), (false, true), (false, false)] {
            let stain = table_stain(combiner_id(combiner), colour, brightness);
            let fragment = assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
            let source = fragment.source.clone() + TABLE_ENTRY;
            let mut group0 = vec![BindingKind::Uniform];
            group0.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
            let kernel = gpu
                .fragment(
                    &source,
                    "t_table",
                    &[&group0, &[], &[BindingKind::Storage]],
                    2,
                    1,
                )
                .unwrap_or_else(|e| panic!("{e}"));
            for &c in &palette {
                for b in BRIGHTNESSES.map(|b| b as f32) {
                    let range = match combiner {
                        Combiner::ReplaceL(r) => r,
                        Combiner::Multiply => LRange::DEFAULT,
                    };
                    // Each block by its first uniform's name: the canonical form renumbers the nodes.
                    let blocks: Vec<[u32; 4]> = fragment
                        .uniforms
                        .iter()
                        .map(|u| match u.uniforms[0].name.as_str() {
                            "c0" => [c[0].to_bits(), c[1].to_bits(), c[2].to_bits(), 0],
                            "v" => [b.to_bits(), 0, 0, 0],
                            "l_min" => [
                                (range.l_min as f32).to_bits(),
                                (range.l_max as f32).to_bits(),
                                0,
                                0,
                            ],
                            other => panic!("no block has a first uniform `{other}`"),
                        })
                        .collect();
                    let prelude_words = prelude::uniform_words(0);
                    let mut g0: Vec<&[u32]> = vec![&prelude_words];
                    g0.extend(blocks.iter().map(|w| &w[..]));
                    let words = [
                        row(combiner, colour, brightness),
                        c[0].to_bits(),
                        c[1].to_bits(),
                        c[2].to_bits(),
                        b.to_bits(),
                        range.lightness(b).to_bits(),
                    ];
                    let px = kernel
                        .draw(&[&g0, &[], &[&words]])
                        .unwrap_or_else(|e| panic!("{e}"));
                    let (got, want) = (&px[0][..3], &px[1][..3]);
                    let shown = wide([got[0], got[1], got[2]].map(f32::from_bits));
                    if row(combiner, colour, brightness) == MID_GREY_ROW {
                        let lab = space::linear_to_oklab(shown);
                        assert!(
                            (lab[0] - MID_GREY_L).abs() <= TOL_F32
                                && lab[1].abs() <= TOL_F32
                                && lab[2].abs() <= TOL_F32,
                            "{combiner:?}, colour None, brightness None: shade() is OKLab {lab:?}; the table gives \
                             (0.6, 0, 0)"
                        );
                        continue;
                    }
                    let exact = matches!(row(combiner, colour, brightness), 1 | 2 | 4);
                    let to_f32 = |w: &[u32]| [w[0], w[1], w[2]].map(f32::from_bits);
                    assert!(
                        if exact {
                            got == want
                        } else {
                            near_in_oklab(to_f32(got), to_f32(want))
                        },
                        "{combiner:?}, colour {}, brightness {}: shade() = {:?}; the table gives {:?}",
                        if colour { format!("{c:?}") } else { "None".into() },
                        if brightness { format!("{b}") } else { "None".into() },
                        wide([got[0], got[1], got[2]].map(f32::from_bits)),
                        wide([want[0], want[1], want[2]].map(f32::from_bits)),
                    );
                }
            }
        }
    }
}

#[test]
fn combiner_none_identity_on_the_gpu() {
    check_gpu_table(Combiner::id);
}

negative_control!(
    combiner_none_identity_on_the_gpu,
    "the pass-through combiner in place of Replace-L and Multiply must miss the table",
    expected = "the table gives",
    check_gpu_table(|_| "pass_through")
);

mod combiner_truth_table {
    use std::path::Path;

    use ledger::gen::prelude;
    use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
    use render::colour::combine::{self, Combiner, LRange};
    use render::colour::space;
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── The reference OKLab, Ottosson's listing ────────────────────────────────────────────────────────────────────

    type Mat3 = [[f64; 3]; 3];

    const O_M1: Mat3 = [
        [0.4122214708, 0.5363325363, 0.0514459929],
        [0.2119034982, 0.6806995451, 0.1073969566],
        [0.0883024619, 0.2817188376, 0.6299787005],
    ];
    const O_M2: Mat3 = [
        [0.2104542553, 0.7936177850, -0.0040720468],
        [1.9779984951, -2.4285922050, 0.4505937099],
        [0.0259040371, 0.7827717662, -0.8086757660],
    ];
    const O_M2_INV: Mat3 = [
        [1.0, 0.3963377774, 0.2158037573],
        [1.0, -0.1055613458, -0.0638541728],
        [1.0, -0.0894841775, -1.2914855480],
    ];
    const O_M1_INV: Mat3 = [
        [4.0767416621, -3.3077115913, 0.2309699292],
        [-1.2684380046, 2.6097574011, -0.3413193965],
        [-0.0041960863, -0.7034186147, 1.7076147010],
    ];

    fn mul(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
        m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    /// Ottosson's `linear_srgb_to_oklab`, f64.
    fn ref_lab(rgb: [f64; 3]) -> [f64; 3] {
        mul(&O_M2, mul(&O_M1, rgb).map(f64::cbrt))
    }

    /// Ottosson's `oklab_to_linear_srgb`, f64.
    fn ref_rgb(lab: [f64; 3]) -> [f64; 3] {
        mul(&O_M1_INV, mul(&O_M2_INV, lab).map(|x| x * x * x))
    }

    fn wide(x: [f32; 3]) -> [f64; 3] {
        x.map(f64::from)
    }

    fn narrow(x: [f64; 3]) -> [f32; 3] {
        x.map(|c| c as f32)
    }

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    /// the requirement's round-trip tolerance, read from the gate's configuration, with its requirement checked.
    fn tolerance() -> f64 {
        let config = validation::gate::config(root(), "oklab-roundtrip")
            .expect("the oklab-roundtrip gate config");
        assert_eq!(config.threshold.requirement, "REQ-COL-049");
        config.threshold.value
    }

    fn near(got: [f64; 3], want: [f64; 3], tol: f64) -> bool {
        (0..3).all(|k| (got[k] - want[k]).abs() <= tol)
    }

    // ── Inputs ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Linear-sRGB colours across the gamut: the primaries and secondaries, greys from black to white, dark and light
    /// tints, and a 5³ lattice of the cube's interior.
    fn colours() -> Vec<[f64; 3]> {
        let mut out = vec![
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
            [0.05, 0.05, 0.05],
            [0.5, 0.5, 0.5],
            [1.0, 1.0, 1.0],
            [0.02, 0.0, 0.04],
            [0.9, 0.95, 0.8],
        ];
        let steps = [0.1, 0.3, 0.5, 0.7, 0.9];
        for r in steps {
            for g in steps {
                for b in steps {
                    out.push([r, g, b]);
                }
            }
        }
        out
    }

    /// Brightnesses: both ends, values exact in binary and values that are not.
    const BS: [f64; 11] = [
        0.0,
        0.1,
        0.2,
        0.25,
        1.0 / 3.0,
        0.5,
        0.6,
        0.7,
        0.875,
        0.99,
        1.0,
    ];

    /// Non-default Replace-L ranges (the range form is the general case).
    const RANGES: [LRange; 3] = [
        LRange {
            l_min: 0.2,
            l_max: 0.9,
        },
        LRange {
            l_min: 0.35,
            l_max: 0.65,
        },
        LRange {
            l_min: 0.1,
            l_max: 0.4,
        },
    ];

    // ── Replace-L and Multiply (dd_colouring §3.5, unit test 6) ───────────────────────────────────────

    /// the defaults are L_min = 0 and L_max = 1, for the range `subject` gives as the default.
    fn check_defaults(subject: LRange) {
        assert!(
            subject
                == LRange {
                    l_min: 0.0,
                    l_max: 1.0
                },
            "Replace-L's default range is {subject:?}; the requirement gives L_min = 0, L_max = 1"
        );
    }

    #[test]
    fn combiner_replace_l_defaults_are_zero_and_one() {
        check_defaults(LRange::default());
        check_defaults(LRange::DEFAULT);
    }

    negative_control!(
        combiner_replace_l_defaults_are_zero_and_one,
        "a non-default range is not the requirement's default",
        expected = "the requirement gives",
        check_defaults(RANGES[0])
    );

    /// Replace-L's OKLab output: `(colour, b) → OKLab` in f64 and in f32.
    type Lab64 = fn(LRange, [f64; 3], f64) -> [f64; 3];
    type Lab32 = fn(LRange, [f32; 3], f32) -> [f32; 3];

    /// (a, b_ab) bit-stable: the OKLab Replace-L produces has the colour's own (a, b_ab), bit for bit, in f64 and f32,
    /// at the default and at non-default ranges.
    fn check_ab_bit_stable(f64_step: Lab64, f32_step: Lab32) {
        for range in std::iter::once(LRange::DEFAULT).chain(RANGES) {
            for rgb in colours() {
                let lab = space::linear_to_oklab(rgb);
                let lab32 = space::linear_to_oklab(narrow(rgb));
                for b in BS {
                    let out = f64_step(range, rgb, b);
                    let out32 = f32_step(range, narrow(rgb), b as f32);
                    assert!(
                        out[1].to_bits() == lab[1].to_bits()
                            && out[2].to_bits() == lab[2].to_bits(),
                        "a/b not bit-stable (f64): {rgb:?} b={b} {range:?}: {out:?} vs {lab:?}"
                    );
                    assert!(
                        out32[1].to_bits() == lab32[1].to_bits()
                            && out32[2].to_bits() == lab32[2].to_bits(),
                        "a/b not bit-stable (f32): {rgb:?} b={b} {range:?}: {out32:?} vs {lab32:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn combiner_replace_l_ab_bit_stable() {
        check_ab_bit_stable(combine::replace_l_oklab, combine::replace_l_oklab);
    }

    negative_control!(
        combiner_replace_l_ab_bit_stable,
        "OKLab read back from Replace-L's RGB output is not bit-stable in (a, b_ab)",
        expected = "not bit-stable",
        check_ab_bit_stable(
            |r, c, b| space::linear_to_oklab(combine::replace_l(r, c, b)),
            |r, c, b| space::linear_to_oklab(combine::replace_l(r, c, b)),
        )
    );

    /// At the default range the output L equals b exactly (f64 and f32), and Replace-L's linear-sRGB output, read back
    /// through Ottosson's reference, has L = b and the colour's (a, b_ab), within the requirement's tolerance.
    fn check_default_l_is_b(
        f64_step: Lab64,
        f32_step: Lab32,
        rgb_out: fn(LRange, [f64; 3], f64) -> [f64; 3],
    ) {
        let tol = tolerance();
        for rgb in colours() {
            let lab = ref_lab(rgb);
            for b in BS
                .into_iter()
                .chain((0..=64).map(|i| f64::from(i) / 64.0 + 1e-3 * f64::from(i % 7)))
            {
                let b = b.min(1.0);
                let l = f64_step(LRange::DEFAULT, rgb, b)[0];
                assert!(
                    l.to_bits() == b.to_bits(),
                    "L != b exactly (f64): {rgb:?} b={b}: L={l}"
                );
                let l32 = f32_step(LRange::DEFAULT, narrow(rgb), b as f32)[0];
                assert!(
                    l32.to_bits() == (b as f32).to_bits(),
                    "L != b exactly (f32): {rgb:?} b={b}: L={l32}"
                );
                let got = rgb_out(LRange::DEFAULT, rgb, b);
                let want = ref_rgb([b, lab[1], lab[2]]);
                assert!(
                    near(got, want, tol),
                    "Replace-L output {got:?} is not OKLab ({b}, {}, {}) = {want:?}",
                    lab[1],
                    lab[2]
                );
            }
        }
    }

    #[test]
    fn combiner_replace_l_default_l_is_b_independent_reference() {
        check_default_l_is_b(
            combine::replace_l_oklab,
            combine::replace_l_oklab,
            combine::replace_l,
        );
    }

    negative_control!(
        combiner_replace_l_default_l_is_b_independent_reference,
        "L = b² in place of L = b breaks the default",
        expected = "L != b exactly",
        check_default_l_is_b(
            |r, c, b| combine::replace_l_oklab(r, c, b * b),
            combine::replace_l_oklab,
            combine::replace_l,
        )
    );

    #[cfg(feature = "controls")]
    mod of_rgb {
        use super::*;

        negative_control!(
            combiner_replace_l_default_l_is_b_independent_reference,
            "Multiply's output is not OKLab(b, Cₐ, C_b)",
            expected = "is not OKLab",
            check_default_l_is_b(
                combine::replace_l_oklab,
                combine::replace_l_oklab,
                |_, c, b| combine::multiply(c, b),
            )
        );
    }

    /// A non-default range maps b = 0 to L_min and b = 1 to L_max, and b = ½ to their midpoint (the map is the affine
    /// `L_min + (L_max − L_min)·b`); through the RGB output, read back by the reference, likewise.
    fn check_range(step: Lab64, rgb_out: fn(LRange, [f64; 3], f64) -> [f64; 3]) {
        let tol = tolerance();
        for range in RANGES {
            for rgb in colours() {
                for (b, want) in [
                    (0.0, range.l_min),
                    (1.0, range.l_max),
                    (0.5, 0.5 * (range.l_min + range.l_max)),
                    (0.25, range.l_min + 0.25 * (range.l_max - range.l_min)),
                ] {
                    let l = step(range, rgb, b)[0];
                    assert!(
                        (l - want).abs() <= f64::EPSILON,
                        "range {range:?} maps b={b} to L={l}; want {want}"
                    );
                    let lab = ref_lab(rgb);
                    let (got, want_rgb) = (rgb_out(range, rgb, b), ref_rgb([want, lab[1], lab[2]]));
                    assert!(
                        near(got, want_rgb, tol),
                        "range {range:?} maps b={b} to {got:?}; want OKLab L={want}, {want_rgb:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn combiner_replace_l_range_maps_the_ends_independent_reference() {
        check_range(combine::replace_l_oklab, combine::replace_l);
    }

    negative_control!(
        combiner_replace_l_range_maps_the_ends_independent_reference,
        "a combiner that ignores the range (always L = b) misses L_min/L_max",
        expected = "range",
        check_range(
            |_, c, b| combine::replace_l_oklab(LRange::DEFAULT, c, b),
            combine::replace_l,
        )
    );

    /// Multiply is `rgb·b` in linear space: each channel bit for bit the IEEE product, so the channel ratios hold, in f64
    /// and f32.
    fn check_multiply(f64_m: fn([f64; 3], f64) -> [f64; 3], f32_m: fn([f32; 3], f32) -> [f32; 3]) {
        for rgb in colours() {
            for b in BS {
                let out = f64_m(rgb, b);
                let out32 = f32_m(narrow(rgb), b as f32);
                for k in 0..3 {
                    assert!(
                        out[k].to_bits() == (rgb[k] * b).to_bits(),
                        "Multiply is not rgb·b (f64): {rgb:?}·{b} = {out:?}"
                    );
                    assert!(
                        out32[k].to_bits() == (rgb[k] as f32 * b as f32).to_bits(),
                        "Multiply is not rgb·b (f32): {rgb:?}·{b} = {out32:?}"
                    );
                }
                if b > 0.0 {
                    for (i, j) in [(0, 1), (1, 2), (0, 2)] {
                        if rgb[j] > 0.0 {
                            let (r_in, r_out) = (rgb[i] / rgb[j], out[i] / out[j]);
                            assert!(
                                ((r_out - r_in) / r_in.max(f64::MIN_POSITIVE)).abs()
                                    <= 4.0 * f64::EPSILON
                                    || (r_out - r_in).abs() <= 4.0 * f64::EPSILON,
                                "Multiply is not rgb·b: channel ratio {i}/{j} {r_in} became {r_out}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn combiner_replace_l_multiply_is_linear_rgb_times_b() {
        check_multiply(combine::multiply, combine::multiply);
    }

    negative_control!(
        combiner_replace_l_multiply_is_linear_rgb_times_b,
        "Multiply in encoded sRGB rather than linear space",
        expected = "Multiply is not rgb·b",
        check_multiply(
            |c, b| c.map(|x| space::srgb_to_linear(space::linear_to_srgb(x) * b)),
            combine::multiply,
        )
    );

    // ── a bound brightness owns L ─────────────────────────────────────────────────────────────────────

    type Combine64 = fn(Combiner, Option<[f64; 3]>, Option<f64>) -> [f64; 3];

    /// With colour and brightness bound under Replace-L, the output's L (read back by the reference) is the
    /// brightness-derived L whatever the colour, and the colour gives only hue and chroma: two colours of the same (a,
    /// b_ab) and different L give the same output.
    fn check_l_ownership(f: Combine64) {
        let tol = tolerance();
        for range in std::iter::once(LRange::DEFAULT).chain(RANGES) {
            let c = Combiner::ReplaceL(range);
            for b in BS {
                let want_l = range.l_min + (range.l_max - range.l_min) * b;
                for rgb in colours() {
                    let lab = ref_lab(rgb);
                    let (got, want) = (f(c, Some(rgb), Some(b)), ref_rgb([want_l, lab[1], lab[2]]));
                    assert!(
                        near(got, want, tol),
                        "brightness does not own L: colour {rgb:?}, b={b}, {range:?}: {got:?}, want OKLab L={want_l}, \
                         {want:?}"
                    );
                }
                // Same hue and chroma, different lightness: the colour's own L must not reach the output.
                for (a, bb) in [(0.05, 0.02), (-0.04, 0.06), (0.0, -0.08), (0.02, 0.0)] {
                    let dark = ref_rgb([0.45, a, bb]);
                    let light = ref_rgb([0.8, a, bb]);
                    let (od, ol) = (f(c, Some(dark), Some(b)), f(c, Some(light), Some(b)));
                    assert!(
                        near(od, ol, tol),
                        "brightness does not own L: colours of L 0.45 and 0.8 with (a,b)=({a},{bb}) give {od:?} and {ol:?} \
                         at b={b}"
                    );
                }
            }
        }
    }

    #[test]
    fn combiner_l_ownership_regardless_of_colour() {
        check_l_ownership(combine::combine);
    }

    negative_control!(
        combiner_l_ownership_regardless_of_colour,
        "Multiply keeps the colour's own L, so the brightness does not own it",
        expected = "brightness does not own L",
        check_l_ownership(|_, c, b| combine::combine(Combiner::Multiply, c, b))
    );

    // ── None is the identity of combine (colour_composition §4.1) ─────────────────────────────────────

    /// Each of the four combinations under Replace-L (default range) and Multiply gives the tabled result:
    /// C+B → OKLab(B, Cₐ, C_b) / C·B; C+None → C / C·1; None+B → OKLab(B, 0, 0) / white·B; None+None → OKLab(0.6, 0, 0)
    /// under both.
    fn check_truth_table(f: Combine64) {
        let tol = tolerance();
        let rl = Combiner::ReplaceL(LRange::DEFAULT);
        let mul = Combiner::Multiply;
        let grey = [0.6, 0.0, 0.0];
        for rgb in colours() {
            let lab = ref_lab(rgb);
            for b in BS {
                // C + B
                let got = f(rl, Some(rgb), Some(b));
                assert!(
                    near(got, ref_rgb([b, lab[1], lab[2]]), tol),
                    "table row C+B, Replace-L: {rgb:?}, {b}: {got:?}"
                );
                let got = f(mul, Some(rgb), Some(b));
                assert!(
                    got == rgb.map(|x| x * b),
                    "table row C+B, Multiply: {rgb:?}, {b}: {got:?}"
                );
                // None + B
                let got = f(rl, None, Some(b));
                assert!(
                    near(got, ref_rgb([b, 0.0, 0.0]), tol),
                    "table row None+B, Replace-L: {b}: {got:?}"
                );
                let got = f(mul, None, Some(b));
                assert!(got == [b, b, b], "table row None+B, Multiply: {b}: {got:?}");
            }
            // C + None
            for c in [rl, mul, Combiner::ReplaceL(RANGES[0])] {
                let got = f(c, Some(rgb), None);
                assert!(got == rgb, "table row C+None, {c:?}: {rgb:?} gave {got:?}");
            }
        }
        // None + None
        let (g_rl, g_mul) = (f(rl, None, None), f(mul, None, None));
        assert!(
            near(g_rl, ref_rgb(grey), tol) && near(g_mul, ref_rgb(grey), tol),
            "table row None+None: {g_rl:?} / {g_mul:?}, want OKLab (0.6, 0, 0) = {:?}",
            ref_rgb(grey)
        );
        assert!(
            g_rl == g_mul,
            "table row None+None: the mid-grey differs by combiner: {g_rl:?} / {g_mul:?}"
        );
    }

    #[test]
    fn combiner_none_identity_truth_table_independent_reference() {
        check_truth_table(combine::combine);
    }

    negative_control!(
        combiner_none_identity_truth_table_independent_reference,
        "brightness None read as 0 (black) is not the identity",
        expected = "table row",
        check_truth_table(|c, rgb, b| combine::combine(c, rgb, Some(b.unwrap_or(0.0))))
    );

    #[cfg(feature = "controls")]
    mod none_colour {
        use super::*;

        negative_control!(
            combiner_none_identity_truth_table_independent_reference,
            "colour None read as black is not the identity",
            expected = "table row",
            check_truth_table(|c, rgb, b| combine::combine(c, Some(rgb.unwrap_or([0.0; 3])), b))
        );
    }

    #[cfg(feature = "controls")]
    mod mid_grey {
        use super::*;

        negative_control!(
            combiner_none_identity_truth_table_independent_reference,
            "both None as OKLab(0.5,0,0) is not the tabled mid-grey",
            expected = "None+None",
            check_truth_table(|c, rgb, b| match (rgb, b) {
                (None, None) => ref_rgb([0.5, 0.0, 0.0]),
                _ => combine::combine(c, rgb, b),
            })
        );
    }

    // ── On the GPU: the assembled stain with the built-in combiners ────────────────────────────────────────────────

    const SOURCE: &str = "fn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }";
    const COLOUR: &str =
        "// @uniform qr: f32 = 0.0\n// @uniform qg: f32 = 0.0\n// @uniform qb: f32 = 0.0\n\
    fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(uniforms.qr, uniforms.qg, uniforms.qb); }";
    const BRIGHTNESS: &str =
        "// @uniform qv: f32 = 0.0\nfn value(ctx: Ctx) -> f32 { return uniforms.qv; }";

    const ENTRY: &str = r"
    @fragment
    fn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        var ctx: Ctx;
        ctx.frag_xy = pos.xy;
        return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);
    }
    ";

    fn stain(combiner: &str, colour: bool, brightness: bool) -> Stain {
        let live = |on: bool, text: &str| {
            if on {
                Occupant::Custom(text.to_owned())
            } else {
                Occupant::None
            }
        };
        Stain::new(vec![
            Node {
                kind: Kind::Source,
                occupant: Occupant::Custom(SOURCE.into()),
                inputs: vec![],
            },
            Node {
                kind: Kind::Map,
                occupant: live(colour, COLOUR),
                inputs: vec![Some(0)],
            },
            Node {
                kind: Kind::Map,
                occupant: live(brightness, BRIGHTNESS),
                inputs: vec![Some(0)],
            },
            Node {
                kind: Kind::Combiner,
                occupant: Occupant::Named(combiner.into()),
                inputs: vec![Some(1), Some(2)],
            },
            Node {
                kind: Kind::Out,
                occupant: Occupant::None,
                inputs: vec![Some(3)],
            },
        ])
        .unwrap_or_else(|e| panic!("{e}"))
    }

    /// The expected colour of one case: exact (bit for bit, f32), or an OKLab colour the output must match in linear sRGB
    /// (physical units, never read back to OKLab near L = 0) within the tolerance.
    enum Want {
        Exact([f32; 3]),
        Lab([f64; 3]),
    }

    /// Draws `shade()` of the stain `combiner` (a built-in id) with each slot live or None, with Replace-L's range
    /// `range` written to the combiner's uniforms where it has them, and checks it against the table:
    /// `table(combiner_is_replace_l, colour, b)`.
    fn check_gpu(id_for: fn(bool) -> &'static str, range: LRange) {
        let tol = tolerance();
        let gpu = GpuHarness::new().expect("a GPU device");
        let palette: Vec<[f32; 3]> = colours().into_iter().step_by(11).map(narrow).collect();
        for replace_l in [true, false] {
            for (colour, brightness) in [(true, true), (true, false), (false, true), (false, false)]
            {
                let fragment =
                    assemble::assemble(&stain(id_for(replace_l), colour, brightness), Tier::FULL)
                        .unwrap_or_else(|e| panic!("{e}"));
                let source = fragment.source.clone() + ENTRY;
                let mut group0 = vec![BindingKind::Uniform];
                for (i, u) in fragment.uniforms.iter().enumerate() {
                    assert_eq!(
                        (u.group, u.binding as usize),
                        (0, i + 1),
                        "uniform block layout"
                    );
                    group0.push(BindingKind::Uniform);
                }
                let kernel = gpu
                    .fragment(&source, "qa_shade", &[&group0], 1, 1)
                    .unwrap_or_else(|e| panic!("{e}\n{source}"));
                for &c in &palette {
                    for b in BS.map(|b| b as f32) {
                        let blocks: Vec<[u32; 4]> = fragment
                            .uniforms
                            .iter()
                            .map(|u| {
                                let mut w = [0u32; 4];
                                for (k, x) in u.uniforms.iter().enumerate() {
                                    w[k] = match x.name.as_str() {
                                        "qr" => c[0].to_bits(),
                                        "qg" => c[1].to_bits(),
                                        "qb" => c[2].to_bits(),
                                        "qv" => b.to_bits(),
                                        "l_min" => (range.l_min as f32).to_bits(),
                                        "l_max" => (range.l_max as f32).to_bits(),
                                        "keep_in_gamut" => 0,
                                        other => panic!("unexpected uniform `{other}`"),
                                    };
                                }
                                w
                            })
                            .collect();
                        let pw = prelude::uniform_words(0);
                        let mut g0: Vec<&[u32]> = vec![&pw];
                        g0.extend(blocks.iter().map(|w| &w[..]));
                        let px = kernel.draw(&[&g0]).unwrap_or_else(|e| panic!("{e}"));
                        let got = [px[0][0], px[0][1], px[0][2]].map(f32::from_bits);
                        let l = range.l_min + (range.l_max - range.l_min) * f64::from(b);
                        let lab = ref_lab(wide(c));
                        let want = match (replace_l, colour, brightness) {
                            (true, true, true) => Want::Lab([l, lab[1], lab[2]]),
                            (false, true, true) => Want::Exact(c.map(|x| x * b)),
                            (_, true, false) => Want::Exact(c),
                            // A value is a grey, `b` in each linear channel, and one input is what both combiners
                            // return as it is.
                            (_, false, true) => Want::Exact([b; 3]),
                            (_, false, false) => Want::Lab([0.6, 0.0, 0.0]),
                        };
                        let ok = match want {
                            Want::Exact(w) => got == w,
                            Want::Lab(w) => near(wide(got), ref_rgb(w), tol),
                        };
                        assert!(
                            ok,
                            "GPU table: {} colour {} brightness {}: shade() = {got:?} (OKLab {:?}), {range:?}",
                            if replace_l { "Replace-L" } else { "Multiply" },
                            if colour { format!("{c:?}") } else { "None".into() },
                            if brightness { format!("{b}") } else { "None".into() },
                            ref_lab(wide(got)),
                        );
                    }
                }
            }
        }
    }

    fn builtin(replace_l: bool) -> &'static str {
        if replace_l {
            "replace_l"
        } else {
            "multiply"
        }
    }

    #[test]
    fn combiner_none_identity_gpu_table() {
        check_gpu(builtin, LRange::DEFAULT);
    }

    #[test]
    fn combiner_replace_l_gpu_range() {
        for range in RANGES {
            check_gpu(builtin, range);
        }
    }

    negative_control!(
        combiner_none_identity_gpu_table,
        "the combiners swapped miss the table",
        expected = "GPU table",
        check_gpu(|r| builtin(!r), LRange::DEFAULT)
    );

    negative_control!(
        combiner_replace_l_gpu_range,
        "pass-through in place of Replace-L misses the range",
        expected = "GPU table",
        check_gpu(|r| if r { "pass_through" } else { "multiply" }, RANGES[0])
    );

    /// The shipped Replace-L occupant's lightness uniforms default to the requirement's L_min = 0, L_max = 1: the built-in `id`'s
    /// assembled uniforms.
    fn check_shipped_defaults(id: &str) {
        let fragment = assemble::assemble(&stain(id, true, true), Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        let find = |name: &str| {
            fragment
                .uniforms
                .iter()
                .flat_map(|u| u.uniforms.iter())
                .find(|u| u.name == name)
                .unwrap_or_else(|| {
                    panic!("shipped defaults: no uniform `{name}` in the assembled `{id}`")
                })
                .default
                .clone()
        };
        assert_eq!(find("l_min"), vec![0.0], "shipped defaults: L_min");
        assert_eq!(find("l_max"), vec![1.0], "shipped defaults: L_max");
    }

    #[test]
    fn combiner_replace_l_shipped_defaults() {
        check_shipped_defaults("replace_l");
    }

    negative_control!(
        combiner_replace_l_shipped_defaults,
        "Multiply has no lightness range",
        expected = "shipped defaults",
        check_shipped_defaults("multiply")
    );
}

/// Keep in gamut (dd_colouring §3.5; state map SM15). The criteria, written before the runs:
///
/// - **On, in gamut.** Over every flat colour node of Chart position (each quotient's gradients, site blends and
///   palettes) at the lightnesses 0.18, 0.30, 0.50, 0.78 and 0.84, 0 samples have a linear channel outside
///   `[−EPS, 1 + EPS]`, and every sample's OKLab L is the lightness asked for within `EPS`: a clip of each channel is in
///   gamut too, and moves L.
/// - **Off, the default.** The declaration's default is off, and the node's picture is bit for bit that of the shader
///   without the option, at every colour, brightness and range of this file.
/// - **Any colour.** Over a 9³ lattice of the whole sRGB cube at the lightnesses 0 to 1 by 0.05: 0 out of gamut, the
///   lightness and the hue kept, where the option's colour off is in gamut the colour on is it bit for bit, and any other
///   is on the gamut's edge: with 1e-5 of the chroma it came in with added back it is out.
/// - **In gamut, untouched, in the shader.** Wherever the shader off gives a colour in gamut, the shader on gives the
///   same bits, at every colour, brightness and range of this file and at each colour's own lightness.
/// - **At its own lightness** every colour of the lattice, the cube's faces among them, comes back within a tenth of an
///   8-bit sRGB step a channel, on the CPU and in the shader: rounding can put a face's colour just out of gamut.
/// - **The shader on** is the CPU twin's within 1e-5 in OKLab: ten times `TOL_F32`, because where a colour is placed on
///   the gamut's edge the channel rounding is divided by the channel's slope along the chroma.
mod replace_l_chroma {
    use super::*;
    use render::chart_position::slot::{
        offered_gradients, offered_tilings, Base, FlatSites, Geometry, Gradient, Lattice, Palette,
        Point, Quotient, Slot, Spacing, Swatches,
    };
    use render::colour::site_blend::{Kernel, Space};

    const LIGHTNESSES: [f64; 5] = [0.18, 0.30, 0.50, 0.78, 0.84];
    /// Ten times the published OKLab matrices' own rounding: white comes back 1 + 1e-7.
    const EPS: f64 = 1e-6;

    fn points() -> Vec<Point> {
        const N: i32 = 13;
        let mut out = Vec::new();
        for i in 0..N {
            for j in 0..N {
                let [x, y] = [i, j].map(|k| f64::from(k) / f64::from(N - 1));
                out.push(Point::chart([3.0 * x - 1.0, 3.0 * y - 1.0]));
                out.push(Point::Cylinder {
                    theta: std::f64::consts::TAU * (x - 0.5),
                    v: 4.0 * y - 2.0,
                });
                out.push(Point::simplex_uv([x, y]));
            }
        }
        for u in [[f64::INFINITY, 0.3], [0.7, f64::NEG_INFINITY]] {
            out.push(Point::chart(u));
        }
        out
    }

    /// Every flat colour node, each on the quotient it is offered on.
    fn nodes() -> Vec<(Quotient, Slot)> {
        let mut out = Vec::new();
        for q in [Quotient::Plane, Quotient::Cylinder, Quotient::Simplex] {
            let mut bases = Vec::new();
            for &kind in offered_gradients(q) {
                let repeats: &[u32] = if kind == Gradient::Torus {
                    &[1, 3]
                } else {
                    &[1]
                };
                bases.extend(
                    repeats
                        .iter()
                        .map(|&repeats| Base::Gradient { kind, repeats }),
                );
            }
            for swatches in [Swatches::Index, Swatches::Golden] {
                for lattice in [Lattice::Square, Lattice::Hex] {
                    for kernel in [
                        Kernel::Vmf { kappa: 3.0 },
                        Kernel::TopK { k: 3, ks: 8.0 },
                        Kernel::Nearest,
                    ] {
                        for space in [Space::Oklab, Space::Rgb] {
                            bases.push(Base::FlatSites(FlatSites {
                                lattice,
                                swatches,
                                kernel,
                                space,
                                ..FlatSites::default()
                            }));
                        }
                    }
                }
                for &tiling in offered_tilings(q) {
                    bases.push(Base::Palette(Palette {
                        tiling,
                        n: 6,
                        swatches,
                        spacing: Spacing::ChartUnits,
                    }));
                }
            }
            out.extend(bases.into_iter().map(|base| {
                (
                    q,
                    Slot {
                        base,
                        geometry: Geometry::default(),
                        ..Slot::default()
                    },
                )
            }));
        }
        out
    }

    fn check_in_gamut(on: fn(LRange, [f64; 3], f64) -> [f64; 3]) {
        let points = points();
        let (mut samples, mut outside, mut moved) = (0, 0, 0);
        for (q, slot) in nodes() {
            for p in points.iter().filter(|p| p.quotient() == q) {
                let rgb = slot.colour(p).unwrap_or_else(|e| panic!("{e}")).linear();
                for l in LIGHTNESSES {
                    let c = on(LRange::DEFAULT, rgb, l);
                    samples += 1;
                    outside += usize::from(!c.iter().all(|x| (-EPS..=1.0 + EPS).contains(x)));
                    moved += usize::from((space::linear_to_oklab(c)[0] - l).abs() > EPS);
                }
            }
        }
        println!("{outside} of {samples} samples out of gamut, {moved} off their lightness");
        assert!(samples > 50_000, "{samples} samples");
        assert_eq!(outside, 0, "of {samples} samples, those out of gamut");
        assert_eq!(moved, 0, "of {samples} samples, those off their lightness");
    }

    #[test]
    fn replace_l_chroma_keeps_every_flat_node_in_gamut() {
        check_in_gamut(combine::replace_l_in_gamut);
    }

    negative_control!(
        replace_l_chroma_keeps_every_flat_node_in_gamut,
        "Replace-L without the option leaves the gamut",
        expected = "those out of gamut",
        check_in_gamut(combine::replace_l)
    );

    mod replace_l_chroma_clipped {
        use super::*;

        negative_control!(
            replace_l_chroma_keeps_every_flat_node_in_gamut,
            "clipping each channel is in gamut and moves the lightness",
            expected = "those off their lightness",
            check_in_gamut(|r, c, b| combine::replace_l(r, c, b).map(|x| x.clamp(0.0, 1.0)))
        );
    }

    /// The colours of a 9³ lattice of the sRGB cube, its faces among them.
    fn lattice() -> Vec<[f64; 3]> {
        let level = |k: i32| space::srgb_to_linear(f64::from(k) / 8.0);
        (0..9 * 9 * 9)
            .map(|i| [level(i % 9), level(i / 9 % 9), level(i / 81)])
            .collect()
    }

    fn check_any_colour(on: fn(LRange, [f64; 3], f64) -> [f64; 3]) {
        let within = |c: [f64; 3]| c.iter().all(|x| (0.0..=1.0).contains(x));
        let (mut same, mut shrunk) = (0, 0);
        for rgb in lattice() {
            for j in 0..=20 {
                let l = f64::from(j) / 20.0;
                let c = on(LRange::DEFAULT, rgb, l);
                assert!(
                    c.iter().all(|x| (-EPS..=1.0 + EPS).contains(x)),
                    "{rgb:?} at {l} is out of gamut: {c:?}"
                );
                let plain = combine::replace_l(LRange::DEFAULT, rgb, l);
                if within(plain) {
                    same += 1;
                    assert!(
                        c.map(f64::to_bits) == plain.map(f64::to_bits),
                        "{rgb:?} at {l} is changed though in gamut: {c:?}, not {plain:?}"
                    );
                    continue;
                }
                shrunk += 1;
                let [got, a, b] = space::linear_to_oklab(c);
                assert!(
                    (got - l).abs() <= EPS,
                    "{rgb:?} loses its lightness {l}: {got}"
                );
                let [_, x, y] = space::linear_to_oklab(rgb);
                let chroma = libm::hypot(x, y);
                assert!(
                    (a * y - b * x).abs() <= EPS * chroma && a * x + b * y >= -EPS * chroma,
                    "{rgb:?} at {l} turns its hue: ({a}, {b}), not along ({x}, {y})"
                );
                let k = (a * x + b * y) / (chroma * chroma) + 1e-5;
                assert!(
                    !within(space::oklab_to_linear([l, k * x, k * y])),
                    "{rgb:?} at {l} is short of the gamut's edge: {c:?}"
                );
            }
        }
        println!("{same} colours in gamut, unchanged; {shrunk} brought to the gamut's edge");
        assert!(same > 1_000 && shrunk > 1_000, "{same} and {shrunk}");
    }

    #[test]
    fn replace_l_chroma_keeps_any_colour_in_gamut() {
        check_any_colour(combine::replace_l_in_gamut);
    }

    negative_control!(
        replace_l_chroma_keeps_any_colour_in_gamut,
        "Replace-L without the option",
        expected = "is out of gamut",
        check_any_colour(combine::replace_l)
    );

    mod replace_l_chroma_dulled {
        use super::*;

        negative_control!(
            replace_l_chroma_keeps_any_colour_in_gamut,
            "chroma scaled by the lightness first dulls colours in gamut",
            expected = "is changed though in gamut",
            check_any_colour(|range, rgb, b| {
                let [l, x, y] = combine::replace_l_oklab(range, rgb, b);
                let k = (l / 0.75).min((1.0 - l) / 0.35).min(1.0);
                combine::replace_l_in_gamut(range, space::oklab_to_linear([l, k * x, k * y]), b)
            })
        );
    }

    mod replace_l_chroma_grey {
        use super::*;

        negative_control!(
            replace_l_chroma_keeps_any_colour_in_gamut,
            "a colour out of gamut made grey is short of the edge",
            expected = "is short of the gamut's edge",
            check_any_colour(|range, rgb, b| {
                let plain = combine::replace_l(range, rgb, b);
                if plain.iter().all(|x| (0.0..=1.0).contains(x)) {
                    plain
                } else {
                    space::oklab_to_linear([range.lightness(b), 0.0, 0.0])
                }
            })
        );
    }

    /// How far, in 8-bit sRGB steps, the furthest channel of `got` is from `want`'s, both linear.
    fn steps_off(got: [f64; 3], want: [f64; 3]) -> f64 {
        (0..3)
            .map(|k| 255.0 * (space::linear_to_srgb(got[k]) - space::linear_to_srgb(want[k])).abs())
            .fold(0.0, f64::max)
    }

    fn check_own_lightness(on: fn(LRange, [f64; 3], f64) -> [f64; 3]) {
        let mut most = 0.0_f64;
        for rgb in lattice() {
            let c = on(LRange::DEFAULT, rgb, space::linear_to_oklab(rgb)[0]);
            most = most.max(steps_off(c, rgb));
        }
        println!("a colour at its own lightness is within {most:.2e} of an 8-bit step");
        assert!(most <= 0.1, "a colour in the cube moves {most} steps");
    }

    #[test]
    fn replace_l_chroma_leaves_a_colour_at_its_own_lightness() {
        check_own_lightness(combine::replace_l_in_gamut);
    }

    negative_control!(
        replace_l_chroma_leaves_a_colour_at_its_own_lightness,
        "a tenth of the chroma lost shows",
        expected = "a colour in the cube moves",
        check_own_lightness(|range, rgb, b| {
            let [l, x, y] = combine::replace_l_oklab(range, rgb, b);
            space::oklab_to_linear([l, 0.9 * x, 0.9 * y])
        })
    );

    fn cases() -> Vec<(u32, [f32; 3], f32, f32)> {
        let mut out = Vec::new();
        for rgb in colours() {
            for b in BRIGHTNESSES {
                out.push((COMBINE, f32s(rgb), b as f32, 0.0));
            }
        }
        out
    }

    /// Replace-L without the option.
    const WITHOUT: File<'static> = File {
        text: "fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    let b = ctx.inputs[1].x;
    let lab = linear_to_oklab(rgb);
    return oklab_to_linear(vec3<f32>(uniforms.l_min * (1.0 - b) + uniforms.l_max * b, lab.y, lab.z));
}
",
        step: "x",
    };

    fn check_off_by_default(default: f64) {
        for range in [LRange::DEFAULT].iter().chain(&RANGES) {
            let got = run_at(REPLACE_L_FILE, *range, default != 0.0, &cases());
            let want = run(WITHOUT, *range, &cases());
            for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                assert!(
                    g.map(f32::to_bits) == w.map(f32::to_bits),
                    "case {k} at {range:?}: {g:?} is not bitwise the node's without the option, {w:?}"
                );
            }
        }
    }

    #[test]
    fn replace_l_chroma_is_off_by_default() {
        let d = assemble::declaration(Kind::Combiner, &Occupant::Named("replace_l".into()))
            .unwrap_or_else(|e| panic!("{e}"));
        let u = d
            .uniforms
            .iter()
            .find(|u| u.name == "keep_in_gamut")
            .expect("the option");
        check_off_by_default(u.default[0]);
    }

    negative_control!(
        replace_l_chroma_is_off_by_default,
        "the option on by default changes the picture",
        expected = "is not bitwise the node's without the option",
        check_off_by_default(1.0)
    );

    /// Each colour of [`lattice`] at its own lightness.
    fn own_lightness() -> Vec<(u32, [f32; 3], f32, f32)> {
        lattice()
            .into_iter()
            .map(|rgb| {
                (
                    COMBINE,
                    f32s(rgb),
                    space::linear_to_oklab(rgb)[0] as f32,
                    0.0,
                )
            })
            .collect()
    }

    fn check_shader_leaves_what_is_in_gamut(file: File) {
        let own = own_lightness();
        let mut cases = cases();
        cases.extend(&own);
        let (mut same, mut most) = (0, 0.0_f64);
        for range in [LRange::DEFAULT].iter().chain(&RANGES) {
            let on = run_at(file, *range, true, &cases);
            let off = run_at(file, *range, false, &cases);
            for ((_, x, b, _), (g, w)) in cases.iter().zip(on.iter().zip(&off)) {
                if w.iter().all(|c| (0.0..=1.0).contains(c)) {
                    same += 1;
                    assert!(
                        g.map(f32::to_bits) == w.map(f32::to_bits),
                        "{x:?} at {b}, {range:?} is changed though in gamut: {g:?}, not {w:?}"
                    );
                }
            }
            if *range == LRange::DEFAULT {
                let at = cases.len() - own.len();
                for ((_, x, _, _), g) in own.iter().zip(&on[at..]) {
                    most = most.max(steps_off(wide(*g), wide(*x)));
                }
            }
        }
        println!("{same} colours in gamut, unchanged; {most:.2e} of a step at their own lightness");
        assert!(same > 1_000, "{same} colours in gamut");
        assert!(most <= 0.1, "a colour in the cube moves {most} steps");
    }

    #[test]
    fn replace_l_chroma_shader_leaves_what_is_in_gamut() {
        check_shader_leaves_what_is_in_gamut(REPLACE_L_FILE);
    }

    negative_control!(
        replace_l_chroma_shader_leaves_what_is_in_gamut,
        "a shader that returns a colour in gamut a tenth duller",
        expected = "is changed though in gamut",
        check_shader_leaves_what_is_in_gamut(File {
            text: &replaced(
                REPLACE_L,
                "if (in_gamut(rgb, GAMUT_ROUNDING)) { return rgb; }",
                "if (in_gamut(rgb, GAMUT_ROUNDING)) { return oklab_to_linear(vec3<f32>(lab.x, 0.9 * lab.yz)); }",
            ),
            step: "x",
        })
    );

    mod replace_l_chroma_strict {
        use super::*;

        negative_control!(
            replace_l_chroma_shader_leaves_what_is_in_gamut,
            "a gamut with no room for rounding dulls pure blue",
            expected = "a colour in the cube moves",
            check_shader_leaves_what_is_in_gamut(File {
                text: &replaced(
                    REPLACE_L,
                    "const GAMUT_ROUNDING: f32 = 1e-6;",
                    "const GAMUT_ROUNDING: f32 = 0.0;",
                ),
                step: "x",
            })
        );
    }

    fn check_twin(on: fn(LRange, [f32; 3], f32) -> [f32; 3]) {
        let mut most = 0.0_f64;
        for range in [LRange::DEFAULT].iter().chain(&RANGES) {
            let got = run_at(REPLACE_L_FILE, *range, true, &cases());
            for ((_, x, b, _), g) in cases().iter().zip(&got) {
                let want = on(*range, *x, *b);
                let [p, q] = [*g, want].map(|c| space::linear_to_oklab(wide(c)));
                let off = (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f64::max);
                most = most.max(off);
                assert!(
                    off <= 1e-5,
                    "keep in gamut of {x:?} at {b}, {range:?}: {g:?} is not the twin's {want:?}"
                );
            }
        }
        println!("the shader is within {most:.2e} of the twin in OKLab");
    }

    #[test]
    fn replace_l_chroma_shader_is_the_twin() {
        check_twin(combine::replace_l_in_gamut);
    }

    negative_control!(
        replace_l_chroma_shader_is_the_twin,
        "the twin with the option off",
        expected = "is not the twin's",
        check_twin(combine::replace_l)
    );
}

/// L min and L max outside [0, 1]: the lightness is that of the limits held to [0, 1], bit for bit, on the mirror and in
/// the shader, at every brightness of this file.
mod replace_l_limits {
    use super::*;

    /// Ranges past black, past white and both, each with its limits held to [0, 1].
    const PAST: [(LRange, LRange); 4] = {
        const fn range(l_min: f64, l_max: f64) -> LRange {
            LRange { l_min, l_max }
        }
        [
            (range(-0.5, 1.5), range(0.0, 1.0)),
            (range(-0.25, 0.75), range(0.0, 0.75)),
            (range(0.25, 1.0625), range(0.25, 1.0)),
            (range(1.5, 2.0), range(1.0, 1.0)),
        ]
    };

    fn check_mirror(lightness: fn(LRange, f64) -> f64) {
        for (range, held) in PAST {
            for b in BRIGHTNESSES {
                let (got, want) = (lightness(range, b), mirror_lightness(held, b));
                assert!(
                    got.to_bits() == want.to_bits(),
                    "L = {got} at b = {b}, {range:?}; held to [0, 1] it is {want}"
                );
            }
        }
    }

    #[test]
    fn replace_l_limits_are_held_to_black_and_white() {
        check_mirror(mirror_lightness);
    }

    negative_control!(
        replace_l_limits_are_held_to_black_and_white,
        "the range form of the limits as given",
        expected = "held to [0, 1] it is",
        check_mirror(|r, b| r.l_min * (1.0 - b) + r.l_max * b)
    );

    fn check_shader(file: File) {
        let cases = lab_cases(STEP);
        for (range, held) in PAST {
            let (got, want) = (run(file, range, &cases), run(file, held, &cases));
            for ((_, _, b, _), (g, w)) in cases.iter().zip(got.iter().zip(&want)) {
                assert!(
                    g.map(f32::to_bits) == w.map(f32::to_bits),
                    "GPU: {g:?} at b = {b}, {range:?}; held to [0, 1] it is {w:?}"
                );
            }
        }
    }

    #[test]
    fn replace_l_limits_are_held_in_the_shader() {
        check_shader(REPLACE_L_FILE);
    }

    negative_control!(
        replace_l_limits_are_held_in_the_shader,
        "a shader that takes L max as given",
        expected = "held to [0, 1] it is",
        check_shader(File {
            text: &replaced(
                REPLACE_L,
                "clamp(uniforms.l_max, 0.0, 1.0)",
                "uniforms.l_max"
            ),
            ..REPLACE_L_FILE
        })
    );
}
