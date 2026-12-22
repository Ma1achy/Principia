//! `cargo xtask lint membrane`: the two lists of crossings hold on this tree, and each way of breaking them is caught and
//! named. Pass criterion, written before the run: no finding on the tree as it stands; one break gives a finding that
//! names the crossing, the field or the browser function broken.

use std::path::Path;

use validation::negative_control;
use xtask::lint_membrane::{check, check_imports, import_rows, Finding};

/// The findings on this tree with `from` read as `to` in `file`.
fn found(file: &str, from: &str, to: &str) -> Vec<Finding> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let edit = |path: &str, text: String| {
        if path != file {
            return text;
        }
        assert!(text.contains(from), "`{from}` is not in {file}");
        text.replacen(from, to, 1)
    };
    check(&root, &edit).expect("the lint ran")
}

fn clean(file: &str, from: &str, to: &str) {
    let found = found(file, from, to);
    let lines: Vec<String> = found.iter().map(Finding::to_string).collect();
    assert!(lines.is_empty(), "{}", lines.join("\n"));
}

const CONTEXTS: &str = "crates/gui/src/web/contexts.rs";
const SNAPSHOT: &str = "crates/engine/src/contract/snapshot.rs";

#[test]
fn lint_membrane_passes_on_the_tree() {
    clean("", "", "");
}

negative_control!(
    lint_membrane_passes_on_the_tree,
    "an export that hands the field out",
    expected = "the export `field` is on neither list of crossings",
    clean(
        CONTEXTS,
        "/// The answer to",
        "#[wasm_bindgen]\npub fn field() -> Vec<u32> { Vec::new() }\n/// The answer to"
    )
);

/// The one finding of a break names `what`.
fn names(file: &str, from: &str, to: &str, what: &str) {
    let found = found(file, from, to);
    assert!(
        found.iter().any(|f| f.what.contains(what)),
        "the break was not found: {found:?}"
    );
}

/// A break, what must be found of it, and a harmless edit of the same place, on which the check above must fail.
macro_rules! caught {
    ($name:ident, $file:expr, $from:expr, $to:expr, $harmless:expr, $what:expr) => {
        #[test]
        fn $name() {
            names($file, $from, $to, $what);
        }

        negative_control!(
            $name,
            "the same place edited with nothing broken",
            expected = "the break was not found",
            names($file, $from, $harmless, $what)
        );
    };
}

caught!(
    lint_membrane_refuses_a_live_handle,
    CONTEXTS,
    "struct Engine {",
    "#[wasm_bindgen]\npub struct Engine {",
    "pub struct Engine {",
    "`Engine` has fields"
);

caught!(
    lint_membrane_refuses_an_engine_sized_field,
    SNAPSHOT,
    "pub sample: Option<Sample>,",
    "pub sample: Option<Sample>,\n    pub quads: Vec<crate::quadtree::meta::QuadMeta>,",
    "pub sample: Option<Sample>,\n    pub samples: Vec<Sample>,",
    "`Update.snapshot.quads` carries `QuadMeta`"
);

caught!(
    lint_membrane_refuses_an_array_of_samples,
    CONTEXTS,
    "pub fn engine_frame(now: f64) -> Result<Option<String>, JsValue> {",
    "pub fn engine_frame(now: f64) -> Result<Vec<u32>, JsValue> {",
    "pub fn engine_frame(at: f64) -> Result<Option<String>, JsValue> {",
    "`engine_frame` carries an array"
);

caught!(
    lint_membrane_refuses_an_unlisted_message,
    "web/skeleton/engine-worker.js",
    "requestAnimationFrame(frame);",
    "self.postMessage({ type: \"payload\", records: app.records() });",
    "self.postMessage({ type: \"snapshot\", text });",
    "the message `payload` is on neither list"
);

caught!(
    lint_membrane_refuses_a_stale_entry,
    "web/skeleton/membrane.js",
    "worker.postMessage({ type: \"set_field\", text, cells: input.stampEdit() });",
    "",
    "worker.postMessage({ type: \"set_field\", text });",
    "the message `set_field` of membrane.js is listed and never posted"
);

/// The glue of a page that imports `name`, against a list of one GPU call and one prefix.
fn page_imports(name: &str) {
    let js = format!("__wbg_createBuffer_0123456789abcdef: 1, __wbg_{name}_00112233445566aa: 2,");
    let found = check_imports(&js, "# GPU\n4 createBuffer set_*\n").expect("a list");
    let lines: Vec<String> = found.iter().map(Finding::to_string).collect();
    assert!(lines.is_empty(), "{}", lines.join("\n"));
}

#[test]
fn lint_membrane_reads_the_pages_imports() {
    page_imports("set_label");
}

negative_control!(
    lint_membrane_reads_the_pages_imports,
    "a browser function on no platform crossing",
    expected = "imports the browser's `showSaveFilePicker`",
    page_imports("showSaveFilePicker")
);

fn list_is_whole(extra: &str) {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/membrane_imports.txt"),
    )
    .expect("the list");
    let text = format!("{text}\n{extra}");
    let rows = import_rows(&text).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rows.get("createBuffer"), Some(&4), "GPU commands are row 4");
}

#[test]
fn lint_membrane_import_list_is_whole() {
    list_is_whole("");
}

negative_control!(
    lint_membrane_import_list_is_whole,
    "a name under two rows",
    expected = "`createBuffer` is listed twice",
    list_is_whole("8 createBuffer")
);
