//! The canonical serialisation, JCS (RFC 8785; gui_state_contract §2, R-309, R-318, R-322; REQ-TOOL-145): RFC 8785's
//! published test vectors byte for byte, its number samples, −0.0 written `0`, a u64 field always a string and every
//! other number a number, each form of serde's data model, the refusals, and the skeleton's `SimConfig` and
//! `RenderState`. Each test registers its negative control (R-176).
//!
//! The vectors in `jcs/` are RFC 8785's published test data (its Appendix I, the JCS development portal's
//! `testdata/input` and `testdata/output`), each output the canonical form of its input. The number samples are RFC 8785
//! Appendix B, Table 1. Its helpers' numbers are test inputs, not register constants (REQ-SYS-082).

use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;
use serde_json::Value;

use crate::contract::canonical::{self, format_f64, json_to_string};
use crate::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use crate::contract::sim_config::{
    Chart, ChartId, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Window, Z_Q3,
};

// ----- RFC 8785's published test vectors -----

/// Each vector's name, its input JSON and its canonical output, byte for byte.
fn vectors() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "arrays",
            include_str!("jcs/arrays.input.json"),
            include_str!("jcs/arrays.output.json"),
        ),
        (
            "french",
            include_str!("jcs/french.input.json"),
            include_str!("jcs/french.output.json"),
        ),
        (
            "structures",
            include_str!("jcs/structures.input.json"),
            include_str!("jcs/structures.output.json"),
        ),
        (
            "unicode",
            include_str!("jcs/unicode.input.json"),
            include_str!("jcs/unicode.output.json"),
        ),
        (
            "values",
            include_str!("jcs/values.input.json"),
            include_str!("jcs/values.output.json"),
        ),
        (
            "weird",
            include_str!("jcs/weird.input.json"),
            include_str!("jcs/weird.output.json"),
        ),
    ]
}

fn check_vectors(canonicalise: impl Fn(&Value) -> String) {
    for (name, input, output) in vectors() {
        let value: Value = serde_json::from_str(input).expect("a vector's input is not JSON");
        assert_eq!(
            canonicalise(&value).as_bytes(),
            output.as_bytes(),
            "the {name} vector is not serialised byte for byte"
        );
    }
}

