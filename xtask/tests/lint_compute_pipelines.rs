//! `cargo xtask lint compute-pipelines` (R-297; REQ-SYS-074): it passes on this tree; a compute pipeline created
//! outside the entry point fails it, and so does a vertex or fragment pipeline beside the passthrough, or the
//! passthrough outside the entry point, each named by file, line and identifier; comments, strings and longer
//! identifiers are not findings; `target` directories are not read. The same file holds the two lints beside it that
//! read the device: `gesture-compile` (a gesture's call graph reaches no pipeline or shader-module creation) and
//! `readback` (every device read is on the allow-list).

use std::fs;
use std::path::Path;
use std::process::Command;

use validation::negative_control;
use xtask::lint_compute::{check, run, scan, Finding, ENTRY_POINT};
use xtask::lint_gesture_compile::{functions, reaches, search, Func, Named, GESTURES};
use xtask::lint_readback::{audit, Allowed, Finding as Read, Purpose, ALLOWED};

use crate::scratch;
use scratch::Scratch;

/// The lint finds nothing under `root`.
fn check_clean(root: &Path) {
    let found = check(root).expect("lint ran");
    assert!(
        found.is_empty(),
        "compute pipeline or passthrough use(s) outside the entry point: {found:?}"
    );
}

#[test]
fn lint_compute_pipelines_passes_on_the_tree() {
    check_clean(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
}

/// A scratch tree holding each `(path, source)` of `files`.
fn tree(tag: &str, files: &[(&str, &str)]) -> Scratch {
    let root = Scratch::new(tag);
    for (path, source) in files {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("a parent")).expect("tree created");
        fs::write(file, source).expect("file written");
    }
    root
}

negative_control!(
    lint_compute_pipelines_passes_on_the_tree,
    "a tree that creates a compute pipeline outside the entry point must fail the clean check",
    expected = "compute pipeline or passthrough use(s) outside the entry point",
    check_clean(&tree(
        "lint_compute_control",
        &[(
            "crates/render/src/lib.rs",
            "fn f(d: &wgpu::Device) { d.create_compute_pipeline(todo!()); }\n"
        )]
    ))
);

/// Uses that are not findings anywhere: comments, strings, and identifiers that only contain a forbidden one.
const QUIET: &str = r#"// device.create_compute_pipeline(...)
/* device.create_shader_module_passthrough(...) */
const S: &str = "create_render_pipeline ComputePipelineDescriptor";
fn create_compute_pipeline_twice() {}
struct MyVertexState;
"#;

/// The seeded violations, one of each kind, beside [`QUIET`], and nothing in a `target` directory.
fn seeded() -> Vec<(&'static str, String)> {
    vec![
        (
            "crates/render/src/lib.rs",
            format!(
                "{QUIET}fn f(d: &wgpu::Device) {{\n    d.create_compute_pipeline(todo!());\n}}\n"
            ),
        ),
        (
            "xtask/src/x.rs",
            format!(
                "{QUIET}fn g() -> wgpu::ShaderModuleDescriptorPassthrough<'static> {{ todo!() }}\n"
            ),
        ),
        (
            ENTRY_POINT,
            format!(
                "{QUIET}fn h(d: &wgpu::Device) {{ d.create_compute_pipeline(todo!()); }}\n\
                 fn i(d: &wgpu::Device) {{ d.create_render_pipeline(todo!()); }}\n"
            ),
        ),
        (
            "crates/render/target/debug/build/x.rs",
            "fn j(d: &wgpu::Device) { d.create_compute_pipeline(todo!()); }\n".to_owned(),
        ),
        ("crates/render/src/clean.rs", QUIET.to_owned()),
    ]
}

