//! The decoder's identity and the embedded payload from the engine's state (`principia_dd_image_embedding.md` §6).
//!
//! Pass criteria, fixed before any run:
//! - `decoder_identity_refusal`: the identity is the same on every call and equals the fingerprint of this build's own
//!   decode; the fingerprint of a decode with one low bit of one output flipped differs from it; a record whose
//!   decoder is that other fingerprint, or this one with a digit changed, is refused by `recreate`; a record written by
//!   this build is recreated.
//! - `embed_payload_clock_is_the_states`: under uniforms of another horizon and stop option the payload holds the
//!   state's own, and the macro-step of the state's horizon, on its floor (12.5) and above it (100).
//! - `embed_payload_from_state`: the payload built from default state survives bytes → payload unchanged, holds the
//!   settings it was given, and its `links` and `frame` read back as the contract's `Links` and `SliceFrame`.
//!
//! The decoder's identity per link (`per_link` below; `principia_dd_generation_root.md` §3.9, "Each entry's own hash"), criteria fixed before any run:
//! - `entry_hashes_written`: the payload built from state holds exactly four entry hashes, keyed `mass`, `alpha`,
//!   `beta`, `momenta`, each the decimal of the registry's entry hash of the link that block records; they survive the
//!   payload's bytes and a PNG's `tEXt` chunk unchanged; the profiler header's copy is checked in `prin`'s tests.
//!   Control: a PNG exported with the `tEXt` chunk off yields no payload to read the hashes from.
//! - `decoder_identity_per_link`:
//!   1. one block's hash changed by one: refused as `LinkChanged` with exactly that block, that link's id and the
//!      constants its hash covers; no other block named, no lead; the unchanged record recreates.
//!   2. a link id the build lacks: refused naming that block and id, with no constants.
//!   3. every hash matching and the schema version changed: recreated, `reuse_stored` false; the schema version
//!      the build's: `reuse_stored` true.
//!   4. every block's hash changed: the lead is `delta_lambda`, `eps_w`, the constants all four hashes cover.
//!   5. constants' scope, over every registry entry, each constant's value changed alone: `eps_m01` changes exactly
//!      the entries onto the masses, `eps_w` and `delta_lambda` every entry, `tanh_sat` exactly the entries whose trees
//!      hold `tanh`, none of them a `sigmoid_*` or `softsign_*` entry; `mu_max`, which no entry's hash covers, changes
//!      none (the empty set).
//!   6. a record with no entry hashes is not a payload: `Payload::from_bytes` refuses it, naming `entries`.
//!
//! Each property has a control arm that fails when the property is broken.

use std::collections::BTreeMap;

use engine::contract::fast_math::FastMath;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use engine::contract::sim_config::*;
use engine::contract::sim_uniforms::{dt_macro_for, SimUniforms};
use engine::embed_payload::{decoder_identity, fingerprint, hex, payload, recreate, Settings};
use engine::stain::StainGraph;
use kernel::decode::{decode, Ic};
use kernel::generated::links::Defaults;
use render::embed::payload::{Payload, Refusal};

fn state() -> (SimConfig, RenderState) {
    (
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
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
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(50.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        },
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            hover: Hover::default(),
            debug_view: false,
            time_axis: None,
        },
    )
}

fn written(fast_math: FastMath) -> Payload {
    let (mut sim, render) = state();
    sim.fast_math = fast_math;
    let uniforms = SimUniforms::default();
    payload(
        &sim,
        &render,
        &Settings {
            uniforms: &uniforms,
            ensemble: (3, 9),
            brightness: None,
            quality: BTreeMap::new(),
        },
    )
    .expect("the state is a payload")
}

/// The payload of the default state, its horizon set to `at` and its stop option on, has them under the uniforms' own;
/// `horizon` is the one expected and `dt_macro` its macro-step.
fn check_clock(at: f64, horizon: f64, dt_macro: f64) {
    let (mut sim, render) = state();
    sim.horizon = Horizon::at(at);
    sim.escape.stop_on_escape = true;
    let uniforms = SimUniforms::default();
    assert!(uniforms.t_horizon != at && !uniforms.stop_on_escape);
    let p = payload(
        &sim,
        &render,
        &Settings {
            uniforms: &uniforms,
            ensemble: (3, 9),
            brightness: None,
            quality: BTreeMap::new(),
        },
    )
    .expect("the state is a payload");
    assert_eq!(p.sim.t_horizon, horizon, "the payload's horizon");
    assert_eq!(p.sim.dt_macro, dt_macro, "the payload's macro-step");
    assert_eq!(p.sim.delta_sync, sim.horizon.delta_sync);
    assert!(p.sim.escape.stop_on_escape);
}

