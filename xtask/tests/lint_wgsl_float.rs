//! `cargo xtask lint wgsl`'s float rules (REQ-RENDER-083; R-351, R-352, R-343, R-297). Each fixture under
//! `tests/fixtures/lint_wgsl/frag/` is linted as a hand-written file under `crates/render/frag/` of a scratch
//! workspace, beside a clean generated file, through [`lint`], the function `cargo xtask lint wgsl` runs. A breaking
//! fixture fails it, naming the file, the line (the fixture's line marked `// fires`), the rule and the bit-pattern
//! fix; each clean fixture, which holds the near misses an over-broad rule would fail, passes. Each test has a
//! registered negative control (R-176): a fires test's control runs the same check on its category's clean fixture, a
//! clean test's on a breaking fixture.
//!
//! - `lint_wgsl_unset_*`: `isinf`, `isnan`, an inf constant, a NaN constant, and a file outside `generated/` linted.
//! - `lint_wgsl_self_compare_*`: a float compared with itself by each of the six operators, a `let`, a buffer element
//!   read twice, a `vec2<f32>`, a variable read twice; and the structural reading of "itself", expression by
//!   expression, with a near miss for each.
//! - `lint_wgsl_finite_max_*`: 65504 and 3.40282347e38 in each spelling, negated, as a `bitcast<f32>` or a module
//!   constant, on the left, and by each operator; and the constant expressions that evaluate to a stand-in, inf or NaN,
//!   those over a `bitcast` (which naga does not fold) evaluated in the operands' precision.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use validation::negative_control;
use xtask::lint_wgsl::{
    check, check_fragment, check_fragment_module, lint, run, Rule, BIT_PATTERN_FIX, FRAG_DIR,
    GENERATED,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lint_wgsl")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The fragment fixture `name` (no extension).
fn frag(name: &str) -> String {
    read(&fixtures().join("frag").join(format!("{name}.wgsl")))
}

/// A scratch workspace of its own: a `Cargo.toml`, the clean fixture as the generated file, and `files` (each a path
/// under `crates/render/frag/` and its source).
fn workspace(files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "lint_wgsl_float_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    };
    write("Cargo.toml", "");
    write(GENERATED, &read(&fixtures().join("clean.wgsl")));
    for (rel, text) in files {
        write(&format!("{FRAG_DIR}/{rel}"), text);
    }
    root
}

/// The line of `source` marked `// fires`, 1-based.
fn marked_line(source: &str) -> u32 {
    let i = source
        .lines()
        .position(|l| l.contains("// fires"))
        .expect("the fixture marks its line with `// fires`");
    u32::try_from(i + 1).unwrap()
}

/// The fixture `name`, linted as `crates/render/frag/<name>.wgsl`, fails with a finding of `rule` naming the file,
/// the marked line, the rule and the bit-pattern fix.
fn check_fires(name: &str, rule: Rule) {
    let source = frag(name);
    let rel = format!("{name}.wgsl");
    let root = workspace(&[(&rel, &source)]);
    let reports = lint(&root).expect("the files parse and validate");
    let _ = std::fs::remove_dir_all(&root);
    let file = format!("{FRAG_DIR}/{rel}");
    let report = reports
        .iter()
        .find(|r| r.file == file)
        .unwrap_or_else(|| panic!("{file} was not linted: {reports:?}"));
    let lines: Vec<String> = report.findings.iter().map(|f| f.at(&file)).collect();
    let Some(line) = source.contains("// fires").then(|| marked_line(&source)) else {
        assert!(
            report.findings.iter().any(|f| f.rule == rule),
            "[{rule}] did not fire on {file}: {lines:?}"
        );
        panic!("[{rule}] fired on {file}, which marks no line: {lines:?}");
    };
    let want = format!("{file}:{line}: [{rule}] ");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(&want) && l.ends_with(BIT_PATTERN_FIX)),
        "[{rule}] did not fire on {file} at line {line} naming the fix: {lines:?}"
    );
}

/// The fixture `name`, linted as `crates/render/frag/<name>.wgsl`, has no finding, nor has any other file.
fn check_clean(name: &str) {
    let source = frag(name);
    let root = workspace(&[(&format!("{name}.wgsl"), &source)]);
    let reports = lint(&root).expect("the files parse and validate");
    let _ = std::fs::remove_dir_all(&root);
    let lines: Vec<String> = reports
        .iter()
        .flat_map(|r| r.findings.iter().map(|f| f.at(&r.file)))
        .collect();
    assert!(lines.is_empty(), "lint wgsl finding(s): {lines:?}");
}

/// A test that fixture `$fixture` fails naming `$rule`, with its control: the same check on `$clean`, which must not
/// fire.
macro_rules! fires {
    ($test:ident, $fixture:literal, $rule:expr, $clean:literal) => {
        #[test]
        fn $test() {
            check_fires($fixture, $rule);
        }

        negative_control!(
            $test,
            "the category's clean fixture breaks no float rule, so the rule must not fire",
            expected = "did not fire",
            check_fires($clean, $rule)
        );
    };
}

// ---------------------------------------------------------------------------------------------------------------
// isinf, isnan, inf and NaN constants (R-351).

fires!(
    lint_wgsl_unset_isinf_fails,
    "unset_isinf",
    Rule::IsInfNan,
    "unset_clean"
);
fires!(
    lint_wgsl_unset_isnan_fails,
    "unset_isnan",
    Rule::IsInfNan,
    "unset_clean"
);
fires!(
    lint_wgsl_unset_inf_constant_fails,
    "unset_inf_constant",
    Rule::InfNanConstant,
    "unset_clean"
);
fires!(
    lint_wgsl_unset_nan_constant_fails,
    "unset_nan_constant",
    Rule::InfNanConstant,
    "unset_clean"
);

#[test]
fn lint_wgsl_unset_clean_fixture_passes() {
    check_clean("unset_clean");
}

negative_control!(
    lint_wgsl_unset_clean_fixture_passes,
    "a file calling isinf has a finding, so the passing check must fail",
    expected = "lint wgsl finding(s)",
    check_clean("unset_isinf")
);

/// `cargo xtask lint wgsl`'s `run` on a workspace whose hand-written file `rel`, outside `generated/`, holds
/// `source`: it fails, naming the file, and still reports the generated file clean.
fn check_run_fails_naming(rel: &str, source: &str) {
    let root = workspace(&[(rel, source)]);
    let result = run(&root.join("Cargo.toml"));
    let reports = lint(&root).expect("the files parse and validate");
    let _ = std::fs::remove_dir_all(&root);
    let file = format!("{FRAG_DIR}/{rel}");
    assert!(
        reports
            .iter()
            .any(|r| r.file == GENERATED && r.findings.is_empty()),
        "the generated file was not linted clean: {reports:?}"
    );
    let err = result.expect_err("the hand-written file outside generated/ was not linted");
    assert!(
        err.contains(&file),
        "the failure does not name {file}: {err}"
    );
}

#[test]
fn lint_wgsl_unset_hand_written_file_is_linted() {
    check_run_fails_naming("shade/unset.wgsl", &frag("unset_isinf"));
}

negative_control!(
    lint_wgsl_unset_hand_written_file_is_linted,
    "a clean hand-written file has no finding, so the run passes",
    expected = "was not linted",
    check_run_fails_naming("shade/unset.wgsl", &frag("unset_clean"))
);

// ---------------------------------------------------------------------------------------------------------------
// A float compared with itself (R-352).

fires!(
    lint_wgsl_self_compare_ne_fails,
    "self_ne",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_eq_fails,
    "self_eq",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_lt_fails,
    "self_lt",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_le_fails,
    "self_le",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_gt_fails,
    "self_gt",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_ge_fails,
    "self_ge",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_let_fails,
    "self_let",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_buffer_element_fails,
    "self_buffer",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_vec2_fails,
    "self_vec2",
    Rule::SelfCompare,
    "self_clean"
);
fires!(
    lint_wgsl_self_compare_variable_read_twice_fails,
    "self_var",
    Rule::SelfCompare,
    "self_clean"
);

#[test]
fn lint_wgsl_self_compare_clean_fixture_passes() {
    check_clean("self_clean");
}

negative_control!(
    lint_wgsl_self_compare_clean_fixture_passes,
    "a file comparing a float with itself has a finding, so the passing check must fail",
    expected = "lint wgsl finding(s)",
    check_clean("self_ne")
);

// ---------------------------------------------------------------------------------------------------------------
// Finite-max stand-ins (R-352).

fires!(
    lint_wgsl_finite_max_65504_0_fails,
    "finite_max_65504_0",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_65504_dot_fails,
    "finite_max_65504_dot",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_6_5504e4_fails,
    "finite_max_6_5504e4",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_65504_0f_fails,
    "finite_max_65504_0f",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_65504h_fails,
    "finite_max_65504h",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_negative_65504_fails,
    "finite_max_neg_65504",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_f32_fails,
    "finite_max_f32",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_f32_short_spelling_fails,
    "finite_max_f32_short",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_negative_f32_fails,
    "finite_max_neg_f32",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_bitcast_f16_bits_fails,
    "finite_max_bitcast_f16",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_bitcast_f32_bits_fails,
    "finite_max_bitcast_f32",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_module_constant_fails,
    "finite_max_constant",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_constant_on_the_left_fails,
    "finite_max_left",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_lt_fails,
    "finite_max_lt",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_le_fails,
    "finite_max_le",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_gt_fails,
    "finite_max_gt",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_ge_fails,
    "finite_max_ge",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_eq_fails,
    "finite_max_eq",
    Rule::FiniteMax,
    "finite_max_clean"
);
fires!(
    lint_wgsl_finite_max_ne_fails,
    "finite_max_ne",
    Rule::FiniteMax,
    "finite_max_clean"
);

#[test]
fn lint_wgsl_finite_max_clean_fixture_passes() {
    check_clean("finite_max_clean");
}

negative_control!(
    lint_wgsl_finite_max_clean_fixture_passes,
    "a file comparing against 65504.0 has a finding, so the passing check must fail",
    expected = "lint wgsl finding(s)",
    check_clean("finite_max_65504_0")
);

/// `source`, checked as the generated file, has findings of every rule in `rules`.
fn check_generated_names(source: &str, rules: &[Rule]) {
    let found = check(source).expect("the WGSL parses and validates");
    for rule in rules {
        assert!(
            found.iter().any(|f| f.rule == *rule),
            "[{rule}] is not among the findings: {found:?}"
        );
    }
}

/// The `65504h` fixture as the generated file trips TASK-M0-13's "no `enable f16`" rule too; the finite-max rule is
/// among its findings beside it.
#[test]
fn lint_wgsl_finite_max_65504h_as_generated_names_the_rule() {
    check_generated_names(
        &frag("finite_max_65504h"),
        &[Rule::FiniteMax, Rule::NoEnableF16],
    );
}

negative_control!(
    lint_wgsl_finite_max_65504h_as_generated_names_the_rule,
    "an f16 file with no finite-max comparison trips only the f16 rule",
    expected = "[finite-max] is not among the findings",
    check_generated_names(
        "enable f16;\nfn half(d: f16) -> bool { return d > 1.0h; }\n",
        &[Rule::FiniteMax, Rule::NoEnableF16],
    )
);

// ---------------------------------------------------------------------------------------------------------------
// The rules case by case, on inline sources: each case is the body of one function, `f`, on a line of its own.

/// The module each case's body is put in: abstract and typed constants, private variables, a workgroup variable,
/// `isinf`, a function that writes through its pointer and one that passes its pointer on, functions that write a
/// global themselves or through a call, functions that only read through their pointer, one that writes through only
/// its second pointer, and one that writes a global through a call given a pointer to it. Then functions whose own
/// control flow decides what a caller sees: `die` discards, itself or (`die_on`, `die_on2`) through calls, and
/// `die_if` on one path only; `set_then_die` stores then discards, `set_on_kill_path` stores only on a path that
/// discards, `set_after_return` and `set_after_die` store where no path from their start reaches; and their near
/// misses, which store on a path that returns.
const PREAMBLE: &str = "enable f16;
const M_ABSTRACT = 65504.0;
const M_ABSTRACT_NEAR = 65503.0;
const INF_ABSTRACT = 0x7f800000;
const ONE_ABSTRACT = 0x3f800000;
const BITS: u32 = 0x7fc00001u;
const ONE_BITS: u32 = 0x3f800000u;
var<private> g: f32;
fn isinf(x: f32) -> bool { return (bitcast<u32>(x) & 0x7fffffffu) == 0x7f800000u; }
fn bump(p: ptr<function, f32>) { *p = *p + 1.0; }
var<private> g2: f32;
var<workgroup> wg: f32;
fn bump_on(p: ptr<function, f32>) { bump(p); }
fn bump_g() { g = g + 1.0; }
fn bump_g_twice() { bump_g(); }
fn bump_g2() { g2 = g2 + 1.0; }
fn peek(p: ptr<function, f32>) -> f32 { return *p; }
fn peek_on(p: ptr<function, f32>) -> f32 { return peek(p); }
fn set_second(a: ptr<function, f32>, b: ptr<function, f32>) { *b = *a; }
fn set_p(p: ptr<private, f32>) { *p = 1.0; }
fn set_g_via_ptr() { set_p(&g); }
fn die() { discard; }
fn die_on() { die(); }
fn die_on2() { die_on(); }
fn die_if(c: bool) { if c { discard; } }
fn set_then_die(p: ptr<function, f32>) { *p = 1.0; discard; }
fn set_then_die_on(p: ptr<function, f32>) { set_then_die(p); }
fn set_then_die_if(p: ptr<function, f32>, c: bool) { *p = 1.0; die_if(c); }
fn set_on_kill_path(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; discard; } }
fn set_or_die(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; } else { discard; } }
fn set_after_return(p: ptr<function, f32>) { return; *p = 1.0; }
fn set_after_return_on(p: ptr<function, f32>) { set_after_return(p); }
fn set_unless(p: ptr<function, f32>, c: bool) { if c { return; } *p = 1.0; }
fn set_unless_on(p: ptr<function, f32>, c: bool) { set_unless(p, c); }
fn set_after_die(p: ptr<function, f32>) { die_on(); *p = 1.0; }
fn set_after_die_if(p: ptr<function, f32>, c: bool) { die_if(c); *p = 1.0; }
fn set_g_then_die() { g = 1.0; die(); }
fn set_g_or_die(c: bool) { if c { discard; } g = 1.0; }
";

/// `body` as the body of `f`, over floats `x`, `y`, ints `i`, `j`, a vector `p`, a bool `c`, an f16 `h`, an f64 `w`
/// and a pointer `q`; and the body's line.
fn wrap(body: &str) -> (String, u32) {
    let line = u32::try_from(PREAMBLE.lines().count() + 2).unwrap();
    let source = format!(
        "{PREAMBLE}fn f(x: f32, y: f32, i: i32, j: i32, p: vec4<f32>, c: bool, h: f16, w: f64, \
         q: ptr<function, f32>) -> bool {{\n    {body}\n}}\n"
    );
    (source, line)
}

