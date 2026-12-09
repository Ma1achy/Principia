//! `cargo xtask lint wgsl` over the built-in occupants, `crates/render/shaders/wgsl/frag/<slot>/` (gui_state_contract
//! §3; TASK-M7-04): each is linted as the assembler presents it, after the prelude, the library files and its
//! `// @uniform` block declared as the struct `uniforms`, so an occupant that reads `uniforms.<name>` and calls the
//! library parses, validates and is held to the float rules (R-351, R-352), its findings at its own lines. Each scratch
//! workspace holds a clean generated layer, as `lint` requires. Each test has a registered negative control (R-176).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use validation::negative_control;
use xtask::lint_wgsl::{lint, Rule, GENERATED, LIB_FILES, OCCUPANT_DIR, PRELUDE};

/// A prelude: one helper, and nothing a float rule fires on.
const PRELUDE_CLEAN: &str = "// prelude\nfn helper(x: f32) -> f32 { return x * 2.0; }\n";

/// A library file after the prelude, as `colour_space.wgsl` is.
const LIBRARY: &str =
    "// library\nfn to_lab(c: vec3<f32>) -> vec3<f32> { return c * helper(1.0); }\n";

/// An occupant that reads its uniforms and calls the library, clean: the negative control's input.
const OCCUPANT_CLEAN: &str =
    "// combiner\n// @uniform l_min: f32 = 0.0\n// @uniform l_max: f32 = 1.0\n\
fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> {\n    \
return vec3<f32>(uniforms.l_min * (1.0 - b) + uniforms.l_max * b, to_lab(rgb).yz);\n}\n";

/// The same occupant, its fifth line comparing a float with itself.
const OCCUPANT_FIRES: &str = "// combiner\n// @uniform l_min: f32 = 0.0\n// @uniform l_max: f32 = 1.0\n\
fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> {\n    \
return select(vec3<f32>(uniforms.l_min * (1.0 - b) + uniforms.l_max * b, to_lab(rgb).yz), rgb, b != b);\n}\n";

/// An occupant whose `// @uniform` line has no `:` and no `=`.
const OCCUPANT_MALFORMED: &str = "// combiner\n// @uniform l_min f32\n\
fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * uniforms.l_min; }\n";

/// The same occupant, its line well formed: the negative control's input.
#[cfg(feature = "controls")]
const OCCUPANT_WELL_FORMED: &str = "// combiner\n// @uniform l_min: f32 = 0.0\n\
fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * uniforms.l_min; }\n";

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The workspace this crate is in.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace root")
        .to_path_buf()
}

