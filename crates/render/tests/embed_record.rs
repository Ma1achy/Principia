//! The embedded record and its tile geometry (`principia_dd_image_embedding.md` §2, §3, §7): REQ-TOOL-060,
//! REQ-TOOL-062, REQ-TOOL-110, REQ-TOOL-118, and the magic's and version's checks for REQ-TOOL-109. Each test
//! registers its negative control (R-176).

use render::embed::record::{
    bit_slot, crc32, decode, encode, placed_records, read_tile, record_bit, record_bits,
    record_len, tile_grid, tile_origin, tile_side, write_tile, Discard, Flags, Record, Slot,
    Variant, ALPHA_BITS_PER_PIXEL, CRC_LEN, HEADER_FIELDS, HEADER_LEN, MAGIC, RGB_BITS_PER_PIXEL,
    VERSION,
};
use render::embed::tiers::Tier;
use validation::negative_control;

/// §7's measured config-only payload, deflated.
const CONFIG_PAYLOAD: usize = 382;
/// §7's measured full `frag.glsl`, deflated.
const SHADER_PAYLOAD: usize = 2_969;
/// The PNG file signature.
const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// A record with a payload of `len` bytes that are not all alike.
fn record_with(len: usize) -> Record {
    Record {
        flags: Flags {
            variant: Variant::Tiled,
            tiers: Tier::Physics,
        },
        n_records: 9,
        payload: (0..len).map(|i| (i * 37 + 11) as u8).collect(),
    }
}

fn encoded(record: &Record) -> Vec<u8> {
    encode(record).expect("the record encodes")
}

/// The content `decode` finds in `bytes`, or why it discards them.
fn decoded_record(bytes: &[u8]) -> Result<Record, Discard> {
    decode(bytes).map(|d| d.record)
}

// --- Layout (§2) ---------------------------------------------------------------------------------------------------

/// The header's fields, in wire order and with their widths, are §2's, and the header is 16 bytes.
fn check_layout(fields: &[(&str, usize)], header_len: usize) {
    let section_2 = [
        ("magic", 4),
        ("version", 1),
        ("flags", 1),
        ("payload_len", 4),
        ("n_records", 2),
    ];
    assert_eq!(fields, section_2, "the header's fields are not §2's");
    assert_eq!(header_len, 16, "the header is not §2's 16 bytes");
}

#[test]
fn embed_record_layout_is_section_2() {
    check_layout(HEADER_FIELDS, HEADER_LEN);
}

negative_control!(
    embed_record_layout_is_section_2,
    "fields out of §2's order must fail the layout check",
    expected = "the header's fields are not §2's",
    check_layout(
        &[
            ("magic", 4),
            ("flags", 1),
            ("version", 1),
            ("payload_len", 4),
            ("n_records", 2)
        ],
        16
    )
);

