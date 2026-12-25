//! The strokes over the figure, kept on the GPU: a paint callback in egui's own pass draws them from a buffer written
//! only when the strokes are built again, so a still view sends none. Handed to egui as meshes they would be copied and
//! sent in every frame, megabytes of them.
//!
//! The picture is the one egui would draw of the same triangles: its shader's arithmetic, its blending, its clip.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32};
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use engine::render::lines::draw::Drawing;

use super::lines::colour;

/// The bytes of a vertex: its place in points, two `f32`, and its colour, premultiplied 8-bit gamma-space RGBA.
const VERTEX_BYTES: u64 = 12;

/// The least a buffer is made for, in bytes, so that a few short lines growing don't make a new one each time.
const LEAST_BYTES: u64 = 1 << 16;

/// The triangles of a drawing, in draw order, as the buffers hold them. One draw call takes them all: the GPU blends a
/// call's triangles in their order, so a line still lies over those before it.
#[derive(Debug, Default, PartialEq)]
pub struct LineMesh {
    vertices: Vec<u8>,
    indices: Vec<u8>,
}

impl LineMesh {
    pub fn of(drawing: &Drawing) -> Self {
        let mut mesh = Self::default();
        for item in &drawing.items {
            let first = (mesh.vertices.len() as u64 / VERTEX_BYTES) as u32;
            let at = item
                .mesh
                .vertices
                .iter()
                .map(|v| [v[0] as f32, v[1] as f32]);
            mesh.add(
                first,
                at,
                &item.mesh.triangles,
                colour(item.colour, item.opacity),
            );
        }
        mesh
    }

    fn add(
        &mut self,
        first: u32,
        at: impl Iterator<Item = [f32; 2]>,
        triangles: &[[u32; 3]],
        colour: Color32,
    ) {
        for [x, y] in at {
            self.vertices.extend(x.to_le_bytes());
            self.vertices.extend(y.to_le_bytes());
            self.vertices.extend(colour.to_array());
        }
        for k in triangles.iter().flatten() {
            self.indices.extend((first + k).to_le_bytes());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    fn index_count(&self) -> u32 {
        (self.indices.len() / 4) as u32
    }
}

/// A mesh as last sent, and the device it was sent to.
#[derive(Debug)]
struct Held {
    device: wgpu::Device,
    mesh: Arc<LineMesh>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

#[derive(Debug, Default)]
struct Slot {
    held: Option<Held>,
    /// The bytes of each sending.
    #[cfg(test)]
    sent: Vec<u64>,
}

/// The buffers the strokes are drawn from, the same ones for as long as they fit.
#[derive(Clone, Debug, Default)]
pub struct LineBuffer(Arc<Mutex<Slot>>);

impl LineBuffer {
    /// Puts `mesh` in the buffers, unless `device` holds it there already.
    fn send(&self, device: &wgpu::Device, queue: &wgpu::Queue, mesh: &Arc<LineMesh>) {
        let Ok(mut slot) = self.0.lock() else {
            return;
        };
        let here = |h: &Held| h.device == *device;
        if slot
            .held
            .as_ref()
            .is_some_and(|h| here(h) && Arc::ptr_eq(&h.mesh, mesh))
        {
            return;
        }
        // A buffer of another device, one lost and opened again, is of no use to this one.
        let old = slot.held.take().filter(here);
        let (vertices, indices) = old.map(|h| (h.vertices, h.indices)).unzip();
        let vertices = write(
            device,
            queue,
            vertices,
            &mesh.vertices,
            wgpu::BufferUsages::VERTEX,
        );
        let indices = write(
            device,
            queue,
            indices,
            &mesh.indices,
            wgpu::BufferUsages::INDEX,
        );
        #[cfg(test)]
        slot.sent
            .push((mesh.vertices.len() + mesh.indices.len()) as u64);
        slot.held = Some(Held {
            device: device.clone(),
            mesh: Arc::clone(mesh),
            vertices,
            indices,
        });
    }
}

/// `bytes` written to `old`, or to a new buffer where they don't fit it or would leave most of it empty.
fn write(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    old: Option<wgpu::Buffer>,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let need = bytes.len() as u64;
    let kept = old.filter(|b| {
        let fits = need <= b.size() && b.size() <= 4 * need.max(LEAST_BYTES);
        // Don't only drop it: the browser frees a dropped buffer when its garbage collector next runs, and a drag that
        // replaces them faster than that grows by gigabytes.
        if !fits {
            b.destroy();
        }
        fits
    });
    let buffer = kept.unwrap_or_else(|| {
        // Room to grow by half, so that a zoom's lengthening lines rarely need another.
        let room = (need + need / 2).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("figure lines"),
            size: room
                .min(device.limits().max_buffer_size)
                .max(need)
                .max(LEAST_BYTES),
            usage: usage.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        })
    });
    queue.write_buffer(&buffer, 0, bytes);
    buffer
}

/// What one egui renderer draws every [`LineCallback`] with: a renderer has one target format and draws one screen.
struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// The screen's size in points, as last written.
    size: [f32; 2],
}

