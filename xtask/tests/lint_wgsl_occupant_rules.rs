//! `cargo xtask lint wgsl`'s occupant rules (TASK-M1-15; render contract Part 4, "The occupant rules `cargo xtask lint
//! wgsl` checks"):
//! - REQ-RENDER-015: no `isnan` or NaN self-comparison (the float rules), and every use of a read of `ftle` guarded by
//!   `has_ftle && ftle_valid` for its sample, aggregates included (R-255), and of `ensemble_spread` by `has_ensemble()`
//!   (R-145), in an occupant that is not a debug view (`lint_wgsl_occupant_fixtures_*`);
//! - REQ-RENDER-018: no fragment-stage WGSL reads `r_sh` or `p_sh` but the read side's `sample_read`
//!   (`lint_wgsl_occupant_shadow_*`);
//! - REQ-COL-005: a colour occupant names no payload buffer, decodes no packed word by hand, and reads no chart,
//!   integrator or scheduler identifier (`lint_wgsl_occupant_fixtures_*`, `lint_wgsl_occupant_deny_list_*`);
//! - PIT-3: one fixture with an `isnan`, a `raw != raw`, a raw payload read and an `r_sh` read fails each rule
//!   (`lint_wgsl_occupant_pit3_*`);
//! - the exceptions the definitions name are each needed, and each only for its rule (`lint_wgsl_occupant_exceptions_*`);
//!   that the repository, the checked-in runtime WGSL among it, lints clean is CI's `cargo xtask lint wgsl` step (R-909
//!   retired the test of it here).
//!
//! Each fixture under `tests/fixtures/lint_wgsl/occupant/` marks every finding it must give with `// fires <rule>` on
//! its line; a fixture without marks must give none. Each test registers its negative control (R-176).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use validation::negative_control;
use xtask::lint_wgsl::{
    accessors, check, check_fragment, check_fragment_after, check_occupant_after, excepted, lint,
    occupancy, uniform_block, view_context, Occupancy, Rule, DEBUG_OCCUPANTS, DEBUG_VIEWS,
    EXCEPTIONS, GENERATED, LIB_FILES, OCCUPANT_DIR, PRELUDE, READ_SIDE_FILE, REDUCTION_VIEWS,
    RUNTIME_DEBUG, RUNTIME_DIR, SOURCE_DIR, STAIN_DIR,
};

/// The fixtures' directory.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lint_wgsl/occupant")
}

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

/// A scratch workspace holding the repository's prelude, library, generated layer, read side and stain context, and
/// `occupant` at `rel`.
fn workspace(rel: &str, occupant: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "lint_wgsl_occupant_rules_{}_{}",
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
    let repo = repo();
    for file in [PRELUDE, GENERATED, READ_SIDE_FILE] {
        write(file, &read(&repo.join(file)));
    }
    for dir in [LIB_FILES, STAIN_DIR] {
        for entry in std::fs::read_dir(repo.join(dir)).expect("the directory") {
            let path = entry.expect("an entry").path();
            let name = path
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            if name.ends_with(".wgsl") {
                write(&format!("{dir}/{name}"), &read(&path));
            }
        }
    }
    write(rel, occupant);
    root
}

/// The findings `cargo xtask lint wgsl` gives `occupant` placed at `rel`, each `(line, rule)`; every finding is at
/// `rel`.
fn findings_at(rel: &str, occupant: &str) -> BTreeSet<(u32, String)> {
    let root = workspace(rel, occupant);
    let result = lint(&root);
    let _ = std::fs::remove_dir_all(&root);
    let reports = result.unwrap_or_else(|e| panic!("{rel} did not lint: {e}"));
    let mut out = BTreeSet::new();
    for r in &reports {
        for f in &r.findings {
            assert_eq!(r.file, rel, "a finding off the occupant: {}", f.at(&r.file));
            out.insert((f.line.unwrap_or(0), f.rule.to_string()));
        }
    }
    out
}

/// The findings `text` marks: each line's `// fires <rule>, <rule>`.
fn marks(text: &str) -> BTreeSet<(u32, String)> {
    let mut out = BTreeSet::new();
    for (k, line) in (1u32..).zip(text.lines()) {
        if let Some((_, rules)) = line.split_once("// fires ") {
            for rule in rules.split(", ") {
                out.insert((k, rule.trim().to_owned()));
            }
        }
    }
    out
}

/// Where a fixture is placed: a `debug_` fixture as a hand-written debug view, a `source_` fixture as a built-in
/// source, any other as a colour occupant.
fn placed(name: &str) -> String {
    if name.starts_with("debug_") {
        format!("{DEBUG_OCCUPANTS}/test.wgsl")
    } else if name.starts_with("source_") {
        format!("{SOURCE_DIR}/test.wgsl")
    } else {
        format!("{OCCUPANT_DIR}/colour/test.wgsl")
    }
}

/// The fixture `name`, linted where it is placed, gives exactly the findings it marks.
fn check_fixture(name: &str, text: &str) {
    let found = findings_at(&placed(name), text);
    let want = marks(text);
    assert!(
        found == want,
        "{name} does not fire as marked: found {found:?}, marked {want:?}"
    );
}

/// Every fixture's names, sorted.
fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixtures())
        .expect("the fixtures")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n.ends_with(".wgsl"))
        .collect();
    names.sort();
    names
}

/// Every fixture fires as marked, and every occupant rule is marked somewhere: each is shown able to fire (PIT-3).
fn check_all_fixtures(transform: fn(&str) -> String) {
    let mut fired = BTreeSet::new();
    for name in fixture_names() {
        let text = transform(&read(&fixtures().join(&name)));
        check_fixture(&name, &text);
        fired.extend(marks(&text).into_iter().map(|(_, r)| r));
    }
    for rule in [
        Rule::ShadowRead,
        Rule::PayloadBuffer,
        Rule::RawWord,
        Rule::ChartState,
        Rule::IntegratorState,
        Rule::SchedulerState,
        Rule::Guard,
    ] {
        assert!(fired.contains(&rule.to_string()), "no fixture fires {rule}");
    }
}

#[test]
fn lint_wgsl_occupant_fixtures_fire_as_marked() {
    check_all_fixtures(str::to_owned);
}

negative_control!(
    lint_wgsl_occupant_fixtures_fire_as_marked,
    "the fixtures with their marks removed, as a rule that fires nowhere would leave them",
    expected = "does not fire as marked",
    check_all_fixtures(|t| t.replace("// fires ", "// "))
);

/// The PIT-3 fixture breaks the isnan, self-comparison, payload-buffer and shadow rules, each.
fn check_pit3(text: &str) {
    let rules: BTreeSet<String> = findings_at(&placed("pit3"), text)
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    for rule in [
        Rule::IsInfNan,
        Rule::SelfCompare,
        Rule::PayloadBuffer,
        Rule::ShadowRead,
    ] {
        assert!(
            rules.contains(&rule.to_string()),
            "the PIT-3 fixture does not fail {rule}: {rules:?}"
        );
    }
}

#[test]
fn lint_wgsl_occupant_pit3_fixture_fails_each_rule() {
    check_pit3(&read(&fixtures().join("pit3.wgsl")));
}

negative_control!(
    lint_wgsl_occupant_pit3_fixture_fails_each_rule,
    "the PIT-3 fixture with its shadow read made a read of r",
    expected = "does not fail shadow-read",
    check_pit3(&read(&fixtures().join("pit3.wgsl")).replace("r_sh[0]", "r[0]"))
);

// ── The deny-list, member by member ───────────────────────────────────────────────────────────────────────────────

/// A colour occupant reading `ctx.<path>`, its third line the read.
fn reading(path: &str) -> String {
    format!(
        "// reads ctx.{path}\nfn colour(ctx: Ctx) -> vec3<f32> {{\n    let x = ctx.{path};\n    return vec3<f32>(0.0);\n}}\n"
    )
}

/// Every member of the quad lane and of the read side's parameters gives the deny-list's rule, or none.
fn check_deny_list(table: &[(&str, Option<Rule>)]) {
    let rel = placed("deny");
    for &(path, rule) in table {
        let found = findings_at(&rel, &reading(path));
        let want: BTreeSet<(u32, String)> = rule.into_iter().map(|r| (3, r.to_string())).collect();
        assert!(found == want, "ctx.{path}: found {found:?}, not {want:?}");
    }
}

/// `ctx.quad`'s members (the stain context's `CtxQuad`) and `ctx.params`' (`ReadParams`), with their rules.
const DENY: [(&str, Option<Rule>); 20] = [
    ("quad.index", None),
    ("quad.tl", Some(Rule::ChartState)),
    ("quad.centre", Some(Rule::ChartState)),
    ("quad.half_width", Some(Rule::ChartState)),
    ("quad.uv", None),
    ("quad.sample_count", None),
    ("quad.depth", Some(Rule::SchedulerState)),
    ("quad.state", Some(Rule::SchedulerState)),
    ("quad.impurity", Some(Rule::SchedulerState)),
    ("quad.spread", Some(Rule::SchedulerState)),
    ("quad.suspect_frac", Some(Rule::SchedulerState)),
    ("quad.priority", Some(Rule::SchedulerState)),
    ("quad.cache_age", Some(Rule::SchedulerState)),
    ("quad.coherence", Some(Rule::SchedulerState)),
    ("quad.ancestor_gap", Some(Rule::SchedulerState)),
    ("quad.dominant_outcome", Some(Rule::SchedulerState)),
    ("params.dt_macro", Some(Rule::IntegratorState)),
    ("params.delta_0", Some(Rule::IntegratorState)),
    ("params.n_renorm", Some(Rule::IntegratorState)),
    ("params.horizon_steps", None),
];