/// `bytes` is the encoding of `record`, laid out byte for byte as §2 defines: big-endian integers, PNG's CRC.
fn check_wire_bytes(record: &Record, bytes: &[u8]) {
    let n = record.payload.len();
    let mut expected = MAGIC.to_vec();
    expected.push(VERSION);
    expected.push(record.flags.to_byte());
    expected.extend_from_slice(&[(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8]);
    expected.extend_from_slice(&[(record.n_records >> 8) as u8, record.n_records as u8]);
    let header_crc = crc32(&expected);
    expected.extend_from_slice(&header_crc.to_be_bytes());
    expected.extend_from_slice(&record.payload);
    expected.extend_from_slice(&crc32(&record.payload).to_be_bytes());
    assert_eq!(bytes, expected, "the record's bytes are not §2's layout");
}

#[test]
fn embed_record_wire_bytes_are_big_endian() {
    let mut record = record_with(0x0102);
    record.n_records = 0x0A0B;
    record.flags = Flags {
        variant: Variant::Hybrid,
        tiers: Tier::Source,
    };
    let bytes = encoded(&record);
    check_wire_bytes(&record, &bytes);
    assert_eq!(&bytes[6..12], &[0x00, 0x00, 0x01, 0x02, 0x0A, 0x0B]);
}

negative_control!(
    embed_record_wire_bytes_are_big_endian,
    "a little-endian payload_len must fail the layout check",
    expected = "the record's bytes are not §2's layout",
    {
        let record = record_with(0x0102);
        let mut bytes = encoded(&record);
        bytes.swap(8, 9);
        check_wire_bytes(&record, &bytes)
    }
);

/// `crc32` is PNG's CRC-32: the check value of `123456789` is `0xCBF43926` (§2).
fn check_crc(crc: fn(&[u8]) -> u32) {
    assert_eq!(
        crc(b"123456789"),
        0xCBF4_3926,
        "the CRC is not PNG's CRC-32"
    );
}

#[test]
fn embed_record_crc_is_png_crc32() {
    check_crc(crc32);
}

negative_control!(
    embed_record_crc_is_png_crc32,
    "a CRC without the final XOR must fail the check value",
    expected = "the CRC is not PNG's CRC-32",
    check_crc(|bytes| !crc32(bytes))
);

// --- Trusted or discarded whole (REQ-TOOL-060) ---------------------------------------------------------------------

/// Each of `records` decodes to `expected`, except the one at `corrupt`, which is discarded.
fn check_only_corrupt_discarded(
    records: &[Vec<u8>],
    corrupt: usize,
    expected: &Record,
    what: &str,
) {
    for (k, bytes) in records.iter().enumerate() {
        let decoded = decoded_record(bytes);
        if k == corrupt {
            assert!(
                decoded.is_err(),
                "record {k} was not discarded after {what}"
            );
        } else {
            assert_eq!(
                decoded.as_ref(),
                Ok(expected),
                "intact record {k} did not decode after {what}"
            );
        }
    }
}

/// For every byte of a record and every nonzero XOR of it, the corrupted copy among nine is discarded whole and the
/// other eight decode.
#[test]
fn embed_record_crc_one_corrupt_byte_discards_only_its_record() {
    let record = record_with(CONFIG_PAYLOAD);
    let intact = encoded(&record);
    assert_eq!(intact.len(), record_len(CONFIG_PAYLOAD));
    let copies = 9;
    for at in 0..intact.len() {
        for xor in 1..=255u8 {
            let corrupt = at % copies;
            let mut records = vec![intact.clone(); copies];
            records[corrupt][at] ^= xor;
            check_only_corrupt_discarded(
                &records,
                corrupt,
                &record,
                &format!("byte {at} ^ {xor:#04x}"),
            );
        }
    }
}

negative_control!(
    embed_record_crc_one_corrupt_byte_discards_only_its_record,
    "an uncorrupted record named as the corrupt one must fail the discard check",
    expected = "was not discarded",
    {
        let record = record_with(CONFIG_PAYLOAD);
        let records = vec![encoded(&record); 9];
        check_only_corrupt_discarded(&records, 4, &record, "no corruption")
    }
);

/// `decode` reports `reason` for `bytes`.
fn check_discarded_for(bytes: &[u8], reason: Discard) {
    assert_eq!(
        decode(bytes).err(),
        Some(reason),
        "the record was not discarded for {reason:?}"
    );
}

/// Each way §2 names of failing is reported as itself.
#[test]
fn embed_record_crc_discard_reasons() {
    let intact = encoded(&record_with(CONFIG_PAYLOAD));
    check_discarded_for(&intact[..HEADER_LEN - 1], Discard::Truncated);
    check_discarded_for(&intact[..intact.len() - 1], Discard::Truncated);
    let mut magic = intact.clone();
    magic[0] ^= 1;
    check_discarded_for(&magic, Discard::Magic);
    // A header alone is long enough for the header's own checks, so its magic, not its length, is what fails.
    check_discarded_for(&magic[..HEADER_LEN], Discard::Magic);
    let mut header = intact.clone();
    header[10] ^= 1;
    check_discarded_for(&header, Discard::HeaderCrc);
    let mut payload = intact.clone();
    payload[HEADER_LEN] ^= 1;
    check_discarded_for(&payload, Discard::PayloadCrc);
    let mut tail = intact.clone();
    tail[intact.len() - 1] ^= 1;
    check_discarded_for(&tail, Discard::PayloadCrc);
}

negative_control!(
    embed_record_crc_discard_reasons,
    "an intact record must fail the discard check",
    expected = "the record was not discarded for PayloadCrc",
    check_discarded_for(&encoded(&record_with(CONFIG_PAYLOAD)), Discard::PayloadCrc)
);

/// A record with flags byte `flags`, its header CRC recomputed so only the flags can fail.
fn with_flags_byte(flags: u8) -> Vec<u8> {
    let mut bytes = encoded(&record_with(16));
    bytes[5] = flags;
    let crc = crc32(&bytes[..HEADER_LEN - CRC_LEN]);
    bytes[HEADER_LEN - CRC_LEN..HEADER_LEN].copy_from_slice(&crc.to_be_bytes());
    bytes
}

/// Each of the 256 flags bytes decodes exactly when it is a defined combination (§2, "Flag bits"): variant 0–2 in
/// bits 0–1, every tier up to one in bits 2–4, bits 5–7 clear.
fn check_flags(defined: fn(u8) -> bool) {
    for byte in 0..=255u8 {
        let decoded = decode(&with_flags_byte(byte));
        if defined(byte) {
            let flags = decoded
                .unwrap_or_else(|d| panic!("defined flags {byte:#04x} were discarded: {d:?}"))
                .record
                .flags;
            assert_eq!(
                flags.to_byte(),
                byte,
                "flags {byte:#04x} did not round-trip"
            );
        } else {
            assert_eq!(
                decoded.err(),
                Some(Discard::Flags),
                "undefined flags {byte:#04x} were not discarded"
            );
        }
    }
}

#[test]
fn embed_record_flags_only_defined_bits_decode() {
    check_flags(|byte| byte & 0b11 != 0b11 && matches!(byte >> 2, 0b000 | 0b010 | 0b110 | 0b111));
    assert_eq!(
        Flags::from_byte(0b1_1110),
        Some(Flags {
            variant: Variant::Hybrid,
            tiers: Tier::Source
        })
    );
    assert_eq!(
        Flags::from_byte(0b001),
        Some(Flags {
            variant: Variant::Redundant,
            tiers: Tier::Physics
        })
    );
}

negative_control!(
    embed_record_flags_only_defined_bits_decode,
    "treating source without colour as defined must fail the flags check",
    expected = "defined flags 0x04 were discarded",
    check_flags(|byte| byte & 0b11 != 0b11 && matches!(byte >> 2, 0b000..=0b010 | 0b110 | 0b111))
);

/// `bytes`, with anything after it, decodes to `expected`.
fn check_decodes_to(bytes: &[u8], expected: &Record) {
    let mut padded = bytes.to_vec();
    padded.extend_from_slice(&[0xA5; 7]);
    assert_eq!(
        decoded_record(&padded).as_ref(),
        Ok(expected),
        "the record did not decode to what was encoded"
    );
}

#[test]
fn embed_record_round_trip_ignores_trailing_bytes() {
    for len in [0, 1, CONFIG_PAYLOAD, CONFIG_PAYLOAD + SHADER_PAYLOAD] {
        let record = record_with(len);
        check_decodes_to(&encoded(&record), &record);
    }
}

negative_control!(
    embed_record_round_trip_ignores_trailing_bytes,
    "another record's bytes must fail the round trip",
    expected = "did not decode to what was encoded",
    check_decodes_to(&encoded(&record_with(5)), &record_with(6))
);

// --- The magic and the version, against the PNG signature ----

/// `magic` meets §2's proposal checks: none of the PNG signature's 4-byte windows, not a chunk type or ASCII (first
/// byte above 0x7F), 16 of 32 bits set, and different from its own bit reversal.
fn check_magic(magic: [u8; 4]) {
    for window in PNG_SIGNATURE.windows(4) {
        assert_ne!(
            magic.as_slice(),
            window,
            "the magic collides with the PNG signature"
        );
    }
    assert!(
        magic[0] > 0x7F,
        "the magic could be a PNG chunk type or ASCII text"
    );
    let word = u32::from_be_bytes(magic);
    assert_eq!(word.count_ones(), 16, "the magic is not balanced");
    assert_ne!(
        word.reverse_bits(),
        word,
        "the magic reads the same back to front"
    );
}

#[test]
fn embed_record_magic_is_not_png() {
    check_magic(MAGIC);
}

negative_control!(
    embed_record_magic_is_not_png,
    "the PNG signature's first four bytes must fail the magic check",
    expected = "collides with the PNG signature",
    check_magic([0x89, 0x50, 0x4E, 0x47])
);

/// A newly embedded record's header carries [`VERSION`] in byte 4, and the reader reports it.
fn check_new_version(bytes: &[u8]) {
    assert_eq!(
        bytes[4], VERSION,
        "a new record's version is not the current"
    );
    let decoded = decode(bytes).expect("a new record decodes");
    assert_eq!(
        decoded.version, VERSION,
        "the reader reports another version"
    );
}

#[test]
fn embed_record_version_is_current() {
    let bytes = encoded(&record_with(CONFIG_PAYLOAD));
    check_new_version(&bytes);
}

negative_control!(
    embed_record_version_is_current,
    "a record written at another version must fail the version check",
    expected = "a new record's version is not the current",
    {
        let mut bytes = encoded(&record_with(CONFIG_PAYLOAD));
        bytes[4] = VERSION - 1;
        check_new_version(&bytes)
    }
);

/// An intact record of `version`, its header CRC recomputed, is discarded for its version unless it is [`VERSION`].
fn check_version_discard(version: u8) {
    let mut bytes = encoded(&record_with(CONFIG_PAYLOAD));
    bytes[4] = version;
    let crc = crc32(&bytes[..HEADER_LEN - CRC_LEN]);
    bytes[HEADER_LEN - CRC_LEN..HEADER_LEN].copy_from_slice(&crc.to_be_bytes());
    check_discarded_for(&bytes, Discard::Version);
}

#[test]
fn embed_record_other_version_is_discarded() {
    for version in [0, 1, 2, 3, VERSION + 1, 255] {
        check_version_discard(version);
    }
}

negative_control!(
    embed_record_other_version_is_discarded,
    "the current version must fail the version discard check",
    expected = "the record was not discarded for Version",
    check_version_discard(VERSION)
);

// --- Tile side and grid (REQ-TOOL-062, §3, §7) ---------------------------------------------------------------------

/// A record carrying a `payload_len`-byte payload has an RGB tile side of `expected`, and that is
/// `ceil(sqrt(ceil(record_bits / 3)))` computed apart from `tile_side`.
fn check_tile_side(payload_len: usize, expected: u32) {
    let bits = record_bits(payload_len);
    let side = tile_side(bits, RGB_BITS_PER_PIXEL);
    let pixels = bits.div_ceil(3);
    let by_formula = (1u64..).find(|s| s * s >= pixels).expect("a side exists");
    assert_eq!(
        u64::from(side),
        by_formula,
        "the tile side is not ceil(sqrt(ceil(record_bits / 3)))"
    );
    assert_eq!(
        side, expected,
        "the tile side for a {payload_len} B payload is not {expected}"
    );
}

/// §7's measured 382 B payload makes a 402 B, 3216-bit record: 1072 pixels, side 33.
#[test]
fn embed_tile_side_measured_382_b_record() {
    assert_eq!(record_bits(CONFIG_PAYLOAD), 3216);
    check_tile_side(CONFIG_PAYLOAD, 33);
}

negative_control!(
    embed_tile_side_measured_382_b_record,
    "a side of 32, the 382 B record without its 20 B of header and CRC, must fail the check",
    expected = "is not 32",
    check_tile_side(CONFIG_PAYLOAD, 32)
);

/// The RGB grid at each of §7's resolutions holds `counts` tiles of a record carrying `payload_len` bytes.
fn check_tile_counts(payload_len: usize, counts: &[(u32, u32)]) {
    let side = tile_side(record_bits(payload_len), RGB_BITS_PER_PIXEL);
    for &(resolution, count) in counts {
        let (cols, rows) = tile_grid(resolution, resolution, side);
        assert_eq!(
            cols * rows,
            count,
            "{resolution}² holds {} tiles, not §7's {count}",
            cols * rows
        );
    }
}

/// §7's table: config only at 64² to 1024², and config + full shader.
#[test]
fn embed_tile_side_reproduces_section_7_table() {
    let resolutions = [64, 128, 256, 512, 1024];
    let config_only = [1, 9, 49, 225, 961];
    let with_shader = [0, 1, 4, 25, 100];
    check_tile_counts(
        CONFIG_PAYLOAD,
        &resolutions.into_iter().zip(config_only).collect::<Vec<_>>(),
    );
    check_tile_counts(
        CONFIG_PAYLOAD + SHADER_PAYLOAD,
        &resolutions.into_iter().zip(with_shader).collect::<Vec<_>>(),
    );
    assert_eq!(
        tile_side(
            record_bits(CONFIG_PAYLOAD + SHADER_PAYLOAD),
            RGB_BITS_PER_PIXEL
        ),
        95
    );
}

negative_control!(
    embed_tile_side_reproduces_section_7_table,
    "1024 tiles at 1024², a side of 32, must fail the table check",
    expected = "not §7's 1024",
    check_tile_counts(CONFIG_PAYLOAD, &[(1024, 1024)])
);

/// The tile side of `bits` bits at `bpp` bits per pixel is `expected`.
fn check_tile_side_value(bits: u64, bpp: u32, expected: u32) {
    let side = tile_side(bits, bpp);
    assert_eq!(
        side, expected,
        "the side of {bits} bits at {bpp} per pixel is {side}, not {expected}"
    );
}

/// The alpha plane's side is `ceil(sqrt(record_bits))`, a perfect square is its own side, and the grid's tiles sit at
/// multiples of the side from the top-left pixel (§2, "Tile side and the grid").
#[test]
fn embed_tile_side_alpha_and_grid_origin() {
    check_tile_side_value(record_bits(CONFIG_PAYLOAD), ALPHA_BITS_PER_PIXEL, 57);
    check_tile_side_value(9, 1, 3);
    check_tile_side_value(10, 1, 4);
    check_tile_side_value(27, 3, 3);
    check_tile_side_value(28, 3, 4);
    assert_eq!(tile_grid(130, 70, 33), (3, 2));
    assert_eq!(tile_origin(2, 1, 33), (66, 33));
}

negative_control!(
    embed_tile_side_alpha_and_grid_origin,
    "a side rounded down must fail the side check",
    expected = "is 4, not 3",
    check_tile_side_value(10, 1, 3)
);

// --- Bit order within a tile (§2) ----------------------------------------------------------------------------------

/// In `lows` (a tile's low bits, `(y × side + x) × bpp + channel`), bit `i` of `record` sits at pixel
/// `p = ⌊i / bpp⌋`, column `p mod side`, row `⌊p / side⌋`, channel `i mod bpp`, each byte MSB first; and
/// `bit_slot` gives that place.
fn check_bit_order(record: &[u8], lows: &[u8], side: u32, bpp: u32) {
    for i in 0..8 * record.len() as u64 {
        let bit = (record[(i / 8) as usize] >> (7 - i % 8)) & 1;
        let pixel = i / u64::from(bpp);
        let (x, y, channel) = (
            pixel % u64::from(side),
            pixel / u64::from(side),
            i % u64::from(bpp),
        );
        let at = ((y * u64::from(side) + x) * u64::from(bpp) + channel) as usize;
        assert_eq!(
            lows[at], bit,
            "bit {i} is not at column {x}, row {y}, channel {channel}"
        );
        let slot = bit_slot(i, side, bpp);
        assert_eq!(
            slot,
            Slot {
                x: x as u32,
                y: y as u32,
                channel: channel as u32
            },
            "bit_slot places bit {i} elsewhere"
        );
        assert_eq!(
            record_bit(record, i),
            bit == 1,
            "record_bit {i} is not MSB first"
        );
    }
}

#[test]
fn embed_tile_bit_order_rgb_and_alpha() {
    let bytes = encoded(&record_with(CONFIG_PAYLOAD));
    for bpp in [RGB_BITS_PER_PIXEL, ALPHA_BITS_PER_PIXEL] {
        let side = tile_side(record_bits(CONFIG_PAYLOAD), bpp);
        let mut lows = vec![0u8; (side * side * bpp) as usize];
        write_tile(&bytes, side, bpp, &mut lows);
        check_bit_order(&bytes, &lows, side, bpp);
    }
}

negative_control!(
    embed_tile_bit_order_rgb_and_alpha,
    "a tile written least significant bit first must fail the bit-order check",
    expected = "is not at column",
    {
        let bytes = encoded(&record_with(CONFIG_PAYLOAD));
        let side = tile_side(record_bits(CONFIG_PAYLOAD), RGB_BITS_PER_PIXEL);
        let reversed: Vec<u8> = bytes.iter().map(|b| b.reverse_bits()).collect();
        let mut lows = vec![0u8; (side * side * RGB_BITS_PER_PIXEL) as usize];
        write_tile(&reversed, side, RGB_BITS_PER_PIXEL, &mut lows);
        check_bit_order(&bytes, &lows, side, RGB_BITS_PER_PIXEL)
    }
);

/// A tile written by `write` over `fill` and read back decodes to `record`, and its slots after the record keep
/// `fill`.
fn check_tile_round_trip(
    record: &Record,
    bpp: u32,
    fill: u8,
    write: fn(&[u8], u32, u32, &mut [u8]),
) {
    let bytes = encoded(record);
    let side = tile_side(record_bits(record.payload.len()), bpp);
    let mut lows = vec![fill; (side * side * bpp) as usize];
    write(&bytes, side, bpp, &mut lows);
    assert!(
        lows[8 * bytes.len()..].iter().all(|&low| low == fill),
        "the slots after the record were written"
    );
    assert_eq!(
        decoded_record(&read_tile(&lows, side, bpp)).as_ref(),
        Ok(record),
        "the tile did not read back as its record"
    );
}

#[test]
fn embed_tile_round_trip_keeps_spare_slots() {
    for bpp in [RGB_BITS_PER_PIXEL, ALPHA_BITS_PER_PIXEL] {
        for fill in [0, 1] {
            check_tile_round_trip(&record_with(CONFIG_PAYLOAD), bpp, fill, write_tile);
        }
    }
}

negative_control!(
    embed_tile_round_trip_keeps_spare_slots,
    "a writer that clears the spare slots must fail the round-trip check",
    expected = "the slots after the record were written",
    check_tile_round_trip(
        &record_with(CONFIG_PAYLOAD),
        RGB_BITS_PER_PIXEL,
        1,
        |bytes, side, bpp, lows| {
            lows.fill(0);
            write_tile(bytes, side, bpp, lows);
        }
    )
);

// --- n_records counts the RGB plane (§2, "`n_records`"; §4, §7) ----------------------------------------------------

/// One plane of a `width` × `height` image's low bits, `bpp` per pixel, laid out `(y × width + x) × bpp + channel`.
struct Plane {
    width: u32,
    height: u32,
    bpp: u32,
    lows: Vec<u8>,
}

impl Plane {
    fn new(width: u32, height: u32, bpp: u32, fill: u8) -> Self {
        Plane {
            width,
            height,
            bpp,
            lows: vec![fill; (width * height * bpp) as usize],
        }
    }

    fn at(&self, x: u32, y: u32, channel: u32) -> usize {
        ((y * self.width + x) * self.bpp + channel) as usize
    }

    /// The tiles of this plane's grid for a record of `payload_len` payload bytes: its side and each tile's origin.
    fn tiles(&self, payload_len: usize) -> (u32, Vec<(u32, u32)>) {
        let side = tile_side(record_bits(payload_len), self.bpp);
        let (cols, rows) = tile_grid(self.width, self.height, side);
        let origins = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| tile_origin(c, r, side)))
            .collect();
        (side, origins)
    }

    /// Writes `bytes`, a record of `payload_len` payload bytes, into every tile of the grid.
    fn write_every_tile(&mut self, bytes: &[u8], payload_len: usize) {
        let (side, origins) = self.tiles(payload_len);
        for (ox, oy) in origins {
            let mut tile = self.tile_lows(ox, oy, side);
            write_tile(bytes, side, self.bpp, &mut tile);
            for y in 0..side {
                for x in 0..side {
                    for ch in 0..self.bpp {
                        let i = self.at(ox + x, oy + y, ch);
                        self.lows[i] = tile[((y * side + x) * self.bpp + ch) as usize];
                    }
                }
            }
        }
    }

    fn tile_lows(&self, ox: u32, oy: u32, side: u32) -> Vec<u8> {
        let mut tile = Vec::with_capacity((side * side * self.bpp) as usize);
        for y in 0..side {
            for x in 0..side {
                for ch in 0..self.bpp {
                    tile.push(self.lows[self.at(ox + x, oy + y, ch)]);
                }
            }
        }
        tile
    }

    /// The intact records read from every tile of the grid for a record of `payload_len` payload bytes.
    fn recovered(&self, payload_len: usize) -> Vec<Record> {
        let (side, origins) = self.tiles(payload_len);
        origins
            .into_iter()
            .filter_map(|(ox, oy)| {
                decoded_record(&read_tile(&self.tile_lows(ox, oy, side), side, self.bpp)).ok()
            })
            .collect()
    }
}

