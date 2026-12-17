//! The escape rule and the stop option in the saved state: `SimConfig::escape` rides in the ViewState record, is a sim
//! key, and reaches the march.
//!
//! **Criteria, written before the first run.**
//! - `escape_roundtrips_every_rule`: for each of the five rules with the stop option off and on, `restore(export(sim))`
//!   gives back the same rule and stop option and the same text; the ten texts are pairwise different; a text with the
//!   rule dropped, or the stop option dropped, or a parameter the rule does not take, is refused.
//! - `escape_roundtrips_through_the_embedded_record`: for the same ten groups, the payload's bytes read back by
//!   `Payload::from_bytes` give, through `escape_of`, the group written; a payload with the rule dropped is refused.
//! - `stop_reaches_every_key`: with the stop option on in a `SimConfig`, the march key the first slice
//!   (`first_slice::uniforms_for`), the f64 precision march (`precision::march_key`; the inspector's) and the trajectory
//!   provider (`Integrated::under`) build from it all have it on, and with it off all have it off.
//! - `the_rule_reaches_the_march`: on a 12 × 12 field at `T = 20` over the plane `z₀ = (0,0,1,0,0,0,0,0)`, `q₁ = 1·z_q0`,
//!   `q₂ = 1·z_q1`, the class histogram under Closure differs from Fewbody's, and under the Distance floor the stop
//!   option on gives a histogram different from off. (Measured beforehand in a release build: Fewbody 140 triple
//!   ejections and 4 collisions, Closure 122 and 22; the Distance floor 138 triple ejections, 2 + 2 single escapes and 2
//!   collisions with the stop option off, 71 + 71 single escapes and 2 collisions with it on.)

use engine::contract::fast_math::FastMath;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::sim_config::{
    Chart, Collision, Escape, EscapeRule, Horizon, Integrator, KernelVariant, Latent, Links, Lock,
    Plane, Quality, SimConfig, Slice, SliceFrame, Window, Z_Q3,
};
use engine::contract::sim_uniforms::SimUniforms;
use engine::contract::view_state::{export, restore};
use engine::embed_payload::{escape_of, payload, Settings};
use engine::field::field;
use render::embed::payload::Payload;
use validation::negative_control;

fn axis(k: usize, x: f64) -> Latent {
    std::array::from_fn(|i| if i == k { x } else { 0.0 })
}

fn sim(rule: EscapeRule, stop: bool, t: f64) -> SimConfig {
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane: Plane {
            z0: axis(2, 1.0),
            q1: axis(2, 1.0),
            q2: axis(3, 1.0),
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
        horizon: Horizon::at(t),
        collision: Collision::default(),
        escape: Escape {
            rule,
            params: Default::default(),
            stop_on_escape: stop,
        },
        quality: Quality::default(),
    }
}

/// `record` restores to `sim`'s escape group and `sim`'s own text.
fn check_roundtrip(sim: &SimConfig, record: &str) {
    let back = restore(record).unwrap_or_else(|e| panic!("the record does not restore: {e}"));
    assert_eq!(
        (back.escape.rule, back.escape.stop_on_escape),
        (sim.escape.rule, sim.escape.stop_on_escape),
        "the record does not restore the escape group"
    );
    assert_eq!(
        export(&back).expect("a text"),
        export(sim).expect("a text"),
        "the record does not restore the escape group: its text differs"
    );
}

