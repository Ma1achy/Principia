//! The structural scenes (`validation::structural_scene`; TASK-M1-13), rendered through the render harness and held
//! to their CPU twins:
//! - REQ-TOOL-026: each structural view renders from a synthetic `RenderQuad` set, its quads' values the CPU structs'
//!   (`structural_scene_views_*`); with `has_ensemble()` false the spread view draws the hatch everywhere
//!   (`structural_scene_spread_*`); the fallback tint and the pending hatch mark exactly the quads their predicates
//!   pick, the hatch never in `debug_invalid`'s colours (`structural_scene_overlays_*`);
//! - every scene renders its CPU twin, far enough from every rounding tie that one reference holds on every backend
//!   (`structural_scene_renders_*`), and the binary writes it (`structural_scene_binary_*`); every scene reads every
//!   sample valid (`structural_scene_reads_*`).
//!
//! Each test registers its negative control (R-176).

use std::process::Command;

use engine::synthetic::structural_record;
use render::present::{self, Rgb};
use render::structural::{self as mirror, QuadMeta};
use validation::golden_scene::{encode_image, tie_margin};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::structural_scene::{scene, StructuralScene, NAMES};

/// The largest per-channel difference, linear RGB, between a render and its CPU twin, as `golden_scene`'s tests allow.
const TOL: f64 = 1e-5;

/// The least distance, in 8-bit steps, of any scene's twin from a rounding tie, as `golden_scene`'s tests require.
const MIN_TIE_MARGIN: f64 = 0.01;

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn named(name: &str) -> StructuralScene {
    scene(name).unwrap_or_else(|e| panic!("{e}"))
}

fn render(h: &GpuHarness, s: &StructuralScene) -> Vec<Rgb> {
    s.render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| {
            assert_eq!(p[3], 1.0, "`{}`: alpha", s.name);
            [p[0], p[1], p[2]].map(f64::from)
        })
        .collect()
}

fn twin(s: &StructuralScene) -> Vec<Rgb> {
    s.expected().unwrap_or_else(|e| panic!("{e}"))
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
}

/// Checks that `image` is `want`, pixel by pixel, within [`TOL`].
fn check_image(s: &StructuralScene, image: &[Rgb], want: &[Rgb], what: &str) {
    let width = s.size().0 as usize;
    assert_eq!(image.len(), want.len(), "`{}`: the render's size", s.name);
    for (k, (got, want)) in image.iter().zip(want).enumerate() {
        assert!(
            near(*got, *want),
            "pixel ({}, {}) of `{}` is {got:?}, not {what} {want:?}",
            k % width,
            k / width,
            s.name
        );
    }
}

#[test]
fn structural_scene_renders_its_twin_clear_of_ties() {
    let h = gpu();
    for name in NAMES {
        let s = named(name);
        let want = twin(&s);
        check_image(&s, &render(&h, &s), &want, "its CPU twin");
        let margin = tie_margin(&want);
        eprintln!("{name}: tie margin {margin:.4} steps");
        assert!(
            margin >= MIN_TIE_MARGIN,
            "`{name}`'s twin lies {margin} steps from a rounding tie"
        );
    }
}

negative_control!(
    structural_scene_renders_its_twin_clear_of_ties,
    "the tint scene's render against the pending scene's twin differs",
    expected = "not its CPU twin",
    {
        let h = gpu();
        let (tint, pending) = (named("fallback_tint"), named("pending_hatch"));
        check_image(&tint, &render(&h, &tint), &twin(&pending), "its CPU twin");
    }
);

/// The structural set's depths, quad by quad: 3 and 20 alternately.
fn depth(q: u32) -> u32 {
    [3, 20][q as usize % 2]
}

/// Checks that quad `q` of `s` holds [`structural_record`]'s record and its depth, read back from the set's CPU words.
fn check_quad(s: &StructuralScene, q: u32, depth: u32) {
    let r = structural_record(q);
    let want = QuadMeta {
        depth,
        state: r.state,
        coherence: r.coherence,
        impurity: r.impurity,
        spread: r.spread,
        suspect_frac: r.suspect,
        priority: r.priority,
        ancestor_gap: r.ancestor_gap,
        cache_age: r.cache_age,
        dominant_outcome: r.dominant_outcome,
    };
    assert_eq!(
        s.quad(q),
        want,
        "`{}` quad {q}: the CPU struct's values",
        s.name
    );
}

