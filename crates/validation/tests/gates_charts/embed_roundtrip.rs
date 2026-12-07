//! The image embedding's golden round trip (`principia_dd_image_embedding.md` §9), as a test, so CI's test run holds it
//! beside `cargo xtask golden embed-roundtrip`.
//!
//! Pass criteria, fixed before any run:
//! - `embed_roundtrip_golden`: at each of the fixture's resolutions (64², 128², 256², 512², 1024²) a share PNG's pixels
//!   and its `tEXt` chunk both yield a payload whose canonical bytes equal the written payload's, for this build's
//!   payload with a non-default link and a tilted, locked slice; from 128² the payload carries a custom node's source;
//!   the same PNG with every low bit zeroed reads as no embedded state.
//! - `embed_roundtrip_resolutions`: the list is exactly 64, 128, 256, 512, 1024.

use render::embed::png::ExportOptions;
use std::path::Path;
use validation::embed_roundtrip::{payload_at, resolutions, round_trip, round_trip_with};
use validation::negative_control;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn check_golden(options: ExportOptions) {
    for &side in &resolutions(root()).expect("the fixture reads").sides {
        round_trip_with(side, options).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            payload_at(side)
                .expect("the payload builds")
                .carries_source(),
            side >= 128,
            "{side}²: the shader is carried at the wrong sizes"
        );
    }
}

#[test]
fn embed_roundtrip_golden() {
    check_golden(ExportOptions {
        pixels: true,
        text: true,
    });
    round_trip(64).expect("64² round-trips");
}

negative_control!(
    embed_roundtrip_golden,
    "an export with pixel embedding off must fail the round trip",
    expected = "the payload was not embedded",
    check_golden(ExportOptions {
        pixels: false,
        text: true,
    })
);

fn check_list(list: &[u32]) {
    assert!(
        list == [64, 128, 256, 512, 1024],
        "the resolution list changed: {list:?}"
    );
}

#[test]
fn embed_roundtrip_resolutions() {
    check_list(&resolutions(root()).expect("the fixture reads").sides);
}

negative_control!(
    embed_roundtrip_resolutions,
    "a list missing a resolution must fail the list check",
    expected = "the resolution list changed",
    check_list(&[64, 128, 256, 512])
);
