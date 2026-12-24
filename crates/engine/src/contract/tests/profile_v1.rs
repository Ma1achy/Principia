//! Profiler schema v1 (R-56; dd_telemetry_and_tiers §5, "Profiler schema v1: the keys and the nesting"): a written
//! trace validates against the checked-in JSON Schema, has exactly the five stages at the top and every scope beneath
//! one of them (REQ-TOOL-005), and parses as telemetry §2's frame record with the nested sections beneath
//! (REQ-TOOL-008). The file is JSON Lines (R-286): the header line, one frame record per line, then the summary line,
//! each line validated against the schema's definition for its place. A session that ended before its summary line
//! reads, its summaries absent with "session incomplete" (R-298); a last line cut off before its newline is dropped,
//! and the bytes dropped are stated (R-299); after the summary line, the session is complete, with its bytes dropped
//! (R-356, R-358). Each test registers the control that must make it
//! fail (R-176). Its helpers' numbers (the traces' timings, counts and display) are test inputs, not register constants
//! (REQ-SYS-082).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::io;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::contract::profile::{
    read, write, Absent, Allocation, Api, Backend, Build, CompiledModes, Device, Display, Event,
    FastMath, FastMathRecord, FrameRecord, GpuPass, LiveKind, LiveMemory, Memory, Pool, PoolLive,
    Precision, SchemaId, Scope, Session, SessionHeader, Stage, StageMode, StageMs, StageSections,
    Stages, Trace, SCHEMA_V1,
};

/// The five stages' keys, in telemetry §2's order.
const FIVE: [&str; 5] = ["integrate", "reduce", "colour", "upload", "present"];

/// A frame record's keys: telemetry §2's, with R-288's two counters, then `stages` and `live_memory`.
const FRAME_KEYS: [&str; 15] = [
    "frame",
    "frame_ms",
    "quads_computed",
    "quads_reused",
    "samples",
    "substeps_total",
    "playhead_dt",
    "camera_delta",
    "tree_depth_max",
    "leaf_count",
    "dmin_nan_unset",
    "dmin_negative_floored",
    "stage_ms",
    "stages",
    "live_memory",
];

/// Telemetry §2's per-session fields.
const SESSION_KEYS: [&str; 5] = ["device", "backend", "precision", "build", "display"];

/// A stage's nested sections.
const SECTIONS: [&str; 4] = ["scopes", "gpu_passes", "allocations", "events"];

fn scope(name: &str, start_ms: f64, ms: f64, children: Vec<Scope>) -> Scope {
    Scope {
        name: name.to_owned(),
        start_ms,
        ms,
        children,
    }
}

/// A stage holding one scope named `category` inside `outer`, a GPU pass, an allocation and an event.
fn sections(outer: &str, category: &str, start_ms: f64) -> StageSections {
    StageSections {
        scopes: vec![scope(
            outer,
            start_ms,
            1.0,
            vec![scope(category, start_ms + 0.25, 0.5, vec![])],
        )],
        gpu_passes: vec![GpuPass {
            name: format!("{outer} pass"),
            start_ms,
            ms: 0.75,
        }],
        allocations: vec![Allocation {
            kind: format!("{outer} buffer"),
            pool: Pool::Gpu,
            count: 2,
            bytes: 4096,
        }],
        events: vec![Event {
            name: format!("{outer} done"),
            at_ms: start_ms + 1.0,
            detail: None,
        }],
    }
}

fn header(display: Option<Display>) -> SessionHeader {
    let mut config = serde_json::Map::new();
    config.insert("n".to_owned(), json!(64));
    SessionHeader {
        device: Device {
            gpu: Some("Apple M3".to_owned()),
            cpu: "Apple M3".to_owned(),
            cpu_cores_available: 8,
            cpu_cores_total: Some(8),
            gpu_cores: Some(10),
            memory: Some(Memory::Unified { bytes: 18 << 30 }),
        },
        backend: Backend {
            api: Api::Metal,
            driver: Some("metal 3".to_owned()),
        },
        precision: Some(Precision {
            f32: true,
            f64: false,
            f64_rate: None,
        }),
        fast_math: FastMathRecord {
            setting: FastMath::Off,
            compiled: Some(CompiledModes {
                compute: StageMode::Off,
                vertex: StageMode::On,
                fragment: StageMode::On,
            }),
            driver_unverified: false,
        },
        build: Build {
            commit: "f8a7f8c".to_owned(),
            profile: "release".to_owned(),
            features: vec!["controls".to_owned()],
        },
        display,
        config,
    }
}

fn frame(index: u64, camera_delta: f64, present: bool) -> FrameRecord {
    FrameRecord {
        frame: index,
        frame_ms: 12.5,
        quads_computed: 16,
        quads_reused: 48,
        samples: 16 * 64 * 64 * 5,
        substeps_total: 1_234_567,
        substep_histogram: None,
        playhead_dt: -0.5,
        camera_delta,
        tree_depth_max: 7,
        leaf_count: 64,
        dmin_nan_unset: 2,
        dmin_negative_floored: 1,
        stage_ms: StageMs {
            integrate: 6.0,
            reduce: 2.0,
            colour: 1.5,
            upload: 1.0,
            present: present.then_some(2.0),
        },
        stages: Stages {
            integrate: sections("dispatch", "IC decode", 0.0),
            reduce: sections("reduction", "quadtree", 6.0),
            colour: sections("colour", "stain + style", 8.0),
            upload: sections("upload", "readback", 9.5),
            present: present.then(|| sections("present", "egui", 10.5)),
        },
        live_memory: LiveMemory {
            heap: PoolLive {
                bytes: 3 << 20,
                by_kind: vec![LiveKind {
                    kind: "quad".to_owned(),
                    count: 64,
                    bytes: 3 << 20,
                }],
            },
            gpu: PoolLive {
                bytes: 5 * 4096,
                by_kind: vec![LiveKind {
                    kind: "dispatch buffer".to_owned(),
                    count: 5,
                    bytes: 5 * 4096,
                }],
            },
            quad_cache: PoolLive {
                bytes: 0,
                by_kind: vec![],
            },
        },
    }
}

/// An interactive session: two frames, with a present stage.
fn interactive() -> Trace {
    Trace {
        schema: SchemaId::V1,
        header: header(Some(Display {
            width_px: 3024,
            height_px: 1964,
            refresh_hz: 120.0,
            dpi_scale: 2.0,
        })),
        frames: vec![frame(0, 0.0, true), frame(1, 0.125, true)],
        leak_flags: None,
        hot_paths: None,
        session: Session::Complete,
        dropped_bytes: 0,
    }
}

/// A batch render: no display, `camera_delta = 0` and no present stage (telemetry §5.5).
fn batch() -> Trace {
    Trace {
        schema: SchemaId::V1,
        header: header(None),
        frames: vec![frame(0, 0.0, false)],
        leak_flags: None,
        hot_paths: None,
        session: Session::Complete,
        dropped_bytes: 0,
    }
}

fn bytes(trace: &Trace) -> Vec<u8> {
    let mut out = Vec::new();
    write(trace, &mut out).expect("the writer failed");
    out
}

/// The file's lines, each parsed as plain JSON.
fn lines(text: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(text).expect("the file is not UTF-8");
    text.lines()
        .enumerate()
        .map(|(i, line)| {
            serde_json::from_str(line).unwrap_or_else(|e| panic!("line {} is not JSON: {e}", i + 1))
        })
        .collect()
}

/// The trace as the writer writes it, its lines gathered into one object for the checks to walk: the header line's
/// keys, `frames` (the frame lines) and the summary line's keys. [`file_of`] undoes it.
fn written(trace: &Trace) -> Value {
    let mut lines = lines(&bytes(trace));
    assert!(
        lines.len() >= 2,
        "the file has no header line or no summary line"
    );
    let summary = lines.pop().expect("no summary line");
    let mut doc = lines.remove(0);
    let object = doc
        .as_object_mut()
        .expect("the header line is not an object");
    object.insert("frames".to_owned(), Value::Array(lines));
    for (key, value) in summary
        .as_object()
        .expect("the summary line is not an object")
    {
        object.insert(key.clone(), value.clone());
    }
    doc
}

/// `doc`'s lines, in their places: `frames` becomes the frame lines, `leak_flags` and `hot_paths` the summary line,
/// and every other key stays on the header line.
fn lines_of(doc: &Value) -> Vec<Value> {
    let mut head = doc.as_object().expect("the file is not an object").clone();
    let frames = match head.remove("frames") {
        Some(Value::Array(frames)) => frames,
        _ => Vec::new(),
    };
    let mut summary = serde_json::Map::new();
    for key in ["leak_flags", "hot_paths"] {
        if let Some(value) = head.remove(key) {
            summary.insert(key.to_owned(), value);
        }
    }
    let mut lines = vec![Value::Object(head)];
    lines.extend(frames);
    lines.push(Value::Object(summary));
    lines
}

/// `lines` as a JSON Lines file, each compact and ended by a newline.
fn file_from(lines: &[Value]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        serde_json::to_writer(&mut out, line).expect("not serialisable");
        out.push(b'\n');
    }
    out
}

/// `doc` as the JSON Lines file it gathers.
fn file_of(doc: &Value) -> Vec<u8> {
    file_from(&lines_of(doc))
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

/// The schema's errors for a file's lines, each line against the definition for its place (telemetry §5): the first
/// against `header_line`, the last against `summary_line`, and each between against `frame`.
fn line_errors(lines: &[Value]) -> Vec<String> {
    let (header, frame, summary) = (
        validator_for("header_line"),
        validator_for("frame"),
        validator_for("summary_line"),
    );
    let last = lines.len().saturating_sub(1);
    let mut errors = Vec::new();
    if lines.len() < 2 {
        errors.push(format!(
            "{} lines: no header line or no summary line",
            lines.len()
        ));
    }
    for (i, line) in lines.iter().enumerate() {
        let (validator, place) = match i {
            0 => (&header, "header_line"),
            i if i == last => (&summary, "summary_line"),
            _ => (&frame, "frame"),
        };
        errors.extend(
            validator
                .iter_errors(line)
                .map(|e| format!("line {} ({place}): {e}", i + 1)),
        );
    }
    errors
}

/// Whether the schema accepts every line of the file `doc` gathers.
fn schema_accepts(doc: &Value) -> bool {
    line_errors(&lines_of(doc)).is_empty()
}

fn frames_mut(doc: &mut Value) -> &mut Vec<Value> {
    doc["frames"].as_array_mut().expect("no frames array")
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .map(|o| o.keys().map(String::as_str).collect())
        .unwrap_or_default()
}

// ----- the checks -----

fn check_validates(doc: &Value) {
    let errors = line_errors(&lines_of(doc));
    assert!(
        errors.is_empty(),
        "the trace does not validate against profile_v1.json: {errors:?}"
    );
}

fn check_five_at_the_top(doc: &Value) {
    let frames = doc["frames"].as_array().expect("no frames array");
    assert!(!frames.is_empty(), "the trace has no frame record");
    for (i, frame) in frames.iter().enumerate() {
        for key in ["stage_ms", "stages"] {
            assert_eq!(
                keys(&frame[key]),
                BTreeSet::from(FIVE),
                "frame {i}'s {key} is not exactly the five stages"
            );
        }
        assert_eq!(
            keys(frame),
            BTreeSet::from(FRAME_KEYS),
            "frame {i}'s top level is not telemetry §2's record and the five stages"
        );
    }
}

/// Every array of scopes (`scopes`, or a scope's `children`) lies beneath one of the five stages.
fn check_every_scope_under_a_stage(doc: &Value) {
    fn walk(value: &Value, path: &mut Vec<String>, scopes: &mut usize) {
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    if key == "scopes" || key == "children" {
                        let under_a_stage = path.len() >= 4
                            && path[0] == "frames"
                            && path[2] == "stages"
                            && FIVE.contains(&path[3].as_str());
                        assert!(
                            under_a_stage,
                            "a scope at /{}/{key} has no stage as its ancestor",
                            path.join("/")
                        );
                        *scopes += child.as_array().map_or(0, Vec::len);
                    }
                    path.push(key.clone());
                    walk(child, path, scopes);
                    path.pop();
                }
            }
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    path.push(i.to_string());
                    walk(item, path, scopes);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    let mut scopes = 0;
    walk(doc, &mut Vec::new(), &mut scopes);
    assert!(scopes > 0, "the trace has no scope to check");
}

fn check_rejected(doc: &Value, what: &str) {
    assert!(
        !schema_accepts(doc),
        "{what} was accepted by profile_v1.json"
    );
    let text = file_of(doc);
    assert!(
        read(text.as_slice()).is_err(),
        "{what} was accepted by the reader"
    );
}

fn check_accepted(doc: &Value, what: &str) {
    let errors = line_errors(&lines_of(doc));
    assert!(
        errors.is_empty(),
        "{what} was rejected by profile_v1.json: {errors:?}"
    );
    let text = file_of(doc);
    if let Err(e) = read(text.as_slice()) {
        panic!("{what} was rejected by the reader: {e}");
    }
}

/// Telemetry §2's frame record, and nothing more: a v1 frame record is a superset of it.
#[derive(Deserialize)]
#[allow(dead_code)] // The fields are read by parsing; that the parse succeeds is the check.
struct TelemetryFrameRecord {
    frame_ms: f64,
    quads_computed: u64,
    quads_reused: u64,
    samples: u64,
    substeps_total: u64,
    playhead_dt: f64,
    camera_delta: f64,
    tree_depth_max: u32,
    leaf_count: u64,
    dmin_nan_unset: u32,
    dmin_negative_floored: u32,
    stage_ms: TelemetryStageMs,
}

/// §2's `stage_ms`: the five stages.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // As above.
struct TelemetryStageMs {
    integrate: f64,
    reduce: f64,
    colour: f64,
    upload: f64,
    present: Option<f64>,
}

fn check_parses_as_telemetry(doc: &Value) {
    for key in SESSION_KEYS {
        assert!(
            doc["header"].get(key).is_some(),
            "the header lacks telemetry §2's session field {key}"
        );
    }
    let frames = doc["frames"].as_array().expect("no frames array");
    assert!(!frames.is_empty(), "the dump has no frame record");
    for (i, frame) in frames.iter().enumerate() {
        if let Err(e) = serde_json::from_value::<TelemetryFrameRecord>(frame.clone()) {
            panic!("frame {i} does not parse as telemetry §2's frame record: {e}");
        }
        assert_eq!(
            keys(&frame["stage_ms"]),
            BTreeSet::from(FIVE),
            "frame {i}'s stage_ms is not telemetry §2's five stages"
        );
    }
}

fn check_nested_sections(doc: &Value) {
    let mut found = [0usize; 4];
    for (i, frame) in doc["frames"]
        .as_array()
        .expect("no frames array")
        .iter()
        .enumerate()
    {
        for stage in FIVE {
            let sections = &frame["stages"][stage];
            if sections.is_null() && stage == "present" {
                continue; // A batch render has no present stage (telemetry §5.5).
            }
            for (n, section) in SECTIONS.iter().enumerate() {
                let entries = sections.get(section).and_then(Value::as_array);
                let Some(entries) = entries else {
                    panic!("stage {stage} of frame {i} lacks the nested section {section}");
                };
                found[n] += entries.len();
            }
        }
    }
    for (n, section) in SECTIONS.iter().enumerate() {
        assert!(found[n] > 0, "the dump contains no {section}");
    }
}

fn check_reads_back(trace: &Trace, written: &[u8]) {
    let back = read(written).expect("the reader rejected a written trace");
    assert!(
        &back == trace,
        "the file does not read back as the trace written"
    );
}

// ----- the control inputs -----

