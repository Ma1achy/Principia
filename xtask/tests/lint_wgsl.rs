//! `cargo xtask lint wgsl` (render contract Part 5, "Unpack layer"; REQ-RENDER-001): it passes on the generated WGSL
//! and on a clean fixture, and each fixture that breaks one rule fails it, naming that rule: an i32 `extractBits`, an
//! f64, `enable f16`, an `r` not vec2-grouped, and a word inside `SimState`; and, for R-343's bindings, the state
//! buffer in group 0, the word buffer at the wrong binding number, and `word_buffer` indexed outside `sample_read`;
//! and, for R-378's per-member reads, a whole stored struct loaded and the two buffers read at different indices.
//! The generated read side (lowering Part 3a) passes as the generated layer's continuation, its findings reported at
//! its own lines, and its read-side `SimState` may hold the word it read.

use std::path::{Path, PathBuf};

use validation::negative_control;
use xtask::lint_wgsl::{check, check_read_side, Rule, GENERATED, READ_SIDE_FILE};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/lint_wgsl")
        .join(name)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The lint finds nothing in `path`.
fn check_passes(path: &Path) {
    let found = check(&read(path)).expect("the WGSL parses and validates");
    assert!(
        found.is_empty(),
        "lint wgsl finding(s) in {}: {found:?}",
        path.display()
    );
}

/// The lint fails `path` with findings of `rule` only, at least one, each naming the rule.
fn check_fails_naming(path: &Path, rule: Rule) {
    let found = check(&read(path)).expect("the fixture parses and validates");
    assert!(
        !found.is_empty(),
        "no finding in {}: rule {rule} did not fire",
        path.display()
    );
    for f in &found {
        assert_eq!(f.rule, rule, "a finding of another rule: {f}");
        assert!(
            f.to_string().contains(&format!("[{rule}]")),
            "the finding does not name its rule: {f}"
        );
    }
}

#[test]
fn lint_wgsl_passes_on_the_generated_wgsl() {
    check_passes(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(GENERATED),
    );
}

negative_control!(
    lint_wgsl_passes_on_the_generated_wgsl,
    "a file with an i32 extractBits has a finding, so the passing check must fail",
    expected = "lint wgsl finding(s)",
    check_passes(&fixture("extract_bits_i32.wgsl"))
);

#[test]
fn lint_wgsl_passes_on_the_clean_fixture() {
    check_passes(&fixture("clean.wgsl"));
}

negative_control!(
    lint_wgsl_passes_on_the_clean_fixture,
    "a file with an f64 has a finding, so the passing check must fail",
    expected = "lint wgsl finding(s)",
    check_passes(&fixture("f64.wgsl"))
);

#[test]
fn lint_wgsl_i32_extract_bits_fails_naming_the_rule() {
    check_fails_naming(&fixture("extract_bits_i32.wgsl"), Rule::ExtractBitsU32);
}

negative_control!(
    lint_wgsl_i32_extract_bits_fails_naming_the_rule,
    "the clean fixture has no i32 extractBits, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::ExtractBitsU32)
);

#[test]
fn lint_wgsl_f64_fails_naming_the_rule() {
    check_fails_naming(&fixture("f64.wgsl"), Rule::NoF64);
}

negative_control!(
    lint_wgsl_f64_fails_naming_the_rule,
    "the clean fixture has no f64, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::NoF64)
);

#[test]
fn lint_wgsl_enable_f16_fails_naming_the_rule() {
    check_fails_naming(&fixture("enable_f16.wgsl"), Rule::NoEnableF16);
}

negative_control!(
    lint_wgsl_enable_f16_fails_naming_the_rule,
    "the clean fixture has no `enable f16`, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::NoEnableF16)
);

#[test]
fn lint_wgsl_ungrouped_r_fails_naming_the_rule() {
    check_fails_naming(&fixture("vec2_groups.wgsl"), Rule::Vec2Groups);
}

negative_control!(
    lint_wgsl_ungrouped_r_fails_naming_the_rule,
    "the clean fixture groups r as vec2, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::Vec2Groups)
);

#[test]
fn lint_wgsl_inline_word_fails_naming_the_rule() {
    check_fails_naming(&fixture("word_inline.wgsl"), Rule::WordBinding);
}

negative_control!(
    lint_wgsl_inline_word_fails_naming_the_rule,
    "the clean fixture binds the word buffer on its own, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::WordBinding)
);

/// A commented-out `enable f16` is no directive.
fn check_commented_enable_passes(source: &str) {
    let found = check(source).expect("the WGSL parses and validates");
    assert!(
        found.is_empty(),
        "a commented-out directive fired: {found:?}"
    );
}

#[test]
fn lint_wgsl_commented_enable_f16_is_not_a_directive() {
    let clean = read(&fixture("clean.wgsl"));
    check_commented_enable_passes(&format!("// enable f16;\n/* enable f16; */\n{clean}"));
}

negative_control!(
    lint_wgsl_commented_enable_f16_is_not_a_directive,
    "the same directive uncommented must fire",
    expected = "a commented-out directive fired",
    check_commented_enable_passes(&format!("enable f16;\n{}", read(&fixture("clean.wgsl"))))
);

/// A read of the word buffer at a constant index is not per-copy.
fn check_constant_index_fires(source: &str) {
    let found = check(source).expect("the WGSL parses and validates");
    assert!(
        found
            .iter()
            .any(|f| f.rule == Rule::WordBinding && f.what.contains("sample-index argument")),
        "a constant-index read of the word buffer did not fire: {found:?}"
    );
}