/// Each body in `bodies` breaks `rule` on its line if `fires`, and does not if not.
fn check_bodies(bodies: &[&str], rule: Rule, fires: bool) {
    for body in bodies {
        let (source, line) = wrap(body);
        let found = check_fragment(&source).expect("the case parses and validates");
        let hit = found.iter().any(|f| f.rule == rule && f.line == Some(line));
        if fires {
            assert!(hit, "[{rule}] did not fire on `{body}`: {found:?}");
        } else {
            assert!(!hit, "[{rule}] fired on `{body}`, a near miss: {found:?}");
        }
    }
}

/// Each expression in `cases`, returned by `f`, breaks `rule` if `fires`, and does not if not.
fn check_cases(cases: &[&str], rule: Rule, fires: bool) {
    let bodies: Vec<String> = cases.iter().map(|e| format!("return {e};")).collect();
    let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
    check_bodies(&bodies, rule, fires);
}

/// Structurally equal operands, each built of a different kind of expression.
const SELF_SAME: [&str; 12] = [
    "(x + 1.0) != (x + 1.0)",
    "-x != -x",
    "abs(x) != abs(x)",
    "clamp(x, 0.0, 1.0) != clamp(x, 0.0, 1.0)",
    "fma(x, y, 1.0) != fma(x, y, 1.0)",
    "all(p.xy != p.xy)",
    "p.z != p.z",
    "all(vec2(x) != vec2(x))",
    "all(vec2(x, y) != vec2(x, y))",
    "f32(i) != f32(i)",
    "bitcast<f32>(i) != bitcast<f32>(i)",
    "select(x, y, c) != select(x, y, c)",
];

/// Each a near miss of a `SELF_SAME` case: the operands differ in one part; or no comparison.
const SELF_DIFFERENT: [&str; 16] = [
    "(x + 1.0) != (x + 2.0)",
    "(x + 1.0) != (x - 1.0)",
    "-x != -y",
    "abs(x) != sqrt(x)",
    "clamp(x, 0.0, 1.0) != clamp(x, 0.0, 2.0)",
    "fma(x, y, 1.0) != fma(x, y, 2.0)",
    "all(p.xy != p.yx)",
    "p.z != p.w",
    "all(vec2(x) != vec2(y))",
    "all(vec2(x, y) != vec2(y, x))",
    "f32(i) != f32(j)",
    "bitcast<f32>(i) != f32(i)",
    "select(x, y, c) != select(y, x, c)",
    "select(x, y, c) != select(y, y, c)",
    "x < y",
    "x * x > y",
];

