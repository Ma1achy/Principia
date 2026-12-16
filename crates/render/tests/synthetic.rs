//! The synthetic payload harness (TASK-M1-06; debug tooling plan step 0b): CPU-filled `SimState`, word,
//! `ICDescriptor` and `RenderQuad` buffers, bound to the fragment and rendered headless.
//! - REQ-RENDER-004: each sample rasterises to exactly its tile, and a tile's pixels all come from its one sample
//!   (`tile_rasterisation_*`);
//! - REQ-RENDER-008: the generated `RenderContext` declares `sample, ic, quad, uv, screen_uv, time`, and a debug view
//!   reading each compiles (`render_context_members_*`);
//! - REQ-COL-003, REQ-COL-056: the generated `ctx` declares every lane of colour_composition §3, `ctx.tile.uv`
//!   included, and each payload field has a validity accessor (`ctx_lanes_*`);
//! - REQ-TOOL-014: a CPU-filled SimState/ICDescriptor/RenderQuad set uploads and renders a debug view, through the
//!   generated context and through an assembled stain (`synthetic_upload_renders_*`).
//! - the headless helper refuses a target with no texel (`headless_empty_target_is_refused`).
//!
//! Each test registers its negative control (R-176).

use render::assemble::{assemble, Kind, Node, Occupant, Stain, Tier};
use render::bind::{self, Context, ViewOutput};
use render::headless::{self, Draw, Image, Target};
use render::raster::{Cell, Grid};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::synthetic::Synthetic;

/// Three by two quads of 4 × 4 tiles, 3 px square, each sample with one ensemble copy: a 36 × 24 target.
fn grid() -> Grid {
    Grid::new([3, 2], 4, 1, 3).expect("the test grid")
}

fn context(grid: Grid) -> Context {
    Context {
        dt_macro: 0.001,
        delta_0: 1e-6,
        n_renorm: 2,
        horizon_steps: 10_000,
        z: [0.5, -0.25, 0.125, 1.0, 2.0, -3.0, 0.75, 0.0625],
        grid,
        chart_id: 7,
        time: 2.5,
        ensemble_spread: 0.25,
        out_of_chart: false,
        valid_sample_count: 13,
        delta_sync: 0.125,
    }
}

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// `module`'s entry `entry` drawn over `set`'s buffers and `ctx`'s uniforms into a target of `format`.
fn draw(
    h: &GpuHarness,
    set: &Synthetic,
    ctx: &Context,
    module: &str,
    entry: &str,
    format: wgpu::TextureFormat,
) -> Image {
    let bytes = set.bytes();
    let bound = bind::upload(h.device(), &bytes.payload(), ctx);
    let (width, height) = ctx.grid.target();
    headless::render(
        h.device(),
        h.queue(),
        &Draw {
            module,
            entry,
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

/// `view` (a `fn view(rc: RenderContext, l: Lanes) -> vec4<u32>`) drawn over `set` into an `Rgba32Uint` target.
fn draw_words(h: &GpuHarness, set: &Synthetic, ctx: &Context, view: &str) -> Image {
    let module = bind::module(view, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"));
    draw(
        h,
        set,
        ctx,
        &module,
        bind::ENTRY,
        wgpu::TextureFormat::Rgba32Uint,
    )
}

/// `image` with its rows in reverse order: the picture a wrong Y convention draws.
fn flipped(image: &Image) -> Image {
    let row = image.width as usize * image.texel_size();
    let bytes = image.bytes.chunks(row).rev().flatten().copied().collect();
    Image {
        bytes,
        ..image.clone()
    }
}

// ── REQ-RENDER-004: the sample → tile rasterisation ─────────────────────────────────────────────────────────────

/// The raster view: each pixel's base sample, quad, tile and the quad's depth.
const RASTER_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(l.tile.sample_index, l.quad.index, l.tile.tile_index, rc.quad.quad_depth);
}";

/// Every pixel of `image` reads the sample, quad and tile `grid` puts it in, and every tile's pixels, its whole
/// `tile_px` square, read its one sample and no other pixel does.
fn check_raster(grid: Grid, image: &Image, depth: u32) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let c = grid.cell(x, y);
            assert_eq!(
                image.words(x, y),
                [c.sample, c.quad, c.tile, depth],
                "pixel ({x}, {y}) does not read its tile's sample"
            );
        }
    }
    let t = grid.tile_px;
    for q in 0..grid.quad_count() {
        let quad_xy = [q % grid.quads[0], q / grid.quads[0]];
        for tile in 0..grid.n * grid.n {
            let tile_xy = [tile % grid.n, tile / grid.n];
            let sample = grid.sample_index(q, tile, 0);
            let (x0, y0, x1, y1) = grid.tile_pixels(quad_xy, tile_xy);
            assert_eq!(
                (x1 - x0, y1 - y0),
                (t, t),
                "tile {tile} of quad {q} is not {t} px square"
            );
            let mut covered = 0;
            for y in 0..height {
                for x in 0..width {
                    let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                    let reads = image.words(x, y)[0] == sample;
                    assert_eq!(
                        inside, reads,
                        "pixel ({x}, {y}) does not read its tile's sample: tile {tile} of quad {q} is {:?}",
                        (x0, y0, x1, y1)
                    );
                    covered += u32::from(reads);
                }
            }
            assert_eq!(covered, t * t, "sample {sample} covers {covered} pixels");
        }
    }
}

#[test]
fn tile_rasterisation_each_sample_covers_exactly_its_tile() {
    let g = grid();
    let set = Synthetic::flat(g, 2);
    let image = draw_words(&gpu(), &set, &context(g), RASTER_VIEW);
    check_raster(g, &image, 2);
}

negative_control!(
    tile_rasterisation_each_sample_covers_exactly_its_tile,
    "the picture with its rows reversed, a wrong Y convention, puts samples outside their tiles",
    expected = "does not read its tile's sample",
    {
        let g = grid();
        let set = Synthetic::flat(g, 2);
        let image = draw_words(&gpu(), &set, &context(g), RASTER_VIEW);
        check_raster(g, &flipped(&image), 2)
    }
);

/// `cell`, a rasterisation of `grid`'s target, partitions it: each pixel is in exactly one tile, the one whose pixel
/// square holds it, and rows count from the bottom.
fn check_partition(grid: Grid, cell: impl Fn(u32, u32) -> Cell) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let c = cell(x, y);
            let (x0, y0, x1, y1) = grid.tile_pixels(c.quad_xy, c.tile_xy);
            assert!(
                (x0..x1).contains(&x) && (y0..y1).contains(&y),
                "pixel ({x}, {y}) is outside the tile it rasterises to"
            );
        }
    }
    let bottom_left = cell(0, height - 1);
    assert_eq!(
        (bottom_left.quad, bottom_left.tile),
        (0, 0),
        "the bottom-left pixel is not in quad 0's tile 0"
    );
}

#[test]
fn tile_rasterisation_cpu_cells_partition_the_target() {
    for g in [grid(), Grid::new([1, 1], 1, 0, 1).expect("one pixel")] {
        check_partition(g, |x, y| g.cell(x, y));
    }
    assert!(
        Grid::new([0, 1], 4, 0, 3).is_err(),
        "an empty grid was accepted"
    );
}

negative_control!(
    tile_rasterisation_cpu_cells_partition_the_target,
    "a rasterisation counting rows from the top puts pixels outside their tiles",
    expected = "is outside the tile it rasterises to",
    {
        let g = grid();
        let (_, height) = g.target();
        check_partition(g, |x, y| g.cell(x, height - 1 - y))
    }
);

/// `grid`'s sample index is the flat grid's `(quad · N² + tile) · (E + 1) + copy` (render::raster's note, applied
/// per R-369): every `(quad, tile, copy)` has its own index, the indices fill `0..sample_count`, and a tile's E + 1
/// copies sit together after its base sample.
fn check_sample_index(grid: Grid, index: impl Fn(u32, u32, u32) -> u32) {
    let mut seen = vec![false; grid.sample_count() as usize];
    for quad in 0..grid.quad_count() {
        for tile in 0..grid.n * grid.n {
            for copy in 0..=grid.e {
                let i = index(quad, tile, copy);
                assert_eq!(
                    i,
                    (quad * grid.n * grid.n + tile) * (grid.e + 1) + copy,
                    "copy {copy} of quad {quad}'s tile {tile} is not at the flat grid's index"
                );
                assert!(
                    !std::mem::replace(&mut seen[i as usize], true),
                    "sample index {i} is given twice"
                );
            }
        }
    }
}

#[test]
fn tile_rasterisation_sample_index_is_the_flat_grids() {
    // Two quads of 2 × 2 tiles, each sample with two copies: the last copy of the last tile is index 23, the last
    // of the 2 · 4 · 3 = 24.
    let g = Grid::new([2, 1], 2, 2, 1).expect("the index grid");
    assert_eq!(g.sample_count(), 24, "the grid's sample count");
    assert_eq!(g.sample_index(1, 3, 2), 23, "the last sample's index");
    assert_eq!(g.sample_index(0, 1, 1), 4, "quad 0's tile 1's copy 1");
    check_sample_index(g, |q, t, c| g.sample_index(q, t, c));
}

