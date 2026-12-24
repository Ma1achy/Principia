//! The Chazy flat stains (drill-down §10.1 to §10.7, §10.9, §11.2.1): the seven-class default, the four families,
//! Okabe–Ito and the status map, drawn through the assembled shader and compared with the twin
//! (`render::colour::chazy`). Each GPU check takes its colour source as an argument, so its control runs it on the
//! source with one line altered; each CPU check takes the data it checks, so its control runs it on a wrong one.
//!
//! Pass criteria, written before the run:
//! The structure stain, five classes with collision, runs through every check that takes each stain.
//! - `chazy_swatches`: every set's swatches, read from the source, are the drill-down's tables to the 8-bit code.
//! - `chazy_b_near_neutral`: B `#141418` has OKLab chroma ≤ 0.009.
//! - `chazy_validity_*`: a running sample draws its class's swatch bit for bit and no pixel is the "not yet" grey
//!   or its dot; `sim_failed`, a reserved `state` code and a class that is no code draw B's colour (`#141418`
//!   in the seven and the four families, the status map's invalid colour); a forbidden-lane pixel and a
//!   `decode_failed` sample of every detail draw the canvas background exactly; the shader and the twin agree.
//! - `chazy_collision`: a collision-terminated sample, any detail, any `t_end_step`, any input, draws `#DA85B6` in
//!   every set of both stains.
//! - `chazy_restyle`: a swatch edit is a uniform write: the assembled code is the same text and only its class
//!   changes; the default set is the seven-class stain with every class shown.
//! - `chazy_filter`: with {HE, PE} shown, those two draw their swatch bit for bit and every other class its mute,
//!   within 1e-5 of the twin's; the same on the status stain with {committed, B-stable}.
//! - `chazy_rank`: greyscale lightness `(r + ½)/K` and hue `t = r/K` at named classes, within 1e-5 of the twin; the
//!   order B, OS, PE, HE, P, HP, H, collision; each field's ranks a permutation of `0..K` and the drill-down's §10.9
//!   states them.
//! - `chazy_palette_separation`: each palette's tightest pair and tightest style distance, unsimulated and under
//!   each simulation, are §11.2.1's values within 0.0005, its three-decimal rounding.

use std::path::Path;

use ledger::display::State;
use ledger::gen::prelude;
use render::assemble::{self, Fragment, Kind, Node, Occupant, Stain, Tier};
use render::colour::chazy::{self, Field, FINAL, STATUS, STRUCTURE_SHOWN};
use render::colour::palette;
use render::colour::space;
use render::display::cvd::{self, CvdMode};
use render::pipeline_cache::{block_layout, encode};
use render::present::{self, Rgb};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

use super::palettes;

fn gpu() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
}

fn rgb8(h: u32) -> [u8; 3] {
    [(h >> 16) as u8, (h >> 8) as u8, h as u8]
}

// ── the stains as the registry holds them ───────────────────────────────────────────────────────────────────────────

fn stain_of(field: &Field) -> &'static chazy::Stain {
    chazy::shipped(field)
}

/// The stain's source with `from` replaced by `to`, `from` found exactly once, so an altered line that no longer
/// exists fails here and not silently.
fn altered(source: &str, from: &str, to: &str) -> String {
    assert_eq!(
        source.matches(from).count(),
        1,
        "the line `{from}` is not in the source exactly once"
    );
    source.replace(from, to)
}

// ── the swatches ────────────────────────────────────────────────────────────────────────────────────────────────────

/// §10.2's seven classes in code order, §10.3's four families, §10.4's Okabe–Ito with collision, §10.6's status.
fn tables() -> [Vec<u32>; 4] {
    let t = |i: usize| palettes::CHAZY[i].1.to_vec();
    let mut oi = t(2);
    oi.push(0xDA85B6);
    [t(0), t(1), oi, t(3)]
}

/// The set `i` of `final_stain` and the status stain's one set read as 8-bit codes, against `want`: the seven, the
/// four families, Okabe–Ito, status.
fn check_swatches(final_stain: &chazy::Stain, status: &chazy::Stain, want: &[Vec<u32>; 4]) {
    let sets: Vec<(&str, Vec<[u8; 3]>)> = final_stain
        .sets
        .iter()
        .map(|(n, s)| (n.as_str(), s.iter().map(|s| s.srgb8()).collect()))
        .chain(
            status
                .sets
                .iter()
                .map(|(n, s)| (n.as_str(), s.iter().map(|s| s.srgb8()).collect())),
        )
        .collect();
    assert_eq!(sets.len(), 4, "three final-motion sets and the status map");
    for ((name, got), want) in sets.iter().zip(want) {
        let want: Vec<[u8; 3]> = want.iter().map(|&h| rgb8(h)).collect();
        assert_eq!(*got, want, "the set `{name}` is not the drill-down's table");
    }
}

#[test]
fn chazy_swatches() {
    check_swatches(stain_of(&FINAL), stain_of(&STATUS), &tables());
    let names: Vec<&str> = stain_of(&FINAL).sets.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, ["Chazy's seven", "Four families", "Okabe–Ito"]);
}

negative_control!(
    chazy_swatches,
    "a table with P moved off the seven-class violet is not the source's",
    expected = "is not the drill-down's table",
    {
        let mut t = tables();
        t[0][3] = 0xA497EB;
        check_swatches(stain_of(&FINAL), stain_of(&STATUS), &t);
    }
);

/// B's OKLab chroma `√(a² + b²)` is at most 0.009 (drill-down §10.1, §12.2 item 5).
fn check_near_neutral(srgb: [u8; 3]) {
    let [_, a, b] = present::linear_to_oklab(present::srgb8(srgb));
    let chroma = a.hypot(b);
    assert!(
        chroma <= 0.009,
        "chroma {chroma:.4} of {srgb:02X?} is above 0.009"
    );
}

