//! `ctx.chart.slice_uv` is the sample's position in the slice plane (R-394; REQ-COL-063; colour_composition §3):
//! `c + h·(2·ctx.quad.uv − 1)` from its quad's centre and half-width, deep_zoom §1's `u = c + h·(2t − 1)`, stable under
//! in-plane pan and zoom (R-97), never a screen or view position. Drawn through the module harness over flat sets at
//! depth 5 from the slice's cell (7, 2), on a 3 × 2 grid, whose columns and rows differ and whose quads are not the
//! slice's tiling from 0: the one place the grid-tiling reading R-394 did not choose differs from the slice plane's.
//! - `chart_slice_uv_reads_the_quad_frame_on_an_offset_grid`: the quad in column `i`, row `j` reads
//!   `((7 + i + ½)/32, (2 + j + ½)/32)` at its centre, `c ± h` at its corners, Y-up, and `c + h·(2·quad.uv − 1)` at
//!   each of its pixels;
//! - `chart_slice_uv_is_stable_under_pan_and_zoom`: the same quad inside a panned grid and a zoomed-out grid reads the
//!   same `slice_uv`, bit for bit;
//! - `chart_slice_uv_child_and_parent_share_their_point`: the depth-6 child at cell (15, 5) at `quad.uv` (0, 0) and
//!   its depth-5 parent at cell (7, 2) at `quad.uv` (½, ½) read the same `slice_uv`, (15/64, 5/64), bit for bit.
//!
//! The lane is read at the pixel (`l.chart.slice_uv`) and, for the centre and corners, which no pixel centre reaches,
//! through the harness's own `lanes(rc, r)` on a raster whose quad is the pixel's and whose `quad_uv` is the probe:
//! the same fill expression, at another `quad.uv`. Every value is dyadic, so exact in f32.
//!
//! The negative controls (R-176) put the two lanes REQ-COL-063 names in its place: the grid tiling TASK-M1-06 filled,
//! `(quad_xy + quad.uv) / quads`, and the slice-plane formula with the grid's columns and rows swapped in the index of
//! its quad's frame.

use std::collections::HashMap;

use engine::synthetic::Synthetic;
use render::bind::{self, Context, ViewOutput};
use render::headless::{self, Draw, Image, Target};
use render::raster::Grid;
use validation::gpu::GpuHarness;
use validation::negative_control;

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn context(grid: Grid) -> Context {
    Context {
        dt_macro: 0.015625,
        delta_0: 1e-6,
        n_renorm: 8,
        horizon_steps: 4096,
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

/// Samples per quad axis, each a one-pixel tile: the pixels read `quad.uv` = (k + ½)/4, dyadic.
const N: u32 = 4;

/// The lane's fill drawn: the harness's own, or, under `controls`, one of the negative controls' two wrong ones.
#[derive(Clone, Copy, Debug)]
enum Lane {
    /// `l.chart.slice_uv`, and the harness's `lanes(rc, r)` at a probe `quad.uv`.
    Harness,
    /// TASK-M1-06's grid tiling, `(vec2<f32>(quad_xy) + quad_uv) / vec2<f32>(quads)`: the view reading.
    #[cfg(feature = "controls")]
    Tiling,
    /// `c + h·(2·quad_uv − 1)` from the frame of the quad whose index takes the grid's columns and rows swapped,
    /// `quad_frames[i · rows + j]`.
    #[cfg(feature = "controls")]
    Swapped,
}

impl Lane {
    /// WGSL: `lane_at(rc, l, uv)`, the lane at `quad.uv = uv` in the pixel's quad, and `lane_here(rc, l)`, the lane at
    /// the pixel.
    fn wgsl(self) -> &'static str {
        match self {
            Lane::Harness => {
                "fn lane_at(rc: RenderContext, l: Lanes, uv: vec2<f32>) -> vec2<f32> {
    var r: Raster;
    r.quad = l.quad.index;
    r.quad_uv = uv;
    return lanes(rc, r).chart.slice_uv;
}
fn lane_here(rc: RenderContext, l: Lanes) -> vec2<f32> { return l.chart.slice_uv; }
"
            }
            #[cfg(feature = "controls")]
            Lane::Tiling => {
                "fn lane_at(rc: RenderContext, l: Lanes, uv: vec2<f32>) -> vec2<f32> {
    let q = ctx_uniforms.quads;
    let quad_xy = vec2<u32>(l.quad.index % q.x, l.quad.index / q.x);
    return (vec2<f32>(quad_xy) + uv) / vec2<f32>(q);
}
fn lane_here(rc: RenderContext, l: Lanes) -> vec2<f32> { return lane_at(rc, l, l.quad.uv); }
"
            }
            #[cfg(feature = "controls")]
            Lane::Swapped => {
                "fn lane_at(rc: RenderContext, l: Lanes, uv: vec2<f32>) -> vec2<f32> {
    let q = ctx_uniforms.quads;
    let quad_xy = vec2<u32>(l.quad.index % q.x, l.quad.index / q.x);
    let f = quad_frames[quad_xy.x * q.y + quad_xy.y];
    return f.xy + f.zw * (2.0 * uv - vec2<f32>(1.0));
}
fn lane_here(rc: RenderContext, l: Lanes) -> vec2<f32> { return lane_at(rc, l, l.quad.uv); }
"
            }
        }
    }
}