/// A writer's count of records placed: `placed_records`, or a stand-in for a control.
type Placed = fn(u32, u32, usize) -> u16;

/// Embeds a config-sized record in every tile of both planes of a `size`² image, with `n_records` from `placed`;
/// strips alpha (every alpha low bit set, as an opaque 255 is) when `strip_alpha`; then reads the RGB plane and checks
/// the report `recovered/n_records` is `expected`, and that the alpha plane's records, when present, are counted apart.
fn check_report(size: u32, strip_alpha: bool, placed: Placed, expected: (usize, u16)) {
    let payload_len = CONFIG_PAYLOAD;
    let mut record = record_with(payload_len);
    record.n_records = placed(size, size, payload_len);
    let bytes = encoded(&record);
    let mut rgb = Plane::new(size, size, RGB_BITS_PER_PIXEL, 0);
    let mut alpha = Plane::new(size, size, ALPHA_BITS_PER_PIXEL, 1);
    rgb.write_every_tile(&bytes, payload_len);
    alpha.write_every_tile(&bytes, payload_len);
    if strip_alpha {
        alpha.lows.fill(1);
    }
    let found = rgb.recovered(payload_len);
    let n_records = found.first().map_or(0, |r| r.n_records);
    assert_eq!(
        (found.len(), n_records),
        expected,
        "a {size}² image (alpha stripped: {strip_alpha}) reports {}/{n_records}, not {}/{}",
        found.len(),
        expected.0,
        expected.1
    );
    let alpha_found = alpha.recovered(payload_len).len();
    let alpha_grid = alpha.tiles(payload_len).1.len();
    assert_eq!(
        alpha_found,
        if strip_alpha { 0 } else { alpha_grid },
        "the alpha plane's records are not a separate layer"
    );
}

