//! What Export & share writes and reads: the view's sidecar, the figure drawn offscreen at the export's size, and the
//! three carriers of the sidecar (the snapshot JSON, the share link and the PNG with its pxpack).
//!
//! **The sidecar** ([`Sidecar`]) is one JSON object, keys in JCS order: `build` (this build's decoder identity, schema
//! version, the record's format and each link's entry hash), `f3_fill` (`extend` or `fit`), `march` (the constants the
//! view was integrated under), `render` and `sim` (the state in its one canonical serialisation, byte for byte what
//! `engine::contract::canonical` writes), and `warning` (the occupant's measured warning, or `null`). The snapshot JSON
//! is that text; the share link carries it percent-encoded; a PNG carries it in a `tEXt` chunk (always) and, when asked
//! for, as many of its tiers as fit in its low bits (pxpack; [`Sidecar::tiered`]), where a shipped node is its id and
//! hash without its text.
//! The symmetry filter's export line and the IC exports join here as keys of their own, read and written by
//! [`Sidecar::to_json`] and [`Sidecar::from_json`].
//!
//! **The image** ([`read_figure`]) is the figure drawn by the same canvas, in the same pass setup, as the window draws it,
//! with the axes' titles, end labels, ticks and tick labels the figure's layer paints over it ([`Overlay`]): the target
//! starts at the window's origin, k times its pixels, the canvas's viewport is the window's at k×, and the figure's clip
//! rect is copied out of it. At 1× every pixel of the export is the screen's pixel at the same place; at k× the same
//! draw is made at k times the pixels, the text laid out and rasterised at k times the pixels per point. The lines
//! drawn over the square (contours, grid, outlines, landmarks) and the windows are not in the file, nor the parts of
//! the axes that lie outside the clip rect, beyond the canvas.

use engine::contract::canonical;
use engine::contract::canvas::Canvas;
use engine::contract::render_state::RenderState;
use engine::contract::sim_config::{Latent, SimConfig};
use engine::contract::tiers;
use engine::contract::view_ui::F3Fill;
use engine::render::embed::payload::Build;
use engine::render::embed::png::{self as embed_png, ExportOptions, PixelEmbed};
use engine::render::embed::reader::Outcome;
use engine::render::embed::tiers::{Tier, Tiered};
use engine::render::headless::Image;

/// The format the sidecar's `build.format` names, so a reader tells it from the typed image record
/// (`engine::render::embed::payload::FORMAT`) the same low-bit carrier also holds. Its version moves with a field added
/// to `SimConfig` or `RenderState`, so an older record is refused by its name, not for the field it lacks; a
/// `principia-view-v2` record has no collision radius.
pub const FORMAT: &str = "principia-view-v3";

/// The `tEXt` keyword the stain's WGSL is written under, beside the record's own `Principia` chunk.
pub const WGSL_KEYWORD: &str = "Principia WGSL";

/// The share link up to its state: version 1, then `s=`, the snapshot JSON percent-encoded.
pub const LINK_PREFIX: &str = "principia://view?v=1&s=";

/// A carrier's record, as [`read_png`] weighs it against the other's.
struct Held {
    /// The view it gives back.
    view: Sidecar,
    /// The identity of the constants its picture was integrated under.
    march: String,
    /// Whether it gives back the whole view as written: no tier missing, no text replaced.
    whole: bool,
}

/// One view as every export carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sidecar {
    /// The sim key.
    pub sim: SimConfig,
    /// The render key.
    pub render: RenderState,
    /// F3's fill mode, `ViewUI`'s: present mode and F3 follow it.
    pub f3_fill: F3Fill,
    /// The occupant's warning where its pair was measured not to work: the measured text, as the writer's build had it.
    pub warning: Option<String>,
    /// What of the view read is not what its picture was drawn with, a line each, to be shown; none where all of it is.
    pub notes: Vec<String>,
}