#[test]
fn embed_payload_clock_is_the_states() {
    let floor = SimUniforms::default().dt_macro;
    assert_ne!(dt_macro_for(100.0), floor);
    check_clock(12.5, 12.5, floor);
    check_clock(100.0, 100.0, dt_macro_for(100.0));
}

validation::negative_control!(
    embed_payload_clock_is_the_states,
    "the uniforms' macro-step must fail",
    expected = "the payload's macro-step",
    check_clock(100.0, 100.0, SimUniforms::default().dt_macro)
);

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

mod per_link {

    use std::collections::BTreeMap;

    use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
    use engine::contract::sim_config::*;
    use engine::contract::sim_uniforms::SimUniforms;
    use engine::embed_payload::{build_for, entry, payload, recreate, Settings};
    use engine::stain::StainGraph;
    use ledger::links::{self as registry, Codomain, Param};
    use render::embed::payload::{Payload, Refusal, BLOCKS};
    use render::embed::png::{export_png, read_png, ExportKind, ExportOptions};
    use render::headless::Image as Readback;
    use serde_json::json;
    use validation::negative_control;

    fn state(links: Links) -> (SimConfig, RenderState) {
        (
            SimConfig {
                chart: Chart {
                    window: Window::SQUARE,
                    id: Default::default(),
                    mapping: Default::default(),
                    lz_star: None,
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
                links,
                integrator: Integrator::default(),
                kernel_variant: KernelVariant::Physics,
                fast_math: Default::default(),
                horizon: Horizon::at(50.0),
                collision: Collision::default(),
                quality: Quality::default(),
                escape: Default::default(),
            },
            RenderState {
                stain_graph: StainGraph::new(),
                overlays: Overlays::default(),
                palette: Palette {},
                playhead: Playhead { t: 0.0 },
                hover: Hover::default(),
                debug_view: false,
                time_axis: None,
            },
        )
    }

    fn written_with(links: Links) -> Payload {
        let (sim, render) = state(links);
        let uniforms = SimUniforms::default();
        payload(
            &sim,
            &render,
            &Settings {
                uniforms: &uniforms,
                ensemble: (3, 9),
                brightness: None,
                quality: BTreeMap::new(),
            },
        )
        .expect("the state is a payload")
    }

    fn written() -> Payload {
        written_with(Links::defaults())
    }

    /// `ids` as a record's four blocks, with this build's hash of each (a record names ids by `slice.blocks`, which holds
    /// text and so can name a link `Links` would refuse for the block).
    fn recorded(ids: [&str; 4]) -> Payload {
        let mut p = written();
        let entries = &mut p.build.entries;
        for (block, id) in BLOCKS.into_iter().zip(ids) {
            p.slice.blocks[block]["id"] = json!(id);
            entries.insert(block.to_owned(), entry(id).expect("a registry entry").hash);
        }
        p
    }

    // --- entry_hashes_written ------------------------------------------------------------------------------------------

    fn readback(side: u32) -> Readback {
        Readback {
            width: side,
            height: side,
            format: wgpu::TextureFormat::Rgba8Unorm,
            bytes: (0..side * side * 4).map(|i| (i * 7 + 3) as u8).collect(),
        }
    }

    fn check_entry_hashes(p: &Payload, links: &Links) {
        let entries = &p.build.entries;
        let keys: Vec<&str> = entries.keys().map(String::as_str).collect();
        let mut want_keys = BLOCKS;
        want_keys.sort_unstable();
        assert_eq!(keys, want_keys, "the entry hashes are not the four blocks'");
        for (block, id) in [
            ("mass", &links.mass.id),
            ("alpha", &links.alpha.id),
            ("beta", &links.beta.id),
            ("momenta", &links.momenta.id),
        ] {
            let hash = ledger::version::entry_hash(id).expect("a registry entry");
            assert_eq!(
                entries[block],
                hash.to_string(),
                "the {block} block's entry hash is not `{id}`'s, as a decimal string"
            );
        }
    }

    /// The payload a PNG's `tEXt` chunk holds, written with `options`.
    fn through_text(p: &Payload, options: ExportOptions) -> Result<Payload, String> {
        let mut file = Vec::new();
        export_png(&readback(16), p, options, &mut file)?;
        let found = read_png(&file)?;
        let (_, json) = found
            .text
            .ok_or("the PNG has no tEXt chunk")?
            .map_err(|e| e.to_string())?;
        Payload::from_bytes(&json).map_err(|e| e.to_string())
    }

    #[test]
    fn entry_hashes_written() {
        let mut links = Links::defaults();
        links.alpha = Links::of::<
            kernel::generated::links::Select<
                kernel::generated::links::SoftmaxTanh,
                kernel::generated::links::TanhAlpha,
                kernel::generated::links::PeriodicBeta,
                kernel::generated::links::SigmoidQ,
                kernel::generated::links::SigmoidQ,
                kernel::generated::links::SigmoidQ,
                kernel::generated::links::SigmoidQ,
            >,
        >()
        .expect("links")
        .alpha;
        let p = written_with(links.clone());
        check_entry_hashes(&p, &links);
        let back = Payload::from_bytes(&p.to_bytes().unwrap()).unwrap();
        check_entry_hashes(&back, &links);
        let text =
            through_text(&p, ExportOptions::defaults(ExportKind::Figure)).expect("the chunk reads");
        check_entry_hashes(&text, &links);
        assert_eq!(text, p, "the tEXt chunk changed the payload");
        // The hash is the entry's: a different link on a block gives a different hash.
        assert_ne!(
            p.build.entries["alpha"],
            written().build.entries["alpha"],
            "tanh_alpha and sigmoid_alpha share an entry hash"
        );
    }

    negative_control!(
        entry_hashes_written,
        "a PNG written with the tEXt chunk off holds no entry hashes to read back",
        expected = "the PNG has no tEXt chunk",
        {
            let p = written();
            let options = ExportOptions {
                pixels: false,
                text: false,
            };
            let back = through_text(&p, options).expect("the PNG has no tEXt chunk");
            check_entry_hashes(&back, &Links::defaults());
        }
    );

    // --- decoder_identity_per_link -------------------------------------------------------------------------------------

    /// Each named link as (block, id, the constants its hash covers, `None` for an id the build lacks).
    type Named = (String, String, Option<Vec<String>>);

    fn refused(p: &Payload) -> (Vec<Named>, Vec<String>) {
        match recreate(p) {
            Err(Refusal::LinkChanged { links, lead }) => (
                links
                    .into_iter()
                    .map(|l| (l.block, l.id, l.constants))
                    .collect(),
                lead,
            ),
            other => panic!("not refused as a changed link: {other:?}"),
        }
    }

    /// One block's hash changed by one: refused naming exactly that link.
    fn check_one_changed(block: &str) {
        let mut p = written();
        let id = p.slice.blocks[block]["id"].as_str().unwrap().to_owned();
        let entries = &mut p.build.entries;
        let hash: u64 = entries[block].parse().unwrap();
        entries.insert(block.to_owned(), hash.wrapping_add(1).to_string());
        let (links, lead) = refused(&p);
        let covered = entry(&id).unwrap().constants;
        assert_eq!(
            links,
            vec![(block.to_owned(), id.clone(), Some(covered.clone()))],
            "the refusal does not name exactly the {block} link and the constants its hash covers"
        );
        assert!(lead.is_empty(), "a lead on one changed link: {lead:?}");
        let text = recreate(&p).unwrap_err().to_string();
        assert!(
            text.contains("state present, cannot recreate")
                && text.contains(&format!("`{id}`"))
                && covered.iter().all(|c| text.contains(c.as_str())),
            "the refusal's text does not name the link and its constants: {text}"
        );
    }

    #[test]
    fn decoder_identity_per_link_refuses_exactly_the_changed_link() {
        recreate(&written()).expect("an unchanged record recreates");
        for block in BLOCKS {
            check_one_changed(block);
        }
    }

    negative_control!(
        decoder_identity_per_link_refuses_exactly_the_changed_link,
        "a record whose hashes all match, checked as if one were changed, is not refused",
        expected = "not refused as a changed link",
        {
            let _ = refused(&written());
        }
    );

    /// `p`'s refusal names exactly `block`'s link `id` as absent from this build: no constants, so not a hash mismatch.
    fn check_named_unknown(p: &Payload, block: &str, id: &str) {
        let (links, _) = refused(p);
        assert_eq!(
            links,
            vec![(block.to_owned(), id.to_owned(), None)],
            "an unknown link is not refused by block and id alone"
        );
    }

    #[test]
    fn decoder_identity_per_link_unknown_link() {
        let mut p = written();
        p.slice.blocks["mass"]["id"] = json!("no_such_link");
        check_named_unknown(&p, "mass", "no_such_link");
    }

    negative_control!(
    decoder_identity_per_link_unknown_link,
    "a known link whose hash changed, which the refusal reports as a mismatch, checked as unknown, must fail",
    expected = "an unknown link is not refused by block and id alone",
    {
        let mut p = written();
        let id = p.slice.blocks["mass"]["id"].as_str().unwrap().to_owned();
        let hash: u64 = p.build.entries["mass"].parse().unwrap();
        p.build
            .entries
            .insert("mass".to_owned(), hash.wrapping_add(1).to_string());
        check_named_unknown(&p, "mass", &id);
    }
);

    fn other_schema(p: &mut Payload) {
        p.build.schema = format!(
            "{:016x}",
            u64::from_str_radix(&p.build.schema, 16).unwrap() ^ 1
        );
    }

    #[test]
    fn decoder_identity_per_link_recreates_across_a_schema_change() {
        let same = recreate(&written()).expect("this build's own record");
        assert!(
            same.reuse_stored,
            "a stored payload is reusable under its own schema"
        );
        let mut p = written();
        other_schema(&mut p);
        let r = recreate(&p).expect("every hash matches: an unrelated schema change recreates");
        assert!(
            !r.reuse_stored,
            "a stored payload is reused across a schema change instead of re-integrating"
        );
    }

    negative_control!(
        decoder_identity_per_link_recreates_across_a_schema_change,
        "a record whose hashes all match, across a schema change, taken as refused, must fail",
        expected = "not refused",
        {
            let mut p = written();
            other_schema(&mut p);
            recreate(&p).expect_err("not refused");
        }
    );

    /// A record's bytes with `build.entries` dropped, as a record written without entry hashes would read.
    fn bytes_without_entries(p: &Payload) -> Vec<u8> {
        let mut v: serde_json::Value = serde_json::from_slice(&p.to_bytes().unwrap()).unwrap();
        v["build"].as_object_mut().unwrap().remove("entries");
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn decoder_identity_per_link_refuses_a_record_without_entry_hashes() {
        let p = written();
        assert_eq!(
            Payload::from_bytes(&p.to_bytes().unwrap()).expect("the record with its hashes reads"),
            p
        );
        let err = Payload::from_bytes(&bytes_without_entries(&p))
            .expect_err("a record without entry hashes read as a payload");
        assert!(
            err.to_string().contains("entries"),
            "the refusal does not name the missing field: {err}"
        );
    }

    negative_control!(
        decoder_identity_per_link_refuses_a_record_without_entry_hashes,
        "a record that keeps its entry hashes, taken as lacking them, reads and so is not refused",
        expected = "read as a payload",
        {
            let p = written();
            Payload::from_bytes(&p.to_bytes().unwrap()).expect_err("read as a payload");
        }
    );

    fn lead_of(ids: [&str; 4]) -> Vec<String> {
        let mut p = recorded(ids);
        for h in p.build.entries.values_mut() {
            let n: u64 = h.parse().unwrap();
            *h = n.wrapping_add(1).to_string();
        }
        let (links, lead) = refused(&p);
        assert_eq!(links.len(), 4, "not every block is named");
        lead
    }

    #[test]
    fn decoder_identity_per_link_leads_with_the_shared_constants() {
        let default = [
            "softmax_tanh",
            "sigmoid_alpha",
            "periodic_beta",
            "sigmoid_q",
        ];
        assert_eq!(lead_of(default), ["delta_lambda", "eps_w"]);
        // The periodic β link holds no tanh, so no recordable set of four is all tanh-bearing: tanh_sat never leads.
    }

    negative_control!(
        decoder_identity_per_link_leads_with_the_shared_constants,
        "the default links' lead, checked as if it held tanh_sat, must fail",
        expected = "tanh_sat",
        assert_eq!(
            lead_of([
                "softmax_tanh",
                "sigmoid_alpha",
                "periodic_beta",
                "sigmoid_q"
            ]),
            ["delta_lambda", "eps_w", "tanh_sat"],
            "tanh_sat"
        )
    );

    /// The hash of every registry entry with the chart constant `name` scaled.
    fn hashes_with(name: &str, scale: f64) -> Vec<(&'static str, Codomain, u64)> {
        let constants: Vec<Param> = registry::CHART_CONSTANTS
            .iter()
            .map(|p| Param {
                name: p.name,
                value: if p.name == name {
                    p.value * scale
                } else {
                    p.value
                },
            })
            .collect();
        registry::registered()
            .iter()
            .map(|(l, c)| {
                let h = ledger::version::entry_hash_of(l, *c, registry::tunables(), &constants)
                    .expect("the constants are there");
                (l.name, *c, h)
            })
            .collect()
    }

    /// The names of the entries whose hash a change to the constant `name` alters.
    fn moved_by(name: &str) -> Vec<&'static str> {
        let before = hashes_with(name, 1.0);
        let after = hashes_with(name, 1.5);
        before
            .iter()
            .zip(&after)
            .filter(|(b, a)| b.2 != a.2)
            .map(|(b, _)| b.0)
            .collect()
    }

    fn names_where(f: impl Fn(&str, Codomain) -> bool) -> Vec<&'static str> {
        registry::registered()
            .iter()
            .filter(|(l, c)| f(l.name, *c))
            .map(|(l, _)| l.name)
            .collect()
    }

