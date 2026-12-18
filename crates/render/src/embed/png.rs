//! The PNG export with provenance (`principia_dd_image_embedding.md` §9): a figure export is exactly the renderer's
//! pixels, a share export also carries the payload in the pixels' low bits, and both carry it in a `tEXt` chunk, which
//! changes no pixel. [`read_png`] is the way back: the pixel reader's three outcomes and the chunk's payload.
//!
//! The record's payload is the canonical JSON compressed with raw DEFLATE ([`compress`]); the `tEXt` chunk holds the
//! JSON itself, so anything can read it.
//!
//! The plan is unclear here; chose the `tEXt` chunk on by default for a figure export as well as a share, because it
//! changes no pixel and the pixels-off default is what keeps a measured figure free of structure.

use std::io::{Cursor, Write};

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use super::payload::{Payload, PayloadError};
use super::reader::{read, Outcome};
use super::record::{Record, VERSION};
use super::writer::{embed, EmbedError, Placed};
use super::Image;
use crate::export::write_png_with;
use crate::headless::Image as Readback;

/// The `tEXt` chunk's keyword.
pub const TEXT_KEYWORD: &str = "Principia";

/// DEFLATE's level 9: the payload is written once and read often, and the smaller it is the smaller the image that
/// holds it.
const DEFLATE_LEVEL: u8 = 9;

/// The most a payload may inflate to, so a corrupt record cannot make a reader allocate without bound.
const INFLATE_LIMIT: usize = 16 << 20;

/// What an export is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    /// A scientific figure: the renderer's pixels, untouched.
    Figure,
    /// An image to share: it carries its own provenance in its pixels.
    Share,
}

/// What an export writes besides the renderer's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    /// Embed the payload in the pixels' low bits.
    pub pixels: bool,
    /// Write the payload as a `tEXt` chunk.
    pub text: bool,
}

impl ExportOptions {
    /// The defaults of `kind`: pixel embedding off for a figure and on for a share; the `tEXt` chunk on for both.
    pub fn defaults(kind: ExportKind) -> Self {
        Self {
            pixels: kind == ExportKind::Share,
            text: true,
        }
    }
}

/// What the pixel embedding did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelEmbed {
    /// Not asked for: the pixels are the renderer's.
    Off,
    /// Written, so many records.
    Embedded(Placed),
    /// Asked for, but not one tile of the record fits the image: nothing was written to the pixels. The writer never
    /// truncates; the `tEXt` chunk still carries the payload whole.
    TooSmall {
        /// The tile side the record needs, in pixels.
        side: u32,
    },
}

/// What an export wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The pixel embedding.
    pub pixels: PixelEmbed,
    /// Whether the `tEXt` chunk was written.
    pub text: bool,
}

/// What [`read_png`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The pixel reader's outcome.
    pub pixels: Outcome,
    /// The `tEXt` chunk's record version and payload bytes (the JSON), if the PNG has the chunk; its error where the
    /// chunk is there and malformed, so a readable pixel record is never hidden by it.
    pub text: Option<Result<(u8, Vec<u8>), PayloadError>>,
}

/// The payload as a record carries it: its JSON, DEFLATE-compressed.
pub fn compress(payload: &Payload) -> Result<Vec<u8>, PayloadError> {
    Ok(compress_to_vec(&payload.to_bytes()?, DEFLATE_LEVEL))
}

/// The payload a record's bytes hold: inflated, then read as JSON.
pub fn payload_of(record: &Record) -> Result<Payload, PayloadError> {
    Payload::from_bytes(&inflate(record)?)
}

/// The JSON bytes a record holds: its payload inflated.
pub fn inflate(record: &Record) -> Result<Vec<u8>, PayloadError> {
    decompress_to_vec_with_limit(&record.payload, INFLATE_LIMIT)
        .map_err(|e| PayloadError(format!("the record's payload does not inflate: {e:?}")))
}

/// The `tEXt` text of `payload`: the record version in decimal, a line feed, the JSON with every character outside
/// `0x20`–`0x7E` as its `\uXXXX` escape, so the text is Latin-1 and two writers write the same bytes.
pub fn text_of(payload: &Payload) -> Result<String, PayloadError> {
    text_of_json(&payload.to_bytes()?)
}

