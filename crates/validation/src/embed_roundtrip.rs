//! The image embedding's golden round trip and capacity gate (`principia_dd_image_embedding.md` §7, §9):
//! `cargo xtask golden embed-roundtrip` and `cargo xtask gate embed-capacity`.
//!
//! **The payload** is this build's own ([`payload`]): the engine's state with a non-default link, a saved tilted slice
//! and a locked anchor, built by `engine::embed_payload::payload`, so a field added to the payload is in the round trip
//! at once. From [`SHADER_FROM`] pixels up it also carries a custom node's full WGSL source ([`SHADER`]); below,
//! only the config travels, which is what §7 measures.
//!
//! **The golden** (`fixtures/golden/embed-roundtrip/resolutions.json`): at each supported resolution a pseudo-random
//! opaque readback is exported as a share PNG, written to bytes, read back, and the recovered payload must equal the
//! written one in its canonical bytes. Its control, the same PNG with every low bit zeroed, must read as no embedded
//! state. The chunk's payload must equal it too.
//!
//! The plan is unclear here; chose a tilted, locked slice under a non-default link as the "saved tilted chart", because
//! `SimConfig`'s chart holds only a window and axis mappings, and the tilt lives in the slice frame and plane.
//! The plan is unclear here; chose `present.wgsl` as the "full shader", because the repository holds no 11 kB fragment
//! shader to embed and a shipped library file is of that size.
//! The plan is unclear here; chose the pseudo-random canvas, because the writer's capacity does not depend on what
//! the pixels are and a flat canvas would hide a bit that lands in the wrong place.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use engine::contract::fast_math::FastMath;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use engine::contract::sim_config::{
    Chart, Collision, Escape, EscapeRule, Horizon, Integrator, KernelVariant, Links, Lock, Plane,
    Quality, SimConfig, Slice, SliceFrame, TiltMap, Window,
};
use engine::contract::sim_uniforms::SimUniforms;
use engine::embed_payload::{payload as engine_payload, Settings};
use engine::path::tilt_vector;
use engine::stain::{NodeKind, Occupant, StainGraph};
use kernel::generated::links::{PeriodicBeta, Select, SigmoidQ, SoftmaxTanh, TanhAlpha};
use kernel::occupant::{Occupant as Stepper, Selection};
use kernel::regularisation::pairs::{Choice, HeggieTime};
use render::embed::payload::{Brightness, Payload, Polarity};
use render::embed::png::{compress, export_png, payload_of, read_png, ExportOptions, PixelEmbed};
use render::embed::reader::Outcome;
use render::embed::record::{placed_records, record_len};
use render::headless::Image as Readback;
use serde::Deserialize;

use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{Gate, GateConfig};

/// The gate's name, and the golden's: their directories under `fixtures/`.
pub const GATE: &str = "embed-capacity";
/// The golden suite's name.
pub const GOLDEN: &str = "embed-roundtrip";

/// The shader the payload carries from [`SHADER_FROM`] up: the largest library file short of the prelude, of the size
/// of §7's measured full shader (11,367 B).
const SHADER: &str = include_str!("../../render/shaders/wgsl/lib/present.wgsl");

/// The smallest side at which the payload carries a custom node's full source (§7: "from 128² up").
pub const SHADER_FROM: u32 = 128;

type TanhAlphaLinks =
    Select<SoftmaxTanh, TanhAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

