//! The chart in the saved state: a saved curved chart, a blend and a Chart builder chart with a non-default edge kind
//! each go into the ViewState record and the embedded record by their definition, and come back decoding the same
//! states.
//!
//! **Criteria, written before the first run.**
//! - `saved_curved_chart_roundtrips`, `blend_roundtrips`, `builder_chart_roundtrips`: the chart is written through
//!   `view_state::export_chart` and through the embedded payload (`embed_payload::payload_for`, its bytes read back by
//!   `Payload::from_bytes`), read back, and decodes at five fixed pixels to the same bits as the chart written, `−0`
//!   and NaN told apart. The builder chart is read with the edge override it was written under and decodes the pixel
//!   past its `t = 1` edge to the clamped row, which its default (affine) edge does not.
//! - `computed_axis_roundtrips`: a builder spec with a typed axis (an expression of rows and constants, a `−0` among
//!   them), a power warp, an extension, a hold and a polar pair map reads back to the same spec, its text to the same text
//!   bit for bit.
//! - `old_records_are_refused_by_name`: a ViewState record with no `schema`, a `principia-view-state-v2` record (its
//!   quality group without `tau`), and an embedded record with no `build.format`, are each refused with the format it
//!   names and the format this build reads in the message, not a missing field's.
//! - `pre_held_k_records_are_refused_by_name`: a Burrau θ × L_z record of each written before the sim key held the held
//!   `K`'s warp (`principia-view-state-v3`, `principia-image-record-v2`, no `held_k`) is refused by its format's name.
//! - `pre_addon_records_are_refused_by_name`: a ViewState record and an image record written before the quality group
//!   held the Potato and Low add-ons (`principia-view-state-v4`, `principia-image-record-v3`, a quality group of `tau`
//!   alone) are each refused by their format's name.
//! - `third_body_chart_roundtrips`: the free-fall plane, a registry chart named by its id, goes through the ViewState
//!   record and the embedded payload with its masses (3:4:5, normalised) in the sim key's chart id; the record reads back
//!   equal and the masses read back to the same bits. Control: a sim key naming the latent chart in the masses' place.
//! - Each has a control that writes only the chart's id: the chart read back is not the one written and the states
//!   differ.

use crate::path_shim;
use crate::path_support;

use engine::chart_authoring::composed::{Charts, Composed};
use engine::chart_authoring::registry::{
    AxisSpec, ChartSpec, Constraints, Expr, Extension, PairMap, Primitive, Registry, Warp,
};
use engine::chart_authoring::validate::validate_spec;
use engine::chart_record::{Chart, ChartRecord};
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::sim_config::{ChartId, Plane, SimConfig, Window};
use engine::contract::sim_uniforms::SimUniforms;
use engine::contract::view_state::{export_chart, restore_chart};
use engine::edge::key::EdgeKinds;
use engine::edge::resolve::Control;
use engine::edge::Kind;
use engine::embed_payload::{chart_of, payload_for, Settings};
use engine::outcome_presets::Preset;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves};
use engine::path::saved::Saved;
use engine::path::{BlendPath, KernelMap, Map, Segment, View};
use engine::path::{TiltMap, TiltSpec};
use kernel::chart::{Latent, ShapeSphere};
use kernel::generated::links::Defaults;
use path_support::{invariant_le, sim, spec_of, sphere, window};
use render::embed::payload::Payload;
use validation::negative_control;

/// Five fixed pixels of a window's `[0,1]²`.
const PIXELS: [[f64; 2]; 5] = [
    [0.1, 0.2],
    [0.5, 0.5],
    [0.9, 0.35],
    [0.0, 1.0],
    [0.77, 0.03],
];

/// The off-centre, zoomed window of the saved and blended views.
const W: [f64; 2] = [0.4, 0.55];

/// The shape sphere's first mass logit, the saved tilt's target.
const MASS: u32 = 6;

fn plane() -> Plane {
    Plane {
        z0: [0.2, -0.1, 0.05, 0.3, -0.2, 0.1, 0.4, -0.3],
        q1: [0.5, 0.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0],
        q2: [0.0, 0.5, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0],
    }
}

/// The sphere view of the window `window(W, 0.25)`.
fn sphere_view() -> View {
    let mut s = sim(Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    });
    s.chart.window = window(W, 0.25);
    View::kernel(&sphere(), s).expect("a registry chart")
}

/// The sphere view tilted by 25° into the mass logit and saved as a chart, read back from its words.
fn saved_view() -> View {
    let spec = TiltSpec {
        tau1: 25.0,
        tau2: -40.0,
        map: TiltMap::Sheet,
        x: MASS,
        y: MASS,
    };
    let tilted = Segment::curved_tilt(&sphere_view(), &sphere(), &spec)
        .expect("a curved tilt")
        .b()
        .clone();
    let seg = Segment::save_view_curved(&tilted, &sphere()).expect("Save view as chart");
    let Map::Saved(saved) = &seg.b().map else {
        panic!("Save view as chart gives no saved chart");
    };
    View {
        map: Map::Saved(Box::new(
            Saved::from_words(&saved.to_words()).expect("the words read back"),
        )),
        ..seg.b().clone()
    }
}

/// A blend of the latent plane and the sphere view at 0.3.
fn blend_view() -> View {
    let a = View::latent(sim(plane()));
    let blend = Blend::new(a, sphere_view(), BlendPath::BlockLine, 0.3).expect("a blend");
    let sim = sim(plane());
    View {
        map: Map::Blend(Box::new(blend)),
        ..View::latent(sim)
    }
}

/// A view's decode at the fixed pixels, every word's bits.
fn states(view: &View) -> Vec<String> {
    PIXELS
        .iter()
        .map(|&[s, t]| match &view.map {
            Map::Saved(_) => {
                let Map::Saved(saved) = &view.map else {
                    unreachable!()
                };
                let Saved::Curved(curved) = **saved else {
                    panic!("a saved curved chart")
                };
                let reopened = path_support::shown::opened::<ShapeSphere<f64>>(&curved)
                    .expect("the chart does not reopen");
                let [u, v] = view.sim.chart.window.at(s, t);
                format!("{:?}", reopened(u, v))
            }
            Map::Blend(blend) => {
                let leaves = (
                    LatentLeaves::<Defaults>::new(),
                    ChartLeaves::<ShapeSphere<f64>, Defaults>::new(sphere()).expect("leaves"),
                );
                format!("{:?}", blend.decode(&leaves, [s, t]))
            }
            other => format!("{other:?}: not a chart this test decodes"),
        })
        .collect()
}

/// The `Settings` of the embedded record: the defaults, Heggie × RK4.
fn settings(uniforms: &SimUniforms) -> Settings<'_> {
    Settings {
        uniforms,
        ensemble: (0, 1),
        brightness: None,
        quality: Default::default(),
    }
}