negative_control!(
    tile_rasterisation_sample_index_is_the_flat_grids,
    "an index that ignores the copy gives each tile's copies one index",
    expected = "is not at the flat grid's index",
    {
        let g = Grid::new([2, 1], 2, 2, 1).expect("the index grid");
        check_sample_index(g, |q, t, _| g.sample_index(q, t, 0))
    }
);

/// Each sample's `E_0` set to its own value, distinct per sample.
fn distinct(grid: Grid) -> Synthetic {
    let mut set = Synthetic::flat(grid, 1);
    for i in 0..grid.sample_count() {
        set.sample(i).E_0(i as f32 + 0.5);
    }
    set
}

/// Every pixel of `image` holds, in its first word, the `E_0` bits of its tile's base sample in `set`: no pixel blends
/// two samples.
fn check_one_sample(grid: Grid, set: &Synthetic, image: &Image) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let want = set.simstate(grid.cell(x, y).sample).E_0.to_bits();
            assert_eq!(
                image.words(x, y)[0],
                want,
                "pixel ({x}, {y})'s value is not its tile's one sample's"
            );
        }
    }
}

const E0_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<u32>(rc.sample.E_0), 0u, 0u, 0u);
}";

#[test]
fn tile_rasterisation_tile_pixels_come_from_one_sample() {
    let g = grid();
    let set = distinct(g);
    let image = draw_words(&gpu(), &set, &context(g), E0_VIEW);
    check_one_sample(g, &set, &image);
}

negative_control!(
    tile_rasterisation_tile_pixels_come_from_one_sample,
    "a pixel reading its neighbour tile's sample fails the check",
    expected = "is not its tile's one sample's",
    {
        let g = grid();
        let set = distinct(g);
        let mut image = draw_words(&gpu(), &set, &context(g), E0_VIEW);
        // Pixel (2, 23), the bottom-left tile's right column, given the next tile's value.
        let size = image.texel_size();
        let at = (23 * image.width as usize + 2) * size;
        let next = set.simstate(g.cell(3, 23).sample).E_0.to_bits();
        image.bytes[at..at + 4].copy_from_slice(&next.to_le_bytes());
        check_one_sample(g, &set, &image)
    }
);

// ── REQ-RENDER-008: RenderContext ─────────────────────────────────────────────────────────────────────────────────

/// The members of the WGSL struct `name` in `wgsl`, each `(name, type)`.
fn struct_members(wgsl: &str, name: &str) -> Vec<(String, String)> {
    wgsl.lines()
        .skip_while(|l| l.trim() != format!("struct {name} {{"))
        .skip(1)
        .take_while(|l| l.trim() != "}")
        .filter_map(|l| {
            let (n, t) = l.trim().trim_end_matches(',').split_once(": ")?;
            Some((n.to_owned(), t.to_owned()))
        })
        .collect()
}

/// Render contract Part 1's `RenderContext`.
const RENDER_CONTEXT: [(&str, &str); 6] = [
    ("sample", "SimState"),
    ("ic", "ICDescriptor"),
    ("quad", "RenderQuad"),
    ("uv", "vec2<f32>"),
    ("screen_uv", "vec2<f32>"),
    ("time", "f32"),
];

fn check_render_context(wgsl: &str) {
    let want: Vec<(String, String)> = RENDER_CONTEXT
        .iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect();
    assert_eq!(
        struct_members(wgsl, "RenderContext"),
        want,
        "the generated RenderContext is not render contract Part 1's"
    );
}

#[test]
fn render_context_members_are_render_contract_part_1() {
    check_render_context(&bind::context().unwrap_or_else(|e| panic!("{e}")));
}

negative_control!(
    render_context_members_are_render_contract_part_1,
    "a RenderContext without `time` is not Part 1's",
    expected = "the generated RenderContext is not render contract Part 1's",
    check_render_context(
        &bind::context()
            .unwrap_or_else(|e| panic!("{e}"))
            .replace("    time: f32,\n}", "}")
    )
);

/// A debug view reading `expr`, an f32.
fn reading(expr: &str) -> String {
    format!("fn view(rc: RenderContext, l: Lanes) -> vec4<f32> {{ return vec4<f32>({expr}, 0.0, 0.0, 1.0); }}")
}

/// The views reading each member of `RenderContext`.
fn member_views() -> Vec<(&'static str, String)> {
    vec![
        ("sample", reading("rc.sample.E_0")),
        ("ic", reading("rc.ic.K_0")),
        ("quad", reading("f32(rc.quad.quad_depth)")),
        ("uv", reading("rc.uv.x")),
        ("screen_uv", reading("rc.screen_uv.y")),
        ("time", reading("rc.time")),
    ]
}

/// Each view, the harness's module around it, parses and validates (naga, wgpu 30's front end).
fn check_views_compile(views: &[(&str, String)]) {
    for (member, view) in views {
        let module = bind::module(view, ViewOutput::Colour).unwrap_or_else(|e| panic!("{e}"));
        let parsed = naga::front::wgsl::parse_str(&module).unwrap_or_else(|e| {
            panic!(
                "a debug view reading `{member}` does not compile: {}",
                e.emit_to_string(&module)
            )
        });
        let mut capabilities = naga::valid::Capabilities::default();
        capabilities.insert(naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32);
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
            .validate(&parsed)
            .unwrap_or_else(|e| panic!("a debug view reading `{member}` does not compile: {e:?}"));
    }
}

#[test]
fn render_context_members_debug_view_reading_each_compiles() {
    check_views_compile(&member_views());
}

negative_control!(
    render_context_members_debug_view_reading_each_compiles,
    "a view reading `rc.playhead`, no member, does not compile",
    expected = "a debug view reading `playhead` does not compile",
    check_views_compile(&[("playhead", reading("rc.playhead"))])
);

/// The u32 module constant `name` in `m`.
fn wgsl_const(m: &naga::Module, name: &str) -> Option<u32> {
    let (_, c) = m
        .constants
        .iter()
        .find(|(_, c)| c.name.as_deref() == Some(name))?;
    match m.global_expressions[c.init] {
        naga::Expression::Literal(naga::Literal::U32(v)) => Some(v),
        _ => None,
    }
}

/// In `wgsl`, each of the four group-1 buffers is bound at its row of the ledger's one binding table
/// (`ledger::payload::bindings`, R-343), equal to the generated constants `<PREFIX>_GROUP` and `<PREFIX>_BINDING`.
fn check_buffer_bindings(wgsl: &str) {
    let m =
        naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)));
    let table = ledger::payload::bindings();
    assert_eq!(
        bind::buffers().map(|b| (b.buffer, b.group, b.binding)),
        table.map(|b| (b.buffer, b.group, b.binding)),
        "render::bind's buffers are not the ledger's table"
    );
    for b in table {
        let (_, g) = m
            .global_variables
            .iter()
            .find(|(_, g)| g.name.as_deref() == Some(b.buffer))
            .unwrap_or_else(|| panic!("the module binds no `{}`", b.buffer));
        let at = g.binding.as_ref().map(|r| (r.group, r.binding));
        assert_eq!(
            at,
            Some((b.group, b.binding)),
            "`{}` is not bound at the ledger table's numbers",
            b.buffer
        );
        for (suffix, want) in [("GROUP", b.group), ("BINDING", b.binding)] {
            let name = format!("{}_{suffix}", b.constant);
            assert_eq!(
                wgsl_const(&m, &name),
                Some(want),
                "the WGSL `{name}` is not the ledger table's number"
            );
        }
    }
}

#[test]
fn render_context_buffers_are_bound_from_the_ledger_table() {
    check_buffer_bindings(
        &bind::module(E0_VIEW, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}")),
    );
}

negative_control!(
    render_context_buffers_are_bound_from_the_ledger_table,
    "an ICDescriptor buffer bound at 4, off the table's 2, fails",
    expected = "`ic_buffer` is not bound at the ledger table's numbers",
    check_buffer_bindings(
        &bind::module(E0_VIEW, ViewOutput::Words)
            .unwrap_or_else(|e| panic!("{e}"))
            .replace(
                "@group(1) @binding(2) var<storage, read> ic_buffer",
                "@group(1) @binding(4) var<storage, read> ic_buffer"
            )
    )
);

