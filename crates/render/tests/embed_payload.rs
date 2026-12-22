//! The embedded payload (`principia_dd_image_embedding.md` §6): the fields it carries, the decoder refusal, the
//! fast-math setting, and the colour spec. Each test registers its negative control.
//!
//! Pass criteria, fixed before any run:
//! - `embed_payload_fields`: a payload embedded in an image and read back equals the one written, every field; the
//!   top-level, `slice`, `sim` and `ensemble` key sets are exactly the contract's names; `z0` has 8 components; no
//!   object at any depth has `jitter_frac`.
//! - `embed_build_hash_refusal`: a record whose decoder differs from the reader's is refused; one whose decoder
//!   matches is recreated; a schema that differs with the decoder and every link the same is recreated without
//!   reusing a stored payload.
//! - `embed_fast_math`: `off` and `on` each survive embed → extract and are the setting recreation restores.
//! - `embed_colour_spec`: a payload of shipped nodes holds no source and leaves the source tier out; an ejected node's
//!   payload holds its source and has the source tier; an id the reader lacks is a listed fallback that
//!   names it, and a known id is none.
//! - `embed_payload_tiers`: the payload cut to the tiers up to each says it holds those and no more, survives its
//!   bytes, and keeps the physics whole; recreated, it says the colour, the view or the custom source is missing; a
//!   record whose flags name other tiers than its payload holds is refused.

use std::collections::BTreeMap;

use render::assemble::Kind;
use render::embed::payload::{
    Brightness, Build, Chart, Colour, Ensemble, EntryIdentity, Escape, Fallback, FastMath,
    IntegratorOccupant, Node, Payload, Polarity, Quality, Reader, Refusal, Sim, Slice, Tier,
    BLOCKS, FORMAT,
};
use render::embed::png::payload_of;
use render::embed::reader::{read, Outcome};
use render::embed::record::{Flags, Record, Variant};
use render::embed::tiers::{compress, Tier as Held};
use render::embed::writer::embed;
use render::embed::Image;
use render::registry;
use serde_json::{json, Value};
use validation::negative_control;

const WRITER: &str = "00000000000000a1";
const SCHEMA: &str = "00000000000000b2";

/// The entry hash the fixture's record holds for `block`, and the one a reader holds for that block's link.
fn hash_of(block: &str) -> String {
    format!(
        "{}",
        1000 + BLOCKS.iter().position(|b| *b == block).unwrap()
    )
}

/// A reader's registry holding exactly the fixture's four links, each at the hash the record holds.
fn registry_entry(id: &str) -> Option<EntryIdentity> {
    let block = match id {
        "softplus" => "mass",
        "periodic" => "alpha",
        "periodic_beta" => "beta",
        "unit_sphere" => "momenta",
        _ => return None,
    };
    Some(EntryIdentity {
        hash: hash_of(block),
        constants: Vec::new(),
    })
}

fn node(id: u32, kind: &str, occupant: Option<&str>, source: Option<&str>) -> Node {
    Node {
        id,
        kind: kind.to_owned(),
        occupant: occupant.map(str::to_owned),
        params: BTreeMap::from([("gain".to_owned(), vec![0.5, 1.5])]),
        ramp: None,
        custom: source.is_some(),
        source: source.map(str::to_owned),
    }
}

/// A payload with every field at a value no other field has, so a swap or a drop shows.
fn payload(fast_math: FastMath, nodes: Vec<Node>) -> Payload {
    Payload {
        build: Build {
            decoder: WRITER.to_owned(),
            schema: SCHEMA.to_owned(),
            format: FORMAT.to_owned(),
            entries: BLOCKS
                .iter()
                .map(|b| ((*b).to_owned(), hash_of(b)))
                .collect(),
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
            blocks: json!({"alpha":{"id":"periodic","params":{}},"beta":{"id":"periodic_beta","params":{}},"mass":{"id":"softplus","params":{"mu_max":5.0}},"momenta":{"id":"unit_sphere","params":{}}}),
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
            fast_math,
            escape: Escape {
                rule: "fewbody".to_owned(),
                params: BTreeMap::new(),
                stop_on_escape: false,
            },
        },
        ensemble: Ensemble { e: 3, n: 9 },
        colour: Some(Colour {
            nodes,
            wires: vec![[0, 1, 0]],
            brightness: Some(Brightness {
                field: "ftle".to_owned(),
                polarity: Polarity::Low,
                ramp_window: [0.125, 3.5],
            }),
            time_axis: Some(json!({"mode":"sheet"})),
            view: Some(json!({"playhead":{"t":12.5}})),
        }),
        tier: Tier {
            settings: BTreeMap::from([("render_scale".to_owned(), 0.5)]),
        },
    }
}

