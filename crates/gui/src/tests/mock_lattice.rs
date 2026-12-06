//! `lattice_*` (REQ-GUI-412; R-685, R-689; `plan/adr/ADR-0001-mock-noise-integer-lattice.md`): the mock's noise reads its
//! corners by integer coordinates, so a corner two cells share is the same bits in both, on `PRIN_GPU_BACKEND`'s backend
//! (R-206). The tests append entry points to `noise_source()` (`lattice_controls.wgsl`), so the shipped functions run
//! rather than a copy, and read back bits through `Rgba32Uint`. Each check also runs on an input it must reject (R-176,
//! through `rejects`). Three are `#[ignore]`d, so CI's `lattice_` filter runs none of them: they report and assert
//! nothing (R-649, R-686).

use std::path::PathBuf;

use engine::contract::canvas::Canvas;
use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};
use naga::{BinaryOperator, Expression, Function, Handle, Literal, Module, ScalarKind};

use super::support::rejects;
use crate::layout::Placement;
use crate::mock::canvas::{noise_source, uniform_bytes, MockCanvas, CHART_BINDING, NO_INVALID};

/// The size the recorded baseline was taken at (`docs/contracts/principia_parity_contract.md` § 4).
const SIZE: [u32; 2] = [1236, 1031];
/// The binding of `lattice_case`, in group 0, past the stand-in's own.
const CASE_BINDING: u32 = 3;
/// The readback's format: bits, which nothing converts.
const BITS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;
/// The fbms the noise's corners are read on: `warp.x`'s and `warp.y`'s.
const WARPS: u32 = 2;
/// `fbm`'s octaves.
const OCTAVES: u32 = 5;
/// The corners' cell offsets, in `cell_corners`' order.
const OFFSETS: [[i32; 2]; 4] = [[0, 0], [1, 0], [0, 1], [1, 1]];
/// A pixel's neighbours: every pair of adjacent pixels once.
const NEIGHBOURS: [[isize; 2]; 4] = [[1, 0], [0, 1], [1, 1], [1, -1]];
/// The smallest step away from the neighbouring slopes that counts toward a jump line ([`jump_lines`]). Tolerance:
/// REQ-GUI-418 (calibrated), proposed, pending the M6 gate (R-71). `warp.x` and `warp.y` peak at 0.0009 when shipped, and
/// `n`, steep where the warp folds it, at 0.025 on short curved ridges.
const JUMP_STEP: f32 = 0.01;
/// How many adjacent pixels along a line must all hold such a step. Tolerance: REQ-GUI-418 (calibrated), proposed, pending
/// the M6 gate (R-71). A cell's edge at octave 3, the shortest whose jump stands above [`JUMP_STEP`]. `n`'s ridges bend
/// off a column sooner: at half this run the shipped field has 6 lines, so the shipped `n` set this value.
const JUMP_RUN: usize = 16;
/// The raw pre-colour threshold, fixed before the first compare run and not moved after it
/// (`docs/contracts/principia_parity_contract.md` § 4): one 8-bit level, in the field's raw units.
const RAW_THRESHOLD: f32 = 1.0 / 255.0;
/// Where the raw dumps go, unless the variable named here says otherwise.
const DUMP_VAR: &str = "PRIN_LATTICE_DUMP_DIR";

/// A view of the chart: its centre on `(z_α, z_β)` and its half-span, tilts 0.
#[derive(Clone, Copy, Debug)]
struct View {
    name: &'static str,
    centre: [f32; 2],
    half: f32,
}

/// The two views the defect was found at (`ADR-0001` § "Context"): centre 0/0 at ×0.77 and 0.18/0.41 at ×1.00.
const VIEWS: [View; 2] = [
    View {
        name: "0/0 ×0.77",
        centre: [0.0, 0.0],
        half: 1.0 / 0.77,
    },
    View {
        name: "0.18/0.41 ×1.00",
        centre: [0.18, 0.41],
        half: 1.0,
    },
];
/// The negative quadrant, where an unsigned cast of `floor` would flatten the noise (`ADR-0001` § "f32 range and the
/// cast"), and a far pan, `|z|` = 4e4, where the field steps but the corners must still agree.
const FURTHER: [View; 2] = [
    View {
        name: "negative quadrant",
        centre: [-40.0, -30.0],
        half: 1.0,
    },
    View {
        name: "far",
        centre: [4.0e4, 4.0e4],
        half: 1.0,
    },
];

/// One probe: a view, a warp and an octave.
#[derive(Clone, Copy, Debug)]
struct Case {
    view: View,
    warp: u32,
    octave: u32,
}

/// `views` × the warps × the octaves.
fn cases(views: &[View]) -> Vec<Case> {
    let mut all = Vec::new();
    for &view in views {
        for warp in 0..WARPS {
            for octave in 0..OCTAVES {
                all.push(Case { view, warp, octave });
            }
        }
    }
    all
}

/// Both view lists' cases.
fn every_case() -> Vec<Case> {
    cases(&[VIEWS.as_slice(), FURTHER.as_slice()].concat())
}

/// The shipped module with the test-only entry points.
fn lattice_source() -> String {
    format!(
        "{}\n{}",
        noise_source(),
        include_str!("lattice_controls.wgsl")
    )
}

/// [`lattice_source`] with `corners` in `cell_corners`' place, so `value_noise` and every entry point run on it.
fn control_source(corners: &str) -> String {
    const SHIPPED: &str = "fn cell_corners(";
    let source = lattice_source();
    assert_eq!(
        source.matches(SHIPPED).count(),
        1,
        "no shipped cell_corners"
    );
    format!(
        "{}\nfn cell_corners(c: vec2<i32>) -> vec4<f32> {{ return {corners}(c); }}\n",
        source.replace(SHIPPED, "fn shipped_cell_corners(")
    )
}

/// The adapter's device, and the pipelines and frames on it.
struct Rig {
    canvas: MockCanvas,
}

impl Rig {
    /// Opens the device and prints the adapter line the PR quotes.
    fn new() -> Self {
        let canvas = MockCanvas::new().expect("a GPU adapter for the mock's canvas");
        let info = canvas.context().adapter.get_info();
        println!(
            "lattice adapter: {} ({:?}), driver {} {}",
            info.name, info.backend, info.driver, info.driver_info
        );
        Self { canvas }
    }

    /// The backend's name, for the dump's file.
    fn backend(&self) -> String {
        format!("{:?}", self.canvas.context().adapter.get_info().backend).to_lowercase()
    }