#[test]
fn lint_wgsl_self_compare_structurally_equal_operands_fire() {
    check_cases(&SELF_SAME, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_structurally_equal_operands_fire,
    "operands that differ are no self-comparison",
    expected = "did not fire",
    check_cases(&SELF_DIFFERENT, Rule::SelfCompare, true)
);

#[test]
fn lint_wgsl_self_compare_differing_operands_do_not_fire() {
    check_cases(&SELF_DIFFERENT, Rule::SelfCompare, false);
}

negative_control!(
    lint_wgsl_self_compare_differing_operands_do_not_fire,
    "structurally equal operands are a self-comparison",
    expected = "a near miss",
    check_cases(&SELF_SAME, Rule::SelfCompare, false)
);

/// Reads of one place with no store to it between them, in nested statements and through each kind of place: a
/// local, the private `g`, the pointer argument `q`, an array element; and a store to another variable between.
const SELF_READS: [&str; 10] = [
    "var v = x; { return v != v; }",
    "var v = x; if c { return v != v; } return false;",
    "var v = x; if c { return false; } else { return v != v; }",
    "var v = x; switch i { default: { return v != v; } }",
    "var v = x; loop { if c { break; } return v != v; } return false;",
    "var v = x; var r = false; loop { continuing { r = v != v; break if true; } } return r;",
    "return g != g;",
    "return *q != *q;",
    "var a = array<f32, 2>(x, y); return a[i] != a[i];",
    "var v = x; var u = y; let old = v; bump(&u); return old != v;",
];

/// Each a near miss of a `SELF_READS` case: a store to the place read, between the two reads.
const SELF_STORED: [&str; 6] = [
    "var v = x; let old = v; v = v + 1.0; return old != v;",
    "var v = x; let old = v; if c { v = 1.0; } return old != v;",
    "let old = g; g = g + 1.0; return old != g;",
    "let old = *q; *q = *q + 1.0; return old != *q;",
    "var a = array<f32, 2>(x, y); let old = a[i]; a[i] = 1.0; return old != a[i];",
    "var v = x; let old = v; bump(&v); return old != v;",
];

#[test]
fn lint_wgsl_self_compare_reads_with_no_store_between_fire() {
    check_bodies(&SELF_READS, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_reads_with_no_store_between_fire,
    "reads with a store between them are no self-comparison",
    expected = "did not fire",
    check_bodies(&SELF_STORED, Rule::SelfCompare, true)
);

#[test]
fn lint_wgsl_self_compare_reads_with_a_store_between_do_not_fire() {
    check_bodies(&SELF_STORED, Rule::SelfCompare, false);
}

negative_control!(
    lint_wgsl_self_compare_reads_with_a_store_between_do_not_fire,
    "reads with no store between them are a self-comparison",
    expected = "a near miss",
    check_bodies(&SELF_READS, Rule::SelfCompare, false)
);

/// Reads of one place with no store to it on any path between them, where a store elsewhere in the function, a call
/// or a barrier might seem to fall between: both reads at one step in a loop that stores after them; a store in a
/// loop before both reads in the iteration, or before a body read compared in the continuing; a store in an arm
/// control cannot pass from; a call or a barrier that writes another global.
const SELF_READS_NO_STORE_ON_ANY_PATH: [&str; 10] = [
    "var v = x; loop { if v != v { return true; } v = v + 1.0; } return false;",
    "var v = x; loop { let a = v; let b = v; if a != b { return true; } v = v + 1.0; } return false;",
    "var v = x; loop { v = v + 1.0; let old = v; if old != v { return true; } } return false;",
    "var v = x; var r = false; loop { v = v + 1.0; let a = v; continuing { r = a != v; break if r; } } return r;",
    "var v = x; var r = false; loop { v = v + 1.0; continuing { let a = v; r = a != v; break if r; } } return r;",
    "var v = x; let old = v; if c { v = 1.0; return false; } else { return old != v; }",
    "var v = x; let old = v; switch i { case 0: { v = 1.0; } default: { return old != v; } } return false;",
    "let old = g; if c { bump_g(); return false; } else { return old != g; }",
    "let old = g; bump_g2(); return old != g;",
    "let old = g; workgroupBarrier(); return old != g;",
];

/// Each a near miss of a `SELF_READS_NO_STORE_ON_ANY_PATH` case: a store on some path between the reads, round a
/// loop's back edge (from its body, its continuing, a nested `if` or a nested loop), through a call to a function
/// that writes the global itself or through another call, through a pointer passed on, by another invocation across a
/// barrier; and a store in a loop's body between a body read and a read in its continuing.
const SELF_READS_STORE_ON_A_PATH: [&str; 12] = [
    "var v = x; let old = v; var k = 0; loop { if k >= 3 { break; } let cur = v; if old != cur { return true; } v = v + 1.0; k = k + 1; } return false;",
    "var v = x; let old = v; loop { let cur = v; if old != cur { return true; } continuing { v = v + 1.0; break if v > 3.0; } } return false;",
    "var v = x; let old = v; for (var k = 0; k < 3; k++) { if old != v { return true; } v = v + 1.0; } return false;",
    "var v = x; let old = v; loop { if old != v { return true; } if c { v = 1.0; } } return false;",
    "var v = x; let old = v; loop { if old != v { return true; } loop { v = v + 1.0; break; } } return false;",
    "let old = g; bump_g(); return old != g;",
    "let old = g; bump_g_twice(); return old != g;",
    "let old = g; loop { if old != g { return true; } bump_g_twice(); } return false;",
    "let old = *q; bump(q); return old != *q;",
    "var v = x; let old = v; bump_on(&v); return old != v;",
    "let old = wg; workgroupBarrier(); return old != wg;",
    "var v = x; var r = false; loop { let a = v; v = v + 1.0; continuing { r = a != v; break if r; } } return r;",
];

#[test]
fn lint_wgsl_self_compare_reads_with_no_store_on_any_path_fire() {
    check_bodies(&SELF_READS_NO_STORE_ON_ANY_PATH, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_reads_with_no_store_on_any_path_fire,
    "reads with a store on a path between them are no self-comparison",
    expected = "did not fire",
    check_bodies(&SELF_READS_STORE_ON_A_PATH, Rule::SelfCompare, true)
);

#[test]
fn lint_wgsl_self_compare_reads_with_a_store_on_a_path_do_not_fire() {
    check_bodies(&SELF_READS_STORE_ON_A_PATH, Rule::SelfCompare, false);
}

negative_control!(
    lint_wgsl_self_compare_reads_with_a_store_on_a_path_do_not_fire,
    "reads with no store on any path between them are a self-comparison",
    expected = "a near miss",
    check_bodies(&SELF_READS_NO_STORE_ON_ANY_PATH, Rule::SelfCompare, false)
);

/// Reads of one place where every path that stores to it between them leaves first: by `return`, `discard`, a
/// `break` out of a loop or a switch, a `break if`, or a `continue` that takes the other path to the read; a store
/// in a block, in a switch, behind an exit, round a loop; and the later read on the left.
const SELF_READS_PAST_AN_EXIT: [&str; 10] = [
    "var v = x; let old = v; if c { v = 1.0; return false; } return old != v;",
    "var v = x; let old = v; if c { v = 1.0; return false; } return v != old;",
    "var v = x; let old = v; if c { { v = 1.0; } return false; } return old != v;",
    "var v = x; let old = v; if c { v = 1.0; discard; } return old != v;",
    "var v = x; let old = v; loop { if c { v = 1.0; break; } if old != v { return true; } } return false;",
    "var v = x; let old = v; switch i { case 0: { if c { v = 1.0; break; } return old != v; } default: {} } return false;",
    "var v = x; let old = v; loop { if old != v { return true; } switch i { case 0: { v = 1.0; return false; } default: {} } } return false;",
    "var v = x; var r = false; loop { let a = v; if c { continue; } v = 1.0; break; continuing { r = a != v; break if r; } } return r;",
    "var v = x; var r = false; loop { let a = v; switch i { case 0: { continue; } default: { v = 1.0; break; } } return false; continuing { r = a != v; break if r; } } return r;",
    "var v = x; loop { v = v + 1.0; continuing { break if c; } } let old = v; return old != v;",
];

/// Each a near miss of a `SELF_READS_PAST_AN_EXIT` case: the store's path reaches the second read, with no exit, a
/// `break` out of a switch (not the loop round it), a `continue` to the read, or a `break if` out to it.
const SELF_READS_STORE_REACHES_THE_READ: [&str; 10] = [
    "var v = x; let old = v; if c { v = 1.0; } return old != v;",
    "var v = x; let old = v; if c { v = 1.0; } return v != old;",
    "var v = x; let old = v; if c { { v = 1.0; } } return old != v;",
    "var v = x; let old = v; if c { v = 1.0; } else { discard; } return old != v;",
    "var v = x; let old = v; loop { if c { v = 1.0; } if old != v { return true; } } return false;",
    "var v = x; let old = v; switch i { case 0: { if c { v = 1.0; break; } } default: {} } return old != v;",
    "var v = x; let old = v; loop { if old != v { return true; } switch i { case 0: { v = 1.0; break; } default: {} } } return false;",
    "var v = x; var r = false; loop { let a = v; if c { v = 1.0; continue; } break; continuing { r = a != v; break if r; } } return r;",
    "var v = x; var r = false; loop { let a = v; switch i { case 0: { v = 1.0; continue; } default: { break; } } return false; continuing { r = a != v; break if r; } } return r;",
    "var v = x; let old = v; loop { v = v + 1.0; continuing { break if c; } } return old != v;",
];

#[test]
fn lint_wgsl_self_compare_store_that_exits_before_the_read_fires() {
    check_bodies(&SELF_READS_PAST_AN_EXIT, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_store_that_exits_before_the_read_fires,
    "a store whose path reaches the second read is between the reads",
    expected = "did not fire",
    check_bodies(&SELF_READS_STORE_REACHES_THE_READ, Rule::SelfCompare, true)
);

#[test]
fn lint_wgsl_self_compare_store_that_reaches_the_read_does_not_fire() {
    check_bodies(&SELF_READS_STORE_REACHES_THE_READ, Rule::SelfCompare, false);
}

negative_control!(
    lint_wgsl_self_compare_store_that_reaches_the_read_does_not_fire,
    "a store whose every path exits before the second read is not between the reads",
    expected = "a near miss",
    check_bodies(&SELF_READS_PAST_AN_EXIT, Rule::SelfCompare, false)
);

/// Reads of one place across a call given a pointer to it whose callee never writes through that pointer: it only
/// reads, itself or through a call, or writes only through another pointer it is given.
const SELF_READS_ACROSS_A_READING_CALL: [&str; 4] = [
    "var v = x; let old = v; let r = peek(&v); return old != v;",
    "var v = x; let old = v; let r = peek_on(&v); return old != v;",
    "var v = x; var u = y; let old = v; set_second(&v, &u); return old != v;",
    "let old = *q; let r = peek_on(q); return old != *q;",
];

/// Each a near miss of a `SELF_READS_ACROSS_A_READING_CALL` case: the callee writes through the pointer, itself or
/// through a call, or writes the global read through a call given a pointer to it.
const SELF_READS_ACROSS_A_WRITING_CALL: [&str; 4] = [
    "let old = g; set_p(&g); return old != g;",
    "let old = g; set_g_via_ptr(); return old != g;",
    "var v = x; var u = y; let old = u; set_second(&v, &u); return old != u;",
    "let old = *q; bump_on(q); return old != *q;",
];

#[test]
fn lint_wgsl_self_compare_call_that_only_reads_the_pointer_fires() {
    check_bodies(&SELF_READS_ACROSS_A_READING_CALL, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_call_that_only_reads_the_pointer_fires,
    "a callee that writes through the pointer stores between the reads",
    expected = "did not fire",
    check_bodies(&SELF_READS_ACROSS_A_WRITING_CALL, Rule::SelfCompare, true)
);

#[test]
fn lint_wgsl_self_compare_call_that_writes_the_pointer_does_not_fire() {
    check_bodies(&SELF_READS_ACROSS_A_WRITING_CALL, Rule::SelfCompare, false);
}

negative_control!(
    lint_wgsl_self_compare_call_that_writes_the_pointer_does_not_fire,
    "a callee that only reads through the pointer stores nothing",
    expected = "a near miss",
    check_bodies(&SELF_READS_ACROSS_A_READING_CALL, Rule::SelfCompare, false)
);

/// Reads of one place where the callee's own control flow keeps every store off the paths between them: a call that
/// discards on every path, itself or through a chain of calls, ends the path of the store before it; a callee's store
/// that only a discarding path follows, or that no path from its start reaches (behind a `return`, or behind a call
/// that never returns), is not seen after the call.
const SELF_READS_PAST_A_CALLEE_EXIT: [&str; 8] = [
    "var v = x; let old = v; if c { v = 1.0; die_on2(); } return old != v;",
    "var v = x; let old = v; if c { set_then_die(&v); } return old != v;",
    "var v = x; let old = v; if c { set_then_die_on(&v); } return old != v;",
    "var v = x; let old = v; set_after_return_on(&v); return old != v;",
    "var v = x; let old = v; set_on_kill_path(&v, c); return old != v;",
    "var v = x; let old = v; if c { set_after_die(&v); } return old != v;",
    "let old = g; if c { set_g_then_die(); } return old != g;",
    "let old = *q; set_on_kill_path(q, c); return old != *q;",
];

/// Each a near miss of a `SELF_READS_PAST_A_CALLEE_EXIT` case: the callee discards on one path only, so the store
/// before it, or its own, reaches the second read on the other.
const SELF_READS_CALLEE_RETURNS_AFTER_A_STORE: [&str; 8] = [
    "var v = x; let old = v; if c { v = 1.0; die_if(c); } return old != v;",
    "var v = x; let old = v; if c { set_or_die(&v, c); } return old != v;",
    "var v = x; let old = v; if c { set_then_die_if(&v, c); } return old != v;",
    "var v = x; let old = v; set_unless_on(&v, c); return old != v;",
    "var v = x; let old = v; set_or_die(&v, c); return old != v;",
    "var v = x; let old = v; if c { set_after_die_if(&v, c); } return old != v;",
    "let old = g; if c { set_g_or_die(c); } return old != g;",
    "let old = *q; set_or_die(q, c); return old != *q;",
];

#[test]
fn lint_wgsl_self_compare_store_a_callee_exits_before_the_read_fires() {
    check_bodies(&SELF_READS_PAST_A_CALLEE_EXIT, Rule::SelfCompare, true);
}

negative_control!(
    lint_wgsl_self_compare_store_a_callee_exits_before_the_read_fires,
    "a store whose path returns from the callee to the second read is between the reads",
    expected = "did not fire",
    check_bodies(
        &SELF_READS_CALLEE_RETURNS_AFTER_A_STORE,
        Rule::SelfCompare,
        true
    )
);

#[test]
fn lint_wgsl_self_compare_store_a_callee_returns_after_does_not_fire() {
    check_bodies(
        &SELF_READS_CALLEE_RETURNS_AFTER_A_STORE,
        Rule::SelfCompare,
        false,
    );
}

negative_control!(
    lint_wgsl_self_compare_store_a_callee_returns_after_does_not_fire,
    "a store the callee discards after, on every path, or never reaches, is not between the reads",
    expected = "a near miss",
    check_bodies(&SELF_READS_PAST_A_CALLEE_EXIT, Rule::SelfCompare, false)
);

/// Constant expressions that evaluate to a finite-max stand-in, beyond the literal spellings of the fixtures.
const FINITE_MAX_EXPRESSIONS: [&str; 10] = [
    "all(vec2(x, y) < vec2(65504.0))",
    "all(vec2(x, y) < vec2(1.0, 65504.0))",
    "x < f32(65504h)",
    "h > -(-65504h)",
    "all(vec2(x, y) < bitcast<vec2<f32>>(vec2(0x477fe000u)))",
    "x < bitcast<f32>(2139095039i)",
    "x < -bitcast<f32>(0x477fe000u)",
    "h > f16(bitcast<f32>(0x477fe000u))",
    "w > 65504.0lf",
    "x > M_ABSTRACT",
];

/// Each a near miss of a `FINITE_MAX_EXPRESSIONS` case: a value below the maximum (65472, the f16 below 65504), or no
/// constant.
const FINITE_MAX_NEAR: [&str; 10] = [
    "all(vec2(x, y) < vec2(65503.0))",
    "all(vec2(x, y) < vec2(1.0, y))",
    "x < f32(65472h)",
    "h > -(-65472h)",
    "all(vec2(x, y) < bitcast<vec2<f32>>(vec2(0x477fdfffu)))",
    "x < bitcast<f32>(i)",
    "x < -bitcast<f32>(0x477fdfffu)",
    "h > f16(bitcast<f32>(0x477fc000u))",
    "w > 65503.0lf",
    "x > M_ABSTRACT_NEAR",
];

#[test]
fn lint_wgsl_finite_max_constant_expressions_fire() {
    check_cases(&FINITE_MAX_EXPRESSIONS, Rule::FiniteMax, true);
}

negative_control!(
    lint_wgsl_finite_max_constant_expressions_fire,
    "values below the maximum are no stand-in",
    expected = "did not fire",
    check_cases(&FINITE_MAX_NEAR, Rule::FiniteMax, true)
);

#[test]
fn lint_wgsl_finite_max_near_misses_do_not_fire() {
    check_cases(&FINITE_MAX_NEAR, Rule::FiniteMax, false);
}

negative_control!(
    lint_wgsl_finite_max_near_misses_do_not_fire,
    "the maximum itself is a stand-in",
    expected = "a near miss",
    check_cases(&FINITE_MAX_EXPRESSIONS, Rule::FiniteMax, false)
);

/// Constant expressions that evaluate to inf or NaN: -inf, a vector, a module constant's bits, abstract bits.
const INF_NAN_EXPRESSIONS: [&str; 4] = [
    "x > bitcast<f32>(0xff800000u)",
    "all(vec2(x, y) != bitcast<vec2<f32>>(vec2(0x7f800000u, 0u)))",
    "x != bitcast<f32>(BITS)",
    "x != bitcast<f32>(INF_ABSTRACT)",
];

/// Each a near miss of an `INF_NAN_EXPRESSIONS` case: a finite bit pattern.
const INF_NAN_NEAR: [&str; 4] = [
    "x > bitcast<f32>(0xff7fffffu)",
    "all(vec2(x, y) != bitcast<vec2<f32>>(vec2(0x3f800000u, 0u)))",
    "x != bitcast<f32>(ONE_BITS)",
    "x != bitcast<f32>(ONE_ABSTRACT)",
];

#[test]
fn lint_wgsl_unset_inf_nan_constant_expressions_fire() {
    check_cases(&INF_NAN_EXPRESSIONS, Rule::InfNanConstant, true);
}

negative_control!(
    lint_wgsl_unset_inf_nan_constant_expressions_fire,
    "finite bit patterns are no inf or NaN",
    expected = "did not fire",
    check_cases(&INF_NAN_NEAR, Rule::InfNanConstant, true)
);

#[test]
fn lint_wgsl_unset_finite_bit_patterns_do_not_fire() {
    check_cases(&INF_NAN_NEAR, Rule::InfNanConstant, false);
}

negative_control!(
    lint_wgsl_unset_finite_bit_patterns_do_not_fire,
    "inf and NaN bit patterns are inf and NaN constants",
    expected = "a near miss",
    check_cases(&INF_NAN_EXPRESSIONS, Rule::InfNanConstant, false)
);

/// Constant expressions over a `bitcast`, which naga leaves unfolded, that evaluate to a finite-max stand-in in the
/// operands' precision: arithmetic, math calls, components, swizzles, vector arithmetic, and f16 and f64 conversions.
/// (`0x477fe000u` is 65504's bits, `0x46ffe000u` 32752's, `0x47ffe000u` 131008's, `0x47800000u` 65536's,
/// `0x483ff800u` 196576's, `0x477fefffu` 65519.996's; `0x7f800000u` and `0xff800000u` are ±inf.)
const FINITE_MAX_EVALUATED: [&str; 31] = [
    "x > bitcast<f32>(0x477fc000u) + 32.0",
    "x > bitcast<f32>(0x47800000u) - 32.0",
    "x > bitcast<f32>(0x46ffe000u) * 2.0",
    "x > bitcast<f32>(0x47ffe000u) / 2.0",
    "x > bitcast<f32>(0x483ff800u) % 131072.0",
    "x > bitcast<f32>(0x477fe000u) + 0.001",
    "x > -bitcast<f32>(0x477fe000u) + 131008.0",
    "x > abs(bitcast<f32>(0xc77fe000u)) - 131008.0",
    "x > sign(bitcast<f32>(0xff800000u)) * 65504.0",
    "x > (sign(bitcast<f32>(0u)) + 1.0) * 65504.0",
    "x > saturate(bitcast<f32>(0x7f800000u)) * 65504.0",
    "x > floor(bitcast<f32>(0x477fe000u) + 0.5)",
    "x > ceil(bitcast<f32>(0x477fe000u) - 0.5)",
    "x > trunc(bitcast<f32>(0x477fe000u) + 0.5)",
    "x > round(bitcast<f32>(0x477fe000u) + 0.5)",
    "x > min(bitcast<f32>(0x7f800000u), 65504.0)",
    "x > max(bitcast<f32>(0xff800000u), 65504.0)",
    "x > clamp(bitcast<f32>(0x7f800000u), 0.0, 65504.0)",
    "x > clamp(bitcast<f32>(0xff800000u), 65504.0, 131008.0)",
    "x > vec2<f32>(1.0, bitcast<f32>(0x477fe000u)).y",
    "x > array<f32, 2>(1.0, bitcast<f32>(0x477fe000u))[1]",
    "x > mat2x2<f32>(vec2<f32>(1.0), vec2<f32>(1.0, bitcast<f32>(0x477fe000u)))[1].y",
    "x > vec2<f32>(1.0, bitcast<f32>(0x477fe000u)).yx.x",
    "x > vec4<f32>(vec2<f32>(1.0, 2.0), bitcast<f32>(0x477fe000u), 3.0).z",
    "all(vec2(x, y) < vec2<f32>(bitcast<f32>(0x46ffe000u)) * 2.0)",
    "all(vec2(x, y) < 2.0 * vec2<f32>(bitcast<f32>(0x46ffe000u)))",
    "all(vec2(x, y) < vec2<f32>(bitcast<f32>(0x46ffe000u), 1.0) + vec2<f32>(32752.0, 1.0))",
    "h > f16(bitcast<f32>(0x46ffe000u)) * 2.0h",
    "h > f16(bitcast<f32>(0x477fefffu))",
    "h > (f16(bitcast<f32>(0x477fe000u)) * 0.25h) * 4.0h",
    "w > f64(bitcast<f32>(0x46ffe000u)) * 2.0lf",
];

/// Each a near miss of a `FINITE_MAX_EVALUATED` case: an operand or a component that moves the value off the stand-in;
/// a tie f16 rounds to even, down; f64 arithmetic, not rounded to f32; and a matrix product, which is not
/// component-wise.
const FINITE_MAX_EVALUATED_NEAR: [&str; 31] = [
    "x > bitcast<f32>(0x477fc000u) + 16.0",
    "x > bitcast<f32>(0x47800000u) - 16.0",
    "x > bitcast<f32>(0x46ffe000u) * 1.5",
    "x > bitcast<f32>(0x47ffe000u) / 4.0",
    "x > bitcast<f32>(0x483ff800u) % 131071.0",
    "x > bitcast<f32>(0x477fe000u) + 0.002",
    "x > -bitcast<f32>(0x477fe000u) + 65504.0",
    "x > abs(bitcast<f32>(0xc77fe000u)) - 65504.0",
    "x > sign(bitcast<f32>(0xff800000u)) * 65503.0",
    "x > (sign(bitcast<f32>(0u)) + 2.0) * 65504.0",
    "x > saturate(bitcast<f32>(0x7f800000u)) * 65503.0",
    "x > floor(bitcast<f32>(0x477fe000u) - 0.5)",
    "x > ceil(bitcast<f32>(0x477fe000u) + 0.5)",
    "x > trunc(bitcast<f32>(0x477fe000u) - 0.5)",
    "x > round(bitcast<f32>(0x477fe000u) + 1.5)",
    "x > min(bitcast<f32>(0x7f800000u), 65503.0)",
    "x > max(bitcast<f32>(0xff800000u), 65503.0)",
    "x > clamp(bitcast<f32>(0x7f800000u), 0.0, 65503.0)",
    "x > clamp(bitcast<f32>(0xff800000u), 65503.0, 131008.0)",
    "x > vec2<f32>(bitcast<f32>(0x477fe000u), 1.0).y",
    "x > array<f32, 2>(bitcast<f32>(0x477fe000u), 1.0)[1]",
    "x > mat2x2<f32>(vec2<f32>(1.0), vec2<f32>(bitcast<f32>(0x477fe000u), 1.0))[1].y",
    "x > vec2<f32>(1.0, bitcast<f32>(0x477fe000u)).yx.y",
    "x > vec4<f32>(vec2<f32>(1.0, 2.0), bitcast<f32>(0x477fe000u), 3.0).w",
    "all(vec2(x, y) < vec2<f32>(bitcast<f32>(0x46ffe000u)) * 1.5)",
    "all(vec2(x, y) < 1.5 * vec2<f32>(bitcast<f32>(0x46ffe000u)))",
    "all(vec2(x, y) < vec2<f32>(bitcast<f32>(0x46ffe000u), 1.0) + vec2<f32>(32751.0, 1.0))",
    "h > f16(bitcast<f32>(0x477fd000u))",
    "h > f16(bitcast<f32>(0x477fd000u)) * 1.0h",
    "all(vec2(x, y) < mat2x2<f32>(vec2<f32>(bitcast<f32>(0x477fe000u), 0.0), \
     vec2<f32>(-bitcast<f32>(0x477fe000u), 0.0)) * vec2<f32>(1.0, 1.0))",
    "w > f64(bitcast<f32>(0x477fe000u)) + 0.001lf",
];

#[test]
fn lint_wgsl_finite_max_evaluated_expressions_fire() {
    check_cases(&FINITE_MAX_EVALUATED, Rule::FiniteMax, true);
}

negative_control!(
    lint_wgsl_finite_max_evaluated_expressions_fire,
    "expressions that evaluate off the stand-in are no stand-in",
    expected = "did not fire",
    check_cases(&FINITE_MAX_EVALUATED_NEAR, Rule::FiniteMax, true)
);

#[test]
fn lint_wgsl_finite_max_evaluated_near_misses_do_not_fire() {
    check_cases(&FINITE_MAX_EVALUATED_NEAR, Rule::FiniteMax, false);
}

negative_control!(
    lint_wgsl_finite_max_evaluated_near_misses_do_not_fire,
    "expressions that evaluate to the stand-in are a stand-in",
    expected = "a near miss",
    check_cases(&FINITE_MAX_EVALUATED, Rule::FiniteMax, false)
);

/// A component of a constant array at a `let`'s constant index, which naga keeps as an index expression, not a
/// literal one: by a u32 and by an i32.
const FINITE_MAX_INDEXED: [&str; 2] = [
    "let k = 1u; return x > array<f32, 2>(1.0, bitcast<f32>(0x477fe000u))[k];",
    "let k = 1i; return x > array<f32, 2>(1.0, bitcast<f32>(0x477fe000u))[k];",
];

/// Each a near miss of a `FINITE_MAX_INDEXED` case: the index picks the other component.
const FINITE_MAX_INDEXED_NEAR: [&str; 2] = [
    "let k = 0u; return x > array<f32, 2>(1.0, bitcast<f32>(0x477fe000u))[k];",
    "let k = 0i; return x > array<f32, 2>(1.0, bitcast<f32>(0x477fe000u))[k];",
];

#[test]
fn lint_wgsl_finite_max_indexed_component_fires() {
    check_bodies(&FINITE_MAX_INDEXED, Rule::FiniteMax, true);
}

negative_control!(
    lint_wgsl_finite_max_indexed_component_fires,
    "the component off the stand-in is no stand-in",
    expected = "did not fire",
    check_bodies(&FINITE_MAX_INDEXED_NEAR, Rule::FiniteMax, true)
);

#[test]
fn lint_wgsl_finite_max_indexed_near_misses_do_not_fire() {
    check_bodies(&FINITE_MAX_INDEXED_NEAR, Rule::FiniteMax, false);
}

negative_control!(
    lint_wgsl_finite_max_indexed_near_misses_do_not_fire,
    "the component on the stand-in is a stand-in",
    expected = "a near miss",
    check_bodies(&FINITE_MAX_INDEXED, Rule::FiniteMax, false)
);

/// Constant expressions over a `bitcast` that evaluate to inf or NaN: inf kept by arithmetic, f32 overflow (finite in
/// f64), inf minus inf, and f16 overflow (65520, the tie at the top, rounds to even, up).
const INF_NAN_EVALUATED: [&str; 5] = [
    "x == bitcast<f32>(0x7f800000u) * 1.0",
    "x > bitcast<f32>(0x7f800000u) + 0.0",
    "x > bitcast<f32>(0x7f7fffffu) * 2.0",
    "x != bitcast<f32>(0x7f800000u) - bitcast<f32>(0x7f800000u)",
    "h > f16(bitcast<f32>(0x477ff000u))",
];

/// Each a near miss of an `INF_NAN_EVALUATED` case: a finite value.
const INF_NAN_EVALUATED_NEAR: [&str; 5] = [
    "x == bitcast<f32>(0x7f7fffffu) * 1.0",
    "x > bitcast<f32>(0x7f7fffffu) + 0.0",
    "x > bitcast<f32>(0x7f7fffffu) * 0.5",
    "x != bitcast<f32>(0x7f7fffffu) - bitcast<f32>(0x7f7fffffu)",
    "h > f16(bitcast<f32>(0x477fefffu))",
];

#[test]
fn lint_wgsl_unset_evaluated_inf_nan_constants_fire() {
    check_cases(&INF_NAN_EVALUATED, Rule::InfNanConstant, true);
}

negative_control!(
    lint_wgsl_unset_evaluated_inf_nan_constants_fire,
    "expressions that evaluate to finite values are no inf or NaN",
    expected = "did not fire",
    check_cases(&INF_NAN_EVALUATED_NEAR, Rule::InfNanConstant, true)
);

#[test]
fn lint_wgsl_unset_evaluated_finite_values_do_not_fire() {
    check_cases(&INF_NAN_EVALUATED_NEAR, Rule::InfNanConstant, false);
}

negative_control!(
    lint_wgsl_unset_evaluated_finite_values_do_not_fire,
    "expressions that evaluate to inf or NaN are inf and NaN constants",
    expected = "a near miss",
    check_cases(&INF_NAN_EVALUATED, Rule::InfNanConstant, false)
);

/// Calls to `isinf` nested in statements: an `if`, a `switch`, a loop, and a bare `{ … }` block.
const ISINF_CALLS: [&str; 4] = [
    "if c { return isinf(x); } return false;",
    "switch i { default: { return isinf(x); } }",
    "loop { if c { break; } return isinf(x); } return false;",
    "{ return isinf(x); }",
];

#[test]
fn lint_wgsl_unset_nested_isinf_calls_fail() {
    check_bodies(&ISINF_CALLS, Rule::IsInfNan, true);
}

negative_control!(
    lint_wgsl_unset_nested_isinf_calls_fail,
    "a body with no call to isinf has no isinf-isnan finding",
    expected = "did not fire",
    check_bodies(
        &["if c { return x > 0.0; } return false;"],
        Rule::IsInfNan,
        true
    )
);

/// Each case's finding of `rule` says `text`: `(body, text)` pairs.
fn check_messages(cases: &[(&str, &str)], rule: Rule) {
    for (body, text) in cases {
        let (source, _) = wrap(body);
        let found = check_fragment(&source).expect("the case parses and validates");
        assert!(
            found
                .iter()
                .any(|f| f.rule == rule && f.what.contains(text)),
            "no [{rule}] finding on `{body}` says {text:?}: {found:?}"
        );
    }
}

/// Each operator compares `x` with itself and with 65504, and each finding names the operator; the inf and NaN
/// constants are named as such.
const MESSAGES: [(&str, &str, Rule); 14] = [
    ("return x == x;", "by `==`", Rule::SelfCompare),
    ("return x != x;", "by `!=`", Rule::SelfCompare),
    ("return x < x;", "by `<`", Rule::SelfCompare),
    ("return x <= x;", "by `<=`", Rule::SelfCompare),
    ("return x > x;", "by `>`", Rule::SelfCompare),
    ("return x >= x;", "by `>=`", Rule::SelfCompare),
    (
        "return x == 65504.0;",
        "by `==` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x != -65504.0;",
        "by `!=` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x < 65504.0;",
        "by `<` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x <= 65504.0;",
        "by `<=` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x > 65504.0;",
        "by `>` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x >= 65504.0;",
        "by `>=` against ±6.5504e4",
        Rule::FiniteMax,
    ),
    (
        "return x == bitcast<f32>(0x7f800000u);",
        "against an inf constant",
        Rule::InfNanConstant,
    ),
    (
        "return x == bitcast<f32>(0x7fc00000u);",
        "against a NaN constant",
        Rule::InfNanConstant,
    ),
];

fn check_all_messages(cases: &[(&str, &str, Rule)]) {
    for (body, text, rule) in cases {
        check_messages(&[(body, text)], *rule);
    }
}

#[test]
fn lint_wgsl_self_compare_and_finite_max_name_the_operator() {
    check_all_messages(&MESSAGES);
}

negative_control!(
    lint_wgsl_self_compare_and_finite_max_name_the_operator,
    "`<` is not named `<=`, nor an inf a NaN",
    expected = "says",
    check_all_messages(&[
        ("return x < x;", "by `<=`", Rule::SelfCompare),
        (
            "return x == bitcast<f32>(0x7f800000u);",
            "a NaN",
            Rule::InfNanConstant
        ),
    ])
);

/// naga's own `IsNan` (as another front end would give it): `!(x > 0.0)` with its negation rewritten to
/// `IsNan(x)`, when `nan`; left as it is otherwise. The rule must fire, naming line 2.
fn check_naga_is_nan(nan: bool) {
    let source = "fn f(x: f32) -> bool {\n    return !(x > 0.0);\n}\n";
    let mut module = naga::front::wgsl::parse_str(source).expect("the source parses");
    let (_, function) = module.functions.iter_mut().next().expect("one function");
    let (not, x) = function
        .expressions
        .iter()
        .find_map(|(h, e)| match *e {
            naga::Expression::Unary { expr, .. } => match function.expressions[expr] {
                naga::Expression::Binary { left, .. } => Some((h, left)),
                _ => None,
            },
            _ => None,
        })
        .expect("the negated comparison");
    if nan {
        function.expressions[not] = naga::Expression::Relational {
            fun: naga::RelationalFunction::IsNan,
            argument: x,
        };
    }
    let found = check_fragment_module(&module, source).expect("the module validates");
    assert!(
        found
            .iter()
            .any(|f| f.rule == Rule::IsInfNan && f.line == Some(2)),
        "[isinf-isnan] did not fire on naga's IsNan: {found:?}"
    );
}

#[test]
fn lint_wgsl_unset_naga_is_nan_fails() {
    check_naga_is_nan(true);
}

negative_control!(
    lint_wgsl_unset_naga_is_nan_fails,
    "a plain negation is no IsNan",
    expected = "did not fire",
    check_naga_is_nan(false)
);

mod float_rules {
    //! QA tests for TASK-M0-50, written from REQ-RENDER-083 (statement and verify line; R-351, R-352, R-353, R-343,
    //! R-297), not from the implementation. In fragment-stage WGSL (every `.wgsl` under `crates/render/frag/`, generated
    //! or written by hand), `cargo xtask lint wgsl` must fail, naming the file, the line, the rule and a bit-pattern test
    //! as the fix, on: any use of `isinf`/`isnan`; a float comparison against an inf or NaN constant (a constant expression
    //! that evaluates to one included); a float scalar or vector compared with itself by any of the six operators (the
    //! same expression, or structurally equal reads of the same `let`, argument, variable or buffer element with no store
    //! between); and a comparison against a finite-max stand-in, ±65504 or ±3.40282347e38, in any spelling, either operand
    //! order, as a `bitcast<f32>` of its bits or any other constant expression that evaluates to it.
    //!
    //! Each case is a small WGSL source whose breaking line is marked `// fires`; the tests assert the rule named, that
    //! line, and the fix. The near misses, which an over-broad rule would fail, assert no float-rule finding. Each test
    //! has a registered negative control (R-176): the fires tests run on their near misses, and the near-miss tests on
    //! breaking cases.

    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use validation::negative_control;
    use xtask::lint_wgsl::{
        check_fragment, check_fragment_module, lint, run, Rule, FRAG_DIR, GENERATED,
    };

    const FLOAT_RULES: [Rule; 4] = [
        Rule::IsInfNan,
        Rule::InfNanConstant,
        Rule::SelfCompare,
        Rule::FiniteMax,
    ];

    /// The 1-based line of `src` marked `// fires`.
    fn marked(src: &str) -> u32 {
        let i = src
            .lines()
            .position(|l| l.contains("// fires"))
            .unwrap_or_else(|| panic!("case marks no line:\n{src}"));
        u32::try_from(i + 1).unwrap()
    }

    /// `src`, linted as a hand-written fragment file, has a finding of `rule` at its marked line, whose text names the
    /// rule and a bit-pattern test as the fix (R-343).
    fn fires(src: &str, rule: Rule) {
        let line = marked(src);
        let found = check_fragment(src)
            .unwrap_or_else(|e| panic!("case does not parse/validate: {e}\n{src}"));
        let hit = found
            .iter()
            .find(|f| f.rule == rule && f.line == Some(line));
        let Some(f) = hit else {
            panic!("rule {rule} did not fire at line {line}: {found:?}\n{src}");
        };
        let text = f.at("crates/render/frag/case.wgsl");
        assert!(
            text.starts_with(&format!("crates/render/frag/case.wgsl:{line}: [{rule}]")),
            "the finding does not name file, line and rule: {text}"
        );
        let lower = text.to_lowercase();
        assert!(
            lower.contains("bit pattern") && text.contains("R-343"),
            "the finding does not name a bit-pattern test (R-343) as the fix: {text}"
        );
    }

    /// `src` has no float-rule finding.
    fn quiet(src: &str) {
        let found = check_fragment(src)
            .unwrap_or_else(|e| panic!("case does not parse/validate: {e}\n{src}"));
        let float: Vec<_> = found
            .iter()
            .filter(|f| FLOAT_RULES.contains(&f.rule))
            .collect();
        assert!(
            float.is_empty(),
            "float rule finding(s) on a near miss: {float:?}\n{src}"
        );
    }

    fn all_fire(cases: &[&str], rule: Rule) {
        for c in cases {
            fires(c, rule);
        }
    }

    fn all_quiet(cases: &[&str]) {
        for c in cases {
            quiet(c);
        }
    }

    // ---------------------------------------------------------------------------------------------------------------
    // isinf / isnan and inf or NaN constants (R-351).

    const UNSET_FIRES_ISINF_ISNAN: [&str; 3] = [
    // isnan called from inside a loop and a switch, in a helper called by an entry point.
    "fn isnan(x: f32) -> bool { return (bitcast<u32>(x) & 0x7fffffffu) > 0x7f800000u; }\n\
     fn g(d: f32, k: i32) -> f32 {\n\
     \x20   var acc = 0.0;\n\
     \x20   loop {\n\
     \x20       switch k {\n\
     \x20           case 1: {\n\
     \x20               if isnan(d) { acc = 1.0; } // fires\n\
     \x20           }\n\
     \x20           default: {}\n\
     \x20       }\n\
     \x20       break;\n\
     \x20   }\n\
     \x20   return acc;\n\
     }\n\
     @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(g(1.0, 1)); }\n",
    // isinf called in a let initialiser.
    "fn isinf(x: f32) -> bool { return (bitcast<u32>(x) & 0x7fffffffu) == 0x7f800000u; }\n\
     fn g(d: f32) -> f32 {\n\
     \x20   let unset = isinf(d); // fires\n\
     \x20   return select(d, 0.0, unset);\n\
     }\n",
    // isinf taking a vector.
    "fn isinf(x: vec2<f32>) -> vec2<bool> { return (bitcast<vec2<u32>>(x) & vec2<u32>(0x7fffffffu)) == vec2<u32>(0x7f800000u); }\n\
     fn g(d: vec2<f32>) -> bool {\n\
     \x20   let u = isinf(d); // fires\n\
     \x20   return any(u);\n\
     }\n",
];

    const UNSET_FIRES_CONSTANT: [&str; 9] = [
    // +inf from an abstract-int bit pattern.
    "fn g(d: f32) -> bool {\n    return d == bitcast<f32>(0x7f800000); // fires\n}\n",
    // -inf bit pattern, `<=`.
    "fn g(d: f32) -> bool {\n    return d <= bitcast<f32>(0xff800000u); // fires\n}\n",
    // A negated +inf, constant on the left.
    "fn g(d: f32) -> bool {\n    return -bitcast<f32>(0x7f800000u) < d; // fires\n}\n",
    // A quiet NaN through a module constant, `!=`.
    "const QNAN_BITS: u32 = 0x7fc00000u;\n\
     fn g(d: f32) -> bool {\n    return d != bitcast<f32>(QNAN_BITS); // fires\n}\n",
    // inf through a let.
    "fn g(d: f32) -> bool {\n    let INF = bitcast<f32>(0x7f800000u);\n    return d >= INF; // fires\n}\n",
    // A vector against a splatted inf.
    "fn g(d: vec2<f32>) -> vec2<bool> {\n    return d == vec2<f32>(bitcast<f32>(0x7f800000u)); // fires\n}\n",
    // A vector bitcast of inf bits.
    "fn g(d: vec2<f32>) -> vec2<bool> {\n    return d > bitcast<vec2<f32>>(vec2<u32>(0x7f800000u)); // fires\n}\n",
    // A chain of module constants that evaluates to a NaN.
    "const HI: u32 = 0x7f000000u;\nconst NAN_BITS: u32 = HI | 0x00ffffffu;\n\
     fn g(d: f32) -> bool {\n    return bitcast<f32>(NAN_BITS) == d; // fires\n}\n",
    // A constant expression over inf's bitcast that evaluates to inf.
    "fn g(d: f32) -> bool {\n    return d == bitcast<f32>(0x7f800000u) * 1.0; // fires\n}\n",
];

    #[test]
    fn qa_lint_wgsl_unset_isinf_isnan_fire() {
        all_fire(&UNSET_FIRES_ISINF_ISNAN, Rule::IsInfNan);
    }

    negative_control!(
        qa_lint_wgsl_unset_isinf_isnan_fire,
        "a bit-pattern unset test calls no isinf/isnan, so the rule must not fire",
        expected = "did not fire",
        all_fire(&UNSET_QUIET, Rule::IsInfNan)
    );

    #[test]
    fn qa_lint_wgsl_unset_inf_nan_constants_fire() {
        all_fire(&UNSET_FIRES_CONSTANT, Rule::InfNanConstant);
    }

    negative_control!(
        qa_lint_wgsl_unset_inf_nan_constants_fire,
        "comparisons against finite bit patterns and integer bit tests hold no inf/NaN constant",
        expected = "did not fire",
        all_fire(&UNSET_QUIET, Rule::InfNanConstant)
    );

    /// The near misses: unset tests by bits (the fix itself), integer comparisons against inf's bit pattern, and a float
    /// against a finite neighbour of inf's bits. Each marks a line so the controls can run `fires` on them.
    const UNSET_QUIET: [&str; 4] = [
    "const PA_D_MIN_UNSET: u32 = 0x7c00u;\n\
     fn g(w: u32) -> bool {\n    return extractBits(w, 16u, 16u) == PA_D_MIN_UNSET; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return (bitcast<u32>(d) & 0x7fffffffu) == 0x7f800000u; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return (bitcast<u32>(d) & 0x7fffffffu) > 0x7f800000u; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d < bitcast<f32>(0x7f000000u); // fires\n}\n",
];

    #[test]
    fn qa_lint_wgsl_unset_bit_tests_are_quiet() {
        all_quiet(&UNSET_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_unset_bit_tests_are_quiet,
        "comparisons against inf/NaN constants are float-rule findings",
        expected = "float rule finding(s)",
        all_quiet(&UNSET_FIRES_CONSTANT)
    );

    /// naga's IR `IsInf`/`IsNan` (from front ends other than WGSL's) is a finding: a parsed `all(...)` is rewritten into
    /// `isInf(x)`/`isNan(x)` (or left alone, for the control).
    fn naga_relational(rewrite: bool) {
        let source = "fn f(x: f32) -> bool {\n    return all(vec2<bool>(x > 0.0, true));\n}\n";
        let module = naga::front::wgsl::parse_str(source).expect("parses");
        let (_, function) = module.functions.iter().next().expect("one function");
        let arg = function
            .expressions
            .iter()
            .find(|(_, e)| matches!(e, naga::Expression::FunctionArgument(0)))
            .map(|(h, _)| h)
            .expect("the argument");
        let mut handles = Vec::new();
        for (h, e) in function.expressions.iter() {
            if matches!(e, naga::Expression::Relational { .. }) {
                handles.push(h);
            }
        }
        assert_eq!(handles.len(), 1, "one relational expression");
        for (i, fun) in [
            naga::RelationalFunction::IsInf,
            naga::RelationalFunction::IsNan,
        ]
        .into_iter()
        .enumerate()
        {
            let mut m = module.clone();
            if rewrite {
                let (_, f) = m.functions.iter_mut().next().unwrap();
                f.expressions[handles[0]] = naga::Expression::Relational { fun, argument: arg };
            }
            let found =
                check_fragment_module(&m, source).unwrap_or_else(|e| panic!("case {i}: {e}"));
            assert!(
                found.iter().any(|f| f.rule == Rule::IsInfNan),
                "IR {fun:?} did not fire: {found:?}"
            );
        }
    }

    #[test]
    fn qa_lint_wgsl_unset_naga_is_inf_is_nan_fire() {
        naga_relational(true);
    }

    negative_control!(
        qa_lint_wgsl_unset_naga_is_inf_is_nan_fire,
        "the unrewritten `all` is no IsInf/IsNan",
        expected = "did not fire",
        naga_relational(false)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // A float compared with itself (R-352).

    const SELF_FIRES: [&str; 13] = [
    // An argument, each of the six operators.
    "fn g(x: f32) -> bool {\n    return x != x; // fires\n}\n",
    "fn g(x: f32) -> bool {\n    return x == x; // fires\n}\n",
    "fn g(x: f32) -> bool {\n    return x < x; // fires\n}\n",
    "fn g(x: f32) -> bool {\n    return x <= x; // fires\n}\n",
    "fn g(x: f32) -> bool {\n    return x > x; // fires\n}\n",
    "fn g(x: f32) -> bool {\n    return x >= x; // fires\n}\n",
    // A private global read twice.
    "var<private> gv: f32;\nfn g() -> bool {\n    return gv != gv; // fires\n}\n",
    // A vec4 swizzle with itself.
    "fn g(v: vec4<f32>) -> vec2<bool> {\n    return v.xy != v.xy; // fires\n}\n",
    // A uniform struct member, read twice.
    "struct U { a: vec4<f32>, b: f32 }\n@group(2) @binding(0) var<uniform> u: U;\n\
     fn g() -> bool {\n    return u.a.z == u.a.z; // fires\n}\n",
    // A buffer element read twice through the same let index.
    "struct S { v: f32 }\n@group(2) @binding(0) var<storage, read> buf: array<S>;\n\
     fn g(k: u32) -> bool {\n    let i = k * 2u;\n    return buf[i].v != buf[i].v; // fires\n}\n",
    // A structurally equal expression over the same argument.
    "fn g(x: f32) -> bool {\n    return (x + 1.0) != (x + 1.0); // fires\n}\n",
    // A variable read twice, a store to another variable between.
    "fn g(x: f32) -> bool {\n    var a = x;\n    var b = x;\n    let p = a;\n    b = 2.0;\n    return p != a || b > 0.0; // fires\n}\n",
    // An f16 scalar, in a hand-written f16 file.
    "enable f16;\nfn g(h: f16) -> bool {\n    return h != h; // fires\n}\n",
];

    /// The near misses: different values, different elements, reads with a store between (directly, in a nested branch,
    /// through a pointer argument, to a buffer element, in a loop), and integer self-comparisons (not floats).
    const SELF_QUIET: [&str; 9] = [
    "fn g(v: vec4<f32>) -> vec2<bool> {\n    return v.xy != v.yx; // fires\n}\n",
    "struct T { a: f32, b: f32 }\nfn g(s: T) -> bool {\n    return s.a == s.b; // fires\n}\n",
    "struct S { v: f32 }\n@group(2) @binding(0) var<storage, read> buf: array<S>;\n\
     fn g(i: u32) -> bool {\n    return buf[i].v == buf[i + 1u].v; // fires\n}\n",
    "fn g(x: f32, c: bool) -> bool {\n    var v = x;\n    let old = v;\n    if c { v = 0.0; }\n    return old != v; // fires\n}\n",
    "fn bump(p: ptr<function, f32>) { *p = *p + 1.0; }\n\
     fn g(x: f32) -> bool {\n    var v = x;\n    let old = v;\n    bump(&v);\n    return old != v; // fires\n}\n",
    "struct S { v: f32 }\n@group(2) @binding(0) var<storage, read_write> buf: array<S>;\n\
     fn g(i: u32) -> bool {\n    let a = buf[i].v;\n    buf[i].v = a + 1.0;\n    return a != buf[i].v; // fires\n}\n",
    "fn g(x: f32) -> f32 {\n    var v = x;\n    loop {\n        let old = v;\n        v = v * 0.5;\n        if old == v { break; } // fires\n    }\n    return v;\n}\n",
    "fn g(i: i32) -> bool {\n    return i != i; // fires\n}\n",
    "fn g(w: vec2<u32>) -> vec2<bool> {\n    return w == w; // fires\n}\n",
];

    #[test]
    fn qa_lint_wgsl_self_compare_fires() {
        all_fire(&SELF_FIRES, Rule::SelfCompare);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_fires,
        "different values, or reads with a store between, are no self-comparison",
        expected = "did not fire",
        all_fire(&SELF_QUIET, Rule::SelfCompare)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_near_misses_are_quiet() {
        all_quiet(&SELF_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_near_misses_are_quiet,
        "self-comparisons are float-rule findings",
        expected = "float rule finding(s)",
        all_quiet(&SELF_FIRES)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Finite-max stand-ins (R-352).

    const FINITE_MAX_FIRES: [&str; 18] = [
    "fn g(d: f32) -> bool {\n    return d >= 65504.0; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return 3.4028235e38 <= d; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d != -3.40282347e38; // fires\n}\n",
    // Negative bit patterns.
    "fn g(d: f32) -> bool {\n    return d == bitcast<f32>(0xc77fe000u); // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d < bitcast<f32>(0xff7fffffu); // fires\n}\n",
    // Conversions of integer constants.
    "fn g(d: f32) -> bool {\n    return d > f32(65504u); // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d > f32(-65504i); // fires\n}\n",
    // Arithmetic constant expressions that evaluate to it.
    "fn g(d: f32) -> bool {\n    return d > 2.0 * 32752.0; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d > 65503.0 + 1.0; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d > -(-65504.0); // fires\n}\n",
    "const A = 65504.0;\nconst B = A;\nfn g(d: f32) -> bool {\n    return d > B; // fires\n}\n",
    // A vector against a splat, and a typed vector constant.
    "fn g(d: vec2<f32>) -> vec2<bool> {\n    return d > vec2<f32>(65504.0); // fires\n}\n",
    "const M = vec3<f32>(65504.0, 65504.0, 65504.0);\nfn g(d: vec3<f32>) -> vec3<bool> {\n    return M < d; // fires\n}\n",
    // A negated f16 literal in a hand-written f16 file.
    "enable f16;\nfn g(h: f16) -> bool {\n    return h <= -65504h; // fires\n}\n",
    // In a fragment entry point.
    "@fragment fn fs(@location(0) d: f32) -> @location(0) vec4<f32> {\n    if d > 65504.0 { discard; } // fires\n    return vec4<f32>(d);\n}\n",
    // Constant expressions over a bitcast of a stand-in's bits that evaluate to the stand-in: scaled by one, the
    // absolute value of the negative one, and a component of a vector built from it.
    "fn g(d: f32) -> bool {\n    return d > bitcast<f32>(0x477fe000u) * 1.0; // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d > abs(bitcast<f32>(0xc77fe000u)); // fires\n}\n",
    "fn g(d: f32) -> bool {\n    return d > vec2<f32>(bitcast<f32>(0x7f7fffffu)).x; // fires\n}\n",
];

    /// The near misses: values next to the stand-ins, a stand-in in arithmetic rather than as an operand, integer
    /// comparisons against the stand-ins' bit patterns (bit tests, the fix), and integer 65504.
    const FINITE_MAX_QUIET: [&str; 8] = [
        "fn g(d: f32) -> bool {\n    return d > 65504.00390625; // fires\n}\n",
        "fn g(d: f32) -> bool {\n    return d > -65503.0; // fires\n}\n",
        "fn g(d: f32) -> bool {\n    return d > 65505.0; // fires\n}\n",
        "fn g(d: f32) -> bool {\n    return d * 65504.0 > 1.0; // fires\n}\n",
        "fn g(d: f32) -> bool {\n    return bitcast<u32>(d) == 0x7f7fffffu; // fires\n}\n",
        "fn g(d: f32) -> bool {\n    return bitcast<u32>(d) == 0x477fe000u; // fires\n}\n",
        "fn g(i: i32) -> bool {\n    return i < 65504; // fires\n}\n",
        "fn g(w: u32) -> bool {\n    return w >= 65504u; // fires\n}\n",
    ];

    #[test]
    fn qa_lint_wgsl_finite_max_fires() {
        all_fire(&FINITE_MAX_FIRES, Rule::FiniteMax);
    }

    negative_control!(
        qa_lint_wgsl_finite_max_fires,
        "neighbours of the stand-ins and integer bit tests are no finite-max comparison",
        expected = "did not fire",
        all_fire(&FINITE_MAX_QUIET, Rule::FiniteMax)
    );

    #[test]
    fn qa_lint_wgsl_finite_max_near_misses_are_quiet() {
        all_quiet(&FINITE_MAX_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_finite_max_near_misses_are_quiet,
        "comparisons against finite-max stand-ins are float-rule findings",
        expected = "float rule finding(s)",
        all_quiet(&FINITE_MAX_FIRES)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The workspace: every file under crates/render/frag/, the generated one included, and the real tree.

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn real_generated() -> String {
        std::fs::read_to_string(workspace_root().join(GENERATED)).expect("the generated WGSL")
    }

    /// A scratch workspace: a `Cargo.toml`, `generated` as the generated file, and `extra` (a path under `FRAG_DIR`, its
    /// source).
    fn scratch(generated: &str, extra: &[(&str, &str)]) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_m0_50_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("Cargo.toml", "");
        write(GENERATED, generated);
        for (rel, text) in extra {
            write(&format!("{FRAG_DIR}/{rel}"), text);
        }
        root
    }

    /// `cargo xtask lint wgsl`'s `run` over a scratch workspace fails naming `file` (relative to the root), and `lint`
    /// reports a finding of `rule` in it at `line`.
    fn run_fails_naming(
        generated: &str,
        extra: &[(&str, &str)],
        file: &str,
        rule: Rule,
        line: u32,
    ) {
        let root = scratch(generated, extra);
        let result = run(&root.join("Cargo.toml"));
        let reports = lint(&root);
        let _ = std::fs::remove_dir_all(&root);
        let reports = reports.expect("the files parse and validate");
        let err = result.expect_err("lint wgsl passed");
        assert!(
            err.contains(file),
            "the failure does not name {file}: {err}"
        );
        let report = reports
            .iter()
            .find(|r| r.file == file)
            .expect("the file was linted");
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule == rule && f.line == Some(line)),
            "no [{rule}] at {file}:{line}: {:?}",
            report.findings
        );
    }

    const APPENDED_SELF: &str = "\nfn qa_nan_check(x: f32) -> bool {\n    return x != x;\n}\n";

    fn generated_with_self_compare() -> (String, u32) {
        let g = real_generated();
        let line = u32::try_from(g.lines().count() + 3).unwrap();
        (format!("{g}{APPENDED_SELF}"), line)
    }

    #[test]
    fn qa_lint_wgsl_self_compare_in_the_generated_file_fails() {
        let (g, line) = generated_with_self_compare();
        run_fails_naming(&g, &[], GENERATED, Rule::SelfCompare, line);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_in_the_generated_file_fails,
        "the real generated file passes, so run does not fail",
        expected = "lint wgsl passed",
        run_fails_naming(&real_generated(), &[], GENERATED, Rule::SelfCompare, 1)
    );

    const DEEP_FILE: &str = "crates/render/frag/a/b/deep.wgsl";
    const DEEP: &str = "fn g(d: f32) -> bool {\n    return d > 65504.0;\n}\n";

    #[test]
    fn qa_lint_wgsl_finite_max_in_a_nested_hand_written_file_fails() {
        run_fails_naming(
            &real_generated(),
            &[("a/b/deep.wgsl", DEEP)],
            DEEP_FILE,
            Rule::FiniteMax,
            2,
        );
    }

    negative_control!(
        qa_lint_wgsl_finite_max_in_a_nested_hand_written_file_fails,
        "the nested file with 65503.0 passes",
        expected = "lint wgsl passed",
        run_fails_naming(
            &real_generated(),
            &[("a/b/deep.wgsl", &DEEP.replace("65504.0", "65503.0"))],
            DEEP_FILE,
            Rule::FiniteMax,
            2
        )
    );

    /// Every finding in a multi-violation file lands on its own line: one per rule, on lines 3, 6, 9 and 12.
    const MULTI: &str =
        "fn isinf(x: f32) -> bool { return (bitcast<u32>(x) & 0x7fffffffu) == 0x7f800000u; }\n\
fn a(x: f32) -> bool {\n\
    return isinf(x);\n\
}\n\
fn b(x: f32) -> bool {\n\
    return x == bitcast<f32>(0x7f800000u);\n\
}\n\
fn c(x: f32) -> bool {\n\
    return x != x;\n\
}\n\
fn d(x: f32) -> bool {\n\
    return x > 65504.0;\n\
}\n";

    fn multi_lines(src: &str) {
        let found = check_fragment(src).expect("parses");
        for (rule, line) in [
            (Rule::IsInfNan, 3),
            (Rule::InfNanConstant, 6),
            (Rule::SelfCompare, 9),
            (Rule::FiniteMax, 12),
        ] {
            assert!(
                found.iter().any(|f| f.rule == rule && f.line == Some(line)),
                "[{rule}] not reported at line {line}: {found:?}"
            );
        }
    }

    #[test]
    fn qa_lint_wgsl_each_rule_names_its_line() {
        multi_lines(MULTI);
    }

    negative_control!(
        qa_lint_wgsl_each_rule_names_its_line,
        "the file shifted down a line reports each finding one line later",
        expected = "not reported at line",
        multi_lines(&format!("\n{MULTI}"))
    );
}

mod blocks {
    //! QA tests for TASK-M0-50, round 5, written from REQ-RENDER-083: every float rule (a use of `isinf` or `isnan`, a
    //! comparison against an inf or NaN constant, against a finite-max stand-in, or of a float with itself) must fail the
    //! lint wherever the use sits in a function, a bare `{ … }` block statement (nested or not) included; and "no store
    //! between" the two reads of a self-comparison must see a store made inside a bare block.
    //!
    //! Each firing case has a near miss that must stay quiet, and each test has a registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    const FLOAT_RULES: [Rule; 4] = [
        Rule::IsInfNan,
        Rule::InfNanConstant,
        Rule::SelfCompare,
        Rule::FiniteMax,
    ];

    /// `body` as the body of a fragment-stage function of `x: f32` and `c: bool`, beside hand-written `isinf` and `isnan`.
    fn src(body: &str) -> String {
        format!(
        "fn isinf(x: f32) -> bool {{ return (bitcast<u32>(x) & 0x7fffffffu) == 0x7f800000u; }}\n\
         fn isnan(x: f32) -> bool {{ return (bitcast<u32>(x) & 0x7fffffffu) > 0x7f800000u; }}\n\
         fn isfin(x: f32) -> bool {{ return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u; }}\n\
         fn f(x: f32, c: bool) -> bool {{\n{body}\n}}\n"
    )
    }

    /// Each `(rule, body)`: a use `rule` names, inside one or more bare blocks.
    const IN_BLOCKS: [(Rule, &str); 8] = [
        (Rule::IsInfNan, "{ return isnan(x); }"),
        (
            Rule::IsInfNan,
            "{ { if c { return isinf(x); } } } return false;",
        ),
        (
            Rule::InfNanConstant,
            "{ return x == bitcast<f32>(0x7f800000u); }",
        ),
        (
            Rule::InfNanConstant,
            "{ { return x != bitcast<f32>(0x7fc00000u); } }",
        ),
        (Rule::FiniteMax, "{ return x >= 65504.0; }"),
        (Rule::FiniteMax, "{ { return -3.40282347e38 > x; } }"),
        (Rule::SelfCompare, "var v = x; { { return v != v; } }"),
        (
            Rule::SelfCompare,
            "var v = x; var u = x; let old = v; { u = 1.0; } { } return old != v;",
        ),
    ];

    /// Each a near miss of the `IN_BLOCKS` case at the same index: a call to another function, a finite value that is no
    /// stand-in, or a store to the place read made inside a bare block between the two reads.
    const IN_BLOCKS_NEAR: [&str; 8] = [
        "{ return isfin(x); }",
        "{ { if c { return isfin(x); } } } return false;",
        "{ return x == bitcast<f32>(0x7f7ffffeu); }",
        "{ { return x != bitcast<f32>(0x3fc00000u); } }",
        "{ return x >= 65503.0; }",
        "{ { return -3.40282e38 > x; } }",
        "var v = x; let old = v; { v = 1.0; } return old != v;",
        "var v = x; var u = x; let old = v; { u = 1.0; { v = v + 1.0; } } return old != v;",
    ];

    /// Panics, naming every case on which its rule did not fire.
    fn all_fire(cases: &[(Rule, &str)]) {
        let mut missed = Vec::new();
        for &(rule, body) in cases {
            let s = src(body);
            let found = check_fragment(&s)
                .unwrap_or_else(|e| panic!("case `{body}` does not parse/validate: {e}\n{s}"));
            if !found.iter().any(|f| f.rule == rule) {
                missed.push((rule, body));
            }
        }
        assert!(missed.is_empty(), "did not fire on: {missed:?}");
    }

    /// Panics, naming every case with a float-rule finding.
    fn all_quiet(cases: &[&str]) {
        let mut loud = Vec::new();
        for body in cases {
            let s = src(body);
            let found = check_fragment(&s)
                .unwrap_or_else(|e| panic!("case `{body}` does not parse/validate: {e}\n{s}"));
            if found.iter().any(|f| FLOAT_RULES.contains(&f.rule)) {
                loud.push((*body, found));
            }
        }
        assert!(loud.is_empty(), "a near miss fired: {loud:?}");
    }

    #[test]
    fn qa_m0_50_every_float_rule_fires_inside_bare_blocks() {
        all_fire(&IN_BLOCKS);
    }

    negative_control!(
        qa_m0_50_every_float_rule_fires_inside_bare_blocks,
        "the near misses carry no use any float rule names",
        expected = "did not fire",
        all_fire(
            &IN_BLOCKS
                .iter()
                .zip(IN_BLOCKS_NEAR)
                .map(|(&(rule, _), near)| (rule, near))
                .collect::<Vec<_>>()
        )
    );

    #[test]
    fn qa_m0_50_near_misses_inside_bare_blocks_stay_quiet() {
        all_quiet(&IN_BLOCKS_NEAR);
    }

    negative_control!(
        qa_m0_50_near_misses_inside_bare_blocks_stay_quiet,
        "the firing cases are findings",
        expected = "a near miss fired",
        all_quiet(&IN_BLOCKS.iter().map(|&(_, b)| b).collect::<Vec<_>>())
    );
}

mod self_compare_cfg {
    //! QA tests for TASK-M0-50, round 6, written from REQ-RENDER-083's self-comparison clause: the lint must fail on "any
    //! comparison of a float scalar or vector expression with itself (the same expression, or structurally equal reads of
    //! the same `let`, argument, variable or buffer element with no store between)" (R-352, R-353), and the task's "with
    //! no store to that variable between the two reads".
    //!
    //! "Between" is read as control flow, as in `qa_TASK-M0-50_paths.rs`: a store lies between two reads when some
    //! execution runs it after the first read the comparison uses and before the second. WGSL has no labelled `break`,
    //! so the "labelled-style" exits here are an inner loop's `break` that lands on the outer loop's read, or a flag the
    //! outer loop breaks on. A call stores to a place when its callee, however deep, writes through the pointer it is
    //! given to that place; a callee that only reads through it, or writes through another pointer, stores nothing there.
    //! Each firing case has a near miss one step away on the other side, and each test has a registered negative control
    //! (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    /// Globals, and a recursion-free chain of callees over pointer parameters, each writing some and only reading the
    /// others: `mix1` writes its second; `mix2(a, b)` calls `mix1(b, a)`, so writes its first; `mix3(a, b, c)` calls
    /// `mix2(c, b)` and reads `a`, so writes its third; `mix4(a, b, c)` calls `mix3(b, c, a)`, so writes its first and
    /// only reads the other two. `rd2` only reads both; `wfield` and `rfield` reach one struct member through a callee; `sp3`
    /// writes `g2` through private pointers two calls deep; `local_ptr` writes only its own local. `kill` always
    /// discards, itself or (`kill2`) through a call, and `maybe_kill` on one path only; `ret_early`'s store follows its
    /// `return`, so never runs, while `w_then_ret`'s and `wif`'s run.
    const PREAMBLE: &str = "struct P { a: f32, b: f32 }
var<private> g: f32;
var<private> g2: f32;
fn w1(p: ptr<function, f32>) { *p = 1.0; }
fn r1(p: ptr<function, f32>) -> f32 { return *p; }
fn mix1(a: ptr<function, f32>, b: ptr<function, f32>) { *b = *a; }
fn mix2(a: ptr<function, f32>, b: ptr<function, f32>) { mix1(b, a); }
fn mix3(a: ptr<function, f32>, b: ptr<function, f32>, c: ptr<function, f32>) { mix2(c, b); let t = r1(a); }
fn mix4(a: ptr<function, f32>, b: ptr<function, f32>, c: ptr<function, f32>) { mix3(b, c, a); }
fn rd2(a: ptr<function, f32>, b: ptr<function, f32>) -> f32 { return r1(a) + r1(b); }
fn wfield(p: ptr<function, P>) { w1(&(*p).a); }
fn rfield(p: ptr<function, P>) -> f32 { return r1(&(*p).b); }
fn sp(p: ptr<private, f32>) { *p = 1.0; }
fn sp2(p: ptr<private, f32>) { sp(p); }
fn sp3() { sp2(&g2); }
fn local_ptr() -> f32 { var t = 0.0; w1(&t); return t; }
fn kill() { discard; }
fn kill2() { kill(); }
fn maybe_kill(c: bool) { if c { discard; } }
fn ret_early(p: ptr<function, f32>) { return; *p = 1.0; }
fn w_then_ret(p: ptr<function, f32>) { *p = 1.0; return; }
fn wif(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; } }
";

    /// `body` as the body of `f(x, y, i, c, q)`, on a line of its own; and that line.
    fn wrap(body: &str) -> (String, u32) {
        let line = u32::try_from(PREAMBLE.lines().count() + 2).unwrap();
        let source = format!(
        "{PREAMBLE}fn f(x: f32, y: f32, i: i32, c: bool, q: ptr<function, f32>) -> bool {{\n    {body}\n}}\n"
    );
        (source, line)
    }

    /// Panics, naming each case on which the self-compare rule's firing on the body's line is not `fires`.
    fn check(cases: &[(&str, &str)], fires: bool) {
        let mut wrong = Vec::new();
        for (name, body) in cases {
            let (source, line) = wrap(body);
            let found = check_fragment(&source)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{source}"));
            let hit = found
                .iter()
                .any(|f| f.rule == Rule::SelfCompare && f.line == Some(line));
            if hit != fires {
                wrong.push(*name);
            }
        }
        if fires {
            assert!(
                wrong.is_empty(),
                "self-compare did not fire on {} case(s): {wrong:?}",
                wrong.len()
            );
        } else {
            assert!(
                wrong.is_empty(),
                "self-compare fired on {} near miss(es): {wrong:?}",
                wrong.len()
            );
        }
    }

    /// Self-comparisons in nested control flow: every path that stores to the place leaves, or re-reads the first operand,
    /// before the second read.
    const CFG_SELF: [(&str, &str); 16] = [
    // Nested loops: an inner exit that stores leaves the function; an inner break or the flag carries nothing stored.
    ("inner loop: store then return, outer read", "var v = x; let old = v; loop { loop { if c { v = 1.0; return false; } break; } if old != v { return true; } } return false;"),
    ("inner loop: store then return, a flag breaks the outer", "var v = x; let old = v; var done = false; loop { loop { if c { v = 1.0; return false; } if i > 0 { done = true; break; } } if done { break; } } return old != v;"),
    ("inner loop: store, break to a return, never round the outer", "var v = x; let old = v; loop { loop { if c { if i > 0 { v = 1.0; break; } } if old != v { return true; } } return false; } return false;"),
    ("outer read refreshed each iteration, store after the inner loop", "var v = x; loop { let a = v; loop { if a != v { return true; } if c { break; } } v = 1.0; } return false;"),
    ("store then continue, both reads refreshed after it", "var v = x; loop { let a = v; if c { v = 1.0; continue; } if a != v { return true; } } return false;"),
    // break if.
    ("store after the loop a break-if leaves", "var v = x; let old = v; loop { if old != v { return true; } continuing { break if c; } } v = 1.0; return false;"),
    ("store in continuing, the body read refreshed", "var v = x; loop { let a = v; if a != v { return true; } continuing { v = v + 1.0; break if c; } } return false;"),
    // A store in continuing that no path reaches: the body always leaves.
    ("continuing store, body always breaks, read in body", "var v = x; let old = v; loop { if old != v { return true; } break; continuing { v = 1.0; } } return false;"),
    ("continuing store, body always breaks, read after", "var v = x; let old = v; loop { break; continuing { v = 1.0; break if i > 0; } } return old != v;"),
    ("continuing store reached by continue, body read refreshed", "var v = x; loop { let a = v; if a != v { return true; } if c { continue; } return false; continuing { v = 1.0; } } return false;"),
    // Exits inside nested ifs inside a loop.
    ("nested if: store then return", "var v = x; let old = v; loop { if c { if i > 0 { v = 1.0; return false; } } if old != v { return true; } } return false;"),
    ("nested if: store then discard", "var v = x; let old = v; loop { if c { if i > 0 { v = 1.0; discard; } } if old != v { return true; } } return false;"),
    // Switch fall-through chains (naga's multi-selector cases) and default inside one.
    ("chain 0, 1, 2: store then return", "var v = x; let old = v; switch i { case 0, 1, 2: { v = 1.0; return false; } default: {} } return old != v;"),
    ("chain 0, 1, 2: store then return, else break", "var v = x; let old = v; switch i { case 0, 1, 2: { if c { v = 1.0; return false; } break; } default: {} } return old != v;"),
    ("chain with default: store then return, read in another case", "var v = x; let old = v; switch i { case 3: { return old != v; } case 0, default, 1: { v = 1.0; return false; } } return false;"),
    ("chain in a loop: store then return, default continues", "var v = x; let old = v; loop { if old != v { return true; } switch i { case 0, 1: { v = 1.0; return false; } default: { continue; } } } return false;"),
];

    /// Near misses, each one step from a case in `CFG_SELF`: a store on some path between the reads the comparison uses.
    const CFG_STORED: [(&str, &str); 16] = [
    ("inner loop: store then break to the outer read", "var v = x; let old = v; loop { loop { if c { v = 1.0; break; } break; } if old != v { return true; } } return false;"),
    ("inner loop: store then break, a flag breaks the outer", "var v = x; let old = v; var done = false; loop { loop { if c { v = 1.0; done = true; break; } break; } if done { break; } } return old != v;"),
    ("inner loop: store, break, round the outer", "var v = x; let old = v; loop { loop { if c { if i > 0 { v = 1.0; break; } } if old != v { return true; } } } return false;"),
    ("outer read before the outer loop, store after the inner loop", "var v = x; let a = v; loop { loop { if a != v { return true; } if c { break; } } v = 1.0; } return false;"),
    ("inner loop: store then continue to the read", "var v = x; let old = v; loop { loop { if c { v = 1.0; continue; } if old != v { return true; } break; } } return false;"),
    ("store in continuing before the break-if, body read", "var v = x; let old = v; loop { if old != v { return true; } continuing { v = v + 1.0; break if c; } } return false;"),
    ("store in continuing, break-if out to the read", "var v = x; let old = v; loop { if c { break; } continuing { v = 1.0; break if i > 0; } } return old != v;"),
    ("continuing store reached by continue, read in body", "var v = x; let old = v; loop { if old != v { return true; } if c { continue; } break; continuing { v = 1.0; } } return false;"),
    ("continuing store reached by continue, read after", "var v = x; let old = v; loop { if c { continue; } break; continuing { v = 1.0; break if i > 0; } } return old != v;"),
    ("continuing store reached by continue, read before the loop", "var v = x; let a = v; loop { if a != v { return true; } if c { continue; } return false; continuing { v = 1.0; } } return false;"),
    ("nested if: store, the other arm returns", "var v = x; let old = v; loop { if c { if i > 0 { v = 1.0; } else { return false; } } if old != v { return true; } } return false;"),
    ("nested if: store, the other arm discards", "var v = x; let old = v; loop { if c { if i > 0 { v = 1.0; } else { discard; } } if old != v { return true; } } return false;"),
    ("chain 0, 1, 2: store", "var v = x; let old = v; switch i { case 0, 1, 2: { v = 1.0; } default: {} } return old != v;"),
    ("chain 0, 1, 2: store then break", "var v = x; let old = v; switch i { case 0, 1, 2: { if c { v = 1.0; break; } return false; } default: {} } return old != v;"),
    ("chain with default: store, read after", "var v = x; let old = v; switch i { case 3: { return false; } case 0, default, 1: { v = 1.0; } } return old != v;"),
    ("chain in a loop: store then continue", "var v = x; let old = v; loop { if old != v { return true; } switch i { case 0, 1: { v = 1.0; continue; } default: { return false; } } } return false;"),
];

    /// Self-comparisons across calls given a pointer to the place read, where no callee in the chain writes through it.
    const CALL_SELF: [(&str, &str); 10] = [
    ("mix4 given v as its second (read)", "var v = x; var u = y; var w = x; let old = v; mix4(&u, &v, &w); return old != v;"),
    ("mix4 given v as its third (read)", "var v = x; var u = y; var w = x; let old = v; mix4(&u, &w, &v); return old != v;"),
    ("mix3 given v as its first (read)", "var v = x; var u = y; var w = x; let old = v; mix3(&v, &u, &w); return old != v;"),
    ("mix2 given v as its second (read)", "var v = x; var u = y; let old = v; mix2(&u, &v); return old != v;"),
    ("rd2 given v twice", "var v = x; let old = v; let r = rd2(&v, &v); return old != v;"),
    ("mix4 given the argument pointer as its second", "var u = y; var w = x; let old = *q; mix4(&u, q, &w); return old != *q;"),
    ("rfield given the struct", "var v = P(x, y); let old = v.b; let r = rfield(&v); return old != v.b;"),
    ("sp3 writes g2, g read", "let old = g; sp3(); return old != g;"),
    ("local_ptr writes its own first local", "var t = x; let old = t; let r = local_ptr(); return old != t;"),
    ("mix4 in a loop, v only read", "var v = x; var u = y; var w = x; let old = v; loop { if old != v { return true; } mix4(&u, &v, &w); } return false;"),
];

    /// Near misses, each one step from a case in `CALL_SELF`: a callee in the chain writes through the pointer.
    const CALL_STORED: [(&str, &str); 10] = [
    ("mix4 given v as its first (written)", "var v = x; var u = y; var w = x; let old = v; mix4(&v, &u, &w); return old != v;"),
    ("mix4 given w as its first, w read", "var v = x; var u = y; var w = x; let old = w; mix4(&w, &u, &v); return old != w;"),
    ("mix3 given v as its third (written)", "var v = x; var u = y; var w = x; let old = v; mix3(&u, &w, &v); return old != v;"),
    ("mix2 given v as its first (written)", "var v = x; var u = y; let old = v; mix2(&v, &u); return old != v;"),
    ("mix1 given v twice", "var v = x; let old = v; mix1(&v, &v); return old != v;"),
    ("mix4 given the argument pointer as its first", "var u = y; var w = x; let old = *q; mix4(q, &u, &w); return old != *q;"),
    ("wfield given the struct", "var v = P(x, y); let old = v.a; wfield(&v); return old != v.a;"),
    ("sp3 writes g2, g2 read", "let old = g2; sp3(); return old != g2;"),
    ("w1 given the first local", "var t = x; let old = t; w1(&t); return old != t;"),
    ("mix4 in a loop, v written round the back edge", "var v = x; var u = y; var w = x; let old = v; loop { if old != v { return true; } mix4(&v, &u, &w); } return false;"),
];

    #[test]
    fn qa_lint_wgsl_self_compare_cfg_fires() {
        check(&CFG_SELF, true);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_cfg_fires,
        "each near miss has a store on a path between its reads, so the rule must not fire",
        expected = "did not fire",
        check(&CFG_STORED, true)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_cfg_near_misses_are_quiet() {
        check(&CFG_STORED, false);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_cfg_near_misses_are_quiet,
        "each self-comparison has no store between its reads, so the rule must fire",
        expected = "fired on",
        check(&CFG_SELF, false)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_call_chain_fires() {
        check(&CALL_SELF, true);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_call_chain_fires,
        "each near miss's callee chain writes through the pointer, so the rule must not fire",
        expected = "did not fire",
        check(&CALL_STORED, true)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_call_chain_near_misses_are_quiet() {
        check(&CALL_STORED, false);
    }

    negative_control!(
    qa_lint_wgsl_self_compare_call_chain_near_misses_are_quiet,
    "no callee in each self-comparison's chain writes through the pointer, so the rule must fire",
    expected = "fired on",
    check(&CALL_SELF, false)
);

    /// Self-comparisons where the callee's own control flow keeps its store off every path between the reads: the store
    /// in the caller is followed by a call that always discards (naga's `Statement::Kill`, "Aborts the current shader
    /// execution", aborts it from a callee as from the caller; the PR's decision, applied per R-369, that `discard` ends a
    /// path), and a callee's store that its own `return` makes unreachable.
    const CALLEE_FLOW_SELF: [(&str, &str); 3] = [
        (
            "store then a call that always discards",
            "var v = x; let old = v; if c { v = 1.0; kill(); } return old != v;",
        ),
        (
            "store then a call that discards two calls deep",
            "var v = x; let old = v; if c { v = 1.0; kill2(); } return old != v;",
        ),
        (
            "a callee whose store follows its return",
            "var v = x; let old = v; ret_early(&v); return old != v;",
        ),
    ];

    /// Near misses, each one step from a case in `CALLEE_FLOW_SELF`: the callee may return after the caller's store, or
    /// its own store runs.
    const CALLEE_FLOW_STORED: [(&str, &str); 4] = [
        (
            "store then a call that discards on one path",
            "var v = x; let old = v; if c { v = 1.0; maybe_kill(c); } return old != v;",
        ),
        (
            "store then a call that never discards",
            "var v = x; let old = v; if c { v = 1.0; let r = local_ptr(); } return old != v;",
        ),
        (
            "a callee whose store precedes its return",
            "var v = x; let old = v; w_then_ret(&v); return old != v;",
        ),
        (
            "a callee that stores on one path",
            "var v = x; let old = v; wif(&v, c); return old != v;",
        ),
    ];

    #[test]
    fn qa_lint_wgsl_self_compare_callee_flow_fires() {
        check(&CALLEE_FLOW_SELF, true);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_callee_flow_fires,
        "each near miss's store reaches the second read, so the rule must not fire",
        expected = "did not fire",
        check(&CALLEE_FLOW_STORED, true)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_callee_flow_near_misses_are_quiet() {
        check(&CALLEE_FLOW_STORED, false);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_callee_flow_near_misses_are_quiet,
        "no store reaches each self-comparison's second read, so the rule must fire",
        expected = "fired on",
        check(&CALLEE_FLOW_SELF, false)
    );
}

mod self_compare_paths {
    //! QA tests for TASK-M0-50, round 5, written from REQ-RENDER-083's self-comparison clause: the lint must fail on "any
    //! comparison of a float scalar or vector expression with itself (the same expression, or structurally equal reads of
    //! the same `let`, argument, variable or buffer element with no store between)" (R-352, R-353), and the task's
    //! "with no store to that variable between the two reads".
    //!
    //! "Between" is read as control flow: a store lies between two reads when some execution runs the store after the
    //! first read and before the second. So a store on a path that leaves the function or the loop (`return`, `discard`,
    //! `break`) before the second read is not between them, and the comparison still fails the lint; a store reached
    //! round a loop's back edge, through a `break` that carries it to the second read, inside a callee (however deep), or
    //! by another invocation across a barrier is between them, and the comparison is no self-comparison. Each firing case
    //! has a near miss one step away, and each test has a registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    /// Globals in each address space a fragment-stage module can name, and callees that read, write or pass on a place.
    /// `set_g_3` is written before the callees it reaches `g` through.
    const PREAMBLE: &str = "struct S { v: array<f32, 4> }
@group(0) @binding(0) var<storage, read_write> sw: S;
@group(0) @binding(1) var<storage, read> sr: S;
@group(0) @binding(2) var<uniform> u: vec4<f32>;
var<private> g: f32;
var<private> g2: f32;
var<workgroup> wg: f32;
fn bump(p: ptr<function, f32>) { *p = *p + 1.0; }
fn peek(p: ptr<function, f32>) -> f32 { return *p; }
fn set_g_3() { set_g_2(); }
fn set_g_2() { set_g(); }
fn set_g() { g = 1.0; }
fn set_p(p: ptr<private, f32>) { *p = 1.0; }
fn set_g_via_ptr() { set_p(&g); }
fn set_wg() { wg = 1.0; }
fn set_sw() { sw.v[0] = 1.0; }
fn read_g() -> f32 { return g + g2; }
fn local_only() -> f32 { var t = 1.0; t = t + 1.0; return t; }
";

    /// `body` as the body of `f(x, y, i, c)`, on a line of its own; and that line.
    fn wrap(body: &str) -> (String, u32) {
        let line = u32::try_from(PREAMBLE.lines().count() + 2).unwrap();
        let source =
            format!("{PREAMBLE}fn f(x: f32, y: f32, i: i32, c: bool) -> bool {{\n    {body}\n}}\n");
        (source, line)
    }

    /// Panics, naming each case on which the self-compare rule's firing on the body's line is not `fires`.
    fn check(cases: &[(&str, &str)], fires: bool) {
        let mut wrong = Vec::new();
        for (name, body) in cases {
            let (source, line) = wrap(body);
            let found = check_fragment(&source)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{source}"));
            let hit = found
                .iter()
                .any(|f| f.rule == Rule::SelfCompare && f.line == Some(line));
            if hit != fires {
                wrong.push(*name);
            }
        }
        if fires {
            assert!(
                wrong.is_empty(),
                "self-compare did not fire on {} case(s): {wrong:?}",
                wrong.len()
            );
        } else {
            assert!(
                wrong.is_empty(),
                "self-compare fired on {} near miss(es): {wrong:?}",
                wrong.len()
            );
        }
    }

    /// Self-comparisons: no execution runs a store to the place read between the two reads.
    const SELF: [(&str, &str); 23] = [
    // Early exits: the store's path leaves before the second read.
    ("store then return, read after the if", "var v = x; let old = v; if c { v = 1.0; return false; } return old != v;"),
    ("store then discard, read after the if", "var v = x; let old = v; if c { v = 1.0; discard; } return old != v;"),
    ("store then return in a switch case", "var v = x; let old = v; switch i { case 0: { v = 1.0; return false; } default: {} } return old != v;"),
    ("store then return in a loop, read in the loop", "var v = x; let old = v; loop { if c { v = 1.0; return false; } if old != v { return true; } } return false;"),
    ("store then break, read in the loop", "var v = x; let old = v; loop { if c { v = 1.0; break; } if old != v { return true; } } return false;"),
    ("store then return, never round the back edge", "var v = x; let old = v; loop { if old != v { return true; } v = 1.0; return false; } return false;"),
    // Loops: the store runs only before the first read or after the second.
    ("break-if in continuing on a body read", "var v = x; loop { let a = v; continuing { break if a != v; } } return false;"),
    ("store in an if before both reads in a loop", "var v = x; loop { if c { v = 1.0; } let a = v; if a != v { return true; } } return false;"),
    ("both reads in an inner loop, store after it", "var v = x; loop { loop { let a = v; if a != v { return true; } break; } v = v + 1.0; } return false;"),
    ("store in a finished loop before both reads", "var v = x; loop { v = v + 1.0; if c { break; } } let old = v; return old != v;"),
    // Switch: a multi-selector case (naga's fall-through) and a leading default.
    ("store in a multi-selector case, read in default", "var v = x; let old = v; switch i { case 0, 1: { v = 1.0; } default: { return old != v; } } return false;"),
    ("store in a leading default, read in a later case", "var v = x; let old = v; switch i { default: { v = 1.0; } case 0, 1: { return old != v; } } return false;"),
    // Calls that write nothing read.
    ("a callee that only reads the global", "let old = g; let r = read_g(); return old != g;"),
    ("a callee that writes only its locals", "let old = g; let r = local_only(); return old != g;"),
    ("a pointer to another local passed on", "var v = x; var w = y; let old = v; bump(&w); return old != v;"),
    ("a pointer passed to a callee that only reads it", "var v = x; let old = v; let r = peek(&v); return old != v;"),
    ("a storage element across a call writing workgroup", "let a = sw.v[0]; set_wg(); return a != sw.v[0];"),
    // Globals in each address space, with no store, call or barrier writing them.
    ("private read twice", "let a = g; return a != g;"),
    ("workgroup read twice", "let a = wg; return a != wg;"),
    ("read-write storage element read twice", "let a = sw.v[i]; return a != sw.v[i];"),
    ("read-only storage element across a barrier", "let a = sr.v[i]; storageBarrier(); return a != sr.v[i];"),
    ("uniform across a barrier", "let a = u.x; workgroupBarrier(); return a != u.x;"),
    ("private across a storage barrier", "let a = g; storageBarrier(); return a != g;"),
];

    /// Near misses, each one step from a case in `SELF`: a store on some path between the two reads.
    const STORED: [(&str, &str); 20] = [
    ("store in an if, read after", "var v = x; let old = v; if c { v = 1.0; } return old != v;"),
    ("store then break, read after the loop", "var v = x; let old = v; loop { if c { v = 1.0; break; } if i > 0 { break; } } return old != v;"),
    ("store in a multi-selector case, read after", "var v = x; let old = v; switch i { case 0, 1: { v = 1.0; } default: {} } return old != v;"),
    ("store in a switch case in a loop, round the back edge", "var v = x; let old = v; loop { if old != v { return true; } switch i { case 0: { v = 1.0; } default: {} } } return false;"),
    ("store in continuing before the break-if read", "var v = x; loop { let a = v; continuing { v = v + 1.0; break if a != v; } } return false;"),
    ("read in an inner loop, store in the outer after it", "var v = x; let old = v; loop { loop { if old != v { return true; } break; } v = v + 1.0; } return false;"),
    ("for-loop update", "var v = x; let old = v; for (; v < 3.0; v += 1.0) { if old != v { return true; } } return false;"),
    ("while-loop body", "var v = x; let old = v; while (v < 3.0) { if old != v { return true; } v = v + 1.0; } return false;"),
    ("store then return in the loop, after a later store on the back edge", "var v = x; let old = v; loop { if old != v { return true; } v = 1.0; if c { return false; } } return false;"),
    ("a callee three calls deep, written before its callees", "let old = g; set_g_3(); return old != g;"),
    ("a callee writing the global through a private pointer", "let old = g; set_g_via_ptr(); return old != g;"),
    ("a private pointer to the global passed on", "let old = g; set_p(&g); return old != g;"),
    ("a callee writing workgroup", "let old = wg; set_wg(); return old != wg;"),
    ("a callee writing the storage element", "let old = sw.v[0]; set_sw(); return old != sw.v[0];"),
    ("a store to the storage element", "let old = sw.v[i]; sw.v[i] = 1.0; return old != sw.v[i];"),
    ("read-write storage across a storage barrier", "let old = sw.v[i]; storageBarrier(); return old != sw.v[i];"),
    ("read-write storage across workgroupUniformLoad", "let old = sw.v[i]; let t = workgroupUniformLoad(&wg); return old != sw.v[i];"),
    ("workgroup across a storage barrier", "let old = wg; storageBarrier(); return old != wg;"),
    ("a callee in a loop, round the back edge", "let old = g; loop { if old != g { return true; } set_g_3(); } return false;"),
    ("a pointer to the local passed on", "var v = x; let old = v; bump(&v); return old != v;"),
];

    #[test]
    fn qa_lint_wgsl_self_compare_paths_fire() {
        check(&SELF, true);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_paths_fire,
        "each near miss has a store on a path between its reads, so the rule must not fire",
        expected = "did not fire",
        check(&STORED, true)
    );

    #[test]
    fn qa_lint_wgsl_self_compare_paths_near_misses_are_quiet() {
        check(&STORED, false);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_paths_near_misses_are_quiet,
        "each self-comparison has no store between its reads, so the rule must fire",
        expected = "fired on",
        check(&SELF, false)
    );
}

mod self_compare_summary {
    //! QA tests for TASK-M0-50, round 6, written from REQ-RENDER-083's self-comparison clause: the lint must fail on "any
    //! comparison of a float scalar or vector expression with itself (the same expression, or structurally equal reads of
    //! the same `let`, argument, variable or buffer element with no store between)" (R-352, R-353), and the task's "with
    //! no store to that variable between the two reads".
    //!
    //! "Between" is read as control flow, as in `qa_TASK-M0-50_cfg.rs`: a store lies between two reads when some
    //! execution runs it after the first read and before the second. A call runs its callee's store, as the caller sees
    //! it, only when some path through the callee runs the store and then returns to the caller; a path that discards
    //! ("Aborts the current shader execution") or never leaves a loop never comes back. This file probes that across the
    //! callee's own control flow: callees that return on some paths and discard on others, loops in callees (one that
    //! can never return), stores through struct members and array elements, and a store reachable only by `continue`.
    //! WGSL forbids recursion and pointers inside arrays or structs; the last test checks the lint's parser refuses them,
    //! so the callee-first summary order the lint relies on always holds. Each firing case has a near miss one step away
    //! on the other side, and each test has a registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    /// A struct and an array, a global, and callees over pointer parameters whose own control flow decides what the
    /// caller sees after the call.
    const PREAMBLE: &str = "struct P { a: f32, b: f32 }
var<private> g: f32;
fn ret_or_die(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; return; } *p = 2.0; discard; }
fn die_both(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; discard; } *p = 2.0; discard; }
fn clean_ret_or_set_die(p: ptr<function, f32>, c: bool) { if c { return; } *p = 2.0; discard; }
fn set_ret_or_clean_die(p: ptr<function, f32>, c: bool) { if c { *p = 1.0; return; } discard; }
fn g_ret_or_die(c: bool) { if c { g = 1.0; return; } discard; }
fn g_die_or_ret(c: bool) { if c { g = 1.0; discard; } }
fn loop_set(p: ptr<function, f32>, n: i32) { var i = 0; loop { if i >= n { break; } *p = 1.0; i++; } }
fn loop_set_break_if(p: ptr<function, f32>, c: bool) { loop { *p = 1.0; continuing { break if c; } } }
fn loop_set_return(p: ptr<function, f32>, c: bool) { loop { *p = 1.0; if c { return; } } }
fn spin(p: ptr<function, f32>) { loop { *p = 1.0; } }
fn spin_c(p: ptr<function, f32>) { loop { *p = 1.0; continuing { } } }
fn loop_set_die(p: ptr<function, f32>, c: bool) { loop { *p = 1.0; if c { discard; } } }
fn loop_clean_ret_or_set_die(p: ptr<function, f32>, d: bool) { var n = 0; loop { if n > 0 { return; } *p = 1.0; n++; if d { discard; } } }
fn set_member(p: ptr<function, P>) { (*p).a = 1.0; }
fn set_member_die(p: ptr<function, P>) { (*p).a = 1.0; discard; }
fn set_elem(p: ptr<function, array<f32, 4>>, k: i32) { (*p)[k] = 1.0; }
fn set_elem_die(p: ptr<function, array<f32, 4>>, k: i32, c: bool) { if c { (*p)[k] = 1.0; discard; } }
fn cont_set(p: ptr<function, f32>, c: bool, d: bool) { loop { if c { break; } if d { continue; } return; continuing { *p = 1.0; } } }
fn cont_set_never_back(p: ptr<function, f32>, c: bool, d: bool) { if c { return; } loop { if d { continue; } discard; continuing { *p = 1.0; } } }
fn cont_set_on(p: ptr<function, f32>, c: bool, d: bool) { cont_set(p, c, d); }
fn cont_set_never_back_on(p: ptr<function, f32>, c: bool, d: bool) { cont_set_never_back(p, c, d); }
";

    /// `body` as the body of `f(x, y, i, c, d)`, on a line of its own; and that line.
    fn wrap(body: &str) -> (String, u32) {
        let line = u32::try_from(PREAMBLE.lines().count() + 2).unwrap();
        let source = format!(
            "{PREAMBLE}fn f(x: f32, y: f32, i: i32, c: bool, d: bool) -> bool {{\n    {body}\n}}\n"
        );
        (source, line)
    }

    /// Panics, naming each case on which the self-compare rule's firing on the body's line is not `fires`.
    fn check(cases: &[(&str, &str)], fires: bool) {
        let mut wrong = Vec::new();
        for (name, body) in cases {
            let (source, line) = wrap(body);
            let found = check_fragment(&source)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{source}"));
            let hit = found
                .iter()
                .any(|f| f.rule == Rule::SelfCompare && f.line == Some(line));
            if hit != fires {
                wrong.push(*name);
            }
        }
        if fires {
            assert!(
                wrong.is_empty(),
                "self-compare did not fire on {} case(s): {wrong:?}",
                wrong.len()
            );
        } else {
            assert!(
                wrong.is_empty(),
                "self-compare fired on {} near miss(es): {wrong:?}",
                wrong.len()
            );
        }
    }

    /// Self-comparisons across a call whose every store through the pointer (or to the global) is on no path that returns
    /// to the caller: the callee discards after it, or loops for ever, or the store is reachable only on a path that
    /// discards.
    const SUMMARY_SELF: [(&str, &str); 10] = [
    ("mixed callee: the store on each path, every path discards", "var v = x; let old = v; if c { die_both(&v, c); } return old != v;"),
    ("mixed callee: returns clean, discards after its store", "var v = x; let old = v; clean_ret_or_set_die(&v, c); return old != v;"),
    ("mixed callee: global stored only on the discarding path", "let old = g; g_die_or_ret(c); return old != g;"),
    ("callee loops for ever, storing", "var v = x; let old = v; if c { spin(&v); } return old != v;"),
    ("callee loops for ever through an empty continuing", "var v = x; let old = v; if c { spin_c(&v); } return old != v;"),
    ("callee's loop leaves only by discard", "var v = x; let old = v; if c { loop_set_die(&v, c); } return old != v;"),
    ("struct member stored, then discard", "var v = P(x, y); let old = v.a; if c { set_member_die(&v); } return old != v.a;"),
    ("array element stored, then discard", "var v = array<f32, 4>(x, y, x, y); let old = v[1]; set_elem_die(&v, 1, c); return old != v[1];"),
    ("store reachable only by continue, never back to the caller", "var v = x; let old = v; cont_set_never_back(&v, c, d); return old != v;"),
    ("the same, one call deeper", "var v = x; let old = v; cont_set_never_back_on(&v, c, d); return old != v;"),
];

    /// Near misses, each one step from a case in `SUMMARY_SELF`: some path through the callee runs the store and returns.
    const SUMMARY_STORED: [(&str, &str); 11] = [
    (
        "mixed callee: the store on each path, one returns",
        "var v = x; let old = v; ret_or_die(&v, c); return old != v;",
    ),
    (
        "mixed callee: stores then returns, else discards clean",
        "var v = x; let old = v; set_ret_or_clean_die(&v, c); return old != v;",
    ),
    (
        "mixed callee: global stored on the returning path",
        "let old = g; g_ret_or_die(c); return old != g;",
    ),
    (
        "callee loop stores, then breaks out",
        "var v = x; let old = v; loop_set(&v, i); return old != v;",
    ),
    (
        "callee loop stores, leaves by break if",
        "var v = x; let old = v; if c { loop_set_break_if(&v, c); } return old != v;",
    ),
    (
        "callee loop stores, leaves by return",
        "var v = x; let old = v; if c { loop_set_return(&v, c); } return old != v;",
    ),
    (
        "callee loop stores, returns on the next iteration",
        "var v = x; let old = v; loop_clean_ret_or_set_die(&v, d); return old != v;",
    ),
    (
        "struct member stored, returns",
        "var v = P(x, y); let old = v.a; set_member(&v); return old != v.a;",
    ),
    (
        "array element stored, returns",
        "var v = array<f32, 4>(x, y, x, y); let old = v[1]; set_elem(&v, 1); return old != v[1];",
    ),
    (
        "store reachable only by continue, then breaks back",
        "var v = x; let old = v; cont_set(&v, c, d); return old != v;",
    ),
    (
        "the same, one call deeper",
        "var v = x; let old = v; cont_set_on(&v, c, d); return old != v;",
    ),
];

    #[test]
    fn qa_lint_wgsl_self_compare_callee_summary_fires() {
        check(&SUMMARY_SELF, true);
    }

    negative_control!(
    qa_lint_wgsl_self_compare_callee_summary_fires,
    "each near miss's callee runs its store and returns on some path, so the rule must not fire",
    expected = "did not fire",
    check(&SUMMARY_STORED, true)
);

    #[test]
    fn qa_lint_wgsl_self_compare_callee_summary_near_misses_are_quiet() {
        check(&SUMMARY_STORED, false);
    }

    negative_control!(
        qa_lint_wgsl_self_compare_callee_summary_near_misses_are_quiet,
        "no path through each self-comparison's callee stores and returns, so the rule must fire",
        expected = "fired on",
        check(&SUMMARY_SELF, false)
    );

    /// WGSL forms the lint can never meet, because the parser refuses them: recursion, direct or mutual (the callee-first
    /// order of naga's function arena, on which the summaries rest), and pointers held in an array or a struct.
    const REFUSED: [(&str, &str); 4] = [
    ("direct recursion", "fn r(p: ptr<function, f32>) { r(p); }\n@fragment fn main() {}\n"),
    ("mutual recursion", "fn a(p: ptr<function, f32>) { b(p); }\nfn b(p: ptr<function, f32>) { a(p); }\n@fragment fn main() {}\n"),
    ("array of pointers", "fn h(p: ptr<function, f32>) { var arr: array<ptr<function, f32>, 2>; }\n@fragment fn main() {}\n"),
    ("struct holding a pointer", "struct S { p: ptr<function, f32> }\n@fragment fn main() {}\n"),
];

    /// A source each `REFUSED` case is one step from, which parses.
    const ACCEPTED: [(&str, &str); 4] = [
    ("a call chain", "fn r2(p: ptr<function, f32>) { *p = 1.0; }\nfn r(p: ptr<function, f32>) { r2(p); }\n@fragment fn main() {}\n"),
    ("a chain of two", "fn b(p: ptr<function, f32>) { *p = 1.0; }\nfn a(p: ptr<function, f32>) { b(p); }\n@fragment fn main() {}\n"),
    ("array of floats", "fn h(p: ptr<function, f32>) { var arr: array<f32, 2>; }\n@fragment fn main() {}\n"),
    ("struct holding a float", "struct S { p: f32 }\n@fragment fn main() {}\n"),
];

    /// Panics, naming each case whose refusal by the lint's parser is not `refused`.
    fn check_refused(cases: &[(&str, &str)], refused: bool) {
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(_, src)| check_fragment(src).is_err() != refused)
            .map(|(name, _)| *name)
            .collect();
        assert!(
            wrong.is_empty(),
            "refusal is not {refused} on {} case(s): {wrong:?}",
            wrong.len()
        );
    }

    #[test]
    fn qa_lint_wgsl_refuses_recursion_and_stored_pointers() {
        check_refused(&REFUSED, true);
    }

    negative_control!(
        qa_lint_wgsl_refuses_recursion_and_stored_pointers,
        "each accepted source is valid WGSL, so it must not be refused",
        expected = "refusal is not true",
        check_refused(&ACCEPTED, true)
    );

    #[test]
    fn qa_lint_wgsl_accepts_the_near_misses_of_refused_forms() {
        check_refused(&ACCEPTED, false);
    }

    negative_control!(
        qa_lint_wgsl_accepts_the_near_misses_of_refused_forms,
        "each refused source is invalid WGSL, so it must be refused",
        expected = "refusal is not false",
        check_refused(&REFUSED, false)
    );
}
