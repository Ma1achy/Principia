//! The debug views (render contract Part 5, "Live-state & array inspection"; Part 6; debug_tooling_plan §B, §C, §E;
//! TASK-M1-12), rendered through the golden harness's scenes (`validation::golden_scene`; RQ-229):
//! - REQ-TOOL-010: every debug view the registry lists has its `debug-views` case and fixture, and renders far enough
//!   from every rounding tie that its one reference holds on every backend; the |n|−1 view is flat zero on the
//!   synthetic payload (`debug_views_*`);
//! - REQ-TOOL-024: the derived views, orbit_count and retrograde from `θ̃`, the reduced crossing count, the finalised
//!   `ftle` and the current drift `H(r, p) − E_0`, each computed in the fragment, match a CPU reference on synthetic
//!   states: the integers and booleans exactly, `ftle` and the drift within the derived WGSL-accuracy bounds of
//!   `crates/kernel/tests/derived.rs` (`derived_views_match_cpu_*`);
//! - REQ-TOOL-011 (TASK-M1-19): the `times` row's derived `total_substeps_log2` view draws `⌊log₂ total_substeps⌋`, 0
//!   for a total ≤ 1 (R-86), exactly at each edge of the proxy (`derived_views_match_cpu_total_substeps_log2`);
//! - REQ-TOOL-025, REQ-TOOL-155, REQ-TOOL-156: distinct words hash to distinct colours by the whole-word fold; the
//!   symbol at slot `k` is the appended sequence's; the reduced length of a truncated word draws the hatch
//!   (`word_hash_and_symbol_at_k_*`);
//! - REQ-VAL-010, REQ-VAL-122, REQ-TOOL-154, REQ-TOOL-157: the registry lists both reductions of every vector field;
//!   `‖n‖ − 1` over a test render at f32 is within the tolerance confirmed at the M1 gate (R-433); the direction
//!   cosines of `n`, `r` and `p` and the ternary masses draw their renderings (`norm_n_views_*`).
//!
//! A view's value is read exactly through a probe: the view's own WGSL with its `colour` renamed and a `colour` that
//! writes its `value` into the red channel of the float target. Each test registers its negative control (R-176).

use std::path::Path;

use ledger::schema::FieldType;
use render::assemble::Shape;
use render::present::{self, Rgb};
use render::registry::{self, Category};
use validation::golden_scene::{
    self, appended, debug_cases, row_scene, scene, shape, tie_margin, Colouring, DebugCase, Scene,
    FGW_NO_SYMBOL,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The largest per-channel difference, linear RGB, between a render and its CPU twin, `numeric_views.rs`'s: the renders
/// sit within 6e-7 of their twins on Metal.
const TOL: f64 = 1e-5;

/// The least distance, in 8-bit steps, of any channel of a debug view's render from a rounding tie, as for the numeric
/// views' scenes: some sixty times the 1.5e-4 steps a render sits from its twin.
const MIN_TIE_MARGIN: f64 = 0.01;

/// The f32 unit roundoff, `2⁻²⁴`, as `crates/kernel/tests/derived.rs` takes it.
const U: f64 = f32::EPSILON as f64 / 2.0;

/// The tolerance on `‖n‖ − 1` at f32 (REQ-VAL-122, a calibration: proposed, R-71, and confirmed at the M1 gate, R-433),
/// the constants register's `n_norm_tol`, read from there. `n = (a − b, 2p, 2q)/I` is exactly unit for any `ρ̃`, `λ̃`
/// (Lagrange's identity, `p² + q² = ab`), so only the rounding of `a`, `b`, `p`, `q`, `I`, the three divisions and the
/// fragment's `length` departs from it: to first order `‖n‖² − 1` within `3U` each for `(a − b)²` and `I²` from `a` and
/// `b`, `4U` each from `p` and `q` (their cancellation bounded by `√(ab) ≤ I/2`), `2·5U` for the divisions, then
/// `length`'s `dot` and `sqrt` (`3U`, `9U`): about `30U` on `‖n‖`, rounded up to `64U = 2⁻¹⁸ ≈ 3.8e-6`. The measured
/// worst over the test render is printed with the test's output and recorded in the PR.
const NORM_TOL: f64 = ledger::constants::N_NORM_TOL.number();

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

fn rgb(p: [f32; 4]) -> Rgb {
    [p[0], p[1], p[2]].map(f64::from)
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
}

/// The registry entry `id`'s WGSL.
fn source(id: &str) -> String {
    registry::registry()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("no registry entry `{id}`"))
        .source
}

/// The probe of the view `id`: its WGSL, its `colour` renamed, and a `colour` writing its `value` in red.
fn probe_of(id: &str, params: &[(&str, f64)]) -> Colouring {
    let wgsl = format!(
        "{}\nfn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>(view_value(ctx), 0.0, 0.0); }}\n",
        source(id).replace("fn colour(", "fn shown(")
    );
    Colouring::Probe(
        wgsl,
        params
            .iter()
            .map(|(k, v)| ((*k).to_owned(), vec![*v]))
            .collect(),
    )
}

/// `s` with its colouring replaced.
fn recoloured(mut s: Scene, colouring: Colouring) -> Scene {
    s.colouring = colouring;
    s
}

/// The value sample `i`'s probe wrote: the red channel at its tile's first pixel.
fn probed(s: &Scene, image: &[[f32; 4]], i: u32) -> f32 {
    let (x, y) = s.pixels(i)[0];
    image[(y * s.size().0 + x) as usize][0]
}

/// Checks that every pixel of sample `i` of `image` is `want`'s colour at that pixel.
fn check_tile(s: &Scene, image: &[[f32; 4]], i: u32, want: &dyn Fn([f64; 2]) -> Rgb, what: &str) {
    let width = s.size().0;
    for (x, y) in s.pixels(i) {
        let got = rgb(image[(y * width + x) as usize]);
        let colour = want([f64::from(x) + 0.5, f64::from(y) + 0.5]);
        assert!(
            near(got, colour),
            "pixel ({x}, {y}) of sample {i} of `{}` is {got:?}, not {what} {colour:?}",
            s.name
        );
    }
}

/// A leaked case of the view `id` with `params`, for a scene coloured by the view at other params than its cases'.
fn case(id: &str, params: &[(&str, f64)]) -> &'static DebugCase {
    Box::leak(Box::new(DebugCase {
        name: format!("test {id}"),
        id: id.to_owned(),
        params: params
            .iter()
            .map(|(k, v)| ((*k).to_owned(), vec![*v]))
            .collect(),
        nudge: 0,
    }))
}

// ── REQ-TOOL-010: every debug view has its case, its fixture and a reference clear of every tie ────────────────────

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden/debug-views")
}

/// The suite's fixtures, each by its directory's name and the scene its `case.json` renders (`None` without one).
fn suite_fixtures() -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = std::fs::read_dir(fixtures())
        .expect("the suite's directory")
        .map(|d| {
            let name = d
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned();
            let harness = std::fs::read_to_string(fixtures().join(&name).join("case.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|j| j["render"]["harness"].as_str().map(str::to_owned));
            (name, harness)
        })
        .collect();
    out.sort();
    out
}

/// Checks that each of `ids`, the registry's debug entries, has a `debug-views` case: a case of
/// [`debug_cases`], or, for a structural view (`golden_scene::is_structural`; TASK-M1-13), the structural scene of its
/// case name (`validation::structural_scene::NAMES`).
fn check_coverage(ids: &[String]) {
    let cases = debug_cases().unwrap_or_else(|e| panic!("{e}"));
    for id in ids {
        let structural = golden_scene::is_structural(id)
            && validation::structural_scene::NAMES.contains(&golden_scene::case_name(id).as_str());
        assert!(
            structural || cases.iter().any(|c| &c.id == id),
            "the debug view `{id}` has no debug-views case"
        );
    }
}

/// Checks that each `debug-views` case has a fixture of `fixtures` naming its scene, and that every other fixture
/// renders a golden scene of another task's (`golden_scene::NAMES`: TASK-M1-10's `state_view` and `detail_view`;
/// `structural_scene::NAMES`: TASK-M1-13's structural views; the task's Notes say other tasks add their cases to this
/// suite), so that no fixture is left without a case or a scene.
fn check_fixtures(fixtures: &[(String, Option<String>)]) {
    let cases = debug_cases().unwrap_or_else(|e| panic!("{e}"));
    for c in cases {
        let harness = fixtures
            .iter()
            .find(|(name, _)| *name == c.name)
            .unwrap_or_else(|| panic!("`{}` has no fixture", c.name))
            .1
            .as_deref();
        assert_eq!(
            harness,
            Some(c.name.as_str()),
            "{}: the case renders another scene",
            c.name
        );
    }
    for (name, harness) in fixtures {
        let scene = harness.as_deref().unwrap_or_default();
        assert!(
            cases.iter().any(|c| c.name == *name)
                || golden_scene::NAMES.contains(&scene)
                || validation::structural_scene::NAMES.contains(&scene),
            "the fixture `{name}` is no debug-views case and renders no other golden scene"
        );
    }
}

/// The registry's entries tagged debug, by id.
fn debug_ids() -> Vec<String> {
    registry::registry()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .filter(|e| e.category == Category::Debug)
        .map(|e| e.id)
        .collect()
}

#[test]
fn debug_views_cover_the_registry() {
    let ids = debug_ids();
    for id in [
        "debug/live_shape",
        "debug/accumulators/ftle_running",
        "debug/derived/orbit_count",
        "debug/word/hash",
        "debug/reductions/masses_ternary",
        "debug/generated/n",
    ] {
        assert!(ids.iter().any(|i| i == id), "the registry has no `{id}`");
    }
    check_coverage(&ids);
    check_fixtures(&suite_fixtures());
}

negative_control!(
    debug_views_cover_the_registry,
    "a debug view registered with no case",
    expected = "has no debug-views case",
    {
        let mut ids = debug_ids();
        ids.push("debug/word/unregistered".to_owned());
        check_coverage(&ids);
    }
);

/// Each structural view (`render::structural::VIEWS`; TASK-M1-13) is covered by the structural scene of its name,
/// not a case of the showcase; a structural scene that is no view (`overlays`) covers no registry id.
#[test]
fn debug_views_structural_views_are_their_scenes() {
    let ids: Vec<String> = render::structural::VIEWS
        .iter()
        .map(|v| format!("debug/{v}"))
        .collect();
    let cases = debug_cases().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        ids.iter().all(|id| cases.iter().all(|c| &c.id != id)),
        "a structural view is a case of the showcase"
    );
    check_coverage(&ids);
}

negative_control!(
    debug_views_structural_views_are_their_scenes,
    "a structural scene that is no view registered as a debug view",
    expected = "the debug view `debug/overlays` has no debug-views case",
    check_coverage(&["debug/overlays".to_owned()])
);

#[test]
fn debug_views_fixtures_are_cases_or_scenes() {
    check_fixtures(&suite_fixtures());
}

negative_control!(
    debug_views_fixtures_are_cases_or_scenes,
    "a fixture of no case that renders no golden scene",
    expected =
        "the fixture `word-unknown` is no debug-views case and renders no other golden scene",
    {
        let mut fixtures = suite_fixtures();
        fixtures.push(("word-unknown".to_owned(), Some("word-unknown".to_owned())));
        check_fixtures(&fixtures);
    }
);

/// Checks that each of `cases`' renders sits at least [`MIN_TIE_MARGIN`] from every rounding tie.
fn check_margins(h: &GpuHarness, cases: &[&str], least: f64) {
    let near: Vec<String> = cases
        .iter()
        .filter_map(|name| {
            let pixels: Vec<Rgb> = render(h, &named(name)).into_iter().map(rgb).collect();
            let margin = tie_margin(&pixels);
            (margin < least).then(|| format!("`{name}` at {margin}"))
        })
        .collect();
    assert!(
        near.is_empty(),
        "renders within {least} of an 8-bit step from a rounding tie: {}",
        near.join(", ")
    );
}

#[test]
fn debug_views_render_far_from_ties() {
    let h = gpu();
    let cases = debug_cases().unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
    check_margins(&h, &names, MIN_TIE_MARGIN);
}

negative_control!(
    debug_views_render_far_from_ties,
    "a margin no render can reach",
    expected = "of an 8-bit step from a rounding tie: `word-hash`",
    check_margins(&gpu(), &["word-hash"], 0.5)
);

/// Checks that every pixel of `image` is the viridis ramp at `t`.
fn check_flat(s: &Scene, image: &[[f32; 4]], t: f64) {
    for i in 0..8 {
        check_tile(
            s,
            image,
            i,
            &|_| present::ramp_viridis(t),
            "the flat colour",
        );
    }
}

#[test]
fn debug_views_norm_error_is_flat_zero() {
    let s = named("live_shape-norm_error");
    let image = render(&gpu(), &s);
    check_flat(&s, &image, present::dbg_literal(0.0));
}

negative_control!(
    debug_views_norm_error_is_flat_zero,
    "the live shape view's mode 0, the direction cosines, is not flat",
    expected = "not the flat colour",
    {
        let s = named("live_shape");
        let image = render(&gpu(), &s);
        check_flat(&s, &image, present::dbg_literal(0.0));
    }
);

