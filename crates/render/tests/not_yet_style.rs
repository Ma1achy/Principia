//! The "not yet" style (R-399; REQ-TOOL-162, REQ-COL-064's proposal, confirmed with its dots at `#909090`, R-434;
//! TASK-M1-17): an unset `d_min` and a running sample are drawn by `debug_not_yet(frag_xy)`, the grey `DBG_NOT_YET`
//! with a fine dot stipple from the pixel position, distinct from the invalid hatch's stripes, so no ramp's flat colour
//! reads as it:
//! - the presentation layer's dot colour is its CPU mirror's, and `debug_not_yet` on the GPU is the mirror at every
//!   pixel (`not_yet_style_mirror_*`);
//! - over any 4 × 4 pixel block, at every phase, the style takes at least two colours, its mean, in linear light, is
//!   within [`MEAN_BOUND`] of `DBG_NOT_YET` in OKLab, and it differs from `debug_invalid` at every pixel
//!   (`not_yet_style_blocks_*`);
//! - REQ-COL-064's evidence, as confirmed (R-434): the pattern, its lightness contrast over the grey, its distance from
//!   the hatch's two colours and from the pending hatch's blue, and that no flat colour of any palette (the outcome
//!   palette, the `dbg_*` palettes, every LUT of colour_composition §7.1, viridis, twilight, magma and cool-warm among
//!   them, the grey ramp and the hue circle) comes within [`FLAT_BOUND`], the hatch's τ, of every pixel of a 4 × 4
//!   block (`not_yet_style_proposal_*`). Run with `--nocapture` for the table the PR attaches.
//!
//! Each test registers its negative control (R-176).

use std::path::Path;

use ledger::gen::prelude;
use render::present::{self, Rgb};
use validation::gpu::GpuHarness;
use validation::negative_control;

#[path = "support/palettes.rs"]
mod palettes;

/// The bound on the OKLab distance between a 4 × 4 block's mean colour, averaged in linear light, and `DBG_NOT_YET`: a
/// quarter of each block is the lighter dot, which lifts the mean 0.079 in OKLab lightness with R-434's `#909090` dots
/// (0.057 with the proposal's `#808080`, under its bound of 0.06; applied per R-369, the bound follows the dot).
const MEAN_BOUND: f64 = 0.08;

/// The bound below which no flat colour may come of every pixel of a 4 × 4 block: τ, 0.101, the OKLab distance from
/// `#FF00FF` to `#E034C6` that the hatch is held to (R-429), the bar R-434 sets for the stipple, in place of the
/// proposal's 0.08 (half the OKLab distance between the grey and the `#808080` dot, 0.176, less a margin).
const FLAT_BOUND: f64 = 0.101;

/// The rendered square's side, in pixels: four of the stipple's 4 px cells, so every phase of a 4 × 4 block fits.
const SIDE: u32 = 16;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn read(rel: &str) -> String {
    let path = root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The OKLab distance between two linear colours.
fn distance(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (present::linear_to_oklab(a), present::linear_to_oklab(b));
    a.iter()
        .zip(&b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

/// The constant `name`'s three channels, as `present.wgsl` declares it.
fn wgsl_constant(name: &str) -> [f32; 3] {
    let source = read("crates/render/shaders/wgsl/lib/present.wgsl");
    let head = format!("const {name}: vec3<f32> = vec3<f32>(");
    let line = source
        .lines()
        .find(|l| l.starts_with(&head))
        .unwrap_or_else(|| panic!("present.wgsl declares no {name}"));
    let v: Vec<f32> = line[head.len()..]
        .trim_end_matches(");")
        .split(',')
        .map(|x| x.trim().parse().unwrap_or_else(|e| panic!("`{x}`: {e}")))
        .collect();
    [v[0], v[1], v[2]]
}

/// Checks that the WGSL channels `wgsl` are each the f32 nearest `mirror`'s.
fn check_constant(wgsl: [f32; 3], mirror: Rgb) {
    for (w, m) in wgsl.iter().zip(&mirror) {
        assert_eq!(*w, *m as f32, "{wgsl:?} is not the CPU mirror {mirror:?}");
    }
}

/// `debug_not_yet` at every pixel of a `SIDE` × `SIDE` target, rows from the top, rendered on the GPU after the
/// prelude and the presentation layer, `from` replaced by `to` in the presentation layer: a control's one mutation.
fn rendered(from: &str, to: &str) -> Vec<Rgb> {
    let present = read("crates/render/shaders/wgsl/lib/present.wgsl");
    assert!(present.contains(from), "the mutation's target `{from}`");
    let module = format!(
        "{}\n{}\n@fragment\nfn t_not_yet(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
         return vec4<u32>(bitcast<vec3<u32>>(debug_not_yet(pos.xy)), 0u);\n}}\n",
        read(prelude::PATH),
        present.replace(from, to)
    );
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let kernel = gpu
        .fragment(&module, "t_not_yet", &[], SIDE, SIDE)
        .unwrap_or_else(|e| panic!("{e}"));
    kernel
        .draw(&[])
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| [0, 1, 2].map(|c| f64::from(f32::from_bits(p[c]))))
        .collect()
}

/// The fragment position of pixel `k` of the target: its centre.
fn frag(k: usize) -> [f64; 2] {
    [
        (k % SIDE as usize) as f64 + 0.5,
        (k / SIDE as usize) as f64 + 0.5,
    ]
}

/// Checks that each pixel of `image` is the CPU mirror's `debug_not_yet` there.
fn check_mirror(image: &[Rgb]) {
    for (k, got) in image.iter().enumerate() {
        let want = present::debug_not_yet(frag(k));
        assert!(
            got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1e-7),
            "pixel {:?}: the shader's {got:?} is not the mirror's {want:?}",
            frag(k)
        );
    }
}

#[test]
fn not_yet_style_mirror_is_present_wgsl() {
    check_constant(wgsl_constant("DBG_NOT_YET_DOT"), present::not_yet_dot());
    check_constant(wgsl_constant("DBG_NOT_YET"), present::not_yet());
    let [r, g, b] = present::NOT_YET_DOT_SRGB8;
    assert!(r == g && g == b, "the dot is neutral");
    check_mirror(&rendered("", ""));
}

negative_control!(
    not_yet_style_mirror_is_present_wgsl,
    "dots one pixel wide, not two, are not the mirror's",
    expected = "is not the mirror's",
    check_mirror(&rendered(
        "((p.x | p.y) & 2) == 0",
        "((p.x | p.y) & 3) == 0"
    ))
);

/// The pixels of the 4 × 4 block at `(x, y)`, as indices into a `SIDE`-wide image.
fn block(x: usize, y: usize) -> impl Iterator<Item = usize> {
    (0..16).map(move |j| (y + j / 4) * SIDE as usize + x + j % 4)
}