impl Sidecar {
    /// The sidecar of `sim`, `render` and `f3_fill`, its warning this build's for `sim`'s occupant.
    pub fn of(sim: &SimConfig, render: &RenderState, f3_fill: F3Fill) -> Self {
        Self {
            sim: sim.clone(),
            render: render.clone(),
            f3_fill,
            warning: engine::field::occupant::warning(sim.integrator).map(str::to_owned),
            notes: Vec::new(),
        }
    }

    /// This build, as the sidecar names it.
    fn build(&self) -> Result<Build, String> {
        Ok(Build {
            format: FORMAT.to_owned(),
            ..engine::embed_payload::build_for(&self.sim.links)?
        })
    }

    /// The sidecar as a PNG's low bits hold it, tier by tier.
    pub fn tiered(&self) -> Result<Tiered, String> {
        self.tiered_under(&engine::embed_payload::march_identity())
    }

    /// [`Sidecar::tiered`] of a picture integrated under the constants `march` identifies.
    pub(crate) fn tiered_under(&self, march: &str) -> Result<Tiered, String> {
        tiers::View {
            build: &self.build()?,
            march,
            sim: &self.sim,
            warning: self.warning.as_deref(),
            render: &self.render,
            f3_fill: fill_name(self.f3_fill),
        }
        .tiered()
    }

    /// The snapshot JSON. `render` and `sim` are each [`canonical::to_string`]'s text, so equal state is equal text.
    pub fn to_json(&self) -> Result<String, String> {
        let text = |e: canonical::Error| format!("{e:?}");
        Ok(format!(
            "{{\"build\":{},\"f3_fill\":\"{}\",\"march\":\"{}\",\"render\":{},\"sim\":{},\"warning\":{}}}",
            canonical::to_string(&self.build()?).map_err(text)?,
            fill_name(self.f3_fill),
            engine::embed_payload::march_identity(),
            canonical::to_string(&self.render).map_err(text)?,
            canonical::to_string(&self.sim).map_err(text)?,
            canonical::to_string(&self.warning).map_err(text)?,
        ))
    }

    /// The sidecar a snapshot JSON holds, refused where it is not one of this format or its decoder or a link's entry
    /// differs from this build's: no default stands in for what it names.
    pub fn from_json(text: &str) -> Result<Self, String> {
        // Whole, so there is no field to take from the default.
        Ok(Self::from_tiers(text, Tier::Source)?.view)
    }