/// `found` is exactly the seeded violations: the compute pipeline in render, the passthrough in xtask, and the render
/// pipeline beside the passthrough in the entry point, each with its file, line and rule.
fn check_seeded(found: &[Finding]) {
    let lines: Vec<String> = found.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            format!(
                "{ENTRY_POINT}:7: `create_render_pipeline`: a vertex or fragment pipeline beside the passthrough in \
                 {ENTRY_POINT} (R-297)"
            ),
            format!(
                "crates/render/src/lib.rs:7: `create_compute_pipeline`: a compute pipeline created outside the entry \
                 point, {ENTRY_POINT} (R-297)"
            ),
            format!(
                "xtask/src/x.rs:6: `ShaderModuleDescriptorPassthrough`: wgpu's passthrough outside the compute \
                 entry point, {ENTRY_POINT} (R-297)"
            ),
        ],
        "the lint does not find exactly the seeded violations"
    );
}

#[test]
fn lint_compute_pipelines_seeded_violations_fail() {
    let files = seeded();
    let refs: Vec<(&str, &str)> = files.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let root = tree("lint_compute_seeded", &refs);
    check_seeded(&check(&root).expect("lint ran"));
}

negative_control!(
    lint_compute_pipelines_seeded_violations_fail,
    "the seeded tree with the render pipeline beside the passthrough removed",
    expected = "the lint does not find exactly the seeded violations",
    {
        let files = seeded();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .filter(|(p, _)| *p != ENTRY_POINT)
            .map(|(p, s)| (*p, s.as_str()))
            .collect();
        let root = tree("lint_compute_seeded_control", &refs);
        check_seeded(&check(&root).expect("lint ran"));
    }
);

/// `scan` finds each identifier on its own line and nothing in [`QUIET`].
fn check_scan(source: &str) {
    assert_eq!(
        scan(source, &["create_compute_pipeline", "VertexState"]),
        [(6, "create_compute_pipeline"), (7, "VertexState")],
        "scan does not find the identifiers alone"
    );
}

#[test]
fn lint_compute_pipelines_scan_whole_words() {
    check_scan(&format!(
        "{QUIET}x.create_compute_pipeline(d);\nlet v: wgpu::VertexState;\n"
    ));
}

negative_control!(
    lint_compute_pipelines_scan_whole_words,
    "a source with the uses in comments only",
    expected = "scan does not find the identifiers alone",
    check_scan(&format!(
        "{QUIET}// x.create_compute_pipeline(d);\n// let v: wgpu::VertexState;\n"
    ))
);

/// `run` fails on a tree with a violation, counting it, and passes on a clean one.
fn check_run(violating: &Path, clean: &Path) {
    let err = run(&violating.join("Cargo.toml")).expect_err("the lint passes a violation");
    assert!(
        err.starts_with("1 compute pipeline or passthrough use(s) outside the entry point"),
        "{err}"
    );
    assert_eq!(
        run(&clean.join("Cargo.toml")),
        Ok(()),
        "the lint does not pass a clean tree"
    );
}

#[test]
fn lint_compute_pipelines_run_fails_on_a_violation() {
    let violating = tree(
        "lint_compute_run",
        &[(
            "crates/gui/src/lib.rs",
            "fn f(d: &wgpu::Device) { d.create_compute_pipeline(x); }\n",
        )],
    );
    let clean = tree(
        "lint_compute_run_clean",
        &[("crates/gui/src/lib.rs", QUIET)],
    );
    check_run(&violating, &clean);
}

negative_control!(
    lint_compute_pipelines_run_fails_on_a_violation,
    "a violating tree taken as the clean one",
    expected = "the lint does not pass a clean tree",
    {
        let violating = tree(
            "lint_compute_run_control",
            &[(
                "crates/gui/src/lib.rs",
                "fn f(d: &wgpu::Device) { d.create_compute_pipeline(x); }\n",
            )],
        );
        check_run(&violating, &violating);
    }
);

// The `ci` registry's `lint compute-pipelines` runner runs the lint on this workspace.

const CHILD: &str = "XTASK_LINT_COMPUTE_CI_CHILD";
const RAN: &str = "xtask lint compute-pipelines: every compute pipeline is created through";

fn check_ran(stdout: &str) {
    assert!(
        stdout.contains(RAN),
        "the ci runner `lint compute-pipelines` did not run the lint; its output: {stdout}"
    );
}