/// The functions `entry` reaches by calls in `m`, `entry` included: its body and each callee's, transitively.
fn reachable<'m>(m: &'m naga::Module, entry: &'m naga::Function) -> Vec<&'m naga::Function> {
    fn calls(block: &naga::Block, out: &mut Vec<naga::Handle<naga::Function>>) {
        for st in block.iter() {
            match st {
                naga::Statement::Call { function, .. } => out.push(*function),
                naga::Statement::Block(b) => calls(b, out),
                naga::Statement::If { accept, reject, .. } => {
                    calls(accept, out);
                    calls(reject, out);
                }
                naga::Statement::Switch { cases, .. } => {
                    cases.iter().for_each(|c| calls(&c.body, out))
                }
                naga::Statement::Loop {
                    body, continuing, ..
                } => {
                    calls(body, out);
                    calls(continuing, out);
                }
                _ => {}
            }
        }
    }
    let mut seen: Vec<naga::Handle<naga::Function>> = Vec::new();
    let mut todo = Vec::new();
    calls(&entry.body, &mut todo);
    while let Some(h) = todo.pop() {
        if !seen.contains(&h) {
            seen.push(h);
            calls(&m.functions[h].body, &mut todo);
        }
    }
    std::iter::once(entry)
        .chain(seen.into_iter().map(|h| &m.functions[h]))
        .collect()
}

/// What `functions` load from the buffer global `buffer`: each member loaded alone, by name, and whether any loads a
/// whole element.
fn buffer_loads(
    m: &naga::Module,
    functions: &[&naga::Function],
    buffer: &str,
) -> (Vec<String>, bool) {
    let (mut members, mut whole) = (Vec::new(), false);
    for f in functions {
        let is_buffer = |e: naga::Handle<naga::Expression>| match f.expressions[e] {
            naga::Expression::GlobalVariable(g) => {
                m.global_variables[g].name.as_deref() == Some(buffer)
            }
            _ => false,
        };
        let element = |e: naga::Handle<naga::Expression>| match f.expressions[e] {
            naga::Expression::Access { base, .. } | naga::Expression::AccessIndex { base, .. } => {
                is_buffer(base)
            }
            _ => false,
        };
        for (_, expr) in f.expressions.iter() {
            let naga::Expression::Load { pointer } = *expr else {
                continue;
            };
            if element(pointer) {
                whole = true;
            }
            if let naga::Expression::AccessIndex { base, index } = f.expressions[pointer] {
                if element(base) {
                    let (_, g) = m
                        .global_variables
                        .iter()
                        .find(|(_, g)| g.name.as_deref() == Some(buffer))
                        .expect("the buffer");
                    let naga::TypeInner::Array { base: ty, .. } = m.types[g.ty].inner else {
                        panic!("`{buffer}` is not an array");
                    };
                    let naga::TypeInner::Struct {
                        members: ref ms, ..
                    } = m.types[ty].inner
                    else {
                        panic!("`{buffer}`'s element is not a struct");
                    };
                    let name = ms[index as usize].name.clone().unwrap_or_default();
                    if !members.contains(&name) {
                        members.push(name);
                    }
                }
            }
        }
    }
    (members, whole)
}

fn parse(wgsl: &str) -> naga::Module {
    naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)))
}

/// No function of the harness module `wgsl` loads a whole `ICDescriptor` or `RenderQuad` element (R-378).
fn check_no_whole_loads(wgsl: &str) {
    let m = parse(wgsl);
    let functions: Vec<&naga::Function> = m
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(m.entry_points.iter().map(|e| &e.function))
        .collect();
    for buffer in ["ic_buffer", "quad_buffer"] {
        let (_, whole) = buffer_loads(&m, &functions, buffer);
        assert!(
            !whole,
            "a function loads a whole element of `{buffer}` (R-378)"
        );
    }
}

#[test]
fn render_context_buffers_are_read_one_member_per_load() {
    check_no_whole_loads(
        &bind::module(E0_VIEW, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}")),
    );
    check_no_whole_loads(&e0_stain());
}

negative_control!(
    render_context_buffers_are_read_one_member_per_load,
    "a reader returning `ic_buffer[i]` whole fails",
    expected = "a function loads a whole element of `ic_buffer`",
    check_no_whole_loads(&format!(
        "{}\nfn whole(i: u32) -> ICDescriptor {{ return ic_buffer[i]; }}\n",
        bind::module(E0_VIEW, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"))
    ))
);

/// The stain entry point of `wgsl`, through every function it calls, loads only the masses `m0`, `m1` and `m2` of
/// `ICDescriptor`, and nothing of `RenderQuad` (R-378).
fn check_stain_loads_the_masses(wgsl: &str) {
    let m = parse(wgsl);
    let entry = m
        .entry_points
        .iter()
        .find(|e| e.name == bind::STAIN_ENTRY)
        .expect("the stain entry point");
    let functions = reachable(&m, &entry.function);
    let (mut ic, whole) = buffer_loads(&m, &functions, "ic_buffer");
    ic.sort();
    assert!(
        !whole && ic == ["m0", "m1", "m2"],
        "the stain loads {ic:?} of ICDescriptor (whole: {whole}), not only the masses (R-378)"
    );
    let (quad, whole) = buffer_loads(&m, &functions, "quad_buffer");
    assert!(
        !whole && quad.is_empty(),
        "the stain loads {quad:?} of RenderQuad (whole: {whole}) (R-378)"
    );
}

#[test]
fn synthetic_upload_stain_loads_only_the_masses() {
    check_stain_loads_the_masses(&e0_stain());
}

negative_control!(
    synthetic_upload_stain_loads_only_the_masses,
    "a stain reading its masses through the whole-ICDescriptor reader fails",
    expected = "not only the masses",
    check_stain_loads_the_masses(&e0_stain().replace(
        "vec3<f32>(ic_read_m0(r.sample), ic_read_m1(r.sample), ic_read_m2(r.sample))",
        "vec3<f32>(ic_read(r.sample).m0, ic_read(r.sample).m1, ic_read(r.sample).m2)"
    ))
);

// ── REQ-COL-003, REQ-COL-056: the ctx lanes ─────────────────────────────────────────────────────────────────────

fn colour_composition() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/design/principia_colour_composition.md"
    ))
    .expect("read colour_composition")
}

/// §3's lane table in `doc`: each lane, as `Lanes` names it (`tile/sample` is `tile`), and the fields its row names in
/// backticks.
fn section_3_lanes(doc: &str) -> Vec<(String, Vec<String>)> {
    doc.lines()
        .skip_while(|l| !l.starts_with("## 3. The `ctx` contract"))
        .take_while(|l| !l.starts_with("## 4."))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let lane = cells.get(1)?.strip_prefix("**")?.strip_suffix("**")?;
            let lane = lane.split('/').next()?.to_owned();
            let fields = cells
                .get(2)?
                .split('`')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect();
            Some((lane, fields))
        })
        .collect()
}

/// §3's names for fields the generated lanes hold under another: `t_end` is stored as `t_end_step` (payload §1), and
/// the diffusion predicate `n ≥ 2` is `diffusion`'s validity, `diffusion_valid` (R-245).
const ALIASES: [(&str, &str, &str); 2] = [
    ("payload", "t_end", "t_end_step"),
    ("validity", "n ≥ 2", "diffusion_valid"),
];

/// The generated lanes declare every lane of `doc`'s §3, in its order, and every field its row names.
fn check_lanes(doc: &str, wgsl: &str) {
    let want = section_3_lanes(doc);
    let names: Vec<String> = struct_members(wgsl, "Lanes")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let lanes: Vec<String> = want.iter().map(|(l, _)| l.clone()).collect();
    assert_eq!(names, lanes, "the generated ctx's lanes are not §3's");
    let lanes = bind::lanes().unwrap_or_else(|e| panic!("{e}"));
    for (lane, fields) in &want {
        let ty = lanes
            .iter()
            .find(|l| l.name == lane)
            .map(|l| l.ty)
            .unwrap_or_else(|| panic!("the generated ctx declares no {lane} lane"));
        let declared: Vec<String> = struct_members(wgsl, ty)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        for field in fields {
            let name = ALIASES
                .iter()
                .find(|(l, f, _)| l == lane && f == field)
                .map_or(field.as_str(), |(_, _, to)| to);
            assert!(
                declared.iter().any(|d| d == name),
                "the generated ctx's {lane} lane does not declare §3's `{field}`"
            );
        }
    }
}

#[test]
fn ctx_lanes_declare_every_lane_of_section_3() {
    let wgsl = bind::context().unwrap_or_else(|e| panic!("{e}"));
    check_lanes(&colour_composition(), &wgsl);
    // REQ-COL-056: §3's tile/sample lane lists `uv`, and the generated lane declares it.
    let doc = colour_composition();
    let tile = section_3_lanes(&doc)
        .into_iter()
        .find(|(l, _)| l == "tile")
        .expect("§3's tile/sample lane");
    assert!(
        tile.1.iter().any(|f| f == "uv"),
        "§3's tile/sample lane lists no `uv`"
    );
}

negative_control!(
    ctx_lanes_declare_every_lane_of_section_3,
    "a §3 whose quad lane names `sample_total`, which no lane declares, fails the check",
    expected = "does not declare §3's `sample_total`",
    check_lanes(
        &colour_composition().replace("`sample_count`", "`sample_total`"),
        &bind::context().unwrap_or_else(|e| panic!("{e}"))
    )
);

