//! The tiled writer, the majority-vote reader and its three outcomes (`principia_dd_image_embedding.md` §2, §3, §4,
//! §9): REQ-TOOL-059, REQ-TOOL-061, REQ-TOOL-071. Each test registers its negative control (R-176).

use render::embed::reader::{read, Corrupt, CorruptReason, Count, How, Outcome, Transform};
use render::embed::record::{
    bit_slot, crc32, encode, read_tile, record_bits, tile_grid, tile_origin, tile_side, write_tile,
    Flags, Record, Variant, HEADER_LEN, VERSION,
};
use render::embed::tiers::Tier;
use render::embed::writer::{embed, EmbedError, Placed};
use render::embed::{Image, Plane};
use validation::negative_control;

/// §7's measured config-only payload, deflated.
const CONFIG_PAYLOAD: usize = 382;

/// `len` payload bytes that are not all alike, varied by `seed`.
fn payload(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i * 37 + 11) as u8 ^ seed.wrapping_mul(101))
        .collect()
}

/// An opaque `width` × `height` image whose R, G and B are pseudo-random, as a rendered slice's pixels are not
/// regular; `alpha` adds an alpha channel at 255.
fn canvas(width: u32, height: u32, alpha: bool) -> Image {
    let mut state = 0x2545_F491_u32 ^ width.wrapping_mul(31) ^ height;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 24) as u8
    };
    let channels = if alpha { 4 } else { 3 };
    let pixels = (0..width * height * channels)
        .map(|i| if alpha && i % 4 == 3 { 255 } else { next() })
        .collect();
    Image::new(width, height, alpha, pixels)
}

/// A `width` × `height` RGBA canvas with `payload` embedded.
fn embedded(width: u32, height: u32, payload: &[u8]) -> Image {
    let mut image = canvas(width, height, true);
    embed(&mut image, payload, Tier::Physics).expect("the payload embeds");
    image
}

/// `plane`'s tile side for a payload of `len` bytes.
fn side(plane: Plane, len: usize) -> u32 {
    tile_side(record_bits(len), plane.bits_per_pixel())
}

/// `plane`'s grid tiles for a payload of `len` bytes, row by row from the top-left.
fn tiles(image: &Image, plane: Plane, len: usize) -> Vec<(u32, u32)> {
    let (cols, rows) = tile_grid(image.width(), image.height(), side(plane, len));
    (0..rows)
        .flat_map(|row| (0..cols).map(move |col| (col, row)))
        .collect()
}

/// The record bytes the writer places for `payload` with `n_records`.
fn record_bytes(payload: &[u8], n_records: u16) -> Vec<u8> {
    encode(&Record {
        flags: Flags {
            variant: Variant::Tiled,
            tiers: Tier::Physics,
        },
        n_records,
        payload: payload.to_vec(),
    })
    .expect("the record encodes")
}

/// Writes `bytes` into tile `(col, row)` of `plane` at side `side`.
fn overwrite(image: &mut Image, plane: Plane, (col, row): (u32, u32), side: u32, bytes: &[u8]) {
    let mut lows = image.tile_lows(plane, col, row, side);
    write_tile(bytes, side, plane.bits_per_pixel(), &mut lows);
    image.set_tile_lows(plane, col, row, side, &lows);
}

/// Flips the low bit that holds bit `bit` of the record in tile `(col, row)` of `plane` at side `side`.
fn flip(image: &mut Image, plane: Plane, (col, row): (u32, u32), side: u32, bit: u64) {
    let mut lows = image.tile_lows(plane, col, row, side);
    let slot = bit_slot(bit, side, plane.bits_per_pixel());
    let at = ((slot.y * side + slot.x) * plane.bits_per_pixel() + slot.channel) as usize;
    lows[at] ^= 1;
    image.set_tile_lows(plane, col, row, side, &lows);
}

/// Sets every low bit of `plane` to 0, as a pipeline that clears the plane leaves it.
fn clear_plane(image: &mut Image, plane: Plane) {
    let alpha = image.has_alpha();
    for (i, byte) in image.pixels_mut().iter_mut().enumerate() {
        let is_alpha = alpha && i % 4 == 3;
        if is_alpha == (plane == Plane::Alpha) {
            *byte &= !1;
        }
    }
}

/// `outcome` recovered `payload`, with `tiles` and `alpha` its counts.
fn check_recovered(outcome: Outcome, payload: &[u8], tiles: Count, alpha: Option<Count>) {
    let Outcome::Recovered(recovered) = outcome else {
        panic!("the payload was not recovered: {outcome:?}");
    };
    assert_eq!(
        recovered.record.payload, payload,
        "the payload was not recovered"
    );
    assert_eq!(
        (recovered.how.tiles, recovered.how.alpha),
        (tiles, alpha),
        "the counts are not the records placed"
    );
}

// --- The tiled writer: RGB records, alpha a second systematic copy (REQ-TOOL-059) ----------------------------------

#[test]
fn embed_rgb_alpha_stripped_rgb_alone_recovers() {
    // §2's 128² (9 tiles) and §7's 512² (225/225 with alpha stripped).
    for (size, n) in [(128, 9), (512, 225)] {
        let data = payload(CONFIG_PAYLOAD, 1);
        let stripped = embedded(size, size, &data).without_alpha();
        check_recovered(read(&stripped), &data, Count { found: n, of: n }, None);
    }
}

negative_control!(
    embed_rgb_alpha_stripped_rgb_alone_recovers,
    "with alpha stripped and the RGB plane cleared, nothing is left to recover",
    expected = "the payload was not recovered",
    {
        let data = payload(CONFIG_PAYLOAD, 1);
        let mut stripped = embedded(128, 128, &data).without_alpha();
        clear_plane(&mut stripped, Plane::Rgb);
        check_recovered(read(&stripped), &data, Count { found: 9, of: 9 }, None)
    }
);

#[test]
fn embed_rgb_alpha_alpha_alone_recovers() {
    let data = payload(CONFIG_PAYLOAD, 2);
    let mut image = embedded(128, 128, &data);
    clear_plane(&mut image, Plane::Rgb);
    // §2: 4 alpha tiles at 128² for a 402 B record; the RGB plane's 9 are gone.
    check_recovered(
        read(&image),
        &data,
        Count { found: 0, of: 9 },
        Some(Count { found: 4, of: 4 }),
    );
}

negative_control!(
    embed_rgb_alpha_alpha_alone_recovers,
    "with the alpha plane cleared as well, nothing is left to recover",
    expected = "the payload was not recovered",
    {
        let data = payload(CONFIG_PAYLOAD, 2);
        let mut image = embedded(128, 128, &data);
        clear_plane(&mut image, Plane::Rgb);
        clear_plane(&mut image, Plane::Alpha);
        check_recovered(
            read(&image),
            &data,
            Count { found: 0, of: 9 },
            Some(Count { found: 4, of: 4 }),
        )
    }
);

/// Every tile of `plane`'s grid at side `side` holds `bytes` whole, from its first slot.
fn check_tiles_hold(image: &Image, plane: Plane, side: u32, bytes: &[u8], count: usize) {
    let (cols, rows) = tile_grid(image.width(), image.height(), side);
    for row in 0..rows {
        for col in 0..cols {
            let read = read_tile(
                &image.tile_lows(plane, col, row, side),
                side,
                plane.bits_per_pixel(),
            );
            assert_eq!(
                read.get(..bytes.len()),
                Some(bytes),
                "tile ({col}, {row}) of the {plane:?} plane does not hold the record"
            );
        }
    }
    assert_eq!(
        (cols * rows) as usize,
        count,
        "the {plane:?} grid does not hold the count placed"
    );
}

#[test]
fn embed_rgb_alpha_tiles_hold_whole_records() {
    let data = payload(CONFIG_PAYLOAD, 3);
    let mut image = canvas(128, 128, true);
    let placed = embed(&mut image, &data, Tier::Physics).expect("the payload embeds");
    assert_eq!(placed, Placed { rgb: 9, alpha: 4 });
    let bytes = record_bytes(&data, 9);
    check_tiles_hold(&image, Plane::Rgb, 33, &bytes, 9);
    check_tiles_hold(&image, Plane::Alpha, 57, &bytes, 4);
}