#[test]
fn lint_wgsl_constant_index_word_read_fails() {
    let clean = read(&fixture("clean.wgsl"));
    check_constant_index_fires(&format!(
        "{clean}\nfn first_word() -> vec4<u32> {{ return word_buffer[0]; }}\n"
    ));
}

negative_control!(
    lint_wgsl_constant_index_word_read_fails,
    "the clean fixture reads the word buffer only at its argument, so the rule must not fire",
    expected = "did not fire",
    check_constant_index_fires(&read(&fixture("clean.wgsl")))
);

#[test]
fn lint_wgsl_state_buffer_in_group_0_fails_naming_the_rule() {
    check_fails_naming(&fixture("state_group0.wgsl"), Rule::Bindings);
}

negative_control!(
    lint_wgsl_state_buffer_in_group_0_fails_naming_the_rule,
    "the clean fixture binds both buffers in group 1 at the table's numbers, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::Bindings)
);

#[test]
fn lint_wgsl_word_buffer_wrong_binding_fails_naming_the_rule() {
    check_fails_naming(&fixture("word_binding_number.wgsl"), Rule::Bindings);
}

negative_control!(
    lint_wgsl_word_buffer_wrong_binding_fails_naming_the_rule,
    "the clean fixture binds the word buffer at WORD_BINDING's 1, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::Bindings)
);

#[test]
fn lint_wgsl_word_buffer_outside_sample_read_fails_naming_the_rule() {
    check_fails_naming(&fixture("word_outside_sample.wgsl"), Rule::SampleOnly);
}

negative_control!(
    lint_wgsl_word_buffer_outside_sample_read_fails_naming_the_rule,
    "the clean fixture reads each buffer only in sample_read, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::SampleOnly)
);

#[test]
fn lint_wgsl_whole_stored_struct_load_fails_naming_the_rule() {
    check_fails_naming(&fixture("state_whole_load.wgsl"), Rule::PerMember);
}

negative_control!(
    lint_wgsl_whole_stored_struct_load_fails_naming_the_rule,
    "the clean fixture loads one stored member at a time, so the rule must not fire",
    expected = "did not fire",
    check_fails_naming(&fixture("clean.wgsl"), Rule::PerMember)
);

/// The clean fixture with its word read at a second argument, `j`, not the sample index its state is read at.
fn two_indices() -> String {
    let clean = read(&fixture("clean.wgsl"));
    for from in ["fn sample_read(i: u32)", "word_buffer[i].w"] {
        assert!(clean.contains(from), "the clean fixture has no `{from}`");
    }
    clean
        .replace("fn sample_read(i: u32)", "fn sample_read(i: u32, j: u32)")
        .replace("word_buffer[i].w", "word_buffer[j].w")
}

/// `source` has a per-member finding that its buffers are read at different arguments.
fn check_two_indices_fire(source: &str) {
    let found = check(source).expect("the WGSL parses and validates");
    assert!(
        found
            .iter()
            .any(|f| f.rule == Rule::PerMember && f.what.contains("different arguments")),
        "rule per-member did not fire on two indices: {found:?}"
    );
}

#[test]
fn lint_wgsl_buffers_at_different_indices_fail_naming_the_rule() {
    check_two_indices_fire(&two_indices());
}

negative_control!(
    lint_wgsl_buffers_at_different_indices_fail_naming_the_rule,
    "the clean fixture reads both buffers at its one sample index",
    expected = "did not fire on two indices",
    check_two_indices_fire(&read(&fixture("clean.wgsl")))
);

/// The lint finds nothing of [`Rule::PerMember`] in `source`.
fn check_no_per_member(source: &str) {
    let found = check(source).expect("the WGSL parses and validates");
    let hit: Vec<_> = found.iter().filter(|f| f.rule == Rule::PerMember).collect();
    assert!(hit.is_empty(), "per-member fired: {hit:?}");
}

#[test]
fn lint_wgsl_buffers_at_one_index_pass() {
    check_no_per_member(&read(&fixture("clean.wgsl")));
}

negative_control!(
    lint_wgsl_buffers_at_one_index_pass,
    "the word read at a second argument must fire",
    expected = "per-member fired",
    check_no_per_member(&two_indices())
);

/// The clean fixture with a function that reads the state at its sample index and indexes an array of its own, not a
/// buffer, at a second argument.
fn other_array_at_another_index() -> String {
    format!(
        "{}\nfn pick(i: u32, j: u32) -> u32 {{ let t = array<u32, 2>(1u, 2u); return simstate_buffer[i].packed_a + t[j]; }}\n",
        read(&fixture("clean.wgsl"))
    )
}

#[test]
fn lint_wgsl_another_array_at_another_index_passes() {
    check_no_per_member(&other_array_at_another_index());
}

negative_control!(
    lint_wgsl_another_array_at_another_index_passes,
    "the word buffer, not an array of its own, read at the second argument must fire",
    expected = "per-member fired",
    check_no_per_member(&other_array_at_another_index().replace("t[j]", "word_buffer[j].w"))
);

/// The read-side `SimState` (lowering Part 3a), appended to the clean fixture under the name `name`: it holds the
/// word it read, `sample.word`, and is never stored.
fn with_read_side(name: &str) -> String {
    format!(
        "{}\nstruct {name} {{\n    r: array<vec2<f32>, 3>,\n    p: array<vec2<f32>, 3>,\n    word: vec4<u32>,\n}}\n\
         fn read_word(w: vec4<u32>) -> {name} {{ var out: {name}; out.word = w; return out; }}\n",
        read(&fixture("clean.wgsl"))
    )
}