fn render_state() -> RenderState {
    RenderState {
        stain_graph: StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

/// `written` goes through the ViewState record and through the embedded payload's bytes; each gives a chart that is
/// `expect`ed, whose states `read` decodes.
fn through_both(sim: &SimConfig, written: &ChartRecord) -> [ChartRecord; 2] {
    let record = export_chart(sim, written).expect("a record");
    let (_, from_view_state) = restore_chart(&record).expect("the record restores");
    let uniforms = SimUniforms::default();
    let payload =
        payload_for(sim, written, &render_state(), &settings(&uniforms)).expect("a payload");
    let bytes = payload.to_bytes().expect("bytes");
    let read = Payload::from_bytes(&bytes).expect("the payload reads");
    let from_payload = chart_of(&read).expect("the chart reads");
    [from_view_state, from_payload]
}

/// The chart of `view` read back by both records decodes at the fixed pixels as `view` does. `id_only` writes the chart's
/// id and nothing else, the control's bug: the id names no built-in chart, so the reader falls back to the latent one.
fn check_view_roundtrip(view: &View, id_only: bool) {
    let written = ChartRecord {
        chart: Chart::from(view.map.clone()),
        edges: EdgeKinds::default(),
    };
    let sent = match id_only {
        true => ChartRecord::default(),
        false => written.clone(),
    };
    let want = states(view);
    for read in through_both(&view.sim, &sent) {
        let rebuilt = View {
            map: match &read.chart {
                Chart::Map(m) => m.clone(),
                Chart::Builder(_) => panic!("a builder chart for a map"),
            },
            ..view.clone()
        };
        assert_eq!(
            states(&rebuilt),
            want,
            "the chart read back does not decode the same states"
        );
        assert!(
            read == written,
            "the chart read back is not the one written: {:?} for {:?}",
            read.id(),
            written.id()
        );
    }
}

#[test]
fn saved_curved_chart_roundtrips() {
    check_view_roundtrip(&saved_view(), false);
}

negative_control!(
    saved_curved_chart_roundtrips,
    "recording only the chart's id must fail the round trip",
    expected = "the chart read back does not decode the same states",
    check_view_roundtrip(&saved_view(), true)
);

/// The definition words of the saved views, written, read back and written again: every word's bits.
fn words_after_reading(corrupt: bool) -> Vec<(String, String)> {
    let latent = Saved::latent(&Latent {
        z0: [0.5, -0.0, 3.25, 0.0, -1.5, 2.0, 0.125, -7.0],
        q1: [1.0, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3],
        q2: [0.0, 1.0, 0.2, 0.0, 0.0, 0.4, 0.0, 0.0],
    });
    let Map::Saved(curved) = saved_view().map else {
        panic!("a saved view")
    };
    let mut out = Vec::new();
    for (name, saved) in [("oblique", latent), ("curved", *curved)] {
        let words = saved.to_words();
        let mut read = Saved::from_words(&words)
            .expect("the words read back")
            .to_words();
        if corrupt {
            read[1] = f64::from_bits(read[1].to_bits() ^ 1);
        }
        let bits = |w: &[f64]| {
            w.iter()
                .map(|x| format!("{:016x}", x.to_bits()))
                .collect::<String>()
        };
        out.push((bits(&words), bits(&read)));
        out.last_mut().unwrap().0.insert_str(0, name);
        out.last_mut().unwrap().1.insert_str(0, name);
    }
    out
}

#[test]
fn saved_words_read_back_bit_for_bit() {
    for (written, read) in words_after_reading(false) {
        assert_eq!(
            written, read,
            "the words read back are not the words written"
        );
    }
    // A word list that is no definition reads as nothing.
    let mut words = Saved::latent(&Latent {
        z0: [0.0; 8],
        q1: [1.0; 8],
        q2: [2.0; 8],
    })
    .to_words();
    words[3] = f64::NAN;
    assert!(
        Saved::from_words(&words).is_none(),
        "a non-finite word reads as a chart"
    );
    words[3] = 0.0;
    words[0] = 0.0;
    assert!(
        Saved::from_words(&words).is_none(),
        "an unassigned kind reads as a chart"
    );
}

negative_control!(
    saved_words_read_back_bit_for_bit,
    "one flipped bit in the words read back must fail the comparison",
    expected = "the words read back are not the words written",
    for (written, read) in words_after_reading(true) {
        assert_eq!(
            written, read,
            "the words read back are not the words written"
        );
    }
);

#[test]
fn blend_roundtrips() {
    check_view_roundtrip(&blend_view(), false);
}

negative_control!(
    blend_roundtrips,
    "recording only the chart's id must fail the round trip",
    expected = "the chart read back does not decode the same states",
    check_view_roundtrip(&blend_view(), true)
);

/// The Chart builder chart `(L_z, E)` over the invariant chart, composed with its edges.
fn builder_composed(spec: &ChartSpec) -> Composed {
    let v = validate_spec(&Registry::standard(), spec).expect("the pair validates");
    Composed::new(&v, Charts::new().with_edges("InvariantLE", invariant_le())).expect("composes")
}

/// The pixel past the `t = 1` edge, 25 % beyond it, under the override read back.
fn past_edge(c: &Composed, edges: &EdgeKinds) -> String {
    let control = Control {
        over: edges.over,
        ..Control::default()
    };
    let (decoded, resolved) = c
        .decode_edged(0.4, 1.25, &control)
        .expect("the chart has its edges");
    format!("{decoded:?} {resolved:?}")
}

/// The builder chart `spec` with the edge override `edges` is read back by both records, and each pixel past the edge
/// decodes as written. `id_only` writes the id alone: the spec and the override fall back to the default.
fn check_builder_roundtrip(id_only: bool) {
    let spec = spec_of("InvariantLE");
    let edges = EdgeKinds {
        over: [[None; 2], [None, Some(Kind::Clamp)]],
    };
    let written = ChartRecord {
        chart: Chart::Builder(Box::new(spec.clone())),
        edges,
    };
    let sent = match id_only {
        true => ChartRecord {
            chart: Chart::Builder(Box::new(spec_of("InvariantLK"))),
            edges: EdgeKinds::default(),
        },
        false => written.clone(),
    };
    let want = past_edge(&builder_composed(&spec), &edges);
    let affine = past_edge(&builder_composed(&spec), &EdgeKinds::default());
    assert_ne!(
        want, affine,
        "the fixture is not sensitive to the edge kind: clamp and affine decode alike"
    );
    for read in through_both(&sim(plane()), &sent) {
        assert!(
            read == written,
            "the chart read back is not the one written: {:?} for {:?}",
            read.id(),
            written.id()
        );
        let Chart::Builder(read_spec) = &read.chart else {
            panic!("the chart read back is not the one written: not a builder chart");
        };
        assert_eq!(
            past_edge(&builder_composed(read_spec), &read.edges),
            want,
            "the chart read back does not decode the same states"
        );
    }
}

#[test]
fn builder_chart_roundtrips() {
    check_builder_roundtrip(false);
}

negative_control!(
    builder_chart_roundtrips,
    "recording only the chart's id must fail the round trip",
    expected = "the chart read back is not the one written",
    check_builder_roundtrip(true)
);

/// A spec with a typed (computed) axis and every other authored choice off its default.
fn computed_spec() -> ChartSpec {
    let computed = Expr::sum(
        Expr::product(Expr::row("α"), Expr::Const(-0.0)),
        Expr::exp(Expr::negated(Expr::quotient(
            Expr::row("β"),
            Expr::Const(std::f64::consts::E),
        ))),
    );
    let mut h = AxisSpec::of(Primitive::Typed(computed));
    h.extension = Some(Extension::Periodic);
    h.holds = Some("m".to_owned());
    let mut v = AxisSpec::of(Primitive::Direction([
        0.0, 0.5, 0.0, 0.25, 0.0, 0.0, 0.0, -0.0,
    ]));
    v.warp = Warp::Power(2.5);
    ChartSpec {
        axes: [h, v],
        pair_map: PairMap::Polar {
            pole_crossing: true,
        },
        constraints: Constraints {
            hold_e: Some(-1.5),
            hold_lz: None,
        },
        slice: [0.1, -0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.7],
    }
}

/// `read` is the record of `written` bit for bit.
fn check_spec_same(written: &ChartRecord, read: &ChartRecord) {
    assert!(
        read.to_value() == written.to_value() && read == written,
        "the computed axis does not read back as written"
    );
}

#[test]
fn computed_axis_roundtrips() {
    let written = ChartRecord {
        chart: Chart::Builder(Box::new(computed_spec())),
        edges: EdgeKinds::default(),
    };
    for read in through_both(&sim(plane()), &written) {
        check_spec_same(&written, &read);
    }
}

negative_control!(
    computed_axis_roundtrips,
    "a chart recorded by its id alone must fail to read back as written",
    expected = "the computed axis does not read back as written",
    {
        let written = ChartRecord {
            chart: Chart::Builder(Box::new(computed_spec())),
            edges: EdgeKinds::default(),
        };
        let id_only = ChartRecord {
            chart: Chart::Builder(Box::new(spec_of("InvariantLE"))),
            edges: EdgeKinds::default(),
        };
        check_spec_same(&written, &id_only)
    }
);

/// `record` is refused, and the message names `old` and `new`.
fn check_refused_by_name(refusal: Result<(), String>, old: &str, new: &str) {
    let message = refusal.expect_err("the older record is read, not refused");
    assert!(
        message.contains(old) && message.contains(new),
        "the older record is not refused by name: {message}"
    );
}

#[test]
fn old_records_are_refused_by_name() {
    let s = sim(plane());
    let current = export_chart(&s, &ChartRecord::default()).expect("a record");
    // A bare `SimConfig` text: no `escape` group, no `schema`.
    let mut old: serde_json::Value = serde_json::from_str(&current).unwrap();
    let mut bare = old["sim"].take();
    bare.as_object_mut().unwrap().remove("escape");
    let old_text = serde_json::to_string(&bare).unwrap();
    check_refused_by_name(
        restore_chart(&old_text).map(|_| ()),
        "principia-view-state-v1",
        "principia-view-state-v7",
    );
    // A record as the build before the split threshold wrote it: format v2, its quality group empty.
    let mut v2: serde_json::Value = serde_json::from_str(&current).unwrap();
    v2["schema"] = "principia-view-state-v2".into();
    v2["sim"]["quality"] = serde_json::json!({});
    check_refused_by_name(
        restore_chart(&serde_json::to_string(&v2).unwrap()).map(|_| ()),
        "principia-view-state-v2",
        "principia-view-state-v7",
    );
    let uniforms = SimUniforms::default();
    let payload = payload_for(
        &s,
        &ChartRecord::default(),
        &render_state(),
        &settings(&uniforms),
    )
    .expect("a payload");
    let mut value: serde_json::Value =
        serde_json::from_slice(&payload.to_bytes().unwrap()).unwrap();
    value["build"].as_object_mut().unwrap().remove("format");
    value["sim"].as_object_mut().unwrap().remove("escape");
    check_refused_by_name(
        Payload::from_bytes(&serde_json::to_vec(&value).unwrap())
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "principia-image-record-v1",
        render::embed::payload::FORMAT,
    );
}

/// A Burrau θ × L_z ViewState record and image record written before the sim key held `held_k`: each names its old
/// format and lacks the field.
fn pre_held_k_records() -> (serde_json::Value, serde_json::Value) {
    let lz = Preset::BurrauThetaLz.sim();
    let mut view: serde_json::Value =
        serde_json::from_str(&export_chart(&lz, &ChartRecord::default()).expect("a record"))
            .unwrap();
    view["schema"] = "principia-view-state-v3".into();
    strip_held_k(&mut view["sim"]["chart"]);
    let uniforms = SimUniforms::default();
    let payload = payload_for(
        &lz,
        &ChartRecord::default(),
        &render_state(),
        &settings(&uniforms),
    )
    .expect("a payload");
    let mut image: serde_json::Value =
        serde_json::from_slice(&payload.to_bytes().unwrap()).unwrap();
    image["build"]["format"] = "principia-image-record-v2".into();
    strip_held_k(&mut image["slice"]["chart"]["params"]);
    (view, image)
}

/// `chart` (a serialised `Chart`) without its Burrau θ × L_z chart id's `held_k`, as a record written before the field.
fn strip_held_k(chart: &mut serde_json::Value) {
    let id = &mut chart["id"]["burrau_theta_lz"];
    let removed = id.as_object_mut().map(|o| o.remove("held_k"));
    assert!(
        matches!(removed, Some(Some(_))),
        "no held_k to strip: {chart}"
    );
}

// Pass criterion, written before the run: a Burrau θ × L_z ViewState record from before `held_k`
// (`principia-view-state-v3`) is refused naming that format and `principia-view-state-v7`, and so is such an image
// record (`principia-image-record-v2`, naming the current one), not with a missing field's message.
#[test]
fn pre_held_k_records_are_refused_by_name() {
    let (view, image) = pre_held_k_records();
    check_refused_by_name(
        restore_chart(&view.to_string()).map(|_| ()),
        "principia-view-state-v3",
        "principia-view-state-v7",
    );
    check_refused_by_name(
        Payload::from_bytes(&serde_json::to_vec(&image).unwrap())
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "principia-image-record-v2",
        render::embed::payload::FORMAT,
    );
}

negative_control!(
    pre_held_k_records_are_refused_by_name,
    "a reader that checks no format reads the old sim key and fails on the missing field",
    expected = "the older record is not refused by name",
    {
        let (view, _) = pre_held_k_records();
        check_refused_by_name(
            serde_json::from_value::<SimConfig>(view["sim"].clone())
                .map(|_| ())
                .map_err(|e| e.to_string()),
            "principia-view-state-v3",
            "principia-view-state-v7",
        )
    }
);

/// A ViewState record and an image record written before the quality group held the Potato and Low add-ons: each
/// names its old format and its quality group holds `tau` alone.
fn pre_addon_records() -> (serde_json::Value, serde_json::Value) {
    let s = sim(plane());
    let mut view: serde_json::Value =
        serde_json::from_str(&export_chart(&s, &ChartRecord::default()).expect("a record"))
            .unwrap();
    view["schema"] = "principia-view-state-v4".into();
    view["sim"]["quality"] = serde_json::json!({ "tau": 0.01 });
    let uniforms = SimUniforms::default();
    let payload = payload_for(
        &s,
        &ChartRecord::default(),
        &render_state(),
        &settings(&uniforms),
    )
    .expect("a payload");
    let mut image: serde_json::Value =
        serde_json::from_slice(&payload.to_bytes().unwrap()).unwrap();
    image["build"]["format"] = "principia-image-record-v3".into();
    image["sim"]["quality"] = serde_json::json!({ "tau": 0.01 });
    (view, image)
}

// Pass criterion, written before the run: a ViewState record from before the add-ons (`principia-view-state-v4`, its
// quality group `tau` alone) is refused naming that format and `principia-view-state-v7`, and so is such an image record
// (`principia-image-record-v3`, naming the current one), not with a missing field's message.
#[test]
fn pre_addon_records_are_refused_by_name() {
    let (view, image) = pre_addon_records();
    check_refused_by_name(
        restore_chart(&view.to_string()).map(|_| ()),
        "principia-view-state-v4",
        "principia-view-state-v7",
    );
    check_refused_by_name(
        Payload::from_bytes(&serde_json::to_vec(&image).unwrap())
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "principia-image-record-v3",
        render::embed::payload::FORMAT,
    );
}

negative_control!(
    pre_addon_records_are_refused_by_name,
    "a reader that checks no format reads the old sim key and fails on the missing field",
    expected = "the older record is not refused by name",
    {
        let (view, _) = pre_addon_records();
        check_refused_by_name(
            serde_json::from_value::<SimConfig>(view["sim"].clone())
                .map(|_| ())
                .map_err(|e| e.to_string()),
            "principia-view-state-v4",
            "principia-view-state-v7",
        )
    }
);

/// A ViewState record written before the sim key held the compute math mode: it names its old format and lacks the field.
fn pre_math_mode_record() -> serde_json::Value {
    let mut view: serde_json::Value = serde_json::from_str(
        &export_chart(&sim(plane()), &ChartRecord::default()).expect("a record"),
    )
    .unwrap();
    view["schema"] = "principia-view-state-v5".into();
    let removed = view["sim"].as_object_mut().unwrap().remove("fast_math");
    assert!(removed.is_some(), "no math mode to strip");
    view
}

// Pass criterion, written before the run: a ViewState record from before the math mode (`principia-view-state-v5`) is
// refused naming that format and `principia-view-state-v7`, not with a missing field's message.
#[test]
fn pre_math_mode_records_are_refused_by_name() {
    check_refused_by_name(
        restore_chart(&pre_math_mode_record().to_string()).map(|_| ()),
        "principia-view-state-v5",
        "principia-view-state-v7",
    );
}

negative_control!(
    pre_math_mode_records_are_refused_by_name,
    "a reader that checks no format reads the old sim key and fails on the missing field",
    expected = "the older record is not refused by name",
    {
        check_refused_by_name(
            serde_json::from_value::<SimConfig>(pre_math_mode_record()["sim"].clone())
                .map(|_| ())
                .map_err(|e| e.to_string()),
            "principia-view-state-v5",
            "principia-view-state-v7",
        )
    }
);

/// A ViewState record written before the sim key held the collision radius: it names its old format, its collision group
/// empty.
fn pre_collision_record() -> serde_json::Value {
    let mut view: serde_json::Value = serde_json::from_str(
        &export_chart(&sim(plane()), &ChartRecord::default()).expect("a record"),
    )
    .unwrap();
    view["schema"] = "principia-view-state-v6".into();
    let removed = view["sim"]["collision"]
        .as_object_mut()
        .unwrap()
        .remove("r_coll");
    assert!(removed.is_some(), "no collision radius to strip");
    view
}

// Pass criterion, written before the run: a ViewState record from before the collision radius
// (`principia-view-state-v6`) is refused naming that format and `principia-view-state-v7`, not with a missing field's
// message.
#[test]
fn pre_collision_records_are_refused_by_name() {
    check_refused_by_name(
        restore_chart(&pre_collision_record().to_string()).map(|_| ()),
        "principia-view-state-v6",
        "principia-view-state-v7",
    );
}

negative_control!(
    pre_collision_records_are_refused_by_name,
    "a reader that checks no format reads the old sim key and fails on the missing field",
    expected = "the older record is not refused by name",
    {
        check_refused_by_name(
            serde_json::from_value::<SimConfig>(pre_collision_record()["sim"].clone())
                .map(|_| ())
                .map_err(|e| e.to_string()),
            "principia-view-state-v6",
            "principia-view-state-v7",
        )
    }
);

negative_control!(
    old_records_are_refused_by_name,
    "an older record read by a reader that checks no format must fail the by-name check",
    expected = "the older record is read, not refused",
    {
        // A reader without the format check reads the older state group as it stands: the bare `SimConfig`
        // with its `escape` group present is read as a current record would be.
        let s = sim(plane());
        let bare = serde_json::to_string(&s).unwrap();
        check_refused_by_name(
            serde_json::from_str::<SimConfig>(&bare)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            "principia-view-state-v1",
            "principia-view-state-v7",
        )
    }
);

/// The view state's round trip, links and the lock's history.
/// - `viewstate_tilted_nonlinear_roundtrip`: a tilted view (its basis on no coordinate axis), every
///   block's link off its default (but `β`'s, which has the one link, `periodic_beta`), a non-default `q_max` and a
///   nonlinear chart's window off the square is exported and reloaded; the reloaded `SimConfig` is the exported one
///   bitwise, field by field, `z` at every pixel of a 33 × 33 grid is bitwise the same, as is the window's chart
///   point, the link ids and parameter values are identical, and the state each pixel decodes to under the reloaded
///   links at the reloaded parameter is bitwise the same and differs from the state at the default parameter (so the
///   parameter carries meaning). Control: the record with the parameter stripped does not reproduce the view.
/// - `viewstate_roundtrip_property` ("any chart … restores exactly"): over random planes, windows and
///   parameter values across the whole finite `f64` range (normal and subnormal, both signs), the record reloads
///   bitwise. Signed zero is excluded: RFC 8785 writes `-0` as `0`, noted in the review.
/// - `viewstate_refuses_unread_links` (an unknown or changed link is refused, never substituted):
///   a record whose link id is unknown (a removed `β` link's among them), on the wrong block's codomain, missing, or whose
///   parameters are missing, extra or renamed, or whose block is missing, is refused; none is read back under a
///   default.
/// - `links_filled_from_the_slot_defaults`: the canonical text's `links` object, parsed, has exactly the four blocks, each
///   exactly `{id, params}`, the ids the registry slots' defaults and the parameters each entry's tunables at their
///   register defaults (`ledger::links`), and a non-default link or parameter serialises differently. The grep half: no
///   struct field in the crates' sources outside `Links` holds a link id or a link parameter value.
/// - `links_written_in_full_every_removal_refused`: at the defaults every block's id and every tunable parameter is written;
///   no serde attribute in `sim_config.rs` skips or defaults a field; removing any one parameter or id is refused.
/// - `lock_window_undo_under_key` ('s `lock_window_undo` clause): a lock on a nonlinear chart sent as
///   one command under one history key is one history entry: one undo restores `z₀`, the lock group and the window
///   bitwise, one redo sets all three again, and a second lock under a fresh key is a second entry.
/// - `history_key_drag` (gui_state_contract §2, "A drag coalesces into one history entry"): a drag's entry has its
///   before at the drag's start and its after at the last value sent; an edit under a new key closes it.
///
/// Every view, window, pixel grid and parameter value here is test data, not a register constant.
mod view_state_roundtrip {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use super::path_shim::set_on_chart;
    use engine::contract::interface::EngineInterface;
    use engine::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use engine::contract::set_field::{Edit, HistoryKey, SetField, SimField};
    use engine::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Latent, LinkChoice, Links, Lock,
        Plane, Quality, SimConfig, Slice, Window,
    };
    use engine::contract::store::StateStore;
    use engine::contract::view_state::{export, restore};
    use engine::lookup::Tolerances;
    use kernel::chart::invariant::Invariant;
    use kernel::chart::InvariantLK;
    use kernel::decode::{decode_at, Ic, Latent as KernelLatent};
    use kernel::generated::links::{
        LinkParams, PeriodicBeta, Select, SoftsignAlpha, StickBreaking, TanhQ,
    };
    use ledger::links::{self as registry};
    use proptest::prelude::*;
    use serde_json::Value;
    use validation::negative_control;
    use validation::prop::run;

    // ---- shared ----

    /// The four blocks of `Links` and the registry slot whose codomain each takes (the momenta row is the four
    /// momentum controls', the first's slot naming the codomain).
    const BLOCKS: [(&str, &str); 4] = [
        ("mass", "mass"),
        ("alpha", "alpha"),
        ("beta", "beta"),
        ("momenta", "q0"),
    ];

    /// The view's selection: every block that has a choice off its default; `β` has one link, `periodic_beta`.
    type Off = Select<StickBreaking, SoftsignAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;

    fn sim(plane: Plane, window: Window, links: Links) -> SimConfig {
        SimConfig {
            chart: Chart {
                window,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane,
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: engine::contract::sim_config::SliceFrame::along(
                    engine::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links,
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(75.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn store(s: SimConfig) -> StateStore {
        StateStore::new(
            s,
            RenderState {
                stain_graph: StainGraph::new(),
                overlays: Overlays::default(),
                hover: Hover::default(),
                palette: Palette {},
                playhead: Playhead { t: 0.0 },
                debug_view: false,
                time_axis: None,
            },
        )
    }

    fn slot(name: &str) -> registry::Slot {
        registry::slots()
            .into_iter()
            .find(|s| s.name == name)
            .expect("a registry slot")
    }

    /// `entry`'s tunable parameters at their register defaults, from the registry (dd_generation_root §3.9).
    fn tunable_defaults(entry: &str) -> BTreeMap<String, f64> {
        registry::tunables()
            .iter()
            .filter(|t| t.entry == entry)
            .map(|t| (t.param.to_owned(), t.default))
            .collect()
    }

    fn choice(id: &str) -> LinkChoice {
        LinkChoice {
            id: id.to_owned(),
            params: tunable_defaults(id),
        }
    }

    /// The non-default value used for `q_max`: halfway from its default to the top of its allowed range.
    fn q_max_off() -> f64 {
        let t = registry::tunables()
            .iter()
            .find(|t| t.entry == "tanh_q" && t.param == "q_max")
            .expect("tanh_q's q_max is tunable");
        let v = t.default + 0.5 * (t.hi - t.default);
        assert!(v != t.default && v >= t.lo && v <= t.hi);
        v
    }

    /// The view's links: `stick_breaking`, `softsign_alpha`, `periodic_beta` (`β`'s one link), `tanh_q` at the non-default
    /// `q_max`.
    fn off_links() -> Links {
        let mut momenta = choice("tanh_q");
        momenta.params.insert("q_max".to_owned(), q_max_off());
        Links {
            mass: choice("stick_breaking"),
            alpha: choice("softsign_alpha"),
            beta: choice("periodic_beta"),
            momenta,
        }
    }

    /// A tilted view: an off-origin `z₀`, a basis spread over every coordinate (no axis), a window off the square.
    fn tilted() -> SimConfig {
        let plane = Plane {
            z0: [0.1, -0.3, 0.2, -0.15, 0.05, 0.3, -0.4, 0.25],
            q1: [0.31, 0.12, -0.21, 0.07, 0.19, -0.05, 0.11, -0.09],
            q2: [-0.08, 0.27, 0.13, -0.17, 0.06, 0.22, -0.12, 0.15],
        };
        let window = Window {
            centre: [0.41, 0.37],
            half: [0.0625, 0.1875],
        };
        sim(plane, window, off_links())
    }

    const N: usize = 33;

    fn grid() -> impl Iterator<Item = (f64, f64)> {
        (0..N).flat_map(|i| {
            (0..N).map(move |j| (i as f64 / (N - 1) as f64, j as f64 / (N - 1) as f64))
        })
    }

    /// `z(s, t) = z₀ + (2s−1)q₁ + (2t−1)q₂`, the affine chart (chart_decoder_contract Part 3).
    fn z_at(p: &Plane, s: f64, t: f64) -> Latent {
        std::array::from_fn(|i| p.z0[i] + (2.0 * s - 1.0) * p.q1[i] + (2.0 * t - 1.0) * p.q2[i])
    }

    fn lbits(z: &Latent) -> [u64; 8] {
        z.map(f64::to_bits)
    }

    fn ic_bits(ic: &Ic<f64>) -> Vec<u64> {
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .map(|x| x.to_bits())
            .collect()
    }

    /// The floats as bits, each block's link id with its parameters as bits, the lock flag and the horizon's bits.
    type ConfigBits = (Vec<u64>, Vec<(String, Vec<(String, u64)>)>, bool, u64);

    /// Every float `SimConfig` holds today, as bits, with the link ids: equal exactly when the two configs are bitwise one.
    fn config_bits(s: &SimConfig) -> ConfigBits {
        let mut f = Vec::new();
        for v in [&s.plane.z0, &s.plane.q1, &s.plane.q2, &s.lock.z_locked] {
            f.extend(lbits(v));
        }
        f.extend(s.chart.window.centre.map(f64::to_bits));
        f.extend(s.chart.window.half.map(f64::to_bits));
        let links = [
            &s.links.mass,
            &s.links.alpha,
            &s.links.beta,
            &s.links.momenta,
        ]
        .iter()
        .map(|c| {
            let p = c.params.iter().map(|(k, v)| (k.clone(), v.to_bits()));
            (c.id.clone(), p.collect())
        })
        .collect();
        (f, links, s.lock.locked, s.horizon.t.to_bits())
    }

    // ---- viewstate_tilted_nonlinear_roundtrip ----

    fn check_reproduces(view: &SimConfig, record: &str) {
        let back = restore(record)
            .unwrap_or_else(|e| panic!("the record does not reproduce the view: refused: {e}"));
        assert_eq!(
            config_bits(&back),
            config_bits(view),
            "the record does not reproduce the view: a field differs bitwise"
        );
        assert_eq!(&back, view, "the record does not reproduce the view");
        let p_view = view.links.link_params();
        let p_back = back.links.link_params();
        let p_default = LinkParams::<f64>::DEFAULT;
        let mut param_matters = false;
        for (s, t) in grid() {
            let (z, zb) = (z_at(&view.plane, s, t), z_at(&back.plane, s, t));
            assert_eq!(
                lbits(&zb),
                lbits(&z),
                "the record does not reproduce the view: z at ({s}, {t})"
            );
            assert_eq!(
                back.chart.window.at(s, t).map(f64::to_bits),
                view.chart.window.at(s, t).map(f64::to_bits),
                "the record does not reproduce the view: the window at ({s}, {t})"
            );
            let x = decode_at::<Off, f64>(&KernelLatent::new(z), &p_view).ic;
            let xb = decode_at::<Off, f64>(&KernelLatent::new(zb), &p_back).ic;
            assert_eq!(
                ic_bits(&xb),
                ic_bits(&x),
                "the record does not reproduce the view: the state at ({s}, {t})"
            );
            let x0 = decode_at::<Off, f64>(&KernelLatent::new(z), &p_default).ic;
            param_matters |= ic_bits(&x0) != ic_bits(&x);
        }
        assert!(
            param_matters,
            "the non-default q_max changes no pixel's state, so the test cannot see it"
        );
    }

    #[test]
    fn viewstate_tilted_nonlinear_roundtrip() {
        let view = tilted();
        for (name, c) in [
            ("mass", &view.links.mass),
            ("alpha", &view.links.alpha),
            ("momenta", &view.links.momenta),
        ] {
            let d = registry::slots()
                .into_iter()
                .find(|s| s.name == BLOCKS.iter().find(|b| b.0 == name).unwrap().1)
                .unwrap()
                .default;
            assert_ne!(c.id, d, "{name}'s link is the default");
        }
        assert_ne!(
            view.chart.window,
            Window::SQUARE,
            "the window is the square"
        );
        let record = export(&view).expect("a record");
        check_reproduces(&view, &record);
    }

    negative_control!(
        viewstate_tilted_nonlinear_roundtrip,
        "C6: the record with the non-default parameter stripped does not reproduce the view",
        expected = "the record does not reproduce the view",
        {
            let view = tilted();
            let record = export(&view).expect("a record");
            let v: Value = serde_json::from_str(&record).unwrap();
            let mut v = v;
            v["sim"]["links"]["momenta"]["params"] = serde_json::json!({});
            check_reproduces(&view, &v.to_string())
        }
    );

    negative_control!(
        viewstate_tilted_nonlinear_roundtrip_window,
        "a record whose window is the square does not reproduce a view off it",
        expected = "the record does not reproduce the view",
        {
            let view = tilted();
            let mut moved = view.clone();
            moved.chart.window = Window::SQUARE;
            check_reproduces(&view, &export(&moved).expect("a record"))
        }
    );

    // ---- viewstate_roundtrip_property ----

    /// Any finite, nonzero `f64`, normal or subnormal, of either sign.
    fn any_f64() -> impl Strategy<Value = f64> {
        prop_oneof![
            prop::num::f64::NORMAL | prop::num::f64::NEGATIVE | prop::num::f64::POSITIVE,
            prop::num::f64::SUBNORMAL | prop::num::f64::NEGATIVE | prop::num::f64::POSITIVE,
            -4.0f64..4.0,
        ]
        .prop_filter("nonzero", |x| *x != 0.0)
    }

    fn any_latent() -> impl Strategy<Value = Latent> {
        prop::array::uniform8(any_f64())
    }

    fn check_property(z0: Latent, q1: Latent, q2: Latent, w: [f64; 4], mu: f64, q: f64) {
        let mut links = Links::defaults();
        links.mass.params.insert("mu_max".to_owned(), mu);
        links.momenta.params.insert("q_max".to_owned(), q);
        let view = sim(
            Plane { z0, q1, q2 },
            Window {
                centre: [w[0], w[1]],
                half: [w[2], w[3]],
            },
            links,
        );
        let back = restore(&export(&view).expect("a record")).expect("a record restores");
        assert_eq!(
            config_bits(&back),
            config_bits(&view),
            "the record does not reload bitwise"
        );
    }

    #[test]
    fn viewstate_roundtrip_property() {
        let mu = registry::tunables()
            .iter()
            .find(|t| t.param == "mu_max")
            .map(|t| t.lo..=t.hi)
            .unwrap();
        let q = registry::tunables()
            .iter()
            .find(|t| t.param == "q_max")
            .map(|t| t.lo..=t.hi)
            .unwrap();
        let strategy = (
            any_latent(),
            any_latent(),
            any_latent(),
            prop::array::uniform4(any_f64()),
            mu,
            q,
        );
        run(&strategy, |(z0, q1, q2, w, mu, q)| {
            check_property(z0, q1, q2, w, mu, q);
            Ok(())
        });
    }

    negative_control!(
        viewstate_roundtrip_property,
        "a reload compared against a view one ulp away must fail",
        expected = "the record does not reload bitwise",
        {
            let view = tilted();
            let back = restore(&export(&view).unwrap()).unwrap();
            let mut off = view.clone();
            off.plane.q1[3] = f64::from_bits(off.plane.q1[3].to_bits() + 1);
            assert_eq!(
                config_bits(&back),
                config_bits(&off),
                "the record does not reload bitwise"
            );
        }
    );

    // ---- viewstate_refuses_unread_links ----

    /// `edit` applied to the default view's record as JSON gives a record that is refused.
    fn check_refused(what: &str, edit: impl Fn(&mut Value)) {
        let mut v: Value = serde_json::from_str(&export(&tilted()).unwrap()).unwrap();
        let before = v.clone();
        edit(&mut v);
        assert_ne!(v, before, "{what}: the edit changed nothing");
        if let Ok(back) = restore(&v.to_string()) {
            panic!("a record with {what} was read back: {:?}", back.links);
        }
    }

    #[test]
    fn viewstate_refuses_unread_links() {
        check_refused("an unknown mass link", |v| {
            v["sim"]["links"]["mass"]["id"] = "softmax_tanh_v2".into()
        });
        check_refused("a momentum link on the α block", |v| {
            v["sim"]["links"]["alpha"]["id"] = "tanh_q".into();
            v["sim"]["links"]["alpha"]["params"] = serde_json::json!({"q_max": 2.0});
        });
        check_refused("a mass link on the β block", |v| {
            v["sim"]["links"]["beta"]["id"] = "softmax_tanh".into();
            v["sim"]["links"]["beta"]["params"] = serde_json::json!({"mu_max": 5.0});
        });
        // The bounded `β` links are no longer in the registry: a record naming one is refused as unknown.
        for retired in ["sigmoid_beta", "tanh_beta", "softsign_beta"] {
            check_refused(&format!("the removed β link {retired}"), |v| {
                v["sim"]["links"]["beta"]["id"] = retired.into()
            });
        }
        check_refused("no id", |v| {
            v["sim"]["links"]["alpha"]
                .as_object_mut()
                .unwrap()
                .remove("id");
        });
        check_refused("no params member", |v| {
            v["sim"]["links"]["beta"]
                .as_object_mut()
                .unwrap()
                .remove("params");
        });
        check_refused("q_max stripped", |v| {
            v["sim"]["links"]["momenta"]["params"] = serde_json::json!({})
        });
        check_refused("a parameter the entry does not take", |v| {
            v["sim"]["links"]["mass"]["params"] = serde_json::json!({"mu_max": 5.0})
        });
        check_refused("q_max renamed", |v| {
            v["sim"]["links"]["momenta"]["params"] = serde_json::json!({"qmax": 3.0})
        });
        check_refused("a block missing", |v| {
            v["sim"]["links"].as_object_mut().unwrap().remove("momenta");
        });
        check_refused("a fifth block", |v| {
            v["sim"]["links"]["extra"] =
                serde_json::json!({"id": "sigmoid_q", "params": {"q_max": 2.0}})
        });
        check_refused("no links group", |v| {
            v["sim"].as_object_mut().unwrap().remove("links");
        });
        check_refused("no window", |v| {
            v["sim"]["chart"].as_object_mut().unwrap().remove("window");
        });
    }

    negative_control!(
        viewstate_refuses_unread_links,
        "a record whose edit is a valid link swap is read back",
        expected = "was read back",
        check_refused("a valid swap", |v| {
            v["sim"]["links"]["alpha"]["id"] = "tanh_alpha".into()
        })
    );

    // ---- links_filled_from_the_slot_defaults ----

    /// The `links` object of `sim`'s canonical text, checked block by block against `links`: exactly four blocks, each
    /// exactly `{id, params}`, with `links`' ids and parameter values bitwise.
    fn check_filled(view: &SimConfig, links: &Links) {
        let v: Value = serde_json::from_str(&export(view).unwrap()).unwrap();
        let obj = v["sim"]["links"]
            .as_object()
            .unwrap_or_else(|| panic!("the text has no links object: {v}"));
        let mut names: Vec<&str> = obj.keys().map(String::as_str).collect();
        names.sort();
        assert_eq!(
            names,
            ["alpha", "beta", "mass", "momenta"],
            "the links object is not the four blocks"
        );
        for (name, want) in [
            ("mass", &links.mass),
            ("alpha", &links.alpha),
            ("beta", &links.beta),
            ("momenta", &links.momenta),
        ] {
            let b = obj[name].as_object().unwrap();
            let mut keys: Vec<&str> = b.keys().map(String::as_str).collect();
            keys.sort();
            assert_eq!(keys, ["id", "params"], "links.{name} is not {{id, params}}");
            assert_eq!(
                b["id"].as_str(),
                Some(want.id.as_str()),
                "the text does not carry links.{name}'s id"
            );
            let got: BTreeMap<String, u64> = b["params"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_f64().unwrap().to_bits()))
                .collect();
            let want_p: BTreeMap<String, u64> = want
                .params
                .iter()
                .map(|(k, v)| (k.clone(), v.to_bits()))
                .collect();
            assert_eq!(
                got, want_p,
                "the text does not carry links.{name}'s parameters"
            );
        }
    }

    #[test]
    fn links_filled_from_the_slot_defaults() {
        let d = Links::defaults();
        for ((name, slot_name), c) in BLOCKS.iter().zip([&d.mass, &d.alpha, &d.beta, &d.momenta]) {
            let s = slot(slot_name);
            assert_eq!(
                c.id, s.default,
                "links.{name} at the defaults is not its slot's default"
            );
            assert_eq!(
                c.params,
                tunable_defaults(s.default),
                "links.{name}'s parameters are not its entry's tunables at their defaults"
            );
        }
        let base = tilted();
        let mut at_defaults = base.clone();
        at_defaults.links = d.clone();
        check_filled(&at_defaults, &d);
        check_filled(&base, &base.links);
        // A non-default link, and a non-default parameter alone, each serialise differently.
        let mut one_link = at_defaults.clone();
        one_link.links.alpha = choice("tanh_alpha");
        let mut one_param = at_defaults.clone();
        one_param.links.mass.params.insert("mu_max".to_owned(), 4.0);
        let text = export(&at_defaults).unwrap();
        assert_ne!(
            export(&one_link).unwrap(),
            text,
            "a non-default link serialises as the default"
        );
        assert_ne!(
            export(&one_param).unwrap(),
            text,
            "a non-default parameter serialises as the default"
        );
    }

    negative_control!(
        links_filled_from_the_slot_defaults,
        "a view off the defaults must not carry the default links",
        expected = "the text does not carry links.",
        check_filled(&tilted(), &Links::defaults())
    );

    /// The workspace's crates directory.
    fn crates_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("crates/")
            .to_path_buf()
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).expect("a directory") {
            let p = e.expect("an entry").path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Each struct-field declaration in `text` (`name: Type,` on its own line, inside a `struct … {}`) whose name says it
    /// holds a link (`link`, `links`, `…_link`, `link_id…`) or is a registry tunable's name, and whose type is not `Links`
    /// or a borrow of it, as `(line, text)`.
    fn link_fields(text: &str, tunables: &[&str]) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let mut depth_in_struct: Option<usize> = None;
        let mut depth = 0usize;
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.starts_with("//") {
                continue;
            }
            let opens = line.matches('{').count();
            let closes = line.matches('}').count();
            if depth_in_struct.is_none() && (line.contains("struct ") && line.ends_with('{')) {
                depth_in_struct = Some(depth);
            } else if depth_in_struct.is_some_and(|d| depth == d + 1) {
                let decl = line
                    .trim_start_matches("pub(crate) ")
                    .trim_start_matches("pub ");
                if let Some((name, ty)) = decl.split_once(':') {
                    let (name, ty) = (name.trim(), ty.trim().trim_end_matches(','));
                    let named_link = name == "link"
                        || name == "links"
                        || name.ends_with("_link")
                        || name.starts_with("link_")
                        || name.ends_with("_links");
                    let named_param = tunables.contains(&name);
                    // A borrow of the one `Links` holds nothing of its own.
                    let ok_type = ty == "Links"
                        || ty == "&'a Links"
                        || ty.starts_with("PhantomData")
                        || ty == "LinkedViews";
                    if (named_link || named_param) && !ok_type && !name.contains(' ') {
                        out.push((n + 1, raw.to_owned()));
                    }
                }
            }
            depth = depth + opens - closes.min(depth + opens);
            if depth_in_struct.is_some_and(|d| depth <= d) {
                depth_in_struct = None;
            }
        }
        out
    }

    #[test]
    fn links_one_place() {
        let tunables: Vec<&str> = registry::tunables().iter().map(|t| t.param).collect();
        // The registry itself (`ledger`) defines the links and does not hold a choice of one; `kernel::generated` is the
        // kernel's uniform the parameters are read into per dispatch, not a record.
        let mut files = Vec::new();
        for c in std::fs::read_dir(crates_dir()).unwrap() {
            let src = c.unwrap().path().join("src");
            if src.is_dir() && !src.starts_with(crates_dir().join("ledger")) {
                rust_files(&src, &mut files);
            }
        }
        let generated = crates_dir().join("kernel/src/generated");
        let mut found = Vec::new();
        for f in files.iter().filter(|f| !f.starts_with(&generated)) {
            let text = std::fs::read_to_string(f).unwrap();
            for (n, l) in link_fields(&text, &tunables) {
                found.push(format!("{}:{n}: {}", f.display(), l.trim()));
            }
        }
        assert!(
            files.len() > 50,
            "the scan read {} files: it is not reading the sources",
            files.len()
        );
        assert!(
            found.is_empty(),
            "a struct outside Links holds a link id or parameter: {found:#?}"
        );
    }

    negative_control!(
        links_one_place,
        "a second struct holding a link id must be found",
        expected = "holds a link id or parameter",
        {
            let text = "pub struct Figure {\n    pub alpha_link: String,\n    pub q_max: f64,\n}\n";
            let found = link_fields(text, &["q_max"]);
            assert!(
                found.is_empty(),
                "a struct outside Links holds a link id or parameter: {found:?}"
            );
        }
    );

    // ---- links_written_in_full_every_removal_refused ----

    fn check_full(text: &str) {
        let v: Value = serde_json::from_str(text).unwrap();
        for (name, slot_name) in BLOCKS {
            let id = slot(slot_name).default;
            let b = &v["sim"]["links"][name];
            assert_eq!(
                b["id"].as_str(),
                Some(id),
                "the links are not written in full: links.{name}.id"
            );
            for (p, d) in tunable_defaults(id) {
                assert_eq!(
                    b["params"][&p].as_f64().map(f64::to_bits),
                    Some(d.to_bits()),
                    "the links are not written in full: links.{name}.params.{p}"
                );
            }
        }
    }

    /// No serde attribute in `src` skips or defaults a field, but the slice frame's `tilt_map`, `tau1` and `tau2`.
    fn check_no_defaulted_field(src: &str) {
        let lines: Vec<&str> = src.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if !l.trim_start().starts_with("#[serde") {
                continue;
            }
            let field = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.starts_with("#[") && !l.starts_with("///"))
                .unwrap_or("");
            let slice_frame =
                ["pub tilt_map: TiltMap,", "pub tau1: f64,", "pub tau2: f64,"].contains(&field);
            assert!(
                slice_frame || (!l.contains("skip_serializing") && !l.contains("default")),
                "sim_config.rs has `{}`",
                l.trim()
            );
        }
    }

    #[test]
    fn links_written_in_full_every_removal_refused() {
        let mut view = tilted();
        view.links = Links::defaults();
        let text = export(&view).unwrap();
        check_full(&text);
        // Every tunable of every default entry is written: at least one per parameterised entry the defaults use.
        assert!(
            text.contains("\"mu_max\"") && text.contains("\"q_max\""),
            "the links are not written in full: {text}"
        );
        // No serde attribute in the file defining Links and LinkChoice skips or defaults a field.
        let src = std::fs::read_to_string(crates_dir().join("engine/src/contract/sim_config.rs"))
            .unwrap();
        check_no_defaulted_field(&src);
        let defaulted = format!("{src}    #[serde(default)]\n    pub mass: LinkChoice,\n");
        assert!(
            std::panic::catch_unwind(|| check_no_defaulted_field(&defaulted)).is_err(),
            "a defaulted link field passed the scan"
        );
        // Removing any one parameter, or any one block's id, is refused.
        let v: Value = serde_json::from_str(&text).unwrap();
        for (name, _) in BLOCKS {
            let params: Vec<String> = v["sim"]["links"][name]["params"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            for p in params {
                let mut w = v.clone();
                w["sim"]["links"][name]["params"]
                    .as_object_mut()
                    .unwrap()
                    .remove(&p);
                assert!(
                    restore(&w.to_string()).is_err(),
                    "a record without links.{name}.params.{p} was read back"
                );
            }
            let mut w = v.clone();
            w["sim"]["links"][name]
                .as_object_mut()
                .unwrap()
                .remove("id");
            assert!(
                restore(&w.to_string()).is_err(),
                "a record without links.{name}.id was read back"
            );
        }
    }

    negative_control!(
        links_written_in_full_every_removal_refused,
        "a text with mu_max removed is not written in full",
        expected = "the links are not written in full",
        {
            let mut view = tilted();
            view.links = Links::defaults();
            let mut v: Value = serde_json::from_str(&export(&view).unwrap()).unwrap();
            v["sim"]["links"]["mass"]["params"]
                .as_object_mut()
                .unwrap()
                .remove("mu_max");
            check_full(&v.to_string())
        }
    );

    // ---- lock_window_undo_under_key ----

    fn lk() -> InvariantLK<f64> {
        InvariantLK(Invariant {
            z_cfg: [0.15, -0.35],
            z_mass: [-0.2, 0.4],
            k_max: 2.0,
            gamma_k: 1.5,
        })
    }

    fn tol() -> Tolerances {
        Tolerances::register(f64::EPSILON)
    }

    type Send = fn(&mut StateStore, Vec<SetField>, u64);

    fn under_key(st: &mut StateStore, edits: Vec<SetField>, key: u64) {
        for e in edits {
            st.set_field_under(e, HistoryKey(key));
        }
    }

    fn check_lock_undo(send: Send) {
        let window = Window {
            centre: [0.45, 0.55],
            half: [0.2, 0.15],
        };
        let mut start = tilted();
        start.links = Links::defaults();
        start.chart.window = window;
        let mut st = store(start.clone());
        let first = set_on_chart(&lk(), &window, 0.7, 0.35, &tol()).expect("a lock");
        assert!(
            first
                .edits
                .iter()
                .any(|e| matches!(e.edit, Edit::Sim(SimField::Window(w)) if w == first.window)),
            "the lock's command carries no window edit"
        );
        send(&mut st, first.edits.to_vec(), 7);
        let locked = st.snapshot().sim;
        assert_eq!(
            locked.chart.window, first.window,
            "the store's window is not the lock's"
        );
        assert!(locked.lock.locked, "the store is not locked");
        assert_eq!(
            st.snapshot().history.undo_depth,
            1,
            "the lock is not one history entry"
        );
        // A second lock, re-centred again, under a fresh key: a second entry.
        let second = set_on_chart(&lk(), &first.window, 0.25, 0.6, &tol()).expect("a lock");
        send(&mut st, second.edits.to_vec(), 8);
        assert_eq!(
            st.snapshot().history.undo_depth,
            2,
            "the second lock is not its own entry"
        );
        st.undo();
        assert_eq!(
            config_bits(&st.snapshot().sim),
            config_bits(&locked),
            "one undo did not restore the first lock"
        );
        st.undo();
        let undone = st.snapshot();
        assert_eq!(
            config_bits(&undone.sim),
            config_bits(&start),
            "one undo did not restore z₀, the lock group and the window"
        );
        assert_eq!(
            undone.history.undo_depth, 0,
            "the lock left an entry behind"
        );
        st.redo();
        assert_eq!(
            config_bits(&st.snapshot().sim),
            config_bits(&locked),
            "one redo did not set the lock again"
        );
    }

    #[test]
    fn lock_window_undo_under_key() {
        check_lock_undo(under_key);
    }

    negative_control!(
    lock_window_undo_under_key,
    "a lock sent edit by edit with no key is three entries, so one undo leaves z₀ and the lock group set",
    expected = "is not one history entry",
    check_lock_undo(|st, edits, _| {
        for e in edits {
            st.set_field(e);
        }
    })
);

    negative_control!(
        lock_window_undo_dropped,
        "a lock whose command drops the window edit leaves the window unmoved",
        expected = "the store's window is not the lock's",
        check_lock_undo(|st, edits, key| {
            let kept = edits
                .into_iter()
                .filter(|e| !matches!(e.edit, Edit::Sim(SimField::Window(_))))
                .collect();
            under_key(st, kept, key)
        })
    );

    // ---- history_key_drag (gui_state_contract §2) ----

    fn horizon(t: f64) -> SetField {
        SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
            no_history: false,
        }
    }

    fn check_drag(send: fn(&mut StateStore, SetField, u64)) {
        let mut st = store(tilted());
        for t in [80.0, 90.0, 120.0, 150.0] {
            send(&mut st, horizon(t), 3);
        }
        assert_eq!(
            st.snapshot().history.undo_depth,
            1,
            "a drag is not one history entry"
        );
        send(&mut st, horizon(60.0), 4);
        assert_eq!(
            st.snapshot().history.undo_depth,
            2,
            "a new key did not close the drag's entry"
        );
        st.undo();
        assert_eq!(
            st.snapshot().sim.horizon.t,
            150.0,
            "the drag's after is not its last value"
        );
        st.undo();
        assert_eq!(
            st.snapshot().sim.horizon.t,
            75.0,
            "the drag's before is not its start"
        );
        st.redo();
        assert_eq!(
            st.snapshot().sim.horizon.t,
            150.0,
            "the drag's redo is not its last value"
        );
    }

    #[test]
    fn history_key_drag() {
        check_drag(|st, e, k| st.set_field_under(e, HistoryKey(k)));
    }

    negative_control!(
        history_key_drag,
        "a drag whose frames each carry a fresh key is an entry per frame",
        expected = "a drag is not one history entry",
        check_drag({
            fn fresh(st: &mut StateStore, e: SetField, _: u64) {
                let n = st.snapshot().history.undo_depth as u64 + 100;
                st.set_field_under(e, HistoryKey(n));
            }
            fresh
        })
    );
}

/// The free-fall plane as a view: the registry chart `ThirdBody` over `[−1.5, 1.5]²`, its masses 3:4:5 in the sim key.
fn free_fall_sim(latent_instead: bool) -> SimConfig {
    let mut s = sim(Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    });
    s.chart.window = Window {
        centre: [0.0; 2],
        half: [1.5; 2],
    };
    if !latent_instead {
        s.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses");
    }
    s
}

