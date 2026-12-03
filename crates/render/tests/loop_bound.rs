//! Loops are bounded by a check on the parsed module, and what is refused is refused at its line. Pass criteria,
//! written before the first run:
//!
//! 1. Every loop in `BOUNDED` (a `for`, a `while`, a `loop` with its exit first and its step in `continuing`, a
//!    do-while with `break if`, nested loops, a module `const` bound, a bound of exactly 1024, a loop in a helper the
//!    node calls) passes `check_source`.
//! 2. Every source in `UNBOUNDED` (a counter whose start is hidden behind a branch, and one whose step sits under a branch in `continuing`, among them) is refused with the message `loop not bounded`, against the code, at the 1-based line
//!    of its loop in the author's own source (the number beside it).
//! 3. A refused stain does not assemble: `assemble` returns the same refusal, so no path to the GPU skips it.
//! 4. With the same loop line twice in a source, the one that is unbounded is the one named, not the first line
//!    that reads the same.
//!
//! Each check has a control arm: the check removed lets an unbounded loop through; a check that refuses every loop
//! fails the bounded ones.

use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
use render::custom::{check_source, Origin};
use render::registry::ZERO;
use validation::negative_control;

/// A colour node whose body is `body`, with the loop on line `3 + the lines before it in body`.
fn colour(helpers: &str, body: &str) -> String {
    format!("{helpers}fn colour(ctx: Ctx) -> vec3<f32> {{\n    var s = 0.0;\n{body}\n    return vec3<f32>(s);\n}}\n")
}

/// Sources that must pass.
fn bounded() -> Vec<(&'static str, String)> {
    vec![
        (
            "for",
            colour("", "    for (var i = 0u; i < 8u; i++) { s += 1.0; }"),
        ),
        (
            "while counting down",
            colour(
                "",
                "    var j = 3;\n    while (j > 0) { s += 1.0; j -= 1; }",
            ),
        ),
        (
            "loop, exit first, step in continuing",
            colour(
                "",
                "    var k = 0u;\n    loop {\n        if k >= 4u { break; }\n        s += 1.0;\n        continuing { k += 1u; }\n    }",
            ),
        ),
        (
            "do-while with break if",
            colour(
                "",
                "    var k = 0u;\n    loop {\n        s += 1.0;\n        continuing { k += 1u; break if k >= 4u; }\n    }",
            ),
        ),
        (
            "do-while counting down from a start past the first step",
            colour(
                "",
                "    var k = 9u;\n    loop {\n        s += 1.0;\n        continuing { k -= 1u; break if k <= 5u; }\n    }",
            ),
        ),
        (
            "nested, 16 by 16",
            colour(
                "",
                "    for (var i = 0u; i < 16u; i++) {\n        for (var j = 0u; j < 16u; j++) { s += 1.0; }\n    }",
            ),
        ),
        (
            "bound a module constant",
            colour(
                "const N: u32 = 16u;\n",
                "    for (var i = 0u; i < N; i++) { s += 1.0; }",
            ),
        ),
        (
            "bound exactly the most",
            colour("", "    for (var i = 0u; i < 1024u; i++) { s += 1.0; }"),
        ),
        (
            "counts down to zero",
            colour("", "    for (var i = 3u; i > 0u; i--) { s += 1.0; }"),
        ),
        (
            "less-or-equal, step 2",
            colour("", "    for (var i = 1u; i <= 9u; i += 2u) { s += 1.0; }"),
        ),
        (
            "a helper's loop, called in a loop",
            colour(
                "fn helper(x: f32) -> f32 {\n    var t = x;\n    for (var i = 0u; i < 30u; i++) { t += 1.0; }\n    return t;\n}\n",
                "    for (var i = 0u; i < 30u; i++) { s = helper(s); }",
            ),
        ),
    ]
}