negative_control!(
    embed_rgb_alpha_tiles_hold_whole_records,
    "reading the RGB grid at a side one short of §3's must fail",
    expected = "of the Rgb plane does not hold the record",
    {
        let data = payload(CONFIG_PAYLOAD, 3);
        let image = embedded(128, 128, &data);
        check_tiles_hold(&image, Plane::Rgb, 32, &record_bytes(&data, 9), 9)
    }
);

/// `after` differs from `before` in low bits only, and only in the slots of `plane`'s grid tiles that hold a record
/// bit: the strip beyond the last whole tile and each tile's slots after the record's last bit are untouched (§2).
fn check_low_bits_only(before: &Image, after: &Image, plane: Plane, len: usize) {
    for (b, a) in before.pixels().iter().zip(after.pixels()) {
        assert_eq!(b & !1, a & !1, "the writer changed more than the low bit");
    }
    let side = side(plane, len);
    let bits = record_bits(len) as usize;
    let in_record = |x: u32, y: u32, channel: u32| {
        let (col, row) = (x / side, y / side);
        let (cols, rows) = tile_grid(before.width(), before.height(), side);
        let (ox, oy) = tile_origin(col, row, side);
        let slot = ((y - oy) * side + (x - ox)) * plane.bits_per_pixel() + channel;
        col < cols && row < rows && (slot as usize) < bits
    };
    for y in 0..before.height() {
        for x in 0..before.width() {
            for channel in 0..plane.bits_per_pixel() {
                if !in_record(x, y, channel) {
                    assert_eq!(
                        before.low(plane, x, y, channel),
                        after.low(plane, x, y, channel),
                        "the writer wrote outside the records' slots"
                    );
                }
            }
        }
    }
}

#[test]
fn embed_rgb_alpha_changes_only_the_records_low_bits() {
    let data = payload(CONFIG_PAYLOAD, 4);
    let before = canvas(128, 128, true);
    let mut after = before.clone();
    embed(&mut after, &data, Tier::Physics).expect("the payload embeds");
    check_low_bits_only(&before, &after, Plane::Rgb, data.len());
    check_low_bits_only(&before, &after, Plane::Alpha, data.len());
}

negative_control!(
    embed_rgb_alpha_changes_only_the_records_low_bits,
    "a channel moved by 2 must fail the low-bit check",
    expected = "the writer changed more than the low bit",
    {
        let data = payload(CONFIG_PAYLOAD, 4);
        let before = canvas(128, 128, true);
        let mut after = before.clone();
        embed(&mut after, &data, Tier::Physics).expect("the payload embeds");
        after.pixels_mut()[5] ^= 2;
        check_low_bits_only(&before, &after, Plane::Rgb, data.len())
    }
);

/// `result` refuses a `width`² image too small for one RGB tile of side `side`, and leaves it unchanged.
fn check_refused(result: Result<Placed, EmbedError>, before: &Image, after: &Image, side: u32) {
    let width = before.width();
    assert_eq!(
        result,
        Err(EmbedError::TooSmall {
            side,
            width,
            height: width
        }),
        "an image smaller than one tile was not refused"
    );
    assert_eq!(before, after, "a refused image was changed");
}

#[test]
fn embed_rgb_alpha_image_smaller_than_one_tile_is_refused() {
    let data = payload(CONFIG_PAYLOAD, 5);
    let before = canvas(32, 32, true);
    let mut after = before.clone();
    let result = embed(&mut after, &data, Tier::Physics);
    check_refused(result, &before, &after, 33);
}

negative_control!(
    embed_rgb_alpha_image_smaller_than_one_tile_is_refused,
    "a 33² image holds one tile and must not be refused",
    expected = "an image smaller than one tile was not refused",
    {
        let data = payload(CONFIG_PAYLOAD, 5);
        let before = canvas(33, 33, true);
        let mut after = before.clone();
        let result = embed(&mut after, &data, Tier::Physics);
        check_refused(result, &before, &after, 33)
    }
);

// --- Majority vote per byte (REQ-TOOL-061) -------------------------------------------------------------------------

/// A 128² image holding `data` in its 9 RGB and 4 alpha tiles, with its first `rgb` RGB tiles and first `alpha` alpha
/// tiles (each plane row by row) overwritten by an intact record of the same length whose payload differs in
/// consistent bytes.
fn forged_image(data: &[u8], rgb: usize, alpha: usize) -> Image {
    let mut image = embedded(128, 128, data);
    let mut wrong = data.to_vec();
    for i in [0, 17, 200, data.len() - 1] {
        wrong[i] ^= 0x5A;
    }
    let wrong = record_bytes(&wrong, 9);
    for (plane, forged) in [(Plane::Rgb, rgb), (Plane::Alpha, alpha)] {
        for tile in tiles(&image, plane, data.len()).into_iter().take(forged) {
            overwrite(&mut image, plane, tile, side(plane, data.len()), &wrong);
        }
    }
    image
}

/// `outcome` recovered `data`, the majority's payload, with `outvoted` intact records outvoted.
fn check_majority_wins(outcome: Outcome, data: &[u8], outvoted: u32) {
    let Outcome::Recovered(recovered) = outcome else {
        panic!("the majority did not win: {outcome:?}");
    };
    assert_eq!(recovered.record.payload, data, "the majority did not win");
    assert_eq!(
        recovered.how.outvoted, outvoted,
        "the outvoted records are not counted"
    );
}

#[test]
fn embed_majority_vote_majority_wins() {
    let data = payload(CONFIG_PAYLOAD, 6);
    // 6 of 13 intact records carry the forged bytes: 5 RGB tiles and 1 alpha tile.
    let outcome = read(&forged_image(&data, 5, 1));
    let Outcome::Recovered(recovered) = &outcome else {
        panic!("the majority did not win: {outcome:?}");
    };
    assert_eq!(recovered.how.tiles, Count { found: 4, of: 9 });
    assert_eq!(recovered.how.alpha, Some(Count { found: 3, of: 4 }));
    check_majority_wins(outcome, &data, 6);
}

negative_control!(
    embed_majority_vote_majority_wins,
    "7 forged records of 13, 5 RGB and 2 alpha, are the majority, and the original must lose",
    expected = "the majority did not win",
    {
        let data = payload(CONFIG_PAYLOAD, 6);
        check_majority_wins(read(&forged_image(&data, 5, 2)), &data, 6)
    }
);

/// A 66 × 33 RGB image, two RGB tiles of a 402 B record, the second overwritten by a forged intact record when
/// `forge` is set.
fn two_record_image(data: &[u8], forge: bool) -> Image {
    let mut image = canvas(66, 33, false);
    embed(&mut image, data, Tier::Physics).expect("the payload embeds");
    if forge {
        let mut wrong = data.to_vec();
        wrong[3] ^= 0xFF;
        overwrite(&mut image, Plane::Rgb, (1, 0), 33, &record_bytes(&wrong, 2));
    }
    image
}

/// `outcome` is corrupt for want of a majority among `intact` intact records.
fn check_tie_is_corrupt(outcome: Outcome, intact: u32) {
    assert_eq!(
        outcome,
        Outcome::Corrupt(Corrupt {
            intact,
            reason: CorruptReason::NoMajority
        }),
        "a tie was not reported corrupt"
    );
}

#[test]
fn embed_majority_vote_tie_is_corrupt() {
    let data = payload(CONFIG_PAYLOAD, 7);
    check_tie_is_corrupt(read(&two_record_image(&data, true)), 2);
}

negative_control!(
    embed_majority_vote_tie_is_corrupt,
    "two agreeing records are a majority, not a tie",
    expected = "a tie was not reported corrupt",
    {
        let data = payload(CONFIG_PAYLOAD, 7);
        check_tie_is_corrupt(read(&two_record_image(&data, false)), 2)
    }
);

// --- The three outcomes (REQ-TOOL-071) -----------------------------------------------------------------------------

/// `outcome` is "no embedded state".
fn check_none(outcome: Outcome) {
    assert_eq!(
        outcome,
        Outcome::None,
        "a plain image did not read as no embedded state"
    );
}

