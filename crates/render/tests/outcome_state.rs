//! The outcome state and detail views (TASK-M1-10, as R-444 to R-447 change them, TASK-M2-32): the outcome palette,
//! the built-in colour `outcome_state` (`shaders/wgsl/frag/colour/outcome_state.wgsl`; colour_composition §1.4; R-77,
//! R-444 to R-447), and the debug catalogue's `state` and `detail` views, rendered through the golden harness's scenes
//! (`validation::golden_scene`, `m1-outcome` and `debug-views`):
//! - REQ-COL-002: one sample per class renders exactly §1.4's sRGB values, the nine classes physical outcomes only; a
//!   collision and a triple collision at `t_end_step == 0` their own classes' colours (R-445); running, `sim_failed`
//!   of each `detail` and the reserved codes `#141418` (R-446); `decode_failed` of each `detail` and a forbidden-region
//!   sample the canvas background the harness records (R-511, R-467; REQ-COL-101, REQ-COL-108); the swatches are the occupant's params, both sets', and editing one changes only its class
//!   (`outcome_palette_*`).
//! - REQ-COL-004: the `detail` legend switches per state, and the view draws each state's segment from it
//!   (`detail_legend_per_state`).
//! - REQ-TOOL-021: the raw `state` view shows six distinct `dbg_cat` colours for the six states
//!   (`state_view_six_colours`).
//! - REQ-TOOL-022: escapes of different bodies render different colours, in the outcome palette and the `detail` view:
//!   `detail` is read, not dropped (`three_colours_regression`).
//! - REQ-GUI-188: each swatch's label is the one conversion module's class name of its `state` and `detail`, and of
//!   every sample its class takes; no swatch label and no key of the outcome legend's segments shows an internal id,
//!   "body 0" or "pair " and a digit (`display_names_swatch_labels_*`, the render half of `ledger`'s `display_names`,
//!   which the ledger, the build DAG's root, cannot reach).
//! - REQ-RENDER-017: a synthetic RUNNING sample renders its palette colour, bounded / nothing yet's `#141418` (R-446),
//!   not discarded and not blank (`running_is_coloured`).
//!
//! REQ-COL-062's proposal evidence for the triple swatches `#D6A1FF` and `#000097` (TASK-M1-10, confirmed by R-433)
//! leaves with them: R-445 gives the triple outcomes `#F29620` and `#611597`, and their evidence is REQ-COL-104's
//! (`tests/outcome_view.rs`, `outcome_palette_separation`).
//!
//! Each GPU check takes a render, so its control runs it on the render of an altered occupant and shows it fails
//! (pitfalls §9). Each test registers its negative control (R-176).

use ledger::display;
use ledger::gen::catalogue;
use render::assemble::Declaration;
use render::colour::outcome::{self, SWATCHES};
use render::present::{self, Rgb};
use validation::golden_scene::{scene, Scene, OUTCOME_EDIT, OUTCOME_FORBIDDEN, OUTCOME_SAMPLES};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The largest per-channel difference, linear RGB, between a computed pixel (the hatch, a `dbg_cat` colour) and its
/// CPU twin, as `numeric_views.rs` allows.
const TOL: f64 = 1e-5;

/// colour_composition §1.4's table, as written there (R-444, R-445; the names as shown, R-449): each class's label and
/// its sRGB, in the table's order.
const SECTION_1_4: [(&str, u32); 9] = [
    ("bounded / nothing yet", 0x141418),
    ("collision 1–2", 0xDE2D2D),
    ("collision 1–3", 0x2EBC4E),
    ("collision 2–3", 0x3462E0),
    ("triple collision", 0xF29620),
    ("escape body 1", 0xF0DE32),
    ("escape body 2", 0xE034C6),
    ("escape body 3", 0x30C8DC),
    ("triple ejection", 0x611597),
];

/// colour_composition §1.4's OKLab-uniform variant (R-447), as written there, bounded `#141418` with it, in the first
/// table's order.
const VARIANT_1_4: [(&str, u32); 9] = [
    ("bounded / nothing yet", 0x141418),
    ("collision 1–2", 0xE7857A),
    ("collision 1–3", 0x6EB976),
    ("collision 2–3", 0x7FA2F2),
    ("triple collision", 0xD99349),
    ("escape body 1", 0xB3A841),
    ("escape body 2", 0xD486C3),
    ("escape body 3", 0x09B9CD),
    ("triple ejection", 0xB790E2),
];

fn hex(h: u32) -> [u8; 3] {
    [(h >> 16) as u8, (h >> 8) as u8, h as u8]
}

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn named(name: &str) -> Scene {
    scene(name).unwrap_or_else(|e| panic!("{e}"))
}

