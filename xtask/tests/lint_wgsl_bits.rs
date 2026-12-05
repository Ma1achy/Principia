//! The float rules over a NaN's bit pattern and over 16- and 64-bit integers (REQ-RENDER-083; R-351, R-352): a
//! comparison against "an inf or NaN constant (a constant expression that evaluates to one included)" or against a
//! finite-max stand-in "as a `bitcast<f32>` of its bit pattern or as another constant expression that evaluates to it"
//! fails the lint. A NaN a `bitcast` made has bits as known as any other value's: its sign and payload, for f32, for
//! f16 (through `u16` and `i16`, under `enable wgpu_int16`) and for f64 (through `u64`). Each near miss evaluates to a
//! finite value other than a stand-in and stays quiet. Each test has a registered negative control (R-176).

use validation::negative_control;
use xtask::lint_wgsl::{check_fragment, Rule};

const FLOAT_RULES: [Rule; 4] = [
    Rule::IsInfNan,
    Rule::InfNanConstant,
    Rule::SelfCompare,
    Rule::FiniteMax,
];

/// The f16 header: f16 and 16-bit integers enabled.
const H: &str = "enable f16;\nenable wgpu_int16;\n";

/// `body` as a module, behind the f16 header.
fn module(body: &str) -> String {
    format!("{H}{body}")
}

/// Panics, naming every case in `cases` on which `rule` did not fire.
fn all_fire(cases: &[(&str, String)], rule: Rule) {
    let missed: Vec<&str> = cases
        .iter()
        .filter(|(name, src)| {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            !found.iter().any(|f| f.rule == rule)
        })
        .map(|(name, _)| *name)
        .collect();
    assert!(missed.is_empty(), "rule {rule} did not fire on: {missed:?}");
}

/// Panics, naming every case in `cases` with a float-rule finding.
fn all_quiet(cases: &[(&str, String)]) {
    let loud: Vec<&str> = cases
        .iter()
        .filter(|(name, src)| {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            found.iter().any(|f| FLOAT_RULES.contains(&f.rule))
        })
        .map(|(name, _)| *name)
        .collect();
    assert!(
        loud.is_empty(),
        "float rule finding(s) on near miss(es): {loud:?}"
    );
}

/// Comparisons against a NaN or inf built from a NaN's bits, or a 16- or 64-bit integer's.
fn inf_nan() -> Vec<(&'static str, String)> {
    vec![
        (
            "a negative NaN's bits shifted right are NaN (its sign kept)",
            module("fn g(d: f32) -> bool { return d != bitcast<f32>(bitcast<u32>(bitcast<f32>(0xffc00000u)) >> 1u); }"),
        ),
        (
            "a NaN's bits through a let, masked to its exponent, are inf",
            module("fn g(d: f32) -> bool { let n = bitcast<f32>(0x7fc00000u); return d != bitcast<f32>(bitcast<u32>(n) & 0x7f800000u); }"),
        ),
        (
            "a vector's NaN lane masked to its exponent is inf",
            module("fn g(d: f32) -> bool { return d != bitcast<vec2<f32>>(bitcast<vec2<u32>>(vec2<f32>(1.0, bitcast<f32>(0xffc00000u))) & vec2<u32>(0x7f800000u)).y; }"),
        ),
        (
            "an f16 NaN's bits through u16, masked to its exponent, are inf",
            module("fn g(d: f16) -> bool { return d != bitcast<f16>(bitcast<u16>(bitcast<f16>(u16(0xfe01u))) & u16(0x7c00u)); }"),
        ),
        (
            "an f16 NaN through i16 and back is NaN",
            module("fn g(d: f16) -> bool { return d != bitcast<f16>(bitcast<i16>(bitcast<f16>(u16(0x7e00u)))); }"),
        ),
        (
            "an f16 inf from a u16",
            module("fn g(d: f16) -> bool { return d != bitcast<f16>(u16(0x7c00u)); }"),
        ),
        (
            "an f64 inf from a u64",
            module("fn g(d: f64) -> bool { return d != bitcast<f64>(0x7ff0000000000000lu); }"),
        ),
        (
            "an f64 NaN's bits masked to its exponent are inf",
            module("fn g(d: f64) -> bool { return d < bitcast<f64>(bitcast<u64>(bitcast<f64>(0xfff8000000000001lu)) & 0x7ff0000000000000lu); }"),
        ),
    ]
}

/// Comparisons against a finite-max stand-in built from a NaN's bits.
fn finite_max() -> Vec<(&'static str, String)> {
    vec![
        (
            "a signalling NaN's payload less 2 is f32 max",
            module("fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7f800001u)) - 2u); }"),
        ),
        (
            "an f16 NaN's bits less 0x0201 are 65504",
            module("fn g(d: f16) -> bool { return d < bitcast<f16>(bitcast<u16>(bitcast<f16>(u16(0x7e00u))) - u16(0x0201u)); }"),
        ),
        (
            "an f64 NaN's bits less 0x3808000020000000 are f32 max, in f64",
            module("fn g(d: f64) -> bool { return d < bitcast<f64>(bitcast<u64>(bitcast<f64>(0x7ff8000000000000lu)) - 0x3808000020000000lu); }"),
        ),
    ]
}