/// The lint finds nothing in `source`.
fn check_source_passes(source: &str) {
    let found = check(source).expect("the WGSL parses and validates");
    assert!(found.is_empty(), "lint wgsl finding(s): {found:?}");
}

#[test]
fn lint_wgsl_read_side_simstate_may_hold_the_word() {
    check_source_passes(&with_read_side("SimState"));
}

negative_control!(
    lint_wgsl_read_side_simstate_may_hold_the_word,
    "the same struct under a stored layout's name is a word inside SimState, so the rule must fire",
    expected = "lint wgsl finding(s)",
    check_source_passes(&with_read_side("SimStateBase"))
);

fn generated_file(rel: &str) -> String {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(rel))
}

/// The lint finds nothing in the generated read side, linted as the generated layer's continuation.
fn check_read_side_passes(read_side: &str) {
    let found = check_read_side(&generated_file(GENERATED), read_side)
        .expect("the layer and read side parse and validate");
    assert!(
        found.is_empty(),
        "lint wgsl finding(s) in the read side: {found:?}"
    );
}

#[test]
fn lint_wgsl_passes_on_the_generated_read_side() {
    check_read_side_passes(&generated_file(READ_SIDE_FILE));
}

/// A function named `isnan` and a call to it: the isinf-isnan rule fires on the call (R-351).
const ISNAN_CALL: &str =
    "fn isnan(x: f32) -> bool { return (bitcast<u32>(x) & 0x7fffffffu) > 0x7f800000u; }\n\
                          fn bad(x: f32) -> bool { return isnan(x); }\n";
/// The same rule's finding in the layer: a function named `isinf` and a call to it.
const ISINF_CALL: &str = "fn isinf(x: f32) -> bool { return x > 1.0; }\nfn layer_bad(x: f32) -> bool { return isinf(x); }\n";
/// A struct under a stored layout's name holding a word: the word-binding rule fires, with no line.
const WORD_STRUCT: &str =
    "struct SimStateWord { r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>, w: vec4<u32> }\n";

negative_control!(
    lint_wgsl_passes_on_the_generated_read_side,
    "a read side that tests a value with isnan has a finding",
    expected = "lint wgsl finding(s) in the read side",
    check_read_side_passes(&format!("{}\n{ISNAN_CALL}", generated_file(READ_SIDE_FILE)))
);

/// The layer with `layer_extra`, then the read side with `source_extra`, the `isnan` call and the word struct: the
/// read side's findings are exactly the struct's, with no line, and the call's, at its own line of the read side; the
/// layer's own findings are not repeated.
fn check_read_side_findings(layer_extra: &str, source_extra: &str) {
    let layer = format!("{}{layer_extra}", generated_file(GENERATED));
    let source = format!(
        "{}\n{source_extra}{ISNAN_CALL}{WORD_STRUCT}",
        generated_file(READ_SIDE_FILE)
    );
    let call_line = u32::try_from(source.lines().count() - 1).expect("a line number");
    let found = check_read_side(&layer, &source).expect("parses and validates");
    let lines: Vec<(Rule, Option<u32>)> = found.iter().map(|f| (f.rule, f.line)).collect();
    assert_eq!(
        lines,
        [(Rule::WordBinding, None), (Rule::IsInfNan, Some(call_line))],
        "the read side's findings and their lines: {found:?}"
    );
}

#[test]
fn lint_wgsl_read_side_findings_at_its_own_lines() {
    check_read_side_findings(ISINF_CALL, "");
}

negative_control!(
    lint_wgsl_read_side_findings_at_its_own_lines,
    "the same isinf call in the read side is the read side's finding",
    expected = "the read side's findings and their lines",
    check_read_side_findings("", ISINF_CALL)
);

#[test]
fn lint_wgsl_read_side_findings_after_a_layer_without_a_final_newline() {
    check_read_side_findings("fn more() {}", "");
}

negative_control!(
    lint_wgsl_read_side_findings_after_a_layer_without_a_final_newline,
    "an isinf call in the read side is one more finding",
    expected = "the read side's findings and their lines",
    check_read_side_findings("fn more() {}", ISINF_CALL)
);

mod traps {
    //! QA tests for TASK-M0-13's `cargo xtask lint wgsl`, written from REQ-RENDER-001 (render contract Part 5, "Unpack
    //! layer" and its WGSL traps; payload §6; R-86, R-343), not from the implementation. Each test takes the real
    //! generated WGSL, breaks one rule the requirement states, and asserts the lint fires naming that rule; the clean file
    //! passes. The rules: the u32 overload of `extractBits`; no f64; no `enable f16`; `r`, `p`, `r_sh`, `p_sh` as
    //! `array<vec2<f32>, 3>`; the word buffer its own binding, `array<vec4<u32>>`, never inside `SimState`;
    //! `simstate_buffer: array<SimStateFTLE>` at `@group(1) @binding(0)` and `word_buffer` at `@group(1) @binding(1)`,
    //! equal to the generated constants, nothing in group 0; and no function but the read side's `sample_read` using either
    //! buffer (R-343 as R-378 amends it: `sample_state`/`sample_word` are replaced by `sample_read`'s per-member loads), the
    //! read side (`read_side.wgsl`) linted as the unpack layer's continuation.
    //!
    //! Each test has a registered negative control (R-176): the unbroken file, on which the rule must not fire.

    use std::path::Path;

    use validation::negative_control;
    use xtask::lint_wgsl::{check, check_read_side, Finding, Rule, GENERATED, READ_SIDE_FILE};

