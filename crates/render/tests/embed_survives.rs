//! The image embedding's three searches on read and §7's "Survives" list (`principia_dd_image_embedding.md` §4, §7):
//! REQ-TOOL-063 (`embed_searches_*`) and REQ-TOOL-068 (`embed_survives_*`). Each test registers its negative control
//! (R-176).
//!
//! The transforms are written here as a pipeline applies them, forward from the image it is given, independently of
//! the reader's search, which undoes them. Rotations are counter-clockwise, as the reader's `Dihedral` names them.

use proptest::prelude::*;
use render::embed::reader::{read, Count, Dihedral, How, Outcome, Transform};
use render::embed::record::MAGIC;
use render::embed::tiers::Tier;
use render::embed::writer::embed;
use render::embed::{Image, Plane};
use validation::{negative_control, prop};

/// §7's measured config-only payload, deflated.
const CONFIG_PAYLOAD: usize = 382;

/// §7's config payload with the full shader, 382 + 2,969 B.
const SHADER_PAYLOAD: usize = 382 + 2969;

/// §7's survives-list resolution.
const SIZE: u32 = 512;

/// A pseudo-random byte stream (xorshift), `seed` picking the stream.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect()
}

/// An opaque `width` × `height` RGBA image whose R, G and B are pseudo-random, as a rendered slice's low bits are not
/// regular.
fn canvas(width: u32, height: u32, seed: u32) -> Image {
    let mut pixels = noise((width * height * 4) as usize, seed);
    for alpha in pixels.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    Image::new(width, height, true, pixels)
}

/// A `width` × `height` canvas with a `len`-byte payload embedded, and the payload.
fn embedded(width: u32, height: u32, len: usize, seed: u32) -> (Image, Vec<u8>) {
    let payload = noise(len, seed ^ 0x5EED);
    let mut image = canvas(width, height, seed);
    embed(&mut image, &payload, Tier::Physics).expect("the payload embeds");
    (image, payload)
}

// --- The transforms, as a pipeline applies them ---------------------------------------------------------------------

/// The `width` × `height` image whose pixel `(a, b)` is `image`'s pixel `from(a, b)`.
fn remap(image: &Image, width: u32, height: u32, from: impl Fn(u32, u32) -> (u32, u32)) -> Image {
    let channels = if image.has_alpha() { 4 } else { 3 };
    let mut pixels = Vec::with_capacity((width * height * channels) as usize);
    for b in 0..height {
        for a in 0..width {
            let (x, y) = from(a, b);
            let at = ((y * image.width() + x) * channels) as usize;
            pixels.extend_from_slice(&image.pixels()[at..at + channels as usize]);
        }
    }
    Image::new(width, height, image.has_alpha(), pixels)
}

/// The `width` × `height` region of `image` whose top-left pixel is `(x, y)`.
fn crop(image: &Image, x: u32, y: u32, width: u32, height: u32) -> Image {
    remap(image, width, height, |a, b| (x + a, y + b))
}

/// `image` under `transform`, as a pipeline's rotate, flip or transpose leaves it.
fn dihedral(image: &Image, transform: Dihedral) -> Image {
    let (w, h) = (image.width(), image.height());
    match transform {
        Dihedral::Identity => image.clone(),
        // Counter-clockwise: the top-right pixel becomes the top-left.
        Dihedral::Rot90 => remap(image, h, w, |a, b| (w - 1 - b, a)),
        Dihedral::Rot180 => remap(image, w, h, |a, b| (w - 1 - a, h - 1 - b)),
        // Counter-clockwise: the bottom-left pixel becomes the top-left.
        Dihedral::Rot270 => remap(image, h, w, |a, b| (b, h - 1 - a)),
        Dihedral::FlipH => remap(image, w, h, |a, b| (w - 1 - a, b)),
        Dihedral::FlipV => remap(image, w, h, |a, b| (a, h - 1 - b)),
        Dihedral::Transpose => remap(image, h, w, |a, b| (b, a)),
        // The bottom-right pixel becomes the top-left.
        Dihedral::AntiTranspose => remap(image, h, w, |a, b| (w - 1 - b, h - 1 - a)),
    }
}

/// `image` upscaled by `s`, nearest neighbour: each pixel an `s` × `s` block.
fn upscale(image: &Image, s: u32) -> Image {
    remap(image, image.width() * s, image.height() * s, |a, b| {
        (a / s, b / s)
    })
}

/// `image` saved as a PNG at deflate level 9 with adaptive filtering (§7: `optimize=True`, `compress_level=9`), and
/// loaded back.
fn png_round_trip(image: &Image) -> Image {
    let mut file = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut file, image.width(), image.height());
        encoder.set_color(if image.has_alpha() {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_deflate_compression(png::DeflateCompression::Level(9));
        encoder.set_filter(png::Filter::Adaptive);
        let mut writer = encoder.write_header().expect("the PNG header writes");
        writer
            .write_image_data(image.pixels())
            .expect("the PNG data writes");
    }
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .expect("the PNG reads");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut pixels).expect("the PNG decodes");
    pixels.truncate(info.buffer_size());
    Image::new(
        info.width,
        info.height,
        info.color_type == png::ColorType::Rgba,
        pixels,
    )
}

/// `image` with its top `rows` rows overwritten by other opaque pixels, as a paste over them leaves it.
fn overwrite_top(image: &Image, rows: u32, seed: u32) -> Image {
    let mut out = image.clone();
    let other = canvas(image.width(), rows, seed);
    out.pixels_mut()[..other.pixels().len()].copy_from_slice(other.pixels());
    out
}

/// Sets every low bit of `plane` to 0.
fn clear_plane(image: &mut Image, plane: Plane) {
    let alpha = image.has_alpha();
    for (i, byte) in image.pixels_mut().iter_mut().enumerate() {
        let is_alpha = alpha && i % 4 == 3;
        if is_alpha == (plane == Plane::Alpha) {
            *byte &= !1;
        }
    }
}

// --- The checks -----------------------------------------------------------------------------------------------------

/// `outcome` recovered `payload`, and its report is `how`.
fn check_recovered(outcome: &Outcome, payload: &[u8], how: How) {
    let Outcome::Recovered(recovered) = outcome else {
        panic!("the payload was not recovered: {outcome:?}");
    };
    assert_eq!(
        recovered.record.payload, payload,
        "the payload was not recovered"
    );
    assert_eq!(
        recovered.how, how,
        "the report does not say how it was recovered"
    );
}

/// A report: `dihedral`, decimation `decimate`, grid origin `(d, d)`, `tiles` of `of` RGB records, and `alpha`
/// records of as many alpha tiles (or `None` when the image has no alpha channel), nothing outvoted.
fn how(dihedral: Dihedral, decimate: u32, d: u32, tiles: (u32, u32), alpha: Option<u32>) -> How {
    how_of(dihedral, decimate, d, tiles, alpha.map(|n| (n, n)))
}

/// [`how`], with `alpha` the alpha records found and the alpha tiles expected.
fn how_of(
    dihedral: Dihedral,
    decimate: u32,
    d: u32,
    tiles: (u32, u32),
    alpha: Option<(u32, u32)>,
) -> How {
    How {
        transform: Transform {
            dx: d,
            dy: d,
            dihedral,
            decimate,
            rotation: None,
        },
        tiles: Count {
            found: tiles.0,
            of: tiles.1,
        },
        alpha: alpha.map(|(found, of)| Count { found, of }),
        outvoted: 0,
    }
}

// --- The three searches (REQ-TOOL-063) ------------------------------------------------------------------------------

/// A 128² image cropped at a 37 px offset to 91²: the RGB grid (side 33) starts at `33 − 37 mod 33 = 29` and holds
/// one tile row and column, `⌊(91 − 29) / 33⌋ = 1`; the alpha grid (side 57) starts at `57 − 37 = 20` and holds one,
/// `⌊(91 − 20) / 57⌋ = 1`.
#[test]
fn embed_searches_crop_37px_is_recovered_and_reported() {
    let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 1);
    let cropped = crop(&image, 37, 37, 91, 91);
    check_recovered(
        &read(&cropped),
        &payload,
        how(Dihedral::Identity, 1, 29, (1, 9), Some(1)),
    );
}

negative_control!(
    embed_searches_crop_37px_is_recovered_and_reported,
    "a grid origin of 0 is the uncropped image's, not the crop's",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 1);
        let cropped = crop(&image, 37, 37, 91, 91);
        check_recovered(
            &read(&cropped),
            &payload,
            how(Dihedral::Identity, 1, 0, (1, 9), Some(1)),
        )
    }
);