fn check_third_body_roundtrip(latent_instead: bool) {
    check_plane_roundtrip(
        "ThirdBody",
        free_fall_sim(latent_instead),
        free_fall_sim(false).chart,
    );
}

/// The chart `name` written with the key `sim` reads back as that chart with `want`'s id, masses and window, from its
/// record and from the payload an image carries.
fn check_plane_roundtrip(name: &str, sim: SimConfig, want: engine::contract::sim_config::Chart) {
    let written = ChartRecord {
        chart: Chart::Map(Map::Kernel(
            KernelMap::named(name).expect("the registry names the plane"),
        )),
        edges: EdgeKinds::default(),
    };
    let record = export_chart(&sim, &written).expect("a record");
    let (sim_back, chart_back) = restore_chart(&record).expect("the record restores");
    assert!(
        chart_back == written,
        "the chart read back is not the one written"
    );
    assert_eq!(
        sim_back.chart, want,
        "the masses read back are not the ones written"
    );
    let uniforms = SimUniforms::default();
    let payload =
        payload_for(&sim, &written, &render_state(), &settings(&uniforms)).expect("a payload");
    let read = Payload::from_bytes(&payload.to_bytes().expect("bytes")).expect("the payload reads");
    assert!(
        chart_of(&read).expect("the chart reads") == written,
        "the payload's chart is not the one written"
    );
    let params: engine::contract::sim_config::Chart =
        serde_json::from_value(read.slice.chart.params.clone()).expect("the chart params read");
    assert_eq!(
        params, want,
        "the masses read back are not the ones written"
    );
}