#[test]
fn lint_wgsl_occupant_deny_list_member_by_member() {
    check_deny_list(&DENY);
}

negative_control!(
    lint_wgsl_occupant_deny_list_member_by_member,
    "the quad-local coordinate taken for the scheduler's",
    expected = "ctx.quad.uv: found",
    check_deny_list(&[("quad.uv", Some(Rule::SchedulerState))])
);

/// A context whose `Ctx` has a chart lane and a `RenderQuad`, as the harness's lanes do: each read gives `want`.
fn check_chart_lane(read_member: &str, want: Option<Rule>) {
    let prefix = "struct Chart { z: f32 }\nstruct RenderQuad { quad_depth: u32 }\n\
                  struct Ctx { chart: Chart, quad: RenderQuad, x: f32 }\n";
    let source = format!("fn colour(ctx: Ctx) -> f32 {{\n    return f32({read_member});\n}}\n");
    let found: Vec<Rule> =
        check_occupant_after(prefix, &source, Occupancy::Guarded, &BTreeSet::new())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|f| f.rule)
            .collect();
    let want: Vec<Rule> = want.into_iter().collect();
    assert_eq!(found, want, "{read_member} gives {found:?}, not {want:?}");
}

#[test]
fn lint_wgsl_occupant_deny_list_chart_lane_and_render_quad() {
    check_chart_lane("ctx.chart.z", Some(Rule::ChartState));
    check_chart_lane("ctx.quad.quad_depth", Some(Rule::SchedulerState));
    check_chart_lane("ctx.x", None);
}

negative_control!(
    lint_wgsl_occupant_deny_list_chart_lane_and_render_quad,
    "a plain member of Ctx taken for the chart's",
    expected = "ctx.x gives",
    check_chart_lane("ctx.x", Some(Rule::ChartState))
);

/// The deny-list finding for `read_member`, under a context with a chart lane, a `RenderQuad` and the read params,
/// names `whose` state it reads.
fn check_whose(read_member: &str, whose: &str) {
    let prefix = "struct Chart { z: f32 }\nstruct RenderQuad { quad_depth: u32 }\nstruct ReadParams { dt_macro: f32 }\n\
                  struct Ctx { chart: Chart, quad: RenderQuad, params: ReadParams }\n";
    let source = format!("fn colour(ctx: Ctx) -> f32 {{\n    return f32({read_member});\n}}\n");
    let found = check_occupant_after(prefix, &source, Occupancy::Guarded, &BTreeSet::new())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        found.len() == 1 && found[0].what.contains(&format!("{whose} state")),
        "{read_member} is not named {whose} state: {found:?}"
    );
}

#[test]
fn lint_wgsl_occupant_deny_list_names_whose_state() {
    check_whose("ctx.chart.z", "the chart's");
    check_whose("ctx.params.dt_macro", "the integrator's");
    check_whose("ctx.quad.quad_depth", "the scheduler's");
}

negative_control!(
    lint_wgsl_occupant_deny_list_names_whose_state,
    "the chart's state named the scheduler's",
    expected = "is not named the scheduler's state",
    check_whose("ctx.chart.z", "the scheduler's")
);

// ── The shadow rule outside the occupants ─────────────────────────────────────────────────────────────────────────

/// A hand-written fragment file with a stored `SimState*` holding the shadow, its function `f` reading `r_sh`.
const SHADOW_FILE: &str =
    "struct SimStateTest { r: array<vec2<f32>, 3>, r_sh: array<vec2<f32>, 3> }\n\
                           fn f(s: SimStateTest) -> f32 {\n    return s.r_sh[0].x + s.r[0].x;\n}\n";

/// The shadow rule holds in every fragment-stage file, the read side's `sample_read` its one reader: the generated layer
/// and read side give no shadow finding, a function of another name reading it there does, and so does a hand-written
/// file, alone or after a prefix.
fn check_shadow(reader: &str) {
    let layer = read(&repo().join(GENERATED));
    let side = read(&repo().join(READ_SIDE_FILE));
    let shadow = |found: Vec<xtask::lint_wgsl::Finding>| {
        found
            .into_iter()
            .filter(|f| f.rule == Rule::ShadowRead)
            .count()
    };
    let joined = format!("{layer}\n{side}");
    assert_eq!(
        shadow(check(&joined).unwrap_or_else(|e| panic!("{e}"))),
        0,
        "the read side's {reader} reads the shadow as a sample"
    );
    let renamed = joined.replace(&format!("fn {reader}("), "fn other_reader(");
    assert_eq!(
        shadow(check(&renamed).unwrap_or_else(|e| panic!("{e}"))),
        4,
        "another function's reads of r_sh and p_sh are not found"
    );
    assert_eq!(
        shadow(check_fragment(SHADOW_FILE).unwrap_or_else(|e| panic!("{e}"))),
        1
    );
    let after = check_fragment_after("const K: f32 = 1.0;\n", SHADOW_FILE)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        after.iter().map(|f| (f.rule, f.line)).collect::<Vec<_>>(),
        vec![(Rule::ShadowRead, Some(3))]
    );
}

#[test]
fn lint_wgsl_occupant_shadow_read_only_by_the_read_side() {
    check_shadow("sample_read");
}

negative_control!(
    lint_wgsl_occupant_shadow_read_only_by_the_read_side,
    "a reader the read side does not have: its sample_read keeps reading the shadow under its own name",
    expected = "another function's reads of r_sh and p_sh are not found",
    check_shadow("no_such_reader")
);

// ── Occupancy, the exceptions and the accessors ───────────────────────────────────────────────────────────────────

/// Each kind of file is the occupant it should be.
fn check_occupancy(table: &[(String, Option<Occupancy>)]) {
    for (rel, want) in table {
        assert_eq!(occupancy(rel), *want, "{rel}");
    }
}

fn occupancy_table() -> Vec<(String, Option<Occupancy>)> {
    vec![
        (format!("{DEBUG_VIEWS}/ftle.wgsl"), Some(Occupancy::Debug)),
        (
            format!("{REDUCTION_VIEWS}/r_dircos.wgsl"),
            Some(Occupancy::Debug),
        ),
        (
            format!("{DEBUG_OCCUPANTS}/s_depth.wgsl"),
            Some(Occupancy::Debug),
        ),
        (
            format!("{RUNTIME_DEBUG}/presets/uv_quad_colour.wgsl"),
            Some(Occupancy::Debug),
        ),
        (
            format!("{RUNTIME_DIR}/field_ramp/ftle.wgsl"),
            Some(Occupancy::Guarded),
        ),
        (
            format!("{OCCUPANT_DIR}/colour/outcome_state.wgsl"),
            Some(Occupancy::Guarded),
        ),
        (
            format!("{OCCUPANT_DIR}/combiner/multiply.wgsl"),
            Some(Occupancy::Guarded),
        ),
        (format!("{SOURCE_DIR}/ftle.wgsl"), Some(Occupancy::Source)),
        (
            format!("{OCCUPANT_DIR}/sources/ftle.wgsl"),
            Some(Occupancy::Guarded),
        ),
        (GENERATED.to_owned(), None),
        (READ_SIDE_FILE.to_owned(), None),
        (PRELUDE.to_owned(), None),
        (format!("{STAIN_DIR}/context.wgsl"), None),
        (
            "crates/render/shaders/wgsl/compositor/blur.wgsl".to_owned(),
            None,
        ),
        (format!("{RUNTIME_DIR}.wgsl"), None),
    ]
}

#[test]
fn lint_wgsl_occupant_occupancy_by_path() {
    check_occupancy(&occupancy_table());
}

negative_control!(
    lint_wgsl_occupant_occupancy_by_path,
    "a field ramp taken for a debug view",
    expected = "field_ramp/ftle.wgsl",
    check_occupancy(&[(
        format!("{RUNTIME_DIR}/field_ramp/ftle.wgsl"),
        Some(Occupancy::Debug)
    )])
);

/// Every `.wgsl` file of the repository whose path begins with `prefix`.
fn files_from(prefix: &str) -> Vec<String> {
    let root = repo();
    let (dir, _) = prefix.rsplit_once('/').expect("a directory");
    let mut out: Vec<String> = std::fs::read_dir(root.join(dir))
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| {
            format!(
                "{dir}/{}",
                e.expect("an entry").file_name().to_string_lossy()
            )
        })
        .filter(|rel| rel.starts_with(prefix) && rel.ends_with(".wgsl"))
        .collect();
    out.sort();
    out
}