#[test]
fn embed_searches_rot270_is_recovered_and_reported() {
    let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 2);
    check_recovered(
        &read(&dihedral(&image, Dihedral::Rot270)),
        &payload,
        how(Dihedral::Rot270, 1, 0, (9, 9), Some(4)),
    );
}

negative_control!(
    embed_searches_rot270_is_recovered_and_reported,
    "rot270 is not rot90: a report of the other rotation must fail",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 2);
        check_recovered(
            &read(&dihedral(&image, Dihedral::Rot270)),
            &payload,
            how(Dihedral::Rot90, 1, 0, (9, 9), Some(4)),
        )
    }
);

#[test]
fn embed_searches_upscale_2_is_recovered_and_reported() {
    let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 3);
    check_recovered(
        &read(&upscale(&image, 2)),
        &payload,
        how(Dihedral::Identity, 2, 0, (9, 9), Some(4)),
    );
}

negative_control!(
    embed_searches_upscale_2_is_recovered_and_reported,
    "an image upscaled by 3 reports decimation 3, not 2",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 3);
        check_recovered(
            &read(&upscale(&image, 3)),
            &payload,
            how(Dihedral::Identity, 2, 0, (9, 9), Some(4)),
        )
    }
);

/// §4's own example: `{transform: rot270, decimate: 2, tiles: 9/9}`, a 128² image rotated 270° and upscaled ×2.
#[test]
fn embed_searches_report_is_sections_example() {
    let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 4);
    let transformed = upscale(&dihedral(&image, Dihedral::Rot270), 2);
    check_recovered(
        &read(&transformed),
        &payload,
        how(Dihedral::Rot270, 2, 0, (9, 9), Some(4)),
    );
}

negative_control!(
    embed_searches_report_is_sections_example,
    "the transformed image read as if untransformed is not §4's report",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(128, 128, CONFIG_PAYLOAD, 4);
        let transformed = upscale(&dihedral(&image, Dihedral::Rot270), 2);
        check_recovered(
            &read(&transformed),
            &payload,
            how(Dihedral::Identity, 1, 0, (9, 9), Some(4)),
        )
    }
);

/// A non-square image, so a transform that swaps width and height is told from one that does not.
#[test]
fn embed_searches_every_dihedral_transform_is_named() {
    let (image, payload) = embedded(132, 99, CONFIG_PAYLOAD, 5);
    // 132 × 99 holds 4 × 3 RGB tiles of side 33 and 2 × 1 alpha tiles of side 57.
    for transform in Dihedral::ALL {
        check_recovered(
            &read(&dihedral(&image, transform)),
            &payload,
            how(transform, 1, 0, (12, 12), Some(2)),
        );
    }
}

negative_control!(
    embed_searches_every_dihedral_transform_is_named,
    "the anti-transpose is not the transpose",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(132, 99, CONFIG_PAYLOAD, 5);
        check_recovered(
            &read(&dihedral(&image, Dihedral::AntiTranspose)),
            &payload,
            how(Dihedral::Transpose, 1, 0, (12, 12), Some(2)),
        )
    }
);

/// An upscaled image cropped by less than the scale is read whatever the decimation's phase: a crop of 1 px from an
/// ×3 upscale leaves blocks of 2 at the edge, and every third pixel still takes one of each block.
#[test]
fn embed_searches_decimation_needs_no_phase() {
    let (image, payload) = embedded(99, 66, CONFIG_PAYLOAD, 6);
    let up = upscale(&image, 3);
    let shifted = crop(&up, 1, 2, up.width() - 1, up.height() - 2);
    // 99 × 66 holds 3 × 2 RGB tiles and 1 × 1 alpha tile; the crop takes no whole source pixel's block away.
    check_recovered(
        &read(&shifted),
        &payload,
        how(Dihedral::Identity, 3, 0, (6, 6), Some(1)),
    );
}

negative_control!(
    embed_searches_decimation_needs_no_phase,
    "an ×3 upscale cropped by a whole block loses the grid's first column, so its origin moves",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(99, 66, CONFIG_PAYLOAD, 6);
        let up = upscale(&image, 3);
        let shifted = crop(&up, 3, 2, up.width() - 3, up.height() - 2);
        check_recovered(
            &read(&shifted),
            &payload,
            how(Dihedral::Identity, 3, 0, (6, 6), Some(1)),
        )
    }
);

/// The smallest record, an empty payload, has RGB side 8 and alpha side 13 (§2's tile rule), so its header wraps at
/// every side up to its own. An 8 × 13 image holds one tile of each plane, flush with its edges; upscaled ×2 and
/// rotated, its decimated view is again exactly the smallest side wide.
#[test]
fn embed_searches_smallest_tiles_flush_with_the_edges() {
    let (image, payload) = embedded(13, 13, 0, 7);
    check_recovered(
        &read(&image),
        &payload,
        how(Dihedral::Identity, 1, 0, (1, 1), Some(1)),
    );
    let (narrow, payload) = embedded(8, 13, 0, 8);
    let transformed = upscale(&dihedral(&narrow, Dihedral::Rot90), 2);
    check_recovered(
        &read(&transformed),
        &payload,
        how(Dihedral::Rot90, 2, 0, (1, 1), Some(0)),
    );
}

negative_control!(
    embed_searches_smallest_tiles_flush_with_the_edges,
    "an 8 × 13 image holds no alpha tile of side 13 × 13, so its alpha count is 0 of 0",
    expected = "the report does not say how it was recovered",
    {
        let (narrow, payload) = embedded(8, 13, 0, 8);
        check_recovered(
            &read(&narrow),
            &payload,
            how(Dihedral::Identity, 1, 0, (1, 1), Some(1)),
        )
    }
);

/// §7's config + full shader record has RGB side 95 and alpha side 165, wider than the header at both (43 and 128
/// pixels), so the header is read once and the side its `payload_len` gives is tried. A 95 × 165 crop of a 512²
/// image at the grids' origin holds one tile of each, flush with its edges; rotated, it is read through the search.
#[test]
fn embed_searches_wide_tiles_read_the_header_once() {
    let (image, payload) = embedded(SIZE, SIZE, SHADER_PAYLOAD, 9);
    let tile = crop(&image, 0, 0, 165, 165);
    check_recovered(
        &read(&dihedral(&tile, Dihedral::Rot180)),
        &payload,
        how(Dihedral::Rot180, 1, 0, (1, 25), Some(1)),
    );
}

negative_control!(
    embed_searches_wide_tiles_read_the_header_once,
    "a 164² crop holds no whole alpha tile of side 165",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(SIZE, SIZE, SHADER_PAYLOAD, 9);
        let tile = crop(&image, 0, 0, 164, 164);
        check_recovered(
            &read(&dihedral(&tile, Dihedral::Rot180)),
            &payload,
            how(Dihedral::Rot180, 1, 0, (1, 25), Some(1)),
        )
    }
);

/// A 660 B payload gives a 680 B record and RGB side 43, the first side the 128-bit header does not wrap at
/// (`⌈128 / 3⌉ = 43`), so the header is read once there and the record must be found once, not twice. A 43² image
/// holds that one tile, flush with its edges, and no alpha tile (the alpha side is 74).
#[test]
fn embed_searches_first_unwrapped_side_finds_the_record_once() {
    let (image, payload) = embedded(43, 43, 660, 16);
    check_recovered(
        &read(&image),
        &payload,
        how_of(Dihedral::Identity, 1, 0, (1, 1), Some((0, 0))),
    );
}

negative_control!(
    embed_searches_first_unwrapped_side_finds_the_record_once,
    "the record counted twice, 2 of 1, is not the report",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(43, 43, 660, 16);
        check_recovered(
            &read(&image),
            &payload,
            how_of(Dihedral::Identity, 1, 0, (2, 1), Some((0, 0))),
        )
    }
);

/// With the RGB plane cleared, the offset reported is the alpha grid's: a 37 px crop of a 512² image moves the alpha
/// grid (side 57) to `57 − 37 = 20`, and the cropped 475² view holds `⌊(475 − 20) / 57⌋² = 49` of its tiles.
#[test]
fn embed_searches_alpha_alone_reports_its_own_grid() {
    let (mut image, payload) = embedded(SIZE, SIZE, CONFIG_PAYLOAD, 10);
    clear_plane(&mut image, Plane::Rgb);
    check_recovered(
        &read(&crop(&image, 37, 37, 475, 475)),
        &payload,
        how(Dihedral::Identity, 1, 20, (0, 225), Some(49)),
    );
}

