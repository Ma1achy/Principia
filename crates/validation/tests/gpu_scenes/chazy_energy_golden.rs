//! The Chazy energy stains' golden suite, `fixtures/golden/chazy-energy/`: each reference is the scene's CPU twin
//! (`validation::chazy_scene::expected`), quantised as the golden runner quantises, no channel nearer than
//! `GOLDEN_MARGIN` of an 8-bit step to a rounding tie, so one reference holds on every backend. `cargo xtask golden
//! chazy-energy` holds the GPU's render to it exactly. A stale reference's replacement is written under the test's
//! target directory, named in the failure.

use std::path::{Path, PathBuf};

use validation::chazy_scene::{expected, scene, NAMES};
use validation::decode_preset::{quantise, twin_margin, GOLDEN_MARGIN};
use validation::negative_control;

use crate::decode_preset_golden::{read_png, write_png};

fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden/chazy-energy")
}

/// `case`'s reference held to the twin of the scene `of`.
fn check(case: &str, of: &str) {
    let samples = expected(of).unwrap_or_else(|e| panic!("{e}"));
    let margin = twin_margin(&samples);
    println!("{of}: {margin:.4} of a step from a tie (≥ {GOLDEN_MARGIN})");
    assert!(
        margin >= GOLDEN_MARGIN,
        "{of}: a channel is {margin} of an 8-bit step from a tie"
    );
    let (w, h) = scene(of).unwrap_or_else(|e| panic!("{e}")).size();
    let side = w as usize / samples.len();
    let row: Vec<_> = samples
        .iter()
        .flat_map(|c| std::iter::repeat_n(*c, side))
        .collect();
    let want = quantise(&row.repeat(h as usize));
    let got = read_png(&suite().join(case).join("reference.png"));
    if got.as_ref().ok() != Some(&(w, h, want.clone())) {
        let candidate = validation::kept_path!("chazy-energy")
            .join(of)
            .join("reference.png");
        write_png(&candidate, w, h, &want);
        panic!(
            "{case}'s reference is not {of}'s CPU twin; the twin's image is written to {}",
            candidate.display()
        );
    }
}

#[test]
fn chazy_energy_references_are_the_cpu_twin() {
    for name in NAMES {
        check(name, name);
    }
}

negative_control!(
    chazy_energy_references_are_the_cpu_twin,
    "the final-motion reference held to the structure stain's twin differs",
    expected = "'s reference is not",
    check(NAMES[0], NAMES[1])
);