/// Each exception is needed: every repository file it covers breaks its rule without it; and it excepts that rule only.
fn check_exceptions(exceptions: &[(&str, Rule)]) {
    let root = repo();
    let context = view_context(&root).unwrap_or_else(|e| panic!("{e}"));
    let layer = read(&root.join(GENERATED));
    let side = read(&root.join(READ_SIDE_FILE));
    let accessors = accessors(&layer, &side).unwrap_or_else(|e| panic!("{e}"));
    for &(prefix, rule) in exceptions {
        let files = files_from(prefix);
        assert!(!files.is_empty(), "the exception {prefix} covers no file");
        for rel in files {
            let source = read(&root.join(&rel));
            let occupancy = occupancy(&rel).expect("an occupant");
            let prefix_text = format!(
                "{context}{}",
                uniform_block(&source).unwrap_or_else(|e| panic!("{e}"))
            );
            let found = check_occupant_after(&prefix_text, &source, occupancy, &accessors)
                .unwrap_or_else(|e| panic!("{rel}: {e}"));
            assert!(
                found.iter().any(|f| f.rule == rule),
                "{rel} does not break {rule} without its exception"
            );
            assert!(excepted(&rel, rule), "{rel} is not excepted from {rule}");
            assert!(
                !excepted(&rel, Rule::Guard),
                "{rel} is excepted from the guard rule"
            );
        }
    }
}

#[test]
fn lint_wgsl_occupant_exceptions_are_each_needed() {
    check_exceptions(&EXCEPTIONS);
}

negative_control!(
    lint_wgsl_occupant_exceptions_are_each_needed,
    "an exception for the r_sh view's rule given as the scheduler rule",
    expected = "does not break scheduler-state without its exception",
    check_exceptions(&[(
        "crates/render/frag/debug/generated/r_sh.wgsl",
        Rule::SchedulerState
    )])
);

/// The generated accessors are the unpack layer's and the read side's functions, and nothing else.
fn check_accessors(want: &str) {
    let layer = read(&repo().join(GENERATED));
    let side = read(&repo().join(READ_SIDE_FILE));
    let names = accessors(&layer, &side).unwrap_or_else(|e| panic!("{e}"));
    for name in [
        "fgw_length_raw",
        "fgw_symbol",
        "sd_last_symbol_valid",
        "sample_read",
        "ic_read",
        want,
    ] {
        assert!(names.contains(name), "`{name}` is not a generated accessor");
    }
    for name in ["dbg_hash_word", "colour", "debug_invalid"] {
        assert!(
            !names.contains(name),
            "`{name}` is taken for a generated accessor"
        );
    }
    assert!(
        accessors("fn (", "").is_err(),
        "a layer that does not parse gives accessors"
    );
}

#[test]
fn lint_wgsl_occupant_accessors_are_the_generated_functions() {
    check_accessors("benettin_delta");
}

negative_control!(
    lint_wgsl_occupant_accessors_are_the_generated_functions,
    "a presentation function taken for a generated accessor",
    expected = "`dbg_hash_word` is not a generated accessor",
    check_accessors("dbg_hash_word")
);

// ── A tier constant in a `const` declaration ─────────────────────────────────────────────────────────────────────

/// A context with the prelude's tier constant, a read-side `SimState` and `Ctx`.
const TIER_PREFIX: &str =
    "const has_ftle: bool = true;\nstruct SimState { ftle: f32, ftle_valid: bool }\n\
                           struct Ctx { sample: SimState }\n";

/// An occupant whose guard is `guard`, after `declarations`: with a tier constant in a `const`, it lints, and its one
/// read of `ftle` is reported as a guard finding that names why it could not be checked.
fn check_const_tier(declarations: &str, guard: &str) {
    let source = format!(
        "{declarations}\nfn colour(ctx: Ctx) -> f32 {{\n    if ({guard} && ctx.sample.ftle_valid) {{\n        \
         return ctx.sample.ftle;\n    }}\n    return 0.0;\n}}\n"
    );
    let found = check_occupant_after(TIER_PREFIX, &source, Occupancy::Guarded, &BTreeSet::new())
        .unwrap_or_else(|e| panic!("the occupant did not lint: {e}"));
    assert!(
        found.len() == 1
            && found[0].rule == Rule::Guard
            && found[0].line == Some(4)
            && found[0].what.contains("its guard cannot be checked")
            && found[0].what.contains("const"),
        "the read under a const tier constant is not reported unchecked: {found:?}"
    );
}

#[test]
fn lint_wgsl_occupant_const_tier_is_reported_unchecked() {
    check_const_tier("const USE_FTLE: bool = has_ftle;", "USE_FTLE");
}

negative_control!(
    lint_wgsl_occupant_const_tier_is_reported_unchecked,
    "the tier constant read in the branch condition itself, which the guard checks and finds guarded",
    expected = "is not reported unchecked",
    check_const_tier("", "has_ftle")
);

/// A `field` uniform is written into the code by the assembler, so it is not a member of the uniform block.
fn check_field_uniform_absent(ty: &str) {
    let block = uniform_block(&format!(
        "// @uniform pick: {ty} = state\n// @uniform gain: f32 = 1.0\n"
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(block.contains("gain: f32"), "{block}");
    assert!(
        !block.contains("pick"),
        "a field uniform is in the block: {block}"
    );
}

#[test]
fn a_field_uniform_is_not_in_the_block() {
    check_field_uniform_absent("field");
}

negative_control!(
    a_field_uniform_is_not_in_the_block,
    "a uniform of another type is in the block",
    expected = "is in the block",
    check_field_uniform_absent("u32")
);

mod guarded {
    //! QA tests for TASK-M1-15, written from the requirements it closes and the definitions it writes (render contract
    //! Part 4, "The occupant rules `cargo xtask lint wgsl` checks"), not from the lint's code:
    //! - REQ-RENDER-015 / REQ-COL-069 "guarded": in a colour, brightness or post occupant that is not a debug view, every
    //!   use of a read of `ftle` sits where `has_ftle && s.ftle_valid` holds for the sample `s` it was read from (in the
    //!   branch an `if` on that conjunction takes, with further conjuncts allowed, or after an `if` on its negation that
    //!   returns); `ensemble_spread` is guarded by `has_ensemble()`; the one unguarded use is the absence test, a
    //!   `bitcast<u32>` compared by `==` or `!=`; an aggregate relying on NaN propagation or `min`/`max`/`clamp` on NaN
    //!   fails (R-255); a debug view is not held to the guard; the checked-in runtime WGSL is covered; `isnan` and NaN
    //!   self-comparisons fail in an occupant (`qa_m1_15_guard_*`, `qa_m1_15_nan_*`).
    //! - REQ-RENDER-018 / REQ-RENDER-086: no fragment-stage WGSL reads `r_sh` or `p_sh` of a stored or read-side
    //!   `SimState` but the read side's `sample_read`; the shadow's own field views are excepted from that rule only
    //!   (`qa_m1_15_shadow_*`).
    //! - REQ-COL-005 / REQ-COL-069: a colour occupant names no `var<storage>` global, uses `ctx.sample.word` only whole
    //!   as a generated accessor's argument, and reads none of the chart, integrator or scheduler identifiers Part 4 lists,
    //!   while the identifiers Part 4 says are not those stay clean (`qa_m1_15_seams_*`).
    //!
    //! Each case is linted by `xtask::lint_wgsl::lint` over a scratch copy of the repository's fragment and shader trees
    //! with the probe files added, so the real context, exceptions and occupancy apply. Each test registers its negative
    //! control (R-176).

    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use validation::negative_control;
    use xtask::lint_wgsl::{lint, FRAG_DIR, LIB_DIR, READ_SIDE_FILE};

    /// The workspace root.
    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the workspace root")
            .to_path_buf()
    }

    fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("a directory");
        for entry in std::fs::read_dir(from).expect("a directory") {
            let path = entry.expect("an entry").path();
            let dest = to.join(path.file_name().expect("a name"));
            if path.is_dir() {
                copy_tree(&path, &dest);
            } else {
                std::fs::copy(&path, &dest).expect("a copy");
            }
        }
    }

    /// The marker a probe line carries for each finding it must give: `// qa: <rule>, <rule>`.
    const MARK: &str = "// qa: ";

    /// A probe file: its path relative to the root, and its text. `append` adds the text to the repository's file at that
    /// path instead of replacing it.
    struct Probe {
        rel: String,
        text: String,
        append: bool,
    }

    fn put(rel: &str, text: &str) -> Probe {
        Probe {
            rel: rel.to_owned(),
            text: text.to_owned(),
            append: false,
        }
    }

    fn append(rel: &str, text: &str) -> Probe {
        Probe {
            rel: rel.to_owned(),
            text: text.to_owned(),
            append: true,
        }
    }

    /// Each file's findings as `(line, rule)`, for the repository's trees with `probes` written in, by `lint`.
    fn lint_with(probes: &[Probe]) -> BTreeMap<String, BTreeSet<(u32, String)>> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_m1_15_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the root");
        std::fs::write(root.join("Cargo.toml"), "").expect("Cargo.toml");
        let repo = repo();
        copy_tree(&repo.join(FRAG_DIR), &root.join(FRAG_DIR));
        copy_tree(&repo.join(LIB_DIR), &root.join(LIB_DIR));
        for p in probes {
            let path = root.join(&p.rel);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            let text = if p.append {
                let base = std::fs::read_to_string(&path).expect("the file appended to");
                format!("{base}\n{}", p.text)
            } else {
                p.text.clone()
            };
            std::fs::write(&path, text).expect("the probe");
        }
        let result = lint(&root);
        let _ = std::fs::remove_dir_all(&root);
        let reports = result.unwrap_or_else(|e| panic!("the probes did not lint: {e}"));
        reports
            .into_iter()
            .map(|r| {
                let set = r
                    .findings
                    .iter()
                    .map(|f| (f.line.unwrap_or(0), f.rule.to_string()))
                    .collect();
                (r.file, set)
            })
            .collect()
    }

    /// The findings a probe's text marks, with `offset` added to each line (an appended probe's lines follow the file's).
    fn marked(text: &str, offset: u32) -> BTreeSet<(u32, String)> {
        let mut out = BTreeSet::new();
        for (k, line) in (1u32..).zip(text.lines()) {
            if let Some((_, rules)) = line.split_once(MARK) {
                for rule in rules.split(',') {
                    out.insert((k + offset, rule.trim().to_owned()));
                }
            }
        }
        out
    }

    /// Every probe gives exactly the findings it marks, and every file of the repository's trees stays clean.
    fn check_probes(probes: &[Probe]) {
        let found = lint_with(probes);
        let mut seen = BTreeSet::new();
        for p in probes {
            let offset = if p.append {
                let base =
                    std::fs::read_to_string(repo().join(&p.rel)).expect("the file appended to");
                u32::try_from(format!("{base}\n").lines().count()).expect("a line count")
            } else {
                0
            };
            let want = marked(&p.text, offset);
            let got = found.get(&p.rel).cloned().unwrap_or_default();
            assert!(
                got == want,
                "{}: the lint does not find what Part 4 says: found {got:?}, expected {want:?}",
                p.rel
            );
            seen.insert(p.rel.clone());
        }
        for (file, f) in &found {
            if !seen.contains(file) {
                assert!(
                    f.is_empty(),
                    "{file}, a repository file, has findings: {f:?}"
                );
            }
        }
    }

    /// `probes` with every mark dropped: the lint, unchanged, then disagrees with the probe, so the test can fail.
    #[cfg(feature = "controls")]
    fn unmarked(probes: Vec<Probe>) -> Vec<Probe> {
        probes
            .into_iter()
            .map(|p| Probe {
                text: p.text.replace(MARK, "// was: "),
                ..p
            })
            .collect()
    }

    // ── REQ-RENDER-015: the guard ───────────────────────────────────────────────────────────────────────────────────

    /// Uses that Part 4 calls guarded: the conjunction with a further conjunct, the negation that returns first, the
    /// absence test, an aggregate that skips invalid samples, and `has_ensemble()`.
    const GUARDED: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    if (has_ftle && ctx.sample.ftle_valid && ctx.sample.t_end_step > 0u) {
        return ramp_viridis(ctx.sample.ftle);
    }
    if (bitcast<u32>(ctx.sample.ftle) == 0x7fc00000u) {
        return vec3<f32>(0.0);
    }
    if (bitcast<u32>(ctx.sample.ftle) != 0x7fc00000u) {
        return vec3<f32>(0.5);
    }
    return vec3<f32>(1.0);
}