/// Run as a child (with `CHILD` set), calls the registry's `lint compute-pipelines` runner; otherwise runs itself as
/// that child, output uncaptured, and checks the lint's report is in its output.
#[test]
fn lint_compute_pipelines_ci_runner_runs_the_lint() {
    if std::env::var_os(CHILD).is_some() {
        let runner = xtask::ci::RUNNERS
            .iter()
            .find(|r| r.name == "lint compute-pipelines")
            .expect("the registry has `lint compute-pipelines`");
        (runner.run)().expect("the lint passes on this workspace");
        return;
    }
    // The module path from the test binary's root names the test to the child: libtest filters on it.
    let test = module_path!().split_once("::").map_or("", |(_, m)| m);
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            &format!("{test}::lint_compute_pipelines_ci_runner_runs_the_lint"),
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the test binary runs");
    assert!(
        out.status.success(),
        "the child failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    check_ran(&String::from_utf8_lossy(&out.stdout));
}

negative_control!(
    lint_compute_pipelines_ci_runner_runs_the_lint,
    "output with no lint report is not the lint having run",
    expected = "did not run the lint",
    check_ran("xtask ci: [7/9] lint compute-pipelines ok\n")
);

mod entry_point {
    //! Tests for `cargo xtask lint compute-pipelines`: every compute pipeline is created through the one entry point that
    //! takes the setting, and no vertex or fragment pipeline goes through the passthrough. Each seeded violation fails the
    //! lint, in shapes such as a fully qualified call, a
    //! renamed import, a call split over lines, a pipeline in a test file and in an example, and the passthrough beside a
    //! render pipeline outside the entry point. Each test registers its negative control.
    use std::fs;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use xtask::lint_compute::{check, ENTRY_POINT};

    use super::scratch::Scratch;

    /// A scratch workspace holding each `(path, source)`.
    fn tree(tag: &str, files: &[(&str, &str)]) -> Scratch {
        let root = Scratch::new(tag);
        for (path, source) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().expect("a parent")).expect("tree created");
            fs::write(file, source).expect("file written");
        }
        root
    }

    /// The entry point's file, as a clean one: it creates a compute pipeline and uses the passthrough.
    const ENTRY_CLEAN: &str = "pub fn pipeline(d: &wgpu::Device) {\n    \
    let m = unsafe { d.create_shader_module_passthrough(todo!()) };\n    \
    d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { module: &m, ..todo!() });\n}\n";

    /// The display, as a clean one: a render pipeline through wgpu's own path.
    const RENDER_CLEAN: &str = "pub fn display(d: &wgpu::Device) {\n    \
    let m = d.create_shader_module(todo!());\n    \
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor { vertex: wgpu::VertexState { module: &m, ..todo!() }, \
    ..todo!() });\n}\n";

    /// The seeded violations, each `(file, source, line, identifier)` the lint must name.
    fn seeded() -> Vec<(&'static str, String, usize, &'static str)> {
        vec![
        (
            "crates/kernel/src/qualified.rs",
            "fn f(d: &wgpu::Device) {\n    let _ = wgpu::Device::create_compute_pipeline(d, todo!());\n}\n".into(),
            2,
            "create_compute_pipeline",
        ),
        (
            "crates/render/src/renamed.rs",
            "use wgpu::ComputePipelineDescriptor as Desc;\nfn f(_: Desc<'_>) {}\n".into(),
            1,
            "ComputePipelineDescriptor",
        ),
        (
            "crates/validation/src/split.rs",
            "fn f(d: &wgpu::Device) {\n    d\n        .create_compute_pipeline(todo!());\n}\n".into(),
            3,
            "create_compute_pipeline",
        ),
        (
            "crates/engine/tests/in_a_test.rs",
            "#[test]\nfn t() {\n    let d: wgpu::Device = todo!();\n    d.create_compute_pipeline(todo!());\n}\n"
                .into(),
            4,
            "create_compute_pipeline",
        ),
        (
            "crates/gui/examples/demo.rs",
            "fn main() {\n    let d: wgpu::Device = todo!();\n    d.create_compute_pipeline(todo!());\n}\n".into(),
            3,
            "create_compute_pipeline",
        ),
        (
            "crates/render/src/fragment_passthrough.rs",
            format!(
                "{RENDER_CLEAN}fn g(d: &wgpu::Device) {{\n    let m = unsafe {{ d.create_shader_module_passthrough(todo!()) }};\n}}\n"
            ),
            6,
            "create_shader_module_passthrough",
        ),
        (
            ENTRY_POINT,
            format!("{ENTRY_CLEAN}fn display(d: &wgpu::Device) {{\n    d.create_render_pipeline(todo!());\n}}\n"),
            6,
            "create_render_pipeline",
        ),
    ]
    }

    /// Each seeded violation, alone in a tree beside a clean entry point and display, is a finding naming its file, line
    /// and identifier.
    fn check_each_seeded(violations: &[(&'static str, String, usize, &'static str)]) {
        for (path, source, line, ident) in violations {
            let mut files = vec![(*path, source.as_str())];
            if *path != ENTRY_POINT {
                files.push((ENTRY_POINT, ENTRY_CLEAN));
            }
            files.push(("crates/render/src/display.rs", RENDER_CLEAN));
            let root = tree("qa44_seeded", &files);
            let found = check(&root).expect("lint ran");
            let named: Vec<(PathBuf, usize, &str)> = found
                .iter()
                .map(|f| (f.path.clone(), f.line, f.ident))
                .collect();
            assert!(
                named.contains(&(PathBuf::from(path), *line, *ident)),
                "the lint misses a seeded violation: {path}:{line} `{ident}`; it found {named:?}"
            );
        }
    }

    #[test]
    fn lint_compute_pipelines_seeded_shapes_fail() {
        check_each_seeded(&seeded());
    }

    negative_control!(
        lint_compute_pipelines_seeded_shapes_fail,
        "a seeded 'violation' that is only a comment",
        expected = "the lint misses a seeded violation",
        check_each_seeded(&[(
            "crates/kernel/src/comment.rs",
            "// d.create_compute_pipeline(x)\n".into(),
            1,
            "create_compute_pipeline",
        )])
    );

    /// A clean tree: the entry point creating its compute pipeline through the passthrough, the display its render
    /// pipeline through wgpu's own path, and every forbidden identifier elsewhere in a comment, a string or a longer name.
    fn check_clean(root: &Path) {
        let found = check(root).expect("lint ran");
        assert!(found.is_empty(), "the lint flags a clean tree: {found:?}");
    }

    #[test]
    fn lint_compute_pipelines_clean_tree_passes() {
        let root = tree(
            "qa44_clean",
            &[
                (ENTRY_POINT, ENTRY_CLEAN),
                ("crates/render/src/display.rs", RENDER_CLEAN),
                (
                    "crates/kernel/src/quiet.rs",
                    "/// Built by `create_compute_pipeline` in compute.rs, never here.\n\
                 const NOTE: &str = \"create_shader_module_passthrough\";\n\
                 fn my_create_compute_pipeline() {}\n",
                ),
            ],
        );
        check_clean(&root);
    }

    negative_control!(
        lint_compute_pipelines_clean_tree_passes,
        "the clean tree with the display's render pipeline moved into the entry point",
        expected = "the lint flags a clean tree",
        check_clean(&tree(
            "qa44_clean_control",
            &[(ENTRY_POINT, &format!("{ENTRY_CLEAN}{RENDER_CLEAN}"))]
        ))
    );
}