/// Checks every 4 × 4 block of `image`, at every phase: at least two colours, a mean within [`MEAN_BOUND`] of the grey,
/// and every pixel apart from `debug_invalid`'s there.
fn check_blocks(image: &[Rgb]) {
    let grey = present::not_yet();
    for y in 0..=(SIDE as usize - 4) {
        for x in 0..=(SIDE as usize - 4) {
            let pixels: Vec<usize> = block(x, y).collect();
            let first = image[pixels[0]];
            assert!(
                pixels.iter().any(|&k| distance(image[k], first) > 0.0),
                "the block at ({x}, {y}) is one flat colour"
            );
            let mean = [0, 1, 2].map(|c| pixels.iter().map(|&k| image[k][c]).sum::<f64>() / 16.0);
            let d = distance(mean, grey);
            assert!(
                d <= MEAN_BOUND,
                "the block at ({x}, {y}) averages {d:.3} from DBG_NOT_YET, beyond {MEAN_BOUND}"
            );
            for &k in &pixels {
                let hatch = present::debug_invalid(frag(k));
                assert!(
                    distance(image[k], hatch) > FLAT_BOUND,
                    "pixel {:?} is the hatch's colour",
                    frag(k)
                );
            }
        }
    }
}

#[test]
fn not_yet_style_blocks_are_stippled_grey_never_the_hatch() {
    check_blocks(&rendered("", ""));
}

negative_control!(
    not_yet_style_blocks_are_stippled_grey_never_the_hatch,
    "the flat grey TASK-M1-09 drew, before R-399",
    expected = "is one flat colour",
    check_blocks(&rendered(
        "return select(DBG_NOT_YET, DBG_NOT_YET_DOT, ((p.x | p.y) & 2) == 0);",
        "return DBG_NOT_YET;"
    ))
);

/// The largest OKLab distance from the flat colour `c` to a pixel of the 4 × 4 block at the origin of `style`: how far
/// `c` is from reproducing the block.
fn block_reach(style: fn([f64; 2]) -> Rgb, c: Rgb) -> f64 {
    (0..16)
        .map(|j| style([f64::from(j % 4) + 0.5, f64::from(j / 4) + 0.5]))
        .map(|p| distance(c, p))
        .fold(0.0, f64::max)
}

/// Checks that no colour of `palette` comes within [`FLAT_BOUND`] of every pixel of a 4 × 4 block of `style`, and
/// returns the nearest.
fn check_no_flat(style: fn([f64; 2]) -> Rgb, palette: &[(String, Rgb)]) -> (f64, String) {
    let (reach, name) = palette
        .iter()
        .map(|(name, c)| (block_reach(style, *c), name.clone()))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((f64::INFINITY, String::new()));
    assert!(
        reach >= FLAT_BOUND,
        "the flat colour {name} comes within {reach:.3} of every pixel of a 4 × 4 block"
    );
    (reach, name)
}

#[test]
fn not_yet_style_proposal_evidence() {
    let (grey, dot) = (present::not_yet(), present::not_yet_dot());
    let lab = |c| present::linear_to_oklab(c)[0];
    let contrast = lab(dot) - lab(grey);
    println!(
        "REQ-COL-064 proposal: #{:02X}{:02X}{:02X} dots, {} × {} px in each {} × {} px cell, at p = ⌊frag_xy⌋ in \
         framebuffer (physical) pixels, over the grey #{:02X}{:02X}{:02X} (REQ-COL-053)",
        present::NOT_YET_DOT_SRGB8[0],
        present::NOT_YET_DOT_SRGB8[1],
        present::NOT_YET_DOT_SRGB8[2],
        present::NOT_YET_DOT,
        present::NOT_YET_DOT,
        present::NOT_YET_CELL,
        present::NOT_YET_CELL,
        present::NOT_YET_SRGB8[0],
        present::NOT_YET_SRGB8[1],
        present::NOT_YET_SRGB8[2]
    );
    println!(
        "  OKLab lightness: grey {:.3}, dot {:.3}, contrast {contrast:.3}; the hatch's two colours are {:.3} apart",
        lab(grey),
        lab(dot),
        {
            let [a, b] = prelude::hatch().colours.map(present::srgb8);
            lab(b) - lab(a)
        }
    );
    let mean = [0, 1, 2].map(|c| (3.0 * grey[c] + dot[c]) / 4.0);
    println!(
        "  a 4 × 4 block's mean, in linear light: OKLab L {:.3}, {:.3} from the grey",
        lab(mean),
        distance(mean, grey)
    );
    for c in prelude::hatch().colours {
        let h = present::srgb8(c);
        println!(
            "  hatch #{:02X}{:02X}{:02X}: {:.3} from the grey, {:.3} from the dot",
            c[0],
            c[1],
            c[2],
            distance(h, grey),
            distance(h, dot)
        );
    }
    let pending = palettes::hex(0x0000FF);
    println!(
        "  pending hatch #0000FF (REQ-TOOL-124): {:.3} from the grey, {:.3} from the dot",
        distance(pending, grey),
        distance(pending, dot)
    );
    let mut palette = palettes::entries();
    palette.extend((0..=4096).map(|k| {
        let t = f64::from(k) / 4096.0;
        (format!("ramp_coolwarm({t:.4})"), present::ramp_coolwarm(t))
    }));
    palette.extend((0..=4096).map(|k| {
        let t = f64::from(k) / 4096.0;
        (format!("ramp_magma({t:.4})"), present::ramp_magma(t))
    }));
    let (reach, name) = check_no_flat(present::debug_not_yet, &palette);
    println!(
        "  the nearest flat colour to a 4 × 4 block, over {} palette colours: {name}, {reach:.3} from its farthest \
         pixel",
        palette.len()
    );
    assert_eq!(
        format!("{contrast:.3}"),
        "0.229",
        "the contrast the docs give"
    );
    assert_eq!(
        format!("{:.3}", distance(mean, grey)),
        "0.079",
        "the mean the docs give"
    );
    assert_eq!(
        format!("{reach:.3}"),
        "0.115",
        "the nearest flat colour's reach R-434 gives"
    );
}

negative_control!(
    not_yet_style_proposal_evidence,
    "the flat grey, before R-399, is reproduced by the grey ramp, RQ-259's collision",
    expected = "comes within",
    {
        check_no_flat(|_| present::not_yet(), &palettes::entries());
    }
);

mod not_yet_stripes {
    use render::colour::field_ramp::FieldRamp;
    use render::present::{self, Rgb};
    use validation::golden_scene::{scene, Colouring, Scene, STATE_SIM_FAILED};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    const TOL: f64 = 1e-5;

    /// Payload §2's running state.
    const STATE_RUNNING: u32 = 3;