#[test]
fn canonical_jcs_rfc8785_vectors() {
    check_vectors(|v| json_to_string(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_rfc8785_vectors,
    "serde_json's own text (UTF-8 key order, its number format) must fail the vectors",
    expected = "is not serialised byte for byte",
    check_vectors(|v| serde_json::to_string(v).unwrap())
);

/// RFC 8785 §3.2.3's sorting sample: the values in the order the members must take, by their names' UTF-16 code
/// units; and §3.2.4's sample, the bytes of the `values` vector's canonical form.
fn check_sorting_and_bytes(canonicalise: impl Fn(&Value) -> String) {
    let sample: Value = serde_json::from_str(
        r#"{
            "€": "Euro Sign",
            "\r": "Carriage Return",
            "דּ": "Hebrew Letter Dalet With Dagesh",
            "1": "One",
            "😀": "Emoji: Grinning Face",
            "\u0080": "Control",
            "ö": "Latin Small Letter O With Diaeresis"
        }"#,
    )
    .unwrap();
    let text = canonicalise(&sample);
    let order = [
        "Carriage Return",
        "One",
        "Control",
        "Latin Small Letter O With Diaeresis",
        "Euro Sign",
        "Emoji: Grinning Face",
        "Hebrew Letter Dalet With Dagesh",
    ];
    let at: Vec<usize> = order
        .iter()
        .map(|v| text.find(&format!("\"{v}\"")).expect("a value is missing"))
        .collect();
    assert!(
        at.windows(2).all(|w| w[0] < w[1]),
        "the members are not in UTF-16 code-unit order: {text}"
    );
    let values: Value =
        serde_json::from_str(include_str!("jcs/values.input.json")).expect("not JSON");
    let hex = "7b 22 6c 69 74 65 72 61 6c 73 22 3a 5b 6e 75 6c 6c 2c 74 72 \
               75 65 2c 66 61 6c 73 65 5d 2c 22 6e 75 6d 62 65 72 73 22 3a \
               5b 33 33 33 33 33 33 33 33 33 2e 33 33 33 33 33 33 33 2c 31 \
               65 2b 33 30 2c 34 2e 35 2c 30 2e 30 30 32 2c 31 65 2d 32 37 \
               5d 2c 22 73 74 72 69 6e 67 22 3a 22 e2 82 ac 24 5c 75 30 30 \
               30 66 5c 6e 41 27 42 5c 22 5c 5c 5c 5c 5c 22 2f 22 7d";
    let bytes: Vec<u8> = hex
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    assert_eq!(
        canonicalise(&values).into_bytes(),
        bytes,
        "§3.2.4's bytes differ"
    );
}

#[test]
fn canonical_jcs_rfc8785_sorting_and_bytes() {
    check_sorting_and_bytes(|v| json_to_string(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_rfc8785_sorting_and_bytes,
    "UTF-8 byte order puts U+FB33 before the emoji, and must fail",
    expected = "the members are not in UTF-16 code-unit order",
    check_sorting_and_bytes(|v| serde_json::to_string(v).unwrap())
);

// ----- RFC 8785 Appendix B: number serialisation samples -----

/// Each sample's IEEE 754 bits and its JSON text (RFC 8785 Appendix B, Table 1); NaN and Infinity, which have none,
/// are [`refusals`]'.
fn number_samples() -> Vec<(u64, &'static str)> {
    vec![
        (0x0000_0000_0000_0000, "0"),
        (0x8000_0000_0000_0000, "0"),
        (0x0000_0000_0000_0001, "5e-324"),
        (0x8000_0000_0000_0001, "-5e-324"),
        (0x7fef_ffff_ffff_ffff, "1.7976931348623157e+308"),
        (0xffef_ffff_ffff_ffff, "-1.7976931348623157e+308"),
        (0x4340_0000_0000_0000, "9007199254740992"),
        (0xc340_0000_0000_0000, "-9007199254740992"),
        (0x4430_0000_0000_0000, "295147905179352830000"),
        (0x44b5_2d02_c7e1_4af5, "9.999999999999997e+22"),
        (0x44b5_2d02_c7e1_4af6, "1e+23"),
        (0x44b5_2d02_c7e1_4af7, "1.0000000000000001e+23"),
        (0x444b_1ae4_d6e2_ef4e, "999999999999999700000"),
        (0x444b_1ae4_d6e2_ef4f, "999999999999999900000"),
        (0x444b_1ae4_d6e2_ef50, "1e+21"),
        (0x3eb0_c6f7_a0b5_ed8c, "9.999999999999997e-7"),
        (0x3eb0_c6f7_a0b5_ed8d, "0.000001"),
        (0x41b3_de43_5555_5553, "333333333.3333332"),
        (0x41b3_de43_5555_5554, "333333333.33333325"),
        (0x41b3_de43_5555_5555, "333333333.3333333"),
        (0x41b3_de43_5555_5556, "333333333.3333334"),
        (0x41b3_de43_5555_5557, "333333333.33333343"),
        (0xbecb_f647_612f_3696, "-0.0000033333333333333333"),
        (0x4314_3ff3_c1cb_0959, "1424953923781206.2"),
    ]
}

fn check_number_samples(format: impl Fn(f64) -> String) {
    for (bits, text) in number_samples() {
        let value = f64::from_bits(bits);
        assert_eq!(
            format(value),
            text,
            "{bits:016x} is not in JCS's number format"
        );
    }
}

#[test]
fn canonical_jcs_number_samples() {
    check_number_samples(|v| format_f64(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_number_samples,
    "ryu's own layout (0.0, 1e23) must fail JCS's number format",
    expected = "is not in JCS's number format",
    check_number_samples(|v| ryu::Buffer::new().format_finite(v).to_owned())
);

/// Each layout boundary of ECMAScript's Number-to-String (RFC 8785 §3.2.2.3), beside Appendix B's samples.
fn boundaries() -> Vec<(f64, &'static str)> {
    vec![
        (1.0, "1"),
        (-2.5, "-2.5"),
        (1e20, "100000000000000000000"),
        (1.5e20, "150000000000000000000"),
        (1e21, "1e+21"),
        (123.456, "123.456"),
        (1e-6, "0.000001"),
        (1.5e-6, "0.0000015"),
        (1e-7, "1e-7"),
        (1.5e-7, "1.5e-7"),
        (0.1, "0.1"),
        (1e16, "10000000000000000"),
    ]
}

fn check_boundaries(format: impl Fn(f64) -> String) {
    for (value, text) in boundaries() {
        assert_eq!(
            format(value),
            text,
            "{value:e} is not in JCS's number format"
        );
    }
}

#[test]
fn canonical_jcs_number_boundaries() {
    check_boundaries(|v| format_f64(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_number_boundaries,
    "Rust's Display layout (1e21 written out, no exponent sign) must fail JCS's number format",
    expected = "is not in JCS's number format",
    check_boundaries(|v| format!("{v}"))
);

/// Every value's text reads back to the same double: 20 000 finite bit patterns from a fixed generator. (−0.0 reads
/// back as 0, which R-318 accepts.)
fn check_read_back(format: impl Fn(f64) -> String) {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut checked = 0;
    while checked < 20_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let value = f64::from_bits(state);
        if !value.is_finite() {
            continue;
        }
        checked += 1;
        let text = format(value);
        let back: f64 = serde_json::from_str(&text).expect("not a JSON number");
        assert_eq!(
            back.to_bits(),
            value.to_bits(),
            "{value:e} is written {text}, which does not read back to it"
        );
    }
}

#[test]
fn canonical_jcs_numbers_read_back() {
    check_read_back(|v| format_f64(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_numbers_read_back,
    "six significant digits must fail to read back",
    expected = "which does not read back to it",
    check_read_back(|v| format!("{v:.5e}"))
);

// ----- R-322: a u64 field is always a string; every other number a number -----

/// A seed and other numeric fields, declared out of key order.
#[derive(Serialize)]
struct Seeded {
    seed: u64,
    count: i64,
    small: u32,
    neg: i8,
    scale: f64,
    narrow: f32,
}

fn seeded(seed: u64) -> Seeded {
    Seeded {
        seed,
        count: 7,
        small: 3,
        neg: -4,
        scale: -0.0,
        narrow: 0.5,
    }
}

fn check_per_field(serialise: impl Fn(&Seeded) -> String) {
    for (seed, text) in [
        (
            0,
            r#"{"count":7,"narrow":0.5,"neg":-4,"scale":0,"seed":"0","small":3}"#,
        ),
        (
            (1u64 << 53) + 1,
            r#"{"count":7,"narrow":0.5,"neg":-4,"scale":0,"seed":"9007199254740993","small":3}"#,
        ),
        (
            u64::MAX,
            r#"{"count":7,"narrow":0.5,"neg":-4,"scale":0,"seed":"18446744073709551615","small":3}"#,
        ),
    ] {
        assert_eq!(
            serialise(&seeded(seed)),
            text,
            "a u64 field is not a string, or another number not a number"
        );
    }
}

#[test]
fn canonical_jcs_u64_field_is_a_string() {
    check_per_field(|v| canonical::to_string(v).unwrap());
}

validation::negative_control!(
    canonical_jcs_u64_field_is_a_string,
    "the per-value reading (a number up to 2^53) must fail the per-field rule",
    expected = "a u64 field is not a string",
    check_per_field(|v| {
        canonical::to_string(v)
            .unwrap()
            .replace(r#""seed":"0""#, r#""seed":0"#)
    })
);

// ----- each form of serde's data model -----

#[derive(Serialize)]
struct Unit;

#[derive(Serialize)]
struct Newtype(u8);

#[derive(Serialize)]
struct Pair(i8, bool);

/// Fields declared out of key order.
#[derive(Serialize)]
struct Fields {
    b: u16,
    a: i16,
}

#[derive(Serialize)]
enum Variant {
    Plain,
    Wrap(u32),
    Tuple(u8, u8),
    Named { z: i32, y: i64 },
    WrapF(f64),
    TupleF(u8, f64),
    NamedF { x: f64 },
}

#[derive(Serialize)]
enum KeyName {
    Beta,
    Alpha,
}

/// Bytes, as serde's `serialize_bytes` gives them.
struct Raw(&'static [u8]);

impl Serialize for Raw {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(self.0)
    }
}

/// A map whose entries arrive in the order given, as a hash map's may.
struct Entries<K, V>(Vec<(K, V)>);

impl<K: Serialize, V: Serialize> Serialize for Entries<K, V> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// A map that sends a value before any key.
struct ValueFirst;

impl Serialize for ValueFirst {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;
        map.serialize_value(&1u8)?;
        map.end()
    }
}

fn to<T: Serialize + ?Sized>(value: &T) -> String {
    canonical::to_string(value).expect("no canonical form")
}

fn err<T: Serialize + ?Sized>(value: &T) -> String {
    match canonical::to_string(value) {
        Ok(text) => text,
        Err(e) => format!("error: {e}"),
    }
}

fn skeleton() -> (SimConfig, RenderState) {
    (
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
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

/// Each value's text, and the canonical text it must be.
fn cases() -> Vec<(String, &'static str)> {
    let (sim, render) = skeleton();
    vec![
        (to(&true), "true"),
        (to(&false), "false"),
        (
            to(&third_body_chart([3.0, 4.0, 5.0])),
            r#"{"id":{"third_body":{"masses":[0.25,0.3333333333333333,0.4166666666666667]}},"lz_star":null,"mapping":["warped","warped"],"window":{"centre":[0.5,0.5],"half":[0.5,0.5]}}"#,
        ),
        (to(&-8i8), "-8"),
        (to(&-16i16), "-16"),
        (to(&-32i32), "-32"),
        (to(&-(1i64 << 53)), "-9007199254740992"),
        (to(&i64::MIN), "-9223372036854776000"),
        (to(&8u8), "8"),
        (to(&16u16), "16"),
        (to(&32u32), "32"),
        (to(&u64::MAX), r#""18446744073709551615""#),
        (to(&0.1f32), "0.10000000149011612"),
        (to(&-0.0f32), "0"),
        (to(&-2.5f64), "-2.5"),
        (to(&1e30f64), "1e+30"),
        (to(&'é'), "\"é\""),
        (to(&'"'), r#""\"""#),
        (
            to("a\"b\\c\u{8}\t\n\u{c}\r\u{1}\u{1f}\u{7f} é/"),
            "\"a\\\"b\\\\c\\b\\t\\n\\f\\r\\u0001\\u001f\u{7f} é/\"",
        ),
        (to(&Raw(&[0, 255])), "[0,255]"),
        (to(&None::<u8>), "null"),
        (to(&Some(3u8)), "3"),
        (to(&Some(3u64)), r#""3""#),
        (to(&()), "null"),
        (to(&Unit), "null"),
        (to(&Variant::Plain), r#""Plain""#),
        (to(&Newtype(7)), "7"),
        (to(&Variant::Wrap(9)), r#"{"Wrap":9}"#),
        (to(&vec![3u8, 1, 2]), "[3,1,2]"),
        (to(&Vec::<u8>::new()), "[]"),
        (to(&(1u8, "x")), r#"[1,"x"]"#),
        (to(&Pair(-1, true)), "[-1,true]"),
        (to(&Variant::Tuple(1, 2)), r#"{"Tuple":[1,2]}"#),
        (to(&Fields { b: 1, a: 2 }), r#"{"a":2,"b":1}"#),
        (
            to(&Variant::Named { z: 1, y: 2 }),
            r#"{"Named":{"y":2,"z":1}}"#,
        ),
        (
            to(&Entries(vec![
                ("é", 1),
                ("b", 2),
                ("ab", 4),
                ("a", 3),
                ("", 0),
            ])),
            r#"{"":0,"a":3,"ab":4,"b":2,"é":1}"#,
        ),
        // UTF-16 code units, not UTF-8 bytes: U+FB33 (0xFB33) sorts after U+1F600 (0xD83D 0xDE00).
        (
            to(&Entries(vec![("\u{fb33}", 1), ("\u{1f600}", 2)])),
            "{\"\u{1f600}\":2,\"\u{fb33}\":1}",
        ),
        (to(&Entries::<&str, u8>(vec![])), "{}"),
        (to(&Entries(vec![('b', 1), ('a', 2)])), r#"{"a":2,"b":1}"#),
        (
            to(&Entries(vec![(9u64, 1), (10u64, 2)])),
            r#"{"10":2,"9":1}"#,
        ),
        (
            to(&Entries(vec![(KeyName::Beta, 1), (KeyName::Alpha, 2)])),
            r#"{"Alpha":2,"Beta":1}"#,
        ),
        // A key sorts by its unescaped form: '"' (0x22) before 'a'.
        (
            to(&Entries(vec![("a", 1), ("\"q", 2)])),
            r#"{"\"q":2,"a":1}"#,
        ),
        (
            to(&Entries(vec![("outer", Entries(vec![("z", 1), ("m", 2)]))])),
            r#"{"outer":{"m":2,"z":1}}"#,
        ),
        (
            to(&sim),
            r#"{"chart":{"id":"latent","lz_star":null,"mapping":["warped","warped"],"window":{"centre":[0.5,0.5],"half":[0.5,0.5]}},"collision":{"r_coll":0.001},"escape":{"params":{},"rule":"fewbody","stop_on_escape":false},"fast_math":"off","horizon":{"delta_sync":0.125,"t":0},"integrator":{"regularisation":"heggie","stepper":"rk4"},"kernel_variant":"physics","links":{"alpha":{"id":"sigmoid_alpha","params":{}},"beta":{"id":"periodic_beta","params":{}},"mass":{"id":"softmax_tanh","params":{"mu_max":5}},"momenta":{"id":"sigmoid_q","params":{"q_max":2}}},"lock":{"locked":false,"z_locked":[0,0,0,0,0,0,0,0]},"plane":{"q1":[0,0,0,0,0,0,0,0],"q2":[0,0,0,0,0,0,0,0],"z0":[0,0,0,0,0,0,0,0]},"quality":{"checkerboard":"permanent","ftle":false,"spread_copy":false,"tau":0.01},"slice":{"frame":{"normal":5,"tau1":0,"tau2":0,"tilt_map":"sheet","tilt_x":5,"tilt_y":5}}}"#,
        ),
        (
            to(&render),
            r#"{"debug_view":false,"hover":{"at":null},"overlays":{"burrau_lattice":false,"cache_state":false,"cancelled_quads":false,"chart_outline":true,"clamped_saturated":false,"class_edges":false,"depth_colouring":false,"energy_drift":false,"forbidden_region":false,"grid":false,"nan_invalid_pixels":false,"priority_heatmap":false,"quad_labels":false,"quad_lines":false,"queue_ranks":false,"split_merge_activity":false,"substep_cap_hits":false,"substep_density":false,"t_end_contours":false,"texel_grid":false,"unresolved":false},"palette":{},"playhead":{"t":0},"stain_graph":{"nodes":[{"id":0,"kind":"out","occupant":"none","params":{}}],"wires":[]}}"#,
        ),
    ]
}

/// The sim key's chart group naming the third-body plane of the mass ratio `m`, built the way a caller builds it.
fn third_body_chart(m: [f64; 3]) -> Chart {
    Chart {
        id: ChartId::third_body(m).expect("positive masses"),
        window: Window::SQUARE,
        mapping: Default::default(),
        lz_star: None,
    }
}

fn check_texts(cases: &[(String, &str)]) {
    for (got, want) in cases {
        assert_eq!(got.as_str(), *want, "not the canonical text");
    }
}

#[test]
fn canonical_jcs_each_form_has_its_text() {
    check_texts(&cases());
}

validation::negative_control!(
    canonical_jcs_each_form_has_its_text,
    "serde_json's declaration-order text must fail the canonical-text check",
    expected = "not the canonical text",
    check_texts(&[(
        serde_json::to_string(&Fields { b: 1, a: 2 }).unwrap(),
        r#"{"a":2,"b":1}"#
    )])
);

/// A chart id has one spelling: 3:4:5 and 6:8:10 are one key, the text reads back to the same chart, and a latent key
/// names its id as `"latent"`, never leaving it out.
fn check_chart_id_spelling(normalise: bool) {
    let key = |m: [f64; 3]| {
        let id = match normalise {
            true => ChartId::third_body(m).expect("positive masses"),
            false => ChartId::ThirdBody { masses: m },
        };
        to(&Chart {
            id,
            window: Window::SQUARE,
            mapping: Default::default(),
            lz_star: None,
        })
    };
    assert_eq!(
        key([3.0, 4.0, 5.0]),
        key([6.0, 8.0, 10.0]),
        "two spellings of one chart id"
    );
    let chart = third_body_chart([3.0, 4.0, 5.0]);
    let back: Chart = serde_json::from_str(&to(&chart)).expect("the text reads back");
    assert_eq!(back, chart, "the chart id does not read back");
    let latent = to(&Chart {
        id: ChartId::Latent,
        window: Window::SQUARE,
        mapping: Default::default(),
        lz_star: None,
    });
    assert!(
        latent.contains(r#""id":"latent""#),
        "a latent key does not name its id: {latent}"
    );
    assert!(
        ChartId::third_body([1.0, 0.0, 1.0]).is_none()
            && ChartId::third_body([1.0, f64::NAN, 1.0]).is_none(),
        "a mass that is not positive and finite made an id"
    );
}

#[test]
fn canonical_chart_id_has_one_spelling() {
    check_chart_id_spelling(true);
}

validation::negative_control!(
    canonical_chart_id_has_one_spelling,
    "masses held as the ratio typed, not normalised",
    expected = "two spellings of one chart id",
    check_chart_id_spelling(false)
);

// ----- what has no canonical form -----

/// Values with no canonical form, and the start of each refusal.
fn refusals() -> Vec<(String, &'static str)> {
    let json = |text: &str| {
        let value: Value = serde_json::from_str(text).unwrap();
        json_to_string(&value).unwrap_or_else(|e| format!("error: {e}"))
    };
    vec![
        (err(&f64::NAN), "error: NaN has no JSON form"),
        (err(&f32::INFINITY), "error: inf has no JSON form"),
        (
            err(&[1.0, f64::NEG_INFINITY]),
            "error: -inf has no JSON form",
        ),
        (err(&Some(f64::NAN)), "error: NaN"),
        (err(&Variant::WrapF(f64::NAN)), "error: NaN"),
        (err(&Variant::TupleF(1, f64::NAN)), "error: NaN"),
        (err(&Variant::NamedF { x: f64::NAN }), "error: NaN"),
        (err(&(1u8, f64::NAN)), "error: NaN"),
        (err(&Entries(vec![("a", f64::NAN)])), "error: NaN"),
        (
            err(&((1i64 << 53) + 1)),
            "error: 9007199254740993 is not exactly an IEEE 754 double",
        ),
        (
            err(&i64::MAX),
            "error: 9223372036854775807 is not exactly an IEEE 754 double",
        ),
        (
            json("9007199254740993"),
            "error: 9007199254740993 is not exactly an IEEE 754 double",
        ),
        (
            json("[-9007199254740993]"),
            "error: -9007199254740993 is not exactly an IEEE 754 double",
        ),
        (
            err(&Entries(vec![(1u8, 1u8)])),
            "error: a map key must be a string, not 1",
        ),
        (
            err(&Entries(vec![(true, 1u8)])),
            "error: a map key must be a string",
        ),
        (
            err(&Entries(vec![("a", 1), ("b", 2), ("a", 3)])),
            "error: the key \"a\" appears twice",
        ),
        (
            err(&ValueFirst),
            "error: a map value arrived before its key",
        ),
    ]
}

fn check_refused(cases: &[(String, &str)]) {
    for (got, want) in cases {
        assert!(got.starts_with(want), "{got:?} is not refused as {want:?}");
    }
}

#[test]
fn canonical_jcs_refuses_what_has_no_form() {
    check_refused(&refusals());
}

validation::negative_control!(
    canonical_jcs_refuses_what_has_no_form,
    "a finite value must fail the refusal check",
    expected = "is not refused",
    check_refused(&[(err(&1.0f64), "error: NaN")])
);

// ----- the skeleton: the same bytes twice, and read back -----

/// Two serialisations of the skeleton are the same bytes, and the text reads back to the same values and writes the
/// same text again.
fn check_round_trip(sim_text: &str, render_text: &str) {
    let (sim0, render0) = skeleton();
    let (sim1, render1) = skeleton();
    assert_eq!(
        (to(&sim0).into_bytes(), to(&render0).into_bytes()),
        (to(&sim1).into_bytes(), to(&render1).into_bytes()),
        "the same state is not the same bytes"
    );
    let sim: SimConfig = serde_json::from_str(sim_text).expect("not a SimConfig");
    let render: RenderState = serde_json::from_str(render_text).expect("not a RenderState");
    assert_eq!(
        (&sim, &render),
        (&sim0, &render0),
        "the text does not read back to the same values"
    );
    assert_eq!(
        (to(&sim), to(&render)),
        (sim_text.to_owned(), render_text.to_owned()),
        "the text does not round-trip"
    );
}

#[test]
fn canonical_jcs_skeleton_round_trips() {
    let (sim, render) = skeleton();
    check_round_trip(&to(&sim), &to(&render));
}

validation::negative_control!(
    canonical_jcs_skeleton_round_trips,
    "a text in another key order must fail the round trip",
    expected = "the text does not round-trip",
    check_round_trip(
        r#"{"slice":{"frame":{"normal":5,"tau1":0,"tau2":0,"tilt_map":"sheet","tilt_x":5,"tilt_y":5}},"chart":{"id":"latent","lz_star":null,"mapping":["warped","warped"],"window":{"centre":[0.5,0.5],"half":[0.5,0.5]}},"collision":{"r_coll":0.001},"escape":{"params":{},"rule":"fewbody","stop_on_escape":false},"fast_math":"off","horizon":{"delta_sync":0.125,"t":0},"integrator":{"regularisation":"heggie","stepper":"rk4"},"kernel_variant":"physics","links":{"alpha":{"id":"sigmoid_alpha","params":{}},"beta":{"id":"periodic_beta","params":{}},"mass":{"id":"softmax_tanh","params":{"mu_max":5}},"momenta":{"id":"sigmoid_q","params":{"q_max":2}}},"lock":{"locked":false,"z_locked":[0,0,0,0,0,0,0,0]},"plane":{"q1":[0,0,0,0,0,0,0,0],"q2":[0,0,0,0,0,0,0,0],"z0":[0,0,0,0,0,0,0,0]},"quality":{"checkerboard":"permanent","ftle":false,"spread_copy":false,"tau":0.01}}"#,
        r#"{"debug_view":false,"hover":{"at":null},"overlays":{"burrau_lattice":false,"cache_state":false,"cancelled_quads":false,"chart_outline":true,"clamped_saturated":false,"class_edges":false,"depth_colouring":false,"energy_drift":false,"forbidden_region":false,"grid":false,"nan_invalid_pixels":false,"priority_heatmap":false,"quad_labels":false,"quad_lines":false,"queue_ranks":false,"split_merge_activity":false,"substep_cap_hits":false,"substep_density":false,"t_end_contours":false,"texel_grid":false,"unresolved":false},"palette":{},"playhead":{"t":0},"stain_graph":{"nodes":[{"id":0,"kind":"out","occupant":"none","params":{}}],"wires":[]}}"#
    )
);

/// The canonical form against independently written vectors and properties.
mod canonical_spec_vectors {
    use std::collections::{BTreeMap, HashMap};

    use crate::contract::canonical;
    use crate::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use serde::ser::{SerializeMap, Serializer};
    use serde::Serialize;

    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: crate::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: crate::contract::sim_config::SliceFrame::along(
                    crate::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn render() -> RenderState {
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            debug_view: false,
            time_axis: None,
        }
    }

    /// The M0 skeleton's canonical text, by §2's rules (gui_state_contract §2): every group's name and every member in
    /// byte order. The plane and the lock all zero and unlocked; the horizon's `delta_sync` (1/8) and `t`; the chart's
    /// axis mappings, both `warped`; the slice frame's tilt map, Tip as sheet, and its two angles, 0; the quality group's
    /// checkerboard, Permanent, its two add-ons, off, and its `tau` (1/100). On the render side the debug view off, the hover's `at` null, the overlay set's toggles, and the stain graph's default, `OUT` alone,
    /// as `{ nodes, wires }` in id order.
    const SIM_TEXT: &str =
    "{\"chart\":{\"id\":\"latent\",\"lz_star\":null,\"mapping\":[\"warped\",\"warped\"],\"window\":{\"centre\":[0.5,0.5],\"half\":[0.5,0.5]}},\"collision\":{\"r_coll\":0.001},\"escape\":{\"params\":{},\"rule\":\"fewbody\",\"stop_on_escape\":false},\"fast_math\":\"off\",\"horizon\":{\"delta_sync\":0.125,\"t\":0},\"integrator\":{\"regularisation\":\"heggie\",\"stepper\":\"rk4\"},\"kernel_variant\":\"physics\",\"links\":{\"alpha\":{\"id\":\"sigmoid_alpha\",\"params\":{}},\"beta\":{\"id\":\"periodic_beta\",\"params\":{}},\"mass\":{\"id\":\"softmax_tanh\",\"params\":{\"mu_max\":5}},\"momenta\":{\"id\":\"sigmoid_q\",\"params\":{\"q_max\":2}}},\
\"lock\":{\"locked\":false,\"z_locked\":[0,0,0,0,0,0,0,0]},\
\"plane\":{\"q1\":[0,0,0,0,0,0,0,0],\"q2\":[0,0,0,0,0,0,0,0],\"z0\":[0,0,0,0,0,0,0,0]},\"quality\":{\"checkerboard\":\"permanent\",\"ftle\":false,\"spread_copy\":false,\"tau\":0.01},\"slice\":{\"frame\":{\"normal\":5,\"tau1\":0,\"tau2\":0,\"tilt_map\":\"sheet\",\"tilt_x\":5,\"tilt_y\":5}}}";
    const RENDER_TEXT: &str = "{\"debug_view\":false,\"hover\":{\"at\":null},\
\"overlays\":{\"burrau_lattice\":false,\"cache_state\":false,\"cancelled_quads\":false,\"chart_outline\":true,\"clamped_saturated\":false,\
\"class_edges\":false,\"depth_colouring\":false,\"energy_drift\":false,\"forbidden_region\":false,\"grid\":false,\
\"nan_invalid_pixels\":false,\"priority_heatmap\":false,\"quad_labels\":false,\"quad_lines\":false,\
\"queue_ranks\":false,\
\"split_merge_activity\":false,\"substep_cap_hits\":false,\"substep_density\":false,\"t_end_contours\":false,\
\"texel_grid\":false,\"unresolved\":false},\
\"palette\":{},\"playhead\":{\"t\":0},\
\"stain_graph\":{\"nodes\":[{\"id\":0,\"kind\":\"out\",\"occupant\":\"none\",\"params\":{}}],\"wires\":[]}}";

    fn check_skeleton(sim_text: &str, render_text: &str) {
        assert_eq!(
            sim_text, SIM_TEXT,
            "SimConfig's canonical text is not its groups in byte order"
        );
        assert_eq!(
            render_text, RENDER_TEXT,
            "RenderState's canonical text is not its groups in byte order"
        );
    }

    #[test]
    fn canonical_skeleton_text_same_bytes_twice_and_reads_back() {
        let (s1, s2) = (
            canonical::to_string(&sim()).unwrap(),
            canonical::to_string(&sim()).unwrap(),
        );
        let (r1, r2) = (
            canonical::to_string(&render()).unwrap(),
            canonical::to_string(&render()).unwrap(),
        );
        assert_eq!(
            s1.as_bytes(),
            s2.as_bytes(),
            "SimConfig twice: different bytes"
        );
        assert_eq!(
            r1.as_bytes(),
            r2.as_bytes(),
            "RenderState twice: different bytes"
        );
        check_skeleton(&s1, &r1);
        let sim_back: SimConfig = serde_json::from_str(&s1).expect("SimConfig does not read back");
        let render_back: RenderState =
            serde_json::from_str(&r1).expect("RenderState does not read back");
        assert_eq!(sim_back, sim());
        assert_eq!(render_back, render());
    }

    validation::negative_control!(
    canonical_skeleton_text_same_bytes_twice_and_reads_back,
    "the declaration-order text must fail the canonical-text check",
    expected = "is not its groups in byte order",
    check_skeleton(
        "{\"chart\":{\"id\":\"latent\",\"window\":{\"centre\":[0.5,0.5],\"half\":[0.5,0.5]},\"mapping\":[\"warped\",\"warped\"]},\"plane\":{\"z0\":[0,0,0,0,0,0,0,0],\"q1\":[0,0,0,0,0,0,0,0],\"q2\":[0,0,0,0,0,0,0,0]},\"slice\":{\"frame\":{\"normal\":5,\"tilt_x\":5,\"tilt_y\":5,\"tilt_map\":\"sheet\",\"tau1\":0,\"tau2\":0}},\
\"lock\":{\"locked\":false,\"z_locked\":[0,0,0,0,0,0,0,0]},\"links\":{\"alpha\":{\"id\":\"sigmoid_alpha\",\"params\":{}},\"beta\":{\"id\":\"periodic_beta\",\"params\":{}},\"mass\":{\"id\":\"softmax_tanh\",\"params\":{\"mu_max\":5}},\"momenta\":{\"id\":\"sigmoid_q\",\"params\":{\"q_max\":2}}},\"integrator\":{\"regularisation\":\"heggie\",\"stepper\":\"rk4\"},\
\"kernel_variant\":\"physics\",\"fast_math\":\"off\",\"horizon\":{\"delta_sync\":0.125,\"t\":0},\"collision\":{\"r_coll\":0.001},\"quality\":{\"ftle\":false,\"spread_copy\":false}}",
        RENDER_TEXT
    )
);

    /// A struct declaring its fields out of byte order, with keys that test the order's edges: a prefix before a longer
    /// key, upper case (0x41–0x5A) before `_` (0x5F) before lower case, and a multi-byte UTF-8 key after every ASCII one.
    #[derive(Serialize)]
    // The field `B` is upper case on purpose: it tests that upper case (0x42) sorts before `_` and lower case.
    #[allow(non_snake_case)]
    struct Shuffled {
        zeta: u8,
        ab: u8,
        a: u8,
        #[serde(rename = "é")]
        e_acute: u8,
        B: u8,
        _c: u8,
        a_b: u8,
        nested: Nested,
    }

    #[derive(Serialize)]
    struct Nested {
        y: Vec<Inner>,
        x: Option<u8>,
    }

    #[derive(Serialize)]
    struct Inner {
        q: bool,
        p: (),
    }

    fn shuffled() -> Shuffled {
        Shuffled {
            zeta: 1,
            ab: 2,
            a: 3,
            e_acute: 4,
            B: 5,
            _c: 6,
            a_b: 7,
            nested: Nested {
                y: vec![Inner { q: true, p: () }],
                x: None,
            },
        }
    }

    const SHUFFLED_TEXT: &str =
        "{\"B\":5,\"_c\":6,\"a\":3,\"a_b\":7,\"ab\":2,\"nested\":{\"x\":null,\
\"y\":[{\"p\":null,\"q\":true}]},\"zeta\":1,\"é\":4}";

    fn check_key_order(text: &str) {
        assert_eq!(
            text, SHUFFLED_TEXT,
            "the keys are not in ascending byte order at every depth"
        );
    }

    #[test]
    fn canonical_key_order_is_bytewise_at_every_depth() {
        check_key_order(&canonical::to_string(&shuffled()).unwrap());
        // A map's insertion order does not show: three orders of the same entries give one text.
        let entries = [
            ("delta", 4),
            ("alpha", 1),
            ("Charlie", 3),
            ("bravo", 2),
            ("alph", 0),
        ];
        let mut texts = Vec::new();
        for rotate in 0..entries.len() {
            let mut e = entries.to_vec();
            e.rotate_left(rotate);
            let map: HashMap<&str, i32> = e.iter().copied().collect();
            texts.push(canonical::to_string(&map).unwrap());
            let tree: BTreeMap<&str, i32> = e.iter().copied().collect();
            texts.push(canonical::to_string(&tree).unwrap());
        }
        for t in &texts {
            assert_eq!(
                t, "{\"Charlie\":3,\"alph\":0,\"alpha\":1,\"bravo\":2,\"delta\":4}",
                "a map's text depends on its insertion order"
            );
        }
    }

    validation::negative_control!(
        canonical_key_order_is_bytewise_at_every_depth,
        "serde_json's declaration-order text must fail the key-order check",
        expected = "not in ascending byte order",
        check_key_order(&serde_json::to_string(&shuffled()).unwrap())
    );

    /// A map that writes the same key twice: no canonical form.
    struct TwoEqualKeys;

    impl Serialize for TwoEqualKeys {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let mut m = s.serialize_map(Some(2))?;
            m.serialize_entry("k", &1)?;
            m.serialize_entry("k", &2)?;
            m.end()
        }
    }

    fn check_fails<T: Serialize>(value: &T, what: &str) {
        let got = canonical::to_string(value);
        assert!(got.is_err(), "{what} serialised canonically as {got:?}");
    }

    #[test]
    fn canonical_refuses_what_has_no_form() {
        check_fails(&TwoEqualKeys, "an object with two equal keys");
        for (v, what) in [
            (f64::NAN, "NaN"),
            (f64::INFINITY, "+inf"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            check_fails(&v, what);
            check_fails(&vec![1.0, v], &format!("{what} in an array"));
            let mut m = BTreeMap::new();
            m.insert("deep", BTreeMap::from([("x", v)]));
            check_fails(&m, &format!("{what} in a nested object"));
            check_fails(&(v as f32), &format!("{what} as f32"));
        }
    }

    validation::negative_control!(
        canonical_refuses_what_has_no_form,
        "a finite float must not be refused",
        expected = "serialised canonically",
        check_fails(&1.5f64, "1.5")
    );

    /// JCS's number format (RFC 8785 §3.2.2.3, ECMAScript's Number-to-String), by RFC 8785 Appendix B's published
    /// table: each IEEE 754 bit pattern and the text JCS writes for it. Both zeros write `0` (−0.0 serialises as 0).
    const RFC8785_NUMBERS: &[(u64, &str)] = &[
        (0x0000000000000000, "0"),
        (0x8000000000000000, "0"),
        (0x0000000000000001, "5e-324"),
        (0x8000000000000001, "-5e-324"),
        (0x7fefffffffffffff, "1.7976931348623157e+308"),
        (0xffefffffffffffff, "-1.7976931348623157e+308"),
        (0x4340000000000000, "9007199254740992"),
        (0xc340000000000000, "-9007199254740992"),
        (0x4430000000000000, "295147905179352830000"),
        (0x44b52d02c7e14af5, "9.999999999999997e+22"),
        (0x44b52d02c7e14af6, "1e+23"),
        (0x44b52d02c7e14af7, "1.0000000000000001e+23"),
        (0x444b1ae4d6e2ef4e, "999999999999999700000"),
        (0x444b1ae4d6e2ef4f, "999999999999999900000"),
        (0x444b1ae4d6e2ef50, "1e+21"),
        (0x3eb0c6f7a0b5ed8c, "9.999999999999997e-7"),
        (0x3eb0c6f7a0b5ed8d, "0.000001"),
        (0x41b3de4355555553, "333333333.3333332"),
        (0x41b3de4355555554, "333333333.33333325"),
        (0x41b3de4355555555, "333333333.3333333"),
        (0x41b3de4355555556, "333333333.3333334"),
        (0x41b3de4355555557, "333333333.33333343"),
        (0xbecbf647612f3696, "-0.0000033333333333333333"),
        (0x43143ff3c1cb0959, "1424953923781206.2"),
    ];

    fn check_rfc8785_numbers(format: impl Fn(f64) -> String) {
        for &(bits, want) in RFC8785_NUMBERS {
            let v = f64::from_bits(bits);
            let got = format(v);
            assert_eq!(
                got, want,
                "0x{bits:016x} ({v:e}) is written {got:?}, not {want:?}"
            );
        }
    }

    /// An f64 struct field's canonical text.
    fn field_text(v: f64) -> String {
        #[derive(Serialize)]
        struct F {
            v: f64,
        }
        let t = canonical::to_string(&F { v }).unwrap();
        t.strip_prefix("{\"v\":")
            .and_then(|r| r.strip_suffix('}'))
            .unwrap()
            .to_owned()
    }

    #[test]
    fn canonical_float_layout() {
        // RFC 8785 Appendix B, through a struct field as the state's floats are written, and as JSON data.
        check_rfc8785_numbers(field_text);
        check_rfc8785_numbers(|v| canonical::json_to_string(&serde_json::json!(v)).unwrap());
        // −0.0 writes 0, as f64 and as f32.
        assert_eq!(canonical::to_string(&-0.0f64).unwrap(), "0");
        assert_eq!(canonical::to_string(&-0.0f32).unwrap(), "0");
        // An f32 is the f64 it widens to, exactly, written in JCS's format.
        assert_eq!(
            canonical::to_string(&0.1f32).unwrap(),
            "0.10000000149011612"
        );
        // The format's switch points, each side: 1e21 is the first exponent form, 1e-7 the first small one.
        for (v, want) in [
            (1e20, "100000000000000000000"),
            (1e21, "1e+21"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (123.456, "123.456"),
            (1.0, "1"),
            (-2.5, "-2.5"),
            (0.1 + 0.2, "0.30000000000000004"),
        ] {
            assert_eq!(field_text(v), want, "{v:e}");
        }
    }

    validation::negative_control!(
        canonical_float_layout,
        "Rust's own float Display must fail the RFC 8785 number check",
        expected = "is written",
        check_rfc8785_numbers(|v| format!("{v}"))
    );

    /// RFC 8785's own examples, as published: §3.2.2's input and its canonical output (literals, numbers, a string with
    /// every kind of escape), and §3.2.3's sorting example, whose keys order differently by UTF-16 code units than by
    /// UTF-8 bytes (U+1F600 before U+FB33). Each output is given as its UTF-8 bytes in hex.
    const RFC8785_VECTORS: &[(&str, &str)] = &[
    (
        "{\n  \"numbers\": [333333333.33333329, 1E30, 4.50, 2e-3, 0.000000000000000000000000001],\n  \
         \"string\": \"\\u20ac$\\u000F\\u000aA'\\u0042\\u0022\\u005c\\\\\\\"\\/\",\n  \
         \"literals\": [null, true, false]\n}",
        "7b226c69746572616c73223a5b6e756c6c2c747275652c66616c73655d2c226e756d62657273223a5b3333333333333333332e33\
         3333333333332c31652b33302c342e352c302e3030322c31652d32375d2c22737472696e67223a22e282ac245c75303030665c6e\
         4127425c225c5c5c5c5c222f227d",
    ),
    (
        "{\n  \"\\u20ac\": \"Euro Sign\",\n  \"\\r\": \"Carriage Return\",\n  \
         \"\\ufb33\": \"Hebrew Letter Dalet With Dagesh\",\n  \"1\": \"One\",\n  \
         \"\\ud83d\\ude00\": \"Emoji: Grinning Face\",\n  \"\\u0080\": \"Control\",\n  \
         \"\\u00f6\": \"Latin Small Letter O With Diaeresis\"\n}",
        "7b225c72223a2243617272696167652052657475726e222c2231223a224f6e65222c22c280223a22436f6e74726f6c222c22c3b6\
         223a224c6174696e20536d616c6c204c6574746572204f205769746820446961657265736973222c22e282ac223a224575726f20\
         5369676e222c22f09f9880223a22456d6f6a693a204772696e6e696e672046616365222c22efacb3223a22486562726577204c\
         65747465722044616c6574205769746820446167657368227d",
    ),
];

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn check_rfc8785_vectors(canonicalise: impl Fn(&serde_json::Value) -> String) {
        for (input, want_hex) in RFC8785_VECTORS {
            let value: serde_json::Value =
                serde_json::from_str(input).expect("an RFC 8785 input parses");
            let got = canonicalise(&value);
            assert_eq!(
                hex(got.as_bytes()),
                *want_hex,
                "RFC 8785's vector is written {got}, not its published output"
            );
        }
    }

    #[test]
    fn canonical_jcs_rfc8785_section_examples() {
        check_rfc8785_vectors(|v| canonical::json_to_string(v).unwrap());
    }

    validation::negative_control!(
    canonical_jcs_rfc8785_section_examples,
    "serde_json's compact writer (UTF-8 byte key order, its own number format) must fail the vector check",
    expected = "not its published output",
    check_rfc8785_vectors(|v| serde_json::to_string(v).unwrap())
);

    /// A typed struct sorts its fields by their names' UTF-16 code units (RFC 8785 §3.2.3), not by UTF-8 bytes: U+1F600
    /// (UTF-16 0xD83D…, UTF-8 0xF0…) before U+FB33 (0xFB33, UTF-8 0xEF…) before U+FF5E.
    #[derive(Serialize)]
    struct Utf16Keys {
        #[serde(rename = "\u{ff5e}")]
        fullwidth_tilde: u8,
        #[serde(rename = "\u{fb33}")]
        dalet: u8,
        #[serde(rename = "\u{1f600}")]
        grinning: u8,
        #[serde(rename = "z")]
        z: u8,
    }

    fn check_utf16_order(text: &str) {
        assert_eq!(
            text, "{\"z\":4,\"\u{1f600}\":3,\"\u{fb33}\":2,\"\u{ff5e}\":1}",
            "the keys are not sorted by UTF-16 code units"
        );
    }

    #[test]
    fn canonical_key_order_is_utf16() {
        let v = Utf16Keys {
            fullwidth_tilde: 1,
            dalet: 2,
            grinning: 3,
            z: 4,
        };
        check_utf16_order(&canonical::to_string(&v).unwrap());
        let map: BTreeMap<&str, i32> =
            [("\u{ff5e}", 1), ("\u{fb33}", 2), ("\u{1f600}", 3), ("z", 4)]
                .into_iter()
                .collect();
        check_utf16_order(&canonical::to_string(&map).unwrap());
    }

    validation::negative_control!(
        canonical_key_order_is_utf16,
        "a UTF-8 byte order (BTreeMap's, through serde_json) must fail the UTF-16 order check",
        expected = "not sorted by UTF-16 code units",
        check_utf16_order(
            &serde_json::to_string(
                &[("\u{ff5e}", 1), ("\u{fb33}", 2), ("\u{1f600}", 3), ("z", 4)]
                    .into_iter()
                    .collect::<BTreeMap<&str, i32>>()
            )
            .unwrap()
        )
    );

    /// a u64 field is always a JSON string of its decimal digits, whatever its value (0, 1, 2^53, 2^53 + 1,
    /// u64::MAX), at any depth and inside an Option; every other integer field is a JSON number, whatever its value. A
    /// field's type never depends on its value.
    #[derive(Serialize)]
    struct Seeded {
        seed: u64,
        maybe_seed: Option<u64>,
        count: u32,
        offset: i64,
        small: i32,
        byte: u8,
        signed_byte: i8,
        half: u16,
        nested: SeededInner,
    }

    #[derive(Serialize)]
    struct SeededInner {
        seed: u64,
        steps: i32,
    }

    fn seeded(seed: u64, int: i32) -> Seeded {
        Seeded {
            seed,
            maybe_seed: Some(seed),
            count: int.unsigned_abs(),
            offset: i64::from(int),
            small: int,
            byte: (int.unsigned_abs() % 256) as u8,
            signed_byte: (int % 128) as i8,
            half: (int.unsigned_abs() % 65536) as u16,
            nested: SeededInner { seed, steps: int },
        }
    }

    fn check_u64_strings(text: &str, seed: u64, int: i32) {
        let v: serde_json::Value = serde_json::from_str(text).expect("canonical text parses");
        for pointer in ["/seed", "/maybe_seed", "/nested/seed"] {
            assert_eq!(
            v.pointer(pointer),
            Some(&serde_json::Value::String(seed.to_string())),
            "the u64 field {pointer} = {seed} is not written as a string of its decimal digits: {text}"
        );
        }
        for pointer in [
            "/count",
            "/offset",
            "/small",
            "/byte",
            "/signed_byte",
            "/half",
            "/nested/steps",
        ] {
            assert!(
            v.pointer(pointer).is_some_and(serde_json::Value::is_number),
            "the non-u64 integer field {pointer} (from {int}) is not written as a number: {text}"
        );
        }
        // The string reads back to the same u64.
        let back: u64 = v["seed"].as_str().unwrap().parse().unwrap();
        assert_eq!(back, seed, "the seed's string does not read back: {text}");
    }

    #[test]
    fn canonical_integers() {
        let big = (1u64 << 53) + 1;
        for (seed, int) in [
            (0u64, 0i32),
            (1, 1),
            (1 << 53, -1),
            (big, i32::MAX),
            (u64::MAX, i32::MIN),
        ] {
            check_u64_strings(
                &canonical::to_string(&seeded(seed, int)).unwrap(),
                seed,
                int,
            );
        }
        // The exact text at 0 and at 2^53 + 1 (the cases), members in JCS order.
        assert_eq!(
        canonical::to_string(&seeded(0, 0)).unwrap(),
        "{\"byte\":0,\"count\":0,\"half\":0,\"maybe_seed\":\"0\",\"nested\":{\"seed\":\"0\",\"steps\":0},\
\"offset\":0,\"seed\":\"0\",\"signed_byte\":0,\"small\":0}"
    );
        assert_eq!(
        canonical::to_string(&seeded(big, -7)).unwrap(),
        "{\"byte\":7,\"count\":7,\"half\":7,\"maybe_seed\":\"9007199254740993\",\"nested\":{\"seed\":\
\"9007199254740993\",\"steps\":-7},\"offset\":-7,\"seed\":\"9007199254740993\",\"signed_byte\":-7,\"small\":-7}"
    );
    }

    validation::negative_control!(
        canonical_integers,
        "serde_json's writer, which writes a u64 as a number, must fail the u64-string check",
        expected = "is not written as a string of its decimal digits",
        check_u64_strings(&serde_json::to_string(&seeded(0, 0)).unwrap(), 0, 0)
    );

    /// The digits d₁…d_k of a JCS number and n, the value being 0.d₁…d_k × 10ⁿ, read from its text; checking on the way
    /// that the text has the layout ECMAScript's Number-to-String gives that n (RFC 8785 §3.2.2.3): integer digits and
    /// n − k zeros when k ≤ n ≤ 21; a point after the n-th digit when 0 < n ≤ 21; `0.`, −n zeros and the digits when
    /// −6 < n ≤ 0; otherwise d₁, `.d₂…d_k` when k > 1, `e`, a sign and n − 1.
    fn jcs_digits_and_n(text: &str) -> (String, i32) {
        let body = text.strip_prefix('-').unwrap_or(text);
        if let Some((mantissa, exp)) = body.split_once('e') {
            let (sign, mag) = exp.split_at(1);
            assert!(
                (sign == "+" || sign == "-")
                    && !mag.is_empty()
                    && !(mag.starts_with('0'))
                    && mag.chars().all(|c| c.is_ascii_digit()),
                "{text}: the exponent is not a sign and digits with no leading zero"
            );
            let e: i32 = exp.parse().unwrap();
            let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            assert!(
                int.len() == 1 && int != "0",
                "{text}: not one non-zero digit before the point"
            );
            if mantissa.contains('.') {
                assert!(
                    !frac.is_empty() && !frac.ends_with('0'),
                    "{text}: a bare or zero-ended fraction"
                );
            }
            let n = e + 1;
            assert!(
                !(-6 < n && n <= 21),
                "{text}: n = {n} is written with an exponent, not positionally"
            );
            (format!("{int}{frac}"), n)
        } else if let Some((int, frac)) = body.split_once('.') {
            assert!(
                !frac.is_empty() && !frac.ends_with('0'),
                "{text}: a bare or zero-ended fraction"
            );
            if int == "0" {
                let digits = frac.trim_start_matches('0');
                let n = -((frac.len() - digits.len()) as i32);
                assert!(
                    -6 < n,
                    "{text}: n = {n} is written positionally, not with an exponent"
                );
                (digits.to_owned(), n)
            } else {
                assert!(!int.starts_with('0'), "{text}: a leading zero");
                let n = int.len() as i32;
                assert!(n <= 21, "{text}: n = {n} is written positionally");
                (format!("{int}{frac}"), n)
            }
        } else {
            assert!(
                !body.is_empty()
                    && !body.starts_with('0')
                    && body.chars().all(|c| c.is_ascii_digit()),
                "{text}: not an integer's digits"
            );
            let n = body.len() as i32;
            assert!(n <= 21, "{text}: n = {n} is written positionally");
            (body.trim_end_matches('0').to_owned(), n)
        }
    }

    /// Deterministic f64s spread over every exponent: random bit patterns, finite and non-zero.
    fn random_floats(n: usize) -> Vec<f64> {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let v = f64::from_bits(x);
            if v.is_finite() && v != 0.0 {
                out.push(v);
            }
            // And short decimals, which are common in state: k / 10^j.
            let short = (x % 100_000) as f64 / 10f64.powi((x >> 40) as i32 % 12);
            if short != 0.0 {
                out.push(short);
            }
        }
        out
    }

    /// Every value reads back to the same bits through a text in JCS's layout, and its digits are the shortest that do
    /// (one digit fewer, rounded either way, reads back differently) (RFC 8785 §3.2.2.3).
    fn check_reads_back_shortest(format: impl Fn(f64) -> String, values: &[f64]) {
        for &v in values {
            let text = format(v);
            let back: f64 = text
                .parse()
                .unwrap_or_else(|e| panic!("{text} does not parse: {e}"));
            assert_eq!(
                back.to_bits(),
                v.to_bits(),
                "{v:e} is written {text}, which reads back as {back:e}"
            );
            let (digits, n) = jcs_digits_and_n(&text);
            let k = digits.len();
            if k > 1 {
                let shorter: u64 = digits[..k - 1].parse().unwrap();
                let sign = if v < 0.0 { "-" } else { "" };
                for cand in [shorter, shorter + 1] {
                    let c = format!("{sign}{cand}e{}", n - (k as i32 - 1));
                    let cv: f64 = c.parse().unwrap();
                    assert_ne!(
                        cv.to_bits(),
                        v.to_bits(),
                        "{text} is not the shortest: {c} reads back to the same value"
                    );
                }
            }
            assert!(k <= 17, "{text}: {k} significant digits");
        }
    }

    fn canonical_f64(v: f64) -> String {
        canonical::to_string(&v).unwrap()
    }

    #[test]
    fn canonical_numbers_read_back_exactly() {
        check_reads_back_shortest(canonical_f64, &random_floats(20_000));
        let edges = [
            f64::MAX,
            -f64::MAX,
            f64::MIN_POSITIVE,
            5e-324,
            -5e-324,
            f64::EPSILON,
            1e-6,
            f64::from_bits(1e-6f64.to_bits() - 1),
            1e-7,
            1e20,
            1e21,
            f64::from_bits(1e21f64.to_bits() - 1),
            0.1 + 0.2,
            2f64.powi(53) + 2.0,
        ];
        check_reads_back_shortest(canonical_f64, &edges);
        // An f32 reads back as the same f32.
        for v in [0.1f32, f32::MAX, f32::MIN_POSITIVE, 1e-45, -3.3333333] {
            let text = canonical::to_string(&v).unwrap();
            let back: f64 = text.parse().unwrap();
            assert_eq!(
                (back as f32).to_bits(),
                v.to_bits(),
                "{v:e} as f32 reads back as {back:e}"
            );
            assert_eq!(back, f64::from(v), "{v:e} is not widened exactly: {text}");
        }
    }

    validation::negative_control!(
        canonical_numbers_read_back_exactly,
        "nine significant digits must fail the read-back check",
        expected = "which reads back as",
        check_reads_back_shortest(|v| format!("{v:.8e}"), &[0.1 + 0.2])
    );

    validation::negative_control!(
        canonical_numbers_read_back_exactly_shortest,
        "digits past the shortest, reading back to the same value, must fail the shortest check",
        expected = "is not the shortest",
        check_reads_back_shortest(|_| "1.5000000000000000001e-7".to_owned(), &[1.5e-7])
    );

    #[test]
    fn canonical_numbers_read_back_exactly_shortest() {
        check_reads_back_shortest(canonical_f64, &[1.0e20 + 1.0e5 * 3.0, 0.3, 123.456]);
    }

    /// JCS's string escapes (RFC 8785 §3.2.2.2): `"`, `\`, and U+0000–U+001F (the five short forms, else `\u00xx` in
    /// lower-case hex);
    /// everything else as itself, `/`, DEL and U+2028 included.
    fn check_strings(quote: impl Fn(&str) -> String) {
        let cases = [
            ("plain", "\"plain\""),
            ("q\"b\\s", "\"q\\\"b\\\\s\""),
            ("\u{8}\t\n\u{c}\r", "\"\\b\\t\\n\\f\\r\""),
            ("\u{0}\u{1}\u{1b}\u{1f}", "\"\\u0000\\u0001\\u001b\\u001f\""),
            ("/ \u{7f} \u{2028} é 😀", "\"/ \u{7f} \u{2028} é 😀\""),
        ];
        for (s, want) in cases {
            let got = quote(s);
            assert_eq!(got, want, "{s:?} is written {got}, not {want}");
        }
    }

    #[test]
    fn canonical_string_escapes() {
        check_strings(|s| canonical::to_string(s).unwrap());
        // And as a key.
        let m: BTreeMap<&str, u8> = [("a\"\u{1}", 1)].into_iter().collect();
        assert_eq!(canonical::to_string(&m).unwrap(), "{\"a\\\"\\u0001\":1}");
    }

    validation::negative_control!(
        canonical_string_escapes,
        "upper-case hex escapes must fail the string check",
        expected = "is written",
        check_strings(|s| canonical::to_string(s)
            .unwrap()
            .replace("\\u001b", "\\u001B"))
    );

    fn check_equal_text(a: &str, b: &str) {
        assert_eq!(
            a.as_bytes(),
            b.as_bytes(),
            "equal state gives different text"
        );
    }

    #[derive(Serialize)]
    struct State {
        z0: [f64; 2],
        dt: f64,
        name: String,
        flags: BTreeMap<String, bool>,
    }

    fn state(dt: f64) -> State {
        State {
            z0: [0.25, -1.0 / 3.0],
            dt,
            name: "slice".to_owned(),
            flags: [("lock".to_owned(), true)].into_iter().collect(),
        }
    }

    /// Equal state is equal text: two values built apart, with floats reached by different arithmetic, give the same
    /// bytes; a value one ulp away gives different bytes.
    #[test]
    fn canonical_equal_state_equal_text() {
        let a = canonical::to_string(&state(0.1 * 3.0)).unwrap();
        let b = canonical::to_string(&state(0.30000000000000004)).unwrap();
        check_equal_text(&a, &b);
        let c = canonical::to_string(&state(f64::from_bits((0.1f64 * 3.0).to_bits() + 1))).unwrap();
        assert_ne!(a, c, "states one ulp apart give the same text");
        assert!(
            !a.contains(' '),
            "the text has whitespace between tokens: {a}"
        );
    }

    validation::negative_control!(
        canonical_equal_state_equal_text,
        "the same state through serde_json's pretty writer must fail the equal-text check",
        expected = "equal state gives different text",
        check_equal_text(
            &canonical::to_string(&state(0.3)).unwrap(),
            &serde_json::to_string_pretty(&state(0.3)).unwrap()
        )
    );
}