// --- `cargo xtask lint gesture-compile` ---------------------------------------------------------------------------

/// The functions of `files`, each `(path, source)`.
fn funcs_of(files: &[(&str, &str)]) -> Vec<Func> {
    files
        .iter()
        .flat_map(|(p, s)| functions(Path::new(p), s))
        .collect()
}

const ROOT: Named = Named {
    path: "crates/gui/src/a.rs",
    owner: None,
    name: "pan",
    why: "a seeded gesture",
};

/// A gesture, a helper in its file, and a module that creates a pipeline.
const CHAIN: [(&str, &str); 2] = [
    (
        "crates/gui/src/a.rs",
        "fn pan() { apply(); }\nfn apply() { pipes::build(); }\n",
    ),
    (
        "crates/engine/src/pipes.rs",
        "pub fn build(d: &wgpu::Device) { d.create_render_pipeline(todo!()); }\n",
    ),
];

/// The chain from `ROOT` to the creation in `files`, hand-offs `hand_offs`, is exactly one finding of three functions.
fn check_chain(files: &[(&str, &str)], hand_offs: &[Named]) {
    let found = search(&funcs_of(files), &[ROOT], hand_offs).expect("lint ran");
    assert_eq!(
        found.len(),
        1,
        "the gesture does not reach the pipeline creation: {found:?}"
    );
    assert_eq!(
        found[0].chain.len(),
        3,
        "the chain is not pan, apply, build"
    );
}