fn negation_returns(ctx: Ctx) -> vec3<f32> {
    if (!has_ftle || !ctx.sample.ftle_valid) {
        return vec3<f32>(0.0);
    }
    return ramp_viridis(ctx.sample.ftle);
}

fn negated_conjunction_returns(ctx: Ctx) -> f32 {
    if (!(has_ftle && ctx.sample.ftle_valid)) {
        return 0.0;
    }
    var keep = ctx.sample.ftle;
    return keep * 2.0;
}

fn aggregate_max(ctx: Ctx) -> f32 {
    var hi = 0.0;
    for (var k = 0u; k < 4u; k = k + 1u) {
        let s = sample_read(k, 0.0, false, vec3<f32>(1.0), ctx.params);
        if (has_ftle && s.ftle_valid) {
            hi = max(hi, s.ftle);
        }
    }
    return hi;
}

fn spread(ctx: Ctx) -> vec3<f32> {
    if (!has_ensemble()) {
        return vec3<f32>(0.0);
    }
    return ramp_viridis(ctx.sample.ensemble_spread);
}
";

    /// Uses that Part 4 calls unguarded, each marked.
    const UNGUARDED: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    if (has_ftle || ctx.sample.ftle_valid) {
        return ramp_viridis(ctx.sample.ftle); // qa: guard
    }
    return vec3<f32>(0.0);
}

fn select_is_not_a_branch(ctx: Ctx) -> vec3<f32> {
    return ramp_viridis(select(0.0, ctx.sample.ftle, has_ftle && ctx.sample.ftle_valid)); // qa: guard
}

fn another_samples_gate(ctx: Ctx) -> f32 {
    let s0 = sample_read(0u, 0.0, false, vec3<f32>(1.0), ctx.params);
    let s1 = sample_read(1u, 0.0, false, vec3<f32>(1.0), ctx.params);
    if (has_ftle && s0.ftle_valid) {
        return s1.ftle; // qa: guard
    }
    return 0.0;
}

fn ordered_bits_are_not_the_absence_test(ctx: Ctx) -> f32 {
    if (bitcast<u32>(ctx.sample.ftle) > 0x7f800000u) { // qa: guard
        return 1.0;
    }
    return 0.0;
}

fn bits_as_a_value(ctx: Ctx) -> f32 {
    return f32(bitcast<u32>(ctx.sample.ftle)); // qa: guard
}

fn negation_that_does_not_return(ctx: Ctx) -> f32 {
    var x = 1.0;
    if (!(has_ftle && ctx.sample.ftle_valid)) {
        x = 0.0;
    }
    return x * ctx.sample.ftle; // qa: guard
}

fn stored_before_the_guard(ctx: Ctx) -> f32 {
    var keep = ctx.sample.ftle; // qa: guard
    if (has_ftle && ctx.sample.ftle_valid) {
        return keep;
    }
    return 0.0;
}

fn twice(x: f32) -> f32 {
    return 2.0 * x;
}

fn handed_to_a_function(ctx: Ctx) -> f32 {
    let y = twice(ctx.sample.ftle); // qa: guard
    return y;
}

fn clamp_aggregate(ctx: Ctx) -> f32 {
    var acc = 0.0;
    for (var k = 0u; k < 4u; k = k + 1u) {
        let s = sample_read(k, 0.0, false, vec3<f32>(1.0), ctx.params);
        acc = clamp(acc + s.ftle, 0.0, 1.0); // qa: guard
    }
    return acc;
}

fn aggregate_gated_on_the_wrong_sample(ctx: Ctx) -> f32 {
    var acc = 0.0;
    if (has_ftle && ctx.sample.ftle_valid) {
        for (var k = 0u; k < 4u; k = k + 1u) {
            let s = sample_read(k, 0.0, false, vec3<f32>(1.0), ctx.params);
            acc = acc + s.ftle; // qa: guard
        }
    }
    return acc;
}

fn spread_under_the_ftle_guard(ctx: Ctx) -> f32 {
    if (has_ftle && ctx.sample.ftle_valid) {
        return ctx.sample.ensemble_spread; // qa: guard
    }
    return 0.0;
}

fn spread_where_the_uniform_is_false(ctx: Ctx) -> f32 {
    if (!has_ensemble()) {
        return ctx.sample.ensemble_spread; // qa: guard
    }
    return 0.0;
}
";

    /// A debug view's unguarded read: not held to the guard (Part 4; R-79, R-114).
    const DEBUG_UNGUARDED: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    return vec3<f32>(ctx.sample.ftle, ctx.sample.ensemble_spread, 0.0);
}
";

    /// The same read marked, where an occupant that is not a debug view holds it.
    const OCCUPANT_UNGUARDED: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    return vec3<f32>(ctx.sample.ftle, 0.0, 0.0); // qa: guard
}
";

    fn guard_probes() -> Vec<Probe> {
        vec![
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_guarded.wgsl",
                GUARDED,
            ),
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_unguarded.wgsl",
                UNGUARDED,
            ),
            // Every non-debug occupant directory that reads the context, and the runtime WGSL's field ramps.
            put(
                "crates/render/shaders/wgsl/frag/post/qa_unguarded.wgsl",
                OCCUPANT_UNGUARDED,
            ),
            put(
                "crates/render/shaders/wgsl/frag/brightness/qa_unguarded.wgsl",
                OCCUPANT_UNGUARDED,
            ),
            put(
                "crates/render/frag/runtime/field_ramp/qa_unguarded.wgsl",
                OCCUPANT_UNGUARDED,
            ),
            // Every debug directory.
            put(
                "crates/render/shaders/wgsl/frag/debug/qa_unguarded.wgsl",
                DEBUG_UNGUARDED,
            ),
            put(
                "crates/render/frag/debug/generated/qa_unguarded.wgsl",
                DEBUG_UNGUARDED,
            ),
            put(
                "crates/render/frag/debug/reductions/qa_unguarded.wgsl",
                DEBUG_UNGUARDED,
            ),
            put(
                "crates/render/frag/runtime/debug/presets/qa_unguarded.wgsl",
                DEBUG_UNGUARDED,
            ),
        ]
    }

    #[test]
    fn qa_m1_15_guard_follows_part4() {
        check_probes(&guard_probes());
    }

    negative_control!(
    qa_m1_15_guard_follows_part4,
    "the guard probes with their marks dropped, as a guard rule that fires nowhere would leave them",
    expected = "does not find what Part 4 says",
    check_probes(&unmarked(guard_probes()))
);

    /// `isnan` and NaN self-comparisons in an occupant and in the runtime WGSL (REQ-RENDER-015's grep).
    const NAN_TESTS: &str = r"