/// Every payload-lane field has a bool `<field>_valid` in the validity lane, and the payload lane holds every
/// `ICDescriptor` field and the read side's fields.
fn check_validity(lanes: &[bind::Lane]) {
    let lane = |name: &str| {
        lanes
            .iter()
            .find(|l| l.name == name)
            .unwrap_or_else(|| panic!("no {name} lane"))
    };
    let validity = lane("validity");
    for p in &lane("payload").members {
        let want = format!("{}_valid", p.name);
        assert!(
            validity
                .members
                .iter()
                .any(|v| v.name == want && v.ty == "bool"),
            "payload field `{}` has no validity accessor `{want}`",
            p.name
        );
    }
    for field in [
        "E_0",
        "ftle",
        "diffusion",
        "d_min",
        "word",
        "t_end_step",
        "m0",
        "K_0",
        "r_min_pair_0",
    ] {
        assert!(
            lane("payload").members.iter().any(|p| p.name == field),
            "the payload lane holds no `{field}`"
        );
    }
}

#[test]
fn ctx_lanes_every_payload_field_has_a_validity_accessor() {
    check_validity(&bind::lanes().unwrap_or_else(|e| panic!("{e}")));
}

negative_control!(
    ctx_lanes_every_payload_field_has_a_validity_accessor,
    "a validity lane without `d_min_valid` fails the check",
    expected = "payload field `d_min` has no validity accessor",
    {
        let mut lanes = bind::lanes().unwrap_or_else(|e| panic!("{e}"));
        for l in &mut lanes {
            l.members.retain(|m| m.name != "d_min_valid");
        }
        check_validity(&lanes)
    }
);

/// The validity view: `d_min_valid`, `dmin_pair_valid`, `ensemble_spread_valid` and `sd_is_failed`, each 0 or 1.
const VALIDITY_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(select(0u, 1u, l.validity.d_min_valid), select(0u, 1u, l.validity.dmin_pair_valid),
        select(0u, 1u, l.validity.ensemble_spread_valid), select(0u, 1u, l.validity.sd_is_failed));
}";

/// A set where sample `i` (base samples only) has `d_min` set when `i` is odd, `dmin_pair` 1 when `i % 3 == 0`, and is
/// `sim_failed` (code 4) when `i % 5 == 0`.
fn validity_set(grid: Grid) -> Synthetic {
    let mut set = Synthetic::flat(grid, 0);
    for i in 0..grid.sample_count() {
        let mut s = set.sample(i);
        if i % 2 == 1 {
            s.d_min(0.5);
        }
        if i.is_multiple_of(3) {
            s.dmin_pair(1);
        }
        if i.is_multiple_of(5) {
            s.state(4);
        }
    }
    set
}

/// Each pixel's validity words are its sample's, as [`validity_set`] wrote it, with `ensemble_spread` valid as E ≥ 1.
fn check_validity_drawn(grid: Grid, image: &Image) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let i = grid.cell(x, y).sample;
            let want = [
                i % 2,
                u32::from(i.is_multiple_of(3)),
                u32::from(grid.e >= 1),
                u32::from(i.is_multiple_of(5)),
            ];
            assert_eq!(
                image.words(x, y),
                want,
                "pixel ({x}, {y}): sample {i}'s validity lane is not its ledger predicates"
            );
        }
    }
}

#[test]
fn ctx_lanes_validity_reads_the_ledger_predicates() {
    let h = gpu();
    for e in [0, 1] {
        let g = Grid { e, ..grid() };
        let image = draw_words(&h, &validity_set(g), &context(g), VALIDITY_VIEW);
        check_validity_drawn(g, &image);
    }
}

negative_control!(
    ctx_lanes_validity_reads_the_ledger_predicates,
    "validity drawn at E = 0 checked as if E were 1 fails on ensemble_spread",
    expected = "validity lane is not its ledger predicates",
    {
        let g = Grid { e: 0, ..grid() };
        let image = draw_words(&gpu(), &validity_set(g), &context(g), VALIDITY_VIEW);
        check_validity_drawn(Grid { e: 1, ..g }, &image)
    }
);

/// The diffusion validity view: `diffusion_valid`, 0 or 1.
const DIFFUSION_VALIDITY_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(select(0u, 1u, l.validity.diffusion_valid), 0u, 0u, 0u);
}";

/// The `n` of the diffusion slope that [`steps_set`] gives sample `i`: `(i / (E + 1)) % 4`. A pixel draws only copy 0
/// of its tile (`Grid::cell`), whose index is a multiple of `E + 1`, so `i % 4` would draw only some of the `n`; this
/// steps `n` once per tile, and the drawn samples cover `n` = 0, 1, 2 and 3.
fn steps_n(grid: Grid, i: u32) -> u32 {
    (i / (grid.e + 1)) % 4
}

/// The tick of `n` landings at the context's tick 0.001, 125 ticks a landing: the landing's own tick, but `n = 1` at
/// the last tick before landing 2, the boundary of `n ≥ 2` from below.
fn landing_tick(n: u32) -> u32 {
    n * 125 + if n == 1 { 124 } else { 0 }
}

/// A set where sample `i` has `t_end_step` the [`landing_tick`] of the `n` of the diffusion slope, [`steps_n`], or of
/// `n` for every sample.
fn steps_set(grid: Grid, n: Option<u32>) -> Synthetic {
    let mut set = Synthetic::flat(grid, 0);
    for i in 0..grid.sample_count() {
        set.sample(i)
            .times(landing_tick(n.unwrap_or(steps_n(grid, i))), 0);
    }
    set
}

/// Each pixel's `diffusion_valid` is the predicate `n ≥ 2` over its sample's `n` = [`steps_n`] (R-245; payload §6's
/// `diffusion_slope_valid`; colour_composition §3).
fn check_diffusion_validity(grid: Grid, image: &Image) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let i = grid.cell(x, y).sample;
            let n = steps_n(grid, i);
            assert_eq!(
                image.words(x, y)[0],
                u32::from(n >= 2),
                "pixel ({x}, {y}): sample {i}'s diffusion_valid is not n >= 2 for n = {n}"
            );
        }
    }
}

#[test]
fn ctx_lanes_diffusion_validity_is_n_at_least_2() {
    let g = grid();
    let (width, height) = g.target();
    let drawn: std::collections::BTreeSet<u32> = (0..height)
        .flat_map(|y| (0..width).map(move |x| steps_n(g, g.cell(x, y).sample)))
        .collect();
    assert_eq!(
        drawn,
        (0..4).collect(),
        "the drawn samples must cover n = 0, 1, 2 and 3, the boundary n = 1 of n >= 2 included"
    );
    let image = draw_words(
        &gpu(),
        &steps_set(g, None),
        &context(g),
        DIFFUSION_VALIDITY_VIEW,
    );
    check_diffusion_validity(g, &image);
}

negative_control!(
    ctx_lanes_diffusion_validity_is_n_at_least_2,
    "a set whose every sample has n = 2 is valid where the stepped n is not",
    expected = "diffusion_valid is not n >= 2",
    {
        let g = grid();
        let image = draw_words(
            &gpu(),
            &steps_set(g, Some(2)),
            &context(g),
            DIFFUSION_VALIDITY_VIEW,
        );
        check_diffusion_validity(g, &image)
    }
);

/// The word validity view: `word_valid` and `last_symbol_valid`, each 0 or 1.
const WORD_VALIDITY_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(select(0u, 1u, l.validity.word_valid), select(0u, 1u, l.validity.last_symbol_valid), 0u, 0u);
}";

/// The `length_raw` that [`lengths_set`] gives sample `i`, stepped once per tile as [`steps_n`] steps `n`: the empty
/// word 0, 1, the capacity 76, and the truncation sentinel 127 (render contract Part 1, `fgw_length_raw`).
fn length_raw(grid: Grid, i: u32) -> u32 {
    [0, 1, 76, 127][steps_n(grid, i) as usize]
}

/// A set where sample `i`'s word has `length_raw` = [`length_raw`], or `len` for every sample: a valid length through
/// `fgw_pack`, the sentinel 127 written into `.w` bits 25–31 whole.
fn lengths_set(grid: Grid, len: Option<u32>) -> Synthetic {
    let mut set = Synthetic::flat(grid, 0);
    for i in 0..grid.sample_count() {
        let l = len.unwrap_or(length_raw(grid, i));
        let mut s = set.sample(i);
        if l == 127 {
            s.word_raw([0, 0, 0, 127 << 25]);
        } else {
            s.word([0; 4], l);
        }
    }
    set
}

/// Each pixel's `word_valid` is `fgw_reduced_length_valid`, `length_raw != 127` (a truncated word is invalid, the
/// empty word valid), and its `last_symbol_valid` is `sd_last_symbol_valid`, `length_raw >= 1 && length_raw != 127`
/// (render contract Part 1).
fn check_word_validity(grid: Grid, image: &Image) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let i = grid.cell(x, y).sample;
            let l = length_raw(grid, i);
            assert_eq!(
                image.words(x, y)[..2],
                [u32::from(l != 127), u32::from(l >= 1 && l != 127)],
                "pixel ({x}, {y}): sample {i}'s word validity is not the truncation sentinel's for length_raw {l}"
            );
        }
    }
}