    fn generated() -> String {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(GENERATED);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// `src` is `generated()` with `from` replaced by `to`; the pattern must be there, so a control cannot pass vacuously.
    fn edit(from: &str, to: &str) -> String {
        let g = generated();
        assert!(
            g.contains(from),
            "the edit's pattern is not in the generated WGSL: {from}"
        );
        g.replacen(from, to, 1)
    }

    /// The generated read side with `extra` appended, linted as the unpack layer's continuation (R-378).
    fn read_side_with(extra: &str) -> Vec<Finding> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(READ_SIDE_FILE);
        let read_side =
            std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        check_read_side(&generated(), &format!("{read_side}\n{extra}"))
            .expect("the edited WGSL parses and validates")
    }

    /// The lint fires on `src` with at least one finding of `rule`, its text naming the rule.
    fn fires(src: &str, rule: Rule) {
        fires_in(
            check(src).expect("the edited WGSL parses and validates"),
            rule,
        );
    }

    /// `found` has at least one finding of `rule`, its text naming the rule.
    fn fires_in(found: Vec<Finding>, rule: Rule) {
        let hit: Vec<_> = found.iter().filter(|f| f.rule == rule).collect();
        assert!(
            !hit.is_empty(),
            "rule {rule} did not fire; findings: {found:?}"
        );
        for f in hit {
            assert!(
                f.to_string().contains(&format!("[{rule}]")),
                "the finding does not name {rule}: {f}"
            );
        }
    }

    #[test]
    fn qa_lint_wgsl_generated_file_is_clean() {
        let found = check(&generated()).expect("the generated WGSL parses and validates");
        assert!(
            found.is_empty(),
            "lint wgsl findings on the generated file: {found:?}"
        );
    }

    negative_control!(
        qa_lint_wgsl_generated_file_is_clean,
        "the generated file with an f64 helper appended is not clean",
        expected = "lint wgsl findings on the generated file",
        {
            let found = check(&format!(
                "{}\nfn wide(x: f64) -> f64 {{ return x; }}\n",
                generated()
            ))
            .expect("parses");
            assert!(
                found.is_empty(),
                "lint wgsl findings on the generated file: {found:?}"
            );
        }
    );

    const SD_STATE: &str = "fn sd_state(w: u32) -> u32 { return extractBits(w, 0u, 3u); }";

    #[test]
    fn qa_lint_wgsl_i32_extract_bits_fires() {
        fires(
        &edit(
            SD_STATE,
            "fn sd_state(w: u32) -> u32 { return bitcast<u32>(extractBits(bitcast<i32>(w), 0u, 3u)); }",
        ),
        Rule::ExtractBitsU32,
    );
    }

    negative_control!(
        qa_lint_wgsl_i32_extract_bits_fires,
        "the u32 accessor must not fire",
        expected = "rule extractBits-u32 did not fire",
        fires(&edit(SD_STATE, SD_STATE), Rule::ExtractBitsU32)
    );

    #[test]
    fn qa_lint_wgsl_i32_vector_extract_bits_fires() {
        fires(
        &format!(
            "{}\nfn fgw_signed(word: vec4<u32>) -> vec4<i32> {{ return extractBits(bitcast<vec4<i32>>(word), 25u, 7u); }}\n",
            generated()
        ),
        Rule::ExtractBitsU32,
    );
    }

    negative_control!(
    qa_lint_wgsl_i32_vector_extract_bits_fires,
    "the vec4<u32> form must not fire",
    expected = "rule extractBits-u32 did not fire",
    fires(
        &format!(
            "{}\nfn fgw_unsigned(word: vec4<u32>) -> vec4<u32> {{ return extractBits(word, 25u, 7u); }}\n",
            generated()
        ),
        Rule::ExtractBitsU32
    )
);

    #[test]
    fn qa_lint_wgsl_f64_fires() {
        fires(
            &format!("{}\nfn wide(x: f64) -> f64 {{ return x; }}\n", generated()),
            Rule::NoF64,
        );
    }

    negative_control!(
        qa_lint_wgsl_f64_fires,
        "an f32 helper must not fire",
        expected = "rule no-f64 did not fire",
        fires(
            &format!(
                "{}\nfn narrow(x: f32) -> f32 {{ return x; }}\n",
                generated()
            ),
            Rule::NoF64
        )
    );

    #[test]
    fn qa_lint_wgsl_enable_f16_fires() {
        fires(&format!("enable f16;\n{}", generated()), Rule::NoEnableF16);
    }

    negative_control!(
        qa_lint_wgsl_enable_f16_fires,
        "`enable f16` in a comment is no directive and must not fire",
        expected = "rule no-enable-f16 did not fire",
        fires(
            &format!("// enable f16;\n{}", generated()),
            Rule::NoEnableF16
        )
    );

    const R_SH: &str = "    r_sh: array<vec2<f32>, 3>,";

    #[test]
    fn qa_lint_wgsl_shadow_not_vec2_grouped_fires() {
        fires(&edit(R_SH, "    r_sh: array<f32, 6>,"), Rule::Vec2Groups);
    }

    negative_control!(
        qa_lint_wgsl_shadow_not_vec2_grouped_fires,
        "the vec2 shadow must not fire",
        expected = "rule vec2-groups did not fire",
        fires(&edit(R_SH, R_SH), Rule::Vec2Groups)
    );