/// The readings, in order: at the pixel, then at the quad's centre and its four corners, bottom-left, bottom-right,
/// top-left, top-right (Y-up).
const PROBES: [Option<[f32; 2]>; 6] = [
    None,
    Some([0.5, 0.5]),
    Some([0.0, 0.0]),
    Some([1.0, 0.0]),
    Some([0.0, 1.0]),
    Some([1.0, 1.0]),
];

fn probe_wgsl(p: Option<[f32; 2]>) -> String {
    match p {
        None => "lane_here(rc, l)".into(),
        Some([u, v]) => format!("lane_at(rc, l, vec2<f32>({u:?}, {v:?}))"),
    }
}

/// A flat set at `depth` whose grid column `i`, row `j` is the slice's cell `origin + (i, j)`.
struct Set {
    synthetic: Synthetic,
    origin: [u64; 2],
}

fn set(quads: [u32; 2], depth: u32, origin: [u64; 2]) -> Set {
    let grid = Grid::new(quads, N, 0, 1).expect("the slice_uv grid");
    Set {
        synthetic: Synthetic::flat_at(grid, depth, origin),
        origin,
    }
}

/// The offset grid: 3 × 2 quads at depth 5 from the slice's cell (7, 2).
fn offset_grid() -> Set {
    set([3, 2], 5, [7, 2])
}

/// One pixel's readings: its quad's slice cell, its tile, its `quad.uv`, and the six readings of [`PROBES`].
struct Reading {
    pixel: (u32, u32),
    cell: [u64; 2],
    tile: [u32; 2],
    quad_uv: [f32; 2],
    lane: [[f32; 2]; 6],
}