#[test]
fn escape_roundtrips_every_rule() {
    let mut texts = Vec::new();
    for rule in EscapeRule::ALL {
        for stop in [false, true] {
            let sim = sim(rule, stop, 50.0);
            let record = export(&sim).expect("a text");
            check_roundtrip(&sim, &record);
            texts.push(record);
        }
    }
    let n = texts.len();
    texts.sort();
    texts.dedup();
    assert_eq!(texts.len(), n, "two escape groups share one text");
    let record = export(&sim(EscapeRule::Chazy, true, 50.0)).expect("a text");
    for (what, cut) in [
        ("the rule dropped", r#""rule":"chazy","#),
        ("the stop option dropped", r#","stop_on_escape":true"#),
    ] {
        let dropped = record.replace(cut, "");
        assert_ne!(dropped, record, "{what}: nothing was cut");
        assert!(restore(&dropped).is_err(), "{what}: the record restores");
    }
    let extra = record.replace(r#""params":{}"#, r#""params":{"tau":0.5}"#);
    assert_ne!(extra, record);
    assert!(
        restore(&extra).is_err(),
        "a parameter the rule does not take restores"
    );
}

negative_control!(
    escape_roundtrips_every_rule,
    "a record with the rule dropped, read as if it restored, must fail the round trip",
    expected = "the record does not restore",
    {
        let sim = sim(EscapeRule::Chazy, true, 50.0);
        let record = export(&sim).expect("a text");
        let dropped = record.replace(r#""rule":"chazy","#, "");
        assert_ne!(dropped, record, "the control cut nothing");
        check_roundtrip(&sim, &dropped)
    }
);

/// The record of `sim` with `cut` left out of its slice frame, and nothing else changed, must not restore.
fn check_slice_frame_required(cut: &str) {
    let record = export(&sim(EscapeRule::Fewbody, false, 50.0)).expect("a text");
    let dropped = record.replacen(cut, "", 1);
    assert_ne!(dropped, record, "{cut}: nothing was cut");
    assert!(
        restore(&dropped).is_err(),
        "{cut}: a record without it restores"
    );
}

#[test]
fn slice_frame_fields_are_required() {
    for cut in [r#""tau1":0,"#, r#""tau2":0,"#, r#""tilt_map":"sheet","#] {
        check_slice_frame_required(cut);
    }
}

negative_control!(
    slice_frame_fields_are_required,
    "a cut that takes nothing out of the record",
    expected = "nothing was cut",
    check_slice_frame_required(r#""tau3":0,"#)
);

/// The class histogram of the field of `sim`, 12 × 12.
fn histogram(sim: &SimConfig) -> Vec<((u32, u32), usize)> {
    field(sim, [12, 12])
        .expect("a field")
        .histogram()
        .into_iter()
        .map(|(o, n)| ((o.state, o.detail), n))
        .collect()
}

/// The payload's bytes of `sim`, as embedded.
fn embedded(sim: &SimConfig) -> Vec<u8> {
    let uniforms = SimUniforms::default();
    let render = RenderState {
        stain_graph: StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    };
    let settings = Settings {
        uniforms: &uniforms,
        fast_math: FastMath::Off,
        ensemble: (0, 1),
        brightness: None,
        quality: Default::default(),
    };
    payload(sim, &render, &settings)
        .expect("a payload")
        .to_bytes()
        .expect("bytes")
}

/// The embedded bytes read back give `sim`'s escape group.
fn check_embedded(sim: &SimConfig, bytes: &[u8]) {
    let read = Payload::from_bytes(bytes)
        .unwrap_or_else(|e| panic!("the embedded record does not restore the escape group: {e}"));
    let back = escape_of(&read)
        .unwrap_or_else(|e| panic!("the embedded record does not restore the escape group: {e}"));
    assert_eq!(
        back, sim.escape,
        "the embedded record does not restore the escape group"
    );
}

#[test]
fn escape_roundtrips_through_the_embedded_record() {
    for rule in EscapeRule::ALL {
        for stop in [false, true] {
            let sim = sim(rule, stop, 50.0);
            check_embedded(&sim, &embedded(&sim));
        }
    }
}

negative_control!(
    escape_roundtrips_through_the_embedded_record,
    "an embedded record with the rule dropped must fail the round trip",
    expected = "the embedded record does not restore the escape group",
    {
        let sim = sim(EscapeRule::Chazy, true, 50.0);
        let mut raw: serde_json::Value = serde_json::from_slice(&embedded(&sim)).expect("JSON");
        raw["sim"]["escape"]
            .as_object_mut()
            .expect("an escape group")
            .remove("rule");
        check_embedded(&sim, &serde_json::to_vec(&raw).expect("bytes"))
    }
);

/// The horizon of the march tests, canonical time.
const T: f64 = 20.0;

/// The rule reaches the march: Closure gives a picture other than Fewbody's. `seen` is the rule the march is given in
/// place of Closure, the controls' bug.
fn check_rule(seen: EscapeRule) {
    let fewbody = histogram(&sim(EscapeRule::Fewbody, false, T));
    let asked = histogram(&sim(seen, false, T));
    assert_ne!(
        asked, fewbody,
        "the rule does not reach the march: Closure gives Fewbody's picture"
    );
}

/// The stop option reaches the march: the Distance floor stopping gives a picture other than its live one. `seen` is
/// the option the march is given in place of on.
fn check_stop(seen: bool) {
    let live = histogram(&sim(EscapeRule::DistanceFloor, false, T));
    let stopped = histogram(&sim(EscapeRule::DistanceFloor, seen, T));
    assert_ne!(
        stopped, live,
        "the stop option does not reach the march: stopping gives the live picture"
    );
}

#[test]
fn the_rule_reaches_the_march() {
    check_rule(EscapeRule::Closure);
}

negative_control!(
    the_rule_reaches_the_march,
    "a march given Fewbody whatever the config asks must fail the rule check",
    expected = "the rule does not reach the march",
    check_rule(EscapeRule::Fewbody)
);

#[test]
fn the_stop_reaches_the_march() {
    check_stop(true);
}

negative_control!(
    the_stop_reaches_the_march,
    "a march that never stops must fail the stop check",
    expected = "the stop option does not reach the march",
    check_stop(false)
);

/// The stop option of `asked` reaches every key built from a `SimConfig`. `seen` is the config the keys are built from in
/// place of `asked`, the controls' bug: a key that reads the default uniforms and not the sim config.
fn check_keys(asked: bool, seen: bool) {
    let from = sim(EscapeRule::Fewbody, seen, 50.0);
    let want = |what: &str, got: bool| {
        assert_eq!(
            got, asked,
            "the stop option does not reach the {what} key: asked {asked}, got {got}"
        )
    };
    want(
        "first slice",
        engine::first_slice::uniforms_for(&from)
            .expect("a key")
            .stop_on_escape,
    );
    want(
        "precision",
        engine::precision::march_key(&from)
            .expect("a key")
            .stop_on_escape,
    );
    want(
        "trajectory",
        engine::trajectory::Integrated::under(&from)
            .expect("a provider")
            .stop_on_escape(),
    );
}

#[test]
fn stop_reaches_every_key() {
    for stop in [false, true] {
        check_keys(stop, stop);
    }
}

negative_control!(
    stop_reaches_every_key,
    "keys built from a config without the option must fail the check",
    expected = "the stop option does not reach the",
    check_keys(true, false)
);