/// Checks that every pixel of each quad of the view scene `name` shows the view of that quad's CPU record, and the
/// quads show what the record says: their states each a colour, the depths 3 and 20 the ramp's ends.
fn check_view(h: &GpuHarness, name: &str) {
    let s = named(name);
    let id = s.view;
    let image = render(h, &s);
    let (width, height) = s.size();
    let range = s.u_range();
    for q in 0..s.context.grid.quad_count() {
        check_quad(&s, q, depth(q));
    }
    for y in 0..height {
        for x in 0..width {
            let cell = s.context.grid.cell(x, y);
            let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            let want = mirror::view(
                id,
                &s.quad(cell.quad),
                frag,
                s.context.grid.e >= 1,
                mirror::range_auto(id),
                range.unwrap_or([0.0, 1.0]),
            )
            .unwrap_or_else(|| panic!("`{id}` is no view"));
            let got = image[(y * width + x) as usize];
            assert!(
                near(got, want),
                "`{name}` pixel ({x}, {y}), quad {}: {got:?}, not its record's view {want:?}",
                cell.quad
            );
        }
    }
}

#[test]
fn structural_scene_views_render_the_cpu_structs() {
    let h = gpu();
    for id in mirror::VIEWS {
        check_view(&h, id);
    }
    check_view(&h, "s_spread_ensemble");
    // The depth view spans the two depths: depth 3 at the ramp's start, depth 20 at its end.
    let s = named("s_depth");
    assert_eq!(s.u_range(), Some([3.0, 20.0]), "the depths measured");
    let image = render(&h, &s);
    let at = |q: u32| {
        let (width, height) = s.size();
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .find(|&(x, y)| s.context.grid.cell(x, y).quad == q)
            .map(|(x, y)| image[(y * width + x) as usize])
            .unwrap_or_else(|| panic!("quad {q} has no pixel"))
    };
    assert!(near(at(0), present::ramp_viridis(0.0)), "depth 3");
    assert!(near(at(1), present::ramp_viridis(1.0)), "depth 20");
    // The state view: each state its Okabe–Ito colour, the five distinct.
    let s = named("s_state");
    let colours: Vec<Rgb> = (0..5).map(|k| present::dbg_cat(k, 5)).collect();
    for (i, a) in colours.iter().enumerate() {
        for b in &colours[i + 1..] {
            assert!(!near(*a, *b), "two states share a colour");
        }
    }
    assert_eq!(s.quad(1).state, 1, "quad 1 is pending");
}

negative_control!(
    structural_scene_views_render_the_cpu_structs,
    "a quad whose CPU struct is changed after the render no longer matches the image",
    expected = "not its record's view",
    {
        let h = gpu();
        let s = named("s_impurity");
        let image = render(&h, &s);
        let mut changed = named("s_impurity");
        changed
            .set
            .quad(3)
            .f32("outcome_impurity", 0.95)
            .expect("a member");
        let (width, height) = s.size();
        for y in 0..height {
            for x in 0..width {
                let cell = changed.context.grid.cell(x, y);
                let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
                let want = mirror::view(
                    "s_impurity",
                    &changed.quad(cell.quad),
                    frag,
                    false,
                    false,
                    [0.0, 1.0],
                )
                .expect("a view");
                let got = image[(y * width + x) as usize];
                assert!(
                    near(got, want),
                    "pixel ({x}, {y}): {got:?}, not its record's view {want:?}"
                );
            }
        }
    }
);

/// Checks that every pixel of `image`, from scene `s`, is the hatch, `debug_invalid`, iff `hatched`.
fn check_hatched(s: &StructuralScene, image: &[Rgb], hatched: bool) {
    let width = s.size().0;
    for (k, got) in image.iter().enumerate() {
        let (x, y) = (k as u32 % width, k as u32 / width);
        let hatch = present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]);
        assert_eq!(
            near(*got, hatch),
            hatched,
            "`{}` pixel ({x}, {y}): hatched is not {hatched}",
            s.name
        );
    }
}

#[test]
fn structural_scene_spread_hatches_without_an_ensemble() {
    let h = gpu();
    let s = named("s_spread");
    assert_eq!(s.context.grid.e, 0, "no ensemble");
    check_hatched(&s, &render(&h, &s), true);
    let s = named("s_spread_ensemble");
    assert_eq!(s.context.grid.e, 1, "an ensemble");
    check_hatched(&s, &render(&h, &s), false);
}