/// `lane` drawn over `set` at every pixel, at the pixel and at each probe.
fn read(h: &GpuHarness, set: &Set, lane: Lane) -> Vec<Reading> {
    let grid = set.synthetic.grid();
    let ctx = context(grid);
    let bytes = set.synthetic.bytes();
    let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
    let (width, height) = grid.target();
    let images: Vec<Image> = PROBES
        .chunks(2)
        .map(|pair| {
            let view = format!(
                "{}fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{\n    \
                 return vec4<u32>(bitcast<vec2<u32>>({}), bitcast<vec2<u32>>({}));\n}}\n",
                lane.wgsl(),
                probe_wgsl(pair[0]),
                probe_wgsl(pair[1]),
            );
            let module = bind::module(&view, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"));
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
        .collect();
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let c = grid.cell(x, y);
            let mut lane = [[0.0; 2]; 6];
            for (k, image) in images.iter().enumerate() {
                let w = image.words(x, y);
                lane[2 * k] = [f32::from_bits(w[0]), f32::from_bits(w[1])];
                lane[2 * k + 1] = [f32::from_bits(w[2]), f32::from_bits(w[3])];
            }
            out.push(Reading {
                pixel: (x, y),
                cell: [0, 1].map(|k| set.origin[k] + u64::from(c.quad_xy[k])),
                tile: c.tile_xy,
                quad_uv: c.tile_xy.map(|t| (t as f32 + 0.5) / N as f32),
                lane,
            });
        }
    }
    out
}

fn bits(v: [f32; 2]) -> [u32; 2] {
    v.map(f32::to_bits)
}

/// The slice-plane position of `quad_uv` in the depth-`depth` cell `cell`: `(cell + quad_uv) / 2^depth`, which is
/// `c + h·(2·quad_uv − 1)` with `c = (cell + ½)/2^depth` and `h = 1/2^(depth + 1)`, exact (dyadic) in f64 and f32.
fn slice_position(cell: [u64; 2], depth: u32, quad_uv: [f32; 2]) -> [f32; 2] {
    let side = (1u64 << depth) as f64;
    [0, 1].map(|k| ((cell[k] as f64 + f64::from(quad_uv[k])) / side) as f32)
}

// ── On the offset grid ──────────────────────────────────────────────────────────────────────────────────────────

/// Every pixel of the 3 × 2 grid at depth 5 from (7, 2): its quad, column `i` and row `j` (Y-up), reads
/// `((7 + i + ½)/32, (2 + j + ½)/32)` at its centre, `c ± h` (h = 1/64) at its corners and
/// `c + h·(2·quad.uv − 1)` at the pixel, bit for bit.
fn check_offset_grid(readings: &[Reading]) {
    assert_eq!(
        readings.len(),
        3 * 2 * (N * N) as usize,
        "the 3 × 2 grid's pixels"
    );
    for r in readings {
        let [i, j] = [0, 1].map(|k| r.cell[k] - [7, 2][k]);
        let centre = [(7.0 + i as f32 + 0.5) / 32.0, (2.0 + j as f32 + 0.5) / 32.0];
        let h = 1.0 / 64.0;
        let mut want = [[0.0; 2]; 6];
        want[0] = slice_position(r.cell, 5, r.quad_uv);
        for (k, p) in PROBES.iter().enumerate().skip(1) {
            let p = p.expect("a probe");
            want[k] = [0, 1].map(|a| centre[a] + h * (2.0 * p[a] - 1.0));
            assert_eq!(
                bits(want[k]),
                bits(slice_position(r.cell, 5, p)),
                "the test's centre ± h is not the cell's corner"
            );
        }
        for k in 0..6 {
            let at = PROBES[k].unwrap_or(r.quad_uv);
            assert_eq!(
                bits(r.lane[k]),
                bits(want[k]),
                "pixel {:?}, quad (column {i}, row {j}), slice cell {:?}: ctx.chart.slice_uv at quad.uv {at:?} \
                 reads {:?}, not the slice-plane position {:?}",
                r.pixel,
                r.cell,
                r.lane[k],
                want[k]
            );
        }
    }
}

#[test]
fn chart_slice_uv_reads_the_quad_frame_on_an_offset_grid() {
    check_offset_grid(&read(&gpu(), &offset_grid(), Lane::Harness));
}

negative_control!(
    chart_slice_uv_reads_the_quad_frame_on_an_offset_grid,
    "TASK-M1-06's grid tiling, (quad_xy + quad.uv) / quads, reads the view's position, not the slice plane's, on the \
     offset grid",
    expected = "not the slice-plane position",
    check_offset_grid(&read(&gpu(), &offset_grid(), Lane::Tiling))
);

// ── Under pan and zoom ──────────────────────────────────────────────────────────────────────────────────────────

/// The offset grid's quads inside a panned grid, 3 × 2 from (6, 1), sharing cells (7, 2) and (8, 2), and a zoomed-out
/// grid, 5 × 4 from (5, 0), holding all six.
fn moved_grids() -> [(&'static str, Set, usize); 2] {
    [
        ("panned", set([3, 2], 5, [6, 1]), 2),
        ("zoomed", set([5, 4], 5, [5, 0]), 6),
    ]
}

/// Each slice cell and tile the offset grid and a moved grid both draw reads the same six readings, bit for bit; the
/// moved grid shares `cells` of the offset grid's cells.
fn check_pan_and_zoom(base: &[Reading], moved: &[(&str, Vec<Reading>, usize)]) {
    let at: HashMap<([u64; 2], [u32; 2]), &Reading> =
        base.iter().map(|r| ((r.cell, r.tile), r)).collect();
    for (name, readings, cells) in moved {
        let mut shared = 0;
        for r in readings {
            let Some(b) = at.get(&(r.cell, r.tile)) else {
                continue;
            };
            shared += 1;
            for k in 0..6 {
                assert_eq!(
                    bits(r.lane[k]),
                    bits(b.lane[k]),
                    "slice cell {:?}, tile {:?}, reading {k}: the {name} grid's ctx.chart.slice_uv {:?} is not the \
                     offset grid's {:?}",
                    r.cell,
                    r.tile,
                    r.lane[k],
                    b.lane[k]
                );
            }
        }
        assert_eq!(
            shared,
            cells * (N * N) as usize,
            "the {name} grid shares {shared} pixels with the offset grid, not {cells} quads'"
        );
    }
}

fn pan_and_zoom(lane: Lane) {
    let h = gpu();
    let base = read(&h, &offset_grid(), lane);
    let moved: Vec<(&str, Vec<Reading>, usize)> = moved_grids()
        .into_iter()
        .map(|(name, s, cells)| (name, read(&h, &s, lane), cells))
        .collect();
    check_pan_and_zoom(&base, &moved);
}

#[test]
fn chart_slice_uv_is_stable_under_pan_and_zoom() {
    pan_and_zoom(Lane::Harness);
}

negative_control!(
    chart_slice_uv_is_stable_under_pan_and_zoom,
    "a lane indexing its quad's frame with the grid's columns and rows swapped reads another cell's frame in the \
     panned grid",
    expected = "is not the offset grid's",
    pan_and_zoom(Lane::Swapped)
);

// ── Across depths ───────────────────────────────────────────────────────────────────────────────────────────────

/// The depth-6 child at cell (15, 5) read at `quad.uv` (0, 0), its bottom-left corner, and its depth-5 parent at
/// (7, 2) read at (½, ½), its centre, are the one point (15/64, 5/64): both read it, bit for bit.
fn check_child_and_parent(child: &[Reading], parent: &[Reading]) {
    let want = [15.0 / 64.0, 5.0 / 64.0];
    for (name, readings, k, cell) in [
        ("depth-6 child", child, 2, [15, 5]),
        ("depth-5 parent", parent, 1, [7, 2]),
    ] {
        assert!(!readings.is_empty(), "the {name} draws no pixel");
        for r in readings {
            assert_eq!(r.cell, cell, "the {name}'s cell");
            assert_eq!(
                bits(r.lane[k]),
                bits(want),
                "pixel {:?}: the {name} at cell {cell:?} reads ctx.chart.slice_uv {:?} at quad.uv {:?}, not the \
                 shared point {want:?}",
                r.pixel,
                r.lane[k],
                PROBES[k]
            );
        }
    }
}

fn child_and_parent(lane: Lane) {
    let h = gpu();
    let child = read(&h, &set([1, 1], 6, [15, 5]), lane);
    let parent = read(&h, &set([1, 1], 5, [7, 2]), lane);
    check_child_and_parent(&child, &parent);
}

#[test]
fn chart_slice_uv_child_and_parent_share_their_point() {
    child_and_parent(Lane::Harness);
}

negative_control!(
    chart_slice_uv_child_and_parent_share_their_point,
    "TASK-M1-06's grid tiling reads each one-quad grid's own [0, 1]², so child and parent read 0 and ½",
    expected = "not the shared point",
    child_and_parent(Lane::Tiling)
);

/// The slice's uv lane per quad frame.
/// `ctx.quad.uv` is taken at the pixel, as colour_composition §3 defines it, from the pixel's place in its quad, with
/// tiles of 1, 2 and 4 pixels so every value stays dyadic.
///
/// - `slice_uv_follows_each_quads_hand_filled_frame`: the per-quad frames are hand-filled (debug tooling plan,
///   "Principle": synthetic buffers with known values), out of any grid order, with unequal `h_u` and `h_v` and one
///   frame spanning all of [0, 1]²; every pixel reads `c + h·(2t − 1)` of its own quad's frame, bit for bit (every value
///   dyadic), inside [0, 1]², and `v` rises up the framebuffer (Y-up) while `u` rises to the right.
/// - `slice_uv_ignores_where_the_quad_is_drawn`: one frame given to every quad of two grids of different shape and
///   pixel scale: every pixel of every quad reads the same `slice_uv` at its `quad.uv`, though its screen position differs.
/// - `slice_uv_from_the_cpu_frames_at_the_slice_edges`: through the harness's own f64 frames, the depth-0 quad reads
///   `slice_uv = quad.uv`, and a depth-3 grid at the slice's top-right corner reads `(cell + t)/8`, reaching up to 1.
///
/// Negative controls: the screen position `ctx.screen.uv`, the grid tiling `(quad_xy + quad.uv) / quads`, a
/// Y-down reading of the frame, and another quad's frame each fail.
mod slice_uv_frames {
    use engine::synthetic::Synthetic;
    use render::bind::{self, Context, ViewOutput};
    use render::headless::{self, Draw, Image, Target};
    use render::raster::Grid;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn context(grid: Grid) -> Context {
        Context {
            dt_macro: 0.015625,
            delta_0: 1e-6,
            n_renorm: 8,
            horizon_steps: 4096,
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

    /// The lane under test: the harness's `ctx.chart.slice_uv`.
    const SLICE_UV: &str = "l.chart.slice_uv";

    /// `expr` (a `vec2<f32>` over `l`) and `ctx.screen.uv`, as bits, at every pixel of `set`, its frames replaced by
    /// `frames` (`(c_u, c_v, h_u, h_v)` per quad) where given.
    fn draw(h: &GpuHarness, set: &Synthetic, frames: Option<&[[f32; 4]]>, expr: &str) -> Image {
        let grid = set.grid();
        let ctx = context(grid);
        let mut bytes = set.bytes();
        if let Some(frames) = frames {
            assert_eq!(
                frames.len(),
                grid.quad_count() as usize,
                "one frame per quad"
            );
            bytes.quad_frame = frames
                .iter()
                .flat_map(|f| f.iter().flat_map(|x| x.to_le_bytes()))
                .collect();
        }
        let bound = bind::upload(h.device(), &bytes.payload(), &ctx);
        let view = format!(
            "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{\n    \
         return vec4<u32>(bitcast<vec2<u32>>({expr}), bitcast<vec2<u32>>(l.screen.uv));\n}}\n"
        );
        let module = bind::module(&view, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"));
        let (width, height) = grid.target();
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
    }

    fn lane(image: &Image, x: u32, y: u32) -> [f32; 2] {
        let w = image.words(x, y);
        [f32::from_bits(w[0]), f32::from_bits(w[1])]
    }

    fn screen(image: &Image, x: u32, y: u32) -> [f32; 2] {
        let w = image.words(x, y);
        [f32::from_bits(w[2]), f32::from_bits(w[3])]
    }

    /// deep_zoom §1's `u = c + h·(2t − 1)` on each axis, in f64 from the frame, to f32 (exact for dyadic inputs).
    fn position(frame: [f64; 4], t: [f64; 2]) -> [f32; 2] {
        [0, 1].map(|k| (frame[k] + frame[k + 2] * (2.0 * t[k] - 1.0)) as f32)
    }

    /// `ctx.quad.uv` at pixel `(x, y)` from the pixel geometry alone (colour_composition §3: `quad.uv = (vec2(i, j) +
    /// tile.uv) / N`, `tile.uv` the pixel centre's position in its tile, Y-up from the bottom-left): the pixel centre's
    /// position in its quad's `N · tile_px` pixel square, the framebuffer's rows counted from the top.
    fn t_of(grid: Grid, x: u32, y: u32) -> [f64; 2] {
        let (_, height) = grid.target();
        let side = f64::from(grid.n * grid.tile_px);
        let up = height - 1 - y;
        [x, up].map(|p| (f64::from(p % (grid.n * grid.tile_px)) + 0.5) / side)
    }

    // ── Hand-filled frames ──────────────────────────────────────────────────────────────────────────────────────────

    /// Six frames for a 3 × 2 grid, in no grid order: unequal half-widths on most, one spanning [0, 1]², one at each of
    /// the slice's corners; all dyadic.
    const FRAMES: [[f32; 4]; 6] = [
        [0.125, 0.875, 0.125, 0.125],
        [0.75, 0.25, 0.25, 0.0625],
        [0.5, 0.5, 0.5, 0.5],
        [0.9375, 0.0625, 0.0625, 0.0625],
        [0.3125, 0.625, 0.03125, 0.25],
        [0.0078125, 0.5, 0.0078125, 0.001953125],
    ];

    fn hand_filled_set() -> Synthetic {
        // Two pixels per tile, so `quad.uv` moves inside a tile.
        let grid = Grid::new([3, 2], 4, 0, 2).expect("the hand-filled grid");
        Synthetic::flat_at(grid, 5, [11, 3])
    }

    fn check_hand_filled(image: &Image, set: &Synthetic) {
        let grid = set.grid();
        let (width, height) = grid.target();
        for y in 0..height {
            for x in 0..width {
                let c = grid.cell(x, y);
                let f = FRAMES[c.quad as usize].map(f64::from);
                let want = position(f, t_of(grid, x, y));
                let got = lane(image, x, y);
                assert_eq!(
                got.map(f32::to_bits),
                want.map(f32::to_bits),
                "pixel ({x}, {y}), quad {} at {:?}, tile {:?}: slice_uv {got:?} is not c + h·(2t − 1) = {want:?} of \
                 its own frame",
                c.quad,
                c.quad_xy,
                c.tile_xy
            );
                assert!(
                    got.iter().all(|v| (0.0..=1.0).contains(v)),
                    "pixel ({x}, {y}): slice_uv {got:?} is outside [0, 1]²"
                );
                // Y-up, by the framebuffer alone: within one quad, the pixel above (smaller y) has the larger v, the pixel
                // to the right the larger u.
                if y > 0 {
                    let above = grid.cell(x, y - 1);
                    if above.quad == c.quad {
                        let v_above = lane(image, x, y - 1)[1];
                        assert!(
                        v_above > got[1],
                        "pixel ({x}, {y}) to the one above it in quad {}: v {} then {v_above}; slice_uv is not Y-up",
                        c.quad,
                        got[1]
                    );
                    }
                }
                if x + 1 < width {
                    let right = grid.cell(x + 1, y);
                    if right.quad == c.quad {
                        let u_right = lane(image, x + 1, y)[0];
                        assert!(
                        u_right > got[0],
                        "pixel ({x}, {y}) to the one right of it in quad {}: u {} then {u_right}",
                        c.quad,
                        got[0]
                    );
                    }
                }
            }
        }
    }

    fn hand_filled(expr: &str) {
        let set = hand_filled_set();
        check_hand_filled(&draw(&gpu(), &set, Some(&FRAMES), expr), &set);
    }

    #[test]
    fn slice_uv_follows_each_quads_hand_filled_frame() {
        hand_filled(SLICE_UV);
    }

    negative_control!(
        slice_uv_follows_each_quads_hand_filled_frame,
        "the screen position ctx.screen.uv in slice_uv's place is not the frame's position",
        expected = "is not c + h·(2t − 1)",
        hand_filled("l.screen.uv")
    );

    /// The grid tiling, `(quad_xy + quad.uv) / quads`, the view reading did not choose.
    #[cfg(feature = "controls")]
    const TILING: &str =
        "(vec2<f32>(vec2<u32>(l.quad.index % ctx_uniforms.quads.x, l.quad.index / \
                      ctx_uniforms.quads.x)) + l.quad.uv) / vec2<f32>(ctx_uniforms.quads)";

    mod tiling {
        use super::*;
        negative_control!(
            slice_uv_follows_each_quads_hand_filled_frame,
            "the grid tiling (quad_xy + quad.uv) / quads reads the grid, not the quad's frame",
            expected = "is not c + h·(2t − 1)",
            hand_filled(TILING)
        );
    }

    mod y_down {
        use super::*;
        negative_control!(
        slice_uv_follows_each_quads_hand_filled_frame,
        "the frame read Y-down, t_v → 1 − t_v, puts v the wrong way up",
        expected = "is not c + h·(2t − 1)",
        hand_filled(
            "l.quad.centre + l.quad.half_width * (2.0 * vec2<f32>(l.quad.uv.x, 1.0 - l.quad.uv.y) - vec2<f32>(1.0))"
        )
    );
    }

    mod other_frame {
        use super::*;
        negative_control!(
        slice_uv_follows_each_quads_hand_filled_frame,
        "the next quad's frame in the quad's place reads another quad's position",
        expected = "is not c + h·(2t − 1)",
        hand_filled(
            "quad_frames[(l.quad.index + 1u) % 6u].xy + quad_frames[(l.quad.index + 1u) % 6u].zw * \
             (2.0 * l.quad.uv - vec2<f32>(1.0))"
        )
    );
    }

    // ── Pan and zoom of the view ────────────────────────────────────────────────────────────────────────────────────

    /// One frame, given to every quad.
    const ONE: [f32; 4] = [0.40625, 0.71875, 0.03125, 0.0078125];

    /// Two grids of different shape and pixel scale, every quad holding [`ONE`]: every pixel reads `ONE`'s position at its
    /// `quad.uv`, bit for bit, wherever its quad is drawn, while the screen positions of its copies differ.
    fn placement(expr: &str) {
        let h = gpu();
        for (quads, tile_px) in [([3, 2], 1), ([2, 3], 2)] {
            let grid = Grid::new(quads, 4, 0, tile_px).expect("the placement grid");
            let set = Synthetic::flat_at(grid, 4, [0, 0]);
            let frames = vec![ONE; grid.quad_count() as usize];
            let image = draw(&h, &set, Some(&frames), expr);
            let (width, height) = grid.target();
            let mut screens = std::collections::HashSet::new();
            for y in 0..height {
                for x in 0..width {
                    let c = grid.cell(x, y);
                    let want = position(ONE.map(f64::from), t_of(grid, x, y));
                    let got = lane(&image, x, y);
                    assert_eq!(
                    got.map(f32::to_bits),
                    want.map(f32::to_bits),
                    "{quads:?} quads of {tile_px} px tiles, pixel ({x}, {y}), quad {:?}, tile {:?}: slice_uv {got:?} \
                     moved with the view; the frame's position is {want:?}",
                    c.quad_xy,
                    c.tile_xy
                );
                    if (x % (grid.n * tile_px), y % (grid.n * tile_px)) == (0, 0) {
                        screens.insert(screen(&image, x, y).map(f32::to_bits));
                    }
                }
            }
            assert!(
            screens.len() > 1,
            "the copies of one quad-local pixel read one screen position: the test could not see a screen-relative lane"
        );
        }
    }

    #[test]
    fn slice_uv_ignores_where_the_quad_is_drawn() {
        placement(SLICE_UV);
    }

    negative_control!(
        slice_uv_ignores_where_the_quad_is_drawn,
        "the screen position moves with the view",
        expected = "moved with the view",
        placement("l.screen.uv")
    );

    // ── Through the CPU's f64 frames ────────────────────────────────────────────────────────────────────────────────

    /// The depth-0 quad (the whole slice, `c = (½, ½)`, `h = ½`) reads `slice_uv = quad.uv`; a 2 × 1 grid at depth 3 from
    /// the slice's cell (6, 7) reads `(cell + t)/8`, its top-right sample nearest (1, 1).
    fn slice_edges(expr: &str) {
        let h = gpu();
        for (quads, depth, origin) in [([1, 1], 0, [0, 0]), ([2, 1], 3, [6, 7])] {
            let grid = Grid::new(quads, 8, 0, 1).expect("the edge grid");
            let set = Synthetic::flat_at(grid, depth, origin);
            let image = draw(&h, &set, None, expr);
            let (width, height) = grid.target();
            let side = f64::from(1u32 << depth);
            for y in 0..height {
                for x in 0..width {
                    let c = grid.cell(x, y);
                    let t = t_of(grid, x, y);
                    let want = [0, 1]
                        .map(|k| ((origin[k] + u64::from(c.quad_xy[k])) as f64 + t[k]) / side)
                        .map(|v| v as f32);
                    let got = lane(&image, x, y);
                    assert_eq!(
                    got.map(f32::to_bits),
                    want.map(f32::to_bits),
                    "depth {depth} from {origin:?}, pixel ({x}, {y}), quad {:?}: slice_uv {got:?}, not the slice-plane \
                     position {want:?}",
                    c.quad_xy
                );
                }
            }
        }
    }

    #[test]
    fn slice_uv_from_the_cpu_frames_at_the_slice_edges() {
        slice_edges(SLICE_UV);
    }

    mod edges_tiling {
        use super::*;
        negative_control!(
            slice_uv_from_the_cpu_frames_at_the_slice_edges,
            "the grid tiling reads the 2 × 1 grid's own [0, 1]², not the slice's corner",
            expected = "not the slice-plane",
            slice_edges(TILING)
        );
    }
}