/// The interactive trace, as written, with `edit` applied to its first frame.
fn edited_frame(edit: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Value {
    let mut doc = written(&interactive());
    edit(frames_mut(&mut doc)[0].as_object_mut().expect("frame"));
    doc
}

fn quadtree_scope() -> Value {
    json!({"name": "quadtree", "start_ms": 0.0, "ms": 1.0, "children": []})
}

// ----- the substep histogram -----

/// The interactive trace with its first frame's `substep_histogram` set to `value`.
fn with_histogram(value: Value) -> Value {
    edited_frame(|f| {
        f.insert("substep_histogram".to_owned(), value);
    })
}

/// The schema and the reader take a frame with 17 counts and one with no key, which reads as not recorded and is
/// written back with no key; both refuse `null`, 16 or 18 counts and a count past a u32.
fn check_histogram_key(edit: impl Fn(Value) -> Value) {
    let bins: Vec<u32> = (0..17).collect();
    let doc = edit(json!(bins));
    check_accepted(&doc, "a histogram of 17 counts");
    let trace = read(file_of(&doc).as_slice()).expect("the trace reads");
    assert_eq!(
        trace.frames[0].substep_histogram.map(|b| b.to_vec()),
        Some(bins),
        "the histogram is not the one written"
    );
    assert_eq!(written(&trace), doc, "the histogram is not written back");
    let without = written(&interactive());
    check_accepted(&without, "a frame without a histogram");
    assert!(
        without["frames"][0].get("substep_histogram").is_none(),
        "a histogram not recorded is written"
    );
    for (value, what) in [
        (Value::Null, "a null histogram"),
        (json!(vec![0; 16]), "a histogram of 16 counts"),
        (json!(vec![0; 18]), "a histogram of 18 counts"),
        (json!(vec![1u64 << 32; 17]), "a histogram past a u32"),
    ] {
        check_rejected(&edit(value), what);
    }
}

#[test]
fn profile_v1_substep_histogram_key() {
    check_histogram_key(with_histogram);
}

validation::negative_control!(
    profile_v1_substep_histogram_key,
    "a null read as a frame without the key must fail",
    expected = "a null histogram was accepted by profile_v1.json",
    check_histogram_key(|value| if value.is_null() {
        written(&interactive())
    } else {
        with_histogram(value)
    })
);

/// The frame's definition, with `edit` made to it, takes a frame without the histogram.
fn check_histogram_optional(edit: impl Fn(&mut Value)) {
    let mut schema: Value = serde_json::from_str(SCHEMA_V1).expect("profile_v1.json is JSON");
    edit(&mut schema["$defs"]["frame"]);
    let root = schema.as_object_mut().expect("an object");
    root.remove("oneOf");
    root.insert("$ref".to_owned(), json!("#/$defs/frame"));
    let validator = jsonschema::validator_for(&schema).expect("a JSON Schema");
    assert!(
        validator.is_valid(&written(&interactive())["frames"][0]),
        "the schema requires the histogram"
    );
}

#[test]
fn profile_v1_substep_histogram_is_optional() {
    check_histogram_optional(|_| {});
}

validation::negative_control!(
    profile_v1_substep_histogram_is_optional,
    "a schema that requires the key must fail",
    expected = "the schema requires the histogram",
    check_histogram_optional(|frame| {
        let required = frame["required"]
            .as_array_mut()
            .expect("required is a list");
        required.push(json!("substep_histogram"));
    })
);

// ----- REQ-TOOL-005 -----

#[test]
fn profile_v1_stages_written_trace_validates() {
    check_validates(&written(&interactive()));
    check_validates(&written(&batch()));
}

validation::negative_control!(
    profile_v1_stages_written_trace_validates,
    "a frame record without frame_ms must not validate",
    expected = "does not validate against profile_v1.json",
    check_validates(&edited_frame(|f| {
        f.remove("frame_ms");
    }))
);

#[test]
fn profile_v1_stages_exactly_the_five_at_the_top() {
    check_five_at_the_top(&written(&interactive()));
    check_five_at_the_top(&written(&batch()));
    let stages: Vec<&str> = Stage::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(stages, FIVE, "Stage::ALL is not the five stages in order");
}

validation::negative_control!(
    profile_v1_stages_exactly_the_five_at_the_top,
    "a quadtree entry beside the five stages must fail",
    expected = "is not exactly the five stages",
    check_five_at_the_top(&edited_frame(|f| {
        f["stages"]["quadtree"] = json!({"scopes": [quadtree_scope()], "gpu_passes": [], "allocations": [], "events": []});
    }))
);

#[test]
fn profile_v1_stages_every_scope_under_a_stage() {
    check_every_scope_under_a_stage(&written(&interactive()));
    check_every_scope_under_a_stage(&written(&batch()));
}

validation::negative_control!(
    profile_v1_stages_every_scope_under_a_stage,
    "a scope at the frame record's top must fail",
    expected = "has no stage as its ancestor",
    check_every_scope_under_a_stage(&edited_frame(|f| {
        f.insert("scopes".to_owned(), json!([quadtree_scope()]));
    }))
);

#[test]
fn profile_v1_stages_top_level_quadtree_fails() {
    check_rejected(
        &edited_frame(|f| {
            f["stages"]["quadtree"] = json!({"scopes": [quadtree_scope()], "gpu_passes": [], "allocations": [], "events": []});
        }),
        "a quadtree stage beside the five",
    );
    check_rejected(
        &edited_frame(|f| {
            f.insert("scopes".to_owned(), json!([quadtree_scope()]));
        }),
        "a quadtree scope at the frame record's top",
    );
    let mut doc = written(&interactive());
    doc["scopes"] = json!([quadtree_scope()]);
    check_rejected(&doc, "a quadtree scope on the header line");
    let mut doc = written(&interactive());
    frames_mut(&mut doc).insert(1, json!({"scopes": [quadtree_scope()]}));
    check_rejected(&doc, "a quadtree scope on a line of its own");
}

validation::negative_control!(
    profile_v1_stages_top_level_quadtree_fails,
    "a trace with the quadtree scope nested under a stage must be accepted, failing the check",
    expected = "was accepted by profile_v1.json",
    check_rejected(&written(&interactive()), "a valid trace")
);

// ----- REQ-TOOL-008 -----

#[test]
fn profile_v1_superset_parses_as_telemetry_frame_record() {
    check_parses_as_telemetry(&written(&interactive()));
    check_parses_as_telemetry(&written(&batch()));
}

validation::negative_control!(
    profile_v1_superset_parses_as_telemetry_frame_record,
    "a frame record without samples must not parse as §2's",
    expected = "does not parse as telemetry §2's frame record",
    check_parses_as_telemetry(&edited_frame(|f| {
        f.remove("samples");
    }))
);

#[test]
fn profile_v1_superset_contains_the_nested_sections() {
    check_nested_sections(&written(&interactive()));
    check_nested_sections(&written(&batch()));
}

validation::negative_control!(
    profile_v1_superset_contains_the_nested_sections,
    "a stage without its events must fail",
    expected = "lacks the nested section events",
    check_nested_sections(&edited_frame(|f| {
        f["stages"]["integrate"]
            .as_object_mut()
            .expect("stage")
            .remove("events");
    }))
);

// ----- the writer and the reader -----

#[test]
fn profile_v1_round_trip() {
    for trace in [interactive(), batch()] {
        check_reads_back(&trace, &bytes(&trace));
    }
}

validation::negative_control!(
    profile_v1_round_trip,
    "another trace's file must not read back as this one",
    expected = "does not read back as the trace written",
    check_reads_back(&interactive(), &bytes(&batch()))
);

// ----- JSON Lines (R-286): the header line, one compact frame record per line, the summary line -----

/// The file is the header line, one compact line per frame record, then the summary line, each ended by a newline:
/// every line is the compact JSON of what its place holds, so nothing is pretty-printed.
fn check_json_lines(trace: &Trace, text: &[u8]) {
    let text = std::str::from_utf8(text).expect("the file is not UTF-8");
    assert!(text.ends_with('\n'), "the file's last line has no newline");
    let got: Vec<&str> = text.lines().collect();
    let mut want = vec![format!(
        "{{\"schema\":\"principia-profile-v1\",\"header\":{}}}",
        serde_json::to_string(&trace.header).expect("header")
    )];
    for frame in &trace.frames {
        want.push(serde_json::to_string(frame).expect("frame"));
    }
    want.push(format!(
        "{{\"leak_flags\":{},\"hot_paths\":{}}}",
        serde_json::to_string(&trace.leak_flags).expect("leak_flags"),
        serde_json::to_string(&trace.hot_paths).expect("hot_paths")
    ));
    assert!(
        got.len() == want.len(),
        "the file is not JSON Lines of {} lines (a header line, {} frame lines, a summary line): {} lines",
        want.len(),
        trace.frames.len(),
        got.len()
    );
    for (i, (got, want)) in got.iter().zip(&want).enumerate() {
        assert!(
            got == want,
            "line {} is not its place's compact record: {got:?}",
            i + 1
        );
    }
}

#[test]
fn profile_v1_json_lines() {
    for trace in [interactive(), batch(), long_session()] {
        check_json_lines(&trace, &bytes(&trace));
    }
}

validation::negative_control!(
    profile_v1_json_lines,
    "the trace pretty-printed as one object, ended by a newline, must fail",
    expected = "is not JSON Lines",
    check_json_lines(&interactive(), &{
        let mut pretty = serde_json::to_vec_pretty(&interactive()).expect("pretty");
        pretty.push(b'\n');
        pretty
    })
);

/// The reader and the schema both reject a file whose lines are out of their places; the reader accepts a file of no
/// frames, and a last line without its newline, as JSON Lines allows. A file without its summary line is
/// `profile_v1_superset_truncated_trace_reads`'s (R-298).
fn check_lines_in_place(file: &[u8]) {
    let base = lines(file);
    let n = base.len();
    let mut cases: Vec<(Vec<u8>, &str)> = vec![
        (Vec::new(), "an empty file"),
        (file_from(&base[1..]), "a file without its header line"),
    ];
    let mut summary_first = base.clone();
    let summary = summary_first.pop().expect("summary");
    summary_first.insert(1, summary);
    cases.push((
        file_from(&summary_first),
        "the summary line before the frames",
    ));
    let mut swapped = base.clone();
    swapped.swap(0, 1);
    cases.push((file_from(&swapped), "a frame line before the header line"));
    let mut blank = file_from(&base[..2]);
    blank.push(b'\n');
    blank.extend(file_from(&base[2..]));
    cases.push((blank, "a blank line between the frames"));
    let mut trailing = file_from(&base);
    trailing.push(b'\n');
    cases.push((trailing, "a blank line after the summary line"));
    for (text, what) in &cases {
        assert!(
            read(text.as_slice()).is_err(),
            "{what} was accepted by the reader"
        );
        let schema_ok = std::str::from_utf8(text)
            .ok()
            .and_then(|t| {
                t.lines()
                    .map(serde_json::from_str::<Value>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .is_some_and(|lines| line_errors(&lines).is_empty());
        assert!(!schema_ok, "{what} was accepted by profile_v1.json");
    }
    let no_frames = file_from(&[base[0].clone(), base[n - 1].clone()]);
    assert!(
        line_errors(&lines(&no_frames)).is_empty() && read(no_frames.as_slice()).is_ok(),
        "a file of no frames was rejected"
    );
    let mut unterminated = file.to_vec();
    assert_eq!(
        unterminated.pop(),
        Some(b'\n'),
        "the file has no final newline"
    );
    assert!(
        read(unterminated.as_slice()).is_ok(),
        "a last line without its newline was rejected by the reader"
    );
}

#[test]
fn profile_v1_lines_in_their_places() {
    check_lines_in_place(&bytes(&interactive()));
}

validation::negative_control!(
    profile_v1_lines_in_their_places,
    "a file with a frame line after its summary line: without that last line it is valid, which must fail the check",
    expected = "was accepted by the reader",
    check_lines_in_place(&{
        let mut file = bytes(&interactive());
        file.extend(file_from(&lines(&bytes(&interactive()))[1..2]));
        file
    })
);

// ----- a session that ended before its summary line (R-298) -----

/// The interactive trace with a leak flag and a hot-path summary, so that absent summaries can't pass for `null` ones.
fn summarised() -> Trace {
    let mut trace = interactive();
    let entry = |key: &str| {
        let mut entry = serde_json::Map::new();
        entry.insert(key.to_owned(), json!(1));
        vec![entry]
    };
    trace.leak_flags = Some(entry("growth_bytes_per_s"));
    trace.hot_paths = Some(entry("p95_ms"));
    trace
}

/// The schema's errors for an incomplete file's lines: the first against `header_line`, every other against `frame`,
/// the place each holds (telemetry §5).
fn incomplete_line_errors(lines: &[Value]) -> Vec<String> {
    let (header, frame) = (validator_for("header_line"), validator_for("frame"));
    let mut errors = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let (validator, place) = if i == 0 {
            (&header, "header_line")
        } else {
            (&frame, "frame")
        };
        errors.extend(
            validator
                .iter_errors(line)
                .map(|e| format!("line {} ({place}): {e}", i + 1)),
        );
    }
    errors
}

/// `read_with` reads `trace`'s file cut before its summary line, as a crashed or still-running session leaves it: the
/// header and frames come back, the session is incomplete, and both summaries are absent with "session incomplete".
/// So does the file cut after its first frame, without its last newline, and the header line alone. The writer writes
/// the incomplete trace back as the same file. A last line cut off inside its object is the `cut_off` tests' (R-299).
fn check_truncated_trace(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let all = lines(&bytes(trace));
    let n = all.len();
    let mut one_frame = file_from(&all[..2]);
    one_frame.pop();
    let cases: Vec<(Vec<u8>, usize, &str)> = vec![
        (
            file_from(&all[..n - 1]),
            trace.frames.len(),
            "the file cut before its summary line",
        ),
        (
            one_frame,
            1,
            "the file cut after its first frame, without its last newline",
        ),
        (file_from(&all[..1]), 0, "the header line alone"),
    ];
    for (file, frames, what) in &cases {
        let got = read_with(file)
            .unwrap_or_else(|e| panic!("the reader rejected the truncated trace, {what}: {e}"));
        assert!(
            got.header == trace.header && got.frames[..] == trace.frames[..*frames],
            "{what}: the header and frames read are not the ones written"
        );
        assert_eq!(
            got.session,
            Session::Incomplete,
            "{what}: not an incomplete session"
        );
        assert_eq!(got.dropped_bytes, 0, "{what}: bytes were dropped");
        for (key, absent) in [
            ("leak_flags", got.leak_flags()),
            ("hot_paths", got.hot_paths()),
        ] {
            match absent {
                Err(reason) => assert!(
                    reason == Absent::SessionIncomplete
                        && reason.to_string() == "session incomplete",
                    "{what}: {key} is absent as {reason:?}, not \"session incomplete\""
                ),
                Ok(entries) => panic!("{what}: {key} reads as {} entries", entries.len()),
            }
        }
        let errors = incomplete_line_errors(&lines(file));
        assert!(
            errors.is_empty(),
            "{what}: a line fails its place's schema: {errors:?}"
        );
        let mut out = Vec::new();
        write(&got, &mut out).expect("the writer refused the incomplete trace");
        assert!(
            lines(&out) == lines(file),
            "{what}: the incomplete trace is not written back as the same file"
        );
    }
    let complete = read_with(&bytes(trace)).expect("the reader rejected the complete trace");
    assert!(
        complete.session == Session::Complete
            && complete.leak_flags().is_ok()
            && complete.hot_paths().is_ok(),
        "the complete trace's summaries were lost"
    );
}

#[test]
fn profile_v1_superset_truncated_trace_reads() {
    check_truncated_trace(|file| read(file), &summarised());
    let precomputed_none =
        read(bytes(&interactive()).as_slice()).expect("the reader rejected the trace");
    assert_eq!(
        precomputed_none.leak_flags(),
        Err(Absent::NotPrecomputed),
        "null leak flags are not reported as not precomputed"
    );
    let mut summaries_without_their_line = summarised();
    summaries_without_their_line.session = Session::Incomplete;
    assert!(
        write(&summaries_without_their_line, &mut Vec::new()).is_err(),
        "the writer wrote an incomplete session's summaries, which have no line to go on"
    );
}

validation::negative_control!(
    profile_v1_superset_truncated_trace_reads,
    "a reader that rejects a file without its summary line must fail",
    expected = "the reader rejected the truncated trace",
    check_truncated_trace(
        |file| {
            read(file).and_then(|trace| match trace.session {
                Session::Complete => Ok(trace),
                Session::Incomplete => Err(<serde_json::Error as serde::de::Error>::custom(
                    "the file ends before its summary line",
                )),
            })
        },
        &summarised(),
    )
);

// ----- a last line cut off before its newline (R-299) -----

/// The summarised trace, each frame's first event carrying a detail of two-byte characters, so that a cut can fall
/// inside a character.
fn with_wide_characters() -> Trace {
    let mut trace = summarised();
    for frame in &mut trace.frames {
        frame.stages.integrate.events[0].detail = Some("ε → δ".to_owned());
    }
    trace
}

/// `file`'s lines, each its range of bytes without its newline.
fn line_spans(file: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::new();
    let mut start = 0;
    for (i, byte) in file.iter().enumerate() {
        if *byte == b'\n' {
            spans.push(start..i);
            start = i + 1;
        }
    }
    assert_eq!(start, file.len(), "the file does not end in a newline");
    spans
}

/// Both summaries of `got` are absent with "session incomplete".
fn check_summaries_incomplete(got: &Trace, what: &str) {
    for (key, absent) in [
        ("leak_flags", got.leak_flags()),
        ("hot_paths", got.hot_paths()),
    ] {
        assert!(
            matches!(absent, Err(reason) if reason == Absent::SessionIncomplete
                && reason.to_string() == "session incomplete"),
            "{what}: {key} is not absent with \"session incomplete\""
        );
    }
}

/// `read_with` reads `trace`'s file cut at every byte inside every line after the header, before that line's newline:
/// the cut part is dropped (R-299), the frames before it come back, the session is incomplete with both summaries
/// absent as "session incomplete", the trace states the bytes dropped, and it is written back as the lines before the
/// cut. A file whose only line, the header line, is cut off is rejected, and the error states the bytes.
fn check_cut_off_last_line_dropped(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let file = bytes(trace);
    let spans = line_spans(&file);
    assert!(
        spans.len() == trace.frames.len() + 2,
        "the file is not a header, its frames and a summary line"
    );
    let mut inside_a_character = 0;
    for (i, span) in spans.iter().enumerate().skip(1) {
        let kept = trace.frames.len().min(i - 1);
        for cut in span.start + 1..span.end {
            let what = format!(
                "line {} cut after {} of its {} bytes",
                i + 1,
                cut - span.start,
                span.len()
            );
            let got = read_with(&file[..cut])
                .unwrap_or_else(|e| panic!("the reader rejected the cut-off file, {what}: {e}"));
            assert!(
                got.header == trace.header && got.frames[..] == trace.frames[..kept],
                "{what}: the header and frames read are not the ones before the cut"
            );
            assert_eq!(
                got.session,
                Session::Incomplete,
                "{what}: not an incomplete session"
            );
            assert_eq!(
                got.dropped_bytes,
                (cut - span.start) as u64,
                "{what}: the bytes dropped are misstated"
            );
            check_summaries_incomplete(&got, &what);
            let mut out = Vec::new();
            write(&got, &mut out).expect("the writer refused the cut-off trace");
            assert!(
                out[..] == file[..span.start],
                "{what}: the trace is not written back as the lines before the cut"
            );
            inside_a_character += usize::from(std::str::from_utf8(&file[..cut]).is_err());
        }
    }
    assert!(inside_a_character > 0, "no cut falls inside a character");
    for cut in 1..spans[0].end {
        match read_with(&file[..cut]) {
            Ok(_) => {
                panic!("a file whose only line is its header line cut after {cut} bytes was read")
            }
            Err(e) => assert!(
                e.to_string().contains(&format!("{cut} bytes")),
                "the error for a header line cut after {cut} bytes does not state them: {e}"
            ),
        }
    }
}

#[test]
fn profile_v1_superset_cut_off_last_line_dropped() {
    check_cut_off_last_line_dropped(|file| read(file), &with_wide_characters());
}

validation::negative_control!(
    profile_v1_superset_cut_off_last_line_dropped,
    "a reader that rejects a file ending in a cut-off line must fail",
    expected = "the reader rejected the cut-off file",
    check_cut_off_last_line_dropped(
        |file| {
            read(file).and_then(|trace| match trace.dropped_bytes {
                0 => Ok(trace),
                _ => Err(<serde_json::Error as serde::de::Error>::custom(
                    "the file ends in a cut-off line",
                )),
            })
        },
        &with_wide_characters(),
    )
);

/// `read_with` reads a last line with no newline after it that is one complete JSON value as any last line: the
/// summary line of a complete session, the last frame record or the header line of an incomplete one, none of them
/// dropped. A complete JSON object that is neither, with no newline after it, is not a cut line, and is rejected.
fn check_unterminated_parsable_last_line_kept(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let file = bytes(trace);
    let spans = line_spans(&file);
    let n = spans.len();
    let cases: [(&[u8], usize, Session, &str); 3] = [
        (
            &file[..spans[n - 1].end],
            trace.frames.len(),
            Session::Complete,
            "the summary line without its newline",
        ),
        (
            &file[..spans[n - 2].end],
            trace.frames.len(),
            Session::Incomplete,
            "the last frame line without its newline",
        ),
        (
            &file[..spans[0].end],
            0,
            Session::Incomplete,
            "the header line alone, without its newline",
        ),
    ];
    for (text, frames, session, what) in cases {
        let got = read_with(text).unwrap_or_else(|e| panic!("{what} was rejected: {e}"));
        assert!(
            got.header == trace.header
                && got.frames[..] == trace.frames[..frames]
                && got.session == session,
            "{what} was not read as the line it is"
        );
        assert_eq!(got.dropped_bytes, 0, "{what}: bytes were dropped");
        if session == Session::Complete {
            assert!(
                got.leak_flags == trace.leak_flags && got.hot_paths == trace.hot_paths,
                "{what}: the summaries were not read"
            );
        } else {
            check_summaries_incomplete(&got, what);
        }
    }
    for stray in [&b"{\"frame\":7}"[..], b"{\"leak_flags\":null}", b"[]", b"7"] {
        let mut text = file[..spans[n - 2].end + 1].to_vec();
        text.extend_from_slice(stray);
        assert!(
            read_with(&text).is_err(),
            "a last line {:?}, complete JSON but not its place's object, was accepted",
            String::from_utf8_lossy(stray)
        );
    }
}

#[test]
fn profile_v1_superset_cut_off_unterminated_parsable_line_kept() {
    check_unterminated_parsable_last_line_kept(|file| read(file), &with_wide_characters());
}

validation::negative_control!(
    profile_v1_superset_cut_off_unterminated_parsable_line_kept,
    "a reader that drops every last line without its newline must fail",
    expected = "was not read as the line it is",
    check_unterminated_parsable_last_line_kept(
        |file| {
            let kept = file.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            read(&file[..kept])
        },
        &with_wide_characters(),
    )
);

/// `read_with` rejects a line cut off inside its object that ends in a newline, as the last line or with lines after
/// it: only a last line with no newline after it is dropped (R-299).
fn check_terminated_malformed_line_rejected(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let file = bytes(trace);
    let spans = line_spans(&file);
    for (i, span) in spans.iter().enumerate() {
        for cut in span.start + 1..span.end {
            let mut last = file[..cut].to_vec();
            last.push(b'\n');
            let mut inner = last.clone();
            inner.extend_from_slice(&file[span.end + 1..]);
            for (text, place) in [
                (last, "the last line"),
                (inner, "a line with lines after it"),
            ] {
                assert!(
                    read_with(&text).is_err(),
                    "line {} cut after {} bytes and ended by a newline, {place}, was accepted",
                    i + 1,
                    cut - span.start
                );
            }
        }
    }
}

#[test]
fn profile_v1_superset_cut_off_terminated_malformed_line_rejected() {
    check_terminated_malformed_line_rejected(|file| read(file), &with_wide_characters());
}

validation::negative_control!(
    profile_v1_superset_cut_off_terminated_malformed_line_rejected,
    "a reader that drops a malformed last line whatever ends it must fail",
    expected = "was accepted",
    check_terminated_malformed_line_rejected(
        |file| read(file.strip_suffix(b"\n").unwrap_or(file)),
        &with_wide_characters(),
    )
);

// ----- a cut-off last line after the summary line (R-356, R-358) -----

/// `read_with` reads `trace`'s whole file followed by a last line cut off at every byte inside a frame-record-shaped
/// line and inside a summary-shaped line: the cut part is dropped, the header, every frame and both summaries come
/// back, the session is complete, the trace states the bytes dropped, and it is written back as the whole file
/// (R-356, R-358). The header-only cut and every other cut-off case are the tests above (R-299).
fn check_cut_off_after_summary(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let file = bytes(trace);
    let spans = line_spans(&file);
    assert!(
        trace.leak_flags.as_ref().is_some_and(|f| !f.is_empty())
            && trace.hot_paths.as_ref().is_some_and(|h| !h.is_empty()),
        "the trace's summaries are not both set"
    );
    let shapes = [
        (&spans[1], "a frame-record-shaped line"),
        (&spans[spans.len() - 1], "a summary-shaped line"),
    ];
    let mut inside_a_character = 0;
    for (span, shape) in shapes {
        for cut in span.start + 1..span.end {
            let tail = &file[span.start..cut];
            let what = format!(
                "{shape} cut after {} bytes, after the summary line",
                tail.len()
            );
            let mut text = file.clone();
            text.extend_from_slice(tail);
            let got = read_with(&text).unwrap_or_else(|e| {
                panic!("the reader rejected the file with a cut-off line after its summary, {what}: {e}")
            });
            assert!(
                got.header == trace.header && got.frames == trace.frames,
                "{what}: the header and frames read are not the ones written"
            );
            assert!(
                got.leak_flags == trace.leak_flags
                    && got.hot_paths == trace.hot_paths
                    && got.leak_flags().is_ok()
                    && got.hot_paths().is_ok(),
                "{what}: the summaries were not read"
            );
            assert_eq!(
                got.session,
                Session::Complete,
                "{what}: not a complete session"
            );
            assert_eq!(
                got.dropped_bytes,
                tail.len() as u64,
                "{what}: the bytes dropped are misstated"
            );
            let mut out = Vec::new();
            write(&got, &mut out)
                .expect("the writer refused the complete trace with dropped bytes");
            assert!(
                out == file,
                "{what}: the trace is not written back as the whole file"
            );
            inside_a_character += usize::from(std::str::from_utf8(tail).is_err());
        }
    }
    assert!(inside_a_character > 0, "no cut falls inside a character");
}

#[test]
fn profile_v1_superset_cut_off_after_summary() {
    check_cut_off_after_summary(|file| read(file), &with_wide_characters());
}

validation::negative_control!(
    profile_v1_superset_cut_off_after_summary,
    "a reader that parses every line with one after it as a frame record must fail",
    expected = "the reader rejected the file with a cut-off line after its summary",
    {
        /// TASK-M0-17's reader: every line after the header with one after it parsed as a frame record, then the file read.
        fn every_line_before_the_last_a_frame(file: &[u8]) -> Result<Trace, serde_json::Error> {
            let lines: Vec<&[u8]> = file.split_inclusive(|b| *b == b'\n').collect();
            for (i, line) in lines.iter().enumerate().take(lines.len() - 1).skip(1) {
                serde_json::from_slice::<FrameRecord>(line).map_err(|e| {
                    <serde_json::Error as serde::de::Error>::custom(format!(
                        "line {}, a frame record: {e}",
                        i + 1
                    ))
                })?;
            }
            read(file)
        }
        check_cut_off_after_summary(every_line_before_the_last_a_frame, &with_wide_characters())
    }
);

/// `read_with` rejects a line after `trace`'s frames that is neither the summary line nor a frame record, the
/// summary line gone, and the error names its place: "the last" when it is the file's last line, "the last before a
/// cut-off line" when a cut-off line follows it (R-299, R-356).
fn check_neither_last_line_place(
    read_with: impl Fn(&[u8]) -> Result<Trace, serde_json::Error>,
    trace: &Trace,
) {
    let written = bytes(trace);
    let spans = line_spans(&written);
    // The summary line goes, so the line after the frames is the last.
    let mut file = written[..spans[spans.len() - 1].start].to_vec();
    file.extend_from_slice(b"{\"neither\":true}\n");
    let number = line_spans(&file).len();
    let mut cut = file.clone();
    cut.extend_from_slice(b"{\"frame\":");
    for (text, place) in [(file, "the last"), (cut, "the last before a cut-off line")] {
        let error = match read_with(&text) {
            Ok(_) => panic!("a last line that is neither, {place}, was accepted"),
            Err(e) => e.to_string(),
        };
        let expected = format!("line {number}, {place}: neither the summary line");
        assert!(
            error.contains(&expected),
            "the error does not name the place {place:?}: {error}"
        );
    }
}

#[test]
fn profile_v1_superset_neither_last_line_place() {
    check_neither_last_line_place(|file| read(file), &interactive());
}

validation::negative_control!(
    profile_v1_superset_neither_last_line_place,
    "a reader that drops the cut-off line before reading, so never sees it, must fail",
    expected = "the error does not name the place \"the last before a cut-off line\"",
    check_neither_last_line_place(
        |file| {
            let end = file.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            read(&file[..end])
        },
        &interactive(),
    )
);

// ----- the precomputed summaries (REQ-TOOL-100's place in the file) -----

/// The interactive trace, as written, with a leak flag and a hot-path summary at the file's top.
fn with_summaries() -> Value {
    let mut doc = written(&interactive());
    doc["leak_flags"] = json!([{"kind": "quad", "pool": "quad_cache", "growth_bytes_per_s": 4096}]);
    doc["hot_paths"] = json!([{"scope": "quadtree", "p95_ms": 1.5}]);
    doc
}

#[test]
fn profile_v1_summaries_have_their_place() {
    let doc = written(&interactive());
    assert!(
        doc["leak_flags"].is_null() && doc["hot_paths"].is_null(),
        "the writer did not write null summaries"
    );
    check_accepted(
        &with_summaries(),
        "a file with leak flags and hot-path summaries",
    );
}

validation::negative_control!(
    profile_v1_summaries_have_their_place,
    "a file whose summaries key is missing must be rejected",
    expected = "was rejected by profile_v1.json",
    check_accepted(
        &{
            let mut doc = with_summaries();
            doc.as_object_mut().expect("file").remove("hot_paths");
            doc
        },
        "a file without hot_paths"
    )
);

// ----- the live memory (render_gui_spec § "Profiler": memory over time, live allocations by type) -----

/// The three pools.
const POOLS: [&str; 3] = ["heap", "gpu", "quad_cache"];

/// Every frame carries each pool's live bytes and its live allocations by type, and both the schema and the reader
/// hold it to that shape.
fn check_live_memory(doc: &Value) {
    check_validates(doc);
    for (i, frame) in doc["frames"]
        .as_array()
        .expect("no frames array")
        .iter()
        .enumerate()
    {
        let live = &frame["live_memory"];
        assert_eq!(
            keys(live),
            BTreeSet::from(POOLS),
            "frame {i}'s live_memory is not the three pools"
        );
        for pool in POOLS {
            assert!(
                live[pool]["bytes"].is_u64() && live[pool]["by_kind"].is_array(),
                "frame {i}'s {pool} lacks its live bytes or its live allocations by type"
            );
        }
    }
    let text = file_of(doc);
    let trace = read(text.as_slice()).expect("the reader rejected the file");
    let heap = &trace.frames[0].live_memory.heap;
    assert!(
        heap.by_kind.iter().map(|k| k.bytes).sum::<u64>() == heap.bytes,
        "the heap's live allocations by type do not add up to its live bytes"
    );
}

#[test]
fn profile_v1_live_memory_per_pool_and_kind() {
    check_live_memory(&written(&interactive()));
    check_live_memory(&written(&batch()));
}

validation::negative_control!(
    profile_v1_live_memory_per_pool_and_kind,
    "a frame without its quad cache must fail",
    expected = "does not validate against profile_v1.json",
    check_live_memory(&edited_frame(|f| {
        f["live_memory"]
            .as_object_mut()
            .expect("live_memory")
            .remove("quad_cache");
    }))
);

// ----- the ranges: the writer, the reader and the JSON Schema agree -----

fn check_write_refuses(trace: &Trace, what: &str) {
    let mut out = Vec::new();
    assert!(
        write(trace, &mut out).is_err(),
        "{what} was written: {}",
        String::from_utf8_lossy(&out)
    );
    assert!(out.is_empty(), "{what} was partly written");
}

/// The interactive trace with `edit` applied to its first frame.
fn trace_with(edit: impl FnOnce(&mut FrameRecord)) -> Trace {
    let mut trace = interactive();
    edit(&mut trace.frames[0]);
    trace
}

#[test]
fn profile_v1_ranges_write_refuses_out_of_range() {
    let cases: [(Trace, &str); 8] = [
        (trace_with(|f| f.frame_ms = -1.0), "a negative frame_ms"),
        (trace_with(|f| f.frame_ms = f64::NAN), "a NaN frame_ms"),
        (
            trace_with(|f| f.playhead_dt = f64::NAN),
            "a NaN playhead_dt",
        ),
        (
            trace_with(|f| f.camera_delta = -0.5),
            "a negative camera_delta",
        ),
        (
            trace_with(|f| f.stage_ms.present = Some(f64::INFINITY)),
            "an infinite present ms",
        ),
        (
            trace_with(|f| f.stages.reduce.scopes[0].children[0].ms = f64::NEG_INFINITY),
            "an infinite nested scope ms",
        ),
        (
            {
                let mut trace = interactive();
                trace.header.precision.as_mut().unwrap().f64_rate = Some(f64::NAN);
                trace
            },
            "a NaN f64_rate",
        ),
        (
            {
                let mut trace = interactive();
                if let Some(display) = trace.header.display.as_mut() {
                    display.refresh_hz = -60.0;
                }
                trace
            },
            "a negative refresh_hz",
        ),
    ];
    for (trace, what) in &cases {
        check_write_refuses(trace, what);
    }
}

validation::negative_control!(
    profile_v1_ranges_write_refuses_out_of_range,
    "a trace in range must be written, failing the check",
    expected = "was written",
    check_write_refuses(&interactive(), "a trace in range")
);

/// The interactive trace, as written, with the value at `pointer` replaced.
fn with_value(pointer: &str, value: Value) -> Value {
    let mut doc = written(&interactive());
    *doc.pointer_mut(pointer).expect("no such key") = value;
    doc
}

#[test]
fn profile_v1_ranges_reader_agrees_with_schema() {
    let scope = "/frames/0/stages/reduce/scopes/0";
    let rejected = [
        ("/frames/0/frame_ms", json!(-1.0), "a negative frame_ms"),
        (
            "/frames/0/camera_delta",
            json!(-0.5),
            "a negative camera_delta",
        ),
        (
            "/frames/0/stage_ms/integrate",
            json!(-2.0),
            "a negative stage ms",
        ),
        (
            &format!("{scope}/children/0/start_ms")[..],
            json!(-0.25),
            "a negative nested start_ms",
        ),
        (
            "/frames/0/stages/colour/events/0/at_ms",
            json!(-1.0),
            "a negative event at_ms",
        ),
        (
            "/frames/0/stages/upload/gpu_passes/0/ms",
            json!(-1.0),
            "a negative GPU pass ms",
        ),
        (
            "/header/display/dpi_scale",
            json!(-2.0),
            "a negative dpi_scale",
        ),
        (
            "/header/device/cpu_cores_available",
            json!(u64::from(u32::MAX) + 1),
            "cpu_cores_available past u32",
        ),
        (
            "/header/device/cpu_cores_total",
            json!(u64::from(u32::MAX) + 1),
            "cpu_cores_total past u32",
        ),
        (
            "/header/device/gpu_cores",
            json!(u64::from(u32::MAX) + 1),
            "gpu_cores past u32",
        ),
        (
            "/header/display/width_px",
            json!(u64::from(u32::MAX) + 1),
            "width_px past u32",
        ),
        (
            "/frames/0/tree_depth_max",
            json!(u64::from(u32::MAX) + 1),
            "tree_depth_max past u32",
        ),
        ("/frames/0/samples", json!(-1), "a negative count"),
        (
            "/frames/0/dmin_nan_unset",
            json!(u64::from(u32::MAX) + 1),
            "dmin_nan_unset past u32",
        ),
        (
            "/frames/0/dmin_negative_floored",
            json!(-1),
            "a negative dmin_negative_floored",
        ),
    ];
    for (pointer, value, what) in rejected {
        check_rejected(&with_value(pointer, value), what);
    }
    let accepted = [
        (
            "/header/device/cpu_cores_available",
            json!(u32::MAX),
            "cpu_cores_available at u32::MAX",
        ),
        (
            "/header/device/cpu_cores_total",
            json!(u32::MAX),
            "cpu_cores_total at u32::MAX",
        ),
        (
            "/header/device/cpu_cores_total",
            json!(null),
            "a null cpu_cores_total",
        ),
        (
            "/frames/0/tree_depth_max",
            json!(u32::MAX),
            "tree_depth_max at u32::MAX",
        ),
        ("/frames/0/samples", json!(u64::MAX), "samples at u64::MAX"),
        (
            "/frames/0/dmin_negative_floored",
            json!(u32::MAX),
            "dmin_negative_floored at u32::MAX",
        ),
        (
            "/frames/0/playhead_dt",
            json!(-3.5),
            "a negative playhead_dt",
        ),
        ("/frames/0/frame_ms", json!(0.0), "a zero frame_ms"),
    ];
    for (pointer, value, what) in accepted {
        check_accepted(&with_value(pointer, value), what);
    }
}

validation::negative_control!(
    profile_v1_ranges_reader_agrees_with_schema,
    "cpu_cores_available at u32::MAX is in range, so rejecting it must fail",
    expected = "was accepted by profile_v1.json",
    check_rejected(
        &with_value("/header/device/cpu_cores_available", json!(u32::MAX)),
        "cpu_cores_available at u32::MAX"
    )
);

// ----- the present stage: null in both places or in neither -----

#[test]
fn profile_v1_present_null_together() {
    let mut time_only = written(&batch());
    frames_mut(&mut time_only)[0]["stage_ms"]["present"] = json!(2.0);
    check_rejected(&time_only, "a present time without present sections");
    check_rejected(
        &edited_frame(|f| f["stages"]["present"] = Value::Null),
        "present sections set to null beside a present time",
    );
    check_write_refuses(
        &trace_with(|f| f.stage_ms.present = None),
        "a frame with present sections and no present time",
    );
    check_write_refuses(
        &trace_with(|f| f.stages.present = None),
        "a frame with a present time and no present sections",
    );
    check_accepted(&written(&interactive()), "an interactive frame");
    check_accepted(&written(&batch()), "a batch render");
}

validation::negative_control!(
    profile_v1_present_null_together,
    "a batch render has both present keys null, so rejecting it must fail",
    expected = "was accepted by profile_v1.json",
    check_rejected(&written(&batch()), "a batch render")
);

// ----- the live memory: a pool's bytes is the sum of its by_kind bytes -----

/// A pool whose `bytes` is not its `by_kind` sum: the schema can't see the sum, so it accepts the file (the third
/// exception in dd_telemetry_and_tiers §5), and the reader rejects it.
fn check_sum_rejected(doc: &Value, what: &str) {
    check_validates(doc);
    let text = file_of(doc);
    assert!(
        read(text.as_slice()).is_err(),
        "{what} was accepted by the reader"
    );
}

#[test]
fn profile_v1_live_memory_bytes_is_the_sum() {
    check_sum_rejected(
        &with_value("/frames/0/live_memory/heap/bytes", json!((3u64 << 20) + 1)),
        "a heap one byte over its by_kind sum",
    );
    check_sum_rejected(
        &with_value("/frames/0/live_memory/quad_cache/bytes", json!(4096)),
        "a quad cache with bytes and no by_kind",
    );
    check_sum_rejected(
        &with_value(
            "/frames/0/live_memory/gpu",
            json!({"bytes": u64::MAX, "by_kind": [
                {"kind": "a", "count": 1, "bytes": u64::MAX},
                {"kind": "b", "count": 1, "bytes": 1}
            ]}),
        ),
        "a gpu pool whose by_kind sum overflows u64",
    );
    check_write_refuses(
        &trace_with(|f| f.live_memory.gpu.bytes -= 1),
        "a gpu pool one byte under its by_kind sum",
    );
    check_accepted(
        &with_value(
            "/frames/0/live_memory/heap",
            json!({"bytes": 3, "by_kind": [
                {"kind": "a", "count": 1, "bytes": 1},
                {"kind": "b", "count": 2, "bytes": 2}
            ]}),
        ),
        "a heap of two kinds that add up",
    );
}

validation::negative_control!(
    profile_v1_live_memory_bytes_is_the_sum,
    "a written trace's pools add up, so the reader must accept it, failing the check",
    expected = "was accepted by the reader",
    check_sum_rejected(&written(&interactive()), "a trace whose pools add up")
);

// ----- buffering: a plain `File` is as fast as a buffered one -----

/// Counts the calls that reach the inner writer or reader, and the bytes through them.
struct Counting<T> {
    inner: T,
    calls: usize,
    bytes: usize,
}

impl<T> Counting<T> {
    fn new(inner: T) -> Self {
        Counting {
            inner,
            calls: 0,
            bytes: 0,
        }
    }

    /// Fails unless the calls average at least 1 KiB: serde_json unbuffered makes one call per token or per byte.
    fn check_buffered(&self, what: &str) {
        assert!(self.bytes > 0, "nothing was {what}");
        assert!(
            self.bytes >= self.calls * 1024,
            "{what} unbuffered: {} calls for {} bytes",
            self.calls,
            self.bytes
        );
    }
}

impl io::Write for Counting<Vec<u8>> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        self.bytes += buf.len();
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl io::Read for Counting<&[u8]> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        let n = self.inner.read(buf)?;
        self.bytes += n;
        Ok(n)
    }
}

/// An interactive session of 64 frames, some hundreds of KiB when written.
fn long_session() -> Trace {
    let mut trace = interactive();
    trace.frames = (0..64).map(|i| frame(i, 0.125, true)).collect();
    trace
}

/// `write_with` writes the long session in large calls, and all of it: the file reads back as the trace.
fn check_write_buffered(
    write_with: impl FnOnce(&Trace, &mut Counting<Vec<u8>>) -> Result<(), serde_json::Error>,
) {
    let trace = long_session();
    let mut out = Counting::new(Vec::new());
    write_with(&trace, &mut out).expect("the writer failed");
    out.check_buffered("written");
    check_reads_back(&trace, &out.inner);
}

/// `read_with` reads the long session in large calls.
fn check_read_buffered(
    read_with: impl FnOnce(&mut Counting<&[u8]>) -> Result<Trace, serde_json::Error>,
) {
    let trace = long_session();
    let text = bytes(&trace);
    let mut input = Counting::new(text.as_slice());
    let back = read_with(&mut input).expect("the reader failed");
    input.check_buffered("read");
    assert!(
        back == trace,
        "the file does not read back as the trace written"
    );
}

#[test]
fn profile_v1_write_is_buffered() {
    check_write_buffered(|trace, out| write(trace, out));
}

validation::negative_control!(
    profile_v1_write_is_buffered,
    "the lines written straight into the counting writer must fail the check",
    expected = "written unbuffered",
    check_write_buffered(|trace, out| crate::contract::profile::write_lines(trace, out))
);

#[test]
fn profile_v1_read_is_buffered() {
    check_read_buffered(|input| read(input));
}

validation::negative_control!(
    profile_v1_read_is_buffered,
    "the lines read through a one-byte buffer must fail the check",
    expected = "read unbuffered",
    check_read_buffered(|input| crate::contract::profile::read_lines(
        io::BufReader::with_capacity(1, input)
    ))
);

// ----- the check allocates nothing per frame for a valid trace -----

/// Counts the allocations made on each thread and the bytes it holds, so tests running in parallel don't see each
/// other's.
struct CountingAlloc;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static HELD: Cell<isize> = const { Cell::new(0) };
}

