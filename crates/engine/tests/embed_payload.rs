//! The decoder's identity and the embedded payload from the engine's state (`principia_dd_image_embedding.md` §6).
//!
//! Pass criteria, fixed before any run:
//! - `decoder_identity_refusal`: the identity is the same on every call and equals the fingerprint of this build's own
//!   decode; the fingerprint of a decode with one low bit of one output flipped differs from it; a record whose
//!   decoder is that other fingerprint, or this one with a digit changed, is refused by `recreate`; a record written by
//!   this build is recreated.
//! - `embed_payload_from_state`: the payload built from default state survives bytes → payload unchanged, holds the
//!   settings it was given, and its `links` and `frame` read back as the contract's `Links` and `SliceFrame`.

use std::collections::BTreeMap;

use engine::contract::fast_math::FastMath;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use engine::contract::sim_config::*;
use engine::contract::sim_uniforms::SimUniforms;
use engine::embed_payload::{decoder_identity, fingerprint, hex, payload, recreate, Settings};
use engine::stain::StainGraph;
use kernel::decode::{decode, Ic};
use kernel::generated::links::Defaults;
use kernel::occupant::{Occupant, Selection};
use kernel::regularisation::pairs::{Choice, HeggieTime};
use render::embed::payload::{Payload, Refusal};

fn state() -> (SimConfig, RenderState) {
    (
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                mapping: Default::default(),
            },
            plane: Plane {
                z0: [0.1; 8],
                q1: [0.5; 8],
                q2: [0.25; 8],
            },
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: true,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator {},
            kernel_variant: KernelVariant::Physics,
            horizon: Horizon { t: 50.0 },
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality {},
        },
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            hover: Hover::default(),
            debug_view: false,
        },
    )
}

fn written(fast_math: FastMath) -> Payload {
    let (sim, render) = state();
    let uniforms = SimUniforms::default();
    payload(
        &sim,
        &render,
        &Settings {
            uniforms: &uniforms,
            stepper: Selection::Production(Occupant::Rk4),
            regularisation: Choice::Heggie(HeggieTime::Eq22),
            fast_math,
            ensemble: (3, 9),
            brightness: None,
            quality: BTreeMap::new(),
        },
    )
    .expect("the state is a payload")
}

/// `decode` with one low bit of the first mass flipped.
fn flipped(z: &kernel::decode::Latent<f64>) -> Ic<f64> {
    let mut ic = decode::<Defaults, f64>(z).ic;
    ic.m[0] = f64::from_bits(ic.m[0].to_bits() ^ 1);
    ic
}

fn check_identity(decode_changed: bool, before: u64, after: u64) {
    if decode_changed {
        assert_ne!(before, after, "the decode changed and the identity did not");
    } else {
        assert_eq!(before, after, "an unrelated change altered the identity");
    }
}

#[test]
fn decoder_identity_refusal() {
    let identity = decoder_identity();
    check_identity(false, identity, decoder_identity());
    check_identity(
        false,
        identity,
        fingerprint(&|z| decode::<Defaults, f64>(z).ic),
    );
    let other = fingerprint(&flipped);

    let ok = written(FastMath::Off);
    check_refusal(&ok, false);
    let mut changed = ok.clone();
    changed.build.decoder = hex(other);
    check_refusal(&changed, true);
    let mut digit = ok;
    digit.build.decoder = hex(identity ^ (1 << 40));
    check_refusal(&digit, true);
}

fn check_refusal(record: &Payload, refused: bool) {
    match recreate(record) {
        Ok(_) => assert!(!refused, "a record of another decode was not refused"),
        Err(e) => {
            assert!(refused, "a record of this build was refused: {e}");
            assert!(matches!(e, Refusal::DecoderChanged { .. }));
        }
    }
}

validation::negative_control!(
    decoder_identity_refusal,
    "a record of another decoder, taken as this build's, must fail the refusal check",
    expected = "a record of another decode was not refused",
    {
        let ok = written(FastMath::Off);
        assert!(recreate(&ok).is_ok(), "a record of this build was refused");
        assert!(
            recreate(&ok).is_err(),
            "a record of another decode was not refused"
        );
    }
);

#[test]
fn decoder_identity_changes_with_decode() {
    check_identity(true, decoder_identity(), fingerprint(&flipped));
}

validation::negative_control!(
    decoder_identity_changes_with_decode,
    "an unchanged decode, checked as if changed, must fail the identity check",
    expected = "the decode changed and the identity did not",
    check_identity(true, decoder_identity(), decoder_identity())
);

#[test]
fn decoder_identity_ignores_unrelated_change() {
    check_identity(
        false,
        decoder_identity(),
        fingerprint(&|z| decode::<Defaults, f64>(z).ic),
    );
}

validation::negative_control!(
    decoder_identity_ignores_unrelated_change,
    "a decode changed by one bit, checked as if unchanged, must fail the identity check",
    expected = "an unrelated change altered the identity",
    check_identity(false, decoder_identity(), fingerprint(&flipped))
);

fn check_state_payload(p: &Payload, want_fast_math: FastMath) {
    let back = Payload::from_bytes(&p.to_bytes().unwrap()).unwrap();
    assert_eq!(&back, p, "the payload changed through its bytes");
    let carried_on = back.sim.fast_math == render::embed::payload::FastMath::On;
    assert_eq!(
        carried_on,
        want_fast_math == FastMath::On,
        "fast-math not carried"
    );
    assert_eq!(
        (back.ensemble.e, back.ensemble.n),
        (3, 9),
        "the ensemble is not E=3, N=9"
    );
    assert_eq!(
        back.sim.n_max,
        SimUniforms::default().n_max,
        "N_max is not the uniforms'"
    );
    serde_json::from_value::<Links>(back.slice.blocks.clone()).expect("links read back as Links");
    serde_json::from_value::<SliceFrame>(back.slice.frame.clone()).expect("frame reads back");
    assert!(back.slice.delta.is_some(), "a locked slice carries δ");
}

#[test]
fn embed_payload_from_state() {
    check_state_payload(&written(FastMath::Off), FastMath::Off);
    check_state_payload(&written(FastMath::On), FastMath::On);
}

validation::negative_control!(
    embed_payload_from_state,
    "a payload whose fast-math is on, checked as off, must fail",
    expected = "fast-math not carried",
    check_state_payload(&written(FastMath::On), FastMath::Off)
);