negative_control!(
    embed_searches_alpha_alone_reports_its_own_grid,
    "with the RGB plane kept, the offset reported is the RGB grid's, 29",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(SIZE, SIZE, CONFIG_PAYLOAD, 10);
        check_recovered(
            &read(&crop(&image, 37, 37, 475, 475)),
            &payload,
            how(Dihedral::Identity, 1, 20, (0, 225), Some(49)),
        )
    }
);

/// A 64² noise patch whose RGB plane spells the magic from its top-left pixel along its top row, as a tile of side 43
/// or more starts with it (`⌈32 / 3⌉ = 11` pixels), followed by noise, so its header's CRC fails.
fn magic_patch() -> Image {
    let mut patch = canvas(64, 64, 17);
    for (i, bit) in MAGIC
        .iter()
        .flat_map(|&byte| (0..8).rev().map(move |shift| (byte >> shift) & 1))
        .enumerate()
    {
        let at = (i / 3) * 4 + i % 3;
        patch.pixels_mut()[at] = (patch.pixels()[at] & !1) | bit;
    }
    patch
}

/// `image` with `patch` pasted over it, its top-left pixel at `(x, y)`.
fn paste(mut image: Image, patch: &Image, x: u32, y: u32) -> Image {
    let (width, row) = (image.width(), (patch.width() * 4) as usize);
    for b in 0..patch.height() {
        let from = (b * patch.width() * 4) as usize;
        let to = (((y + b) * width + x) * 4) as usize;
        image.pixels_mut()[to..to + row].copy_from_slice(&patch.pixels()[from..from + row]);
    }
    image
}

/// A 512² noise canvas holding the magic, but no intact header, where only the search finds it: off the writer's
/// grid at `(5, 7)`, rotated 90° at `(101, 203)` and upscaled ×2 at `(300, 300)`. The magic alone there is not state
/// present (§9's three outcomes), so the canvas reads as no state: the search's many views and pixels must not raise
/// the rate of false "state present" above the writer's grid's own.
fn magic_off_the_writer_grid() -> Image {
    let patch = magic_patch();
    let image = paste(canvas(SIZE, SIZE, 18), &patch, 5, 7);
    let image = paste(image, &dihedral(&patch, Dihedral::Rot90), 101, 203);
    paste(image, &upscale(&patch, 2), 300, 300)
}

/// `outcome` is "no embedded state".
fn check_no_state(outcome: &Outcome) {
    assert_eq!(outcome, &Outcome::None, "the canvas reads as state present");
}

#[test]
fn embed_searches_magic_alone_off_the_writer_grid_is_no_state() {
    check_no_state(&read(&magic_off_the_writer_grid()));
}

negative_control!(
    embed_searches_magic_alone_off_the_writer_grid_is_no_state,
    "the magic at the start of a tile of the writer's grid, (0, 0), is state present, corrupt",
    expected = "the canvas reads as state present",
    {
        check_no_state(&read(&paste(
            magic_off_the_writer_grid(),
            &magic_patch(),
            0,
            0,
        )))
    }
);

// --- §7's "Survives" list at 512² (REQ-TOOL-068) --------------------------------------------------------------------

/// One entry of §7's "Survives" list under the tiled variant (the arbitrary rotations need the hybrid variant).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Survive {
    /// PNG save/load, `optimize=True`, `compress_level=9`.
    Png,
    /// Alpha stripped entirely.
    AlphaStripped,
    /// Crop to 50 %: the central 256².
    CropHalf,
    /// Crop at an arbitrary 37 px offset: the 475² from `(37, 37)`.
    Crop37,
    /// The 37 px crop, then a PNG round trip.
    CropPng,
    /// Rotate 90, 180 or 270, flip h or v, transpose.
    Dihedral(Dihedral),
    /// Nearest upscale ×2 or ×3.
    Upscale(u32),
    /// Rot90 and nearest upscale ×2 or ×3 together.
    Rot90Upscale(u32),
    /// The top 50 % overwritten.
    OverwriteTop,
}

/// §7's list, every entry once.
const SURVIVES: [Survive; 16] = [
    Survive::Png,
    Survive::AlphaStripped,
    Survive::CropHalf,
    Survive::Crop37,
    Survive::CropPng,
    Survive::Dihedral(Dihedral::Rot90),
    Survive::Dihedral(Dihedral::Rot180),
    Survive::Dihedral(Dihedral::Rot270),
    Survive::Dihedral(Dihedral::FlipH),
    Survive::Dihedral(Dihedral::FlipV),
    Survive::Dihedral(Dihedral::Transpose),
    Survive::Upscale(2),
    Survive::Upscale(3),
    Survive::Rot90Upscale(2),
    Survive::Rot90Upscale(3),
    Survive::OverwriteTop,
];

impl Survive {
    /// `image` as the entry leaves it; `seed` picks what overwrites the top half.
    fn apply(self, image: &Image, seed: u32) -> Image {
        match self {
            Self::Png => png_round_trip(image),
            Self::AlphaStripped => image.without_alpha(),
            Self::CropHalf => crop(image, SIZE / 4, SIZE / 4, SIZE / 2, SIZE / 2),
            Self::Crop37 => crop(image, 37, 37, SIZE - 37, SIZE - 37),
            Self::CropPng => png_round_trip(&Self::Crop37.apply(image, seed)),
            Self::Dihedral(transform) => dihedral(image, transform),
            Self::Upscale(s) => upscale(image, s),
            Self::Rot90Upscale(s) => upscale(&dihedral(image, Dihedral::Rot90), s),
            Self::OverwriteTop => overwrite_top(image, SIZE / 2, seed),
        }
    }

    /// The report a 512² image with §7's config payload gives after the entry. The RGB grid has side 33 and 15 × 15
    /// tiles (§7's 225), the alpha grid side 57 and 8 × 8.
    fn report(self) -> How {
        let all = (225, 225);
        match self {
            // §7: 225/225 tiles.
            Self::Png => how(Dihedral::Identity, 1, 0, all, Some(64)),
            // §7: 225/225, RGB is systematic.
            Self::AlphaStripped => how(Dihedral::Identity, 1, 0, all, None),
            // From 128: the RGB grid at 33 − 128 mod 33 = 4, ⌊(256 − 4) / 33⌋ = 7 a side; the alpha grid at
            // 57 − 128 mod 57 = 43, ⌊(256 − 43) / 57⌋ = 3 a side. The origin reported is the RGB grid's.
            Self::CropHalf => how(Dihedral::Identity, 1, 4, (49, 225), Some(9)),
            // From 37: the RGB grid at 29, ⌊(475 − 29) / 33⌋ = 13 a side; the alpha grid at 20, ⌊455 / 57⌋ = 7.
            Self::Crop37 | Self::CropPng => how(Dihedral::Identity, 1, 29, (169, 225), Some(49)),
            Self::Dihedral(transform) => how(transform, 1, 0, all, Some(64)),
            Self::Upscale(s) => how(Dihedral::Identity, s, 0, all, Some(64)),
            Self::Rot90Upscale(s) => how(Dihedral::Rot90, s, 0, all, Some(64)),
            // The top 256 rows lost: the RGB tile rows from 264 = 8 × 33 survive, 7 of 15; the alpha rows from
            // 285 = 5 × 57, 3 of 8.
            Self::OverwriteTop => how_of(Dihedral::Identity, 1, 0, (105, 225), Some((24, 64))),
        }
    }
}

/// `before` and `after` differ by at most 1 in every channel (§7: "max pixel delta 1 throughout").
fn check_max_delta_1(before: &Image, after: &Image) {
    let delta = before
        .pixels()
        .iter()
        .zip(after.pixels())
        .map(|(b, a)| b.abs_diff(*a))
        .max()
        .unwrap_or(0);
    assert!(
        delta <= 1,
        "the embedding moved a channel by {delta}, not 1"
    );
}

/// Embeds §7's config payload in a 512² canvas picked by `seed`, checks the embedding's delta, applies `entry` and
/// checks the payload is recovered with the entry's report.
fn check_survives(entry: Survive, seed: u32) {
    let before = canvas(SIZE, SIZE, seed);
    let payload = noise(CONFIG_PAYLOAD, seed ^ 0x5EED);
    let mut after = before.clone();
    embed(&mut after, &payload, Tier::Physics).expect("the payload embeds");
    check_max_delta_1(&before, &after);
    check_recovered(
        &read(&entry.apply(&after, seed.wrapping_add(1))),
        &payload,
        entry.report(),
    );
}