negative_control!(
    structural_scene_spread_hatches_without_an_ensemble,
    "the spread with an ensemble is not hatched",
    expected = "hatched is not true",
    {
        let s = named("s_spread_ensemble");
        check_hatched(&s, &render(&gpu(), &s), true);
    }
);

/// Checks the tint and hatch scene `name`: a quad with `ancestor_gap > 0` is its state's colour tinted 0.4 of the way to the
/// pink, the rest untinted; a pending quad's pixels on the hatch's lines are the blue, the rest of it its colour beneath;
/// and no pixel is either of `debug_invalid`'s colours.
fn check_overlay(h: &GpuHarness, name: &str, tint: bool, pending: bool) {
    let s = named(name);
    let image = render(h, &s);
    let (width, height) = s.size();
    let hatch = present::debug_invalid([0.5, 0.5]);
    let other = present::debug_invalid([4.5, 0.5]);
    let blue = present::srgb8(mirror::PENDING_SRGB8);
    let (mut tinted, mut lines) = (0, 0);
    for y in 0..height {
        for x in 0..width {
            let q = s.quad(s.context.grid.cell(x, y).quad);
            let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            let mut want = present::dbg_cat(q.state, 5);
            if tint && q.ancestor_gap > 0 {
                want = mirror::mix(
                    want,
                    present::srgb8(mirror::FALLBACK_TINT_SRGB8),
                    mirror::FALLBACK_OPACITY,
                );
                tinted += 1;
            }
            if pending && q.state == 1 && mirror::pending_on(frag) {
                want = blue;
                lines += 1;
            }
            let got = image[(y * width + x) as usize];
            assert!(
                near(got, want),
                "`{name}` pixel ({x}, {y}): {got:?}, not {want:?}"
            );
            assert!(
                !near(got, hatch) && !near(got, other),
                "`{name}` pixel ({x}, {y}) is in debug_invalid's colours"
            );
        }
    }
    assert_eq!(tint, tinted > 0, "`{name}`: tinted pixels {tinted}");
    assert_eq!(pending, lines > 0, "`{name}`: hatch lines {lines}");
}

#[test]
fn structural_scene_overlays_mark_their_quads() {
    let h = gpu();
    check_overlay(&h, "fallback_tint", true, false);
    check_overlay(&h, "pending_hatch", false, true);
}

negative_control!(
    structural_scene_overlays_mark_their_quads,
    "the pending scene checked as tinted fails",
    expected = "`pending_hatch` pixel",
    check_overlay(&gpu(), "pending_hatch", true, true)
);

#[test]
fn structural_scene_unknown_is_refused() {
    match scene("no_such_scene") {
        Ok(_) => panic!("an unknown scene loaded"),
        Err(e) => assert!(
            e.contains("no structural scene `no_such_scene`; the scenes are s_depth"),
            "{e}"
        ),
    }
}

negative_control!(
    structural_scene_unknown_is_refused,
    "a listed scene loads",
    expected = "an unknown scene loaded",
    match scene("s_depth") {
        Ok(_) => panic!("an unknown scene loaded"),
        Err(e) => panic!("{e}"),
    }
);

fn harness(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_golden_harness"))
        .args(args)
        .output()
        .expect("run golden_harness")
}

