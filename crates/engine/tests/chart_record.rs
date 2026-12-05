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
//! - `old_records_are_refused_by_name`: a ViewState record with no `schema`, and an embedded record with no
//!   `build.format`, are each refused with `principia-view-state-v1` or `principia-image-record-v1` and the format this
//!   build reads in the message, not a missing field's.
//! - Each has a control that writes only the chart's id: the chart read back is not the one written and the states
//!   differ.

mod path_shim;
mod path_support;

use engine::chart_authoring::composed::{Charts, Composed};
use engine::chart_authoring::registry::{
    AxisSpec, ChartSpec, Constraints, Expr, Extension, PairMap, Primitive, Registry, Warp,
};
use engine::chart_authoring::validate::validate_spec;
use engine::chart_record::{Chart, ChartRecord};
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::sim_config::{Plane, SimConfig};
use engine::contract::sim_uniforms::SimUniforms;
use engine::contract::view_state::{export_chart, restore_chart};
use engine::edge::key::EdgeKinds;
use engine::edge::resolve::Control;
use engine::edge::Kind;
use engine::embed_payload::{chart_of, payload_for, Settings};
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves};
use engine::path::saved::Saved;
use engine::path::{BlendPath, Map, Segment, View};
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
        fast_math: engine::contract::fast_math::FastMath::Off,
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
                Chart::Latent => Map::Latent,
                Chart::Kernel(k) => Map::Kernel(*k),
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
        "principia-view-state-v2",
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
        "principia-image-record-v2",
    );
}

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
            "principia-view-state-v2",
        )
    }
);