#[test]
fn chazy_b_near_neutral() {
    let stain = stain_of(&FINAL);
    for (set, (name, _)) in stain.sets.iter().enumerate() {
        let b = stain.swatch(set, 0);
        eprintln!("{name}: B {:02X?}", b.srgb8());
        check_near_neutral(b.srgb8());
    }
}

negative_control!(
    chazy_b_near_neutral,
    "a chromatic B, its chroma well above the bound, fails the same check",
    expected = "is above 0.009",
    check_near_neutral([0x14, 0x14, 0x48])
);

// ── drawing through the shader ──────────────────────────────────────────────────────────────────────────────────────

/// One sample the entry fills: its `state`, `detail`, `t_end_step`, the class code wired to the input and whether
/// the chart classifies it as not a system.
#[derive(Clone, Copy, Debug)]
struct S {
    state: u32,
    detail: u32,
    t_end: u32,
    input: f32,
    forbidden: bool,
}

const ESCAPE: u32 = 0;
const BOUNDED: u32 = 1;
const COLLISION: u32 = 2;
const RUNNING: u32 = 3;
const SIM_FAILED: u32 = 4;
const DECODE_FAILED: u32 = 5;

fn s(state: u32, input: f32) -> S {
    S {
        state,
        detail: 0,
        t_end: 40,
        input,
        forbidden: false,
    }
}

/// The class codes of a stain's field as inputs.
fn codes(f: &Field) -> Vec<f32> {
    (0..f.k()).map(|k| k as f32).collect()
}

/// Every kind of sample a stain of `f` meets: each state beside each class code, collisions of every detail and
/// `t_end_step`, failures of every detail, the reserved codes, a forbidden pixel in each state, and inputs that are
/// no code.
fn samples(f: &Field) -> Vec<S> {
    let mut out = Vec::new();
    for state in [ESCAPE, BOUNDED, RUNNING] {
        out.extend(codes(f).into_iter().map(|c| s(state, c)));
    }
    for detail in 0..4 {
        for t_end in [0, 40] {
            for input in [0.0, 3.0, f32::NAN] {
                out.push(S {
                    detail,
                    t_end,
                    ..s(COLLISION, input)
                });
            }
        }
        for state in [SIM_FAILED, DECODE_FAILED] {
            out.push(S {
                detail,
                ..s(state, 3.0)
            });
        }
    }
    out.extend([6, 7].map(|state| s(state, 3.0)));
    for state in [RUNNING, COLLISION, SIM_FAILED, DECODE_FAILED, ESCAPE] {
        out.push(S {
            forbidden: true,
            ..s(state, 3.0)
        });
    }
    out.extend(
        [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.0,
            8.0,
            9.0,
            -0.4,
            6.4,
            7.4,
        ]
        .map(|v| s(RUNNING, v)),
    );
    out
}

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// The class source (the field `ftle` carries the class code in the test's entry), the stain `colour`, the
/// pass-through combiner and `OUT`.
fn fragment_of(colour: Occupant) -> Fragment {
    let nodes = vec![
        node(Kind::Source, Occupant::Field("ftle".to_owned()), &[]),
        node(Kind::Map, colour, &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".to_owned()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ];
    let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("no graph: {e}"));
    assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("no fragment: {e}"))
}

fn builtin(s: &chazy::Stain) -> Occupant {
    Occupant::Named(s.name.clone())
}

/// `fragment`'s module with the test's entry, which fills each sample from arrays by the pixel's x.
///
/// The arrays are `const`. Don't make them `var<private>`: Metal's compiler loses entries of a private table that is zero but
/// for a few of more than 32 elements, and the stain is then handed another sample (`chazy_harness_tables_are_constant`).
fn module_of(fragment: &Fragment, samples: &[S]) -> String {
    let n = samples.len();
    let list = |f: &dyn Fn(&S) -> String| samples.iter().map(f).collect::<Vec<_>>().join(", ");
    let entry = format!(
        "\nconst STATES: array<u32, {n}> = array<u32, {n}>({});\n\
         const DETAILS: array<u32, {n}> = array<u32, {n}>({});\n\
         const T_ENDS: array<u32, {n}> = array<u32, {n}>({});\n\
         const INPUTS: array<u32, {n}> = array<u32, {n}>({});\n\
         const FORBIDDEN: array<u32, {n}> = array<u32, {n}>({});\n\
         @fragment\nfn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
         var ctx: Ctx;\n    ctx.frag_xy = pos.xy;\n    let i = u32(pos.x);\n    \
         ctx.sample.state = STATES[i];\n    ctx.sample.detail = DETAILS[i];\n    \
         ctx.sample.t_end_step = T_ENDS[i];\n    ctx.sample.ftle = bitcast<f32>(INPUTS[i]);\n    \
         ctx.validity.forbidden = FORBIDDEN[i] != 0u;\n    \
         return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}}\n",
        list(&|s| format!("{}u", s.state)),
        list(&|s| format!("{}u", s.detail)),
        list(&|s| format!("{}u", s.t_end)),
        list(&|s| format!("{}u", s.input.to_bits())),
        list(&|s| format!("{}u", u32::from(s.forbidden))),
    );
    fragment.source.clone() + &entry
}