#[test]
fn lint_gesture_compile_follows_a_chain_to_a_creation() {
    check_chain(&CHAIN, &[]);
}

negative_control!(
    lint_gesture_compile_follows_a_chain_to_a_creation,
    "the same chain with its middle function a hand-off, which the search does not enter",
    expected = "the gesture does not reach the pipeline creation",
    check_chain(
        &CHAIN,
        &[Named {
            path: "crates/gui/src/a.rs",
            owner: None,
            name: "apply",
            why: "returns before the compile",
        }]
    )
);

/// A method on `self` reaches its sibling that creates; a creation in a comment, a string or a `#[cfg(test)]` module is
/// none.
fn check_method(source: &str) {
    let found =
        search(&funcs_of(&[("crates/gui/src/a.rs", source)]), &[ROOT], &[]).expect("lint ran");
    assert_eq!(
        found.len(),
        1,
        "no method chain reaches the pipeline creation: {found:?}"
    );
}

#[test]
fn lint_gesture_compile_follows_self_methods_and_ignores_quiet_code() {
    check_method(
        "struct S;\nimpl S {\n    fn start(&self) { self.go(); }\n    fn go(&self) { d.create_compute_pipeline(x); }\n}\n\
         fn pan() { S.start(); }\n",
    );
}

negative_control!(
    lint_gesture_compile_follows_self_methods_and_ignores_quiet_code,
    "a chain whose creation is in a comment, a string and a test module",
    expected = "no method chain reaches the pipeline creation",
    check_method(
        "struct S;\nimpl S {\n    fn start(&self) { self.go(); }\n    fn go(&self) { /* d.create_compute_pipeline(x) */ \
         let s = \"create_render_pipeline\"; }\n}\n#[cfg(test)]\nmod t { fn go() { create_shader_module(x); } }\n\
         fn pan() { S.start(); }\n"
    )
);

/// A call resolves to the module it names: `tame::build` is not `pipes::build`.
fn check_resolution(call: &str) {
    let files = [
        ("crates/gui/src/a.rs", call),
        (
            "crates/engine/src/pipes.rs",
            "pub fn build(d: &wgpu::Device) { d.create_render_pipeline(todo!()); }\n",
        ),
        ("crates/engine/src/tame.rs", "pub fn build() {}\n"),
    ];
    let found = search(&funcs_of(&files), &[ROOT], &[]).expect("lint ran");
    assert!(
        found.is_empty(),
        "a call to another module's function of the same name is linked: {found:?}"
    );
}

/// A function after a struct with a `#[cfg(test)]` field is read: the field's attribute blanks nothing past it.
fn check_after_a_test_field(source: &str) {
    let funcs = funcs_of(&[("crates/gui/src/a.rs", source)]);
    assert!(
        funcs.iter().any(|f| f.name == "after"),
        "the function after a test-only field is not read"
    );
}

#[test]
fn lint_gesture_compile_reads_past_a_test_only_field() {
    check_after_a_test_field(
        "struct S {\n    a: u8,\n    #[cfg(test)]\n    b: u8,\n}\n\n#[cfg(test)]\nstruct T {\n    c: u8,\n}\n\n\
         impl S {\n    fn new() -> Self {\n        Self {\n            a: 0,\n            #[cfg(test)]\n            b: 0,\n        }\n    }\n    fn after(&self) {}\n}\n",
    );
}

negative_control!(
    lint_gesture_compile_reads_past_a_test_only_field,
    "the function inside a test-only item",
    expected = "the function after a test-only field is not read",
    check_after_a_test_field("#[cfg(test)]\nimpl S {\n    fn after(&self) {}\n}\n")
);

