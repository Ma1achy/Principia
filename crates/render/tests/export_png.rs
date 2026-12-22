//! The PNG export with provenance (`principia_dd_image_embedding.md` §9): `export_png_defaults` and
//! `embed_transforms`. Each registers its negative control.
//!
//! Pass criteria, fixed before any run:
//! - `export_png_defaults`: the figure defaults are pixels off and `tEXt` on, the share defaults both on. A figure
//!   export's decoded pixels equal the renderer's bytes exactly (max |Δ| = 0) and the pixel reader says no embedded
//!   state; a share export's decoded pixels differ from the renderer's by at most 1 per channel, differ somewhere, and
//!   the reader recovers the payload; both PNGs hold one `Principia` `tEXt` chunk whose payload equals the written one
//!   and whose first line is the record version.
//! - `embed_transforms`: a share export at 256², put through each of crop (aligned and at a 37 px offset), rotation by
//!   90°/180°/270°, a flip, a PNG re-encode and an alpha strip, recovers a payload equal to the written one; the
//!   exported pixels differ from the renderer's by at most 1 per channel.
//! - `export_png_refusals`: a readback whose bytes are not `width × height` RGBA texels is refused by a share export
//!   with an error, not a panic; a share PNG whose `Principia` chunk is replaced by malformed text still reads its
//!   pixel record, and the chunk's error is reported beside it.
//! - `export_png_text_chunk`: a payload whose strings hold non-ASCII (U+00E9, U+4E2D, U+1F600) is written as a `tEXt`
//!   text with no byte outside 0x20–0x7E but its one line feed, and reads back to a payload equal to the written one.

use std::collections::BTreeMap;

use render::embed::payload::{
    Brightness, Build, Chart, Colour, Ensemble, Escape, FastMath, IntegratorOccupant, Node,
    Payload, Polarity, Quality, Sim, Slice, Tier, FORMAT,
};
use render::embed::png::{
    export_png, parse_text, payload_of, read_png, text_of, ExportKind, ExportOptions,
};
use render::embed::reader::Outcome;
use render::embed::record::VERSION;
use render::headless::Image as Readback;
use serde_json::json;
use validation::negative_control;

const SIDE: u32 = 256;

fn payload(label: &str) -> Payload {
    Payload {
        build: Build {
            decoder: "00000000000000a1".to_owned(),
            schema: "00000000000000b2".to_owned(),
            format: FORMAT.to_owned(),
            entries: ["mass", "alpha", "beta", "momenta"]
                .map(|b| (b.to_owned(), "1".to_owned()))
                .into(),
        },
        slice: Slice {
            chart: Chart {
                id: "latent".to_owned(),
                params: json!({"mapping":["warped","linear"],"window":{"x":[0.25,0.75]}}),
                definition: None,
                edges: Default::default(),
            },
            z0: [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8],
            q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            frame: json!({"normal":7,"tau1":12.5,"tau2":-3.0,"tilt_map":"sheet","tilt_x":3,"tilt_y":4}),
            lock: true,
            z_locked: [0.0, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.9],
            delta: Some([0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.1]),
            blocks: json!({"alpha":{"id":"periodic","params":{}},"mass":{"id":"softplus","params":{"mu_max":4.0}}}),
        },
        sim: Sim {
            t_horizon: 50.0,
            delta_sync: 0.05,
            kernel_variant: json!("standard"),
            quality: Quality {
                tau: 1.25,
                spread_copy: true,
                ftle: false,
            },
            dt_macro: 0.001_5,
            n_max: 64,
            r_sub: 0.05,
            gamma_sub: 1.5,
            r_coll: 0.001,
            r_close: 0.01,
            eps_e: 1e-6,
            eps_l: 2e-6,
            tau: 3e-3,
            escape_window: 0.4,
            integrator: IntegratorOccupant {
                stepper: "Production(Rk4)".to_owned(),
                regularisation: "Heggie(Eq22)".to_owned(),
            },
            fast_math: FastMath::Off,
            escape: Escape {
                rule: "chazy".to_owned(),
                params: BTreeMap::new(),
                stop_on_escape: true,
            },
        },
        ensemble: Ensemble { e: 3, n: 9 },
        colour: Some(Colour {
            nodes: vec![Node {
                id: 0,
                kind: "combiner".to_owned(),
                occupant: Some(label.to_owned()),
                params: BTreeMap::from([("gain".to_owned(), vec![0.5, 1.5])]),
                ramp: None,
                custom: false,
                source: None,
            }],
            wires: vec![[0, 1, 0]],
            brightness: Some(Brightness {
                field: "ftle".to_owned(),
                polarity: Polarity::Low,
                ramp_window: [0.125, 3.5],
            }),
            time_axis: Some(json!({"mode":"sheet"})),
            view: Some(json!({"playhead":{"t":12.5}})),
        }),
        tier: Tier::default(),
    }
}