/// A pristine 128² image reports §4's `tiles: 9/9`, and a 512² image with its alpha stripped reports §7's 225/225:
/// `n_records` counts the RGB plane, not both (§2, "`n_records`").
#[test]
fn embed_record_n_records_counts_rgb_plane() {
    check_report(128, false, placed_records, (9, 9));
    check_report(512, true, placed_records, (225, 225));
    assert_eq!(placed_records(64, 64, SHADER_PAYLOAD), 0);
    assert_eq!(placed_records(1024, 1024, CONFIG_PAYLOAD), 961);
}

/// A writer that counts both planes' tiles in `n_records`; only its control uses it.
#[cfg(feature = "controls")]
fn placed_over_both_planes(width: u32, height: u32, payload_len: usize) -> u16 {
    let bits = record_bits(payload_len);
    let count = |bpp| {
        let (c, r) = tile_grid(width, height, tile_side(bits, bpp));
        c * r
    };
    (count(RGB_BITS_PER_PIXEL) + count(ALPHA_BITS_PER_PIXEL)) as u16
}

negative_control!(
    embed_record_n_records_counts_rgb_plane,
    "n_records counted over both planes must fail §4's 9/9",
    expected = "reports 9/13, not 9/9",
    check_report(128, false, placed_over_both_planes, (9, 9))
);

mod record_fields {
    use render::embed::record::{
        decode, encode, read_tile, record_bits, tile_grid, tile_origin, tile_side, write_tile,
        Discard, Flags, Record, Variant,
    };
    use render::embed::tiers::Tier;
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // §2's values, transcribed from the doc.

    /// §2, "Magic and version": the proposed magic.
    const DOC_MAGIC: [u8; 4] = [0x8F, 0x50, 0x72, 0x6E];
    /// §2: the version byte, 4.
    const DOC_VERSION: u8 = 4;
    /// §2: the PNG signature.
    const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

    /// §2, "The CRC is PNG's": reflected polynomial 0xEDB88320, init and final XOR 0xFFFFFFFF, bit by bit.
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