/// A scratch workspace: a `Cargo.toml`, the clean fixture as the generated layer, and `files` (each a path relative to
/// the root and its source).
fn workspace(files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = validation::scratch_path!(format!(
        "lint_wgsl_occupant_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        std::fs::write(&path, text).expect("the file");
    };
    write("Cargo.toml", "");
    let clean = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lint_wgsl/clean.wgsl");
    write(GENERATED, &read(&clean));
    for (rel, text) in files {
        write(rel, text);
    }
    root
}

fn occupant_path() -> String {
    format!("{OCCUPANT_DIR}/unlisted/test.wgsl")
}

fn library_path() -> String {
    format!("{LIB_FILES}/colour_space.wgsl")
}

/// `occupant`, after a clean prelude and library, lints and fails at its own fifth line with the self-comparison
/// rule.
fn check_fires_at_its_line(occupant: &str) {
    let root = workspace(&[
        (PRELUDE, PRELUDE_CLEAN),
        (&library_path(), LIBRARY),
        (&occupant_path(), occupant),
    ]);
    let result = lint(&root);
    let _ = std::fs::remove_dir_all(&root);
    let reports = result.expect("the occupant parses and validates as presented");
    let found: Vec<String> = reports
        .iter()
        .flat_map(|r| r.findings.iter().map(|f| f.at(&r.file)))
        .collect();
    let want = format!("{}:5: [{}] ", occupant_path(), Rule::SelfCompare);
    assert!(
        found.iter().any(|l| l.starts_with(&want)),
        "the occupant's self-comparison did not fire at its line 5: {found:?}"
    );
    assert!(
        found.iter().all(|l| l.starts_with(&occupant_path())),
        "a finding was reported off the occupant: {found:?}"
    );
}

#[test]
fn lint_wgsl_occupant_fires_at_its_line_as_presented() {
    check_fires_at_its_line(OCCUPANT_FIRES);
}

negative_control!(
    lint_wgsl_occupant_fires_at_its_line_as_presented,
    "a clean occupant must not fire",
    expected = "did not fire at its line 5",
    check_fires_at_its_line(OCCUPANT_CLEAN)
);

/// A `// @uniform` line the lint cannot present is an error naming the occupant and the line.
fn check_malformed_refused(occupant: &str) {
    let root = workspace(&[(PRELUDE, PRELUDE_CLEAN), (&occupant_path(), occupant)]);
    let result = lint(&root);
    let _ = std::fs::remove_dir_all(&root);
    let error = result.err().unwrap_or_default();
    assert!(
        error.contains(&occupant_path()) && error.contains("line 2"),
        "a malformed `// @uniform` line was not refused naming the occupant and its line: {error:?}"
    );
}

#[test]
fn lint_wgsl_occupant_refuses_a_malformed_uniform() {
    check_malformed_refused(OCCUPANT_MALFORMED);
}

negative_control!(
    lint_wgsl_occupant_refuses_a_malformed_uniform,
    "a well-formed `// @uniform` line lints",
    expected = "was not refused naming the occupant",
    check_malformed_refused(OCCUPANT_WELL_FORMED)
);

mod occupant_context {
    //! Tests for the lint context of a built-in occupant (`xtask::lint_wgsl::occupant_context`): a built-in occupant is linted as the assembler presents it, after the prelude, the library files
    //! and its `// @uniform` block declared as the struct `uniforms`; a `// @uniform` line without a name before `:` or a
    //! type between `:` and `=` is an error. They kill the three mutants CI's shards left alive on the PR head
    //! (`lint_wgsl.rs` `occupant_context`: `&&` → `||` in the name/type filter, and each `!` of the two newline guards).
    //!
    //! Each test takes its subject as an argument, and its negative control runs it on a wrong one.

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment_after, occupant_context};

    /// An occupant that reads a uniform and calls a library function.
    const OCCUPANT: &str = "// @uniform k: f32 = 0.5\n\
fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return lib_scale(rgb) * uniforms.k * b; }\n";

    const LIBRARY: &str = "fn lib_scale(c: vec3<f32>) -> vec3<f32> { return c * 2.0; }\n";

    /// The context `ctx` gives for (prelude, library, occupant) must let the occupant parse and validate after it: the
    /// library's function and the `uniforms` struct reachable, each piece on its own lines, whether or not the piece before
    /// it ends in a newline.
    fn check_presented(ctx: fn(&str, &[String], &str) -> Result<String, String>) {
        let cases: [(&str, Vec<String>); 4] = [
            // The prelude ends in a comment and no newline: the library must start a new line.
            (
                "// prelude, no newline at the end",
                vec![LIBRARY.to_owned()],
            ),
            // The library ends in a comment and no newline: the uniform block must start a new line.
            (
                "// prelude\n",
                vec![format!("{LIBRARY}// library, no newline at the end")],
            ),
            // Two library files, the first without a final newline.
            (
                "// prelude\n",
                vec![
                    "// first library file, no newline".to_owned(),
                    LIBRARY.to_owned(),
                ],
            ),
            // Well-formed newlines throughout.
            ("// prelude\n", vec![LIBRARY.to_owned()]),
        ];
        for (prelude, library) in cases {
            let context = ctx(prelude, &library, OCCUPANT)
                .unwrap_or_else(|e| panic!("occupant context refused: {e}"));
            let result = check_fragment_after(&context, OCCUPANT);
            assert!(
                result.is_ok(),
                "occupant not presented as the assembler does: {:?}\n--- context ---\n{context}",
                result.err()
            );
        }
    }

    #[test]
    fn occupant_context_presents_each_piece_on_its_own_lines() {
        check_presented(occupant_context);
    }

    negative_control!(
        occupant_context_presents_each_piece_on_its_own_lines,
        "pieces joined without the newline a piece lacks",
        expected = "not presented",
        check_presented(|prelude, library, _| {
            Ok(format!(
        "{prelude}{}struct U {{\n    k: f32,\n}}\n@group(0) @binding(1) var<uniform> uniforms: U;\n",
        library.concat()
    ))
        })
    );

    /// Every `// @uniform` line lacking a name before `:` or a type between `:` and `=` is refused.
    fn check_malformed(ctx: fn(&str, &[String], &str) -> Result<String, String>) {
        for line in [
            "// @uniform : f32 = 0.0",
            "// @uniform k: = 0.0",
            "// @uniform   :   = 0.0",
            "// @uniform k f32 = 0.0",
            "// @uniform k: f32",
        ] {
            let occupant = format!(
                "{line}\nfn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> {{ return rgb; }}\n"
            );
            assert!(
                ctx("// prelude\n", &[], &occupant).is_err(),
                "malformed uniform line accepted: `{line}`"
            );
        }
    }

    #[test]
    fn occupant_context_refuses_a_uniform_without_name_or_type() {
        check_malformed(occupant_context);
    }

    negative_control!(
        occupant_context_refuses_a_uniform_without_name_or_type,
        "a context that accepts every line",
        expected = "malformed uniform line accepted",
        check_malformed(|prelude, _, _| Ok(prelude.to_owned()))
    );
}