    /// The pipeline of `entry` in `source`, on two [`BITS`] targets.
    fn pipeline(&self, source: &str, entry: &str) -> wgpu::RenderPipeline {
        let device = &self.canvas.context().device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lattice"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lattice"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(BITS.into()), Some(BITS.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    /// A uniform buffer holding `bytes`.
    fn uniform(&self, bytes: &[u8]) -> wgpu::Buffer {
        let context = self.canvas.context();
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lattice uniform"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        context.queue.write_buffer(&buffer, 0, bytes);
        buffer
    }

    /// One frame of `pipeline` at `view`, with `case`'s warp and octave if it reads them: both targets' texels.
    fn render(
        &self,
        pipeline: &wgpu::RenderPipeline,
        view: View,
        case: Option<[u32; 2]>,
    ) -> [Vec<[u32; 4]>; 2] {
        let context = self.canvas.context();
        let device = &context.device;
        let [cx, cy] = view.centre;
        let h = view.half;
        let chart = [[cx, cy, 0.0, 0.0], [h, 0.0, 0.0, 0.0], [0.0, h, 0.0, 0.0]];
        let chart = self.uniform(&uniform_bytes(
            chart,
            Placement::IDENTITY,
            NO_INVALID,
            [0; 3],
        ));
        let case = case.map(|[warp, octave]| {
            let words = [warp, octave, 0, 0];
            self.uniform(&words.map(u32::to_ne_bytes).concat())
        });
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: CHART_BINDING,
            resource: chart.as_entire_binding(),
        }];
        entries.extend(case.iter().map(|buffer| wgpu::BindGroupEntry {
            binding: CASE_BINDING,
            resource: buffer.as_entire_binding(),
        }));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lattice"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let [w, h] = SIZE;
        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let targets = [0, 1].map(|_| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("lattice"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: BITS,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::COPY_SRC),
                view_formats: &[],
            })
        });
        let views = [0, 1].map(|i| targets[i].create_view(&Default::default()));
        let row = (w * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readbacks = [0, 1].map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("lattice readback"),
                size: u64::from(row) * u64::from(h),
                usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
                mapped_at_creation: false,
            })
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let attachment = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[attachment(&views[0]), attachment(&views[1])],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        for (target, readback) in targets.iter().zip(&readbacks) {
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(h),
                    },
                },
                extent,
            );
        }
        context.queue.submit([encoder.finish()]);
        for readback in &readbacks {
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |r| r.expect("lattice readback map"));
        }
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll failed");
        readbacks.map(|readback| {
            let mapped = readback
                .slice(..)
                .get_mapped_range()
                .expect("lattice readback range");
            let texels = mapped
                .chunks_exact(row as usize)
                .flat_map(|line| line[..w as usize * 16].chunks_exact(16))
                .map(|texel| {
                    let word =
                        |i: usize| u32::from_ne_bytes(texel[i * 4..i * 4 + 4].try_into().unwrap());
                    [word(0), word(1), word(2), word(3)]
                })
                .collect();
            drop(mapped);
            readback.unmap();
            texels
        })
    }

    /// `case`'s frame of the corners' entry point in `pipeline`.
    fn corners(&self, pipeline: &wgpu::RenderPipeline, case: Case) -> Corners {
        let [corners, cells] = self.render(pipeline, case.view, Some([case.warp, case.octave]));
        let cells = cells
            .into_iter()
            .map(|[x, y, ..]| [x as i32, y as i32])
            .collect();
        Corners { corners, cells }
    }

    /// `view`'s frame of the raw field in `pipeline`.
    fn field(&self, pipeline: &wgpu::RenderPipeline, view: View) -> Field {
        let [texels, _] = self.render(pipeline, view, None);
        Field(texels.into_iter().map(|[n, x, y, _]| [n, x, y]).collect())
    }
}

/// Each pixel's corners' bits and its cell, in reading order.
struct Corners {
    corners: Vec<[u32; 4]>,
    cells: Vec<[i32; 2]>,
}

/// The pairs of adjacent pixels in different cells that share a corner, of one kind.
#[derive(Clone, Copy, Debug, Default)]
struct Crossing {
    /// How many pairs.
    crossings: usize,
    /// How many of them read a shared corner unequal.
    unequal: usize,
    /// How many read the first shared corner unequal: `hash(i + (1, 0))` in cell N against `hash(i)` in cell N+1, on an
    /// x crossing, the count `ADR-0001` § "Context" gives.
    first_unequal: usize,
}

/// A frame's crossings by kind.
#[derive(Clone, Copy, Debug, Default)]
struct Crossings {
    x: Crossing,
    y: Crossing,
    diagonal: Crossing,
}

impl Crossings {
    fn kinds(&self) -> [(&'static str, Crossing); 3] {
        [("x", self.x), ("y", self.y), ("diagonal", self.diagonal)]
    }
}

/// The crossing of adjacent pixels in cells `a` and `b`, and their corners: `(shared, unequal, first unequal)`.
fn compare(a: ([i32; 2], [u32; 4]), b: ([i32; 2], [u32; 4])) -> (bool, bool, bool) {
    let (mut shared, mut unequal, mut first_unequal) = (false, false, false);
    for (i, o) in OFFSETS.iter().enumerate() {
        for (j, p) in OFFSETS.iter().enumerate() {
            if a.0[0].wrapping_add(o[0]) == b.0[0].wrapping_add(p[0])
                && a.0[1].wrapping_add(o[1]) == b.0[1].wrapping_add(p[1])
            {
                let differs = a.1[i] != b.1[j];
                first_unequal |= !shared && differs;
                unequal |= differs;
                shared = true;
            }
        }
    }
    (shared, unequal, first_unequal)
}

/// Every pair of adjacent pixels of `frame` in different cells, compared on the corners they share.
fn crossings(frame: &Corners) -> Crossings {
    let [w, h] = SIZE.map(|n| n as isize);
    let mut all = Crossings::default();
    for y in 0..h {
        for x in 0..w {
            for [dx, dy] in NEIGHBOURS {
                let (u, v) = (x + dx, y + dy);
                if u >= w || v < 0 || v >= h {
                    continue;
                }
                let (a, b) = ((y * w + x) as usize, (v * w + u) as usize);
                let (ca, cb) = (frame.cells[a], frame.cells[b]);
                let kind = match (ca[0] != cb[0], ca[1] != cb[1], dx != 0 && dy != 0) {
                    (true, true, _) => &mut all.diagonal,
                    (true, false, false) => &mut all.x,
                    (false, true, false) => &mut all.y,
                    // No crossing, or one the adjacent pixels along an axis already count.
                    _ => continue,
                };
                let (shared, unequal, first) =
                    compare((ca, frame.corners[a]), (cb, frame.corners[b]));
                kind.crossings += usize::from(shared);
                kind.unequal += usize::from(unequal);
                kind.first_unequal += usize::from(first);
            }
        }
    }
    all
}

/// Asserts that `kind`'s crossings are there and read their shared corners equal.
fn assert_equal(case: Case, name: &str, kind: Crossing) {
    assert!(
        kind.crossings > 0,
        "{case:?}: no {name} crossing, so nothing is tested"
    );
    assert_eq!(
        kind.unequal, 0,
        "{case:?}: {name} crossings unequal: {kind:?}"
    );
}

/// The CPU twin of `noise.wgsl`'s `pcg`, `lattice_hash` and `corner`, its first multiplier apart, for the control.
#[derive(Clone, Copy)]
struct Twin {
    multiplier: u32,
}

const TWIN: Twin = Twin {
    multiplier: 747796405,
};

impl Twin {
    fn pcg(self, v: u32) -> u32 {
        let state = v.wrapping_mul(self.multiplier).wrapping_add(2891336453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277803737);
        (word >> 22) ^ word
    }