#[test]
fn embed_survives_the_list() {
    prop::run(
        &(proptest::sample::select(SURVIVES.to_vec()), any::<u32>()),
        |(entry, seed)| {
            check_survives(entry, seed);
            Ok(())
        },
    );
}

negative_control!(
    embed_survives_the_list,
    "averaging is not on the list (§7: resampling averages, so the low bit is destroyed): each channel averaged with the next pixel's",
    expected = "the payload was not recovered",
    {
        let (image, payload) = embedded(SIZE, SIZE, CONFIG_PAYLOAD, 11);
        let mut averaged = image.clone();
        let source = image.pixels();
        for (i, out) in averaged.pixels_mut().iter_mut().enumerate() {
            let right = source[(i + 4) % source.len()];
            *out = ((u16::from(source[i]) + u16::from(right)) / 2) as u8;
        }
        check_recovered(&read(&averaged), &payload, Survive::Png.report())
    }
);

#[test]
fn embed_survives_every_entry() {
    for (seed, entry) in (100..).zip(SURVIVES) {
        check_survives(entry, seed);
    }
}

negative_control!(
    embed_survives_every_entry,
    "an entry's report checked against another entry's must fail",
    expected = "the report does not say how it was recovered",
    {
        let (image, payload) = embedded(SIZE, SIZE, CONFIG_PAYLOAD, 12);
        check_recovered(
            &read(&Survive::Crop37.apply(&image, 13)),
            &payload,
            Survive::CropHalf.report(),
        )
    }
);

/// The embedding moves no channel by more than 1, on a canvas whose channels sit at both ends of their range.
#[test]
fn embed_survives_max_pixel_delta_is_1() {
    let mut before = canvas(SIZE, SIZE, 14);
    for (i, byte) in before.pixels_mut().iter_mut().enumerate() {
        if i % 4 != 3 {
            *byte = if i % 3 == 0 { 0 } else { 255 };
        }
    }
    let mut after = before.clone();
    embed(&mut after, &noise(CONFIG_PAYLOAD, 14), Tier::Physics).expect("the payload embeds");
    check_max_delta_1(&before, &after);
}

negative_control!(
    embed_survives_max_pixel_delta_is_1,
    "a channel moved by 2 must fail the delta check",
    expected = "not 1",
    {
        let before = canvas(SIZE, SIZE, 14);
        let mut after = before.clone();
        after.pixels_mut()[9] = after.pixels()[9].wrapping_add(2);
        check_max_delta_1(&before, &after)
    }
);

mod survives_transforms {
    use proptest::prelude::*;
    use render::embed::reader::{read, Dihedral, Outcome, Recovered};
    use render::embed::tiers::Tier;
    use render::embed::writer::embed;
    use render::embed::Image;
    use validation::{negative_control, prop};

    // ---------------------------------------------------------------------------------------------------------------
    // Fixtures.

    /// §7: the measured config-only payload, deflated.
    const CONFIG: usize = 382;
    /// §7: the config plus the full shader, deflated (382 + 2,969).
    const CONFIG_SHADER: usize = 382 + 2_969;
    /// §7: the survives list's resolution, the requirement's verify detail.
    const SIDE: u32 = 512;
    /// §2 by hand: the RGB tile side of §7's config record (see the module docs).
    const RGB_SIDE: u32 = 33;
    /// §2 by hand: the alpha tile side of §7's config record.
    const ALPHA_SIDE: u32 = 57;