/// `fragment` drawn at each of `samples`, one pixel each: the colour's linear RGB, with the uniforms at their defaults
/// but those of `edits`.
fn draw(
    gpu: &GpuHarness,
    fragment: &Fragment,
    edits: &[(&str, Vec<f64>)],
    samples: &[S],
) -> Vec<[f32; 3]> {
    let n = samples.len();
    let source = module_of(fragment, samples);
    let mut kinds = vec![BindingKind::Uniform];
    kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
    let kernel = gpu
        .fragment(&source, "qa_shade", &[&kinds], n as u32, 1)
        .unwrap_or_else(|e| panic!("the fragment does not compile to a draw: {e}"));
    let blocks: Vec<Vec<u32>> = fragment
        .uniforms
        .iter()
        .map(|block| {
            let (offsets, size) = block_layout(&block.uniforms);
            let mut bytes = vec![0u8; size as usize];
            for (u, &at) in block.uniforms.iter().zip(&offsets) {
                let value = edits
                    .iter()
                    .find(|(name, _)| *name == u.name)
                    .map_or_else(|| encode(u.ty, &u.default), |(_, v)| encode(u.ty, v));
                bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
            }
            bytes
                .chunks(4)
                .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                .collect()
        })
        .collect();
    let prelude_words = prelude::uniform_words_with(0, present::canvas_background());
    let mut group: Vec<&[u32]> = vec![&prelude_words];
    group.extend(blocks.iter().map(|w| &w[..]));
    let px = kernel
        .draw(&[&group])
        .unwrap_or_else(|e| panic!("the fragment does not draw: {e}"));
    assert_eq!(px.len(), n, "one colour per sample");
    px.iter()
        .map(|p| [p[0], p[1], p[2]].map(f32::from_bits))
        .collect()
}

/// What the twin draws for `s`.
fn twin(stain: &chazy::Stain, set: usize, mask: u32, s: &S) -> [f32; 3] {
    let sample = chazy::Sample {
        state: State::from_code(s.state).expect("a state"),
        input: f64::from(s.input),
        forbidden: s.forbidden,
        measured: true,
        frag_xy: [0.5, 0.5],
    };
    let background = present::canvas_background().map(f64::from);
    stain.draw(set, sample, mask, background).map(|c| c as f32)
}

fn bits(c: [f32; 3]) -> [u32; 3] {
    c.map(f32::to_bits)
}

fn linear8(c: [u8; 3]) -> [f32; 3] {
    present::srgb8(c).map(|x| x as f32)
}

const BACKGROUND: [u8; 3] = present::CANVAS_BACKGROUND_SRGB8;

/// The set selector's value for `set`, an edit; a stain of one set has none.
fn set_edit(stain: &chazy::Stain, set: usize) -> Vec<(&'static str, Vec<f64>)> {
    if stain.set_param.is_empty() {
        vec![]
    } else {
        vec![("swatch_set", vec![set as f64])]
    }
}

/// Every set of each stain, as `(stain, set)`.
fn every_set() -> Vec<(&'static chazy::Stain, usize)> {
    [
        stain_of(&FINAL),
        stain_of(&STATUS),
        stain_of(&STRUCTURE_SHOWN),
    ]
    .into_iter()
    .flat_map(|s| (0..s.sets.len()).map(move |i| (s, i)))
    .collect()
}

/// The colour of `stain`'s source `occupant` at `samples`, set `set`, mask `mask`, from the shader.
fn shade(
    gpu: &GpuHarness,
    stain: &chazy::Stain,
    occupant: &Occupant,
    set: usize,
    mask: u32,
    samples: &[S],
) -> Vec<[f32; 3]> {
    let mut edits = set_edit(stain, set);
    edits.push(("class_mask", vec![f64::from(mask)]));
    draw(gpu, &fragment_of(occupant.clone()), &edits, samples)
}

/// Where the shader and the twin disagree by more than `tol` in a channel, with the sample.
fn agree(stain: &chazy::Stain, set: usize, mask: u32, samples: &[S], got: &[[f32; 3]], tol: f32) {
    for (s, g) in samples.iter().zip(got) {
        let w = twin(stain, set, mask, s);
        assert!(
            (0..3).all(|k| (g[k] - w[k]).abs() <= tol),
            "{} set {set}: {s:?} draws {g:?}, the twin {w:?}",
            stain.field.name
        );
    }
}

// ── validity ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A sample the stain draws as a failure: `sim_failed` of every detail, the reserved codes, and a running sample whose
/// class is no code.
fn failures(f: &Field) -> Vec<S> {
    samples(f)
        .into_iter()
        .filter(|s| {
            let no_code =
                !(s.input.is_finite() && s.input >= 0.0 && s.input < (f.k() - 1) as f32 + 0.5);
            !s.forbidden
                && (s.state == SIM_FAILED
                    || s.state > DECODE_FAILED
                    || (s.state == RUNNING && no_code))
        })
        .collect()
}

/// Running samples draw their class's swatch, never the "not yet" grey nor its dot.
fn check_running(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    let (grey, dot) = (
        present::not_yet().map(|c| c as f32),
        present::not_yet_dot().map(|c| c as f32),
    );
    for (stain, set) in every_set() {
        let running: Vec<S> = codes(&stain.field)
            .into_iter()
            .map(|c| s(RUNNING, c))
            .collect();
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &running);
        for (k, (g, s)) in got.iter().zip(&running).enumerate() {
            assert_eq!(
                bits(*g),
                bits(stain.swatch(set, k as u32).linear.map(|c| c as f32)),
                "{} set {set}: a running sample of class {k} ({s:?}) does not draw its swatch",
                stain.field.name
            );
            assert!(
                *g != grey && *g != dot,
                "a running sample draws the not-yet style"
            );
        }
    }
}

#[test]
fn chazy_validity_running_draws_its_class() {
    check_running(&builtin);
}

negative_control!(
    chazy_validity_running_draws_its_class,
    "a stain whose running samples take B's swatch does not draw their class",
    expected = "does not draw its swatch",
    check_running(&|s| Occupant::Custom(altered(
        &s.source,
        "    let v = ctx.inputs[0].x;",
        "    let v = 0.0 * ctx.inputs[0].x;"
    )))
);