/// This build's payload for a tilted, locked slice under `tanh_alpha` at `μ_max = 4`, with `shader` the source of a
/// custom node when given.
pub fn payload(shader: Option<&str>) -> Result<Payload, String> {
    let mut links = Links::of::<TanhAlphaLinks>()?;
    links.mass.params.insert("mu_max".to_owned(), 4.0);
    let axis = |k: usize| -> [f64; 8] { std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }) };
    // Full-mantissa vectors: the round trip is bitwise, and a short decimal would hide a lost low bit.
    let q1 =
        tilt_vector(&axis(0).map(|x| 0.65 * x), 30.0, &axis(4)).map_err(|e| format!("{e:?}"))?;
    let q2 =
        tilt_vector(&axis(1).map(|x| 0.5 * x), 20.0, &axis(6)).map_err(|e| format!("{e:?}"))?;
    let sim = SimConfig {
        chart: Chart {
            window: Window {
                centre: [0.3, 0.6],
                half: [0.125, 0.25],
            },
            mapping: Default::default(),
        },
        plane: Plane {
            z0: [0.25, -0.5, 0.125, -0.25, 0.375, 0.0625, -0.75, 0.5],
            q1,
            q2,
        },
        slice: Slice {
            frame: SliceFrame {
                normal: 7,
                tilt_x: 4,
                tilt_y: 6,
                tilt_map: TiltMap::Sheet,
                tau1: 30.0,
                tau2: 20.0,
            },
        },
        lock: Lock {
            locked: true,
            z_locked: [0.0; 8],
        },
        links,
        integrator: Integrator {},
        kernel_variant: KernelVariant::Physics,
        horizon: Horizon { t: 50.0 },
        collision: Collision::default(),
        escape: Escape {
            rule: EscapeRule::Chazy,
            params: Default::default(),
            stop_on_escape: true,
        },
        quality: Quality {},
    };
    let mut graph = StainGraph::new();
    if let Some(text) = shader {
        graph
            .add(NodeKind::Post, Occupant::Custom(text.to_owned()))
            .map_err(|e| format!("{e:?}"))?;
    }
    let render = RenderState {
        stain_graph: graph,
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
    };
    let uniforms = SimUniforms::default();
    engine_payload(
        &sim,
        &render,
        &Settings {
            uniforms: &uniforms,
            stepper: Selection::Production(Stepper::Rk4),
            regularisation: Choice::Heggie(HeggieTime::Eq22),
            fast_math: FastMath::Off,
            ensemble: (3, 9),
            brightness: Some(Brightness {
                field: "ftle".to_owned(),
                polarity: Polarity::Low,
                ramp_window: [0.125, 3.5],
            }),
            quality: BTreeMap::new(),
        },
    )
}

/// The payload at a `side`² image: with the shader from [`SHADER_FROM`] up.
pub fn payload_at(side: u32) -> Result<Payload, String> {
    payload((side >= SHADER_FROM).then_some(SHADER))
}

/// A pseudo-random opaque `width` × `height` readback (xorshift), as a rendered slice's low bits are not regular.
pub fn canvas(width: u32, height: u32) -> Readback {
    let mut x = 0x9E37_79B9u32;
    let mut bytes: Vec<u8> = (0..u64::from(width) * u64::from(height) * 4)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect();
    bytes.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    Readback {
        width,
        height,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes,
    }
}

/// How many RGB-plane records of `payload` a `width` × `height` image holds, and the payload's compressed size.
pub fn capacity(width: u32, height: u32, payload: &Payload) -> Result<(u16, usize), String> {
    let bytes = compress(payload).map_err(|e| e.to_string())?;
    Ok((placed_records(width, height, bytes.len()), bytes.len()))
}

/// `resolutions.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolutions {
    /// What the list is, and where it is cited.
    pub description: String,
    /// The supported resolutions, the side of each square image.
    pub sides: Vec<u32>,
}