#[test]
fn ctx_lanes_word_validity_is_not_truncated() {
    let g = grid();
    let (width, height) = g.target();
    let drawn: std::collections::BTreeSet<u32> = (0..height)
        .flat_map(|y| (0..width).map(move |x| length_raw(g, g.cell(x, y).sample)))
        .collect();
    assert_eq!(
        drawn,
        [0, 1, 76, 127].into(),
        "the drawn samples must cover length_raw 0, 1, 76 and the sentinel 127"
    );
    let image = draw_words(
        &gpu(),
        &lengths_set(g, None),
        &context(g),
        WORD_VALIDITY_VIEW,
    );
    check_word_validity(g, &image);
}

negative_control!(
    ctx_lanes_word_validity_is_not_truncated,
    "a set whose every word has length 1 is valid where the stepped length is truncated or empty",
    expected = "word validity is not the truncation sentinel's",
    {
        let g = grid();
        let image = draw_words(
            &gpu(),
            &lengths_set(g, Some(1)),
            &context(g),
            WORD_VALIDITY_VIEW,
        );
        check_word_validity(g, &image)
    }
);

/// `headless::render` over `target` with an empty module: the error, if it returns one.
fn render_empty(h: &GpuHarness, target: Target) -> Option<String> {
    let draw = Draw {
        module: "",
        entry: "",
        layouts: &[],
        groups: &[],
    };
    headless::render(h.device(), h.queue(), &draw, target).err()
}

/// A target with no texel, by a zero width, a zero height, or a format with no single-plane texel, is refused before
/// anything is drawn: [`headless::render`] returns the empty-target error.
fn check_empty_target(h: &GpuHarness, target: Target) {
    let err = render_empty(h, target);
    assert!(
        err.as_deref()
            .is_some_and(|e| e.contains("has no texel to read back")),
        "{target:?} is not refused as an empty target: {err:?}"
    );
}

#[test]
fn headless_empty_target_is_refused() {
    let h = gpu();
    let rgba = wgpu::TextureFormat::Rgba32Uint;
    for (width, height, format) in [
        (0, 4, rgba),
        (4, 0, rgba),
        (0, 0, rgba),
        (4, 4, wgpu::TextureFormat::Depth24PlusStencil8),
    ] {
        check_empty_target(
            &h,
            Target {
                width,
                height,
                format,
            },
        );
    }
}

negative_control!(
    headless_empty_target_is_refused,
    "a 4 × 4 Rgba32Uint target has texels, and is not refused as empty",
    expected = "is not refused as an empty target",
    check_empty_target(
        &gpu(),
        Target {
            width: 4,
            height: 4,
            format: wgpu::TextureFormat::Rgba32Uint,
        },
    )
);

/// The uv view: `ctx.tile.uv` and `ctx.quad.uv`, as bits.
const UV_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.tile.uv), bitcast<vec2<u32>>(l.quad.uv));
}";

/// Each pixel's `ctx.tile.uv` is its centre's position in its tile, in [0, 1]², from the bottom-left, Y-up, and
/// `ctx.quad.uv = (vec2(i, j) + ctx.tile.uv) / N` (colour_composition §3; REQ-COL-056).
fn check_uv(grid: Grid, image: &Image) {
    let (width, height) = grid.target();
    let t = grid.tile_px as f32;
    for y in 0..height {
        for x in 0..width {
            let c = grid.cell(x, y);
            let w = image.words(x, y);
            let got = [f32::from_bits(w[0]), f32::from_bits(w[1])];
            let quad = [f32::from_bits(w[2]), f32::from_bits(w[3])];
            let up = [x as f32 + 0.5, height as f32 - (y as f32 + 0.5)];
            let (x0, _, _, y1) = grid.tile_pixels(c.quad_xy, c.tile_xy);
            let want = [(up[0] - x0 as f32) / t, (up[1] - (height - y1) as f32) / t];
            for k in 0..2 {
                assert!(
                    (got[k] - want[k]).abs() < 1e-6 && (0.0..=1.0).contains(&got[k]),
                    "pixel ({x}, {y}): ctx.tile.uv {got:?} is not {want:?}"
                );
                let q = (c.tile_xy[k] as f32 + got[k]) / grid.n as f32;
                assert!(
                    (quad[k] - q).abs() < 1e-6,
                    "pixel ({x}, {y}): ctx.quad.uv {quad:?} is not (tile + ctx.tile.uv) / N"
                );
            }
        }
    }
}

#[test]
fn ctx_lanes_tile_uv_is_within_tile_y_up() {
    let g = grid();
    let image = draw_words(&gpu(), &Synthetic::flat(g, 0), &context(g), UV_VIEW);
    check_uv(g, &image);
    // The picture is not symmetric under a Y flip, so the check sees a Y-down `v` (its control).
    assert_ne!(
        flipped(&image),
        image,
        "the uv picture is symmetric under a Y flip"
    );
}

negative_control!(
    ctx_lanes_tile_uv_is_within_tile_y_up,
    "the uv drawn with its rows reversed, a Y-down v, fails the check",
    expected = "is not",
    {
        let g = grid();
        let image = draw_words(&gpu(), &Synthetic::flat(g, 0), &context(g), UV_VIEW);
        check_uv(g, &flipped(&image))
    }
);

/// The sample-count view: `ctx.quad.sample_count`.
const SAMPLE_COUNT_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(l.quad.sample_count, 0u, 0u, 0u);
}";

/// Each pixel's `ctx.quad.sample_count` is `want`.
fn check_sample_count(grid: Grid, image: &Image, want: u32) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            assert_eq!(
                image.words(x, y)[0],
                want,
                "pixel ({x}, {y}): ctx.quad.sample_count is not the quad's valid sample count"
            );
        }
    }
}

/// `ctx.quad.sample_count` is dd_generation_root §3.7's `valid_sample_count`, decoded of N², as the harness sets it
/// (13 of the grid's 16), not a geometric count such as N²(E + 1).
#[test]
fn ctx_lanes_quad_sample_count_is_the_valid_sample_count() {
    let g = grid();
    let ctx = context(g);
    assert!(ctx.valid_sample_count < g.n * g.n);
    let image = draw_words(&gpu(), &Synthetic::flat(g, 0), &ctx, SAMPLE_COUNT_VIEW);
    check_sample_count(g, &image, ctx.valid_sample_count);
}

negative_control!(
    ctx_lanes_quad_sample_count_is_the_valid_sample_count,
    "the lane checked against N²(E + 1), the geometric count of samples with copies, fails",
    expected = "is not the quad's valid sample count",
    {
        let g = grid();
        let image = draw_words(
            &gpu(),
            &Synthetic::flat(g, 0),
            &context(g),
            SAMPLE_COUNT_VIEW,
        );
        check_sample_count(g, &image, g.n * g.n * (g.e + 1))
    }
);

// ── REQ-TOOL-014: a CPU-filled set uploads and renders ─────────────────────────────────────────────────────────

/// A set with hand-chosen values per sample and per quad: `E_0`, `state`/`detail`, `t_end_step`, the word's `x` and
/// `ICDescriptor`'s `K_0` and `m1` from the sample's index; each quad's depth, impurity and state from its index.
fn filled(grid: Grid) -> Synthetic {
    let mut set = Synthetic::flat(grid, 0);
    for i in 0..grid.sample_count() {
        set.sample(i)
            .E_0(-0.5 - i as f32)
            .state(i % 6)
            .detail(i % 4)
            .times(i % 1000, 0)
            .word([i * 7 + 1, 0, 0, 0], 3);
        let ic = set.ic(i);
        ic.K_0 = 0.25 * i as f32;
        ic.m1 = 0.5;
    }
    for q in 0..grid.quad_count() {
        set.quad(q)
            .u32("quad_depth", q + 3)
            .and_then(|s| s.f32("outcome_impurity", 0.125 * q as f32))
            .and_then(|s| s.u32("quad_state", q % 5))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    set
}

const FILLED_VIEWS: [&str; 2] = [
    "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<u32>(rc.sample.E_0), rc.sample.state | (rc.sample.detail << 8u), bitcast<u32>(rc.ic.K_0),
        rc.quad.quad_depth);
}",
    "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<u32>(l.quad.impurity), l.payload.t_end_step, l.payload.word.x,
        bitcast<u32>(l.payload.m1) ^ l.quad.state);
}",
];