/// `sim_failed`, a reserved code and a class that is no code draw B's colour, the status map's invalid colour.
fn check_failures(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    for (stain, set) in every_set() {
        let f = failures(&stain.field);
        assert!(f.len() >= 12, "the failure samples are all there");
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &f);
        let want = if stain.field.name == FINAL.name {
            stain.swatch(set, 0).linear.map(|c| c as f32)
        } else {
            linear8([0x14, 0x14, 0x18])
        };
        for (s, g) in f.iter().zip(&got) {
            assert_eq!(
                bits(*g),
                bits(want),
                "{} set {set}: the failure {s:?} does not draw B's colour {want:?}, it draws {g:?}",
                stain.field.name
            );
        }
        agree(stain, set, u32::MAX, &f, &got, 0.0);
    }
    let seven = stain_of(&FINAL).swatch(0, 0).srgb8();
    assert_eq!(seven, [0x14, 0x14, 0x18], "B is #141418");
}

#[test]
fn chazy_validity_failures_draw_b() {
    check_failures(&builtin);
}

negative_control!(
    chazy_validity_failures_draw_b,
    "a stain drawing its failures with debug_invalid's hatch fails",
    expected = "does not draw B's colour",
    check_failures(&|s| {
        Occupant::Custom(altered(
        &s.source,
        "    handles_validity();\n",
        "    handles_validity();\n    if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {\n        \
         return debug_invalid(ctx.frag_xy);\n    }\n"
    ))
    })
);

/// A forbidden-lane pixel, in any state, draws the canvas background.
fn check_forbidden(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    for (stain, set) in every_set() {
        let f: Vec<S> = samples(&stain.field)
            .into_iter()
            .filter(|s| s.forbidden)
            .collect();
        assert_eq!(f.len(), 5);
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &f);
        for (s, g) in f.iter().zip(&got) {
            assert_eq!(
                bits(*g),
                bits(linear8(BACKGROUND)),
                "{} set {set}: the forbidden pixel {s:?} does not draw the canvas background, it draws {g:?}",
                stain.field.name
            );
        }
    }
}

#[test]
fn chazy_validity_forbidden_is_the_background() {
    check_forbidden(&builtin);
}

negative_control!(
    chazy_validity_forbidden_is_the_background,
    "a stain drawing the forbidden lane #141418 fails",
    expected = "does not draw the canvas background",
    check_forbidden(&|s| {
        Occupant::Custom(altered(
        &s.source,
        "    handles_validity();\n",
        "    handles_validity();\n    if (ctx.validity.forbidden) {\n        return PRESENT_INVALID;\n    }\n"
    ))
    })
);

/// A `decode_failed` sample, of every detail, draws the canvas background, outside every class and share.
fn check_decode_failed(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    for (stain, set) in every_set() {
        let f: Vec<S> = samples(&stain.field)
            .into_iter()
            .filter(|s| s.state == DECODE_FAILED && !s.forbidden)
            .collect();
        assert_eq!(f.len(), 4);
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &f);
        for (s, g) in f.iter().zip(&got) {
            assert_eq!(
                bits(*g),
                bits(linear8(BACKGROUND)),
                "{} set {set}: the decode_failed sample {s:?} does not draw the canvas background, it draws {g:?}",
                stain.field.name
            );
        }
    }
}

#[test]
fn chazy_validity_decode_failed_is_the_background() {
    check_decode_failed(&builtin);
}

negative_control!(
    chazy_validity_decode_failed_is_the_background,
    "a stain drawing a decode_failed sample #141418 fails",
    expected = "does not draw the canvas background",
    check_decode_failed(&|s| {
        Occupant::Custom(altered(
        &s.source,
        "    handles_validity();\n",
        "    handles_validity();\n    if (ctx.sample.state == STATE_DECODE_FAILED && !ctx.validity.forbidden) {\n        \
         return PRESENT_INVALID;\n    }\n"
    ))
    })
);

/// The shader and the twin agree on every sample, in every set, unfiltered: bit for bit.
fn check_twin(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    for (stain, set) in every_set() {
        let all = samples(&stain.field);
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &all);
        agree(stain, set, u32::MAX, &all, &got, 0.0);
    }
}

#[test]
fn chazy_twin_is_the_shader() {
    check_twin(&builtin);
}

negative_control!(
    chazy_twin_is_the_shader,
    "a shader whose class code is read off by one disagrees with the twin",
    expected = "the twin",
    check_twin(&|s| Occupant::Custom(altered(
        &s.source,
        "    return u32(v + 0.5);",
        "    return u32(v + 1.5);"
    )))
);

/// The module of every stain and mode parses and validates under naga, with no device: the entry the draws use
/// included.
fn check_compiles(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let caps =
        naga::valid::Capabilities::default() | naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32;
    let mut modules = Vec::new();
    for stain in [
        stain_of(&FINAL),
        stain_of(&STATUS),
        stain_of(&STRUCTURE_SHOWN),
    ] {
        modules.push(module_of(
            &fragment_of(source(stain)),
            &samples(&stain.field),
        ));
        let rank = |c: u32| stain.field.rank(c);
        modules.push(module_of(
            &grey_fragment(&stain.field, &rank),
            &samples(&stain.field),
        ));
        modules.push(module_of(
            &hue_fragment(&stain.field, &rank),
            &samples(&stain.field),
        ));
    }
    for m in modules {
        let module = naga::front::wgsl::parse_str(&m)
            .unwrap_or_else(|e| panic!("does not compile: {}", e.emit_to_string(&m)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps)
            .validate(&module)
            .unwrap_or_else(|e| panic!("does not compile: {}", e.emit_to_string(&m)));
    }
}

/// No table of the test's own module is a private array ([`module_of`]'s note), by the parsed module, so any backend's CI
/// refuses one.
fn check_tables(edit: fn(String) -> String) {
    let stain = stain_of(&FINAL);
    let source = edit(module_of(
        &fragment_of(builtin(stain)),
        &samples(&stain.field),
    ));
    let module = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("does not compile: {}", e.emit_to_string(&source)));
    for (_, global) in module.global_variables.iter() {
        assert!(
            global.space != naga::AddressSpace::Private
                || !matches!(module.types[global.ty].inner, naga::TypeInner::Array { .. }),
            "{:?} is a private array",
            global.name
        );
    }
}