    /// [`Sidecar::from_json`] of a record that holds the tiers up to `held`: the rest is the app's default, named in
    /// [`Sidecar::notes`].
    fn from_tiers(text: &str, held: Tier) -> Result<Held, String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let field = |key: &str| value.get(key).cloned().ok_or_else(|| format!("no `{key}`"));
        let build: Build =
            serde_json::from_value(field("build")?).map_err(|e| format!("build: {e}"))?;
        if build.format != FORMAT {
            return Err(format!("a `{}` record, not `{FORMAT}`", build.format));
        }
        let sim: SimConfig =
            serde_json::from_value(field("sim")?).map_err(|e| format!("sim: {e}"))?;
        sim.links.check()?;
        let dims = std::mem::size_of::<Latent>() / std::mem::size_of::<f64>();
        let frame = &sim.slice.frame;
        for (name, at) in [
            ("normal", frame.normal),
            ("tilt_x", frame.tilt_x),
            ("tilt_y", frame.tilt_y),
        ] {
            if at as usize >= dims {
                return Err(format!(
                    "slice frame {name} {at}: the state has {dims} dimensions"
                ));
            }
        }
        let ours = engine::embed_payload::build_for(&sim.links)?;
        if build.schema != ours.schema {
            return Err(format!(
                "the payload schema changed: record {}, this build {}",
                build.schema, ours.schema
            ));
        }
        if build.decoder != ours.decoder {
            return Err(format!(
                "the decoder changed: record {}, this build {}",
                build.decoder, ours.decoder
            ));
        }
        let changed: Vec<&str> = ours
            .entries
            .iter()
            .filter(|(block, hash)| build.entries.get(*block) != Some(hash))
            .map(|(block, _)| block.as_str())
            .collect();
        if !changed.is_empty() || build.entries.len() != ours.entries.len() {
            return Err(format!("links changed: {}", changed.join(", ")));
        }
        for (key, tier) in [("render", Tier::Colour), ("f3_fill", Tier::View)] {
            if (held >= tier) != value.get(key).is_some() {
                return Err(format!(
                    "a record of the tiers up to {}, and `{key}` is {}",
                    held.name(),
                    if held >= tier { "missing" } else { "there" }
                ));
            }
        }
        // The picture's own horizon, not the start view's: a fixed time could lie past the end of the march.
        let mut default = crate::real::start().1;
        default.playhead.t = sim.horizon.t;
        let (render, mut notes) = tiers::restore(value.get("render").cloned(), held, &default)?;
        let whole = notes.is_empty();
        let march = match field("march")? {
            serde_json::Value::String(m) => m,
            other => return Err(format!("march {other}")),
        };
        // The plan is unclear here; chose a note over a refusal, because the view is the same and only its pixels may
        // differ.
        if march != engine::embed_payload::march_identity() {
            notes.push("integrated under other constants than this build's".to_owned());
        }
        let f3_fill = match value.get("f3_fill").map(|v| v.as_str()) {
            None => F3Fill::default(),
            Some(Some("extend")) => F3Fill::Extend,
            Some(Some("fit")) => F3Fill::Fit,
            Some(other) => return Err(format!("f3_fill {other:?}")),
        };
        let warning = match field("warning")? {
            serde_json::Value::Null => None,
            serde_json::Value::String(w) => Some(w),
            other => return Err(format!("warning {other}")),
        };
        let view = Self {
            sim,
            render,
            f3_fill,
            warning,
            notes,
        };
        Ok(Held { view, march, whole })
    }

    /// The share link.
    pub fn link(&self) -> Result<String, String> {
        Ok(format!("{LINK_PREFIX}{}", percent_encode(&self.to_json()?)))
    }

    /// The sidecar a share link holds.
    pub fn from_link(link: &str) -> Result<Self, String> {
        Self::from_json(&link_snapshot(link).ok_or("not a share link")?)
    }
}

/// `f3_fill`'s value as the sidecar writes it.
pub fn fill_name(fill: F3Fill) -> &'static str {
    match fill {
        F3Fill::Extend => "extend",
        F3Fill::Fit => "fit",
    }
}

/// The snapshot JSON a share link carries, or `None` if `link` is not one.
pub fn link_snapshot(link: &str) -> Option<String> {
    percent_decode(link.strip_prefix(LINK_PREFIX)?)
}

/// `text` percent-encoded (RFC 3986 §2.1): every UTF-8 byte but the unreserved characters (§2.3) as `%XX`.
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The inverse of [`percent_encode`]: `None` for a malformed escape or bytes that are not UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `source` as `tEXt` takes it: printable ASCII, line feeds and tabs as they are, and every other character, the
/// backslash too, as `\u{…}`, so an escape can't be confused with a `\u{…}` the source already held.
pub(crate) fn latin1(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for c in source.chars() {
        if c != '\\' && (c == '\n' || c == '\t' || (' '..='~').contains(&c)) {
            out.push(c);
        } else {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        }
    }
    out
}

/// Writes `image` as a PNG to `out`: the sidecar in a `tEXt` chunk always, what fits of it in the low bits when `pxpack`,
/// and the stain's WGSL in a chunk of its own when given. What the low bits got is returned.
pub fn write_png(
    image: &Image,
    sidecar: &Sidecar,
    pxpack: bool,
    wgsl: Option<&str>,
    out: impl std::io::Write,
) -> Result<PixelEmbed, String> {
    let json = sidecar.to_json()?;
    let wgsl = wgsl.map(latin1);
    let extra: Vec<(&str, &str)> = wgsl.iter().map(|s| (WGSL_KEYWORD, s.as_str())).collect();
    let options = ExportOptions {
        pixels: pxpack,
        text: true,
    };
    let tiers = sidecar.tiered()?;
    embed_png::export_png_json(image, json.as_bytes(), &tiers, options, &extra, out)
        .map(|e| e.pixels)
}

