//! The quad marks: two fixed compositor passes over the picture the stain drew, the fallback tint and the pending hatch
//! (`shaders/wgsl/compositor/quad_marks.wgsl`). They mark what the scheduler did, not what the data is, so they are never
//! nodes of a stain: a saved stain neither holds nor loses them. The CPU mirror is [`crate::structural`].

use wgpu::util::DeviceExt as _;

use crate::compositor::{self, Pass};
use crate::pipeline_cache::bytes;
use crate::raster::Grid;

/// The passes' WGSL.
pub const WGSL: &str = include_str!("../shaders/wgsl/compositor/quad_marks.wgsl");

/// One mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuadMark {
    /// Pink over a quad drawn from an ancestor's payload.
    FallbackTint,
    /// Blue lines over a pending quad.
    PendingHatch,
}

/// What a mark reads of a quad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuadStatus {
    /// Its state, `ledger::quad::quad_states`' code.
    pub state: u32,
    /// The levels up its payload comes from, 0 its own.
    pub ancestor_gap: u32,
}

/// The two pipelines.
#[derive(Debug)]
pub struct QuadMarks {
    tint: Pass,
    hatch: Pass,
}

impl QuadMarks {
    /// The pipelines, drawing into `target`, a linear or sRGB-encoding format.
    pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Result<QuadMarks, String> {
        compositor::checked(device, "the quad marks' pipelines", || {
            let vs = compositor::full_target_vertex(device);
            let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            };
            let entries = [
                compositor::texture_entry(0),
                buffer(1, wgpu::BufferBindingType::Uniform),
                buffer(2, wgpu::BufferBindingType::Storage { read_only: true }),
            ];
            let pass = |entry| compositor::pass(device, &vs, WGSL, entry, &entries, target);
            QuadMarks {
                tint: pass("fallback_tint"),
                hatch: pass("pending_hatch"),
            }
        })
    }

    /// Encodes `mark` over `source` into `target`, another texture of `grid`'s size, each quad's status from `quads`,
    /// in the grid's quad order. Refused where `quads` is not one status per quad: a pixel would read past the end.
    #[allow(clippy::too_many_arguments)] // one draw's inputs
    pub fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        mark: QuadMark,
        grid: &Grid,
        quads: &[QuadStatus],
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) -> Result<(), String> {
        if quads.len() != grid.quad_count() as usize {
            return Err(format!(
                "{} quads' statuses for a grid of {}",
                quads.len(),
                grid.quad_count()
            ));
        }
        let (pass, label) = match mark {
            QuadMark::FallbackTint => (&self.tint, "fallback tint"),
            QuadMark::PendingHatch => (&self.hatch, "pending hatch"),
        };
        let words: Vec<u32> = quads
            .iter()
            .flat_map(|q| [q.state, q.ancestor_gap])
            .collect();
        let buffer = |words: &[u32], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: &bytes(words),
                usage,
            })
        };
        let shape = buffer(
            &[grid.quads[0], grid.quads[1], grid.n * grid.tile_px, 0],
            wgpu::BufferUsages::UNIFORM,
        );
        let statuses = buffer(&words, wgpu::BufferUsages::STORAGE);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &pass.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: shape.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: statuses.as_entire_binding(),
                },
            ],
        });
        compositor::draw(encoder, pass, &group, target, label);
        Ok(())
    }
}