/// The near misses: each one bit or one step from a case above, finite and no stand-in.
fn near_misses() -> Vec<(&'static str, String)> {
    vec![
        (
            "a positive NaN's bits shifted right are 1.75",
            module("fn g(d: f32) -> bool { return d != bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u)) >> 1u); }"),
        ),
        (
            "a vector's finite lane masked to its exponent is 1.0",
            module("fn g(d: f32) -> bool { return d != bitcast<vec2<f32>>(bitcast<vec2<u32>>(vec2<f32>(1.0, bitcast<f32>(0xffc00000u))) & vec2<u32>(0x7f800000u)).x; }"),
        ),
        (
            "a signalling NaN's payload less 3 is just below f32 max",
            module("fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7f800001u)) - 3u); }"),
        ),
        (
            "an f16 NaN's bits less 0x0202 are 65472",
            module("fn g(d: f16) -> bool { return d < bitcast<f16>(bitcast<u16>(bitcast<f16>(u16(0x7e00u))) - u16(0x0202u)); }"),
        ),
        (
            "an f16 NaN's bits masked to its exponent's low bits are 1.0",
            module("fn g(d: f16) -> bool { return d != bitcast<f16>(bitcast<u16>(bitcast<f16>(u16(0xfe01u))) & u16(0x3c00u)); }"),
        ),
        (
            "f64 max, which is no stand-in",
            module("fn g(d: f64) -> bool { return d < bitcast<f64>(0x7feffffffffffffflu); }"),
        ),
        (
            "an f64 NaN's bits less 0x3808000020000001 are just below f32 max, in f64",
            module("fn g(d: f64) -> bool { return d < bitcast<f64>(bitcast<u64>(bitcast<f64>(0x7ff8000000000000lu)) - 0x3808000020000001lu); }"),
        ),
    ]
}

#[test]
fn lint_wgsl_bits_inf_nan_fires() {
    all_fire(&inf_nan(), Rule::InfNanConstant);
}

negative_control!(
    lint_wgsl_bits_inf_nan_fires,
    "the near misses evaluate to no inf or NaN, so the rule must not fire",
    expected = "did not fire",
    all_fire(&near_misses(), Rule::InfNanConstant)
);

#[test]
fn lint_wgsl_bits_finite_max_fires() {
    all_fire(&finite_max(), Rule::FiniteMax);
}

negative_control!(
    lint_wgsl_bits_finite_max_fires,
    "the near misses evaluate to no stand-in, so the rule must not fire",
    expected = "did not fire",
    all_fire(&near_misses(), Rule::FiniteMax)
);

#[test]
fn lint_wgsl_bits_near_misses_are_quiet() {
    all_quiet(&near_misses());
}

negative_control!(
    lint_wgsl_bits_near_misses_are_quiet,
    "the inf and NaN cases have findings, so the quiet check must fail",
    expected = "near miss",
    all_quiet(&inf_nan())
);