/// The bytes this thread has allocated and not freed, less those it freed for another: what a value holds is the
/// difference across its making, where one thread makes and frees all of it.
pub(crate) fn held_bytes() -> isize {
    HELD.with(Cell::get)
}

fn count_held(bytes: isize) {
    let _ = HELD.try_with(|n| n.set(n.get() + bytes));
}

fn count_allocation() {
    // `try_with`: an allocation during the thread's teardown is not counted rather than a panic.
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
}

// SAFETY: each method only counts, then forwards its arguments unchanged to `System`, which upholds the contract.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        count_held(layout.size() as isize);
        // SAFETY: the caller's guarantees for `layout` are `System.alloc`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        count_held(layout.size() as isize);
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        count_held(new_size as isize - layout.size() as isize);
        // SAFETY: `ptr` came from this allocator, which is `System`'s, with `layout`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count_held(-(layout.size() as isize));
        // SAFETY: as for `realloc`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// engine's unit tests count allocations through this; it forwards every call to `System`.
#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

/// The allocations `op` makes on this thread.
fn allocations(op: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    op();
    ALLOCATIONS.with(Cell::get) - before
}

/// `op` on a 64-frame session makes fewer than one allocation more than on a 1-frame session per added frame: the
/// check before writing builds no path per value, and nothing else in `write` allocates per frame.
fn check_no_allocation_per_frame(op: impl Fn(&Trace)) {
    let mut one = interactive();
    one.frames.truncate(1);
    let many = long_session();
    let added = many.frames.len() - one.frames.len();
    let (few, lots) = (allocations(|| op(&one)), allocations(|| op(&many)));
    assert!(
        lots < few + added,
        "{lots} allocations for {} frames against {few} for 1: at least one per added frame",
        many.frames.len()
    );
}

#[test]
fn profile_v1_check_allocates_nothing_per_frame() {
    check_no_allocation_per_frame(|trace| {
        write(trace, io::sink()).expect("the writer failed");
    });
}

validation::negative_control!(
    profile_v1_check_allocates_nothing_per_frame,
    "writing a copy of the trace, which allocates per frame, must fail the check",
    expected = "at least one per added frame",
    check_no_allocation_per_frame(|trace| {
        write(&trace.clone(), io::sink()).expect("the writer failed");
    })
);

// ----- TASK-M0-18: the no-GPU header (R-308), config's canonical text (R-309), the percentile -----

/// A session that opened no GPU (R-308): `api` "none", and the GPU's fields `None`.
fn no_gpu() -> Trace {
    let mut trace = batch();
    trace.header.device.gpu = None;
    trace.header.device.gpu_cores = None;
    trace.header.device.memory = None;
    trace.header.backend = Backend {
        api: Api::None,
        driver: None,
    };
    trace.header.precision = None;
    trace
}

/// The reader and the JSON Schema both accept `file`, and it reads back as `trace`.
fn check_no_gpu_reads(file: &[u8], trace: &Trace) {
    let lines = lines(file);
    assert!(
        line_errors(&lines).is_empty(),
        "the schema rejects the file"
    );
    let got = read(file).expect("the reader rejects the file");
    assert_eq!(&got, trace, "the file does not read back as the trace");
}

#[test]
fn profile_v1_no_gpu_header_reads() {
    let trace = no_gpu();
    let file = bytes(&trace);
    let head: Value = serde_json::from_slice(file.split(|b| *b == b'\n').next().unwrap()).unwrap();
    for pointer in [
        "/header/backend/driver",
        "/header/device/gpu",
        "/header/device/gpu_cores",
        "/header/device/memory",
        "/header/precision",
    ] {
        assert_eq!(
            head.pointer(pointer),
            Some(&Value::Null),
            "{pointer} is not null"
        );
    }
    assert_eq!(head["header"]["backend"]["api"], json!("none"));
    check_no_gpu_reads(&file, &trace);
}

validation::negative_control!(
    profile_v1_no_gpu_header_reads,
    "an api outside the five values must fail the check",
    expected = "the schema rejects the file",
    {
        let trace = no_gpu();
        let text = String::from_utf8(bytes(&trace)).unwrap().replacen(
            r#""api":"none""#,
            r#""api":"opengl""#,
            1,
        );
        check_no_gpu_reads(text.as_bytes(), &trace)
    }
);