    /// SplitMix64, `seed` picking the stream.
    fn bytes(len: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..len)
            .map(|_| {
                s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = s;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                (z ^ (z >> 31)) as u8
            })
            .collect()
    }

    /// An opaque RGBA canvas whose R, G and B are pseudo-random.
    fn canvas(width: u32, height: u32, seed: u64) -> Image {
        let mut px = bytes((width * height * 4) as usize, seed);
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        Image::new(width, height, true, px)
    }

    /// A canvas with a `len`-byte payload embedded: the image before, after, and the payload.
    fn embedded(width: u32, height: u32, len: usize, seed: u64) -> (Image, Image, Vec<u8>) {
        let before = canvas(width, height, seed);
        let payload = bytes(len, seed ^ 0xA5A5_5A5A);
        let mut after = before.clone();
        embed(&mut after, &payload, Tier::Physics).expect("the payload embeds");
        (before, after, payload)
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The transforms, forward.

    fn channels(image: &Image) -> usize {
        if image.has_alpha() {
            4
        } else {
            3
        }
    }

    /// The `w` × `h` image whose pixel `(u, v)` is `image`'s pixel `at(u, v)`.
    fn build(image: &Image, w: u32, h: u32, at: impl Fn(u32, u32) -> (u32, u32)) -> Image {
        let c = channels(image);
        let src = image.pixels();
        let iw = image.width() as usize;
        let mut out = Vec::with_capacity(w as usize * h as usize * c);
        for v in 0..h {
            for u in 0..w {
                let (x, y) = at(u, v);
                let i = (y as usize * iw + x as usize) * c;
                out.extend_from_slice(&src[i..i + c]);
            }
        }
        Image::new(w, h, image.has_alpha(), out)
    }

    /// Rotated 90° counter-clockwise: the top-right pixel becomes the top-left, the width becomes the height.
    fn rot90(image: &Image) -> Image {
        let (w, h) = (image.width(), image.height());
        build(image, h, w, |u, v| (w - 1 - v, u))
    }

    /// Flipped left to right.
    fn flip_h(image: &Image) -> Image {
        let w = image.width();
        build(image, w, image.height(), |u, v| (w - 1 - u, v))
    }

    /// `image` as `t` leaves it, composed from [`rot90`] and [`flip_h`] only.
    fn apply(image: &Image, t: Dihedral) -> Image {
        let r = |i: &Image, n: usize| (0..n).fold(i.clone(), |i, _| rot90(&i));
        match t {
            Dihedral::Identity => image.clone(),
            Dihedral::Rot90 => r(image, 1),
            Dihedral::Rot180 => r(image, 2),
            Dihedral::Rot270 => r(image, 3),
            Dihedral::FlipH => flip_h(image),
            Dihedral::FlipV => r(&flip_h(image), 2),
            Dihedral::Transpose => r(&flip_h(image), 1),
            Dihedral::AntiTranspose => r(&flip_h(image), 3),
        }
    }

    const DIHEDRAL: [Dihedral; 8] = [
        Dihedral::Identity,
        Dihedral::Rot90,
        Dihedral::Rot180,
        Dihedral::Rot270,
        Dihedral::FlipH,
        Dihedral::FlipV,
        Dihedral::Transpose,
        Dihedral::AntiTranspose,
    ];

    /// Nearest-neighbour upscale by `s`: every pixel an `s` × `s` block.
    fn upscale(image: &Image, s: u32) -> Image {
        build(image, image.width() * s, image.height() * s, |u, v| {
            (u / s, v / s)
        })
    }

    /// The `w` × `h` region from `(x, y)`.
    fn crop(image: &Image, x: u32, y: u32, w: u32, h: u32) -> Image {
        build(image, w, h, |u, v| (x + u, y + v))
    }

    /// Saved as a PNG at deflate level 9 with adaptive filtering (§7: `optimize=True`, `compress_level=9`) and loaded.
    fn png_round_trip(image: &Image) -> Image {
        let mut file = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut file, image.width(), image.height());
            enc.set_color(if image.has_alpha() {
                png::ColorType::Rgba
            } else {
                png::ColorType::Rgb
            });
            enc.set_depth(png::BitDepth::Eight);
            enc.set_deflate_compression(png::DeflateCompression::Level(9));
            enc.set_filter(png::Filter::Adaptive);
            let mut w = enc.write_header().expect("PNG header");
            w.write_image_data(image.pixels()).expect("PNG data");
        }
        let mut dec = png::Decoder::new(std::io::Cursor::new(file))
            .read_info()
            .expect("PNG info");
        let mut px = vec![0; dec.output_buffer_size().expect("PNG buffer size")];
        let info = dec.next_frame(&mut px).expect("PNG frame");
        px.truncate(info.buffer_size());
        Image::new(
            info.width,
            info.height,
            info.color_type == png::ColorType::Rgba,
            px,
        )
    }

    /// The top `rows` rows replaced by other opaque pixels.
    fn overwrite_top(image: &Image, rows: u32, seed: u64) -> Image {
        let mut out = image.clone();
        let c = channels(image);
        let n = rows as usize * image.width() as usize * c;
        let fresh = bytes(n, seed);
        for (i, (p, f)) in out.pixels_mut()[..n].iter_mut().zip(fresh).enumerate() {
            *p = if c == 4 && i % 4 == 3 {
                255 ^ (f & 1)
            } else {
                f
            };
        }
        out
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The checks.

    /// The report the requirement asks for: `{transform, decimate, tiles}`, with the grid offset the search found.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Report {
        dihedral: Dihedral,
        decimate: u32,
        /// RGB tiles found, of the `n_records` the record carries.
        tiles: (u32, u32),
    }

    fn recovered<'a>(outcome: &'a Outcome, payload: &[u8]) -> &'a Recovered {
        let Outcome::Recovered(r) = outcome else {
            panic!("the payload was not recovered: {outcome:?}");
        };
        assert_eq!(
            r.record.payload, payload,
            "the payload was not recovered intact"
        );
        r
    }

    /// `image` reads back `payload`, and the report names `want`.
    fn check_report(image: &Image, payload: &[u8], want: Report) -> Recovered {
        let outcome = read(image);
        let r = recovered(&outcome, payload).clone();
        let t = r.how.transform;
        let got = Report {
            dihedral: t.dihedral,
            decimate: t.decimate,
            tiles: (r.how.tiles.found, r.how.tiles.of),
        };
        assert_eq!(
            got, want,
            "the report does not say how the image was recovered"
        );
        r
    }

    // ---------------------------------------------------------------------------------------------------------------
    // the three searches, the CRC as the oracle, and the report.

    /// §4's own example: `{transform: rot270, decimate: 2, tiles: 9/9}` — 128² with the config payload (9 tiles, §7),
    /// rotated 270° and upscaled ×2.
    fn check_section_4_example(t: Dihedral, s: u32, report: Report) {
        let (_, image, payload) = embedded(128, 128, CONFIG, 1);
        check_report(&upscale(&apply(&image, t), s), &payload, report);
    }

    #[test]
    fn embed_searches_section_4_example() {
        check_section_4_example(
            Dihedral::Rot270,
            2,
            Report {
                dihedral: Dihedral::Rot270,
                decimate: 2,
                tiles: (9, 9),
            },
        );
    }

    negative_control!(
        embed_searches_section_4_example,
        "rot90 instead of rot270 must be reported as rot90, so §4's report fails",
        expected = "the report does not say how",
        check_section_4_example(
            Dihedral::Rot90,
            2,
            Report {
                dihedral: Dihedral::Rot270,
                decimate: 2,
                tiles: (9, 9),
            },
        )
    );

    /// A 37 px crop of 128² and of 512²: the grid moves to `33 − 37 mod 33 = 29`, and the whole tiles left are
    /// ⌊(n − 37 − 29) / 33⌋ a side.
    fn check_crop_37(n: u32, at: u32) {
        let (_, image, payload) = embedded(n, n, CONFIG, 2);
        let cropped = crop(&image, at, at, n - at, n - at);
        let origin = (RGB_SIDE - at % RGB_SIDE) % RGB_SIDE;
        let a_side = (n - at - origin) / RGB_SIDE;
        let all = (n / RGB_SIDE).pow(2);
        let r = check_report(
            &cropped,
            &payload,
            Report {
                dihedral: Dihedral::Identity,
                decimate: 1,
                tiles: (a_side * a_side, all),
            },
        );
        assert_eq!(
            (r.how.transform.dx, r.how.transform.dy),
            (origin, origin),
            "the offset found is not the grid's"
        );
    }

    #[test]
    fn embed_searches_crop_37px() {
        check_crop_37(128, 37);
        check_crop_37(SIDE, 37);
    }

    negative_control!(
        embed_searches_crop_37px,
        "an uncropped image must not report the cropped grid's tile count",
        expected = "the report does not say how",
        {
            let (_, image, payload) = embedded(SIDE, SIDE, CONFIG, 2);
            check_report(
                &image,
                &payload,
                Report {
                    dihedral: Dihedral::Identity,
                    decimate: 1,
                    tiles: (169, 225),
                },
            );
        }
    );

    /// Every dihedral transform, on a non-square image so a transform that swaps the sides is told from one that does
    /// not, alone and with a ×2 and ×3 upscale: each is recovered and reported by its name.
    fn check_every_transform(name: impl Fn(Dihedral) -> Dihedral) {
        let (_, image, payload) = embedded(100, 70, CONFIG, 3);
        let all = (100 / RGB_SIDE) * (70 / RGB_SIDE);
        for t in DIHEDRAL {
            for s in [1, 2, 3] {
                check_report(
                    &upscale(&apply(&image, t), s),
                    &payload,
                    Report {
                        dihedral: name(t),
                        decimate: s,
                        tiles: (all, all),
                    },
                );
            }
        }
    }

    #[test]
    fn embed_searches_every_transform_and_decimation() {
        check_every_transform(|t| t);
    }

    negative_control!(
        embed_searches_every_transform_and_decimation,
        "expecting each transform's inverse's name must fail for rot90",
        expected = "the report does not say how",
        check_every_transform(|t| match t {
            Dihedral::Rot90 => Dihedral::Rot270,
            Dihedral::Rot270 => Dihedral::Rot90,
            t => t,
        })
    );

    /// The three searches at once: upscaled ×3, rotated, then cropped at an offset that is a multiple neither of the
    /// scale nor of the tile side, so the decimation's phase and the grid offset both move.
    fn check_all_three(t: Dihedral) {
        let (_, image, payload) = embedded(128, 128, CONFIG, 4);
        let big = apply(&upscale(&image, 3), Dihedral::Rot90);
        let cut = crop(&big, 37, 37, big.width() - 37, big.height() - 37);
        // ⌈(384 − 37) / 3⌉ = 116 view pixels, from view pixel 12 or 13 of the original: one full tile row is lost at
        // most, so at least 4 of the 9 tiles remain.
        let outcome = read(&cut);
        let r = recovered(&outcome, &payload);
        assert_eq!(
            (r.how.transform.dihedral, r.how.transform.decimate),
            (t, 3),
            "the report does not say how the image was recovered"
        );
        assert!(r.how.tiles.found >= 4, "too few tiles: {:?}", r.how.tiles);
    }

    #[test]
    fn embed_searches_upscale_rotate_crop_together() {
        check_all_three(Dihedral::Rot90);
    }

    negative_control!(
        embed_searches_upscale_rotate_crop_together,
        "the report must name rot90, not the identity",
        expected = "the report does not say how",
        check_all_three(Dihedral::Identity)
    );

    /// The CRC is the oracle: no candidate verifies when every record's payload is damaged, so nothing is recovered, and
    /// an image with no state reads as none, through every transform.
    fn check_no_false_recovery(damage: bool) {
        let (before, mut image, _) = embedded(128, 128, CONFIG, 5);
        if damage {
            // Flip the low bit of every channel inside the payload of each tile: rows 2..30 of each 33-px tile hold
            // payload bits only (the header and its CRC are the first 128 bits, ⌈128 / 3⌉ = 43 px, row 0 and 1).
            let w = image.width() as usize;
            for (i, p) in image.pixels_mut().iter_mut().enumerate() {
                let y = (i / 4) / w;
                if (2..30).contains(&(y % 33)) {
                    *p ^= 1;
                }
            }
        }
        for t in DIHEDRAL {
            let outcome = read(&apply(&image, t));
            assert!(
                !matches!(outcome, Outcome::Recovered(_)),
                "a damaged record was recovered under {t:?}: {outcome:?}"
            );
            assert_ne!(
                outcome,
                Outcome::None,
                "a damaged record read as no state under {t:?}"
            );
        }
        assert_eq!(read(&before), Outcome::None, "a bare canvas reads as state");
    }

    #[test]
    fn embed_searches_crc_is_the_oracle() {
        check_no_false_recovery(true);
    }

    negative_control!(
        embed_searches_crc_is_the_oracle,
        "an undamaged image must be recovered, so the check must fail",
        expected = "a damaged record was recovered",
        check_no_false_recovery(false)
    );

    /// §7, "Does not survive": averaging destroys the low bit; the reader must not report a recovery.
    fn check_averaged_is_lost(s: u32) {
        let (_, image, payload) = embedded(SIDE / 2, SIDE / 2, CONFIG, 6);
        let big = upscale(&image, s);
        // A 2 × 2 box filter, as a bilinear resample at half a pixel leaves it.
        let c = channels(&big);
        let (w, h) = (big.width() as usize, big.height() as usize);
        let src = big.pixels().to_vec();
        let mut out = big.clone();
        for y in 0..h {
            for x in 0..w {
                for k in 0..c {
                    let at = |xx: usize, yy: usize| {
                        u32::from(src[(yy.min(h - 1) * w + xx.min(w - 1)) * c + k])
                    };
                    out.pixels_mut()[(y * w + x) * c + k] =
                        ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8;
                }
            }
        }
        if let Outcome::Recovered(r) = read(&out) {
            assert_ne!(r.record.payload, payload, "an averaged image was recovered");
            panic!("an averaged image was recovered with a wrong payload");
        }
    }

    #[test]
    fn embed_searches_averaging_is_not_recovered() {
        check_averaged_is_lost(1);
    }

    negative_control!(
        embed_searches_averaging_is_not_recovered,
        "a ×2 nearest upscale's 2 × 2 box filter averages equal pixels, so the image is recovered and the check fails",
        expected = "an averaged image was recovered",
        check_averaged_is_lost(2)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // §7's "Survives" list at 512², max pixel delta 1.

    /// One step a pipeline can apply, from §7's list.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Png,
        StripAlpha,
        /// Crop to 50 %, from `(x, y)`.
        CropHalf(u32, u32),
        /// Crop at an arbitrary offset `(x, y)` (§7: 37 px).
        CropAt(u32, u32),
        Dihedral(Dihedral),
        Upscale(u32),
        /// Rot90 and an upscale together.
        Rot90Upscale(u32),
        /// The top 50 % overwritten.
        OverwriteTop,
    }

    impl Step {
        fn run(self, image: &Image, seed: u64) -> Image {
            let (w, h) = (image.width(), image.height());
            match self {
                Self::Png => png_round_trip(image),
                Self::StripAlpha => image.without_alpha(),
                Self::CropHalf(x, y) => crop(image, x.min(w / 2), y.min(h / 2), w / 2, h / 2),
                Self::CropAt(x, y) => crop(image, x, y, w - x, h - y),
                Self::Dihedral(t) => apply(image, t),
                Self::Upscale(s) => upscale(image, s),
                Self::Rot90Upscale(s) => upscale(&rot90(image), s),
                Self::OverwriteTop => overwrite_top(image, h / 2, seed),
            }
        }
    }

    /// Each step of §7's list.
    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            Just(Step::Png),
            Just(Step::StripAlpha),
            (0..=SIDE / 2, 0..=SIDE / 2).prop_map(|(x, y)| Step::CropHalf(x, y)),
            Just(Step::CropAt(37, 37)),
            (0..RGB_SIDE * 2, 0..RGB_SIDE * 2).prop_map(|(x, y)| Step::CropAt(x, y)),
            proptest::sample::select(DIHEDRAL.to_vec()).prop_map(Step::Dihedral),
            (2..=3u32).prop_map(Step::Upscale),
            (2..=3u32).prop_map(Step::Rot90Upscale),
            Just(Step::OverwriteTop),
        ]
    }

    /// The embedding moves no channel by more than 1, and after `step` the payload is recovered intact.
    fn check_survives(seed: u64, step: Step) {
        let (before, after, payload) = embedded(SIDE, SIDE, CONFIG, seed);
        check_delta_1(&before, &after);
        recovered(&read(&step.run(&after, seed.wrapping_add(7))), &payload);
    }

    fn check_delta_1(before: &Image, after: &Image) {
        let worst = before
            .pixels()
            .iter()
            .zip(after.pixels())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .expect("pixels");
        assert!(
            worst <= 1,
            "the embedding moved a channel by {worst}, more than 1"
        );
    }

    #[test]
    fn embed_survives_property() {
        prop::run(&(any::<u64>(), step()), |(seed, step)| {
            check_survives(seed, step);
            Ok(())
        });
    }

    negative_control!(
        embed_survives_property,
        "LANCZOS/bilinear-style averaging is not on the list (§7): a 2 × 2 box filter on the embedded image is lost",
        expected = "the payload was not recovered",
        {
            let (_, after, payload) = embedded(SIDE, SIDE, CONFIG, 8);
            // Every channel averaged with its right-hand neighbour's.
            let mut out = after.clone();
            let src = after.pixels();
            for (i, p) in out.pixels_mut().iter_mut().enumerate() {
                let j = if (i / 4) % SIDE as usize == SIDE as usize - 1 { i } else { i + 4 };
                *p = (u16::from(src[i]) + u16::from(src[j])).div_ceil(2) as u8;
            }
            recovered(&read(&out), &payload);
        }
    );

    /// §7's list, entry by entry, with the counts §2's geometry gives at 512² (RGB 33 px, 15 × 15 = 225; alpha 57 px,
    /// 8 × 8 = 64), alpha counted where the image keeps it.
    fn check_list_counts(expect: impl Fn(&str, u32, Option<u32>) -> (u32, Option<u32>)) {
        let (_, image, payload) = embedded(SIDE, SIDE, CONFIG, 9);
        let alpha = |n: u32| Some(n);
        // From 128: the RGB grid at 33 − 128 mod 33 = 4, ⌊(256 − 4) / 33⌋ = 7; alpha at 57 − 128 mod 57 = 43,
        // ⌊(256 − 43) / 57⌋ = 3.
        // From 37: RGB at 29, ⌊(475 − 29) / 33⌋ = 13; alpha at 20, ⌊(475 − 20) / 57⌋ = 7.
        // Top 256 rows lost: RGB tile rows r with 33 r ≥ 256, r ≥ 8, 7 rows; alpha rows with 57 r ≥ 256, r ≥ 5, 3 rows.
        let cases: [(&str, Image, u32, Option<u32>); 16] = [
            ("png", png_round_trip(&image), 225, alpha(64)),
            ("alpha stripped", image.without_alpha(), 225, None),
            ("crop 50%", crop(&image, 128, 128, 256, 256), 49, alpha(9)),
            ("crop 37", crop(&image, 37, 37, 475, 475), 169, alpha(49)),
            (
                "crop 37 + png",
                png_round_trip(&crop(&image, 37, 37, 475, 475)),
                169,
                alpha(49),
            ),
            ("rot90", apply(&image, Dihedral::Rot90), 225, alpha(64)),
            ("rot180", apply(&image, Dihedral::Rot180), 225, alpha(64)),
            ("rot270", apply(&image, Dihedral::Rot270), 225, alpha(64)),
            ("flip h", apply(&image, Dihedral::FlipH), 225, alpha(64)),
            ("flip v", apply(&image, Dihedral::FlipV), 225, alpha(64)),
            (
                "transpose",
                apply(&image, Dihedral::Transpose),
                225,
                alpha(64),
            ),
            ("upscale 2", upscale(&image, 2), 225, alpha(64)),
            ("upscale 3", upscale(&image, 3), 225, alpha(64)),
            (
                "rot90 + upscale 2",
                upscale(&rot90(&image), 2),
                225,
                alpha(64),
            ),
            (
                "rot90 + upscale 3",
                upscale(&rot90(&image), 3),
                225,
                alpha(64),
            ),
            (
                "top 50% overwritten",
                overwrite_top(&image, 256, 10),
                105,
                alpha(24),
            ),
        ];
        for (name, out, rgb, a) in cases {
            let outcome = read(&out);
            let r = recovered(&outcome, &payload);
            let got = (r.how.tiles.found, r.how.alpha.map(|c| c.found));
            assert_eq!(r.how.tiles.of, 225, "{name}: n_records is not §7's 225");
            assert_eq!(
                got,
                expect(name, rgb, a),
                "{name}: the tiles recovered are not §2's count"
            );
        }
    }

    #[test]
    fn embed_survives_list_with_counts() {
        check_list_counts(|_, rgb, a| (rgb, a));
    }

    negative_control!(
        embed_survives_list_with_counts,
        "the overwrite's count taken as the untouched image's 225 must fail",
        expected = "the tiles recovered are not",
        check_list_counts(|name, rgb, a| if name.starts_with("top") {
            (225, Some(64))
        } else {
            (rgb, a)
        })
    );

    /// Max pixel delta 1 at both ends of the channel range, with and without alpha, and with §7's larger payload
    /// (config + full shader, 25 tiles at 512²), which still reads back through a rotation.
    fn check_extremes(bump: u8) {
        for alpha in [true, false] {
            for len in [CONFIG, CONFIG_SHADER] {
                for fill in [0u8, 255, 254, 1] {
                    let c = if alpha { 4 } else { 3 };
                    let before =
                        Image::new(SIDE, SIDE, alpha, vec![fill; (SIDE * SIDE) as usize * c]);
                    let payload = bytes(len, u64::from(fill) + len as u64);
                    let mut after = before.clone();
                    embed(&mut after, &payload, Tier::Physics).expect("the payload embeds");
                    after.pixels_mut()[0] = after.pixels()[0].wrapping_add(bump);
                    check_delta_1(&before, &after);
                    assert!(before != after, "the embedding changed nothing");
                    if fill == 1 && alpha {
                        check_report(
                            &apply(&after, Dihedral::Rot90),
                            &payload,
                            Report {
                                dihedral: Dihedral::Rot90,
                                decimate: 1,
                                tiles: if len == CONFIG { (225, 225) } else { (25, 25) },
                            },
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn embed_survives_max_pixel_delta_1_at_the_extremes() {
        check_extremes(0);
    }

    negative_control!(
        embed_survives_max_pixel_delta_1_at_the_extremes,
        "one channel moved by 2 more must fail the delta check",
        expected = "more than 1",
        check_extremes(2)
    );

    #[test]
    fn embed_survives_alpha_side_is_57() {
        // Sanity on the by-hand geometry the counts above rest on.
        let bits = 8 * (16 + CONFIG as u32 + 4);
        let side = |b: u32, bpp: u32| (1..).find(|s: &u32| s * s * bpp >= b).expect("a side");
        assert_eq!(
            (side(bits, 3), side(bits, 1)),
            (RGB_SIDE, ALPHA_SIDE),
            "the by-hand sides are wrong"
        );
    }

    negative_control!(
        embed_survives_alpha_side_is_57,
        "a 2-bit plane's side is not 33 and must fail",
        expected = "the by-hand sides are wrong",
        {
            let bits = 8 * (16 + CONFIG as u32 + 4);
            let side = |b: u32, bpp: u32| (1..).find(|s: &u32| s * s * bpp >= b).expect("a side");
            assert_eq!(
                (side(bits, 2), side(bits, 1)),
                (RGB_SIDE, ALPHA_SIDE),
                "the by-hand sides are wrong"
            );
        }
    );
}

mod survives_present {
    use proptest::prelude::*;
    use render::embed::reader::{read, CorruptReason, Outcome};
    use render::embed::tiers::Tier;
    use render::embed::writer::embed;
    use render::embed::{Image, Plane};
    use validation::{negative_control, prop};

    /// §2's proposed magic.
    const MAGIC: [u8; 4] = [0x8F, 0x50, 0x72, 0x6E];
    /// §7: the survives list's resolution.
    const SIDE: u32 = 512;
    /// §7: the measured config-only payload, deflated.
    const CONFIG: usize = 382;
    /// §2 by hand: the RGB and alpha tile sides of §7's config record, and their counts per row at 512².
    const RGB: (u32, u32) = (33, 15);
    const ALPHA: (u32, u32) = (57, 8);

    /// SplitMix64, `seed` picking the stream.
    fn bytes(len: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..len)
            .map(|_| {
                s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = s;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                (z ^ (z >> 31)) as u8
            })
            .collect()
    }

    /// An opaque RGBA canvas whose R, G and B are pseudo-random.
    fn canvas(width: u32, height: u32, seed: u64) -> Image {
        let mut px = bytes((width * height * 4) as usize, seed);
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        Image::new(width, height, true, px)
    }

    /// The `w` × `h` image whose pixel `(u, v)` is `image`'s pixel `at(u, v)`.
    fn build(image: &Image, w: u32, h: u32, at: impl Fn(u32, u32) -> (u32, u32)) -> Image {
        let c = if image.has_alpha() { 4 } else { 3 };
        let src = image.pixels();
        let iw = image.width() as usize;
        let mut out = Vec::with_capacity(w as usize * h as usize * c);
        for v in 0..h {
            for u in 0..w {
                let (x, y) = at(u, v);
                let i = (y as usize * iw + x as usize) * c;
                out.extend_from_slice(&src[i..i + c]);
            }
        }
        Image::new(w, h, image.has_alpha(), out)
    }

    /// Rotated 90° counter-clockwise.
    fn rot90(image: &Image) -> Image {
        let (w, h) = (image.width(), image.height());
        build(image, h, w, |u, v| (w - 1 - v, u))
    }

    /// The left `n` columns and top `n` rows cut away.
    fn crop(image: &Image, n: u32) -> Image {
        build(image, image.width() - n, image.height() - n, |u, v| {
            (u + n, v + n)
        })
    }

    /// Nearest-neighbour upscale by `s`.
    fn upscale(image: &Image, s: u32) -> Image {
        build(image, image.width() * s, image.height() * s, |u, v| {
            (u / s, v / s)
        })
    }

    /// The three views §4's searches fix that the writer's grid does not: none, rot90 then a 37 px crop, and rot90 ×3
    /// then ×2 upscale.
    fn views(image: &Image) -> [(&'static str, Image); 3] {
        let rot270 = rot90(&rot90(&rot90(image)));
        [
            ("identity", image.clone()),
            ("rot90 + 37 px crop", crop(&rot90(image), 37)),
            ("rot270 + ×2 upscale", upscale(&rot270, 2)),
        ]
    }

    // ---------------------------------------------------------------------------------------------------------------
    // Corrupted all records, seen through a transform: still "state present, corrupt".

    /// §7's config record embedded at 512², then one payload bit (record bit 200, past the 128-bit header) flipped in every
    /// tile of both planes: every header intact, every record discarded.
    fn all_records_corrupted() -> Image {
        let mut image = canvas(SIDE, SIDE, 31);
        embed(&mut image, &bytes(CONFIG, 32), Tier::Physics).expect("the payload embeds");
        for (plane, (side, n)) in [(Plane::Rgb, RGB), (Plane::Alpha, ALPHA)] {
            for row in 0..n {
                for col in 0..n {
                    let mut lows = image.tile_lows(plane, col, row, side);
                    lows[200] ^= 1;
                    image.set_tile_lows(plane, col, row, side, &lows);
                }
            }
        }
        image
    }

    fn check_corrupt_in_every_view(image: &Image) {
        for (name, view) in views(image) {
            match read(&view) {
                Outcome::Corrupt(c) => {
                    assert_eq!(
                        c.intact, 0,
                        "{name}: an intact record survived the corruption"
                    );
                    assert_eq!(c.reason, CorruptReason::NoIntactRecord, "{name}");
                }
                other => panic!("{name}: is not state present, corrupt: {other:?}"),
            }
        }
    }

    #[test]
    fn embed_searches_corrupted_records_under_a_transform_are_corrupt() {
        check_corrupt_in_every_view(&all_records_corrupted());
    }

    negative_control!(
        embed_searches_corrupted_records_under_a_transform_are_corrupt,
        "a plain canvas, with no record, is not state present in any view",
        expected = "is not state present, corrupt",
        { check_corrupt_in_every_view(&canvas(SIDE, SIDE, 31)) }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The magic alone: state present on the writer's grid at any tile start, not just (0, 0); no state off it.

    /// A 64² noise patch whose top row spells the magic from its top-left pixel (11 RGB pixels, so it starts any tile of
    /// side 11 or more), followed by noise, so no header's CRC verifies.
    fn magic_patch() -> Image {
        let mut patch = canvas(64, 64, 41);
        for i in 0..32 {
            let bit = (MAGIC[i / 8] >> (7 - i % 8)) & 1;
            let at = (i / 3) * 4 + i % 3;
            let px = &mut patch.pixels_mut()[at];
            *px = (*px & !1) | bit;
        }
        patch
    }

    /// A 512² noise canvas with [`magic_patch`] pasted at `(x, y)`.
    fn magic_at(x: u32, y: u32) -> Image {
        let patch = magic_patch();
        let mut image = canvas(SIDE, SIDE, 42);
        let row = (patch.width() * 4) as usize;
        for b in 0..patch.height() {
            let from = (b * patch.width() * 4) as usize;
            let to = (((y + b) * SIDE + x) * 4) as usize;
            image.pixels_mut()[to..to + row].copy_from_slice(&patch.pixels()[from..from + row]);
        }
        image
    }

    /// Tile starts of the writer's grid away from the origin: (86, 129) = 43 × (2, 3), a side at which the 128-bit header
    /// fits in one row (⌈128 / 3⌉ = 43 pixels); (66, 99) = 33 × (2, 3) = 11 × (6, 9), sides at which it wraps.
    const ON_GRID: [(u32, u32); 2] = [(86, 129), (66, 99)];
    /// The same pixels one step off: (87, 129) has gcd 3 and (67, 99) gcd 1, both below any side a record can have
    /// (the smallest record, 20 B = 160 bits, needs side ⌈√54⌉ = 8).
    const OFF_GRID: [(u32, u32); 2] = [(87, 129), (67, 99)];

    fn check_corrupt_at(points: &[(u32, u32)]) {
        for &(x, y) in points {
            match read(&magic_at(x, y)) {
                Outcome::Corrupt(c) => {
                    assert_eq!(c.reason, CorruptReason::NoIntactRecord, "({x}, {y})");
                }
                other => panic!("the magic at ({x}, {y}) is not state present: {other:?}"),
            }
        }
    }

    fn check_none_at(points: &[(u32, u32)]) {
        for &(x, y) in points {
            assert_eq!(
                read(&magic_at(x, y)),
                Outcome::None,
                "the magic off the writer's grid at ({x}, {y}) reads as state present"
            );
        }
    }

    #[test]
    fn embed_searches_magic_on_the_writer_grid_is_present() {
        check_corrupt_at(&ON_GRID);
    }

    negative_control!(
        embed_searches_magic_on_the_writer_grid_is_present,
        "the magic one pixel off the writer's grid is not state present",
        expected = "is not state present",
        { check_corrupt_at(&OFF_GRID) }
    );

    #[test]
    fn embed_searches_magic_off_the_writer_grid_is_none() {
        check_none_at(&OFF_GRID);
    }

    negative_control!(
        embed_searches_magic_off_the_writer_grid_is_none,
        "the magic at a tile start of the writer's grid is state present",
        expected = "reads as state present",
        { check_none_at(&ON_GRID) }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Plain images: "no embedded state" in every view the searches fix ("plain PNG → none").
    //
    // The searches must add no false "state present" beyond the writer's grid's own: a noise image whose own low bits spell
    // the magic at a tile start of the writer's grid is state present by the rule the tests above hold (about 3 in 10^6
    // images of 128² noise; CI run 43689455720 drew one), so the property passes over those images and holds every other
    // one, and every other view of every image, to "none".

    /// The smallest record, 20 B = 160 bits (§2), and the bits per pixel of each plane: its tile side, and the first side
    /// from which the 32-bit magic lies in a tile's top row, so every wider side reads it the same.
    const PLANES: [(u32, u32, u32); 2] = [(3, 8, 11), (1, 13, 32)];

    /// The bit `i` of the tile of side `side` with top-left pixel `(x, y)` in a plane of `bpp` bits per pixel (§2: MSB
    /// first, `bpp` bits to a pixel, pixels row-major in the tile; the RGB plane's bits are R, G, B's low bits, the alpha
    /// plane's alpha's).
    fn tile_bit(image: &Image, bpp: u32, x: u32, y: u32, side: u32, i: u32) -> u8 {
        let (c, first) = if image.has_alpha() {
            (4, if bpp == 1 { 3 } else { 0 })
        } else {
            (3, 0)
        };
        let pixel = i / bpp;
        let (px, py) = (x + pixel % side, y + pixel / side);
        let at = (py * image.width() + px) as usize * c + first + (i % bpp) as usize;
        image.pixels()[at] & 1
    }

    /// Whether the tile of side `side` at `(x, y)` starts with the magic.
    fn spells_magic(image: &Image, bpp: u32, x: u32, y: u32, side: u32) -> bool {
        (0..32).all(|i| {
            tile_bit(image, bpp, x, y, side, i) == (MAGIC[(i / 8) as usize] >> (7 - i % 8)) & 1
        })
    }

    /// The first tile start `(x, y, side)` in `image` itself (no transform) where a tile of a side a record can have, that
    /// fits the image, starts with the magic, and, when `grid` holds, lies on the writer's grid: `x` and `y` multiples of
    /// that side.
    fn magic_tile(image: &Image, grid: bool) -> Option<(u32, u32, u32)> {
        let (w, h) = (image.width(), image.height());
        let planes = if image.has_alpha() {
            &PLANES[..]
        } else {
            &PLANES[..1]
        };
        for y in 0..h {
            for x in 0..w {
                let largest = (w - x).min(h - y);
                for &(bpp, smallest, unwrapped) in planes {
                    for side in smallest..=unwrapped.min(largest) {
                        if !spells_magic(image, bpp, x, y, side) {
                            continue;
                        }
                        // From `unwrapped` up every side reads the same magic, so any of them that fits may be the grid's.
                        let top = if side == unwrapped { largest } else { side };
                        let found = (side..=top)
                            .find(|&s| !grid || (x.is_multiple_of(s) && y.is_multiple_of(s)));
                        if let Some(s) = found {
                            return Some((x, y, s));
                        }
                    }
                }
            }
        }
        None
    }

    fn check_plain_is_none(image: &Image) {
        for (name, view) in views(image) {
            assert_eq!(
                read(&view),
                Outcome::None,
                "{name}: a plain image reads as state present"
            );
        }
    }

    /// The noise image of `(seed, alpha)`, every channel noise, alpha included, so both planes' low bits are random.
    fn noise(seed: u64, alpha: bool) -> Image {
        let image = Image::new(128, 128, true, bytes(128 * 128 * 4, seed));
        if alpha {
            image
        } else {
            image.without_alpha()
        }
    }

    fn plain_case((seed, alpha): (u64, bool)) -> Result<(), TestCaseError> {
        let image = noise(seed, alpha);
        prop_assume!(
            magic_tile(&image, true).is_none(),
            "the image spells the magic on the writer's grid"
        );
        check_plain_is_none(&image);
        Ok(())
    }

    #[test]
    fn embed_searches_plain_images_are_none_in_every_view() {
        prop::run(&(any::<u64>(), any::<bool>()), plain_case);
    }

    negative_control!(
        embed_searches_plain_images_are_none_in_every_view,
        "an image holding a record is not plain",
        expected = "a plain image reads as state present",
        {
            let mut image = canvas(128, 128, 51);
            embed(&mut image, &bytes(CONFIG, 52), Tier::Physics).expect("the payload embeds");
            check_plain_is_none(&image)
        }
    );

    /// CI run 43689455720's seed and minimal case: the RGB plane spells the magic at (104, 40), a tile start of side 8.
    const RUN_SEED: u64 = 16_063_740_455_302_563_729;
    const RUN_CASE: (u64, bool) = (14_797_254_989_348_758_884, false);

    /// Run 43689455720's case and seed: the case is on the writer's grid and present only in the identity view, and the
    /// property, with `case` as its body, passes on that seed.
    fn check_run_43689455720(case: impl Fn((u64, bool)) -> Result<(), TestCaseError>) {
        let image = noise(RUN_CASE.0, RUN_CASE.1);
        assert_eq!(magic_tile(&image, true), Some((104, 40, 8)));
        // State present, by the writer's grid's own rule; no other view shows it.
        assert!(
            matches!(read(&image), Outcome::Corrupt(_)),
            "{:?}",
            read(&image)
        );
        for (name, view) in views(&image).into_iter().skip(1) {
            assert_eq!(read(&view), Outcome::None, "{name}");
        }
        let run = prop::check_with_seed(RUN_SEED, &(any::<u64>(), any::<bool>()), case);
        assert_eq!(run, Ok(()));
    }

    #[test]
    fn embed_searches_plain_images_regression_run_43689455720() {
        check_run_43689455720(plain_case);
    }

    negative_control!(
        embed_searches_plain_images_regression_run_43689455720,
        "the property without its skip fails on run 43689455720's seed",
        expected = "a plain image reads as state present",
        {
            check_run_43689455720(|(seed, alpha)| {
                check_plain_is_none(&noise(seed, alpha));
                Ok(())
            })
        }
    );

    /// The skip is narrow: it takes the magic at a tile start of the writer's grid and nothing else, matching the reader's
    /// "state present" on the fixtures above.
    fn check_skip_is_narrow(skip: impl Fn(&Image) -> bool) {
        for &(x, y) in &ON_GRID {
            assert!(
                skip(&magic_at(x, y)),
                "the skip misses the magic at ({x}, {y})"
            );
        }
        for &(x, y) in &OFF_GRID {
            assert!(
                !skip(&magic_at(x, y)),
                "the skip takes the magic off the writer's grid at ({x}, {y})"
            );
        }
        assert!(
            !skip(&canvas(SIDE, SIDE, 42)),
            "the skip takes a plain canvas"
        );
    }

    #[test]
    fn embed_searches_plain_images_skip_is_narrow() {
        check_skip_is_narrow(|image| magic_tile(image, true).is_some());
    }

    negative_control!(
        embed_searches_plain_images_skip_is_narrow,
        "the skip with the writer's grid check dropped takes the magic off the grid",
        expected = "the skip takes the magic off the writer's grid",
        { check_skip_is_narrow(|image| magic_tile(image, false).is_some()) }
    );
}