#[test]
fn embed_outcomes_plain_image_is_none() {
    check_none(read(&canvas(128, 128, true)));
    check_none(read(&canvas(64, 96, false)));
    for value in [0, 255] {
        check_none(read(&Image::new(64, 64, true, vec![value; 64 * 64 * 4])));
    }
}

negative_control!(
    embed_outcomes_plain_image_is_none,
    "an image with a payload embedded is not plain",
    expected = "a plain image did not read as no embedded state",
    check_none(read(&embedded(128, 128, &payload(CONFIG_PAYLOAD, 8))))
);

/// A 128² image holding `data`, with one bit flipped in every record of both planes but the last `spared` alpha
/// tiles: a payload bit in even tiles and an `n_records` bit, which fails `crc32(header)`, in odd ones.
fn all_corrupted(data: &[u8], spared: usize) -> Image {
    let mut image = embedded(128, 128, data);
    let mut k = 0;
    for plane in [Plane::Rgb, Plane::Alpha] {
        let mut plane_tiles = tiles(&image, plane, data.len());
        if plane == Plane::Alpha {
            plane_tiles.truncate(plane_tiles.len() - spared);
        }
        for tile in plane_tiles {
            let bit = if k % 2 == 0 {
                8 * (HEADER_LEN as u64 + 10)
            } else {
                8 * 11
            };
            flip(&mut image, plane, tile, side(plane, data.len()), bit);
            k += 1;
        }
    }
    image
}

/// `outcome` is "state present, corrupt" with no record intact.
fn check_corrupt(outcome: Outcome) {
    assert_eq!(
        outcome,
        Outcome::Corrupt(Corrupt {
            intact: 0,
            reason: CorruptReason::NoIntactRecord
        }),
        "corrupted state did not read as present but corrupt"
    );
}

#[test]
fn embed_outcomes_all_records_corrupted_is_corrupt() {
    check_corrupt(read(&all_corrupted(&payload(CONFIG_PAYLOAD, 9), 0)));
}

negative_control!(
    embed_outcomes_all_records_corrupted_is_corrupt,
    "one alpha record spared is recovered, not corrupt",
    expected = "corrupted state did not read as present but corrupt",
    check_corrupt(read(&all_corrupted(&payload(CONFIG_PAYLOAD, 9), 1)))
);

/// `outcome` recovered `data` at the current version, tiled with every tier flagged, and reports `how`.
fn check_report(outcome: Outcome, data: &[u8], how: How) {
    let Outcome::Recovered(recovered) = outcome else {
        panic!("a valid image was not recovered: {outcome:?}");
    };
    assert_eq!(recovered.version, VERSION);
    assert_eq!(
        recovered.record,
        Record {
            flags: Flags {
                variant: Variant::Tiled,
                tiers: Tier::Source
            },
            n_records: 9,
            payload: data.to_vec(),
        }
    );
    assert_eq!(
        recovered.how, how,
        "the report does not say how it was recovered"
    );
}

/// §4's report for a pristine 128² image: no transform, 9/9 RGB tiles, 4/4 alpha tiles, nothing outvoted.
const PRISTINE_128: How = How {
    transform: Transform::IDENTITY,
    tiles: Count { found: 9, of: 9 },
    alpha: Some(Count { found: 4, of: 4 }),
    outvoted: 0,
};

#[test]
fn embed_outcomes_valid_is_recovered_with_report() {
    let data = payload(CONFIG_PAYLOAD, 10);
    let mut image = canvas(128, 128, true);
    embed(&mut image, &data, Tier::Source).expect("the payload embeds");
    check_report(read(&image), &data, PRISTINE_128);
}

negative_control!(
    embed_outcomes_valid_is_recovered_with_report,
    "an image with one RGB record lost reports 8/9, not a pristine 9/9",
    expected = "the report does not say how it was recovered",
    {
        let data = payload(CONFIG_PAYLOAD, 10);
        let mut image = canvas(128, 128, true);
        embed(&mut image, &data, Tier::Source).expect("the payload embeds");
        flip(&mut image, Plane::Rgb, (2, 1), 33, 8 * 40);
        check_report(read(&image), &data, PRISTINE_128)
    }
);

/// A 128² image whose every record has the version after this one and a header CRC that covers it, so each is intact but for its
/// version.
fn other_version_image(data: &[u8]) -> Image {
    let mut image = canvas(128, 128, true);
    let mut bytes = record_bytes(data, 9);
    bytes[4] = VERSION + 1;
    let crc = crc32(&bytes[..12]);
    bytes[12..16].copy_from_slice(&crc.to_be_bytes());
    for plane in [Plane::Rgb, Plane::Alpha] {
        for tile in tiles(&image, plane, data.len()) {
            overwrite(&mut image, plane, tile, side(plane, data.len()), &bytes);
        }
    }
    image
}

/// `outcome` is no recovery: a record of another version is discarded whole, so the state present is corrupt with no
/// intact record.
fn check_other_version_refused(outcome: Outcome) {
    assert_eq!(
        outcome,
        Outcome::Corrupt(Corrupt {
            intact: 0,
            reason: CorruptReason::NoIntactRecord
        }),
        "a record of another version was not refused"
    );
}

#[test]
fn embed_outcomes_other_version_is_refused() {
    let data = payload(CONFIG_PAYLOAD, 11);
    check_other_version_refused(read(&other_version_image(&data)));
}

negative_control!(
    embed_outcomes_other_version_is_refused,
    "the current version's record must fail the refusal check",
    expected = "a record of another version was not refused",
    {
        let data = payload(CONFIG_PAYLOAD, 11);
        let mut image = canvas(128, 128, true);
        embed(&mut image, &data, Tier::Source).expect("the payload embeds");
        check_other_version_refused(read(&image))
    }
);

mod tiled_layout {
    use render::embed::reader::{read, Dihedral, Outcome};
    use render::embed::tiers::Tier;
    use render::embed::writer::embed;
    use render::embed::Image;
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // §2's values and layout, by hand.

    /// §2, "Magic and version": the proposed magic and version.
    const DOC_MAGIC: [u8; 4] = [0x8F, 0x50, 0x72, 0x6E];
    const DOC_VERSION: u8 = 4;
    /// §7: the measured config-only payload, deflated.
    const CONFIG: usize = 382;