fn render(h: &GpuHarness, s: &Scene) -> Vec<[f32; 4]> {
    s.render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// `s` rendered with its colour occupant's WGSL `from` replaced by `to`: a control's altered occupant.
#[cfg(feature = "controls")]
fn render_altered(h: &GpuHarness, s: &Scene, source: &str, from: &str, to: &str) -> Vec<[f32; 4]> {
    assert!(source.contains(from), "the occupant has no `{from}`");
    s.render_colour(h.device(), h.queue(), &source.replace(from, to))
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The generated view of `field`, as the registry scans it.
#[cfg(feature = "controls")]
fn view_source(field: &str) -> String {
    let id = format!("debug/generated/{field}");
    render::registry::registry()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|e| e.id == id)
        .map(|e| e.source)
        .unwrap_or_else(|| panic!("no registry entry `{id}`"))
}

/// Sample `i`'s pixels in `image`, with their positions.
fn tile(s: &Scene, image: &[[f32; 4]], i: u32) -> Vec<((u32, u32), [f32; 4])> {
    let (width, _) = s.size();
    s.pixels(i)
        .into_iter()
        .map(|(x, y)| ((x, y), image[(y * width + x) as usize]))
        .collect()
}

/// A linear channel, encoded to 8-bit sRGB, rounded.
fn encode8(c: f32) -> u8 {
    (present::linear_to_srgb(f64::from(c)).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// What a sample of the outcome scene must show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    /// A swatch: every pixel exactly the f32 nearest the sRGB decode of this 8-bit code, so it encodes back to it.
    Srgb(u32),
    /// The canvas background the harness records, exactly: a `decode_failed` sample (R-511) or one in a forbidden
    /// chart region (R-467).
    Background,
}

/// The outcome scene's samples' wants, in [`OUTCOME_SAMPLES`]' order, from §1.4's table: bounded, the collisions per
/// pair, the triple collision, the escapes per body, the triple ejection; the collision of pair 2 at t = 0 in collision
/// 1–2's red and the triple collision at t = 0 in its orange (R-445); running, `sim_failed` of each `detail` and the
/// reserved codes in `#141418` (R-446); `decode_failed` of each `detail` and the forbidden sample the background
/// (R-511, R-467).
fn outcome_wants() -> Vec<Want> {
    let c = |k: usize| Want::Srgb(SECTION_1_4[k].1);
    let mut out: Vec<Want> = (0..9).map(c).collect();
    out.extend([c(1), c(4)]);
    out.extend([c(0); 5]);
    out.extend([Want::Background; 4]);
    out.extend([c(0); 2]);
    assert_eq!(
        out.len(),
        OUTCOME_FORBIDDEN as usize,
        "the forbidden sample is last"
    );
    out.push(Want::Background);
    assert_eq!(out.len(), OUTCOME_SAMPLES.len(), "a want per sample");
    out
}

/// Checks that every sample of the outcome scene `s`'s `image` shows `wants`' colour, and alpha 1: a swatch exactly
/// (its f32 bits, the declared default's, and its 8-bit sRGB code), the background exactly, its f32 bits the recorded
/// value's.
fn check_outcome(s: &Scene, image: &[[f32; 4]], wants: &[Want]) {
    assert_eq!(wants.len(), OUTCOME_SAMPLES.len());
    for (i, want) in wants.iter().enumerate() {
        let i = i as u32;
        for ((x, y), got) in tile(s, image, i) {
            assert_eq!(got[3], 1.0, "sample {i} pixel ({x}, {y}): alpha {}", got[3]);
            let ok = match *want {
                Want::Srgb(h) => {
                    let exact = present::srgb8(hex(h)).map(|c| c as f32);
                    [got[0], got[1], got[2]] == exact
                        && [got[0], got[1], got[2]].map(encode8) == hex(h)
                }
                Want::Background => [got[0], got[1], got[2]] == present::canvas_background(),
            };
            assert!(
                ok,
                "sample {i} {:?} pixel ({x}, {y}) is {got:?}, not {want:?}",
                OUTCOME_SAMPLES[i as usize]
            );
        }
    }
}

fn near(got: [f32; 4], want: Rgb) -> bool {
    (0..3).all(|c| (f64::from(got[c]) - want[c]).abs() <= TOL)
}

#[test]
fn outcome_palette_classes_render_section_1_4() {
    let s = named("outcome");
    check_outcome(&s, &render(&gpu(), &s), &outcome_wants());
}

negative_control!(
    outcome_palette_classes_render_section_1_4,
    "an occupant drawing escape body 2 in escape body 3's swatch renders not §1.4's value",
    expected = "pixel (48, 0) is",
    {
        let h = gpu();
        let s = named("outcome");
        let image = render_altered(
            &h,
            &s,
            outcome::source(),
            "select(uniforms.escape_body_1, uniforms.oklab_escape_body_1, v)",
            "select(uniforms.escape_body_2, uniforms.oklab_escape_body_2, v)",
        );
        check_outcome(&s, &image, &outcome_wants());
    }
);

/// Checks that the outcome scene `base` and its edited twin `edited` differ only at the samples of the class the edit
/// names, `edited_samples`, which show the edit's colour exactly.
fn check_edit(s: &Scene, base: &[[f32; 4]], edited: &[[f32; 4]], edited_samples: &[u32]) {
    let (_, colour) = OUTCOME_EDIT;
    let want = present::srgb8(colour).map(|c| c as f32);
    for i in 0..OUTCOME_SAMPLES.len() as u32 {
        for (((x, y), a), (_, b)) in tile(s, base, i).into_iter().zip(tile(s, edited, i)) {
            if edited_samples.contains(&i) {
                assert!(
                    [b[0], b[1], b[2]] == want && a != b,
                    "sample {i} pixel ({x}, {y}) is {b:?}, not the edit {want:?}"
                );
            } else {
                assert_eq!(a, b, "sample {i} pixel ({x}, {y}) changed with the edit");
            }
        }
    }
}

#[test]
fn outcome_palette_edit_changes_only_its_class() {
    let h = gpu();
    let (base, edited) = (named("outcome"), named("outcome_edited"));
    let (param, _) = OUTCOME_EDIT;
    assert_eq!(param, "escape_body_1");
    assert_eq!(
        edited.params().unwrap_or_else(|e| panic!("{e}")),
        vec![(param.to_owned(), present::srgb8(OUTCOME_EDIT.1).to_vec())],
        "the edit is a node param"
    );
    let samples: Vec<u32> = OUTCOME_SAMPLES
        .iter()
        .enumerate()
        .filter(|(_, s)| **s == ("escape", 1, 120))
        .map(|(i, _)| i as u32)
        .collect();
    assert_eq!(samples, [6], "one sample of the body-1 escape's class");
    check_edit(&base, &render(&h, &base), &render(&h, &edited), &samples);
}

negative_control!(
    outcome_palette_edit_changes_only_its_class,
    "the edit expected at the body-0 escape's sample instead fails",
    expected = "sample 5 pixel (40, 0) is",
    {
        let h = gpu();
        let (base, edited) = (named("outcome"), named("outcome_edited"));
        check_edit(&base, &render(&h, &base), &render(&h, &edited), &[5]);
    }
);

/// Checks that the occupant's declared params are the set selector, `swatch_set`, a `u32` in `[0, 1]` defaulting to
/// 0, the sRGB palette (REQ-COL-103), then `swatches` and `variant`, the two sets, each default the f32 nearest its sRGB
/// decode, then the categorical filter's class mask, a `u32` defaulting to every class shown (REQ-COL-019;
/// TASK-M7-08); that `swatches` are §1.4's table and `variant` its OKLab-uniform table, labels as shown (R-449), none still a
/// proposal; and that `outcome::SETS` holds them in that order.
fn check_declared(swatches: &[outcome::Swatch], variant: &[outcome::Swatch]) {
    let d = Declaration::parse(outcome::source()).unwrap_or_else(|e| panic!("{e:?}"));
    let (set, rest) = d
        .uniforms
        .split_first()
        .expect("the occupant declares params");
    assert_eq!(
        (set.name.as_str(), set.ty, set.default.as_slice(), set.range),
        (
            outcome::set_param(),
            render::assemble::UniformType::U32,
            &[0.0][..],
            Some((0.0, 1.0))
        ),
        "the set selector"
    );
    let (mask, rest) = rest.split_last().expect("the occupant declares params");
    assert_eq!(
        (mask.name.as_str(), mask.ty, mask.default.as_slice()),
        (
            render::colour::palette::MASK_PARAM,
            render::assemble::UniformType::U32,
            &[f64::from(render::colour::palette::ALL)][..]
        ),
        "the class mask"
    );
    let all: Vec<&outcome::Swatch> = swatches.iter().chain(variant).collect();
    let names: Vec<&str> = rest.iter().map(|u| u.name.as_str()).collect();
    let params: Vec<&str> = all.iter().map(|s| s.param).collect();
    assert_eq!(names, params, "the occupant's params are the swatches");
    for (u, s) in rest.iter().zip(&all) {
        let want = present::srgb8(s.srgb8).map(|c| c as f32);
        let got: Vec<f32> = u.default.iter().map(|&v| v as f32).collect();
        assert_eq!(
            got, want,
            "`{}`'s default is not {:02X?} decoded",
            s.param, s.srgb8
        );
    }
    for (table, set) in [(SECTION_1_4, swatches), (VARIANT_1_4, variant)] {
        let got: Vec<_> = set.iter().map(|s| (s.label, s.srgb8, s.proposed)).collect();
        let want: Vec<_> = table.iter().map(|&(l, h)| (l, hex(h), false)).collect();
        assert_eq!(got, want, "a set is not §1.4's table");
    }
    assert_eq!(
        outcome::SETS
            .iter()
            .map(|(name, set)| (*name, set.to_vec()))
            .collect::<Vec<_>>(),
        [
            ("sRGB palette", swatches.to_vec()),
            ("OKLab-uniform", variant.to_vec())
        ],
        "the named sets, the sRGB palette first, the default"
    );
}

#[test]
fn outcome_palette_swatches_are_the_occupants_params() {
    check_declared(&*SWATCHES, &*outcome::OKLAB_UNIFORM);
    assert_eq!(
        render::registry::named(render::assemble::Kind::Colour, outcome::name())
            .ok()
            .map(|e| e.source.as_str()),
        Some(outcome::source()),
        "the occupant is the built-in colour `{}`",
        outcome::name()
    );
}

negative_control!(
    outcome_palette_swatches_are_the_occupants_params,
    "a swatch one 8-bit step off its declared default must fail",
    expected = "`escape_body_2`'s default is not",
    {
        let mut swatches = *SWATCHES;
        swatches[7].srgb8[2] += 1;
        check_declared(&swatches, &*outcome::OKLAB_UNIFORM);
    }
);

// ── REQ-RENDER-017: a RUNNING sample is coloured like any class ──────────────────────────────────────────────────────

/// The outcome scene's running sample.
fn running_sample() -> u32 {
    OUTCOME_SAMPLES
        .iter()
        .position(|s| s.0 == "running")
        .map(|i| i as u32)
        .unwrap_or_else(|| panic!("the outcome scene has no running sample"))
}

/// Checks that the running sample of `image` is drawn, alpha 1, in bounded / nothing yet's swatch, `#141418` (R-446):
/// neither blank (black, or the clear colour) nor any other class's colour.
fn check_running(s: &Scene, image: &[[f32; 4]]) {
    let i = running_sample();
    assert_eq!(
        s.read(i).state,
        outcome::code("running"),
        "a RUNNING sample"
    );
    let want = present::srgb8(hex(0x141418)).map(|c| c as f32);
    for ((x, y), got) in tile(s, image, i) {
        assert!(
            got[3] == 1.0 && got[..3] == want && got[..3] != [0.0; 3],
            "the running sample's pixel ({x}, {y}) is {got:?}, not bounded / nothing yet's {want:?}"
        );
    }
}

#[test]
fn running_is_coloured() {
    let s = named("outcome");
    check_running(&s, &render(&gpu(), &s));
}

negative_control!(
    running_is_coloured,
    "an occupant drawing a running sample blank must fail",
    expected = "the running sample's pixel (88, 0)",
    {
        let s = named("outcome");
        let image = render_altered(
            &gpu(),
            &s,
            outcome::source(),
            "    return select(uniforms.bounded, uniforms.oklab_bounded, v);",
            "    return vec3<f32>(0.0, 0.0, 0.0);",
        );
        check_running(&s, &image);
    }
);

// ── REQ-TOOL-022: the three-colours regression ───────────────────────────────────────────────────────────────────

/// The colour of sample `i`'s first pixel.
fn first(s: &Scene, image: &[[f32; 4]], i: u32) -> [f32; 4] {
    tile(s, image, i)[0].1
}

/// Checks that the samples `samples` of `image` render pairwise different colours.
fn check_distinct(s: &Scene, image: &[[f32; 4]], samples: &[u32], what: &str) {
    for (k, &a) in samples.iter().enumerate() {
        for &b in &samples[k + 1..] {
            assert_ne!(
                first(s, image, a),
                first(s, image, b),
                "{what}: samples {a} and {b} render the same colour"
            );
        }
    }
}

/// The outcome scene's escapes, bodies 0, 1, 2 and all three (shown escape body 1, 2, 3 and triple ejection), and the
/// `detail` view scene's escapes and collisions, each by `detail` code.
const OUTCOME_ESCAPES: [u32; 4] = [5, 6, 7, 8];
const DETAIL_ESCAPES: [u32; 4] = [0, 1, 2, 3];
const DETAIL_COLLISIONS: [u32; 4] = [4, 5, 6, 7];

#[test]
fn three_colours_regression() {
    let h = gpu();
    let s = named("outcome");
    for (k, &i) in OUTCOME_ESCAPES.iter().enumerate() {
        assert_eq!(OUTCOME_SAMPLES[i as usize].0, "escape");
        assert_eq!(s.read(i).detail, k as u32, "sample {i} escapes body {k}");
    }
    check_distinct(&s, &render(&h, &s), &OUTCOME_ESCAPES, "the outcome palette");
    let d = named("detail_view");
    let image = render(&h, &d);
    check_distinct(&d, &image, &DETAIL_ESCAPES, "the detail view's escapes");
    check_distinct(
        &d,
        &image,
        &DETAIL_COLLISIONS,
        "the detail view's collisions",
    );
}

negative_control!(
    three_colours_regression,
    "a detail view that drops `detail` renders every escape alike",
    expected = "the detail view's escapes: samples 0 and 1 render the same colour",
    {
        let d = named("detail_view");
        let source = view_source("detail");
        let image = render_altered(
            &gpu(),
            &d,
            &source,
            "let d = ctx.sample.detail;",
            "let d = 0u;",
        );
        check_distinct(&d, &image, &DETAIL_ESCAPES, "the detail view's escapes");
    }
);

// ── REQ-COL-004: the detail legend switches per state ────────────────────────────────────────────────────────────

/// The `detail` legend payload §2 gives each state code 0–7, as a person reads it (R-449): escape a body, shown 1-based,
/// collision a pair by its two bodies, smaller first, never its pair id (pair `k` the side opposite body `k`, R-22),
/// `3` all three, the failure states their categories; none for bounded, running and the reserved codes.
fn section_2_legend(state: u32) -> Option<Vec<&'static str>> {
    match state {
        0 => Some(vec![
            "escape body 1",
            "escape body 2",
            "escape body 3",
            "triple ejection",
        ]),
        2 => Some(vec![
            "collision 2–3",
            "collision 1–3",
            "collision 1–2",
            "triple collision",
        ]),
        4 => Some(vec![
            "sim_failed: NaN in state",
            "sim_failed: Inf/overflow in state",
            "sim_failed: non-finite derived quantity",
            "sim_failed: reserved",
        ]),
        5 => Some(vec![
            "decode_failed: non-finite decode output",
            "decode_failed: degenerate configuration",
            "decode_failed: invalid mass construction",
            "decode_failed: other/reserved",
        ]),
        _ => None,
    }
}

/// The ledger's legend for state code `state`: its segment's labels.
fn ledger_legend(state: u32) -> Option<Vec<String>> {
    catalogue::detail_segment(state).map(|s| s.classes.into_iter().map(|c| c.label).collect())
}

/// Checks that `legend` gives each state code 0–7 payload §2's legend.
fn check_legend(legend: impl Fn(u32) -> Option<Vec<String>>) {
    for state in 0..8 {
        let want = section_2_legend(state).map(|l| l.iter().map(|x| (*x).to_owned()).collect());
        assert_eq!(legend(state), want, "state {state}'s detail legend");
    }
}

/// Checks that the `detail` view scene's `image` draws each sample in its legend class's colour, from the ledger's
/// segments: `dbg_cat(class, n)`, and blank where the state has no segment; the sixteen classes distinct.
fn check_view_is_legend(s: &Scene, image: &[[f32; 4]]) {
    let n = catalogue::detail_classes();
    assert_eq!(n, 17, "class 0 and four segments of four");
    for i in 0..s.context.grid.sample_count() {
        let r = s.read(i);
        let want = match catalogue::detail_segment(r.state) {
            Some(seg) => {
                let c = seg.classes[r.detail as usize].clone();
                assert_eq!(c.detail, r.detail);
                present::dbg_cat(c.class, n)
            }
            None => [0.0; 3],
        };
        for ((x, y), got) in tile(s, image, i) {
            assert!(
                near(got, want),
                "detail view sample {i} (state {}, detail {}) pixel ({x}, {y}) is {got:?}, not its legend's {want:?}",
                r.state,
                r.detail
            );
        }
    }
    check_distinct(
        s,
        image,
        &(0..16).collect::<Vec<_>>(),
        "the detail view's classes",
    );
}

/// The outcome legend's segment of each state code, by swatch param: keyed by state, as the detail legend is. Every
/// state but escape, collision and `decode_failed` is the bounded / nothing yet class alone (R-446), the reserved codes
/// 6 and 7 too; `decode_failed` has none, its samples drawn blank, in no key (R-511 Z1).
fn check_outcome_segments(segment: impl Fn(u32) -> Vec<usize>) {
    let want: [&[&str]; 8] = [
        &[
            "escape_body_0",
            "escape_body_1",
            "escape_body_2",
            "triple_ejection",
        ],
        &["bounded"],
        &[
            "collision_pair_0",
            "collision_pair_1",
            "collision_pair_2",
            "triple_collision",
        ],
        &["bounded"],
        &["bounded"],
        &[],
        &["bounded"],
        &["bounded"],
    ];
    for (state, want) in want.iter().enumerate() {
        let got: Vec<&str> = segment(state as u32)
            .iter()
            .map(|&k| SWATCHES[k].param)
            .collect();
        assert_eq!(got, *want, "state {state}'s outcome legend segment");
    }
}

#[test]
fn detail_legend_per_state() {
    check_legend(ledger_legend);
    assert_ne!(
        ledger_legend(0),
        ledger_legend(2),
        "escape's legend and collision's differ"
    );
    let d = named("detail_view");
    check_view_is_legend(&d, &render(&gpu(), &d));
    check_outcome_segments(outcome::segment);
}

negative_control!(
    detail_legend_per_state,
    "a legend keyed by `detail` alone, escape's for every state (the three-colours bug's shape), must fail",
    expected = "state 1's detail legend",
    check_legend(|_| ledger_legend(0))
);

// ── REQ-TOOL-021: the raw `state` view's six colours ─────────────────────────────────────────────────────────────

/// Checks that the `state` view scene's `image` draws state `i` at sample `i` in `dbg_cat(i, 6)`, six distinct
/// colours.
fn check_state_view(s: &Scene, image: &[[f32; 4]]) {
    for i in 0..6 {
        assert_eq!(s.read(i).state, i, "sample {i}'s state");
        for ((x, y), got) in tile(s, image, i) {
            assert!(
                near(got, present::dbg_cat(i, 6)),
                "state view sample {i} pixel ({x}, {y}) is {got:?}, not dbg_cat({i}, 6)"
            );
        }
    }
    check_distinct(s, image, &[0, 1, 2, 3, 4, 5], "the state view");
}

#[test]
fn state_view_six_colours() {
    let s = named("state_view");
    check_state_view(&s, &render(&gpu(), &s));
}

negative_control!(
    state_view_six_colours,
    "a state view reading `state` halved draws two states alike",
    expected = "state view sample 1 pixel",
    {
        let s = named("state_view");
        let image = render_altered(
            &gpu(),
            &s,
            &view_source("state"),
            "dbg_cat(ctx.sample.state, 6u)",
            "dbg_cat(ctx.sample.state / 2u, 6u)",
        );
        check_state_view(&s, &image);
    }
);

// ── REQ-GUI-188: the swatch labels are the display module's names ────────────────────────────────────────────────

/// Checks that each swatch of `sets` is labelled with the class name of its `state` and `detail`, that its class is
/// its own index, that every `(state, detail)` takes a class labelled with its class name, and that no label, nor any
/// key of a state's outcome legend segment, shows an internal id.
fn check_swatch_labels(sets: &[&[outcome::Swatch]]) {
    for set in sets {
        for (k, s) in set.iter().enumerate() {
            assert_eq!(
                Some(s.label),
                display::class_name_of(s.state, s.detail),
                "`{}`'s label",
                s.param
            );
            assert_eq!(
                outcome::class(s.state, s.detail),
                k,
                "`{}`'s class",
                s.param
            );
            assert!(
                !display::shows_an_internal_id(s.label),
                "`{}`'s label `{}` shows an internal id",
                s.param,
                s.label
            );
        }
        for state in 0..8 {
            for detail in 0..4 {
                assert_eq!(
                    Some(set[outcome::class(state, detail)].label),
                    display::class_name_of(state, detail),
                    "the class of state {state}, detail {detail}"
                );
            }
            for k in outcome::segment(state) {
                assert!(!display::shows_an_internal_id(set[k].label));
            }
        }
    }
}

#[test]
fn display_names_swatch_labels_are_the_modules() {
    check_swatch_labels(&[&*SWATCHES, &*outcome::OKLAB_UNIFORM]);
    assert_eq!(SWATCHES[0].label, "bounded / nothing yet");
    assert_eq!(SWATCHES[5].label, "escape body 1");
}

negative_control!(
    display_names_swatch_labels_are_the_modules,
    "a swatch labelled 0-based fails",
    expected = "`escape_body_0`'s label",
    {
        let mut set = *SWATCHES;
        set[5].label = "escape body 0";
        check_swatch_labels(&[&set]);
    }
);

mod outcome_state_colours {
    use validation::golden_scene::{scene, Colouring, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    // ── The corpus's values, typed in ───────────────────────────────────────────────────────────────────────────────────

    /// Payload §2's `state` codes.
    const ESCAPE: u32 = 0;
    const BOUNDED: u32 = 1;
    const COLLISION: u32 = 2;
    const RUNNING: u32 = 3;
    const SIM_FAILED: u32 = 4;
    const DECODE_FAILED: u32 = 5;

    /// colour_composition §1.4's table, by class. Pair `k` is the side opposite body `k`: pair 2 = bodies 0–1 (red),
    /// pair 1 = bodies 0–2 (green), pair 0 = bodies 1–2 (blue).
    const PAIR_0_BLUE: u32 = 0x3462E0;
    const PAIR_1_GREEN: u32 = 0x2EBC4E;
    const PAIR_2_RED: u32 = 0xDE2D2D;
    const BODY_0_YELLOW: u32 = 0xF0DE32;
    const BODY_1_MAGENTA: u32 = 0xE034C6;
    const BODY_2_CYAN: u32 = 0x30C8DC;
    const BOUNDED_BLACK: u32 = 0x141418;
    /// The M1 table's "degenerate" and "collision @ t=0" classes, which the requirements removed: the record the requirement's
    /// figures were measured against.
    const DEGENERATE_WHITE: u32 = 0xECECF0;
    const AT_START_ORANGE: u32 = 0xF29620;

    /// The triple outcomes' swatches since the requirement: triple collision the orange `#F29620`, triple ejection purple `#611597`.
    const TRIPLE_COLLISION: u32 = 0xF29620;
    const TRIPLE_EJECTION: u32 = 0x611597;

    /// the requirement's swatches (colour_composition §1.4, "The two triple outcomes"), confirmed at the M1 gate as proposed
    ///, superseded by the requirement: the record.
    const M1_TRIPLE_COLLISION: u32 = 0xD6A1FF;
    const M1_TRIPLE_EJECTION: u32 = 0x000097;

    /// The M1 table's nine classes, against which the requirement's proposal was measured ('s record).
    const M1_CLASSES: [u32; 9] = [
        PAIR_0_BLUE,
        PAIR_1_GREEN,
        PAIR_2_RED,
        BODY_0_YELLOW,
        BODY_1_MAGENTA,
        BODY_2_CYAN,
        BOUNDED_BLACK,
        DEGENERATE_WHITE,
        AT_START_ORANGE,
    ];

    /// The proposed running grey (colour_composition §1.4 names it `#4E4E4E`).
    const RUNNING_GREY: u32 = 0x4E4E4E;

    /// The "not yet" style's dot, 8-bit sRGB (the requirements, proposed and confirmed at the M1 gate as
    /// `#909090`, the requirement; read from its constant).
    fn running_dot() -> [u8; 3] {
        render::present::NOT_YET_DOT_SRGB8
    }

    /// Whether the pixels `seen` of a running sample are the "not yet" style: each the grey or the dot, the two distinct,
    /// and both present, so the tile is not one flat colour.
    fn is_not_yet_style(seen: &[[u8; 3]]) -> bool {
        let (grey, dot) = (rgb8(RUNNING_GREY), running_dot());
        grey != dot
            && seen.iter().all(|c| *c == grey || *c == dot)
            && seen.contains(&grey)
            && seen.contains(&dot)
    }

    /// What a sample of the outcome palette must show: a swatch, the occupant's param of that name, 8-bit sRGB, flat (no
    /// "not yet" style or invalid pattern in the outcome view, the requirement); or, for `decode_failed` since the requirement, the canvas
    /// background, the harness's recorded value (`golden_scene::BACKGROUND`), no param's.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Want {
        Swatch(&'static str, u32),
        Background,
    }

    /// The canvas background the harness records, 8-bit sRGB.
    fn background8() -> [u8; 3] {
        validation::golden_scene::BACKGROUND
    }

    /// QA's outcome samples: `(state, detail, t_end_step, want)`, 18 of them, one tile each. Every class appears, several
    /// more than once with a different `detail` or `t_end_step`, in an order unlike the implementer's.
    const SAMPLES: [(u32, u32, u32, Want); 18] = [
        // An escape at step 0 is still its body's escape.
        (ESCAPE, 2, 0, Want::Swatch("escape_body_2", BODY_2_CYAN)),
        (
            COLLISION,
            0,
            5,
            Want::Swatch("collision_pair_0", PAIR_0_BLUE),
        ),
        // A collision at step 0 is its pair's collision.
        (
            COLLISION,
            0,
            0,
            Want::Swatch("collision_pair_0", PAIR_0_BLUE),
        ),
        (
            COLLISION,
            1,
            65535,
            Want::Swatch("collision_pair_1", PAIR_1_GREEN),
        ),
        (
            COLLISION,
            2,
            1,
            Want::Swatch("collision_pair_2", PAIR_2_RED),
        ),
        (ESCAPE, 0, 999, Want::Swatch("escape_body_0", BODY_0_YELLOW)),
        (ESCAPE, 1, 1, Want::Swatch("escape_body_1", BODY_1_MAGENTA)),
        // `detail` has no meaning for bounded (payload §2): any code is bounded's black.
        (BOUNDED, 3, 1000, Want::Swatch("bounded", BOUNDED_BLACK)),
        // A reserved code is no physical outcome: bounded / nothing yet.
        (6, 0, 40, Want::Swatch("bounded", BOUNDED_BLACK)),
        // `decode_failed`, whatever its failure category, draws the canvas background (the requirement; it was bounded / nothing yet
        // under the requirement).
        (DECODE_FAILED, 0, 0, Want::Background),
        (7, 1, 40, Want::Swatch("bounded", BOUNDED_BLACK)),
        (
            COLLISION,
            3,
            1,
            Want::Swatch("triple_collision", TRIPLE_COLLISION),
        ),
        (
            ESCAPE,
            3,
            0,
            Want::Swatch("triple_ejection", TRIPLE_EJECTION),
        ),
        // Running and the failures are bounded / nothing yet.
        (RUNNING, 2, 0, Want::Swatch("bounded", BOUNDED_BLACK)),
        (RUNNING, 0, 500, Want::Swatch("bounded", BOUNDED_BLACK)),
        (SIM_FAILED, 1, 40, Want::Swatch("bounded", BOUNDED_BLACK)),
        (DECODE_FAILED, 3, 7, Want::Background),
        // A triple collision at step 0 is a triple collision.
        (
            COLLISION,
            3,
            0,
            Want::Swatch("triple_collision", TRIPLE_COLLISION),
        ),
    ];

    /// The nine swatches' params and default colours, from §1.4.
    const PARAMS: [(&str, u32); 9] = [
        ("collision_pair_0", PAIR_0_BLUE),
        ("collision_pair_1", PAIR_1_GREEN),
        ("collision_pair_2", PAIR_2_RED),
        ("escape_body_0", BODY_0_YELLOW),
        ("escape_body_1", BODY_1_MAGENTA),
        ("escape_body_2", BODY_2_CYAN),
        ("bounded", BOUNDED_BLACK),
        ("triple_collision", TRIPLE_COLLISION),
        ("triple_ejection", TRIPLE_EJECTION),
    ];

    fn rgb8(h: u32) -> [u8; 3] {
        [(h >> 16) as u8, (h >> 8) as u8, h as u8]
    }

    /// IEC 61966-2-1's sRGB encode of a linear channel, to 8 bits, rounded.
    fn encode8(c: f32) -> u8 {
        let c = f64::from(c).clamp(0.0, 1.0);
        let v = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    }

    /// IEC 61966-2-1's sRGB decode of an 8-bit channel to linear.
    fn decode8(c: u8) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    // ── The render ──────────────────────────────────────────────────────────────────────────────────────────────────────

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// A row of 18 samples (the golden harness's `detail_view` grid), each set from `samples` with the descriptor's other
    /// bits contaminated, coloured by `colouring`.
    fn qa_scene(samples: &[(u32, u32, u32)], colouring: Colouring) -> Scene {
        let mut s = scene("detail_view").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s.context.grid.sample_count() as usize, samples.len());
        for (i, &(state, detail, t)) in samples.iter().enumerate() {
            let i = i as u32;
            // PIT-9: the bits beside `state` (0–2) and `detail` (3–4) differ from sample to sample.
            s.set
                .sample(i)
                .state(state)
                .detail(detail)
                .times(t, t / 2)
                .saturated(i.is_multiple_of(2))
                .dmin_pair(i % 4)
                .last_symbol((i / 2) % 4)
                .d_min(0.01 * (i + 1) as f32);
        }
        s.colouring = colouring;
        s
    }

    fn outcome_scene(edit: Option<(&'static str, [u8; 3])>) -> Scene {
        let samples: Vec<(u32, u32, u32)> = SAMPLES.iter().map(|&(s, d, t, _)| (s, d, t)).collect();
        qa_scene(&samples, Colouring::Outcome { edit })
    }

    fn render(h: &GpuHarness, s: &Scene) -> Vec<[f32; 4]> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
    }

    #[cfg(feature = "controls")]
    fn render_altered(h: &GpuHarness, s: &Scene, from: &str, to: &str) -> Vec<[f32; 4]> {
        let src = render::colour::outcome::source();
        assert!(src.contains(from), "the occupant has no `{from}`");
        s.render_colour(h.device(), h.queue(), &src.replace(from, to))
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Sample `i`'s pixels and their colours.
    fn tile(s: &Scene, image: &[[f32; 4]], i: u32) -> Vec<((u32, u32), [f32; 4])> {
        let (width, _) = s.size();
        s.pixels(i)
            .into_iter()
            .map(|(x, y)| ((x, y), image[(y * width + x) as usize]))
            .collect()
    }

    /// Sample `i`'s one colour, 8-bit sRGB, asserting every pixel of its tile has it and alpha 1.
    fn flat8(s: &Scene, image: &[[f32; 4]], i: u32) -> [u8; 3] {
        let px = tile(s, image, i);
        assert!(!px.is_empty(), "sample {i} has no pixels");
        let first = px[0].1;
        for ((x, y), p) in &px {
            assert_eq!(p[3], 1.0, "sample {i} pixel ({x}, {y}): alpha {}", p[3]);
            assert_eq!(
                *p, first,
                "sample {i} pixel ({x}, {y}) is not its tile's one colour"
            );
        }
        [first[0], first[1], first[2]].map(encode8)
    }

    // ── the requirements (render), the requirement: each class's colour ──────────────────────────────────────────

    fn check_outcome(s: &Scene, image: &[[f32; 4]]) {
        for (i, &(state, detail, t, want)) in SAMPLES.iter().enumerate() {
            let i = i as u32;
            for ((x, y), p) in tile(s, image, i) {
                assert_eq!(p[3], 1.0, "sample {i} pixel ({x}, {y}): alpha {}", p[3]);
                let got = [p[0], p[1], p[2]].map(encode8);
                let w8 = match want {
                    Want::Swatch(_, h) => rgb8(h),
                    Want::Background => {
                        assert_ne!(
                            background8(),
                            rgb8(BOUNDED_BLACK),
                            "the background is #141418"
                        );
                        background8()
                    }
                };
                assert!(
                    got == w8,
                    "sample {i} (state {state}, detail {detail}, t_end_step {t}) pixel ({x}, {y}) is {got:02X?}, not {want:?}"
                );
            }
        }
    }

    #[test]
    fn each_class_renders_its_section_1_4_colour() {
        let s = outcome_scene(None);
        check_outcome(&s, &render(&gpu(), &s));
    }

    negative_control!(
        each_class_renders_its_section_1_4_colour,
        "an occupant that still draws a collision at `t_end_step == 0` in the removed t = 0 orange fails",
        expected = "sample 2 (state 2, detail 0, t_end_step 0)",
        {
            let h = gpu();
            let s = outcome_scene(None);
            let image = render_altered(
                &h,
                &s,
                "if (s == STATE_COLLISION) {",
                "if (s == STATE_COLLISION) {\n        if (ctx.sample.t_end_step == 0u) { return uniforms.triple_collision; }",
            );
            check_outcome(&s, &image);
        }
    );

    /// A colour no default swatch has, for the edit of param `k`.
    fn edit_colour(k: usize) -> [u8; 3] {
        [0x11 + 0x0F * k as u8, 0x77, 0x33]
    }

    /// Checks that editing param `param` to `colour` changed exactly the samples of its class, to `colour`, and left every
    /// other pixel bit-identical.
    fn check_edit(s: &Scene, base: &[[f32; 4]], edited: &[[f32; 4]], param: &str, colour: [u8; 3]) {
        let mut changed = 0;
        for (i, &(_, _, _, want)) in SAMPLES.iter().enumerate() {
            let i = i as u32;
            let mine = matches!(want, Want::Swatch(p, _) if p == param);
            for (((x, y), a), (_, b)) in tile(s, base, i).into_iter().zip(tile(s, edited, i)) {
                if mine {
                    assert_eq!(
                        [b[0], b[1], b[2]].map(encode8),
                        colour,
                        "editing `{param}`: sample {i} pixel ({x}, {y}) is not the edit"
                    );
                    changed += 1;
                } else {
                    assert_eq!(
                        a, b,
                        "editing `{param}`: sample {i} pixel ({x}, {y}) changed"
                    );
                }
            }
        }
        assert!(changed > 0, "editing `{param}`: no sample of its class");
    }

    #[test]
    fn editing_each_swatch_changes_only_its_class() {
        let h = gpu();
        let s = outcome_scene(None);
        let base = render(&h, &s);
        for (k, &(param, default)) in PARAMS.iter().enumerate() {
            let colour = edit_colour(k);
            assert_ne!(colour, rgb8(default));
            let e = outcome_scene(Some((param, colour)));
            check_edit(&s, &base, &render(&h, &e), param, colour);
        }
    }

    /// the requirement's control: an occupant that draws `decode_failed` bounded's `#141418`, as before the requirement, fails
    #[cfg(feature = "controls")]
    mod decode_failed_black {
        use super::*;
        negative_control!(
            each_class_renders_its_section_1_4_colour,
            "an occupant that draws decode_failed in bounded's #141418, as before the requirement, fails",
            expected = "sample 9 (state 5, detail 0, t_end_step 0)",
            {
                let h = gpu();
                let s = outcome_scene(None);
                let image =
                    render_altered(&h, &s, "ctx.sample.state == STATE_DECODE_FAILED", "false");
                check_outcome(&s, &image);
            }
        );
    }

    /// the requirement's control on the edit: `decode_failed` that follows bounded's edit, as a sample of its class would, fails
    ///.
    #[cfg(feature = "controls")]
    mod decode_failed_follows_bounded {
        use super::*;
        negative_control!(
            editing_each_swatch_changes_only_its_class,
            "decode_failed drawn bounded's swatch changes with bounded's edit",
            expected = "editing `bounded`: sample 9",
            {
                let h = gpu();
                let s = outcome_scene(None);
                let from = "ctx.sample.state == STATE_DECODE_FAILED";
                let base = render_altered(&h, &s, from, "false");
                let colour = edit_colour(6);
                let e = outcome_scene(Some(("bounded", colour)));
                let edited = render_altered(&h, &e, from, "false");
                check_edit(&s, &base, &edited, "bounded", colour);
            }
        );
    }

    negative_control!(
        editing_each_swatch_changes_only_its_class,
        "an edit of the body-0 escape's swatch, checked as the body-1 escape's, changes another class",
        expected = "editing `escape_body_1`: sample 5",
        {
            let h = gpu();
            let s = outcome_scene(None);
            let base = render(&h, &s);
            let colour = edit_colour(4);
            let e = outcome_scene(Some(("escape_body_0", colour)));
            check_edit(&s, &base, &render(&h, &e), "escape_body_1", colour);
        }
    );

    /// Checks that every RUNNING sample is drawn: alpha 1, not the clear colour, and since the requirement bounded / nothing yet's
    /// `#141418` on every pixel, not the "not yet" style.
    fn check_running(s: &Scene, image: &[[f32; 4]]) {
        let mut n = 0;
        for (i, &(state, ..)) in SAMPLES.iter().enumerate() {
            if state != RUNNING {
                continue;
            }
            n += 1;
            let mut seen = Vec::new();
            for ((x, y), p) in tile(s, image, i as u32) {
                let got = [p[0], p[1], p[2]].map(encode8);
                assert!(
                    p[3] == 1.0 && p[..3] != [0.0; 3] && got == rgb8(BOUNDED_BLACK),
                    "running sample {i} pixel ({x}, {y}) is {p:?}, not drawn in bounded / nothing yet's #141418"
                );
                seen.push(got);
            }
            assert!(
                !is_not_yet_style(&seen),
                "running sample {i} is the \"not yet\" style, which the requirement takes out of the outcome view"
            );
        }
        assert_eq!(
            n, 2,
            "two running samples, with different `detail` and `t_end_step`"
        );
    }

    #[test]
    fn running_samples_are_coloured() {
        let s = outcome_scene(None);
        check_running(&s, &render(&gpu(), &s));
    }

    /// The occupant with `running` drawn by `draw`, a WGSL expression, ahead of every other class: a control's alteration.
    #[cfg(feature = "controls")]
    fn running_drawn(h: &GpuHarness, s: &Scene, draw: &str) -> Vec<[f32; 4]> {
        render_altered(
            h,
            s,
            "let d = ctx.sample.detail;",
            &format!(
                "let d = ctx.sample.detail;\n    if (s == STATE_RUNNING) {{ return {draw}; }}"
            ),
        )
    }

    negative_control!(
        running_samples_are_coloured,
        "an occupant that draws running blank fails",
        expected = "running sample 13 pixel",
        {
            let h = gpu();
            let s = outcome_scene(None);
            let image = running_drawn(&h, &s, "vec3<f32>(0.0, 0.0, 0.0)");
            check_running(&s, &image);
        }
    );

    /// the requirement's leg can fail: running drawn in the "not yet" style, as before the requirement.
    #[cfg(feature = "controls")]
    mod running_stippled {
        use super::*;
        negative_control!(
            running_samples_are_coloured,
            "an occupant that draws running in the \"not yet\" style is caught",
            expected = "not drawn in bounded / nothing yet's #141418",
            {
                let h = gpu();
                let s = outcome_scene(None);
                let image = running_drawn(&h, &s, "debug_not_yet(ctx.frag_xy)");
                check_running(&s, &image);
            }
        );
    }

    /// The same leg in the class check.
    #[cfg(feature = "controls")]
    mod class_check_running_stippled {
        use super::*;
        negative_control!(
            each_class_renders_its_section_1_4_colour,
            "an occupant that draws running in the \"not yet\" style is caught",
            expected = "sample 13 (state 3, detail 2, t_end_step 0)",
            {
                let h = gpu();
                let s = outcome_scene(None);
                let image = running_drawn(&h, &s, "debug_not_yet(ctx.frag_xy)");
                check_outcome(&s, &image);
            }
        );
    }

    // ── the `detail` view, keyed by state ────────────────────────────────────────────────────

    /// The `detail` view's samples: every code of the four states `detail` means something in (payload §2), then bounded
    /// and running, where it is undefined, each with two different codes.
    fn detail_samples() -> Vec<(u32, u32, u32)> {
        let mut out = Vec::new();
        for state in [ESCAPE, COLLISION, SIM_FAILED, DECODE_FAILED] {
            for d in 0..4 {
                out.push((state, d, 40));
            }
        }
        out.extend([(BOUNDED, 1, 1000), (RUNNING, 2, 20)]);
        out
    }

    fn detail_colours(image: &[[f32; 4]], s: &Scene) -> Vec<[u8; 3]> {
        (0..18).map(|i| flat8(s, image, i)).collect()
    }

    /// Checks the `detail` view's colours `c`, in [`detail_samples`]' order.
    fn check_detail_view(c: &[[u8; 3]]) {
        // The three-colours-bug regression: escapes of bodies 0, 1, 2 and the triple ejection all differ.
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(
                    c[a], c[b],
                    "escape detail {a} and {b} render the same colour: `detail` dropped"
                );
            }
        }
        // The segment switches on state: within a state every code differs, and a code differs across states.
        for (k, x) in (0..16).map(|i| (i, c[i])) {
            for (j, y) in (k + 1..16).map(|j| (j, c[j])) {
                assert_ne!(
                    x, y,
                    "`detail` view: sample {k} (state {}, detail {}) and sample {j} (state {}, detail {}) share a colour",
                    detail_samples()[k].0,
                    k % 4,
                    detail_samples()[j].0,
                    j % 4
                );
            }
        }
        // Undefined for bounded and running (payload §2, "blank for running"): both draw one blank, no segment's colour.
        assert_eq!(
            c[16], c[17],
            "bounded and running do not draw the same blank"
        );
        assert!(!c[..16].contains(&c[16]), "the blank is a segment's colour");
    }

    #[test]
    fn detail_view_reads_detail_per_state() {
        let s = qa_scene(&detail_samples(), Colouring::View("detail"));
        let image = render(&gpu(), &s);
        check_detail_view(&detail_colours(&image, &s));
    }

    negative_control!(
        detail_view_reads_detail_per_state,
        "a `detail` view that drops `detail` (the three-colours bug) fails",
        expected = "escape detail 0 and 1 render the same colour",
        {
            let s = qa_scene(&detail_samples(), Colouring::View("detail"));
            let h = gpu();
            let src = s.colour().unwrap_or_else(|e| panic!("{e}"));
            let from = "let d = ctx.sample.detail;";
            assert!(src.contains(from));
            let image = s
                .render_colour(h.device(), h.queue(), &src.replace(from, "let d = 0u;"))
                .unwrap_or_else(|e| panic!("{e}"));
            check_detail_view(&detail_colours(&image, &s));
        }
    );

    #[test]
    fn outcome_escapes_of_different_bodies_differ() {
        // In the outcome palette too: escapes of bodies 0, 1, 2 and the triple ejection, all at the same `t_end_step`.
        let samples: Vec<(u32, u32, u32)> = (0..18).map(|i| (ESCAPE, i % 4, 120)).collect();
        let s = qa_scene(&samples, Colouring::Outcome { edit: None });
        let image = render(&gpu(), &s);
        let c: Vec<[u8; 3]> = (0..18).map(|i| flat8(&s, &image, i)).collect();
        check_escapes(&c);
    }

    fn check_escapes(c: &[[u8; 3]]) {
        let want = [BODY_0_YELLOW, BODY_1_MAGENTA, BODY_2_CYAN, TRIPLE_EJECTION].map(rgb8);
        for (i, got) in c.iter().enumerate() {
            assert_eq!(*got, want[i % 4], "escape sample {i}, detail {}", i % 4);
        }
    }

    negative_control!(
        outcome_escapes_of_different_bodies_differ,
        "an outcome occupant that reads every escape as body 0 fails",
        expected = "escape sample 1, detail 1",
        {
            let samples: Vec<(u32, u32, u32)> = (0..18).map(|i| (ESCAPE, i % 4, 120)).collect();
            let s = qa_scene(&samples, Colouring::Outcome { edit: None });
            let h = gpu();
            let image = render_altered(&h, &s, "let d = ctx.sample.detail;", "let d = 0u;");
            let c: Vec<[u8; 3]> = (0..18).map(|i| flat8(&s, &image, i)).collect();
            check_escapes(&c);
        }
    );

    /// The legend's data: one segment per state `detail` means something in, labelled by that state's meaning.
    fn check_legend(segments: &[ledger::gen::catalogue::DetailSegment]) {
        let codes: Vec<u32> = segments.iter().map(|s| s.code).collect();
        assert_eq!(
            codes,
            [ESCAPE, COLLISION, SIM_FAILED, DECODE_FAILED],
            "the legend's segments are not escape, collision, sim_failed, decode_failed"
        );
        let has = |s: &ledger::gen::catalogue::DetailSegment, d: usize, words: &[&str]| {
            let l = s.classes[d].label.to_lowercase();
            assert!(
                words.iter().all(|w| l.contains(&w.to_lowercase())),
                "state {}'s detail {d} label `{l}` does not name {words:?}",
                s.state
            );
        };
        for s in segments {
            assert_eq!(s.classes.len(), 4, "state {}: not four codes", s.state);
            for (d, c) in s.classes.iter().enumerate() {
                assert_eq!(c.detail, d as u32);
            }
        }
        // Escape → body id; 3 = all three (payload §2). Shown 1-based since the requirement: body k reads "body k + 1".
        for d in 0..3 {
            has(&segments[0], d, &[&format!("escape body {}", d + 1)]);
        }
        has(&segments[0], 3, &["triple", "ejection"]);
        // Collision → pair id, pair k the side opposite body k, named by its two bodies 1-based, smaller first,
        // never by its id: pair 0 = bodies 1, 2 "collision 2–3", pair 1 = bodies 2, 0 "collision 1–3", pair 2 =
        // bodies 0, 1 "collision 1–2".
        for (d, bodies) in ["2–3", "1–3", "1–2"].into_iter().enumerate() {
            has(&segments[1], d, &[&format!("collision {bodies}")]);
        }
        has(&segments[1], 3, &["triple", "collision"]);
        // No key shows an internal id: neither "body 0" nor "pair " and a digit ('s negative arm).
        for s in segments {
            for c in &s.classes {
                let l = c.label.to_lowercase();
                let pair_id = l
                    .match_indices("pair ")
                    .any(|(i, _)| l[i + 5..].starts_with(|ch: char| ch.is_ascii_digit()));
                assert!(
                    !l.contains("body 0") && !pair_id,
                    "state {}'s detail {} label `{l}` shows an internal id",
                    s.state,
                    c.detail
                );
            }
        }
        // sim_failed and decode_failed → their failure categories (payload §2).
        has(&segments[2], 0, &["nan"]);
        has(&segments[2], 1, &["inf"]);
        has(&segments[2], 2, &["derived"]);
        has(&segments[3], 0, &["non-finite", "decode"]);
        has(&segments[3], 1, &["degenerate"]);
        has(&segments[3], 2, &["mass"]);
        // Each class is its own colour index across the whole view.
        let mut classes: Vec<u32> = segments
            .iter()
            .flat_map(|s| s.classes.iter().map(|c| c.class))
            .collect();
        classes.sort_unstable();
        classes.dedup();
        assert_eq!(
            classes.len(),
            16,
            "two classes of the legend share a colour index"
        );
        for state in [BOUNDED, RUNNING, 6, 7] {
            assert!(
                ledger::gen::catalogue::detail_segment(state).is_none(),
                "state {state} has a `detail` segment, but `detail` is undefined there"
            );
        }
    }

    /// The legend switches per state and labels 1-based bodies; neither a body 0 nor a pair id appears in a label.
    #[test]
    fn detail_legend_switches_per_state() {
        check_legend(&ledger::gen::catalogue::detail_segments());
    }

    negative_control!(
        detail_legend_switches_per_state,
        "a collision legend labelled with the bodies of pair k's own index, not the side opposite, fails",
        expected = "state collision's detail 0 label",
        {
            let mut segments = ledger::gen::catalogue::detail_segments();
            segments[1].classes[0].label = "collision 1–2".to_owned();
            check_legend(&segments);
        }
    );

    #[cfg(feature = "controls")]
    mod detail_legend_labels {
        use super::*;

        negative_control!(
            detail_legend_switches_per_state,
            "an escape legend that names body 0 fails, though it also names the shown body",
            expected =
                "state escape's detail 0 label `escape body 1 (body 0)` shows an internal id",
            {
                let mut segments = ledger::gen::catalogue::detail_segments();
                segments[0].classes[0].label = "escape body 1 (body 0)".to_owned();
                check_legend(&segments);
            }
        );
    }

    #[cfg(feature = "controls")]
    mod detail_legend_pair_id {
        use super::*;

        negative_control!(
            detail_legend_switches_per_state,
            "a collision legend that also gives the pair id fails",
            expected =
                "state collision's detail 2 label `collision 1–2 (pair 2)` shows an internal id",
            {
                let mut segments = ledger::gen::catalogue::detail_segments();
                segments[1].classes[2].label = "collision 1–2 (pair 2)".to_owned();
                check_legend(&segments);
            }
        );
    }

    // ── `state` round-trips 0–5; the raw view's six colours ───────────────────────────────────────────────

    /// Three samples per state, 0–5, each with a different `detail` and contaminated bits.
    fn state_samples() -> Vec<(u32, u32, u32)> {
        (0..18).map(|i| (i % 6, (i / 6 + i) % 4, 40 + i)).collect()
    }

    fn check_state_view(s: &Scene, image: &[[f32; 4]]) {
        let c: Vec<[u8; 3]> = (0..18).map(|i| flat8(s, image, i)).collect();
        for i in 0..18usize {
            // The round trip: each sample reads its state back, so every sample of state k shows state k's colour,
            // whatever its `detail` and other bits.
            assert_eq!(
                c[i],
                c[i % 6],
                "sample {i}, state {}, does not read back its state",
                i % 6
            );
        }
        for (i, got) in c.iter().enumerate() {
            // That colour is the six-colour `dbg_cat` palette's.
            let want = render::present::dbg_cat((i % 6) as u32, 6)
                .map(|v| v as f32)
                .map(encode8);
            assert_eq!(
                *got,
                want,
                "sample {i}, state {}: not `dbg_cat({}, 6)`",
                i % 6,
                i % 6
            );
        }
        for a in 0..6 {
            for b in a + 1..6 {
                assert_ne!(c[a], c[b], "states {a} and {b} render the same colour");
            }
        }
    }

    #[test]
    fn state_round_trips_with_six_distinct_colours() {
        let s = qa_scene(&state_samples(), Colouring::View("state"));
        check_state_view(&s, &render(&gpu(), &s));
    }

    negative_control!(
        state_round_trips_with_six_distinct_colours,
        "a `state` view that reads one bit too many (bit 3, `detail`'s low bit) fails the round trip",
        expected = "does not read back its state",
        {
            let s = qa_scene(&state_samples(), Colouring::View("state"));
            let h = gpu();
            let src = s.colour().unwrap_or_else(|e| panic!("{e}"));
            let from = "dbg_cat(ctx.sample.state, 6u)";
            assert!(src.contains(from));
            let image = s
                .render_colour(
                    h.device(),
                    h.queue(),
                    &src.replace(
                        from,
                        "dbg_cat(ctx.sample.state + (ctx.sample.detail & 1u), 6u)",
                    ),
                )
                .unwrap_or_else(|e| panic!("{e}"));
            check_state_view(&s, &image);
        }
    );

    // ── the proposal's evidence, recomputed ────────────────────────────────────────────────────────────────

    /// Ottosson's linear sRGB → OKLab (Ottosson 2020, "A perceptual color space for image processing").
    fn oklab(rgb: [u8; 3]) -> [f64; 3] {
        let [r, g, b] = rgb.map(decode8);
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let [l, m, s] = [l.cbrt(), m.cbrt(), s.cbrt()];
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_808_380_0 * m - 0.808_675_766_0 * s,
        ]
    }

    fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// The colours a triple swatch must stand apart from ('s verify): the M1 table's nine classes, the running
    /// grey and the hatch's two colours.
    fn references() -> Vec<[u8; 3]> {
        let mut out: Vec<[u8; 3]> = M1_CLASSES.iter().map(|&h| rgb8(h)).collect();
        out.push(rgb8(RUNNING_GREY));
        out.extend(ledger::gen::prelude::hatch().colours);
        out
    }

    fn nearest(c: [u8; 3], refs: &[[u8; 3]]) -> (f64, [u8; 3]) {
        let p = oklab(c);
        refs.iter()
            .map(|&r| (dist(p, oklab(r)), r))
            .fold(
                (f64::INFINITY, [0; 3]),
                |a, b| if b.0 < a.0 { b } else { a },
            )
    }

    /// Checks §1.4's stated figures for the swatches `collision` and `ejection`: lightness 0.792 and 0.306; the ejection
    /// 0.233 from its nearest reference, bounded; the collision 0.204 from its nearest of those and the ejection,
    /// degenerate; the lighter on the collision.
    fn check_figures(collision: u32, ejection: u32) {
        let (c, e) = (rgb8(collision), rgb8(ejection));
        let close = |got: f64, want: f64, what: &str| {
            assert!(
                (got - want).abs() <= 5e-4,
                "{what}: {got:.4}, §1.4 states {want}"
            );
        };
        close(oklab(c)[0], 0.792, "triple collision's OKLab lightness");
        close(oklab(e)[0], 0.306, "triple ejection's OKLab lightness");
        let refs = references();
        let (de, ne) = nearest(e, &refs);
        close(de, 0.233, "triple ejection's separation");
        assert_eq!(
            ne,
            rgb8(BOUNDED_BLACK),
            "triple ejection's nearest is not bounded"
        );
        let mut refs_c = refs.clone();
        refs_c.push(e);
        let (dc, nc) = nearest(c, &refs_c);
        close(dc, 0.204, "triple collision's separation");
        assert_eq!(
            nc,
            rgb8(DEGENERATE_WHITE),
            "triple collision's nearest is not degenerate"
        );
        assert!(
            oklab(c)[0] > oklab(e)[0],
            "the lighter swatch is not the collision's"
        );
    }

    #[test]
    fn proposed_swatches_match_section_1_4s_figures() {
        check_figures(M1_TRIPLE_COLLISION, M1_TRIPLE_EJECTION);
        // The occupant declares the requirement's values, which supersede the proposal, as its defaults.
        let wgsl = render::colour::outcome::source();
        for (param, h) in [
            ("triple_collision", TRIPLE_COLLISION),
            ("triple_ejection", TRIPLE_EJECTION),
        ] {
            let line = wgsl
                .lines()
                .find(|l| l.contains(&format!("@uniform {param}:")))
                .unwrap_or_else(|| panic!("no `{param}` param"));
            let vals: Vec<f64> = line
                .rsplit_once('(')
                .and_then(|(_, r)| r.strip_suffix(')'))
                .unwrap_or_else(|| panic!("`{line}`"))
                .split(',')
                .map(|v| v.trim().parse().unwrap_or_else(|e| panic!("{v}: {e}")))
                .collect();
            let want = rgb8(h).map(decode8);
            for k in 0..3 {
                assert!(
                    (vals[k] - want[k]).abs() < 1e-6,
                    "`{param}`'s default {vals:?} is not {h:06X} decoded"
                );
            }
        }
        // The values were proposed in the corpus for the human's confirmation at the M1 gate, which the requirement gives.
        let doc = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/design/principia_colour_composition.md"
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        let para = doc
            .split("\n\n")
            .find(|p| p.contains("The two triple outcomes"))
            .unwrap_or_else(|| panic!("no triple-outcomes paragraph in §1.4"));
        for want in ["proposed", "#D6A1FF", "#000097", "M1 gate"] {
            assert!(
                para.contains(want),
                "§1.4's triple-outcomes paragraph lacks `{want}`"
            );
        }
    }

    negative_control!(
        proposed_swatches_match_section_1_4s_figures,
        "the swatches swapped do not match §1.4's figures",
        expected = "triple collision's OKLab lightness",
        { check_figures(M1_TRIPLE_EJECTION, M1_TRIPLE_COLLISION) }
    );

    /// Whether `c` is the 8-bit colour farthest in OKLab from its nearest of `refs`, a margin of 1e-9 for ties.
    fn check_farthest(c: [u8; 3], refs: &[[u8; 3]], what: &str) {
        let lin: Vec<f64> = (0..=255u8).map(decode8).collect();
        let refs: Vec<[f64; 3]> = refs.iter().map(|&r| oklab(r)).collect();
        let mine = {
            let p = oklab(c);
            refs.iter()
                .map(|&r| dist(p, r))
                .fold(f64::INFINITY, f64::min)
        };
        for r in 0..=255usize {
            for g in 0..=255usize {
                for b in 0..=255usize {
                    let (lr, lg, lb) = (lin[r], lin[g], lin[b]);
                    let l =
                        (0.412_221_470_8 * lr + 0.536_332_536_3 * lg + 0.051_445_992_9 * lb).cbrt();
                    let m =
                        (0.211_903_498_2 * lr + 0.680_699_545_1 * lg + 0.107_396_956_6 * lb).cbrt();
                    let s =
                        (0.088_302_461_9 * lr + 0.281_718_837_6 * lg + 0.629_978_700_5 * lb).cbrt();
                    let p = [
                        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
                        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
                        0.025_904_037_1 * l + 0.782_808_380_0 * m - 0.808_675_766_0 * s,
                    ];
                    let d = refs
                        .iter()
                        .map(|&q| dist(p, q))
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        d <= mine + 1e-9,
                        "{what}: #{r:02X}{g:02X}{b:02X} is {d:.4} from its nearest, farther than {c:02X?}'s {mine:.4}"
                    );
                }
            }
        }
    }

    #[test]
    fn each_swatch_is_the_farthest_8_bit_colour() {
        // §1.4: "`#000097` is the one farthest in OKLab from its nearest of the nine classes, the running grey and the
        // invalid pattern's two colours"; "`#D6A1FF` is the farthest from those and `#000097`".
        let refs = references();
        check_farthest(rgb8(M1_TRIPLE_EJECTION), &refs, "triple ejection");
        let mut refs_c = refs;
        refs_c.push(rgb8(M1_TRIPLE_EJECTION));
        check_farthest(rgb8(M1_TRIPLE_COLLISION), &refs_c, "triple collision");
    }

    negative_control!(
        each_swatch_is_the_farthest_8_bit_colour,
        "a swatch one step off the proposal is not the farthest",
        expected = "triple ejection: #",
        { check_farthest(rgb8(0x000096), &references(), "triple ejection") }
    );
}

