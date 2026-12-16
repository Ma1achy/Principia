//! The coordinate convention (TASK-M1-07; principia_coordinate_conventions_note.md): the one framebuffer → UV flip, its
//! Rust twin, the image export, and the coordinate presets drawn through the synthetic harness.
//! - REQ-SYS-009: the WGSL flip, rendered at every row of a target, equals its Rust twin (`flip_twin_matches_wgsl_*`),
//!   and the raster clamps each position in f32 before it casts it (`raster_clamps_*`; gpu_determinism_note, rule 3);
//! - REQ-SYS-080: the coordinate view's exported PNG has its top-left pixel at UV (0, 1) and its bottom-left at (0, 0),
//!   its rows written as the readback gives them (`export_orientation_*`);
//! - REQ-TOOL-019, REQ-TOOL-152: the coordinate view reconstructs each sampled quad's UV coordinate as
//!   c + h·(2t − 1), with c and h the synthetic harness's, and its adjacent deltas pass the banding criterion; the
//!   global form u_min + (u_max − u_min)·t, on a quad deep enough to band in f32, fails it
//!   (`uv_preset_reconstruction_*`);
//! - REQ-TOOL-153: the δ mode draws (δ/h + 1)/2 in R and G, B = 0 (`delta_mode_*`);
//! - colour_composition §6: `uv_screen` draws `ctx.screen.uv` and `uv_quad` `ctx.quad.uv` (`uv_presets_*`).
//!
//! Each test registers its negative control (R-176).

use render::assemble::{assemble, Tier};
use render::bind::{self, Context, ViewOutput};
use render::coords::{self, banded, banding_departure, BANDING_BOUND};
use render::export;
use render::headless::{self, Draw, Image, Target};
use render::raster::Grid;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::presets::{self, CoordinateMode};
use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};
use validation::synthetic::Synthetic;

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

// ── REQ-SYS-009: the flip and its Rust twin ───────────────────────────────────────────────────────────────────────

/// The twin probe: `coords.wgsl` and an entry writing, at each pixel, the bits of `flip_y(frag_coord.y, H)` and of
/// `frag_uv(frag_coord.xy, (W, H))`.
fn twin_module(width: u32, height: u32) -> String {
    format!(
        "{}\n@fragment\nfn twin_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
         let dims = vec2<f32>({width}.0, {height}.0);\n    \
         let uv = frag_uv(pos.xy, dims);\n    \
         return vec4<u32>(bitcast<u32>(flip_y(pos.y, dims.y)), bitcast<u32>(uv.x), bitcast<u32>(uv.y), 0u);\n}}\n",
        coords::WGSL
    )
}

fn draw_bare(h: &GpuHarness, module: &str, entry: &str, target: Target) -> Image {
    headless::render(
        h.device(),
        h.queue(),
        &Draw {
            module,
            entry,
            layouts: &[],
            groups: &[],
        },
        target,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The probe drawn into a `width` × `height` target.
fn draw_twin(h: &GpuHarness, width: u32, height: u32) -> Image {
    draw_bare(
        h,
        &twin_module(width, height),
        "twin_fs",
        Target {
            width,
            height,
            format: wgpu::TextureFormat::Rgba32Uint,
        },
    )
}

/// The ulps a UV component may differ by: the fragment stage may compile with fast-math (R-297), and on Metal it does,
/// where a division is not correctly rounded (MSL's fast-math division is within 2.5 ulp), so `frag_uv`'s division by
/// a width or height that is not a power of two can land an ulp from the twin's. The flip itself, a subtraction of
/// pixel coordinates, is exact on both and compared bit for bit. One row of a target is `1/H` of v, millions of ulps.
const UV_ULPS: u32 = 3;

/// At every pixel of `image`, the WGSL flip equals the Rust twin's at the pixel `(x, y + shift)`'s centre bit for bit,
/// and its UV the twin's within [`UV_ULPS`].
fn check_twin(image: &Image, shift: u32) {
    let (w, hgt) = (image.width as f32, image.height as f32);
    for y in 0..image.height {
        for x in 0..image.width {
            let centre = [x as f32 + 0.5, (y + shift) as f32 + 0.5];
            let flip = coords::flip_y(centre[1], hgt);
            let uv = coords::frag_uv(centre, [w, hgt]);
            let got = image.words(x, y);
            let floats = [0, 1, 2].map(|k| f32::from_bits(got[k]));
            let close = |k: usize, want: f32| got[k].abs_diff(want.to_bits()) <= UV_ULPS;
            assert!(
                got[0] == flip.to_bits() && close(1, uv[0]) && close(2, uv[1]),
                "pixel ({x}, {y}) of {w} × {hgt}: the WGSL flip and UV {floats:?} are not the Rust twin's \
                 {flip}, {uv:?}"
            );
        }
    }
}

#[test]
fn flip_twin_matches_wgsl_at_every_row() {
    let h = gpu();
    for (width, height) in [(3, 37), (2, 256), (1, 1), (5, 600)] {
        check_twin(&draw_twin(&h, width, height), 0);
    }
}

negative_control!(
    flip_twin_matches_wgsl_at_every_row,
    "a twin off by one row fails",
    expected = "are not the Rust twin's",
    check_twin(&draw_twin(&gpu(), 3, 37), 1)
);

/// The flip on integer edges and rows, as the CPU raster calls it: edge `y` maps to `H − y`, pixel row `y` to Y-up row
/// `flip_y(y + 1, H)`, and the flip is its own inverse.
fn check_integer_flip(flip: fn(u32, u32) -> u32) {
    for height in [1u32, 2, 7, 64] {
        for y in 0..=height {
            assert_eq!(flip(y, height), height - y, "edge {y} of {height}");
            assert_eq!(flip(flip(y, height), height), y, "edge {y} of {height}");
        }
        assert_eq!(flip(1, height), height - 1, "the top row is Y-up row H − 1");
        assert_eq!(flip(height, height), 0, "the bottom row is Y-up row 0");
    }
}

#[test]
fn flip_twin_matches_wgsl_on_integer_rows() {
    check_integer_flip(coords::flip_y);
}

negative_control!(
    flip_twin_matches_wgsl_on_integer_rows,
    "the identity is no flip",
    expected = "edge 0 of 1",
    check_integer_flip(|y, _| y)
);

/// The raster's clamps (gpu_determinism_note, rule 3): positions on, inside and off a 12 × 12 target of 2 × 2 quads
/// of 2 × 2 tiles of 3 px, each with the pixel and quad `raster` must give it. A position is clamped into
/// `[0, dims − 1]` before each cast, its pixel from the top-left and its quad from the flipped position, Y-up.
const CLAMP_PROBES: [([f32; 2], [u32; 2], [u32; 2]); 9] = [
    ([0.5, 0.5], [0, 0], [0, 1]),
    ([11.5, 11.5], [11, 11], [1, 0]),
    ([0.0, 0.0], [0, 0], [0, 1]),
    ([11.0, 11.0], [11, 11], [1, 0]),
    ([12.0, 12.0], [11, 11], [1, 0]),
    ([-0.5, 12.5], [0, 11], [0, 0]),
    ([12.5, -0.5], [11, 0], [1, 1]),
    ([-5.0, -5.0], [0, 0], [0, 1]),
    ([100.0, 100.0], [11, 11], [1, 0]),
];

/// The probe: `raster`, with each probe position in place of fragment `x`'s coordinate, writing its pixel and quad.
fn clamp_module(raster_wgsl: &str) -> String {
    let probes = CLAMP_PROBES
        .iter()
        .map(|(at, _, _)| format!("vec2<f32>({:?}, {:?})", at[0], at[1]))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{raster_wgsl}\n@fragment\nfn clamp_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
         var probes = array<vec2<f32>, {}>({probes});\n    \
         let r = raster(probes[u32(pos.x)], vec2<u32>(2u, 2u), 2u, 0u, 3u);\n    \
         return vec4<u32>(r.pixel, r.quad_xy);\n}}\n",
        CLAMP_PROBES.len()
    )
}

/// Each probe's pixel and quad are the clamped ones.
fn check_clamps(raster_wgsl: &str) {
    let image = draw_bare(
        &gpu(),
        &clamp_module(raster_wgsl),
        "clamp_fs",
        Target {
            width: CLAMP_PROBES.len() as u32,
            height: 1,
            format: wgpu::TextureFormat::Rgba32Uint,
        },
    );
    for (i, (at, pixel, quad_xy)) in CLAMP_PROBES.iter().enumerate() {
        let got = image.words(i as u32, 0);
        assert_eq!(
            [got[0], got[1], got[2], got[3]],
            [pixel[0], pixel[1], quad_xy[0], quad_xy[1]],
            "position {at:?}: raster gives pixel {:?} and quad {:?}, not {pixel:?} and {quad_xy:?}",
            [got[0], got[1]],
            [got[2], got[3]]
        );
    }
}

#[test]
fn raster_clamps_before_it_casts() {
    check_clamps(render::raster::WGSL);
}