    /// §2, "The CRC is PNG's": reflected polynomial 0xEDB88320, init and final XOR 0xFFFFFFFF.
    fn own_crc(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    (c >> 1) ^ 0xEDB8_8320
                } else {
                    c >> 1
                };
            }
        }
        c ^ 0xFFFF_FFFF
    }

    fn check_png_crc(crc: fn(&[u8]) -> u32) {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926, "not PNG's CRC-32");
    }

    #[test]
    fn embed_outcomes_own_crc_is_pngs() {
        check_png_crc(own_crc);
    }

    negative_control!(
        embed_outcomes_own_crc_is_pngs,
        "a CRC without the final XOR is not PNG's: the check must fail",
        expected = "not PNG's CRC-32",
        check_png_crc(|b| own_crc(b) ^ 0xFFFF_FFFF)
    );

    /// §2's record: `magic ‖ version ‖ flags ‖ payload_len(u32 BE) ‖ n_records(u16 BE) ‖ crc32(0..12) ‖ payload ‖
    /// crc32(payload)`.
    fn by_hand(version: u8, flags: u8, n_records: u16, payload: &[u8]) -> Vec<u8> {
        let mut v = DOC_MAGIC.to_vec();
        v.push(version);
        v.push(flags);
        v.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        v.extend_from_slice(&n_records.to_be_bytes());
        let hc = own_crc(&v);
        v.extend_from_slice(&hc.to_be_bytes());
        v.extend_from_slice(payload);
        v.extend_from_slice(&own_crc(payload).to_be_bytes());
        v
    }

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

    /// A noisy image: every channel, alpha included, pseudo-random, so that a write to a slot the doc says is not
    /// written shows up.
    fn noisy(width: u32, height: u32, alpha: bool, seed: u32) -> Image {
        let ch = if alpha { 4 } else { 3 };
        Image::new(
            width,
            height,
            alpha,
            noise((width * height * ch) as usize, seed),
        )
    }

    /// `ceil(sqrt(n))` in integers.
    fn ceil_sqrt(n: u64) -> u64 {
        let mut s = (n as f64).sqrt() as u64;
        while s * s < n {
            s += 1;
        }
        while s > 0 && (s - 1) * (s - 1) >= n {
            s -= 1;
        }
        s
    }

    /// §2, "Tile side and the grid": `side = ceil(sqrt(ceil(record_bits / b)))`, `record_bits = 8 × (20 + payload_len)`.
    fn doc_side(payload_len: usize, b: u64) -> u32 {
        let bits = 8 * (16 + payload_len as u64 + 4);
        ceil_sqrt(bits.div_ceil(b)) as u32
    }

    /// The bits a pixel holds in a plane: 3 in RGB, 1 in alpha.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum P {
        Rgb,
        Alpha,
    }

    /// §2, "Within a tile": the byte index in the pixel buffer of record bit `i` of tile `(col, row)` of side `side`.
    fn slot(img: &Image, plane: P, col: u32, row: u32, side: u32, i: u64) -> usize {
        let ch = if img.has_alpha() { 4 } else { 3 };
        let (p, channel) = match plane {
            P::Rgb => (i / 3, (i % 3) as usize),
            P::Alpha => (i, 3),
        };
        let x = u64::from(col * side) + p % u64::from(side);
        let y = u64::from(row * side) + p / u64::from(side);
        ((y * u64::from(img.width()) + x) as usize) * ch + channel
    }

    /// Writes `bytes` (MSB first) into tile `(col, row)` of `plane` by the doc's layout.
    fn put(img: &mut Image, plane: P, col: u32, row: u32, side: u32, bytes: &[u8]) {
        for i in 0..8 * bytes.len() as u64 {
            let bit = (bytes[(i / 8) as usize] >> (7 - i % 8)) & 1;
            let at = slot(img, plane, col, row, side, i);
            let px = img.pixels_mut();
            px[at] = (px[at] & !1) | bit;
        }
    }

    /// Reads `n` bytes (MSB first) from tile `(col, row)` of `plane` by the doc's layout.
    fn get(img: &Image, plane: P, col: u32, row: u32, side: u32, n: usize) -> Vec<u8> {
        let mut out = vec![0u8; n];
        for i in 0..8 * n as u64 {
            let at = slot(img, plane, col, row, side, i);
            out[(i / 8) as usize] |= (img.pixels()[at] & 1) << (7 - i % 8);
        }
        out
    }

    /// The grid's tiles, row by row from the top-left.
    fn grid(img: &Image, side: u32) -> Vec<(u32, u32)> {
        let (cols, rows) = (img.width() / side, img.height() / side);
        (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (c, r)))
            .collect()
    }

    /// The image with its alpha channel dropped, by hand.
    fn strip_alpha(img: &Image) -> Image {
        assert!(img.has_alpha());
        let px = img
            .pixels()
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        Image::new(img.width(), img.height(), false, px)
    }

    /// The recovered payload, `n_records` and version, or a panic naming what was reported instead.
    fn recovered(outcome: &Outcome) -> &render::embed::reader::Recovered {
        match outcome {
            Outcome::Recovered(r) => r,
            other => panic!("not recovered: {other:?}"),
        }
    }

    // ---------------------------------------------------------------------------------------------------------------
    // payload in the low bit of every RGB channel as whole records in a 2-D square tile grid; alpha a
    // second systematic copy. Verify: embed then read with alpha stripped, RGB alone recovers the payload.

    /// The embedded image holds, in every tile of each plane's grid, §2's record with `n_records` = the RGB tile count,
    /// variant tiled; every other byte of the image is unchanged, and no channel moved by more than 1.
    fn check_layout(
        before: &Image,
        after: &Image,
        payload: &[u8],
        rgb_tiles: usize,
        alpha_tiles: usize,
    ) {
        let rgb_side = doc_side(payload.len(), 3);
        let rgb_grid = grid(before, rgb_side);
        assert_eq!(rgb_grid.len(), rgb_tiles, "RGB grid size differs from §3");
        let expected = by_hand(DOC_VERSION, 0, rgb_tiles as u16, payload);
        let mut written = vec![false; before.pixels().len()];
        for &(c, r) in &rgb_grid {
            assert_eq!(
                get(after, P::Rgb, c, r, rgb_side, expected.len()),
                expected,
                "RGB tile ({c}, {r}) does not hold the doc's record"
            );
            for i in 0..8 * expected.len() as u64 {
                written[slot(after, P::Rgb, c, r, rgb_side, i)] = true;
            }
        }
        if before.has_alpha() {
            let a_side = doc_side(payload.len(), 1);
            let a_grid = grid(before, a_side);
            assert_eq!(a_grid.len(), alpha_tiles, "alpha grid size differs from §2");
            for &(c, r) in &a_grid {
                assert_eq!(
                    get(after, P::Alpha, c, r, a_side, expected.len()),
                    expected,
                    "alpha tile ({c}, {r}) does not hold the doc's record"
                );
                for i in 0..8 * expected.len() as u64 {
                    written[slot(after, P::Alpha, c, r, a_side, i)] = true;
                }
            }
        }
        for (k, (&b, &a)) in before.pixels().iter().zip(after.pixels()).enumerate() {
            assert_eq!(b & !1, a & !1, "byte {k}: more than the low bit changed");
            if !written[k] {
                assert_eq!(b, a, "byte {k} is no record slot but was written");
            }
        }
    }

    #[test]
    fn embed_rgb_alpha_tiles_hold_doc_records() {
        // §7: a 402 B record gives side 33 and 1, 9, 49 tiles at 64², 128², 256²; alpha 4 at 128² (§2). Non-square too.
        for (w, h, rgb, alpha, seed) in [
            (64u32, 64u32, 1usize, 1usize, 1u32),
            (128, 128, 9, 4, 2),
            (256, 256, 49, 16, 3),
            (100, 70, 6, 1, 4),
        ] {
            assert_eq!(doc_side(CONFIG, 3), 33);
            let payload = noise(CONFIG, seed + 100);
            let before = noisy(w, h, true, seed);
            let mut after = before.clone();
            embed(&mut after, &payload, Tier::Physics).expect("embeds");
            check_layout(&before, &after, &payload, rgb, alpha);
        }
        // A short payload: smaller tiles, more of them.
        let payload = noise(10, 9);
        let before = noisy(64, 64, true, 9);
        let mut after = before.clone();
        embed(&mut after, &payload, Tier::Physics).expect("embeds");
        let s3 = doc_side(10, 3);
        let s1 = doc_side(10, 1);
        check_layout(
            &before,
            &after,
            &payload,
            ((64 / s3) * (64 / s3)) as usize,
            ((64 / s1) * (64 / s1)) as usize,
        );
    }

    negative_control!(
        embed_rgb_alpha_tiles_hold_doc_records,
        "an image whose last RGB tile lost one record bit must fail the layout check",
        expected = "does not hold the doc's record",
        {
            let payload = noise(CONFIG, 102);
            let before = noisy(128, 128, true, 2);
            let mut after = before.clone();
            embed(&mut after, &payload, Tier::Physics).unwrap();
            let at = slot(&after, P::Rgb, 2, 2, 33, 8 * 100 + 3);
            after.pixels_mut()[at] ^= 1;
            check_layout(&before, &after, &payload, 9, 4);
        }
    );

    /// RGB alone recovers the payload with every RGB tile counted, and reports no alpha plane.
    fn check_rgb_alone(outcome: &Outcome, payload: &[u8], tiles: u32) {
        let r = recovered(outcome);
        assert_eq!(
            r.record.payload, payload,
            "RGB alone recovered the wrong payload"
        );
        assert_eq!(
            r.record.n_records as u32, tiles,
            "n_records differs from the RGB tile count"
        );
        assert_eq!(r.version, DOC_VERSION);
        assert_eq!(
            (r.how.tiles.found, r.how.tiles.of),
            (tiles, tiles),
            "tiles count is not {tiles}/{tiles}"
        );
        assert!(
            r.how.alpha.is_none(),
            "an alpha count reported on an image with no alpha"
        );
    }

    #[test]
    fn embed_rgb_alpha_stripped_noise_rgb_alone_recovers() {
        // §2 / §7: a pristine 128² image reports 9/9; a 512² image with its alpha stripped reports 225/225.
        for (n, tiles, seed) in [(128u32, 9u32, 11u32), (512, 225, 12)] {
            let payload = noise(CONFIG, seed);
            let mut img = noisy(n, n, true, seed);
            embed(&mut img, &payload, Tier::Physics).expect("embeds");
            check_rgb_alone(&read(&strip_alpha(&img)), &payload, tiles);
        }
        // Stripped and then also its whole alpha plane's content gone: an RGB-only image embedded directly.
        let payload = noise(CONFIG, 13);
        let mut img = noisy(128, 128, false, 13);
        embed(&mut img, &payload, Tier::Physics).expect("embeds an RGB image");
        check_rgb_alone(&read(&img), &payload, 9);
    }

    negative_control!(
        embed_rgb_alpha_stripped_noise_rgb_alone_recovers,
        "with alpha stripped and the RGB low bits re-randomised nothing can be recovered: the check must fail",
        expected = "not recovered",
        {
            let payload = noise(CONFIG, 11);
            let mut img = noisy(128, 128, true, 11);
            embed(&mut img, &payload, Tier::Physics).unwrap();
            let mut rgb = strip_alpha(&img);
            let fresh = noise(rgb.pixels().len(), 999);
            for (p, f) in rgb.pixels_mut().iter_mut().zip(fresh) {
                *p = (*p & !1) | (f & 1);
            }
            check_rgb_alone(&read(&rgb), &payload, 9);
        }
    );

    /// The alpha plane is a systematic copy: it alone carries the whole payload.
    fn check_alpha_alone(outcome: &Outcome, payload: &[u8], alpha_tiles: u32) {
        let r = recovered(outcome);
        assert_eq!(
            r.record.payload, payload,
            "alpha alone recovered the wrong payload"
        );
        let a = r.how.alpha.expect("an alpha count on an RGBA image");
        assert_eq!((a.found, a.of), (alpha_tiles, alpha_tiles), "alpha count");
        assert_eq!(
            r.how.tiles.found, 0,
            "RGB records counted after the RGB plane was wiped"
        );
    }

    #[test]
    fn embed_rgb_alpha_alpha_is_systematic_copy() {
        let payload = noise(CONFIG, 21);
        let mut img = noisy(128, 128, true, 21);
        embed(&mut img, &payload, Tier::Physics).expect("embeds");
        // Wipe every RGB low bit to 0 (all-zero low plane never reads as the magic, §2).
        for (k, p) in img.pixels_mut().iter_mut().enumerate() {
            if k % 4 != 3 {
                *p &= !1;
            }
        }
        check_alpha_alone(&read(&img), &payload, 4);
    }

    negative_control!(
        embed_rgb_alpha_alpha_is_systematic_copy,
        "with both planes wiped the alpha-alone check must fail",
        expected = "not recovered",
        {
            let payload = noise(CONFIG, 21);
            let mut img = noisy(128, 128, true, 21);
            embed(&mut img, &payload, Tier::Physics).unwrap();
            for p in img.pixels_mut() {
                *p &= !1;
            }
            check_alpha_alone(&read(&img), &payload, 4);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // collect every intact record and majority-vote per byte. Verify: with a minority of records carrying
    // consistent corrupted-but-CRC-passing bytes, the majority wins.

    /// An RGB-only 128² image (9 tiles of side 33 for a 382 B payload) with `records[k]` placed by hand in tile `k`,
    /// row by row; the remaining tiles keep the noise.
    fn forged(records: &[Vec<u8>], alpha: &[Vec<u8>], seed: u32) -> Image {
        let mut img = noisy(128, 128, !alpha.is_empty(), seed);
        if !alpha.is_empty() {
            // Zero the alpha low plane so only the placed alpha records sit there.
            for (k, p) in img.pixels_mut().iter_mut().enumerate() {
                if k % 4 == 3 {
                    *p &= !1;
                }
            }
        }
        let g = grid(&img, 33);
        for (bytes, &(c, r)) in records.iter().zip(&g) {
            put(&mut img, P::Rgb, c, r, 33, bytes);
        }
        let ga = grid(&img, doc_side(CONFIG, 1));
        for (bytes, &(c, r)) in alpha.iter().zip(&ga) {
            put(&mut img, P::Alpha, c, r, doc_side(CONFIG, 1), bytes);
        }
        img
    }

    /// `payload` with byte `at` changed, CRCs recomputed: corrupted but CRC-passing.
    fn forge(payload: &[u8], at: usize, xor: u8) -> Vec<u8> {
        let mut p = payload.to_vec();
        p[at] ^= xor;
        by_hand(DOC_VERSION, 0, 9, &p)
    }

    fn check_majority_wins(outcome: &Outcome, genuine: &[u8]) {
        let r = recovered(outcome);
        assert_eq!(r.record.payload, genuine, "the majority did not win");
    }

    #[test]
    fn embed_majority_vote_consistent_minority_loses() {
        let genuine = noise(CONFIG, 31);
        let good = by_hand(DOC_VERSION, 0, 9, &genuine);
        let bad = forge(&genuine, 200, 0x5A);
        // 5 genuine against 4 consistent forgeries, the forgeries in the first tiles the reader meets.
        let mut recs = vec![bad.clone(); 4];
        recs.extend(std::iter::repeat_n(good.clone(), 5));
        check_majority_wins(&read(&forged(&recs, &[], 31)), &genuine);
        // Forgeries last.
        let mut recs = vec![good.clone(); 5];
        recs.extend(std::iter::repeat_n(bad.clone(), 4));
        check_majority_wins(&read(&forged(&recs, &[], 32)), &genuine);
        // 2 genuine, 1 forged, the rest of the tiles noise: every intact record collected, not a fixed count.
        check_majority_wins(
            &read(&forged(&[bad.clone(), good.clone(), good.clone()], &[], 33)),
            &genuine,
        );
    }

    negative_control!(
        embed_majority_vote_consistent_minority_loses,
        "when the consistent forgeries are the majority, the genuine payload must not be reported",
        expected = "the majority did not win",
        {
            let genuine = noise(CONFIG, 31);
            let good = by_hand(DOC_VERSION, 0, 9, &genuine);
            let bad = forge(&genuine, 200, 0x5A);
            let mut recs = vec![bad; 5];
            recs.extend(std::iter::repeat_n(good, 4));
            check_majority_wins(&read(&forged(&recs, &[], 31)), &genuine);
        }
    );

    /// `payload` with byte `at` XORed by `xor` and the four bytes at `fix..fix + 4` adjusted so the payload's CRC-32 is
    /// unchanged: a forgery whose every byte outside those five matches the genuine record, its CRC bytes included.
    /// CRC-32 is affine over GF(2), so the change a difference makes to it is linear in the difference, and any 32
    /// consecutive bits can absorb it (a 32 × 32 solve).
    fn crc_preserving(payload: &[u8], at: usize, xor: u8, fix: usize) -> Vec<u8> {
        let delta = |d: &[u8]| {
            let mut q = payload.to_vec();
            for (a, b) in q.iter_mut().zip(d) {
                *a ^= b;
            }
            own_crc(&q) ^ own_crc(payload)
        };
        let mut e = vec![0u8; payload.len()];
        e[at] = xor;
        let target = delta(&e);
        // Columns: the CRC change of each single bit of the window. Solve sum(x_j col_j) = target by elimination.
        let mut rows: Vec<(u32, u32)> = (0..32)
            .map(|j| {
                let mut d = vec![0u8; payload.len()];
                d[fix + j / 8] = 0x80 >> (j % 8);
                (delta(&d), 1u32 << j)
            })
            .collect();
        let mut want = (target, 0u32);
        for bit in (0..32).rev() {
            let Some(k) = (0..rows.len()).find(|&k| rows[k].0 >> bit & 1 == 1) else {
                continue;
            };
            let pivot = rows.remove(k);
            for r in rows.iter_mut() {
                if r.0 >> bit & 1 == 1 {
                    *r = (r.0 ^ pivot.0, r.1 ^ pivot.1);
                }
            }
            if want.0 >> bit & 1 == 1 {
                want = (want.0 ^ pivot.0, want.1 ^ pivot.1);
            }
        }
        assert_eq!(want.0, 0, "the window cannot absorb the CRC change");
        let mut q = payload.to_vec();
        q[at] ^= xor;
        for j in 0..32 {
            if want.1 >> j & 1 == 1 {
                q[fix + j / 8] ^= 0x80 >> (j % 8);
            }
        }
        assert_eq!(own_crc(&q), own_crc(payload), "forgery changed the CRC");
        assert_ne!(q, payload);
        q
    }

    #[test]
    fn embed_majority_vote_vote_is_per_byte() {
        // 2 genuine records and 3 forgeries with the genuine payload CRC, each wrong in its own five bytes: no whole
        // record holds a majority (2 of 5), but every byte's genuine value, CRC bytes included, is held by at least 4 of
        // 5. Only a per-byte vote recovers the genuine payload.
        let genuine = noise(CONFIG, 41);
        let good = by_hand(DOC_VERSION, 0, 9, &genuine);
        let f = |at, xor, fix| by_hand(DOC_VERSION, 0, 9, &crc_preserving(&genuine, at, xor, fix));
        let recs = vec![
            f(5, 0x01, 10),
            good.clone(),
            f(150, 0x80, 160),
            good,
            f(300, 0xFF, 370),
        ];
        check_majority_wins(&read(&forged(&recs, &[], 41)), &genuine);
    }

    negative_control!(
        embed_majority_vote_vote_is_per_byte,
        "three identical forgeries against two genuine records outvote it byte by byte: the check must fail",
        expected = "the majority did not win",
        {
            let genuine = noise(CONFIG, 41);
            let good = by_hand(DOC_VERSION, 0, 9, &genuine);
            let bad = by_hand(DOC_VERSION, 0, 9, &crc_preserving(&genuine, 150, 0x80, 160));
            let recs = vec![bad.clone(), good.clone(), bad.clone(), good, bad];
            check_majority_wins(&read(&forged(&recs, &[], 41)), &genuine);
        }
    );

    #[test]
    fn embed_majority_vote_alpha_records_join_the_vote() {
        // RGB: 4 genuine, 5 forged (an RGB-only vote would pick the forgery). Alpha: 4 genuine. Every intact record of
        // both planes votes: 8 genuine against 5.
        let genuine = noise(CONFIG, 51);
        let good = by_hand(DOC_VERSION, 0, 9, &genuine);
        let bad = forge(&genuine, 17, 0x33);
        let mut recs = vec![bad; 5];
        recs.extend(std::iter::repeat_n(good.clone(), 4));
        let alpha = vec![good; 4];
        check_majority_wins(&read(&forged(&recs, &alpha, 51)), &genuine);
    }

    negative_control!(
        embed_majority_vote_alpha_records_join_the_vote,
        "with alpha stripped the RGB forgeries are the majority: the check must fail",
        expected = "the majority did not win",
        {
            let genuine = noise(CONFIG, 51);
            let good = by_hand(DOC_VERSION, 0, 9, &genuine);
            let bad = forge(&genuine, 17, 0x33);
            let mut recs = vec![bad; 5];
            recs.extend(std::iter::repeat_n(good.clone(), 4));
            let alpha = vec![good; 4];
            check_majority_wins(&read(&strip_alpha(&forged(&recs, &alpha, 51))), &genuine);
        }
    );

    #[test]
    fn embed_majority_vote_damaged_records_are_discarded_whole() {
        // 8 of 9 RGB tiles damaged so their CRC fails (each a different bit), one intact: the intact one is the vote.
        let payload = noise(CONFIG, 61);
        let mut img = noisy(128, 128, false, 61);
        embed(&mut img, &payload, Tier::Physics).expect("embeds");
        for (k, (c, r)) in grid(&img, 33).into_iter().enumerate().take(8) {
            let at = slot(&img, P::Rgb, c, r, 33, 8 * (16 + 7 * k as u64) + 2);
            img.pixels_mut()[at] ^= 1;
        }
        check_majority_wins(&read(&img), &payload);
    }

    negative_control!(
        embed_majority_vote_damaged_records_are_discarded_whole,
        "with the last tile damaged too nothing intact remains: the check must fail",
        expected = "not recovered",
        {
            let payload = noise(CONFIG, 61);
            let mut img = noisy(128, 128, false, 61);
            embed(&mut img, &payload, Tier::Physics).unwrap();
            for (k, (c, r)) in grid(&img, 33).into_iter().enumerate() {
                let at = slot(&img, P::Rgb, c, r, 33, 8 * (16 + 7 * k as u64) + 2);
                img.pixels_mut()[at] ^= 1;
            }
            check_majority_wins(&read(&img), &payload);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // exactly one of three distinguishable outcomes. Verify: plain PNG → none; all records corrupted →
    // corrupt; valid → recovered + transform report.

    fn check_none(outcome: &Outcome) {
        assert!(
            matches!(outcome, Outcome::None),
            "not 'no embedded state': {outcome:?}"
        );
    }

    #[test]
    fn embed_outcomes_plain_noise_image_is_none() {
        for (w, h, alpha, seed) in [
            (128u32, 128u32, true, 71u32),
            (128, 128, false, 72),
            (256, 96, true, 73),
            (20, 20, true, 74),
            (1, 1, false, 75),
        ] {
            check_none(&read(&noisy(w, h, alpha, seed)));
        }
        // Blank and saturated planes (§2: never read as the magic).
        for v in [0u8, 255] {
            check_none(&read(&Image::new(64, 64, true, vec![v; 64 * 64 * 4])));
        }
    }

    negative_control!(
        embed_outcomes_plain_noise_image_is_none,
        "an embedded image is not 'no embedded state': the check must fail",
        expected = "not 'no embedded state'",
        {
            let mut img = noisy(128, 128, true, 71);
            embed(&mut img, &noise(CONFIG, 1), Tier::Physics).unwrap();
            check_none(&read(&img));
        }
    );

    fn check_corrupt(outcome: &Outcome) {
        assert!(
            matches!(outcome, Outcome::Corrupt(_)),
            "not 'present, corrupt': {outcome:?}"
        );
    }

    /// Every record of both planes damaged, each by one flipped bit at `bit` (record bit index).
    fn all_damaged(bit: u64, seed: u32) -> Image {
        let mut img = noisy(128, 128, true, seed);
        embed(&mut img, &noise(CONFIG, seed), Tier::Physics).expect("embeds");
        for (c, r) in grid(&img, 33) {
            let at = slot(&img, P::Rgb, c, r, 33, bit);
            img.pixels_mut()[at] ^= 1;
        }
        let a = doc_side(CONFIG, 1);
        for (c, r) in grid(&img, a) {
            let at = slot(&img, P::Alpha, c, r, a, bit);
            img.pixels_mut()[at] ^= 1;
        }
        img
    }

    #[test]
    fn embed_outcomes_all_records_corrupted_by_kind_is_corrupt() {
        // A payload bit (payload CRC fails), a payload_len bit and a header-CRC bit (header CRC fails), the payload CRC.
        for (bit, seed) in [
            (8 * 16 + 5, 81u32),
            (8 * 200, 82),
            (8 * 7 + 1, 83),
            (8 * 13, 84),
            (8 * (16 + CONFIG as u64) + 30, 85),
        ] {
            check_corrupt(&read(&all_damaged(bit, seed)));
        }
        // Also an RGB-only image, every record damaged.
        check_corrupt(&read(&strip_alpha(&all_damaged(8 * 20, 86))));
    }

    negative_control!(
        embed_outcomes_all_records_corrupted_by_kind_is_corrupt,
        "an undamaged embedded image is not corrupt: the check must fail",
        expected = "not 'present, corrupt'",
        {
            let mut img = noisy(128, 128, true, 81);
            embed(&mut img, &noise(CONFIG, 81), Tier::Physics).unwrap();
            check_corrupt(&read(&img));
        }
    );

    /// Recovered, the payload exact, and the report says how: the identity transform, decimation 1, tiles n/n and the
    /// alpha count.
    fn check_report(outcome: &Outcome, payload: &[u8], tiles: u32, alpha: Option<u32>) {
        let r = recovered(outcome);
        assert_eq!(r.record.payload, payload, "wrong payload");
        let t = r.how.transform;
        assert_eq!(
            (t.dx, t.dy, t.dihedral, t.decimate),
            (0, 0, Dihedral::Identity, 1),
            "transform report is not the identity on an untransformed image"
        );
        assert_eq!(
            (r.how.tiles.found, r.how.tiles.of),
            (tiles, tiles),
            "tiles report"
        );
        assert_eq!(
            r.how.alpha.map(|a| (a.found, a.of)),
            alpha.map(|a| (a, a)),
            "alpha report"
        );
    }

    #[test]
    fn embed_outcomes_valid_is_recovered_with_report_across_sizes() {
        for (n, tiles, alpha, seed) in [
            (64u32, 1u32, 1u32, 91u32),
            (128, 9, 4, 92),
            (256, 49, 16, 93),
        ] {
            let payload = noise(CONFIG, seed);
            let mut img = noisy(n, n, true, seed);
            embed(&mut img, &payload, Tier::Physics).expect("embeds");
            check_report(&read(&img), &payload, tiles, Some(alpha));
        }
    }

    negative_control!(
        embed_outcomes_valid_is_recovered_with_report_across_sizes,
        "an image with one RGB tile damaged must not report 9/9: the check must fail",
        expected = "tiles report",
        {
            let payload = noise(CONFIG, 92);
            let mut img = noisy(128, 128, true, 92);
            embed(&mut img, &payload, Tier::Physics).unwrap();
            let at = slot(&img, P::Rgb, 1, 1, 33, 8 * 40);
            img.pixels_mut()[at] ^= 1;
            check_report(&read(&img), &payload, 9, Some(4));
        }
    );

    /// The three outcomes are distinguishable on one image as it degrades: recovered → corrupt → none.
    fn check_three(outcomes: [&Outcome; 3]) {
        assert!(
            matches!(outcomes[0], Outcome::Recovered(_)),
            "first not recovered"
        );
        assert!(
            matches!(outcomes[1], Outcome::Corrupt(_)),
            "second not corrupt"
        );
        assert!(matches!(outcomes[2], Outcome::None), "third not none");
    }

    #[test]
    fn embed_outcomes_three_on_one_image() {
        let payload = noise(CONFIG, 101);
        let mut img = noisy(128, 128, true, 101);
        embed(&mut img, &payload, Tier::Physics).expect("embeds");
        let valid = read(&img);
        let damaged = all_damaged(8 * 30, 101);
        let mut wiped = img.clone();
        for p in wiped.pixels_mut() {
            *p &= !1;
        }
        check_three([&valid, &read(&damaged), &read(&wiped)]);
    }

    negative_control!(
        embed_outcomes_three_on_one_image,
        "a damaged image read in place of the valid one must fail",
        expected = "first not recovered",
        {
            let damaged = read(&all_damaged(8 * 30, 101));
            let none = read(&noisy(64, 64, true, 1));
            check_three([&damaged, &damaged, &none]);
        }
    );
}

mod tiled_definition {
    use render::embed::hybrid::{self, Redundancy};
    use render::embed::reader::Outcome;
    use render::embed::record::Variant;
    use render::embed::tiers::Tier;
    use render::embed::writer;
    use render::embed::Image;
    use validation::negative_control;

    /// §7: the measured config-only payload, deflated.
    const CONFIG: usize = 382;
    /// §7's arbitrary rotations, the requirement's verify detail, degrees counter-clockwise.
    const ANGLES: [f64; 5] = [7.0, 34.0, 45.0, 7.3, 34.7];
    /// §2 by hand: the RGB tile side of §7's config record, in slots.
    const RGB_SIDE: u32 = 33;

    /// SplitMix64 bytes, `seed` picking the stream.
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

    /// A `width` × `height` canvas whose colour channels are pseudo-random; opaque RGBA when `alpha`, else RGB.
    fn canvas(width: u32, height: u32, alpha: bool, seed: u64) -> Image {
        let channels = if alpha { 4 } else { 3 };
        let mut px = bytes((width * height) as usize * channels, seed);
        if alpha {
            for a in px.iter_mut().skip(3).step_by(4) {
                *a = 255;
            }
        }
        Image::new(width, height, alpha, px)
    }

    /// A canvas with §7's config payload embedded under the hybrid variant at `redundancy`, and the payload.
    fn hybrid_image(
        width: u32,
        height: u32,
        alpha: bool,
        redundancy: Redundancy,
        seed: u64,
    ) -> (Image, Vec<u8>) {
        let payload = bytes(CONFIG, seed ^ 0x0BAD_CAFE);
        let mut image = canvas(width, height, alpha, seed);
        hybrid::embed(&mut image, &payload, Tier::Physics, redundancy).expect("the payload embeds");
        (image, payload)
    }

    /// `image` rotated `degrees` counter-clockwise about its centre, nearest neighbour, onto a canvas that holds the whole
    /// rotated image with `pad` pixels to spare on every side; every pixel outside the source is transparent black.
    fn rotate(image: &Image, degrees: f64, pad: u32) -> Image {
        let (s, c) = degrees.to_radians().sin_cos();
        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
        // The rotated image's bounding box, rounded up, and the padding.
        let ow = (w * c.abs() + h * s.abs() - 1e-9).ceil() as u32 + 2 * pad;
        let oh = (w * s.abs() + h * c.abs() - 1e-9).ceil() as u32 + 2 * pad;
        let ch = if image.has_alpha() { 4 } else { 3 };
        let src = image.pixels();
        let mut out = vec![0u8; (ow * oh) as usize * ch];
        for y in 0..oh {
            for x in 0..ow {
                // The output pixel's centre relative to the output centre, turned clockwise back into the source.
                let px = f64::from(x) + 0.5 - f64::from(ow) / 2.0;
                let py = f64::from(y) + 0.5 - f64::from(oh) / 2.0;
                let sx = c * px - s * py + w / 2.0;
                let sy = s * px + c * py + h / 2.0;
                if (0.0..w).contains(&sx) && (0.0..h).contains(&sy) {
                    let from = (sy as usize * image.width() as usize + sx as usize) * ch;
                    let to = (y * ow + x) as usize * ch;
                    out[to..to + ch].copy_from_slice(&src[from..from + ch]);
                }
            }
        }
        Image::new(ow, oh, image.has_alpha(), out)
    }

    /// Flips every low bit of `image` (alpha's included) with probability `p`: §5's uniform noise.
    fn noise(image: &mut Image, p: f64, seed: u64) {
        let draws = bytes(image.pixels().len() * 2, seed);
        for (byte, d) in image.pixels_mut().iter_mut().zip(draws.chunks_exact(2)) {
            if f64::from(u16::from_be_bytes([d[0], d[1]])) < p * 65_536.0 {
                *byte ^= 1;
            }
        }
    }

    /// The payload `outcome` recovered from a hybrid record, panicking with "not recovered" otherwise.
    fn recovered_hybrid(outcome: &Outcome, payload: &[u8], what: &str) {
        let Outcome::Recovered(r) = outcome else {
            panic!("{what}: not recovered: {outcome:?}");
        };
        assert_eq!(
            r.record.payload, payload,
            "{what}: a wrong payload was recovered"
        );
        assert_eq!(
            r.record.flags.variant,
            Variant::Hybrid,
            "{what}: not the hybrid variant's record"
        );
    }

    // ---------------------------------------------------------------------------------------------------------------
    // the hybrid recovers after §7's arbitrary rotations.

    /// §7's angles at §7's resolutions that hold a `k = 25` tile (256², 512², 1024²: 64² and 128² are smaller than
    /// 165 px), on a canvas padded by a pipeline's border, with and without alpha (§7: alpha stripped is survived).
    fn check_angles(size: u32, alpha: bool, pad: u32, angles: &[f64], seed: u64) {
        let (image, payload) = hybrid_image(size, size, alpha, Redundancy::K25, seed);
        for &deg in angles {
            let rotated = rotate(&image, deg, pad);
            recovered_hybrid(
                &hybrid::read(&rotated),
                &payload,
                &format!("{size}² rotated {deg}°"),
            );
        }
    }

    #[test]
    fn embed_hybrid_rotation_angles_at_256_rgb_only_padded() {
        check_angles(256, false, 7, &ANGLES, 1);
    }

    negative_control!(
        embed_hybrid_rotation_angles_at_256_rgb_only_padded,
        "the same rotations of the tiled variant are not recovered",
        expected = "not recovered",
        {
            let payload = bytes(CONFIG, 1);
            let mut image = canvas(256, 256, false, 1);
            writer::embed(&mut image, &payload, Tier::Physics).expect("the payload embeds");
            let rotated = rotate(&image, ANGLES[3], 7);
            recovered_hybrid(&hybrid::read(&rotated), &payload, "tiled rotated 7.3°");
        }
    );

    #[test]
    fn embed_hybrid_rotation_angles_at_1024() {
        // The largest of §7's resolutions, and the angle furthest from a whole degree (0.3° from 35°, 0.7° from 34°): the
        // fraction of a degree left over drifts furthest across it.
        check_angles(1024, true, 0, &[34.7], 2);
    }

    negative_control!(
        embed_hybrid_rotation_angles_at_1024,
        "the plain reader (§4's searches alone) does not recover 34.7° at 1024²",
        expected = "not recovered",
        {
            let (image, payload) = hybrid_image(1024, 1024, true, Redundancy::K25, 2);
            recovered_hybrid(
                &render::embed::reader::read(&rotate(&image, 34.7, 0)),
                &payload,
                "plain reader",
            );
        }
    );

    /// A non-square image: the rotated canvas's two sides differ, so a reader that confuses them misplaces every block.
    #[test]
    fn embed_hybrid_rotation_angles_non_square() {
        let (image, payload) = hybrid_image(420, 250, true, Redundancy::K25, 3);
        for &deg in &ANGLES {
            recovered_hybrid(
                &hybrid::read(&rotate(&image, deg, 3)),
                &payload,
                &format!("420 × 250 rotated {deg}°"),
            );
        }
    }

    negative_control!(
        embed_hybrid_rotation_angles_non_square,
        "a non-square image with its records wiped is not recovered",
        expected = "not recovered",
        {
            let (mut image, payload) = hybrid_image(420, 250, true, Redundancy::K25, 3);
            for b in image.pixels_mut() {
                *b &= !1;
            }
            recovered_hybrid(&hybrid::read(&rotate(&image, 34.0, 3)), &payload, "wiped");
        }
    );

    /// An image exactly one `k = 25` tile in size, 165², holds one record and no slack: every block of the record must be
    /// read where the writer put it. Upright with uniform noise inside §5's `k = 25` figure (10 % < 15 %), the single pixel
    /// §4's decimation reads is not enough and only the vote over each block recovers it; rotated by §7's angles it
    /// recovers too.
    #[test]
    fn embed_hybrid_rotation_one_tile_no_slack() {
        let size = RGB_SIDE * Redundancy::K25.block();
        assert_eq!(size, 165, "§2 by hand: 33 slots of 5 px");
        let (image, payload) = hybrid_image(size, size, false, Redundancy::K25, 4);
        let mut noisy = image.clone();
        noise(&mut noisy, 0.10, 40);
        recovered_hybrid(&hybrid::read(&noisy), &payload, "165² upright, 10 % noise");
        for &deg in &ANGLES {
            recovered_hybrid(
                &hybrid::read(&rotate(&image, deg, 0)),
                &payload,
                &format!("165² rotated {deg}°"),
            );
        }
    }

    negative_control!(
        embed_hybrid_rotation_one_tile_no_slack,
        "a 164² image holds no k = 25 tile, so nothing is embedded or recovered",
        expected = "not recovered",
        {
            let payload = bytes(CONFIG, 4);
            let mut image = canvas(164, 164, false, 4);
            assert!(hybrid::embed(&mut image, &payload, Tier::Physics, Redundancy::K25).is_err());
            recovered_hybrid(&hybrid::read(&image), &payload, "164²");
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the tiled variant stays the default, and it is the hybrid that rotation needs (§5).

    /// §5: nearest rotation leaves bit errors that whole-record repetition cannot absorb. A tiled image, rotated, is not
    /// recovered as a payload by any reader, and is never reported recovered with a wrong payload.
    #[test]
    fn embed_hybrid_rotation_tiled_does_not_survive_rotation() {
        let payload = bytes(CONFIG, 5);
        let mut image = canvas(256, 256, true, 5);
        let placed =
            writer::embed(&mut image, &payload, Tier::Physics).expect("the payload embeds");
        assert_eq!(placed.rgb, 49, "§7: 49 tiles at 256²");
        let outcome = hybrid::read(&rotate(&image, 7.0, 0));
        assert!(
            !matches!(outcome, Outcome::Recovered(_)),
            "a tiled image rotated 7° was recovered: {outcome:?}"
        );
    }

    negative_control!(
        embed_hybrid_rotation_tiled_does_not_survive_rotation,
        "an unrotated tiled image is recovered",
        expected = "was recovered",
        {
            let payload = bytes(CONFIG, 5);
            let mut image = canvas(256, 256, true, 5);
            writer::embed(&mut image, &payload, Tier::Physics).expect("the payload embeds");
            let outcome = hybrid::read(&rotate(&image, 0.0, 0));
            assert!(
                !matches!(outcome, Outcome::Recovered(_)),
                "a tiled image rotated 0° was recovered: {outcome:?}"
            );
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the hybrid is redundancy *plus tiling* (§5's table: ✓ on localised damage as well as noise).

    /// `image` cropped to the `width` × `height` window at `(x0, y0)`.
    fn crop(image: &Image, x0: u32, y0: u32, width: u32, height: u32) -> Image {
        let ch = if image.has_alpha() { 4 } else { 3 };
        let mut out = Vec::with_capacity((width * height) as usize * ch);
        for y in y0..y0 + height {
            let at = (y * image.width() + x0) as usize * ch;
            out.extend_from_slice(&image.pixels()[at..at + width as usize * ch]);
        }
        Image::new(width, height, image.has_alpha(), out)
    }

    /// §5: tiling keeps the hybrid alive under localised damage. At 512² and `k = 25` the grid holds ⌊512 / 165⌋² = 9
    /// tiles; with the top half overwritten (§7's "top 50% overwritten") and the image cropped at §7's arbitrary 37 px
    /// offset, then rotated by §7's angles, the surviving tiles still give the payload.
    #[test]
    fn embed_hybrid_rotation_survives_localised_damage_then_rotation() {
        let (mut image, payload) = hybrid_image(512, 512, true, Redundancy::K25, 6);
        let half = image.pixels().len() / 2;
        let fresh = bytes(half, 66);
        image.pixels_mut()[..half].copy_from_slice(&fresh);
        let damaged = crop(&image, 37, 37, 512 - 37, 512 - 37);
        for deg in [7.3, 34.7] {
            recovered_hybrid(
                &hybrid::read(&rotate(&damaged, deg, 2)),
                &payload,
                &format!("damaged, rotated {deg}°"),
            );
        }
    }

    negative_control!(
        embed_hybrid_rotation_survives_localised_damage_then_rotation,
        "overwriting the whole image leaves nothing to recover",
        expected = "not recovered",
        {
            let (mut image, payload) = hybrid_image(512, 512, true, Redundancy::K25, 6);
            let all = image.pixels().len();
            image.pixels_mut().copy_from_slice(&bytes(all, 66));
            recovered_hybrid(
                &hybrid::read(&rotate(&image, 7.3, 2)),
                &payload,
                "overwritten",
            );
        }
    );
}