fn isnan(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7fffffffu) > 0x7f800000u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let v = ctx.sample.d_min;
    let a = isnan(v); // qa: isinf-isnan
    let b = v != v; // qa: self-compare
    let c = !(v == v); // qa: self-compare
    return vec3<f32>(select(0.0, 1.0, a || b || c));
}
";

    fn nan_probes() -> Vec<Probe> {
        vec![
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_nan.wgsl",
                NAN_TESTS,
            ),
            put(
                "crates/render/frag/runtime/field_ramp/qa_nan.wgsl",
                NAN_TESTS,
            ),
            put(
                "crates/render/frag/runtime/debug/presets/qa_nan.wgsl",
                NAN_TESTS,
            ),
        ]
    }

    #[test]
    fn qa_m1_15_nan_tests_fail_everywhere() {
        check_probes(&nan_probes());
    }

    negative_control!(
        qa_m1_15_nan_tests_fail_everywhere,
        "the NaN-test probes with their marks dropped",
        expected = "does not find what Part 4 says",
        check_probes(&unmarked(nan_probes()))
    );

    // ── REQ-RENDER-018: the shadow ──────────────────────────────────────────────────────────────────────────────────

    const SHADOW_IN_OCCUPANT: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    let a = ctx.sample.r_sh[0].x; // qa: shadow-read
    let b = ctx.sample.p_sh[2].y; // qa: shadow-read
    return vec3<f32>(a, b, 0.0);
}
";

    /// The shadow read through a function the stain's context declares, from a stored `SimState` and a read-side one.
    const SHADOW_IN_CONTEXT: &str = r"
fn qa_stored_shadow(i: u32) -> f32 {
    return simstate_buffer[i].r_sh[1].x; // qa: shadow-read
}

fn qa_read_side_shadow(s: SimState) -> f32 {
    return s.p_sh[0].y; // qa: shadow-read
}
";

    /// A function of the read side other than `sample_read` reading the shadow.
    const SHADOW_IN_READ_SIDE: &str = r"fn qa_peek(s: SimState) -> f32 {
    return s.r_sh[2].y; // qa: shadow-read
}
";

    /// The shadow's own field view is excepted from the shadow rule only: a payload-buffer and an integrator read there
    /// still fail.
    const SHADOW_VIEW_EXTRA: &str = r"fn qa_extra(ctx: Ctx) -> f32 {
    let a = ctx.sample.r_sh[0].x;
    let b = f32(word_buffer[0u].x); // qa: payload-buffer
    return a + b + ctx.params.dt_macro; // qa: integrator-state
}
";

    fn shadow_probes() -> Vec<Probe> {
        vec![
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_shadow.wgsl",
                SHADOW_IN_OCCUPANT,
            ),
            // A debug view that is not the shadow's own field view is held to the rule.
            put(
                "crates/render/frag/debug/generated/qa_shadow.wgsl",
                SHADOW_IN_OCCUPANT,
            ),
            put(
                "crates/render/frag/runtime/field_ramp/qa_shadow.wgsl",
                SHADOW_IN_OCCUPANT,
            ),
            put(
                "crates/render/shaders/wgsl/stain/qa_shadow.wgsl",
                SHADOW_IN_CONTEXT,
            ),
            append(READ_SIDE_FILE, SHADOW_IN_READ_SIDE),
            append(
                "crates/render/frag/debug/generated/r_sh.wgsl",
                SHADOW_VIEW_EXTRA,
            ),
        ]
    }

    #[test]
    fn qa_m1_15_shadow_read_only_by_sample_read() {
        check_probes(&shadow_probes());
    }

    negative_control!(
        qa_m1_15_shadow_read_only_by_sample_read,
        "the shadow probes with their marks dropped",
        expected = "does not find what Part 4 says",
        check_probes(&unmarked(shadow_probes()))
    );

    // ── REQ-COL-005: seams 5 and 6 ──────────────────────────────────────────────────────────────────────────────────

    /// Part 4's deny-list member by member, and the identifiers it says are not the chart's, integrator's or scheduler's.
    const DENY_LIST: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> {
    var acc = 0.0;
    acc += ctx.params.dt_macro; // qa: integrator-state
    acc += ctx.params.delta_0; // qa: integrator-state
    acc += f32(ctx.params.n_renorm); // qa: integrator-state
    acc += ctx.quad.tl.x; // qa: chart-state
    acc += ctx.quad.centre.y; // qa: chart-state
    acc += ctx.quad.half_width.x; // qa: chart-state
    acc += f32(ctx.quad.depth); // qa: scheduler-state
    acc += f32(ctx.quad.state); // qa: scheduler-state
    acc += ctx.quad.coherence; // qa: scheduler-state
    acc += ctx.quad.impurity; // qa: scheduler-state
    acc += ctx.quad.spread; // qa: scheduler-state
    acc += ctx.quad.suspect_frac; // qa: scheduler-state
    acc += ctx.quad.priority; // qa: scheduler-state
    acc += f32(ctx.quad.cache_age); // qa: scheduler-state
    acc += f32(ctx.quad.ancestor_gap); // qa: scheduler-state
    acc += f32(ctx.quad.dominant_outcome); // qa: scheduler-state
    acc += f32(ctx.params.horizon_steps);
    acc += f32(ctx.quad.index) + ctx.quad.uv.x + f32(ctx.quad.sample_count);
    acc += ctx.frag_xy.x + ctx.screen.uv.y + ctx.tile.uv.x;
    acc += f32(ctx.sample.t_end_step) + ctx.ic.m0;
    acc += uniforms.qa_gain;
    acc += f32(fgw_length_raw(ctx.sample.word));
    return vec3<f32>(acc);
}

fn through_a_copy(q: CtxQuad) -> f32 {
    return q.priority; // qa: scheduler-state
}

fn through_a_local(ctx: Ctx) -> f32 {
    var q = ctx.quad;
    return q.half_width.y; // qa: chart-state
}
";

    /// Non-accessor payload reads: storage globals, and the packed word other than whole into a generated accessor.
    const PAYLOAD_READS: &str = r"
@group(3) @binding(0) var<storage, read> qa_extra_buffer: array<u32>;
var<private> qa_private: f32 = 0.0;

fn own(w: vec4<u32>) -> u32 {
    return fgw_length_raw(w);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let a = qa_extra_buffer[0u]; // qa: payload-buffer
    let b = ic_buffer[0u].m0; // qa: payload-buffer
    let c = word_buffer[1u].y; // qa: payload-buffer
    let d = ctx.sample.word.x; // qa: raw-word
    let e = (ctx.sample.word >> vec4<u32>(4u)).z; // qa: raw-word
    let f = (ctx.sample.word & vec4<u32>(0xffu)).w; // qa: raw-word
    let g = own(ctx.sample.word); // qa: raw-word
    let h = fgw_length_raw(ctx.sample.word);
    let k = qa_private + uniforms.qa_gain;
    return vec3<f32>(f32(a + c + d + e + f + g + h), b, k);
}
";

    /// The uniform block both seam probes read.
    const UNIFORM: &str = "// @uniform qa_gain: f32 = 1.0\n";

    fn seam_probes() -> Vec<Probe> {
        vec![
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_deny.wgsl",
                &format!("{UNIFORM}{DENY_LIST}"),
            ),
            put(
                "crates/render/frag/runtime/field_ramp/qa_deny.wgsl",
                &format!("{UNIFORM}{DENY_LIST}"),
            ),
            put(
                "crates/render/shaders/wgsl/frag/colour/qa_payload.wgsl",
                &format!("{UNIFORM}{PAYLOAD_READS}"),
            ),
            // A debug view is a colour occupant: seams 5 and 6 bind it too, outside the named exceptions.
            put(
                "crates/render/frag/debug/generated/qa_payload.wgsl",
                &format!("{UNIFORM}{PAYLOAD_READS}"),
            ),
        ]
    }

    #[test]
    fn qa_m1_15_seams_5_and_6_follow_part4() {
        check_probes(&seam_probes());
    }

    negative_control!(
        qa_m1_15_seams_5_and_6_follow_part4,
        "the seam probes with their marks dropped",
        expected = "does not find what Part 4 says",
        check_probes(&unmarked(seam_probes()))
    );

    /// Each named exception is to its one rule: a structural view and the fallback tint still may not read the integrator's
    /// parameters or decode the word; the coordinate preset excepted from the chart rule may not read the scheduler's
    /// fields; the whole-word hash may not read the chart.
    fn exception_probes() -> Vec<Probe> {
        vec![
        append(
            "crates/render/shaders/wgsl/frag/debug/s_depth.wgsl",
            "fn qa_x(ctx: Ctx) -> f32 {\n    return f32(ctx.quad.depth) + ctx.params.delta_0; // qa: integrator-state\n}\n",
        ),
        append(
            "crates/render/shaders/wgsl/frag/post/fallback_tint.wgsl",
            "fn qa_x(ctx: Ctx) -> u32 {\n    return ctx.quad.depth + ctx.sample.word.y; // qa: raw-word\n}\n",
        ),
        append(
            "crates/render/frag/runtime/debug/presets/coordinate_uv_source.wgsl",
            "fn qa_x(ctx: Ctx) -> f32 {\n    return ctx.quad.centre.x + ctx.quad.priority; // qa: scheduler-state\n}\n",
        ),
        append(
            "crates/render/shaders/wgsl/frag/debug/word/hash.wgsl",
            "fn qa_x(ctx: Ctx) -> f32 {\n    return ctx.quad.tl.x; // qa: chart-state\n}\n",
        ),
        append(
            "crates/render/shaders/wgsl/frag/debug/accumulators/ftle_running.wgsl",
            "fn qa_x(ctx: Ctx) -> f32 {\n    return ctx.params.dt_macro + ctx.sample.r_sh[0].x; // qa: shadow-read\n}\n",
        ),
    ]
    }

    #[test]
    fn qa_m1_15_exceptions_are_each_to_one_rule() {
        check_probes(&exception_probes());
    }

    negative_control!(
        qa_m1_15_exceptions_are_each_to_one_rule,
        "the exception probes with their marks dropped",
        expected = "does not find what Part 4 says",
        check_probes(&unmarked(exception_probes()))
    );
}