/// A pseudo-random opaque `side`² readback, as a rendered slice's low bits are not regular.
fn readback(side: u32) -> Readback {
    let mut x = 0x9E37_79B9u32;
    let mut bytes: Vec<u8> = (0..side * side * 4)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect();
    for a in bytes.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    Readback {
        width: side,
        height: side,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes,
    }
}

/// The PNG's pixels as the decoder gives them, and its colour type.
fn decode(file: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .expect("the PNG reads");
    let mut data = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut data).expect("the PNG decodes");
    data.truncate(info.buffer_size());
    data
}

fn max_delta(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len(), "the images are not the same size");
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

fn exported(image: &Readback, p: &Payload, kind: ExportKind) -> Vec<u8> {
    let mut file = Vec::new();
    export_png(image, p, ExportOptions::defaults(kind), &mut file).expect("the export writes");
    file
}

fn check_defaults(kind: ExportKind, pixels_embedded: bool) {
    let want = ExportOptions::defaults(kind);
    assert_eq!(
        (want.pixels, want.text),
        (pixels_embedded, true),
        "the export defaults for {kind:?} are not pixels {pixels_embedded}, text on"
    );
    let image = readback(SIDE);
    let p = payload("pass_through");
    let file = exported(&image, &p, kind);
    let delta = max_delta(&decode(&file), &image.bytes);
    let found = read_png(&file).expect("the PNG reads back");
    if pixels_embedded {
        assert!(
            delta == 1,
            "a share export's pixels moved by {delta}, not by exactly 1 at most"
        );
        let Outcome::Recovered(r) = &found.pixels else {
            panic!(
                "a share export's pixels carry no record: {:?}",
                found.pixels
            );
        };
        assert_eq!(payload_of(&r.record).expect("the payload reads"), p);
    } else {
        assert_eq!(delta, 0, "a figure export's pixels are not the renderer's");
        assert_eq!(
            found.pixels,
            Outcome::None,
            "a figure export carries embedded state"
        );
    }
    let (version, json) = found
        .text
        .expect("the PNG has its tEXt chunk")
        .expect("the chunk reads");
    assert_eq!(version, VERSION, "the chunk's version is not the record's");
    assert_eq!(
        Payload::from_bytes(&json).expect("the chunk's payload reads"),
        p
    );
}

#[test]
fn export_png_defaults() {
    check_defaults(ExportKind::Figure, false);
    check_defaults(ExportKind::Share, true);
}

negative_control!(
    export_png_defaults,
    "a figure export written with pixel embedding on must fail the figure's bit-for-bit check",
    expected = "a figure export's pixels are not the renderer's",
    {
        let image = readback(SIDE);
        let mut file = Vec::new();
        let on = ExportOptions {
            pixels: true,
            text: true,
        };
        let done = export_png(&image, &payload("pass_through"), on, &mut file).unwrap();
        assert!(matches!(
            done.pixels,
            render::embed::png::PixelEmbed::Embedded(_)
        ));
        assert_eq!(
            max_delta(&decode(&file), &image.bytes),
            0,
            "a figure export's pixels are not the renderer's"
        );
    }
);