/// A method call in a lower crate is not linked to a higher crate's method of the same name on a type of the same
/// name: the engine's `run.idle()` never reaches the GUI's `Run::idle`.
fn check_crate_direction(gui: &str) {
    let files = [
        (
            "crates/engine/src/a.rs",
            "struct Run;\nfn pan(run: &Run) { run.idle(); }\n",
        ),
        (
            gui,
            "impl Run { pub fn idle(&self, d: &wgpu::Device) { d.create_render_pipeline(todo!()); } }\n",
        ),
    ];
    let root = Named {
        path: "crates/engine/src/a.rs",
        ..ROOT
    };
    let found = search(&funcs_of(&files), &[root], &[]).expect("lint ran");
    assert!(
        found.is_empty(),
        "a lower crate's call is linked to a higher crate's method: {found:?}"
    );
}

#[test]
fn lint_gesture_compile_links_no_call_up_the_crates() {
    check_crate_direction("crates/gui/src/bench.rs");
}

negative_control!(
    lint_gesture_compile_links_no_call_up_the_crates,
    "the method in the caller's own crate",
    expected = "a lower crate's call is linked to a higher crate's method",
    check_crate_direction("crates/engine/src/bench.rs")
);

#[test]
fn lint_gesture_compile_links_a_call_to_the_module_it_names() {
    check_resolution("fn pan() { tame::build(); }\n");
}

negative_control!(
    lint_gesture_compile_links_a_call_to_the_module_it_names,
    "a gesture that calls the creating module",
    expected = "a call to another module's function of the same name is linked",
    check_resolution("fn pan() { pipes::build(); }\n")
);

#[test]
fn lint_gesture_compile_passes_on_the_tree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let found = xtask::lint_gesture_compile::check(&root).expect("lint ran");
    assert!(
        found.is_empty(),
        "a gesture handler reaches pipeline or shader-module creation: {found:?}"
    );
}

negative_control!(
    lint_gesture_compile_passes_on_the_tree,
    "a tree whose pan handler reaches a pipeline creation",
    expected = "a gesture handler reaches pipeline or shader-module creation",
    {
        let found = search(&funcs_of(&CHAIN), &[ROOT], &[]).expect("lint ran");
        assert!(
            found.is_empty(),
            "a gesture handler reaches pipeline or shader-module creation: {found:?}"
        );
    }
);

/// A gesture reaches a function of another file: the search is not blind to calls between files. The window's move
/// reaches the planner through the GUI's scheduler, so the graph's edges between files are there.
fn check_boundary(funcs: &[Func]) {
    let root = GESTURES
        .iter()
        .find(|g| g.name == "show_span")
        .expect("a root");
    let door = Named {
        path: "crates/engine/src/quadtree/planner.rs",
        owner: None,
        name: "plan_ranked",
        why: "the planner's choice of quads",
    };
    assert!(
        reaches(funcs, root, std::slice::from_ref(&door), &door),
        "the window's move does not reach the planner: the call graph lost its edges"
    );
}

#[test]
fn lint_gesture_compile_roots_reach_another_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let funcs =
        xtask::lint_gesture_compile::product_functions(&root, &xtask::lint_gesture_compile::DIRS)
            .expect("tree read");
    check_boundary(&funcs);
}

negative_control!(
    lint_gesture_compile_roots_reach_another_file,
    "the roots over a tree with no calls between its functions",
    expected = "the call graph lost its edges",
    check_boundary(&funcs_of(&[
        (
            "crates/gui/src/side.rs",
            "struct RealSide;\nimpl RealSide { fn show_span(&self) {} }\n",
        ),
        (
            "crates/engine/src/quadtree/planner.rs",
            "fn plan_ranked() {}\n"
        ),
    ]))
);

/// The functions the lint reads in a file whose struct, literal and impl hold test-only fields and items: every product
/// function, however many test-only fields stand before it, and no test's.
fn check_test_only_fields(source: &str) {
    let names: Vec<String> = funcs_of(&[("crates/gui/src/side.rs", source)])
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(
        names,
        ["new", "first", "second", "third"],
        "a product function is hidden, or a test's is read"
    );
}