    fn lattice_hash(self, [x, y]: [i32; 2]) -> u32 {
        self.pcg(y as u32 ^ self.pcg(x as u32))
    }

    /// The corner's bits.
    fn corner(self, c: [i32; 2]) -> u32 {
        (((self.lattice_hash(c) >> 8) as f32) * 2f32.powi(-24)).to_bits()
    }

    fn cell_corners(self, [x, y]: [i32; 2]) -> [u32; 4] {
        OFFSETS.map(|[o, p]| self.corner([x.wrapping_add(o), y.wrapping_add(p)]))
    }
}

/// Asserts that every corner of `frame` is `twin`'s bits at its integer coordinates.
fn assert_matches(case: Case, frame: &Corners, twin: Twin) {
    let mut cell = frame.cells[0];
    let mut expected = twin.cell_corners(cell);
    for (&c, corners) in frame.cells.iter().zip(&frame.corners) {
        if c != cell {
            cell = c;
            expected = twin.cell_corners(c);
        }
        assert_eq!(*corners, expected, "{case:?}: the corners of cell {c:?}");
    }
}

/// `n`, `warp.x` and `warp.y` of each pixel, as bits, in reading order.
struct Field(Vec<[u32; 3]>);

/// The fields' names, in [`Field`]'s order.
const FIELDS: [&str; 3] = ["n", "warp.x", "warp.y"];

impl Field {
    /// Field `i`'s value at pixel `(x, y)`.
    fn at(&self, i: usize, x: usize, y: usize) -> f32 {
        f32::from_bits(self.0[y * SIZE[0] as usize + x][i])
    }
}

/// How far the step between `b` and `c` stands off the two steps beside it, each pixel apart.
fn spike(a: f32, b: f32, c: f32, d: f32) -> f32 {
    ((c - b) - ((b - a) + (d - c)) / 2.0).abs()
}

/// The lines of a field `across` × `along` pixels, read through `at(across, along)`: a line lies between two columns
/// where [`JUMP_RUN`] adjacent pixels along it each hold a [`spike`] of at least [`JUMP_STEP`] that its neighbours
/// across don't top, so one step is one line. A continuous field at this size has none, and a corner two cells read
/// differently has one down the edge they share.
fn jump_lines(across: usize, along: usize, at: impl Fn(usize, usize) -> f32) -> usize {
    let spike_at = |x: usize, y: usize| spike(at(x - 1, y), at(x, y), at(x + 1, y), at(x + 2, y));
    (2..across.saturating_sub(3))
        .filter(|&x| {
            let mut run = 0;
            (0..along).any(|y| {
                let step = spike_at(x, y);
                let peak =
                    step >= JUMP_STEP && step >= spike_at(x - 1, y) && step >= spike_at(x + 1, y);
                run = if peak { run + 1 } else { 0 };
                run >= JUMP_RUN
            })
        })
        .count()
}

/// Field `i`'s vertical and horizontal jump lines.
fn field_lines(field: &Field, i: usize) -> [usize; 2] {
    let [w, h] = SIZE.map(|n| n as usize);
    [
        jump_lines(w, h, |x, y| field.at(i, x, y)),
        jump_lines(h, w, |y, x| field.at(i, x, y)),
    ]
}

#[test]
fn lattice_shared_corners_bitwise() {
    let rig = Rig::new();
    let shipped = rig.pipeline(&lattice_source(), "fs_lattice_corners");
    for case in every_case() {
        let seen = crossings(&rig.corners(&shipped, case));
        println!(
            "{} warp {} octave {}: {seen:?}",
            case.view.name, case.warp, case.octave
        );
        for (name, kind) in seen.kinds() {
            assert_equal(case, name, kind);
        }
    }

    let case = Case {
        view: VIEWS[0],
        warp: 0,
        octave: 2,
    };
    let nudged = rig.pipeline(&control_source("nudged_cell_corners"), "fs_lattice_corners");
    for (name, kind) in crossings(&rig.corners(&nudged, case)).kinds() {
        rejects(
            &format!("the ulp-nudged corner on {name} crossings"),
            || assert_equal(case, name, kind),
        );
    }
    let distributed = rig.pipeline(
        &control_source("distributed_cell_corners"),
        "fs_lattice_corners",
    );
    for case in cases(&VIEWS) {
        let seen = crossings(&rig.corners(&distributed, case));
        println!(
            "distributed {} warp {} octave {}: {seen:?}",
            case.view.name, case.warp, case.octave
        );
        rejects("the distributed-offset corner", || {
            for (name, kind) in seen.kinds() {
                assert_equal(case, name, kind);
            }
        });
    }
}

#[test]
fn lattice_corners_match_cpu_twin() {
    let rig = Rig::new();
    let shipped = rig.pipeline(&lattice_source(), "fs_lattice_corners");
    for case in every_case() {
        assert_matches(case, &rig.corners(&shipped, case), TWIN);
    }

    let case = every_case()[0];
    let frame = rig.corners(&shipped, case);
    let changed = Twin {
        multiplier: TWIN.multiplier + 2,
    };
    rejects("a twin with one multiplier changed", || {
        assert_matches(case, &frame, changed)
    });
}

#[test]
fn lattice_field_has_no_jump_lines() {
    let rig = Rig::new();
    let shipped = rig.pipeline(&lattice_source(), "fs_lattice_field");
    let distributed = rig.pipeline(
        &control_source("distributed_cell_corners"),
        "fs_lattice_field",
    );
    for view in VIEWS {
        let field = rig.field(&shipped, view);
        let control = rig.field(&distributed, view);
        for (i, name) in FIELDS.iter().enumerate() {
            let check = |field: &Field| {
                let lines = field_lines(field, i);
                println!("{}: {name} jump lines (V, H) {lines:?}", view.name);
                assert_eq!(lines, [0, 0], "{}: jump lines in {name}", view.name);
            };
            check(&field);
            rejects("the same field on the distributed-offset noise", || {
                check(&control)
            });
        }
    }
}

/// `source` parsed and validated.
fn parsed(source: &str) -> (Module, ModuleInfo) {
    let module = naga::front::wgsl::parse_str(source).expect("the source parses");
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .expect("the source validates");
    (module, info)
}

/// The function called `name`.
fn function(module: &Module, name: &str) -> Handle<Function> {
    module
        .functions
        .iter()
        .find(|(_, f)| f.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no fn {name}"))
        .0
}

/// Whether `expression` is a float literal that is a normal power of two.
fn is_power_of_two(function: &Function, expression: Handle<Expression>) -> bool {
    match function.expressions[expression] {
        Expression::Literal(Literal::F32(v)) => {
            v.is_normal() && v > 0.0 && v.to_bits() & 0x007f_ffff == 0
        }
        _ => false,
    }
}

/// The float arithmetic of `handle` and everything it calls, by name: [`SCALE`] for a multiply by a power of two.
fn float_arithmetic(
    module: &Module,
    info: &ModuleInfo,
    handle: Handle<Function>,
    found: &mut Vec<String>,
) {
    let function = &module.functions[handle];
    let of = &info[handle];
    let float = |e: Handle<Expression>| {
        of[e].ty.inner_with(&module.types).scalar_kind() == Some(ScalarKind::Float)
    };
    for (_, expression) in function.expressions.iter() {
        match *expression {
            Expression::Binary { op, left, right } if float(left) || float(right) => {
                let scale = op == BinaryOperator::Multiply
                    && (is_power_of_two(function, left) || is_power_of_two(function, right));
                found.push(if scale {
                    SCALE.to_owned()
                } else {
                    format!("{op:?}")
                });
            }
            Expression::Unary { op, expr } if float(expr) => found.push(format!("{op:?}")),
            Expression::Math { fun, arg, .. } if float(arg) => found.push(format!("{fun:?}")),
            Expression::CallResult(callee) => float_arithmetic(module, info, callee, found),
            _ => {}
        }
    }
}

/// What [`float_arithmetic`] calls a multiply by a power of two.
const SCALE: &str = "multiply by a power of two";

/// The float arithmetic of the function called `name` in `source`.
fn arithmetic_of(source: &str, name: &str) -> Vec<String> {
    let (module, info) = parsed(source);
    let mut found = Vec::new();
    float_arithmetic(&module, &info, function(&module, name), &mut found);
    found
}

/// Asserts that `source`'s `name` holds no float arithmetic.
fn assert_integer(source: &str, name: &str) {
    assert_eq!(
        arithmetic_of(source, name),
        Vec::<String>::new(),
        "fn {name}"
    );
}

/// Asserts that `source`'s `corner` holds the one multiply by a power of two.
fn assert_exact_corner(source: &str) {
    assert_eq!(arithmetic_of(source, "corner"), [SCALE], "fn corner");
}

#[test]
fn lattice_source_is_integer() {
    let source = noise_source();
    assert_integer(&source, "lattice_hash");
    assert_exact_corner(&source);
    let (module, _) = parsed(&source);
    assert!(
        module
            .functions
            .iter()
            .all(|(_, f)| f.name.as_deref() != Some("hash")),
        "the float hash is back"
    );

    let controls = lattice_source();
    rejects("the old hash", || assert_integer(&controls, "old_hash"));
    let scale = "0x1p-24f";
    assert_eq!(source.matches(scale).count(), 1, "no scale to change");
    rejects("a corner scaled by a value that is no power of two", || {
        assert_exact_corner(&source.replace(scale, "0x3p-25f"))
    });
    rejects("a corner with a second float operation", || {
        assert_exact_corner(&source.replace(scale, "0x1p-23f * 0.5f"))
    });
    rejects("a hash with a float operation", || {
        let hash = "return pcg(u.y ^ pcg(u.x));";
        assert_eq!(source.matches(hash).count(), 1, "no hash to change");
        assert_integer(
            &source.replace(hash, "return u32(f32(pcg(u.y ^ pcg(u.x))) + 1.0);"),
            "lattice_hash",
        )
    });
}

/// The jump-line detector at its limits, with no GPU.
#[test]
fn lattice_jump_detector_boundaries() {
    const ACROSS: usize = 16;
    const ALONG: usize = 2 * JUMP_RUN;
    // A step of `step` between columns 7 and 8, on rows `rows`.
    let lines = |step: f32, rows: usize| {
        jump_lines(
            ACROSS,
            ALONG,
            |x, y| {
                if x > 7 && y < rows {
                    step
                } else {
                    0.0
                }
            },
        )
    };
    assert_eq!(lines(JUMP_STEP, JUMP_RUN), 1);
    assert_eq!(lines(JUMP_STEP, JUMP_RUN - 1), 0);
    assert_eq!(lines(JUMP_STEP * 0.99, ALONG), 0);
    // A smooth slope is no line.
    assert_eq!(jump_lines(ACROSS, ALONG, |x, _| x as f32), 0);
    // Too short to hold a line, and no index out of range.
    assert_eq!(jump_lines(4, ALONG, |_, _| 0.0), 0);
}

/// The crossing comparison at its limits, with no GPU.
#[test]
fn lattice_compare_boundaries() {
    let corners = [1, 2, 3, 4];
    // Cell (1, 0) reads (0, 0)'s `b` and `d` as its `a` and `c`.
    assert_eq!(
        compare(([0, 0], corners), ([1, 0], [2, 9, 4, 9])),
        (true, false, false)
    );
    assert_eq!(
        compare(([0, 0], corners), ([1, 0], [2, 9, 5, 9])),
        (true, true, false)
    );
    assert_eq!(
        compare(([0, 0], corners), ([1, 0], [5, 9, 4, 9])),
        (true, true, true)
    );
    // Cells two apart share nothing.
    assert_eq!(
        compare(([0, 0], corners), ([2, 0], [9; 4])),
        (false, false, false)
    );
    // A diagonal shares one corner.
    assert_eq!(
        compare(([0, 0], corners), ([1, -1], [9, 9, 2, 9])),
        (true, false, false)
    );
}

/// R-649's measurement: the old hash's unequal crossings on the adapter, read on the RTX (the PR's and #390's run). It
/// blocks nothing and asserts nothing.
#[test]
#[ignore = "a measurement (R-649): CI's lattice_ filter does not run it"]
fn lattice_old_hash_measurement() {
    let rig = Rig::new();
    let old = rig.pipeline(&control_source("old_cell_corners"), "fs_lattice_corners");
    for case in cases(&VIEWS) {
        let seen = crossings(&rig.corners(&old, case));
        println!(
            "old hash {} warp {} octave {}: x unequal {} of {}: {seen:?}",
            case.view.name, case.warp, case.octave, seen.x.first_unequal, seen.x.crossings
        );
    }
}

/// The folder of the raw dumps.
fn dump_dir() -> PathBuf {
    std::env::var_os(DUMP_VAR).map_or_else(
        || std::env::temp_dir().join("principia_lattice"),
        PathBuf::from,
    )
}

/// The raw pre-colour field at centre 0/0, ×0.77, tilts 0, written for [`lattice_raw_precolour_compare`].
#[test]
#[ignore = "a report (R-686): CI's lattice_ filter does not run it"]
fn lattice_raw_precolour_dump() {
    let rig = Rig::new();
    let field = rig.field(
        &rig.pipeline(&lattice_source(), "fs_lattice_field"),
        VIEWS[0],
    );
    let bytes: Vec<u8> = field
        .0
        .iter()
        .flatten()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    let dir = dump_dir();
    std::fs::create_dir_all(&dir).expect("the dump's folder");
    let path = dir.join(format!("{}.bin", rig.backend()));
    std::fs::write(&path, bytes).expect("the dump");
    println!("lattice raw dump: {}", path.display());
}

/// What two backends' dumps of one field differ by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RawDifference {
    /// Pixels not bit-equal.
    differing: usize,
    /// Pixels further apart than [`RAW_THRESHOLD`], of those both finite.
    beyond: usize,
    /// The largest difference, of those both finite.
    largest: f32,
    /// Pixels with a NaN or an infinity on either side, which no difference can say anything of.
    non_finite: usize,
}

/// Field `i` of the pixels `a` and `b`, compared.
fn raw_difference(a: &[[u32; 3]], b: &[[u32; 3]], i: usize) -> RawDifference {
    let mut seen = RawDifference::default();
    for (a, b) in a.iter().zip(b) {
        let (x, y) = (f32::from_bits(a[i]), f32::from_bits(b[i]));
        seen.differing += usize::from(a[i] != b[i]);
        if !(x.is_finite() && y.is_finite()) {
            seen.non_finite += 1;
            continue;
        }
        let difference = (x - y).abs();
        seen.beyond += usize::from(difference > RAW_THRESHOLD);
        seen.largest = seen.largest.max(difference);
    }
    seen
}

/// A dump's pixels.
fn read_dump(path: &std::path::Path) -> Option<Vec<[u32; 3]>> {
    let bytes = std::fs::read(path).ok()?;
    let words: Vec<u32> = bytes
        .chunks_exact(4)
        .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    Some(words.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect())
}

/// The raw pre-colour baseline R-686 leaves to be measured (`docs/contracts/principia_parity_contract.md` § 4): Metal's
/// dump against lavapipe's, the pixels differing and the tail beyond [`RAW_THRESHOLD`]. It is a report: it asserts
/// nothing, and with a dump missing it says so and stops.
#[test]
#[ignore = "a report (R-686): CI's lattice_ filter does not run it"]
fn lattice_raw_precolour_compare() {
    let dir = dump_dir();
    let (metal, vulkan) = (dir.join("metal.bin"), dir.join("vulkan.bin"));
    let (Some(a), Some(b)) = (read_dump(&metal), read_dump(&vulkan)) else {
        println!(
            "lattice raw compare: needs {} and {}",
            metal.display(),
            vulkan.display()
        );
        return;
    };
    println!(
        "lattice raw compare: {} pixels, threshold {RAW_THRESHOLD:e}, centre 0/0 ×0.77 tilts 0",
        a.len()
    );
    for (i, name) in FIELDS.iter().enumerate() {
        println!("{name}: {:?}", raw_difference(&a, &b, i));
    }
}

#[test]
fn lattice_raw_difference_boundaries() {
    let bits = |v: f32| v.to_bits();
    let zero = [[bits(0.0); 3]];
    let at = |v: f32| [[bits(v); 3]];
    assert_eq!(raw_difference(&zero, &zero, 0), RawDifference::default());
    let on = raw_difference(&zero, &at(RAW_THRESHOLD), 1);
    assert_eq!((on.differing, on.beyond), (1, 0));
    let past = raw_difference(&zero, &at(RAW_THRESHOLD * 1.5), 2);
    assert_eq!((past.differing, past.beyond), (1, 1));

    // A NaN compares false and `f32::max` drops it, so only its own count shows it, on either side.
    let nan = at(f32::NAN);
    let one = RawDifference {
        differing: 1,
        non_finite: 1,
        ..RawDifference::default()
    };
    assert_eq!(raw_difference(&zero, &nan, 0), one);
    assert_eq!(raw_difference(&nan, &zero, 0), one);
    assert_eq!(raw_difference(&zero, &at(f32::INFINITY), 0), one);
    assert_eq!(raw_difference(&zero, &at(f32::NEG_INFINITY), 0), one);
    // The same NaN on both sides is bit-equal, and still counted.
    let same = raw_difference(&nan, &nan, 0);
    assert_eq!((same.differing, same.non_finite), (0, 1));
    // A non-finite pixel leaves its neighbours' figures alone.
    let far = RAW_THRESHOLD * 1.5;
    let mixed = raw_difference(&[zero[0], zero[0]], &[nan[0], at(far)[0]], 0);
    assert_eq!((mixed.differing, mixed.beyond, mixed.non_finite), (2, 1, 1));
    assert_eq!(mixed.largest, far);
}

mod published_hash {
    use std::collections::HashMap;