    /// `SimStateFTLE`'s last members and end. Anchored on `closure_min` and `closure_step_reserved` until the collision
    /// floor's record (R-973; TASK-M3-71) added `coll_floor_bits` and `_pad` after them, and on `_pad` until the escape
    /// rule's lagged n̂ register (TASK-M3-12) took its place, and on the lagged register until the re-boot's two u32s
    /// (TASK-M3-21) followed it.
    const CLOSURE_FTLE: &str = "    _dmin_d2: u32,\n    _march_bits: u32,\n}\n\n// `SimStateBase`";

    #[test]
    fn qa_lint_wgsl_word_inside_simstate_fires() {
        fires(
        &edit(
            CLOSURE_FTLE,
            "    _dmin_d2: u32,\n    _march_bits: u32,\n    free_group_word: vec4<u32>,\n}\n\n// `SimStateBase`",
        ),
        Rule::WordBinding,
    );
    }

    negative_control!(
        qa_lint_wgsl_word_inside_simstate_fires,
        "the SimState without a word must not fire",
        expected = "rule word-binding did not fire",
        fires(&edit(CLOSURE_FTLE, CLOSURE_FTLE), Rule::WordBinding)
    );

    const STATE_BIND: &str =
        "@group(1) @binding(0) var<storage, read> simstate_buffer: array<SimStateFTLE>;";
    const WORD_BIND: &str =
        "@group(1) @binding(1) var<storage, read> word_buffer: array<vec4<u32>>;";

    #[test]
    fn qa_lint_wgsl_state_in_group_0_fires() {
        fires(
            &edit(
                STATE_BIND,
                "@group(0) @binding(0) var<storage, read> simstate_buffer: array<SimStateFTLE>;",
            ),
            Rule::Bindings,
        );
    }

    negative_control!(
        qa_lint_wgsl_state_in_group_0_fires,
        "the state at @group(1) @binding(0) must not fire",
        expected = "rule bindings did not fire",
        fires(&edit(STATE_BIND, STATE_BIND), Rule::Bindings)
    );

    #[test]
    fn qa_lint_wgsl_word_at_wrong_binding_fires() {
        fires(
            &edit(
                WORD_BIND,
                "@group(1) @binding(2) var<storage, read> word_buffer: array<vec4<u32>>;",
            ),
            Rule::Bindings,
        );
    }

    negative_control!(
        qa_lint_wgsl_word_at_wrong_binding_fires,
        "the word at @group(1) @binding(1) must not fire",
        expected = "rule bindings did not fire",
        fires(&edit(WORD_BIND, WORD_BIND), Rule::Bindings)
    );

    #[test]
    fn qa_lint_wgsl_state_buffer_of_base_fires() {
        fires(
            &edit(
                STATE_BIND,
                "@group(1) @binding(0) var<storage, read> simstate_buffer: array<SimStateBase>;",
            )
            .replace(
                "fn sample_state(i: u32) -> SimStateFTLE",
                "fn sample_state(i: u32) -> SimStateBase",
            ),
            Rule::Bindings,
        );
    }

    negative_control!(
        qa_lint_wgsl_state_buffer_of_base_fires,
        "array<SimStateFTLE> must not fire",
        expected = "rule bindings did not fire",
        fires(&edit(STATE_BIND, STATE_BIND), Rule::Bindings)
    );

    const WORD_BINDING_CONST: &str = "const WORD_BINDING: u32 = 1u;";

    #[test]
    fn qa_lint_wgsl_binding_constant_differs_from_attribute_fires() {
        fires(
            &edit(WORD_BINDING_CONST, "const WORD_BINDING: u32 = 2u;"),
            Rule::Bindings,
        );
    }

    negative_control!(
        qa_lint_wgsl_binding_constant_differs_from_attribute_fires,
        "WORD_BINDING = 1u must not fire",
        expected = "rule bindings did not fire",
        fires(
            &edit(WORD_BINDING_CONST, WORD_BINDING_CONST),
            Rule::Bindings
        )
    );

    #[test]
    fn qa_lint_wgsl_extra_group_0_binding_fires() {
        fires(
            &format!(
                "{}\n@group(0) @binding(0) var<uniform> frame: vec4<u32>;\n",
                generated()
            ),
            Rule::Bindings,
        );
    }

    negative_control!(
        qa_lint_wgsl_extra_group_0_binding_fires,
        "a uniform in group 2 must not fire",
        expected = "rule bindings did not fire",
        fires(
            &format!(
                "{}\n@group(2) @binding(0) var<uniform> frame: vec4<u32>;\n",
                generated()
            ),
            Rule::Bindings
        )
    );

    /// A read of `simstate_buffer` outside `sample_read`, beside the generated read side.
    const STATE_OF_DIRECT: &str =
        "fn state_of(i: u32) -> u32 { return simstate_buffer[i].packed_a; }";
    /// The same read through `sample_read`, the one reader (R-343, R-378).
    #[cfg(feature = "controls")]
    const STATE_OF_READER: &str = "fn state_of(i: u32) -> u32 { return sample_read(i, 0.0, false, vec3<f32>(1.0), ReadParams(1.0, 1.0, 1u, 1u)).state; }";

    #[test]
    fn qa_lint_wgsl_state_read_outside_sample_state_fires() {
        fires(
            &format!(
                "{}\nfn state_of(i: u32) -> u32 {{ return simstate_buffer[i].packed_a; }}\n",
                generated()
            ),
            Rule::SampleOnly,
        );
        fires_in(read_side_with(STATE_OF_DIRECT), Rule::SampleOnly);
    }

    negative_control!(
        qa_lint_wgsl_state_read_outside_sample_state_fires,
        "reading through sample_read must not fire",
        expected = "rule sample-only did not fire",
        fires_in(read_side_with(STATE_OF_READER), Rule::SampleOnly)
    );

