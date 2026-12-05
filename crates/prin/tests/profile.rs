//! `prin profile`: the file it writes, the canonical serialisation of its config, the registered scenario, the diff,
//! `show`, the no-GPU header and the streamed trace.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use engine::contract::canonical;
use engine::contract::profile::{self, percentile, SCHEMA_V1};
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality, SimConfig,
    Slice, SliceFrame, Window, Z_Q3,
};
use serde::Serialize;
use serde_json::{json, Value};
use validation::spawn::Spawn;

#[path = "../../validation/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;

// ----- helpers -----

fn prin(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prin"))
        .args(args)
        .timed_output()
        .expect("prin does not run")
}

/// A fresh path in the tests' scratch directory; deleted when the test passes, kept when it fails.
fn scratch(name: &str) -> Scratch {
    Scratch::new(&format!("profile-{name}"))
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("a scratch path is not UTF-8")
}

/// Runs `prin profile --scenario synthetic_frames --frames N --json PATH`; the file's path and text.
fn synthetic(frames: u32) -> (Scratch, String) {
    let path = scratch("synthetic.jsonl");
    let out = prin(&[
        "profile",
        "--scenario",
        "synthetic_frames",
        "--frames",
        &frames.to_string(),
        "--json",
        path_str(&path),
    ]);
    assert!(
        out.status.success(),
        "prin profile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = fs::read_to_string(&path).expect("prin profile wrote no file");
    (path, text)
}

fn write_scratch(name: &str, text: &str) -> Scratch {
    let path = scratch(name);
    fs::write(&path, text).expect("cannot write a scratch file");
    path
}

/// The file's lines, without their newlines.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines().collect()
}

fn values_of(text: &str) -> Vec<Value> {
    lines_of(text)
        .iter()
        .map(|l| serde_json::from_str(l).expect("a line is not JSON"))
        .collect()
}

fn file_of(values: &[Value]) -> String {
    values.iter().map(|v| format!("{v}\n")).collect()
}

/// A validator for one place's line: the schema with its root pointed at `$defs/<place>`.
fn validator_for(place: &str) -> jsonschema::Validator {
    let mut schema: Value = serde_json::from_str(SCHEMA_V1).expect("profile_v1.json is not JSON");
    let root = schema
        .as_object_mut()
        .expect("profile_v1.json is not an object");
    root.remove("oneOf");
    root.insert("$ref".to_owned(), json!(format!("#/$defs/{place}")));
    jsonschema::validator_for(&schema).expect("profile_v1.json is not a JSON Schema")
}

/// Whether `line` has whitespace outside its strings: a compact line has none.
fn has_loose_whitespace(line: &str) -> bool {
    let (mut in_string, mut escaped) = (false, false);
    for c in line.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c.is_whitespace() {
            return true;
        }
    }
    false
}

fn fixture() -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/profile/base.jsonl"),
    )
    .expect("the base trace fixture is missing")
}