    use crate::layout::Placement;
    use crate::mock::canvas::{noise_source, uniform_bytes, MockCanvas, CHART_BINDING, NO_INVALID};
    use engine::contract::canvas::Canvas;
    use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};
    use naga::{Expression, Function, Handle, MathFunction, Module, ScalarKind};

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    /// `pcg_hash`, as Jarzynski and Olano publish it ("Hash Functions for GPU Rendering", JCGT 9(3), 2020).
    fn pcg_hash(input: u32) -> u32 {
        let state = input.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }

    /// The hash of a lattice point, `pcg(y ^ pcg(x))` on the coordinates' two's-complement bits (ADR-0001 § "Decision").
    fn point_hash([x, y]: [i32; 2]) -> u32 {
        pcg_hash(y as u32 ^ pcg_hash(x as u32))
    }

    /// The noise at a lattice point: the hash's top 24 bits over 2²⁴, which an f32 holds exactly.
    fn corner_value(c: [i32; 2]) -> f32 {
        (point_hash(c) >> 8) as f32 / 16_777_216.0
    }

    /// A cell's corners in `cell_corners`' order, as lattice points.
    fn corner_points([x, y]: [i32; 2]) -> [[i32; 2]; 4] {
        [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[o, p]| [x.wrapping_add(o), y.wrapping_add(p)])
    }