/// The header line carries `config` as `expected`, its canonical text, JCS (gui_state_contract §2, R-318).
fn check_config_text(file: &[u8], expected: &str) {
    let first = std::str::from_utf8(file.split(|b| *b == b'\n').next().unwrap()).unwrap();
    assert!(
        first.ends_with(&format!(r#""config":{expected}}}}}"#)),
        "the header's config is not its canonical text: {first}"
    );
}

/// JCS's member order and number format (`150000000000000000000`, not serde_json's `1.5e+20`); a u64 written as a
/// string stays one.
const CONFIG_TEXT: &str =
    r#"{"a":{"b":-2.5,"s":"18446744073709551615","y":0.1},"z":150000000000000000000}"#;

fn with_config() -> Trace {
    let mut trace = batch();
    trace.header.config =
        json!({ "z": 1.5e20, "a": { "y": 0.1, "s": "18446744073709551615", "b": -2.5 } })
            .as_object()
            .unwrap()
            .clone();
    trace
}

#[test]
fn profile_v1_config_written_canonically() {
    let trace = with_config();
    let file = bytes(&trace);
    check_config_text(&file, CONFIG_TEXT);
    assert_eq!(
        read(file.as_slice()).unwrap(),
        trace,
        "the config does not read back"
    );
}

validation::negative_control!(
    profile_v1_config_written_canonically,
    "a config in serde_json's own number text must fail the canonical check",
    expected = "the header's config is not its canonical text",
    {
        let trace = with_config();
        let file = bytes(&trace);
        let own = serde_json::to_string(&trace.header.config).unwrap();
        check_config_text(&file, &own)
    }
);

/// `p` computes nearest-rank percentiles: the ⌈percent · n / 100⌉-th smallest, from 1, the smallest for 0.
fn check_percentile(p: impl Fn(&[f64], u32) -> Option<f64>) {
    let twenty: Vec<f64> = (1..=20).rev().map(f64::from).collect();
    let cases: [(&[f64], u32, Option<f64>); 8] = [
        (&twenty, 95, Some(19.0)),
        (&twenty, 100, Some(20.0)),
        (&twenty, 0, Some(1.0)),
        (&twenty, 50, Some(10.0)),
        (&twenty, 51, Some(11.0)),
        (&[3.0, 1.0, 2.0], 95, Some(3.0)),
        (&[7.0], 95, Some(7.0)),
        (&[], 95, None),
    ];
    for (samples, percent, want) in cases {
        assert_eq!(
            p(samples, percent),
            want,
            "p{percent} of {samples:?} is not the nearest rank"
        );
    }
}

#[test]
fn profile_v1_percentile_nearest_rank() {
    check_percentile(crate::contract::profile::percentile);
}

validation::negative_control!(
    profile_v1_percentile_nearest_rank,
    "the largest sample must fail the nearest-rank check",
    expected = "is not the nearest rank",
    check_percentile(|s, _| s.iter().copied().reduce(f64::max))
);

// ----- R-329: the core counts, `cpu_cores_available` and `cpu_cores_total` -----

/// `doc`'s device has `cpu_cores_available` and `cpu_cores_total` (as `total`), not `cpu_cores`, and both the reader
/// and the JSON Schema accept it.
fn check_core_counts(doc: &Value, total: &Value) {
    let device = &doc["header"]["device"];
    assert!(
        device.get("cpu_cores").is_none(),
        "the device still has cpu_cores"
    );
    assert!(
        device["cpu_cores_available"].is_u64(),
        "the device's cpu_cores_available is not a count"
    );
    assert_eq!(
        device.get("cpu_cores_total"),
        Some(total),
        "the device's cpu_cores_total is not {total}"
    );
    check_accepted(doc, "the R-329 device");
}

#[test]
fn profile_v1_core_counts_written() {
    let mut trace = interactive();
    check_core_counts(&written(&trace), &json!(8));
    trace.header.device.cpu_cores_total = None;
    check_core_counts(&written(&trace), &Value::Null);
    // The old key is no longer schema v1.
    let mut doc = written(&interactive());
    let device = doc
        .pointer_mut("/header/device")
        .and_then(Value::as_object_mut)
        .expect("no device");
    let cores = device
        .remove("cpu_cores_available")
        .expect("no cpu_cores_available");
    device.insert("cpu_cores".to_owned(), cores);
    check_rejected(
        &doc,
        "a device with cpu_cores in place of cpu_cores_available",
    );
}

validation::negative_control!(
    profile_v1_core_counts_written,
    "a device with no cpu_cores_total key must fail the check",
    expected = "cpu_cores_total is not",
    {
        let mut doc = written(&interactive());
        doc.pointer_mut("/header/device")
            .and_then(Value::as_object_mut)
            .expect("no device")
            .remove("cpu_cores_total");
        check_core_counts(&doc, &Value::Null)
    }
);

/// The profile's writer and reader against hand-written traces and the checked-in schema.
/// - a trace validates against the v1 JSON Schema; the top level has exactly the five stages
///   (integrate / reduce / colour / upload / present); every other scope has one of them as its ancestor; the finer
///   categories (quadtree, stain + style, IC decode, readback, egui) are scopes nested under the five, and a scope beside
///   them is not v1.
/// - a profiler dump parses as telemetry §2's frame record (read here into the test's own §2-only struct, with
///   the two counters) and contains the nested sections: scopes, GPU passes, allocations, events.
/// - the §5 key names and nesting; "exactly the keys listed, all required: an absent value is `null`";
///   the ranges; the three cross-field rules; the writer fails rather than write a value outside the definition; the
///   reader rejects it; the four stated reader/schema exceptions.
/// - the file is JSON Lines — the header line first, one compact frame record per line, the summary line last;
///   a blank line or a misplaced line is not v1; a last line without its newline is accepted. The JSON Schema checks
///   each line against its place's `$defs` entry: `header_line`, `frame`, `summary_line` (§5).
/// - amends: a trace with no final summary line, a crashed or still-running session, is valid: its last
///   line is a frame record, or the header line when no frame was recorded. The reader returns the frames, reports
///   `leak_flags` and `hot_paths` as absent with "session incomplete", and never rejects the file for it.
/// - amends: a last line with no newline after it that doesn't parse (is not one complete JSON value) is
///   dropped: the reader reads the lines before it, reports the session incomplete and states how many bytes it
///   dropped; an unterminated last line that parses is read as any last line is; a malformed line ending in a newline
///   stays an error (telemetry §5 "A line cut off at the end").
/// - the frame record carries `dmin_nan_unset` and `dmin_negative_floored`, each a u32 count (§5's ranges).
///
/// The fixture is hand-written JSON, filled with known values from the §5 definition and laid out as JSON Lines here,
/// so the reader and the schema are both tested against a file the writer did not produce. Each test registers its
/// control.
mod profile_spec_traces {
    use std::collections::BTreeSet;

    use crate::contract::profile::{read, write, Session, Trace, SCHEMA_ID, SCHEMA_V1};
    use serde::Deserialize;
    use serde_json::{json, Value};

    const FIVE: [&str; 5] = ["integrate", "reduce", "colour", "upload", "present"];

    // ----- the hand-written fixture (§5, key for key) -----

    fn sections(outer: &str, finer: &str, start: f64) -> Value {
        json!({
            "scopes": [
                { "name": outer, "start_ms": start, "ms": 1.0, "children": [
                    { "name": finer, "start_ms": start + 0.25, "ms": 0.5, "children": [] }
                ] }
            ],
            "gpu_passes": [ { "name": format!("{outer} pass"), "start_ms": start, "ms": 0.75 } ],
            "allocations": [
                { "kind": format!("{outer} buffer"), "pool": "gpu", "count": 2, "bytes": 4096 },
                { "kind": format!("{outer} buffer"), "pool": "heap", "count": 1, "bytes": 64 }
            ],
            "events": [
                { "name": format!("{outer} done"), "at_ms": start + 1.0, "detail": null },
                { "name": "note", "at_ms": start, "detail": "text" }
            ]
        })
    }

    fn frame(index: u64, present: bool, camera_delta: f64) -> Value {
        json!({
            "frame": index,
            "frame_ms": 12.5,
            "quads_computed": 16,
            "quads_reused": 48,
            "samples": 16 * 64 * 64 * 5,
            "substeps_total": 1_234_567,
            "playhead_dt": -0.5,
            "camera_delta": camera_delta,
            "tree_depth_max": 7,
            "leaf_count": 64,
            "dmin_nan_unset": 3 + index,
            "dmin_negative_floored": 5 + 2 * index,
            "stage_ms": {
                "integrate": 6.0, "reduce": 2.0, "colour": 1.5, "upload": 1.0,
                "present": if present { json!(2.0) } else { Value::Null }
            },
            "stages": {
                "integrate": sections("dispatch", "IC decode", 0.0),
                "reduce": sections("reduction", "quadtree", 6.0),
                "colour": sections("stain", "stain + style", 8.0),
                "upload": sections("upload", "readback", 9.5),
                "present": if present { sections("present", "egui", 10.5) } else { Value::Null }
            },
            "live_memory": {
                "heap": { "bytes": 300, "by_kind": [
                    { "kind": "quad", "count": 3, "bytes": 100 },
                    { "kind": "ic", "count": 2, "bytes": 200 }
                ] },
                "gpu": { "bytes": 4096, "by_kind": [ { "kind": "quad", "count": 1, "bytes": 4096 } ] },
                "quad_cache": { "bytes": 0, "by_kind": [] }
            }
        })
    }

    /// The trace as one logical object (edited by JSON pointer), which [`jsonl`] lays out as §5's lines. It is not the
    /// file: the file is JSON Lines.
    fn interactive() -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": {
                    "gpu": "Apple M3", "cpu": "Apple M3", "cpu_cores_available": 8, "cpu_cores_total": 8,
                    "gpu_cores": null,
                    "memory": { "unified": { "bytes": 19_327_352_832_u64 } }
                },
                "backend": { "api": "metal", "driver": "3.1" },
                "precision": { "f32": true, "f64": false, "f64_rate": null },
                "fast_math": { "setting": "off", "compiled": { "compute": "off", "vertex": "on", "fragment": "on" } },
                "build": { "commit": "abc123", "profile": "release", "features": ["x"] },
                "display": { "width_px": 3024, "height_px": 1964, "refresh_hz": 120.0, "dpi_scale": 2.0 },
                "config": { "n": 64, "nested": { "a": [1, 2] } }
            },
            "frames": [frame(0, true, 0.0), frame(1, true, 0.125), frame(2, true, 0.0)],
            "leak_flags": null,
            "hot_paths": null
        })
    }

    /// A batch render (telemetry §5.5): headless, `camera_delta = 0`, no present stage; the keys stay.
    fn batch() -> Value {
        let mut doc = interactive();
        doc["header"]["display"] = Value::Null;
        doc["header"]["device"]["memory"] =
            json!({ "discrete": { "vram_bytes": 8u64 << 30, "ram_bytes": 32u64 << 30 } });
        doc["frames"] = json!([frame(0, false, 0.0)]);
        doc
    }

    fn edited(pointer: &str, value: Value) -> Value {
        let mut doc = interactive();
        *doc.pointer_mut(pointer)
            .unwrap_or_else(|| panic!("the fixture has no {pointer}")) = value;
        doc
    }

    // ----- the file's lines (§5 "The file") -----

    /// §5's places: the header line `{schema, header}`, one frame record per line, the summary line
    /// `{leak_flags, hot_paths}`. Each is paired with the `$defs` entry §5 names for its place. A key the logical object
    /// lacks is missing from its line too, so a removed key stays removed.
    fn placed(doc: &Value) -> Vec<(&'static str, Value)> {
        let o = doc.as_object().expect("the fixture is not an object");
        let pick = |keys: &[&str]| -> Value {
            Value::Object(
                keys.iter()
                    .filter_map(|k| o.get(*k).map(|v| ((*k).to_owned(), v.clone())))
                    .collect(),
            )
        };
        let mut lines = vec![("header_line", pick(&["schema", "header"]))];
        for f in o["frames"].as_array().expect("no frames") {
            lines.push(("frame", f.clone()));
        }
        lines.push(("summary_line", pick(&["leak_flags", "hot_paths"])));
        lines
    }

    /// The logical trace as a JSON Lines file, each line compact and ended by a newline.
    fn jsonl(doc: &Value) -> String {
        placed(doc)
            .iter()
            .map(|(_, line)| format!("{line}\n"))
            .collect()
    }

    /// The file's lines: split at each newline, the empty piece after a final newline dropped (JSON Lines).
    fn lines_of(text: &str) -> Vec<&str> {
        let body = text.strip_suffix('\n').unwrap_or(text);
        body.split('\n').collect()
    }

    /// §5's place for line `i` of `n`, whose value is `line`: the first is the header line, and one between is a frame
    /// record. The last, after the header, is the summary line, or a frame record in a session that ended before its
    /// summary line (§5: "Each line is checked against the definition for the place it holds, so the last line is a
    /// `frame` (or the `header_line`)"). A last line that is not a summary line is held to `frame`, so a last line that is
    /// neither fails.
    fn place(i: usize, n: usize, line: &Value) -> &'static str {
        if i == 0 {
            "header_line"
        } else if i + 1 == n && place_validator("summary_line").is_valid(line) {
            "summary_line"
        } else {
            "frame"
        }
    }

    fn schema() -> Value {
        serde_json::from_str(SCHEMA_V1).expect("the schema is not JSON")
    }

    /// The schema, rooted at the `$defs` entry for `place` (§5: "The JSON Schema defines one line for each place, in
    /// `$defs`: `header_line`, `frame` and `summary_line`").
    fn place_validator(place: &str) -> jsonschema::Validator {
        let mut s = schema();
        let root = s.as_object_mut().expect("the schema is not an object");
        assert!(
            root.get("$defs").and_then(|d| d.get(place)).is_some(),
            "the schema's $defs has no {place}"
        );
        root.retain(|k, _| k == "$schema" || k == "$id" || k == "$defs");
        root.insert("$ref".to_owned(), json!(format!("#/$defs/{place}")));
        jsonschema::validator_for(&s).expect("the schema is not a JSON Schema")
    }

    /// Each line validates against its place's definition, and against the schema's root.
    fn schema_accepts_lines(lines: &[(&str, Value)]) -> bool {
        let root = jsonschema::validator_for(&schema()).expect("the schema is not a JSON Schema");
        lines
            .iter()
            .all(|(place, line)| place_validator(place).is_valid(line) && root.is_valid(line))
    }

    fn schema_accepts(doc: &Value) -> bool {
        schema_accepts_lines(&placed(doc))
    }

    /// A file's text checked line by line (§5: "the schema checks the file line by line, each line against the
    /// definition for its place"). A line that is not JSON fails. The header line alone is a file.
    fn schema_accepts_file(text: &str) -> bool {
        let lines = lines_of(text);
        let n = lines.len();
        let mut parsed = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            match serde_json::from_str::<Value>(line) {
                Ok(v) => parsed.push((place(i, n, &v), v)),
                Err(_) => return false,
            }
        }
        schema_accepts_lines(&parsed)
    }

    fn reader_accepts(text: &str) -> bool {
        read(text.as_bytes()).is_ok()
    }

    fn read_doc(doc: &Value) -> Trace {
        read(jsonl(doc).as_bytes()).expect("the reader rejected the fixture")
    }

    fn written(trace: &Trace) -> String {
        let mut out = Vec::new();
        write(trace, &mut out).expect("the writer refused the trace");
        String::from_utf8(out).expect("the writer wrote no UTF-8")
    }

    fn written_text(doc: &Value) -> String {
        written(&read_doc(doc))
    }

    // ----- the checks -----

    fn check_accepted(doc: &Value, what: &str) {
        assert!(schema_accepts(doc), "the schema rejects {what}");
        assert!(reader_accepts(&jsonl(doc)), "the reader rejects {what}");
    }

    fn check_rejected(doc: &Value, what: &str) {
        assert!(
            !schema_accepts(doc),
            "not v1, but the schema accepts {what}"
        );
        assert!(
            !reader_accepts(&jsonl(doc)),
            "not v1, but the reader accepts {what}"
        );
    }

    /// The unedited fixtures are v1, so a rejection of an edit is the edit's doing, not the base's.
    fn check_bases_accepted() {
        check_accepted(&interactive(), "the unedited interactive fixture");
        check_accepted(&batch(), "the unedited batch fixture");
    }

    /// Only the reader can reject these (§5's four exceptions): the schema accepts, the reader rejects.
    fn check_reader_only(text: &str, what: &str) {
        assert!(
            schema_accepts_file(text),
            "§5 says the schema accepts {what}, but it rejects it"
        );
        assert!(
            !reader_accepts(text),
            "not v1, but the reader accepts {what}"
        );
    }

    /// Only the reader sees these, the file's layout: its lines' places, blank lines, the newline.
    fn check_reader_rejects_file(text: &str, what: &str) {
        assert!(
            !reader_accepts(text),
            "not v1, but the reader accepts {what}"
        );
    }

    /// Every scope object in the file (anything with `name` and a `children` array) must sit on a frame line, under
    /// `stages.<one of five>`.
    fn check_every_scope_under_a_stage(text: &str) {
        fn walk(v: &Value, frame_line: bool, path: &mut Vec<String>, found: &mut usize) {
            match v {
                Value::Object(o) => {
                    if o.contains_key("children") && o.contains_key("name") {
                        *found += 1;
                        let under = frame_line
                            && path.len() >= 2
                            && path[0] == "stages"
                            && FIVE.contains(&path[1].as_str());
                        assert!(
                            under,
                            "a scope at {} has none of the five stages as its ancestor",
                            path.join(".")
                        );
                    }
                    for (k, c) in o {
                        path.push(k.clone());
                        walk(c, frame_line, path, found);
                        path.pop();
                    }
                }
                Value::Array(a) => {
                    for (i, c) in a.iter().enumerate() {
                        path.push(i.to_string());
                        walk(c, frame_line, path, found);
                        path.pop();
                    }
                }
                _ => {}
            }
        }
        let lines = lines_of(text);
        let n = lines.len();
        let mut found = 0;
        for (i, line) in lines.iter().enumerate() {
            let v: Value = serde_json::from_str(line).expect("a line is not JSON");
            walk(&v, place(i, n, &v) == "frame", &mut Vec::new(), &mut found);
        }
        assert!(
            found > 0,
            "the trace has no scopes, so the check says nothing"
        );
    }

    /// Each frame line's `stage_ms` and `stages` have exactly the five keys, and the writer writes them in §2's order.
    fn check_five_in_order(text: &str) {
        let lines = lines_of(text);
        let n = lines.len();
        assert!(
            n > 2,
            "the file has no frame line, so the check says nothing"
        );
        for line in &lines[1..n - 1] {
            let f: Value = serde_json::from_str(line).expect("a frame line is not JSON");
            for key in ["stage_ms", "stages"] {
                let keys: BTreeSet<&str> = f[key]
                    .as_object()
                    .expect("not an object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                assert_eq!(
                    keys,
                    BTreeSet::from(FIVE),
                    "{key} is not exactly the five stages"
                );
            }
            // Order, in the text: within this line's `stage_ms` object, each stage key after the one before.
            let at = line.find("\"stage_ms\"").expect("no stage_ms in the line");
            let tail = &line[at..];
            let end = tail.find('}').expect("stage_ms is not closed");
            let body = &tail[..end];
            let mut last = 0;
            for stage in FIVE {
                let pos = body
                    .find(&format!("\"{stage}\""))
                    .unwrap_or_else(|| panic!("stage_ms has no {stage}"));
                assert!(
                    pos >= last,
                    "stage_ms's stages are not written in §2's order"
                );
                last = pos;
            }
        }
    }

    /// the test's own telemetry §2 frame record: only the §2 fields, with the two counters, and whatever else the dump
    /// carries is ignored.
    #[derive(Deserialize)]
    struct S2Frame {
        frame_ms: f64,
        quads_computed: u64,
        quads_reused: u64,
        samples: u64,
        substeps_total: u64,
        playhead_dt: f64,
        camera_delta: f64,
        tree_depth_max: u64,
        leaf_count: u64,
        dmin_nan_unset: u32,
        dmin_negative_floored: u32,
        stage_ms: S2StageMs,
    }

    #[derive(Deserialize)]
    struct S2StageMs {
        integrate: f64,
        reduce: f64,
        colour: f64,
        upload: f64,
        present: Option<f64>,
    }

    #[derive(Deserialize)]
    struct S2Session {
        device: Value,
        backend: Value,
        precision: Value,
        build: Value,
        display: Value,
    }

    #[derive(Deserialize)]
    struct S2HeaderLine {
        header: S2Session,
    }

    /// The dump `text` parses as §2's records, and each frame's §2 values are the fixture's (known answers), then each
    /// present stage has all four nested sections, non-empty.
    fn check_superset(text: &str, fixture: &Value) {
        let lines = lines_of(text);
        let n = lines.len();
        let head: S2HeaderLine =
            serde_json::from_str(lines[0]).expect("the header line does not parse as §2's session");
        for v in [
            &head.header.device,
            &head.header.backend,
            &head.header.precision,
            &head.header.build,
        ] {
            assert!(v.is_object(), "a §2 per-session field is not an object");
        }
        assert_eq!(
            head.header.display, fixture["header"]["display"],
            "§2's display did not come through"
        );
        let expected = fixture["frames"].as_array().expect("no frames");
        assert!(n >= 2, "the dump has no summary line");
        assert_eq!(n - 2, expected.len(), "the dump has the wrong frame count");
        assert!(!expected.is_empty(), "the dump has no frame record");
        for (line, e) in lines[1..n - 1].iter().zip(expected) {
            let f: S2Frame = serde_json::from_str(line)
                .expect("the dump does not parse as telemetry §2's frame record");
            let s = &f.stage_ms;
            let got = json!({
                "frame_ms": f.frame_ms, "quads_computed": f.quads_computed, "quads_reused": f.quads_reused,
                "samples": f.samples, "substeps_total": f.substeps_total, "playhead_dt": f.playhead_dt,
                "camera_delta": f.camera_delta, "tree_depth_max": f.tree_depth_max, "leaf_count": f.leaf_count,
                "dmin_nan_unset": f.dmin_nan_unset, "dmin_negative_floored": f.dmin_negative_floored,
                "stage_ms": { "integrate": s.integrate, "reduce": s.reduce, "colour": s.colour, "upload": s.upload,
                              "present": s.present },
            });
            for (key, value) in got.as_object().unwrap() {
                assert_eq!(value, &e[key], "§2's {key} did not come through");
            }
            let doc: Value = serde_json::from_str(line).expect("not JSON");
            for stage in FIVE {
                let st = &doc["stages"][stage];
                if st.is_null() {
                    assert!(
                        doc["stage_ms"][stage].is_null(),
                        "{stage} has a time and no sections"
                    );
                    continue;
                }
                for section in ["scopes", "gpu_passes", "allocations", "events"] {
                    assert!(
                        st[section].as_array().is_some_and(|a| !a.is_empty()),
                        "stage {stage} has no {section}"
                    );
                }
            }
        }
    }

    /// An edit of a typed trace.
    type Edit = Box<dyn Fn(&mut Trace)>;

    fn check_write_refuses(doc: &Value, what: &str) {
        // Built without the reader's checks, as a caller would build it in memory.
        let trace: Trace =
            serde_json::from_value(doc.clone()).expect("the fixture does not deserialise");
        let mut out = Vec::new();
        assert!(write(&trace, &mut out).is_err(), "the writer wrote {what}");
        assert!(
            out.is_empty(),
            "the writer failed on {what} but wrote {} bytes first",
            out.len()
        );
    }

    /// No whitespace outside a JSON string: the line is compact, not pretty-printed.
    fn is_compact(line: &str) -> bool {
        let (mut in_str, mut esc) = (false, false);
        for c in line.chars() {
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else if c == '"' {
                in_str = true;
            } else if c.is_whitespace() {
                return false;
            }
        }
        true
    }

    fn keys(v: &Value) -> BTreeSet<&str> {
        v.as_object()
            .expect("a line is not an object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    // ----- -----

    #[test]
    fn hand_written_trace_validates() {
        check_bases_accepted();
        for doc in [interactive(), batch()] {
            let text = written_text(&doc);
            assert!(
                schema_accepts_file(&text),
                "the writer's output does not validate, line by line, against the schema"
            );
        }
    }

    validation::negative_control!(
        hand_written_trace_validates,
        "a quadtree scope beside the five stages must fail validation",
        expected = "the schema rejects a top-level quadtree scope",
        check_accepted(
            &edited("/frames/0", {
                let mut f = frame(0, true, 0.0);
                f["quadtree"] =
                    json!({ "name": "quadtree", "start_ms": 0.0, "ms": 1.0, "children": [] });
                f
            }),
            "a top-level quadtree scope"
        )
    );

    #[test]
    fn exactly_the_five_at_the_top_in_order() {
        check_five_in_order(&written_text(&interactive()));
        check_five_in_order(&written_text(&batch()));
    }

    validation::negative_control!(
        exactly_the_five_at_the_top_in_order,
        "stage_ms with present written before integrate must fail the order check",
        expected = "not written in §2's order",
        check_five_in_order(concat!(
            "{}\n",
            r#"{"stage_ms":{"present":1,"integrate":1,"reduce":1,"colour":1,"upload":1},"#,
            r#""stages":{"integrate":0,"reduce":0,"colour":0,"upload":0,"present":0}}"#,
            "\n{}\n"
        ))
    );

    #[test]
    fn every_scope_under_a_stage() {
        check_every_scope_under_a_stage(&written_text(&interactive()));
        check_every_scope_under_a_stage(&written_text(&batch()));
    }

    validation::negative_control!(
        every_scope_under_a_stage,
        "a scope beside the stages must be found without a stage ancestor",
        expected = "has none of the five stages as its ancestor",
        check_every_scope_under_a_stage(&jsonl(&{
            let mut doc = interactive();
            doc["frames"][0]["quadtree"] =
                json!({ "name": "quadtree", "start_ms": 0.0, "ms": 1.0, "children": [] });
            doc
        }))
    );

    /// Every shape §5 says "is not schema v1" is rejected by both the reader and the schema.
    #[test]
    fn not_v1_is_rejected_by_both() {
        check_bases_accepted();
        let scope = json!({ "name": "quadtree", "start_ms": 0.0, "ms": 1.0, "children": [] });
        let cases: Vec<(Value, &str)> = vec![
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["quadtree"] = scope.clone();
                    d
                },
                "a top-level quadtree scope",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["scopes"] = json!([scope.clone()]);
                    d
                },
                "top-level scopes",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["stages"]["quadtree"] =
                        frame(0, true, 0.0)["stages"]["reduce"].clone();
                    d
                },
                "a sixth stage in stages",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["stage_ms"]["quadtree"] = json!(1.0);
                    d
                },
                "a sixth stage in stage_ms",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["stages"]
                        .as_object_mut()
                        .unwrap()
                        .remove("present");
                    d
                },
                "a frame with the present key missing, not null",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["stages"]["colour"]
                        .as_object_mut()
                        .unwrap()
                        .remove("events");
                    d
                },
                "a stage without events",
            ),
            (
                {
                    let mut d = interactive();
                    d["frames"][0]["stages"]["colour"]["scopes"][0]["children"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("children");
                    d
                },
                "a scope without children",
            ),
            (
                edited("/schema", json!("principia-profile-v2")),
                "another schema id",
            ),
            (
                edited("/frames/0/stage_ms/present", Value::Null),
                "present ms null, present sections not",
            ),
            (
                edited("/frames/0/stages/present", Value::Null),
                "present sections null, present ms not",
            ),
            (
                edited("/frames/0/stages/reduce/allocations/0/pool", json!("vram")),
                "a fourth pool",
            ),
            (
                edited("/header/backend/api", json!("opengl")),
                "an API §2 does not name",
            ),
            (
                edited(
                    "/header/device/memory",
                    json!({ "unified": { "bytes": 1 }, "discrete": { "vram_bytes": 1, "ram_bytes": 1 } }),
                ),
                "memory both unified and discrete",
            ),
            (
                edited("/header/device/memory", json!({ "vram_bytes": 0 })),
                "memory as a bare VRAM size",
            ),
            (
                edited("/leak_flags", json!([1])),
                "a leak flag that is not an object",
            ),
            (
                edited("/hot_paths", json!({})),
                "hot paths that are not a list",
            ),
            (
                edited("/frames/0/frame_ms", json!(-0.1)),
                "a negative frame_ms",
            ),
            (
                edited("/frames/0/camera_delta", json!(-0.1)),
                "a negative camera_delta",
            ),
            (
                edited(
                    "/frames/0/stages/integrate/scopes/0/children/0/ms",
                    json!(-1.0),
                ),
                "a negative nested scope ms",
            ),
            (
                edited(
                    "/frames/0/stages/integrate/gpu_passes/0/start_ms",
                    json!(-1.0),
                ),
                "a negative GPU pass start",
            ),
            (
                edited("/frames/0/stages/integrate/events/0/at_ms", json!(-1.0)),
                "a negative event time",
            ),
            (
                edited("/header/precision/f64_rate", json!(-0.5)),
                "a negative f64_rate",
            ),
            (
                edited("/header/display/refresh_hz", json!(-60.0)),
                "a negative refresh_hz",
            ),
            (
                edited("/header/device/cpu_cores_available", json!(1u64 << 32)),
                "cpu_cores_available at 2^32",
            ),
            (
                edited("/header/device/gpu_cores", json!(1u64 << 32)),
                "gpu_cores at 2^32",
            ),
            (
                edited("/header/display/height_px", json!(1u64 << 32)),
                "height_px at 2^32",
            ),
            (
                edited("/frames/0/tree_depth_max", json!(1u64 << 32)),
                "tree_depth_max at 2^32",
            ),
            (
                edited("/frames/0/leaf_count", json!(-1)),
                "a negative leaf_count",
            ),
            (
                edited("/frames/0/stages/upload/allocations/0/bytes", json!(1.5)),
                "a fractional size",
            ),
            (
                edited("/frames/0/stages/upload/events/0/detail", json!(3)),
                "an event detail that is not text",
            ),
        ];
        for (doc, what) in &cases {
            check_rejected(doc, what);
        }
    }

    validation::negative_control!(
        not_v1_is_rejected_by_both,
        "a valid trace must fail the rejected check",
        expected = "not v1, but the schema accepts",
        check_rejected(&interactive(), "a valid trace")
    );

    /// The edges of §5's ranges are inside them: 2^32 − 1, 2^64 − 1, 0, a negative playhead_dt.
    #[test]
    fn range_edges_are_accepted_by_both() {
        let cases: Vec<(Value, &str)> = vec![
            (
                edited("/header/device/cpu_cores_available", json!(u32::MAX)),
                "cpu_cores_available at 2^32 - 1",
            ),
            (
                edited("/header/display/width_px", json!(u32::MAX)),
                "width_px at 2^32 - 1",
            ),
            (
                edited("/frames/0/tree_depth_max", json!(u32::MAX)),
                "tree_depth_max at 2^32 - 1",
            ),
            (
                edited("/frames/0/samples", json!(u64::MAX)),
                "samples at 2^64 - 1",
            ),
            (
                edited("/frames/0/frame", json!(u64::MAX)),
                "frame at 2^64 - 1",
            ),
            (
                edited("/header/device/memory/unified/bytes", json!(u64::MAX)),
                "memory at 2^64 - 1",
            ),
            (
                edited("/frames/0/playhead_dt", json!(-1.0e6)),
                "a large negative playhead_dt",
            ),
            (edited("/frames/0/frame_ms", json!(0.0)), "a zero frame_ms"),
            (
                edited("/header/precision/f64_rate", json!(0.015625)),
                "an f64_rate",
            ),
            (
                edited("/leak_flags", json!([{ "anything": [1, 2] }, {}])),
                "leak flags of any object",
            ),
            (edited("/hot_paths", json!([])), "no hot paths, precomputed"),
            (batch(), "a batch render with present null in both"),
        ];
        for (doc, what) in &cases {
            check_accepted(doc, what);
        }
    }

    validation::negative_control!(
        range_edges_are_accepted_by_both,
        "cpu_cores_available one past its range must fail the accepted check",
        expected = "the schema rejects",
        check_accepted(
            &edited("/header/device/cpu_cores_available", json!(1u64 << 32)),
            "cpu_cores_available at 2^32"
        )
    );

    // ----- -----

    #[test]
    fn dump_parses_as_telemetry_s2_with_the_nested_sections() {
        check_superset(&written_text(&interactive()), &interactive());
        check_superset(&written_text(&batch()), &batch());
    }

    validation::negative_control!(
        dump_parses_as_telemetry_s2_with_the_nested_sections,
        "a dump without stage_ms must not parse as §2's frame record",
        expected = "does not parse as telemetry §2's frame record",
        check_superset(
            &{
                let mut doc = interactive();
                doc["frames"][0].as_object_mut().unwrap().remove("stage_ms");
                jsonl(&doc)
            },
            &interactive()
        )
    );

    // ----- the four stated exceptions, and the repeated keys that keep the last copy -----

    #[test]
    fn the_four_reader_only_exceptions() {
        let text = jsonl(&interactive());
        assert!(
            schema_accepts_file(&text) && reader_accepts(&text),
            "the unedited fixture is not accepted by both"
        );
        let cases: Vec<(String, &str)> = vec![
            // 1. a count or size written with a zero fraction
            (
                text.replacen(
                    "\"cpu_cores_available\":8",
                    "\"cpu_cores_available\":8.0",
                    1,
                ),
                "a count with a zero fraction",
            ),
            (
                text.replacen("\"dmin_nan_unset\":3", "\"dmin_nan_unset\":3.0", 1),
                "a d_min counter with a zero fraction",
            ),
            // 2. a key repeated within an object whose keys §5 lists, on each of the three lines
            (
                text.replacen(
                    "\"frame_ms\":12.5",
                    "\"frame_ms\":12.5,\"frame_ms\":12.5",
                    1,
                ),
                "a repeated frame-record key",
            ),
            (
                text.replacen(
                    "\"schema\":\"principia-profile-v1\"",
                    "\"schema\":\"principia-profile-v1\",\"schema\":\"principia-profile-v1\"",
                    1,
                ),
                "a repeated header-line key",
            ),
            (
                text.replacen(
                    "\"hot_paths\":null",
                    "\"hot_paths\":null,\"hot_paths\":null",
                    1,
                ),
                "a repeated summary-line key",
            ),
            // 3. a pool whose bytes is not the sum of its by_kind bytes
            (
                jsonl(&edited("/frames/1/live_memory/heap/bytes", json!(301))),
                "a pool bytes over its by_kind sum",
            ),
            (
                jsonl(&edited("/frames/0/live_memory/quad_cache/bytes", json!(1))),
                "an empty pool with bytes",
            ),
            // 4. two by_kind entries for one kind in a pool; two allocations for one kind and pool in a stage
            (
                jsonl(&edited(
                    "/frames/0/live_memory/heap",
                    json!({ "bytes": 300, "by_kind": [
                    { "kind": "quad", "count": 3, "bytes": 100 },
                    { "kind": "quad", "count": 2, "bytes": 200 }
                ] }),
                )),
                "a pool with two entries for one type",
            ),
            (
                jsonl(&edited(
                    "/frames/2/stages/present/allocations",
                    json!([
                        { "kind": "quad", "pool": "gpu", "count": 1, "bytes": 64 },
                        { "kind": "quad", "pool": "gpu", "count": 2, "bytes": 128 }
                    ]),
                )),
                "a stage with two entries for one kind and pool",
            ),
        ];
        for (t, what) in &cases {
            assert_ne!(t, &text, "the edit for {what} changed nothing");
            check_reader_only(t, what);
        }
    }

    validation::negative_control!(
        the_four_reader_only_exceptions,
        "a valid trace must fail the reader-only check",
        expected = "not v1, but the reader accepts",
        check_reader_only(&jsonl(&interactive()), "a valid trace")
    );

    fn check_repeats_keep_last(text: &str) {
        let trace = read(text.as_bytes()).expect("the reader rejected a repeated config key");
        assert_eq!(
            trace.header.config.get("n"),
            Some(&json!(2)),
            "the reader did not keep the last copy of config.n"
        );
        let flags = trace.leak_flags.expect("the leak flags were lost");
        assert_eq!(
            flags[0].get("a"),
            Some(&json!(2)),
            "the reader did not keep the last copy of a leak flag's key"
        );
    }

    #[test]
    fn config_and_summary_repeated_key_keeps_the_last_copy() {
        let text = jsonl(&edited("/leak_flags", json!([{ "a": 0 }])))
            .replacen("\"n\":64", "\"n\":1,\"n\":2", 1)
            .replacen("\"a\":0", "\"a\":1,\"a\":2", 1);
        assert!(
            schema_accepts_file(&text),
            "the schema rejects a repeated config or leak-flag key"
        );
        check_repeats_keep_last(&text);
    }

    validation::negative_control!(
        config_and_summary_repeated_key_keeps_the_last_copy,
        "a config whose last n is not 2 must fail",
        expected = "did not keep the last copy",
        check_repeats_keep_last(
            &jsonl(&edited("/leak_flags", json!([{ "a": 0 }])))
                .replacen("\"n\":64", "\"n\":2,\"n\":1", 1)
                .replacen("\"a\":0", "\"a\":1,\"a\":2", 1)
        )
    );

    // ----- the writer fails rather than write what the definition excludes -----

    #[test]
    fn writer_refuses_what_v1_excludes() {
        let cases: Vec<(Value, &str)> = vec![
            (
                edited("/frames/0/stage_ms/present", Value::Null),
                "present ms null with present sections",
            ),
            (
                edited("/frames/1/stages/present", Value::Null),
                "present sections null with a present ms",
            ),
            (
                edited("/frames/0/live_memory/gpu/bytes", json!(4095)),
                "a pool under its by_kind sum",
            ),
            (
                edited("/frames/0/stage_ms/upload", json!(-1.0)),
                "a negative stage ms",
            ),
            (
                edited(
                    "/frames/0/stages/present/scopes/0/children/0/start_ms",
                    json!(-1.0),
                ),
                "a negative nested start",
            ),
            (
                edited("/header/display/dpi_scale", json!(-1.0)),
                "a negative dpi_scale",
            ),
            (
                edited(
                    "/frames/2/live_memory/gpu/by_kind",
                    json!([
                        { "kind": "quad", "count": 1, "bytes": 4000 },
                        { "kind": "quad", "count": 1, "bytes": 96 }
                    ]),
                ),
                "a pool with two entries for one type, in the last frame",
            ),
            (
                edited("/frames/2/stages/upload/allocations/1/pool", json!("gpu")),
                "a stage with two entries for one kind and pool, in the last frame",
            ),
        ];
        for (doc, what) in &cases {
            check_write_refuses(doc, what);
        }
        // Non-finite values: JSON cannot hold them, so set them on the typed trace.
        let base: Trace =
            serde_json::from_value(interactive()).expect("the fixture does not deserialise");
        let non_finite: Vec<(Edit, &str)> = vec![
            (
                Box::new(|t| t.frames[0].frame_ms = f64::NAN),
                "a NaN frame_ms",
            ),
            (
                Box::new(|t| t.frames[0].playhead_dt = f64::INFINITY),
                "an infinite playhead_dt",
            ),
            (
                Box::new(|t| t.frames[0].playhead_dt = f64::NAN),
                "a NaN playhead_dt",
            ),
            (
                Box::new(|t| t.frames[1].camera_delta = f64::INFINITY),
                "an infinite camera_delta",
            ),
            (
                Box::new(|t| t.frames[0].stages.colour.events[0].at_ms = f64::NAN),
                "a NaN event time",
            ),
            (
                Box::new(|t| t.frames[0].stages.reduce.gpu_passes[0].ms = f64::INFINITY),
                "an infinite GPU pass ms",
            ),
            (
                Box::new(|t| t.header.precision.as_mut().unwrap().f64_rate = Some(f64::NAN)),
                "a NaN f64_rate",
            ),
            (
                Box::new(|t| t.header.display.as_mut().unwrap().refresh_hz = f64::INFINITY),
                "an infinite refresh_hz",
            ),
            (
                Box::new(|t| t.frames[2].frame_ms = f64::NAN),
                "a NaN frame_ms in the last frame",
            ),
        ];
        for (edit, what) in &non_finite {
            let mut t = base.clone();
            edit(&mut t);
            let mut out = Vec::new();
            assert!(write(&t, &mut out).is_err(), "the writer wrote {what}");
            assert!(
                out.is_empty(),
                "the writer failed on {what} but wrote bytes first"
            );
        }
        // And a negative playhead_dt is written: it is signed.
        let mut t = base.clone();
        t.frames[0].playhead_dt = -3.0;
        let mut out = Vec::new();
        write(&t, &mut out).expect("the writer refused a negative playhead_dt");
        assert_eq!(
            read(&out[..]).expect("the reader rejected the writer's output"),
            t,
            "the round trip changed the trace"
        );
    }

    validation::negative_control!(
        writer_refuses_what_v1_excludes,
        "a valid trace must fail the write-refuses check",
        expected = "the writer wrote",
        check_write_refuses(&interactive(), "a valid trace")
    );

    // ----- the file is JSON Lines -----

    /// What the writer writes (§5 "The file"): every line compact and ended by a newline; the header line first,
    /// exactly `schema` and `header`; one frame record per line, in the session's order; the summary line last, exactly
    /// `leak_flags` and `hot_paths`; every nullable key present; each count a JSON integer.
    fn check_written_shape(text: &str, frames: usize) {
        assert!(
            text.ends_with('\n'),
            "the writer did not end the last line with a newline"
        );
        let lines = lines_of(text);
        assert_eq!(
            lines.len(),
            frames + 2,
            "the file is not one header line, one line per frame and one summary line"
        );
        for line in &lines {
            assert!(
                !line.is_empty() && is_compact(line),
                "a line is blank or not compact: {line}"
            );
        }
        let head: Value = serde_json::from_str(lines[0]).expect("line 1 is not JSON");
        assert_eq!(
            keys(&head),
            BTreeSet::from(["schema", "header"]),
            "line 1 is not exactly schema and header"
        );
        assert_eq!(head["schema"], json!(SCHEMA_ID));
        let header = &head["header"];
        assert!(
            header.as_object().unwrap().contains_key("display"),
            "a headless run's display is missing, not null"
        );
        assert!(
            header["device"]
                .as_object()
                .unwrap()
                .contains_key("gpu_cores"),
            "gpu_cores is missing, not null"
        );
        assert!(
            header["device"]["cpu_cores_available"].is_u64(),
            "cpu_cores_available is not written as an integer"
        );
        let last: Value =
            serde_json::from_str(lines[frames + 1]).expect("the last line is not JSON");
        assert_eq!(
            keys(&last),
            BTreeSet::from(["leak_flags", "hot_paths"]),
            "the last line is not exactly leak_flags and hot_paths"
        );
        for (i, line) in lines[1..=frames].iter().enumerate() {
            let f: Value = serde_json::from_str(line).expect("a frame line is not JSON");
            assert_eq!(
                f["frame"],
                json!(i),
                "the frame lines are not in the session's order"
            );
            for key in ["stage_ms", "stages"] {
                assert!(
                    f[key].as_object().unwrap().contains_key("present"),
                    "{key}.present is missing, not null"
                );
            }
            for key in [
                "frame",
                "quads_computed",
                "samples",
                "leaf_count",
                "tree_depth_max",
                "dmin_nan_unset",
                "dmin_negative_floored",
            ] {
                assert!(f[key].is_u64(), "{key} is not written as an integer");
            }
        }
    }

    #[test]
    fn writer_writes_json_lines() {
        check_written_shape(&written_text(&batch()), 1);
        check_written_shape(&written_text(&interactive()), 3);
        // A session that recorded no frame: the header line, then the summary line.
        let mut empty = interactive();
        empty["frames"] = json!([]);
        let text = written_text(&empty);
        check_written_shape(&text, 0);
        assert!(
            schema_accepts_file(&text),
            "the schema rejects a file with no frame"
        );
    }

    validation::negative_control!(
        writer_writes_json_lines,
        "the old one-object form must fail the JSON Lines shape check",
        expected = "the file is not one header line",
        check_written_shape(&format!("{}\n", interactive()), 3)
    );

    /// Each line of the writer's output is compact: 's "one compact frame record per line", never pretty-printed.
    fn check_compact(text: &str) {
        for line in lines_of(text) {
            assert!(is_compact(line), "a line is not compact: {line}");
        }
    }

    #[test]
    fn written_lines_are_compact() {
        // Text with spaces inside strings stays compact: only whitespace outside a string counts.
        let mut doc = interactive();
        doc["header"]["build"]["commit"] = json!("a b\" c");
        check_compact(&written_text(&doc));
        check_compact(&written_text(&batch()));
    }

    validation::negative_control!(
        written_lines_are_compact,
        "a pretty-printed line, its newlines removed, must fail the compact check",
        expected = "not compact",
        check_compact(
            &placed(&interactive())
                .iter()
                .map(|(_, l)| format!(
                    "{}\n",
                    serde_json::to_string_pretty(l).unwrap().replace('\n', "")
                ))
                .collect::<String>()
        )
    );

    /// §5: "A line that is not the object its place calls for, or a blank line among them, is not schema v1." A file that
    /// ends before its summary line is not among them since it is `a_session_without_its_summary_line_reads`'s.
    /// Only the summary line may be missing: a last line that is neither the summary line nor a frame record is still
    /// not v1.
    #[test]
    fn reader_rejects_a_misplaced_blank_or_missing_line() {
        let doc = interactive();
        let text = jsonl(&doc);
        assert!(
            reader_accepts(&text),
            "the reader rejects the unedited file"
        );
        let ls: Vec<String> = placed(&doc).iter().map(|(_, l)| l.to_string()).collect();
        let (head, f0, f1, f2, summary) = (&ls[0], &ls[1], &ls[2], &ls[3], &ls[4]);
        let join = |parts: &[&str]| -> String { parts.iter().map(|p| format!("{p}\n")).collect() };
        let mut bad_last = frame(2, true, 0.0);
        bad_last["frame_ms"] = json!(-1.0);
        let bad_last = bad_last.to_string();
        // Each case, and whether the schema's per-place check rejects it too: where the lines are single objects in the
        // wrong place, or a last line that fits no place.
        let cases: Vec<(String, &str, bool)> = vec![
            (String::new(), "an empty file", false),
            (
                join(&[f0, head, f1, f2, summary]),
                "a frame before the header line",
                true,
            ),
            (
                join(&[summary, f0, f1, f2, head]),
                "the summary line first, the header last",
                true,
            ),
            (
                join(&[head, f0, f1, summary, f2]),
                "a frame after the summary line",
                true,
            ),
            (
                join(&[head, head, f0, f1, f2, summary]),
                "two header lines",
                true,
            ),
            (
                join(&[head, f0, f1, f2, summary, summary]),
                "two summary lines",
                true,
            ),
            (
                join(&[head, "", f0, f1, f2, summary]),
                "a blank line after the header",
                false,
            ),
            (
                join(&[head, f0, "", f1, f2, summary]),
                "a blank line between frames",
                false,
            ),
            (
                join(&[head, f0, f1, f2, "   ", summary]),
                "a whitespace-only line before the summary",
                false,
            ),
            (
                join(&[head, f0, f1, f2, summary, ""]),
                "a blank line after the summary line",
                false,
            ),
            (
                format!("{}\n", doc),
                "the whole trace as one object on one line",
                true,
            ),
            (
                format!("{}\n", serde_json::to_string_pretty(&doc).unwrap()),
                "the whole trace as one pretty-printed object",
                false,
            ),
            (
                join(&[head, &format!("{f0}{f1}"), f2, summary]),
                "two frame records on one line",
                false,
            ),
            (
                join(&[
                    &format!("{{\"frames\":[],{}", &head[1..]),
                    f0,
                    f1,
                    f2,
                    summary,
                ]),
                "a header line with a frames key",
                true,
            ),
            (
                join(&[
                    head,
                    f0,
                    f1,
                    f2,
                    &format!("{{\"schema\":\"principia-profile-v1\",{}", &summary[1..]),
                ]),
                "a summary line with a schema key",
                true,
            ),
            // makes only the summary line optional; these still are not v1.
            (
                join(&[head, f0, f1, ""]),
                "a blank line where the summary line would be",
                false,
            ),
            (
                join(&[head, "   "]),
                "the header line, then a whitespace-only line",
                false,
            ),
            (
                join(&[f0, f1, f2]),
                "frame records with no header line",
                true,
            ),
            (join(&[summary]), "a summary line alone", true),
            (
                join(&[head, f0, summary, f1]),
                "the summary line between frames, the file ending on a frame",
                true,
            ),
            (
                join(&[head, f0, head]),
                "a second header line where the summary line would be",
                true,
            ),
            (
                join(&[head, f0, f1, &bad_last]),
                "a session that ended before its summary line, its last frame's frame_ms negative",
                true,
            ),
        ];
        for (t, what, _) in &cases {
            check_reader_rejects_file(t, what);
        }
        for (t, what, schema_too) in &cases {
            if *schema_too {
                assert!(
                    !schema_accepts_file(t),
                    "not v1, but the schema accepts {what}"
                );
            }
        }
    }

    validation::negative_control!(
        reader_rejects_a_misplaced_blank_or_missing_line,
        "a valid JSON Lines file must fail the rejection check",
        expected = "not v1, but the reader accepts",
        check_reader_rejects_file(&jsonl(&interactive()), "a valid file")
    );

    // ----- a session that ended before its summary line -----

    /// The interactive fixture with a leak flag and a hot-path summary on its summary line, so that summaries absent for
    /// "session incomplete" cannot pass for `null` ones.
    fn summarised() -> Value {
        let mut doc = interactive();
        doc["leak_flags"] = json!([{ "growth_bytes_per_s": 1.5 }]);
        doc["hot_paths"] = json!([{ "scope": "integrate", "p95_ms": 6.0 }]);
        doc
    }

    /// The first `keep` lines of `text`, each ended by a newline: the file a session leaves when it stops there.
    fn first_lines(text: &str, keep: usize) -> String {
        lines_of(text)[..keep]
            .iter()
            .map(|l| format!("{l}\n"))
            .collect()
    }

    /// `text` without its last line: the file of a session that ended before its summary line.
    fn cut_summary(text: &str) -> String {
        first_lines(text, lines_of(text).len() - 1)
    }

    /// `text` reads as a session that ended before its summary line, holding the first `frames` of `doc`'s frames.
    /// The reader returns the header and those frames and reports `leak_flags` and `hot_paths` as absent with "session
    /// incomplete"; the schema accepts each line in the place it holds.
    fn check_incomplete(text: &str, doc: &Value, frames: usize, what: &str) {
        let got =
            read(text.as_bytes()).unwrap_or_else(|e| panic!("the reader rejects {what}: {e}"));
        let complete = read_doc(doc);
        assert!(
            got.header == complete.header,
            "{what}: the header read is not the one written"
        );
        assert!(
            got.frames[..] == complete.frames[..frames],
            "{what}: the frames read are not the first {frames} written"
        );
        for (key, absent) in [
            ("leak_flags", got.leak_flags()),
            ("hot_paths", got.hot_paths()),
        ] {
            match absent {
                Err(reason) => assert_eq!(
                    reason.to_string(),
                    "session incomplete",
                    "{what}: {key} is absent, but not with \"session incomplete\""
                ),
                Ok(entries) => panic!("{what}: {key} is present, with {} entries", entries.len()),
            }
        }
        assert!(
            got.session == Session::Incomplete,
            "{what}: the trace does not say its session is incomplete"
        );
        assert!(
            schema_accepts_file(text),
            "{what}: the schema rejects a line in the place it holds"
        );
    }

    #[test]
    fn a_session_without_its_summary_line_reads() {
        let doc = summarised();
        let full = jsonl(&doc);
        // The complete file keeps its summaries, so the absent ones below are the truncation's doing.
        let complete = read_doc(&doc);
        assert!(
            complete.session == Session::Complete
                && complete.leak_flags().is_ok_and(|f| f.len() == 1)
                && complete.hot_paths().is_ok_and(|h| h.len() == 1),
            "the complete file's summaries are not read"
        );
        let cases: Vec<(String, usize, &str)> = vec![
            (
                cut_summary(&full),
                3,
                "a session that ended before its summary line",
            ),
            (
                first_lines(&full, 2),
                1,
                "a session that crashed after its first frame",
            ),
            (
                first_lines(&full, 3),
                2,
                "a session that crashed mid-way through its frames",
            ),
            (
                first_lines(&full, 1),
                0,
                "a session that ended before its first frame: the header line alone",
            ),
        ];
        for (text, frames, what) in &cases {
            check_incomplete(text, &doc, *frames, what);
            // JSON Lines: a last line without its newline, as a still-running session's file can end.
            check_incomplete(
                text.strip_suffix('\n').unwrap(),
                &doc,
                *frames,
                &format!("{what}, without its last newline"),
            );
        }
        // A batch render's last frame, its present stage null, is a frame record in the summary line's place too.
        check_incomplete(
            &cut_summary(&jsonl(&batch())),
            &batch(),
            1,
            "a batch session that ended before its summary line",
        );
        // Summaries written as `null` are absent too, but the session is complete: not "session incomplete".
        let nulls = read_doc(&interactive());
        assert!(
            nulls.session == Session::Complete,
            "a complete file with null summaries reads as incomplete"
        );
        for (key, absent) in [
            ("leak_flags", nulls.leak_flags()),
            ("hot_paths", nulls.hot_paths()),
        ] {
            let reason = absent
                .map(|e| e.len())
                .expect_err("a null summary reads as present");
            assert_ne!(
                reason.to_string(),
                "session incomplete",
                "a complete file's null {key} is reported as \"session incomplete\""
            );
        }
    }

    validation::negative_control!(
        a_session_without_its_summary_line_reads,
        "the complete file, its summary line in place, must fail the incomplete-session check",
        expected = "is present",
        check_incomplete(&jsonl(&summarised()), &summarised(), 3, "the complete file")
    );

    /// An incomplete session's last frame, in the summary line's place, is held to every rule a frame record is, the
    /// reader-only ones included (§5's four exceptions: the schema accepts, the reader rejects).
    #[test]
    fn an_incomplete_sessions_last_frame_is_checked() {
        let text = cut_summary(&jsonl(&interactive()));
        check_incomplete(&text, &interactive(), 3, "the unedited file, cut");
        let last = lines_of(&text)[3].to_owned();
        let in_last = |from: &str, to: &str| -> String {
            let edited_last = last.replacen(from, to, 1);
            assert_ne!(edited_last, last, "the edit {from} -> {to} changed nothing");
            text.replacen(&last, &edited_last, 1)
        };
        let cases: Vec<(String, &str)> = vec![
            (
                in_last("\"dmin_nan_unset\":5", "\"dmin_nan_unset\":5.0"),
                "a counter with a zero fraction, in the last frame",
            ),
            (
                in_last("\"frame_ms\":12.5", "\"frame_ms\":12.5,\"frame_ms\":12.5"),
                "a repeated frame-record key, in the last frame",
            ),
            (
                cut_summary(&jsonl(&edited(
                    "/frames/2/live_memory/heap/bytes",
                    json!(301),
                ))),
                "a pool bytes over its by_kind sum, in the last frame",
            ),
            (
                cut_summary(&jsonl(&edited(
                    "/frames/2/live_memory/heap",
                    json!({ "bytes": 300, "by_kind": [
                    { "kind": "quad", "count": 3, "bytes": 100 },
                    { "kind": "quad", "count": 2, "bytes": 200 }
                ] }),
                ))),
                "a pool with two entries for one type, in the last frame",
            ),
            (
                cut_summary(&jsonl(&edited(
                    "/frames/2/stages/upload/allocations/1/pool",
                    json!("gpu"),
                ))),
                "a stage with two entries for one kind and pool, in the last frame",
            ),
        ];
        for (t, what) in &cases {
            check_reader_only(t, what);
        }
        // And what the schema rejects too: a range fault, a missing key, the present pair split.
        for (doc, what) in [
            (
                edited("/frames/2/frame_ms", json!(-1.0)),
                "a negative frame_ms, in the last frame",
            ),
            (
                without(interactive(), "/frames/2/leaf_count"),
                "a last frame without leaf_count",
            ),
            (
                edited("/frames/2/stage_ms/present", Value::Null),
                "present ms null with present sections, in the last frame",
            ),
        ] {
            let t = cut_summary(&jsonl(&doc));
            check_reader_rejects_file(&t, what);
            assert!(
                !schema_accepts_file(&t),
                "not v1, but the schema accepts {what}"
            );
        }
    }

    validation::negative_control!(
        an_incomplete_sessions_last_frame_is_checked,
        "an incomplete session with a valid last frame must fail the reader-only check",
        expected = "not v1, but the reader accepts",
        check_reader_only(
            &cut_summary(&jsonl(&interactive())),
            "a valid incomplete session"
        )
    );

    /// The writer refuses `trace`, an incomplete session with a summary set that has no line to go on, and writes nothing.
    fn check_incomplete_write_refused(trace: &Trace, what: &str) {
        let mut out = Vec::new();
        assert!(
            write(trace, &mut out).is_err(),
            "the writer wrote an incomplete session with {what}"
        );
        assert!(
            out.is_empty(),
            "the writer refused an incomplete session with {what} but wrote {} bytes first",
            out.len()
        );
    }

    fn summary_entries() -> Option<Vec<serde_json::Map<String, Value>>> {
        Some(vec![json!({ "p95_ms": 6.0 })
            .as_object()
            .expect("an object")
            .clone()])
    }

    /// in the writer: an incomplete session is written as the file it left, the header line and the frame lines
    /// with no summary line, and reads back as the same trace; one whose `leak_flags` or `hot_paths` is set is refused.
    #[test]
    fn writer_writes_an_incomplete_session_as_it_ended() {
        let full = jsonl(&summarised());
        for keep in [1, 2, 4] {
            let text = first_lines(&full, keep);
            let trace = read(text.as_bytes()).expect("the reader rejects an incomplete session");
            let out = written(&trace);
            assert!(
                out.ends_with('\n'),
                "the writer did not end the last line with a newline"
            );
            let parse = |t: &str| -> Vec<Value> {
                lines_of(t)
                    .iter()
                    .map(|l| serde_json::from_str(l).expect("a line is not JSON"))
                    .collect()
            };
            assert_eq!(
                parse(&out),
                parse(&text),
                "the incomplete session with {} frames is not written as the lines it left",
                keep - 1
            );
            assert!(
                read(out.as_bytes()).expect("the reader rejects the writer's output") == trace,
                "the incomplete session does not read back as the same trace"
            );
            let edits: Vec<(Edit, &str)> = vec![
                (
                    Box::new(|t| t.leak_flags = Some(Vec::new())),
                    "an empty leak_flags list",
                ),
                (
                    Box::new(|t| t.leak_flags = summary_entries()),
                    "leak_flags set, hot_paths null",
                ),
                (
                    Box::new(|t| t.hot_paths = summary_entries()),
                    "hot_paths set, leak_flags null",
                ),
                (
                    Box::new(|t| {
                        t.leak_flags = summary_entries();
                        t.hot_paths = summary_entries();
                    }),
                    "both summaries set",
                ),
            ];
            for (edit, what) in &edits {
                let mut t = trace.clone();
                edit(&mut t);
                check_incomplete_write_refused(&t, what);
            }
        }
    }

    validation::negative_control!(
        writer_writes_an_incomplete_session_as_it_ended,
        "an incomplete session with both summaries null must fail the refusal check",
        expected = "the writer wrote an incomplete session",
        check_incomplete_write_refused(
            &read(cut_summary(&jsonl(&interactive())).as_bytes()).expect("the reader rejects it"),
            "no summaries set"
        )
    );

    fn check_reads_as(text: &str, expected: &Trace, what: &str) {
        let got =
            read(text.as_bytes()).unwrap_or_else(|e| panic!("the reader rejects {what}: {e}"));
        assert_eq!(&got, expected, "the reader read {what} differently");
    }

    /// §5: "a reader also accepts a last line without [its newline], as JSON Lines allows"; a session with no
    /// frame is the header line then the summary line; frames read in the session's order.
    #[test]
    fn reader_accepts_what_json_lines_allows() {
        let doc = interactive();
        let text = jsonl(&doc);
        let expected = read_doc(&doc);
        assert_eq!(
            expected
                .frames
                .iter()
                .map(|f| (f.frame, f.dmin_nan_unset, f.dmin_negative_floored))
                .collect::<Vec<_>>(),
            vec![(0, 3, 5), (1, 4, 7), (2, 5, 9)],
            "the frames were not read in the session's order with their values"
        );
        let unterminated = text.strip_suffix('\n').unwrap();
        check_reads_as(unterminated, &expected, "a last line without its newline");
        assert!(
            schema_accepts_file(unterminated),
            "the schema rejects a last line without its newline"
        );
        // The writer's own output reads back as the same trace.
        check_reads_as(&written(&expected), &expected, "the writer's output");
        // No frame recorded.
        let mut empty = interactive();
        empty["frames"] = json!([]);
        let empty_text = jsonl(&empty);
        assert_eq!(lines_of(&empty_text).len(), 2);
        let read_empty =
            read(empty_text.as_bytes()).expect("the reader rejects a session with no frame");
        assert!(read_empty.frames.is_empty(), "frames appeared from nowhere");
        check_reads_as(
            empty_text.strip_suffix('\n').unwrap(),
            &read_empty,
            "a session with no frame, without the last newline",
        );
    }

    validation::negative_control!(
        reader_accepts_what_json_lines_allows,
        "a file with a trailing blank line must fail the accepted check",
        expected = "the reader rejects",
        check_reads_as(
            &format!("{}\n", jsonl(&interactive())),
            &read_doc(&interactive()),
            "a trailing blank line"
        )
    );

    // ----- the two d_min counters -----

    #[test]
    fn frame_record_carries_the_dmin_counters() {
        check_bases_accepted();
        for key in ["dmin_nan_unset", "dmin_negative_floored"] {
            let mut missing = interactive();
            missing["frames"][1].as_object_mut().unwrap().remove(key);
            check_rejected(&missing, &format!("a frame without {key}"));
            for (value, what) in [
                (json!(1u64 << 32), "at 2^32"),
                (json!(-1), "negative"),
                (json!(1.5), "fractional"),
                (Value::Null, "null"),
                (json!("3"), "text"),
            ] {
                check_rejected(
                    &edited(&format!("/frames/1/{key}"), value),
                    &format!("{key} {what}"),
                );
            }
            check_accepted(
                &edited(&format!("/frames/1/{key}"), json!(u32::MAX)),
                &format!("{key} at 2^32 - 1"),
            );
            check_accepted(
                &edited(&format!("/frames/1/{key}"), json!(0)),
                &format!("{key} at 0"),
            );
            // The edge value survives the writer, as an integer.
            let trace = read_doc(&edited(&format!("/frames/1/{key}"), json!(u32::MAX)));
            let text = written(&trace);
            let line: Value = serde_json::from_str(lines_of(&text)[2]).unwrap();
            assert_eq!(
                line[key],
                json!(u32::MAX),
                "the writer did not write {key} at 2^32 - 1"
            );
        }
    }

    validation::negative_control!(
        frame_record_carries_the_dmin_counters,
        "a counter at 2^32 must fail the accepted check",
        expected = "the schema rejects",
        check_accepted(
            &edited("/frames/1/dmin_negative_floored", json!(1u64 << 32)),
            "dmin_negative_floored at 2^32"
        )
    );

    // ----- "one entry for each type" (by_kind) and "one entry per kind and pool" (allocations) -----

    fn check_duplicate_refused(doc: &Value, what: &str) {
        assert!(
            !reader_accepts(&jsonl(doc)),
            "not v1, but the reader accepts {what}"
        );
        check_write_refuses(doc, what);
    }

    #[test]
    fn by_kind_has_one_entry_per_type() {
        // Two `quad` entries in one pool, the bytes still the sum: §5 gives the pool one entry for each type.
        let doc = edited(
            "/frames/0/live_memory/heap",
            json!({ "bytes": 300, "by_kind": [
            { "kind": "quad", "count": 3, "bytes": 100 },
            { "kind": "quad", "count": 2, "bytes": 200 }
        ] }),
        );
        check_duplicate_refused(&doc, "a pool with two entries for one type");
        // The same type in two pools is one entry in each: accepted (the fixture has `quad` in heap and gpu).
        check_accepted(&interactive(), "one type in two pools");
    }

    validation::negative_control!(
        by_kind_has_one_entry_per_type,
        "a pool with one entry per type must fail the duplicate check",
        expected = "not v1, but the reader accepts",
        check_duplicate_refused(&interactive(), "one entry per type")
    );

    #[test]
    fn allocations_have_one_entry_per_kind_and_pool() {
        let doc = edited(
            "/frames/0/stages/reduce/allocations",
            json!([
                { "kind": "quad", "pool": "gpu", "count": 1, "bytes": 64 },
                { "kind": "quad", "pool": "gpu", "count": 2, "bytes": 128 }
            ]),
        );
        check_duplicate_refused(&doc, "a stage with two entries for one kind and pool");
        // One kind in two pools is two entries, one per pool: accepted (the fixture has each buffer in gpu and heap).
        check_accepted(&interactive(), "one kind in two pools");
    }

    validation::negative_control!(
        allocations_have_one_entry_per_kind_and_pool,
        "one entry per kind and pool must fail the duplicate check",
        expected = "not v1, but the reader accepts",
        check_duplicate_refused(&interactive(), "one entry per kind and pool")
    );

    // ----- "all required: an absent value is `null`, never a missing key" -----

    /// Removes the key at `pointer` (its last segment) from its parent object.
    fn without(mut doc: Value, pointer: &str) -> Value {
        let (parent, key) = pointer.rsplit_once('/').expect("not a pointer");
        let parent = if parent.is_empty() {
            Some(&mut doc)
        } else {
            doc.pointer_mut(parent)
        };
        parent
            .and_then(Value::as_object_mut)
            .unwrap_or_else(|| panic!("the fixture has no parent for {pointer}"))
            .remove(key)
            .unwrap_or_else(|| panic!("the fixture has no {pointer}"));
        doc
    }

    #[test]
    fn a_nullable_key_missing_is_not_v1() {
        check_bases_accepted();
        // Each key §5 allows to be null, removed instead: the schema requires it, and so must the reader, or a file the
        // reader accepts does not validate against the schema.
        let cases: Vec<(Value, &str)> = vec![
            (
                without(interactive(), "/header/display"),
                "header.display missing",
            ),
            (
                without(interactive(), "/header/device/gpu_cores"),
                "device.gpu_cores missing",
            ),
            (
                without(interactive(), "/header/precision/f64_rate"),
                "precision.f64_rate missing",
            ),
            (
                without(interactive(), "/leak_flags"),
                "the summary line's leak_flags missing",
            ),
            (
                without(interactive(), "/hot_paths"),
                "the summary line's hot_paths missing",
            ),
            (
                without(interactive(), "/frames/0/stages/colour/events/0/detail"),
                "an event's detail missing",
            ),
            (
                without(
                    without(batch(), "/frames/0/stage_ms/present"),
                    "/frames/0/stages/present",
                ),
                "a batch frame's stage_ms.present and stages.present both missing",
            ),
        ];
        for (doc, what) in &cases {
            check_rejected(doc, what);
        }
    }

    validation::negative_control!(
        a_nullable_key_missing_is_not_v1,
        "a valid batch trace, every null key present, must fail the rejected check",
        expected = "not v1, but the schema accepts",
        check_rejected(&batch(), "a valid batch trace")
    );

    // ----- `read` and `write`'s documented contract: "An error names the line, from 1" -----

    /// The error for a file whose only fault is on line `line` names that line and the key at fault.
    fn check_error_names(message: &str, line: usize, key: &str) {
        assert!(
            message.contains(&format!("line {line}")) && message.contains(key),
            "the error does not name line {line} and {key}: {message:?}"
        );
    }

    #[test]
    fn an_error_names_the_line() {
        // The reader: a range fault, and a missing key, each in the third frame record, line 4 of the file.
        let err = read(jsonl(&edited("/frames/2/frame_ms", json!(-1.0))).as_bytes())
            .expect_err("the reader accepted a negative frame_ms");
        check_error_names(&err.to_string(), 4, "frame_ms");
        let err = read(jsonl(&without(interactive(), "/frames/2/leaf_count")).as_bytes())
            .expect_err("the reader accepted a frame without leaf_count");
        check_error_names(&err.to_string(), 4, "leaf_count");
        // The writer: a fault in the second frame record, which it would write on line 3.
        let mut trace = read_doc(&interactive());
        trace.frames[1].frame_ms = f64::NAN;
        let err = write(&trace, &mut Vec::new()).expect_err("the writer wrote a NaN frame_ms");
        check_error_names(&err.to_string(), 3, "frame_ms");
    }

    validation::negative_control!(
        an_error_names_the_line,
        "a fault on line 4 must not be reported as line 2",
        expected = "the error does not name line 2",
        {
            let err = read(jsonl(&edited("/frames/2/frame_ms", json!(-1.0))).as_bytes())
                .expect_err("the reader accepted a negative frame_ms");
            check_error_names(&err.to_string(), 2, "frame_ms");
        }
    );

    // ----- through `Trace`'s own serde form (not the file) -----

    /// `Trace`'s own serde form (its doc: "one object with the five keys (and `session` when incomplete)"): a complete
    /// trace is the five keys, and an incomplete one keeps its incompleteness through the form, so a trace passed on in it
    /// still reports its summaries absent with "session incomplete", not as `null` ones.
    fn check_serde_form_keeps_the_session(complete: &Trace, incomplete: &Trace) {
        let form = serde_json::to_value(complete).expect("the complete trace does not serialise");
        assert_eq!(
            keys(&form),
            BTreeSet::from(["schema", "header", "frames", "leak_flags", "hot_paths"]),
            "a complete trace's serde form is not the five keys"
        );
        let back: Trace =
            serde_json::from_value(form).expect("the complete trace's form does not deserialise");
        assert!(
            &back == complete,
            "the complete trace changed through its serde form"
        );
        let form =
            serde_json::to_value(incomplete).expect("the incomplete trace does not serialise");
        let back: Trace =
            serde_json::from_value(form).expect("the incomplete trace's form does not deserialise");
        assert!(
            back.session == Session::Incomplete
                && back
                    .leak_flags()
                    .is_err_and(|r| r.to_string() == "session incomplete")
                && back
                    .hot_paths()
                    .is_err_and(|r| r.to_string() == "session incomplete"),
            "an incomplete trace lost its incompleteness through its serde form"
        );
        assert!(
            &back == incomplete,
            "the incomplete trace changed through its serde form"
        );
    }

    #[test]
    fn serde_form_keeps_the_session() {
        let complete = read_doc(&interactive());
        let incomplete =
            read(cut_summary(&jsonl(&interactive())).as_bytes()).expect("the reader rejects it");
        check_serde_form_keeps_the_session(&complete, &incomplete);
    }

    validation::negative_control!(
        serde_form_keeps_the_session,
        "a complete trace given as the incomplete one must fail the session check",
        expected = "lost its incompleteness",
        {
            let complete = read_doc(&interactive());
            check_serde_form_keeps_the_session(&complete, &complete)
        }
    );

    // ----- a last line cut off before its newline -----

    /// The file a session leaves when it stops `cut` bytes into line `keep` (counted from 0) of `text`: the first `keep`
    /// lines, each ended by its newline, then the first `cut` bytes of the next line with no newline after them.
    fn cut_into(text: &str, keep: usize, cut: usize) -> Vec<u8> {
        let next = lines_of(text)[keep].as_bytes();
        assert!(
            cut > 0 && cut < next.len(),
            "a cut of {cut} bytes is not inside a line of {} bytes",
            next.len()
        );
        let mut out = first_lines(text, keep).into_bytes();
        out.extend_from_slice(&next[..cut]);
        out
    }

    /// `bytes` reads as the lines before its cut-off last line, holding the first `frames` of `doc`'s frames: the
    /// cut-off line is dropped and `dropped` bytes are stated, the session is incomplete, and `leak_flags` and `hot_paths`
    /// are absent with "session incomplete". Apart from the count, the trace is the one the kept lines alone read as.
    fn check_cut_off(bytes: &[u8], doc: &Value, frames: usize, dropped: usize, what: &str) {
        let got = read(bytes).unwrap_or_else(|e| panic!("the reader rejects {what}: {e}"));
        assert_eq!(
            got.dropped_bytes, dropped as u64,
            "{what}: dropped_bytes is not the {dropped} bytes cut off"
        );
        assert!(
            got.session == Session::Incomplete,
            "{what}: the trace does not say its session is incomplete"
        );
        let complete = read_doc(doc);
        assert!(
            got.header == complete.header,
            "{what}: the header read is not the one written"
        );
        assert!(
            got.frames[..] == complete.frames[..frames],
            "{what}: the frames read are not the first {frames} written"
        );
        for (key, absent) in [
            ("leak_flags", got.leak_flags()),
            ("hot_paths", got.hot_paths()),
        ] {
            match absent {
                Err(reason) => assert_eq!(
                    reason.to_string(),
                    "session incomplete",
                    "{what}: {key} is absent, but not with \"session incomplete\""
                ),
                Ok(entries) => panic!("{what}: {key} is present, with {} entries", entries.len()),
            }
        }
        let kept = &bytes[..bytes.len() - dropped];
        let alone =
            read(kept).unwrap_or_else(|e| panic!("{what}: the kept lines alone do not read: {e}"));
        let mut same = got.clone();
        same.dropped_bytes = 0;
        assert!(
            same == alone,
            "{what}: the trace is not the one its kept lines alone read as"
        );
    }

    /// The summarised fixture with a multi-byte character in its second frame, so a cut can fall inside one.
    fn multibyte() -> Value {
        let mut doc = summarised();
        doc["frames"][1]["stages"]["integrate"]["events"][1]["detail"] = json!("naïve – 日本");
        doc
    }

    #[test]
    fn r299_a_cut_off_last_line_is_dropped() {
        let doc = summarised();
        let full = jsonl(&doc);
        let lines = lines_of(&full);
        assert_eq!(
            lines.len(),
            5,
            "the fixture is not a header, three frames and a summary line"
        );
        // Cut into each line after the header (a frame record, or the summary line) at every byte inside it: the lines
        // before the cut are the trace, header plus `keep - 1` frames.
        for (keep, line) in lines.iter().enumerate().skip(1) {
            let len = line.len();
            let what = format!("a file cut inside line {}", keep + 1);
            assert!(
                schema_accepts_file(&first_lines(&full, keep)),
                "{what}: the schema rejects the kept lines"
            );
            for cut in 1..len {
                check_cut_off(
                    &cut_into(&full, keep, cut),
                    &doc,
                    keep - 1,
                    cut,
                    &format!("{what}, {cut} of its {len} bytes"),
                );
            }
        }
        // A batch session, headless, cut inside its only frame and inside its summary line.
        let b = jsonl(&batch());
        check_cut_off(
            &cut_into(&b, 1, 40),
            &batch(),
            0,
            40,
            "a batch file cut inside its frame",
        );
        check_cut_off(
            &cut_into(&b, 2, 5),
            &batch(),
            1,
            5,
            "a batch file cut inside its summary line",
        );
        // A cut inside a multi-byte character: the count is in bytes, and the piece is not UTF-8.
        let doc = multibyte();
        let full = jsonl(&doc);
        let line = lines_of(&full)[2];
        let at = line
            .find('日')
            .expect("the fixture has no multi-byte character")
            + 1;
        let bytes = cut_into(&full, 2, at);
        assert!(
            std::str::from_utf8(&bytes).is_err(),
            "the cut does not fall inside the character"
        );
        check_cut_off(
            &bytes,
            &doc,
            1,
            at,
            "a file cut inside a multi-byte character",
        );
        // The same frame line whole reads with its character.
        let whole = read(first_lines(&full, 3).as_bytes())
            .expect("the reader rejects the multi-byte frame");
        assert_eq!(whole.frames.len(), 2, "the multi-byte frame is not read");
        assert_eq!(
            whole.dropped_bytes, 0,
            "bytes are dropped from a whole file"
        );
    }

    validation::negative_control!(
    r299_a_cut_off_last_line_is_dropped,
    "a last line with no newline that is whole must fail the dropped check: it is read, not dropped",
    expected = "dropped_bytes is not",
    {
        let full = jsonl(&summarised());
        let len = lines_of(&full)[2].len();
        let text = first_lines(&full, 3);
        check_cut_off(
            text.strip_suffix('\n').unwrap().as_bytes(),
            &summarised(),
            1,
            len,
            "a whole frame line without its newline",
        )
    }
);

    /// a last line with no newline that is one complete JSON value was written whole, and is read as any last line
    /// is (the rules unchanged): nothing is dropped.
    #[test]
    fn r299_an_unterminated_last_line_that_parses_is_read() {
        let doc = summarised();
        let full = jsonl(&doc);
        let complete = read(full.strip_suffix('\n').unwrap().as_bytes())
            .expect("the reader rejects a complete file without its last newline");
        assert!(
            complete.session == Session::Complete && complete.dropped_bytes == 0,
            "a complete file without its last newline is not read as complete, nothing dropped"
        );
        assert!(
            complete.leak_flags().is_ok_and(|f| f.len() == 1)
                && complete.hot_paths().is_ok_and(|h| h.len() == 1),
            "the unterminated summary line is not read"
        );
        for (keep, frames, what) in [
            (4, 3, "an unterminated last frame"),
            (2, 1, "an unterminated first frame"),
            (1, 0, "an unterminated header line alone"),
        ] {
            let text = first_lines(&full, keep);
            let got = read(text.strip_suffix('\n').unwrap().as_bytes())
                .unwrap_or_else(|e| panic!("the reader rejects {what}: {e}"));
            assert_eq!(
                got.dropped_bytes, 0,
                "{what}: bytes were dropped from a whole line"
            );
            check_incomplete(text.strip_suffix('\n').unwrap(), &doc, frames, what);
        }
        // Complete JSON that is not the object its place calls for is an error, not a cut-off line to drop.
        let head = lines_of(&full)[0].to_owned();
        let f0 = lines_of(&full)[1].to_owned();
        let mut bad = frame(1, true, 0.0);
        bad["frame_ms"] = json!(-1.0);
        let mut extra = frame(1, true, 0.0);
        extra["quadtree"] = json!(1);
        for (last, what) in [
            ("{\"foo\":1}".to_owned(), "an unknown object"),
            ("[1,2]".to_owned(), "an array"),
            ("123".to_owned(), "a number"),
            ("null".to_owned(), "null"),
            ("\"text\"".to_owned(), "a string"),
            (bad.to_string(), "a frame with a negative frame_ms"),
            (extra.to_string(), "a frame with a key outside v1"),
            (head.clone(), "a second header line"),
        ] {
            let text = format!("{head}\n{f0}\n{last}");
            check_reader_rejects_file(&text, &format!("{what} as the unterminated last line"));
        }
    }

    validation::negative_control!(
        r299_an_unterminated_last_line_that_parses_is_read,
        "an unterminated valid frame must fail the rejection check",
        expected = "not v1, but the reader accepts",
        {
            let full = jsonl(&summarised());
            check_reader_rejects_file(
                first_lines(&full, 3).strip_suffix('\n').unwrap(),
                "an unterminated valid frame",
            )
        }
    );

    /// The reader rejects `bytes`.
    fn check_bytes_rejected(bytes: &[u8], what: &str) {
        assert!(
            read(bytes).is_err(),
            "not v1, but the reader accepts {what}"
        );
    }

    /// telemetry §5: a line ending in a newline that is not the object its place calls for is an error wherever
    /// it is, the same cut-off piece included; a cut-off line after the summary line is dropped, the summary line and the
    /// frames kept and the session complete; a file whose only line is cut off has no header line, and the
    /// error states the bytes.
    #[test]
    fn r299_a_malformed_line_ending_in_a_newline_is_an_error() {
        let doc = summarised();
        let full = jsonl(&doc);
        let lines = lines_of(&full);
        for keep in 1..lines.len() {
            let len = lines[keep].len();
            for cut in [1, len / 2, len - 1] {
                let piece = cut_into(&full, keep, cut);
                // The cut-off piece ended by a newline, at the end of the file.
                let mut ended = piece.clone();
                ended.push(b'\n');
                check_bytes_rejected(
                    &ended,
                    &format!(
                        "line {} cut at {cut} bytes and ended by a newline",
                        keep + 1
                    ),
                );
                // The same piece, ended by a newline, with the lines that followed it after.
                let mut mid = ended.clone();
                for l in &lines[keep + 1..] {
                    mid.extend_from_slice(l.as_bytes());
                    mid.push(b'\n');
                }
                check_bytes_rejected(
                    &mid,
                    &format!(
                        "line {} cut at {cut} bytes with the rest of the file after it",
                        keep + 1
                    ),
                );
                // Two cut-off pieces: only the last can be dropped, and the first ends in a newline.
                let mut two = ended.clone();
                two.extend_from_slice(&lines[lines.len() - 1].as_bytes()[..3]);
                check_bytes_rejected(
                    &two,
                    &format!("line {} cut, then another cut line", keep + 1),
                );
            }
        }
        // A cut-off line after the summary line is dropped and its bytes stated; the header line, the frames and the
        // summary line are kept, and the session is complete.
        let mut after = full.clone().into_bytes();
        after.extend_from_slice(&lines[1].as_bytes()[..20]);
        let got = read(&after[..]).unwrap_or_else(|e| {
            panic!("the reader rejects a cut-off frame line after the summary line: {e}")
        });
        let mut whole = got.clone();
        whole.dropped_bytes = 0;
        assert!(
        got.session == Session::Complete && got.dropped_bytes == 20 && whole == read_doc(&doc),
        "a cut-off frame line after the summary line does not read as the complete trace with its 20 bytes dropped"
    );
        // The line before a cut-off line holds a frame's place and is held to a frame's rules.
        let mut bad = frame(1, true, 0.0);
        bad["frame_ms"] = json!(-1.0);
        let mut before_bad = format!("{}\n{}\n{bad}\n", lines[0], lines[1]).into_bytes();
        before_bad.extend_from_slice(&lines[3].as_bytes()[..30]);
        check_bytes_rejected(
            &before_bad,
            "a cut-off line after a frame with a negative frame_ms",
        );
        let mut before_blank = format!("{}\n{}\n\n", lines[0], lines[1]).into_bytes();
        before_blank.extend_from_slice(&lines[2].as_bytes()[..30]);
        check_bytes_rejected(&before_blank, "a cut-off line after a blank line");
        // A file whose only line is a cut-off header line: an error, as an empty file is, stating the bytes.
        let cut = 37;
        let only = cut_into(&full, 0, cut);
        match read(&only[..]) {
            Ok(_) => {
                panic!("not v1, but the reader accepts a file whose only line is a cut-off header line")
            }
            Err(e) => assert!(
                e.to_string().contains(&cut.to_string()),
                "the error for a cut-off header line does not state its {cut} bytes: {e}"
            ),
        }
        let mut only_ended = only.clone();
        only_ended.push(b'\n');
        check_bytes_rejected(&only_ended, "a cut-off header line ended by a newline");
        // A cut-off header line followed by frames, the header ended by a newline.
        let mut head_cut = only_ended;
        for l in &lines[1..] {
            head_cut.extend_from_slice(l.as_bytes());
            head_cut.push(b'\n');
        }
        check_bytes_rejected(&head_cut, "a cut-off header line with the frames after it");
    }

    validation::negative_control!(
    r299_a_malformed_line_ending_in_a_newline_is_an_error,
    "a cut-off last line with no newline must fail the rejection check: it is dropped, not an error",
    expected = "not v1, but the reader accepts",
    {
        let full = jsonl(&summarised());
        check_bytes_rejected(&cut_into(&full, 2, 50), "a cut-off last line")
    }
);
}