    /// A fragment entry point reading the word itself, and one reading it through `sample_read`.
    const FS_DIRECT: &str = "@fragment\nfn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> { let w = word_buffer[u32(p.x)]; return vec4<f32>(f32(w.w)); }";
    #[cfg(feature = "controls")]
    const FS_READER: &str = "@fragment\nfn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> { let w = sample_read(u32(p.x), 0.0, false, vec3<f32>(1.0), ReadParams(1.0, 1.0, 1u, 1u)).word; return vec4<f32>(f32(w.w)); }";

    #[test]
    fn qa_lint_wgsl_word_read_in_entry_point_fires() {
        fires(
        &format!(
            "{}\n@fragment\nfn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {{ let w = word_buffer[u32(p.x)]; return vec4<f32>(f32(w.w)); }}\n",
            generated()
        ),
        Rule::SampleOnly,
    );
        fires_in(read_side_with(FS_DIRECT), Rule::SampleOnly);
    }

    negative_control!(
        qa_lint_wgsl_word_read_in_entry_point_fires,
        "an entry point reading through sample_read must not fire",
        expected = "rule sample-only did not fire",
        fires_in(read_side_with(FS_READER), Rule::SampleOnly)
    );
}

mod sample_read {
    //! QA tests for TASK-M1-01's change to `cargo xtask lint wgsl`, written from REQ-RENDER-001 as R-378 amends it, not
    //! from the implementation: the generated read side's `sample_read` is the one reader of both buffers, at the same
    //! sample index, and "each read loading one stored member (of the word, only the components a field needs), never a
    //! whole SimStateFTLE". Each test takes the real generated WGSL (the unpack layer, then the read side, linted as its
    //! continuation), breaks that rule once, and asserts the lint fires naming its rule. That the repository's own fragment
    //! WGSL lints clean, the read side included, is CI's `cargo xtask lint wgsl` step (R-909 retired the test of it here).
    //!
    //! Each test has a registered negative control (R-176): the same edit kept within the rule, on which it must not fire.

    use std::path::Path;

    use validation::negative_control;
    use xtask::lint_wgsl::{check_read_side, Finding, Rule, GENERATED, READ_SIDE_FILE};

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    fn read(rel: &str) -> String {
        let p = root().join(rel);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// The read side with `from` replaced by `to` (the pattern must be there), linted as the layer's continuation.
    fn edited(from: &str, to: &str) -> Vec<Finding> {
        let rs = read(READ_SIDE_FILE);
        assert!(
            rs.contains(from),
            "the edit's pattern is not in the read side: {from}"
        );
        check_read_side(&read(GENERATED), &rs.replacen(from, to, 1))
            .expect("the edited WGSL parses and validates")
    }

    fn fires(found: &[Finding], rule: Rule) {
        let hit: Vec<_> = found.iter().filter(|f| f.rule == rule).collect();
        assert!(
            !hit.is_empty(),
            "rule {rule} did not fire; findings: {found:?}"
        );
        for f in hit {
            assert!(
                f.to_string().contains(&format!("[{rule}]")),
                "the finding does not name {rule}: {f}"
            );
        }
    }

    const OUT: &str = "    var out: SimState;\n";

    #[test]
    fn qa_lint_per_member_whole_struct_load_in_sample_read_fires() {
        fires(
            &edited(
                OUT,
                &format!("    let qa_whole = simstate_buffer[i];\n{OUT}"),
            ),
            Rule::PerMember,
        );
    }

    negative_control!(
        qa_lint_per_member_whole_struct_load_in_sample_read_fires,
        "one more member load must not fire",
        expected = "rule per-member did not fire",
        fires(
            &edited(
                OUT,
                &format!("    let qa_member = simstate_buffer[i].S;\n{OUT}")
            ),
            Rule::PerMember
        )
    );

    #[test]
    fn qa_lint_per_member_whole_struct_returned_fires() {
        // a sample_state-style reader, R-343's old form, appended beside the read side
        let rs = format!(
            "{}\nfn sample_state(i: u32) -> SimStateFTLE {{ return simstate_buffer[i]; }}\n",
            read(READ_SIDE_FILE)
        );
        let found = check_read_side(&read(GENERATED), &rs).expect("parses");
        fires(&found, Rule::PerMember);
        fires(&found, Rule::SampleOnly);
    }

    negative_control!(
        qa_lint_per_member_whole_struct_returned_fires,
        "a helper that takes a loaded member, not the buffer, must not fire",
        expected = "rule per-member did not fire",
        {
            let rs = format!(
                "{}\nfn qa_state(pa: u32) -> u32 {{ return sd_state(pa); }}\n",
                read(READ_SIDE_FILE)
            );
            fires(
                &check_read_side(&read(GENERATED), &rs).expect("parses"),
                Rule::PerMember,
            )
        }
    );

    const HEAD: &str = "fn sample_read(i: u32,";

    #[test]
    fn qa_lint_per_member_buffers_at_different_indices_fires() {
        let rs = read(READ_SIDE_FILE);
        assert!(rs.contains(HEAD) && rs.contains("word_buffer[i]"));
        let rs = rs
            .replacen(HEAD, "fn sample_read(i: u32, j: u32,", 1)
            .replacen("word_buffer[i]", "word_buffer[j]", 1);
        fires(
            &check_read_side(&read(GENERATED), &rs).expect("parses"),
            Rule::PerMember,
        );
    }

    negative_control!(
        qa_lint_per_member_buffers_at_different_indices_fires,
        "a second argument unused for indexing must not fire",
        expected = "rule per-member did not fire",
        {
            let rs = read(READ_SIDE_FILE).replacen(HEAD, "fn sample_read(i: u32, j: u32,", 1);
            fires(
                &check_read_side(&read(GENERATED), &rs).expect("parses"),
                Rule::PerMember,
            )
        }
    );
}

mod contract_record {
    //! qa's tests for TASK-M2-87, written from REQ-INT-115 (the CPU-to-GPU record and table contract; R-926 items 5 and
    //! 6, R-935 under RQ-761, R-985, R-989, R-990, R-995, R-1006). REQ-INT-115's verify is a review checklist on contract
    //! text, so these read the contracts as text; they check no code (that is REQ-INT-116's, on TASK-M4-05).
    //!
    //! - The contract's section states every element REQ-INT-115's statement and verify name: the record's content
    //!   (REQ-DEC-005's `(m, r, p)`, descriptor and tag words, a branch word, the stop index of RQ-761, the route and, for
    //!   a patch, the quad's level and address), where a record is formed (on the CPU, in f64, narrowed once; a patched
    //!   sample's `x₀ + J_D·δ` expanded in f64, carrying the centre's words), which quads take the patch (R-990's check,
    //!   with R-1006's binade case), what a tier-3 record holds, and `SimState` a separate buffer (REQ-SCHED-012).
    //! - "Each replaced line kept as *Was*": every *Was* quote in TASK-M2-87's dated notes is found verbatim in the same
    //!   contract outside the note, so the line it replaces is kept, not removed.
    //! - The section exists once under the heading REQ-INT-115's source names, and every contract that gained a pointer
    //!   to it names that heading.