fn shipped() -> Vec<Node> {
    vec![
        node(0, "combiner", Some("pass_through"), None),
        node(1, "out", None, None),
    ]
}

/// A 256² image with the payload embedded and read back through the reader's vote.
fn through_image(p: &Payload) -> Payload {
    let bytes = p.to_bytes().expect("the payload serialises");
    let mut pixels = Vec::with_capacity(256 * 256 * 4);
    for i in 0..256 * 256 {
        pixels.extend_from_slice(&[
            (i * 7) as u8,
            ((i * 13) >> 3) as u8,
            ((i * 29) >> 5) as u8,
            255,
        ]);
    }
    let mut image = Image::new(256, 256, true, pixels);
    embed(&mut image, &bytes, p.held()).expect("the payload fits one tile");
    match read(&image) {
        Outcome::Recovered(r) => Payload::from_bytes(&r.record.payload).expect("the payload reads"),
        other => panic!("the embedded payload is not recovered: {other:?}"),
    }
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

fn has_key(v: &Value, key: &str) -> bool {
    match v {
        Value::Object(m) => m.contains_key(key) || m.values().any(|x| has_key(x, key)),
        Value::Array(a) => a.iter().any(|x| has_key(x, key)),
        _ => false,
    }
}

// --- embed_payload_fields ------------------------------------------------------------------------------------------

/// The names the contracts give (gui_state_contract §2, integrator_contract Part 3), each list sorted.
const TOP: [&str; 6] = ["build", "colour", "ensemble", "sim", "slice", "tier"];
const SLICE: [&str; 9] = [
    "chart", "delta", "frame", "links", "lock", "q1", "q2", "z0", "z_locked",
];
const SIM: [&str; 17] = [
    "delta_sync",
    "dt_macro",
    "eps_e",
    "eps_l",
    "escape",
    "escape_window",
    "fast_math",
    "gamma_sub",
    "integrator",
    "kernel_variant",
    "n_max",
    "quality",
    "r_close",
    "r_coll",
    "r_sub",
    "t_horizon",
    "tau",
];

fn check_fields(written: &Payload, read_back: &Payload, raw: &Value) {
    assert_eq!(
        written, read_back,
        "a field did not survive embed → extract"
    );
    assert!(!has_key(raw, "jitter_frac"), "the record has a jitter_frac");
    assert_eq!(keys(raw), TOP, "the top-level names are not the contract's");
    assert_eq!(
        keys(&raw["slice"]),
        SLICE,
        "the slice names are not the contract's"
    );
    assert_eq!(
        keys(&raw["sim"]),
        SIM,
        "the sim names are not the contract's"
    );
    assert_eq!(
        keys(&raw["ensemble"]),
        ["E", "N"],
        "the ensemble names are not E and N"
    );
    assert_eq!(
        raw["slice"]["z0"].as_array().map(Vec::len),
        Some(8),
        "z0 is not the 8-D latent"
    );
}

#[test]
fn embed_payload_fields() {
    let p = payload(FastMath::Off, shipped());
    let back = through_image(&p);
    let raw: Value = serde_json::from_slice(&p.to_bytes().unwrap()).unwrap();
    check_fields(&p, &back, &raw);
}

negative_control!(
    embed_payload_fields,
    "a record with a jitter field and a 10-component z0 must fail the check",
    expected = "the record has a jitter_frac",
    {
        let p = payload(FastMath::Off, shipped());
        let mut raw: Value = serde_json::from_slice(&p.to_bytes().unwrap()).unwrap();
        raw["ensemble"]["jitter_frac"] = json!(0.1);
        check_fields(&p, &p, &raw)
    }
);

#[test]
fn embed_payload_refuses_jitter_and_a_ten_component_z0_on_read() {
    let p = payload(FastMath::Off, shipped());
    let raw: Value = serde_json::from_slice(&p.to_bytes().unwrap()).unwrap();
    let mut jitter = raw.clone();
    jitter["sim"]["jitter_frac"] = json!(0.1);
    assert!(Payload::from_bytes(&serde_json::to_vec(&jitter).unwrap()).is_err());
    let mut ten = raw;
    ten["slice"]["z0"] = json!(vec![0.0_f64; 10]);
    assert!(Payload::from_bytes(&serde_json::to_vec(&ten).unwrap()).is_err());
}

negative_control!(
    embed_payload_refuses_jitter_and_a_ten_component_z0_on_read,
    "a payload with neither defect must be read, so the refusal test's assertion fails",
    expected = "assertion failed",
    {
        let p = payload(FastMath::Off, shipped());
        assert!(Payload::from_bytes(&p.to_bytes().unwrap()).is_err());
    }
);

#[test]
fn embed_payload_refuses_a_non_finite_number() {
    let mut p = payload(FastMath::Off, shipped());
    assert!(p.to_bytes().is_ok());
    p.sim.r_coll = f64::NAN;
    let e = p.to_bytes().expect_err("a NaN is embedded");
    assert!(e.to_string().contains("r_coll"), "{e}");
}

negative_control!(
    embed_payload_refuses_a_non_finite_number,
    "a payload of finite numbers must not be refused, so expecting a refusal fails",
    expected = "a NaN is embedded",
    {
        let p = payload(FastMath::Off, shipped());
        p.to_bytes().expect_err("a NaN is embedded");
    }
);

// --- embed_build_hash_refusal --------------------------------------------------------------------------------------

fn reader<'a>(
    decoder: &'a str,
    schema: &'a str,
    has: &'a dyn Fn(&str, &str) -> bool,
) -> Reader<'a> {
    Reader {
        decoder,
        schema,
        entry: &registry_entry,
        has_occupant: has,
    }
}