/// Checks that the live shape view, `wgsl` at each mode, draws the hatch where its value is undefined, on the showcase
/// set with three samples broken: sample 1 coincident at the origin (`I = 0`, so `n = 0/0`), sample 2's `θ̃` the absence NaN and
/// sample 3's `+inf`. Modes 0 and 2 hatch sample 1, mode 1 samples 2 and 3; every other tile is no hatch.
fn check_live_shape_undefined(wgsl: &str) {
    let h = gpu();
    for (mode, hatched) in [(0, [1].as_slice()), (1, &[2, 3]), (2, &[1])] {
        let mut s = recoloured(
            named("live_shape"),
            Colouring::Probe(
                wgsl.to_owned(),
                vec![("u_mode".to_owned(), vec![f64::from(mode)])],
            ),
        );
        s.set.sample(1).r([[0.0; 2]; 3]);
        s.set.sample(2).theta(f32::from_bits(0x7fc0_0000));
        s.set.sample(3).theta(f32::INFINITY);
        assert!(
            s.read(1).n.iter().all(|c| c.is_nan()),
            "sample 1's n is 0/0"
        );
        let image = render(&h, &s);
        for i in 0..8 {
            let (x, y) = s.pixels(i)[0];
            let hatch = near(
                rgb(image[(y * s.size().0 + x) as usize]),
                present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]),
            );
            let what = if hatched.contains(&i) {
                "the hatch"
            } else {
                "no hatch"
            };
            assert_eq!(
                hatch,
                hatched.contains(&i),
                "mode {mode}: sample {i} draws {}, not {what}",
                if hatch { "the hatch" } else { "a colour" }
            );
        }
    }
}

#[test]
fn debug_views_live_shape_hatches_undefined() {
    check_live_shape_undefined(&source("debug/live_shape"));
}

negative_control!(
    debug_views_live_shape_hatches_undefined,
    "the view before its guards, which colours an undefined n and θ̃",
    expected = "mode 0: sample 1 draws a colour, not the hatch",
    // The live shape view before it hatched an undefined `n` or `θ̃`: mode 0 the raw `½(n + 1)`, mode 1 unguarded.
    check_live_shape_undefined(
        "// @uniform u_mode: u32 = 0 [0, 2]
fn colour(ctx: Ctx) -> vec3<f32> {
    let n = ctx.sample.n;
    if (uniforms.u_mode == 0u) {
        return 0.5 * (n + vec3<f32>(1.0));
    }
    if (uniforms.u_mode == 1u) {
        return ramp_twilight(fract(ctx.sample.theta / 6.2831855));
    }
    return dbg_sentinel(length(n) - 1.0, ctx.frag_xy);
}
"
    )
);

/// Checks the `last_symbol` view, `colouring`, on the showcase set: the empty word (sample 0) and the truncated word
/// (sample 6) draw the hatch, every other sample its last symbol by `dbg_cat(·, 4)` (payload §2: meaningful iff
/// `length ≥ 1 && length ≠ 127`).
fn check_last_symbol(colouring: Colouring) {
    let s = showcase_scene(colouring);
    let image = render(&gpu(), &s);
    for i in 0..8 {
        let read = s.read(i);
        let length = golden_scene::fgw_length_raw(read.word);
        if length == 0 || length == 127 {
            assert!(i == 0 || i == 6, "sample {i}'s word is empty or truncated");
            check_tile(&s, &image, i, &present::debug_invalid, "the hatch");
        } else {
            let want = present::dbg_cat(read.last_symbol, 4);
            check_tile(&s, &image, i, &|_| want, "its last symbol");
        }
    }
}

#[test]
fn debug_views_last_symbol_gates_on_the_word() {
    check_last_symbol(Colouring::View("last_symbol"));
}

negative_control!(
    debug_views_last_symbol_gates_on_the_word,
    "the view ungated, which draws the empty word's stored 0 as symbol `a`",
    expected = "sample 0 of",
    check_last_symbol(Colouring::Probe(
        "fn colour(ctx: Ctx) -> vec3<f32> { return dbg_cat(ctx.sample.last_symbol, 4u); }\n"
            .to_owned(),
        Vec::new()
    ))
);

// ── REQ-TOOL-024: the derived views match a CPU reference ────────────────────────────────────────────────────────

/// The showcase scene coloured by `colouring`.
fn showcase_scene(colouring: Colouring) -> Scene {
    recoloured(named("derived-orbit_count"), colouring)
}

/// `⌊|θ̃| / 2π⌋` and `θ̃ < 0` in f64 from the stored `θ̃` (payload §5), which the showcase keeps away from every
/// multiple of 2π, so `floor` is stable.
fn winding_reference(theta: f32) -> (f32, f32) {
    let t = f64::from(theta);
    (
        (t.abs() / std::f64::consts::TAU).floor() as f32,
        if t < 0.0 { 1.0 } else { 0.0 },
    )
}

/// Checks the winding views on `s`, whose `θ̃` each sample's own: each probe writes the reference exactly, and each
/// view draws it, the count at its literal place and the sense as a flag.
fn check_winding(s: &Scene, reference: fn(f32) -> (f32, f32)) {
    let h = gpu();
    let probes = [
        render(
            &h,
            &showcase_scene(probe_of("debug/derived/orbit_count", &[])),
        ),
        render(
            &h,
            &showcase_scene(probe_of("debug/derived/retrograde", &[])),
        ),
    ];
    let views = [
        render(&h, &showcase_scene(debug("debug/derived/orbit_count"))),
        render(&h, &showcase_scene(debug("debug/derived/retrograde"))),
    ];
    for i in 0..8 {
        let theta = s.read(i).theta;
        let (count, retro) = reference(theta);
        assert_eq!(
            probed(s, &probes[0], i).to_bits(),
            count.to_bits(),
            "sample {i}: orbit_count of θ̃ = {theta} is {}, not {count}",
            probed(s, &probes[0], i)
        );
        assert_eq!(
            probed(s, &probes[1], i).to_bits(),
            retro.to_bits(),
            "sample {i}: retrograde of θ̃ = {theta} is {}, not {retro}",
            probed(s, &probes[1], i)
        );
        check_tile(
            s,
            &views[0],
            i,
            &|f| present::dbg_sentinel(count, f),
            "the count",
        );
        check_tile(
            s,
            &views[1],
            i,
            &|_| present::dbg_flag(retro == 1.0),
            "the sense",
        );
    }
}

/// The view `id` at its header's defaults.
fn debug(id: &str) -> Colouring {
    Colouring::Debug(case(id, &[]))
}

#[test]
fn derived_views_match_cpu_winding() {
    let s = showcase_scene(debug("debug/derived/orbit_count"));
    for i in 0..8 {
        let t = f64::from(s.read(i).theta).abs() / std::f64::consts::TAU;
        assert!(
            t == 0.0 || (t - t.round()).abs() > 1e-3,
            "sample {i}'s θ̃ is near a nonzero multiple of 2π"
        );
    }
    check_winding(&s, winding_reference);
}

negative_control!(
    derived_views_match_cpu_winding,
    "a reference that rounds the turns instead of flooring them",
    expected = "orbit_count of θ̃",
    check_winding(
        &showcase_scene(debug("debug/derived/orbit_count")),
        |theta| {
            let t = f64::from(theta);
            (
                (t.abs() / std::f64::consts::TAU).round() as f32,
                if t < 0.0 { 1.0 } else { 0.0 },
            )
        }
    )
);

/// The complexity proxy's edges (R-86, render contract Part 5): 0 and 1, both 0; each power of two named here and
/// the total one below it, on either side of a step; past f32's 2²⁴; and the top of the u32.
const TOTALS: [u32; 16] = [
    0,
    1,
    2,
    3,
    4,
    7,
    8,
    1023,
    1024,
    65_535,
    65_536,
    (1 << 24) - 1,
    1 << 24,
    (1 << 24) + 1,
    1 << 31,
    u32::MAX,
];

/// `⌊log₂ t⌋`, 0 for `t ≤ 1` (R-86), in integers: the place of the top set bit.
fn log2_reference(t: u32) -> u32 {
    if t <= 1 {
        0
    } else {
        31 - t.leading_zeros()
    }
}

/// Checks the derived `total_substeps_log2` view (render contract Part 6, the `times` row) over [`TOTALS`], one
/// sample each: its probe writes `reference` of the stored total exactly, and the view draws it on the ramp over
/// [0, 31].
fn check_total_substeps_log2(reference: fn(u32) -> u32) {
    let h = gpu();
    let id = "debug/derived/total_substeps_log2";
    let filled = |colouring| {
        let mut s = row_scene("total_substeps_log2", TOTALS.len() as u32, colouring)
            .unwrap_or_else(|e| panic!("{e}"));
        for (i, &t) in TOTALS.iter().enumerate() {
            s.set.sample(i as u32).total_substeps(t);
        }
        s
    };
    let (probe, view) = (filled(probe_of(id, &[])), filled(debug(id)));
    let (probe_image, view_image) = (render(&h, &probe), render(&h, &view));
    for (i, &t) in TOTALS.iter().enumerate() {
        let i = i as u32;
        let want = reference(t) as f32;
        let got = probed(&probe, &probe_image, i);
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "total_substeps_log2({t}) reads {got}, not {want}"
        );
        check_tile(
            &view,
            &view_image,
            i,
            &|_| present::dbg_lin(f64::from(want), 0.0, 31.0),
            "the proxy on [0, 31]",
        );
    }
}

#[test]
fn derived_views_match_cpu_total_substeps_log2() {
    check_total_substeps_log2(log2_reference);
}

negative_control!(
    derived_views_match_cpu_total_substeps_log2,
    "a reference that takes the bit length, ⌊log₂ t⌋ + 1, so a total of 1 reads 1",
    expected = "total_substeps_log2(1) reads 0, not 1",
    check_total_substeps_log2(|t| 32 - t.leading_zeros())
);

/// Checks the reduced crossing count on `s`: where the word is not truncated the probe writes `fgw_reduced_length`
/// exactly and the view draws it on the ramp over [0, 76]; where it is, the probe writes NaN and the view draws the
/// hatch (REQ-TOOL-156). `truncated` is the reference's validity.
fn check_reduced(s: &Scene, truncated: fn([u32; 4]) -> bool) {
    let h = gpu();
    let probe = render(
        &h,
        &showcase_scene(probe_of("debug/word/reduced_length", &[])),
    );
    let view = render(&h, &showcase_scene(debug("debug/word/reduced_length")));
    let raw = render(&h, &showcase_scene(Colouring::View("length")));
    let mut seen = [false; 2];
    for i in 0..8 {
        let word = s.read(i).word;
        let length = golden_scene::fgw_length_raw(word);
        let got = probed(s, &probe, i);
        if truncated(word) {
            seen[0] = true;
            assert!(
                got.is_nan(),
                "sample {i}: a truncated word's reduced length is {got}, not NaN"
            );
            check_tile(s, &view, i, &present::debug_invalid, "the hatch");
            check_tile(
                s,
                &raw,
                i,
                &|_| present::ramp_viridis(present::dbg_literal(127.0)),
                "127",
            );
        } else {
            seen[1] = true;
            assert_eq!(
                got.to_bits(),
                (length as f32).to_bits(),
                "sample {i}: the reduced length is {got}, not {length}"
            );
            let t = f64::from(length) / 76.0;
            check_tile(
                s,
                &view,
                i,
                &|_| present::ramp_viridis(t),
                "the ramp at the length",
            );
        }
    }
    assert_eq!(
        seen,
        [true, true],
        "the showcase holds a truncated word and others"
    );
}

#[test]
fn derived_views_match_cpu_reduced_crossing_count() {
    check_reduced(&showcase_scene(debug("debug/word/reduced_length")), |w| {
        golden_scene::fgw_length_raw(w) == 127
    });
}

negative_control!(
    derived_views_match_cpu_reduced_crossing_count,
    "a reference that takes the truncated word's 127 as its count",
    expected = "the reduced length is NaN, not 127",
    check_reduced(&showcase_scene(debug("debug/word/reduced_length")), |w| {
        golden_scene::fgw_length_raw(w) > 127
    })
);

/// The finalised FTLE in f64 from the stored f32 values, `S_final/(n · dt)` with `S_final = S + ln(δ/δ₀)` (payload
/// §5), and the f32 read's bound against it, `crates/kernel/tests/derived.rs`'s `ftle_bound`,
/// `U·(32 + 8·|L| + 10·|S_final|)/(n·dt)`; `None` where `ftle_valid` is false: a failed state, `n = 0` or no completed
/// renormalisation (payload §6; R-253, R-254).
fn ftle_reference(s: &Scene, i: u32) -> Option<(f64, f64)> {
    let st = s.set.simstate(i);
    let read = s.read(i);
    let failed = read.state >= 4;
    let n = read.t_end_step;
    let c = &s.context;
    if failed || n == 0 || n / c.n_renorm == 0 {
        return None;
    }
    let sq = |a: &[[f32; 2]; 3], b: &[[f32; 2]; 3]| -> f64 {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .map(|(&x, &y)| (f64::from(y) - f64::from(x)).powi(2))
            .sum()
    };
    let delta = (sq(&st.r, &st.r_sh) + sq(&st.p, &st.p_sh)).sqrt();
    let l = (delta / f64::from(c.delta_0)).ln();
    let s_final = f64::from(st.S) + l;
    let n_dt = f64::from(n) * f64::from(c.dt_macro);
    Some((
        s_final / n_dt,
        U * (32.0 + 8.0 * l.abs() + 10.0 * s_final.abs()) / n_dt,
    ))
}

type Reference = fn(&Scene, u32) -> Option<(f64, f64)>;

/// How a derived view draws sample `i` at a fragment, given the read's value and the probe's, the view's own.
type Draw = fn(&Scene, u32, f32, f32, [f64; 2]) -> Rgb;

