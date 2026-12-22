//! The embedding's tiers (`principia_dd_image_embedding.md` §6, "Tiers"): the writer embeds the most whole tiers that
//! fit, dropping from the bottom and never below the physics, and the flags, the writer's report and the reader agree.
//!
//! Pass criteria, fixed before any run:
//! - `embed_tiers`: for two views, each with a custom shader, at every side of §7's table and at 48 and 16 px: the
//!   writer holds the last tier whose record gives at least one RGB tile; the reader recovers that record byte for byte
//!   and the same tiers; its `sim` is the view's canonical text whenever anything is embedded. Where the physics gives no
//!   tile the writer says so, the image is unchanged and the reader finds nothing. The sides between them reach each of
//!   the five outcomes at least once.
//! - `embed_tier_flags`: a record of the physics alone has bits 2 to 4 clear, of the physics and the colour bit 3 set
//!   alone, with the view bit 4 too, of all four bits 2, 3 and 4; the reader's tiers, and what its JSON holds, are the
//!   writer's; a record with source set and colour clear is discarded whole.
//! - `embed_tiers_report`: the report names every tier held, and every one the view had and the image does not.

use render::embed::png::inflate;
use render::embed::reader::{read, Outcome, Recovered};
use render::embed::record::{
    crc32, decode, encode, placed_records, Discard, Flags, Record, Variant, CRC_LEN, HEADER_LEN,
};
use render::embed::tiers::{compress, embed, report, Tier, Tiered};
use render::embed::writer::{self, EmbedError};
use render::embed::Image;
use serde_json::Value;
use validation::embed_capacity::{
    canonical, default_stain, plain_sim, record_by, tier2_typical_stain, tilted_sim, with_source,
    SimConfig, Table, SIDES, TIERS,
};
use validation::negative_control;

/// An opaque `side`² image whose bytes are pseudo-random, as a rendered slice's are not regular.
fn canvas(side: u32) -> Image {
    let mut x = 0x9E37_79B9_u32 ^ side;
    let bytes = (0..side * side * 4).map(|i| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        if i % 4 == 3 {
            255
        } else {
            (x >> 11) as u8
        }
    });
    Image::new(side, side, true, bytes.collect())
}

/// The views: the start view with the default stain, and a tilted one with the typical stain, each with a custom node.
fn views(table: &Table) -> Vec<(SimConfig, Tiered)> {
    [
        (plain_sim(), default_stain().unwrap()),
        (tilted_sim().unwrap(), tier2_typical_stain().unwrap()),
    ]
    .into_iter()
    .map(|(sim, render)| {
        let render = with_source(render).unwrap();
        let tiers = record_by(table, &sim, &render).expect("a record");
        (sim, tiers)
    })
    .collect()
}

fn recovered(image: &Image) -> Recovered {
    match read(image) {
        Outcome::Recovered(r) => r,
        other => panic!("the record is not recovered: {other:?}"),
    }
}

/// The last tier of `tiers` whose record a `side`² image holds, by counting tiles.
fn largest(tiers: &Tiered, side: u32) -> Option<Tier> {
    let fits = |t: Tier| placed_records(side, side, compress(tiers.upto(t).unwrap()).len()) > 0;
    Tier::ALL.into_iter().rev().find(|&t| fits(t))
}

/// Embeds `tiers` in a `side`² image, checks what it holds against `sim` and returns the last tier held.
fn check_side(sim: &SimConfig, tiers: &Tiered, side: u32) -> Option<Tier> {
    let before = canvas(side);
    let mut image = before.clone();
    let result = embed(&mut image, tiers);
    let want = largest(tiers, side);
    let embedded = match result {
        Ok(e) => e,
        Err(e) => {
            assert!(matches!(e, EmbedError::TooSmall { .. }), "{side}²: {e:?}");
            assert_eq!(want, None, "{side}²: nothing embedded, and a tier fits");
            assert_eq!(image, before, "{side}²: a partial record was written");
            assert_eq!(read(&image), Outcome::None);
            return None;
        }
    };
    assert_eq!(
        Some(embedded.held),
        want,
        "{side}²: not the largest set that fits"
    );
    let found = recovered(&image);
    assert_eq!(
        found.record.flags.tiers, embedded.held,
        "{side}²: the reader's tiers are not the writer's"
    );
    let json = String::from_utf8(inflate(&found.record).expect("it inflates")).unwrap();
    let sim = canonical::to_string(sim).unwrap();
    assert!(
        json.contains(&format!("\"sim\":{sim}")),
        "{side}²: the physics recovered is not the view's"
    );
    assert_eq!(
        json.as_bytes(),
        tiers.upto(embedded.held).unwrap(),
        "{side}²: not the record written"
    );
    Some(embedded.held)
}

