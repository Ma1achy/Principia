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