    /// §2's record by hand: `magic ‖ version ‖ flags ‖ payload_len(u32 BE) ‖ n_records(u16 BE) ‖ crc32(bytes 0–11) ‖
    /// payload ‖ crc32(payload)`.
    fn by_hand(magic: [u8; 4], version: u8, flags: u8, n_records: u16, payload: &[u8]) -> Vec<u8> {
        let mut v = magic.to_vec();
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

    /// A payload of `len` bytes with no structure a lucky CRC could hide behind.
    fn payload(len: usize, seed: u32) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(12_345);
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 11) as u8
            })
            .collect()
    }

    fn rec(variant: Variant, tiers: Tier, n_records: u16, payload: Vec<u8>) -> Record {
        Record {
            flags: Flags { variant, tiers },
            n_records,
            payload,
        }
    }

    /// §2's flag byte: the variant in bits 0–1 (tiled 0, redundant 1, hybrid 2), then `source` bit 2, `colour` bit 3 and
    /// `view` bit 4, each set with every tier before it.
    fn doc_flags(variant: Variant, tiers: Tier) -> u8 {
        let v = match variant {
            Variant::Tiled => 0,
            Variant::Redundant => 1,
            Variant::Hybrid => 2,
        };
        v | match tiers {
            Tier::Physics => 0,
            Tier::Colour => 0b0_1000,
            Tier::View => 0b1_1000,
            Tier::Source => 0b1_1100,
        }
    }

    // ---------------------------------------------------------------------------------------------------------------
    // A newly embedded record carries the one version, and a record of any other version is discarded as such.

    fn check_new_version(bytes: &[u8]) {
        assert!(bytes.len() > 4, "record shorter than its version byte");
        assert_eq!(
            bytes[4], DOC_VERSION,
            "new record's version byte is not §2's proposed value"
        );
        let d = decode(bytes).expect("a fresh record decodes");
        assert_eq!(
            d.version, bytes[4],
            "decode reports a version other than byte 4"
        );
    }

    #[test]
    fn embed_record_version_new_record_is_current() {
        for (i, len) in [0usize, 1, 382, 2969].into_iter().enumerate() {
            let bytes = encode(&rec(
                Variant::Tiled,
                Tier::Physics,
                9,
                payload(len, i as u32),
            ))
            .unwrap();
            check_new_version(&bytes);
        }
    }

    negative_control!(
        embed_record_version_new_record_is_current,
        "a record written at another version must fail the check",
        expected = "not §2's proposed value",
        check_new_version(&by_hand(DOC_MAGIC, DOC_VERSION - 1, 0, 1, b"x"))
    );

    /// An intact record (header CRC valid) of version `v` is discarded for its version when `v` is not the current one.
    fn check_version_refused(v: u8) {
        let got = decode(&by_hand(DOC_MAGIC, v, 0, 1, &payload(40, 7))).err();
        assert_eq!(
            got,
            Some(Discard::Version),
            "version {v} was not discarded for its version: {got:?}"
        );
    }

    #[test]
    fn embed_record_version_other_version_is_discarded() {
        for v in [0u8, 1, 2, 3, 5, 0x7F, 0xFF] {
            check_version_refused(v);
        }
    }

    negative_control!(
        embed_record_version_other_version_is_discarded,
        "the current version must fail the refusal check",
        expected = "was not discarded for its version",
        check_version_refused(DOC_VERSION)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the record is §2's bytes exactly.

    fn check_wire(record: &Record, expected: &[u8]) {
        let got = encode(record).expect("encodes");
        assert_eq!(
            got, expected,
            "encoded record differs from §2's bytes by hand"
        );
    }

    #[test]
    fn embed_record_crc_bytes_are_section_2_by_hand() {
        assert_eq!(own_crc(b"123456789"), 0xCBF4_3926, "own CRC is not PNG's");
        let cases = [
            (Variant::Tiled, Tier::Physics, 1u16, 0usize),
            (Variant::Tiled, Tier::Physics, 961, 382),
            (Variant::Redundant, Tier::Source, 0x0102, 0x0304),
            (Variant::Hybrid, Tier::Physics, u16::MAX, 2969),
            (Variant::Hybrid, Tier::Source, 0xA55A, 70_000),
        ];
        for (i, (variant, tiers, n, len)) in cases.into_iter().enumerate() {
            let p = payload(len, i as u32 + 1);
            let expected = by_hand(DOC_MAGIC, DOC_VERSION, doc_flags(variant, tiers), n, &p);
            assert_eq!(expected.len(), 16 + len + 4);
            check_wire(&rec(variant, tiers, n, p), &expected);
        }
    }

    negative_control!(
        embed_record_crc_bytes_are_section_2_by_hand,
        "little-endian payload_len must fail the check",
        expected = "differs from §2's bytes",
        {
            let p = payload(0x0304, 3);
            let mut expected = by_hand(DOC_MAGIC, DOC_VERSION, 0, 0x0102, &p);
            expected[6..10].reverse();
            let hc = own_crc(&expected[..12]);
            expected[12..16].copy_from_slice(&hc.to_be_bytes());
            check_wire(&rec(Variant::Tiled, Tier::Physics, 0x0102, p), &expected);
        }
    );

    /// Decodes `bytes`, built by hand, to the record by hand; bytes after the payload's CRC are not part of it.
    fn check_decodes(bytes: &[u8], expected: &Record) {
        let d = decode(bytes).unwrap_or_else(|e| panic!("hand-built record discarded: {e:?}"));
        assert_eq!(d.version, DOC_VERSION, "version misread");
        assert_eq!(&d.record, expected, "hand-built record decoded wrongly");
    }

    #[test]
    fn embed_record_crc_hand_built_records_decode() {
        for (i, variant) in [Variant::Tiled, Variant::Redundant, Variant::Hybrid]
            .into_iter()
            .enumerate()
        {
            for tiers in Tier::ALL {
                let p = payload(100 + i, i as u32);
                let mut b = by_hand(
                    DOC_MAGIC,
                    DOC_VERSION,
                    doc_flags(variant, tiers),
                    0x1234,
                    &p,
                );
                let expected = rec(variant, tiers, 0x1234, p);
                check_decodes(&b, &expected);
                b.extend_from_slice(&[0xFF; 37]);
                check_decodes(&b, &expected);
            }
        }
    }

    negative_control!(
        embed_record_crc_hand_built_records_decode,
        "a record whose n_records is read wrongly must fail the check",
        expected = "decoded wrongly",
        {
            let p = payload(100, 0);
            let b = by_hand(DOC_MAGIC, DOC_VERSION, 0, 0x1234, &p);
            check_decodes(&b, &rec(Variant::Tiled, Tier::Physics, 0x3412, p));
        }
    );

    /// the requirement's verify: `records` each decode on their own; corrupting byte `at` of record `k` by `mask` discards
    /// record `k` whole and leaves every other record decoding to itself.
    fn check_one_corrupt(records: &[Record], k: usize, at: usize, mask: u8) {
        let mut images: Vec<Vec<u8>> = records.iter().map(|r| encode(r).unwrap()).collect();
        images[k][at] ^= mask;
        for (j, (bytes, original)) in images.iter().zip(records).enumerate() {
            let got = decode(bytes);
            if j == k {
                assert!(
                    got.is_err(),
                    "record {k} with byte {at} ^ {mask:#04x} was not discarded"
                );
            } else {
                assert_eq!(
                    got.map(|d| d.record).as_ref(),
                    Ok(original),
                    "untouched record {j} did not decode"
                );
            }
        }
    }

    #[test]
    fn embed_record_crc_every_single_byte_corruption_discards_only_its_record() {
        let records: Vec<Record> = (0..4)
            .map(|i| {
                rec(
                    [Variant::Tiled, Variant::Redundant, Variant::Hybrid][i % 3],
                    Tier::ALL[i % 4],
                    4,
                    payload(382, 100 + i as u32),
                )
            })
            .collect();
        let len = 16 + 382 + 4;
        for k in 0..records.len() {
            for at in 0..len {
                for mask in [0x01u8, 0x80, 0xFF, 0x5A] {
                    check_one_corrupt(&records, k, at, mask);
                }
            }
        }
    }

    negative_control!(
        embed_record_crc_every_single_byte_corruption_discards_only_its_record,
        "an untouched record (mask 0) is not discarded, failing the check",
        expected = "was not discarded",
        check_one_corrupt(
            &[
                rec(Variant::Tiled, Tier::Physics, 2, payload(382, 1)),
                rec(Variant::Tiled, Tier::Physics, 2, payload(382, 2))
            ],
            0,
            200,
            0
        )
    );

    /// §2, "A record is trusted or discarded whole": each listed reason discards the record.
    fn check_discarded(bytes: &[u8], what: &str) {
        assert!(
            decode(bytes).is_err(),
            "record that is {what} was not discarded"
        );
    }

    #[test]
    fn embed_record_crc_section_2_discard_reasons() {
        let p = payload(64, 9);
        let good = by_hand(DOC_MAGIC, DOC_VERSION, 0, 1, &p);
        // Shorter than its header, at every length.
        for n in 0..16 {
            check_discarded(&good[..n], "shorter than its header");
        }
        // Shorter than its payload_len says, at every length.
        for n in 16..good.len() {
            check_discarded(&good[..n], "shorter than its payload_len");
        }
        // A different magic with a valid header CRC: the PNG signature's first four bytes.
        check_discarded(
            &by_hand(
                [
                    PNG_SIGNATURE[0],
                    PNG_SIGNATURE[1],
                    PNG_SIGNATURE[2],
                    PNG_SIGNATURE[3],
                ],
                DOC_VERSION,
                0,
                1,
                &p,
            ),
            "carrying the PNG signature",
        );
        // A payload_len that overstates the payload, header CRC valid.
        let mut long = by_hand(DOC_MAGIC, DOC_VERSION, 0, 1, &p);
        long[6..10].copy_from_slice(&u32::MAX.to_be_bytes());
        let hc = own_crc(&long[..12]);
        long[12..16].copy_from_slice(&hc.to_be_bytes());
        check_discarded(&long, "claiming a 4 GiB payload");
        // Every undefined flags byte with valid CRCs.
        for f in 0..=255u8 {
            if doc_defined(f).is_none() {
                check_discarded(
                    &by_hand(DOC_MAGIC, DOC_VERSION, f, 1, &p),
                    "flagged with an undefined combination",
                );
            }
        }
    }

    negative_control!(
        embed_record_crc_section_2_discard_reasons,
        "an intact record must fail the discard check",
        expected = "was not discarded",
        check_discarded(
            &by_hand(DOC_MAGIC, DOC_VERSION, 0, 1, &payload(64, 9)),
            "intact"
        )
    );

    /// §2, "Flag bits": the tiers a flags byte says are embedded, or `None` where the byte is undefined: its variant (bits
    /// 0–1) is 3, a bit of 5–7 is set, or its tiers are not every tier up to one.
    fn doc_defined(f: u8) -> Option<Tier> {
        if f & 0b1110_0000 != 0 || f & 0b11 == 3 {
            return None;
        }
        match f & 0b1_1100 {
            0 => Some(Tier::Physics),
            0b0_1000 => Some(Tier::Colour),
            0b1_1000 => Some(Tier::View),
            0b1_1100 => Some(Tier::Source),
            _ => None,
        }
    }

    /// Decodes a record with flags byte `f` and valid CRCs: to §2's variant and `tiers`, or discarded where there are none.
    fn check_flags_byte(f: u8, tiers: Option<Tier>) {
        let got = decode(&by_hand(DOC_MAGIC, DOC_VERSION, f, 1, b"p"));
        match (tiers, got) {
            (Some(tiers), Ok(d)) => {
                let variant =
                    [Variant::Tiled, Variant::Redundant, Variant::Hybrid][usize::from(f & 3)];
                assert_eq!(
                    d.record.flags,
                    Flags { variant, tiers },
                    "flags byte {f:#04x} decoded to the wrong flags"
                );
            }
            (Some(_), Err(e)) => panic!("defined flags byte {f:#04x} discarded: {e:?}"),
            (None, Ok(_)) => panic!("undefined flags byte {f:#04x} decoded"),
            (None, Err(e)) => {
                assert_eq!(e, Discard::Flags, "flags byte {f:#04x} discarded for {e:?}")
            }
        }
    }

    #[test]
    fn embed_record_crc_flags_bits_are_section_2() {
        for f in 0..=255u8 {
            check_flags_byte(f, doc_defined(f));
        }
    }

    negative_control!(
        embed_record_crc_flags_bits_are_section_2,
        "a definition that takes colour (bit 3) for a reserved bit must fail on 0x08",
        expected = "undefined flags byte 0x08 decoded",
        check_flags_byte(0x08, None)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The proposed magic is §2's, collides with no PNG signature window, and a newly
    // written record carries it.

    fn check_magic(magic: [u8; 4]) {
        for w in PNG_SIGNATURE.windows(4) {
            assert_ne!(&magic[..], w, "magic collides with a PNG signature window");
        }
        assert!(
            magic.iter().any(|&b| b > 0x7F),
            "magic is ASCII: could be a PNG chunk type or text"
        );
        let ones: u32 = magic.iter().map(|b| b.count_ones()).sum();
        assert_eq!(ones, 16, "magic does not have 16 of its 32 bits set");
        let word = u32::from_be_bytes(magic);
        assert_ne!(word, word.reverse_bits(), "magic equals its bit reversal");
    }

    #[test]
    fn embed_record_version_magic_proposal_is_section_2() {
        check_magic(DOC_MAGIC);
        let bytes = encode(&rec(Variant::Tiled, Tier::Physics, 1, payload(10, 1))).unwrap();
        assert_eq!(bytes[..4], DOC_MAGIC, "new record's magic is not §2's");
    }

    negative_control!(
        embed_record_version_magic_proposal_is_section_2,
        "the PNG signature's first four bytes must fail the check",
        expected = "collides with a PNG signature window",
        check_magic([0x89, 0x50, 0x4E, 0x47])
    );

    // ---------------------------------------------------------------------------------------------------------------
    // side = ceil(sqrt(ceil(record_bits / 3))), and §7's tile counts.

    /// The side by §3's formula in exact integers: the least s with s² ≥ ceil(bits / b).
    fn doc_side(bits: u64, b: u64) -> u64 {
        let pixels = bits.div_ceil(b);
        let mut s = (pixels as f64).sqrt() as u64;
        while s * s < pixels {
            s += 1;
        }
        while s > 0 && (s - 1) * (s - 1) >= pixels {
            s -= 1;
        }
        s
    }

    fn check_side(payload_len: usize, expected: u32) {
        let bits = 8 * (16 + payload_len as u64 + 4);
        assert_eq!(
            record_bits(payload_len),
            bits,
            "record_bits is not 8 × (16 + len + 4)"
        );
        assert_eq!(
            tile_side(bits, 3),
            expected,
            "RGB tile side for a {payload_len} B payload is not {expected}"
        );
    }

    #[test]
    fn embed_tile_side_measured_382_b_record_by_the_documents_formula() {
        // §7: 382 B config payload → record 402 B = 3216 bits → ceil(3216/3) = 1072 → ceil(sqrt(1072)) = 33.
        assert_eq!(doc_side(3216, 3), 33);
        check_side(382, 33);
        // §2: both of §7's payloads, 382 + 2969 B, give a side of 95.
        assert_eq!(doc_side(8 * (16 + 382 + 2969 + 4), 3), 95);
        check_side(382 + 2969, 95);
    }

    negative_control!(
        embed_tile_side_measured_382_b_record_by_the_documents_formula,
        "a side of 32 (floor, not ceil, of the root) must fail",
        expected = "is not 32",
        check_side(382, 32)
    );

    /// `tile_side(bits, bpp)` against §3's formula at `formula_bpp` bits per pixel, over a range and its edges.
    fn check_side_sweep(bpp: u32, formula_bpp: u64) {
        for bits in (0..20_000u64).chain([3 * 1089, 3 * 1089 + 1, 3 * 1088 + 1, 1u64 << 40]) {
            assert_eq!(
                u64::from(tile_side(bits, bpp)),
                doc_side(bits, formula_bpp),
                "tile side for {bits} bits at {bpp} bits/pixel is off §3's formula"
            );
        }
    }

    #[test]
    fn embed_tile_side_formula_over_range_rgb_and_alpha() {
        check_side_sweep(3, 3);
        check_side_sweep(1, 1);
    }

    negative_control!(
        embed_tile_side_formula_over_range_rgb_and_alpha,
        "the RGB side judged by the alpha plane's formula must fail",
        expected = "is off §3's formula",
        check_side_sweep(3, 1)
    );

    /// §7's table: tiles per square resolution, `None` for "too small".
    fn check_counts(payload_len: usize, table: &[(u32, Option<u32>)]) {
        let side = tile_side(record_bits(payload_len), 3);
        for &(res, tiles) in table {
            let (c, r) = tile_grid(res, res, side);
            let got = c * r;
            assert_eq!(
                got,
                tiles.unwrap_or(0),
                "{res}² with a {payload_len} B payload holds {got} tiles, not §7's"
            );
        }
    }

    #[test]
    fn embed_tile_side_reproduces_section_7_table_by_the_documents_formula() {
        check_counts(
            382,
            &[
                (64, Some(1)),
                (128, Some(9)),
                (256, Some(49)),
                (512, Some(225)),
                (1024, Some(961)),
            ],
        );
        check_counts(
            382 + 2969,
            &[
                (64, None),
                (128, Some(1)),
                (256, Some(4)),
                (512, Some(25)),
                (1024, Some(100)),
            ],
        );
        // §2: tile (c, r) at pixel (c × side, r × side); the strip beyond the last whole tile is not used.
        assert_eq!(tile_origin(2, 5, 33), (66, 165));
        assert_eq!(tile_grid(100, 65, 33), (3, 1));
    }

    negative_control!(
        embed_tile_side_reproduces_section_7_table_by_the_documents_formula,
        "a wrong tile count at 1024² must fail",
        expected = "not §7's",
        check_counts(382, &[(1024, Some(1000))])
    );

    // ---------------------------------------------------------------------------------------------------------------
    // bit order (MSB first) and placement within a tile (row by row from the top-left; R, G, B in a pixel).

    /// §2's slot of bit `i` in a `side` tile at `b` bits/pixel, as an index into `lows[(y × side + x) × b + channel]`.
    fn doc_slot(i: usize, side: usize, b: usize) -> usize {
        let p = i / b;
        let (x, y) = (p % side, p / side);
        (y * side + x) * b + i % b
    }

    fn check_placement(record: &[u8], side: u32, b: u32, lows: &[u8], before: u8) {
        let (s, bu) = (side as usize, b as usize);
        let n = record.len() * 8;
        for i in 0..n {
            let bit = (record[i / 8] >> (7 - i % 8)) & 1;
            assert_eq!(
                lows[doc_slot(i, s, bu)],
                bit,
                "record bit {i} is not at §2's slot"
            );
        }
        let used: std::collections::HashSet<usize> = (0..n).map(|i| doc_slot(i, s, bu)).collect();
        for (k, &v) in lows.iter().enumerate() {
            if !used.contains(&k) {
                assert_eq!(
                    v, before,
                    "spare slot {k} after the record's last bit was written"
                );
            }
        }
    }

    #[test]
    fn embed_tile_side_bit_order_and_placement() {
        for (b, before) in [(3u32, 0u8), (3, 1), (1, 0), (1, 1)] {
            let bytes = encode(&rec(Variant::Tiled, Tier::Source, 9, payload(382, 5))).unwrap();
            let side = tile_side(8 * bytes.len() as u64, b);
            let mut lows = vec![before; (side * side * b) as usize];
            write_tile(&bytes, side, b, &mut lows);
            check_placement(&bytes, side, b, &lows, before);
            let back = read_tile(&lows, side, b);
            assert_eq!(&back[..bytes.len()], &bytes[..], "tile does not read back");
            assert!(decode(&back).is_ok(), "record read from tile discarded");
        }
        // A hand-checked corner: record byte 0x8F starts with bits 1,0,0,0,1,1,1,1; in RGB, pixel (0,0) gets R=1,G=0,B=0,
        // pixel (1,0) R=0,G=1,B=1, pixel (2,0) R=1,G=1.
        let rec_bytes = [0x8Fu8, 0x00];
        let mut lows = vec![0u8; 3 * 3 * 3];
        write_tile(&rec_bytes, 3, 3, &mut lows);
        assert_eq!(&lows[..8], &[1, 0, 0, 0, 1, 1, 1, 1]);
        // Alpha, side 4: row 0 is bits 0–3, row 1 bits 4–7.
        let mut lows = vec![0u8; 16];
        write_tile(&[0x8F, 0x01], 4, 1, &mut lows);
        assert_eq!(lows, [1, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1]);
    }

    negative_control!(
        embed_tile_side_bit_order_and_placement,
        "least-significant-bit-first placement must fail",
        expected = "is not at §2's slot",
        {
            let bytes = [0x8Fu8, 0x50, 0x72, 0x6E];
            let mut lows = vec![0u8; 16 * 3];
            for i in 0..32 {
                lows[doc_slot(i, 4, 3)] = (bytes[i / 8] >> (i % 8)) & 1;
            }
            check_placement(&bytes, 4, 3, &lows, 0);
        }
    );
}

mod record_counts {
    use render::embed::record::{
        decode, encode, placed_records, read_tile, record_bits, tile_grid, tile_side, Flags,
        Record, Variant, ALPHA_BITS_PER_PIXEL, RGB_BITS_PER_PIXEL,
    };
    use render::embed::tiers::Tier;
    use validation::negative_control;

    /// §2: a config-only record's payload is §7's 382 B, the record 16 + 382 + 4 = 402 B.
    const PAYLOAD_LEN: usize = 382;

    /// §2, "Tile side and the grid": side `ceil(sqrt(ceil(record_bits / b)))`, by integers only.
    fn doc_side(payload_len: usize, b: u64) -> u32 {
        let bits = 8 * (16 + payload_len as u64 + 4);
        let px = bits.div_ceil(b);
        let mut s = 0u64;
        while s * s < px {
            s += 1;
        }
        s as u32
    }

    /// §2: a plane's tile count, `⌊width / side⌋ × ⌊height / side⌋`.
    fn doc_tiles(width: u32, height: u32, payload_len: usize, b: u64) -> u32 {
        let side = doc_side(payload_len, b);
        (width / side) * (height / side)
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The counts §2 states.

    fn check_rgb_count(res: u32, expected: u16) {
        let got = placed_records(res, res, PAYLOAD_LEN);
        assert_eq!(
            got, expected,
            "{res}² with a 402 B record: n_records {got}, not §2's"
        );
        assert_eq!(
            u32::from(got),
            doc_tiles(res, res, PAYLOAD_LEN, 3),
            "{res}²: n_records is not the RGB grid's tile count"
        );
    }

    #[test]
    fn embed_tile_side_n_records_counts_rgb_plane_only() {
        // §2: 9/9 at 128², 225/225 at 512² (§4, §7); the rest of §7's column at the RGB side.
        check_rgb_count(64, 1);
        check_rgb_count(128, 9);
        check_rgb_count(256, 49);
        check_rgb_count(512, 225);
        check_rgb_count(1024, 961);
        // Not over both planes: 128² would be 9 + 4 = 13.
        assert_ne!(
            u32::from(placed_records(128, 128, PAYLOAD_LEN)),
            doc_tiles(128, 128, PAYLOAD_LEN, 3) + doc_tiles(128, 128, PAYLOAD_LEN, 1),
            "n_records counts the alpha plane too"
        );
        // §2: at most 65,535. A 9,900² image holds 300² = 90,000 RGB tiles of side 33.
        assert_eq!(doc_tiles(9_900, 9_900, PAYLOAD_LEN, 3), 90_000);
        assert_eq!(placed_records(9_900, 9_900, PAYLOAD_LEN), u16::MAX);
    }

    negative_control!(
        embed_tile_side_n_records_counts_rgb_plane_only,
        "n_records over both planes (13 at 128²) must fail",
        expected = "not §2's",
        check_rgb_count(128, 13)
    );

    fn check_alpha_count(res: u32, expected: u32) {
        let side = tile_side(record_bits(PAYLOAD_LEN), ALPHA_BITS_PER_PIXEL);
        assert_eq!(
            side,
            doc_side(PAYLOAD_LEN, 1),
            "the alpha side is off §2's rule at b = 1"
        );
        let (c, r) = tile_grid(res, res, side);
        assert_eq!(
            c * r,
            expected,
            "{res}²: the alpha plane holds {} records, not §2's",
            c * r
        );
    }

    #[test]
    fn embed_tile_side_alpha_count_at_128() {
        // §2: 4 at 128² for a 402 B record (side 57, ⌊128 / 57⌋² = 4).
        assert_eq!(doc_side(PAYLOAD_LEN, 1), 57);
        check_alpha_count(128, 4);
    }

    negative_control!(
        embed_tile_side_alpha_count_at_128,
        "the alpha count taken at the RGB side (9) must fail",
        expected = "not §2's",
        check_alpha_count(128, 9)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // End to end: write every tile of both planes by §2's placement, then read back what the reader reports.

    /// A `res`² image's low bits: RGB (3 per pixel, `(y × res + x) × 3 + channel`) and alpha (1 per pixel).
    struct Image {
        res: u32,
        rgb: Vec<u8>,
        alpha: Vec<u8>,
    }

    impl Image {
        fn new(res: u32) -> Self {
            let n = (res * res) as usize;
            Image {
                res,
                rgb: vec![0; 3 * n],
                alpha: vec![0; n],
            }
        }

        /// §2, "Within a tile": bit `i` (MSB first in each byte) to pixel `p = ⌊i / b⌋` of the tile, column `p mod side`,
        /// row `⌊p / side⌋`, channel `i mod b`; tile `(c, r)` at `(c × side, r × side)`.
        fn write_plane(&mut self, rec: &[u8], b: u32) {
            let side = doc_side(rec.len() - 20, u64::from(b));
            let n = self.res / side;
            let res = self.res;
            let plane = if b == 3 {
                &mut self.rgb
            } else {
                &mut self.alpha
            };
            for r in 0..n {
                for c in 0..n {
                    for i in 0..8 * rec.len() as u32 {
                        let bit = (rec[(i / 8) as usize] >> (7 - i % 8)) & 1;
                        let p = i / b;
                        let x = c * side + p % side;
                        let y = r * side + p / side;
                        plane[((y * res + x) * b + i % b) as usize] = bit;
                    }
                }
            }
        }

        /// The intact records the crate's reader recovers from one plane, read tile by tile over its grid.
        fn recover(&self, payload_len: usize, b: u32) -> Vec<Record> {
            let side = tile_side(record_bits(payload_len), b);
            let (cols, rows) = tile_grid(self.res, self.res, side);
            let plane = if b == 3 { &self.rgb } else { &self.alpha };
            let mut out = Vec::new();
            for r in 0..rows {
                for c in 0..cols {
                    let mut lows = Vec::with_capacity((side * side * b) as usize);
                    for y in 0..side {
                        for x in 0..side {
                            for ch in 0..b {
                                let (px, py) = (c * side + x, r * side + y);
                                lows.push(plane[((py * self.res + px) * b + ch) as usize]);
                            }
                        }
                    }
                    if let Ok(d) = decode(&read_tile(&lows, side, b)) {
                        out.push(d.record);
                    }
                }
            }
            out
        }

        /// Strips alpha: every pixel opaque, 255, its low bit 1.
        fn strip_alpha(&mut self) {
            self.alpha.iter_mut().for_each(|a| *a = 1);
        }
    }

    fn payload(len: usize) -> Vec<u8> {
        let mut x = 0x9E37_79B9u32;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 7) as u8
            })
            .collect()
    }

    /// Embeds a record with `n_records` from `placed_records` in both planes, optionally strips alpha, and checks the
    /// RGB report `recovered / n_records` and the alpha report against the alpha grid's count.
    fn check_report(res: u32, strip: bool, rgb_report: (usize, u16), alpha_report: (usize, u32)) {
        let n = placed_records(res, res, PAYLOAD_LEN);
        let record = Record {
            flags: Flags {
                variant: Variant::Tiled,
                tiers: Tier::Physics,
            },
            n_records: n,
            payload: payload(PAYLOAD_LEN),
        };
        let bytes = encode(&record).expect("encodes");
        assert_eq!(bytes.len(), 402, "§2: a config-only record is 402 B");
        let mut img = Image::new(res);
        img.write_plane(&bytes, 3);
        img.write_plane(&bytes, 1);
        if strip {
            img.strip_alpha();
        }
        let rgb = img.recover(PAYLOAD_LEN, RGB_BITS_PER_PIXEL);
        assert!(
            rgb.iter().all(|r| *r == record),
            "{res}²: an RGB record came back changed"
        );
        let reported = rgb.first().map(|r| r.n_records).unwrap_or(0);
        assert_eq!(
            (rgb.len(), reported),
            rgb_report,
            "{res}² (alpha stripped: {strip}): the RGB report is {}/{reported}, not §2's",
            rgb.len()
        );
        let alpha = img.recover(PAYLOAD_LEN, ALPHA_BITS_PER_PIXEL);
        assert!(
            alpha.iter().all(|r| *r == record),
            "{res}²: an alpha record came back changed"
        );
        let (ac, ar) = tile_grid(
            res,
            res,
            tile_side(record_bits(PAYLOAD_LEN), ALPHA_BITS_PER_PIXEL),
        );
        assert_eq!(
            (alpha.len(), ac * ar),
            alpha_report,
            "{res}² (alpha stripped: {strip}): the alpha report is {}/{}, not §2's",
            alpha.len(),
            ac * ar
        );
    }

    #[test]
    fn embed_tile_side_report_pristine_128_is_9_of_9() {
        // §2: a pristine 128² image reports 9/9; its alpha plane, separately, 4 of 4.
        check_report(128, false, (9, 9), (4, 4));
    }

    negative_control!(
        embed_tile_side_report_pristine_128_is_9_of_9,
        "a 128² report over both planes (13/13) must fail",
        expected = "not §2's",
        check_report(128, false, (13, 13), (4, 4))
    );

    #[test]
    fn embed_tile_side_report_alpha_stripped_512_is_225_of_225() {
        // §2: a 512² image with its alpha stripped reports 225/225; the alpha plane loses only its own copies. At 512²
        // the alpha side is 57 and its grid ⌊512 / 57⌋² = 64.
        assert_eq!(doc_tiles(512, 512, PAYLOAD_LEN, 1), 64);
        check_report(512, true, (225, 225), (0, 64));
    }

    negative_control!(
        embed_tile_side_report_alpha_stripped_512_is_225_of_225,
        "a stripped 512² image whose RGB report counts alpha's 64 must fail",
        expected = "not §2's",
        check_report(512, true, (225, 289), (0, 64))
    );
}