mod swatch_labels {

    use render::colour::outcome::{class, Swatch, OKLAB_UNIFORM, SWATCHES};
    use validation::negative_control;

    /// the requirement's display name of each class, by the param's machine id (colour_composition §1.4; the requirement: pair `k` is the side
    /// opposite body `k`).
    const BY_PARAM: [(&str, &str); 9] = [
        ("bounded", "bounded / nothing yet"),
        ("collision_pair_2", "collision 1–2"),
        ("collision_pair_1", "collision 1–3"),
        ("collision_pair_0", "collision 2–3"),
        ("triple_collision", "triple collision"),
        ("escape_body_0", "escape body 1"),
        ("escape_body_1", "escape body 2"),
        ("escape_body_2", "escape body 3"),
        ("triple_ejection", "triple ejection"),
    ];

    /// the requirement's name of the class of a sample with `state` and `detail` (payload §2: 0 escape, 1 bounded, 2 collision,
    /// 3 running, 4 sim_failed, 5 decode_failed, 6–7 reserved), the black class for every state without a body or pair.
    fn by_state(state: u32, detail: u32) -> &'static str {
        match (state, detail) {
            (0, 0) => "escape body 1",
            (0, 1) => "escape body 2",
            (0, 2) => "escape body 3",
            (0, _) => "triple ejection",
            (2, 0) => "collision 2–3",
            (2, 1) => "collision 1–3",
            (2, 2) => "collision 1–2",
            (2, _) => "triple collision",
            _ => "bounded / nothing yet",
        }
    }

    fn shows_internal_id(text: &str) -> bool {
        let l = text.to_lowercase();
        l.contains("body 0")
            || l.match_indices("pair ")
                .any(|(i, _)| l[i + 5..].starts_with(|c: char| c.is_ascii_digit()))
    }

    fn check_swatches(sets: &[(&str, [Swatch; 9])]) {
        for (set, swatches) in sets {
            for (want_param, want_label) in BY_PARAM {
                let s = swatches
                    .iter()
                    .find(|s| s.param.trim_start_matches("oklab_") == want_param)
                    .unwrap_or_else(|| panic!("{set}: no swatch `{want_param}`"));
                assert_eq!(
                    s.label, want_label,
                    "{set}: the swatch `{}`'s label",
                    s.param
                );
                assert!(
                    !shows_internal_id(s.label),
                    "{set}: the swatch `{}`'s label `{}` shows an internal id",
                    s.param,
                    s.label
                );
            }
            for state in 0..8 {
                for detail in 0..4 {
                    let got = swatches[class(state, detail)].label;
                    assert_eq!(
                        got,
                        by_state(state, detail),
                        "{set}: the class of state {state}, detail {detail} is labelled `{got}`"
                    );
                }
            }
        }
    }

    #[test]
    fn swatch_labels_are_the_shown_names() {
        check_swatches(&[("sRGB", *SWATCHES), ("OKLab-uniform", *OKLAB_UNIFORM)]);
    }

    negative_control!(
        swatch_labels_are_the_shown_names,
        "a variant set whose collision swatches are labelled by pair id fails",
        expected = "OKLab-uniform: the swatch `oklab_collision_pair_2`'s label",
        {
            let mut oklab = *OKLAB_UNIFORM;
            for s in oklab.iter_mut() {
                if s.param == "oklab_collision_pair_2" {
                    s.label = "collision pair 2";
                }
            }
            check_swatches(&[("sRGB", *SWATCHES), ("OKLab-uniform", oklab)]);
        }
    );
}