/// The streaming profile writer: flush policy, refusals and equality with the whole-file writer.
/// - over a writer that records its flushes and a clock the test drives, with the policy (every 60 frames or 1 s,
///   whichever comes first): the header line is flushed when written; frame lines are flushed at the 60th frame since
///   the last flush, or once 1 s has passed since it, never later; each flush leaves whole lines; the summary line is
///   written last and flushed;
/// - the stream refuses what `profile::write` refuses, with the same error, naming the same line ("An error names the
///   line, from 1"), and writes nothing of a refused header or frame;
/// - a finished stream is the file `profile::write` writes for the same trace.
///
/// The header and frame are hand-written from §5, key for key, so the writer is tested on input it did not produce.
/// Each test has its negative control.
mod profile_stream {
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use crate::contract::profile::{
        self, Flush, FrameRecord, SchemaId, Session, SessionHeader, Stream, Trace,
    };
    use serde_json::{json, Value};

    /// the flush, from the ruling's text: every 60 frames or 1 s, whichever comes first.
    const R341: Flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// One stage's nested sections (§5), with known values.
    fn sections(name: &str) -> Value {
        json!({
            "scopes": [{ "name": name, "start_ms": 0.0, "ms": 0.5, "children": [] }],
            "gpu_passes": [],
            "allocations": [{ "kind": "buffer", "pool": "heap", "count": 1, "bytes": 64 }],
            "events": [{ "name": "done", "at_ms": 0.5, "detail": null }]
        })
    }