#[test]
fn chazy_harness_tables_are_constant() {
    check_tables(|s| s);
}

negative_control!(
    chazy_harness_tables_are_constant,
    "one table made private",
    expected = "is a private array",
    check_tables(|s| s.replace("const FORBIDDEN:", "var<private> FORBIDDEN:"))
);

#[test]
fn chazy_sources_compile() {
    check_compiles(&builtin);
}

negative_control!(
    chazy_sources_compile,
    "a source with a type error does not compile",
    expected = "no fragment",
    check_compiles(&|s| Occupant::Custom(altered(
        &s.source,
        "    return u32(v + 0.5);",
        "    return v;"
    )))
);

// ── collision ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A collision-terminated sample reads collision whatever its detail, `t_end_step` and input: `#DA85B6` in every set.
fn check_collision(source: &dyn Fn(&chazy::Stain) -> Occupant) {
    let gpu = gpu();
    for (stain, set) in every_set() {
        let c: Vec<S> = samples(&stain.field)
            .into_iter()
            .filter(|s| s.state == COLLISION && !s.forbidden)
            .collect();
        assert_eq!(
            c.len(),
            24,
            "a collision of each detail, t_end_step and input"
        );
        let got = shade(&gpu, stain, &source(stain), set, u32::MAX, &c);
        for (s, g) in c.iter().zip(&got) {
            assert_eq!(
                bits(*g),
                bits(linear8([0xDA, 0x85, 0xB6])),
                "{} set {set}: the collision {s:?} draws {g:?}, not #DA85B6",
                stain.field.name
            );
        }
    }
}

#[test]
fn chazy_collision() {
    check_collision(&builtin);
}

negative_control!(
    chazy_collision,
    "a stain that reads a collision's class off its input instead draws other colours",
    expected = "not #DA85B6",
    check_collision(&|s| Occupant::Custom(altered(
        &s.source,
        "    if (ctx.sample.state == STATE_COLLISION) {",
        "    if (false) {"
    )))
);

// ── restyle ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The default of the uniform `name` of `source`'s declaration.
fn default_of(source: &str, name: &str) -> String {
    let line = source
        .lines()
        .find(|l| l.starts_with(&format!("// @uniform {name}:")))
        .unwrap_or_else(|| panic!("no uniform {name}"));
    line.split('=').nth(1).expect("a default").trim().to_owned()
}

/// A swatch change re-styles the view with no new code: the edited stain assembles to the same text, a draw with the
/// swatch's uniform written differs only at its class; and the default is the seven-class stain with every class
/// shown. `code_edit` also changes the code.
fn check_restyle(code_edit: bool) {
    let stain = stain_of(&FINAL);
    assert_eq!(
        stain.sets[0].0, "Chazy's seven",
        "the default set is the seven-class"
    );
    assert_eq!(default_of(&stain.source, "swatch_set"), "0 [0, 2]");
    assert_eq!(
        default_of(&stain.source, "class_mask"),
        "4294967295 [0, 4294967295]"
    );

    let he = default_of(&stain.source, "HE");
    let edited_text = if code_edit {
        altered(
            &stain.source,
            "    if (k == 4u) { return uniforms.HE; }",
            "    if (k == 4u) { return vec3<f32>(1.0, 0.0, 0.0); }",
        )
    } else {
        altered(
            &stain.source,
            &format!("@uniform HE: vec3<f32> = {he}\n"),
            "@uniform HE: vec3<f32> = (0.25, 0.5, 0.125)\n",
        )
    };
    let (before, after) = (
        fragment_of(Occupant::Custom(stain.source.clone())),
        fragment_of(Occupant::Custom(edited_text)),
    );
    // The module keeps a source's declaration lines as comments: they are no code, and a default is one.
    let code = |f: &Fragment| -> String {
        f.source
            .lines()
            .filter(|l| !l.trim_start().starts_with("// @"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        code(&before),
        code(&after),
        "the swatch edit recompiles: the edited stain is other code"
    );

    let gpu = gpu();
    let all = samples(&FINAL);
    let a = draw(&gpu, &before, &[], &all);
    let b = draw(&gpu, &before, &[("HE", vec![0.25, 0.5, 0.125])], &all);
    let mut changed = 0;
    for (s, (x, y)) in all.iter().zip(a.iter().zip(&b)) {
        let class_he =
            matches!(s.state, ESCAPE | BOUNDED | RUNNING) && s.input == 4.0 && !s.forbidden;
        assert_eq!(
            x != y,
            class_he,
            "{s:?} draws {x:?} before the edit and {y:?} after: the edit reaches other than HE"
        );
        changed += usize::from(x != y);
    }
    assert_eq!(changed, 3, "the three HE samples take the edit");
}

#[test]
fn chazy_restyle() {
    check_restyle(false);
}

negative_control!(
    chazy_restyle,
    "an edit that is code, not a uniform, assembles to other text",
    expected = "the swatch edit recompiles",
    check_restyle(true)
);

// ── filter ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// With `shown` the classes shown, those draw their swatch bit for bit and every other class its mute, within 1e-5 of
/// the twin's, and a mute is another colour than its swatch.
fn check_filter(source: &dyn Fn(&chazy::Stain) -> Occupant, stain: &chazy::Stain, shown: &[u32]) {
    let gpu = gpu();
    let mask = palette::mask(shown);
    let running: Vec<S> = codes(&stain.field)
        .into_iter()
        .map(|c| s(RUNNING, c))
        .collect();
    let got = shade(&gpu, stain, &source(stain), 0, mask, &running);
    for (k, (g, s)) in got.iter().zip(&running).enumerate() {
        let swatch = stain.swatch(0, k as u32).linear.map(|c| c as f32);
        if shown.contains(&(k as u32)) {
            assert_eq!(
                bits(*g),
                bits(swatch),
                "the shown class {k} ({s:?}) is not its swatch"
            );
        } else {
            let muted = palette::mute(stain.swatch(0, k as u32).linear).map(|c| c as f32);
            assert!(
                (0..3).all(|c| (g[c] - muted[c]).abs() <= 1e-5),
                "the hidden class {k} ({s:?}) draws {g:?}, not its mute {muted:?}"
            );
            assert!(
                (0..3).any(|c| (g[c] - swatch[c]).abs() > 1e-3),
                "the hidden class {k} ({s:?}) is not muted"
            );
        }
    }
    agree(stain, 0, mask, &running, &got, 1e-5);
}

#[test]
fn chazy_filter() {
    check_filter(&builtin, stain_of(&FINAL), &[4, 5]);
    check_filter(&builtin, stain_of(&STATUS), &[0, 1]);
    check_filter(&builtin, stain_of(&STRUCTURE_SHOWN), &[1, 4]);
}

negative_control!(
    chazy_filter,
    "a stain that ignores the class mask leaves every hidden class unmuted",
    expected = "not its mute",
    check_filter(
        &|s| Occupant::Custom(altered(
            &s.source,
            "cat_filter(chazy_swatch(k), k, uniforms.class_mask)",
            "chazy_swatch(k)"
        )),
        stain_of(&FINAL),
        &[4, 5]
    )
);

// ── ranks ───────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The classes of `f` by rank, darkest first, as labels.
fn by_rank(f: &Field) -> Vec<&'static str> {
    let mut c = f.classes.to_vec();
    c.sort_by_key(|c| c.rank);
    c.iter()
        .map(|c| {
            if c.code == 0 && f.name == FINAL.name {
                "B"
            } else {
                c.label
            }
        })
        .collect()
}

/// `f`'s rank WGSL: `chazy_rank(code)`, from the table, so the test's modes read what the twin has.
fn rank_wgsl(f: &Field, rank: &dyn Fn(u32) -> u32) -> String {
    let k = f.k();
    let list: Vec<String> = (0..k).map(|c| format!("{}u", rank(c))).collect();
    format!(
        "fn chazy_rank(ctx: Ctx) -> u32 {{\n    var r = array<u32, {k}>({});\n    let v = ctx.inputs[0].x;\n    \
         return r[u32(clamp(v, 0.0, {}.0))];\n}}\n",
        list.join(", "),
        k - 1
    )
}

/// A white colour: replace-L then takes its lightness from the value alone.
const WHITE: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }\n";