fn check_refusal(record: &Payload, reading: &Reader<'_>, want: Option<&str>) {
    match (record.recreate(reading), want) {
        (Ok(_), None) => {}
        (Err(e), Some(text)) => assert!(
            e.to_string().contains(text),
            "the refusal does not say `{text}`: {e}"
        ),
        (Ok(_), Some(_)) => panic!("the record was recreated, not refused"),
        (Err(e), None) => panic!("the record was refused: {e}"),
    }
}

#[test]
fn embed_build_hash_refusal() {
    let p = through_image(&payload(FastMath::Off, shipped()));
    let any = |_: &str, _: &str| true;
    check_refusal(&p, &reader(WRITER, SCHEMA, &any), None);
    check_refusal(
        &p,
        &reader("00000000000000ff", SCHEMA, &any),
        Some("the decoder changed"),
    );
    // A schema change that leaves the links alone refuses nothing; the stored payload is not reused.
    let across = p
        .recreate(&reader(WRITER, "00000000000000ee", &any))
        .expect("links unchanged");
    assert!(
        !across.reuse_stored,
        "a stored payload reused across a schema change"
    );
    assert!(
        p.recreate(&reader(WRITER, SCHEMA, &any))
            .unwrap()
            .reuse_stored
    );
    assert!(matches!(
        p.recreate(&reader("00000000000000ff", SCHEMA, &any)),
        Err(Refusal::DecoderChanged { .. })
    ));
}

negative_control!(
    embed_build_hash_refusal,
    "a reader of the same decoder does not refuse, so a check that wants a refusal must fail",
    expected = "the record was recreated, not refused",
    {
        let p = payload(FastMath::Off, shipped());
        let any = |_: &str, _: &str| true;
        check_refusal(
            &p,
            &reader(WRITER, SCHEMA, &any),
            Some("the decoder changed"),
        )
    }
);

// --- embed_fast_math -----------------------------------------------------------------------------------------------

fn check_fast_math(written: FastMath, restored: FastMath) {
    let back = through_image(&payload(written, shipped()));
    assert_eq!(
        back.sim.fast_math, written,
        "embed → extract changed fast-math"
    );
    let any = |_: &str, _: &str| true;
    let r = back
        .recreate(&reader(WRITER, SCHEMA, &any))
        .expect("recreates");
    assert_eq!(
        r.fast_math, restored,
        "recreation restored the other fast-math setting"
    );
}

#[test]
fn embed_fast_math() {
    check_fast_math(FastMath::Off, FastMath::Off);
    check_fast_math(FastMath::On, FastMath::On);
}