    /// the requirement's pending hatch line colour, debug_tooling_plan §F: blue `#0000FF`, as linear RGB.
    const PENDING_BLUE: Rgb = [0.0, 0.0, 1.0];

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn near(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    /// A rendered image: its width, height and linear RGB pixels, row-major.
    struct Image {
        w: u32,
        h: u32,
        px: Vec<Rgb>,
    }

    impl Image {
        fn at(&self, x: u32, y: u32) -> Rgb {
            self.px[(y * self.w + x) as usize]
        }
    }

    fn render(h: &GpuHarness, s: &Scene) -> Image {
        let (w, hh) = s.size();
        let px = s
            .render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect();
        Image { w, h: hh, px }
    }

    /// The eight-sample row of the harness, every sample's `d_min` unset: even samples forced failures holding +∞,
    /// odd ones unstepped.
    fn unset_d_min(colouring: Colouring) -> Scene {
        let mut s = scene("length_view").unwrap_or_else(|e| panic!("{e}"));
        s.set = Synthetic::flat(s.context.grid, 0);
        for i in 0..s.context.grid.sample_count() as u32 {
            if i % 2 == 0 {
                s.set
                    .sample(i)
                    .state(STATE_SIM_FAILED)
                    .times(40, 0)
                    .d_min(f32::INFINITY);
            } else {
                s.set.sample(i).times(0, 0);
            }
        }
        s.colouring = colouring;
        s
    }

    /// A row of running samples in the outcome palette, `detail` and `t_end_step` varied.
    fn running() -> Scene {
        let mut s = scene("detail_view").unwrap_or_else(|e| panic!("{e}"));
        for i in 0..s.context.grid.sample_count() as u32 {
            s.set
                .sample(i)
                .state(STATE_RUNNING)
                .detail(i % 4)
                .times(i * 7, 0);
        }
        s.colouring = Colouring::Outcome { edit: None };
        s
    }

    /// Relative luminance of a linear RGB colour (Rec. 709 / sRGB primaries).
    fn luminance(c: Rgb) -> f64 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// Checks that every pixel of `img`, `what`, is drawn in the "not yet" style.
    fn check_style(img: &Image, what: &str) {
        check_style_in(img, what, &|_, _| true);
    }

    /// [`check_style`] over the pixels `inside` holds, each 4 × 4 block wholly inside them (,
    /// so the `FieldRamp`'s style is read on its unstepped samples alone).
    fn check_style_in(img: &Image, what: &str, inside: &dyn Fn(u32, u32) -> bool) {
        for y in 0..img.h {
            for x in 0..img.w {
                if !inside(x, y) {
                    continue;
                }
                let c = img.at(x, y);
                let hatch = present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]);
                assert!(
                    !near(c, hatch),
                    "{what}: pixel ({x}, {y}) is the invalid hatch's colour there"
                );
                assert!(
                    !near(c, PENDING_BLUE),
                    "{what}: pixel ({x}, {y}) is the pending hatch's blue"
                );
            }
        }
        let mut colours: Vec<Rgb> = Vec::new();
        let mut blocks = 0;
        for y0 in 0..=img.h - 4 {
            for x0 in 0..=img.w - 4 {
                let block: Vec<(u32, u32)> = (y0..y0 + 4)
                    .flat_map(|y| (x0..x0 + 4).map(move |x| (x, y)))
                    .collect();
                if !block.iter().all(|&(x, y)| inside(x, y)) {
                    continue;
                }
                blocks += 1;
                let mut distinct: Vec<Rgb> = Vec::new();
                for &(x, y) in &block {
                    let c = img.at(x, y);
                    if !distinct.iter().any(|d| near(*d, c)) {
                        distinct.push(c);
                    }
                    if !colours.iter().any(|d| near(*d, c)) {
                        colours.push(c);
                    }
                }
                assert!(
                    distinct.len() >= 2,
                    "{what}: the 4 × 4 block at ({x0}, {y0}) is one flat colour {:?}",
                    distinct[0]
                );
                // Dots, not lines: along each direction a line or stripe repeats, some pixel of the block differs from
                // its neighbour.
                for (dx, dy, dir) in [
                    (1i64, 0i64, "rows"),
                    (0, 1, "columns"),
                    (1, 1, "diagonals"),
                    (1, -1, "anti-diagonals"),
                ] {
                    let varies = block.iter().any(|&(x, y)| {
                        let (nx, ny) = (i64::from(x) + dx, i64::from(y) + dy);
                        (i64::from(x0)..i64::from(x0) + 4).contains(&nx)
                            && (i64::from(y0)..i64::from(y0) + 4).contains(&ny)
                            && !near(img.at(x, y), img.at(nx as u32, ny as u32))
                    });
                    assert!(
                        varies,
                        "{what}: the 4 × 4 block at ({x0}, {y0}) is stripes along its {dir}, not dots"
                    );
                }
            }
        }
        assert!(blocks > 0, "{what}: no 4 × 4 block to read the style on");
        let ys: Vec<f64> = colours.iter().map(|c| luminance(*c)).collect();
        let (lo, hi) = ys
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), y| {
                (l.min(*y), h.max(*y))
            });
        assert!(
            hi - lo > TOL,
            "{what}: the style's colours {colours:?} share one luminance, invisible without colour vision"
        );
    }

    /// Which pixels of [`unset_d_min`]'s row are its forced failures', `sim_failed`.
    fn failed_pixels() -> Vec<bool> {
        let s = unset_d_min(Colouring::View("d_min"));
        let (w, h) = s.size();
        let mut out = vec![false; (w * h) as usize];
        for i in 0..s.context.grid.sample_count() {
            if s.read(i).state == STATE_SIM_FAILED {
                for (x, y) in s.pixels(i) {
                    out[(y * w + x) as usize] = true;
                }
            }
        }
        assert!(
            out.iter().any(|f| *f) && out.iter().any(|f| !*f),
            "the row holds no forced failure or no unstepped sample"
        );
        out
    }

    /// The three renders: the debug view in the style on every pixel; the ramp the same style at the same pixel on the
    /// unstepped samples, and on the forced failures, `sim_failed`, `#141418` whatever they hold (the requirements,
    /// the); and the outcome palette's running samples bounded / nothing yet's
    /// `#141418` on every pixel, not the style.
    fn check_three(view: &Image, ramp: &Image, outcome: &Image) {
        let failed = failed_pixels();
        let is_failed = |x: u32, y: u32| failed[(y * ramp.w + x) as usize];
        check_style(view, "d_min's debug view");
        check_style_in(ramp, "d_min's FieldRamp", &|x, y| !is_failed(x, y));
        let black = present::srgb8([0x14, 0x14, 0x18]);
        for y in 0..view.h.min(ramp.h) {
            for x in 0..view.w.min(ramp.w) {
                if is_failed(x, y) {
                    continue;
                }
                assert!(
                    near(view.at(x, y), ramp.at(x, y)),
                    "pixel ({x}, {y}): d_min's FieldRamp is {:?}, d_min's view {:?}: not one style",
                    ramp.at(x, y),
                    view.at(x, y)
                );
            }
        }
        for y in 0..ramp.h {
            for x in 0..ramp.w {
                if is_failed(x, y) {
                    assert!(
                        near(ramp.at(x, y), black),
                        "pixel ({x}, {y}): d_min's FieldRamp draws a forced failure as {:?}, not #141418",
                        ramp.at(x, y)
                    );
                }
            }
        }
        for y in 0..outcome.h {
            for x in 0..outcome.w {
                assert!(
                    near(outcome.at(x, y), black),
                    "pixel ({x}, {y}): the outcome palette's running sample is {:?}, not bounded / nothing yet's #141418",
                    outcome.at(x, y)
                );
            }
        }
    }

    fn three(h: &GpuHarness) -> (Image, Image, Image) {
        let ramp = FieldRamp::d_min().unwrap_or_else(|e| panic!("{e}"));
        (
            render(h, &unset_d_min(Colouring::View("d_min"))),
            render(
                h,
                &unset_d_min(Colouring::Ramp {
                    ramp,
                    override_on: false,
                }),
            ),
            render(h, &running()),
        )
    }

    #[test]
    fn not_yet_style_one_stipple_in_every_view() {
        let h = gpu();
        let (v, r, o) = three(&h);
        check_three(&v, &r, &o);
    }

    negative_control!(
        not_yet_style_one_stipple_in_every_view,
        "the flat DBG_NOT_YET grey of before the requirement is caught",
        expected = "is one flat colour",
        {
            let h = gpu();
            let (v, r, o) = three(&h);
            let flat = Image {
                w: v.w,
                h: v.h,
                px: vec![present::not_yet(); v.px.len()],
            };
            check_three(&flat, &r, &o)
        }
    );

    #[cfg(feature = "controls")]
    mod not_yet_style_stripes {
        use super::*;
        negative_control!(
            not_yet_style_one_stipple_in_every_view,
            "a two-grey diagonal stripe pattern is caught as stripes, not dots",
            expected = "is stripes along its diagonals",
            {
                let h = gpu();
                let (v, ..) = three(&h);
                let mut striped = Image {
                    w: v.w,
                    h: v.h,
                    px: Vec::new(),
                };
                for y in 0..v.h {
                    for x in 0..v.w {
                        let on = (i64::from(x) - i64::from(y)).rem_euclid(4) < 2;
                        striped.px.push(if on {
                            present::not_yet()
                        } else {
                            present::srgb8([0x80, 0x80, 0x80])
                        });
                    }
                }
                check_style(&striped, "a striped style")
            }
        );
    }

    #[cfg(feature = "controls")]
    mod not_yet_style_hatched {
        use super::*;
        negative_control!(
            not_yet_style_one_stipple_in_every_view,
            "d_min's FieldRamp drawn in the invalid hatch is caught",
            expected = "the invalid hatch's colour there",
            {
                let h = gpu();
                let (v, mut r, o) = three(&h);
                for y in 0..r.h {
                    for x in 0..r.w {
                        r.px[(y * r.w + x) as usize] =
                            present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]);
                    }
                }
                check_three(&v, &r, &o)
            }
        );
    }

    #[cfg(feature = "controls")]
    mod not_yet_style_two_styles {
        use super::*;
        negative_control!(
            not_yet_style_one_stipple_in_every_view,
            "a FieldRamp whose stipple is shifted by one pixel is caught as a second style",
            expected = "not one style",
            {
                let h = gpu();
                let (v, r, o) = three(&h);
                let shifted = Image {
                    w: r.w,
                    h: r.h,
                    px: (0..r.h)
                        .flat_map(|y| (0..r.w).map(move |x| (x, y)))
                        .map(|(x, y)| r.at((x + 1) % r.w, y))
                        .collect(),
                };
                check_three(&v, &shifted, &o)
            }
        );
    }

    /// the requirements Z3's leg can fail: d_min's FieldRamp drawing its forced failures in the stipple, as if their
    /// +∞ were read, is caught.
    #[cfg(feature = "controls")]
    mod not_yet_style_failure_stippled {
        use super::*;
        negative_control!(
            not_yet_style_one_stipple_in_every_view,
            "d_min's FieldRamp drawing its forced failures in the stipple is caught",
            expected = "draws a forced failure as",
            {
                let h = gpu();
                let (v, _, o) = three(&h);
                check_three(&v, &v, &o)
            }
        );
    }

    /// the requirement's leg can fail: the outcome palette's running samples drawn in the "not yet" style, as before the requirement.
    #[cfg(feature = "controls")]
    mod not_yet_style_outcome_stippled {
        use super::*;
        negative_control!(
            not_yet_style_one_stipple_in_every_view,
            "the outcome palette's running samples drawn in the stipple are caught",
            expected = "not bounded / nothing yet's #141418",
            {
                let h = gpu();
                let (v, r, _) = three(&h);
                check_three(&v, &r, &v)
            }
        );
    }

    // ── ramp_coolwarm, Moreland's table ────────────────────────────────────────────────────────────────

    /// The checked-in table's stops, sRGB-encoded, as the file lists them.
    fn table() -> Vec<[f64; 3]> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ledger/data/lut/coolwarm.txt");
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
                assert_eq!(v.len(), 3, "a stop is not three channels: {l}");
                [v[0], v[1], v[2]]
            })
            .collect()
    }

    /// matplotlib 3.8.0's `_coolwarm_data` (lib/matplotlib/_cm.py), Moreland's CoolWarmFloat33, at x = 0, ½ and 1.
    const MPL_ENDS: [(usize, [f64; 3]); 3] = [
        (0, [0.2298057, 0.298717966, 0.753683153]),
        (16, [0.865395197, 0.86541021, 0.865395561]),
        (32, [0.705673158, 0.01555616, 0.150232812]),
    ];

    /// IEC 61966-2-1's sRGB decode.
    fn decode(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn linear(srgb: [f64; 3]) -> Rgb {
        srgb.map(decode)
    }

    /// `E_0`'s scene with values `xs` (the measured range `[−1, 1]` included, so `M = 1` and `t = (x + 1)/2`).
    fn e0_scene(xs: &[f32; 8]) -> Scene {
        let mut s = scene("length_view").unwrap_or_else(|e| panic!("{e}"));
        s.set = Synthetic::flat(s.context.grid, 0);
        for (i, &x) in xs.iter().enumerate() {
            s.set.sample(i as u32).E_0(x);
        }
        s.colouring = Colouring::View("E_0");
        s
    }

    /// Checks every pixel of sample `i` of `s`'s `img` is `want`.
    fn check_tile(s: &Scene, img: &Image, i: u32, want: Rgb, what: &str) {
        for (x, y) in s.pixels(i) {
            let got = img.at(x, y);
            assert!(
                near(got, want),
                "sample {i} pixel ({x}, {y}) is {got:?}, not {what} {want:?}"
            );
        }
    }

    /// Stops `k`, placed at `x = 2k/32 − 1`, and the midpoints `k + ½`.
    const AT_STOPS: [u32; 8] = [0, 5, 11, 16, 21, 27, 32, 8];
    const BETWEEN: [u32; 6] = [0, 7, 15, 16, 24, 31];

    fn check_coolwarm(stops: &[[f64; 3]], at: &Image, at_s: &Scene, mid: &Image, mid_s: &Scene) {
        assert_eq!(stops.len(), 33, "Moreland's CoolWarmFloat33 has 33 stops");
        for (k, c) in MPL_ENDS {
            assert_eq!(
                stops[k], c,
                "the table's stop {k} is not matplotlib 3.8.0's"
            );
        }
        for (i, k) in AT_STOPS.into_iter().enumerate() {
            check_tile(
                at_s,
                at,
                i as u32,
                linear(stops[k as usize]),
                &format!("stop {k}"),
            );
        }
        for (i, k) in BETWEEN.into_iter().enumerate() {
            let (a, b) = (stops[k as usize], stops[k as usize + 1]);
            let want = linear([0, 1, 2].map(|c| (a[c] + b[c]) / 2.0));
            check_tile(
                mid_s,
                mid,
                i as u32 + 2,
                want,
                &format!("the midpoint of stops {k} and {}", k + 1),
            );
        }
        // 0 renders stop 16 (checked above), the table's neutral: the stop whose channels are closest to equal.
        let spread = |c: &[f64; 3]| {
            c.iter().fold(f64::NEG_INFINITY, |m, v| m.max(*v))
                - c.iter().fold(f64::INFINITY, |m, v| m.min(*v))
        };
        let neutral = (0..stops.len())
            .min_by(|&a, &b| spread(&stops[a]).total_cmp(&spread(&stops[b])))
            .unwrap();
        assert_eq!(
            neutral, 16,
            "the table's neutral is stop {neutral}, not its midpoint t = ½"
        );
        // The two signs on either side.
        for (i, cool) in [
            (0u32, true),
            (1, true),
            (2, true),
            (4, false),
            (5, false),
            (6, false),
        ] {
            let (x, y) = at_s.pixels(i)[0];
            let c = at.at(x, y);
            assert_eq!(
                c[2] > c[0],
                cool,
                "sample {i} ({c:?}) is not on the {} side",
                if cool { "cool" } else { "warm" }
            );
        }
    }

    fn xs_at_stops() -> [f32; 8] {
        AT_STOPS.map(|k| 2.0 * k as f32 / 32.0 - 1.0)
    }

    fn xs_between() -> [f32; 8] {
        let mut xs = [-1.0f32, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        for (i, k) in BETWEEN.into_iter().enumerate() {
            xs[i + 2] = (2 * k + 1) as f32 / 32.0 - 1.0;
        }
        xs
    }

    #[test]
    fn ramp_coolwarm_stops_midpoints_and_neutral() {
        let h = gpu();
        let (a, b) = (e0_scene(&xs_at_stops()), e0_scene(&xs_between()));
        check_coolwarm(&table(), &render(&h, &a), &a, &render(&h, &b), &b);
    }

    negative_control!(
        ramp_coolwarm_stops_midpoints_and_neutral,
        "the most negative value drawn warm, as a ramp read backwards would draw it, fails",
        expected = "not stop 0",
        {
            let h = gpu();
            let (a, b) = (e0_scene(&xs_at_stops()), e0_scene(&xs_between()));
            let mut flipped = render(&h, &a);
            // Paint stop 0's sample warm, as a ramp read backwards would.
            for (x, y) in a.pixels(0) {
                flipped.px[(y * flipped.w + x) as usize] = linear(MPL_ENDS[2].1);
            }
            check_coolwarm(&table(), &flipped, &a, &render(&h, &b), &b)
        }
    );

    #[cfg(feature = "controls")]
    mod ramp_coolwarm_interpolated_linear {
        use super::*;
        negative_control!(
            ramp_coolwarm_stops_midpoints_and_neutral,
            "midpoints read as interpolated in linear RGB rather than in the table's sRGB fail",
            expected = "not the midpoint of stops",
            {
                let h = gpu();
                let (a, b) = (e0_scene(&xs_at_stops()), e0_scene(&xs_between()));
                let stops = table();
                let (img_b, img_a) = (render(&h, &b), render(&h, &a));
                // Check the midpoints against the mean of the decoded stops.
                for (i, k) in BETWEEN.into_iter().enumerate() {
                    let (p, q) = (linear(stops[k as usize]), linear(stops[k as usize + 1]));
                    let want = [0, 1, 2].map(|c| (p[c] + q[c]) / 2.0);
                    check_tile(
                        &b,
                        &img_b,
                        i as u32 + 2,
                        want,
                        &format!("the midpoint of stops {k} and {}", k + 1),
                    );
                }
                check_coolwarm(&stops, &img_a, &a, &img_b, &b)
            }
        );
    }

    // ── K_0 and V_0 on viridis, increasing ────────────────────────────────────────────────────

    /// Physical values: `K₀ ≥ 0`, `V₀ < 0` (dd_decoder §3.6), in an order unlike the index.
    const K0: [f32; 8] = [0.9, 0.05, 1.6, 0.36, 0.0, 1.2, 0.2, 0.6];
    const V0: [f32; 8] = [-0.8, -2.4, -0.12, -1.5, -0.55, -1.9, -0.3, -1.12];

    fn ic_scene(field: &'static str, xs: &[f32; 8]) -> Scene {
        let mut s = scene("length_view").unwrap_or_else(|e| panic!("{e}"));
        s.set = Synthetic::flat(s.context.grid, 0);
        for (i, &x) in xs.iter().enumerate() {
            let ic = s.set.ic(i as u32);
            match field {
                "K_0" => ic.K_0 = x,
                _ => ic.V_0 = x,
            }
        }
        s.colouring = Colouring::View(field);
        s
    }

    /// Each sample is viridis at `(x − min)/(max − min)` (the default auto mode), so the minimum, `V_0`'s most negative
    /// value, is viridis's dark end.
    fn check_one_signed(field: &str, xs: &[f32; 8], s: &Scene, img: &Image) {
        let v: Vec<f64> = xs.iter().map(|&x| f64::from(x)).collect();
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for (i, x) in v.iter().enumerate() {
            let t = (x - lo) / (hi - lo);
            check_tile(
                s,
                img,
                i as u32,
                present::ramp_viridis(t),
                &format!("`{field}` = {x}'s viridis place {t}"),
            );
        }
    }

    #[test]
    fn k0_v0_viridis_increasing_dark_minimum() {
        let h = gpu();
        for (f, xs) in [("K_0", &K0), ("V_0", &V0)] {
            let s = ic_scene(f, xs);
            check_one_signed(f, xs, &s, &render(&h, &s));
        }
    }

    negative_control!(
        k0_v0_viridis_increasing_dark_minimum,
        "V_0 read with its most negative value at the bright end (|V_0| increasing) fails",
        expected = "not `V_0` = ",
        {
            let h = gpu();
            let s = ic_scene("V_0", &V0);
            let img = render(&h, &s);
            check_one_signed("V_0", &V0.map(|x| -x), &s, &img)
        }
    );
}

mod not_yet_provisional {
    use ledger::constants::{
        DRIFT_LIN_R_E, DRIFT_LIN_R_LZ, EPS_E_DEFAULT, EPS_L_DEFAULT, SUSPECT_ENERGY_THRESHOLD,
        SUSPECT_LZ_THRESHOLD,
    };
    use render::present::{self, Rgb};
    use render::registry;
    use validation::golden_scene::{row_scene, Colouring, DebugCase, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const TOL: f64 = 1e-5;
    const R: [[f32; 2]; 3] = [[0.625, -0.25], [-0.5, 0.5], [-0.125, -0.25]];
    const P: [[f32; 2]; 3] = [[0.125, 0.25], [-0.25, -0.0625], [0.125, -0.1875]];

    /// The sRGB decode of an 8-bit colour, written out.
    fn hex(c: [u8; 3]) -> Rgb {
        c.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    /// `diverging(c−, c0, c+)` at `t`, mixed in linear RGB, `c0` at 1/2: the contract's three colours.
    fn diverging(t: f64) -> Rgb {
        let (lo, mid, hi) = (
            hex([0x3B, 0x4C, 0xC0]),
            hex([0xDD, 0xDD, 0xDD]),
            hex([0xB4, 0x04, 0x26]),
        );
        let (a, b, u) = if t < 0.5 {
            (lo, mid, 2.0 * t)
        } else {
            (mid, hi, 2.0 * t - 1.0)
        };
        [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u)
    }

    fn symlog_place(x: f64, eps: f64) -> f64 {
        let s = (1.0 + x.abs() / eps).ln().copysign(x);
        0.5 + 0.5 * s / (1.0 + s.abs())
    }

    fn lin_place(x: f64, r: f64) -> f64 {
        ((x + r) / (2.0 * r)).clamp(0.0, 1.0)
    }

    fn log_place(x: f64, eps: f64) -> f64 {
        1.0 - 1.0 / (1.0 + (1.0 + x.abs() / eps).ln())
    }

    /// Rows for `energy`, columns for `lz`, each every fourth pixel, in ink by the linear Rec. 709 luminance of `rgb`.
    fn styled(rgb: Rgb, energy: bool, lz: bool, x: u32, y: u32) -> Rgb {
        if (energy && y.is_multiple_of(4)) || (lz && x.is_multiple_of(4)) {
            let l = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            [if l >= 0.18 { 0.0 } else { 1.0 }; 3]
        } else {
            rgb
        }
    }

    const ENERGY: &str = "debug/generated/energy_drift";
    const LZ: &str = "debug/generated/Lz_drift";
    const DERIVED: &str = "debug/derived/energy_drift";

    fn params(p: &[(&str, f64)]) -> Vec<(String, Vec<f64>)> {
        p.iter().map(|(k, v)| ((*k).to_owned(), vec![*v])).collect()
    }

    fn view(id: &str, p: &[(&str, f64)]) -> Colouring {
        Colouring::Debug(Box::leak(Box::new(DebugCase {
            name: format!("qa {id}"),
            id: id.to_owned(),
            params: params(p),
            nudge: 0,
        })))
    }

    fn source(id: &str) -> String {
        registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("no registry entry `{id}`"))
            .source
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn fill(s: &mut Scene, i: u32, e_0: f32, lz_0: f32, de_max: f32, dlz_max: f32) {
        s.set
            .sample(i)
            .r(R)
            .p(P)
            .E_0(e_0)
            .Lz_0(lz_0)
            .times(1000, 500)
            .drift_max(de_max, dlz_max);
    }

    /// `(H, L_z)` of the tile's state, by the scene's masses; `L_z` is `Σ(x p_y − y p_x)` written out, exact in dyadics.
    fn invariants(s: &mut Scene, i: u32) -> (f32, f32) {
        fill(s, i, 0.0, 0.0, 0.0, 0.0);
        let read = s.read(i);
        let lz: f32 = (0..3).map(|k| R[k][0] * P[k][1] - R[k][1] * P[k][0]).sum();
        assert_eq!(read.Lz_drift, lz, "the read side's L_z is not the hand one");
        (read.energy_drift, lz)
    }

    /// A scene of tiles with the drifts `xs` of the view `id` shows, no predicate lit.
    fn drifts(id: &str, xs: &[f64], colouring: Colouring) -> Scene {
        let mut s =
            row_scene("qa drift", xs.len() as u32, colouring).unwrap_or_else(|e| panic!("{e}"));
        for (i, x) in (0u32..).zip(xs) {
            let (h, lz) = invariants(&mut s, i);
            if id == LZ {
                fill(&mut s, i, h, lz - *x as f32, 0.0, 0.0);
            } else {
                fill(&mut s, i, h - *x as f32, lz, 0.0, 0.0);
            }
        }
        s
    }

    fn image(h: &GpuHarness, s: &Scene) -> Vec<Rgb> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect()
    }

    fn check(s: &Scene, img: &[Rgb], i: u32, want: &dyn Fn(u32, u32) -> Rgb, what: &str) {
        let width = s.size().0;
        for (x, y) in s.pixels(i) {
            let (got, c) = (img[(y * width + x) as usize], want(x, y));
            assert!(
                got.iter().zip(&c).all(|(a, b)| (a - b).abs() <= TOL),
                "pixel ({x}, {y}) of sample {i} is {got:?}, not {what} {c:?}"
            );
        }
    }

    // ── Zero, the neutral ────────────────────────────────────────────────────────────────────────────────────────────

    fn check_zero(h: &GpuHarness, colouring: Colouring, want: Rgb) {
        let s = drifts(LZ, &[0.0], colouring);
        check(&s, &image(h, &s), 0, &|_, _| want, "the place of 0");
    }

    #[test]
    fn drift_zero_is_the_neutral() {
        let h = gpu();
        let c0 = hex([0xDD, 0xDD, 0xDD]);
        check_zero(&h, view(LZ, &[]), c0);
        check_zero(&h, view(LZ, &[("COMPACTION", 1.0)]), c0);
        check_zero(
            &h,
            view(LZ, &[("PALETTE", 1.0)]),
            present::ramp_viridis(0.5),
        );
        check_zero(
            &h,
            view(LZ, &[("COMPACTION", 2.0)]),
            present::ramp_viridis(0.0),
        );
    }

    negative_control!(
        drift_zero_is_the_neutral,
        "the neutral isn't viridis's middle",
        expected = "the place of 0",
        check_zero(&gpu(), view(LZ, &[]), present::ramp_viridis(0.5))
    );

    // ── `lin` under the swap; `log` under either palette ─────────────────────────────────────────────────────────────

    fn the_view_r(id: &str) -> f64 {
        if id == LZ {
            DRIFT_LIN_R_LZ.number()
        } else {
            DRIFT_LIN_R_E.number()
        }
    }

    fn check_lin_swap(h: &GpuHarness, id: &str, colouring: Colouring) {
        let r = the_view_r(id);
        let xs = [-2.0 * r, -0.5 * r, 0.5 * r, 2.0 * r];
        let s = drifts(id, &xs, colouring);
        let img = image(h, &s);
        for (i, x) in (0u32..).zip(xs) {
            let want = present::ramp_viridis(lin_place(x, r));
            check(&s, &img, i, &|_, _| want, "`lin` on viridis");
        }
    }

    #[test]
    fn drift_lin_swap_and_log_palette() {
        let h = gpu();
        for id in [ENERGY, LZ, DERIVED] {
            check_lin_swap(&h, id, view(id, &[("COMPACTION", 1.0), ("PALETTE", 1.0)]));
            let r = the_view_r(id);
            let xs = [-r, r / 2.0];
            let eps = if id == LZ {
                EPS_L_DEFAULT.number()
            } else {
                EPS_E_DEFAULT.number()
            };
            for palette in [0.0, 1.0] {
                let s = drifts(
                    id,
                    &xs,
                    view(id, &[("COMPACTION", 2.0), ("PALETTE", palette)]),
                );
                let img = image(&h, &s);
                for (i, x) in (0u32..).zip(xs) {
                    let want = present::ramp_viridis(log_place(x, eps));
                    check(&s, &img, i, &|_, _| want, "`log` on viridis");
                }
            }
        }
    }

    negative_control!(
        drift_lin_swap_and_log_palette,
        "`lin` with no swap draws diverging",
        expected = "`lin` on viridis",
        check_lin_swap(&gpu(), LZ, view(LZ, &[("COMPACTION", 1.0)]))
    );

    // ── The fields' own uniforms ─────────────────────────────────────────────────────────────────────────────────────

    fn check_lz_floor(h: &GpuHarness, colouring: Colouring, eps: f64) {
        let xs = [-1.0 / 64.0, 1.0 / 256.0];
        let s = drifts(LZ, &xs, colouring);
        let img = image(h, &s);
        for (i, x) in (0u32..).zip(xs) {
            let want = diverging(symlog_place(x, eps));
            check(&s, &img, i, &|_, _| want, "`symlog` at the field's floor");
        }
    }

    #[test]
    fn drift_uniforms_are_the_fields() {
        let h = gpu();
        // `ε_L` places the L_z view; `ε_E` doesn't.
        check_lz_floor(&h, view(LZ, &[("EPS_L", 1e-3)]), 1e-3);
        check_lz_floor(&h, view(LZ, &[("EPS_E", 1e-3)]), EPS_L_DEFAULT.number());
        // `ε_E` places the energy views.
        for id in [ENERGY, DERIVED] {
            let xs = [-0.25, 0.125];
            let s = drifts(id, &xs, view(id, &[("EPS_E", 1e-3)]));
            let img = image(&h, &s);
            for (i, x) in (0u32..).zip(xs) {
                let want = diverging(symlog_place(x, 1e-3));
                check(&s, &img, i, &|_, _| want, "`symlog` at the field's floor");
            }
        }
        // `LIN_R` is the range, each view's default the register's.
        for id in [ENERGY, LZ, DERIVED] {
            let r = the_view_r(id);
            let xs = [-r / 2.0, r / 4.0];
            let (dflt, wide) = (
                drifts(id, &xs, view(id, &[("COMPACTION", 1.0)])),
                drifts(
                    id,
                    &xs,
                    view(id, &[("COMPACTION", 1.0), ("LIN_R", 2.0 * r)]),
                ),
            );
            let (a, b) = (image(&h, &dflt), image(&h, &wide));
            for (i, x) in (0u32..).zip(xs) {
                let want = diverging(lin_place(x, r));
                check(&dflt, &a, i, &|_, _| want, "`lin` at the register's R");
                let want = diverging(lin_place(x, 2.0 * r));
                check(&wide, &b, i, &|_, _| want, "`lin` at the view's LIN_R");
            }
        }
    }

    negative_control!(
        drift_uniforms_are_the_fields,
        "the L_z view at another floor than it was given",
        expected = "the field's floor",
        check_lz_floor(&gpu(), view(LZ, &[("EPS_L", 1e-3)]), EPS_L_DEFAULT.number())
    );

    // ── The hatch ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The view's WGSL with its drift the absence NaN, by bits the shader can't fold.
    fn absent(id: &str) -> String {
        let bits = format!(
            "bitcast<f32>({}u + uniforms.COMPACTION * 0u)",
            present::ABSENT_NAN_BITS
        );
        let src = source(id);
        let from = match id {
            ENERGY => "let x = ctx.sample.energy_drift;",
            LZ => "let x = ctx.sample.Lz_drift;",
            _ => "let x = value(ctx);",
        };
        assert!(src.contains(from), "`{id}` has no `{from}`");
        src.replace(from, &format!("let x = {bits};"))
    }

    /// Both predicates lit, so a styled hatch shows.
    fn lit_row(colouring: Colouring) -> Scene {
        let mut s = row_scene("qa drift", 2, colouring).unwrap_or_else(|e| panic!("{e}"));
        for i in 0..2 {
            let (h, lz) = invariants(&mut s, i);
            fill(&mut s, i, h - 0.25, lz - 0.25, 1024.0, 1024.0);
        }
        s
    }

    fn check_hatch(h: &GpuHarness, s: &Scene) {
        let img = image(h, s);
        for i in 0..2 {
            check(
                s,
                &img,
                i,
                &|x, y| present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]),
                "the hatch",
            );
        }
    }

    #[test]
    fn drift_hatch_every_mode() {
        let h = gpu();
        for id in [ENERGY, LZ, DERIVED] {
            for c in [0.0, 1.0, 2.0] {
                for p in [0.0, 1.0] {
                    let s = lit_row(Colouring::Probe(
                        absent(id),
                        params(&[("COMPACTION", c), ("PALETTE", p)]),
                    ));
                    check_hatch(&h, &s);
                }
            }
        }
    }

    negative_control!(
        drift_hatch_every_mode,
        "a drift that is a value draws the ramp, styled",
        expected = "the hatch",
        check_hatch(&gpu(), &lit_row(view(ENERGY, &[("COMPACTION", 1.0)])))
    );

    // ── The styling on every ramp ────────────────────────────────────────────────────────────────────────────────────

    #[derive(Clone, Copy)]
    enum Mode {
        Symlog,
        Swap,
        Lin,
        LinSwap,
        Log,
    }

    impl Mode {
        const ALL: [Mode; 5] = [
            Mode::Symlog,
            Mode::Swap,
            Mode::Lin,
            Mode::LinSwap,
            Mode::Log,
        ];

        fn params(self) -> &'static [(&'static str, f64)] {
            match self {
                Mode::Symlog => &[],
                Mode::Swap => &[("PALETTE", 1.0)],
                Mode::Lin => &[("COMPACTION", 1.0)],
                Mode::LinSwap => &[("COMPACTION", 1.0), ("PALETTE", 1.0)],
                Mode::Log => &[("COMPACTION", 2.0)],
            }
        }

        fn rgb(self, x: f64, r: f64, eps: f64) -> Rgb {
            match self {
                Mode::Symlog => diverging(symlog_place(x, eps)),
                Mode::Swap => present::ramp_viridis(symlog_place(x, eps)),
                Mode::Lin => diverging(lin_place(x, r)),
                Mode::LinSwap => present::ramp_viridis(lin_place(x, r)),
                Mode::Log => present::ramp_viridis(log_place(x, eps)),
            }
        }
    }

    /// Four tiles at a drift beyond `−R` (dark on viridis, so white ink) lit as energy, L_z, both and neither.
    const LITS: [(bool, bool); 4] = [(true, false), (false, true), (true, true), (false, false)];

    fn styling_scene(id: &str, x: f64, colouring: Colouring) -> Scene {
        let (tau_e, tau_l) = (
            SUSPECT_ENERGY_THRESHOLD.number() as f32,
            SUSPECT_LZ_THRESHOLD.number() as f32,
        );
        let mut s = row_scene("qa drift", 4, colouring).unwrap_or_else(|e| panic!("{e}"));
        for (i, (e, l)) in (0u32..).zip(LITS) {
            let (h, lz) = invariants(&mut s, i);
            let (e_0, lz_0) = if id == LZ {
                (h, lz - x as f32)
            } else {
                (h - x as f32, lz)
            };
            let de = e_0.abs().max(1e-6) * tau_e * if e { 4.0 } else { 0.25 };
            let dlz = tau_l * if l { 4.0 } else { 0.25 };
            fill(&mut s, i, e_0, lz_0, de, dlz);
        }
        s
    }

    fn check_styling(h: &GpuHarness, id: &str, mode: Mode, x: f64, swap: bool) {
        let (r, eps) = if id == LZ {
            (DRIFT_LIN_R_LZ.number(), EPS_L_DEFAULT.number())
        } else {
            (DRIFT_LIN_R_E.number(), EPS_E_DEFAULT.number())
        };
        let s = styling_scene(id, x, view(id, mode.params()));
        let img = image(h, &s);
        let rgb = mode.rgb(x, r, eps);
        for (i, (e, l)) in (0u32..).zip(LITS) {
            let (e, l) = if swap { (l, e) } else { (e, l) };
            check(
                &s,
                &img,
                i,
                &|px, py| styled(rgb, e, l, px, py),
                "the styled ramp",
            );
        }
    }

    #[test]
    fn drift_styling_every_mode() {
        let h = gpu();
        for id in [ENERGY, LZ, DERIVED] {
            let r = the_view_r(id);
            for mode in Mode::ALL {
                for x in [-2.0 * r, r] {
                    check_styling(&h, id, mode, x, false);
                }
            }
        }
    }

    negative_control!(
        drift_styling_every_mode,
        "rows read as the L_z predicate's",
        expected = "the styled ramp",
        check_styling(&gpu(), ENERGY, Mode::Log, 0.125, true)
    );

    // ── The predicates in the shader ─────────────────────────────────────────────────────────────────────────────────

    /// `(E_0, dE_max, EPS_E, lit)` on the L_z view, whose placement doesn't read `E_0`, so only the style moves. `R` of the
    /// row at the threshold's own scale: `τ = 2⁻⁸`.
    fn check_energy_cases(h: &GpuHarness, cases: &[(f32, f32, f64, bool)]) {
        for &(e_0, de, eps, want) in cases {
            let x = -1.0 / 64.0;
            let mut s = row_scene("qa drift", 1, view(LZ, &[("EPS_E", eps)]))
                .unwrap_or_else(|e| panic!("{e}"));
            let (_, lz) = invariants(&mut s, 0);
            fill(&mut s, 0, e_0, lz - x as f32, de, 0.0);
            let rgb = diverging(symlog_place(x, EPS_L_DEFAULT.number()));
            let img = image(h, &s);
            check(
                &s,
                &img,
                0,
                &|px, py| styled(rgb, want, false, px, py),
                "the energy predicate's style",
            );
        }
    }

    #[test]
    fn drift_predicates_in_the_shader() {
        let h = gpu();
        let t = SUSPECT_ENERGY_THRESHOLD.number() as f32;
        let eps = EPS_E_DEFAULT.number();
        check_energy_cases(
            &h,
            &[
                // One latch, lit at a small |E₀| and unlit at a large one, either sign: the relative drift.
                (1.0, 8.0 * t, eps, true),
                (-1.0, 8.0 * t, eps, true),
                (64.0, 8.0 * t, eps, false),
                (-64.0, 8.0 * t, eps, false),
                // A rest start's `E₀ = 0` reads the view's floor.
                (0.0, 8.0 * t * 1e-3, 1e-3, true),
                (0.0, t / 8.0 * 1e-3, 1e-3, false),
            ],
        );
        // The L_z predicate reads the latch alone: the same `dLz_max` lights any `Lz_0`.
        for lz_0_shift in [0.0f32, -1.0 / 64.0, 1.0 / 16.0] {
            let tau = SUSPECT_LZ_THRESHOLD.number() as f32;
            let mut s =
                row_scene("qa drift", 2, view(ENERGY, &[])).unwrap_or_else(|e| panic!("{e}"));
            for (i, (dlz, lit)) in (0u32..).zip([(4.0 * tau, true), (tau / 4.0, false)]) {
                let (h0, lz) = invariants(&mut s, i);
                fill(&mut s, i, h0 - 0.25, lz + lz_0_shift, 0.0, dlz);
                let rgb = diverging(symlog_place(0.25, eps));
                let img = image(&h, &s);
                check(
                    &s,
                    &img,
                    i,
                    &|px, py| styled(rgb, false, lit, px, py),
                    "the L_z predicate's style",
                );
            }
        }
    }

    negative_control!(
        drift_predicates_in_the_shader,
        "the case that is unlit read as lit",
        expected = "the energy predicate's style",
        check_energy_cases(
            &gpu(),
            &[(
                64.0,
                8.0 * SUSPECT_ENERGY_THRESHOLD.number() as f32,
                EPS_E_DEFAULT.number(),
                true
            )]
        )
    );
}