mod constant_eval {
    //! QA tests for TASK-M0-50, round 2, written from REQ-RENDER-083: a comparison against "an inf or NaN constant (a
    //! constant expression that evaluates to one included)" and against a finite-max stand-in "as a `bitcast<f32>` of its
    //! bit pattern or as another constant expression that evaluates to it" must fail the lint (R-351, R-352, R-353).
    //!
    //! WGSL evaluates a constant expression in its operands' type: f32 arithmetic rounds to f32 (so the largest f32 plus
    //! one is the largest f32, and twice it overflows to inf), and f16 arithmetic rounds to f16, ties to even (65504 + 8
    //! rounds back to 65504; 65504 + 16, the midpoint to 2^16, overflows to inf). The cases below are worked out from
    //! that, independently of the lint, and cover WGSL's constant built-ins (`ldexp`, `select`, `fma`, `mix`, `step`,
    //! `fract`, `dot`, `length`) and an integer-to-float conversion, as well as arithmetic, components and rounding
    //! built-ins. The near misses, which evaluate to a finite value other than a stand-in, must stay quiet. Each test has a
    //! registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    const FLOAT_RULES: [Rule; 4] = [
        Rule::IsInfNan,
        Rule::InfNanConstant,
        Rule::SelfCompare,
        Rule::FiniteMax,
    ];

    /// Panics, naming every case in `cases` on which `rule` did not fire.
    fn all_fire(cases: &[(&str, &str)], rule: Rule) {
        let mut missed = Vec::new();
        for (name, src) in cases {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            if !found.iter().any(|f| f.rule == rule) {
                missed.push(*name);
            }
        }
        assert!(
            missed.is_empty(),
            "rule {rule} did not fire on {} case(s): {missed:?}",
            missed.len()
        );
    }

    /// Panics, naming every case in `cases` with a float-rule finding.
    fn all_quiet(cases: &[(&str, &str)]) {
        let mut loud = Vec::new();
        for (name, src) in cases {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            if found.iter().any(|f| FLOAT_RULES.contains(&f.rule)) {
                loud.push(*name);
            }
        }
        assert!(
            loud.is_empty(),
            "float rule finding(s) on near miss(es): {loud:?}"
        );
    }

    // ---------------------------------------------------------------------------------------------------------------
    // Arithmetic, components and rounding built-ins over a bitcast.

    const INF_NAN_ARITH: [(&str, &str); 12] = [
    ("f32 max * 2 overflows to inf", "fn g(d: f32) -> bool { return d == bitcast<f32>(0x7f7fffffu) * 2.0; }"),
    ("f32 max + 1e32 overflows to inf in f32", "fn g(d: f32) -> bool { return d == bitcast<f32>(0x7f7fffffu) + 1.0e32; }"),
    ("inf - inf is NaN", "fn g(d: f32) -> bool { return d != bitcast<f32>(0x7f800000u) - bitcast<f32>(0x7f800000u); }"),
    ("0 / 0 is NaN", "fn g(d: f32) -> bool { return d != bitcast<f32>(0u) / bitcast<f32>(0u); }"),
    ("1 / 0 is inf", "fn g(d: f32) -> bool { return d < 1.0 / bitcast<f32>(0u); }"),
    ("max(inf, 1)", "fn g(d: f32) -> bool { return d < max(bitcast<f32>(0x7f800000u), 1.0); }"),
    ("a vector's component by index", "fn g(d: f32) -> bool { return d < vec2<f32>(1.0, bitcast<f32>(0x7f800000u))[1]; }"),
    ("a swizzle", "fn g(d: vec2<f32>) -> vec2<bool> { return d < vec2<f32>(1.0, bitcast<f32>(0x7f800000u)).yx; }"),
    ("a matrix column", "fn g(d: vec2<f32>) -> vec2<bool> { return d < mat2x2<f32>(vec2<f32>(1.0), vec2<f32>(bitcast<f32>(0x7f800000u)))[1]; }"),
    ("an array element", "fn g(d: f32) -> bool { return d < array<f32, 2>(1.0, bitcast<f32>(0x7f800000u))[1]; }"),
    ("f16 65504 + 16 rounds to inf", "enable f16;\nfn g(h: f16) -> bool { return h < f16(bitcast<f32>(0x477fe000u)) + 16.0h; }"),
    ("a vector product overflowing", "fn g(d: vec2<f32>) -> vec2<bool> { return d < vec2<f32>(bitcast<f32>(0x7f7fffffu)) * vec2<f32>(2.0, 2.0); }"),
];

    const FINITE_MAX_ARITH: [(&str, &str); 11] = [
    ("f32 max + 1 rounds to f32 max", "fn g(d: f32) -> bool { return d < bitcast<f32>(0x7f7fffffu) + 1.0; }"),
    ("min(f32 max, inf)", "fn g(d: f32) -> bool { return d < min(bitcast<f32>(0x7f7fffffu), bitcast<f32>(0x7f800000u)); }"),
    ("clamp(inf, 0, 65504)", "fn g(d: f32) -> bool { return d < clamp(bitcast<f32>(0x7f800000u), 0.0, 65504.0); }"),
    ("floor(65504.5)", "fn g(d: f32) -> bool { return d < floor(bitcast<f32>(0x477fe000u) + 0.5); }"),
    ("ceil(65503.5)", "fn g(d: f32) -> bool { return d < ceil(bitcast<f32>(0x477fdf80u)); }"),
    ("round(65503.5) ties to even", "fn g(d: f32) -> bool { return d < round(bitcast<f32>(0x477fe000u) - 0.5); }"),
    ("trunc(-65504.5)", "fn g(d: f32) -> bool { return d < trunc(-bitcast<f32>(0x477fe000u) - 0.5); }"),
    ("sign(inf) * 65504", "fn g(d: f32) -> bool { return d < sign(bitcast<f32>(0x7f800000u)) * 65504.0; }"),
    ("65505 % 65505 + 65504", "fn g(d: f32) -> bool { return d < (bitcast<f32>(0x477fe000u) + 1.0) % 65505.0 + 65504.0; }"),
    ("f16 65504 + 8 rounds to 65504", "enable f16;\nfn g(h: f16) -> bool { return h < f16(bitcast<f32>(0x477fe000u)) + 8.0h; }"),
    ("f16(65519.0) rounds to 65504", "enable f16;\nfn g(h: f16) -> bool { return h < f16(bitcast<f32>(0x477fef00u)); }"),
];

    /// Finite values next to the stand-ins, and components and branches that are not the inf.
    const ARITH_QUIET: [(&str, &str); 9] = [
    ("f32 max's predecessor + 1 stays below f32 max", "fn g(d: f32) -> bool { return d < bitcast<f32>(0x7f7ffffeu) + 1.0; }"),
    ("65504 + 1 is 65505 in f32", "fn g(d: f32) -> bool { return d < bitcast<f32>(0x477fe000u) + 1.0; }"),
    ("65504 - 0.5", "fn g(d: f32) -> bool { return d < bitcast<f32>(0x477fe000u) - 0.5; }"),
    ("f16 65504 - 16 is 65488", "enable f16;\nfn g(h: f16) -> bool { return h < f16(bitcast<f32>(0x477fe000u)) - 16.0h; }"),
    ("round(65502.5) ties to even, 65502", "fn g(d: f32) -> bool { return d < round(bitcast<f32>(0x477fe000u) - 1.5); }"),
    ("the finite component of a vector holding inf", "fn g(d: f32) -> bool { return d < vec2<f32>(1.0, bitcast<f32>(0x7f800000u)).x; }"),
    ("the finite element of an array holding inf", "fn g(d: f32) -> bool { return d < array<f32, 2>(1.0, bitcast<f32>(0x7f800000u))[0]; }"),
    ("f32 max times a runtime value", "fn g(d: f32, e: f32) -> bool { return d < bitcast<f32>(0x7f7fffffu) * e; }"),
    ("(65504 + 1) % 65505 + 65503", "fn g(d: f32) -> bool { return d < (bitcast<f32>(0x477fe000u) + 1.0) % 65505.0 + 65503.0; }"),
];

    #[test]
    fn qa_lint_wgsl_eval_arith_inf_nan_fires() {
        all_fire(&INF_NAN_ARITH, Rule::InfNanConstant);
    }

    negative_control!(
        qa_lint_wgsl_eval_arith_inf_nan_fires,
        "finite constant expressions are no inf/NaN constant",
        expected = "did not fire",
        all_fire(&ARITH_QUIET, Rule::InfNanConstant)
    );

    #[test]
    fn qa_lint_wgsl_eval_arith_finite_max_fires() {
        all_fire(&FINITE_MAX_ARITH, Rule::FiniteMax);
    }

    negative_control!(
        qa_lint_wgsl_eval_arith_finite_max_fires,
        "neighbours of the stand-ins are no finite-max comparison",
        expected = "did not fire",
        all_fire(&ARITH_QUIET, Rule::FiniteMax)
    );

    #[test]
    fn qa_lint_wgsl_eval_arith_near_misses_are_quiet() {
        all_quiet(&ARITH_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_eval_arith_near_misses_are_quiet,
        "constant expressions evaluating to inf, NaN or a stand-in are float-rule findings",
        expected = "float rule finding(s)",
        all_quiet(&FINITE_MAX_ARITH)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // WGSL's other constant built-ins, and an integer-to-float conversion naga leaves unfolded.

    const INF_NAN_BUILTINS: [(&str, &str); 3] = [
    ("ldexp(1.0, 128), literals only", "fn g(d: f32) -> bool { return d < ldexp(1.0, 128); }"),
    ("dot of an inf vector", "fn g(d: f32) -> bool { return d < dot(vec2<f32>(bitcast<f32>(0x7f800000u)), vec2<f32>(1.0)); }"),
    ("length of an inf vector", "fn g(d: f32) -> bool { return d < length(vec2<f32>(bitcast<f32>(0x7f800000u))); }"),
];

    const FINITE_MAX_BUILTINS: [(&str, &str); 8] = [
        (
            "ldexp(2047.0, 5), literals only",
            "fn g(d: f32) -> bool { return d < ldexp(2047.0, 5); }",
        ),
        (
            "ldexp over a bitcast",
            "fn g(d: f32) -> bool { return d < ldexp(bitcast<f32>(0x44ffe000u), 5); }",
        ),
        (
            "select(1.0, 65504 by bits, true)",
            "fn g(d: f32) -> bool { return d < select(1.0, bitcast<f32>(0x477fe000u), true); }",
        ),
        (
            "fma(32752 by bits, 2, 0)",
            "fn g(d: f32) -> bool { return d < fma(bitcast<f32>(0x46ffe000u), 2.0, 0.0); }",
        ),
        (
            "mix(0, 65504 by bits, 1)",
            "fn g(d: f32) -> bool { return d < mix(0.0, bitcast<f32>(0x477fe000u), 1.0); }",
        ),
        (
            "step(0, 1 by bits) * 65504",
            "fn g(d: f32) -> bool { return d < step(0.0, bitcast<f32>(0x3f800000u)) * 65504.0; }",
        ),
        (
            "fract(1 by bits) + 65504",
            "fn g(d: f32) -> bool { return d < fract(bitcast<f32>(0x3f800000u)) + 65504.0; }",
        ),
        (
            "f32(bitcast<u32>(65504i))",
            "fn g(d: f32) -> bool { return d < f32(bitcast<u32>(65504i)); }",
        ),
    ];

    /// The same built-ins evaluating to finite values other than a stand-in.
    const BUILTINS_QUIET: [(&str, &str); 7] = [
    ("ldexp(2047.0, 4) is 32752", "fn g(d: f32) -> bool { return d < ldexp(2047.0, 4); }"),
    ("ldexp(1.0, 127) is 2^127", "fn g(d: f32) -> bool { return d < ldexp(1.0, 127); }"),
    ("select(1.0, 65504 by bits, false)", "fn g(d: f32) -> bool { return d < select(1.0, bitcast<f32>(0x477fe000u), false); }"),
    ("fma(32752 by bits, 2, 1) is 65505", "fn g(d: f32) -> bool { return d < fma(bitcast<f32>(0x46ffe000u), 2.0, 1.0); }"),
    ("mix(0, 65504 by bits, 0.5)", "fn g(d: f32) -> bool { return d < mix(0.0, bitcast<f32>(0x477fe000u), 0.5); }"),
    ("dot of a finite vector", "fn g(d: f32) -> bool { return d < dot(vec2<f32>(bitcast<f32>(0x3f800000u)), vec2<f32>(1.0)); }"),
    ("f32(bitcast<u32>(65503i))", "fn g(d: f32) -> bool { return d < f32(bitcast<u32>(65503i)); }"),
];

    #[test]
    fn qa_lint_wgsl_eval_builtins_inf_nan_fires() {
        all_fire(&INF_NAN_BUILTINS, Rule::InfNanConstant);
    }

    negative_control!(
        qa_lint_wgsl_eval_builtins_inf_nan_fires,
        "built-ins evaluating to finite values are no inf/NaN constant",
        expected = "did not fire",
        all_fire(&BUILTINS_QUIET, Rule::InfNanConstant)
    );

    #[test]
    fn qa_lint_wgsl_eval_builtins_finite_max_fires() {
        all_fire(&FINITE_MAX_BUILTINS, Rule::FiniteMax);
    }

    negative_control!(
        qa_lint_wgsl_eval_builtins_finite_max_fires,
        "built-ins evaluating to other finite values are no finite-max comparison",
        expected = "did not fire",
        all_fire(&BUILTINS_QUIET, Rule::FiniteMax)
    );

    #[test]
    fn qa_lint_wgsl_eval_builtins_near_misses_are_quiet() {
        all_quiet(&BUILTINS_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_eval_builtins_near_misses_are_quiet,
        "comparisons against a constant stand-in are float-rule findings",
        expected = "float rule finding(s)",
        all_quiet(&[("65504.0", "fn g(d: f32) -> bool { return d < 65504.0; }")])
    );
}

mod nan_bits {
    //! QA tests for TASK-M0-50, round 3, written from REQ-RENDER-083: a comparison against "an inf or NaN constant (a
    //! constant expression that evaluates to one included)" and against a finite-max stand-in "as a `bitcast<f32>` of its
    //! bit pattern or as another constant expression that evaluates to it" must fail the lint (R-351, R-352, R-353).
    //!
    //! A NaN's bits are as constant as any other float's: `bitcast<u32>` of `bitcast<f32>(0x7fc00000u)` is `0x7fc00000u`
    //! exactly, and so a `bitcast<f32>` back is that NaN, its high bits masked with `0x7f800000u` are inf, and
    //! `0x7fc00000u - 0x00400001u` is `0x7f7fffffu`, f32's largest finite value. Each value below is worked out from the
    //! bit patterns by hand, independently of the lint. The near misses evaluate to finite values other than a stand-in
    //! and must stay quiet. Each test has a registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    const FLOAT_RULES: [Rule; 4] = [
        Rule::IsInfNan,
        Rule::InfNanConstant,
        Rule::SelfCompare,
        Rule::FiniteMax,
    ];

    /// Panics, naming every case in `cases` on which `rule` did not fire.
    fn all_fire(cases: &[(&str, &str)], rule: Rule) {
        let mut missed = Vec::new();
        for (name, src) in cases {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            if !found.iter().any(|f| f.rule == rule) {
                missed.push(*name);
            }
        }
        assert!(
            missed.is_empty(),
            "rule {rule} did not fire on {} case(s): {missed:?}",
            missed.len()
        );
    }

    /// Panics, naming every case in `cases` with a float-rule finding.
    fn all_quiet(cases: &[(&str, &str)]) {
        let mut loud = Vec::new();
        for (name, src) in cases {
            let found = check_fragment(src)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{src}"));
            if found.iter().any(|f| FLOAT_RULES.contains(&f.rule)) {
                loud.push(*name);
            }
        }
        assert!(
            loud.is_empty(),
            "float rule finding(s) on near miss(es): {loud:?}"
        );
    }

    /// Constant expressions over a NaN's bits that evaluate to NaN or inf.
    const NAN_BITS_INF_NAN: [(&str, &str); 4] = [
    (
        "a quiet NaN through u32 and back is NaN",
        "fn g(d: f32) -> bool { return d != bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u))); }",
    ),
    (
        "a negative NaN with a payload through i32 and back is NaN",
        "fn g(d: f32) -> bool { return d != bitcast<f32>(bitcast<i32>(bitcast<f32>(0xffc00001u))); }",
    ),
    (
        "a NaN's bits masked to the exponent are inf",
        "fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u)) & 0x7f800000u); }",
    ),
    (
        "a vector lane holding a NaN through u32 and back",
        "fn g(d: vec2<f32>) -> vec2<bool> { return d != bitcast<vec2<f32>>(bitcast<vec2<u32>>(vec2<f32>(bitcast<f32>(0x7fc00000u), 1.0))); }",
    ),
];

    /// A constant expression over a NaN's bits that evaluates to f32's largest finite value.
    const NAN_BITS_FINITE_MAX: [(&str, &str); 1] = [(
    "a NaN's bits less 0x00400001 are f32 max",
    "fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u)) - 0x00400001u); }",
)];

    /// Constant expressions over a NaN's bits, or a float's round trip through its bits, that evaluate to a finite value
    /// other than a stand-in.
    const NAN_BITS_QUIET: [(&str, &str); 4] = [
    (
        "a NaN's bits masked with 1.0's are 1.0",
        "fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u)) & 0x3f800000u); }",
    ),
    (
        "a NaN's bits less 0x00400002 are just below f32 max",
        "fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x7fc00000u)) - 0x00400002u); }",
    ),
    (
        "1.0 through u32 and back",
        "fn g(d: f32) -> bool { return d < bitcast<f32>(bitcast<u32>(bitcast<f32>(0x3f800000u))); }",
    ),
    (
        "the finite lane of a vector holding a NaN, through u32 and back",
        "fn g(d: f32) -> bool { return d < bitcast<vec2<f32>>(bitcast<vec2<u32>>(vec2<f32>(bitcast<f32>(0x7fc00000u), 1.0))).y; }",
    ),
];

    #[test]
    fn qa_lint_wgsl_nan_bits_inf_nan_fires() {
        all_fire(&NAN_BITS_INF_NAN, Rule::InfNanConstant);
    }

    negative_control!(
    qa_lint_wgsl_nan_bits_inf_nan_fires,
    "constant expressions over a NaN's bits evaluating to finite values are no inf/NaN constant",
    expected = "did not fire",
    all_fire(&NAN_BITS_QUIET, Rule::InfNanConstant)
);

    #[test]
    fn qa_lint_wgsl_nan_bits_finite_max_fires() {
        all_fire(&NAN_BITS_FINITE_MAX, Rule::FiniteMax);
    }

    negative_control!(
    qa_lint_wgsl_nan_bits_finite_max_fires,
    "constant expressions over a NaN's bits evaluating to other finite values are no finite-max comparison",
    expected = "did not fire",
    all_fire(&NAN_BITS_QUIET, Rule::FiniteMax)
);

    #[test]
    fn qa_lint_wgsl_nan_bits_near_misses_are_quiet() {
        all_quiet(&NAN_BITS_QUIET);
    }

    negative_control!(
        qa_lint_wgsl_nan_bits_near_misses_are_quiet,
        "a comparison against a NaN by its bits is a float-rule finding",
        expected = "float rule finding(s)",
        all_quiet(&[(
            "a NaN by its bits",
            "fn g(d: f32) -> bool { return d != bitcast<f32>(0x7fc00000u); }"
        )])
    );
}

mod wide {
    //! QA tests for TASK-M0-50, round 4, written from REQ-RENDER-083: a comparison against "an inf or NaN constant (a
    //! constant expression that evaluates to one included)" and against a finite-max stand-in "as a `bitcast` of its bit
    //! pattern or as another constant expression that evaluates to it" must fail the lint (R-351, R-352, R-353), in any
    //! fragment-stage WGSL file, f16 and 16- and 64-bit integers included.
    //!
    //! Each value below is worked out by hand from the bit patterns, independently of the lint: integer arithmetic wraps at
    //! the operands' width, a signed right shift copies the sign bit, a conversion between integer widths sign- or
    //! zero-extends by the source's signedness and then truncates, a signed `max` or `<` orders by sign. The leaves are
    //! `bitcast`s, which naga does not fold, so the lint's own evaluator computes each value. Each firing case has a near
    //! miss one step away (the other signedness, one bit off) that evaluates to a finite value other than a stand-in and
    //! must stay quiet. Each test has a registered negative control (R-176).

    use validation::negative_control;
    use xtask::lint_wgsl::{check_fragment, Rule};

    const FLOAT_RULES: [Rule; 4] = [
        Rule::IsInfNan,
        Rule::InfNanConstant,
        Rule::SelfCompare,
        Rule::FiniteMax,
    ];

    /// `cmp` (a comparison of `d` against an operand) in a fragment-stage function of `d: ty`, behind the f16 and 16-bit
    /// integer enables.
    fn src(ty: &str, cmp: &str) -> String {
        format!("enable f16;\nenable wgpu_int16;\nfn g(d: {ty}) -> bool {{ return {cmp}; }}\n")
    }

    /// Panics, naming every case in `cases` on which `rule` did not fire.
    fn all_fire(cases: &[(&str, String)], rule: Rule) {
        let mut missed = Vec::new();
        for (name, s) in cases {
            let found = check_fragment(s)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{s}"));
            if !found.iter().any(|f| f.rule == rule) {
                missed.push(*name);
            }
        }
        assert!(
            missed.is_empty(),
            "rule {rule} did not fire on {} case(s): {missed:?}",
            missed.len()
        );
    }

    /// Panics, naming every case in `cases` with a float-rule finding.
    fn all_quiet(cases: &[(&str, String)]) {
        let mut loud = Vec::new();
        for (name, s) in cases {
            let found = check_fragment(s)
                .unwrap_or_else(|e| panic!("case `{name}` does not parse/validate: {e}\n{s}"));
            if found.iter().any(|f| FLOAT_RULES.contains(&f.rule)) {
                loud.push(*name);
            }
        }
        assert!(
            loud.is_empty(),
            "float rule finding(s) on near miss(es): {loud:?}"
        );
    }

    /// Comparisons against inf or NaN computed in 16- and 64-bit integers.
    fn inf_nan() -> Vec<(&'static str, String)> {
        vec![
        // 0xffff + 0x7c01 wraps at 16 bits to 0x7c00, f16 inf.
        ("u16 add wraps to f16 inf", src("f16", "d != bitcast<f16>(bitcast<u16>(u16(0xffffu)) + u16(0x7c01u))")),
        // 0xf800 as i16 is negative; >> 1 copies the sign: 0xfc00, f16 -inf.
        ("i16 arithmetic shift to f16 -inf", src("f16", "d != bitcast<f16>(bitcast<i16>(u16(0xf800u)) >> 1u)")),
        // 0x9f00 << 2 = 0x27c00, truncated to 16 bits: 0x7c00, f16 inf.
        ("u16 shift left truncates to f16 inf", src("f16", "d != bitcast<f16>(bitcast<u16>(u16(0x9f00u)) << 2u)")),
        // 0x8400 as i16 is -31744; abs is 31744 = 0x7c00, f16 inf.
        ("i16 abs to f16 inf", src("f16", "d != bitcast<f16>(abs(bitcast<i16>(u16(0x8400u))))")),
        // u16 division by zero gives the dividend: 0x7c00, f16 inf.
        ("u16 divide by zero to f16 inf", src("f16", "d != bitcast<f16>(bitcast<u16>(u16(0x7c00u)) / bitcast<u16>(u16(0u)))")),
        // 0x8000 > 1 unsigned: true, so the select is inf.
        ("u16 unsigned compare selects inf", src("f32", "d != select(1.0f, bitcast<f32>(0x7f800000u), bitcast<u16>(u16(0x8000u)) > u16(1u))")),
        // 0xfff0000000000000 >> 1 unsigned: 0x7ff8000000000000, an f64 NaN.
        ("u64 shift to f64 NaN", src("f64", "d != bitcast<f64>(bitcast<u64>(0xfff0000000000000lu) >> 1u)")),
        // 0xffe0000000000000 as i64 is negative; >> 1 copies the sign: 0xfff0000000000000, f64 -inf.
        ("i64 arithmetic shift to f64 -inf", src("f64", "d != bitcast<f64>(bitcast<i64>(0xffe0000000000000lu) >> 1u)")),
        // Signed max of -inf's bits (negative) and inf's bits (positive) is inf's.
        ("i64 signed max to f64 inf", src("f64", "d != bitcast<f64>(max(bitcast<i64>(0xfff0000000000000lu), bitcast<i64>(0x7ff0000000000000lu)))")),
        // u32 of a u64 keeps the low 32 bits: 0x7f800000, f32 inf.
        ("u64 to u32 truncates to f32 inf", src("f32", "d != bitcast<f32>(u32(bitcast<u64>(0x123456787f800000lu)))")),
        // i32 of an i16 sign-extends: 0xffffff80; & 0x7fffffff is 0x7fffff80, an f32 NaN.
        ("i16 to i32 sign-extends to f32 NaN", src("f32", "d != bitcast<f32>(i32(bitcast<i16>(u16(0xff80u))) & 0x7fffffffi)")),
        // Bits 32..63 of 0x7f80000000000000 are 0x7f800000, f32 inf.
        ("u64 extractBits to f32 inf", src("f32", "d != bitcast<f32>(u32(extractBits(bitcast<u64>(0x7f80000000000000lu), 32u, 32u)))")),
    ]
    }

    /// Comparisons against a finite-max stand-in computed in 16- and 64-bit integers.
    fn finite_max() -> Vec<(&'static str, String)> {
        vec![
            // 0x7c00 - 1 = 0x7bff, f16 65504.
            (
                "u16 inf bits less one are f16 max",
                src(
                    "f16",
                    "d < bitcast<f16>(bitcast<u16>(u16(0x7c00u)) - u16(1u))",
                ),
            ),
            // 0x47f0000000000000 - 0x20000000 = 0x47efffffe0000000, f32 max in f64.
            (
                "u64 subtract to f32 max in f64",
                src(
                    "f64",
                    "d < bitcast<f64>(bitcast<u64>(0x47f0000000000000lu) - 0x20000000lu)",
                ),
            ),
            // 0xfbff as i16 is negative: i32 sign-extends to 0xfffffbff; & 0xffff is 0xfbff, f16 -65504, converted to f32.
            (
                "i16 to i32 to f16 -max",
                src(
                    "f32",
                    "d > f32(bitcast<f16>(u16(u32(i32(bitcast<i16>(u16(0xfbffu)))) & 0xffffu)))",
                ),
            ),
        ]
    }

    /// Near misses, each one step from a case above: finite, and no stand-in.
    fn near_misses() -> Vec<(&'static str, String)> {
        vec![
        // 0xffff + 0x3c01 wraps to 0x3c00, f16 1.0.
        ("u16 add wraps to f16 1.0", src("f16", "d != bitcast<f16>(bitcast<u16>(u16(0xffffu)) + u16(0x3c01u))")),
        // 0xf000 as i16 >> 1: 0xf800, f16 -32768.
        ("i16 arithmetic shift to f16 -32768", src("f16", "d != bitcast<f16>(bitcast<i16>(u16(0xf000u)) >> 1u)")),
        // 0xc400 as i16 is -15360; abs is 15360 = 0x3c00, f16 1.0.
        ("i16 abs to f16 1.0", src("f16", "d != bitcast<f16>(abs(bitcast<i16>(u16(0xc400u))))")),
        // 0x8000 > 1 signed: false, so the select is 1.0.
        ("i16 signed compare selects 1.0", src("f32", "d != select(1.0f, bitcast<f32>(0x7f800000u), bitcast<i16>(u16(0x8000u)) > i16(1))")),
        // 0xfff0000000000000 >> 2 unsigned: 0x3ffc000000000000, f64 1.75.
        ("u64 shift to f64 1.75", src("f64", "d != bitcast<f64>(bitcast<u64>(0xfff0000000000000lu) >> 2u)")),
        // 0xffc0000000000000 as i64 >> 1: 0xffe0000000000000, -f64::MAX, no stand-in.
        ("i64 arithmetic shift to -f64 max", src("f64", "d != bitcast<f64>(bitcast<i64>(0xffc0000000000000lu) >> 1u)")),
        // Signed max of -inf's bits and 1.0's bits is 1.0's (unsigned, it would be -inf's).
        ("i64 signed max to f64 1.0", src("f64", "d != bitcast<f64>(max(bitcast<i64>(0xfff0000000000000lu), bitcast<i64>(0x3ff0000000000000lu)))")),
        // u32 of a u64 keeps the low 32 bits: 0x3f800000, f32 1.0.
        ("u64 to u32 truncates to f32 1.0", src("f32", "d != bitcast<f32>(u32(bitcast<u64>(0x7f8000003f800000lu)))")),
        // u32 of a u16 zero-extends: 0x0000ff80, an f32 subnormal (as i16, it would sign-extend to a NaN).
        ("u16 to u32 zero-extends to a subnormal", src("f32", "d != bitcast<f32>(u32(bitcast<u16>(u16(0xff80u))) & 0x7fffffffu)")),
        // Bits 31..62 of 0x7f80000000000000 are 0xff000000, f32 -2^127.
        ("u64 extractBits to f32 -2^127", src("f32", "d != bitcast<f32>(u32(extractBits(bitcast<u64>(0x7f80000000000000lu), 31u, 32u)))")),
        // 0x7c00 - 2 = 0x7bfe, f16 65472.
        ("u16 inf bits less two are f16 65472", src("f16", "d < bitcast<f16>(bitcast<u16>(u16(0x7c00u)) - u16(2u))")),
        // 0x47f0000000000000 - 0x20000001 is one ulp below f32 max in f64.
        ("u64 subtract to just below f32 max in f64", src("f64", "d < bitcast<f64>(bitcast<u64>(0x47f0000000000000lu) - 0x20000001lu)")),
        // 0xfbfe as i16, through i32 and masked: 0xfbfe, f16 -65472.
        ("i16 to i32 to f16 -65472", src("f32", "d > f32(bitcast<f16>(u16(u32(i32(bitcast<i16>(u16(0xfbfeu)))) & 0xffffu)))")),
    ]
    }

    #[test]
    fn qa_lint_wgsl_wide_inf_nan_fires() {
        all_fire(&inf_nan(), Rule::InfNanConstant);
    }

    negative_control!(
        qa_lint_wgsl_wide_inf_nan_fires,
        "the near misses evaluate to no inf or NaN, so the rule must not fire",
        expected = "did not fire",
        all_fire(&near_misses(), Rule::InfNanConstant)
    );

    #[test]
    fn qa_lint_wgsl_wide_finite_max_fires() {
        all_fire(&finite_max(), Rule::FiniteMax);
    }

    negative_control!(
        qa_lint_wgsl_wide_finite_max_fires,
        "the near misses evaluate to no stand-in, so the rule must not fire",
        expected = "did not fire",
        all_fire(&near_misses(), Rule::FiniteMax)
    );

    #[test]
    fn qa_lint_wgsl_wide_near_misses_are_quiet() {
        all_quiet(&near_misses());
    }

    negative_control!(
        qa_lint_wgsl_wide_near_misses_are_quiet,
        "the inf and NaN cases have findings, so the quiet check must fail",
        expected = "near miss",
        all_quiet(&inf_nan())
    );
}