#[test]
fn third_body_chart_roundtrips() {
    check_third_body_roundtrip(false);
}

negative_control!(
    third_body_chart_roundtrips,
    "a sim key that names the latent chart in the masses' place",
    expected = "the masses read back are not the ones written",
    check_third_body_roundtrip(true)
);

// Criterion, written before the run: the side-ratio plane at the masses 3:4:5 over a panned window reads back, id, masses
// and window, from a chart record and from an image's payload. Control: the free-fall plane's key in its place.
fn check_side_ratio_roundtrip(free_fall: bool) {
    let mut sim = Preset::SideRatio.sim();
    sim.chart.id = ChartId::side_ratio([3.0, 4.0, 5.0]).expect("positive masses");
    sim.chart.window = Window {
        centre: [1.25, 0.75],
        half: [0.5, 0.25],
    };
    let want = sim.chart.clone();
    if free_fall {
        sim.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses");
    }
    check_plane_roundtrip("SideRatio", sim, want);
}

#[test]
fn side_ratio_chart_roundtrips() {
    check_side_ratio_roundtrip(false);
}

negative_control!(
    side_ratio_chart_roundtrips,
    "the free-fall plane's key in its place",
    expected = "the masses read back are not the ones written",
    check_side_ratio_roundtrip(true)
);