/// Greyscale mode: a white colour, brightness `(r + ½)/K`, replace-L: each sample is `OKLab(L = B, 0, 0)`.
fn grey_fragment(f: &Field, rank: &dyn Fn(u32) -> u32) -> Fragment {
    let brightness = format!(
        "{}fn value(ctx: Ctx) -> f32 {{ return (f32(chazy_rank(ctx)) + 0.5) / {}.0; }}\n",
        rank_wgsl(f, rank),
        f.k()
    );
    let nodes = vec![
        node(Kind::Source, Occupant::Field("ftle".to_owned()), &[]),
        node(Kind::Map, Occupant::Custom(WHITE.to_owned()), &[Some(0)]),
        node(Kind::Map, Occupant::Custom(brightness), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("replace_l".to_owned()),
            &[Some(1), Some(2)],
        ),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ];
    let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("no graph: {e}"));
    assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("no fragment: {e}"))
}

/// Hue mode: the class's rank on the hue wheel at `t = r/K`, brightness None.
fn hue_fragment(f: &Field, rank: &dyn Fn(u32) -> u32) -> Fragment {
    let colour = format!(
        "{}fn colour(ctx: Ctx) -> vec3<f32> {{ return hue_wheel(f32(chazy_rank(ctx)) / {}.0); }}\n",
        rank_wgsl(f, rank),
        f.k()
    );
    let nodes = vec![
        node(Kind::Source, Occupant::Field("ftle".to_owned()), &[]),
        node(Kind::Map, Occupant::Custom(colour), &[Some(0)]),
        node(Kind::Map, Occupant::None, &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("replace_l".to_owned()),
            &[Some(1), Some(2)],
        ),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ];
    let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("no graph: {e}"));
    assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("no fragment: {e}"))
}

/// Greyscale and hue renders of every class of `f` take `rank` and match the twin's `(r + ½)/K` and `r/K`.
fn check_modes(f: &Field, rank: &dyn Fn(u32) -> u32) {
    let gpu = gpu();
    let running: Vec<S> = codes(f).into_iter().map(|c| s(RUNNING, c)).collect();
    let grey = draw(&gpu, &grey_fragment(f, rank), &[], &running);
    let hue = draw(&gpu, &hue_fragment(f, rank), &[], &running);
    for (k, (g, h)) in grey.iter().zip(&hue).enumerate() {
        let k = k as u32;
        let want_g = space::oklab_to_linear([f.grey(k), 0.0, 0.0]).map(|c| c as f32);
        let want_h = present::hue_wheel(f.turn(k)).map(|c| c as f32);
        assert!(
            (0..3).all(|c| (g[c] - want_g[c]).abs() <= 1e-5),
            "{} class {k}: greyscale draws {g:?}, lightness (r + ½)/K is {want_g:?}",
            f.name
        );
        assert!(
            (0..3).all(|c| (h[c] - want_h[c]).abs() <= 1e-5),
            "{} class {k}: hue mode draws {h:?}, t = r/K is {want_h:?}",
            f.name
        );
    }
}