// --- The transforms, as a pipeline applies them -------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Step {
    Crop { x: u32, y: u32, side: u32 },
    Rot90,
    Rot180,
    Rot270,
    FlipH,
    Reencode,
    StripAlpha,
}

struct Rgba {
    side: (u32, u32),
    alpha: bool,
    data: Vec<u8>,
}

fn remap(img: &Rgba, side: (u32, u32), from: impl Fn(u32, u32) -> (u32, u32)) -> Rgba {
    let ch = if img.alpha { 4 } else { 3 };
    let mut data = Vec::new();
    for b in 0..side.1 {
        for a in 0..side.0 {
            let (x, y) = from(a, b);
            let at = ((y * img.side.0 + x) * ch) as usize;
            data.extend_from_slice(&img.data[at..at + ch as usize]);
        }
    }
    Rgba {
        side,
        alpha: img.alpha,
        data,
    }
}

fn apply(img: Rgba, step: Step) -> Rgba {
    let (w, h) = img.side;
    match step {
        Step::Crop { x, y, side } => remap(&img, (side, side), |a, b| (x + a, y + b)),
        Step::Rot90 => remap(&img, (h, w), |a, b| (w - 1 - b, a)),
        Step::Rot180 => remap(&img, (w, h), |a, b| (w - 1 - a, h - 1 - b)),
        Step::Rot270 => remap(&img, (h, w), |a, b| (b, h - 1 - a)),
        Step::FlipH => remap(&img, (w, h), |a, b| (w - 1 - a, b)),
        Step::Reencode => {
            let mut file = Vec::new();
            let mut enc = png::Encoder::new(&mut file, w, h);
            enc.set_color(if img.alpha {
                png::ColorType::Rgba
            } else {
                png::ColorType::Rgb
            });
            enc.set_depth(png::BitDepth::Eight);
            enc.set_deflate_compression(png::DeflateCompression::Level(9));
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&img.data).unwrap();
            writer.finish().unwrap();
            Rgba {
                data: decode(&file),
                ..img
            }
        }
        Step::StripAlpha => {
            let data = img
                .data
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            Rgba {
                side: img.side,
                alpha: false,
                data,
            }
        }
    }
}