const TEST_ONLY_FIELDS: &str = "struct Side {
    held: bool,
    #[cfg(test)]
    pub(crate) skip: Option<fn(u32, u32) -> u32>,
    #[cfg(test)]
    #[allow(dead_code)]
    stale: Pair<{ 2 }>
}
impl Side {
    fn new() -> Self {
        Self {
            held: false,
            #[cfg(test)]
            skip: None,
            #[cfg(test)]
            stale: Pair { a: [1, 2], b: 3 }
        }
    }
    fn first(&self) {}
    #[cfg(test)]
    fn hidden<A, B>(&self) { self.first(); }
    fn second(&self) {}
    #[cfg(test)]
    std::thread_local!(static X: u32 = 1;);
    fn third(&self) {}
}
#[cfg(test)]
mod tests { #[cfg(test)] fn inner() {} fn outer() {} }
";

#[test]
fn lint_gesture_compile_reads_the_functions_after_test_only_fields() {
    check_test_only_fields(TEST_ONLY_FIELDS);
}

negative_control!(
    lint_gesture_compile_reads_the_functions_after_test_only_fields,
    "a function that is itself a test's",
    expected = "a product function is hidden",
    check_test_only_fields(&TEST_ONLY_FIELDS.replace("fn first", "#[cfg(test)] fn first"))
);

/// A root or hand-off that is no function is an error.
fn check_stale(roots: &[Named]) {
    let err = search(&funcs_of(&CHAIN), roots, &[]).expect_err("a stale root passes");
    assert!(err.contains("the lint's list is stale"), "{err}");
}

#[test]
fn lint_gesture_compile_a_stale_root_is_an_error() {
    check_stale(&[Named {
        name: "gone",
        ..ROOT
    }]);
}

negative_control!(
    lint_gesture_compile_a_stale_root_is_an_error,
    "a root that is a function",
    expected = "a stale root passes",
    check_stale(&[ROOT])
);

// --- `cargo xtask lint readback` ----------------------------------------------------------------------------------

const MAPPER: Allowed = Allowed {
    path: "crates/engine/src/m.rs",
    names: &["snapshot"],
    purpose: Purpose::Snapshot,
    why: "a seeded read",
};

/// A reader, a public entry on it, and a quiet file: the comment, the string and the test module read nothing.
const READER_FILES: [(&str, &str); 1] = [(
    "crates/engine/src/m.rs",
    "pub struct Survey;\n\
     impl Survey {\n    pub fn states(&self) { snapshot(); }\n}\n\
     fn snapshot() { b.slice(..).map_async(m, f); }\n\
     fn quiet() { /* map_async */ let s = \"MAP_READ\"; }\n\
     #[cfg(test)]\nmod t { fn read() { map_async(); } }\n",
)];

/// The audit of `files` against `allowed` is exactly `want`.
fn check_audit(files: &[(&str, &str)], allowed: &[Allowed], want: &[Read]) {
    let found = audit(&funcs_of(files), allowed);
    assert_eq!(
        found, want,
        "the audit does not find exactly the seeded reads"
    );
}

const ENTRY: Allowed = Allowed {
    names: &["snapshot", "states"],
    ..MAPPER
};

#[test]
fn lint_readback_passes_the_listed_reader_and_its_entry() {
    check_audit(&READER_FILES, &[ENTRY], &[]);
}

negative_control!(
    lint_readback_passes_the_listed_reader_and_its_entry,
    "the same reader with its public entry off the list",
    expected = "the audit does not find exactly the seeded reads",
    check_audit(&READER_FILES, &[MAPPER], &[])
);

/// The reader is allowed, and a per-frame call to its public entry from another file is a new caller: found, by name.
fn check_new_caller(caller: &str, want: &[Read]) {
    let mut files = READER_FILES.to_vec();
    files.push(("crates/gui/src/frame.rs", caller));
    check_audit(&files, &[ENTRY], want);
}

#[test]
fn lint_readback_finds_a_new_caller_of_an_allowed_reader() {
    check_new_caller(
        "fn per_frame(s: &Survey) { s.states(); }\n",
        &[Read::Unlisted {
            path: "crates/gui/src/frame.rs".into(),
            line: 1,
            name: "per_frame".into(),
        }],
    );
}

negative_control!(
    lint_readback_finds_a_new_caller_of_an_allowed_reader,
    "a frame function that does not call the reader",
    expected = "the audit does not find exactly the seeded reads",
    check_new_caller(
        "fn per_frame(s: &Survey) { s.len(); }\n",
        &[Read::Unlisted {
            path: "crates/gui/src/frame.rs".into(),
            line: 1,
            name: "per_frame".into(),
        }],
    )
);

#[test]
fn lint_readback_finds_unlisted_and_stale_reads() {
    check_audit(
        &[(
            "crates/engine/src/m.rs",
            "fn snapshot(b: &wgpu::Buffer) { b.slice(..).map_async(m, f); }\n\
             fn per_frame(b: &wgpu::Buffer) { b.slice(..).get_mapped_range(); }\n",
        )],
        &[Allowed {
            names: &["snapshot", "gone"],
            ..MAPPER
        }],
        &[
            Read::Unlisted {
                path: "crates/engine/src/m.rs".into(),
                line: 2,
                name: "per_frame".into(),
            },
            Read::Stale {
                path: "crates/engine/src/m.rs",
                name: "gone",
            },
        ],
    );
}

negative_control!(
    lint_readback_finds_unlisted_and_stale_reads,
    "the same source with its per-frame read listed and no stale entry",
    expected = "the audit does not find exactly the seeded reads",
    check_audit(
        &[(
            "crates/engine/src/m.rs",
            "fn snapshot(b: &wgpu::Buffer) { b.slice(..).map_async(m, f); }\n\
             fn per_frame(b: &wgpu::Buffer) { b.slice(..).get_mapped_range(); }\n",
        )],
        &[Allowed {
            names: &["snapshot", "per_frame"],
            ..MAPPER
        }],
        &[
            Read::Unlisted {
                path: "crates/engine/src/m.rs".into(),
                line: 2,
                name: "per_frame".into(),
            },
            Read::Stale {
                path: "crates/engine/src/m.rs",
                name: "gone",
            },
        ]
    )
);

/// A texture copied into a buffer, the screen read into data, is a read like a mapped one.
fn check_screen_read(allowed: &[Allowed]) {
    let found = audit(
        &funcs_of(&[(
            "crates/gui/src/m.rs",
            "fn grab(e: &mut wgpu::CommandEncoder) { e.copy_texture_to_buffer(a, b, c); }\n",
        )]),
        allowed,
    );
    assert!(
        found
            .iter()
            .any(|f| matches!(f, Read::Unlisted { name, .. } if name == "grab")),
        "the screen texture read into data is not found: {found:?}"
    );
}

#[test]
fn lint_readback_finds_a_screen_texture_read() {
    check_screen_read(&[]);
}

negative_control!(
    lint_readback_finds_a_screen_texture_read,
    "the screen read allowed",
    expected = "the screen texture read into data is not found",
    check_screen_read(&[Allowed {
        path: "crates/gui/src/m.rs",
        names: &["grab"],
        ..MAPPER
    }])
);

#[test]
fn lint_readback_passes_on_the_tree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let found = xtask::lint_readback::check(&root).expect("lint ran");
    assert!(
        found.is_empty(),
        "a function reads the device or reaches a read off the allow-list: {found:?}"
    );
    assert_eq!(
        ALLOWED.len(),
        16,
        "the allow-list's size changed: review each entry"
    );
}

negative_control!(
    lint_readback_passes_on_the_tree,
    "a tree with a per-frame state readback",
    expected = "a function reads the device or reaches a read off the allow-list",
    {
        let found = audit(
            &funcs_of(&[(
                "crates/engine/src/field.rs",
                "fn per_frame_state(b: &wgpu::Buffer) { b.slice(..).map_async(m, f); }\n",
            )]),
            &[],
        );
        assert!(
            found.is_empty(),
            "a function reads the device or reaches a read off the allow-list: {found:?}"
        );
    }
);