    fn check_scopes() {
        assert_eq!(
            moved_by("eps_m01"),
            names_where(|_, c| c == Codomain::Mass),
            "eps_m01 is not covered by exactly the entries onto the masses"
        );
        let every = names_where(|_, _| true);
        assert_eq!(moved_by("eps_w"), every, "eps_w is not in every entry");
        assert_eq!(
            moved_by("delta_lambda"),
            every,
            "delta_lambda is not in every entry"
        );
        let tanh = moved_by("tanh_sat");
        for n in &tanh {
            assert!(
                !n.starts_with("sigmoid_") && !n.starts_with("softsign_"),
                "tanh_sat is in the entry `{n}`"
            );
        }
        for n in ["softmax_tanh", "tanh_alpha", "tanh_q"] {
            assert!(tanh.contains(&n), "tanh_sat is not in `{n}`");
        }
        assert_eq!(
            tanh,
            names_where(|n, _| ledger::version::entry_constants_named(n)
                .unwrap()
                .contains(&"tanh_sat")),
            "tanh_sat's scope is not the entries whose trees hold tanh"
        );
        // A constant no entry reaches changes none: the schema's other constants stay out of an entry's hash.
        assert_eq!(
            moved_by("mu_max"),
            Vec::<&str>::new(),
            "mu_max is in an entry's hash"
        );
    }

    #[test]
    fn decoder_identity_per_link_constants_scope() {
        check_scopes();
    }

    negative_control!(
        decoder_identity_per_link_constants_scope,
        "eps_m01 in an entry onto the alpha block must fail the scope check",
        expected = "eps_m01 is not covered by exactly the entries onto the masses",
        assert_eq!(
            moved_by("eps_m01"),
            names_where(|_, c| c == Codomain::Mass || c == Codomain::Alpha),
            "eps_m01 is not covered by exactly the entries onto the masses"
        )
    );

    #[test]
    fn decoder_identity_per_link_build_for_refuses_an_unknown_link() {
        let mut links = Links::defaults();
        links.mass.id = "no_such_link".to_owned();
        assert!(
            build_for(&links).is_err(),
            "a record is written naming a link this build lacks"
        );
    }

    negative_control!(
        decoder_identity_per_link_build_for_refuses_an_unknown_link,
        "the default links, written as a record, are not refused",
        expected = "a record is written naming a link this build lacks",
        assert!(
            build_for(&Links::defaults()).is_err(),
            "a record is written naming a link this build lacks"
        )
    );
}