/// The ranks are a permutation of `0..K` and `chazy_final`'s are the stated order, at named inputs.
fn check_rank_table(f: &Field, order: &[&str]) {
    assert_eq!(by_rank(f), order, "{}: the order by rank", f.name);
    let mut ranks: Vec<u32> = f.classes.iter().map(|c| c.rank).collect();
    ranks.sort_unstable();
    assert_eq!(
        ranks,
        (0..f.k()).collect::<Vec<_>>(),
        "{}: ranks are no permutation",
        f.name
    );
}

#[test]
fn chazy_rank() {
    check_rank_table(
        &FINAL,
        &["B", "OS", "PE", "HE", "P", "HP", "H", "collision"],
    );
    // Named inputs: H, code 1, rank 6; B, code 0, rank 0; collision, code 7, rank 7.
    assert_eq!(FINAL.rank(1), 6);
    assert_eq!(FINAL.grey(1), 6.5 / 8.0);
    assert_eq!(FINAL.turn(1), 0.75);
    assert_eq!(FINAL.grey(0), 0.5 / 8.0);
    assert_eq!(FINAL.grey(7), 7.5 / 8.0);
    check_rank_table(
        &STATUS,
        &[
            "B-so-far",
            "B-stable",
            "excursion",
            "OS-candidate",
            "transient",
            "committed",
            "collision",
        ],
    );
    check_rank_table(
        &chazy::CLASS,
        &[
            "B-so-far",
            "B-stable",
            "excursion",
            "OS-candidate",
            "transient",
            "PE",
            "HE",
            "P",
            "HP",
            "H",
        ],
    );
    check_rank_table(
        &chazy::STRUCTURE,
        &["oscillatory", "interacting", "hierarchy", "dispersal"],
    );
}

negative_control!(
    chazy_rank,
    "a table that ranks the classes in code order is not the stated order",
    expected = "the order by rank",
    check_rank_table(
        &FINAL,
        &["B", "H", "HP", "P", "HE", "PE", "OS", "collision"]
    )
);

#[test]
fn chazy_rank_modes() {
    for f in [&FINAL, &STATUS] {
        check_modes(f, &|c| f.rank(c));
    }
}

negative_control!(
    chazy_rank_modes,
    "greyscale and hue modes that take the class code for its rank draw other lightnesses",
    expected = "greyscale draws",
    check_modes(&FINAL, &|c| c)
);

/// §10.9 writes each field's order: a line `` `chazy_status`: a, b, … `` darkest first.
fn check_doc(f: &Field, doc: &str) {
    let key = format!("`{}`: ", f.name);
    let line = doc
        .lines()
        .find(|l| l.trim_start_matches("- ").starts_with(&key))
        .unwrap_or_else(|| panic!("§10.9 does not write the order of {}", f.name));
    let order: Vec<&str> = line
        .split(&key)
        .nth(1)
        .expect("an order")
        .trim_end_matches('.')
        .split(", ")
        .collect();
    assert_eq!(
        order,
        by_rank(f),
        "§10.9's order of {} is not the code's",
        f.name
    );
}

fn drilldown() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design/principia_dd_chazy_final_motion.md");
    let text = std::fs::read_to_string(path).expect("the drill-down");
    let start = text.find("### 10.9").expect("§10.9");
    text[start..text.find("### 10.10").expect("§10.10")].to_owned()
}

#[test]
fn chazy_rank_is_written_in_the_drilldown() {
    let doc = drilldown();
    for f in [&FINAL, &STATUS, &chazy::CLASS, &chazy::STRUCTURE] {
        check_doc(f, &doc);
    }
}

negative_control!(
    chazy_rank_is_written_in_the_drilldown,
    "a section that gives chazy_status in its field order is not its rank",
    expected = "is not the code's",
    check_doc(
        &STATUS,
        "- `chazy_status`: committed, B-stable, B-so-far, excursion, transient, OS-candidate, collision."
    )
);

// ── palette separation ──────────────────────────────────────────────────────────────────────────────────────────────

const SIMULATIONS: [Option<CvdMode>; 4] = [
    None,
    Some(CvdMode::Deuteranopia),
    Some(CvdMode::Protanopia),
    Some(CvdMode::Tritanopia),
];

fn oklab_distance(a: Rgb, b: Rgb) -> f64 {
    let (p, q) = (present::linear_to_oklab(a), present::linear_to_oklab(b));
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}

/// What the screen shows of `c` under `mode`, simulated, then clamped to [0, 1] as the pass writes it.
fn seen(mode: Option<CvdMode>, c: Rgb) -> Rgb {
    match mode {
        None => c,
        Some(m) => cvd::simulate(m, c).map(|x| x.clamp(0.0, 1.0)),
    }
}

/// τ: the OKLab distance from `#FF00FF` to `#E034C6`, the smallest gap two colours may have and still be told apart.
fn tau() -> f64 {
    oklab_distance(palettes::hex(0xFF00FF), palettes::hex(0xE034C6))
}

/// The styles: the hatch's two, the not-yet grey and the stipple's dot.
fn styles() -> Vec<Rgb> {
    let [violet, cyan] = prelude::hatch().colours;
    vec![
        present::srgb8(violet),
        present::srgb8(cyan),
        present::not_yet(),
        present::not_yet_dot(),
    ]
}

/// The tightest pair of `palette` and the tightest distance of an entry to a style, both as seen under `mode`.
fn measure(mode: Option<CvdMode>, palette: &[Rgb]) -> (f64, f64) {
    let seen_p: Vec<Rgb> = palette.iter().map(|&c| seen(mode, c)).collect();
    let mut within = f64::INFINITY;
    for i in 0..seen_p.len() {
        for j in i + 1..seen_p.len() {
            within = within.min(oklab_distance(seen_p[i], seen_p[j]));
        }
    }
    let styles: Vec<Rgb> = styles().into_iter().map(|c| seen(mode, c)).collect();
    let against = seen_p
        .iter()
        .flat_map(|&p| styles.iter().map(move |&s| oklab_distance(p, s)))
        .fold(f64::INFINITY, f64::min);
    (within, against)
}