/// A view that draws the read's value at its literal place, `dbg_sentinel`.
fn literal(_: &Scene, _: u32, read: f32, _: f32, frag: [f64; 2]) -> Rgb {
    present::dbg_sentinel(read, frag)
}

/// The energy-drift view at its header's defaults (render contract Part 5; R-381; TASK-M3-05): its own value `v`, the
/// probe's, at `symlog`'s place on the diverging ramp at the register's `eps_E` and `lin` range, under the suspect
/// styling of the sample's stored latches. The drift is a cancellation the fragment computes, and `symlog` at
/// `ε_E = 1e-6` resolves its f32 rounding, so the colour is checked at the view's own value, which the probe has
/// checked against the reference.
fn drift_drawn(s: &Scene, i: u32, _: f32, v: f32, frag: [f64; 2]) -> Rgb {
    let (energy, lz) = golden_scene::drift_suspects(&s.read(i));
    let eps = ledger::constants::EPS_E_DEFAULT.number();
    let lin_r = ledger::constants::DRIFT_LIN_R_E.number();
    // The view's failed-sample gate first, `sd_is_failed`: `sim_failed`, `decode_failed` and the reserved codes 6–7
    // (a failed sample's reference is a failed-state value, payload §1).
    if s.read(i).state >= ledger::display::State::SimFailed.code()
        || ledger::gen::numeric::non_finite(v)
        || ledger::gen::numeric::non_finite(s.read(i).E_0)
    {
        return present::debug_invalid(frag);
    }
    let read = s.read(i);
    let band = present::drift_band_energy(read.r, read.p, s.masses(i));
    let shown = present::dbg_drift_shown(v, present::DRIFT_SYMLOG, band);
    let rgb = present::dbg_drift(shown, present::DRIFT_SYMLOG, false, lin_r, eps, frag);
    present::dbg_suspect(rgb, v, energy, lz, frag)
}

/// Checks the derived view `id` on `s`: where `reference` gives a value, the probe is within its bound of it and the
/// view draws the read's value as `draw` does; elsewhere the probe is NaN and the view draws the hatch.
fn check_continuous(
    s: &Scene,
    id: &str,
    reference: Reference,
    read: fn(&Scene, u32) -> f32,
    draw: Draw,
) {
    let h = gpu();
    let probe = render(&h, &showcase_scene(probe_of(id, &[])));
    let view = render(&h, &showcase_scene(debug(id)));
    let mut seen = [false; 2];
    for i in 0..8 {
        let got = probed(s, &probe, i);
        match reference(s, i) {
            Some((want, bound)) => {
                seen[0] = true;
                assert!(
                    (f64::from(got) - want).abs() <= bound,
                    "sample {i}: `{id}` reads {got}, {} from the reference {want}, past {bound}",
                    (f64::from(got) - want).abs()
                );
                let v = read(s, i);
                check_tile(s, &view, i, &|f| draw(s, i, v, got, f), "the value");
            }
            None => {
                seen[1] = true;
                assert!(
                    got.is_nan(),
                    "sample {i}: `{id}` reads {got} where it is invalid"
                );
                check_tile(s, &view, i, &present::debug_invalid, "the hatch");
            }
        }
    }
    assert!(seen[0], "`{id}`: no sample is valid");
}

#[test]
fn derived_views_match_cpu_finalised_ftle() {
    let s = showcase_scene(debug("debug/derived/ftle"));
    check_continuous(
        &s,
        "debug/derived/ftle",
        ftle_reference,
        |s, i| s.read(i).ftle,
        literal,
    );
    let invalid = (0..8).filter(|&i| ftle_reference(&s, i).is_none()).count();
    assert_eq!(
        invalid, 3,
        "the unstepped and the two failed samples are invalid"
    );
}

negative_control!(
    derived_views_match_cpu_finalised_ftle,
    "a reference of plain S/t, the partial interval not finalised",
    expected = "from the reference",
    check_continuous(
        &showcase_scene(debug("debug/derived/ftle")),
        "debug/derived/ftle",
        |s, i| {
            let (_, bound) = ftle_reference(s, i)?;
            let st = s.set.simstate(i);
            let n_dt = f64::from(s.read(i).t_end_step) * f64::from(s.context.dt_macro);
            Some((f64::from(st.S) / n_dt, bound))
        },
        |s, i| s.read(i).ftle,
        literal
    )
);

/// The current drift `H(r, p) − E_0` in f64 from the stored f32 values and the sample's own masses, `G = 1`
/// (integrator dd §3.5; payload §5), and its bound, `crates/kernel/tests/derived.rs`'s `DRIFT_TOL`, 1e-6 of the terms'
/// scale `|K| + |V| + |E_0|`: the drift is a cancellation, so its error is the terms'.
fn drift_reference(s: &Scene, i: u32) -> Option<(f64, f64)> {
    let st = s.set.simstate(i);
    let m = s.masses(i).map(f64::from);
    let f = |x: f32| f64::from(x);
    let k: f64 = (0..3)
        .map(|j| (f(st.p[j][0]).powi(2) + f(st.p[j][1]).powi(2)) / (2.0 * m[j]))
        .sum();
    let v: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(a, b)| {
            let d = (f(st.r[a][0]) - f(st.r[b][0])).hypot(f(st.r[a][1]) - f(st.r[b][1]));
            -m[a] * m[b] / d
        })
        .sum();
    let e_0 = f(st.E_0);
    Some((k + v - e_0, 1e-6 * (k.abs() + v.abs() + e_0.abs())))
}

#[test]
fn derived_views_match_cpu_current_drift() {
    let s = showcase_scene(debug("debug/derived/energy_drift"));
    let masses: Vec<[f32; 3]> = (0..8).map(|i| s.masses(i)).collect();
    assert!(
        masses.windows(2).all(|w| w[0] != w[1]),
        "each sample has its own masses"
    );
    check_continuous(
        &s,
        "debug/derived/energy_drift",
        drift_reference,
        |s, i| s.read(i).energy_drift,
        drift_drawn,
    );
}

negative_control!(
    derived_views_match_cpu_current_drift,
    "a reference with the masses of the twin's default, thirds, not the sample's",
    expected = "from the reference",
    check_continuous(
        &showcase_scene(debug("debug/derived/energy_drift")),
        "debug/derived/energy_drift",
        |s, i| {
            let (_, bound) = drift_reference(s, i)?;
            Some((
                f64::from(s.read_with(i, [1.0 / 3.0; 3]).energy_drift),
                bound,
            ))
        },
        |s, i| s.read(i).energy_drift,
        drift_drawn
    )
);

// ── REQ-TOOL-025, REQ-TOOL-155: the whole-word hash and the symbol at slot k ─────────────────────────────────────────

/// The fixture words: every freely reduced word of length 0 to 3 (53 of them), then words of 10, 40 and 76 symbols
/// and the truncated word, each built by the kernel's append from its symbols.
fn fixture_words() -> Vec<([u32; 4], Vec<u32>)> {
    let mut seqs: Vec<Vec<u32>> = vec![Vec::new()];
    let mut layer: Vec<Vec<u32>> = vec![Vec::new()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for w in &layer {
            for s in 0..4u32 {
                if w.last().is_some_and(|&p| p ^ 1 == s) {
                    continue;
                }
                let mut v = w.clone();
                v.push(s);
                next.push(v);
            }
        }
        seqs.extend(next.iter().cloned());
        layer = next;
    }
    let cycle = |n: usize| (0..n).map(|k| [0, 2, 1, 3][k % 4]).collect::<Vec<u32>>();
    seqs.extend([cycle(10), cycle(40), cycle(76), vec![2; 77]]);
    seqs.into_iter().map(|q| (appended(&q).0, q)).collect()
}

/// The scene of the fixture words, one per sample, coloured by `colouring`.
fn words_scene(colouring: Colouring) -> Scene {
    let words = fixture_words();
    let mut s =
        row_scene("fixture words", words.len() as u32, colouring).unwrap_or_else(|e| panic!("{e}"));
    for (i, (w, _)) in (0u32..).zip(&words) {
        s.set.sample(i).word_raw(*w);
    }
    s
}

/// Checks that `fold` gives each fixture word its own 24-bit colour, and that the word-hash view draws each word as
/// `dbg_hash_word`, so distinct words take distinct colours on screen, but the truncated word, which draws the hatch
/// (payload §3: word-derived quantities are invalid once truncated).
fn check_hash(fold: fn([u32; 4]) -> u32) {
    let words = fixture_words();
    for (a, (wa, qa)) in words.iter().enumerate() {
        for (wb, qb) in &words[a + 1..] {
            assert!(wa != wb, "the fixture words {qa:?} and {qb:?} are one word");
            assert!(
                fold(*wa) & 0xff_ffff != fold(*wb) & 0xff_ffff,
                "the words {qa:?} and {qb:?} share a colour"
            );
        }
    }
    let s = words_scene(debug("debug/word/hash"));
    let image = render(&gpu(), &s);
    let mut truncated = 0;
    for (i, (w, _)) in (0u32..).zip(&words) {
        if golden_scene::fgw_length_raw(*w) == 127 {
            truncated += 1;
            check_tile(&s, &image, i, &present::debug_invalid, "the hatch");
        } else {
            check_tile(
                &s,
                &image,
                i,
                &|_| present::dbg_hash_word(*w),
                "the word's hash",
            );
        }
    }
    assert_eq!(truncated, 1, "the fixture's one truncated word");
}

#[test]
fn word_hash_and_symbol_at_k_distinct_words_distinct_colours() {
    assert_eq!(fixture_words().len(), 57);
    check_hash(present::word_hash);
}

negative_control!(
    word_hash_and_symbol_at_k_distinct_words_distinct_colours,
    "a fold over the low limb alone, which drops the length",
    expected = "share a colour",
    check_hash(|w| present::pcg(w[0]))
);

/// Checks that the symbol-at-k view, at each slot `k` of `ks`, shows each fixture word's `k`-th appended symbol: the
/// probe writes its code exactly and the view draws its class, or, past the word's length or in a truncated word, NaN
/// and the hatch. `symbol` is the reference.
fn check_symbols(ks: &[u32], symbol: fn(&[u32], u32) -> Option<u32>) {
    let words = fixture_words();
    let h = gpu();
    for &k in ks {
        let params = [("u_k", f64::from(k))];
        let probe = render(
            &h,
            &words_scene(probe_of("debug/word/symbol_at_k", &params)),
        );
        let s = words_scene(Colouring::Debug(case("debug/word/symbol_at_k", &params)));
        let view = render(&h, &s);
        for (i, (_, seq)) in (0u32..).zip(&words) {
            let got = probed(&s, &probe, i);
            match symbol(seq, k) {
                Some(want) => {
                    assert_eq!(
                        got.to_bits(),
                        (want as f32).to_bits(),
                        "{seq:?}: the symbol at {k} reads {got}, not {want}"
                    );
                    check_tile(
                        &s,
                        &view,
                        i,
                        &|_| present::dbg_cat(want, 4),
                        "the symbol's class",
                    );
                }
                None => {
                    assert!(got.is_nan(), "{seq:?}: slot {k} reads {got}, not NaN");
                    check_tile(&s, &view, i, &present::debug_invalid, "the hatch");
                }
            }
        }
    }
}

/// The `k`-th symbol of the appended sequence `seq`, freely reduced on append; none past its length or once it is
/// truncated, past 76 symbols.
fn appended_symbol(seq: &[u32], k: u32) -> Option<u32> {
    (seq.len() <= 76)
        .then(|| seq.get(k as usize).copied())
        .flatten()
}

#[test]
fn word_hash_and_symbol_at_k_matches_the_appended_sequence() {
    let (w, _) = appended(&[0, 2, 3]);
    assert_eq!(golden_scene::fgw_symbol(w, 3), FGW_NO_SYMBOL);
    check_symbols(&[0, 1, 2, 3, 9, 39, 75], appended_symbol);
}

negative_control!(
    word_hash_and_symbol_at_k_matches_the_appended_sequence,
    "a reference that reads the sequence from its end",
    expected = "the symbol at",
    check_symbols(&[0], |seq, k| {
        let len = seq.len();
        (len <= 76 && (k as usize) < len).then(|| seq[len - 1 - k as usize])
    })
);

// ── REQ-VAL-010, REQ-VAL-122, REQ-TOOL-154, REQ-TOOL-157: the vector fields' reductions ──────────────────────────────

/// The ledger's vector fields.
fn vector_fields() -> Vec<&'static str> {
    ledger::gen::validate(&ledger::layout())
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .filter(|e| matches!(e.ty, FieldType::Vector { .. }))
        .map(|e| e.name)
        .collect()
}

/// Checks that `entries` list, for each of `fields`, both reductions, '‖·‖ as scalar' and 'as direction-cosines', each
/// a debug colour occupant.
fn check_reductions(entries: &[registry::Entry], fields: &[&str]) {
    for field in fields {
        for (name, id) in registry::vector_reductions(field) {
            let e = entries
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("`{field}` has no '{name}' view, `{id}`"));
            assert_eq!(e.category, Category::Debug, "`{id}` is not tagged debug");
            assert_eq!(e.slot, Shape::Colour, "`{id}` is not a colour occupant");
        }
    }
}

#[test]
fn norm_n_views_registry_lists_both_reductions() {
    let fields = vector_fields();
    for f in ["n", "r", "p"] {
        assert!(
            fields.contains(&f),
            "`{f}` is not a vector field of the ledger"
        );
    }
    check_reductions(
        &registry::registry().unwrap_or_else(|e| panic!("{e}")),
        &fields,
    );
}