/// The skeleton `SimConfig` and `RenderState` a scenario leaves: the plane all zero, the lock unlocked, the horizon and
/// the playhead at 0, the empty groups empty, the rest as their constructors give them, and the stain graph the
/// backbone alone (gui_state_contract §2).
fn skeleton() -> (SimConfig, RenderState) {
    (
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                mapping: Default::default(),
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
            horizon: Horizon { t: 0.0 },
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

// ----- profile_file: the written file -----

/// The file is JSON Lines (telemetry §5): the header line, one compact line per frame, then the summary line,
/// each ended by a newline and each valid against its schema v1 line type; and the typed reader accepts it.
fn check_json_lines(text: &str, frames: usize) {
    let lines = lines_of(text);
    assert_eq!(
        lines.len(),
        frames + 2,
        "the file is not one header line, {frames} frame lines and one summary line"
    );
    assert!(text.ends_with('\n'), "the last line has no newline");
    let places = [
        validator_for("header_line"),
        validator_for("frame"),
        validator_for("summary_line"),
    ];
    for (i, line) in lines.iter().enumerate() {
        assert!(
            !line.is_empty() && !has_loose_whitespace(line),
            "line {} is not compact: {line}",
            i + 1
        );
        let value: Value = serde_json::from_str(line).expect("a line is not JSON");
        let (validator, place) = match i {
            0 => (&places[0], "header_line"),
            i if i == lines.len() - 1 => (&places[2], "summary_line"),
            _ => (&places[1], "frame"),
        };
        let errors: Vec<String> = validator
            .iter_errors(&value)
            .map(|e| e.to_string())
            .collect();
        assert!(
            errors.is_empty(),
            "line {} is not a valid {place}: {errors:?}",
            i + 1
        );
    }
    let trace = profile::read(text.as_bytes()).expect("the typed reader rejects the file");
    assert_eq!(
        trace.frames.len(),
        frames,
        "the reader read another frame count"
    );
}

#[test]
fn profile_file_is_json_lines_against_schema() {
    let (_file, text) = synthetic(5);
    check_json_lines(&text, 5);
    let (_file, empty) = synthetic(0);
    check_json_lines(&empty, 0);
}

validation::negative_control!(
    profile_file_is_json_lines_against_schema,
    "a pretty-printed file must fail the JSON Lines check",
    expected = "is not one header line",
    check_json_lines(
        &values_of(&synthetic(2).1)
            .iter()
            .map(|v| serde_json::to_string_pretty(v).unwrap() + "\n")
            .collect::<String>(),
        2
    )
);

/// The build hash `git rev-parse HEAD` names for this checkout, or `unknown` outside one, as `build.rs` stamps it.
fn expected_commit() -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .timed_output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// The header line holds the build hash and the config `{"scenario", "frames", "sim", "render", "decoder"}`, as text in the
/// canonical serialisation, `SimConfig` and `RenderState` as the skeleton serialises them; the two read
/// back to the skeleton.
fn check_provenance(header_line: &str, frames: u32, commit: &str) {
    let head: Value = serde_json::from_str(header_line).expect("the header line is not JSON");
    let header = &head["header"];
    assert_eq!(
        header["build"]["commit"],
        json!(commit),
        "the header's build hash is not the build's"
    );
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let features: Vec<&str> = if cfg!(feature = "controls") {
        vec!["controls"]
    } else {
        vec![]
    };
    assert_eq!(
        (&header["build"]["profile"], &header["build"]["features"]),
        (&json!(profile), &json!(features)),
        "the header's build profile or features are not the build's"
    );
    let config = header["config"]
        .as_object()
        .expect("the config is not an object");
    let keys: BTreeSet<&str> = config.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        BTreeSet::from(["scenario", "frames", "sim", "render", "decoder"]),
        "the config's keys are not scenario, frames, sim, render and decoder"
    );
    assert_eq!(
        config["frames"],
        json!(frames),
        "config.frames is not the frame count as a JSON number (R-327)"
    );
    let (sim, render) = skeleton();
    for (block, id) in [
        ("mass", &sim.links.mass.id),
        ("alpha", &sim.links.alpha.id),
        ("beta", &sim.links.beta.id),
        ("momenta", &sim.links.momenta.id),
    ] {
        assert_eq!(
            config["decoder"]["entries"][block],
            json!(
                engine::embed_payload::entry(id)
                    .expect("a registered link")
                    .hash
            ),
            "the header's {block} entry hash is not the registry entry `{id}`'s"
        );
    }
    let expected = format!(
        r#"{{"decoder":{},"frames":{frames},"render":{},"scenario":"synthetic_frames","sim":{}}}"#,
        canonical::to_string(&engine::embed_payload::decoder_record(&sim.links).unwrap()).unwrap(),
        canonical::to_string(&render).unwrap(),
        canonical::to_string(&sim).unwrap()
    );
    let at = header_line
        .find(r#""config":"#)
        .expect("the header line has no config");
    let text = header_line[at + r#""config":"#.len()..]
        .strip_suffix("}}")
        .expect("config is not the header's last key");
    assert_eq!(text, expected, "the config is not the canonical text");
    let read_sim: SimConfig =
        serde_json::from_value(config["sim"].clone()).expect("config.sim is not a SimConfig");
    let read_render: RenderState = serde_json::from_value(config["render"].clone())
        .expect("config.render is not a RenderState");
    assert_eq!(
        (read_sim, read_render),
        (sim, render),
        "the config does not read back to the skeleton"
    );
}

/// `text` with the backbone's combiner as a stain saves it, by value: the shipped pass-through's id, hash and source,
/// `version` null, its keys sorted (JCS).
fn saved_backbone(text: &str) -> String {
    use engine::contract::stain::assembled::node_source;
    use engine::contract::stain::graph::{NodeKind, Occupant};
    let source = node_source(NodeKind::Combiner, &Occupant::Named("pass_through".into()))
        .expect("the pass-through combiner")
        .expect("its source");
    let saved = format!(
        r#"{{"shader":{{"hash":"{}","id":"combiner/pass_through","source":{},"version":null}}}}"#,
        engine::contract::stain::saved::hash(&source),
        serde_json::to_string(&source).expect("a string")
    );
    text.replace(r#"{"builtin":"pass_through"}"#, &saved)
}

#[test]
fn profile_file_header_holds_build_hash_and_config() {
    let (_file, text) = synthetic(4);
    check_provenance(lines_of(&text)[0], 4, &expected_commit());
}

validation::negative_control!(
    profile_file_header_holds_build_hash_and_config,
    "a config written in declaration order, not the canonical key order, must fail",
    expected = "the config is not the canonical text",
    {
        let decoder =
            canonical::to_string(
                &engine::embed_payload::decoder_record(
                    &engine::contract::sim_config::Links::defaults(),
                )
                .unwrap(),
            )
            .unwrap();
        let render = r#""render":{"debug_view":false,"hover":{"at":null},"overlays":{"burrau_lattice":false,"clamped_saturated":false,"class_edges":false,"depth_colouring":false,"energy_drift":false,"forbidden_region":false,"grid":false,"nan_invalid_pixels":false,"priority_heatmap":false,"refine_flagged":false,"split_merge_activity":false,"substep_cap_hits":false,"substep_density":false,"t_end_contours":false,"tile_bounds":false},"palette":{},"playhead":{"t":0},"stain_graph":{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"},"params":{}},{"id":1,"kind":"out","occupant":"none","params":{}}],"wires":[{"from":0,"port":0,"to":1}]}}"#;
        let canonical_order = saved_backbone(&format!(
            r#""config":{{"decoder":{decoder},"frames":4,{render},"scenario":"synthetic_frames","#
        ));
        let declaration_order = saved_backbone(&format!(
            r#""config":{{"scenario":"synthetic_frames","decoder":{decoder},"frames":4,{render},"#
        ));
        let header = lines_of(&synthetic(4).1)[0].to_owned();
        assert!(
            header.contains(&canonical_order),
            "the control's canonical text is not in the header, so its rewrite would change nothing"
        );
        check_provenance(
            &header.replace(&canonical_order, &declaration_order),
            4,
            &expected_commit(),
        )
    }
);

/// `prin profile` reads the file back: `show` prints it and `diff` of it against itself finds no regression.
fn check_reads_back(path: &Path) {
    let show = prin(&["profile", "show", path_str(path)]);
    assert!(
        show.status.success(),
        "prin profile does not read it back: {}",
        String::from_utf8_lossy(&show.stderr)
    );
    let diff = prin(&[
        "profile",
        "diff",
        path_str(path),
        path_str(path),
        "--threshold",
        "0%",
    ]);
    assert_eq!(
        diff.status.code(),
        Some(0),
        "prin profile diff of the file against itself: {}",
        String::from_utf8_lossy(&diff.stdout)
    );
}

#[test]
fn profile_file_reads_back() {
    let (path, _) = synthetic(3);
    check_reads_back(&path);
}

validation::negative_control!(
    profile_file_reads_back,
    "a file without its header line must not read back",
    expected = "prin profile does not read it back",
    check_reads_back(&write_scratch(
        "headless.jsonl",
        &lines_of(&synthetic(3).1)[1..].join("\n")
    ))
);

// ----- profile_file: the canonical serialisation, JCS -----
//
// JCS itself (RFC 8785's test vectors, its number format, the refusals) is engine's `canonical_jcs`; here, the
// config's state serialises to the same bytes each time, in JCS's member order, a seed (u64) as a string.

/// Fields declared out of key order, a map, an optional value and a seed, to show the key order and the text.
#[derive(Serialize)]
struct Knobs {
    zeta: f64,
    alpha: u32,
    map: HashMap<String, i64>,
    mid: Option<String>,
    seed: u64,
}

fn knobs(order: &[(&str, i64)]) -> Knobs {
    Knobs {
        zeta: 0.5,
        alpha: 3,
        map: order.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        mid: None,
        seed: 42,
    }
}

const KNOBS_TEXT: &str =
    r#"{"alpha":3,"map":{"a":-1,"b":2,"é":0},"mid":null,"seed":"42","zeta":0.5}"#;

/// Two serialisations of equal state are the same bytes, and those bytes are the canonical text `expected`.
fn check_same_text(first: &str, second: &str, expected: &str) {
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "equal state did not serialise to the same bytes"
    );
    assert_eq!(first, expected, "the text is not the canonical text");
}

#[test]
fn profile_file_canonical_same_bytes_twice() {
    let (sim, render) = skeleton();
    let (sim2, render2) = skeleton();
    check_same_text(
        &canonical::to_string(&sim).unwrap(),
        &canonical::to_string(&sim2).unwrap(),
        r#"{"chart":{"mapping":["warped","warped"],"window":{"centre":[0.5,0.5],"half":[0.5,0.5]}},"collision":{},"escape":{"params":{},"rule":"fewbody","stop_on_escape":false},"horizon":{"t":0},"integrator":{"regularisation":"heggie","stepper":"rk4"},"kernel_variant":"physics","links":{"alpha":{"id":"sigmoid_alpha","params":{}},"beta":{"id":"periodic_beta","params":{}},"mass":{"id":"softmax_tanh","params":{"mu_max":5}},"momenta":{"id":"sigmoid_q","params":{"q_max":2}}},"lock":{"locked":false,"z_locked":[0,0,0,0,0,0,0,0]},"plane":{"q1":[0,0,0,0,0,0,0,0],"q2":[0,0,0,0,0,0,0,0],"z0":[0,0,0,0,0,0,0,0]},"quality":{},"slice":{"frame":{"normal":5,"tau1":0,"tau2":0,"tilt_map":"sheet","tilt_x":5,"tilt_y":5}}}"#,
    );
    check_same_text(
        &canonical::to_string(&render).unwrap(),
        &canonical::to_string(&render2).unwrap(),
        &saved_backbone(
            r#"{"debug_view":false,"hover":{"at":null},"overlays":{"burrau_lattice":false,"clamped_saturated":false,"class_edges":false,"depth_colouring":false,"energy_drift":false,"forbidden_region":false,"grid":false,"nan_invalid_pixels":false,"priority_heatmap":false,"refine_flagged":false,"split_merge_activity":false,"substep_cap_hits":false,"substep_density":false,"t_end_contours":false,"tile_bounds":false},"palette":{},"playhead":{"t":0},"stain_graph":{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"},"params":{}},{"id":1,"kind":"out","occupant":"none","params":{}}],"wires":[{"from":0,"port":0,"to":1}]}}"#,
        ),
    );
    // Keys sort by their UTF-16 code units at every depth, whatever order the struct declares or the map iterates.
    check_same_text(
        &canonical::to_string(&knobs(&[("b", 2), ("é", 0), ("a", -1)])).unwrap(),
        &canonical::to_string(&knobs(&[("a", -1), ("é", 0), ("b", 2)])).unwrap(),
        KNOBS_TEXT,
    );
}

validation::negative_control!(
    profile_file_canonical_same_bytes_twice,
    "the struct's declaration order must fail the canonical-text check",
    expected = "the text is not the canonical text",
    {
        let decl = serde_json::to_string(&knobs(&[("a", -1)])).unwrap();
        check_same_text(&decl, &decl, KNOBS_TEXT)
    }
);

// ----- profile_scenario: the registered synthetic scenario -----

/// Each frame's scopes and events, in order: a scope as `stage/name/.../name`, an event as `stage!name`.
fn sequence(text: &str) -> Vec<Vec<String>> {
    fn walk(prefix: &str, scopes: &Value, out: &mut Vec<String>) {
        for scope in scopes.as_array().expect("scopes is not an array") {
            let path = format!(
                "{prefix}/{}",
                scope["name"].as_str().expect("a scope has no name")
            );
            out.push(path.clone());
            walk(&path, &scope["children"], out);
        }
    }
    let values = values_of(text);
    values[1..values.len() - 1]
        .iter()
        .map(|frame| {
            let mut out = Vec::new();
            for stage in ["integrate", "reduce", "colour", "upload", "present"] {
                let sections = &frame["stages"][stage];
                if sections.is_null() {
                    continue;
                }
                walk(stage, &sections["scopes"], &mut out);
                for event in sections["events"]
                    .as_array()
                    .expect("events is not an array")
                {
                    out.push(format!("{stage}!{}", event["name"].as_str().unwrap()));
                }
            }
            out
        })
        .collect()
}

/// Two runs of `frames` frames: the same frame count, and the same scope and event sequence, frame by frame.
fn check_same_sequence(first: &str, second: &str, frames: usize) {
    let (a, b) = (sequence(first), sequence(second));
    assert_eq!(
        (a.len(), b.len()),
        (frames, frames),
        "a run did not record {frames} frames"
    );
    assert!(
        a.iter().all(|f| !f.is_empty()),
        "a frame has no scope or event"
    );
    assert_eq!(a, b, "the two runs' scope / event sequence differs");
}

/// Each frame's scopes and events: the four batch stages, each one `synthetic` scope with one `synthetic_step` child,
/// and the integrate stage's `synthetic_frame` event (synthetic_frames, run.rs).
const FIXED: [&str; 9] = [
    "integrate/synthetic",
    "integrate/synthetic/synthetic_step",
    "integrate!synthetic_frame",
    "reduce/synthetic",
    "reduce/synthetic/synthetic_step",
    "colour/synthetic",
    "colour/synthetic/synthetic_step",
    "upload/synthetic",
    "upload/synthetic/synthetic_step",
];

/// Every frame has the fixed sequence.
fn check_fixed_sequence(text: &str) {
    for (i, frame) in sequence(text).iter().enumerate() {
        assert_eq!(
            frame, &FIXED,
            "frame {i} is not the fixed scope / event sequence"
        );
    }
}

#[test]
fn profile_scenario_fixed_sequence() {
    check_fixed_sequence(&synthetic(4).1);
}

validation::negative_control!(
    profile_scenario_fixed_sequence,
    "an event added to another stage must fail the fixed-sequence check",
    expected = "is not the fixed scope / event sequence",
    check_fixed_sequence(&synthetic(4).1.replace(
        r#""events":[]}"#,
        r#""events":[{"name":"synthetic_frame","at_ms":0.0,"detail":null}]}"#
    ))
);

/// The frames are measured and in place: indexed from 0; frame_ms > 0, and the frames' total at most the run's wall
/// clock, `elapsed_ms`; the four stages' ms sum to at most frame_ms; a scope's ms at most its stage's, a child's at
/// most its parent's; each stage's scope starting no earlier than the last's; the event at or before the first scope;
/// a batch render (no present stage, still camera and playhead), with nothing integrated and no memory tracked.
fn check_measured(text: &str, elapsed_ms: f64) {
    let values = values_of(text);
    let frames = &values[1..values.len() - 1];
    let mut total = 0.0;
    for (i, f) in frames.iter().enumerate() {
        let at = format!("frame {i}");
        assert_eq!(f["frame"], json!(i), "{at} is not indexed from 0");
        let frame_ms = f["frame_ms"].as_f64().unwrap();
        total += frame_ms;
        assert!(frame_ms > 0.0, "{at}: frame_ms is not measured");
        let mut stages = 0.0;
        let mut last_start = 0.0;
        for stage in ["integrate", "reduce", "colour", "upload"] {
            let ms = f["stage_ms"][stage].as_f64().unwrap();
            stages += ms;
            let scope = &f["stages"][stage]["scopes"][0];
            let child = &scope["children"][0];
            let start = scope["start_ms"].as_f64().unwrap();
            let scope_ms = scope["ms"].as_f64().unwrap();
            assert!(
                scope_ms <= ms && child["ms"].as_f64().unwrap() <= scope_ms,
                "{at}: a scope outlasts its stage, or a child its scope"
            );
            assert!(
                start >= last_start && child["start_ms"].as_f64().unwrap() >= start,
                "{at}: a scope starts before the one it follows"
            );
            last_start = start;
        }
        assert!(stages <= frame_ms, "{at}: the stages outlast the frame");
        let event = f["stages"]["integrate"]["events"][0]["at_ms"]
            .as_f64()
            .unwrap();
        assert!(
            event
                <= f["stages"]["integrate"]["scopes"][0]["start_ms"]
                    .as_f64()
                    .unwrap(),
            "{at}: the event is after the first scope"
        );
        assert_eq!(
            (
                &f["stage_ms"]["present"],
                &f["stages"]["present"],
                &f["camera_delta"],
                &f["playhead_dt"]
            ),
            (&Value::Null, &Value::Null, &json!(0.0), &json!(0.0)),
            "{at} is not a batch render"
        );
        for key in [
            "quads_computed",
            "quads_reused",
            "samples",
            "substeps_total",
            "leaf_count",
        ] {
            assert_eq!(f[key], json!(0), "{at}: {key} is not 0");
        }
        assert_eq!(
            f["live_memory"]["heap"],
            json!({ "bytes": 0, "by_kind": [] }),
            "{at}: memory is tracked"
        );
    }
    assert!(
        total <= elapsed_ms,
        "the frames' {total} ms exceed the run's {elapsed_ms} ms of wall clock"
    );
}

/// A run of `frames` frames, and the wall clock it took.
fn timed(frames: u32) -> (String, f64) {
    let start = std::time::Instant::now();
    let (_file, text) = synthetic(frames);
    (text, start.elapsed().as_secs_f64() * 1000.0)
}

#[test]
fn profile_scenario_frames_are_measured() {
    let (text, elapsed) = timed(20);
    check_measured(&text, elapsed);
}

validation::negative_control!(
    profile_scenario_frames_are_measured,
    "frames each claiming a second must fail the wall-clock check",
    expected = "of wall clock",
    {
        let (text, elapsed) = timed(3);
        let mut values = values_of(&text);
        let n = values.len();
        for f in &mut values[1..n - 1] {
            f["frame_ms"] = json!(1000.0);
        }
        check_measured(&file_of(&values), elapsed)
    }
);

#[test]
fn profile_scenario_same_sequence_twice() {
    check_same_sequence(&synthetic(6).1, &synthetic(6).1, 6);
}

validation::negative_control!(
    profile_scenario_same_sequence_twice,
    "a run with a renamed scope must fail the same-sequence check",
    expected = "scope / event sequence differs",
    check_same_sequence(
        &synthetic(6).1,
        &synthetic(6).1.replacen("synthetic_step", "renamed_step", 1),
        6
    )
);

/// `prin profile` refuses a scenario name that is not registered: it fails, names the reason, and writes no file.
fn check_refused_name(out: &Output, path: &Path) {
    assert!(!out.status.success(), "prin profile accepted the scenario");
    assert_eq!(out.status.code(), Some(2), "a refused run does not exit 2");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not a registered scenario"),
        "the refusal does not say the scenario is not registered"
    );
    assert!(!path.exists(), "a refused run wrote {}", path.display());
}

fn run_named(name: &str) -> (Output, Scratch) {
    let path = scratch("named.jsonl");
    let out = prin(&[
        "profile",
        "--scenario",
        name,
        "--frames",
        "3",
        "--json",
        path_str(&path),
    ]);
    (out, path)
}

#[test]
fn profile_scenario_unregistered_refused() {
    let (out, path) = run_named("deep_zoom_03");
    check_refused_name(&out, &path);
}

validation::negative_control!(
    profile_scenario_unregistered_refused,
    "the registered scenario must fail the refusal check",
    expected = "prin profile accepted the scenario",
    {
        let (out, path) = run_named("synthetic_frames");
        check_refused_name(&out, &path)
    }
);

// ----- profile_diff -----

/// `text` with every `integrate/quadtree` scope's ms multiplied by `factor`, so its p95 rises by `factor`.
fn raised(text: &str, factor: f64) -> String {
    let mut values = values_of(text);
    let n = values.len();
    for frame in &mut values[1..n - 1] {
        let ms = &mut frame["stages"]["integrate"]["scopes"][0]["ms"];
        *ms = json!(ms.as_f64().unwrap() * factor);
    }
    file_of(&values)
}

fn diff(base: &Path, new: &Path, threshold: &str) -> Output {
    prin(&[
        "profile",
        "diff",
        path_str(base),
        path_str(new),
        "--threshold",
        threshold,
    ])
}

/// NEW regresses on BASE in `integrate/quadtree` at `threshold`: the diff exits non-zero and flags that scope.
fn check_flags(base: &Path, new: &Path, threshold: &str) {
    let out = diff(base, new, threshold);
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(1),
        "the diff did not exit non-zero at --threshold {threshold}: {text}"
    );
    assert!(
        text.lines()
            .any(|l| l.starts_with("scope integrate/quadtree:") && l.ends_with("REGRESSION")),
        "the diff does not flag integrate/quadtree: {text}"
    );
}

/// No scope regresses at `threshold`: the diff exits zero.
fn check_passes(base: &Path, new: &Path, threshold: &str) {
    let out = diff(base, new, threshold);
    assert_eq!(
        out.status.code(),
        Some(0),
        "the diff did not exit zero at --threshold {threshold}: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn profile_diff_six_percent_regression() {
    let base = write_scratch("base.jsonl", &fixture());
    let new = write_scratch("raised6.jsonl", &raised(&fixture(), 1.06));
    check_flags(&base, &new, "5%");
    check_passes(&base, &new, "10%");
    check_passes(&base, &base, "0%");
}

validation::negative_control!(
    profile_diff_six_percent_regression,
    "a 4% rise must fail the regression check at --threshold 5%",
    expected = "the diff did not exit non-zero at --threshold 5%",
    check_flags(
        &write_scratch("base.jsonl", &fixture()),
        &write_scratch("raised4.jsonl", &raised(&fixture(), 1.04)),
        "5%"
    )
);

/// The p95 the diff reports for `integrate/quadtree` is `expected`.
fn check_p95_reported(stdout: &str, expected: f64) {
    let line = stdout
        .lines()
        .find(|l| l.starts_with("scope integrate/quadtree:"))
        .expect("no integrate/quadtree line");
    let base: f64 = line["scope integrate/quadtree: ".len()..]
        .split(" -> ")
        .next()
        .unwrap()
        .parse()
        .expect("the p95 is not a number");
    assert_eq!(base, expected, "the diff's p95 is not the nearest-rank p95");
}

#[test]
fn profile_diff_p95_is_nearest_rank() {
    // Nearest rank: the ⌈0.95 n⌉-th smallest.
    let ranks: Vec<f64> = (1..=20).map(f64::from).collect();
    assert_eq!(percentile(&ranks, 95), Some(19.0));
    assert_eq!(percentile(&[3.0, 1.0, 2.0], 95), Some(3.0));
    assert_eq!(percentile(&[7.0], 95), Some(7.0));
    assert_eq!(percentile(&[4.0, 2.0], 0), Some(2.0));
    assert_eq!(percentile(&[], 95), None);
    // The fixture's quadtree scope over its 20 frames: the 19th smallest.
    let text = fixture();
    let mut ms: Vec<f64> = values_of(&text)[1..21]
        .iter()
        .map(|f| {
            f["stages"]["integrate"]["scopes"][0]["ms"]
                .as_f64()
                .unwrap()
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let path = write_scratch("base.jsonl", &text);
    let out = diff(&path, &path, "5%");
    check_p95_reported(&String::from_utf8_lossy(&out.stdout), ms[18]);
}

validation::negative_control!(
    profile_diff_p95_is_nearest_rank,
    "the largest sample, not the 19th of 20, must fail the p95 check",
    expected = "the diff's p95 is not the nearest-rank p95",
    {
        let path = write_scratch("base.jsonl", &fixture());
        let out = diff(&path, &path, "5%");
        let max = values_of(&fixture())[1..21]
            .iter()
            .map(|f| {
                f["stages"]["integrate"]["scopes"][0]["ms"]
                    .as_f64()
                    .unwrap()
            })
            .fold(0.0, f64::max);
        check_p95_reported(&String::from_utf8_lossy(&out.stdout), max)
    }
);

/// `text` without the colour stage's `stain` scope in any frame.
fn without_stain(text: &str) -> String {
    let mut values = values_of(text);
    let n = values.len();
    for frame in &mut values[1..n - 1] {
        frame["stages"]["colour"]["scopes"] = json!([]);
    }
    file_of(&values)
}

/// A scope in only one file is listed as such, not compared, and does not make the diff exit non-zero.
fn check_missing_listed(base: &Path, new: &Path, listed: &str) {
    let out = diff(base, new, "5%");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(listed),
        "the missing scope is not listed as {listed:?}: {text}"
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "a missing scope made the diff exit non-zero"
    );
}

#[test]
fn profile_diff_missing_scope_listed() {
    let base = write_scratch("base.jsonl", &fixture());
    let fewer = write_scratch("nostain.jsonl", &without_stain(&fixture()));
    check_missing_listed(
        &base,
        &fewer,
        "scope colour/stain: only in BASE, not compared",
    );
    check_missing_listed(
        &fewer,
        &base,
        "scope colour/stain: only in NEW, not compared",
    );
}

validation::negative_control!(
    profile_diff_missing_scope_listed,
    "a diff with no missing scope must fail the listing check",
    expected = "the missing scope is not listed",
    {
        let base = write_scratch("base.jsonl", &fixture());
        check_missing_listed(&base, &base, "only in BASE")
    }
);

/// `--threshold` is a percentage ≥ 0 written as a plain decimal of at most 18 digits, `P%` or `P`: anything else is a
/// usage error, exit 2.
fn check_threshold_refused(base: &Path, threshold: &str) {
    let out = diff(base, base, threshold);
    assert_eq!(
        out.status.code(),
        Some(2),
        "--threshold {threshold} is not refused"
    );
}

#[test]
fn profile_diff_threshold_is_a_percentage() {
    let base = write_scratch("base.jsonl", &fixture());
    for bad in [
        "-5%",
        "-1",
        "nan",
        "inf%",
        "five",
        "5%%",
        "1e1%",
        ".5%",
        "",
        "1234567890.123456789%",
    ] {
        check_threshold_refused(&base, bad);
    }
    let new = write_scratch("raised6.jsonl", &raised(&fixture(), 1.06));
    check_flags(&base, &new, "5");
    check_passes(&base, &new, "10");
    check_passes(&base, &new, "123456789.123456789%");
}

validation::negative_control!(
    profile_diff_threshold_is_a_percentage,
    "a valid threshold must fail the refusal check",
    expected = "is not refused",
    check_threshold_refused(&write_scratch("base.jsonl", &fixture()), "5%")
);

/// One frame record: `frame_ms`, the five stages' ms (`present` `None` for a batch frame), and each stage's sections
/// from `sections`, by stage key.
fn frame_json(
    index: u64,
    frame_ms: f64,
    stage_ms: [Option<f64>; 5],
    sections: &[(&str, Value)],
) -> Value {
    let empty = json!({ "scopes": [], "gpu_passes": [], "allocations": [], "events": [] });
    let keys = ["integrate", "reduce", "colour", "upload", "present"];
    let mut ms = serde_json::Map::new();
    let mut stages = serde_json::Map::new();
    for (key, value) in keys.iter().zip(stage_ms) {
        ms.insert((*key).to_owned(), json!(value));
        let section = sections
            .iter()
            .find(|(k, _)| k == key)
            .map_or(empty.clone(), |(_, v)| v.clone());
        let section = if value.is_some() {
            section
        } else {
            Value::Null
        };
        stages.insert((*key).to_owned(), section);
    }
    let pool = json!({ "bytes": 0, "by_kind": [] });
    json!({
        "frame": index, "frame_ms": frame_ms, "quads_computed": 0, "quads_reused": 0, "samples": 0,
        "substeps_total": 0, "playhead_dt": 0.0, "camera_delta": 0.0, "tree_depth_max": 0, "leaf_count": 0,
        "dmin_nan_unset": 0, "dmin_negative_floored": 0, "stage_ms": ms, "stages": stages,
        "live_memory": { "heap": pool, "gpu": pool, "tile_cache": pool }
    })
}

fn scope_json(name: &str, ms: f64, children: Value) -> Value {
    json!({ "name": name, "start_ms": 0.0, "ms": ms, "children": children })
}

/// A trace of `frames`, with the fixture's header.
fn trace_of_frames(frames: &[Value]) -> String {
    let mut values = vec![values_of(&fixture())[0].clone()];
    values.extend_from_slice(frames);
    values.push(json!({ "leak_flags": null, "hot_paths": null }));
    file_of(&values)
}

/// Each compared scope's BASE p95, as the diff prints it.
fn reported(stdout: &str) -> Vec<(String, f64)> {
    stdout
        .lines()
        .filter_map(|l| {
            let (key, rest) = l.split_once(": ")?;
            let base = rest.split(" -> ").next()?.parse().ok()?;
            Some((key.to_owned(), base))
        })
        .collect()
}

/// Two frames: the first has `A` twice and a GPU pass `P` twice; the second has no present stage, no `A/B` and no
/// GPU pass.
fn scope_set_trace() -> String {
    let a_twice = json!({
        "scopes": [
            scope_json("A", 2.5, json!([scope_json("B", 0.5, json!([]))])),
            scope_json("A", 2.5, json!([]))
        ],
        "gpu_passes": [], "allocations": [], "events": []
    });
    let p_twice = json!({
        "scopes": [], "allocations": [], "events": [],
        "gpu_passes": [
            { "name": "P", "start_ms": 0.0, "ms": 0.25 },
            { "name": "P", "start_ms": 0.5, "ms": 0.75 }
        ]
    });
    let a_once = json!({
        "scopes": [scope_json("A", 4.0, json!([]))], "gpu_passes": [], "allocations": [], "events": []
    });
    trace_of_frames(&[
        frame_json(
            0,
            10.0,
            [Some(4.0), Some(3.0), Some(2.0), Some(1.0), Some(0.5)],
            &[("integrate", a_twice), ("reduce", p_twice)],
        ),
        frame_json(
            1,
            20.0,
            [Some(8.0), Some(6.0), Some(4.0), Some(2.0), None],
            &[("integrate", a_once)],
        ),
    ])
}

/// The diff's scope set and statistic (render_gui_spec § "Profiler"): the frame, the five stages (present
/// only where not null), each CPU scope by its path, each GPU pass; a scope twice in a frame summed; the p95 of two
/// samples the larger.
fn check_scope_set(stdout: &str) {
    let want: Vec<(String, f64)> = [
        ("frame", 20.0),
        ("stage integrate", 8.0),
        ("stage reduce", 6.0),
        ("stage colour", 4.0),
        ("stage upload", 2.0),
        ("stage present", 0.5),
        ("scope integrate/A", 5.0),
        ("scope integrate/A/B", 0.5),
        ("gpu pass reduce/P", 1.0),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_owned(), *v))
    .collect();
    assert_eq!(
        reported(stdout),
        want,
        "the diff's scope set or p95s are not the definition's"
    );
}

#[test]
fn profile_diff_scope_set() {
    let path = write_scratch("scopes.jsonl", &scope_set_trace());
    let out = diff(&path, &path, "0%");
    assert_eq!(out.status.code(), Some(0), "a trace regresses on itself");
    check_scope_set(&String::from_utf8_lossy(&out.stdout));
}

validation::negative_control!(
    profile_diff_scope_set,
    "the fixture's scopes must fail the scope-set check",
    expected = "are not the definition's",
    {
        let path = write_scratch("base.jsonl", &fixture());
        check_scope_set(&String::from_utf8_lossy(&diff(&path, &path, "0%").stdout))
    }
);

/// One batch frame whose `frame_ms` is `frame_ms` and whose integrate stage takes `integrate` ms.
fn one_frame(frame_ms: f64, integrate: f64) -> Scratch {
    let stage_ms = [Some(integrate), Some(0.0), Some(0.0), Some(0.0), None];
    write_scratch(
        "one.jsonl",
        &trace_of_frames(&[frame_json(0, frame_ms, stage_ms, &[])]),
    )
}

/// The regression rule at its edges: a rise of exactly P% is not one, and more is; from 0, no rise is not one and any
/// rise is.
fn check_edges(code: impl Fn(&Path, &Path, &str) -> Option<i32>) {
    let (base, plus25) = (one_frame(2.0, 0.0), one_frame(2.5, 0.0));
    let cases = [
        (
            &base,
            &plus25,
            "25%",
            Some(0),
            "a rise of exactly 25% at 25%",
        ),
        (&base, &plus25, "24.9%", Some(1), "a rise of 25% at 24.9%"),
        (&base, &base, "0%", Some(0), "no rise, from 0 too, at 0%"),
    ];
    for (b, n, threshold, want, what) in cases {
        assert_eq!(code(b, n, threshold), want, "{what}");
    }
    let from_zero = one_frame(2.0, 1.0);
    assert_eq!(
        code(&base, &from_zero, "1000000%"),
        Some(1),
        "a rise from 0 is not a regression"
    );
}

#[test]
fn profile_diff_regression_edges() {
    check_edges(|b, n, t| diff(b, n, t).status.code());
}

validation::negative_control!(
    profile_diff_regression_edges,
    "a diff that flags a rise equal to the threshold must fail the edge check",
    expected = "a rise of exactly 25% at 25%",
    check_edges(|b, n, t| {
        let p: f64 = t.trim_end_matches('%').parse().unwrap();
        diff(b, n, &format!("{}%", p - 0.001)).status.code()
    })
);

// ----- profile_diff: exactness, no frames, cut-off traces -----

/// The threshold compares exactly: a p95 of 100 → 107 is a rise of exactly 7%, so not a regression at
/// `--threshold 7%`, though `(107 − 100) / 100 × 100` in doubles is 7.000000000000001; and it is one at 6.99%.
fn check_exact(code: impl Fn(&Path, &Path, &str) -> Option<i32>) {
    let (base, new) = (one_frame(100.0, 0.0), one_frame(107.0, 0.0));
    assert_eq!(
        code(&base, &new, "7%"),
        Some(0),
        "100 -> 107 at --threshold 7% is called a regression"
    );
    assert_eq!(
        code(&base, &new, "6.99%"),
        Some(1),
        "100 -> 107 at --threshold 6.99% is not called a regression"
    );
    let (small, raised) = (one_frame(0.1, 0.0), one_frame(0.1 * 1.07, 0.0));
    // 0.1 · 1.07 in doubles is 0.10700000000000001, above 107% of the double 0.1: exactly, a regression at 7%.
    assert_eq!(
        code(&small, &raised, "7%"),
        Some(1),
        "a rise just over 7%, exactly, is not called a regression at 7%"
    );
}

#[test]
fn profile_diff_threshold_is_exact() {
    check_exact(|b, n, t| diff(b, n, t).status.code());
}

validation::negative_control!(
    profile_diff_threshold_is_exact,
    "the threshold as rounded floating-point arithmetic would take it must fail the exact check",
    expected = "100 -> 107 at --threshold 7% is called a regression",
    check_exact(|b, n, t| {
        let p: f64 = t.trim_end_matches('%').parse().unwrap();
        // (107 − 100) / 100 × 100 = 7.000000000000001 in doubles: just over 7, so 7% reads as a slightly lower bar.
        diff(b, n, &format!("{}%", p - 1e-12)).status.code()
    })
);

/// A NEW with no frame records exits 2, as an unreadable file does, and says why; so does a BASE with none.
fn check_no_frames(base: &Path, new: &Path) {
    let out = diff(base, new, "5%");
    assert_eq!(
        out.status.code(),
        Some(2),
        "a NEW with no frame records does not exit 2: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("has no frame records"),
        "the diff does not say NEW has no frame records: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn profile_diff_no_frames_new_exits_2() {
    let base = write_scratch("base.jsonl", &fixture());
    let empty = write_scratch("empty.jsonl", &trace_of_frames(&[]));
    check_no_frames(&base, &empty);
    // Header only: an incomplete session with no frames, likewise.
    let header = write_scratch("header.jsonl", &(lines_of(&fixture())[0].to_owned() + "\n"));
    check_no_frames(&base, &header);
    let out = diff(&empty, &base, "5%");
    assert_eq!(
        out.status.code(),
        Some(2),
        "a BASE with no frames is not refused"
    );
}

validation::negative_control!(
    profile_diff_no_frames_new_exits_2,
    "a NEW with frames must fail the no-frames check",
    expected = "a NEW with no frame records does not exit 2",
    {
        let base = write_scratch("base.jsonl", &fixture());
        check_no_frames(&base, &base)
    }
);

/// A cut-off or incomplete NEW: the diff prints "session incomplete" and the bytes dropped, then
/// compares NEW's frames as usual, so the exit code is the comparison's.
fn check_incomplete(new_text: &str, dropped: usize) {
    let base = write_scratch("base.jsonl", &fixture());
    let new = write_scratch("new.jsonl", new_text);
    let notice = format!("NEW: session incomplete; {dropped} bytes of a cut-off last line dropped");
    for (threshold, want) in [("5%", Some(1)), ("10%", Some(0))] {
        let out = diff(&base, &new, threshold);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.starts_with(&notice),
            "the diff does not print {notice:?} first: {stdout}"
        );
        assert_eq!(
    out.status.code(),
    want,
    "an incomplete NEW does not exit as its comparison at --threshold {threshold}: {stdout}"
);
    }
}

/// The fixture's frames, each integrate scope raised 6%, without its summary line.
fn raised_frames_only() -> String {
    lines_of(&raised(&fixture(), 1.06))[..21].join("\n") + "\n"
}

#[test]
fn profile_diff_incomplete_new() {
    check_incomplete(&format!("{}{CUT}", raised_frames_only()), CUT.len());
    check_incomplete(&raised_frames_only(), 0);
}

validation::negative_control!(
    profile_diff_incomplete_new,
    "a complete NEW must fail the session-incomplete check",
    expected = "the diff does not print",
    check_incomplete(&raised(&fixture(), 1.06), 0)
);

/// The report states each compared scope's change: in percent, or "from 0" where BASE's p95 is 0.
fn check_change_text(plus25: &str, from_zero: &str) {
    assert!(
        plus25
            .lines()
            .any(|l| l == "frame: 2 -> 2.5 (+25.00%)  REGRESSION"),
        "a 25% rise is not reported as +25.00%: {plus25}"
    );
    assert!(
        from_zero
            .lines()
            .any(|l| l == "stage integrate: 0 -> 1 (from 0)  REGRESSION"),
        "a rise from 0 is not reported as from 0: {from_zero}"
    );
}

#[test]
fn profile_diff_reports_the_change() {
    let base = one_frame(2.0, 0.0);
    let plus25 = diff(&base, &one_frame(2.5, 0.0), "1%");
    let from_zero = diff(&base, &one_frame(2.0, 1.0), "1%");
    check_change_text(
        &String::from_utf8_lossy(&plus25.stdout),
        &String::from_utf8_lossy(&from_zero.stdout),
    );
}

validation::negative_control!(
    profile_diff_reports_the_change,
    "a report without the change must fail the check",
    expected = "is not reported as +25.00%",
    check_change_text("frame: 2 -> 2.5  REGRESSION", "")
);

// ----- profile_show -----

fn show(path: &Path, pretty: bool) -> Output {
    let mut args = vec!["profile", "show", path_str(path)];
    if pretty {
        args.push("--pretty");
    }
    let out = prin(&args);
    assert!(
        out.status.success(),
        "prin profile show failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// `printed` is `file` with each line indented: more lines than the file, each record opening at the margin with its
/// members indented beneath, and it parses to the same values as the file's lines, in order.
fn check_pretty(file: &str, printed: &str) {
    assert!(
        printed.lines().count() > file.lines().count()
            && printed.lines().any(|l| l.starts_with("  \"")),
        "the printed trace is not indented"
    );
    let parsed: Vec<Value> = serde_json::Deserializer::from_str(printed)
        .into_iter::<Value>()
        .collect::<Result<_, _>>()
        .expect("the printed trace is not JSON");
    assert_eq!(
        parsed,
        values_of(file),
        "the printed JSON does not parse to the file's values"
    );
}

#[test]
fn profile_show_pretty_indents_each_line() {
    let (path, text) = synthetic(3);
    check_pretty(&text, &String::from_utf8(show(&path, true).stdout).unwrap());
    let base = write_scratch("base.jsonl", &fixture());
    check_pretty(
        &fixture(),
        &String::from_utf8(show(&base, true).stdout).unwrap(),
    );
}

validation::negative_control!(
    profile_show_pretty_indents_each_line,
    "the compact file itself must fail the indentation check",
    expected = "the printed trace is not indented",
    {
        let text = synthetic(3).1;
        check_pretty(&text, &text)
    }
);

/// Without `--pretty`, `show` prints the file's lines unchanged.
fn check_unchanged(file: &str, printed: &[u8]) {
    assert_eq!(
        printed,
        file.as_bytes(),
        "prin profile show changed the file's lines"
    );
}

#[test]
fn profile_show_plain_prints_lines_unchanged() {
    let (path, text) = synthetic(3);
    check_unchanged(&text, &show(&path, false).stdout);
}

validation::negative_control!(
    profile_show_plain_prints_lines_unchanged,
    "the pretty output must fail the unchanged check",
    expected = "prin profile show changed the file's lines",
    {
        let (path, text) = synthetic(3);
        check_unchanged(&text, &show(&path, true).stdout)
    }
);

/// A trace whose last line was cut off: `show` prints the whole file unchanged, and with `--pretty` the lines
/// before the cut, stating the bytes dropped on stderr; for a whole file (`cut` empty), it states nothing.
fn check_cut_off(file: &str, cut: &str, plain: &Output, pretty: &Output) {
    assert_eq!(
        plain.stdout,
        format!("{file}{cut}").into_bytes(),
        "show changed a cut-off file"
    );
    check_pretty(file, &String::from_utf8_lossy(&pretty.stdout));
    let note = String::from_utf8_lossy(&pretty.stderr);
    if cut.is_empty() {
        assert!(
            note.is_empty(),
            "show --pretty reports {note:?} for a whole file"
        );
    } else {
        assert!(
            note.contains(&format!("its {} bytes", cut.len())),
            "show --pretty does not state the {} bytes dropped",
            cut.len()
        );
    }
}

const CUT: &str = r#"{"frame":20,"frame_ms":1"#;

/// The fixture's header line and frames, without its summary line.
fn frames_only() -> String {
    lines_of(&fixture())[..21].join("\n") + "\n"
}

#[test]
fn profile_show_cut_off_last_line() {
    let file = frames_only();
    let path = write_scratch("cut.jsonl", &format!("{file}{CUT}"));
    check_cut_off(&file, CUT, &show(&path, false), &show(&path, true));
    let whole = write_scratch("whole.jsonl", &file);
    check_cut_off(&file, "", &show(&whole, false), &show(&whole, true));
}

validation::negative_control!(
    profile_show_cut_off_last_line,
    "a whole file taken for a cut-off one must fail the check",
    expected = "show changed a cut-off file",
    {
        let file = frames_only();
        let path = write_scratch("whole.jsonl", &file);
        check_cut_off(&file, CUT, &show(&path, false), &show(&path, true))
    }
);

// ----- a cut-off line after the summary line -----

/// A summary-shaped line cut off before its end.
const CUT_SUMMARY: &str = r#"{"leak_flags":null,"hot_pa"#;

/// The notice `show` gives a complete trace whose cut-off last line follows its summary line.
const SHOW_AFTER_SUMMARY: &str = "prin profile show: the line after the summary line was cut off";

/// `run` (`prin profile show`, plain or `--pretty`) on the fixture, a complete trace, followed by a cut-off frame-shaped
/// or summary-shaped line: the plain output is the file unchanged, the pretty output the header, frames and summary
/// line, and the notice states the bytes dropped after the summary line, not "session incomplete". On the fixture cut
/// off before its summary line, the notice still says "session incomplete".
fn check_show_after_summary(run: impl Fn(&Path, bool) -> Output) {
    let file = fixture();
    for cut in [CUT, CUT_SUMMARY] {
        let path = write_scratch("after-summary.jsonl", &format!("{file}{cut}"));
        let (plain, pretty) = (run(&path, false), run(&path, true));
        assert_eq!(
            plain.stdout,
            format!("{file}{cut}").into_bytes(),
            "show changed the file with a cut-off line after its summary"
        );
        check_pretty(&file, &String::from_utf8_lossy(&pretty.stdout));
        for (mode, out) in [("plain", &plain), ("--pretty", &pretty)] {
            let note = String::from_utf8_lossy(&out.stderr);
            assert!(
                !note.contains("session incomplete"),
                "show ({mode}) calls a complete trace with a cut-off line after its summary \"session incomplete\": {note}"
            );
            assert!(
                note.contains(SHOW_AFTER_SUMMARY)
                    && note.contains(&format!("its {} bytes", cut.len())),
                "show ({mode}) does not state the {} bytes dropped after the summary line: {note}",
                cut.len()
            );
        }
    }
    let path = write_scratch("before-summary.jsonl", &format!("{}{CUT}", frames_only()));
    for pretty in [false, true] {
        let note = String::from_utf8_lossy(&run(&path, pretty).stderr).into_owned();
        assert!(
            note.contains("session incomplete") && note.contains(&format!("its {} bytes", CUT.len())),
            "show does not call a trace cut off before its summary line \"session incomplete\": {note}"
        );
    }
}

#[test]
fn profile_show_cut_off_after_summary() {
    check_show_after_summary(show);
}

validation::negative_control!(
    profile_show_cut_off_after_summary,
    "a notice keyed on dropped bytes alone must fail the check",
    expected = "calls a complete trace with a cut-off line after its summary",
    {
        /// `prin profile show` with the wrong notice: "session incomplete" whenever the reader dropped bytes.
        fn show_keyed_on_dropped_bytes(path: &Path, pretty: bool) -> Output {
            let mut out = show(path, pretty);
            let trace = profile::read(
                fs::read(path)
                    .expect("cannot read a scratch file")
                    .as_slice(),
            )
            .expect("the scratch file is not a trace");
            if trace.dropped_bytes > 0 {
                out.stderr = format!(
                    "prin profile show: session incomplete; the last line was cut off, and its {} bytes are not shown pretty\n",
                    trace.dropped_bytes
                )
                .into_bytes();
            }
            out
        }
        check_show_after_summary(show_keyed_on_dropped_bytes)
    }
);

/// The diff's notice for a complete trace whose cut-off last line follows its summary line.
fn after_summary_notice(name: &str, dropped: usize) -> String {
    format!("{name}: {dropped} bytes of a cut-off line after the summary line dropped\n")
}

/// `run` (`prin profile diff`) with the fixture raised 6%, a complete trace, followed by a cut-off line, as NEW and
/// again (BASE and NEW swapped) as BASE: for that file, the bytes dropped after the summary line come first, without
/// "session incomplete", then the same comparison and exit code as for the uncut file. With no frame records, the
/// bytes come before the refusal, exit 2. A trace cut off before its summary line still gets "session incomplete" and
/// its bytes.
fn check_diff_after_summary(run: impl Fn(&Path, &Path, &str) -> Output) {
    let base = write_scratch("base.jsonl", &fixture());
    let whole = raised(&fixture(), 1.06);
    let uncut = write_scratch("raised.jsonl", &whole);
    for cut in [CUT, CUT_SUMMARY] {
        let cut_path = write_scratch("raised-cut.jsonl", &format!("{whole}{cut}"));
        for threshold in ["5%", "10%"] {
            for (name, (b, n), (ub, un)) in [
                ("NEW", (&base, &cut_path), (&base, &uncut)),
                ("BASE", (&cut_path, &base), (&uncut, &base)),
            ] {
                let (got, want) = (run(b, n, threshold), run(ub, un, threshold));
                let stdout = String::from_utf8_lossy(&got.stdout);
                assert!(
                    !stdout.contains("session incomplete"),
                    "the diff calls a complete {name} with a cut-off line after its summary \"session incomplete\": {stdout}"
                );
                let expected =
                    after_summary_notice(name, cut.len()) + &String::from_utf8_lossy(&want.stdout);
                assert_eq!(
                    stdout, expected,
                    "the diff does not state {name}'s {} bytes dropped after the summary line, then compare it as the uncut file, at --threshold {threshold}",
                    cut.len()
                );
                assert_eq!(
                    got.status.code(),
                    want.status.code(),
                    "a complete {name} with a cut-off line after its summary does not exit as the uncut file at --threshold {threshold}"
                );
            }
        }
    }
    let empty = write_scratch("empty-cut.jsonl", &format!("{}{CUT}", trace_of_frames(&[])));
    for (name, (b, n)) in [("NEW", (&base, &empty)), ("BASE", (&empty, &base))] {
        let out = run(b, n, "5%");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(2),
            "a {name} with no frame records and a cut-off line after its summary does not exit 2: {stderr}"
        );
        let notice = after_summary_notice(name, CUT.len());
        assert!(
            stderr.starts_with(&notice) && stderr.contains("has no frame records"),
            "the diff does not state {name}'s {} bytes dropped after the summary line before its refusal: {stderr}",
            CUT.len()
        );
    }
    let before = write_scratch(
        "before-cut.jsonl",
        &format!("{}{CUT}", raised_frames_only()),
    );
    let out = run(&base, &before, "5%");
    let notice = format!(
        "NEW: session incomplete; {} bytes of a cut-off last line dropped",
        CUT.len()
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with(&notice),
        "a NEW cut off before its summary line does not print {notice:?} first"
    );
}

#[test]
fn profile_diff_cut_off_after_summary() {
    check_diff_after_summary(diff);
}

validation::negative_control!(
    profile_diff_cut_off_after_summary,
    "a notice keyed on an incomplete session alone must fail the check",
    expected = "the diff does not state NEW's",
    {
        /// `prin profile diff` with the wrong notices: printed for an incomplete session alone, so none for a complete
        /// trace with a cut-off line after its summary.
        fn diff_notice_keyed_on_incomplete(base: &Path, new: &Path, threshold: &str) -> Output {
            let drop_after_summary = |text: &[u8]| -> Vec<u8> {
                String::from_utf8_lossy(text)
                    .split_inclusive('\n')
                    .filter(|l| !l.contains("after the summary line dropped"))
                    .collect::<String>()
                    .into_bytes()
            };
            let mut out = diff(base, new, threshold);
            out.stdout = drop_after_summary(&out.stdout);
            out.stderr = drop_after_summary(&out.stderr);
            out
        }
        check_diff_after_summary(diff_notice_keyed_on_incomplete)
    }
);

// ----- profile_no_gpu -----

/// The CPU model as the system names it: `sysctl machdep.cpu.brand_string` (macOS), else the first `model name` in
/// /proc/cpuinfo (Linux), else `unknown`.
fn expected_cpu() -> String {
    let brand = Command::new("/usr/sbin/sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .timed_output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|n| !n.is_empty());
    let model = || {
        fs::read_to_string("/proc/cpuinfo").ok().and_then(|info| {
            info.lines()
                .find_map(|l| l.strip_prefix("model name")?.split_once(':'))
                .map(|(_, name)| name.trim().to_owned())
                .filter(|n| !n.is_empty())
        })
    };
    brand.or_else(model).unwrap_or_else(|| "unknown".to_owned())
}

/// The no-GPU header: `backend.api` "none"; `backend.driver`, `device.gpu`, `device.gpu_cores`, `device.memory` and
/// `precision` null; the CPU written as always.
fn check_no_gpu_header(header_line: &str) {
    let head: Value = serde_json::from_str(header_line).expect("the header line is not JSON");
    let header = &head["header"];
    assert_eq!(
        header["backend"]["api"],
        json!("none"),
        "backend.api is not \"none\""
    );
    for pointer in [
        "/backend/driver",
        "/device/gpu",
        "/device/gpu_cores",
        "/device/memory",
        "/precision",
    ] {
        assert_eq!(
            header.pointer(pointer),
            Some(&Value::Null),
            "{pointer} is not null"
        );
    }
    assert_eq!(
        header["device"]["cpu"],
        json!(expected_cpu()),
        "device.cpu is not the CPU the system names"
    );
    check_core_counts(&header["device"]);
}

/// The device's core counts: `cpu_cores_available` is what `std::thread::available_parallelism` reports;
/// `cpu_cores_total` is the machine's count, at least that, and is reported on macOS and Linux; there is no
/// `cpu_cores` key.
fn check_core_counts(device: &Value) {
    assert!(
        device.get("cpu_cores").is_none(),
        "device still has cpu_cores"
    );
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    assert_eq!(
        device["cpu_cores_available"],
        json!(cores),
        "device.cpu_cores_available is not the cores the system reports"
    );
    let total = device
        .get("cpu_cores_total")
        .expect("device has no cpu_cores_total key");
    match total.as_u64() {
        Some(n) => assert!(
            n >= cores as u64 && n <= u64::from(u32::MAX),
            "device.cpu_cores_total is {n}, below the {cores} available or past u32"
        ),
        None => assert!(
            total.is_null() && !cfg!(any(target_os = "macos", target_os = "linux")),
            "device.cpu_cores_total is {total}, not a count this platform reports"
        ),
    }
}

#[test]
fn profile_file_header_core_counts() {
    let (_file, text) = synthetic(1);
    let head: Value =
        serde_json::from_str(lines_of(&text)[0]).expect("the header line is not JSON");
    check_core_counts(&head["header"]["device"]);
}

validation::negative_control!(
    profile_file_header_core_counts,
    "a device with the old cpu_cores key must fail the core-count check",
    expected = "device still has cpu_cores",
    check_core_counts(&json!({
        "cpu_cores": 8, "cpu_cores_available": 8, "cpu_cores_total": 8
    }))
);

/// `prin profile --frames N` takes a u32: a count past u32 is refused as a usage error.
fn check_frames_refused(n: &str) {
    let path = scratch("past_u32.jsonl");
    let out = prin(&[
        "profile",
        "--scenario",
        "synthetic_frames",
        "--frames",
        n,
        "--json",
        path_str(&path),
    ]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "--frames {n} was not refused as a usage error"
    );
}

#[test]
fn profile_file_frames_past_u32_refused() {
    check_frames_refused(&(u64::from(u32::MAX) + 1).to_string());
}

validation::negative_control!(
    profile_file_frames_past_u32_refused,
    "a frame count within u32 must fail the refusal check",
    expected = "was not refused",
    check_frames_refused("1")
);

#[test]
fn profile_no_gpu_header_nulls_the_gpu_fields() {
    let (_file, text) = synthetic(2);
    check_no_gpu_header(lines_of(&text)[0]);
}

validation::negative_control!(
    profile_no_gpu_header_nulls_the_gpu_fields,
    "a GPU session's header must fail the no-GPU check",
    expected = "backend.api is not \"none\"",
    check_no_gpu_header(lines_of(&fixture())[0])
);

/// A trace of `header_line` alone with its summary line, as the typed reader reads it.
fn typed_accepts(header_line: &Value) -> bool {
    let file = format!(
        "{header_line}\n{}\n",
        json!({ "leak_flags": null, "hot_paths": null })
    );
    profile::read(file.as_bytes()).is_ok()
}

/// The typed form and `profile_v1.json` both accept `header_line`, and both reject it with `backend.api` set to
/// `api`.
fn check_accepts_and_rejects_api(header_line: &Value, api: &str) {
    let schema = validator_for("header_line");
    assert!(
        schema.is_valid(header_line),
        "profile_v1.json rejects the header: {:?}",
        schema
            .iter_errors(header_line)
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
    );
    assert!(
        typed_accepts(header_line),
        "the typed form rejects the header"
    );
    let mut other = header_line.clone();
    other["header"]["backend"]["api"] = json!(api);
    assert!(
        !schema.is_valid(&other) && !typed_accepts(&other),
        "an api of {api:?} is accepted"
    );
}

#[test]
fn profile_no_gpu_typed_and_schema_accept_the_header() {
    let (_file, text) = synthetic(1);
    let header_line = &values_of(&text)[0];
    for api in ["opengl", "None", "", "cpu"] {
        check_accepts_and_rejects_api(header_line, api);
    }
}

validation::negative_control!(
    profile_no_gpu_typed_and_schema_accept_the_header,
    "an api among the five values must fail the rejection check",
    expected = "is accepted",
    check_accepts_and_rejects_api(&values_of(&synthetic(1).1)[0], "metal")
);

/// On macOS the header's `device.cpu` and `device.cpu_cores_total` are filled whatever the run's PATH: `sysctl` is
/// called by its full path, so a PATH without /usr/sbin still gives both.
#[cfg(target_os = "macos")]
fn check_cpu_fields_filled(header_line: &str) {
    let head: Value = serde_json::from_str(header_line).expect("the header line is not JSON");
    let device = &head["header"]["device"];
    assert_ne!(
        device["cpu"],
        json!("unknown"),
        "device.cpu is unknown on a Mac that names its CPU"
    );
    assert!(
        device["cpu_cores_total"].as_u64().is_some_and(|n| n >= 1),
        "device.cpu_cores_total is {}, not the count the Mac reports",
        device["cpu_cores_total"]
    );
}

/// `prin profile` run with a cleared environment and PATH=/usr/bin:/bin, which lacks /usr/sbin; its header line.
#[cfg(target_os = "macos")]
fn header_without_usr_sbin() -> String {
    let path = scratch("minimal_path.jsonl");
    let out = Command::new(env!("CARGO_BIN_EXE_prin"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args([
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            "1",
            "--json",
            path_str(&path),
        ])
        .timed_output()
        .expect("prin does not run");
    assert!(
        out.status.success(),
        "prin profile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = fs::read_to_string(&path).expect("prin profile wrote no file");
    lines_of(&text)[0].to_owned()
}

#[cfg(target_os = "macos")]
#[test]
fn profile_file_header_cpu_fields_ignore_path() {
    check_cpu_fields_filled(&header_without_usr_sbin());
}

#[cfg(target_os = "macos")]
validation::negative_control!(
    profile_file_header_cpu_fields_ignore_path,
    "a header whose CPU fields fell back for want of sysctl must fail the check",
    expected = "device.cpu is unknown",
    check_cpu_fields_filled(&header_without_usr_sbin().replacen(
        r#""cpu":""#,
        r#""cpu":"unknown","was":""#,
        1
    ))
);

// ----- the streamed trace -----

/// `prin profile` streams its trace: the header line first, flushed at once, each frame record as it completes,
/// flushed at the 60th frame since the last flush or once 1 s has passed since it, and the summary line last; a run
/// killed mid-session leaves a trace the reader reads as "session incomplete".
mod stream {
    use super::*;

    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use engine::contract::profile::{
        Absent, Flush, FrameRecord, SchemaId, Session, SessionHeader, Stream, Trace,
    };

    /// The flush policy: every 60 frames or 1 s, whichever comes first.
    const R341: Flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };

    /// A writer that keeps its bytes and, at each flush, the number of whole lines it held then. A deaf one ignores
    /// its flushes.
    #[derive(Clone, Default)]
    struct Recorder(Rc<RefCell<Recorded>>);

    #[derive(Default)]
    struct Recorded {
        bytes: Vec<u8>,
        flushes: Vec<usize>,
        deaf: bool,
    }

    impl Recorder {
        /// The control's writer.
        #[cfg(feature = "controls")]
        fn deaf() -> Self {
            let recorder = Recorder::default();
            recorder.0.borrow_mut().deaf = true;
            recorder
        }

        fn flushes(&self) -> Vec<usize> {
            self.0.borrow().flushes.clone()
        }

        fn bytes(&self) -> Vec<u8> {
            self.0.borrow().bytes.clone()
        }
    }

    impl Write for Recorder {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            let mut recorded = self.0.borrow_mut();
            if !recorded.deaf {
                let lines = recorded.bytes.iter().filter(|b| **b == b'\n').count();
                recorded.flushes.push(lines);
            }
            Ok(())
        }
    }

    /// A header and a frame record, from a `prin profile` run of one frame.
    fn sample() -> (SessionHeader, FrameRecord) {
        let (_path, text) = synthetic(1);
        let mut trace = profile::read(text.as_bytes()).expect("the run's trace does not read");
        let frame = trace.frames.pop().expect("the run wrote no frame");
        (trace.header, frame)
    }

    /// Streams one frame after each gap in `gaps`, by a clock the test drives from the header's flush, then the
    /// summary line; the whole lines the writer held at each flush.
    fn flushes_of(flush: Flush, gaps: &[Duration]) -> Vec<usize> {
        let (header, frame) = sample();
        let recorder = Recorder::default();
        let mut now = Instant::now();
        let mut stream =
            Stream::start(recorder.clone(), &header, flush, now).expect("the header is refused");
        for (i, gap) in gaps.iter().enumerate() {
            now += *gap;
            let frame = FrameRecord {
                frame: i as u64,
                ..frame.clone()
            };
            stream.frame(&frame, now).expect("a frame is refused");
        }
        stream.finish(&None, &None).expect("the summary is refused");
        recorder.flushes()
    }

    fn check_flushes(flush: Flush, gaps: &[Duration], want: &[usize]) {
        let got = flushes_of(flush, gaps);
        assert_eq!(
            got, want,
            "the flushes fell at lines {got:?}, not {want:?} (R-341: every 60 frames or 1 s)"
        );
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Frames 1 ms apart: the 150 frames take 150 ms, so only the frame count flushes: at the 60th frame since the
    /// last flush, never later (lines 61 and 121, the header on line 1), then the summary line, line 152, last.
    fn check_sixty_frames(flush: Flush) {
        check_flushes(flush, &[ms(1); 150], &[1, 61, 121, 152]);
    }

    #[test]
    fn profile_stream_flush_at_the_60th_frame() {
        check_sixty_frames(R341);
    }

    validation::negative_control!(
        profile_stream_flush_at_the_60th_frame,
        "a policy that flushes only at 61 frames must fail the check",
        expected = "the flushes fell at lines",
        check_sixty_frames(Flush { frames: 61, ..R341 })
    );

    /// Frames slower than 60 a second: the clock flushes, at the first frame once 1 s has passed since the last
    /// flush, 1 s itself included, never later; and whichever of the two comes first, its count of frames starting
    /// again from that flush.
    fn check_one_second(flush: Flush) {
        // 300 ms apart: 1.2 s at the 4th frame (line 5), 1.2 s more at the 8th (line 9); the summary, line 12.
        check_flushes(flush, &[ms(300); 10], &[1, 5, 9, 12]);
        // 250 ms apart: exactly 1 s at the 4th frame and at the 8th; the summary, line 10.
        check_flushes(flush, &[ms(250); 8], &[1, 5, 9, 10]);
        // 30 fast frames, then one after a 1 s pause: the clock flushes at the 31st (line 32), and the count of 60
        // starts there, flushing at the 91st (line 92); the summary, line 93.
        let mut gaps = vec![ms(1); 30];
        gaps.push(ms(1000));
        gaps.extend([ms(1); 60]);
        check_flushes(flush, &gaps, &[1, 32, 92, 93]);
    }

    #[test]
    fn profile_stream_flush_once_1_s_has_passed() {
        check_one_second(R341);
    }

    validation::negative_control!(
        profile_stream_flush_once_1_s_has_passed,
        "a policy that ignores the clock must fail the check",
        expected = "the flushes fell at lines",
        check_one_second(Flush {
            interval: Duration::MAX,
            ..R341
        })
    );

    /// The header line is flushed as soon as it is written, before any frame; the summary line is written last and
    /// flushed; and the finished file is the one `profile::write` writes for the same trace, line for line.
    fn check_header_and_summary(recorder: Recorder) {
        let (header, frame) = sample();
        let now = Instant::now();
        let mut stream =
            Stream::start(recorder.clone(), &header, R341, now).expect("the header is refused");
        assert_eq!(
            recorder.flushes(),
            [1],
            "the header line was not flushed when it was written"
        );
        let frames: Vec<FrameRecord> = (0..3)
            .map(|i| FrameRecord {
                frame: i,
                ..frame.clone()
            })
            .collect();
        for f in &frames {
            stream.frame(f, now).expect("a frame is refused");
        }
        assert_eq!(recorder.flushes(), [1], "a frame flushed before its time");
        stream.finish(&None, &None).expect("the summary is refused");
        assert_eq!(
            recorder.flushes(),
            [1, 5],
            "the summary line was not flushed when the session ended"
        );
        let text = String::from_utf8(recorder.bytes()).expect("the stream wrote no UTF-8");
        let last: Value =
            serde_json::from_str(lines_of(&text)[4]).expect("the last line is not JSON");
        assert_eq!(
            last,
            json!({"leak_flags": null, "hot_paths": null}),
            "the last line is not the summary line"
        );
        let trace = Trace {
            schema: SchemaId::V1,
            header,
            frames,
            leak_flags: None,
            hot_paths: None,
            session: Session::Complete,
            dropped_bytes: 0,
        };
        let mut written = Vec::new();
        profile::write(&trace, &mut written).expect("write refuses the trace");
        assert_eq!(
            text,
            String::from_utf8(written).expect("write wrote no UTF-8"),
            "the streamed file is not the file write writes"
        );
    }

    #[test]
    fn profile_stream_flush_header_first_summary_last() {
        check_header_and_summary(Recorder::default());
    }

    validation::negative_control!(
        profile_stream_flush_header_first_summary_last,
        "a writer whose flushes never happen must fail the check",
        expected = "the header line was not flushed",
        check_header_and_summary(Recorder::deaf())
    );

    /// A frame `profile::write` refuses (here a negative `frame_ms`), the stream refuses too, and writes nothing of
    /// it (telemetry §5).
    fn check_refused(frame_ms: f64) {
        let (header, frame) = sample();
        let frame = FrameRecord { frame_ms, ..frame };
        let recorder = Recorder::default();
        let now = Instant::now();
        let mut stream =
            Stream::start(recorder.clone(), &header, R341, now).expect("the header is refused");
        let before = recorder.bytes();
        let refused = stream.frame(&frame, now);
        assert!(
            refused.is_err(),
            "the stream wrote a frame with frame_ms {frame_ms}, which write refuses"
        );
        assert_eq!(
            recorder.bytes(),
            before,
            "the stream wrote part of a frame it refused"
        );
    }

    #[test]
    fn profile_stream_refuses_what_write_refuses() {
        check_refused(-1.0);
    }

    validation::negative_control!(
        profile_stream_refuses_what_write_refuses,
        "a frame write accepts must fail the refusal check",
        expected = "which write refuses",
        check_refused(1.0)
    );

    /// What the watcher saw of the trace while the run ran.
    #[derive(Default)]
    struct Seen {
        /// Each size the file had when sampled, in order, with no repeat.
        sizes: Vec<u64>,
        /// Whether the file held the header line and a whole frame line before the run was stopped.
        frame_line: bool,
    }

    /// Samples `path` every few milliseconds while `running` holds.
    fn watch(path: std::path::PathBuf, running: Arc<AtomicBool>) -> thread::JoinHandle<Seen> {
        thread::spawn(move || {
            let mut seen = Seen::default();
            while running.load(Ordering::SeqCst) {
                if let Ok(meta) = fs::metadata(&path) {
                    let size = meta.len();
                    if seen.sizes.last() != Some(&size) {
                        seen.sizes.push(size);
                    }
                    if !seen.frame_line {
                        let bytes = fs::read(&path).unwrap_or_default();
                        seen.frame_line = bytes.iter().filter(|b| **b == b'\n').count() >= 2;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            seen
        })
    }

    /// The frame count no run finishes before it is stopped: u32's largest.
    const ENDLESS: u32 = u32::MAX;

    /// `prin profile --scenario synthetic_frames` with a frame count it cannot finish, streaming to `path`.
    fn endless_run(path: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_prin"));
        command.args([
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            &ENDLESS.to_string(),
            "--json",
            path_str(path),
        ]);
        command
    }

    /// A run that writes its trace only at its end: the same endless run writing nowhere, then the trace written in
    /// one go. The control's run.
    #[cfg(feature = "controls")]
    fn run_writing_at_its_end(path: &Path) -> Command {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "\"$0\" profile --scenario synthetic_frames --frames \"$1\" --json /dev/null \
             && \"$0\" profile --scenario synthetic_frames --frames 1 --json \"$2\"",
            env!("CARGO_BIN_EXE_prin"),
            &ENDLESS.to_string(),
            path_str(path),
        ]);
        command
    }

    /// Runs `run` until the spawn helper kills it (every test's child goes through it), watching its trace, and
    /// checks what the killed run left: the trace grew while the run ran; the reader returns the header and the frames
    /// from 0 in order, reports the session incomplete with "session incomplete", and drops a cut-off last line,
    /// stating its bytes. A run is stopped after 0.5 s, then 1 s, then 2 s, until its trace held a frame line before
    /// it was stopped, so a slow start on a loaded machine is not a failure.
    fn check_killed(run: impl Fn(&Path) -> Command) {
        for after in [ms(500), ms(1000), ms(2000)] {
            let path = scratch("killed.jsonl");
            let running = Arc::new(AtomicBool::new(true));
            let watcher = watch(path.to_path_buf(), Arc::clone(&running));
            let ran = run(&path).output_within(after);
            running.store(false, Ordering::SeqCst);
            let seen = watcher.join().expect("the watcher panicked");
            match ran {
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(e) => panic!("the run did not run: {e}"),
                Ok(out) => panic!(
                    "the run ended before it was killed: {:?}, {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                ),
            }
            if !seen.frame_line {
                continue;
            }
            assert!(
                seen.sizes.iter().filter(|s| **s > 0).count() >= 2,
                "the trace did not grow while the run ran: sizes seen {:?}",
                seen.sizes
            );
            let bytes = fs::read(&path).expect("the killed run left no file");
            let cut = bytes.len() - bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            let trace = profile::read(bytes.as_slice()).expect("the reader rejects the trace");
            assert_eq!(trace.header.config["frames"], json!(ENDLESS));
            assert!(!trace.frames.is_empty(), "the trace has no frame record");
            for (i, frame) in trace.frames.iter().enumerate() {
                assert_eq!(frame.frame, i as u64, "frame {i} is out of order");
            }
            assert_eq!(trace.session, Session::Incomplete);
            assert_eq!(trace.leak_flags(), Err(Absent::SessionIncomplete));
            assert_eq!(trace.hot_paths(), Err(Absent::SessionIncomplete));
            assert_eq!(Absent::SessionIncomplete.to_string(), "session incomplete");
            assert_eq!(
                trace.dropped_bytes, cut as u64,
                "the reader did not drop the cut-off last line of {cut} bytes"
            );
            eprintln!(
                "killed after {} s: {} frames read, {} bytes dropped, sizes seen while running: {}",
                after.as_secs_f64(),
                trace.frames.len(),
                trace.dropped_bytes,
                seen.sizes.len()
            );
            return;
        }
        panic!("the killed run left no trace to read: no header line and frame line before it was killed");
    }

    #[test]
    fn profile_stream_killed_reads_as_session_incomplete() {
        check_killed(endless_run);
    }

    validation::negative_control!(
        profile_stream_killed_reads_as_session_incomplete,
        "a run that writes its trace only at its end must leave no trace to read",
        expected = "the killed run left no trace to read",
        check_killed(run_writing_at_its_end)
    );
}

mod usage {
    //! `prin --help` succeeds and prints the usage; an unknown argument is refused.

    use super::prin;
    use std::process::Output;

    /// `help_succeeds_and_prints_usage`'s check that `prin --help` succeeds.
    fn check_help_succeeds(out: &Output) {
        assert!(out.status.success(), "prin --help fails");
    }

    /// `refuses_an_unknown_argument`'s check.
    fn check_refused(out: &Output) {
        assert!(!out.status.success(), "prin accepts an unknown flag");
    }

    #[test]
    fn qa_prin_help_succeeds_and_prints_usage() {
        let out = prin(&["--help"]);
        check_help_succeeds(&out);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.to_lowercase().contains("usage"),
            "prin --help prints no usage:\n{text}"
        );
    }

    #[test]
    fn qa_prin_refuses_an_unknown_argument() {
        // Control: the binary distinguishes --help from anything else, so the test above can fail.
        let out = prin(&["--qa-no-such-flag"]);
        check_refused(&out);
    }

    validation::negative_control!(
        qa_prin_help_succeeds_and_prints_usage,
        "an unknown flag fails, so the --help check must fail on it",
        expected = "prin --help fails",
        check_help_succeeds(&prin(&["--qa-no-such-flag"]))
    );

    validation::negative_control!(
        qa_prin_refuses_an_unknown_argument,
        "--help succeeds, so the refusal check must fail on it",
        expected = "prin accepts an unknown flag",
        check_refused(&prin(&["--help"]))
    );
}

mod cli {
    //! `prin profile`, tested from telemetry §5 and render_gui_spec § "Profiler":
    //!
    //! - the file: one JSON Lines file, each line against its schema v1 definition, the header with the build hash and
    //!   the config `{"scenario", "frames", "sim", "render"}` in the canonical serialisation (gui_state_contract §2), read
    //!   back;
    //! - the scenario: the synthetic scenario twice gives the same frame count and scope / event sequence; an
    //!   unregistered name is refused;
    //! - the diff: a 6% p95 rise in one scope exits non-zero at 5% and zero at 10%, for each kind of scope in the scope
    //!   set, by its statistic and missing-scope rule; the threshold compares exactly (100 -> 107 at 7% is no
    //!   regression), a NEW with no frame records exits 2, and a cut-off or incomplete trace prints "session incomplete"
    //!   and the bytes dropped, compared and exiting as usual;
    //! - show: `--pretty` prints each line indented, parsing to the file's values; without it the file's bytes print
    //!   unchanged;
    //! - the no-GPU header: the synthetic header's no-GPU form, the run opening no GPU adapter, and the typed reader and
    //!   `profile_v1.json` accepting that header and still rejecting an `api` outside the five.
    //!
    //! Every fixture is built here from telemetry §5's keys, not copied from the implementation's.
    use std::path::Path;
    use std::process::{Command, Output};

    use engine::contract::profile::{self, SCHEMA_V1};
    use serde_json::{json, Value};
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    // ---------------------------------------------------------------------------------------------------------------
    // Shared helpers

    fn prin(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_prin"))
            .args(args)
            .timed_output()
            .expect("cannot run prin")
    }

    /// A fresh scratch file path, one per call (the process id and a per-process count): deleted when the test passes,
    /// kept with its path printed when it fails.
    fn scratch(name: &str) -> Scratch {
        Scratch::new(&format!("qa_TASK-M0-18_{name}"))
    }

    fn s(path: &Path) -> &str {
        path.to_str().expect("a UTF-8 path")
    }

    fn write(name: &str, text: &str) -> Scratch {
        let path = scratch(name);
        std::fs::write(&path, text).expect("cannot write a scratch file");
        path
    }

    /// Runs `prin profile --scenario synthetic_frames --frames N --json PATH` and returns the file's text.
    fn run_synthetic(frames: u64) -> String {
        let path = scratch("synthetic.jsonl");
        let out = prin(&[
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            &frames.to_string(),
            "--json",
            s(&path),
        ]);
        assert!(
            out.status.success(),
            "prin profile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::read_to_string(&path).expect("prin profile wrote no file")
    }

    /// The validator for one line place of profiler schema v1 (`header_line`, `frame` or `summary_line`).
    fn validator(place: &str) -> jsonschema::Validator {
        let mut schema: Value =
            serde_json::from_str(SCHEMA_V1).expect("profile_v1.json is not JSON");
        schema["$ref"] = json!(format!("#/$defs/{place}"));
        jsonschema::validator_for(&schema).expect("profile_v1.json does not compile")
    }

    /// Whether a JSON text has whitespace outside its strings (each line must be compact).
    fn loose(text: &str) -> bool {
        let mut in_string = false;
        let mut escaped = false;
        for c in text.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
            } else if c == '"' {
                in_string = true;
            } else if c.is_whitespace() {
                return true;
            }
        }
        false
    }

    /// The value at a JSON key's position: the raw text that follows `"key":` at the top level of the header object. Used
    /// to read `config`'s text exactly as the file holds it.
    fn raw_member<'a>(object_text: &'a str, key: &str) -> &'a str {
        // Walk the object's top level, tracking depth and strings, to find `"key":` at depth 1.
        let bytes = object_text.as_bytes();
        let needle = format!("\"{key}\":");
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    in_string = false;
                }
                i += 1;
                continue;
            }
            if depth == 1 && object_text[i..].starts_with(&needle) {
                let start = i + needle.len();
                let mut stream =
                    serde_json::Deserializer::from_str(&object_text[start..]).into_iter::<Value>();
                stream
                    .next()
                    .expect("no value after the key")
                    .expect("the value does not parse");
                return &object_text[start..start + stream.byte_offset()];
            }
            match c {
                b'"' => in_string = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        panic!("no key {key:?} at the top of {object_text}");
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The file

    /// The text the canonical serialisation, JCS, gives the skeleton's config for `frames` frames of `synthetic_frames`:
    /// every object's members sorted (for these ASCII keys UTF-16 order is byte order: `frames`, `render`, `scenario`,
    /// `sim`, as telemetry §5 lists them), no whitespace, the frame count a number. The groups are gui_state_contract
    /// §2's as a scenario leaves them: the plane all zero, the lock unlocked, the horizon and the playhead at 0, the stain
    /// graph the backbone alone, the debug view off, and the slice frame's tilt map Tip as sheet, its two angles 0.
    /// `text` with the backbone's combiner as a stain saves it, by value: the shipped pass-through's id, hash and source,
    /// `version` null, its keys sorted (JCS).
    fn saved_backbone(text: &str) -> String {
        use engine::contract::stain::assembled::node_source;
        use engine::contract::stain::graph::{NodeKind, Occupant};
        let source = node_source(NodeKind::Combiner, &Occupant::Named("pass_through".into()))
            .expect("the pass-through combiner")
            .expect("its source");
        let saved = format!(
            r#"{{"shader":{{"hash":"{}","id":"combiner/pass_through","source":{},"version":null}}}}"#,
            engine::contract::stain::saved::hash(&source),
            serde_json::to_string(&source).expect("a string")
        );
        text.replace(r#"{"builtin":"pass_through"}"#, &saved)
    }

    fn expected_config_text(frames: u64) -> String {
        saved_backbone(&format!(
        concat!(
            "{{\"decoder\":{},\"frames\":{},",
            "\"render\":{{\"debug_view\":false,\"hover\":{{\"at\":null}},",
            "\"overlays\":{{\"burrau_lattice\":false,\"clamped_saturated\":false,\"class_edges\":false,\"depth_colouring\":false,",
            "\"energy_drift\":false,\"forbidden_region\":false,\"grid\":false,\"nan_invalid_pixels\":false,",
            "\"priority_heatmap\":false,\"refine_flagged\":false,\"split_merge_activity\":false,",
            "\"substep_cap_hits\":false,\"substep_density\":false,\"t_end_contours\":false,\"tile_bounds\":false}},",
            "\"palette\":{{}},\"playhead\":{{\"t\":0}},",
            // The stain graph's default, gui_state_contract §2: the backbone alone, the combiner (its occupant the
            // built-in pass-through) wired to OUT's port 0, as `{ nodes, wires }` in id order, each member sorted
            // (JCS).
            "\"stain_graph\":{{\"nodes\":[",
            "{{\"id\":0,\"kind\":\"combiner\",\"occupant\":{{\"builtin\":\"pass_through\"}},\"params\":{{}}}},",
            "{{\"id\":1,\"kind\":\"out\",\"occupant\":\"none\",\"params\":{{}}}}],",
            "\"wires\":[{{\"from\":0,\"port\":0,\"to\":1}}]}}}},",
            "\"scenario\":\"synthetic_frames\",",
            "\"sim\":{{\"chart\":{{\"mapping\":[\"warped\",\"warped\"],\"window\":{{\"centre\":[0.5,0.5],\"half\":[0.5,0.5]}}}},\"collision\":{{}},\"escape\":{{\"params\":{{}},\"rule\":\"fewbody\",\"stop_on_escape\":false}},\"horizon\":{{\"t\":0}},\"integrator\":{{\"regularisation\":\"heggie\",\"stepper\":\"rk4\"}},",
            "\"kernel_variant\":\"physics\",\"links\":{{\"alpha\":{{\"id\":\"sigmoid_alpha\",\"params\":{{}}}},\"beta\":{{\"id\":\"periodic_beta\",\"params\":{{}}}},\"mass\":{{\"id\":\"softmax_tanh\",\"params\":{{\"mu_max\":5}}}},\"momenta\":{{\"id\":\"sigmoid_q\",\"params\":{{\"q_max\":2}}}}}},",
            "\"lock\":{{\"locked\":false,\"z_locked\":[0,0,0,0,0,0,0,0]}},",
            "\"plane\":{{\"q1\":[0,0,0,0,0,0,0,0],\"q2\":[0,0,0,0,0,0,0,0],\"z0\":[0,0,0,0,0,0,0,0]}},",
            "\"quality\":{{}},\"slice\":{{\"frame\":{{\"normal\":5,\"tau1\":0,\"tau2\":0,\"tilt_map\":\"sheet\",\"tilt_x\":5,\"tilt_y\":5}}}}}}}}"
        ),
        decoder_text(),
        frames
    ))
    }

    /// The header's `decoder` object for the default links: the build hash, schema version and one entry hash per block.
    fn decoder_text() -> String {
        let links = engine::contract::sim_config::Links::defaults();
        engine::contract::canonical::to_string(
            &engine::embed_payload::decoder_record(&links).unwrap(),
        )
        .unwrap()
    }

    /// `text` is JSON Lines with `frames` frame lines: every line newline-ended, compact, an object validating against
    /// its place's schema v1 definition, in the order header, frames, summary (telemetry §5).
    fn check_json_lines(text: &str, frames: usize) {
        assert!(text.ends_with('\n'), "the file's last line has no newline");
        let lines: Vec<&str> = text.split_terminator('\n').collect();
        assert_eq!(
            lines.len(),
            frames + 2,
            "the file has {} lines, not a header, {frames} frames and a summary",
            lines.len()
        );
        let (header, frame, summary) = (
            validator("header_line"),
            validator("frame"),
            validator("summary_line"),
        );
        for (i, line) in lines.iter().enumerate() {
            assert!(!loose(line), "line {i} is not compact: {line}");
            let value: Value = serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("line {i} is not one JSON value: {e}: {line}"));
            let v = if i == 0 {
                &header
            } else if i == lines.len() - 1 {
                &summary
            } else {
                &frame
            };
            if let Err(e) = v.validate(&value) {
                panic!("line {i} does not validate against schema v1 for its place: {e}: {line}");
            }
            if i > 0 && i < lines.len() - 1 {
                assert_eq!(
                    value["frame"],
                    json!(i as u64 - 1),
                    "frame line {i} is not the frame's index from 0"
                );
            }
        }
    }

    #[test]
    fn qa_profile_file_is_json_lines_against_schema_v1() {
        for frames in [0u64, 1, 6] {
            check_json_lines(&run_synthetic(frames), frames as usize);
        }
    }

    validation::negative_control!(
        qa_profile_file_is_json_lines_against_schema_v1,
        "a pretty-printed header line must fail the JSON Lines check",
        expected = "not a header",
        {
            let text = run_synthetic(2);
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            let header: Value = serde_json::from_str(&lines[0]).unwrap();
            lines[0] = serde_json::to_string_pretty(&header).unwrap();
            check_json_lines(&(lines.join("\n") + "\n"), 2);
        }
    );

    /// The build's commit, as git names it for this checkout; `None` outside a git checkout (a source copy, such as
    /// cargo-mutants' scratch tree), where there is no commit to name.
    fn head_commit() -> Option<String> {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .timed_output()
            .ok()?;
        let commit = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        (out.status.success() && commit.len() == 40).then_some(commit)
    }

    /// The header line carries the build hash and, as `config`, the canonical text of
    /// `{"scenario", "frames", "sim", "render"}` (telemetry §5). In a git checkout the hash is the checkout's
    /// commit; outside one, the header still carries a non-empty `build.commit`.
    fn check_header(text: &str, frames: u64, commit: Option<&str>) {
        let line = text.lines().next().expect("an empty file");
        let value: Value = serde_json::from_str(line).expect("the header line is not JSON");
        assert_eq!(value["schema"], json!("principia-profile-v1"));
        let header = &value["header"];
        match commit {
            Some(commit) => assert_eq!(
                header["build"]["commit"],
                json!(commit),
                "the header's build hash is not the build's commit"
            ),
            None => assert!(
                header["build"]["commit"]
                    .as_str()
                    .is_some_and(|c| !c.trim().is_empty()),
                "the header carries no build hash: {}",
                header["build"]
            ),
        }
        let header_text = raw_member(line, "header");
        let config = raw_member(header_text, "config");
        assert_eq!(
            config,
            expected_config_text(frames),
            "the header's config is not the canonical {{scenario, frames, sim, render, decoder}}"
        );
    }

    #[test]
    fn qa_profile_file_header_has_build_hash_and_canonical_config() {
        let commit = head_commit();
        for frames in [0u64, 3, 1234] {
            check_header(&run_synthetic(frames), frames, commit.as_deref());
        }
    }

    validation::negative_control!(
        qa_profile_file_header_has_build_hash_and_canonical_config,
        "a header whose config is out of canonical key order must fail the check",
        expected = "is not the canonical",
        {
            let text = run_synthetic(3);
            let swapped = text.replacen("\"frames\":3,", "", 1).replacen(
                "\"scenario\":\"synthetic_frames\",",
                "\"scenario\":\"synthetic_frames\",\"frames\":3,",
                1,
            );
            check_header(&swapped, 3, head_commit().as_deref());
        }
    );

    validation::negative_control!(
        qa_profile_file_header_has_build_hash_and_canonical_config_commit,
        "a header naming another commit must fail the check",
        expected = "is not the build's commit",
        check_header(&run_synthetic(1), 1, Some(&"0".repeat(40)))
    );

    #[test]
    fn qa_profile_file_header_has_build_hash_and_canonical_config_commit() {
        check_header(&run_synthetic(1), 1, head_commit().as_deref());
    }

    /// `prin profile` reads the file back: the typed reader returns its header and frames, and `prin profile show` and
    /// `prin profile diff` accept it.
    fn check_reads_back(path: &Path, frames: usize) {
        let bytes = std::fs::read(path).unwrap();
        let trace = profile::read(bytes.as_slice())
            .unwrap_or_else(|e| panic!("the reader rejects the file: {e}"));
        assert_eq!(trace.frames.len(), frames, "the reader lost frames");
        let shown = prin(&["profile", "show", s(path)]);
        assert!(
            shown.status.success(),
            "prin profile show does not read the file: {}",
            String::from_utf8_lossy(&shown.stderr)
        );
        let diffed = prin(&["profile", "diff", s(path), s(path), "--threshold", "0%"]);
        assert_eq!(
            diffed.status.code(),
            Some(0),
            "prin profile diff of the file against itself is not 0: {}",
            String::from_utf8_lossy(&diffed.stderr)
        );
    }

    #[test]
    fn qa_profile_file_reads_back() {
        let text = run_synthetic(4);
        check_reads_back(&write("readback.jsonl", &text), 4);
    }

    validation::negative_control!(
        qa_profile_file_reads_back,
        "a file with an extra header key must not read back",
        expected = "the reader rejects the file",
        {
            let text = run_synthetic(4);
            let broken = text.replacen("{\"schema\":", "{\"extra\":1,\"schema\":", 1);
            check_reads_back(&write("readback-bad.jsonl", &broken), 4);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The scenario

    /// A trace's structure without its times: per frame, each stage's scope paths, GPU pass names and event names, in
    /// order.
    fn structure(text: &str) -> Vec<Vec<String>> {
        fn scopes(prefix: &str, list: &Value, out: &mut Vec<String>) {
            for scope in list.as_array().expect("scopes is not an array") {
                let path = format!("{prefix}/{}", scope["name"].as_str().unwrap());
                out.push(format!("scope {path}"));
                scopes(&path, &scope["children"], out);
            }
        }
        let lines: Vec<&str> = text.lines().collect();
        lines[1..lines.len() - 1]
            .iter()
            .map(|line| {
                let frame: Value = serde_json::from_str(line).unwrap();
                let mut out = Vec::new();
                for stage in ["integrate", "reduce", "colour", "upload", "present"] {
                    let sections = &frame["stages"][stage];
                    if sections.is_null() {
                        out.push(format!("{stage}: null"));
                        continue;
                    }
                    scopes(stage, &sections["scopes"], &mut out);
                    for pass in sections["gpu_passes"].as_array().unwrap() {
                        out.push(format!("gpu {stage}/{}", pass["name"].as_str().unwrap()));
                    }
                    for event in sections["events"].as_array().unwrap() {
                        out.push(format!(
                            "event {stage}/{} {}",
                            event["name"].as_str().unwrap(),
                            event["detail"]
                        ));
                    }
                }
                out
            })
            .collect()
    }

    fn check_same_run(first: &str, second: &str, frames: usize) {
        let (a, b) = (structure(first), structure(second));
        assert_eq!(a.len(), frames, "the first run has {} frames", a.len());
        assert_eq!(b.len(), frames, "the second run has {} frames", b.len());
        assert_eq!(a, b, "the two runs' scope / event sequences differ");
        assert!(
            a.iter().all(|f| !f.is_empty()),
            "a frame records no scope or event, so the sequence proves nothing"
        );
    }

    #[test]
    fn qa_profile_scenario_same_count_and_sequence_twice() {
        for frames in [1usize, 9] {
            check_same_run(
                &run_synthetic(frames as u64),
                &run_synthetic(frames as u64),
                frames,
            );
        }
    }

    validation::negative_control!(
        qa_profile_scenario_same_count_and_sequence_twice,
        "a run with one scope renamed must fail the same-sequence check",
        expected = "sequences differ",
        {
            let first = run_synthetic(3);
            let mut lines: Vec<String> = run_synthetic(3).lines().map(str::to_owned).collect();
            let mut frame: Value = serde_json::from_str(&lines[2]).unwrap();
            frame["stages"]["reduce"]["scopes"][0]["name"] = json!("renamed");
            lines[2] = serde_json::to_string(&frame).unwrap();
            check_same_run(&first, &(lines.join("\n") + "\n"), 3);
        }
    );

    validation::negative_control!(
        qa_profile_scenario_same_count_and_sequence_twice_count,
        "a run one frame short must fail the frame-count check",
        expected = "the second run has 2 frames",
        check_same_run(&run_synthetic(3), &run_synthetic(2), 3)
    );

    #[test]
    fn qa_profile_scenario_same_count_and_sequence_twice_count() {
        check_same_run(&run_synthetic(3), &run_synthetic(3), 3);
    }

    /// `name` is refused: a non-zero exit, a message naming it, and no trace written.
    fn check_refused(name: &str) {
        let path = scratch("refused.jsonl");
        let out = prin(&[
            "profile",
            "--scenario",
            name,
            "--frames",
            "2",
            "--json",
            s(&path),
        ]);
        assert!(
            !out.status.success(),
            "the scenario {name:?} was not refused"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(name),
            "the refusal does not name {name:?}: {stderr}"
        );
        assert!(
            !path.exists(),
            "a trace was written for the refused scenario {name:?}"
        );
    }

    #[test]
    fn qa_profile_scenario_unregistered_name_refused() {
        for name in [
            "deep_zoom_03",
            "synthetic",
            "Synthetic_Frames",
            "synthetic_frames2",
        ] {
            check_refused(name);
        }
    }

    validation::negative_control!(
        qa_profile_scenario_unregistered_name_refused,
        "the registered scenario must not be refused",
        expected = "was not refused",
        check_refused("synthetic_frames")
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The diff

    /// A header line for a GPU session; the diff fixtures' frames carry a GPU pass.
    fn gpu_header_line() -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": {
                    "gpu": "Test GPU", "cpu": "Test CPU", "cpu_cores_available": 8, "cpu_cores_total": 8,
                    "gpu_cores": 10,
                    "memory": { "unified": { "bytes": 17179869184u64 } }
                },
                "backend": { "api": "metal", "driver": "1.0" },
                "precision": { "f32": true, "f64": false, "f64_rate": null },
                "fast_math": { "setting": "off", "compiled": { "compute": "off", "vertex": "on", "fragment": "on" } },
                "build": { "commit": "qa", "profile": "release", "features": [] },
                "display": null,
                "config": { "scenario": "qa", "frames": 20 }
            }
        })
    }

    fn empty_sections() -> Value {
        json!({ "scopes": [], "gpu_passes": [], "allocations": [], "events": [] })
    }

    fn pool() -> Value {
        json!({ "bytes": 0, "by_kind": [] })
    }

    /// The ms each diff scope takes in frame `i` of the base fixture. Distinct per scope, so a scope mixed with another
    /// shows. With 20 frames, each scope's samples are 20 distinct values.
    #[derive(Clone)]
    struct Times {
        frame: Vec<f64>,
        reduce: Vec<f64>,
        outer: Vec<f64>,
        inner: Vec<f64>,
        blit: Vec<f64>,
        /// How many times `inner` occurs in each frame, its ms split evenly among them.
        inner_split: usize,
        inner_name: &'static str,
    }

    fn base_times() -> Times {
        let n = 20;
        Times {
            frame: (0..n).map(|i| 20.0 + i as f64).collect(),
            reduce: (0..n).map(|i| 2.0 + 0.25 * i as f64).collect(),
            outer: (0..n).map(|i| 4.0 + 0.5 * i as f64).collect(),
            inner: (0..n).map(|i| 1.0 + i as f64).collect(),
            blit: (0..n).map(|i| 0.5 + 0.125 * i as f64).collect(),
            inner_split: 1,
            inner_name: "inner",
        }
    }

    /// A schema v1 trace with the given times: integrate holds `outer` > `inner` (CPU scopes), reduce's stage time is
    /// `reduce`, colour holds the GPU pass `blit`; a batch render, so no present stage.
    fn trace(t: &Times) -> String {
        let mut lines = vec![serde_json::to_string(&gpu_header_line()).unwrap()];
        for i in 0..t.frame.len() {
            let inners: Vec<Value> = (0..t.inner_split)
                .map(|_| {
                    json!({ "name": t.inner_name, "start_ms": 0.0,
                        "ms": t.inner[i] / t.inner_split as f64, "children": [] })
                })
                .collect();
            let mut integrate = empty_sections();
            integrate["scopes"] =
                json!([{ "name": "outer", "start_ms": 0.0, "ms": t.outer[i], "children": inners }]);
            let mut colour = empty_sections();
            colour["gpu_passes"] = json!([{ "name": "blit", "start_ms": 0.0, "ms": t.blit[i] }]);
            let frame = json!({
                "frame": i, "frame_ms": t.frame[i],
                "quads_computed": 0, "quads_reused": 0, "samples": 0, "substeps_total": 0,
                "playhead_dt": 0.0, "camera_delta": 0.0, "tree_depth_max": 0, "leaf_count": 0,
                "dmin_nan_unset": 0, "dmin_negative_floored": 0,
                "stage_ms": { "integrate": 6.0, "reduce": t.reduce[i], "colour": 1.0, "upload": 0.5, "present": null },
                "stages": { "integrate": integrate, "reduce": empty_sections(), "colour": colour,
                            "upload": empty_sections(), "present": null },
                "live_memory": { "heap": pool(), "gpu": pool(), "tile_cache": pool() }
            });
            lines.push(serde_json::to_string(&frame).unwrap());
        }
        lines.push("{\"leak_flags\":null,\"hot_paths\":null}".to_owned());
        let text = lines.join("\n") + "\n";
        profile::read(text.as_bytes())
            .unwrap_or_else(|e| panic!("a QA fixture is not schema v1: {e}"));
        text
    }

    fn diff(base: &str, new: &str, threshold: &str) -> Output {
        let (b, n) = (write("base.jsonl", base), write("new.jsonl", new));
        prin(&["profile", "diff", s(&b), s(&n), "--threshold", threshold])
    }

    /// One way to edit the base times into NEW, and what it edits.
    type Edit = (&'static str, fn(&mut Times));

    fn scale(v: &mut [f64], k: f64) {
        v.iter_mut().for_each(|x| *x *= k);
    }

    /// Each kind of scope in render_gui_spec § "Profiler"'s scope set, its p95 raised 6%.
    fn raised_six_percent() -> Vec<Edit> {
        fn frame(t: &mut Times) {
            scale(&mut t.frame, 1.06)
        }
        fn reduce(t: &mut Times) {
            scale(&mut t.reduce, 1.06)
        }
        fn outer(t: &mut Times) {
            scale(&mut t.outer, 1.06)
        }
        fn inner(t: &mut Times) {
            scale(&mut t.inner, 1.06)
        }
        fn blit(t: &mut Times) {
            scale(&mut t.blit, 1.06)
        }
        vec![
            ("the frame's frame_ms", frame),
            ("the reduce stage's stage_ms", reduce),
            ("the CPU scope integrate/outer", outer),
            ("the nested CPU scope integrate/outer/inner", inner),
            ("the GPU pass colour/blit", blit),
        ]
    }

    /// The CPU scope `outer` raised 4% only: the control's NEW.
    #[cfg(feature = "controls")]
    fn outer_four_percent(t: &mut Times) {
        scale(&mut t.outer, 1.04)
    }

    /// NEW, each edit's raise in one scope, exits non-zero (1, a regression) at 5% and 0 at 10%.
    fn check_six_percent(edits: &[Edit]) {
        let base = trace(&base_times());
        for (what, edit) in edits {
            let mut t = base_times();
            edit(&mut t);
            let new = trace(&t);
            let at5 = diff(&base, &new, "5%");
            assert_eq!(
                at5.status.code(),
                Some(1),
                "{what} raised 6% does not exit as a regression at --threshold 5%: {}{}",
                String::from_utf8_lossy(&at5.stdout),
                String::from_utf8_lossy(&at5.stderr)
            );
            let at10 = diff(&base, &new, "10%");
            assert_eq!(
                at10.status.code(),
                Some(0),
                "{what} raised 6% does not exit 0 at --threshold 10%: {}{}",
                String::from_utf8_lossy(&at10.stdout),
                String::from_utf8_lossy(&at10.stderr)
            );
        }
    }

    #[test]
    fn qa_profile_diff_six_percent_each_scope_kind() {
        check_six_percent(&raised_six_percent());
    }

    validation::negative_control!(
        qa_profile_diff_six_percent_each_scope_kind,
        "a 4% rise must fail the 6% check at 5%",
        expected = "does not exit as a regression at --threshold 5%",
        check_six_percent(&[(
            "the CPU scope integrate/outer raised 4%",
            outer_four_percent
        )])
    );

    /// NEW passes at `threshold`: exit 0.
    fn check_passes(base: &Times, new: &Times, threshold: &str, what: &str) {
        let out = diff(&trace(base), &trace(new), threshold);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{what} is called a regression at --threshold {threshold}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    /// NEW regresses at `threshold`: exit 1.
    fn check_flags(base: &Times, new: &Times, threshold: &str, what: &str) {
        let out = diff(&trace(base), &trace(new), threshold);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{what} is not a regression at --threshold {threshold}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn qa_profile_diff_speedup_is_not_a_regression() {
        let mut faster = base_times();
        scale(&mut faster.inner, 0.94);
        scale(&mut faster.frame, 0.5);
        check_passes(&base_times(), &faster, "5%", "a 6% speed-up");
        check_passes(&base_times(), &base_times(), "0%", "an unchanged trace");
    }

    validation::negative_control!(
        qa_profile_diff_speedup_is_not_a_regression,
        "a slow-down must fail the speed-up check",
        expected = "is called a regression",
        {
            let mut slower = base_times();
            scale(&mut slower.inner, 1.06);
            check_passes(&base_times(), &slower, "5%", "a 6% slow-down");
        }
    );

    /// The compared statistic is the p95 by nearest rank (render_gui_spec § "Profiler"; telemetry §3: percentiles, not
    /// means): with 20 frames, the 19th of the sorted samples. Raising only the slowest frame of a scope, ten-fold, leaves
    /// its p95, so it is no regression, though its mean and max rise far; raising the slowest two raises the p95.
    #[test]
    fn qa_profile_diff_compares_p95_not_mean_or_max() {
        let mut tail = base_times();
        let last = tail.inner.len() - 1;
        tail.inner[last] *= 10.0; // 20 -> 200 ms: the max and the mean rise, the p95 (19 ms) does not.
        check_passes(&base_times(), &tail, "5%", "a rise in the max alone");
        let mut two = base_times();
        two.inner[last] *= 10.0;
        two.inner[last - 1] *= 1.5; // the 19th, 19 -> 28.5 ms: still below the max, so the p95 rises 50%.
        check_flags(&base_times(), &two, "10%", "a 50% rise in the p95");
    }

    validation::negative_control!(
        qa_profile_diff_compares_p95_not_mean_or_max,
        "a rise below the p95 alone must not be taken for a regression",
        expected = "is not a regression",
        {
            let mut low = base_times();
            low.inner[0] *= 10.0; // 1 -> 10 ms: below the p95, which stays 19 ms.
            check_flags(&base_times(), &low, "5%", "a rise in the fastest frame");
        }
    );

    /// A scope that occurs more than once in a frame gives that frame the sum of its ms (render_gui_spec § "Profiler").
    /// NEW splits `inner` into two occurrences per frame, each half of 1.06× the base: the sum is 6% up, each occurrence
    /// 47% down.
    #[test]
    fn qa_profile_diff_repeated_scope_sums() {
        let mut split = base_times();
        scale(&mut split.inner, 1.06);
        split.inner_split = 2;
        check_flags(
            &base_times(),
            &split,
            "5%",
            "a scope summed 6% up over two occurrences",
        );
        check_passes(
            &base_times(),
            &split,
            "10%",
            "a scope summed 6% up over two occurrences",
        );
    }

    validation::negative_control!(
        qa_profile_diff_repeated_scope_sums,
        "a split with the same sum must not be a regression",
        expected = "is not a regression",
        {
            let mut split = base_times();
            split.inner_split = 2;
            check_flags(
                &base_times(),
                &split,
                "5%",
                "a scope split with its sum kept",
            );
        }
    );

    /// From a base p95 of 0, any rise is a regression (render_gui_spec § "Profiler"); 0 to 0 is none.
    #[test]
    fn qa_profile_diff_from_zero() {
        let mut zero = base_times();
        zero.blit = vec![0.0; 20];
        let mut risen = zero.clone();
        risen.blit = vec![0.001; 20];
        check_flags(&zero, &risen, "1000%", "a GPU pass from 0 to 0.001 ms");
        check_passes(&zero, &zero, "0%", "a GPU pass at 0 in both");
    }

    validation::negative_control!(
        qa_profile_diff_from_zero,
        "a rise to 0 from 0 must not be a regression",
        expected = "is not a regression",
        {
            let mut zero = base_times();
            zero.blit = vec![0.0; 20];
            check_flags(&zero, &zero, "0%", "a GPU pass at 0 in both");
        }
    );

    /// A scope in only one file is listed, not compared, and does not by itself make the diff exit non-zero; a regression
    /// elsewhere still does (render_gui_spec § "Profiler", "A missing scope").
    fn check_missing(renamed: &Times, also_regressed: bool) {
        let base = trace(&base_times());
        let out = diff(&base, &trace(renamed), "5%");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let want = if also_regressed { 1 } else { 0 };
        assert_eq!(
            out.status.code(),
            Some(want),
            "a renamed scope gives exit {:?}, not {want}: {text}",
            out.status.code()
        );
        for name in ["inner", renamed.inner_name] {
            assert!(
                text.contains(name),
                "the diff does not name the scope {name:?} found in one file only: {text}"
            );
        }
    }

    #[test]
    fn qa_profile_diff_missing_scope_listed_not_failed() {
        let mut renamed = base_times();
        renamed.inner_name = "renamed_scope";
        scale(&mut renamed.inner, 3.0); // A large rise under the new name: not compared.
        check_missing(&renamed, false);
        scale(&mut renamed.blit, 1.06);
        check_missing(&renamed, true);
    }

    validation::negative_control!(
        qa_profile_diff_missing_scope_listed_not_failed,
        "a missing scope beside a real regression must not be read as a pass",
        expected = "a renamed scope gives exit Some(1), not 0",
        {
            let mut renamed = base_times();
            renamed.inner_name = "renamed_scope";
            scale(&mut renamed.blit, 1.06);
            check_missing(&renamed, false);
        }
    );

    /// A file that is not schema v1 never passes: the diff exits 2 (render_gui_spec § "Profiler").
    fn check_unreadable_refused(new: &str) {
        let out = diff(&trace(&base_times()), new, "5%");
        assert_eq!(
            out.status.code(),
            Some(2),
            "a NEW that is not schema v1 gives exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout)
        );
    }

    #[test]
    fn qa_profile_diff_unreadable_file_refused() {
        let good = trace(&base_times());
        let pretty: Vec<String> = good
            .lines()
            .map(|l| {
                serde_json::to_string_pretty(&serde_json::from_str::<Value>(l).unwrap()).unwrap()
            })
            .collect();
        check_unreadable_refused(&(pretty.join("\n") + "\n"));
        check_unreadable_refused("");
        check_unreadable_refused(&good.replacen("\"frame_ms\":20.0", "\"frame_ms\":-1.0", 1));
    }

    validation::negative_control!(
        qa_profile_diff_unreadable_file_refused,
        "a readable NEW must not be refused",
        expected = "gives exit Some(0)",
        check_unreadable_refused(&trace(&base_times()))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The diff's edge rules: the threshold compares exactly; a NEW with no frames exits 2; a cut-off or incomplete trace
    // says "session incomplete" with the bytes dropped, its comparison unchanged.

    /// The base times with the reduce stage's ms `ms` in every frame, so its p95 is exactly `ms`.
    fn reduce_at(ms: f64) -> Times {
        let mut t = base_times();
        t.reduce = vec![ms; 20];
        t
    }

    /// The next f64 above `v` (v > 0).
    fn next_up(v: f64) -> f64 {
        f64::from_bits(v.to_bits() + 1)
    }

    /// A p95 rising from `base` to exactly P% above it, P as written, is not a regression at `--threshold P`; one ulp
    /// more is. Decided exactly, not in rounded floating-point arithmetic.
    fn check_exact(base: f64, new: f64, threshold: &str) {
        check_passes(
            &reduce_at(base),
            &reduce_at(new),
            threshold,
            &format!("a p95 of {base} -> {new}"),
        );
        check_flags(
            &reduce_at(base),
            &reduce_at(next_up(new)),
            threshold,
            &format!("a p95 of {base} -> {:e}", next_up(new)),
        );
    }

    #[test]
    fn qa_profile_diff_threshold_is_exact() {
        // 100 -> 107 is a rise of exactly 7%. In floating point, (107 - 100) / 100 * 100 is
        // 7.000000000000001, above 7.
        check_exact(100.0, 107.0, "7%");
        check_exact(100.0, 107.0, "7");
        // A decimal threshold, read as the decimal it is written as: 200 -> 215 is exactly 7.5%.
        check_exact(200.0, 215.0, "7.5%");
        // The double nearest 3.21 is below 3.21, so 3 -> 3.21 is a rise of less than 7%: no regression, though
        // (3.21 - 3) / 3 * 100 rounds above 7.
        check_exact(3.0, 3.21, "7%");
        // At 0%, an unchanged p95 passes and one ulp more is a regression.
        check_exact(19.0, 19.0, "0%");
    }

    validation::negative_control!(
        qa_profile_diff_threshold_is_exact,
        "one ulp above 7% must not pass as exactly 7%",
        expected = "is called a regression at --threshold 7%",
        check_passes(
            &reduce_at(100.0),
            &reduce_at(next_up(107.0)),
            "7%",
            "a p95 of 100 -> 107 + 1 ulp"
        )
    );

    /// The header line, the summary line, and the frame lines of a trace's text.
    fn split_trace(text: &str) -> (String, Vec<String>, String) {
        let lines: Vec<&str> = text.lines().collect();
        let (header, rest) = lines.split_first().unwrap();
        let (summary, frames) = rest.split_last().unwrap();
        assert!(
            summary.contains("leak_flags"),
            "not a summary line: {summary}"
        );
        (
            header.to_string(),
            frames.iter().map(|s| s.to_string()).collect(),
            summary.to_string(),
        )
    }

    /// NEW has no frame records: the diff exits 2 and says NEW has no frames.
    fn check_no_frames_exits_2(new: &str, what: &str) {
        let out = diff(&trace(&base_times()), new, "5%");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "{what} gives exit {:?}, not 2: {text}",
            out.status.code()
        );
        assert!(
            text.to_lowercase().contains("no frame"),
            "{what}: the diff does not say NEW has no frame records: {text}"
        );
    }

    #[test]
    fn qa_profile_diff_new_without_frames_exits_2() {
        let (header, frames, summary) = split_trace(&trace(&base_times()));
        check_no_frames_exits_2(
            &format!("{header}\n{summary}\n"),
            "a complete NEW with no frame records",
        );
        check_no_frames_exits_2(
            &format!("{header}\n"),
            "an incomplete NEW, its header line alone",
        );
        check_no_frames_exits_2(
            &format!("{header}\n{}", &frames[0][..frames[0].len() / 2]),
            "an incomplete NEW whose only frame line is cut off",
        );
    }

    validation::negative_control!(
        qa_profile_diff_new_without_frames_exits_2,
        "a NEW with one frame record must not exit 2",
        expected = "a NEW with one frame record gives exit Some(",
        {
            let (header, frames, summary) = split_trace(&trace(&base_times()));
            check_no_frames_exits_2(
                &format!("{header}\n{}\n{summary}\n", frames[19]),
                "a NEW with one frame record",
            );
        }
    );

    /// The bytes a cut-off last line holds, in the incomplete fixtures: fewer than any frame line's.
    const CUT: usize = 173;

    /// A trace's text as a session that ended before its summary line: with `cut`, the next frame's line cut off after
    /// `CUT` bytes follows the last whole frame line, with no newline.
    fn incomplete(text: &str, cut: bool) -> String {
        let (header, frames, _) = split_trace(text);
        let mut out = format!("{header}\n{}\n", frames.join("\n"));
        if cut {
            let next = &frames[0];
            assert!(next.len() > CUT, "a frame line shorter than the cut");
            out.push_str(&next[..CUT]);
        }
        out
    }

    /// Whether some line of `output` says the bytes dropped: the count `n` as a number of its own, and "byte".
    fn says_bytes(output: &str, n: usize) -> bool {
        output.lines().any(|line| {
            line.contains("byte")
                && line
                    .split(|c: char| !c.is_ascii_digit())
                    .any(|tok| tok == n.to_string())
        })
    }

    /// The diff of `base` against `new` at `threshold`: its exit code and whether it prints "session incomplete" with
    /// `dropped` bytes, as `incomplete` says it must, or prints no such notice when the files are complete.
    fn check_incomplete(
        base: &str,
        new: &str,
        threshold: &str,
        want: i32,
        dropped: Option<usize>,
        what: &str,
    ) {
        let out = diff(base, new, threshold);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            out.status.code(),
            Some(want),
            "{what} at --threshold {threshold} gives exit {:?}, not {want}: {text}",
            out.status.code()
        );
        match dropped {
            Some(n) => {
                assert!(
                    text.contains("session incomplete"),
                    "{what}: the diff does not print \"session incomplete\": {text}"
                );
                assert!(
                    says_bytes(&text, n),
                    "{what}: the diff does not state the {n} bytes dropped: {text}"
                );
            }
            None => assert!(
                !text.contains("session incomplete"),
                "{what}: a complete trace is called incomplete: {text}"
            ),
        }
    }

    #[test]
    fn qa_profile_diff_incomplete_trace_says_so_and_compares() {
        let base = trace(&base_times());
        let mut raised = base_times();
        scale(&mut raised.outer, 1.06);
        let raised = trace(&raised);
        // Complete files: no notice; the 6% rise exits 1 at 5% and 0 at 10%.
        check_incomplete(&base, &raised, "5%", 1, None, "a complete NEW");
        check_incomplete(&base, &raised, "10%", 0, None, "a complete NEW");
        // NEW with no summary line (0 bytes dropped), and NEW cut off mid-line (CUT bytes dropped): the notice, and the
        // same exit codes over the whole frames read.
        for (cut, dropped, what) in [
            (false, 0, "a NEW with no summary line"),
            (true, CUT, "a NEW whose last line is cut off"),
        ] {
            let new = incomplete(&raised, cut);
            check_incomplete(&base, &new, "5%", 1, Some(dropped), what);
            check_incomplete(&base, &new, "10%", 0, Some(dropped), what);
            let same = incomplete(&base, cut);
            check_incomplete(&base, &same, "0%", 0, Some(dropped), what);
        }
        // Either file (render_gui_spec § "Profiler"): an incomplete BASE says so too, and compares as usual.
        check_incomplete(
            &incomplete(&base, true),
            &raised,
            "5%",
            1,
            Some(CUT),
            "a BASE whose last line is cut off",
        );
    }

    validation::negative_control!(
        qa_profile_diff_incomplete_trace_says_so_and_compares,
        "a complete NEW must not satisfy the incomplete check",
        expected = "does not print \"session incomplete\"",
        {
            let base = trace(&base_times());
            check_incomplete(&base, &base, "5%", 0, Some(0), "a complete NEW");
        }
    );

    validation::negative_control!(
        qa_profile_diff_incomplete_trace_says_so_and_compares_bytes,
        "a wrong dropped-byte count must fail the check",
        expected = "does not state the 174 bytes dropped",
        {
            let base = trace(&base_times());
            check_incomplete(
                &base,
                &incomplete(&base, true),
                "5%",
                0,
                Some(CUT + 1),
                "a cut-off NEW",
            );
        }
    );

    #[test]
    fn qa_profile_diff_incomplete_trace_says_so_and_compares_bytes() {
        let base = trace(&base_times());
        check_incomplete(
            &base,
            &incomplete(&base, true),
            "5%",
            0,
            Some(CUT),
            "a cut-off NEW",
        );
    }

    /// A malformed line that ends in a newline stays an error: the diff exits 2. A cut-off line after the summary line is
    /// not: that file is a complete session, read and compared, its dropped bytes stated without "session incomplete".
    #[test]
    fn qa_profile_diff_cut_line_with_newline_is_unreadable() {
        let base = trace(&base_times());
        let (header, frames, summary) = split_trace(&base);
        check_unreadable_refused(&format!("{}\n", incomplete(&base, true)));
        let after = format!(
            "{header}\n{}\n{summary}\n{}",
            frames.join("\n"),
            &frames[0][..CUT]
        );
        let out = diff(&base, &after, "5%");
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
        out.status.code(),
        Some(0),
        "a NEW with a cut-off line after its summary line, the same times as BASE, gives exit {:?}: {text}",
        out.status.code()
    );
        assert!(
        text.contains(&format!(
            "NEW: {CUT} bytes of a cut-off line after the summary line dropped"
        )) && !text.contains("session incomplete"),
        "the diff does not state NEW's {CUT} bytes dropped after the summary line, without \"session incomplete\": {text}"
    );
    }

    validation::negative_control!(
        qa_profile_diff_cut_line_with_newline_is_unreadable,
        "a cut-off last line with no newline is read, so must fail the unreadable check",
        expected = "gives exit Some(0)",
        check_unreadable_refused(&incomplete(&trace(&base_times()), true))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Show

    /// A trace whose text exercises the printer: strings with escapes and brackets, numbers in exponent form.
    fn show_fixture() -> String {
        let mut t = base_times();
        t.frame[0] = 1.5e-7;
        t.frame[1] = 1e16;
        let text = trace(&t);
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let mut frame: Value = serde_json::from_str(&lines[3]).unwrap();
        frame["stages"]["upload"]["events"] = json!([{
            "name": "odd {[\"name\"]}, here: \\ é \u{1}",
            "at_ms": 0.25,
            "detail": "line one\nline two\t{x: [1, 2]}"
        }]);
        lines[3] = serde_json::to_string(&frame).unwrap();
        let text = lines.join("\n") + "\n";
        profile::read(text.as_bytes()).expect("the show fixture is not schema v1");
        text
    }

    fn show(path: &Path, pretty: bool) -> Output {
        let mut args = vec!["profile", "show", s(path)];
        if pretty {
            args.push("--pretty");
        }
        let out = prin(&args);
        assert!(
            out.status.success(),
            "prin profile show failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    /// `printed` is the file's lines, each indented over several lines, parsing to the same values in the same order.
    fn check_pretty(file: &str, printed: &str) {
        let want: Vec<Value> = file
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let mut stream = serde_json::Deserializer::from_str(printed).into_iter::<Value>();
        let mut got = Vec::new();
        let mut start = 0;
        while let Some(next) = stream.next() {
            let value = next.unwrap_or_else(|e| panic!("the printed text is not JSON: {e}"));
            let end = stream.byte_offset();
            let text = printed[start..end].trim();
            assert!(
                text.lines().count() > 1 && text.lines().skip(1).any(|l| l.starts_with("  ")),
                "printed record {} is not indented: {text}",
                got.len()
            );
            got.push(value);
            start = end;
        }
        assert_eq!(
            got.len(),
            want.len(),
            "show --pretty printed {} records for {} lines",
            got.len(),
            want.len()
        );
        assert!(
            got == want,
            "show --pretty does not parse to the same values as the file"
        );
    }

    #[test]
    fn qa_profile_show_pretty_indents_and_keeps_values() {
        for file in [show_fixture(), run_synthetic(3)] {
            let path = write("show.jsonl", &file);
            let out = show(&path, true);
            check_pretty(
                &file,
                &String::from_utf8(out.stdout).expect("show prints UTF-8"),
            );
        }
    }

    validation::negative_control!(
        qa_profile_show_pretty_indents_and_keeps_values,
        "a printout with one value changed must fail the same-values check",
        expected = "does not parse to the same values",
        {
            let file = show_fixture();
            let out = show(&write("show-bad.jsonl", &file), true);
            let printed = String::from_utf8(out.stdout)
                .unwrap()
                .replacen("line two", "line 2", 1);
            check_pretty(&file, &printed);
        }
    );

    validation::negative_control!(
        qa_profile_show_pretty_indents_and_keeps_values_indent,
        "the compact file itself must fail the indentation check",
        expected = "is not indented",
        {
            let file = show_fixture();
            check_pretty(&file, &file);
        }
    );

    #[test]
    fn qa_profile_show_pretty_indents_and_keeps_values_indent() {
        let file = show_fixture();
        let out = show(&write("show2.jsonl", &file), true);
        check_pretty(&file, &String::from_utf8(out.stdout).unwrap());
    }

    fn check_unchanged(file: &[u8], printed: &[u8]) {
        assert!(
            file == printed,
            "show without --pretty does not print the file's bytes unchanged"
        );
    }

    #[test]
    fn qa_profile_show_plain_prints_file_unchanged() {
        for file in [show_fixture(), run_synthetic(2)] {
            let out = show(&write("plain.jsonl", &file), false);
            check_unchanged(file.as_bytes(), &out.stdout);
        }
    }

    validation::negative_control!(
        qa_profile_show_plain_prints_file_unchanged,
        "the pretty printout must fail the unchanged check",
        expected = "unchanged",
        {
            let file = show_fixture();
            let out = show(&write("plain-bad.jsonl", &file), true);
            check_unchanged(file.as_bytes(), &out.stdout);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The no-GPU header

    /// The synthetic header is the no-GPU form: `backend.api` "none"; `backend.driver`, `device.gpu`, `device.gpu_cores`,
    /// `device.memory` and `precision` present and null; `device.cpu` and `device.cpu_cores_available` written as always.
    fn check_no_gpu(header_line: &str) {
        let line: Value = serde_json::from_str(header_line).unwrap();
        let h = &line["header"];
        assert_eq!(
            h["backend"]["api"],
            json!("none"),
            "backend.api is not \"none\""
        );
        for (group, key) in [
            ("backend", Some("driver")),
            ("device", Some("gpu")),
            ("device", Some("gpu_cores")),
            ("device", Some("memory")),
            ("precision", None),
        ] {
            let (parent, value) = match key {
                Some(k) => (&h[group], h[group].get(k)),
                None => (h, h.get(group)),
            };
            let name = key.map_or(group.to_owned(), |k| format!("{group}.{k}"));
            assert!(parent.is_object(), "the header has no {group} object");
            assert_eq!(
                value,
                Some(&Value::Null),
                "{name} is not present and null in the no-GPU header"
            );
        }
        let cpu = h["device"]["cpu"]
            .as_str()
            .expect("device.cpu is not a string");
        assert!(!cpu.trim().is_empty(), "device.cpu is empty");
        let cores = h["device"]["cpu_cores_available"]
            .as_u64()
            .expect("device.cpu_cores_available is not an integer");
        assert!(cores >= 1, "device.cpu_cores_available is {cores}");
    }

    #[test]
    fn qa_profile_no_gpu_synthetic_header() {
        let text = run_synthetic(2);
        check_no_gpu(text.lines().next().unwrap());
    }

    validation::negative_control!(
        qa_profile_no_gpu_synthetic_header,
        "a header with a GPU must fail the no-GPU check",
        expected = "is not \"none\"",
        check_no_gpu(&serde_json::to_string(&gpu_header_line()).unwrap())
    );

    validation::negative_control!(
        qa_profile_no_gpu_synthetic_header_missing_key,
        "a no-GPU header that drops precision's key must fail the check",
        expected = "precision is not present and null",
        {
            let text = run_synthetic(1);
            let mut line: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
            line["header"].as_object_mut().unwrap().remove("precision");
            check_no_gpu(&serde_json::to_string(&line).unwrap());
        }
    );

    #[test]
    fn qa_profile_no_gpu_synthetic_header_missing_key() {
        let text = run_synthetic(1);
        check_no_gpu(text.lines().next().unwrap());
    }

    /// The variable that turns this test binary, run as a child, into a process that opens a GPU adapter: the control's
    /// known-positive for the adapter check.
    #[cfg(feature = "controls")]
    const OPEN_ADAPTER_VAR: &str = "QA_M018_OPEN_ADAPTER";

    /// The images a process loads only when it opens a GPU adapter: the GPU's user-space driver. On macOS, Metal's
    /// driver bundles in /System/Library/Extensions (AGXMetal…, a paravirtual GPU's, AMD's, Intel's) and IOGPU, which
    /// creating an MTLDevice loads; the Metal framework itself is linked by system frameworks any process may load, so it
    /// is not one. On Linux, the Vulkan loader and its drivers (lavapipe's libvulkan_lvp, …), EGL / GL and NVIDIA's.
    const GPU_DRIVER_IMAGES: &[&str] = &[
        "/System/Library/Extensions/",
        "IOGPU.framework",
        "libvulkan",
        "libEGL",
        "libGLX",
        "libGL.so",
        "libnvidia",
    ];

    /// Runs `cmd` with the dynamic loader logging every image it loads, at start and later (dlopen), to stderr, and
    /// returns the output: DYLD_PRINT_LIBRARIES on macOS, LD_DEBUG=libs on Linux.
    fn with_load_log(cmd: &mut Command) -> Output {
        if cfg!(target_os = "macos") {
            cmd.env("DYLD_PRINT_LIBRARIES", "1");
        } else if cfg!(target_os = "linux") {
            cmd.env("LD_DEBUG", "libs");
        } else {
            panic!("this platform has no loader log this check reads; add one");
        }
        cmd.timed_output().expect("the child ran")
    }

    /// `out`'s loader log shows images loaded, and none is a GPU driver's: the process opened no GPU adapter.
    fn check_opened_no_adapter(out: &Output, what: &str) {
        let log = String::from_utf8_lossy(&out.stderr);
        let loaded: Vec<&str> = log
            .lines()
            .filter(|l| {
                l.starts_with("dyld[") || l.contains("calling init:") || l.contains("find library=")
            })
            .collect();
        assert!(
            loaded.len() > 1,
            "{what}: the loader logged no image, so the check sees nothing: {log}"
        );
        let gpu: Vec<&str> = loaded
            .iter()
            .copied()
            .filter(|l| GPU_DRIVER_IMAGES.iter().any(|g| l.contains(g)))
            .collect();
        assert!(
            gpu.is_empty(),
            "{what} loaded a GPU driver, so it opened a GPU adapter: {gpu:?}"
        );
    }

    /// `prin profile --scenario synthetic_frames` runs and writes its trace, and opens no GPU adapter.
    #[test]
    fn qa_profile_no_gpu_run_requests_no_adapter() {
        let path = scratch("no_adapter.jsonl");
        let out = with_load_log(Command::new(env!("CARGO_BIN_EXE_prin")).args([
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            "3",
            "--json",
            s(&path),
        ]));
        assert!(out.status.success(), "prin profile failed: {out:?}");
        let text = std::fs::read_to_string(&path).expect("prin profile wrote no file");
        assert_eq!(text.lines().count(), 5, "not a 3-frame trace: {text}");
        check_opened_no_adapter(&out, "the synthetic_frames run");
    }

    validation::negative_control!(
    qa_profile_no_gpu_run_requests_no_adapter,
    "a process that opens a GPU adapter (this binary, as a child, through the GPU harness) must fail the check",
    expected = "loaded a GPU driver, so it opened a GPU adapter",
    {
        if std::env::var_os(OPEN_ADAPTER_VAR).is_some() {
            // The child: open an adapter as any GPU run does, then end; the parent reads its loader log.
            let opened = validation::gpu::GpuHarness::new().map(|h| format!("{:?}", h.adapter_info().backend));
            println!("QA_M018_OPENED {opened:?}");
            std::process::exit(0);
        }
        let out = with_load_log(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "cli::qa_profile_no_gpu_run_requests_no_adapter::negative_control",
                    "--exact",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(OPEN_ADAPTER_VAR, "1"),
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("QA_M018_OPENED Ok("), "the child opened no adapter: {stdout}");
        check_opened_no_adapter(&out, "a child that opened an adapter");
    }
);

    /// The typed reader and `profile_v1.json` accept a no-GPU header line written by hand from telemetry §5, with each
    /// of the five `api` values, and reject one whose `api` is outside them.
    fn no_gpu_line(api: &str) -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": {
                    "gpu": null, "cpu": "Test CPU", "cpu_cores_available": 4, "cpu_cores_total": 4,
                    "gpu_cores": null, "memory": null
                },
                "backend": { "api": api, "driver": null },
                "precision": null,
                "fast_math": { "setting": "off", "compiled": null },
                "build": { "commit": "qa", "profile": "dev", "features": [] },
                "display": null,
                "config": { "frames": 0, "scenario": "synthetic_frames" }
            }
        })
    }

    fn typed_reads(line: &Value) -> Result<(), String> {
        let text = format!(
            "{}\n{{\"leak_flags\":null,\"hot_paths\":null}}\n",
            serde_json::to_string(line).unwrap()
        );
        profile::read(text.as_bytes())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn check_api(api: &str, accepted: bool) {
        let line = no_gpu_line(api);
        let typed = typed_reads(&line);
        let schema = validator("header_line").is_valid(&line);
        assert_eq!(
            typed.is_ok(),
            accepted,
            "the typed reader {} a no-GPU header with api {api:?}: {typed:?}",
            if accepted { "rejects" } else { "accepts" }
        );
        assert_eq!(
            schema,
            accepted,
            "profile_v1.json {} a no-GPU header with api {api:?}",
            if accepted { "rejects" } else { "accepts" }
        );
    }

    #[test]
    fn qa_profile_no_gpu_typed_and_schema_accept_none() {
        for api in ["none", "metal", "vulkan", "dx12", "webgpu"] {
            check_api(api, true);
        }
        for api in ["opengl", "None", "NONE", "", "cpu", "null"] {
            check_api(api, false);
        }
    }

    validation::negative_control!(
        qa_profile_no_gpu_typed_and_schema_accept_none,
        "an api outside the five must not be taken as accepted",
        expected = "rejects a no-GPU header with api \"opengl\"",
        check_api("opengl", true)
    );

    /// "An absent value is null, never a missing key" (telemetry §5): the no-GPU header with one GPU field's key dropped
    /// is rejected by both readers.
    fn check_missing_key_rejected(pointer_parent: &str, key: &str) {
        let mut line = no_gpu_line("none");
        line.pointer_mut(pointer_parent)
            .and_then(Value::as_object_mut)
            .unwrap()
            .remove(key);
        assert!(
            typed_reads(&line).is_err(),
            "the typed reader accepts a header without {pointer_parent}/{key}"
        );
        assert!(
            !validator("header_line").is_valid(&line),
            "profile_v1.json accepts a header without {pointer_parent}/{key}"
        );
    }

    #[test]
    fn qa_profile_no_gpu_null_is_not_a_missing_key() {
        for (parent, key) in [
            ("/header/backend", "driver"),
            ("/header/device", "gpu"),
            ("/header/device", "gpu_cores"),
            ("/header/device", "memory"),
            ("/header", "precision"),
        ] {
            check_missing_key_rejected(parent, key);
        }
    }

    validation::negative_control!(
        qa_profile_no_gpu_null_is_not_a_missing_key,
        "dropping a key that does not exist leaves a valid header, which must fail the check",
        expected = "the typed reader accepts a header without /header/device/absent",
        check_missing_key_rejected("/header/device", "absent")
    );
}

mod diff_base {
    //! A BASE trace with no frame records has no p95 to compare (render_gui_spec § "Profiler", "A file with no frames"), so
    //! `prin profile diff` exits 2, as it does for a file it cannot read, and says that BASE has no frame records. Both a
    //! complete BASE (header and summary) and an incomplete one (header alone, or its only frame line cut off). Written
    //! from render_gui_spec, not from the code's output.
    use std::process::{Command, Output};

    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    fn prin(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_prin"))
            .args(args)
            .timed_output()
            .expect("cannot run prin")
    }

    /// A fresh scratch file path, one per call (the process id and a per-process count): deleted when the test passes,
    /// kept with its path printed when it fails.
    fn scratch(name: &str) -> Scratch {
        Scratch::new(&format!("qa_TASK-M0-18_base_{name}"))
    }

    fn path_str(path: &std::path::Path) -> &str {
        path.to_str().expect("a UTF-8 path")
    }

    /// A real trace from `prin profile --scenario synthetic_frames --frames 20`: header, 20 frame lines, summary.
    fn synthetic() -> String {
        let path = scratch("synthetic.jsonl");
        let out = prin(&[
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            "20",
            "--json",
            path_str(&path),
        ]);
        assert!(
            out.status.success(),
            "prin profile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::read_to_string(&path).expect("prin profile wrote no file")
    }

    /// The header line, frame lines and summary line of a complete trace.
    fn split(text: &str) -> (String, Vec<String>, String) {
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.len() >= 3, "a trace too short to split: {text}");
        let header = lines[0].to_string();
        let summary = lines[lines.len() - 1].to_string();
        assert!(
            summary.contains("leak_flags"),
            "the last line is not the summary: {summary}"
        );
        let frames = lines[1..lines.len() - 1]
            .iter()
            .map(|l| l.to_string())
            .collect();
        (header, frames, summary)
    }

    /// `prin profile diff BASE NEW --threshold 5%` on BASE's text and a full synthetic NEW: exits 2 and names BASE as the
    /// file with no frame records.
    fn check_base_refused(base: &str, what: &str) {
        let new_text = synthetic();
        let (b, n) = (scratch("base.jsonl"), scratch("new.jsonl"));
        std::fs::write(&b, base).expect("cannot write BASE");
        std::fs::write(&n, &new_text).expect("cannot write NEW");
        let out = prin(&[
            "profile",
            "diff",
            path_str(&b),
            path_str(&n),
            "--threshold",
            "5%",
        ]);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "{what} gives exit {:?}, not 2: {text}",
            out.status.code()
        );
        // The phrase, not the word "base" alone: the BASE path itself contains "base".
        let lower = text.to_lowercase();
        assert!(
            lower.contains("base has no frame"),
            "{what}: the diff does not say BASE has no frame records: {text}"
        );
        // The NEW of this diff has frames; the refusal must not blame NEW.
        assert!(
            !lower.contains("new has no frame"),
            "{what}: the diff blames NEW, which has frames: {text}"
        );
    }

    #[test]
    fn qa_profile_diff_base_without_frames_exits_2() {
        let (header, frames, summary) = split(&synthetic());
        check_base_refused(
            &format!("{header}\n{summary}\n"),
            "a complete BASE with no frame records",
        );
        check_base_refused(
            &format!("{header}\n"),
            "an incomplete BASE, its header line alone",
        );
        check_base_refused(
            &format!("{header}\n{}", &frames[0][..frames[0].len() / 2]),
            "an incomplete BASE whose only frame line is cut off",
        );
    }

    validation::negative_control!(
        qa_profile_diff_base_without_frames_exits_2,
        "a BASE with one frame record must not exit 2",
        expected = "a BASE with one frame record gives exit Some(",
        {
            let (header, frames, summary) = split(&synthetic());
            check_base_refused(
                &format!("{header}\n{}\n{summary}\n", frames[19]),
                "a BASE with one frame record",
            );
        }
    );
}

mod frames_and_cores {
    //! `prin profile`'s frame count and the header's core counts, written from telemetry §5, not from the code's output:
    //!
    //! - the frame count is a u32, so the header's `config.frames` is a JSON number (only a u64 field is written as a
    //!   string); `prin profile --frames N` with N past u32 is refused, a usage error (exit 2), and writes no trace.
    //! - the header's device has `cpu_cores_available` (the cores this process may use) and `cpu_cores_total` (the
    //!   machine's count, or `null` where the platform doesn't report it cheaply), each a count of at most 2^32 − 1, and
    //!   every key present (an absent value is `null`); a `cpu_cores` key is not schema v1, for the typed reader or for
    //!   `profile_v1.json`; the typed writer writes a `None` total as a present `null`.
    //!
    //! A BASE or NEW with no frame records is tested by `qa_profile_diff_base_without_frames_exits_2` and
    //! `qa_profile_diff_new_without_frames_exits_2`.
    use std::path::Path;
    use std::process::{Command, Output};

    use engine::contract::profile::{self, SCHEMA_V1};
    use serde_json::{json, Value};
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    fn prin(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_prin"))
            .args(args)
            .timed_output()
            .expect("cannot run prin")
    }

    /// A fresh scratch file path, one per call (the process id and a per-process count): deleted when the test passes,
    /// kept with its path printed when it fails.
    fn scratch(name: &str) -> Scratch {
        Scratch::new(&format!("qa_TASK-M0-18_rulings_{name}"))
    }

    fn s(path: &Path) -> &str {
        path.to_str().expect("a UTF-8 path")
    }

    /// `prin profile --scenario synthetic_frames --frames <frames> --json PATH`: its output and the path.
    fn run(frames: &str) -> (Output, Scratch) {
        let path = scratch("synthetic.jsonl");
        let out = prin(&[
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            frames,
            "--json",
            s(&path),
        ]);
        (out, path)
    }

    /// The header line of a synthetic run of `frames` frames, parsed.
    fn synthetic_header(frames: u32) -> Value {
        let (out, path) = run(&frames.to_string());
        assert!(
            out.status.success(),
            "prin profile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&path).expect("prin profile wrote no file");
        serde_json::from_str(text.lines().next().expect("an empty trace"))
            .expect("the header is not JSON")
    }

    fn validator(place: &str) -> jsonschema::Validator {
        let mut schema: Value =
            serde_json::from_str(SCHEMA_V1).expect("profile_v1.json is not JSON");
        schema["$ref"] = json!(format!("#/$defs/{place}"));
        jsonschema::validator_for(&schema).expect("profile_v1.json does not compile")
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The frame count

    /// The header line's `config.frames` is the frame count as a JSON number, an integer, never a string.
    fn check_frames_number(head: &Value, frames: u32) {
        let got = &head["header"]["config"]["frames"];
        assert!(
            got.is_u64(),
            "config.frames is {got}, not a JSON integer (R-327)"
        );
        assert_eq!(
            got.as_u64(),
            Some(u64::from(frames)),
            "config.frames is not the frame count"
        );
    }

    #[test]
    fn qa_r327_config_frames_is_a_json_number() {
        for frames in [1u32, 7] {
            check_frames_number(&synthetic_header(frames), frames);
        }
    }

    validation::negative_control!(
    qa_r327_config_frames_is_a_json_number,
    "a header whose frames is written as a string, as a u64 field would be, must fail the check",
    expected = "not a JSON integer",
    {
        let mut head = synthetic_header(7);
        head["header"]["config"]["frames"] = json!("7");
        check_frames_number(&head, 7);
    }
);

    /// `--frames <n>` is refused as a usage error, exit 2, and no trace is written.
    fn check_frames_refused(n: &str) {
        let (out, path) = run(n);
        assert_eq!(
            out.status.code(),
            Some(2),
            "--frames {n} was not refused as a usage error: {out:?}"
        );
        assert!(!path.exists(), "--frames {n} was refused but wrote a trace");
    }

    #[test]
    fn qa_r327_frames_past_u32_refused() {
        for n in [
            (u64::from(u32::MAX) + 1).to_string(),
            u64::MAX.to_string(),
            "-1".to_owned(),
        ] {
            check_frames_refused(&n);
        }
    }

    validation::negative_control!(
        qa_r327_frames_past_u32_refused,
        "a frame count inside u32 must fail the refusal check",
        expected = "was not refused as a usage error",
        check_frames_refused("2")
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The core counts

    /// A run's device has `cpu_cores_available`, the cores this process may use, and `cpu_cores_total`, the machine's
    /// count (at least the available ones) or null, both within u32, and no `cpu_cores`. macOS and Linux report the
    /// machine's count cheaply, so there it is a count.
    fn check_device(device: &Value) {
        assert!(
            device.get("cpu_cores").is_none(),
            "the device still has the cpu_cores key (R-329)"
        );
        let available = device["cpu_cores_available"]
            .as_u64()
            .unwrap_or_else(|| panic!("cpu_cores_available is not a count: {device}"));
        let expected = std::thread::available_parallelism().map_or(0, |n| n.get()) as u64;
        assert_eq!(
            available, expected,
            "cpu_cores_available is not the cores this process may use"
        );
        let total = device
            .get("cpu_cores_total")
            .unwrap_or_else(|| panic!("the device has no cpu_cores_total key: {device}"));
        match total.as_u64() {
            Some(n) => assert!(
            n >= available && n >= 1 && n <= u64::from(u32::MAX),
            "cpu_cores_total is {n}: not a count of at least the {available} available, within u32"
        ),
            None => {
                assert!(
                    total.is_null(),
                    "cpu_cores_total is {total}: neither a count nor null"
                );
                if cfg!(any(target_os = "macos", target_os = "linux")) {
                    panic!("cpu_cores_total is null on a platform that reports it cheaply");
                }
            }
        }
    }

    #[test]
    fn qa_r329_run_writes_both_core_counts() {
        check_device(&synthetic_header(1)["header"]["device"]);
    }

    validation::negative_control!(
        qa_r329_run_writes_both_core_counts,
        "a device whose cpu_cores_total is below its available cores must fail the check",
        expected = "not a count of at least",
        {
            let mut device = synthetic_header(1)["header"]["device"].clone();
            // The available count stays this machine's, so the total is what trips.
            device["cpu_cores_total"] = json!(device["cpu_cores_available"].as_u64().unwrap() - 1);
            check_device(&device);
        }
    );

    /// A run of a different length writes the same device: macOS and Linux report the machine's count cheaply, so its
    /// total is a count there, never null.
    #[test]
    fn qa_r329_total_reported_on_macos_and_linux() {
        check_device(&synthetic_header(3)["header"]["device"]);
    }

    validation::negative_control!(
        qa_r329_total_reported_on_macos_and_linux,
        "a null cpu_cores_total on macOS or Linux must fail the check",
        expected = "null on a platform that reports it cheaply",
        {
            let mut device = synthetic_header(1)["header"]["device"].clone();
            device["cpu_cores_total"] = Value::Null;
            check_device(&device);
        }
    );

    /// A complete header-only trace, written by hand from telemetry §5, with `device` as given.
    fn header_line(device: Value) -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": device,
                "backend": { "api": "none", "driver": null },
                "precision": null,
                "fast_math": { "setting": "off", "compiled": null },
                "build": { "commit": "qa", "profile": "dev", "features": [] },
                "display": null,
                "config": { "scenario": "synthetic_frames", "frames": 0 }
            }
        })
    }

    fn device(available: Value, total: Value) -> Value {
        json!({
            "gpu": null, "cpu": "Test CPU", "cpu_cores_available": available, "cpu_cores_total": total,
            "gpu_cores": null, "memory": null
        })
    }

    fn file(line: &Value) -> String {
        format!(
            "{}\n{{\"leak_flags\":null,\"hot_paths\":null}}\n",
            serde_json::to_string(line).unwrap()
        )
    }

    /// Both the typed reader and `profile_v1.json` accept (`accepted`) or reject the header line.
    fn check_both(line: &Value, accepted: bool, what: &str) {
        let typed = profile::read(file(line).as_bytes());
        let schema = validator("header_line").is_valid(line);
        assert_eq!(
            typed.is_ok(),
            accepted,
            "the typed reader {} {what}: {:?}",
            if accepted { "rejects" } else { "accepts" },
            typed.err()
        );
        assert_eq!(
            schema,
            accepted,
            "profile_v1.json {} {what}",
            if accepted { "rejects" } else { "accepts" }
        );
    }

    /// The device line edited: `edit` applied to the device object of a valid header line.
    fn edited(edit: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Value {
        let mut line = header_line(device(json!(8), json!(8)));
        edit(line["header"]["device"].as_object_mut().unwrap());
        line
    }

    #[test]
    fn qa_r329_core_counts_in_range_accepted() {
        let max = json!(u32::MAX);
        for (available, total, what) in [
            (json!(8), json!(8), "both counts 8"),
            (json!(8), Value::Null, "a null cpu_cores_total"),
            (json!(1), json!(1), "both counts 1"),
            (max.clone(), max.clone(), "both counts at 2^32 - 1"),
            (json!(4), max, "cpu_cores_total at 2^32 - 1"),
        ] {
            check_both(&header_line(device(available, total)), true, what);
        }
    }

    validation::negative_control!(
        qa_r329_core_counts_in_range_accepted,
        "cpu_cores_total one past u32 must fail the accepted check",
        expected = "rejects",
        check_both(
            &header_line(device(json!(8), json!(u64::from(u32::MAX) + 1))),
            true,
            "cpu_cores_total at 2^32"
        )
    );

    #[test]
    fn qa_r329_not_v1_core_counts_rejected() {
        let past = json!(u64::from(u32::MAX) + 1);
        let cases: Vec<(Value, &str)> = vec![
            (
                header_line(device(json!(8), past.clone())),
                "cpu_cores_total at 2^32",
            ),
            (
                header_line(device(past, json!(8))),
                "cpu_cores_available at 2^32",
            ),
            (
                header_line(device(json!(8), json!(-1))),
                "a negative cpu_cores_total",
            ),
            (
                header_line(device(json!(8), json!(1.5))),
                "a fractional cpu_cores_total",
            ),
            (
                header_line(device(json!(8), json!("8"))),
                "cpu_cores_total as a string",
            ),
            (
                header_line(device(Value::Null, json!(8))),
                "a null cpu_cores_available",
            ),
            (
                edited(|d| {
                    d.remove("cpu_cores_total");
                }),
                "a device with no cpu_cores_total key",
            ),
            (
                edited(|d| {
                    d.remove("cpu_cores_available");
                }),
                "a device with no cpu_cores_available key",
            ),
            (
                edited(|d| {
                    d.insert("cpu_cores".to_owned(), json!(8));
                }),
                "a device with cpu_cores beside the two new keys",
            ),
            (
                edited(|d| {
                    d.remove("cpu_cores_available");
                    d.remove("cpu_cores_total");
                    d.insert("cpu_cores".to_owned(), json!(8));
                }),
                "a device with cpu_cores in place of the two new keys",
            ),
        ];
        for (line, what) in &cases {
            check_both(line, false, what);
        }
    }

    validation::negative_control!(
        qa_r329_not_v1_core_counts_rejected,
        "a valid device must fail the rejected check",
        expected = "accepts",
        check_both(
            &header_line(device(json!(8), json!(8))),
            false,
            "a valid device"
        )
    );

    /// The typed writer writes `cpu_cores_total` as given: a count as that number, `None` as a present `null`.
    fn check_written_total(line: &Value, want: &Value) {
        let trace = profile::read(file(line).as_bytes()).expect("the reader rejected the fixture");
        let mut out = Vec::new();
        profile::write(&trace, &mut out).expect("the writer refused the trace");
        let text = String::from_utf8(out).expect("the writer wrote no UTF-8");
        let head: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        let device = &head["header"]["device"];
        assert_eq!(
            device.get("cpu_cores_total"),
            Some(want),
            "the writer wrote cpu_cores_total as {:?}, not {want}",
            device.get("cpu_cores_total")
        );
        assert!(
            device.get("cpu_cores").is_none(),
            "the writer wrote cpu_cores"
        );
        assert!(
            validator("header_line").is_valid(&head),
            "the written header line is not schema v1"
        );
    }

    #[test]
    fn qa_r329_writer_writes_total_or_null() {
        check_written_total(&header_line(device(json!(8), json!(12))), &json!(12));
        check_written_total(&header_line(device(json!(8), Value::Null)), &Value::Null);
    }

    validation::negative_control!(
        qa_r329_writer_writes_total_or_null,
        "a null total expected where a count was written must fail the check",
        expected = "the writer wrote cpu_cores_total as",
        check_written_total(&header_line(device(json!(8), json!(12))), &Value::Null)
    );
}

mod fast_math {
    //! `prin profile`'s header records the compute shaders' fast-math setting as asked for (telemetry §5's `fast_math`
    //! row): off by default, and `compiled` present and null for a session that opens no GPU ("an absent value is null,
    //! never a missing key"). The synthetic scenario opens no GPU. Written from telemetry §5, not from the code's output.
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::negative_control;
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    /// The header line of `prin profile --scenario synthetic_frames --frames 2`'s file, as JSON.
    fn synthetic_header() -> Value {
        let path = Scratch::new("qa_TASK-M0-44_synthetic.jsonl");
        let out = Command::new(env!("CARGO_BIN_EXE_prin"))
            .args([
                "profile",
                "--scenario",
                "synthetic_frames",
                "--frames",
                "2",
                "--json",
            ])
            .arg(&*path)
            .timed_output()
            .expect("cannot run prin");
        assert!(
            out.status.success(),
            "prin profile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&path).expect("prin profile wrote no file");
        serde_json::from_str(text.lines().next().expect("an empty file"))
            .expect("the header line is not JSON")
    }

    /// The no-GPU header records the setting asked for, off, the default, and `compiled` present and null.
    fn check_no_gpu_fast_math(line: &Value) {
        assert_eq!(
            line["header"].get("fast_math"),
            Some(&json!({ "setting": "off", "compiled": null })),
            "the no-GPU header's fast_math is not the default setting with compiled null"
        );
    }

    #[test]
    fn qa_profile_no_gpu_fast_math_recorded() {
        check_no_gpu_fast_math(&synthetic_header());
    }

    negative_control!(
        qa_profile_no_gpu_fast_math_recorded,
        "the synthetic header with compiled filled as Metal's",
        expected = "the no-GPU header's fast_math is not the default setting with compiled null",
        {
            let mut line = synthetic_header();
            line["header"]["fast_math"]["compiled"] =
                json!({ "compute": "off", "vertex": "on", "fragment": "on" });
            check_no_gpu_fast_math(&line);
        }
    );
}

mod streamed_trace {
    //! `prin profile` streams its trace (telemetry §5: "`prin profile` streams its trace", "A session that ended before
    //! its summary line", "A line cut off at the end"):
    //!
    //! - a completed run's trace is a complete session: the header, the frames from 0, the summary line last, the same file
    //!   `profile::write` gives for what `read` returns (for 0, 1, 60, 61 and 125 frames);
    //! - a run killed mid-session left a trace that grew while it ran; the reader returns the header (the run's own config)
    //!   and the frames from 0 in order and reports "session incomplete", dropping a cut-off last line with its byte count;
    //! - a run whose trace cannot be written fails, and says which trace (telemetry §5: a writer "fails rather than write").
    //!
    //! The flush policy itself is tested on the engine's streaming writer, in `crates/engine/tests/qa_TASK-M0-47_stream.rs`.
    //! The memory bound (no growth with `--frames`) is not asserted here: it is checked at review, as the run's peak memory
    //! at two frame counts, one 100 times the other. Expected values are written from telemetry §5, not from the code's
    //! output.
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use engine::contract::profile::{self, Absent, FrameRecord, Session};
    use serde_json::{json, Value};
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    fn scratch(name: &str) -> Scratch {
        Scratch::new(&format!("qa_TASK-M0-47_{name}"))
    }

    fn s(path: &Path) -> &str {
        path.to_str().expect("a UTF-8 path")
    }

    /// `prin profile --scenario synthetic_frames --frames N --json PATH`.
    fn profile_command(frames: u32, path: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_prin"));
        command.args([
            "profile",
            "--scenario",
            "synthetic_frames",
            "--frames",
            &frames.to_string(),
            "--json",
            s(path),
        ]);
        command
    }

    /// The bytes of a completed `prin profile` run of `frames` frames.
    fn completed_run(frames: u32) -> Vec<u8> {
        let path = scratch("complete.jsonl");
        let out = profile_command(frames, &path)
            .timed_output()
            .expect("cannot run prin");
        assert!(
            out.status.success(),
            "prin profile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        fs::read(&*path).expect("the run left no trace")
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A completed run's trace is a complete session: the header line first, the frames from 0 in
    /// order, the summary line `{"leak_flags": null, "hot_paths": null}` last and newline-terminated, and the file is the
    /// one `profile::write` gives for what `read` returns.
    fn check_complete(bytes: &[u8], frames: u32) {
        let trace = profile::read(bytes).expect("the trace does not read");
        assert_eq!(
            trace.session,
            Session::Complete,
            "the completed run's trace is not complete ({frames} frames)"
        );
        assert_eq!(trace.dropped_bytes, 0);
        assert_eq!(trace.frames.len(), frames as usize);
        for (i, f) in trace.frames.iter().enumerate() {
            assert_eq!(f.frame, i as u64, "frame {i} is out of order");
        }
        let text = std::str::from_utf8(bytes).expect("the trace is not UTF-8");
        assert!(text.ends_with('\n'), "the summary line has no newline");
        let last: Value = serde_json::from_str(text.lines().last().expect("an empty trace"))
            .expect("the last line is not JSON");
        assert_eq!(last, json!({"leak_flags": null, "hot_paths": null}));
        let mut again = Vec::new();
        profile::write(&trace, &mut again).expect("write refuses the trace");
        assert_eq!(again, bytes, "the run's file is not the file write writes");
    }

    #[test]
    fn qa_profile_stream_completed_run_is_a_complete_session() {
        for frames in [0, 1, 60, 61, 125] {
            check_complete(&completed_run(frames), frames);
        }
    }

    validation::negative_control!(
        qa_profile_stream_completed_run_is_a_complete_session,
        "a trace with its summary line cut must fail the completeness check",
        expected = "is not complete",
        {
            let bytes = completed_run(61);
            let text = String::from_utf8(bytes).expect("UTF-8");
            let cut = text.trim_end_matches('\n');
            let without = &text[..cut.rfind('\n').expect("one line") + 1];
            check_complete(without.as_bytes(), 61)
        }
    );

    /// The file sizes a watcher saw while a run ran, and whether it saw a header line and a frame line.
    #[derive(Default)]
    struct Watched {
        sizes: Vec<u64>,
        two_lines: bool,
    }

    fn watch(path: std::path::PathBuf, running: Arc<AtomicBool>) -> thread::JoinHandle<Watched> {
        thread::spawn(move || {
            let mut seen = Watched::default();
            while running.load(Ordering::SeqCst) {
                if let Ok(bytes) = fs::read(&path) {
                    let size = bytes.len() as u64;
                    if seen.sizes.last() != Some(&size) {
                        seen.sizes.push(size);
                    }
                    seen.two_lines |= bytes.iter().filter(|b| **b == b'\n').count() >= 2;
                }
                thread::sleep(ms(3));
                // Stop reading whole files once enough is seen; the run's trace grows fast.
                if seen.two_lines && seen.sizes.len() >= 3 {
                    break;
                }
            }
            seen
        })
    }

    /// A run of a frame count it cannot finish, `prin profile --frames 4294967295`, stopped by the spawn helper once it
    /// has run for `after`; then what it left. The trace grew while the run ran; the reader returns the header (the run's
    /// own config) and the frames from 0 in order; the session is incomplete with "session incomplete"; and the bytes
    /// after the last newline are dropped and counted, unless they are one whole frame record still waiting for its
    /// newline (a complete JSON last line is read as any last line is).
    fn check_killed(run: impl Fn(&Path) -> Command) {
        for after in [ms(700), ms(1500), ms(3000)] {
            let path = scratch("killed.jsonl");
            let running = Arc::new(AtomicBool::new(true));
            let watcher = watch(path.to_path_buf(), Arc::clone(&running));
            let ran = run(&path).output_within(after);
            running.store(false, Ordering::SeqCst);
            let seen = watcher.join().expect("the watcher panicked");
            match ran {
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                other => panic!("the run was not stopped mid-session: {other:?}"),
            }
            if !seen.two_lines {
                continue;
            }
            let growth: Vec<&u64> = seen.sizes.iter().filter(|s| **s > 0).collect();
            assert!(
                growth.len() >= 2,
                "the trace did not grow while the run ran: sizes {:?}",
                seen.sizes
            );
            let bytes = fs::read(&*path).expect("the killed run left no trace");
            let tail = bytes.len() - bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            let trace =
                profile::read(bytes.as_slice()).expect("the reader rejects the killed run's trace");
            assert_eq!(trace.header.config["scenario"], json!("synthetic_frames"));
            assert_eq!(trace.header.config["frames"], json!(u32::MAX));
            assert!(!trace.frames.is_empty(), "the trace holds no frame record");
            for (i, f) in trace.frames.iter().enumerate() {
                assert_eq!(f.frame, i as u64, "frame {i} is out of order");
            }
            assert_eq!(
                trace.session,
                Session::Incomplete,
                "the session is not incomplete"
            );
            assert_eq!(trace.leak_flags(), Err(Absent::SessionIncomplete));
            assert_eq!(trace.hot_paths(), Err(Absent::SessionIncomplete));
            assert_eq!(Absent::SessionIncomplete.to_string(), "session incomplete");
            let tail_text = &bytes[bytes.len() - tail..];
            let tail_whole = tail > 0 && serde_json::from_slice::<FrameRecord>(tail_text).is_ok();
            let want = if tail_whole { 0 } else { tail as u64 };
            assert_eq!(
                trace.dropped_bytes, want,
                "the cut-off last line of {tail} bytes was not dropped and counted"
            );
            return;
        }
        panic!("the stopped run left no header line and frame line while it ran");
    }

    #[test]
    fn qa_profile_stream_killed_mid_session() {
        check_killed(|path| profile_command(u32::MAX, path));
    }

    validation::negative_control!(
        qa_profile_stream_killed_mid_session,
        "a run whose trace appears whole, in one step, must fail the growth check",
        expected = "did not grow while the run ran",
        check_killed(|path| {
            // The trace is written elsewhere, then moved into place whole, and the run waits to be stopped.
            let mut command = Command::new("sh");
            command.args([
            "-c",
            "\"$0\" profile --scenario synthetic_frames --frames 50 --json \"$1.tmp\" && mv \"$1.tmp\" \"$1\" \
             && sleep 30",
            env!("CARGO_BIN_EXE_prin"),
            s(path),
        ]);
            command
        })
    );

    /// A run whose trace cannot be written past its first bytes (the file-size limit at 0 bytes, its signal ignored, so
    /// each write fails with "file too large") fails, exits non-zero, and names the trace it could not write; with
    /// `limit_kib` large enough, the same run succeeds.
    fn check_unwritable(limit_kib: &str) {
        let path = scratch("unwritable.jsonl");
        let out = Command::new("sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f \"$1\" && exec \"$0\" profile --scenario synthetic_frames --frames 5 --json \"$2\"",
            env!("CARGO_BIN_EXE_prin"),
            limit_kib,
            s(&path),
        ])
        .timed_output()
        .expect("cannot run prin");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "unwritable: the run succeeded with a file-size limit of {limit_kib} blocks"
        );
        assert!(
            stderr.contains(s(&path)),
            "unwritable: the error does not name the trace {}: {stderr}",
            path.display()
        );
    }

    #[test]
    fn qa_profile_stream_unwritable_trace_fails_naming_it() {
        check_unwritable("0");
    }

    validation::negative_control!(
        qa_profile_stream_unwritable_trace_fails_naming_it,
        "a run with room to write must fail the unwritable check",
        expected = "unwritable: the run succeeded",
        check_unwritable("unlimited")
    );
}

mod cut_off_after_summary {
    //! `prin profile show` and `prin profile diff` on a complete trace whose cut-off last line follows its summary line
    //! (render_gui_spec § "Profiler", "A cut-off or incomplete trace"):
    //!
    //! - both commands always state that file's dropped bytes, and neither calls the session incomplete; the diff states
    //!   the bytes first, then compares the file as a complete trace, so nothing is compared silently; the bytes come
    //!   before a refusal for no frame records too. The notices: the diff's "<BASE|NEW>: <n> bytes of a cut-off line
    //!   after the summary line dropped", show's "prin profile show: the line after the summary line was cut off, and its
    //!   <n> bytes are not shown pretty". Neither prints a notice when no bytes were dropped.
    //! - a session that ended before its summary line, its last line cut off, still gets "session incomplete" and its
    //!   bytes, from both commands.
    //!
    //! Every fixture is built here from telemetry §5's keys.
    use std::path::Path;
    use std::process::{Command, Output};

    use engine::contract::profile;
    use serde_json::{json, Value};
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    fn prin(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_prin"))
            .args(args)
            .timed_output()
            .expect("cannot run prin")
    }

    fn s(path: &Path) -> &str {
        path.to_str().expect("a UTF-8 path")
    }

    /// A scratch file holding `bytes`: deleted when the test passes, kept with its path printed when it fails.
    fn write(name: &str, bytes: &[u8]) -> Scratch {
        let path = Scratch::new(&format!("qa_TASK-M0-51_{name}"));
        std::fs::write(&path, bytes).expect("cannot write a scratch file");
        path
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    // ----- the fixture (§5, key for key) -----

    fn header_line() -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": {
                    "gpu": "Test GPU", "cpu": "Test CPU", "cpu_cores_available": 8, "cpu_cores_total": 8,
                    "gpu_cores": 10,
                    "memory": { "unified": { "bytes": 17_179_869_184_u64 } }
                },
                "backend": { "api": "metal", "driver": "1.0" },
                "precision": { "f32": true, "f64": false, "f64_rate": null },
                "fast_math": { "setting": "off", "compiled": { "compute": "off", "vertex": "on", "fragment": "on" } },
                "build": { "commit": "qa", "profile": "release", "features": [] },
                "display": null,
                "config": { "scenario": "qa", "frames": 20 }
            }
        })
    }

    fn empty_sections() -> Value {
        json!({ "scopes": [], "gpu_passes": [], "allocations": [], "events": [] })
    }

    fn pool() -> Value {
        json!({ "bytes": 0, "by_kind": [] })
    }

    /// Frame `i`, its frame time `ms` and one CPU scope `work` taking `ms / 2`.
    fn frame(i: usize, ms: f64) -> Value {
        let mut integrate = empty_sections();
        integrate["scopes"] =
            json!([{ "name": "work", "start_ms": 0.0, "ms": ms / 2.0, "children": [] }]);
        json!({
            "frame": i, "frame_ms": ms,
            "quads_computed": 0, "quads_reused": 0, "samples": 0, "substeps_total": 0,
            "playhead_dt": 0.0, "camera_delta": 0.0, "tree_depth_max": 0, "leaf_count": 0,
            "dmin_nan_unset": 0, "dmin_negative_floored": 0,
            "stage_ms": { "integrate": ms / 2.0, "reduce": 1.0, "colour": 1.0, "upload": 0.5, "present": null },
            "stages": { "integrate": integrate, "reduce": empty_sections(), "colour": empty_sections(),
                        "upload": empty_sections(), "present": null },
            "live_memory": { "heap": pool(), "gpu": pool(), "tile_cache": pool() }
        })
    }

    /// The summary line, both summaries set.
    fn summary_line() -> String {
        json!({
            "leak_flags": [ { "growth_bytes_per_s": 1.5 } ],
            "hot_paths": [ { "scope": "integrate", "p95_ms": 6.0 } ]
        })
        .to_string()
    }

    /// The lines of a session's file, without newlines: the header line, then 20 frames whose times are `k` times
    /// 20..39 ms (none when `frames` is false), then the summary line when `summary` is true.
    fn lines(k: f64, frames: bool, summary: bool) -> Vec<String> {
        let mut out = vec![header_line().to_string()];
        if frames {
            out.extend((0..20).map(|i| frame(i, k * (20.0 + i as f64)).to_string()));
        }
        if summary {
            out.push(summary_line());
        }
        out
    }

    /// `lines` as a file, each ended by its newline, then `tail` with no newline after it.
    fn file(lines: &[String], tail: &str) -> Vec<u8> {
        let mut out: String = lines.iter().map(|l| format!("{l}\n")).collect();
        out.push_str(tail);
        let bytes = out.into_bytes();
        profile::read(&bytes[..]).unwrap_or_else(|e| panic!("a qa fixture is not schema v1: {e}"));
        bytes
    }

    /// Two cut-off pieces: a frame-record-shaped line and a summary-shaped line, each cut before its end.
    fn pieces() -> [String; 2] {
        let f = frame(0, 20.0).to_string();
        let sm = summary_line();
        [f[..97].to_owned(), sm[..sm.len() - 3].to_owned()]
    }

    // ----- `prin profile show` -----

    fn show(path: &Path, pretty: bool) -> Output {
        let mut args = vec!["profile", "show", s(path)];
        if pretty {
            args.push("--pretty");
        }
        prin(&args)
    }

    fn show_complete_notice(n: usize) -> String {
        format!("prin profile show: the line after the summary line was cut off, and its {n} bytes are not shown pretty")
    }

    fn show_incomplete_notice(n: usize) -> String {
        format!("prin profile show: session incomplete; the last line was cut off, and its {n} bytes are not shown pretty")
    }

    /// The JSON values `printed` holds, one after another.
    fn values(printed: &str) -> Vec<Value> {
        serde_json::Deserializer::from_str(printed)
            .into_iter::<Value>()
            .map(|v| {
                v.unwrap_or_else(|e| panic!("show --pretty printed text that is not JSON: {e}"))
            })
            .collect()
    }

    /// `show` on the lines `kept` followed by `tail`: exit 0; plain prints the file unchanged; `--pretty` prints the kept
    /// lines' values, header, frames and (when kept) summary line, in order; the notice on stderr is `notice`, and says
    /// "session incomplete" only when `incomplete`.
    fn check_show(
        run: impl Fn(&Path, bool) -> Output,
        kept: &[String],
        tail: &str,
        notice: Option<&str>,
        incomplete: bool,
        what: &str,
    ) {
        let bytes = file(kept, tail);
        let path = write("show.jsonl", &bytes);
        for pretty in [false, true] {
            let mode = if pretty { "--pretty" } else { "plain" };
            let out = run(&path, pretty);
            let stderr = text(&out.stderr);
            assert_eq!(
                out.status.code(),
                Some(0),
                "show ({mode}) on {what} fails: {stderr}"
            );
            if pretty {
                let want: Vec<Value> = kept
                    .iter()
                    .map(|l| serde_json::from_str(l).unwrap())
                    .collect();
                assert!(
                values(&text(&out.stdout)) == want,
                "show --pretty on {what} does not print the header, frames and summary line kept"
            );
            } else {
                assert!(
                    out.stdout == bytes,
                    "show (plain) on {what} does not print the file unchanged"
                );
            }
            assert_eq!(
                stderr.contains("session incomplete"),
                incomplete,
                "show ({mode}) on {what}: \"session incomplete\" is wrongly {}: {stderr}",
                if incomplete { "absent" } else { "present" }
            );
            match notice {
                Some(n) => assert!(
                    stderr.lines().any(|l| l == n),
                    "show ({mode}) on {what} does not print the notice {n:?}: {stderr}"
                ),
                None => assert!(
                    !stderr.contains("bytes") && !stderr.contains("cut off"),
                    "show ({mode}) on {what} prints a notice for no dropped bytes: {stderr}"
                ),
            }
        }
    }

    fn check_show_cases(run: impl Fn(&Path, bool) -> Output + Copy) {
        for piece in pieces() {
            // A complete session, its cut-off last line after the summary line: the bytes, not "session incomplete".
            check_show(
                run,
                &lines(1.0, true, true),
                &piece,
                Some(&show_complete_notice(piece.len())),
                false,
                &format!("a complete trace and a {}-byte cut-off line", piece.len()),
            );
            // The same with no frame record.
            check_show(
                run,
                &lines(1.0, false, true),
                &piece,
                Some(&show_complete_notice(piece.len())),
                false,
                &format!(
                    "a header line, summary line and a {}-byte cut-off line",
                    piece.len()
                ),
            );
        }
        // A session cut off before its summary line: unchanged, "session incomplete" and the bytes.
        let piece = &pieces()[0];
        check_show(
            run,
            &lines(1.0, true, false),
            piece,
            Some(&show_incomplete_notice(piece.len())),
            true,
            "a trace cut off before its summary line",
        );
        // A complete trace that dropped nothing: no notice.
        check_show(
            run,
            &lines(1.0, true, true),
            "",
            None,
            false,
            "a complete trace",
        );
    }

    #[test]
    fn qa_m051_show_states_bytes_dropped_after_the_summary_line() {
        check_show_cases(show);
    }

    validation::negative_control!(
    qa_m051_show_states_bytes_dropped_after_the_summary_line,
    "show with TASK-M0-18's notice, \"session incomplete\" whenever bytes were dropped, must fail",
    expected = "\"session incomplete\" is wrongly present",
    {
        fn show_keyed_on_dropped_bytes(path: &Path, pretty: bool) -> Output {
            let mut out = show(path, pretty);
            let trace = profile::read(&std::fs::read(path).unwrap()[..]).unwrap();
            if trace.dropped_bytes > 0 {
                out.stderr = format!("{}\n", show_incomplete_notice(trace.dropped_bytes as usize))
                    .into_bytes();
            }
            out
        }
        check_show_cases(show_keyed_on_dropped_bytes)
    }
);

    validation::negative_control!(
        qa_m051_show_states_bytes_dropped_after_the_summary_line_silent,
        "show printing no notice for the complete trace with dropped bytes must fail",
        expected = "does not print the notice",
        {
            fn show_silent_when_complete(path: &Path, pretty: bool) -> Output {
                let mut out = show(path, pretty);
                let trace = profile::read(&std::fs::read(path).unwrap()[..]).unwrap();
                if trace.session == profile::Session::Complete {
                    out.stderr.clear();
                }
                out
            }
            check_show_cases(show_silent_when_complete)
        }
    );

    // ----- `prin profile diff` -----

    fn diff(base: &Path, new: &Path, threshold: &str) -> Output {
        prin(&["profile", "diff", s(base), s(new), "--threshold", threshold])
    }

    fn diff_complete_notice(name: &str, n: usize) -> String {
        format!("{name}: {n} bytes of a cut-off line after the summary line dropped")
    }

    /// `run` on BASE and NEW, each the lines given then a cut-off tail ("" for none), against the same files uncut: the
    /// cut run's stdout is the notice line for each cut file, in either order, followed by the uncut run's stdout, its stderr
    /// and exit code the uncut run's, and "session incomplete" is printed nowhere.
    fn check_diff_compares(
        run: impl Fn(&Path, &Path, &str) -> Output,
        (base, base_tail): (&[String], &str),
        (new, new_tail): (&[String], &str),
        threshold: &str,
        want_exit: i32,
        what: &str,
    ) {
        let (b, n) = (
            write("base.jsonl", &file(base, base_tail)),
            write("new.jsonl", &file(new, new_tail)),
        );
        let (ub, un) = (
            write("base-uncut.jsonl", &file(base, "")),
            write("new-uncut.jsonl", &file(new, "")),
        );
        let got = run(&b, &n, threshold);
        let want = run(&ub, &un, threshold);
        let stdout = text(&got.stdout);
        assert_eq!(
            want.status.code(),
            Some(want_exit),
            "{what}: the uncut files give exit {:?} at --threshold {threshold}, not {want_exit}",
            want.status.code()
        );
        assert!(
            !stdout.contains("session incomplete")
                && !text(&got.stderr).contains("session incomplete"),
            "{what}: the diff calls a complete trace \"session incomplete\": {stdout}"
        );
        let mut notices: Vec<String> = [("BASE", base_tail), ("NEW", new_tail)]
            .iter()
            .filter(|(_, tail)| !tail.is_empty())
            .map(|(name, tail)| diff_complete_notice(name, tail.len()))
            .collect();
        notices.sort();
        let comparison = text(&want.stdout);
        let mut first: Vec<String> = stdout
            .strip_suffix(comparison.as_str())
            .map(|head| head.lines().map(str::to_owned).collect())
            .unwrap_or_default();
        first.sort();
        assert!(
        stdout.ends_with(comparison.as_str()) && first == notices,
        "{what}: the diff does not state the bytes dropped after the summary line first, then compare as for the uncut files, at --threshold {threshold}: {stdout}"
    );
        assert_eq!(
            got.stderr, want.stderr,
            "{what}: stderr differs from the uncut files' at --threshold {threshold}"
        );
        assert_eq!(
            got.status.code(),
            want.status.code(),
            "{what}: the exit code differs from the uncut files' at --threshold {threshold}"
        );
    }

    fn check_diff_cases(run: impl Fn(&Path, &Path, &str) -> Output + Copy) {
        let base = lines(1.0, true, true);
        let raised = lines(1.06, true, true);
        for piece in pieces() {
            for (threshold, exit) in [("5%", 1), ("10%", 0)] {
                check_diff_compares(
                    run,
                    (&base, ""),
                    (&raised, &piece),
                    threshold,
                    exit,
                    "a cut-off NEW",
                );
                check_diff_compares(
                    run,
                    (&base, &piece),
                    (&raised, ""),
                    threshold,
                    exit,
                    "a cut-off BASE",
                );
                check_diff_compares(
                    run,
                    (&base, &piece),
                    (&raised, &piece),
                    threshold,
                    exit,
                    "both cut off",
                );
            }
        }
        // No cut-off line: no notice, the comparison alone.
        check_diff_compares(
            run,
            (&base, ""),
            (&raised, ""),
            "5%",
            1,
            "two complete traces",
        );
    }

    #[test]
    fn qa_m051_diff_states_bytes_then_compares() {
        check_diff_cases(diff);
    }

    validation::negative_control!(
        qa_m051_diff_states_bytes_then_compares,
        "a diff with TASK-M0-18's notices, none for a complete session, must fail",
        expected = "does not state the bytes dropped after the summary line first",
        {
            fn diff_keyed_on_incomplete(base: &Path, new: &Path, threshold: &str) -> Output {
                let mut out = diff(base, new, threshold);
                out.stdout = text(&out.stdout)
                    .split_inclusive('\n')
                    .filter(|l| !l.contains("after the summary line dropped"))
                    .collect::<String>()
                    .into_bytes();
                out
            }
            check_diff_cases(diff_keyed_on_incomplete)
        }
    );

    validation::negative_control!(
        qa_m051_diff_states_bytes_then_compares_after,
        "a diff stating the bytes after the comparison must fail",
        expected = "does not state the bytes dropped after the summary line first",
        {
            fn diff_notice_last(base: &Path, new: &Path, threshold: &str) -> Output {
                let mut out = diff(base, new, threshold);
                let (notice, rest): (Vec<&str>, Vec<&str>) = std::str::from_utf8(&out.stdout)
                    .unwrap()
                    .split_inclusive('\n')
                    .partition(|l| l.contains("after the summary line dropped"));
                out.stdout = (rest.concat() + &notice.concat()).into_bytes();
                out
            }
            check_diff_cases(diff_notice_last)
        }
    );

    /// `run` with `name` (BASE or NEW) a file with no frame records, `tail` after its last line, and the other a complete
    /// trace: exit 2; the output says it has no frame records, after `notice` when one is given; "session incomplete"
    /// only when `incomplete`.
    fn check_no_frames(
        run: impl Fn(&Path, &Path, &str) -> Output,
        name: &str,
        kept: &[String],
        tail: &str,
        notice: &str,
        incomplete: bool,
    ) {
        let empty = write("empty.jsonl", &file(kept, tail));
        let full = write("full.jsonl", &file(&lines(1.0, true, true), ""));
        let out = if name == "NEW" {
            run(&full, &empty, "5%")
        } else {
            run(&empty, &full, "5%")
        };
        let all = text(&out.stdout) + &text(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(2),
            "a {name} with no frame records gives exit {:?}: {all}",
            out.status.code()
        );
        let refusal = all
            .find("no frame records")
            .unwrap_or_else(|| panic!("the diff does not say {name} has no frame records: {all}"));
        let at = all.find(notice).unwrap_or_else(|| {
        panic!("a {name} with no frame records: the diff does not print {notice:?} before its refusal: {all}")
    });
        assert!(
            at < refusal,
            "a {name} with no frame records: {notice:?} comes after the refusal: {all}"
        );
        assert_eq!(
            all.contains("session incomplete"),
            incomplete,
            "a {name} with no frame records: \"session incomplete\" is wrongly {}: {all}",
            if incomplete { "absent" } else { "present" }
        );
    }

    fn check_no_frames_cases(run: impl Fn(&Path, &Path, &str) -> Output + Copy) {
        for name in ["BASE", "NEW"] {
            for piece in pieces() {
                check_no_frames(
                    run,
                    name,
                    &lines(1.0, false, true),
                    &piece,
                    &diff_complete_notice(name, piece.len()),
                    false,
                );
            }
            // A header line alone, then a cut-off line: incomplete, unchanged.
            let piece = &pieces()[0];
            check_no_frames(
                run,
                name,
                &lines(1.0, false, false),
                piece,
                &format!("{name}: session incomplete; {} bytes", piece.len()),
                true,
            );
        }
    }

    #[test]
    fn qa_m051_diff_states_bytes_before_a_no_frames_refusal() {
        check_no_frames_cases(diff);
    }

    validation::negative_control!(
        qa_m051_diff_states_bytes_before_a_no_frames_refusal,
        "a refusal with no notice for a complete session with dropped bytes must fail",
        expected = "before its refusal",
        {
            fn refusal_keyed_on_incomplete(base: &Path, new: &Path, threshold: &str) -> Output {
                let mut out = diff(base, new, threshold);
                let strip = |b: &[u8]| -> Vec<u8> {
                    text(b)
                        .split_inclusive('\n')
                        .filter(|l| !l.contains("after the summary line dropped"))
                        .collect::<String>()
                        .into_bytes()
                };
                out.stdout = strip(&out.stdout);
                out.stderr = strip(&out.stderr);
                out
            }
            check_no_frames_cases(refusal_keyed_on_incomplete)
        }
    );

    /// A session cut off before its summary line still gets "session incomplete" and its bytes, and is compared.
    fn check_incomplete_still_said(run: impl Fn(&Path, &Path, &str) -> Output) {
        let piece = &pieces()[0];
        let base = write("base.jsonl", &file(&lines(1.0, true, true), ""));
        let new = write("new.jsonl", &file(&lines(1.06, true, false), piece));
        let out = run(&base, &new, "5%");
        let stdout = text(&out.stdout);
        let notice = format!(
            "NEW: session incomplete; {} bytes of a cut-off last line dropped\n",
            piece.len()
        );
        assert!(
            stdout.starts_with(&notice) && !stdout.contains("after the summary line"),
            "a NEW cut off before its summary line does not get {notice:?} first: {stdout}"
        );
        assert_eq!(
            out.status.code(),
            Some(1),
            "a NEW cut off before its summary line, raised 6%, is not compared: {stdout}"
        );
    }

    #[test]
    fn qa_m051_diff_incomplete_session_still_says_so() {
        check_incomplete_still_said(diff);
    }

    validation::negative_control!(
        qa_m051_diff_incomplete_session_still_says_so,
        "a diff giving an incomplete session the complete one's notice must fail",
        expected = "does not get",
        {
            fn incomplete_as_complete(base: &Path, new: &Path, threshold: &str) -> Output {
                let mut out = diff(base, new, threshold);
                out.stdout = text(&out.stdout)
                    .replacen("NEW: session incomplete; ", "NEW: ", 1)
                    .replacen(
                        "cut-off last line dropped",
                        "cut-off line after the summary line dropped",
                        1,
                    )
                    .into_bytes();
                out
            }
            check_incomplete_still_said(incomplete_as_complete)
        }
    );
}