/// Sources that must be refused, and the line of the loop in each.
fn unbounded() -> Vec<(&'static str, String, usize)> {
    vec![
        (
            "no exit",
            colour("", "    loop { s += 1.0; }"),
            3,
        ),
        (
            "while true",
            colour("", "    while (true) { s += 1.0; }"),
            3,
        ),
        (
            "bound is not a constant",
            colour(
                "",
                "    var n = 4u;\n    n = n + 1u;\n    for (var i = 0u; i < n; i++) { s += 1.0; }",
            ),
            5,
        ),
        (
            "step goes away from the bound",
            colour("", "    for (var i = 0u; i < 8u; i--) { s += 1.0; }"),
            3,
        ),
        (
            "step of zero",
            colour("", "    for (var i = 0u; i < 8u; i += 0u) { s += 1.0; }"),
            3,
        ),
        (
            "counts down past zero and wraps",
            colour("", "    for (var i = 8u; i >= 0u; i--) { s += 1.0; }"),
            3,
        ),
        (
            "one past the most",
            colour("", "    for (var i = 0u; i < 1025u; i++) { s += 1.0; }"),
            3,
        ),
        (
            "nested past the most work",
            colour(
                "",
                "    for (var i = 0u; i < 1024u; i++) {\n        for (var j = 0u; j < 1024u; j++) { s += 1.0; }\n    }",
            ),
            3,
        ),
        (
            "starts so far below the bound",
            colour("", "    for (var i = -2000000000; i < 0; i++) { s += 1.0; }"),
            3,
        ),
        (
            "a continue before the step",
            colour(
                "",
                "    var j = 4;\n    while (j > 0) {\n        if (s < 0.0) { continue; }\n        j -= 1;\n    }",
            ),
            4,
        ),
        (
            "stepped twice",
            colour(
                "",
                "    for (var i = 0u; i < 8u; i++) { i += 1u; s += 1.0; }",
            ),
            3,
        ),
        (
            "counter set from outside the loop",
            colour(
                "",
                "    var a = 0u;\n    a = u32(s);\n    while (a < 4u) { a += 1u; s += 1.0; }",
            ),
            5,
        ),
        (
            "start hidden behind a branch",
            colour(
                "",
                "    var i: i32;\n    if (s > 0.5) { i = 2147483000; }\n    loop {\n        if i >= 2147483000 { break; }\n        s += 1.0;\n        continuing { i += 1; }\n    }",
            ),
            5,
        ),
        (
            "step under a branch in continuing",
            colour(
                "",
                "    var k = 0u;\n    loop {\n        if k >= 4u { break; }\n        s += 1.0;\n        continuing { if s < 0.0 { k += 1u; } }\n    }",
            ),
            4,
        ),
        (
            "do-while whose first step wraps, counting down",
            colour(
                "",
                "    var k = 0u;\n    loop {\n        s += 1.0;\n        continuing { k -= 1u; break if k <= 5u; }\n    }",
            ),
            4,
        ),
        (
            "do-while whose first step wraps, counting up",
            colour(
                "",
                "    var k = 4294967295u;\n    loop {\n        s += 1.0;\n        continuing { k += 1u; break if k >= 5u; }\n    }",
            ),
            4,
        ),
        (
            "do-while whose first step passes the signed range",
            colour(
                "",
                "    var k = 2147483647;\n    loop {\n        s += 1.0;\n        continuing { k += 1; break if k >= 5; }\n    }",
            ),
            4,
        ),
        (
            "unbounded in a helper named like a node's",
            colour(
                "fn n1_helper(x: f32) -> f32 {\n    var t = x;\n    loop { t += 1.0; }\n    return t;\n}\n",
                "    s = n1_helper(s);",
            ),
            3,
        ),
        (
            "unbounded in a helper named n_",
            colour(
                "fn n_helper(x: f32) -> f32 {\n    var t = x;\n    loop { t += 1.0; }\n    return t;\n}\n",
                "    s = n_helper(s);",
            ),
            3,
        ),
        (
            "unbounded in a helper named n1x",
            colour(
                "fn n1x(x: f32) -> f32 {\n    var t = x;\n    loop { t += 1.0; }\n    return t;\n}\n",
                "    s = n1x(s);",
            ),
            3,
        ),
        (
            "unbounded in a helper",
            colour(
                "fn helper(x: f32) -> f32 {\n    var t = x;\n    loop { t += 1.0; }\n    return t;\n}\n",
                "    s = helper(s);",
            ),
            3,
        ),
    ]
}