fn check_tiers(table: &Table) {
    let mut reached = std::collections::BTreeSet::new();
    for (sim, tiers) in views(table) {
        for side in [16, 48].into_iter().chain(SIDES) {
            let held = check_side(&sim, &tiers, side);
            println!("{side}²: {}", held.map_or("not embedded", Tier::name));
            reached.insert(held);
        }
        // §7's sides are far apart, so the sides at which each tier first fits are tried too.
        for tier in Tier::ALL {
            let side = (16..256)
                .find(|&s| largest(&tiers, s) >= Some(tier))
                .unwrap();
            println!("{side}²: the first with {}", tier.name());
            reached.insert(check_side(&sim, &tiers, side));
            check_side(&sim, &tiers, side - 1);
        }
    }
    assert_eq!(reached.len(), 5, "an outcome was not reached: {reached:?}");
}

#[test]
fn embed_tiers() {
    check_tiers(&TIERS);
}

negative_control!(
    embed_tiers,
    "a writer that drops the escape rule, which is physics, before the source must fail",
    expected = "the physics recovered is not the view's",
    {
        use validation::embed_capacity::Row;
        let sim: Vec<Row> = TIERS
            .sim
            .iter()
            .map(|r| match r {
                Row::Group("escape", _) => Row::Leaf("escape", Tier::Source),
                r => *r,
            })
            .collect();
        check_tiers(&Table {
            sim: Box::leak(sim.into_boxed_slice()),
            ..TIERS
        })
    }
);

// --- embed_tier_flags ----------------------------------------------------------------------------------------------

/// The last tier `json`'s members show it holds.
fn shown(json: &[u8]) -> Tier {
    let v: Value = serde_json::from_slice(json).unwrap();
    let nodes = v
        .pointer("/render/stain_graph/nodes")
        .and_then(Value::as_array);
    let source = |n: &Value| n.pointer("/occupant/shader/source").is_some();
    match nodes {
        None => Tier::Physics,
        Some(n) if n.iter().any(source) => Tier::Source,
        Some(_) if v.pointer("/render/overlays").is_some() => Tier::View,
        Some(_) => Tier::Colour,
    }
}

/// A record of the tiers up to `tier`, flagged `flagged`, has the flag bits `bits` and reads back as `tier`.
fn check_flags(tier: Tier, flagged: Tier, bits: u8) {
    for (_, tiers) in views(&TIERS) {
        let mut image = canvas(256);
        let json = tiers.upto(tier).unwrap();
        writer::embed(&mut image, &compress(json), flagged).expect("it fits");
        let record = recovered(&image).record;
        assert_eq!(
            record.flags.to_byte() & 0b1111_1100,
            bits,
            "the flags of a record up to {}",
            tier.name()
        );
        let held = shown(&inflate(&record).unwrap());
        assert_eq!(
            record.flags.tiers, held,
            "the flags are not what the record holds"
        );
    }
}

/// The flags byte `flags` in a record whole but for it: what the decoder makes of it.
fn decoded(flags: u8) -> Result<Tier, Discard> {
    let mut bytes = encode(&Record {
        flags: Flags {
            variant: Variant::Tiled,
            tiers: Tier::Physics,
        },
        n_records: 1,
        payload: vec![7; 40],
    })
    .unwrap();
    bytes[5] = flags;
    let crc = crc32(&bytes[..HEADER_LEN - CRC_LEN]);
    bytes[HEADER_LEN - CRC_LEN..HEADER_LEN].copy_from_slice(&crc.to_be_bytes());
    decode(&bytes).map(|d| d.record.flags.tiers)
}

#[test]
fn embed_tier_flags() {
    check_flags(Tier::Physics, Tier::Physics, 0);
    check_flags(Tier::Colour, Tier::Colour, 0b0_1000);
    check_flags(Tier::View, Tier::View, 0b1_1000);
    check_flags(Tier::Source, Tier::Source, 0b1_1100);
    assert_eq!(decoded(0b1_1100), Ok(Tier::Source));
    for flags in [0b0_0100, 0b1_0100, 0b1_0000, 0b0_1100] {
        assert_eq!(
            decoded(flags),
            Err(Discard::Flags),
            "flags {flags:#07b} name no set of tiers"
        );
    }
}

negative_control!(
    embed_tier_flags,
    "a record without its source flagged as holding it must fail",
    expected = "the flags are not what the record holds",
    check_flags(Tier::View, Tier::Source, 0b1_1100)
);

// --- embed_tiers_report --------------------------------------------------------------------------------------------

fn check_report(held: Tier, had: Tier, want: &str) {
    assert_eq!(report(held, had), want, "the report");
}

#[test]
fn embed_tiers_report() {
    check_report(Tier::View, Tier::View, "physics, colour, view");
    check_report(
        Tier::Physics,
        Tier::Source,
        "physics · not embedded: colour, view, custom source",
    );
}

negative_control!(
    embed_tiers_report,
    "a report that leaves out what was not embedded must fail",
    expected = "the report",
    check_report(Tier::Physics, Tier::View, "physics")
);