/// Where a PNG's sidecar was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carrier {
    /// The low bits: the pixels alone.
    Pixels,
    /// The `tEXt` chunk, the pixels holding no record or less of it.
    Chunk,
}

/// The sidecar a PNG holds: its low bits' record first, else its `tEXt` chunk; refused where neither holds one.
///
/// Where the pixels hold less than the whole view, the chunk is read instead if it holds all of it and is of the same
/// physics, the march's constants included.
pub fn read_png(bytes: &[u8]) -> Result<(Sidecar, Carrier), String> {
    let found = embed_png::read_png(bytes)?;
    let text = |json: Vec<u8>| String::from_utf8(json).map_err(|e| e.to_string());
    let chunk = found.text.map(|chunk| match chunk {
        Ok((_, json)) => Sidecar::from_tiers(&text(json)?, Tier::Source),
        Err(e) => Err(e.to_string()),
    });
    let Outcome::Recovered(recovered) = &found.pixels else {
        return Ok((chunk.ok_or("no embedded state")??.view, Carrier::Chunk));
    };
    let json = embed_png::inflate(&recovered.record).map_err(|e| e.to_string())?;
    let pixels = Sidecar::from_tiers(&text(json)?, recovered.record.flags.tiers)?;
    match chunk {
        // A chunk of another physics is another picture's, whatever it holds. Don't compare the notes instead: they also
        // say when the constants are not this build's, so a chunk under this build's would hide that the picture's differ.
        Some(Ok(chunk))
            if !pixels.whole
                && chunk.whole
                && chunk.view.sim == pixels.view.sim
                && chunk.march == pixels.march =>
        {
            Ok((chunk.view, Carrier::Chunk))
        }
        _ => Ok((pixels.view, Carrier::Pixels)),
    }
}

/// The sidecar held by `bytes`: a PNG's, else a share link's or a snapshot JSON's text.
pub fn read_any(bytes: &[u8]) -> Result<(Sidecar, Option<Carrier>), String> {
    if bytes.starts_with(b"\x89PNG") {
        return read_png(bytes).map(|(s, c)| (s, Some(c)));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| e.to_string())?
        .trim();
    if text.starts_with(LINK_PREFIX) {
        return Sidecar::from_link(text).map(|s| (s, None));
    }
    Sidecar::from_json(text).map(|s| (s, None))
}

/// Where the figure is on the window, in pixels, as egui-wgpu sets its pass: the window's viewport `[w, h]` and the
/// figure's clip rect `[x0, y0, x1, y1]`, each edge rounded as the scissor rounds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The window, in pixels: the figure's viewport.
    pub window: [u32; 2],
    /// The figure's clip rect, in pixels.
    pub clip: [u32; 4],
}

impl Frame {
    /// The frame of a figure clipped to `clip` in a window `window`, both in points, at `pixels_per_point`.
    pub fn of(window: eframe::egui::Rect, clip: eframe::egui::Rect, pixels_per_point: f32) -> Self {
        let px = |v: f32| (v * pixels_per_point).round().max(0.0) as u32;
        Self {
            window: [px(window.width()), px(window.height())],
            clip: [
                px(clip.min.x),
                px(clip.min.y),
                px(clip.max.x),
                px(clip.max.y),
            ],
        }
    }

    /// The export's size at `multiple` times the figure's pixels.
    pub fn size(&self, multiple: u32) -> [u32; 2] {
        let [x0, y0, x1, y1] = self.clip;
        [
            x1.saturating_sub(x0) * multiple,
            y1.saturating_sub(y0) * multiple,
        ]
    }
}