/// Each pixel shows its sample's and its quad's values as `filled(grid)` wrote them, through `RenderContext` (view 0)
/// and through the lanes (view 1).
fn check_filled(grid: Grid, images: &[Image; 2], shift: u32) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let c = grid.cell(x, y);
            let (i, q) = (c.sample + shift, c.quad);
            let want = [
                [
                    (-0.5 - i as f32).to_bits(),
                    (i % 6) | ((i % 4) << 8),
                    (0.25 * i as f32).to_bits(),
                    q + 3,
                ],
                [
                    (0.125 * q as f32).to_bits(),
                    i % 1000,
                    i * 7 + 1,
                    0.5f32.to_bits() ^ (q % 5),
                ],
            ];
            for (v, image) in images.iter().enumerate() {
                assert_eq!(
                    image.words(x, y),
                    want[v],
                    "pixel ({x}, {y}), view {v}: the rendered values are not the CPU-filled set's"
                );
            }
        }
    }
}

fn draw_filled(h: &GpuHarness, g: Grid) -> [Image; 2] {
    let set = filled(g);
    FILLED_VIEWS.map(|v| draw_words(h, &set, &context(g), v))
}

#[test]
fn synthetic_upload_renders_the_render_context() {
    let g = grid();
    check_filled(g, &draw_filled(&gpu(), g), 0);
}

negative_control!(
    synthetic_upload_renders_the_render_context,
    "the set checked one sample along fails",
    expected = "the rendered values are not the CPU-filled set's",
    {
        let g = grid();
        check_filled(g, &draw_filled(&gpu(), g), 1)
    }
);