mod chart_path_definition {
    //! qa's tests for TASK-M2-60, written from REQ-CHART-112 (a definition requirement) and the rulings it cites.
    //!
    //! REQ-CHART-112: "The chart path must be defined in the contracts: a view as a point, a path as window edits plus
    //! the state blend (R-926 items 1 and 3), a morph defined by its pairing (the same pixel on both charts), its path (by
    //! default the shortest in each block's natural geometry: mass in μ_k = ln(m_k/m₀), the logs of the mass ratios, shape
    //! on the great circle, momentum in q, time linear) and its easing, timing only (R-943), the other arms (per-axis blend,
    //! pair map and per-field) retired as morphs and offered as maps (R-936), another path allowed, not built now and not
    //! designed out." Verify: export contract Part 3
    //! ("the chart path", the transition at a chart change and "a morph's frames are recorded"), chart decoder contract
    //! Part 4 ("Chart paths: a view is a point, every edit a path") and `principia_sequence.md` (§3.3, §3.4, §3.6, §3.7)
    //! carry the definition, as ruled.
    //!
    //! The source wins over the requirement (`plan/MILESTONES.md` § "Assumptions"): R-936 (i-a) retires `AxisBlend`,
    //! `PairMap`'s bend and `PerField`, not `Path::Line`, which is the state blend, the morph itself (design § 17.2), so
    //! `qa_m260_line_is_the_morph_not_a_retired_arm` asserts R-936's list, and R-943's time block is asserted with the
    //! other three.
    //!
    //! These read the checked-in documents: `plan/check_plan.py` only resolves the cited headings, so without these a
    //! later edit could empty the definition and every check stay green. Each test registers a negative control (R-176),
    //! the document edited to lose the one thing that test asserts.

    // The file name `qa_TASK-M2-60` gives a crate name that is not snake case.
    use std::fs;
    use std::path::{Path, PathBuf};

    use validation::negative_control;

    const EXPORT: &str = "docs/contracts/principia_export_animation_contract.md";
    const DECODER: &str = "docs/contracts/principia_chart_decoder_contract.md";
    const SEQUENCE: &str = "docs/design/principia_sequence.md";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn read(rel: &str) -> String {
        let path = root().join(rel);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
    }