fn check_bounded(refuse_all: bool) {
    for (what, text) in bounded() {
        let run = || check_source(&text, Some(Kind::Colour));
        let result = if refuse_all {
            #[cfg(feature = "controls")]
            {
                render::loops::probe::with(render::loops::probe::Fault::RefusesAll, run)
            }
            #[cfg(not(feature = "controls"))]
            {
                run()
            }
        } else {
            run()
        };
        if let Err(p) = result {
            panic!("{what}: a bounded loop was refused: {}", p.message);
        }
    }
}

fn check_refused(removed: bool) {
    for (what, text, line) in unbounded() {
        let run = || check_source(&text, Some(Kind::Colour));
        let result = if removed {
            #[cfg(feature = "controls")]
            {
                render::loops::probe::with(render::loops::probe::Fault::Removed, run)
            }
            #[cfg(not(feature = "controls"))]
            {
                run()
            }
        } else {
            run()
        };
        let p = match result {
            Err(p) => p,
            Ok(_) => panic!("{what}: an unbounded loop was let through"),
        };
        assert_eq!(p.message, "loop not bounded", "{what}");
        assert_eq!(p.origin, Origin::Code, "{what}");
        assert_eq!(p.line, Some(line), "{what}: at the loop's own line");
    }
}

fn graph(text: &str) -> Vec<Node> {
    let node = |kind, occupant, inputs: &[Option<usize>]| Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    };
    vec![
        node(Kind::Source, Occupant::Named(ZERO.to_owned()), &[]),
        node(Kind::Colour, Occupant::Custom(text.to_owned()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ]
}

fn check_assemble_refuses(removed: bool) {
    let text = colour("", "    loop { s += 1.0; }");
    let stain = Stain::new(graph(&text)).unwrap_or_else(|e| panic!("{e}"));
    let run = || assemble::assemble(&stain, Tier::FULL);
    let result = if removed {
        #[cfg(feature = "controls")]
        {
            render::loops::probe::with(render::loops::probe::Fault::Removed, run)
        }
        #[cfg(not(feature = "controls"))]
        {
            run()
        }
    } else {
        run()
    };
    match result {
        Err(e) => assert_eq!(e.to_string(), "loop not bounded"),
        Ok(_) => panic!("the stain assembled with an unbounded loop in it"),
    }
}

/// The same loop line at line 5 (bounded) and line 10 (its counter set from outside: not).
fn check_same_line_twice(by_first_match: bool) {
    let line = "    while (a < 4u) { a += 1u; s += 1.0; }";
    let text = colour(
        "",
        &format!(
            "    {{\n    var a = 0u;\n{line}\n    }}\n    {{\n    var a = 0u;\n    a = u32(s);\n{line}\n    }}"
        ),
    );
    let p = check_source(&text, Some(Kind::Colour)).expect_err("the second loop is unbounded");
    let first_reading_the_same = text.lines().position(|l| l == line).map(|n| n + 1);
    let named = if by_first_match {
        first_reading_the_same
    } else {
        p.line
    };
    assert_eq!(
        named,
        Some(10),
        "the unbounded loop is the one named, at its own line"
    );
}

#[test]
fn loop_bound_passes_bounded_loops() {
    check_bounded(false);
}

negative_control!(
    loop_bound_passes_bounded_loops,
    "a check that refuses every loop",
    expected = "a bounded loop was refused",
    check_bounded(true),
);

#[test]
fn loop_bound_refuses_unbounded_loops_at_their_line() {
    check_refused(false);
}

negative_control!(
    loop_bound_refuses_unbounded_loops_at_their_line,
    "the check removed",
    expected = "an unbounded loop was let through",
    check_refused(true),
);

#[test]
fn loop_bound_no_assembly_skips_it() {
    check_assemble_refuses(false);
}

negative_control!(
    loop_bound_no_assembly_skips_it,
    "the check removed",
    expected = "the stain assembled with an unbounded loop",
    check_assemble_refuses(true),
);

#[test]
fn loop_bound_names_the_loop_not_the_first_line_that_reads_alike() {
    check_same_line_twice(false);
}

negative_control!(
    loop_bound_names_the_loop_not_the_first_line_that_reads_alike,
    "naming the first line that reads the same",
    expected = "the unbounded loop is the one named",
    check_same_line_twice(true),
);