negative_control!(
    embed_fast_math,
    "a record with fast-math on recreated as off must fail",
    expected = "recreation restored the other fast-math setting",
    check_fast_math(FastMath::On, FastMath::Off)
);

// --- embed_colour_spec ---------------------------------------------------------------------------------------------

fn registry_has(kind: &str, id: &str) -> bool {
    let slot = match kind {
        "combiner" => Kind::Combiner,
        "post" => Kind::Map,
        "colour" => Kind::Map,
        "brightness" => Kind::Map,
        "source" => Kind::Source,
        _ => Kind::Out,
    };
    registry::named(slot, id).is_ok()
}

fn check_colour(p: &Payload, wants_source: bool, wants_fallback: Option<&str>) {
    assert_eq!(
        p.held() == Held::Source,
        wants_source,
        "the payload's source flag is wrong"
    );
    assert_eq!(
        p.colour
            .iter()
            .flat_map(|c| &c.nodes)
            .any(|n| n.source.is_some()),
        wants_source,
        "the payload's nodes disagree with the source flag"
    );
    let r = p
        .recreate(&reader(WRITER, SCHEMA, &registry_has))
        .expect("recreates");
    match wants_fallback {
        None => assert!(
            r.fallbacks.is_empty(),
            "a known id fell back: {:?}",
            r.fallbacks
        ),
        Some(id) => {
            let f = r
                .fallbacks
                .first()
                .expect("no fallback notice for an unknown id");
            assert!(matches!(f, Fallback::Unknown { unknown, .. } if unknown == id));
            assert!(
                f.to_string().contains(id),
                "the notice does not name the id"
            );
        }
    }
}

#[test]
fn embed_colour_spec() {
    let default = payload(FastMath::Off, shipped());
    check_colour(&default, false, None);
    check_colour(&through_image(&default), false, None);

    let mut ejected = shipped();
    ejected.push(node(
        2,
        "post",
        None,
        Some("fn post(c: vec3<f32>) -> vec3<f32> { return c; }"),
    ));
    let with_source = payload(FastMath::Off, ejected);
    let back = through_image(&with_source);
    check_colour(&back, true, None);
    assert!(back.colour.unwrap().nodes[2].source.is_some());

    let mut unknown = shipped();
    unknown.push(node(
        2,
        "post",
        Some("no_such_post_from_a_later_build"),
        None,
    ));
    check_colour(
        &through_image(&payload(FastMath::Off, unknown)),
        false,
        Some("no_such_post_from_a_later_build"),
    );
}

negative_control!(
    embed_colour_spec,
    "an unknown id checked as if known must fail for want of a fallback notice",
    expected = "a known id fell back",
    {
        let mut unknown = shipped();
        unknown.push(node(
            2,
            "post",
            Some("no_such_post_from_a_later_build"),
            None,
        ));
        check_colour(&payload(FastMath::Off, unknown), false, None)
    }
);

// --- embed_payload_tiers -------------------------------------------------------------------------------------------

/// A shipped graph with one custom node.
fn custom() -> Payload {
    let mut nodes = shipped();
    nodes.push(node(2, "post", None, Some("fn post() {}")));
    payload(FastMath::Off, nodes)
}

fn check_cut(whole: &Payload, upto: Held, flagged: Held, missing: Option<&Fallback>) {
    let tiers = whole.tiered().expect("the payload serialises");
    let json = tiers.upto(upto).expect("a custom node gives every tier");
    let record = Record {
        flags: Flags {
            variant: Variant::Tiled,
            tiers: flagged,
        },
        n_records: 1,
        payload: compress(json),
    };
    let cut = payload_of(&record).expect("the record's flags are its payload's");
    assert_eq!(cut.held(), upto);
    assert_eq!(
        (&cut.build, &cut.slice, &cut.sim, cut.ensemble, &cut.tier),
        (
            &whole.build,
            &whole.slice,
            &whole.sim,
            whole.ensemble,
            &whole.tier
        ),
        "the physics is cut"
    );
    let r = cut
        .recreate(&reader(WRITER, SCHEMA, &registry_has))
        .expect("recreates");
    assert_eq!(r.fallbacks.first(), missing, "what is said to be missing");
}