/// Every shipped occupant, under every slot directory, lints clean as the assembler presents it: the real workspace is
/// linted, and each file under [`OCCUPANT_DIR`] must have a report with no findings.
fn check_shipped_occupants_lint(dir: &str) {
    let root = repo();
    let result = lint(&root);
    let reports = match result {
        Ok(r) => r,
        Err(e) => panic!("the shipped occupants did not lint: {e}"),
    };
    let shipped: Vec<_> = reports.iter().filter(|r| r.file.starts_with(dir)).collect();
    assert!(
        ["combiner", "source", "recolour", "math", "constant", "colour", "value"]
            .iter()
            .all(|slot| shipped
                .iter()
                .any(|r| r.file.contains(&format!("/{slot}/")))),
        "a slot directory has no linted occupant: {:?}",
        shipped.iter().map(|r| &r.file).collect::<Vec<_>>()
    );
    assert_clean(&shipped);
}

/// Every report in `reports` has no findings.
fn assert_clean(reports: &[&xtask::lint_wgsl::FileReport]) {
    for report in reports {
        assert!(
            report.findings.is_empty(),
            "{} was not linted clean: {:?}",
            report.file,
            report.findings
        );
    }
}

/// A shipped-style occupant, in a scratch workspace, lints with the float-rule finding the guard would report as not
/// clean: the clean occupant has none, the one comparing a float with itself has one.
fn check_findings_are_seen(occupant: &str) {
    let root = workspace(&[
        (PRELUDE, PRELUDE_CLEAN),
        (&library_path(), LIBRARY),
        (&occupant_path(), occupant),
    ]);
    let result = lint(&root);
    let _ = std::fs::remove_dir_all(&root);
    let reports = result.expect("the occupant parses and validates as presented");
    let own: Vec<_> = reports
        .iter()
        .filter(|r| r.file == occupant_path())
        .collect();
    assert_eq!(own.len(), 1, "the occupant was not linted: {reports:?}");
    assert_clean(&own);
}

#[test]
fn lint_wgsl_occupant_a_clean_shipped_style_occupant_has_no_findings() {
    check_findings_are_seen(OCCUPANT_CLEAN);
}

negative_control!(
    lint_wgsl_occupant_a_clean_shipped_style_occupant_has_no_findings,
    "an occupant comparing a float with itself carries a finding, which the clean-report assertion refuses",
    expected = "was not linted clean",
    check_findings_are_seen(OCCUPANT_FIRES)
);

#[test]
fn lint_wgsl_occupant_shipped_occupants_lint_as_presented() {
    check_shipped_occupants_lint(OCCUPANT_DIR);
}

negative_control!(
    lint_wgsl_occupant_shipped_occupants_lint_as_presented,
    "a directory holding no shipped occupant has no slot directory to lint",
    expected = "a slot directory has no linted occupant",
    check_shipped_occupants_lint("crates/render/shaders/wgsl/elsewhere")
);