    /// The cells: the lattice about the origin, all four quadrants, and the corners of `i32`'s range and of f32's integers.
    fn cells() -> Vec<[i32; 2]> {
        const EDGES: [i32; 10] = [
            i32::MIN,
            i32::MIN + 1,
            -(1 << 24),
            -2,
            -1,
            0,
            (1 << 24) - 1,
            1 << 24,
            i32::MAX - 1,
            i32::MAX,
        ];
        let mut all = Vec::new();
        for x in -9..=9 {
            for y in -9..=9 {
                all.push([x, y]);
            }
        }
        for x in EDGES {
            for y in EDGES {
                all.push([x, y]);
            }
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The width of a probe's target, in pixels, each pixel one input.
    const WIDTH: u32 = 256;
    /// The target's format: bits, which nothing converts.
    const BITS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;

    /// The entry points appended to the shipped module: each takes its input as bits and gives its result back as bits.
    const PROBES: &str = r#"
    @group(0) @binding(20) var<storage, read> qa_in: array<vec2<u32>>;

    @vertex
    fn qa_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
        let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
        return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
    }

    // The input of the pixel at `position`, the inputs in reading order, `QA_WIDTH` of them to a row.
    fn qa_input(position: vec4<f32>) -> vec2<u32> {
        let pixel = vec2<u32>(position.xy);
        return qa_in[pixel.y * QA_WIDTH + pixel.x];
    }

    @fragment
    fn qa_cell_corners(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
        return bitcast<vec4<u32>>(cell_corners(bitcast<vec2<i32>>(qa_input(position))));
    }

    @fragment
    fn qa_value_noise(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
        return vec4<u32>(bitcast<u32>(value_noise(bitcast<vec2<f32>>(qa_input(position)))), 0u, 0u, 0u);
    }

    @fragment
    fn qa_stand_in(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
        let field = stand_in_at(bitcast<vec2<f32>>(qa_input(position)), vec2<f32>(0.0, 0.0));
        return bitcast<vec4<u32>>(vec4<f32>(field.n, field.warp, 0.0));
    }
    "#;

    /// The shipped source with the one occurrence of `from` changed to `to`.
    fn changed(from: &str, to: &str) -> String {
        let source = noise_source();
        assert_eq!(source.matches(from).count(), 1, "no one {from} to change");
        source.replace(from, to)
    }

    /// `entry` of `source` and [`PROBES`] over `input`, one pixel each, with the uniform `chart` if it reads one: each
    /// result's bits.
    fn probe(
        canvas: &MockCanvas,
        source: &str,
        entry: &str,
        input: &[[u32; 2]],
        chart: Option<&[u8]>,
    ) -> Vec<[u32; 4]> {
        let context = canvas.context();
        let device = &context.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("qa lattice"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{source}\nconst QA_WIDTH: u32 = {WIDTH}u;\n{PROBES}").into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("qa lattice"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("qa_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(BITS.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bytes: Vec<u8> = input
            .iter()
            .flatten()
            .flat_map(|word| word.to_ne_bytes())
            .collect();
        let source_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa lattice"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rows = (input.len() as u32).div_ceil(WIDTH);
        let row = WIDTH * 16;
        let extent = wgpu::Extent3d {
            width: WIDTH,
            height: rows,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("qa lattice"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: BITS,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa lattice readback"),
            size: u64::from(row) * u64::from(rows),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        context.queue.write_buffer(&source_buffer, 0, &bytes);
        let chart = chart.map(|bytes| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("qa lattice chart"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            context.queue.write_buffer(&buffer, 0, bytes);
            buffer
        });
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 20,
            resource: source_buffer.as_entire_binding(),
        }];
        entries.extend(chart.iter().map(|buffer| wgpu::BindGroupEntry {
            binding: CHART_BINDING,
            resource: buffer.as_entire_binding(),
        }));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("qa lattice"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(rows),
                },
            },
            extent,
        );
        context.queue.submit([encoder.finish()]);
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("qa lattice map"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll failed");
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("qa lattice range");
        let words: Vec<u32> = mapped
            .chunks_exact(4)
            .map(|word| u32::from_ne_bytes(word.try_into().unwrap()))
            .collect();
        words
            .chunks_exact(4)
            .take(input.len())
            .map(|w| [w[0], w[1], w[2], w[3]])
            .collect()
    }

    /// The cells' corners as `source` gives them.
    fn cell_corners_of(canvas: &MockCanvas, source: &str, cells: &[[i32; 2]]) -> Vec<[u32; 4]> {
        let input: Vec<[u32; 2]> = cells.iter().map(|c| c.map(|v| v as u32)).collect();
        probe(canvas, source, "qa_cell_corners", &input, None)
    }

    /// `value_noise` at `points` as `source` gives it, its bits.
    fn value_noise_of(canvas: &MockCanvas, source: &str, points: &[[f32; 2]]) -> Vec<u32> {
        let input: Vec<[u32; 2]> = points.iter().map(|p| p.map(f32::to_bits)).collect();
        probe(canvas, source, "qa_value_noise", &input, None)
            .into_iter()
            .map(|[bits, ..]| bits)
            .collect()
    }

    /// The twin itself pinned, with values worked by hand in Python from the published form, no code of the PR's run.
    #[test]
    fn the_published_hash_at_known_points() {
        assert_eq!(point_hash([0, 0]), 817_759_070);
        assert_eq!(point_hash([1, 0]), 3_911_864_714);
        assert_eq!(point_hash([0, 1]), 1_583_546_800);
        assert_eq!(point_hash([-1, -1]), 3_094_549_908);
        assert_eq!(point_hash([i32::MIN, i32::MAX]), 1_921_998_388);
        // The 24-bit top converts exactly, at the largest hash too.
        assert_eq!(((u32::MAX >> 8) as f32) as u32, u32::MAX >> 8);
        rejects("a cast that saturates the negative half-plane", || {
            assert_eq!(pcg_hash(pcg_hash((-1.0f32) as u32)), point_hash([-1, 0]));
        });
    }

    /// Asserts that each cell's four corners are the published noise at its integer lattice points.
    fn assert_published(cells: &[[i32; 2]], corners: &[[u32; 4]]) {
        for (&cell, seen) in cells.iter().zip(corners) {
            let expected = corner_points(cell).map(|c| corner_value(c).to_bits());
            assert_eq!(*seen, expected, "the corners of cell {cell:?}");
        }
    }

    #[test]
    fn corners_are_the_integer_hash_in_every_quadrant() {
        let canvas = MockCanvas::new().expect("a GPU adapter for the mock's canvas");
        let cells = cells();
        assert_published(&cells, &cell_corners_of(&canvas, &noise_source(), &cells));

        // A corner whose conversion rounds: 25 bits, which one multiply by a power of two still follows.
        let rounded = cell_corners_of(
            &canvas,
            &changed(">> 8u) * 0x1p-24f", ">> 7u) * 0x1p-25f"),
            &cells,
        );
        rejects("a 25-bit corner", || assert_published(&cells, &rounded));
        // The cast ADR-0001 forbids, through f32, which saturates the negative half-plane to 0.
        let saturated = cell_corners_of(
            &canvas,
            &changed("let u = vec2<u32>(c);", "let u = vec2<u32>(vec2<f32>(c));"),
            &cells,
        );
        rejects("the saturating cast", || {
            assert_published(&cells, &saturated)
        });
        let swapped = cell_corners_of(
            &canvas,
            &changed("return pcg(u.y ^ pcg(u.x));", "return pcg(u.x ^ pcg(u.y));"),
            &cells,
        );
        rejects("a hash with its axes swapped", || {
            assert_published(&cells, &swapped)
        });
    }

    /// The shared corners counted, by the neighbour's offset, asserting each equal bit for bit: the statement itself, from
    /// the two cells' own reads, with no twin. An adjacent pair past `i32`'s end is adjacent: the lattice wraps.
    fn assert_shared_equal(cells: &[[i32; 2]], corners: &[[u32; 4]]) -> [usize; 4] {
        const NEIGHBOURS: [[i32; 2]; 4] = [[1, 0], [0, 1], [1, 1], [1, -1]];
        let read: HashMap<[i32; 2], [u32; 4]> =
            cells.iter().copied().zip(corners.iter().copied()).collect();
        let mut shared = [0; 4];
        for (&cell, here) in cells.iter().zip(corners) {
            for (count, [dx, dy]) in shared.iter_mut().zip(NEIGHBOURS) {
                let next = [cell[0].wrapping_add(dx), cell[1].wrapping_add(dy)];
                let Some(there) = read.get(&next) else {
                    continue;
                };
                for (i, a) in corner_points(cell).iter().enumerate() {
                    for (j, b) in corner_points(next).iter().enumerate() {
                        if a == b {
                            assert_eq!(
                                here[i], there[j],
                                "corner {a:?} read from {cell:?} and from {next:?}"
                            );
                            *count += 1;
                        }
                    }
                }
            }
        }
        shared
    }

    #[test]
    fn a_shared_corner_is_one_value_from_each_cell() {
        let canvas = MockCanvas::new().expect("a GPU adapter for the mock's canvas");
        let cells = cells();
        let shipped = cell_corners_of(&canvas, &noise_source(), &cells);
        let [x, y, up, down] = assert_shared_equal(&cells, &shipped);
        // The 19 × 19 block's crossings at least: 18 × 19 edges of two corners each, 18 × 18 diagonals of one each.
        assert!(x >= 18 * 19 * 2, "{x} corners shared along x");
        assert!(y >= 18 * 19 * 2, "{y} corners shared along y");
        assert!(up >= 18 * 18, "{up} corners shared up a diagonal");
        assert!(down >= 18 * 18, "{down} corners shared down a diagonal");

        for (what, from, to) in [
            (
                "a corner of the wrong lattice point",
                "corner(c + vec2<i32>(1, 0))",
                "corner(c + vec2<i32>(2, 0))",
            ),
            (
                "a corner that is no lattice point's",
                "corner(c + vec2<i32>(0, 1))",
                "corner(c + vec2<i32>(1, 1)) * 0.5",
            ),
        ] {
            let control = cell_corners_of(&canvas, &changed(from, to), &cells);
            rejects(what, || {
                assert_shared_equal(&cells, &control);
            });
        }
    }

    /// The largest error of `value_noise` at a cell's centre, against the corners' mean: `u` is exactly 0.5 there, and each
    /// of `mix`'s three blends rounds at most three times by half an ulp below 1, so 9 × 2⁻²⁵ at most, under this.
    const CENTRE_ERROR: f64 = 1.0 / 2_097_152.0;

    /// Asserts that `value_noise` reads, at a lattice point, that point's corner bit for bit, and at a cell's centre, the
    /// mean of the four corners of the cell `floor` gives.
    fn assert_value_noise(canvas: &MockCanvas, source: &str) {
        let mut points = Vec::new();
        for x in -9..=9 {
            for y in -9..=9 {
                points.push([x, y]);
            }
        }
        points.extend([[-(1 << 20), 1 << 20], [1 << 20, -(1 << 20)]]);
        let at: Vec<[f32; 2]> = points.iter().map(|c| c.map(|v| v as f32)).collect();
        for (c, seen) in points.iter().zip(value_noise_of(canvas, source, &at)) {
            assert_eq!(
                seen,
                corner_value(*c).to_bits(),
                "value_noise at the lattice point {c:?}"
            );
        }
        let at: Vec<[f32; 2]> = points.iter().map(|c| c.map(|v| v as f32 + 0.5)).collect();
        for (c, seen) in points.iter().zip(value_noise_of(canvas, source, &at)) {
            let mean = corner_points(*c)
                .iter()
                .map(|&point| f64::from(corner_value(point)))
                .sum::<f64>()
                / 4.0;
            let error = (f64::from(f32::from_bits(seen)) - mean).abs();
            assert!(
                error < CENTRE_ERROR,
                "value_noise at the centre of cell {c:?}: {error}"
            );
        }
    }

    /// `value_noise` is what the figure reads, so the cell it takes is what's checked, not one a probe worked out.
    #[test]
    fn value_noise_reads_the_cell_floor_gives() {
        let canvas = MockCanvas::new().expect("a GPU adapter for the mock's canvas");
        assert_value_noise(&canvas, &noise_source());

        // Truncation toward 0 is floor only in the positive half-plane.
        let truncated = changed("let c = vec2<i32>(whole);", "let c = vec2<i32>(p);");
        parsed(&truncated);
        rejects("a cell truncated toward 0", || {
            assert_value_noise(&canvas, &truncated)
        });
        let crossed = changed("mix(k.x, k.y, u.x)", "mix(k.y, k.x, u.x)");
        parsed(&crossed);
        rejects("a blend reading its corners crossed", || {
            assert_value_noise(&canvas, &crossed)
        });
    }

    /// `source` parsed and validated.
    fn parsed(source: &str) -> (Module, ModuleInfo) {
        let module = naga::front::wgsl::parse_str(source).expect("the source parses");
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect("the source validates");
        (module, info)
    }

    /// The function called `name`.
    fn named(module: &Module, name: &str) -> Handle<Function> {
        module
            .functions
            .iter()
            .find(|(_, f)| f.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no fn {name}"))
            .0
    }

    /// The names of what `handle` calls.
    fn callees(module: &Module, handle: Handle<Function>) -> Vec<String> {
        module.functions[handle]
            .expressions
            .iter()
            .filter_map(|(_, e)| match *e {
                Expression::CallResult(f) => module.functions[f].name.clone(),
                _ => None,
            })
            .collect()
    }

    /// Whether `cell_corners`' own body, its offsets, moves any float: no arithmetic and no conversion between its input
    /// and its calls to `corner`, whose exactness `lattice_source_is_integer` reads.
    fn holds_float_step(module: &Module, info: &ModuleInfo, handle: Handle<Function>) -> bool {
        let function = &module.functions[handle];
        let of = &info[handle];
        let float = |e: Handle<Expression>| {
            of[e].ty.inner_with(&module.types).scalar_kind() == Some(ScalarKind::Float)
        };
        function.expressions.iter().any(|(_, e)| match *e {
            Expression::Binary { left, right, .. } => float(left) || float(right),
            Expression::Unary { expr, .. } | Expression::Math { arg: expr, .. } => float(expr),
            Expression::As { expr, kind, .. } => float(expr) || kind == ScalarKind::Float,
            _ => false,
        })
    }

    /// Asserts `cell_corners`' offsets are integer additions, on `source`.
    fn assert_integer_offsets(source: &str) {
        let (module, info) = parsed(source);
        let handle = named(&module, "cell_corners");
        assert!(
            !holds_float_step(&module, &info, handle),
            "a float step in cell_corners"
        );
        assert_eq!(callees(&module, handle), ["corner"; 4], "cell_corners");
    }

    /// Asserts `value_noise` takes its corners from `cell_corners` alone and its `f` with no `fract`, on `source`.
    fn assert_one_floor(source: &str) {
        let (module, _) = parsed(source);
        let handle = named(&module, "value_noise");
        assert_eq!(callees(&module, handle), ["cell_corners"], "value_noise");
        let fract = module.functions[handle].expressions.iter().any(|(_, e)| {
            matches!(
                e,
                Expression::Math {
                    fun: MathFunction::Fract,
                    ..
                }
            )
        });
        assert!(!fract, "value_noise's f comes from a fract");
    }

    /// Cause, removed "by construction": the offset never reaches float arithmetic, which ADR-0001 says of the
    /// `+1`. `lattice_source_is_integer` reads `lattice_hash` and `corner`; this reads the two functions on either side.
    #[test]
    fn the_offset_and_the_cell_stay_integer() {
        let source = noise_source();
        assert_integer_offsets(&source);
        assert_one_floor(&source);

        // ADR-0001's option A1, the `+1` still in float.
        let float_offset = changed(
            "corner(c + vec2<i32>(1, 0))",
            "corner(vec2<i32>(vec2<f32>(c) + vec2<f32>(1.0, 0.0)))",
        );
        parsed(&float_offset);
        rejects("the offset in float", || {
            assert_integer_offsets(&float_offset)
        });
        let fract = changed("let f = p - whole;", "let f = fract(p);");
        parsed(&fract);
        rejects("an f from a second route", || assert_one_floor(&fract));
        let second_read = changed("let k = cell_corners(c);", "let k = vec4<f32>(corner(c));");
        parsed(&second_read);
        rejects("a corner read outside cell_corners", || {
            assert_one_floor(&second_read)
        });
    }

    /// The stand-in's `n`, `warp.x` and `warp.y` at centre `[cx, cy]` and half-span `half`, tilts 0, on a square grid of the
    /// field's `[-1, 1]²`.
    fn stand_in_of(
        canvas: &MockCanvas,
        source: &str,
        [cx, cy]: [f32; 2],
        half: f32,
    ) -> Vec<[u32; 4]> {
        const GRID: u16 = 200;
        let chart = [
            [cx, cy, 0.0, 0.0],
            [half, 0.0, 0.0, 0.0],
            [0.0, half, 0.0, 0.0],
        ];
        let bytes = uniform_bytes(chart, Placement::IDENTITY, NO_INVALID, [0; 3]);
        let along = |i: u16| 2.0 * f32::from(i) / f32::from(GRID - 1) - 1.0;
        let input: Vec<[u32; 2]> = (0..GRID)
            .flat_map(|y| (0..GRID).map(move |x| [x, y]))
            .map(|[x, y]| [along(x).to_bits(), along(y).to_bits()])
            .collect();
        probe(canvas, source, "qa_stand_in", &input, Some(&bytes))
    }

    /// Asserts each of the field's three values is a number in `[0, 1]`: a blend of corners in `[0, 1)` by weights summing
    /// to 1 or less can be nothing else. The jump-line check can't say this: a NaN compares false, so a field of NaN holds no
    /// line and passes, the hole `raw_difference`'s `non_finite` closed in the report.
    fn assert_numbers(fields: &[[u32; 4]]) {
        for [n, x, y, _] in fields {
            for bits in [n, x, y] {
                let value = f32::from_bits(*bits);
                assert!((0.0..=1.0).contains(&value), "a field value of {value}");
            }
        }
    }

    #[test]
    fn the_field_the_jump_check_reads_is_numbers() {
        let canvas = MockCanvas::new().expect("a GPU adapter for the mock's canvas");
        // Four views.
        let views = [
            ([0.0, 0.0], 1.0 / 0.77),
            ([0.18, 0.41], 1.0),
            ([-40.0, -30.0], 1.0),
            ([4.0e4, 4.0e4], 1.0),
        ];
        for (centre, half) in views {
            assert_numbers(&stand_in_of(&canvas, &noise_source(), centre, half));
        }

        // All the exponent's bits set, with no float operation for a compiler to fold: an infinity or a NaN, whichever `n`
        // holds in its mantissa.
        let broken = changed(
            "return StandIn(n, fract(n * 4.0), warp);",
            "return StandIn(bitcast<f32>(bitcast<u32>(n) | 0x7f800000u), fract(n * 4.0), warp);",
        );
        parsed(&broken);
        let (centre, half) = views[0];
        let control = stand_in_of(&canvas, &broken, centre, half);
        rejects("a field of no numbers", || assert_numbers(&control));
    }
}