/// egui's shapes drawn over the figure in an export, tessellated at the export's pixels per point, in the window's
/// points; the font atlas and any other texture they sample.
#[derive(Default)]
pub struct Overlay {
    /// The shapes, tessellated.
    pub primitives: Vec<eframe::egui::ClippedPrimitive>,
    /// The textures the primitives sample, whole.
    pub textures: Vec<(eframe::egui::TextureId, eframe::egui::epaint::ImageDelta)>,
    /// The pixels per point the primitives were tessellated at: the window's times the export's multiple.
    pub pixels_per_point: f32,
}

/// The figure of `canvas` drawn offscreen at `multiple` times its pixels on a target of `format`, the target first
/// cleared to `clear` (8-bit sRGB, the window's clear colour), `overlay` drawn over it, read back as 8-bit RGBA rows
/// from the top. Refused where the format is not 8-bit RGBA or BGRA, or the device cannot draw the size.
pub fn read_figure(
    canvas: &dyn Canvas,
    format: wgpu::TextureFormat,
    frame: Frame,
    multiple: u32,
    clear: [u8; 4],
    overlay: &Overlay,
) -> Result<Image, String> {
    let bgra = match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        other => return Err(format!("{other:?} is not an 8-bit RGBA target")),
    };
    let context = canvas.context();
    let (device, queue) = (&context.device, &context.queue);
    let [w, h] = frame.size(multiple);
    let viewport = frame.window.map(|v| v * multiple);
    let [x0, y0, x1, y1] = frame.clip.map(|v| v * multiple);
    let max = device.limits().max_texture_dimension_2d;
    if w == 0 || h == 0 {
        return Err("the figure has no pixels".to_owned());
    }
    // The viewport is the whole window's, so it is the window that must fit, not only the export.
    if viewport.iter().chain(&[x1, y1]).any(|&v| v > max) {
        return Err(format!(
            "{} × {} is more than this device draws ({max})",
            viewport[0], viewport[1]
        ));
    }
    let extent = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    // Don't shrink the target to the clip rect with the overlay translated onto it: egui-wgpu dithers on each
    // fragment's position in the target, so a text edge would get other noise than the screen's.
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("export"),
        size: wgpu::Extent3d {
            width: x1,
            height: y1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::COPY_SRC),
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("export readback"),
        size: u64::from(row) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
        mapped_at_creation: false,
    });
    // The options the window's renderer has (egui-wgpu's defaults), dithering included.
    let mut renderer = eframe::egui_wgpu::Renderer::new(device, format, Default::default());
    for (id, delta) in &overlay.textures {
        renderer.update_texture(device, queue, *id, delta);
    }
    let screen = eframe::egui_wgpu::ScreenDescriptor {
        size_in_pixels: [x1, y1],
        pixels_per_point: overlay.pixels_per_point,
    };
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut commands =
        renderer.update_buffers(device, queue, &mut encoder, &overlay.primitives, &screen);
    {
        // Cleared as egui-wgpu clears the window: gamma-space components of the 8-bit clear colour.
        let [r, g, b, a] = clear.map(|c| f64::from(c) / 255.0);
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        // Don't draw into a viewport of the export's own size with the placement recomputed for it: the fragment
        // positions would come from other arithmetic and a texel edge could round the other way. The window's viewport
        // gives each pixel the screen's own position.
        pass.set_viewport(0.0, 0.0, viewport[0] as f32, viewport[1] as f32, 0.0, 1.0);
        canvas.draw_figure(&mut pass, format);
        renderer.render(&mut pass, &overlay.primitives, &screen);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        extent,
    );
    commands.push(encoder.finish());
    queue.submit(commands);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let mapped = slice.get_mapped_range().map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let start = y * row as usize;
        bytes.extend_from_slice(&mapped[start..start + (w * 4) as usize]);
    }
    drop(mapped);
    readback.unmap();
    if bgra {
        for px in bytes.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
    }
    Ok(Image {
        width: w,
        height: h,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes,
    })
}