/// `file` put through `steps` and written as a plain PNG, so only its pixels carry what is left.
fn through(file: &[u8], steps: &[Step]) -> Vec<u8> {
    let mut img = Rgba {
        side: (SIDE, SIDE),
        alpha: true,
        data: decode(file),
    };
    for &s in steps {
        img = apply(img, s);
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.side.0, img.side.1);
    enc.set_color(if img.alpha {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&img.data).unwrap();
    writer.finish().unwrap();
    out
}

fn check_transforms(break_it: bool) {
    let image = readback(SIDE);
    let p = payload("pass_through");
    let file = exported(&image, &p, ExportKind::Share);
    assert!(
        max_delta(&decode(&file), &image.bytes) <= 1,
        "the embedding moved a channel by more than 1"
    );
    let cases: [&[Step]; 8] = [
        &[Step::Crop {
            x: 0,
            y: 0,
            side: 128,
        }],
        &[Step::Crop {
            x: 37,
            y: 37,
            side: 192,
        }],
        &[Step::Rot90],
        &[Step::Rot180],
        &[Step::Rot270],
        &[Step::FlipH],
        &[Step::Reencode],
        &[Step::StripAlpha],
    ];
    for steps in cases {
        let mut moved = through(&file, steps);
        if break_it {
            // Zeroing the low bits is what a lossy pipeline does to the payload.
            moved = zero_low_bits(&moved);
        }
        match read_png(&moved).expect("the PNG reads").pixels {
            Outcome::Recovered(r) => {
                assert_eq!(payload_of(&r.record).expect("the payload reads"), p);
            }
            other => panic!("{steps:?} left no recovered record: {other:?}"),
        }
    }
}

fn zero_low_bits(file: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    data.truncate(info.buffer_size());
    data.iter_mut().for_each(|b| *b &= !1);
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, info.width, info.height);
    enc.set_color(info.color_type);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn embed_transforms() {
    check_transforms(false);
}

negative_control!(
    embed_transforms,
    "an image whose low bits were zeroed must fail the recovery check",
    expected = "left no recovered record",
    check_transforms(true)
);

// --- The tEXt chunk -------------------------------------------------------------------------------------------------

fn check_text(escape: bool) {
    let p = payload("pass é 中 😀");
    let text = text_of(&p).expect("the text writes");
    let (head, body) = text.split_once('\n').expect("a line feed");
    assert_eq!(head, VERSION.to_string());
    let bad = body.bytes().any(|b| !(0x20..=0x7E).contains(&b));
    assert!(!bad, "the text holds a byte outside 0x20-0x7E");
    assert!(
        body.contains("\\u00e9") && body.contains("\\ud83d\\ude00"),
        "an escape is missing or not lowercase"
    );
    let shown = if escape {
        text
    } else {
        text.replace("\\u00e9", "é")
    };
    let (_, json) = parse_text(&shown).expect("the text reads");
    assert_eq!(Payload::from_bytes(&json).expect("the payload reads"), p);
    assert!(shown.is_ascii(), "the text is not Latin-1 clean");
}

/// A text whose first line is `version` reads exactly when it is [`VERSION`].
fn check_text_version(version: u8) {
    let text = text_of(&payload("pass")).expect("the text writes");
    let (_, body) = text.split_once('\n').expect("a line feed");
    let got = parse_text(&format!("{version}\n{body}"));
    assert!(got.is_err(), "record version {version} was read");
}

#[test]
fn text_chunk_of_another_version_is_refused() {
    check_text_version(VERSION + 1);
    check_text_version(VERSION - 1);
}

negative_control!(
    text_chunk_of_another_version_is_refused,
    "the current version's text must fail the refusal check",
    expected = "was read",
    check_text_version(VERSION)
);

#[test]
fn export_png_text_chunk() {
    check_text(true);
}

negative_control!(
    export_png_text_chunk,
    "a text with a raw non-ASCII character must fail the Latin-1 check",
    expected = "the text is not Latin-1 clean",
    check_text(false)
);

// --- Refusals -------------------------------------------------------------------------------------------------------

fn check_refusals(chunk: &str) {
    let mut short = readback(SIDE);
    short.bytes.truncate(short.bytes.len() - 4);
    let options = ExportOptions::defaults(ExportKind::Share);
    let refused = export_png(&short, &payload("a"), options, Vec::new());
    assert!(refused.is_err(), "a short readback was not refused");

    let p = payload("a");
    let file = exported(&readback(SIDE), &p, ExportKind::Share);
    // The chunk's text swapped for `chunk`, as another tool may leave it.
    let swapped = rewrite_text(&file, "Principia", chunk);
    let found = read_png(&swapped).expect("the PNG reads");
    assert!(
        matches!(found.pixels, Outcome::Recovered(_)),
        "a bad chunk hid the pixel record"
    );
    assert!(
        matches!(found.text, Some(Err(_))),
        "a malformed chunk was not reported"
    );
}

/// `file` with its text chunk's keyword and text replaced.
fn rewrite_text(file: &[u8], keyword: &str, text: &str) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    data.truncate(info.buffer_size());
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, info.width, info.height);
    enc.set_color(info.color_type);
    enc.set_depth(png::BitDepth::Eight);
    enc.add_text_chunk(keyword.to_owned(), text.to_owned())
        .unwrap();
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn export_png_refusals() {
    check_refusals("3\nnot json");
}

negative_control!(
    export_png_refusals,
    "a PNG whose chunk is a valid payload reports no malformed chunk, so the check must fail",
    expected = "a malformed chunk was not reported",
    check_refusals(&text_of(&payload("a")).unwrap())
);