    /// A batch-render frame record (§5, §5.5: no present stage), hand-filled.
    fn frame_value(index: u64, frame_ms: f64) -> Value {
        json!({
            "frame": index, "frame_ms": frame_ms, "quads_computed": 4, "quads_reused": 12, "samples": 4096,
            "substeps_total": 777, "playhead_dt": 0.25, "camera_delta": 0.0, "tree_depth_max": 3, "leaf_count": 16,
            "dmin_nan_unset": 1, "dmin_negative_floored": 2,
            "stage_ms": { "integrate": 1.0, "reduce": 0.5, "colour": 0.25, "upload": 0.125, "present": null },
            "stages": {
                "integrate": sections("dispatch"), "reduce": sections("reduction"), "colour": sections("stain"),
                "upload": sections("upload"), "present": null
            },
            "live_memory": {
                "heap": { "bytes": 64, "by_kind": [{ "kind": "buffer", "count": 1, "bytes": 64 }] },
                "gpu": { "bytes": 0, "by_kind": [] },
                "quad_cache": { "bytes": 0, "by_kind": [] }
            }
        })
    }

    /// A no-GPU header line (§5), hand-filled.
    fn header_line() -> Value {
        json!({
            "schema": "principia-profile-v1",
            "header": {
                "device": { "gpu": null, "cpu": "test cpu", "cpu_cores_available": 4, "cpu_cores_total": null,
                            "gpu_cores": null, "memory": null },
                "backend": { "api": "none", "driver": null },
                "precision": null,
                "fast_math": { "setting": "off", "compiled": null },
                "build": { "commit": "0123abc", "profile": "dev", "features": [] },
                "display": null,
                "config": { "scenario": "test", "frames": 3 }
            }
        })
    }