/// The stain: the built-in source of `E_0` into a colour that writes `-E_0 / 16` to red, the pass-through combiner and
/// OUT, assembled through the one entry point (render contract Part 2).
fn e0_stain() -> String {
    let node = |kind, occupant, inputs: &[Option<usize>]| Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    };
    let colour =
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(-ctx.inputs[0].x / 16.0, 0.0, 0.0); }";
    let stain = Stain::new(vec![
        node(Kind::Source, Occupant::Field("E_0".into()), &[]),
        node(Kind::Map, Occupant::Custom(colour.into()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ])
    .unwrap_or_else(|e| panic!("{e}"));
    let fragment = assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    bind::stain_module(&fragment.source)
}

/// A set whose sample `i` has `E_0 = -(i mod 16)`, so red is `(i mod 16) / 16`.
fn ramp(grid: Grid) -> Synthetic {
    let mut set = Synthetic::flat(grid, 0);
    for i in 0..grid.sample_count() {
        set.sample(i).E_0(-((i % 16) as f32));
    }
    set
}

/// Each pixel's red is its tile's sample's `(i mod 16) / 16` in 8-bit unorm, `shift` samples along for a control.
fn check_ramp(grid: Grid, image: &Image, shift: u32) {
    let (width, height) = grid.target();
    for y in 0..height {
        for x in 0..width {
            let i = grid.cell(x, y).sample + shift;
            let want = ((i % 16) as f32 / 16.0 * 255.0).round() as i32;
            let texel = image.texel(x, y);
            assert!(
                (i32::from(texel[0]) - want).abs() <= 1 && texel[1] == 0 && texel[3] == 255,
                "pixel ({x}, {y}): the screen does not colour the hand-filled buffer: {texel:?}, red {want}"
            );
        }
    }
}

#[test]
fn synthetic_upload_renders_an_assembled_stain() {
    let g = grid();
    let image = draw(
        &gpu(),
        &ramp(g),
        &context(g),
        &e0_stain(),
        bind::STAIN_ENTRY,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    check_ramp(g, &image, 0);
}

negative_control!(
    synthetic_upload_renders_an_assembled_stain,
    "the ramp checked one sample along fails",
    expected = "the screen does not colour the hand-filled buffer",
    {
        let g = grid();
        let image = draw(
            &gpu(),
            &ramp(g),
            &context(g),
            &e0_stain(),
            bind::STAIN_ENTRY,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        check_ramp(g, &image, 1)
    }
);

mod synthetic_fields {
    use std::path::{Path, PathBuf};

    use ledger::gen::prelude;
    use naga::TypeInner;
    use render::assemble::{
        self, AssembleError, Kind, Node, Occupant, Shape, Stain, Tier, UniformType,
    };
    use render::debug_bake::ViewGenerator;
    use render::registry::{self, Catalogue, Category, Entry, RegistryError};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    /// Render contract Part 6's `ICDescriptor` row, "all 12", read from `ctx.ic`.
    const IC: [&str; 12] = [
        "m0",
        "m1",
        "m2",
        "q_mass",
        "rho_mag",
        "lambda_mag",
        "rho_ratio",
        "rho_angle",
        "K_0",
        "V_0",
        "virial_ratio",
        "r_min_pair_0",
    ];

    /// Lowering Part 3a's canonical quiet NaN.
    const QNAN: u32 = 0x7FC0_0000;

    const BASE: Tier = Tier {
        has_ftle: false,
        has_word: true,
    };

    fn ledger_fields() -> Vec<&'static str> {
        ledger::layout()
            .entries
            .iter()
            .map(|e| e.name.expect("named"))
            .collect()
    }

    /// The fields the requirement's template colours, from the ledger's §3.8 metadata alone: a scalar field of scale `lin`, `log`,
    /// `cyclic` or `diverging` with no ledger `floor` (the drifts keep 's view).
    fn numeric_fields() -> Vec<&'static str> {
        use ledger::schema::{FieldType, Scale};
        ledger::gen::validate(&ledger::layout())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter(|e| {
                !matches!(e.ty, FieldType::Vector { .. })
                    && e.floor.is_none()
                    && matches!(
                        e.scale,
                        Scale::Lin | Scale::Log | Scale::Cyclic | Scale::Diverging
                    )
            })
            .map(|e| e.name)
            .collect()
    }

    fn render_dir() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    // ── every generated view is a debug registry entry ───────────────────────────────────────────────────

    /// `entries` hold, for each ledger field, exactly one debug entry of the `colour` slot whose source is its generated
    /// file, with no uniforms but a numeric view's two and the one default input; and no generated entry for
    /// anything else.
    fn check_registry(entries: &[Entry]) {
        let fields = ledger_fields();
        for f in &fields {
            let id = format!("debug/generated/{f}");
            let found: Vec<&Entry> = entries.iter().filter(|e| e.id == id).collect();
            assert!(!found.is_empty(), "no registry entry for `{f}`'s view");
            assert_eq!(found.len(), 1, "two registry entries for `{f}`'s view");
            let e = found[0];
            assert_eq!(e.category, Category::Debug, "`{id}` is not tagged debug");
            assert_eq!(e.slot, Shape::Colour, "`{id}`'s slot is not colour");
            let file = render_dir().join(format!("frag/debug/generated/{f}.wgsl"));
            let text = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert_eq!(e.source, text, "`{id}`'s source is not its file");
            // a numeric view declares its `RANGE_AUTO` (u32, [0, 1]) and `u_range` (vec2<f32>);
            // every other view declares none.
            type Declared<'a> = (&'a str, UniformType, Option<(f64, f64)>);
            let uniforms: Vec<Declared> = e
                .uniform_schema
                .iter()
                .map(|u| (u.name.as_str(), u.ty, u.range))
                .collect();
            if numeric_fields().contains(f) {
                assert_eq!(
                    uniforms,
                    [
                        ("RANGE_AUTO", UniformType::U32, Some((0.0, 1.0))),
                        ("u_range", UniformType::Vec2, None)
                    ],
                    "`{id}`, a numeric view, does not declare RANGE_AUTO and u_range alone"
                );
            } else if *f == "energy_drift" || *f == "Lz_drift" {
                // The drift views' compaction, palette, `lin` range and floors, and no other view's.
                let names: Vec<&str> = uniforms.iter().map(|u| u.0).collect();
                let mut want = vec!["COMPACTION", "PALETTE", "LIN_R", "EPS_E"];
                if *f == "Lz_drift" {
                    want.push("EPS_L");
                }
                assert_eq!(names, want, "`{id}`, a drift view, declares other uniforms");
            } else {
                assert!(uniforms.is_empty(), "`{id}` declares uniforms");
            }
            assert_eq!(
                e.input_domains.len(),
                1,
                "`{id}` has not the one default input"
            );
        }
        for e in entries
            .iter()
            .filter(|e| e.id.starts_with("debug/generated/"))
        {
            let f = &e.id["debug/generated/".len()..];
            assert!(
                fields.contains(&f),
                "a generated entry `{}` is no ledger field",
                e.id
            );
        }
        let catalogue = Catalogue::new(entries);
        let mut got: Vec<&str> = catalogue.fields();
        got.sort_unstable();
        let mut want = fields.clone();
        want.sort_unstable();
        assert_eq!(got, want, "the catalogue's fields are not the ledger's");
    }

    #[test]
    fn every_ledger_field_is_a_debug_colour_entry() {
        let entries = registry::registry().unwrap_or_else(|e| panic!("{e}"));
        for f in IC.iter().chain(&["r_sh", "p_sh"]) {
            assert!(ledger_fields().contains(f), "`{f}` is not a ledger field");
        }
        check_registry(&entries);
    }

    negative_control!(
        every_ledger_field_is_a_debug_colour_entry,
        "a registry missing `r_sh`'s view is caught",
        expected = "no registry entry for `r_sh`'s view",
        {
            let entries: Vec<Entry> = registry::registry()
                .unwrap_or_else(|e| panic!("{e}"))
                .into_iter()
                .filter(|e| e.id != "debug/generated/r_sh")
                .collect();
            check_registry(&entries)
        }
    );

    /// A generated view mis-tagged as a slot occupant is caught.
    #[cfg(feature = "controls")]
    mod every_ledger_field_is_a_debug_colour_entry_tag {
        use super::*;

        negative_control!(
            every_ledger_field_is_a_debug_colour_entry,
            "a `K_0` view not tagged debug is caught",
            expected = "`debug/generated/K_0` is not tagged debug",
            {
                let entries: Vec<Entry> = registry::registry()
                    .unwrap_or_else(|e| panic!("{e}"))
                    .into_iter()
                    .map(|mut e| {
                        if e.id == "debug/generated/K_0" {
                            e.category = Category::Slot;
                        }
                        e
                    })
                    .collect();
                check_registry(&entries)
            }
        );
    }

    /// A numeric view declaring no uniforms (the pre- view) is caught.
    #[cfg(feature = "controls")]
    mod every_ledger_field_is_a_debug_colour_entry_numeric {
        use super::*;

        negative_control!(
            every_ledger_field_is_a_debug_colour_entry,
            "an `ftle` view without RANGE_AUTO and u_range is caught",
            expected =
                "`debug/generated/ftle`, a numeric view, does not declare RANGE_AUTO and u_range alone",
            {
                let entries: Vec<Entry> = registry::registry()
                    .unwrap_or_else(|e| panic!("{e}"))
                    .into_iter()
                    .map(|mut e| {
                        if e.id == "debug/generated/ftle" {
                            e.uniform_schema.clear();
                        }
                        e
                    })
                    .collect();
                check_registry(&entries)
            }
        );
    }

    /// A fresh scratch directory under the test target's temporary directory.
    fn scratch(case: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = validation::scratch_path!(format!(
            "qa_m1_08_{case}_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (rel, text) in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().expect("a parent")).expect("a directory");
            std::fs::write(&p, text).expect("a file");
        }
    }

    /// The scan of `files` written into a fresh render crate.
    fn scan_of(files: &[(&str, &str)]) -> Result<Vec<Entry>, RegistryError> {
        let root = scratch("scan");
        write(&root, files);
        let got = registry::scan(&root);
        let _ = std::fs::remove_dir_all(&root);
        got
    }

    const HAND_DEBUG: &str =
        "// A hand-written debug view (gui_state_contract §3: quad-depth heatmap and the like).\n\
    fn value(ctx: Ctx) -> f32 { handles_validity(); return ctx.sample.d_min; }\n";
    const GENERATED: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.ic.m0); }\n";
    const PLAIN: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }\n";

    /// A hand-written debug brightness (at `debug_dir`), a plain colour and a generated view surface through one scan,
    /// each with its slot and category.
    fn check_one_scan(debug_dir: &str) {
        let hand = format!("shaders/wgsl/frag/{debug_dir}/qa_depth.wgsl");
        let got = scan_of(&[
            (&hand, HAND_DEBUG),
            ("shaders/wgsl/frag/colour/qa_plain.wgsl", PLAIN),
            ("frag/debug/generated/qa_view.wgsl", GENERATED),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let find = |id: &str| {
            got.iter()
                .find(|e| e.id == id)
                .map(|e| (e.slot, e.category))
                .unwrap_or_else(|| {
                    panic!(
                        "no entry `{id}` in {:?}",
                        got.iter().map(|e| &e.id).collect::<Vec<_>>()
                    )
                })
        };
        assert_eq!(find("debug/qa_depth"), (Shape::Value, Category::Debug));
        assert_eq!(find("colour/qa_plain"), (Shape::Colour, Category::Slot));
        assert_eq!(
            find("debug/generated/qa_view"),
            (Shape::Colour, Category::Debug)
        );
        assert_eq!(got.len(), 3, "the scan has other entries");
    }

    #[test]
    fn hand_written_and_generated_debug_share_one_scan() {
        check_one_scan("debug");
    }

    negative_control!(
        hand_written_and_generated_debug_share_one_scan,
        "a hand-written view outside `debug/` is not a debug entry",
        expected = "no entry `debug/qa_depth`",
        check_one_scan("brightness")
    );

    /// The scan refuses a debug file defining two slot functions or none, and a file under no slot directory.
    fn check_scan_refusals(two: &str) {
        match scan_of(&[("shaders/wgsl/frag/debug/qa_two.wgsl", two)]) {
            Err(RegistryError::DebugSlot(p, kinds)) => {
                assert!(
                    p.ends_with("qa_two.wgsl"),
                    "the refusal names {}",
                    p.display()
                );
                assert_eq!(kinds.len(), 2, "the slot functions found: {kinds:?}");
            }
            other => panic!("a debug file defining two slot functions: {other:?}"),
        }
        let none = "fn helper() -> f32 { return 1.0; }\n// fn colour(ctx: Ctx) -> vec3<f32>\n";
        assert!(
            matches!(
                scan_of(&[("frag/debug/generated/qa_none.wgsl", none)]),
                Err(RegistryError::DebugSlot(_, ref k)) if k.is_empty()
            ),
            "a generated view defining no slot function (one only in a comment) is not refused"
        );
        assert!(
            matches!(
                scan_of(&[("shaders/wgsl/frag/qa_loose.wgsl", PLAIN)]),
                Err(RegistryError::NoSlot(_))
            ),
            "a file in no slot directory is not refused"
        );
    }

    #[test]
    fn scan_refuses_ambiguous_debug_and_unslotted_files() {
        check_scan_refusals(&format!("{PLAIN}{HAND_DEBUG}"));
    }

    negative_control!(
        scan_refuses_ambiguous_debug_and_unslotted_files,
        "a debug file with one slot function is not refused",
        expected = "a debug file defining two slot functions: Ok",
        check_scan_refusals(PLAIN)
    );

    // ── : each view assembles reading only its own field ─────────────────────────────────────────

    /// What `field`'s view reads, the gates the payload names included.
    fn expected_fields(field: &str, word_fields: &[&str]) -> Vec<String> {
        if IC.contains(&field) {
            vec![format!("ic.{field}")]
        } else if word_fields.contains(&field) {
            vec!["word.w".to_owned()]
        } else if field == "detail" {
            // `detail` is the union keyed by `state` (payload §2; render contract Part 6, "`detail` (union keyed by
            // state)"; the requirements): its view reads its key too, and nothing else.
            vec!["detail".to_owned(), "state".to_owned()]
        } else if field == "last_symbol" {
            // `last_symbol` has no in-band "none" code: it is meaningful iff `length ≥ 1 && length ≠ 127` (payload §2),
            // so its view also reads the word's `.w`, where the length is, and nothing else.
            vec!["last_symbol".to_owned(), "word.w".to_owned()]
        } else if field == "energy_drift" {
            // The drift views: each also reads its suspect predicates' latches and its
            // reference, its neutral band's reads, the rounding's own scale: `r`, `p` and, for the
            // energy, the masses; and `state`, its failed-sample gate (a failed sample's reference is a failed-state value,
            // payload §1); and nothing else.
            // The energy predicate's latch is the regularised drift's, `dE_reg_max`.
            vec![
                "E_0",
                "dE_reg_max",
                "dLz_max",
                "energy_drift",
                "ic.m0",
                "ic.m1",
                "ic.m2",
                "p",
                "r",
                "state",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        } else if field == "Lz_drift" {
            vec![
                "E_0",
                "Lz_0",
                "Lz_drift",
                "dE_reg_max",
                "dLz_max",
                "p",
                "r",
                "state",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        } else {
            vec![field.to_owned()]
        }
    }

    fn word_fields() -> Vec<&'static str> {
        ledger::layout()
            .entries
            .iter()
            .filter(|e| {
                matches!(
                    e.location,
                    Some(ledger::schema::Location::Packed { word: "fgw_w", .. })
                )
            })
            .map(|e| e.name.expect("named"))
            .collect()
    }

    /// Each view, baked into a stain (`Catalogue`'s `ViewGenerator`), assembles at the full and the base tier with the
    /// field set `want(field)`.
    fn check_views_assemble(want: &dyn Fn(&str) -> Vec<String>) {
        let entries = registry::registry().unwrap_or_else(|e| panic!("{e}"));
        let cat = Catalogue::new(&entries);
        for f in ledger_fields() {
            let nodes: Vec<Node> = cat.view(f).unwrap_or_else(|| panic!("no view of `{f}`"));
            let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("`{f}`: {e}"));
            for tier in [Tier::FULL, BASE] {
                let got = assemble::assemble(&stain, tier)
                    .unwrap_or_else(|e| panic!("`{f}` at {tier:?}: {e}"));
                assert_eq!(
                    got.fields,
                    want(f),
                    "`{f}`'s view at {tier:?} does not read exactly its own field"
                );
            }
        }
    }

    #[test]
    fn each_view_assembles_reading_only_its_field() {
        let words = word_fields();
        check_views_assemble(&|f| expected_fields(f, &words));
    }

    negative_control!(
        each_view_assembles_reading_only_its_field,
        "a `V_0` view held to reading `ic.K_0` too reads less than that",
        expected = "`V_0`'s view at",
        {
            let words = word_fields();
            check_views_assemble(&|f| {
                let mut w = expected_fields(f, &words);
                if f == "V_0" {
                    w.insert(0, "ic.K_0".to_owned());
                }
                w
            })
        }
    );

    // ── : the assembler's refusals ─────────────────────────────────────────────────────────────────────

    fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    /// The backbone: the `d_min` source into a colour of `colour`, the pass-through combiner, `OUT`.
    fn stain_of(colour: &str) -> Result<Stain, AssembleError> {
        Stain::new(vec![
            node(Kind::Source, Occupant::Field("d_min".into()), &[]),
            node(Kind::Map, Occupant::Custom(colour.to_owned()), &[Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(1), None],
            ),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ])
    }

    /// Each colour of `named` is refused for naming the read side's `ICDescriptor` buffer or readers, the refusal naming
    /// it; a stain reading `ctx.ic.K_0` or the shadow is refused at a field set missing it, and assembles at one holding it.
    fn check_ic_refusals(named: &[(&str, &str)]) {
        for (name, body) in named {
            let colour =
                format!("fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); {body} }}");
            let got = stain_of(&colour).and_then(|s| assemble::assemble(&s, Tier::FULL));
            match got {
                Ok(_) => panic!("a colour naming `{name}` was not refused"),
                Err(e) => assert!(
                    e.to_string().contains(&format!("`{name}`")),
                    "the refusal of `{name}` does not name it: {e}"
                ),
            }
        }
        let k0 = stain_of(
            "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.ic.K_0); }",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        for fields in [&["d_min"][..], &["d_min", "ic.V_0"]] {
            assert_eq!(
                assemble::assemble_reading(&k0, Tier::FULL, fields).err(),
                Some(AssembleError::UnfilledField("ic.K_0".into())),
                "a stain reading ctx.ic.K_0 at {fields:?}"
            );
        }
        assemble::assemble_reading(&k0, Tier::FULL, &["d_min", "ic.K_0"])
            .unwrap_or_else(|e| panic!("the stain at its own fields: {e}"));
        let sh =
            stain_of("fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.sample.r_sh[1].y); }")
                .unwrap_or_else(|e| panic!("{e}"));
        for tier in [Tier::FULL, BASE] {
            assert_eq!(
                assemble::assemble_reading(&sh, tier, &["d_min", "p_sh"]).err(),
                Some(AssembleError::UnfilledField("r_sh".into())),
                "a stain reading the shadow r_sh at {tier:?}"
            );
        }
    }

    const IC_NAMED: [(&str, &str); 4] = [
        ("ic_buffer", "return vec3<f32>(ic_buffer[0u].m0);"),
        ("ic_read", "return vec3<f32>(ic_read(0u).m0);"),
        ("ic_read_m0", "return vec3<f32>(ic_read_m0(0u));"),
        (
            "ic_read_rho_angle",
            "let ic_read_rho_angle = ctx.ic.rho_angle; return vec3<f32>(ic_read_rho_angle);",
        ),
    ];

    #[test]
    fn assembler_refuses_unfilled_or_bypassing_ic_reads() {
        check_ic_refusals(&IC_NAMED);
    }

    negative_control!(
        assembler_refuses_unfilled_or_bypassing_ic_reads,
        "a colour reading `ctx.ic.m0` as the contract says is not refused",
        expected = "a colour naming `ctx` was not refused",
        check_ic_refusals(&[("ctx", "return vec3<f32>(ctx.ic.m0);")])
    );

    // ──  drawn per sample ──────────────────────────────────────────────────────────────────────────────

    /// Samples drawn, one per pixel of a 4 × 1 target.
    const N: u32 = 4;

    const DRAW_ENTRY: &str = r"
    @fragment
    fn qa_draw(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        let i = u32(pos.x);
        let rgb = shade_sample(i, pos.xy, 0.25, vec3<f32>(1.0, 1.0, 2.0), ReadParams(0.125, 0.0625, 16u, 1000u, 0.125));
        return vec4<u32>(bitcast<vec3<u32>>(rgb), i);
    }
    ";

    const DRAW_COLOUR: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.ic.rho_angle, ctx.ic.K_0, ctx.sample.r_sh[1].y); }";

    /// The named struct's size in words and member word offsets, from naga's layout of `source`.
    fn layout(source: &str, name: &str) -> (usize, Vec<(String, usize)>) {
        let m = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        let (_, ty) = m
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no struct `{name}`"));
        let TypeInner::Struct { members, span } = &ty.inner else {
            panic!("`{name}` is not a struct");
        };
        (
            *span as usize / 4,
            members
                .iter()
                .map(|mb| (mb.name.clone().unwrap_or_default(), mb.offset as usize / 4))
                .collect(),
        )
    }

    fn at(members: &[(String, usize)], n: &str) -> usize {
        members
            .iter()
            .find(|(m, _)| m == n)
            .map(|(_, o)| *o)
            .unwrap_or_else(|| panic!("no member `{n}`"))
    }

    fn rho_angle(i: u32) -> f32 {
        0.125 * (i + 1) as f32
    }
    fn k0(i: u32) -> f32 {
        -((i + 1) as f32)
    }
    fn r_sh_1y(i: u32) -> f32 {
        0.5 * (i + 1) as f32 + 0.03125
    }

    /// Draws the stain reading `ctx.ic.rho_angle`, `ctx.ic.K_0` and `ctx.sample.r_sh[1].y` per sample at `tier`, the
    /// descriptors given in sample order `order`, and checks each pixel shows its own sample's stored values, the shadow
    /// NaN at the base tier.
    fn check_drawn(order: &[u32]) {
        let h = GpuHarness::new().expect("a GPU device");
        let stain = stain_of(DRAW_COLOUR).unwrap_or_else(|e| panic!("{e}"));
        for tier in [Tier::FULL, BASE] {
            let f = assemble::assemble(&stain, tier).unwrap_or_else(|e| panic!("{e}"));
            let source = f.source + DRAW_ENTRY;
            let variant = if tier.has_ftle {
                "SimStateFTLE"
            } else {
                "SimStateBase"
            };
            let (s_words, s_members) = layout(&source, variant);
            let (i_words, i_members) = layout(&source, "ICDescriptor");
            let mut state = vec![0u32; s_words * N as usize];
            let mut ic = vec![0u32; i_words * N as usize];
            for i in 0..N {
                let base = s_words * i as usize;
                if tier.has_ftle {
                    // r_sh[1].y: the shadow's fourth component (payload §1, vec2-grouped).
                    state[base + at(&s_members, "r_sh") + 3] = r_sh_1y(i).to_bits();
                }
                let slot = i_words * order[i as usize] as usize;
                ic[slot + at(&i_members, "rho_angle")] = rho_angle(i).to_bits();
                ic[slot + at(&i_members, "K_0")] = k0(i).to_bits();
            }
            let word = vec![0u32; 4 * N as usize];
            let kernel = h
                .fragment(
                    &source,
                    "qa_draw",
                    &[
                        &[BindingKind::Uniform],
                        &[
                            BindingKind::Storage,
                            BindingKind::Storage,
                            BindingKind::Storage,
                        ],
                    ],
                    N,
                    1,
                )
                .unwrap_or_else(|e| panic!("{tier:?}: {e}"));
            let uniforms = prelude::uniform_words(0);
            let px = kernel
                .draw(&[&[&uniforms], &[&state, &word, &ic]])
                .unwrap_or_else(|e| panic!("{tier:?}: {e}"));
            for i in 0..N {
                let p = px[i as usize];
                assert_eq!(p[3], i, "pixel {i} shaded sample {}", p[3]);
                assert_eq!(
                    (p[0], p[1]),
                    (rho_angle(i).to_bits(), k0(i).to_bits()),
                    "{tier:?}: sample {i}'s ctx.ic is not its own stored descriptor"
                );
                let sh = if tier.has_ftle {
                    r_sh_1y(i).to_bits()
                } else {
                    QNAN
                };
                assert_eq!(
                    p[2], sh,
                    "{tier:?}: sample {i}'s r_sh[1].y is {:#010x}, not {sh:#010x}",
                    p[2]
                );
            }
        }
    }

    #[test]
    fn ctx_ic_and_shadow_drawn_per_sample() {
        check_drawn(&[0, 1, 2, 3]);
    }

    negative_control!(
        ctx_ic_and_shadow_drawn_per_sample,
        "descriptors stored in another sample order are not each sample's own",
        expected = "sample 0's ctx.ic is not its own stored descriptor",
        check_drawn(&[1, 0, 3, 2])
    );
}