    /// `text` with `from` replaced by `to` once, `from` required to be there (the controls' edits).
    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(text.contains(from), "no {from:?} to edit");
        text.replacen(from, to, 1)
    }

    /// Whitespace collapsed, so a phrase matches across the documents' line wraps.
    fn flat(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The lines from the heading line `heading` up to the next heading of the same or a higher level.
    fn section<'a>(text: &'a str, heading: &str) -> Vec<&'a str> {
        let level = heading.chars().take_while(|&c| c == '#').count();
        let mut lines = text.lines();
        if lines.by_ref().find(|l| l.trim_end() == heading).is_none() {
            return Vec::new();
        }
        lines
            .take_while(|l| {
                let h = l.chars().take_while(|&c| c == '#').count();
                !(h > 0 && h <= level && l[h..].starts_with(' '))
            })
            .collect()
    }

    /// The list item starting with `lead` (its indent included), up to the next item at the same or a lower indent.
    fn item<'a>(lines: &[&'a str], lead: &str) -> Vec<&'a str> {
        let indent = lead.len() - lead.trim_start().len();
        let Some(start) = lines.iter().position(|l| l.starts_with(lead)) else {
            return Vec::new();
        };
        let mut out = vec![lines[start]];
        for l in &lines[start + 1..] {
            let i = l.len() - l.trim_start().len();
            let blank = l.trim().is_empty();
            if !blank && (i < indent || i == indent && l.trim_start().starts_with("- ")) {
                break;
            }
            out.push(l);
        }
        out
    }

    fn part3(export: &str) -> Vec<&str> {
        let p = section(export, "## Part 3 — The keyframe system (retained)");
        assert!(!p.is_empty(), "the export contract has no Part 3");
        p
    }

    /// Part 3's "the chart path" item.
    fn chart_path(export: &str) -> Vec<&str> {
        let b = item(&part3(export), "- **The chart path");
        assert!(!b.is_empty(), "Part 3 has no chart-path item");
        b
    }

    /// A sub-item of the chart path, by its italic lead.
    fn sub(export: &str, lead: &str) -> String {
        let s = item(&chart_path(export), &format!("  - *{lead}"));
        assert!(!s.is_empty(), "the chart path has no {lead:?} sub-item");
        flat(&s.join("\n"))
    }

    // ---- a view is a point, a path window edits plus the state blend (R-926 item 1, R-850, R-925) ---------------------

    fn check_view_and_path(export: &str) {
        let s = sub(export, "A view is a point");
        for want in [
            "A view is a point in chart space",
            "a flat window of a centre and a basis",
            "A path is window edits plus the state blend.",
            "only a change of map is a blend",
            "tilt, zoom, chart switch, lock, Save view as chart and morph",
        ] {
            assert!(s.contains(want), "a view and a path: no {want:?} in {s}");
        }
    }

    #[test]
    fn qa_m260_a_view_is_a_point_and_a_path_window_edits_plus_the_blend() {
        check_view_and_path(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_view_is_a_point_and_a_path_window_edits_plus_the_blend,
        "the path made window edits only, with no blend",
        expected = "a view and a path",
        check_view_and_path(&edited(
            &read(EXPORT),
            "**A path is window edits plus the state blend.**",
            "**A path is window edits.**",
        ))
    );

    #[test]
    fn qa_m260_the_chart_path_is_in_part_3() {
        assert!(!chart_path(&read(EXPORT)).is_empty());
    }

    negative_control!(
        qa_m260_the_chart_path_is_in_part_3,
        "the chart-path item moved out of Part 3, past Part 4's heading",
        expected = "Part 3 has no chart-path item",
        {
            let text = read(EXPORT);
            let start = text.find("- **The chart path").expect("the item");
            let moved = format!("{}## Part 4 — moved\n\n{}", &text[..start], &text[start..]);
            chart_path(&moved);
        }
    );

    // ---- the morph: pairing, path, easing (R-943), exact at both ends (R-926 item 3) ------------------------------------

    fn check_morph(export: &str) {
        let s = sub(export, "The morph.");
        for want in [
            "\"Morph\" names the state blend only",
            "**the pairing**, the same pixel on both charts",
            "**the path**",
            "**the easing**, its timing and nothing else",
            "Both ends are exact",
        ] {
            assert!(s.contains(want), "the morph: no {want:?} in {s}");
        }
    }

    #[test]
    fn qa_m260_a_morph_is_pairing_path_and_easing_timing_only() {
        check_morph(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_morph_is_pairing_path_and_easing_timing_only,
        "the easing allowed to change more than timing",
        expected = "the morph",
        check_morph(&edited(
            &read(EXPORT),
            "**the easing**, its timing and nothing else",
            "**the easing**, its timing and its shape",
        ))
    );

    // ---- the default path: each block in its natural geometry (R-943, R-936 (ii-a)) -----------------------------------

    fn check_default_path(export: &str) {
        let b = chart_path(export);
        let lead = item(&b, "  - *The default path*");
        assert!(!lead.is_empty(), "the default path: no sub-item");
        assert!(
            flat(&lead.join("\n")).contains("the shortest in each block's natural geometry"),
            "the default path: not the shortest in each block's natural geometry"
        );
        let rows: Vec<&str> = lead.iter().map(|l| l.trim()).collect();
        let row = |block: &str| {
            rows.iter()
                .find(|r| r.starts_with(&format!("{block} ")))
                .copied()
        };
        let mass = row("mass").unwrap_or_else(|| panic!("the default path has no mass row"));
        assert!(
            mass.contains("μ_k = ln(m_k/m₀)") && mass.contains("a + s(b − a)"),
            "the default path's mass row is not linear in μ_k = ln(m_k/m₀): {mass}"
        );
        let shape = row("shape").unwrap_or_else(|| panic!("the default path has no shape row"));
        assert!(
            shape.contains("great circle"),
            "the default path's shape row is not the great circle: {shape}"
        );
        let momentum =
            row("momentum").unwrap_or_else(|| panic!("the default path has no momentum row"));
        assert!(
            momentum.contains(" q ") && momentum.contains("a + s(b − a)"),
            "the default path's momentum row is not linear in q: {momentum}"
        );
        let time = row("time").unwrap_or_else(|| panic!("the default path has no time row"));
        assert!(
            time.contains("a + s(b − a)"),
            "the default path's time row is not linear: {time}"
        );
    }

    #[test]
    fn qa_m260_the_default_path_blocks() {
        check_default_path(&read(EXPORT));
    }

    negative_control!(
        qa_m260_the_default_path_blocks,
        "the mass row blending the masses, not their log-ratios",
        expected = "the default path's mass row is not linear in μ_k",
        check_default_path(&edited(
            &read(EXPORT),
            "μ_k = ln(m_k/m₀)   a + s",
            "m_k                a + s"
        ))
    );

    // ---- the other arms are maps, not morphs (R-936 (i-a)); `Path::Line` is the morph -----------------------------------

    fn not_morphs(export: &str) -> String {
        sub(export, "Not morphs.")
    }

    fn check_other_arms(export: &str) {
        let s = not_morphs(export);
        let retired = s.split("retired as morphs").next().unwrap_or("");
        for arm in ["`AxisBlend`", "`PairMap`", "`PerField`"] {
            assert!(
                retired.contains(arm),
                "the retired arms: {arm} missing from {s}"
            );
        }
        assert!(
            s.contains("retired as morphs and offered as maps"),
            "the retired arms are not offered as maps: {s}"
        );
    }

    #[test]
    fn qa_m260_the_other_arms_are_retired_as_morphs_and_offered_as_maps() {
        check_other_arms(&read(EXPORT));
    }

    negative_control!(
        qa_m260_the_other_arms_are_retired_as_morphs_and_offered_as_maps,
        "the per-field arm dropped from the retired list",
        expected = "the retired arms: `PerField` missing",
        check_other_arms(&edited(
            &read(EXPORT),
            "per-field path (`PerField`), are retired",
            "per-field path, are retired",
        ))
    );

    fn check_line_kept(export: &str) {
        let s = not_morphs(export);
        let retired = s.split("retired as morphs").next().unwrap_or("");
        assert!(
        !retired.contains("`Line`") && !retired.contains("Path::Line"),
        "the retired arms name Path::Line, the state blend itself (R-936 (i-a) retires only AxisBlend, PairMap's bend \
         and PerField): {s}"
    );
    }

    #[test]
    fn qa_m260_line_is_the_morph_not_a_retired_arm() {
        check_line_kept(&read(EXPORT));
    }

    negative_control!(
        qa_m260_line_is_the_morph_not_a_retired_arm,
        "the line arm listed among the retired arms",
        expected = "the retired arms name Path::Line",
        check_line_kept(&edited(
            &read(EXPORT),
            "the pair-map bend (`PairMap`) and",
            "the pair-map bend (`PairMap`), the line (`Line`) and",
        ))
    );

    // ---- another path: allowed, not built now, not designed out (R-943) -------------------------------------------------

    fn check_another_path(export: &str) {
        let s = sub(export, "Another path");
        for want in [
        "is allowed if both ends are exactly the end charts, every in-between frame is a valid system and it is continuous",
        "Only the default is built now",
        "none is designed out",
        "nothing assumes the default",
    ] {
        assert!(s.contains(want), "another path: no {want:?} in {s}");
    }
    }

    #[test]
    fn qa_m260_another_path_allowed_not_built_not_designed_out() {
        check_another_path(&read(EXPORT));
    }

    negative_control!(
        qa_m260_another_path_allowed_not_built_not_designed_out,
        "the default made the only path the record can hold",
        expected = "another path",
        check_another_path(&edited(
            &read(EXPORT),
            "nothing assumes the default",
            "the record assumes the default",
        ))
    );

    // ---- two tests per operation, never across families (R-850 as amended) ---------------------------------------------

    fn check_two_tests(export: &str) {
        let s = sub(export, "Two tests per operation");
        for want in [
            "reproduces today's behaviour bitwise",
            "reproduces its own path family's formula",
            "never compared across families",
        ] {
            assert!(
                s.contains(want),
                "two tests per operation: no {want:?} in {s}"
            );
        }
    }

    #[test]
    fn qa_m260_two_tests_per_operation_never_across_families() {
        check_two_tests(&read(EXPORT));
    }

    negative_control!(
        qa_m260_two_tests_per_operation_never_across_families,
        "R-850's withdrawn test (2), agreement with the general formula to a tolerance",
        expected = "two tests per operation",
        check_two_tests(&edited(
            &read(EXPORT),
            "never compared across families",
            "compared with the general morph to a stated tolerance",
        ))
    );

    // ---- the transition at a chart change: cut, dissolve or morph (R-850, R-949) ----------------------------------------

    /// `s` up to its first *Was* quote: the rule as it now reads.
    fn current(s: &str) -> &str {
        s.split("*Was").next().unwrap_or(s)
    }

    fn check_transition(export: &str) {
        let p = part3(export);
        let interp = flat(&item(&p, "- **What interpolates:**").join("\n"));
        let now = current(&interp);
        assert!(
            now.contains(
                "a chart *switch* is a cut, a dissolve (two renders composited) or a morph"
            ) && now.contains("never parameter interpolation across chart types"),
            "a chart switch: no morph among its transitions: {now}"
        );
        let all = flat(&p.join("\n"));
        assert!(
            all.contains("`cut`, `dissolve { length }` or `morph { path, retime, align }`"),
            "a chart switch: the segment's transition does not name the morph's path"
        );
        assert!(
            all.contains(
                "A changed link id takes the segment's transition, a cut, a dissolve or a morph"
            ),
            "a chart switch: a changed link id is still only a cut"
        );
    }

    #[test]
    fn qa_m260_a_chart_change_may_morph() {
        check_transition(&read(EXPORT));
    }

    negative_control!(
    qa_m260_a_chart_change_may_morph,
    "Part 3's rule as it read before R-850, chart switches only cuts or dissolves",
    expected = "a chart switch: no morph",
    check_transition(&edited(
        &read(EXPORT),
        "a chart *switch* is a cut, a dissolve (two renders composited) or a morph (the state blend of **the chart path** below)",
        "chart *switches* are cuts or dissolves (two renders composited)",
    ))
);

    // ---- a morph's frames are recorded ----------------------------------------------------------------------------------

    fn check_record(export: &str) {
        let r = item(&part3(export), "- **A morph's frames are recorded");
        assert!(!r.is_empty(), "the frame record: no item");
        let r = flat(&r.join("\n"));
        for want in [
            "own `SimConfig`",
            "at a keyframe's own frame the keyframe's",
            "its two end charts, its path's name and its path parameter",
            "The easing is not in it",
            "a morph: every frame a different decoder",
        ] {
            assert!(r.contains(want), "the frame record: no {want:?} in {r}");
        }
    }

    #[test]
    fn qa_m260_a_morph_frame_records_ends_path_and_parameter() {
        check_record(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_morph_frame_records_ends_path_and_parameter,
        "the path's name dropped from the frame record",
        expected = "the frame record",
        check_record(&edited(
            &read(EXPORT),
            "its two end charts, its path's name and its path parameter",
            "its two end charts and its path parameter",
        ))
    );

    // ---- the chart decoder contract's Part 4 carries it -----------------------------------------------------------------

    fn check_decoder(decoder: &str) {
        let p4 = section(
            decoder,
            "## Part 4 — Navigation is chart construction (pan, slice, zoom, tilt, lock)",
        );
        assert!(!p4.is_empty(), "the decoder contract has no Part 4");
        let h =
        "### Chart paths: a view is a point, every edit a path (R-850, R-925, R-926, R-936, R-943)";
        assert!(
            p4.iter().any(|l| l.trim_end() == h),
            "Part 4 has no chart-paths subsection"
        );
        let s = flat(&section(decoder, h).join("\n"));
        for want in [
            "A view is a point in chart space",
            "A path is window edits plus the state blend",
            "pairing (the same pixel on both charts)",
            "`μ_k = ln(m_k/m₀)`",
            "great circle",
            "timing only",
            "retired as morphs and offered as maps",
            "another path is allowed, not built now and not designed out",
            "`principia_export_animation_contract.md` Part 3",
        ] {
            assert!(s.contains(want), "Part 4's chart paths: no {want:?} in {s}");
        }
    }

    #[test]
    fn qa_m260_decoder_part_4_carries_the_chart_path() {
        check_decoder(&read(DECODER));
    }

    negative_control!(
        qa_m260_decoder_part_4_carries_the_chart_path,
        "the subsection placed under Part 5",
        expected = "Part 4 has no chart-paths subsection",
        {
            let text = read(DECODER);
            let h = "### Chart paths: a view is a point, every edit a path";
            let at = text.find(h).expect("the subsection");
            check_decoder(&format!(
                "{}## Part 5 — moved\n\n{}",
                &text[..at],
                &text[at..]
            ));
        }
    );

    // ---- the Sequence: §3.3, §3.4, §3.6, §3.7 --------------------------------------------------------------------------

    fn check_sequence(seq: &str) {
        for (heading, want) in [
        ("### 3.3 The timeline and its lanes", "shows a **cut mark** at its second keyframe **unless it morphs**"),
        ("### 3.4 Segments: easing per segment, and transitions", "**A new chart-change segment is a morph** on every pair of ends"),
        ("### 3.6 Preview and the proof strip", "a morph segment driven live, every frame the blend at its path parameter and never a cut"),
        ("### 3.7 The planner and export", "a morph, \"a morph: every frame a different decoder\", with its path's name"),
    ] {
        let s = flat(&section(seq, heading).join("\n"));
        assert!(s.contains(want), "the Sequence {heading}: no {want:?}");
    }
    }

    #[test]
    fn qa_m260_the_sequence_carries_the_morph() {
        check_sequence(&read(SEQUENCE));
    }

    negative_control!(
    qa_m260_the_sequence_carries_the_morph,
    "§3.6's preview cutting a morph as it cuts a dissolve",
    expected = "the Sequence ### 3.6",
    check_sequence(&edited(
        &read(SEQUENCE),
        "and a morph segment driven live, every frame the blend at its path parameter\n  and never a cut",
        "and a morph segment as a cut",
    ))
);

    /// R-1028 restated §3.4's default ("on every pair of ends"), and the old wording survives in the section's *Was*
    /// quote, so the pin must still tell the live sentence from the quote.
    #[test]
    fn qa_m260_a_new_chart_change_segment_morphs_on_every_pair_of_ends() {
        check_sequence(&read(SEQUENCE));
    }

    negative_control!(
    qa_m260_a_new_chart_change_segment_morphs_on_every_pair_of_ends,
    "§3.4's live sentence reverted to R-1028's *Was* (a morph only where the ends allow)",
    expected = "the Sequence ### 3.4",
    check_sequence(&edited(
        &read(SEQUENCE),
        "**A new chart-change segment is a morph** on every\n  pair of ends (R-850, R-1028)",
        "**A new chart-change segment is a morph** where the ends allow (R-850; which ends allow is RQ-830)",
    ))
);

    // ---- fix round 1: the ends never run the blend (R-926 item 3; design § 17.4) ---------------------------------------

    fn check_ends_exact(export: &str) {
        let s = sub(export, "The morph.");
        for want in [
        "at `s = 0` every pixel is chart A's system and at `s = 1` chart B's, bit for bit",
        "The ends never run the blend",
        "`s` is compared exactly, `0.0` taking A's own path and `1.0` B's, never left to arithmetic",
    ] {
        assert!(s.contains(want), "the ends: no {want:?} in {s}");
    }
    }

    #[test]
    fn qa_m260_the_ends_compare_s_exactly() {
        check_ends_exact(&read(EXPORT));
    }

    negative_control!(
    qa_m260_the_ends_compare_s_exactly,
    "the end frames left to the blend's arithmetic, `a + (b − a)` taken as `b`",
    expected = "the ends",
    check_ends_exact(&edited(
        &read(EXPORT),
        "`s` is\n    compared exactly, `0.0` taking A's own path and `1.0` B's, never left to arithmetic",
        "the blend\n    runs at every `s`, `0.0` and `1.0` included",
    ))
);

    // ---- fix round 1: the frame record by value (design § 17.5; REQ-CHART-112's "a morph's frames are recorded") --------

    fn check_record_by_value(export: &str) {
        let r = item(&part3(export), "- **A morph's frames are recorded");
        assert!(!r.is_empty(), "the frame record: no item");
        let r = flat(&r.join("\n"));
        for want in [
            "recorded **by value**, `(A, B, path, s)`",
            "`A` and `B` each the whole end chart and view, never a name",
            "`s` the path parameter as its f64 bits, in the canonical serialisation (R-309)",
            "`g(s)` recomputed from them, never stored in its place",
            "the alignment `T`",
            "under a lock, the anchor's words",
            "It round-trips per R-484",
            "A frame of a segment that does not morph is a plain view",
        ] {
            assert!(
                r.contains(want),
                "the frame record by value: no {want:?} in {r}"
            );
        }
    }

    #[test]
    fn qa_m260_a_morph_frame_is_recorded_by_value() {
        check_record_by_value(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_morph_frame_is_recorded_by_value,
        "the end charts recorded by name, not by value",
        expected = "the frame record by value",
        check_record_by_value(&edited(
            &read(EXPORT),
            "each the whole end chart and\n  view, never a name",
            "each the end chart's name",
        ))
    );

    fn check_s_bits(export: &str) {
        let r = flat(&item(&part3(export), "- **A morph's frames are recorded").join("\n"));
        assert!(
            r.contains("`s` the path parameter as its f64 bits")
                && r.contains("the eased `s` itself"),
            "the recorded s: not the eased s as its f64 bits"
        );
    }

    #[test]
    fn qa_m260_the_recorded_s_is_its_f64_bits() {
        check_s_bits(&read(EXPORT));
    }

    negative_control!(
        qa_m260_the_recorded_s_is_its_f64_bits,
        "s recorded at f32 (REQ-CHART-113's control, s at f32)",
        expected = "the recorded s",
        check_s_bits(&edited(&read(EXPORT), "as its f64 bits", "as an f32"))
    );

    // ---- fix round 1: a morph is tested against the block line, its own family (R-850; design § 17.3) ------------------

    fn check_morph_family(export: &str) {
        let s = current(&sub(export, "Two tests per operation")).to_owned();
        assert!(
            s.contains("a morph against the block line"),
            "a morph's family: not the block line in {s}"
        );
        assert!(
            !s.contains("the latent line"),
            "a morph's family: the latent line, across families, in {s}"
        );
    }

    #[test]
    fn qa_m260_a_morph_is_tested_against_the_block_line() {
        check_morph_family(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_morph_is_tested_against_the_block_line,
        "a morph tested against the latent line (\"blend in Z only\", withdrawn by RQ-736)",
        expected = "a morph's family",
        check_morph_family(&edited(
            &read(EXPORT),
            "a morph against the block line",
            "a morph against the latent line",
        ))
    );

    // ---- fix round 1: the great circle's tie, and what is left open, not guessed (design § 17.2; R-82) ------------------

    fn check_tie_and_open(export: &str) {
        let b = flat(&chart_path(export).join("\n"));
        for want in [
            "at `n̂_B = −n̂_A` the great circle is not unique",
            "a declared seam",
            "broken by a pure function of the pixel in R-82's pattern",
        ] {
            assert!(b.contains(want), "the great circle's tie: no {want:?}");
        }
        let seg = current(&sub(export, "In a segment.")).to_owned();
        assert!(
            !seg.contains("and the playhead follow this Part's rules"),
            "a morph segment: the playhead's rule assumed for the time block: {seg}"
        );
    }

    #[test]
    fn qa_m260_the_tie_is_a_declared_seam_and_the_playhead_left_open() {
        check_tie_and_open(&read(EXPORT));
    }

    negative_control!(
    qa_m260_the_tie_is_a_declared_seam_and_the_playhead_left_open,
    "the time block's meeting with the playhead filled by the generic rule (RQ-831 guessed; deferred to M8 by R-1026)",
    expected = "a morph segment: the playhead's rule assumed",
    check_tie_and_open(&edited(
        &read(EXPORT),
        "the render uniforms follow this Part's rules for every segment, and how the\n    playhead's policy combines with the time block is RQ-831's.",
        "the render uniforms and the playhead follow this Part's rules for every segment.",
    ))
);

    // ---- fix round 1: a mid-morph frame never claims a held value (R-850 item 3; R-965 item 4; design § 17.11) ----------

    fn check_no_held_claim(export: &str) {
        let r = flat(&item(&part3(export), "- **A morph's frames are recorded").join("\n"));
        for want in [
            "**A mid-morph frame never claims a held value**",
            "save where its path holds it",
            "is not held and is labelled `hold off mid-path`",
        ] {
            assert!(r.contains(want), "a mid-morph hold: no {want:?}");
        }
    }

    #[test]
    fn qa_m260_a_mid_morph_frame_never_claims_a_held_value() {
        check_no_held_claim(&read(EXPORT));
    }

    negative_control!(
        qa_m260_a_mid_morph_frame_never_claims_a_held_value,
        "a value on at one end only claimed as held mid-path",
        expected = "a mid-morph hold",
        check_no_held_claim(&edited(
            &read(EXPORT),
            "is not held and is labelled `hold off mid-path`",
            "is held as at that end",
        ))
    );

    // ---- re-check: the mass block saturates on the default path, never blank (R-975, closing RQ-787 (a)) ----------------

    fn check_mass_saturation(export: &str) {
        let b = flat(&chart_path(export).join("\n"));
        for want in [
            "R-975",
            "where the blended masses raise `M01_TINY` between two valid ends",
            "the pixel saturates and is never blank",
            "holds the blended `m₁ : m₀`",
            "`M₀₁ = ε_M01`",
            "the rest of the blend unchanged",
            "continuous in `s` and across pixels",
            "R-936's log-ratio path stands for every pair",
            "is the building task's definition under physics review",
        ] {
            assert!(b.contains(want), "the mass block's saturation: no {want:?}");
        }
    }

    #[test]
    fn qa_m260_the_mass_block_saturates_never_blank() {
        check_mass_saturation(&read(EXPORT));
    }

    negative_control!(
        qa_m260_the_mass_block_saturates_never_blank,
        "a blend's interior pixel below M01_TINY left blank (RQ-787's rejected reading)",
        expected = "the mass block's saturation",
        check_mass_saturation(&edited(
            &read(EXPORT),
            "the pixel saturates and is never\n    blank",
            "the pixel is\n    blank",
        ))
    );
}