/// [`text_of`] of any record's JSON bytes.
pub fn text_of_json(json: &[u8]) -> Result<String, PayloadError> {
    let json = std::str::from_utf8(json)
        .map_err(|e| PayloadError(format!("the payload is not UTF-8: {e}")))?;
    let mut text = format!("{VERSION}\n");
    for c in json.chars() {
        if (' '..='~').contains(&c) {
            text.push(c);
        } else {
            // serde_json escapes every control character itself, so only non-ASCII reaches here; UTF-16's units give
            // a surrogate pair above U+FFFF, as JSON writes it.
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                text.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Ok(text)
}

/// The record version and JSON bytes a `tEXt` text holds, the escapes read back to the characters they stand for; an
/// error where the version is not [`VERSION`].
pub fn parse_text(text: &str) -> Result<(u8, Vec<u8>), PayloadError> {
    let (version, json) = text
        .split_once('\n')
        .ok_or_else(|| PayloadError("the chunk has no line feed after its version".to_owned()))?;
    let version = version
        .parse::<u8>()
        .map_err(|_| PayloadError(format!("{version:?} is not a record version")))?;
    if version != VERSION {
        return Err(PayloadError(format!(
            "the chunk is record version {version}; only {VERSION} is read"
        )));
    }
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| PayloadError(format!("the chunk's text is not JSON: {e}")))?;
    let bytes = serde_json::to_vec(&value).map_err(|e| PayloadError(e.to_string()))?;
    Ok((version, bytes))
}

/// Writes `image` as a PNG to `out` with the provenance `options` ask for: the payload in the low bits of the pixels
/// and/or a `tEXt` chunk. With both off, the PNG is the renderer's pixels alone, byte for byte.
pub fn export_png(
    image: &Readback,
    payload: &Payload,
    options: ExportOptions,
    out: impl Write,
) -> Result<Exported, String> {
    let json = payload.to_bytes().map_err(|e| e.to_string())?;
    export_png_json(image, &json, payload.carries_source(), options, &[], out)
}

/// [`export_png`] of any record's JSON bytes, `source` its header's custom-source flag, with `extra` written as further
/// `tEXt` chunks, keyword then text, after the record's.
pub fn export_png_json(
    image: &Readback,
    json: &[u8],
    source: bool,
    options: ExportOptions,
    extra: &[(&str, &str)],
    out: impl Write,
) -> Result<Exported, String> {
    // Check the readback before embedding: `Image::new` would panic on a size the plain export refuses.
    write_png_with(image, &image.bytes, &[], std::io::sink())?;
    let mut bytes = image.bytes.clone();
    let mut pixels = PixelEmbed::Off;
    if options.pixels {
        let mut canvas = Image::new(image.width, image.height, true, bytes);
        let compressed = compress_to_vec(json, DEFLATE_LEVEL);
        // The plan is unclear here; chose to leave the pixels untouched when the whole payload does not fit, because
        // dropping custom source (and then colour) to fit is the tiers' task, not this export's.
        pixels = match embed(&mut canvas, &compressed, source) {
            Ok(placed) => PixelEmbed::Embedded(placed),
            Err(EmbedError::TooSmall { side, .. }) => PixelEmbed::TooSmall { side },
            Err(e) => return Err(format!("{e:?}")),
        };
        bytes = canvas.pixels().to_vec();
    }
    let text = options
        .text
        .then(|| text_of_json(json))
        .transpose()
        .map_err(|e| e.to_string())?;
    let chunks: Vec<(&str, &str)> = text
        .iter()
        .map(|t| (TEXT_KEYWORD, t.as_str()))
        .chain(extra.iter().copied())
        .collect();
    write_png_with(image, &bytes, &chunks, out)?;
    Ok(Exported {
        pixels,
        text: text.is_some(),
    })
}

/// Reads a PNG: the pixel reader's outcome on its 8-bit RGB or RGBA pixels, and its `tEXt` chunk, if any.
pub fn read_png(png_bytes: &[u8]) -> Result<Found, String> {
    let mut reader = png::Decoder::new(Cursor::new(png_bytes))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("an image too large")?];
    let frame = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    let alpha = match (frame.color_type, frame.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => true,
        (png::ColorType::Rgb, png::BitDepth::Eight) => false,
        (color, depth) => return Err(format!("{color:?} at {depth:?} is not 8-bit RGB or RGBA")),
    };
    data.truncate(frame.buffer_size());
    let text = reader
        .info()
        .uncompressed_latin1_text
        .iter()
        .find(|chunk| chunk.keyword == TEXT_KEYWORD)
        .map(|chunk| parse_text(&chunk.text));
    let image = Image::new(frame.width, frame.height, alpha, data);
    Ok(Found {
        pixels: read(&image),
        text,
    })
}