    /// The fixture's header and a frame record, through the reader.
    fn sample() -> (SessionHeader, FrameRecord) {
        let text = format!("{}\n{}\n", header_line(), frame_value(0, 2.5));
        let mut trace =
            profile::read(text.as_bytes()).expect("the hand-written fixture does not read");
        let frame = trace.frames.pop().expect("the fixture has no frame");
        (trace.header, frame)
    }

    fn numbered(frame: &FrameRecord, i: u64) -> FrameRecord {
        FrameRecord {
            frame: i,
            ..frame.clone()
        }
    }

    /// A writer that keeps its bytes and, at each flush, how many bytes it held then.
    #[derive(Clone, Default)]
    struct Spy(Rc<RefCell<(Vec<u8>, Vec<usize>)>>);

    impl Spy {
        fn flushes(&self) -> Vec<usize> {
            self.0.borrow().1.clone()
        }
        fn bytes(&self) -> Vec<u8> {
            self.0.borrow().0.clone()
        }
        /// The whole lines held at each flush.
        fn flushed_lines(&self) -> Vec<usize> {
            let held = self.0.borrow();
            held.1
                .iter()
                .map(|&n| held.0[..n].iter().filter(|b| **b == b'\n').count())
                .collect()
        }
    }

    impl Write for Spy {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().0.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            let mut held = self.0.borrow_mut();
            let n = held.0.len();
            held.1.push(n);
            Ok(())
        }
    }

    /// Streams frame `i` at `t0 + at[i]` (offsets from the header's flush), then the summary line; the whole lines held
    /// at each flush.
    fn flushed_lines(flush: Flush, at: &[Duration]) -> Vec<usize> {
        let (header, frame) = sample();
        let spy = Spy::default();
        let t0 = Instant::now();
        let mut stream =
            Stream::start(spy.clone(), &header, flush, t0).expect("the header is refused");
        for (i, offset) in at.iter().enumerate() {
            stream
                .frame(&numbered(&frame, i as u64), t0 + *offset)
                .expect("a frame is refused");
        }
        stream.finish(&None, &None).expect("the summary is refused");
        spy.flushed_lines()
    }

    /// The lines held at each flush for `n` frames all at the header's instant: the header (line 1), every 60th frame
    /// since the last flush (lines 61, 121,...), and the summary line (n + 2).
    fn by_count(n: usize) -> Vec<usize> {
        let mut want = vec![1];
        want.extend((1..=n / 60).map(|k| 1 + 60 * k));
        want.push(n + 2);
        want
    }

    /// The count rule at and around its edges, the clock held still: 0 frames (header and summary only), 1, 59, 60, 61,
    /// 119, 120, 121 and 300 ("flushed at the 60th frame since the last flush").
    fn check_count_rule(flush: Flush) {
        for n in [0usize, 1, 59, 60, 61, 119, 120, 121, 300] {
            let got = flushed_lines(flush, &vec![Duration::ZERO; n]);
            let want = by_count(n);
            assert_eq!(
                got, want,
                "count rule: {n} frames flushed at lines {got:?}, not {want:?}"
            );
        }
    }

    #[test]
    fn stream_count_rule_at_its_edges() {
        check_count_rule(R341);
    }

    validation::negative_control!(
        stream_count_rule_at_its_edges,
        "a policy flushing every 120 frames must fail the count rule",
        expected = "count rule:",
        check_count_rule(Flush {
            frames: 120,
            ..R341
        })
    );

    /// The clock rule at its edge: 999 ms after the last flush is not yet 1 s, 1000 ms is ("once 1 s has passed"); the
    /// clock counts from the last flush, the header's or a count flush; a slow frame flushes alone.
    fn check_clock_rule(flush: Flush) {
        let got = flushed_lines(flush, &[ms(999), ms(1000)]);
        assert_eq!(got, [1, 3, 4], "clock rule: 999/1000 ms flushed at {got:?}");
        let got = flushed_lines(flush, &[ms(1500)]);
        assert_eq!(
            got,
            [1, 2, 3],
            "clock rule: a late first frame flushed at {got:?}"
        );
        // 60 frames at 10 ms flush by count (line 61); the clock then counts from 10 ms: 1009 ms holds, 1010 ms flushes.
        let mut at = vec![ms(10); 60];
        at.extend([ms(1009), ms(1010)]);
        let got = flushed_lines(flush, &at);
        assert_eq!(
            got,
            [1, 61, 63, 64],
            "clock rule: after a count flush, flushed at {got:?}"
        );
        // Frames 400 ms apart: the clock flushes at 1.2 s (frame 3, line 4) and at 2.4 s (frame 6, line 7).
        let at: Vec<Duration> = (1..=7).map(|k| ms(400 * k)).collect();
        let got = flushed_lines(flush, &at);
        assert_eq!(
            got,
            [1, 4, 7, 9],
            "clock rule: 400 ms frames flushed at {got:?}"
        );
    }

    #[test]
    fn stream_clock_rule_at_its_edge() {
        check_clock_rule(R341);
    }

    validation::negative_control!(
        stream_clock_rule_at_its_edge,
        "a policy flushing only after 1.001 s must fail the clock rule",
        expected = "clock rule:",
        check_clock_rule(Flush {
            interval: ms(1001),
            ..R341
        })
    );

    /// A small deterministic generator (xorshift64), so each run is reproducible from its seed.
    struct Gen(u64);

    impl Gen {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// "Never later" over random frame timings (mostly 0–40 ms apart, some up to 700 ms, a few after a pause over 1 s):
    /// after each frame is written, either a flush has just happened, or fewer than 60 frame lines are unflushed and less
    /// than 1 s has passed since the last flush. Every flush leaves whole lines, so a crash loses only whole frames since
    /// the last flush; the summary line's flush comes last; the file reads as a complete session.
    fn check_never_later(flush: Flush) {
        let (header, frame) = sample();
        for seed in 1..=20u64 {
            let mut gen = Gen(0x9E37_79B9_7F4A_7C15 ^ seed);
            let spy = Spy::default();
            let t0 = Instant::now();
            let mut stream =
                Stream::start(spy.clone(), &header, flush, t0).expect("the header is refused");
            let (mut now, mut last_flush, mut unflushed) = (t0, t0, 0u32);
            for i in 0..600u64 {
                let gap = match gen.next() % 100 {
                    0..=79 => gen.next() % 41,
                    80..=96 => gen.next() % 701,
                    _ => 1000 + gen.next() % 600,
                };
                now += ms(gap);
                let before = spy.flushes().len();
                stream
                    .frame(&numbered(&frame, i), now)
                    .expect("a frame is refused");
                unflushed += 1;
                if spy.flushes().len() > before {
                    unflushed = 0;
                    last_flush = now;
                } else {
                    assert!(
                    unflushed < 60 && now.duration_since(last_flush) < Duration::from_secs(1),
                    "flushed later than the flush policy allows: seed {seed}, frame {i}: {unflushed} frame lines unflushed, \
                     {:?} since the last flush",
                    now.duration_since(last_flush)
                );
                }
            }
            stream.finish(&None, &None).expect("the summary is refused");
            let bytes = spy.bytes();
            let flushes = spy.flushes();
            for &n in &flushes {
                assert!(
                    n > 0 && bytes[n - 1] == b'\n',
                    "seed {seed}: a flush at byte {n} left a partial line"
                );
            }
            assert_eq!(
                flushes.last(),
                Some(&bytes.len()),
                "seed {seed}: the summary line was not flushed last"
            );
            let trace = profile::read(bytes.as_slice()).expect("the streamed trace does not read");
            assert_eq!(trace.session, Session::Complete);
            assert_eq!(trace.frames.len(), 600);
        }
    }

    #[test]
    fn stream_never_flushes_later() {
        check_never_later(R341);
    }

    validation::negative_control!(
        stream_never_flushes_later,
        "a policy of every 90 frames or 1.5 s must be caught flushing later",
        expected = "flushed later than the flush policy allows",
        check_never_later(Flush {
            frames: 90,
            interval: ms(1500)
        })
    );

    /// The trace `profile::write` would be given for the same header and frames.
    fn trace_of(header: &SessionHeader, frames: Vec<FrameRecord>) -> Trace {
        Trace {
            schema: SchemaId::V1,
            header: header.clone(),
            frames,
            leak_flags: None,
            hot_paths: None,
            session: Session::Complete,
            dropped_bytes: 0,
        }
    }

    /// A frame refused after `before` good ones (a negative `frame_ms`: "a number ≥ 0", §5) is refused by the stream with
    /// the error `profile::write` gives for the same frames, naming the same line, frame i on line i + 2; nothing of it is
    /// written, and the lines before it stand.
    fn check_frame_refusal(bad_ms: f64) {
        let (header, frame) = sample();
        for before in [0u64, 1, 3, 64] {
            let good: Vec<FrameRecord> = (0..before).map(|i| numbered(&frame, i)).collect();
            let bad = FrameRecord {
                frame_ms: bad_ms,
                ..numbered(&frame, before)
            };
            let spy = Spy::default();
            let t0 = Instant::now();
            let mut stream =
                Stream::start(spy.clone(), &header, R341, t0).expect("the header is refused");
            for f in &good {
                stream.frame(f, t0).expect("a good frame is refused");
            }
            let held = spy.bytes();
            let streamed = stream.frame(&bad, t0);
            let mut frames = good.clone();
            frames.push(bad.clone());
            let written = profile::write(&trace_of(&header, frames), io::sink());
            let (Err(s), Err(w)) = (&streamed, &written) else {
                panic!(
                "refusal: after {before} frames, frame_ms {bad_ms} was not refused by both (stream {}, write {})",
                streamed.is_err(),
                written.is_err()
            );
            };
            assert_eq!(
                s.to_string(),
                w.to_string(),
                "refusal: the stream's error is not write's"
            );
            assert!(
                s.to_string().contains(&format!("line {}", before + 2)),
                "refusal: the error {s} does not name line {}",
                before + 2
            );
            assert_eq!(
                spy.bytes(),
                held,
                "refusal: part of a refused frame was written"
            );
        }
    }

    #[test]
    fn stream_refuses_a_frame_as_write_does() {
        check_frame_refusal(-0.5);
    }

    validation::negative_control!(
        stream_refuses_a_frame_as_write_does,
        "a frame write accepts must fail the refusal check",
        expected = "refusal:",
        check_frame_refusal(0.5)
    );

    /// A header `profile::write` refuses (a NaN `refresh_hz`: "Every number is finite", §5) is refused by the stream with
    /// write's error; nothing is written or flushed.
    fn check_header_refusal(refresh_hz: f64) {
        let mut line = header_line();
        line["header"]["display"] =
            json!({ "width_px": 800, "height_px": 600, "refresh_hz": 60.0, "dpi_scale": 1.0 });
        let text = format!("{line}\n");
        let mut header = profile::read(text.as_bytes())
            .expect("the fixture does not read")
            .header;
        header.display.as_mut().expect("a display").refresh_hz = refresh_hz;
        let spy = Spy::default();
        let streamed = Stream::start(spy.clone(), &header, R341, Instant::now());
        let written = profile::write(&trace_of(&header, vec![]), io::sink());
        let (Err(s), Err(w)) = (&streamed, &written) else {
            panic!("header refusal: refresh_hz {refresh_hz} was not refused by both");
        };
        assert_eq!(
            s.to_string(),
            w.to_string(),
            "header refusal: the errors differ"
        );
        assert!(spy.bytes().is_empty(), "header refusal: bytes were written");
        assert!(spy.flushes().is_empty(), "header refusal: a flush was made");
    }

    #[test]
    fn stream_refuses_a_header_as_write_does() {
        check_header_refusal(f64::NAN);
    }

    validation::negative_control!(
        stream_refuses_a_header_as_write_does,
        "a finite refresh rate must fail the refusal check",
        expected = "header refusal:",
        check_header_refusal(60.0)
    );

    /// A finished stream is the file `profile::write` writes for the same trace (§5: "A writer can stream the frames"; one
    /// format), for 0, 1, 2 and 61 frames, with varied `frame_ms`; the header line was flushed alone, first.
    fn check_same_file(drop_last: bool) {
        let (header, _) = sample();
        for n in [0u64, 1, 2, 61] {
            let frames: Vec<FrameRecord> = (0..n)
                .map(|i| {
                    let v = frame_value(i, 0.1 + i as f64 / 7.0);
                    serde_json::from_value(v).expect("the fixture frame does not deserialise")
                })
                .collect();
            let spy = Spy::default();
            let t0 = Instant::now();
            let mut stream =
                Stream::start(spy.clone(), &header, R341, t0).expect("the header is refused");
            assert_eq!(
                spy.flushed_lines(),
                [1],
                "same file: the header was not flushed alone"
            );
            for f in &frames {
                stream.frame(f, t0).expect("a frame is refused");
            }
            stream.finish(&None, &None).expect("the summary is refused");
            let mut want_frames = frames.clone();
            if drop_last {
                want_frames.pop();
            }
            let mut want = Vec::new();
            profile::write(&trace_of(&header, want_frames), &mut want).expect("write refuses");
            assert_eq!(
                String::from_utf8(spy.bytes()).expect("UTF-8"),
                String::from_utf8(want).expect("UTF-8"),
                "same file: {n} streamed frames are not the file write writes"
            );
        }
    }

    #[test]
    fn stream_is_the_file_write_writes() {
        check_same_file(false);
    }

    validation::negative_control!(
        stream_is_the_file_write_writes,
        "a file one frame short must fail the comparison",
        expected = "same file:",
        check_same_file(true)
    );
}