negative_control!(
    norm_n_views_registry_lists_both_reductions,
    "a registry with n's direction cosines removed",
    expected = "`n` has no 'as direction-cosines' view",
    {
        let entries: Vec<registry::Entry> = registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter(|e| e.id != "debug/reductions/n_dircos")
            .collect();
        check_reductions(&entries, &vector_fields());
    }
);

/// A random configuration and positive masses summing to 1, from `next`, a uniform draw on [0, 1).
fn configuration(next: &mut dyn FnMut() -> f64) -> ([[f32; 2]; 3], [f32; 3]) {
    let mut r = [[0f32; 2]; 3];
    r.iter_mut()
        .flatten()
        .for_each(|x| *x = (4.0 * next() - 2.0) as f32);
    let raw = [0, 1, 2].map(|_| 0.05 + next());
    let sum: f64 = raw.iter().sum();
    (r, raw.map(|m| (m / sum) as f32))
}

/// The test render of `‖n‖ − 1`: 512 samples, each a random configuration with random masses, `n` read in the
/// fragment through the read side and its norm's error written by a probe.
fn norm_scene() -> Scene {
    let wgsl = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(length(ctx.sample.n) - 1.0, 0.0, 0.0); }\n";
    let mut s = row_scene(
        "‖n‖ − 1",
        512,
        Colouring::Probe(wgsl.to_owned(), Vec::new()),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut state = 0x5eed_u64;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    for i in 0..512 {
        let (r, m) = configuration(&mut next);
        s.set.sample(i).r(r);
        let ic = s.set.ic(i);
        (ic.m0, ic.m1, ic.m2) = (m[0], m[1], m[2]);
    }
    s
}

/// The largest `|‖n‖ − 1|` the probe wrote over `s`, which is checked against `tol`, and the same from the Rust read
/// side's `n` in f32.
fn check_norm(s: &Scene, tol: f64) -> (f64, f64) {
    let image = render(&gpu(), s);
    let mut worst = (0f64, 0f64);
    for i in 0..s.context.grid.sample_count() {
        let got = f64::from(probed(s, &image, i)).abs();
        assert!(
            got <= tol,
            "sample {i}: ‖n‖ − 1 is {got}, past the tolerance {tol}"
        );
        let n = shape(s.set.simstate(i).r, s.masses(i));
        let cpu = (n.iter().map(|x| x * x).sum::<f32>().sqrt() - 1.0).abs();
        worst = (worst.0.max(got), worst.1.max(f64::from(cpu)));
    }
    worst
}

#[test]
fn norm_n_views_norm_within_tolerance() {
    assert_eq!(NORM_TOL, 64.0 * U, "the register's n_norm_tol is 64 U");
    let (gpu_worst, cpu_worst) = check_norm(&norm_scene(), NORM_TOL);
    println!(
        "REQ-VAL-122 evidence: over 512 random configurations, max |‖n‖ − 1| is {gpu_worst:e} rendered at f32 \
         ({:.2} U) and {cpu_worst:e} from the Rust read side at f32 ({:.2} U); confirmed tolerance {NORM_TOL:e} \
         (64 U, R-433)",
        gpu_worst / U,
        cpu_worst / U
    );
}

negative_control!(
    norm_n_views_norm_within_tolerance,
    "a tolerance of zero, which f32 rounding does not meet",
    expected = "past the tolerance",
    {
        check_norm(&norm_scene(), 0.0);
    }
);