negative_control!(
    raster_clamps_before_it_casts,
    "a raster casting the flipped position unclamped puts the target's top edge, flipped to y = H, in a row off the grid",
    expected = "position [0.0, 0.0]: raster gives pixel [0, 0] and quad [0, 2]",
    {
        let clamped = "vec2<u32>(clamp(up, vec2<f32>(0.0), last))";
        assert!(render::raster::WGSL.contains(clamped), "the raster's clamped cast");
        check_clamps(&render::raster::WGSL.replace(clamped, "vec2<u32>(up)"))
    }
);

// ── The harness and the presets ──────────────────────────────────────────────────────────────────────────────────

fn context(grid: Grid) -> Context {
    Context {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        z: [0.0; 8],
        grid,
        chart_id: 0,
        time: 0.0,
        ensemble_spread: 0.0,
        out_of_chart: false,
        valid_sample_count: grid.n * grid.n,
        delta_sync: 0.125,
    }
}

/// The stain graph `graph` drawn through the preset harness (`bind::preset_module`) over `set` into a target of
/// `format`.
fn draw_preset(
    h: &GpuHarness,
    set: &Synthetic,
    graph: &StainGraph,
    format: wgpu::TextureFormat,
) -> Image {
    let stain = graph.lower().unwrap_or_else(|e| panic!("{e}"));
    let fragment = assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let module = bind::preset_module(&fragment.source);
    let ctx = context(set.grid());
    let bytes = set.bytes();
    let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
    let (width, height) = ctx.grid.target();
    headless::render(
        h.device(),
        h.queue(),
        &Draw {
            module: &module,
            entry: bind::PRESET_ENTRY,
            layouts: &bound.layout_refs(),
            groups: &bound.group_refs(),
        },
        Target {
            width,
            height,
            format,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The RGB floats of an `Rgba32Float` image's pixel `(x, y)`, `y` from the top.
fn rgb(image: &Image, x: u32, y: u32) -> [f32; 3] {
    let t = image.texel(x, y);
    [0, 1, 2].map(|k| f32::from_le_bytes([t[4 * k], t[4 * k + 1], t[4 * k + 2], t[4 * k + 3]]))
}

/// A flat set of `quads` × `quads` quads of `n` × `n` one-pixel tiles at depth `depth` from `origin`.
fn flat(quads: u32, n: u32, depth: u32, origin: [u64; 2]) -> Synthetic {
    let grid = Grid::new([quads, quads], n, 0, 1).expect("the preset grid");
    Synthetic::flat_at(grid, depth, origin)
}

/// The flat grid of M1: 4 × 4 quads at depth 2 tiling the slice, 8 × 8 samples each.
fn flat_grid() -> Synthetic {
    flat(4, 8, 2, [0, 0])
}

// ── colour_composition §3's quad frame through the module harness (R-72) ──────────────────────────────────────────

/// The module harness's views of the quad's frame: `ctx.quad.centre` and `ctx.quad.half_width`, then `ctx.quad.tl`, as
/// raw f32 bits.
const FRAME_VIEWS: [&str; 2] = [
    "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.quad.centre), bitcast<vec2<u32>>(l.quad.half_width));
}",
    "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.quad.tl), 0u, 0u);
}",
];

/// Two sets whose grid is not the slice's 2^ℓ × 2^ℓ tiling from 0, where a lane filled from the grid alone would read
/// another c and h: a non-square dyadic grid, 4 × 2 quads at depth 2 from the slice's corner, and 3 × 3 quads at
/// depth 5 from the slice's cell (7, 2).
fn frame_sets() -> [Synthetic; 2] {
    let wide = Grid::new([4, 2], 2, 0, 1).expect("the 4 × 2 grid");
    [Synthetic::flat_at(wide, 2, [0, 0]), flat(3, 4, 5, [7, 2])]
}

/// `views` drawn through the module harness (`bind::module`) over `set`, as raw words.
fn draw_module(h: &GpuHarness, set: &Synthetic, views: [&str; 2]) -> [Image; 2] {
    let ctx = context(set.grid());
    let bytes = set.bytes();
    let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
    let (width, height) = ctx.grid.target();
    views.map(|view| {
        let module = bind::module(view, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"));
        headless::render(
            h.device(),
            h.queue(),
            &Draw {
                module: &module,
                entry: bind::ENTRY,
                layouts: &bound.layout_refs(),
                groups: &bound.group_refs(),
            },
            Target {
                width,
                height,
                format: wgpu::TextureFormat::Rgba32Uint,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    })
}

/// At every pixel, the module harness's `ctx.quad.centre` and `ctx.quad.half_width` are the pixel's quad's frame
/// (`Synthetic::quad_frame`, deep_zoom §1's c and h = 2^−(ℓ+1)) as f32, and `ctx.quad.tl` is c + (−h, +h): one source
/// for c and h (deep_zoom § "The precision split"). Every value is dyadic, so exact in f32.
fn check_module_frames(set: &Synthetic, images: &[Image; 2]) {
    let grid = set.grid();
    let (width, height) = grid.target();
    let f = |w: u32| f32::from_bits(w);
    for y in 0..height {
        for x in 0..width {
            let q = grid.cell(x, y).quad;
            let frame = set.quad_frame(q);
            let c = frame.c.map(|v| v as f32);
            let h = frame.h.map(|v| v as f32);
            let tl = [c[0] - h[0], c[1] + h[1]];
            let a = images[0].words(x, y);
            let b = images[1].words(x, y);
            let got = [[f(a[0]), f(a[1])], [f(a[2]), f(a[3])], [f(b[0]), f(b[1])]];
            assert_eq!(
                got,
                [c, h, tl],
                "pixel ({x}, {y}), quad {q}: the module harness's centre, half_width and tl are {got:?}, not the \
                 frame's {:?}",
                [c, h, tl]
            );
        }
    }
}

#[test]
fn module_harness_quad_frame_is_the_synthetic_frame() {
    let h = gpu();
    for set in frame_sets() {
        check_module_frames(&set, &draw_module(&h, &set, FRAME_VIEWS));
    }
}

negative_control!(
    module_harness_quad_frame_is_the_synthetic_frame,
    "a quad lane filled from the grid tiling, half_width = 0.5/quads, is not the frame's h = 2^−3 in v on the 4 × 2 \
     grid at depth 2",
    expected = "not the frame's",
    {
        let [set, _] = frame_sets();
        let tiled = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    let half_width = vec2<f32>(0.5) / vec2<f32>(ctx_uniforms.quads);
    return vec4<u32>(bitcast<vec2<u32>>(l.quad.centre), bitcast<vec2<u32>>(half_width));
}";
        check_module_frames(&set, &draw_module(&gpu(), &set, [tiled, FRAME_VIEWS[1]]))
    }
);

/// The negative fixture's quad: one quad at depth 30 whose centre is near 0.6, deep enough that the global form
/// u_min + (u_max − u_min)·t bands in f32 (deep_zoom §1's "at depth 30 the quad is ~10⁻⁹ wide").
fn deep_quad() -> Synthetic {
    let depth = 30;
    let cell = (0.6 * (1u64 << depth) as f64) as u64;
    flat(1, 8, depth, [cell, cell])
}

/// Sample `(i, j)` of quad `q`'s pixel (one-pixel tiles): its column and row from the top.
fn sample_pixel(set: &Synthetic, q: u32, i: u32, j: u32) -> (u32, u32) {
    let g = set.grid();
    let quad_xy = [q % g.quads[0], q / g.quads[0]];
    let (x0, y0, _, _) = g.tile_pixels(quad_xy, [i, j]);
    (x0, y0)
}

/// t of sample index `i` in a quad of `n`: (i + 0.5)/N (deep_zoom §1).
fn t(i: u32, n: u32) -> f64 {
    (f64::from(i) + 0.5) / f64::from(n)
}

// ── REQ-TOOL-019, REQ-TOOL-152: the UV preset's reconstruction ────────────────────────────────────────────────────

/// Each sample of each quad of `image` reconstructs `c + h·(2t − 1)` from the harness's c and h, to f32's rounding
/// (one ulp at 1, `f32::EPSILON`), and each quad's rows and columns of samples pass the banding criterion; returns the
/// largest departure seen.
fn check_reconstruction(set: &Synthetic, image: &Image) -> f64 {
    let n = set.grid().n;
    let mut worst: f64 = 0.0;
    for q in 0..set.grid().quad_count() {
        let f = set.quad_frame(q);
        let got = |i: u32, j: u32| {
            let (x, y) = sample_pixel(set, q, i, j);
            let p = rgb(image, x, y);
            [f64::from(p[0]), f64::from(p[1])]
        };
        for j in 0..n {
            for i in 0..n {
                let want = [
                    f.c[0] + f.h[0] * (2.0 * t(i, n) - 1.0),
                    f.c[1] + f.h[1] * (2.0 * t(j, n) - 1.0),
                ];
                let g = got(i, j);
                for k in 0..2 {
                    assert!(
                        (g[k] - want[k]).abs() <= f64::from(f32::EPSILON),
                        "quad {q} sample ({i}, {j}): the reconstructed UV {g:?} is not c + h·(2t − 1) = {want:?}"
                    );
                }
            }
        }
        for k in 0..n {
            let row: Vec<f64> = (0..n).map(|i| got(i, k)[0]).collect();
            let column: Vec<f64> = (0..n).map(|j| got(k, j)[1]).collect();
            for (run, h) in [(row, f.h[0]), (column, f.h[1])] {
                let step = 2.0 * h / f64::from(n);
                worst = worst.max(banding_departure(&run, step));
                assert!(
                    !banded(&run, step),
                    "quad {q}: the adjacent deltas of {run:?} depart from the step {step} by {} > {BANDING_BOUND}: banded",
                    banding_departure(&run, step)
                );
            }
        }
    }
    worst
}

fn coordinate(mode: CoordinateMode) -> StainGraph {
    presets::coordinate_view(mode).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn uv_preset_reconstruction_matches_c_plus_h_on_the_flat_grid() {
    let set = flat_grid();
    let image = draw_preset(
        &gpu(),
        &set,
        &coordinate(CoordinateMode::Uv),
        wgpu::TextureFormat::Rgba32Float,
    );
    let worst = check_reconstruction(&set, &image);
    println!(
        "flat grid: largest adjacent-delta departure {worst:e} of the step (bound {BANDING_BOUND})"
    );
}

negative_control!(
    uv_preset_reconstruction_matches_c_plus_h_on_the_flat_grid,
    "the quad-local coordinate t drawn in place of the reconstruction fails",
    expected = "is not c + h·(2t − 1)",
    {
        let set = flat_grid();
        let graph = presets::uv_quad().unwrap_or_else(|e| panic!("{e}"));
        let image = draw_preset(&gpu(), &set, &graph, wgpu::TextureFormat::Rgba32Float);
        check_reconstruction(&set, &image);
    }
);

/// The global form, u_min + (u_max − u_min)·t with u_min = c − h and u_max = c + h in f32 (deep_zoom §1's
/// "Problem"), as a stain through the preset harness: the negative fixture's form, not a preset.
fn global_form() -> StainGraph {
    let mut g = StainGraph::new();
    let s = g
        .add(
            NodeKind::Source,
            Occupant::Custom(
                "fn source(ctx: Ctx) -> Field {\n    let lo = ctx.quad.centre - ctx.quad.half_width;\n    \
                 let hi = ctx.quad.centre + ctx.quad.half_width;\n    return Field(lo + (hi - lo) * ctx.quad.uv, 0.0, 0.0);\n}\n"
                    .into(),
            ),
        )
        .expect("the global form's source");
    let c = g
        .add(
            NodeKind::Map,
            Occupant::Custom(
                "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].xy, 0.0); }\n"
                    .into(),
            ),
        )
        .expect("the RG colour");
    g.connect(s, c, 0).expect("source → colour");
    g.connect(c, NodeId(0), 0).expect("colour → combiner");
    g
}

/// Each row of samples of the one quad of `image`, its R as f64.
fn rows(set: &Synthetic, image: &Image) -> Vec<Vec<f64>> {
    let n = set.grid().n;
    (0..n)
        .map(|j| {
            (0..n)
                .map(|i| {
                    let (x, y) = sample_pixel(set, 0, i, j);
                    f64::from(rgb(image, x, y)[0])
                })
                .collect()
        })
        .collect()
}

/// The negative fixture: on the deep quad, the global form's rows are banded by the criterion; returns the
/// departure.
fn check_global_form_bands(set: &Synthetic, image: &Image) -> f64 {
    let f = set.quad_frame(0);
    let step = 2.0 * f.h[0] / f64::from(set.grid().n);
    let mut least = f64::INFINITY;
    for row in rows(set, image) {
        let d = banding_departure(&row, step);
        least = least.min(d);
        assert!(
            banded(&row, step),
            "the global form's row {row:?} departs from the step {step:e} by only {d}: not banded"
        );
    }
    least
}

#[test]
fn uv_preset_reconstruction_global_form_bands_on_a_deep_quad() {
    let set = deep_quad();
    let image = draw_preset(
        &gpu(),
        &set,
        &global_form(),
        wgpu::TextureFormat::Rgba32Float,
    );
    let d = check_global_form_bands(&set, &image);
    println!(
        "deep quad (depth 30, c ≈ 0.6): the global form's smallest row departure {d} of the step"
    );
    // Evidence for REQ-TOOL-152's proposal, not asserted: the coordinate view's own f32 sum c + h·(2t − 1) at the same
    // quad, which no f32 can resolve there (deep_zoom §1: the precision lives in the quad-local offset).
    let view = draw_preset(
        &gpu(),
        &set,
        &coordinate(CoordinateMode::Uv),
        wgpu::TextureFormat::Rgba32Float,
    );
    let f = set.quad_frame(0);
    let step = 2.0 * f.h[0] / f64::from(set.grid().n);
    let worst = rows(&set, &view)
        .iter()
        .map(|row| banding_departure(row, step))
        .fold(0.0, f64::max);
    println!("deep quad (depth 30, c ≈ 0.6): the coordinate view's f32 sum's largest row departure {worst} of the step");
}

negative_control!(
    uv_preset_reconstruction_global_form_bands_on_a_deep_quad,
    "the global form on the shallow flat grid does not band",
    expected = "not banded",
    {
        let set = flat(1, 8, 2, [1, 1]);
        let image = draw_preset(
            &gpu(),
            &set,
            &global_form(),
            wgpu::TextureFormat::Rgba32Float,
        );
        check_global_form_bands(&set, &image);
    }
);

/// On the deep quad, the quad-local offset the δ mode draws, δ = h·(2x − 1) for its R = x, added to the harness's c in
/// f64, reconstructs each sample's u, and its rows pass the criterion: deep_zoom §1's fix, the precision kept in the
/// quad-local coordinate. Returns the largest departure.
fn check_local_reconstruction(set: &Synthetic, image: &Image) -> f64 {
    let f = set.quad_frame(0);
    let n = set.grid().n;
    let step = 2.0 * f.h[0] / f64::from(n);
    let mut worst: f64 = 0.0;
    for row in rows(set, image) {
        let u: Vec<f64> = row
            .iter()
            .map(|x| f.c[0] + f.h[0] * (2.0 * x - 1.0))
            .collect();
        for (i, got) in u.iter().enumerate() {
            let want = f.c[0] + f.h[0] * (2.0 * t(i as u32, n) - 1.0);
            assert!(
                (got - want).abs() <= f.h[0] * f64::from(f32::EPSILON),
                "sample {i}: c + δ = {got} is not c + h·(2t − 1) = {want}"
            );
        }
        worst = worst.max(banding_departure(&u, step));
        assert!(!banded(&u, step), "c + δ along {u:?} is banded");
    }
    worst
}

#[test]
fn uv_preset_reconstruction_quad_local_offset_holds_on_a_deep_quad() {
    let set = deep_quad();
    let image = draw_preset(
        &gpu(),
        &set,
        &coordinate(CoordinateMode::Delta),
        wgpu::TextureFormat::Rgba32Float,
    );
    let worst = check_local_reconstruction(&set, &image);
    println!("deep quad (depth 30, c ≈ 0.6): c + δ's largest departure {worst:e} of the step");
}

negative_control!(
    uv_preset_reconstruction_quad_local_offset_holds_on_a_deep_quad,
    "the global form's values read as the offset fail",
    expected = "is not c + h·(2t − 1)",
    {
        let set = deep_quad();
        let image = draw_preset(
            &gpu(),
            &set,
            &global_form(),
            wgpu::TextureFormat::Rgba32Float,
        );
        check_local_reconstruction(&set, &image);
    }
);

// ── REQ-TOOL-153: the δ mode ──────────────────────────────────────────────────────────────────────────────────────

/// Each sample of each quad of `image` draws (δ_u/h_u + 1)/2 in R and (δ_v/h_v + 1)/2 in G, with δ = h·(2t − 1) from
/// the harness's h and `t_of` the sample's t, to f32's rounding, and B = 0.
fn check_delta(set: &Synthetic, image: &Image, t_of: fn(u32, u32) -> f64) {
    let n = set.grid().n;
    for q in 0..set.grid().quad_count() {
        let f = set.quad_frame(q);
        for j in 0..n {
            for i in 0..n {
                let delta = [
                    f.h[0] * (2.0 * t_of(i, n) - 1.0),
                    f.h[1] * (2.0 * t_of(j, n) - 1.0),
                ];
                let want = [0, 1].map(|k| (delta[k] / f.h[k] + 1.0) / 2.0);
                let (x, y) = sample_pixel(set, q, i, j);
                let got = rgb(image, x, y);
                for k in 0..2 {
                    assert!(
                        (f64::from(got[k]) - want[k]).abs() <= f64::from(f32::EPSILON),
                        "quad {q} sample ({i}, {j}): the δ mode draws {got:?}, not (δ/h + 1)/2 = {want:?}"
                    );
                }
                assert_eq!(
                    got[2], 0.0,
                    "quad {q} sample ({i}, {j}): B is {}, not 0",
                    got[2]
                );
            }
        }
    }
}

#[test]
fn delta_mode_draws_normalised_offset() {
    let h = gpu();
    for set in [flat_grid(), deep_quad()] {
        let image = draw_preset(
            &h,
            &set,
            &coordinate(CoordinateMode::Delta),
            wgpu::TextureFormat::Rgba32Float,
        );
        check_delta(&set, &image, t);
    }
}

negative_control!(
    delta_mode_draws_normalised_offset,
    "a δ taken Y-down, t mirrored within the quad, fails",
    expected = "not (δ/h + 1)/2",
    {
        let set = flat_grid();
        let image = draw_preset(
            &gpu(),
            &set,
            &coordinate(CoordinateMode::Delta),
            wgpu::TextureFormat::Rgba32Float,
        );
        check_delta(&set, &image, |i, n| 1.0 - t(i, n));
    }
);

// ── colour_composition §6: uv_screen and uv_quad ──────────────────────────────────────────────────────────────────

/// Every pixel of `screen` draws its post-flip UV, the Rust twin's `frag_uv` at its centre, and every pixel of `quad`
/// its sample's t, (tile + ½)/N (one-pixel tiles), each to f32's rounding, B = 0.
fn check_uv_presets(set: &Synthetic, screen: &Image, quad: &Image) {
    let g = set.grid();
    let (w, hgt) = g.target();
    for y in 0..hgt {
        for x in 0..w {
            let uv = coords::frag_uv([x as f32 + 0.5, y as f32 + 0.5], [w as f32, hgt as f32]);
            let cell = g.cell(x, y);
            let tq = [0, 1].map(|k| t(cell.tile_xy[k], g.n));
            for (image, want, what) in [
                (screen, [f64::from(uv[0]), f64::from(uv[1])], "uv_screen"),
                (quad, tq, "uv_quad"),
            ] {
                let got = rgb(image, x, y);
                for k in 0..2 {
                    assert!(
                        (f64::from(got[k]) - want[k]).abs() <= f64::from(f32::EPSILON),
                        "{what} at ({x}, {y}) draws {got:?}, not {want:?}"
                    );
                }
                assert_eq!(got[2], 0.0, "{what} at ({x}, {y}): B is not 0");
            }
        }
    }
}

fn draw_uv_presets(h: &GpuHarness, set: &Synthetic) -> (Image, Image) {
    let f = wgpu::TextureFormat::Rgba32Float;
    let screen = presets::uv_screen().unwrap_or_else(|e| panic!("{e}"));
    let quad = presets::uv_quad().unwrap_or_else(|e| panic!("{e}"));
    (
        draw_preset(h, set, &screen, f),
        draw_preset(h, set, &quad, f),
    )
}

#[test]
fn uv_presets_draw_screen_and_quad_uv() {
    let h = gpu();
    let set = flat(3, 4, 5, [7, 2]);
    let (screen, quad) = draw_uv_presets(&h, &set);
    check_uv_presets(&set, &screen, &quad);
}

negative_control!(
    uv_presets_draw_screen_and_quad_uv,
    "the two presets swapped fail",
    expected = "draws",
    {
        let h = gpu();
        let set = flat(3, 4, 5, [7, 2]);
        let (screen, quad) = draw_uv_presets(&h, &set);
        check_uv_presets(&set, &quad, &screen);
    }
);

// ── The criterion's boundary (REQ-TOOL-152) ───────────────────────────────────────────────────────────────────────

/// A run of three values whose second delta departs from the step `1` by `d`: banded exactly when `d` exceeds the
/// bound, and `banding_departure` is `d`, the largest of its deltas'.
fn check_criterion(bound: f64) {
    assert_eq!(
        banding_departure(&[0.0], 1.0),
        0.0,
        "one value has no delta"
    );
    assert_eq!(banding_departure(&[], 1.0), 0.0, "no value has no delta");
    assert_eq!(
        banding_departure(&[0.0, 1.0, 2.0], 1.0),
        0.0,
        "exact steps depart by 0"
    );
    assert_eq!(
        banding_departure(&[0.0, -1.0, -2.0], -1.0),
        0.0,
        "a negative step departs by 0"
    );
    assert_eq!(
        banding_departure(&[0.0, 1.5, 2.5], 1.0),
        0.5,
        "the first delta's departure is the largest"
    );
    assert_eq!(
        banding_departure(&[0.0, -1.5, -2.5], -1.0),
        0.5,
        "a departure is a fraction of the step's size"
    );
    assert_eq!(
        banding_departure(&[0.0, 0.0], 1.0),
        1.0,
        "a zero delta departs by the whole step"
    );
    let at = [0.0, 1.0, 2.0 + bound];
    assert_eq!(banding_departure(&at, 1.0), bound);
    assert!(
        !banded(&at, 1.0),
        "a departure equal to the bound is smooth"
    );
    let over = [0.0, 1.0, 2.0 + 2.0 * bound];
    assert!(banded(&over, 1.0), "a departure over the bound is banded");
}

#[test]
fn uv_preset_reconstruction_criterion_boundary() {
    check_criterion(BANDING_BOUND);
}

negative_control!(
    uv_preset_reconstruction_criterion_boundary,
    "a test bound twice the criterion's puts the equal case over it",
    expected = "equal to the bound is smooth",
    check_criterion(2.0 * BANDING_BOUND)
);

// ── REQ-SYS-080: the export's orientation ─────────────────────────────────────────────────────────────────────────

/// The coordinate view over the flat grid, into an 8-bit target.
fn coordinate_view_rgba8(h: &GpuHarness) -> (Synthetic, Image) {
    let set = flat_grid();
    let image = draw_preset(
        h,
        &set,
        &coordinate(CoordinateMode::Uv),
        wgpu::TextureFormat::Rgba8Unorm,
    );
    (set, image)
}

/// The PNG `bytes` decoded: width, height and RGBA rows, top first, as stored.
fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("the export is a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("a sized image")];
    let info = reader.next_frame(&mut buf).expect("one frame");
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight),
        "the export is 8-bit RGBA"
    );
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// The exported PNG's corners: the top-left pixel draws UV (0, 1) and the bottom-left (0, 0), the top-right (1, 1)
/// and the bottom-right (1, 0), each to within the half-sample its tile's sample sits from the corner, plus an 8-bit
/// step; and every pixel is the readback's, row for row.
fn check_export(png_bytes: &[u8], image: &Image, sample: f64) {
    let (w, hgt, rgba) = decode(png_bytes);
    assert_eq!((w, hgt), (image.width, image.height), "the export's size");
    let px = |x: u32, y: u32| {
        let at = 4 * (y as usize * w as usize + x as usize);
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    };
    let near = sample / 2.0 + 1.0 / 255.0;
    for (name, x, y, want) in [
        ("top-left", 0, 0, [0.0, 1.0]),
        ("bottom-left", 0, hgt - 1, [0.0, 0.0]),
        ("top-right", w - 1, 0, [1.0, 1.0]),
        ("bottom-right", w - 1, hgt - 1, [1.0, 0.0]),
    ] {
        let p = px(x, y);
        let uv = [f64::from(p[0]) / 255.0, f64::from(p[1]) / 255.0];
        assert!(
            (uv[0] - want[0]).abs() <= near && (uv[1] - want[1]).abs() <= near && p[2] == 0,
            "the exported PNG's {name} pixel draws UV {uv:?}, not {want:?}"
        );
    }
    assert_eq!(
        rgba, image.bytes,
        "the export's rows are not the readback's, in order"
    );
}

#[test]
fn export_orientation_top_left_is_uv_0_1() {
    let (set, image) = coordinate_view_rgba8(&gpu());
    let mut out = Vec::new();
    export::write_png(&image, &mut out).unwrap_or_else(|e| panic!("{e}"));
    let g = set.grid();
    check_export(&out, &image, 1.0 / f64::from(g.quads[0] * g.n));
    assert_eq!(
        export::png_rows(&image).count(),
        image.height as usize,
        "the seam gives one row per readback row"
    );
}

negative_control!(
    export_orientation_top_left_is_uv_0_1,
    "a row-reversed export fails",
    expected = "top-left pixel draws UV",
    {
        let (set, image) = coordinate_view_rgba8(&gpu());
        let row = image.width as usize * 4;
        let reversed = Image {
            bytes: image.bytes.chunks(row).rev().flatten().copied().collect(),
            ..image.clone()
        };
        let mut out = Vec::new();
        export::write_png(&reversed, &mut out).unwrap_or_else(|e| panic!("{e}"));
        let g = set.grid();
        check_export(&out, &image, 1.0 / f64::from(g.quads[0] * g.n));
    }
);

/// The export refuses an image it cannot write as 8-bit RGBA: another format, no texel, or bytes that are not
/// `width × height` texels, one short or one over; and writes one of exactly that size, in either RGBA8 format.
fn check_export_refusals(write: fn(&Image) -> Result<Vec<u8>, String>) {
    let image = |format, width, height, len| Image {
        width,
        height,
        format,
        bytes: vec![7; len],
    };
    let rgba = wgpu::TextureFormat::Rgba8Unorm;
    for (what, bad) in [
        (
            "a float target",
            image(wgpu::TextureFormat::Rgba32Float, 2, 2, 64),
        ),
        (
            "a BGRA target",
            image(wgpu::TextureFormat::Bgra8Unorm, 2, 2, 16),
        ),
        ("no texel", image(rgba, 0, 0, 0)),
        ("a byte short", image(rgba, 2, 2, 15)),
        ("a byte over", image(rgba, 2, 2, 17)),
    ] {
        assert!(write(&bad).is_err(), "the export wrote {what}");
    }
    for format in [rgba, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let good = image(format, 2, 3, 24);
        let png = write(&good).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        assert_eq!(decode(&png).2, good.bytes, "{format:?} round trip");
    }
}

fn write_png(image: &Image) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    export::write_png(image, &mut out).map(|()| out)
}

#[test]
fn export_orientation_refuses_what_it_cannot_write() {
    check_export_refusals(write_png);
}

negative_control!(
    export_orientation_refuses_what_it_cannot_write,
    "an export that writes anything fails",
    expected = "the export wrote",
    check_export_refusals(|_| Ok(Vec::new()))
);

mod coord_frames {
    use render::assemble::{assemble, Tier};
    use render::bind::{self, Context};
    use render::coords::{self, banded, banding_departure, BANDING_BOUND};
    use render::export;
    use render::headless::{self, Draw, Image, Target};
    use render::raster::Grid;
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::presets::{self, CoordinateMode};
    use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};
    use validation::synthetic::Synthetic;

    const F32: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

    /// Four f32 ulps at 1: f32's rounding of a UV in [0, 1], with the fragment stage's fast-math division (the requirement; MSL's
    /// fast-math division is within 2.5 ulp). One pixel row of the largest target here is 1/300 of v.
    const UV_TOL: f64 = 4.0 * f32::EPSILON as f64;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// The pixel `(x, y)`'s centre, `y` from the top, as UV by the convention: u = (x + ½)/W, v = 1 − (y + ½)/H.
    fn uv_by_convention(x: u32, y: u32, w: u32, h: u32) -> [f64; 2] {
        [
            (f64::from(x) + 0.5) / f64::from(w),
            1.0 - (f64::from(y) + 0.5) / f64::from(h),
        ]
    }

    /// The same pixel's centre read Y-down, the flip skipped: the wrong-count picture.
    #[cfg(feature = "controls")]
    fn uv_unflipped(x: u32, y: u32, w: u32, h: u32) -> [f64; 2] {
        [
            (f64::from(x) + 0.5) / f64::from(w),
            (f64::from(y) + 0.5) / f64::from(h),
        ]
    }

    fn rgb(image: &Image, x: u32, y: u32) -> [f64; 3] {
        let t = image.texel(x, y);
        [0, 1, 2].map(|k| {
            f64::from(f32::from_le_bytes([
                t[4 * k],
                t[4 * k + 1],
                t[4 * k + 2],
                t[4 * k + 3],
            ]))
        })
    }

    // ── the one flip, from first principles ─────────────────────────────────────────────────────────────

    /// A fragment writing `coords.wgsl`'s `frag_uv(frag_coord.xy, (W, H))` into R and G.
    fn frag_uv_probe(h: &GpuHarness, width: u32, height: u32) -> Image {
        let module = format!(
            "{}\n@fragment\nfn qa_probe(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {{\n    \
             return vec4<f32>(frag_uv(pos.xy, vec2<f32>({width}.0, {height}.0)), 0.0, 1.0);\n}}\n",
            coords::WGSL
        );
        headless::render(
            h.device(),
            h.queue(),
            &Draw {
                module: &module,
                entry: "qa_probe",
                layouts: &[],
                groups: &[],
            },
            Target {
                width,
                height,
                format: F32,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Every pixel of `image` draws `want(x, y, W, H)` in R and G to f32's rounding.
    fn check_uv_image(image: &Image, want: fn(u32, u32, u32, u32) -> [f64; 2], what: &str) {
        let (w, h) = (image.width, image.height);
        for y in 0..h {
            for x in 0..w {
                let got = rgb(image, x, y);
                let want = want(x, y, w, h);
                assert!(
                    (got[0] - want[0]).abs() <= UV_TOL && (got[1] - want[1]).abs() <= UV_TOL,
                    "{what}: pixel ({x}, {y}) of {w} × {h} draws UV {:?}, not v = 1 − frag_coord.y/H's {want:?}",
                    [got[0], got[1]]
                );
            }
        }
    }

    fn check_wgsl_flip(want: fn(u32, u32, u32, u32) -> [f64; 2]) {
        let h = gpu();
        for (w, hgt) in [(7, 13), (1, 300), (64, 64), (5, 2)] {
            check_uv_image(&frag_uv_probe(&h, w, hgt), want, "coords.wgsl's frag_uv");
        }
    }

    #[test]
    fn wgsl_flip_is_one_minus_frag_y_over_h() {
        check_wgsl_flip(uv_by_convention);
    }

    negative_control!(
        wgsl_flip_is_one_minus_frag_y_over_h,
        "the flip skipped, v read Y-down, is not the render's",
        expected = "not v = 1 − frag_coord.y/H's",
        check_wgsl_flip(uv_unflipped)
    );

    /// The Rust twin, on pixel centres and on events, is the same flip: `frag_uv` is (x/W, 1 − y/H), `flip_y` is its own
    /// inverse, and the CPU raster puts framebuffer row `y` at Y-up row `H − 1 − y`, so the top row is in the top quad
    /// row and the bottom row in quad row 0.
    fn check_rust_twin(frag_uv: fn([f64; 2], [f64; 2]) -> [f64; 2]) {
        for (w, h) in [(7u32, 13u32), (1, 300), (64, 64)] {
            for y in 0..h {
                for x in 0..w {
                    let got = frag_uv(
                        [f64::from(x) + 0.5, f64::from(y) + 0.5],
                        [f64::from(w), f64::from(h)],
                    );
                    let want = uv_by_convention(x, y, w, h);
                    assert!(
                        (got[0] - want[0]).abs() <= 1e-15 && (got[1] - want[1]).abs() <= 1e-15,
                        "the Rust twin at pixel ({x}, {y}) of {w} × {h} gives {got:?}, not the convention's {want:?}"
                    );
                }
            }
            for y in 0..=h {
                assert_eq!(coords::flip_y(coords::flip_y(y, h), h), y, "flip_y twice");
            }
        }
        let grid = Grid::new([3, 2], 2, 0, 3).expect("grid");
        let (w, h) = grid.target();
        for y in 0..h {
            for x in 0..w {
                let up = (h - 1 - y) / grid.tile_px;
                let cell = grid.cell(x, y);
                assert_eq!(
                    [cell.quad_xy[1], cell.tile_xy[1]],
                    [up / grid.n, up % grid.n],
                    "the CPU raster puts framebuffer row {y} at the wrong Y-up row"
                );
            }
        }
    }

    #[test]
    fn rust_twin_is_the_same_flip() {
        check_rust_twin(coords::frag_uv);
    }

    negative_control!(
        rust_twin_is_the_same_flip,
        "a twin that does not flip fails",
        expected = "not the convention's",
        check_rust_twin(|f, d| [f[0] / d[0], f[1] / d[1]])
    );

    // ── The harness ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn context(grid: Grid) -> Context {
        Context {
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            z: [0.0; 8],
            grid,
            chart_id: 0,
            time: 0.0,
            ensemble_spread: 0.0,
            out_of_chart: false,
            valid_sample_count: grid.n * grid.n,
            delta_sync: 0.125,
        }
    }

    fn draw(
        h: &GpuHarness,
        set: &Synthetic,
        graph: &StainGraph,
        format: wgpu::TextureFormat,
    ) -> Image {
        let stain = graph.lower().unwrap_or_else(|e| panic!("{e}"));
        let fragment = assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        let module = bind::preset_module(&fragment.source);
        let ctx = context(set.grid());
        let bytes = set.bytes();
        let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
        let (width, height) = ctx.grid.target();
        headless::render(
            h.device(),
            h.queue(),
            &Draw {
                module: &module,
                entry: bind::PRESET_ENTRY,
                layouts: &bound.layout_refs(),
                groups: &bound.group_refs(),
            },
            Target {
                width,
                height,
                format,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn preset(g: Result<StainGraph, validation::stain::GraphError>) -> StainGraph {
        g.unwrap_or_else(|e| panic!("{e}"))
    }

    fn set(quads: [u32; 2], n: u32, tile_px: u32, depth: u32, origin: [u64; 2]) -> Synthetic {
        Synthetic::flat_at(
            Grid::new(quads, n, 0, tile_px).expect("grid"),
            depth,
            origin,
        )
    }

    // ── the requirement through the raster: uv_screen draws the post-flip UV ─────────────────────────────────────────────

    fn check_uv_screen(want: fn(u32, u32, u32, u32) -> [f64; 2]) {
        let s = set([3, 2], 2, 3, 4, [1, 2]);
        let image = draw(&gpu(), &s, &preset(presets::uv_screen()), F32);
        check_uv_image(&image, want, "uv_screen");
        for y in 0..image.height {
            for x in 0..image.width {
                assert_eq!(rgb(&image, x, y)[2], 0.0, "uv_screen's B at ({x}, {y})");
            }
        }
    }

    #[test]
    fn uv_screen_draws_the_post_flip_uv() {
        check_uv_screen(uv_by_convention);
    }

    negative_control!(
        uv_screen_draws_the_post_flip_uv,
        "the raster's UV read Y-down fails",
        expected = "not v = 1 − frag_coord.y/H's",
        check_uv_screen(uv_unflipped)
    );

    // ── the reconstruction, c and h from first principles ──────────────────────────────────────────────

    /// deep_zoom §1: the depth-ℓ cell `(column, row)` has centre `(cell + ½)·2^−ℓ` and half-width `2^−(ℓ+1)`.
    fn frame(depth: u32, cell: [u64; 2]) -> ([f64; 2], f64) {
        let h = 0.5f64.powi(depth as i32 + 1);
        (cell.map(|k| (2.0 * k as f64 + 1.0) * h), h)
    }

    /// t = (i + ½)/N (deep_zoom §1).
    fn t(i: u32, n: u32) -> f64 {
        (f64::from(i) + 0.5) / f64::from(n)
    }

    /// The pixel of sample `(i, j)` of grid quad `(qi, qj)`, one-pixel tiles: column `qi·N + i`, Y-up row `qj·N + j`,
    /// framebuffer row `H − 1 −` that.
    fn pixel(g: &Grid, q: [u32; 2], s: [u32; 2]) -> (u32, u32) {
        let (_, h) = g.target();
        (q[0] * g.n + s[0], h - 1 - (q[1] * g.n + s[1]))
    }

    /// The f32 ulp of `x`.
    fn ulp(x: f64) -> f64 {
        let x = (x as f32).abs();
        f64::from(f32::from_bits(x.to_bits() + 1) - x)
    }

    /// Each sample of `image`, the coordinate view over `s` (depth `depth`, cells from `origin`), draws
    /// c + h·(2t − 1) with `t_of` its t, to two f32 ulps (c's rounding and the sum's), and each row's u and each column's
    /// v pass the banding criterion. Returns the largest departure seen.
    fn check_reconstruction(
        s: &Synthetic,
        depth: u32,
        origin: [u64; 2],
        image: &Image,
        t_of: fn(u32, u32) -> f64,
    ) -> f64 {
        let g = s.grid();
        let n = g.n;
        let mut worst: f64 = 0.0;
        for qj in 0..g.quads[1] {
            for qi in 0..g.quads[0] {
                let (c, h) = frame(
                    depth,
                    [origin[0] + u64::from(qi), origin[1] + u64::from(qj)],
                );
                let f = s.quad_frame(qj * g.quads[0] + qi);
                assert_eq!(
                    (f.c, f.h),
                    (c, [h, h]),
                    "the harness's frame of quad ({qi}, {qj}) is not deep_zoom §1's"
                );
                let at = |i: u32, j: u32| {
                    let (x, y) = pixel(&g, [qi, qj], [i, j]);
                    rgb(image, x, y)
                };
                for j in 0..n {
                    for i in 0..n {
                        let want = [
                            c[0] + h * (2.0 * t_of(i, n) - 1.0),
                            c[1] + h * (2.0 * t_of(j, n) - 1.0),
                        ];
                        let got = at(i, j);
                        for k in 0..2 {
                            assert!(
                                (got[k] - want[k]).abs() <= 2.0 * ulp(want[k]),
                                "quad ({qi}, {qj}) sample ({i}, {j}): the view draws {:?}, not c + h·(2t − 1) = {want:?}",
                                [got[0], got[1]]
                            );
                        }
                        assert_eq!(got[2], 0.0, "B at quad ({qi}, {qj}) sample ({i}, {j})");
                    }
                }
                let step = 2.0 * h / f64::from(n);
                for k in 0..n {
                    let row: Vec<f64> = (0..n).map(|i| at(i, k)[0]).collect();
                    let col: Vec<f64> = (0..n).map(|j| at(k, j)[1]).collect();
                    for run in [row, col] {
                        let d = banding_departure(&run, step);
                        worst = worst.max(d);
                        assert!(
                            !banded(&run, step),
                            "quad ({qi}, {qj}): {run:?} departs from the step {step:e} by {d:e}: banded"
                        );
                    }
                }
            }
        }
        worst
    }

    /// The fixtures: M1's flat grid tiling the slice (4 × 4 quads at depth 2, 8 × 8 samples) and an offset 3 × 2 block at
    /// depth 9.
    fn reconstruction_fixtures() -> [([u32; 2], u32, u32, [u64; 2]); 2] {
        [([4, 4], 8, 2, [0, 0]), ([3, 2], 4, 9, [301, 77])]
    }

    fn run_reconstruction(t_of: fn(u32, u32) -> f64) {
        let h = gpu();
        let view = preset(presets::coordinate_view(CoordinateMode::Uv));
        for (quads, n, depth, origin) in reconstruction_fixtures() {
            let s = set(quads, n, 1, depth, origin);
            let image = draw(&h, &s, &view, F32);
            let worst = check_reconstruction(&s, depth, origin, &image, t_of);
            println!(
                "qa: {quads:?} quads, N = {n}, depth {depth}: largest adjacent-delta departure {worst:e} of 2h/N (bound {BANDING_BOUND})"
            );
        }
    }

    #[test]
    fn uv_preset_reconstruction_from_first_principles() {
        run_reconstruction(t);
    }

    negative_control!(
        uv_preset_reconstruction_from_first_principles,
        "t taken Y-down within the quad, the mirrored decode, fails",
        expected = "not c + h·(2t − 1)",
        run_reconstruction(|i, n| 1.0 - t(i, n))
    );

    // ── the negative fixture and the bound's evidence ──────────────────────────────────────────────────

    /// The global form u_min + (u_max − u_min)·t of deep_zoom §1's "Problem", in f32 on the CPU (IEEE, correctly
    /// rounded), along one row of a depth-`depth` quad whose centre is the cell nearest `at`.
    fn global_form_row(depth: u32, at: f64, n: u32) -> (Vec<f64>, f64) {
        let cell = (at * (1u64 << depth) as f64) as u64;
        let (c, h) = frame(depth, [cell, cell]);
        let (c32, h32) = (c[0] as f32, h as f32);
        let (lo, hi) = (c32 - h32, c32 + h32);
        let row = (0..n)
            .map(|i| f64::from(lo + (hi - lo) * t(i, n) as f32))
            .collect();
        (row, 2.0 * h / f64::from(n))
    }

    /// Over depths 0 to 30, at a centre in [0.5, 1) (f32's ulp 2^−24 there): the global form is smooth by the criterion
    /// while its step 2h/N ≥ 2^−(ℓ+3) spans at least 48 ulps (each value within 1.5 ulp, so a delta within 3, 3/48 = the
    /// bound): ℓ ≤ 15; and banded once the step 2h/N ≤ 2^−(ℓ+2) is under half an ulp, when adjacent samples round to one
    /// value (departure 1): ℓ ≥ 23. Both edges follow from f32's mantissa and the bound, not from the run.
    ///
    /// N = 8 and the harness's dyadic frames make every value exact until the step falls under an ulp, so the departure
    /// there is 0 or at least 1 and any bound in (0, 1) reads it alike; N = 6, whose t = (i + ½)/6 rounds, gives the
    /// departures between, where the bound's value decides. Both run over the same edges.
    fn check_sweep(banded: fn(&[f64], f64) -> bool) {
        for (depth, n) in (0..=30).flat_map(|d| [(d, 8), (d, 6)]) {
            let (row, step) = global_form_row(depth, 0.6, n);
            let d = banding_departure(&row, step);
            println!(
                "qa: global form in f32, depth {depth:2}, N = {n}, c ≈ 0.6: departure {d:e} of 2h/N"
            );
            if depth <= 15 {
                assert!(!banded(&row, step), "the global form at depth {depth} is banded ({d:e}), though its step spans ≥ 48 ulps");
            }
            if depth >= 23 {
                assert!(
                    banded(&row, step),
                    "the global form at depth {depth} departs by {d:e}: not banded"
                );
            }
        }
    }

    #[test]
    fn uv_preset_reconstruction_global_form_depth_sweep() {
        check_sweep(banded);
    }

    negative_control!(
        uv_preset_reconstruction_global_form_depth_sweep,
        "a criterion that never bands misses the deep global form",
        expected = "not banded",
        check_sweep(|_, _| false)
    );

    /// The global form as a stain through the preset harness: lo + (hi − lo)·t with lo = c − h, hi = c + h, in R and G.
    fn global_form() -> StainGraph {
        let mut g = StainGraph::new();
        let s = g
            .add(
                NodeKind::Source,
                Occupant::Custom(
                    "fn source(ctx: Ctx) -> Field {\n    let lo = ctx.quad.centre - ctx.quad.half_width;\n    \
                     let span = (ctx.quad.centre + ctx.quad.half_width) - lo;\n    \
                     return Field(lo + span * ctx.quad.uv, 0.0, 0.0);\n}\n"
                        .into(),
                ),
            )
            .expect("source");
        let c = g
            .add(
                NodeKind::Map,
                Occupant::Custom(
                    "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].xy, 0.0); }\n"
                        .into(),
                ),
            )
            .expect("colour");
        g.connect(s, c, 0).expect("source → colour");
        g.connect(c, NodeId(0), 0).expect("colour → combiner");
        g
    }

    /// On the GPU, at a depth-26 quad near 0.71 (another fixture than the sweep's): every row of the global form, R, and
    /// every column, G, is banded by the criterion.
    fn check_gpu_global_form(depth: u32) {
        let origin = (0.71 * (1u64 << depth) as f64) as u64;
        let s = set([1, 1], 8, 1, depth, [origin, origin]);
        let image = draw(&gpu(), &s, &global_form(), F32);
        let g = s.grid();
        let (_, h) = frame(depth, [origin, origin]);
        let step = 2.0 * h / f64::from(g.n);
        for k in 0..g.n {
            let row: Vec<f64> = (0..g.n)
                .map(|i| {
                    let (x, y) = pixel(&g, [0, 0], [i, k]);
                    rgb(&image, x, y)[0]
                })
                .collect();
            let col: Vec<f64> = (0..g.n)
                .map(|j| {
                    let (x, y) = pixel(&g, [0, 0], [k, j]);
                    rgb(&image, x, y)[1]
                })
                .collect();
            for run in [row, col] {
                let d = banding_departure(&run, step);
                assert!(
                    banded(&run, step),
                    "depth {depth}: the global form's {run:?} departs by {d:e}: not banded"
                );
            }
        }
    }

    #[test]
    fn uv_preset_reconstruction_global_form_bands_on_the_gpu() {
        check_gpu_global_form(26);
    }

    negative_control!(
        uv_preset_reconstruction_global_form_bands_on_the_gpu,
        "the same form on a shallow quad does not band",
        expected = "not banded",
        check_gpu_global_form(3)
    );

    // ── the δ mode ─────────────────────────────────────────────────────────────────────────────────────

    /// On 2 × 3 quads at depth 40 (δ ≈ 1e−12, so only the normalisation by h = 2^−41 brings it to [−1, 1]), each sample
    /// draws (δ_u/h + 1)/2 in R and (δ_v/h + 1)/2 in G, δ = h·(2t − 1) with t = `t_of`, and B = 0; and the δ mode agrees with
    /// `uv_quad` pixel for pixel ('s note: in exact arithmetic it draws t).
    fn check_delta(t_of: fn(u32, u32) -> f64) {
        let h = gpu();
        let depth = 40;
        let s = set([2, 3], 4, 1, depth, [12_345, 678]);
        let delta = draw(
            &h,
            &s,
            &preset(presets::coordinate_view(CoordinateMode::Delta)),
            F32,
        );
        let quad = draw(&h, &s, &preset(presets::uv_quad()), F32);
        let g = s.grid();
        let (_, hw) = frame(depth, [0, 0]);
        for qj in 0..g.quads[1] {
            for qi in 0..g.quads[0] {
                for j in 0..g.n {
                    for i in 0..g.n {
                        let d = [
                            hw * (2.0 * t_of(i, g.n) - 1.0),
                            hw * (2.0 * t_of(j, g.n) - 1.0),
                        ];
                        let want = d.map(|x| (x / hw + 1.0) / 2.0);
                        let (x, y) = pixel(&g, [qi, qj], [i, j]);
                        let got = rgb(&delta, x, y);
                        assert!(
                            (got[0] - want[0]).abs() <= UV_TOL && (got[1] - want[1]).abs() <= UV_TOL && got[2] == 0.0,
                            "quad ({qi}, {qj}) sample ({i}, {j}): the δ mode draws {got:?}, not ((δ/h + 1)/2, B = 0) = {want:?}"
                        );
                        let q = rgb(&quad, x, y);
                        assert!(
                            (got[0] - q[0]).abs() <= UV_TOL && (got[1] - q[1]).abs() <= UV_TOL,
                            "quad ({qi}, {qj}) sample ({i}, {j}): the δ mode {got:?} and uv_quad {q:?} disagree"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn delta_mode_draws_the_normalised_offset() {
        check_delta(t);
    }

    negative_control!(
        delta_mode_draws_the_normalised_offset,
        "δ taken Y-down within the quad fails",
        expected = "not ((δ/h + 1)/2, B = 0)",
        check_delta(|i, n| 1.0 - t(i, n))
    );

    // ── the coordinate view's two modes ────────────────────────────────────────────────────────────────

    /// Over M1's flat grid tiling the slice (4 × 4 quads, N = 4, 2-px tiles): `mode`'s green, read up a column, either
    /// rises at every sample row across the whole target (`continuous`, the UV mode: v is the slice's), or restarts at
    /// each quad's bottom edge, its top sample above its bottom one (the δ mode: v is the quad's). Red likewise along a
    /// row. Returns nothing; panics with the first disagreement.
    fn check_modes(mode: CoordinateMode, continuous: bool) {
        let s = set([4, 4], 4, 2, 2, [0, 0]);
        let image = draw(&gpu(), &s, &preset(presets::coordinate_view(mode)), F32);
        let g = s.grid();
        let (w, h) = g.target();
        let t_px = g.tile_px;
        let x = w / 2 + 1;
        // Sample rows from the bottom: Y-up sample row r is framebuffer row H − 1 − r·tile_px.
        let rows = h / t_px;
        for r in 1..rows {
            let below = rgb(&image, x, h - 1 - (r - 1) * t_px)[1];
            let above = rgb(&image, x, h - 1 - r * t_px)[1];
            let quad_edge = r % g.n == 0;
            let rises = above > below;
            let want = continuous || !quad_edge;
            assert_eq!(
                rises,
                want,
                "{mode:?}: green from sample row {} ({below}) to {r} ({above}) {} a quad edge",
                r - 1,
                if quad_edge { "across" } else { "inside" }
            );
        }
        let y = h / 2 + 1;
        for c in 1..(w / t_px) {
            let left = rgb(&image, (c - 1) * t_px, y)[0];
            let right = rgb(&image, c * t_px, y)[0];
            assert_eq!(
                right > left,
                continuous || c % g.n != 0,
                "{mode:?}: red from column {} to {c}",
                c - 1
            );
        }
        let top_left = rgb(&image, 0, 0);
        assert!(
            top_left[1] > 0.9 && top_left[0] < 0.1,
            "{mode:?}: the top-left pixel draws {top_left:?}, not high green and low red"
        );
    }

    #[test]
    fn coordinate_view_two_modes() {
        check_modes(CoordinateMode::Uv, true);
        check_modes(CoordinateMode::Delta, false);
    }

    negative_control!(
        coordinate_view_two_modes,
        "the δ mode held to the UV mode's continuous gradient fails at a quad edge",
        expected = "across a quad edge",
        check_modes(CoordinateMode::Delta, true)
    );

    // ── the export ──────────────────────────────────────────────────────────────────────────────────────

    fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .expect("a PNG");
        let mut buf = vec![0; reader.output_buffer_size().expect("sized")];
        let info = reader.next_frame(&mut buf).expect("a frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    /// An export: the image to PNG bytes.
    type Export = fn(&Image) -> Vec<u8>;

    fn the_export(image: &Image) -> Vec<u8> {
        let mut out = Vec::new();
        export::write_png(image, &mut out).unwrap_or_else(|e| panic!("{e}"));
        out
    }

    /// A compensating flip at export: the readback's rows reversed, then written.
    #[cfg(feature = "controls")]
    fn a_reversing_export(image: &Image) -> Vec<u8> {
        let row = image.width as usize * 4;
        the_export(&Image {
            bytes: image.bytes.chunks(row).rev().flatten().copied().collect(),
            ..image.clone()
        })
    }

    /// A hand-filled readback, row k's every byte k (rows from the top): the PNG's row k is row k.
    fn check_rows_unreversed(export: Export) {
        let (w, h) = (3u32, 9u32);
        let image = Image {
            width: w,
            height: h,
            format: wgpu::TextureFormat::Rgba8Unorm,
            bytes: (0..h).flat_map(|k| vec![k as u8; 4 * w as usize]).collect(),
        };
        let (pw, ph, rgba) = decode(&export(&image));
        assert_eq!((pw, ph), (w, h));
        for (k, row) in rgba.chunks(4 * w as usize).enumerate() {
            assert!(
                row.iter().all(|&b| b == k as u8),
                "the PNG's row {k} is {row:?}: rows reversed"
            );
        }
    }

    #[test]
    fn export_orientation_rows_unreversed() {
        check_rows_unreversed(the_export);
    }

    negative_control!(
        export_orientation_rows_unreversed,
        "a compensating flip at export reverses the rows",
        expected = "rows reversed",
        check_rows_unreversed(a_reversing_export)
    );

    /// The coordinate view over the flat grid tiling the slice, exported: the PNG's top-left pixel is UV (0, 1) and its
    /// bottom-left (0, 0) (to half a sample spacing, where the corner sample sits, plus half an 8-bit level); green never
    /// rises down any column and red never falls along any row; B = 0.
    fn check_exported_view(export: Export) {
        let s = set([4, 4], 4, 2, 2, [0, 0]);
        let image = draw(
            &gpu(),
            &s,
            &preset(presets::coordinate_view(CoordinateMode::Uv)),
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let (w, h, rgba) = decode(&export(&image));
        let px = |x: u32, y: u32| {
            let at = 4 * (y * w + x) as usize;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        let half_sample = 0.5 / f64::from(s.grid().quads[0] * s.grid().n);
        let near = half_sample + 0.5 / 255.0;
        for (name, x, y, want) in [
            ("top-left", 0, 0, [0.0, 1.0]),
            ("bottom-left", 0, h - 1, [0.0, 0.0]),
        ] {
            let p = px(x, y);
            let uv = [f64::from(p[0]) / 255.0, f64::from(p[1]) / 255.0];
            assert!(
                (uv[0] - want[0]).abs() <= near && (uv[1] - want[1]).abs() <= near && p[2] == 0,
                "the exported {name} pixel is UV {uv:?}, not {want:?}"
            );
        }
        for x in 0..w {
            for y in 1..h {
                assert!(
                    px(x, y)[1] <= px(x, y - 1)[1],
                    "green rises down column {x} at row {y} of the export"
                );
            }
        }
        for y in 0..h {
            for x in 1..w {
                assert!(
                    px(x, y)[0] >= px(x - 1, y)[0],
                    "red falls along row {y} at column {x} of the export"
                );
            }
        }
    }

    #[test]
    fn export_orientation_of_the_coordinate_view() {
        check_exported_view(the_export);
    }

    negative_control!(
        export_orientation_of_the_coordinate_view,
        "a row-reversed export puts UV (0, 0) at the top-left",
        expected = "the exported top-left pixel is UV",
        check_exported_view(a_reversing_export)
    );
}

mod ctx_lanes {
    use render::assemble::{assemble, Tier};
    use render::bind::{self, Context};
    use render::headless::{self, Draw, Image, Target};
    use render::raster::Grid;
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};
    use validation::synthetic::Synthetic;

    const F32: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

    /// Four f32 ulps at 1, as the earlier tests allow a UV.
    const UV_TOL: f64 = 4.0 * f32::EPSILON as f64;

    const DEPTH: u32 = 9;
    const ORIGIN: [u64; 2] = [301, 77];

    fn context(grid: Grid) -> Context {
        Context {
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            z: [0.0; 8],
            grid,
            chart_id: 0,
            time: 0.0,
            ensemble_spread: 0.0,
            out_of_chart: false,
            valid_sample_count: grid.n * grid.n,
            delta_sync: 0.125,
        }
    }

    fn graph(colour: &str) -> StainGraph {
        let mut g = StainGraph::new();
        let s = g
            .add(
                NodeKind::Source,
                Occupant::Custom(
                    "fn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }\n".into(),
                ),
            )
            .expect("source");
        let c = g
            .add(NodeKind::Map, Occupant::Custom(colour.into()))
            .expect("colour");
        g.connect(s, c, 0).expect("source → colour");
        g.connect(c, NodeId(0), 0).expect("colour → combiner");
        g
    }

    fn draw(h: &GpuHarness, set: &Synthetic, colour: &str) -> Image {
        let stain = graph(colour).lower().unwrap_or_else(|e| panic!("{e}"));
        let fragment = assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        let module = bind::preset_module(&fragment.source);
        let ctx = context(set.grid());
        let bytes = set.bytes();
        let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
        let (width, height) = ctx.grid.target();
        headless::render(
            h.device(),
            h.queue(),
            &Draw {
                module: &module,
                entry: bind::PRESET_ENTRY,
                layouts: &bound.layout_refs(),
                groups: &bound.group_refs(),
            },
            Target {
                width,
                height,
                format: F32,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn rgb(image: &Image, x: u32, y: u32) -> [f64; 3] {
        let t = image.texel(x, y);
        [0, 1, 2].map(|k| {
            f64::from(f32::from_le_bytes([
                t[4 * k],
                t[4 * k + 1],
                t[4 * k + 2],
                t[4 * k + 3],
            ]))
        })
    }

    fn rho_angle(s: u32) -> f32 {
        0.125 * (s + 1) as f32
    }
    fn k0(s: u32) -> f32 {
        -((s + 1) as f32)
    }
    fn v0(s: u32) -> f32 {
        0.5 * (s + 1) as f32 + 0.03125
    }

    /// deep_zoom §1: the depth-ℓ cell `(column, row)` has centre `(cell + ½)·2^−ℓ` and half-width `2^−(ℓ+1)`.
    fn frame(cell: [u64; 2]) -> ([f64; 2], f64) {
        let h = 0.5f64.powi(DEPTH as i32 + 1);
        (cell.map(|k| (2.0 * k as f64 + 1.0) * h), h)
    }

    fn ulp(x: f64) -> f64 {
        let x = (x as f32).abs();
        f64::from(f32::from_bits(x.to_bits() + 1) - x)
    }

    fn assert_near(got: f64, want: f64, tol: f64, what: &str) {
        assert!((got - want).abs() <= tol, "{what}: drawn {got}, not {want}");
    }

    /// On 2 × 2 quads of 4 × 4 one-pixel samples, each sample's descriptor stored at index `stored_at(s)`: three stains,
    /// each reading a member of `ctx.ic` beside the screen or quad lane, draw the sample's own descriptor member and the
    /// lanes' values.
    fn check_ic_with_lanes(stored_at: fn(u32) -> u32) {
        let grid = Grid::new([2, 2], 4, 0, 1).expect("grid");
        let mut set = Synthetic::flat_at(grid, DEPTH, ORIGIN);
        for s in 0..grid.sample_count() {
            let d = set.ic(stored_at(s));
            d.rho_angle = rho_angle(s);
            d.K_0 = k0(s);
            d.V_0 = v0(s);
        }
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let quad_uv = draw(
            &h,
            &set,
            "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.ic.rho_angle, ctx.quad.uv); }\n",
        );
        let quad_frame = draw(
            &h,
            &set,
            "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.ic.K_0, ctx.quad.centre.x, ctx.quad.half_width.y); }\n",
        );
        let screen = draw(
            &h,
            &set,
            "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.ic.V_0, ctx.screen.uv); }\n",
        );
        let (w, ht) = grid.target();
        for y in 0..ht {
            for x in 0..w {
                let cell = grid.cell(x, y);
                let s = cell.sample;
                let at = format!("pixel ({x}, {y}), sample {s}");

                let a = rgb(&quad_uv, x, y);
                assert_eq!(
                    a[0] as f32,
                    rho_angle(s),
                    "{at}: ctx.ic.rho_angle is not the sample's own stored descriptor"
                );
                for k in 0..2 {
                    let t = (f64::from(cell.tile_xy[k]) + 0.5) / f64::from(grid.n);
                    assert_near(
                        a[1 + k],
                        t,
                        UV_TOL,
                        &format!("{at}: ctx.quad.uv[{k}] beside ctx.ic"),
                    );
                }

                let b = rgb(&quad_frame, x, y);
                assert_eq!(
                    b[0] as f32,
                    k0(s),
                    "{at}: ctx.ic.K_0 is not the sample's own stored descriptor"
                );
                let (c, hw) = frame([
                    ORIGIN[0] + u64::from(cell.quad_xy[0]),
                    ORIGIN[1] + u64::from(cell.quad_xy[1]),
                ]);
                assert_near(
                    b[1],
                    c[0],
                    ulp(c[0]),
                    &format!("{at}: ctx.quad.centre.x beside ctx.ic"),
                );
                assert_near(
                    b[2],
                    hw,
                    ulp(hw),
                    &format!("{at}: ctx.quad.half_width.y beside ctx.ic"),
                );

                let c3 = rgb(&screen, x, y);
                assert_eq!(
                    c3[0] as f32,
                    v0(s),
                    "{at}: ctx.ic.V_0 is not the sample's own stored descriptor"
                );
                let uv = [
                    (f64::from(x) + 0.5) / f64::from(w),
                    1.0 - (f64::from(y) + 0.5) / f64::from(ht),
                ];
                for k in 0..2 {
                    assert_near(
                        c3[1 + k],
                        uv[k],
                        UV_TOL,
                        &format!("{at}: ctx.screen.uv[{k}] beside ctx.ic"),
                    );
                }
            }
        }
    }

    #[test]
    fn ctx_ic_and_screen_quad_lanes_in_one_module() {
        check_ic_with_lanes(|s| s);
    }

    negative_control!(
        ctx_ic_and_screen_quad_lanes_in_one_module,
        "descriptors stored in another sample order are not each sample's own",
        expected = "is not the sample's own stored descriptor",
        check_ic_with_lanes(|s| s ^ 1)
    );
}