    use std::fs;
    use std::path::PathBuf;

    use validation::negative_control;

    const LOWERING: &str = "docs/contracts/principia_lowering_contract.md";
    const SCHEDULER: &str = "docs/contracts/principia_scheduler_contract.md";
    const DECODER: &str = "docs/contracts/principia_chart_decoder_contract.md";

    /// The section REQ-INT-115's source names.
    const HEADING: &str = "The record and table contract (CPU to GPU)";

    /// The phrases the section must state, each with what it stands for in REQ-INT-115 (statement and verify detail).
    const REQUIRED: &[(&str, &str)] = &[
        ("never decodes", "the entry never decodes (R-926 item 5)"),
        (
            "no chart code",
            "no chart code in the integrator (R-926 item 5)",
        ),
        ("REQ-DEC-005's `(m, r, p)`", "the record's (m, r, p)"),
        ("the descriptor and tag words", "descriptor and tag words"),
        ("a branch word", "a branch word"),
        ("`k_stop", "the stop index"),
        ("RQ-761", "the stop index of RQ-761"),
        ("route, exact or patch", "the route (R-995)"),
        (
            "the quad's level and address",
            "a patch's level and address (R-995)",
        ),
        (
            "`SimState` is a separate buffer",
            "SimState a separate buffer",
        ),
        (
            "REQ-SCHED-012",
            "SimState a separate buffer (REQ-SCHED-012)",
        ),
        (
            "formed on the CPU in f64 and narrowed once",
            "every record formed on the CPU in f64, narrowed once (R-989)",
        ),
        (
            "`x₀ + J_D·δ` expanded in f64",
            "a patched sample's x0 + J_D·δ expanded in f64 (R-989 Q1 (a))",
        ),
        (
            "the quad centre's descriptor, tag and branch words",
            "a patched sample carries the centre's words (R-989)",
        ),
        (
            "REQ-DEC-063",
            "on a quad R-990's check admits (REQ-DEC-063)",
        ),
        (
            "four corners and four edge midpoints",
            "R-990's eight checked points",
        ),
        ("4/5 of the bound", "R-990's comparison at 4/5 of the bound"),
        ("footprint meets no site", "R-990's footprint test"),
        ("crosses zero", "R-990's zero-crossing component"),
        (
            "the quad's smallest value",
            "R-990's zero-crossing comparison value",
        ),
        (
            "smallest sample magnitude",
            "R-1006's binade-drop comparison",
        ),
        ("tier-3", "the tier-3 record"),
        (
            "the sample's own f64 evaluation, narrowed once",
            "a tier-3 record holds its own f64 evaluation (R-989 Q2 (i))",
        ),
    ];

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the workspace root")
            .to_path_buf()
    }