#[test]
fn embed_payload_tiers() {
    let whole = custom();
    let no_source = Fallback::NoSource {
        node: 2,
        kind: "post".to_owned(),
    };
    check_cut(&whole, Held::Source, Held::Source, None);
    check_cut(&whole, Held::View, Held::View, Some(&no_source));
    check_cut(&whole, Held::Colour, Held::Colour, Some(&no_source));
    check_cut(
        &whole,
        Held::Physics,
        Held::Physics,
        Some(&Fallback::NoColour),
    );
    let shipped = payload(FastMath::Off, shipped());
    assert_eq!(shipped.held(), Held::View);
    assert_eq!(
        shipped
            .cut(Held::Colour)
            .recreate(&reader(WRITER, SCHEMA, &registry_has))
            .expect("recreates")
            .fallbacks,
        [Fallback::NoView]
    );
}

negative_control!(
    embed_payload_tiers,
    "a record flagged with a tier its payload does not hold must be refused",
    expected = "the record's flags are its payload's",
    check_cut(&custom(), Held::Physics, Held::Colour, None)
);

// --- embed_escape_and_chart ----------------------------------------------------------------------------------------
//
// Pass: each of the five rules ids with the stop option off and on, and a chart given by a definition with an edge
// override, survive embed → extract in the image, every field equal; and a record with no `build.format` is refused by
// the name of the format before any field is read. The control reads back a payload with the rule dropped.

const RULES: [&str; 5] = [
    "fewbody",
    "closure",
    "energy_floor",
    "distance_floor",
    "chazy",
];

fn check_escape(written: &Payload, read_back: &Payload) {
    assert_eq!(
        written.sim.escape, read_back.sim.escape,
        "the escape group did not survive embed → extract"
    );
}

#[test]
fn embed_escape_rules() {
    for rule in RULES {
        for stop in [false, true] {
            let mut p = payload(FastMath::Off, shipped());
            p.sim.escape = Escape {
                rule: rule.to_owned(),
                params: BTreeMap::new(),
                stop_on_escape: stop,
            };
            check_escape(&p, &through_image(&p));
        }
    }
}

negative_control!(
    embed_escape_rules,
    "a record read back with the rule dropped must fail the check",
    expected = "the escape group did not survive",
    {
        let mut p = payload(FastMath::Off, shipped());
        p.sim.escape.rule = "chazy".to_owned();
        let mut back = through_image(&p);
        back.sim.escape.rule = "fewbody".to_owned();
        check_escape(&p, &back)
    }
);

fn check_definition(written: &Payload, read_back: &Payload) {
    assert_eq!(
        written.slice.chart, read_back.slice.chart,
        "the chart's definition did not survive embed → extract"
    );
}

#[test]
fn embed_chart_definition() {
    let mut p = payload(FastMath::Off, shipped());
    p.slice.chart.id = "builder".to_owned();
    p.slice.chart.definition = Some(json!({"builder":{"slice":["0000000000000000"]}}));
    p.slice.chart.edges = [[None, None], [None, Some("clamp".to_owned())]];
    check_definition(&p, &through_image(&p));
}

negative_control!(
    embed_chart_definition,
    "a record that kept only the chart's id must fail the check",
    expected = "the chart's definition did not survive",
    {
        let mut p = payload(FastMath::Off, shipped());
        p.slice.chart.id = "builder".to_owned();
        p.slice.chart.definition = Some(json!({"builder":{}}));
        let mut back = through_image(&p);
        back.slice.chart.definition = None;
        check_definition(&p, &back)
    }
);

#[test]
fn embed_older_format_is_refused_by_name() {
    let p = payload(FastMath::Off, shipped());
    let mut raw: Value = serde_json::from_slice(&p.to_bytes().unwrap()).unwrap();
    raw["build"].as_object_mut().unwrap().remove("format");
    let e = Payload::from_bytes(&serde_json::to_vec(&raw).unwrap())
        .expect_err("a record with no format is read");
    let text = e.to_string();
    assert!(
        text.contains("principia-image-record-v1") && text.contains(FORMAT),
        "the older record is not refused by name: {text}"
    );
}

negative_control!(
    embed_older_format_is_refused_by_name,
    "a record of this build's format is read, so expecting a refusal must fail",
    expected = "a record with no format is read",
    {
        let p = payload(FastMath::Off, shipped());
        Payload::from_bytes(&p.to_bytes().unwrap()).expect_err("a record with no format is read");
    }
);