impl Pipeline {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("figure lines"),
            source: wgpu::ShaderSource::Wgsl(include_str!("line_buffer.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("figure lines"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX_BYTES,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Uint32],
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(if format.is_srgb() {
                    "fs_linear"
                } else {
                    "fs_gamma"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // egui-wgpu's: not `PREMULTIPLIED_ALPHA_BLENDING`, whose alpha factors are the other way about and
                    // round differently.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("figure lines' screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("figure lines"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            screen,
            bind,
            size: [0.0; 2],
        }
    }
}

/// The paint callback that draws `mesh` from `buffer`, in points of the whole screen, clipped as egui clips a mesh.
pub struct LineCallback {
    pub mesh: Arc<LineMesh>,
    pub buffer: LineBuffer,
    pub format: wgpu::TextureFormat,
}

impl CallbackTrait for LineCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        self.buffer.send(device, queue, &self.mesh);
        let p: &mut Pipeline = resources
            .entry()
            .or_insert_with(|| Pipeline::new(device, self.format));
        let size = screen
            .size_in_pixels
            .map(|v| v as f32 / screen.pixels_per_point);
        if p.size != size {
            let bytes: Vec<u8> = [size[0], size[1], 0.0, 0.0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            queue.write_buffer(&p.screen, 0, &bytes);
            p.size = size;
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let (Some(p), Ok(slot)) = (resources.get::<Pipeline>(), self.buffer.0.lock()) else {
            return;
        };
        // Another mesh in the buffer is another callback's: never draw it as this one's.
        let Some(held) = slot
            .held
            .as_ref()
            .filter(|h| Arc::ptr_eq(&h.mesh, &self.mesh))
        else {
            return;
        };
        let [w, h] = info.screen_size_px;
        pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        pass.set_pipeline(&p.pipeline);
        pass.set_bind_group(0, &p.bind, &[]);
        pass.set_vertex_buffer(0, held.vertices.slice(..));
        pass.set_index_buffer(held.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.mesh.index_count(), 0, 0..1);
    }
}

impl LineCallback {
    /// The callback as a shape of the whole `screen`, in points.
    pub fn shape(self, screen: egui::Rect) -> egui::Shape {
        egui_wgpu::Callback::new_paint_callback(screen, self).into()
    }
}

/// What the tests read of the buffer, and the faults their controls put in it.
#[cfg(test)]
impl LineBuffer {
    /// The bytes of each sending so far.
    pub fn sent(&self) -> Vec<u64> {
        self.0.lock().expect("the buffer").sent.clone()
    }

    /// Drops the buffers, so the next frame sends the strokes again.
    pub fn forget(&self) {
        self.0.lock().expect("the buffer").held = None;
    }

    /// Takes the buffers, whatever is in them, for `mesh` on `device`.
    pub fn pretend(&self, device: &wgpu::Device, mesh: &Arc<LineMesh>) {
        let mut slot = self.0.lock().expect("the buffer");
        let held = slot.held.as_mut().expect("something sent");
        held.device = device.clone();
        held.mesh = Arc::clone(mesh);
    }
}

#[cfg(test)]
impl LineMesh {
    /// The same triangles as a mesh of egui's.
    pub fn as_egui(&self) -> egui::Mesh {
        let word = |b: &[u8]| <[u8; 4]>::try_from(b).expect("four bytes");
        let mut mesh = egui::Mesh::default();
        for v in self.vertices.chunks(VERTEX_BYTES as usize) {
            let at = egui::pos2(
                f32::from_le_bytes(word(&v[..4])),
                f32::from_le_bytes(word(&v[4..8])),
            );
            let [r, g, b, a] = word(&v[8..]);
            mesh.colored_vertex(at, Color32::from_rgba_premultiplied(r, g, b, a));
        }
        mesh.indices = self
            .indices
            .chunks(4)
            .map(|i| u32::from_le_bytes(word(i)))
            .collect();
        mesh
    }
}