/// The golden's resolutions, read from its fixture.
pub fn resolutions(root: &Path) -> Result<Resolutions, String> {
    let path = root
        .join("fixtures/golden")
        .join(GOLDEN)
        .join("resolutions.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The round trip at `side`: the payload written, exported, and read back from the PNG's pixels and from its chunk.
/// `Ok` carries a report line; `Err` is the first thing that failed.
pub fn round_trip(side: u32) -> Result<String, String> {
    round_trip_with(
        side,
        ExportOptions {
            pixels: true,
            text: true,
        },
    )
}

/// [`round_trip`] under `options`: the pixels' half of it fails where they are not asked to carry the payload.
pub fn round_trip_with(side: u32, options: ExportOptions) -> Result<String, String> {
    let written = payload_at(side)?;
    let want = written.to_bytes().map_err(|e| e.to_string())?;
    let image = canvas(side, side);
    let mut file = Vec::new();
    let done = export_png(&image, &written, options, &mut file)?;
    let PixelEmbed::Embedded(placed) = done.pixels else {
        return Err(format!(
            "{side}²: the payload was not embedded: {:?}",
            done.pixels
        ));
    };
    let found = read_png(&file)?;
    let Outcome::Recovered(r) = &found.pixels else {
        return Err(format!("{side}²: the pixels read as {:?}", found.pixels));
    };
    let read = payload_of(&r.record).map_err(|e| format!("{side}²: {e}"))?;
    if read.to_bytes().map_err(|e| e.to_string())? != want {
        return Err(format!(
            "{side}²: the pixels' payload is not the written one"
        ));
    }
    let (_, text) = found
        .text
        .ok_or(format!("{side}²: no tEXt chunk"))?
        .map_err(|e| e.to_string())?;
    if text != want {
        return Err(format!(
            "{side}²: the chunk's payload is not the written one"
        ));
    }
    // The control: the same PNG's pixels with every low bit zeroed carry nothing, and the reader must say so.
    let blank = zero_low_bits(&file)?;
    match read_png(&blank)?.pixels {
        Outcome::None => {}
        other => return Err(format!("{side}²: the zeroed control read as {other:?}")),
    }
    let (_, len) = capacity(side, side, &written)?;
    Ok(format!(
        "{side}²: {} B compressed ({} B record), {} tile(s) in RGB, {} in alpha, shader {}",
        len,
        record_len(len),
        placed.rgb,
        placed.alpha,
        if written.carries_source() {
            "carried"
        } else {
            "not carried"
        }
    ))
}

/// `file`'s pixels with every low bit zeroed, as a PNG with no chunk.
fn zero_low_bits(file: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("an image too large")?];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    data.truncate(info.buffer_size());
    data.iter_mut().for_each(|b| *b &= !1);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, info.width, info.height);
    encoder.set_color(info.color_type);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// `cargo xtask golden embed-roundtrip`: every supported resolution round-trips; prints each one's line.
pub fn golden(root: &Path) -> Result<(), String> {
    let list = resolutions(root)?;
    let mut report = String::new();
    let mut failed = Vec::new();
    for &side in &list.sides {
        match round_trip(side) {
            Ok(line) => {
                let _ = writeln!(report, "pass  {line}");
            }
            Err(e) => {
                let _ = writeln!(report, "FAIL  {e}");
                failed.push(side);
            }
        }
    }
    print!("{report}");
    if failed.is_empty() {
        println!(
            "golden embed-roundtrip: {} resolution(s) round-trip bitwise",
            list.sides.len()
        );
        Ok(())
    } else {
        Err(format!("the round trip failed at {failed:?}"))
    }
}

/// An `embed-capacity` input, `fixtures/gates/embed-capacity/<input>.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// What the input is.
    pub description: String,
    /// The side of the square image.
    pub side: u32,
    /// Whether the payload carries the full shader.
    pub shader: bool,
}

/// The `embed-capacity` gate: the payload's records an image of the input's side holds, at least the threshold's.
pub struct EmbedCapacityGate;

impl Gate for EmbedCapacityGate {
    fn name(&self) -> &'static str {
        GATE
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = Input::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not an embed-capacity input: {e}"))?;
        let payload = payload((input.shader).then_some(SHADER))?;
        let (tiles, len) = capacity(input.side, input.side, &payload)?;
        let mut scatter = vec![format!(
            "{}² holds {tiles} RGB tile(s) of the {len} B compressed payload ({} B JSON, shader {}); the threshold is {}",
            input.side,
            payload.to_bytes().map_err(|e| e.to_string())?.len(),
            if input.shader { "carried" } else { "not carried" },
            config.threshold.value
        )];
        // §7's table for this payload, every supported resolution beside the one judged.
        for side in [64u32, 128, 256, 512, 1024] {
            scatter.push(format!(
                "{side}²: {} tile(s)",
                placed_records(side, side, len)
            ));
        }
        let pass = f64::from(tiles) >= config.threshold.value;
        Ok(GateReport {
            gate: GATE.to_owned(),
            input: name.to_owned(),
            description: input.description,
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: Some(Regions {
                count: RegionCount::Recorded(u32::from(tiles)),
                minimum: config.min_regions.clone(),
            }),
            negative_results: vec![if pass {
                format!("{}² holds a whole record: nothing is truncated", input.side)
            } else {
                format!(
                    "{}² holds no tile of the record: it is reported as not embedded, and the tEXt chunk carries it whole",
                    input.side
                )
            }],
        })
    }
}