/// Checks that `golden_harness --scene name` writes scene `against`'s render in the image format.
fn check_binary(name: &str, against: &str) {
    let out = harness(&["--scene", name]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let h = gpu();
    let s = named(against);
    let pixels = s
        .render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let (w, hgt) = s.size();
    assert!(
        out.stdout == encode_image(w, hgt, &pixels),
        "the binary's `{name}` is not `{against}`'s render"
    );
}

#[test]
fn structural_scene_binary_writes_the_render() {
    check_binary("s_depth", "s_depth");
    check_binary("pending_hatch", "pending_hatch");
}

negative_control!(
    structural_scene_binary_writes_the_render,
    "the binary's tint scene is not the pending scene's render",
    expected = "is not `pending_hatch`'s render",
    check_binary("fallback_tint", "pending_hatch")
);

/// Checks that every scene reads with every tile's sample count valid, `n²`.
fn check_valid_counts(count: &dyn Fn(&StructuralScene) -> u32) {
    for name in NAMES {
        let s = named(name);
        let n = s.context.grid.n;
        assert_eq!(count(&s), n * n, "{name}'s valid sample count");
    }
}

#[test]
fn structural_scene_reads_every_sample_valid() {
    check_valid_counts(&|s| s.context.valid_sample_count);
}

negative_control!(
    structural_scene_reads_every_sample_valid,
    "a scene that reads one sample short fails",
    expected = "valid sample count",
    check_valid_counts(&|s| s.context.valid_sample_count - 1)
);

/// The structural views' colours and the pending hatch, rendered on the GPU.
mod structural_overlays {
    use engine::synthetic::{structural_record, QuadRecord};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::structural_scene::{scene, StructuralScene};

    type Rgb = [f64; 3];

    /// Per-channel tolerance of a GPU render against a value computed here: `golden_scene`'s and the structural tests'
    /// render-against-CPU tolerance, linear RGB.
    const TOL: f64 = 1e-5;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn render(h: &GpuHarness, s: &StructuralScene) -> Vec<Rgb> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect()
    }

    // ---- Structural overlays -------------------------------------------------------------------------------

    /// IEC 61966-2-1's sRGB decode, of an 8-bit value.
    fn decode8(v: u8) -> f64 {
        let c = f64::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn hex(rgb: [u8; 3]) -> Rgb {
        rgb.map(decode8)
    }

    fn near(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    /// A named structural scene, rendered, and its width.
    fn shown(h: &GpuHarness, name: &str) -> (StructuralScene, Vec<Rgb>, u32) {
        let s = scene(name).unwrap_or_else(|e| panic!("{e}"));
        let image = render(h, &s);
        let width = s.size().0;
        (s, image, width)
    }

    /// The value a view shows, from the CPU record and depth of quad `q` (debug_tooling_plan §F's table).
    fn value(view: &str, r: &QuadRecord, depth: u32) -> f64 {
        match view {
            "s_depth" => f64::from(depth),
            "s_state" => f64::from(r.state),
            "s_coherence" => f64::from(r.coherence),
            "s_impurity" => f64::from(r.impurity),
            "s_spread_ensemble" => f64::from(r.spread),
            "s_suspect" => f64::from(r.suspect),
            "s_priority" => f64::from(r.priority),
            "s_cache_age" => f64::from(r.cache_age),
            "s_ancestor_gap" => f64::from(r.ancestor_gap),
            _ => panic!("no value for {view}"),
        }
    }

    /// The colour at the centre of each quad of a rendered scene, and the quad's depth as its CPU word holds it.
    fn quad_centres(s: &StructuralScene, image: &[Rgb], width: u32) -> Vec<(u32, Rgb)> {
        let grid = s.context.grid;
        let side = grid.n * grid.tile_px;
        let (_, height) = grid.target();
        let mut out = vec![(0, [0.0; 3]); grid.quad_count() as usize];
        for qy in 0..grid.quads[1] {
            for qx in 0..grid.quads[0] {
                let x = qx * side + side / 2;
                let y = height - (qy * side + side / 2) - 1;
                let q = grid.cell(x, y).quad;
                let depth = s.quad(q).depth;
                out[q as usize] = (depth, image[(y * width + x) as usize]);
            }
        }
        out
    }

    /// Checks that view `view`'s scene colours two quads alike iff the CPU records give them one value.
    fn check_view_reads_struct(h: &GpuHarness, view: &str, records: &dyn Fn(u32) -> QuadRecord) {
        let (s, image, width) = shown(h, view);
        let centres = quad_centres(&s, &image, width);
        for (a, (da, ca)) in centres.iter().enumerate() {
            for (b, (db, cb)) in centres.iter().enumerate().skip(a + 1) {
                let (va, vb) = (
                    value(view, &records(a as u32), *da),
                    value(view, &records(b as u32), *db),
                );
                assert_eq!(
                va == vb,
                near(*ca, *cb),
                "`{view}`: quads {a} and {b} hold {va} and {vb} but are coloured {ca:?} and {cb:?}"
            );
            }
        }
    }

    const VIEWS: [&str; 9] = [
        "s_depth",
        "s_state",
        "s_coherence",
        "s_impurity",
        "s_spread_ensemble",
        "s_suspect",
        "s_priority",
        "s_cache_age",
        "s_ancestor_gap",
    ];

    #[test]
    fn structural_views_colour_by_the_cpu_struct() {
        let h = gpu();
        for view in VIEWS {
            check_view_reads_struct(&h, view, &structural_record);
        }
    }

    negative_control!(
        structural_views_colour_by_the_cpu_struct,
        "the views checked against records whose two quads' values were swapped for a third's fail",
        expected = "but are coloured",
        {
            let h = gpu();
            // Quad 1 given quad 0's record: the image shows quad 1's own value, which is not quad 0's.
            check_view_reads_struct(&h, "s_impurity", &|q| {
                structural_record(if q == 1 { 0 } else { q })
            });
        }
    );

    /// `debug_invalid`'s hatch colour at pixel `(x, y)` (render contract Part 5): violet `#9B00FF` where
    /// `((x + y) >> 2) & 1` is 0, cyan `#48FFFF` where it is 1.
    fn invalid_at(x: u32, y: u32) -> Rgb {
        if ((x + y) >> 2) & 1 == 0 {
            hex([0x9B, 0x00, 0xFF])
        } else {
            hex([0x48, 0xFF, 0xFF])
        }
    }

    /// Checks that the spread scene `name` draws `debug_invalid`'s hatch at every pixel (`hatched`) or at none.
    fn check_spread(h: &GpuHarness, name: &str, hatched: bool) {
        let (s, image, width) = shown(h, name);
        let (_, height) = s.size();
        for y in 0..height {
            for x in 0..width {
                let got = image[(y * width + x) as usize];
                assert_eq!(
                    near(got, invalid_at(x, y)),
                    hatched,
                    "`{name}` pixel ({x}, {y}) is {got:?}; hatched should be {hatched}"
                );
            }
        }
    }

    #[test]
    fn spread_present_iff_ensemble() {
        let h = gpu();
        check_spread(&h, "s_spread", true);
        check_spread(&h, "s_spread_ensemble", false);
    }

    negative_control!(
        spread_present_iff_ensemble,
        "the spread with an ensemble checked as hatched fails",
        expected = "hatched should be true",
        check_spread(&gpu(), "s_spread_ensemble", true)
    );

    /// Checks the pending hatch and the fallback tint against debug_tooling_plan §F's definition, over
    /// the quad-state view rendered without them: in `pending_hatch`, a pending quad's pixel `(x, y)` is `#0000FF` iff
    /// `(x − y) mod 8 < 2`, and every other pixel is the colour beneath; in `fallback_tint`, a quad with `ancestor_gap > 0`
    /// is the colour beneath mixed 0.4 toward `#FF69FF`, linear RGB, and every other quad the colour beneath.
    fn check_hatch_and_tint(h: &GpuHarness, hatch_scene: &str, tint_scene: &str) {
        let (base, beneath, width) = shown(h, "s_state");
        let (_, height) = base.size();
        let grid = base.context.grid;
        let blue = hex([0x00, 0x00, 0xFF]);
        let pink = hex([0xFF, 0x69, 0xFF]);
        let (_, hatched, _) = shown(h, hatch_scene);
        let (_, tinted, _) = shown(h, tint_scene);
        let mut on = 0;
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) as usize;
                let q = grid.cell(x, y).quad;
                let r = base.quad(q);
                let under = beneath[i];
                let line = (i64::from(x) - i64::from(y)).rem_euclid(8) < 2;
                let want = if r.state == 1 && line {
                    on += 1;
                    blue
                } else {
                    under
                };
                assert!(
                    near(hatched[i], want),
                    "`{hatch_scene}` pixel ({x}, {y}) of quad {q} (state {}) is {:?}, not {want:?}",
                    r.state,
                    hatched[i]
                );
                let want = if r.ancestor_gap > 0 {
                    [0, 1, 2].map(|k| under[k] * 0.6 + pink[k] * 0.4)
                } else {
                    under
                };
                assert!(
                    near(tinted[i], want),
                    "`{tint_scene}` pixel ({x}, {y}) of quad {q} (gap {}) is {:?}, not {want:?}",
                    r.ancestor_gap,
                    tinted[i]
                );
                for c in [hatched[i], tinted[i]] {
                    assert!(
                        !near(c, hex([0x9B, 0x00, 0xFF])) && !near(c, hex([0x48, 0xFF, 0xFF])),
                        "pixel ({x}, {y}) reads as debug_invalid's hatch: {c:?}"
                    );
                }
            }
        }
        assert!(on > 0, "no pending quad was hatched");
    }

    #[test]
    fn pending_hatch_and_fallback_tint_follow_the_definition() {
        check_hatch_and_tint(&gpu(), "pending_hatch", "fallback_tint");
    }

    negative_control!(
        pending_hatch_and_fallback_tint_follow_the_definition,
        "the tint scene checked as the hatch fails",
        expected = "`fallback_tint` pixel",
        check_hatch_and_tint(&gpu(), "fallback_tint", "fallback_tint")
    );
}
