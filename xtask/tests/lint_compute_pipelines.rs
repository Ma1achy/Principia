//! `cargo xtask lint compute-pipelines` (R-297; REQ-SYS-074): it passes on this tree; a compute pipeline created
//! outside the entry point fails it, and so does a vertex or fragment pipeline beside the passthrough, or the
//! passthrough outside the entry point, each named by file, line and identifier; comments, strings and longer
//! identifiers are not findings; `target` directories are not read.

use std::fs;
use std::path::Path;
use std::process::Command;

use validation::negative_control;
use xtask::lint_compute::{check, run, scan, Finding, ENTRY_POINT};

#[path = "../../crates/validation/tests/support/scratch.rs"]
mod scratch;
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
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "lint_compute_pipelines_ci_runner_runs_the_lint",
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
    //! QA tests for TASK-M0-44's lint, `cargo xtask lint compute-pipelines`, written from REQ-SYS-074 ("every compute
    //! pipeline must be created through the one entry point that takes the setting ... vertex and fragment pipelines keep
    //! wgpu's own path"; verify: "a lint finds no compute pipeline created outside the entry point and no vertex or fragment
    //! pipeline created through the passthrough") and the task's acceptance line ("a seeded violation of each fails it").
    //! The seeded violations are written here in shapes the implementer's tests don't use: a fully qualified call, a
    //! renamed import, a call split over lines, a pipeline in a test file and in an example, and the passthrough beside a
    //! render pipeline outside the entry point. Each test registers its negative control (R-176).
    // The file name `qa_TASK-M0-44` gives a crate name that is not snake case.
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
    fn qa_lint_compute_pipelines_seeded_shapes_fail() {
        check_each_seeded(&seeded());
    }

    negative_control!(
        qa_lint_compute_pipelines_seeded_shapes_fail,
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
    fn qa_lint_compute_pipelines_clean_tree_passes() {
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
        qa_lint_compute_pipelines_clean_tree_passes,
        "the clean tree with the display's render pipeline moved into the entry point",
        expected = "the lint flags a clean tree",
        check_clean(&tree(
            "qa44_clean_control",
            &[(ENTRY_POINT, &format!("{ENTRY_CLEAN}{RENDER_CLEAN}"))]
        ))
    );
}