/// A profile cut off after its summary line, or before it.
/// - telemetry §5 "A line cut off at the end": a last line with no newline after it that
///   is not one complete JSON value, following the summary line, is dropped and its bytes reported in
///   `Trace::dropped_bytes`; the header line, the frames and the summary line are kept, `leak_flags` and `hot_paths`
///   are read from it, and the session is complete. There is no third session state.
///   -, as keeps it: a file whose only line is a cut-off header line stays an error that states its bytes; a
///   cut-off line after the header line or a frame record is an incomplete session with its bytes stated; a malformed
///   line that ends in a newline stays an error, wherever it is, after the summary line included; a last line with no
///   newline that is one complete JSON value is read as any last line is, so after the summary line it is an error.
///
/// The fixture is hand-written from telemetry §5's keys and laid out as JSON Lines here. Each test registers the
/// control that must make it fail.
mod profile_cut_off_tail {
    use crate::contract::profile::{read, Session, Trace};
    use serde_json::{json, Value};

    // ----- the hand-written fixture (§5, key for key) -----

    fn sections(outer: &str, finer: &str, start: f64) -> Value {
        json!({
            "scopes": [
                { "name": outer, "start_ms": start, "ms": 1.0, "children": [
                    { "name": finer, "start_ms": start + 0.25, "ms": 0.5, "children": [] }
                ] }
            ],
            "gpu_passes": [ { "name": format!("{outer} pass"), "start_ms": start, "ms": 0.75 } ],
            "allocations": [ { "kind": format!("{outer} buffer"), "pool": "gpu", "count": 2, "bytes": 4096 } ],
            "events": [ { "name": format!("{outer} done"), "at_ms": start + 1.0, "detail": null } ]
        })
    }

    fn frame(index: u64, detail: &str) -> Value {
        let mut integrate = sections("dispatch", "IC decode", 0.0);
        integrate["events"][0]["detail"] = json!(detail);
        json!({
            "frame": index,
            "frame_ms": 12.5 + index as f64,
            "quads_computed": 16,
            "quads_reused": 48,
            "samples": 4096,
            "substeps_total": 1_234_567,
            "playhead_dt": 0.25,
            "camera_delta": 0.0,
            "tree_depth_max": 7,
            "leaf_count": 64,
            "dmin_nan_unset": index,
            "dmin_negative_floored": 2 * index,
            "stage_ms": { "integrate": 6.0, "reduce": 2.0, "colour": 1.5, "upload": 1.0, "present": 2.0 },
            "stages": {
                "integrate": integrate,
                "reduce": sections("reduction", "quadtree", 6.0),
                "colour": sections("stain", "stain + style", 8.0),
                "upload": sections("upload", "readback", 9.5),
                "present": sections("present", "egui", 10.5)
            },
            "live_memory": {
                "heap": { "bytes": 100, "by_kind": [ { "kind": "quad", "count": 1, "bytes": 100 } ] },
                "gpu": { "bytes": 0, "by_kind": [] },
                "quad_cache": { "bytes": 0, "by_kind": [] }
            }
        })
    }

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
                "build": { "commit": "test", "profile": "release", "features": [] },
                "display": { "width_px": 800, "height_px": 600, "refresh_hz": 60.0, "dpi_scale": 1.0 },
                "config": { "scenario": "test", "frames": 3 }
            }
        })
    }

    /// The summary line, both summaries set, so that summaries read from it cannot pass for absent or `null` ones.
    fn summary_line() -> Value {
        json!({
            "leak_flags": [ { "growth_bytes_per_s": 1.5, "pool": "heap" } ],
            "hot_paths": [ { "scope": "integrate", "p95_ms": 6.0 } ]
        })
    }

    /// The lines of a complete session's file, each without its newline: the header line, `frames` frame records (the
    /// second with multi-byte characters, so a cut can fall inside one), then the summary line.
    fn lines(frames: u64) -> Vec<String> {
        let mut out = vec![header_line().to_string()];
        for i in 0..frames {
            let detail = if i == 1 {
                "naïve – 日本 {[\"x\"]}"
            } else {
                "text"
            };
            out.push(frame(i, detail).to_string());
        }
        out.push(summary_line().to_string());
        out
    }

    /// `lines` as a file, each ended by its newline.
    fn file(lines: &[String]) -> Vec<u8> {
        lines
            .iter()
            .flat_map(|l| format!("{l}\n").into_bytes())
            .collect()
    }

    /// The complete trace a whole file reads as, its summaries both set (checked, so the comparison means something).
    fn whole(lines: &[String]) -> Trace {
        let t =
            read(&file(lines)[..]).unwrap_or_else(|e| panic!("the fixture is not schema v1: {e}"));
        assert!(
            t.session == Session::Complete
                && t.dropped_bytes == 0
                && t.leak_flags().is_ok_and(|f| f.len() == 1)
                && t.hot_paths().is_ok_and(|h| h.len() == 1),
            "the whole fixture does not read as a complete trace with both summaries"
        );
        t
    }

    // ----- a cut-off line after the summary line -----

    /// `bytes` is `lines`' whole file followed by a `dropped`-byte cut-off last line: it reads as the complete trace the
    /// whole file is, the header, every frame and both summaries, the session complete and `dropped` bytes stated.
    fn check_complete_with_dropped(bytes: &[u8], lines: &[String], dropped: usize, what: &str) {
        let want = whole(lines);
        let got = read(bytes).unwrap_or_else(|e| panic!("the reader rejects {what}: {e}"));
        assert_eq!(
            got.session,
            Session::Complete,
            "{what}: not a complete session"
        );
        assert_eq!(
            got.dropped_bytes, dropped as u64,
            "{what}: dropped_bytes is not the {dropped} bytes cut off"
        );
        assert!(
            got.header == want.header,
            "{what}: the header is not the one written"
        );
        assert!(
            got.frames == want.frames,
            "{what}: the frames read are not the {} written",
            want.frames.len()
        );
        assert!(
            got.leak_flags() == want.leak_flags() && got.hot_paths() == want.hot_paths(),
            "{what}: leak_flags and hot_paths are not the summary line's"
        );
    }

    /// Every line shape (the header line, a frame record, one with multi-byte characters, the summary line) cut at every
    /// byte inside it, after the whole file of `frames` frames.
    fn check_every_cut_after_summary(frames: u64) {
        let lines = lines(frames);
        let full = file(&lines);
        let mut inside_a_character = 0;
        for shape in &lines {
            let shape = shape.as_bytes();
            for cut in 1..shape.len() {
                let mut bytes = full.clone();
                bytes.extend_from_slice(&shape[..cut]);
                inside_a_character += usize::from(std::str::from_utf8(&shape[..cut]).is_err());
                check_complete_with_dropped(
                &bytes,
                &lines,
                cut,
                &format!(
                    "{frames} frames, then a line cut after {cut} of its {} bytes after the summary line",
                    shape.len()
                ),
            );
            }
        }
        if frames > 1 {
            assert!(inside_a_character > 0, "no cut falls inside a character");
        }
    }

    #[test]
    fn cut_off_line_after_the_summary_line_is_a_complete_session() {
        check_every_cut_after_summary(3);
    }

    validation::negative_control!(
    cut_off_line_after_the_summary_line_is_a_complete_session,
    "the same cut-off line after the last frame record, no summary line, is an incomplete session",
    expected = "not a complete session",
    {
        let lines = lines(3);
        let mut bytes = file(&lines[..lines.len() - 1]);
        let piece = &lines[1].as_bytes()[..40];
        bytes.extend_from_slice(piece);
        check_complete_with_dropped(
            &bytes,
            &lines,
            piece.len(),
            "a cut-off line after the last frame",
        )
    }
);

    validation::negative_control!(
        cut_off_line_after_the_summary_line_is_a_complete_session_count,
        "a wrong byte count must fail the dropped-bytes check",
        expected = "dropped_bytes is not the",
        {
            let lines = lines(3);
            let mut bytes = file(&lines);
            bytes.extend_from_slice(&lines[1].as_bytes()[..40]);
            check_complete_with_dropped(&bytes, &lines, 41, "a cut-off line, miscounted")
        }
    );

    /// The summary line with no frame record before it, then a cut-off line: complete, no frames, both summaries.
    #[test]
    fn no_frames_then_summary_then_cut_off_is_complete() {
        check_every_cut_after_summary(0);
    }

    validation::negative_control!(
        no_frames_then_summary_then_cut_off_is_complete,
        "the header line then a cut-off line, no summary line, is an incomplete session",
        expected = "not a complete session",
        {
            let lines = lines(0);
            let mut bytes = file(&lines[..1]);
            let piece = &lines[1].as_bytes()[..10];
            bytes.extend_from_slice(piece);
            check_complete_with_dropped(
                &bytes,
                &lines,
                piece.len(),
                "a cut-off line after the header line",
            )
        }
    );

    // ----- as keeps it: every other cut-off case -----

    /// A file whose only line is the header line cut after `cut` bytes is an error, and the error states the bytes.
    fn check_cut_header_alone(cut: usize) {
        let head = header_line().to_string();
        match read(&head.as_bytes()[..cut]) {
            Ok(_) => panic!(
                "the reader accepts a file whose only line is a header line cut after {cut} bytes"
            ),
            Err(e) => assert!(
                e.to_string()
                    .split(|c: char| !c.is_ascii_digit())
                    .any(|tok| tok == cut.to_string()),
                "the error for a header line cut after {cut} bytes does not state its bytes: {e}"
            ),
        }
    }

    #[test]
    fn cut_off_header_line_alone_stays_an_error() {
        let len = header_line().to_string().len();
        for cut in [1, 2, 37, len / 2, len - 1] {
            check_cut_header_alone(cut);
        }
    }

    validation::negative_control!(
    cut_off_header_line_alone_stays_an_error,
    "the whole header line with no newline is one complete JSON value, read, so must fail the error check",
    expected = "the reader accepts a file whose only line",
    check_cut_header_alone(header_line().to_string().len())
);

    /// The first `keep` lines, then a cut-off frame-record-shaped line. After the header line or a frame record: dropped, its bytes stated, the session
    /// incomplete and both summaries absent with "session incomplete" (unchanged by).
    fn check_incomplete_with_dropped(keep: usize) {
        let lines = lines(3);
        let mut bytes = file(&lines[..keep]);
        let piece = &lines[1].as_bytes()[..50];
        bytes.extend_from_slice(piece);
        let got = read(&bytes[..])
            .unwrap_or_else(|e| panic!("the reader rejects a cut-off line {}: {e}", keep + 1));
        let want = whole(&lines);
        assert!(
        got.session == Session::Incomplete
            && got.dropped_bytes == piece.len() as u64
            && got.frames[..] == want.frames[..keep - 1]
            && got.leak_flags().map_err(|a| a.to_string()) == Err("session incomplete".to_owned())
            && got.hot_paths().map_err(|a| a.to_string()) == Err("session incomplete".to_owned()),
        "a cut-off line {} after {} frames does not read as an incomplete session with its {} bytes dropped",
        keep + 1,
        keep - 1,
        piece.len()
    );
    }

    #[test]
    fn cut_off_line_before_the_summary_line_is_incomplete() {
        // After the header line (no frames), after the first frame, after the last frame.
        for keep in [1, 2, 4] {
            check_incomplete_with_dropped(keep);
        }
    }

    validation::negative_control!(
    cut_off_line_before_the_summary_line_is_incomplete,
    "a cut-off line after the summary line is a complete session, so must fail the incomplete check",
    expected = "does not read as an incomplete session",
    check_incomplete_with_dropped(5)
);

    /// `bytes`, a file with something after its summary line that is not a cut-off last line, is not schema v1.
    fn check_rejected(bytes: &[u8], what: &str) {
        assert!(
            read(bytes).is_err(),
            "not v1, but the reader accepts {what}"
        );
    }

    #[test]
    fn after_the_summary_line_only_a_cut_off_line_is_dropped() {
        let lines = lines(3);
        let full = file(&lines);
        let with = |tail: &[u8]| -> Vec<u8> {
            let mut b = full.clone();
            b.extend_from_slice(tail);
            b
        };
        let piece = &lines[1].as_bytes()[..50];
        // The same cut-off piece ended by a newline: a malformed line, wherever it is.
        check_rejected(
            &with(&[piece, b"\n"].concat()),
            "a cut-off frame line ended by a newline after the summary line",
        );
        // ... and followed by another cut-off piece: only the last line can be dropped.
        check_rejected(
            &with(&[piece, b"\n", piece].concat()),
            "a malformed line, then a cut-off line, after the summary line",
        );
        // An unterminated last line that is one complete JSON value is read as any last line is: the summary line then
        // holds a frame's place, so the file is not v1.
        for (last, what) in [
            (lines[1].clone(), "a whole frame record"),
            (lines[lines.len() - 1].clone(), "a second summary line"),
            ("{}".to_owned(), "an empty object"),
            ("1".to_owned(), "a number"),
        ] {
            check_rejected(
                &with(last.as_bytes()),
                &format!("{what} with no newline after the summary line"),
            );
        }
        // A line in the summary line's place that is neither it nor a frame record is not v1, with a cut-off line after
        // it as without.
        for bad in [
            json!({ "leak_flags": null }),
            json!({ "leak_flags": null, "hot_paths": null, "extra": 1 }),
            json!({ "leak_flags": 1, "hot_paths": null }),
        ] {
            let mut kept = lines[..lines.len() - 1].to_vec();
            kept.push(bad.to_string());
            check_rejected(&file(&kept), &format!("{bad} as the last line"));
            let mut cut = file(&kept);
            cut.extend_from_slice(piece);
            check_rejected(&cut, &format!("{bad} before a cut-off line"));
        }
    }

    validation::negative_control!(
    after_the_summary_line_only_a_cut_off_line_is_dropped,
    "a cut-off line with no newline after the summary line is read, so must fail the rejection check",
    expected = "not v1, but the reader accepts",
    {
        let lines = lines(3);
        let mut bytes = file(&lines);
        bytes.extend_from_slice(&lines[1].as_bytes()[..50]);
        check_rejected(&bytes, "a cut-off line after the summary line")
    }
);
}