/// Checks that the direction-cosines views of `n`, `r` and `p`, and the ternary masses view, draw their renderings:
/// `dbg_dircos3` of the read's `n`, `dbg_dircos6` of `r` and `p`, `dbg_ternary` of the masses, with equal masses white
/// and each vertex its primary. `ternary` is the masses' reference.
fn check_renderings(ternary: fn([f32; 3], [f64; 2]) -> Rgb) {
    let h = gpu();
    for (name, field) in [
        ("reductions-n_dircos", "n"),
        ("reductions-r_dircos", "r"),
        ("reductions-p_dircos", "p"),
    ] {
        let s = named(name);
        let image = render(&h, &s);
        for i in 0..8 {
            let read = s.read(i);
            let want: Box<dyn Fn([f64; 2]) -> Rgb> = match field {
                "n" => Box::new(move |f| present::dbg_dircos3(read.n, f)),
                "r" => Box::new(move |f| present::dbg_dircos6(read.r, f)),
                _ => Box::new(move |f| present::dbg_dircos6(read.p, f)),
            };
            check_tile(&s, &image, i, &*want, "the direction cosines");
        }
    }
    let s = named("reductions-masses_ternary");
    let image = render(&h, &s);
    let corners = [[1.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for i in 0..8 {
        let m = s.masses(i);
        check_tile(&s, &image, i, &|f| ternary(m, f), "the ternary colour");
        if let Some(c) = corners.get(i as usize) {
            check_tile(&s, &image, i, &|_| *c, "white or a primary");
        }
    }
}

#[test]
fn norm_n_views_direction_cosines_and_masses_draw_their_renderings() {
    check_renderings(present::dbg_ternary);
}

negative_control!(
    norm_n_views_direction_cosines_and_masses_draw_their_renderings,
    "masses scaled by their sum rather than their maximum",
    expected = "the ternary colour",
    check_renderings(|m, _| {
        let sum: f32 = m.iter().sum();
        m.map(|x| f64::from(x / sum))
    })
);

/// One input of the direction-cosines and ternary helpers: the WGSL call, its CPU twin's colour at a pixel, and the
/// colour it is expected to draw there, `None` for the hatch.
struct Undefined {
    call: String,
    twin: Box<dyn Fn([f64; 2]) -> Rgb>,
    want: Option<Rgb>,
}

/// `x` as a WGSL f32 of its exact bits.
fn bits(x: f32) -> String {
    format!("bitcast<f32>({:#010x}u)", x.to_bits())
}

/// The helpers' inputs at and beside their undefined cases: no positive mass, a zero vector, an absence NaN, each the
/// hatch; a smallest positive mass, a vector along one axis, one body alone, each its colour.
fn undefined_cases() -> Vec<Undefined> {
    let absent = f32::from_bits(present::ABSENT_NAN_BITS);
    let mut out = Vec::new();
    for (m, want) in [
        ([0.0, 0.0, 0.0], None),
        ([-1.0, -0.5, -0.25], None),
        ([absent, 0.5, 0.5], None),
        ([1e-3, 0.0, 0.0], Some([1.0, 0.0, 0.0])),
    ] {
        out.push(Undefined {
            call: format!(
                "dbg_ternary(vec3<f32>({}), ctx.frag_xy)",
                m.map(bits).join(", ")
            ),
            twin: Box::new(move |f| present::dbg_ternary(m, f)),
            want,
        });
    }
    for (v, want) in [
        ([0.0, 0.0, 0.0], None),
        ([absent, 0.0, 1.0], None),
        ([0.0, 0.0, 2.0], Some([0.5, 0.5, 1.0])),
    ] {
        out.push(Undefined {
            call: format!(
                "dbg_dircos3(vec3<f32>({}), ctx.frag_xy)",
                v.map(bits).join(", ")
            ),
            twin: Box::new(move |f| present::dbg_dircos3(v, f)),
            want,
        });
    }
    for (v, want) in [
        ([[0.0, 0.0]; 3], None),
        ([[0.0, 0.0], [0.0, absent], [1.0, 0.0]], None),
        ([[0.0, 0.0], [0.0, 3.0], [0.0, 0.0]], Some([0.0, 1.0, 0.0])),
    ] {
        let pairs: Vec<String> = v
            .iter()
            .map(|b| format!("vec2<f32>({}, {})", bits(b[0]), bits(b[1])))
            .collect();
        out.push(Undefined {
            call: format!(
                "dbg_dircos6(array<vec2<f32>, 3>({}), ctx.frag_xy)",
                pairs.join(", ")
            ),
            twin: Box::new(move |f| present::dbg_dircos6(v, f)),
            want,
        });
    }
    out
}

/// Checks that each of `cases` draws, on the GPU, its CPU twin's colour, and that the twin is the hatch where `want`
/// is `None` and `want` elsewhere.
fn check_undefined(cases: &[Undefined]) {
    let h = gpu();
    for c in cases {
        let wgsl = format!(
            "fn colour(ctx: Ctx) -> vec3<f32> {{ return {}; }}\n",
            c.call
        );
        let s = row_scene(
            "an undefined direction",
            1,
            Colouring::Probe(wgsl, Vec::new()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let image = render(&h, &s);
        check_tile(&s, &image, 0, &*c.twin, "the CPU twin");
        let what = format!("`{}`'s colour", c.call);
        match c.want {
            Some(colour) => check_tile(&s, &image, 0, &|_| colour, &what),
            None => check_tile(&s, &image, 0, &present::debug_invalid, &what),
        }
    }
}

#[test]
fn norm_n_views_undefined_directions_draw_the_hatch() {
    check_undefined(&undefined_cases());
}

negative_control!(
    norm_n_views_undefined_directions_draw_the_hatch,
    "no positive mass expected to draw black rather than the hatch",
    expected = "`dbg_ternary(vec3<f32>(bitcast<f32>(0x00000000u)",
    {
        let mut cases = undefined_cases();
        cases[0].want = Some([0.0; 3]);
        check_undefined(&cases);
    }
);

/// Checks that `dbg_hash_u32` of each of `values` draws, on the GPU, `twin`'s colour of it.
fn check_hash_u32(values: &[u32], twin: fn(u32) -> Rgb) {
    let h = gpu();
    for &v in values {
        let wgsl = format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return dbg_hash_u32({v}u); }}\n");
        let s = row_scene("a hashed word", 1, Colouring::Probe(wgsl, Vec::new()))
            .unwrap_or_else(|e| panic!("{e}"));
        let image = render(&h, &s);
        check_tile(
            &s,
            &image,
            0,
            &|_| twin(v),
            &format!("dbg_hash_u32({v})'s twin"),
        );
    }
}

#[test]
fn word_hash_and_symbol_at_k_hash_u32_shares_the_byte_step() {
    for v in [0u32, 1, 0xdead_beef, u32::MAX] {
        assert_eq!(
            present::dbg_hash_u32(v),
            present::dbg_bytes_rgb(present::pcg(v)),
            "dbg_hash_u32({v}) is not the PCG hash's byte step"
        );
    }
    check_hash_u32(&[0, 1, 0xdead_beef, u32::MAX], present::dbg_hash_u32);
}

negative_control!(
    word_hash_and_symbol_at_k_hash_u32_shares_the_byte_step,
    "a twin that hashes the next word",
    expected = "dbg_hash_u32(0)'s twin",
    check_hash_u32(&[0], |v| present::dbg_hash_u32(v.wrapping_add(1)))
);

mod derived_views {
    use ledger::schema::FieldType;
    use render::present::{self, Rgb};
    use render::registry;
    use validation::golden_scene::{
        appended, row_scene, Colouring, DebugCase, Scene, STATE_SIM_FAILED,
    };
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const TOL: f64 = 1e-5;

    /// The f32 unit roundoff, `2⁻²⁴`, as `crates/kernel/tests/derived.rs` takes it.
    const U: f64 = f32::EPSILON as f64 / 2.0;

    /// the requirement's tolerance on `‖n‖ − 1` at f32, 64 U = 2⁻¹⁸, confirmed by the human at the M1 gate and read
    /// from the constants register's `n_norm_tol` (`qa_.rs` holds the entry to 64 U). Its derivation
    /// (first-order rounding of `a`, `b`, `p`, `q`, `I` and the divisions) bounds each component of `n` as well, so the
    /// same figure holds `n` against its f64 reference.
    const NORM_TOL: f64 = ledger::constants::N_NORM_TOL.number();

    /// `crates/kernel/tests/derived.rs`'s drift tolerance: 1e-6 relative to `|K| + |V| + |E_0|`.
    const DRIFT_TOL: f64 = 1e-6;

    /// The scene context's `dt_macro` as the fragment reads it, an f32, its `δ₀` and renormalisation interval
    /// (`validation::golden_scene`'s `context`).
    const DT: f64 = 0.01f32 as f64;
    const DELTA_0: f64 = 1e-6;
    const N_RENORM: u32 = 16;

    const TWO_PI: f64 = std::f64::consts::TAU;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn render(h: &GpuHarness, s: &Scene) -> Vec<[f32; 4]> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
    }

    fn source(id: &str) -> String {
        registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("the registry has no `{id}`"))
            .source
    }

    fn params(p: &[(&str, f64)]) -> Vec<(String, Vec<f64>)> {
        p.iter().map(|(k, v)| ((*k).to_owned(), vec![*v])).collect()
    }

    /// The view `id` itself, at `p` over its header's defaults.
    fn view(id: &str, p: &[(&str, f64)]) -> Colouring {
        Colouring::Debug(Box::leak(Box::new(DebugCase {
            name: format!("qa {id}"),
            id: id.to_owned(),
            params: params(p),
            nudge: 0,
        })))
    }

    /// The view `id`'s `value`, written exactly in red.
    fn probe(id: &str, p: &[(&str, f64)]) -> Colouring {
        let wgsl = format!(
            "{}\nfn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>(view_value(ctx), 0.0, 0.0); }}\n",
            source(id).replace("fn colour(", "fn qa_shown(")
        );
        Colouring::Probe(wgsl, params(p))
    }

    /// A WGSL expression over `ctx`, written in red.
    fn expr(e: &str) -> Colouring {
        Colouring::Probe(
            format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>({e}, 0.0, 0.0); }}\n"),
            Vec::new(),
        )
    }

    fn scene(n: u32, c: Colouring) -> Scene {
        row_scene("qa ", n, c).unwrap_or_else(|e| panic!("{e}"))
    }

    fn rgb(p: [f32; 4]) -> Rgb {
        [p[0], p[1], p[2]].map(f64::from)
    }

    /// Sample `i`'s first pixel's red channel.
    fn red(s: &Scene, img: &[[f32; 4]], i: u32) -> f32 {
        let (x, y) = s.pixels(i)[0];
        img[(y * s.size().0 + x) as usize][0]
    }

    /// Sample `i`'s first pixel's colour.
    fn colour_at(s: &Scene, img: &[[f32; 4]], i: u32) -> Rgb {
        let (x, y) = s.pixels(i)[0];
        rgb(img[(y * s.size().0 + x) as usize])
    }

    /// Every pixel of sample `i` is `want` at that pixel within `tol`.
    fn tile(
        s: &Scene,
        img: &[[f32; 4]],
        i: u32,
        tol: f64,
        want: &dyn Fn([f64; 2]) -> Rgb,
        what: &str,
    ) {
        let w = s.size().0;
        for (x, y) in s.pixels(i) {
            let got = rgb(img[(y * w + x) as usize]);
            let c = want([f64::from(x) + 0.5, f64::from(y) + 0.5]);
            assert!(
                got.iter().zip(&c).all(|(a, b)| (a - b).abs() <= tol),
                "sample {i}, pixel ({x}, {y}): {got:?} is not {what} {c:?}"
            );
        }
    }

    /// The literal place of a stored value on viridis, render contract Part 5's `dbg_sentinel`: `0.5 + 0.5·x/(1 + |x|)`.
    fn literal(x: f64) -> Rgb {
        present::ramp_viridis(0.5 + 0.5 * x / (1.0 + x.abs()))
    }

    /// A seeded uniform draw on [0, 1) (splitmix64).
    fn rng(seed: u64) -> impl FnMut() -> f64 {
        let mut s = seed;
        move || {
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    // ── The shape-sphere point, chart_reference §3.1, in f64 ─────────────────────────────────────────────────────

    /// `n = ((a − b)/I, 2p/I, 2q/I)` from the mass-weighted Jacobi vectors `ρ̃ = √μ_ρ (r₁ − r₀)`,
    /// `λ̃ = √μ_λ (r₂ − r₀₁)`, `μ_ρ = m₀m₁/M₀₁`, `μ_λ = m₂M₀₁` (M = 1), `q` the standard cross `ρ̃ₓλ̃_y − ρ̃_yλ̃ₓ`. `cross`
    /// is the sign the reference gives `q`: +1 is the requirement's; −1 the superseded convention, for the control.
    fn shape_f64(r: [[f32; 2]; 3], m: [f32; 3], cross: f64) -> [f64; 3] {
        let r = r.map(|b| b.map(f64::from));
        let m = m.map(f64::from);
        let m01 = m[0] + m[1];
        let (mr, ml) = (m[0] * m[1] / m01, m[2] * m01);
        let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]].map(|x| x * mr.sqrt());
        let c = [0, 1].map(|k| (m[0] * r[0][k] + m[1] * r[1][k]) / m01);
        let lam = [r[2][0] - c[0], r[2][1] - c[1]].map(|x| x * ml.sqrt());
        let a = rho[0] * rho[0] + rho[1] * rho[1];
        let b = lam[0] * lam[0] + lam[1] * lam[1];
        let i = a + b;
        let p = rho[0] * lam[0] + rho[1] * lam[1];
        let q = cross * (rho[0] * lam[1] - rho[1] * lam[0]);
        [(a - b) / i, 2.0 * p / i, 2.0 * q / i]
    }

    /// A random configuration in [−2, 2)² per body and positive masses summing to 1.
    fn config(next: &mut dyn FnMut() -> f64) -> ([[f32; 2]; 3], [f32; 3]) {
        let mut r = [[0f32; 2]; 3];
        r.iter_mut()
            .flatten()
            .for_each(|x| *x = (4.0 * next() - 2.0) as f32);
        let raw = [0, 1, 2].map(|_| 0.05 + next());
        let sum: f64 = raw.iter().sum();
        let m = raw.map(|x| (x / sum) as f32);
        (r, m)
    }

    fn set_masses(s: &mut Scene, i: u32, m: [f32; 3]) {
        let ic = s.set.ic(i);
        (ic.m0, ic.m1, ic.m2) = (m[0], m[1], m[2]);
    }

    /// 64 random configurations plus the corpus's landmarks: the equilateral `L⁺` (`n = (0, 0, 1)`, bodies 0 → 1 → 2
    /// anticlockwise), its mirror `L⁻`, the 0–1 near-collision (`n → (−1, 0, 0)`), a collinear (Euler-type) line (`w = 0`).
    fn shape_cases() -> Vec<([[f32; 2]; 3], [f32; 3])> {
        let mut next = rng(0x0012_5ea5);
        let mut out: Vec<_> = (0..64).map(|_| config(&mut next)).collect();
        let h = (3f32).sqrt() / 2.0;
        let eq = [1.0 / 3.0; 3];
        out.push(([[0.0, 0.0], [1.0, 0.0], [0.5, h]], eq));
        out.push(([[0.0, 0.0], [1.0, 0.0], [0.5, -h]], eq));
        out.push((
            [[0.3, 0.2], [0.3 + 1e-3, 0.2], [-0.7, 0.4]],
            [0.5, 0.3, 0.2],
        ));
        out.push(([[-1.0, 0.0], [0.25, 0.0], [1.5, 0.0]], [0.2, 0.5, 0.3]));
        out
    }

    fn shape_scene(c: Colouring, cases: &[([[f32; 2]; 3], [f32; 3])]) -> Scene {
        let mut s = scene(cases.len() as u32, c);
        for (i, (r, m)) in (0u32..).zip(cases) {
            s.set.sample(i).r(*r);
            set_masses(&mut s, i, *m);
        }
        s
    }

    /// The live shape view at `u_mode` 0 draws `½(n + 1)` of the f64 shape point (with `cross`'s sign), each channel within
    /// half of [`NORM_TOL`] plus one rounding, and `debug/reductions/n_dircos` draws the same; the landmarks land where
    /// chart_reference §3.1 puts them.
    fn check_live_shape_mode0(cross: f64) {
        let cases = shape_cases();
        let h = gpu();
        for id in ["debug/live_shape", "debug/reductions/n_dircos"] {
            let p: &[(&str, f64)] = if id == "debug/live_shape" {
                &[("u_mode", 0.0)]
            } else {
                &[]
            };
            let s = shape_scene(view(id, p), &cases);
            let img = render(&h, &s);
            for (i, (r, m)) in (0u32..).zip(&cases) {
                let n = shape_f64(*r, *m, cross);
                let want = n.map(|x| 0.5 * (x + 1.0));
                tile(
                    &s,
                    &img,
                    i,
                    0.5 * NORM_TOL + U,
                    &|_| want,
                    &format!("`{id}`: ½(n + 1) of the shape point"),
                );
            }
        }
        let n = shape_f64(cases[64].0, cases[64].1, 1.0);
        assert!(
            (n[2] - 1.0).abs() < 1e-6,
            "L⁺ is not at w = +1 by this reference: {n:?}"
        );
        let n = shape_f64(cases[66].0, cases[66].1, 1.0);
        assert!(
            n[0] < -0.999,
            "the 0–1 near-collision is not near (−1, 0, 0): {n:?}"
        );
    }

    #[test]
    fn live_shape_mode0_is_half_n_plus_one_of_the_shape_point() {
        check_live_shape_mode0(1.0);
    }

    negative_control!(
        live_shape_mode0_is_half_n_plus_one_of_the_shape_point,
        "the superseded negative-cross convention, which puts L⁺ at the other pole",
        expected = "½(n + 1) of the shape point",
        check_live_shape_mode0(-1.0)
    );

    /// `‖n‖ − 1`, `norm` read in the fragment from `ctx.sample.n`, within the requirement's proposed tolerance on every shape
    /// case, the landmarks included.
    fn check_norm(norm: &str) {
        let tol = NORM_TOL;
        let cases = shape_cases();
        let s = shape_scene(expr(&format!("{norm} - 1.0")), &cases);
        let img = render(&gpu(), &s);
        for i in 0..cases.len() as u32 {
            let e = f64::from(red(&s, &img, i));
            assert!(
                e.abs() <= tol,
                "sample {i}: ‖n‖ − 1 = {e:e}, past {tol:e} ({:?})",
                cases[i as usize]
            );
        }
    }

    #[test]
    fn norm_n_within_tolerance_on_the_landmarks() {
        check_norm("length(ctx.sample.n)");
    }

    negative_control!(
        norm_n_within_tolerance_on_the_landmarks,
        "a norm that drops n's third component, which L⁺ (n = (0, 0, 1)) exposes",
        expected = "‖n‖ − 1 =",
        check_norm("length(ctx.sample.n.xy)")
    );

    /// A live shape case: whether it is coincident, its `θ̃`, its positions and its masses.
    type UndefinedCase = (bool, f32, [[f32; 2]; 3], [f32; 3]);

    /// Every live shape mode maps an undefined value to the invalid colour (payload §1; render contract Part 4, Part 5's
    /// live shape views): a coincident configuration (`I = 0`, `n = 0/0`) in modes 0 and 2, a NaN or infinite `θ̃` in
    /// mode 1; each defined value draws its mode's colour. `undefined(mode, coincident, θ̃)` says where the hatch is due.
    fn check_live_shape_undefined(undefined: fn(u32, bool, f32) -> bool) {
        let third = [1.0f32 / 3.0; 3];
        let h3 = (3f32).sqrt() / 2.0;
        let lagrange = [[1.0f32, 0.0], [-0.5, h3], [-0.5, -h3]];
        // Each coincident case exactly so in f32: at the origin, and at a dyadic point with dyadic masses, whose pair
        // centre `(m0·r0 + m1·r1)/m01` is exact, so `ρ = λ = 0` and `I = 0`.
        let cases: [UndefinedCase; 6] = [
            (true, 1.0, [[0.0; 2]; 3], third),
            (false, f32::NAN, lagrange, third),
            (false, f32::INFINITY, lagrange, third),
            (false, f32::NEG_INFINITY, lagrange, third),
            (false, 1.0, lagrange, third),
            (true, -2.0, [[0.5, -0.25]; 3], [0.25, 0.25, 0.5]),
        ];
        let h = gpu();
        for mode in 0u32..3 {
            let mut s = scene(
                cases.len() as u32,
                view("debug/live_shape", &[("u_mode", f64::from(mode))]),
            );
            for (i, &(_, theta, r, m)) in (0u32..).zip(&cases) {
                s.set.sample(i).r(r).theta(theta);
                set_masses(&mut s, i, m);
            }
            let img = render(&h, &s);
            for (i, &(coincident, theta, r, m)) in (0u32..).zip(&cases) {
                let what = format!("mode {mode}, coincident {coincident}, θ̃ {theta}");
                if undefined(mode, coincident, theta) {
                    tile(
                        &s,
                        &img,
                        i,
                        TOL,
                        &present::debug_invalid,
                        &format!("the hatch ({what})"),
                    );
                    continue;
                }
                let (want, name) = match mode {
                    0 => (shape_f64(r, m, 1.0).map(|x| 0.5 * (x + 1.0)), "½(n + 1)"),
                    1 => (
                        present::ramp_twilight((f64::from(theta) / TWO_PI).rem_euclid(1.0)),
                        "Twilight",
                    ),
                    _ => (literal(0.0), "‖n‖ − 1's literal place"),
                };
                tile(
                    &s,
                    &img,
                    i,
                    0.5 * NORM_TOL + U + TOL,
                    &|_| want,
                    &format!("{name} ({what})"),
                );
            }
        }
    }

    #[test]
    fn live_shape_hatches_undefined_values() {
        check_live_shape_undefined(|mode, coincident, theta| {
            if mode == 1 {
                !theta.is_finite()
            } else {
                coincident
            }
        });
    }

    negative_control!(
        live_shape_hatches_undefined_values,
        "Twilight expected of a NaN θ̃, as if the phase were never undefined",
        expected = "is not Twilight (mode 1, coincident false, θ̃ NaN)",
        check_live_shape_undefined(|mode, coincident, _| mode != 1 && coincident)
    );

    /// Mode 1: Twilight at `fract(θ̃/2π)`, negative `θ̃` wrapping into [0, 1).
    fn check_twilight(wrap: fn(f64) -> f64) {
        let thetas = [0.3f32, 3.5, -0.4, -8.2, 15.9, -22.7, 40.1, 100.5];
        let mut s = scene(8, view("debug/live_shape", &[("u_mode", 1.0)]));
        for (i, t) in (0u32..).zip(thetas) {
            s.set.sample(i).theta(t);
        }
        let img = render(&gpu(), &s);
        for (i, t) in (0u32..).zip(thetas) {
            let want = present::ramp_twilight(wrap(f64::from(t) / TWO_PI));
            tile(&s, &img, i, TOL, &|_| want, "Twilight at θ̃/2π mod 1");
        }
    }

    #[test]
    fn live_shape_mode1_is_twilight_of_theta() {
        check_twilight(|x| x - x.floor());
    }

    negative_control!(
        live_shape_mode1_is_twilight_of_theta,
        "a wrap of |θ̃|, which mirrors the retrograde phases",
        expected = "Twilight at θ̃/2π mod 1",
        check_twilight(|x| x.abs() - x.abs().floor())
    );

    // ── the derived views ─────────────────────────────────────────────────────────────────────────────────

    /// `θ̃` values kept off every multiple of 2π: below one turn, just past one, many turns, and negative.
    const THETAS: [f32; 12] = [
        0.1, 6.0, 6.5, 12.7, 1000.3, 31.0, -0.1, -6.5, -13.0, -77.7, -1000.3, 3.0,
    ];

    /// orbit_count and retrograde, each through its view's `value` and its colour: the count `⌊|θ̃|/2π⌋` exactly, on
    /// viridis at its literal place; retrograde `θ̃ < 0`, green true and red false (`dbg_flag`).
    fn check_winding(count: fn(f64) -> f64) {
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(THETAS.len() as u32, c);
            for (i, t) in (0u32..).zip(THETAS) {
                s.set.sample(i).theta(t);
            }
            s
        };
        let (sp, sv) = (
            fill(probe("debug/derived/orbit_count", &[])),
            fill(view("debug/derived/orbit_count", &[])),
        );
        let (ip, iv) = (render(&h, &sp), render(&h, &sv));
        for (i, t) in (0u32..).zip(THETAS) {
            let want = count(f64::from(t));
            let got = f64::from(red(&sp, &ip, i));
            assert_eq!(got, want, "θ̃ = {t}: orbit_count reads {got}, not {want}");
            tile(&sv, &iv, i, TOL, &|_| literal(want), "orbit_count's place");
        }
        let (sp, sv) = (
            fill(probe("debug/derived/retrograde", &[])),
            fill(view("debug/derived/retrograde", &[])),
        );
        let (ip, iv) = (render(&h, &sp), render(&h, &sv));
        let green = present::srgb8([0, 158, 115]);
        let vermillion = present::srgb8([213, 94, 0]);
        for (i, t) in (0u32..).zip(THETAS) {
            let retro = t < 0.0;
            assert_eq!(
                red(&sp, &ip, i),
                if retro { 1.0 } else { 0.0 },
                "θ̃ = {t}: retrograde"
            );
            tile(
                &sv,
                &iv,
                i,
                TOL,
                &|_| if retro { green } else { vermillion },
                "retrograde's flag",
            );
        }
    }

    #[test]
    fn derived_orbit_count_and_retrograde_exact() {
        check_winding(|t| (t.abs() / TWO_PI).floor());
    }

    negative_control!(
        derived_orbit_count_and_retrograde_exact,
        "a count that rounds rather than floors",
        expected = "orbit_count reads",
        check_winding(|t| (t.abs() / TWO_PI).round())
    );

    /// The free reduction of `seq` (codes `a = 0, A = 1, b = 2, B = 3`, each `s`'s inverse `s ^ 1`), and whether it was
    /// truncated: a push onto 76 symbols (payload §3, `fgw_capacity`).
    fn reduce(seq: &[u32]) -> (Vec<u32>, bool) {
        let mut out: Vec<u32> = Vec::new();
        for &s in seq {
            if out.last() == Some(&(s ^ 1)) {
                out.pop();
            } else if out.len() == 76 {
                return (out, true);
            } else {
                out.push(s);
            }
        }
        (out, false)
    }

    /// Sequences with and without cancellation, one at the cap, one past it.
    fn sequences() -> Vec<Vec<u32>> {
        let cyc = |n: usize| (0..n).map(|k| [0u32, 2, 1, 3][k % 4]).collect::<Vec<_>>();
        vec![
            vec![],
            vec![0, 1],
            vec![2, 0, 1, 3],
            vec![0, 2, 3, 2],
            vec![3, 3, 0, 2, 1],
            cyc(20),
            [cyc(30), vec![3, 2], cyc(5)].concat(),
            cyc(76),
            [cyc(76), vec![1]].concat(),
            [cyc(76), vec![2]].concat(),
            vec![2; 77],
            vec![0; 90],
        ]
    }

    /// The reduced crossing count: its view's value is the reduced length exactly, NaN when truncated; its colour
    /// `len/76` on viridis, the hatch when truncated; the raw `length` view shows 127 literally there.
    fn check_reduced(reference: fn(&[u32]) -> (Vec<u32>, bool)) {
        let seqs = sequences();
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(seqs.len() as u32, c);
            for (i, q) in (0u32..).zip(&seqs) {
                s.set.sample(i).word_raw(appended(q).0);
            }
            s
        };
        let sp = fill(probe("debug/word/reduced_length", &[]));
        let sv = fill(view("debug/word/reduced_length", &[]));
        let sl = fill(Colouring::View("length"));
        let (ip, iv, il) = (render(&h, &sp), render(&h, &sv), render(&h, &sl));
        for (i, q) in (0u32..).zip(&seqs) {
            let (red_seq, truncated) = reference(q);
            let got = red(&sp, &ip, i);
            if truncated {
                assert!(
                    got.is_nan(),
                    "{q:?}: a truncated word's reduced count reads {got}, not NaN"
                );
                tile(&sv, &iv, i, TOL, &present::debug_invalid, "the hatch");
                tile(&sl, &il, i, TOL, &|_| literal(127.0), "127's literal place");
            } else {
                let len = red_seq.len() as f32;
                assert_eq!(got, len, "{q:?}: the reduced count reads {got}, not {len}");
                tile(
                    &sv,
                    &iv,
                    i,
                    TOL,
                    &|_| present::ramp_viridis(f64::from(len) / 76.0),
                    "len/76 on viridis",
                );
            }
        }
    }

    #[test]
    fn derived_reduced_crossing_count_exact() {
        check_reduced(reduce);
    }

    negative_control!(
        derived_reduced_crossing_count_exact,
        "a count of every push, with no cancellation",
        expected = "the reduced count reads",
        check_reduced(|q| ((q.iter().copied().take(76).collect()), q.len() > 76))
    );

    /// The ftle cases: `(n, S, δ/δ₀, failed)`.
    const FTLE_CASES: [(u32, f32, f32, bool); 9] = [
        (16, 0.5, 3.0, false),
        (30, 1.2, 0.7, false),
        (100, 2.4, 40.0, false),
        (999, 6.0, 1.0, false),
        (17, -0.3, 2.5, false),
        (0, 0.0, 1.0, false),
        (10, 0.2, 2.0, false),
        (15, 0.2, 2.0, false),
        (64, 1.0, 2.0, true),
    ];

    /// `ftle = S_final/(n·dt)`, `S_final = S + ln(δ/δ₀)`, valid iff not failed, `n > 0` and `n/16 > 0` (payload §5, §6),
    /// against its view's value, within `derived.rs`'s `ftle_bound`; NaN and the hatch otherwise.
    fn check_ftle(finalise: bool) {
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(FTLE_CASES.len() as u32, c);
            for (i, &(n, big_s, ratio, failed)) in (0u32..).zip(&FTLE_CASES) {
                let r = [[0.3f32, -0.2], [-0.5, 0.4], [0.2, -0.2]];
                let p = [[0.1f32, 0.2], [-0.15, 0.05], [0.05, -0.25]];
                // The shadow off by δ split over two components, a 3-4-5 split.
                let d = (DELTA_0 * f64::from(ratio)) as f32;
                let mut rs = r;
                rs[0][0] += 0.6 * d;
                let mut ps = p;
                ps[2][1] -= 0.8 * d;
                let mut b = s.set.sample(i);
                b.r(r).p(p).r_sh(rs).p_sh(ps).S(big_s).times(n, 0);
                if failed {
                    b.state(STATE_SIM_FAILED);
                }
            }
            s
        };
        let sp = fill(probe("debug/derived/ftle", &[]));
        let sv = fill(view("debug/derived/ftle", &[]));
        let (ip, iv) = (render(&h, &sp), render(&h, &sv));
        for (i, &(n, big_s, _, failed)) in (0u32..).zip(&FTLE_CASES) {
            let st = sp.set.simstate(i);
            let d2: f64 = (0..3)
                .flat_map(|b| (0..2).map(move |k| (b, k)))
                .map(|(b, k)| {
                    let dr = f64::from(st.r_sh[b][k]) - f64::from(st.r[b][k]);
                    let dp = f64::from(st.p_sh[b][k]) - f64::from(st.p[b][k]);
                    dr * dr + dp * dp
                })
                .sum();
            let l = (d2.sqrt() / DELTA_0).ln();
            let got = red(&sp, &ip, i);
            let valid = !failed && n > 0 && n / N_RENORM > 0;
            if !valid {
                assert!(
                    got.is_nan(),
                    "n = {n}, failed {failed}: ftle reads {got}, not NaN"
                );
                tile(&sv, &iv, i, TOL, &present::debug_invalid, "the hatch");
                continue;
            }
            let s_final = f64::from(big_s) + if finalise { l } else { 0.0 };
            let n_dt = f64::from(n) * DT;
            let want = s_final / n_dt;
            let bound = U * (32.0 + 8.0 * l.abs() + 10.0 * s_final.abs()) / n_dt;
            assert!(
                (f64::from(got) - want).abs() <= bound,
                "n = {n}: ftle reads {got}, not {want} within {bound:e}"
            );
            tile(&sv, &iv, i, TOL, &|_| literal(want), "ftle's place");
        }
    }

    #[test]
    fn derived_ftle_finalised() {
        check_ftle(true);
    }

    negative_control!(
        derived_ftle_finalised,
        "plain S/t, the partial interval not finalised (payload §5's rejected form)",
        expected = "ftle reads",
        check_ftle(false)
    );

    /// The horizon cases, `(n, S, δ/δ₀, failed)`: the ftle cases and two of a negative exponent (`S_final < 0`), where
    /// a bare division would give a negative time.
    const HORIZON_CASES: [(u32, f32, f32, bool); 11] = [
        FTLE_CASES[0],
        FTLE_CASES[1],
        FTLE_CASES[2],
        FTLE_CASES[3],
        FTLE_CASES[4],
        FTLE_CASES[5],
        FTLE_CASES[6],
        FTLE_CASES[7],
        FTLE_CASES[8],
        (100, -2.0, 1.0, false),
        (64, -1.2, 2.0, false),
    ];

    /// The horizon view's `ε` at its default, f32's unit roundoff `2⁻²³` (`EPS` in the view's header).
    const EPS_DEFAULT: f64 = f32::EPSILON as f64;

    /// The rounding the view's `ln`, division and ramp add to the exponent's own bound, relative: 16 U.
    const HORIZON_SLACK: f64 = 16.0 * U;

    /// How a reference gives the horizon: bare division by the exponent, or the view's rule (a non-positive exponent
    /// grows no error, its horizon unbounded); and the `ε` it takes, the uniform's or the default whatever the uniform.
    #[derive(Clone, Copy)]
    struct HorizonRule {
        bare_division: bool,
        fixed_eps: bool,
    }

    /// The horizon view against `t_max = ln(1/ε)/ftle` on [`HORIZON_CASES`], at the uniform `ε` given: for an exponent
    /// above its bound, the horizon within the interval the exponent's bound and [`HORIZON_SLACK`] allow; below minus
    /// its bound, exactly the largest f32 drawn at the ramp's end; invalid, NaN and the hatch. The criterion is written
    /// here, before the first run: no sample's exponent may sit within its bound of zero, where the sign is not decided.
    fn check_horizon(eps: f32, rule: HorizonRule) {
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(HORIZON_CASES.len() as u32, c);
            for (i, &(n, big_s, ratio, failed)) in (0u32..).zip(&HORIZON_CASES) {
                let r = [[0.3f32, -0.2], [-0.5, 0.4], [0.2, -0.2]];
                let p = [[0.1f32, 0.2], [-0.15, 0.05], [0.05, -0.25]];
                let d = (DELTA_0 * f64::from(ratio)) as f32;
                let mut rs = r;
                rs[0][0] += 0.6 * d;
                let mut ps = p;
                ps[2][1] -= 0.8 * d;
                let mut b = s.set.sample(i);
                b.r(r).p(p).r_sh(rs).p_sh(ps).S(big_s).times(n, 0);
                if failed {
                    b.state(STATE_SIM_FAILED);
                }
            }
            s
        };
        let eps_param = [("EPS", f64::from(eps))];
        let sp = fill(probe("debug/derived/horizon", &eps_param));
        let sv = fill(view("debug/derived/horizon", &eps_param));
        let (ip, iv) = (render(&h, &sp), render(&h, &sv));
        let ln_inv_eps = -(if rule.fixed_eps {
            EPS_DEFAULT
        } else {
            f64::from(eps)
        })
        .ln();
        let mut seen = [0u32; 3];
        for (i, &(n, big_s, _, failed)) in (0u32..).zip(&HORIZON_CASES) {
            let got = red(&sp, &ip, i);
            if failed || n == 0 || n / N_RENORM == 0 {
                assert!(
                    got.is_nan(),
                    "n = {n}, failed {failed}: the horizon reads {got}, not NaN"
                );
                tile(&sv, &iv, i, TOL, &present::debug_invalid, "the hatch");
                continue;
            }
            let st = sp.set.simstate(i);
            let d2: f64 = (0..3)
                .flat_map(|b| (0..2).map(move |k| (b, k)))
                .map(|(b, k)| {
                    let dr = f64::from(st.r_sh[b][k]) - f64::from(st.r[b][k]);
                    let dp = f64::from(st.p_sh[b][k]) - f64::from(st.p[b][k]);
                    dr * dr + dp * dp
                })
                .sum();
            let l = (d2.sqrt() / DELTA_0).ln();
            let s_final = f64::from(big_s) + l;
            let n_dt = f64::from(n) * DT;
            let lambda = s_final / n_dt;
            let bound = U * (32.0 + 8.0 * l.abs() + 10.0 * s_final.abs()) / n_dt;
            assert!(
                lambda.abs() > bound,
                "n = {n}: the exponent {lambda} is within its bound {bound:e} of zero, its sign undecided"
            );
            if lambda > 0.0 {
                seen[0] += 1;
                let (lo, hi) = (
                    ln_inv_eps / (lambda + bound) * (1.0 - HORIZON_SLACK),
                    ln_inv_eps / (lambda - bound) * (1.0 + HORIZON_SLACK),
                );
                assert!(
                    (lo..=hi).contains(&f64::from(got)),
                    "n = {n}: the horizon reads {got}, not in [{lo}, {hi}] of ln(1/ε)/ftle"
                );
                tile(
                    &sv,
                    &iv,
                    i,
                    TOL,
                    &|_| present::dbg_log(f64::from(got), 1.0),
                    "the horizon's place",
                );
            } else if rule.bare_division {
                seen[1] += 1;
                let want = ln_inv_eps / lambda;
                assert!(
                    (f64::from(got) - want).abs()
                        <= want.abs() * (bound / lambda.abs() + HORIZON_SLACK),
                    "n = {n}: the horizon reads {got}, not the bare division's {want}"
                );
            } else {
                seen[1] += 1;
                assert_eq!(
                    got.to_bits(),
                    f32::MAX.to_bits(),
                    "n = {n}: ftle {lambda} grows no error, yet the horizon reads {got}, not the largest f32"
                );
                tile(
                    &sv,
                    &iv,
                    i,
                    TOL,
                    &|_| present::ramp_viridis(1.0),
                    "the ramp's end",
                );
            }
            seen[2] += 1;
        }
        assert!(
            seen[0] >= 4 && seen[1] == 2,
            "the cases cover the positive and the non-positive exponents: {seen:?}"
        );
    }

    const REAL_RULE: HorizonRule = HorizonRule {
        bare_division: false,
        fixed_eps: false,
    };

    #[test]
    fn horizon_map() {
        check_horizon(f32::EPSILON, REAL_RULE);
    }

    /// `ε` is the uniform's: f64's unit roundoff, as f32 holds it, gives the longer horizon.
    const EPS_F64: f32 = 1.1102230246251565e-16_f64 as f32;

    #[test]
    fn horizon_map_eps_is_the_uniform() {
        check_horizon(EPS_F64, REAL_RULE);
    }

    negative_control!(
        horizon_map,
        "a bare division, which reads a negative time for a negative exponent",
        expected = "not the bare division's",
        check_horizon(
            f32::EPSILON,
            HorizonRule {
                bare_division: true,
                ..REAL_RULE
            }
        )
    );

    negative_control!(
        horizon_map_eps_is_the_uniform,
        "a horizon at the default ε whatever the uniform says",
        expected = "not in [",
        check_horizon(
            EPS_F64,
            HorizonRule {
                fixed_eps: true,
                ..REAL_RULE
            }
        )
    );

    /// `H(r, p) − E_0` (`K = Σ‖pᵢ‖²/2mᵢ`, `V = −Σ mᵢmⱼ/‖rᵢ − rⱼ‖`, G = 1) with the sample's own masses, against the
    /// current-drift view's value within [`DRIFT_TOL`] of `|K| + |V| + |E_0|`, and its colour at that value's place.
    fn check_drift(kinetic_half: f64) {
        let mut next = rng(0xd71f);
        let cases: Vec<_> = (0..16)
            .map(|_| {
                let (r, m) = config(&mut next);
                let mut p = [[0f32; 2]; 3];
                p.iter_mut()
                    .flatten()
                    .for_each(|x| *x = (next() - 0.5) as f32);
                (r, p, m, (next() * 2.0 - 1.5) as f32)
            })
            .collect();
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(cases.len() as u32, c);
            for (i, (r, p, m, e0)) in (0u32..).zip(&cases) {
                s.set.sample(i).r(*r).p(*p).E_0(*e0);
                set_masses(&mut s, i, *m);
            }
            s
        };
        let sp = fill(probe("debug/derived/energy_drift", &[]));
        let sv = fill(view("debug/derived/energy_drift", &[]));
        let (ip, iv) = (render(&h, &sp), render(&h, &sv));
        for (i, (r, p, m, e0)) in (0u32..).zip(&cases) {
            let f = |x: f32| f64::from(x);
            let k: f64 = (0..3)
                .map(|j| kinetic_half * (f(p[j][0]).powi(2) + f(p[j][1]).powi(2)) / f(m[j]))
                .sum();
            let v: f64 = [(0, 1), (0, 2), (1, 2)]
                .iter()
                .map(|&(a, b)| {
                    -f(m[a]) * f(m[b]) / (f(r[a][0]) - f(r[b][0])).hypot(f(r[a][1]) - f(r[b][1]))
                })
                .sum();
            let want = k + v - f(*e0);
            let tol = DRIFT_TOL * (k.abs() + v.abs() + f(*e0).abs());
            let got = f64::from(red(&sp, &ip, i));
            assert!(
                (got - want).abs() <= tol,
                "sample {i}: the drift reads {got}, not {want} within {tol:e}"
            );
            // The view's default is `symlog` on `diverging` at `ε_E = 1e-6`, these drifts well past
            // its neutral band.
            let s_x = (1.0 + want.abs() / 1e-6).ln().copysign(want);
            let place = 0.5 + 0.5 * s_x / (1.0 + s_x.abs());
            let want_rgb = render::present::drift_ramp(place, false);
            tile(&sv, &iv, i, TOL, &|_| want_rgb, "the drift's place");
        }
    }

    #[test]
    fn derived_current_drift_is_h_minus_e0() {
        check_drift(0.5);
    }

    negative_control!(
        derived_current_drift_is_h_minus_e0,
        "a kinetic term of ‖p‖²/m, without the half",
        expected = "the drift reads",
        check_drift(1.0)
    );

    // ── the accumulator views ─────────────────────────────────────────────────────────────────────────────

    /// Running `S/t`, `t = n·dt`, within `7U` relative (`derived.rs`'s product and division), NaN at `n = 0`; and the
    /// Welford slope `C_ty/C_tt(n)`, `C_tt = h²n(n² − 1)/12`, within `15U` relative (`derived.rs`'s `DIFFUSION_REL`), NaN
    /// for `n < 2`.
    fn check_accumulators(c_tt: fn(f64) -> f64) {
        let cases: [(u32, f32, f32); 7] = [
            (0, 0.0, 1e-4),
            (1, 0.3, 1e-4),
            (2, 0.4, 3e-5),
            (3, 0.9, -2e-4),
            (40, 1.7, 1.5e-3),
            (999, 6.2, -7e-3),
            (65535, 30.0, 0.25),
        ];
        let h = gpu();
        let fill = |c: Colouring| {
            let mut s = scene(cases.len() as u32, c);
            for (i, &(n, big_s, cty)) in (0u32..).zip(&cases) {
                s.set.sample(i).times(n, 0).S(big_s).C_ty(cty);
            }
            s
        };
        let sr = fill(probe("debug/accumulators/ftle_running", &[]));
        let sd = fill(probe("debug/accumulators/diffusion_slope", &[]));
        let (ir, id) = (render(&h, &sr), render(&h, &sd));
        for (i, &(n, big_s, cty)) in (0u32..).zip(&cases) {
            let nf = f64::from(n);
            let got = red(&sr, &ir, i);
            if n == 0 {
                assert!(got.is_nan(), "S/t at n = 0 reads {got}, not NaN");
            } else {
                let want = f64::from(big_s) / (nf * DT);
                assert!(
                    (f64::from(got) - want).abs() <= 7.0 * U * want.abs(),
                    "n = {n}: S/t reads {got}, not {want}"
                );
            }
            let got = red(&sd, &id, i);
            if n < 2 {
                assert!(got.is_nan(), "the slope at n = {n} reads {got}, not NaN");
            } else {
                let want = f64::from(cty) / c_tt(nf);
                assert!(
                    (f64::from(got) - want).abs() <= 15.0 * U * want.abs(),
                    "n = {n}: the slope reads {got}, not {want}"
                );
            }
        }
    }

    #[test]
    fn accumulator_running_ftle_and_welford_slope() {
        check_accumulators(|n| DT * DT * n * (n * n - 1.0) / 12.0);
    }

    negative_control!(
        accumulator_running_ftle_and_welford_slope,
        "C_tt without the 1/12",
        expected = "the slope reads",
        check_accumulators(|n| DT * DT * n * (n * n - 1.0))
    );

    // ── the whole-word hash and symbol-at-k ─────────────────────────────────────────────────

    /// Render contract Part 5's PCG (Jarzynski & Olano 2020, `pcg_hash`), wrapping u32.
    fn pcg(v: u32) -> u32 {
        let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }

    /// The IEC 61966-2-1 sRGB decode.
    fn decode(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// `h`'s low three bytes, low first, as 8-bit sRGB red, green, blue, in linear RGB.
    fn bytes_rgb(h: u32) -> Rgb {
        [h & 255, (h >> 8) & 255, (h >> 16) & 255].map(|b| decode(f64::from(b) / 255.0))
    }

    /// The fixture words: each one-bit change of a base word in each limb, the length bits included, and real words.
    fn hash_words() -> Vec<[u32; 4]> {
        let base = [0x1234_5678u32, 0x9abc_def0, 0x0f0f_0f0f, 0x0a00_0001];
        let mut out = vec![base, [0; 4]];
        for limb in 0..4 {
            for bit in [0, 7, 15, 24, 25, 31] {
                let mut w = base;
                w[limb] ^= 1 << bit;
                out.push(w);
            }
        }
        out.push([base[3], base[2], base[1], base[0]]);
        for q in sequences() {
            out.push(appended(&q).0);
        }
        let mut unique: Vec<[u32; 4]> = Vec::new();
        for w in out {
            if !unique.contains(&w) {
                unique.push(w);
            }
        }
        unique
    }

    /// The word-hash view draws `fold`'s colour for each fixture word, and the drawn colours are pairwise distinct; a
    /// truncated word (stored length 127) draws the hatch, every word derivation being invalid for it (payload §3).
    fn check_hash(fold: fn([u32; 4]) -> u32) {
        let words = hash_words();
        let truncated = |w: &[u32; 4]| w[3] >> 25 == 127;
        assert!(
            words.iter().any(truncated) && !words.iter().all(truncated),
            "the fixture holds both truncated and whole words"
        );
        let mut s = scene(words.len() as u32, view("debug/word/hash", &[]));
        for (i, w) in (0u32..).zip(&words) {
            s.set.sample(i).word_raw(*w);
        }
        let img = render(&gpu(), &s);
        for (i, w) in (0u32..).zip(&words) {
            if truncated(w) {
                tile(&s, &img, i, TOL, &present::debug_invalid, "the hatch");
            } else {
                tile(
                    &s,
                    &img,
                    i,
                    TOL,
                    &|_| bytes_rgb(fold(*w)),
                    &format!("the fold of {w:08x?}"),
                );
            }
        }
        let whole: Vec<usize> = (0..words.len())
            .filter(|&i| !truncated(&words[i]))
            .collect();
        for (j, &a) in whole.iter().enumerate() {
            for &b in &whole[j + 1..] {
                let (ca, cb) = (colour_at(&s, &img, a as u32), colour_at(&s, &img, b as u32));
                assert!(
                    ca.iter().zip(&cb).any(|(x, y)| (x - y).abs() > TOL),
                    "the words {:08x?} and {:08x?} draw one colour",
                    words[a],
                    words[b]
                );
            }
        }
    }

    #[test]
    fn word_hash_is_the_limb_fold() {
        check_hash(|w| pcg(w[3] ^ pcg(w[2] ^ pcg(w[1] ^ pcg(w[0])))));
    }

    negative_control!(
        word_hash_is_the_limb_fold,
        "the fold taken from the top limb down",
        expected = "the fold of",
        check_hash(|w| pcg(w[0] ^ pcg(w[1] ^ pcg(w[2] ^ pcg(w[3])))))
    );

    /// The `last_symbol` view (payload §2: no in-band "none" code, meaningful iff `length ≥ 1 && length ≠ 127`): where
    /// `meaningful(len, truncated)` holds it draws the stored symbol by `dbg_cat(·, 4)` (render contract Part 6, word
    /// views), elsewhere the hatch. Each sample stores the reduced word's last symbol, or `1` (`A`) for the empty word,
    /// whose stored value "may hold any value" (payload §3) and so must not show.
    fn check_last_symbol(meaningful: fn(usize, bool) -> bool) {
        let seqs = sequences();
        let mut s = scene(seqs.len() as u32, Colouring::View("last_symbol"));
        let mut want = Vec::new();
        for (i, q) in (0u32..).zip(&seqs) {
            let (w, truncated) = reduce(q);
            let last = w.last().copied().unwrap_or(1);
            s.set.sample(i).word_raw(appended(q).0).last_symbol(last);
            want.push((meaningful(w.len(), truncated), last, w.len(), truncated));
        }
        assert!(
            want.iter().any(|&(_, _, n, t)| n == 0 && !t) && want.iter().any(|&(_, _, _, t)| t),
            "the fixture holds the empty and a truncated word"
        );
        let img = render(&gpu(), &s);
        for (i, &(shown, last, n, t)) in (0u32..).zip(&want) {
            if shown {
                tile(
                    &s,
                    &img,
                    i,
                    TOL,
                    &|_| present::dbg_cat(last, 4),
                    &format!("last symbol {last} (length {n}, truncated {t})"),
                );
            } else {
                tile(
                    &s,
                    &img,
                    i,
                    TOL,
                    &present::debug_invalid,
                    &format!("the hatch (length {n}, truncated {t})"),
                );
            }
        }
    }

    #[test]
    fn last_symbol_hatches_the_empty_and_truncated_word() {
        check_last_symbol(|len, truncated| len >= 1 && !truncated);
    }

    negative_control!(
        last_symbol_hatches_the_empty_and_truncated_word,
        "a gate on truncation alone, showing the empty word's stored symbol",
        expected = "is not last symbol 1 (length 0",
        check_last_symbol(|_, truncated| !truncated)
    );

    /// The symbol at each slot `k` is the freely reduced appended sequence's `k`-th, exactly; none (NaN) past its length
    /// or in a truncated word.
    fn check_symbols(reference: fn(&[u32]) -> (Vec<u32>, bool)) {
        let seqs = sequences();
        let h = gpu();
        for k in [0u32, 1, 2, 4, 19, 33, 75] {
            let mut s = scene(
                seqs.len() as u32,
                probe("debug/word/symbol_at_k", &[("u_k", f64::from(k))]),
            );
            for (i, q) in (0u32..).zip(&seqs) {
                s.set.sample(i).word_raw(appended(q).0);
            }
            let img = render(&h, &s);
            for (i, q) in (0u32..).zip(&seqs) {
                let (w, truncated) = reference(q);
                let got = red(&s, &img, i);
                match w.get(k as usize).filter(|_| !truncated) {
                    Some(&sym) => assert_eq!(
                        got, sym as f32,
                        "{q:?}: the symbol at {k} reads {got}, not {sym}"
                    ),
                    None => assert!(
                        got.is_nan(),
                        "{q:?}: the symbol at {k} reads {got}, not NaN"
                    ),
                }
            }
        }
    }

    #[test]
    fn word_symbol_at_k_is_the_reduced_sequence() {
        check_symbols(reduce);
    }

    negative_control!(
        word_symbol_at_k_is_the_reduced_sequence,
        "the sequence as pushed, with no cancellation",
        expected = "the symbol at",
        check_symbols(|q| (q.to_vec(), q.len() > 76))
    );

    // ── the ternary masses ────────────────────────────────────────────────────────────────────────────────

    fn check_ternary(scale: fn([f64; 3]) -> f64) {
        let masses: [[f32; 3]; 7] = [
            [1.0 / 3.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.5, 0.3, 0.2],
            [0.2, 0.2, 0.6],
            [0.1, 0.45, 0.45],
        ];
        let id = format!(
            "debug/reductions/{}",
            ledger::gen::catalogue::MASSES_TERNARY
        );
        let mut s = scene(masses.len() as u32, view(&id, &[]));
        for (i, m) in (0u32..).zip(&masses) {
            set_masses(&mut s, i, *m);
        }
        let img = render(&gpu(), &s);
        for (i, m) in (0u32..).zip(&masses) {
            let m = m.map(f64::from);
            let k = scale(m);
            tile(
                &s,
                &img,
                i,
                TOL,
                &|_| m.map(|x| x / k),
                "(m0, m1, m2)/max mᵢ",
            );
        }
        for (i, c) in [[1.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .into_iter()
            .enumerate()
        {
            tile(&s, &img, i as u32, TOL, &|_| c, "white or a primary");
        }
    }

    #[test]
    fn ternary_masses_scaled_by_max() {
        check_ternary(|m| m[0].max(m[1]).max(m[2]));
    }

    negative_control!(
        ternary_masses_scaled_by_max,
        "the masses scaled by their sum",
        expected = "(m0, m1, m2)/max mᵢ",
        check_ternary(|m| m.iter().sum())
    );

    // ── both reductions of every vector field ────────────────────────────────────────────────

    fn vector_fields() -> Vec<&'static str> {
        ledger::gen::validate(&ledger::layout())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter(|e| matches!(e.ty, FieldType::Vector { .. }))
            .map(|e| e.name)
            .collect()
    }

    /// Four configurations: `A`, `A` rotated by 90° about the origin (each body's `(x, y)` to `(−y, x)`: the same norm,
    /// another direction), `2A` (the same direction, another norm), and `B`, another of both.
    fn vectors() -> [[[f32; 2]; 3]; 4] {
        let a = [[0.6f32, -0.2], [-0.45, 0.55], [-0.15, -0.35]];
        let rot = a.map(|[x, y]| [-y, x]);
        let dbl = a.map(|b| b.map(|x| 2.0 * x));
        let b = [[0.1f32, 0.9], [0.3, -0.05], [-0.7, 0.2]];
        [a, rot, dbl, b]
    }

    fn fill_vector(s: &mut Scene, i: u32, field: &str, v: [[f32; 2]; 3]) {
        let mut b = s.set.sample(i);
        match field {
            "r" => b.r(v),
            "p" => b.p(v),
            "r_sh" => b.r_sh(v),
            "p_sh" => b.p_sh(v),
            other => panic!("no setter for the vector field `{other}`"),
        };
    }

    fn differ(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 1e-3)
    }

    fn same(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    /// For every vector field, its '‖·‖ as scalar' view's colour depends on the norm alone and its 'as direction-cosines'
    /// view's on the direction alone; `r`'s, `p`'s and the shadows' cosines draw each body's squared share over the
    /// largest, the bodies red, green, blue; `n`'s scalar view is one colour over every shape, as `‖n‖ = 1`.
    /// `share` is the k = 6 reference.
    fn check_reductions(share: fn([[f32; 2]; 3]) -> Rgb) {
        let fields = vector_fields();
        for f in ["n", "r", "p"] {
            assert!(
                fields.contains(&f),
                "`{f}` is no vector field of the ledger"
            );
        }
        let h = gpu();
        for field in &fields {
            let [(_, scalar), (_, dircos)] = registry::vector_reductions(field);
            let (s_scalar, s_dir) = if *field == "n" {
                let cases = shape_cases();
                (
                    shape_scene(view(&scalar, &[]), &cases),
                    shape_scene(view(&dircos, &[]), &cases),
                )
            } else {
                let mut ss = scene(4, view(&scalar, &[]));
                let mut sd = scene(4, view(&dircos, &[]));
                for (i, v) in (0u32..).zip(vectors()) {
                    fill_vector(&mut ss, i, field, v);
                    fill_vector(&mut sd, i, field, v);
                }
                (ss, sd)
            };
            let (is, id) = (render(&h, &s_scalar), render(&h, &s_dir));
            let c = |s: &Scene, img: &[[f32; 4]], i: u32| colour_at(s, img, i);
            if *field == "n" {
                let first = c(&s_scalar, &is, 0);
                for i in 1..shape_cases().len() as u32 {
                    assert!(
                        same(c(&s_scalar, &is, i), first),
                        "`n`'s '‖·‖ as scalar' differs at sample {i}"
                    );
                }
                assert!(
                    differ(c(&s_dir, &id, 0), c(&s_dir, &id, 1)),
                    "`n`'s direction cosines do not vary"
                );
                continue;
            }
            assert!(
                same(c(&s_scalar, &is, 0), c(&s_scalar, &is, 1)),
                "`{field}`'s '‖·‖ as scalar' sees a rotation"
            );
            assert!(
                differ(c(&s_scalar, &is, 0), c(&s_scalar, &is, 2)),
                "`{field}`'s '‖·‖ as scalar' misses 2v"
            );
            assert!(
                same(c(&s_dir, &id, 0), c(&s_dir, &id, 2)),
                "`{field}`'s direction cosines see 2v"
            );
            assert!(
                differ(c(&s_dir, &id, 0), c(&s_dir, &id, 3)),
                "`{field}`'s direction cosines miss another direction"
            );
            for (i, v) in (0u32..).zip(vectors()) {
                let want = share(v);
                tile(
                    &s_dir,
                    &id,
                    i,
                    TOL,
                    &|_| want,
                    &format!("`{field}`'s per-body squared shares"),
                );
            }
        }
    }

    /// Each body's squared norm over the largest.
    fn shares_over_max(v: [[f32; 2]; 3]) -> Rgb {
        let w = v.map(|b| f64::from(b[0]).powi(2) + f64::from(b[1]).powi(2));
        let top = w[0].max(w[1]).max(w[2]);
        w.map(|x| x / top)
    }

    #[test]
    fn vector_fields_offer_both_reductions() {
        check_reductions(shares_over_max);
    }

    negative_control!(
        vector_fields_offer_both_reductions,
        "the shares over their sum",
        expected = "per-body squared shares",
        check_reductions(|v| {
            let w = v.map(|b| f64::from(b[0]).powi(2) + f64::from(b[1]).powi(2));
            let sum: f64 = w.iter().sum();
            w.map(|x| x / sum)
        })
    );

    // ── t_dmin_step through the fragment ───────────────────────────────────────────────────────────────────

    /// `t_dmin_step` values over every bit, each beside a `t_end_step`, read in the fragment from the packed `times`.
    fn check_t_dmin(mask: u32) {
        let mut vals: Vec<u32> = vec![
            0, 1, 0x7fff, 0x8000, 0xfffe, 0xffff, 0x00ff, 0xff00, 0x5555, 0xaaaa,
        ];
        vals.extend((0..16).map(|b| 1u32 << b));
        vals.extend((0..16).map(|b| 0xffff ^ (1u32 << b)));
        let h = gpu();
        for (what, e) in [
            ("t_dmin_step", "f32(ctx.sample.t_dmin_step)"),
            ("t_end_step", "f32(ctx.sample.t_end_step)"),
        ] {
            let mut s = scene(vals.len() as u32, expr(e));
            for (i, v) in (0u32..).zip(&vals) {
                s.set.sample(i).times(!v & 0xffff, *v & mask);
            }
            let img = render(&h, &s);
            for (i, v) in (0u32..).zip(&vals) {
                let want = if what == "t_dmin_step" {
                    *v
                } else {
                    !v & 0xffff
                };
                assert_eq!(
                    red(&s, &img, i),
                    want as f32,
                    "{what} of {v:#06x} does not round-trip"
                );
            }
        }
    }

    #[test]
    fn t_dmin_step_roundtrips_in_the_fragment() {
        check_t_dmin(0xffff);
    }

    negative_control!(
        t_dmin_step_roundtrips_in_the_fragment,
        "a 15-bit step index",
        expected = "does not round-trip",
        check_t_dmin(0x7fff)
    );

    // ── drift running-max vs final ────────────────────────────────────────────────────────────────────────

    /// The drift max-vs-final view, `u_quantity` 0 (energy), on states whose current drift `ΔE = H − E_0` is at most its
    /// running maximum `dE_max`, as a running maximum of `|ΔE|` holds it (payload §5): a secular drift (final = max), two
    /// recovered transients (final = max/2, max/8) and a full recovery (final = 0) draw four distinct colours, and a final
    /// drift of either sign the same one. `fold` maps each fraction to the one set, for the control.
    fn check_drift_max_vs_final(fold: fn(f64) -> f64) {
        let r = [[0.6f32, -0.2], [-0.45, 0.55], [-0.15, -0.35]];
        let p = [[0.1f32, 0.3], [-0.25, -0.05], [0.15, -0.25]];
        let m = [0.4f32, 0.35, 0.25];
        let f = |x: f32| f64::from(x);
        let k: f64 = (0..3)
            .map(|j| 0.5 * (f(p[j][0]).powi(2) + f(p[j][1]).powi(2)) / f(m[j]))
            .sum();
        let v: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(a, b)| {
                -f(m[a]) * f(m[b]) / (f(r[a][0]) - f(r[b][0])).hypot(f(r[a][1]) - f(r[b][1]))
            })
            .sum();
        let h = k + v;
        // dE_max 0.0625, an f16 exactly; each final drift a power-of-two fraction of it, each sign.
        let max = 0.0625f32;
        let fractions = [1.0, 0.5, 0.125, 0.0, -1.0, -0.5, -0.125];
        let mut s = scene(
            fractions.len() as u32,
            view(
                "debug/accumulators/drift_max_vs_final",
                &[("u_quantity", 0.0)],
            ),
        );
        for (i, fr) in (0u32..).zip(fractions) {
            let e0 = (h - fold(fr) * f64::from(max)) as f32;
            s.set
                .sample(i)
                .r(r)
                .p(p)
                .E_0(e0)
                .times(50, 0)
                .drift_max(max, max);
            set_masses(&mut s, i, m);
        }
        let img = render(&gpu(), &s);
        for a in 0..4u32 {
            for b in a + 1..4 {
                assert!(
                    differ(colour_at(&s, &img, a), colour_at(&s, &img, b)),
                    "final drifts {} and {} of the running maximum draw one colour",
                    fractions[a as usize],
                    fractions[b as usize]
                );
            }
        }
        for (a, b) in [(0u32, 4u32), (1, 5), (2, 6)] {
            assert!(
                !differ(colour_at(&s, &img, a), colour_at(&s, &img, b)),
                "final drifts {} and {} of the running maximum, one magnitude, draw two colours",
                fractions[a as usize],
                fractions[b as usize]
            );
        }
    }

    #[test]
    fn accumulator_drift_max_vs_final_tells_secular_from_transient() {
        check_drift_max_vs_final(|x| x);
    }

    negative_control!(
        accumulator_drift_max_vs_final_tells_secular_from_transient,
        "every final drift at the running maximum, as the showcase's states saturate",
        expected = "draw one colour",
        check_drift_max_vs_final(|x| if x == 0.0 { 1.0 } else { x.signum() })
    );
}