    fn read(rel: &str) -> String {
        fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("reading {rel}: {e}"))
    }

    /// Collapses every whitespace run to one space, so a reflowed line still matches.
    fn norm(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The body of the `###` section titled `heading`, up to the next `##` or `###` heading. Panics unless exactly one
    /// such heading exists.
    fn section(text: &str, heading: &str) -> String {
        let wanted = format!("### {heading}");
        let starts: Vec<usize> = text
            .lines()
            .enumerate()
            .filter(|(_, l)| l.trim_end() == wanted)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            starts.len(),
            1,
            "qa_m2_87: heading {wanted:?} found {} times, want once",
            starts.len()
        );
        text.lines()
            .skip(starts[0] + 1)
            .take_while(|l| !(l.starts_with("## ") || l.starts_with("### ")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Panics naming each element of REQ-INT-115 the section does not state.
    fn check_states_everything(body: &str) {
        let body = norm(body);
        let missing: Vec<&str> = REQUIRED
            .iter()
            .filter(|(phrase, _)| !body.contains(&norm(phrase)))
            .map(|(_, what)| *what)
            .collect();
        assert!(
            missing.is_empty(),
            "qa_m2_87: the record contract misses: {}",
            missing.join("; ")
        );
    }

    /// The lines of `text` that hold TASK-M2-87's dated notes (each note is one line in these contracts).
    fn notes(text: &str) -> Vec<String> {
        text.lines()
            .filter(|l| l.contains("15 Nov 2026 (TASK-M2-87"))
            .map(str::to_string)
            .collect()
    }

    /// The double-quoted strings after the first `*Was` in `note`.
    fn was_quotes(note: &str) -> Vec<String> {
        let Some(at) = note.find("*Was") else {
            return Vec::new();
        };
        note[at..]
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    }

    /// Panics unless every *Was* quote in TASK-M2-87's notes in `text` appears verbatim in `text` with those notes taken
    /// out: the replaced line is kept. Returns how many quotes were checked.
    fn check_was_kept(name: &str, text: &str) -> usize {
        let notes = notes(text);
        let mut rest = text.to_string();
        for note in &notes {
            rest = rest.replace(note.as_str(), "");
        }
        let rest = norm(&rest);
        let mut checked = 0;
        for note in &notes {
            for quote in was_quotes(note) {
                assert!(
                    rest.contains(&norm(&quote)),
                    "qa_m2_87: {name}'s *Was* quote is not kept in the contract: {quote:?}"
                );
                checked += 1;
            }
        }
        checked
    }

    #[test]
    fn qa_m2_87_record_contract_states_every_element_of_req_int_115() {
        check_states_everything(&section(&read(LOWERING), HEADING));
    }

    negative_control!(
        qa_m2_87_record_contract_states_every_element_of_req_int_115,
        "the section with its route bullet (R-995) and its tier-3 bullet (R-989 Q2 (i)) taken out",
        expected = "qa_m2_87: the record contract misses: the route (R-995)",
        {
            let body: String = section(&read(LOWERING), HEADING)
                .lines()
                .filter(|l| !l.starts_with("- its route") && !l.starts_with("- **A tier-3 map's**"))
                .collect::<Vec<_>>()
                .join("\n");
            check_states_everything(&body)
        }
    );

    #[test]
    fn qa_m2_87_every_was_quote_is_kept_verbatim() {
        let mut checked = 0;
        for rel in [LOWERING, SCHEDULER, DECODER] {
            checked += check_was_kept(rel, &read(rel));
        }
        // The lowering contract's Part 3 note quotes two clauses, the scheduler contract's Part 5 note four.
        assert!(
            checked >= 6,
            "qa_m2_87: only {checked} *Was* quotes found in TASK-M2-87's notes, want at least 6"
        );
    }

    negative_control!(
    qa_m2_87_every_was_quote_is_kept_verbatim,
    "the scheduler contract with the replaced DECODE_MODE paragraph's sentence removed, its *Was* quote then kept nowhere",
    expected = "qa_m2_87: docs/contracts/principia_scheduler_contract.md's *Was* quote is not kept in the contract",
    {
        let text = read(SCHEDULER);
        let original = "When `DECODE_MODE` is set, the reference IC `x₀` and the Jacobian `J_D` travel in a \
                        **separate uniform buffer**, bound only for linear-path quads, not inside the request.";
        let notes = notes(&text);
        let mut edited = text.clone();
        for note in &notes {
            edited = edited.replace(note.as_str(), "@@NOTE@@");
        }
        assert!(edited.contains(original), "the original sentence is in the scheduler contract");
        edited = edited.replacen(original, "", 1);
        for note in &notes {
            edited = edited.replacen("@@NOTE@@", note, 1);
        }
        check_was_kept(SCHEDULER, &edited);
    }
);

    /// Panics unless each other contract that points at the record contract (the scheduler's Part 5, the chart and
    /// decoder's Part 2) names its heading in a TASK-M2-87 note, and the requirement's source names it too.
    fn check_pointers(texts: &[(&str, String)], requirements: &str) {
        for (name, text) in texts {
            let pointed = notes(text).iter().any(|n| n.contains(HEADING));
            assert!(
                pointed,
                "qa_m2_87: {name} has no TASK-M2-87 note naming {HEADING:?}"
            );
        }
        let req = requirements
            .split("\n- id: ")
            .find(|block| block.starts_with("REQ-INT-115\n"))
            .expect("REQ-INT-115 is in docs/history/requirements.yaml");
        assert!(
            req.contains(&format!("section: {HEADING}")),
            "qa_m2_87: REQ-INT-115's source does not name {HEADING:?}"
        );
    }

    #[test]
    fn qa_m2_87_pointers_name_the_record_contract() {
        // The section exists once (section() panics otherwise).
        let _ = section(&read(LOWERING), HEADING);
        let texts: Vec<(&str, String)> = [SCHEDULER, DECODER]
            .into_iter()
            .map(|rel| (rel, read(rel)))
            .collect();
        check_pointers(&texts, &read("docs/history/requirements.yaml"));
    }

    negative_control!(
    qa_m2_87_pointers_name_the_record_contract,
    "the scheduler contract's pointer naming a heading that does not exist",
    expected =
        "qa_m2_87: docs/contracts/principia_scheduler_contract.md has no TASK-M2-87 note naming",
    {
        let texts: Vec<(&str, String)> = [SCHEDULER, DECODER]
            .into_iter()
            .map(|rel| {
                let text = read(rel);
                let text = if rel == SCHEDULER {
                    text.replace(HEADING, "The record contract (CPU to GPU)")
                } else {
                    text
                };
                (rel, text)
            })
            .collect();
        check_pointers(&texts, &read("docs/history/requirements.yaml"))
    }
);
}