fn of(hexes: &[u32]) -> Vec<Rgb> {
    hexes.iter().map(|&h| palettes::hex(h)).collect()
}

/// §11.2.1: each palette's tightest pair and tightest style distance under none, deuteranopia, protanopia and
/// tritanopia, rounded to three places.
const EXPECTED: [(&str, [(f64, f64); 4]); 5] = [
    (
        "seven-class",
        [
            (0.083, 0.137),
            (0.002, 0.074),
            (0.046, 0.057),
            (0.014, 0.062),
        ],
    ),
    (
        "status",
        [
            (0.114, 0.111),
            (0.070, 0.018),
            (0.065, 0.034),
            (0.035, 0.085),
        ],
    ),
    (
        "four families",
        [
            (0.110, 0.137),
            (0.015, 0.074),
            (0.086, 0.057),
            (0.032, 0.085),
        ],
    ),
    (
        "Okabe–Ito",
        [
            (0.041, 0.121),
            (0.041, 0.035),
            (0.041, 0.050),
            (0.041, 0.094),
        ],
    ),
    (
        "structure hues",
        [
            (0.110, 0.137),
            (0.015, 0.074),
            (0.077, 0.057),
            (0.027, 0.062),
        ],
    ),
];

/// The palettes as the stains draw them: the seven-class, the four families and Okabe–Ito from the final-motion
/// source, the status map from its own, and the structure hues (the structure stain is another task's): §10.5.2's
/// four hues with collision.
fn palettes_measured() -> Vec<(&'static str, Vec<Rgb>)> {
    let set =
        |s: &chazy::Stain, i: usize| -> Vec<Rgb> { s.sets[i].1.iter().map(|w| w.linear).collect() };
    let (f, st) = (stain_of(&FINAL), stain_of(&STATUS));
    vec![
        ("seven-class", set(f, 0)),
        ("status", set(st, 0)),
        ("four families", set(f, 1)),
        ("Okabe–Ito", set(f, 2)),
        (
            "structure hues",
            of(&[0x14BBC2, 0xE4896A, 0xA497EA, 0x7BB76E, 0xDA85B6]),
        ),
    ]
}

/// Prints every measurement and checks each against `expected` to 0.0005.
fn check_separation(expected: &[(&str, [(f64, f64); 4])]) {
    let tau = tau();
    eprintln!("τ = {tau:.4}");
    for ((name, palette), (want_name, want)) in palettes_measured().iter().zip(expected) {
        assert_eq!(name, want_name);
        for (mode, (w_within, w_against)) in SIMULATIONS.iter().zip(want) {
            let (within, against) = measure(*mode, palette);
            eprintln!("{name} / {mode:?}: tightest pair {within:.4}, tightest style {against:.4}");
            assert!(
                (within - w_within).abs() <= 0.0005,
                "{name} / {mode:?}: tightest pair {within:.4}, §11.2.1 says {w_within:.3}"
            );
            assert!(
                (against - w_against).abs() <= 0.0005,
                "{name} / {mode:?}: tightest style distance {against:.4}, §11.2.1 says {w_against:.3}"
            );
        }
    }
}

#[test]
fn chazy_palette_separation() {
    check_separation(&EXPECTED);
}

negative_control!(
    chazy_palette_separation,
    "a table that says the seven-class H / HP are τ apart fails against the measurement",
    expected = "tightest pair",
    {
        let mut e = EXPECTED;
        e[0].1[0].0 = 0.101;
        check_separation(&e);
    }
);

/// The claims the task states: status and four families clear τ unsimulated, within and against the styles; the
/// seven-class is below τ by H / HP and clears the styles; Okabe–Ito's P / collision is 0.041 in every view, and
/// without collision the seven clear 0.170 unsimulated and 0.079 simulated; every entry is at least τ from the
/// styles unsimulated in the seven (0.137), Okabe–Ito (0.121) and four families (0.137).
fn check_claims(tau: f64) {
    let all = palettes_measured();
    let m = |name: &str, mode: Option<CvdMode>| {
        measure(
            mode,
            &all.iter().find(|(n, _)| *n == name).expect("a palette").1,
        )
    };
    for name in ["status", "four families"] {
        let (within, against) = m(name, None);
        assert!(
            within > tau && against > tau,
            "{name} does not clear τ unsimulated: {within:.4}, {against:.4}"
        );
    }
    let (seven, _) = m("seven-class", None);
    assert!(
        seven < tau,
        "the seven-class is not below τ within itself: {seven:.4}"
    );
    for name in ["seven-class", "Okabe–Ito", "four families"] {
        let (_, against) = m(name, None);
        assert!(
            against > tau,
            "{name}: an entry is within τ of a style: {against:.4}"
        );
    }
    for mode in SIMULATIONS {
        let (within, _) = m("Okabe–Ito", mode);
        assert!(
            (within - 0.041).abs() <= 0.0005,
            "P / collision is {within:.4} under {mode:?}"
        );
    }
    let oi = &all
        .iter()
        .find(|(n, _)| *n == "Okabe–Ito")
        .expect("Okabe–Ito")
        .1;
    let seven_oi = &oi[..7];
    let (within, _) = measure(None, seven_oi);
    assert!(
        (within - 0.170).abs() <= 0.0005,
        "without collision: {within:.4}"
    );
    for mode in &SIMULATIONS[1..] {
        let (within, _) = measure(*mode, seven_oi);
        assert!(
            within >= 0.079 - 0.0005,
            "without collision under {mode:?}: {within:.4}"
        );
    }
}

#[test]
fn chazy_palette_separation_claims() {
    check_claims(tau());
}

negative_control!(
    chazy_palette_separation_claims,
    "a τ twice as large leaves the status and four-family palettes short of it",
    expected = "does not clear τ unsimulated",
    check_claims(2.0 * tau())
);
