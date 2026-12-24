//! The grammar's tables are the grammar: the complete example uses every row of them, and the parser takes its words
//! from them.

use render::assemble::grammar::{self, Row};
use render::assemble::{AssembleError, Declaration};
use validation::negative_control;

const EXAMPLE: &str = include_str!("data/node_complete.wgsl");

/// The tokens of `line`, split on anything that is not a letter, digit or `_`.
fn tokens(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty())
}

/// `line` with each quoted text removed, so a label never reads as a word.
fn unquoted(line: &str) -> String {
    line.split('"').step_by(2).collect::<Vec<_>>().join(" ")
}

/// What of the tables the source `text` does not use, each as `table: word`. Pass criterion: none, for the example.
/// The glyphs are left out: a node has one, so each is read by its own test.
fn unused(text: &str) -> Vec<String> {
    let decl: Vec<String> = text
        .lines()
        .filter(|l| l.starts_with("// @"))
        .map(unquoted)
        .collect();
    let of = |word: &str| -> Vec<&str> {
        decl.iter()
            .map(String::as_str)
            .filter(|l| l.starts_with(&format!("// @{word} ")))
            .collect()
    };
    let used = |table: &str, rows: &[Row], uses: &dyn Fn(&Row) -> bool| -> Vec<String> {
        rows.iter()
            .filter(|r| !uses(r))
            .map(|r| format!("{table}: {}", r.word))
            .collect()
    };
    let code: Vec<&str> = text.lines().filter(|l| !l.starts_with("//")).collect();
    let mut out = Vec::new();
    out.extend(used("declarations", grammar::DECLARATIONS, &|r| {
        !of(r.word).is_empty()
    }));
    let controls = of("control");
    // The control's word is the token after the uniform's name.
    out.extend(used("controls", grammar::CONTROLS, &|r| {
        controls.iter().any(|l| tokens(l).nth(2) == Some(r.word))
    }));
    out.extend(used("control clauses", grammar::CONTROL_CLAUSES, &|r| {
        controls
            .iter()
            .any(|l| tokens(l).skip(3).any(|t| t == r.word))
    }));
    out.extend(used("formats", grammar::FORMATS, &|r| {
        controls
            .iter()
            .filter_map(|l| l.split_once(" format "))
            .any(|(_, f)| tokens(f).next() == Some(r.word))
    }));
    let ports = of("port");
    out.extend(used("port clauses", grammar::PORT_CLAUSES, &|r| {
        ports.iter().any(|l| tokens(l).skip(2).any(|t| t == r.word))
    }));
    out.extend(used("subtypes", grammar::SUBTYPES, &|r| {
        ports.iter().any(|l| tokens(l).skip(2).any(|t| t == r.word))
    }));
    let uniforms = of("uniform");
    out.extend(used("uniform types", grammar::UNIFORM_TYPES, &|r| {
        uniforms
            .iter()
            .any(|l| l.split_once(':').and_then(|(_, t)| tokens(t).next()) == Some(r.word))
    }));
    out.extend(used("default words", grammar::DEFAULT_WORDS, &|r| {
        uniforms.iter().any(|l| {
            l.split_once('=')
                .is_some_and(|(_, d)| tokens(d).any(|t| t == r.word))
        })
    }));
    out.extend(used("read side", grammar::READ_SIDE, &|r| {
        code.iter().any(|l| tokens(l).any(|t| matches_row(t, r)))
    }));
    out
}

/// Whether the identifier `t` is of the read-side row `r` (`gradient<N>_at`, `upstream`).
fn matches_row(t: &str, r: &Row) -> bool {
    match r.word.split_once("<N>") {
        Some((h, e)) => t.starts_with(h) && t.ends_with(e) && t.len() > h.len() + e.len(),
        None => t == r.word,
    }
}

fn example_uses_every_row(text: &str) {
    let missing = unused(text);
    assert!(
        missing.is_empty(),
        "the complete example does not use: {missing:?}"
    );
}

#[test]
fn the_complete_example_uses_every_row_of_every_table() {
    example_uses_every_row(EXAMPLE);
}

negative_control!(
    the_complete_example_uses_every_row_of_every_table,
    "an example with one declaration word's line removed",
    expected = "the complete example does not use",
    example_uses_every_row(&EXAMPLE.replace("// @licence CC0-1.0\n", "")),
);

#[test]
fn the_complete_example_is_a_node() {
    // Pass criterion: it parses, and check_source finds a colour node.
    let _ = Declaration::parse(EXAMPLE).unwrap_or_else(|e| panic!("{e}"));
    let c = render::custom::check_source(EXAMPLE, None).unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(c.kind, render::assemble::Kind::Map);
}

negative_control!(
    the_complete_example_is_a_node,
    "an example whose WGSL does not compile",
    expected = "Problem",
    {
        let broken = EXAMPLE.replace("let t = lut8_at", "let t = lut8_at +;");
        render::custom::check_source(&broken, None).unwrap_or_else(|p| panic!("{p:?}"));
    },
);

// ── Each glyph ────────────────────────────────────────────────────────────────────────────────────────────────────

fn glyphs_parse() {
    // Pass criterion: every glyph row's form, with `<control group>` filled, is read; the example holds one.
    for r in grammar::GLYPHS {
        let line = r.form.replace("[\"<control group>\"]", "\"Tints\"");
        let line = if r.word == "swatches" {
            "swatches".to_owned() + &line["swatches".len()..]
        } else {
            line
        };
        let source = format!("// @name G\n// @glyph {line}\n// @uniform c: vec3<f32> = (1.0, 0.0, 0.0)\n// @control c colour \"C\" in \"Tints\"\n// @uniform a: vec3<f32> = (0.0, 0.0, 0.0)\n// @uniform b: vec3<f32> = (1.0, 1.0, 1.0)\n// @control a gradient(b) \"G\"\n");
        Declaration::parse(&source).unwrap_or_else(|e| panic!("glyph `{}`: {e}", r.word));
    }
}

#[test]
fn every_glyph_row_is_read() {
    glyphs_parse();
}

negative_control!(
    every_glyph_row_is_read,
    "a glyph row the parser does not read",
    expected = "glyph `sparkle`",
    {
        let source = "// @name G\n// @glyph sparkle\n";
        Declaration::parse(source).unwrap_or_else(|e| panic!("glyph `sparkle`: {e}"));
    },
);

// ── The parser takes its words from the tables ────────────────────────────────────────────────────────────────────

/// A parser: [`Declaration::parse`], or a test's broken copy of it.
type Parse<'a> = &'a dyn Fn(&str) -> Result<Declaration, AssembleError>;

fn refusal(parse: Parse, source: &str) -> (usize, String) {
    match parse(source) {
        Err(AssembleError::Declaration { line, why }) => (line, why),
        other => panic!("not refused as a declaration: {other:?}"),
    }
}

fn parser_lists_the_tables(parse: Parse) {
    // Pass criterion: a word no table holds is refused at its line, and the refusal names every word of the table.
    let (line, why) = refusal(
        parse,
        "// @name N\n// @uniform u: f32 = 1.0 [0, 2]\n// @control u sparkle \"U\"\n",
    );
    assert_eq!(line, 3);
    for r in grammar::CONTROLS {
        assert!(
            why.contains(r.word),
            "the control list misses `{}`: {why}",
            r.word
        );
    }
    let (line, why) = refusal(parse, "// @name N\n// @glyph sparkle\n");
    assert_eq!(line, 2);
    for r in grammar::GLYPHS {
        assert!(
            why.contains(r.word),
            "the glyph list misses `{}`: {why}",
            r.word
        );
    }
}

#[test]
fn the_parser_takes_its_lists_from_the_tables() {
    parser_lists_the_tables(&Declaration::parse);
}

negative_control!(
    the_parser_takes_its_lists_from_the_tables,
    "a control word the parser does not refuse",
    expected = "not refused as a declaration",
    // A parser that knew `sparkle` as a control.
    parser_lists_the_tables(&|s| Declaration::parse(&s.replace("sparkle", "slider"))),
);

// ── A name of the source's own ────────────────────────────────────────────────────────────────────────────────────

const OWN: &str = "// @name N\nfn lut8_at(l: f32, x: f32) -> f32 { return l * x; }\nfn colour(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(lut8_at(0.5, 0.5));\n}\n";

fn a_name_the_source_defines_is_its_own(source: &str) {
    // Pass criterion: a source that defines `lut8_at`, a read-side name, and calls it is read, and checks as a node.
    Declaration::parse(source).unwrap_or_else(|e| panic!("refused: {e}"));
    render::custom::check_source(source, None).unwrap_or_else(|p| panic!("refused: {p:?}"));
}

#[test]
fn a_helper_named_like_a_read_side_name_is_the_source_own() {
    a_name_the_source_defines_is_its_own(OWN);
}

negative_control!(
    a_helper_named_like_a_read_side_name_is_the_source_own,
    "a source that calls the read side's name without defining it",
    expected = "refused",
    // The definition removed, so the call is a use of the read side, which a source without the lookup tables lacks.
    a_name_the_source_defines_is_its_own(
        &OWN.replace("fn lut8_at(l: f32, x: f32) -> f32 { return l * x; }\n", "")
    ),
);

fn the_tables_name_every_word_the_parser_reads(parse: Parse) {
    // Pass criterion: the words the parser dispatches on are `grammar::words()` and nothing else is accepted: a word
    // the table lacks is refused with the table's words listed.
    let (_, why) = refusal(parse, "// @name N\n// @sparkle x\n");
    for w in grammar::words() {
        assert!(
            why.contains(&format!("@{w}")),
            "the refusal misses `@{w}`: {why}"
        );
    }
    assert!(grammar::words().count() >= 14);
}

#[test]
fn the_tables_name_every_word_the_parser_reads_test() {
    the_tables_name_every_word_the_parser_reads(&Declaration::parse);
}

negative_control!(
    the_tables_name_every_word_the_parser_reads_test,
    "a parser that accepts a word its table lacks",
    expected = "not refused as a declaration",
    // A parser that knew `@sparkle` as a declaration.
    the_tables_name_every_word_the_parser_reads(&|s| {
        Declaration::parse(&s.replace("@sparkle", "@group"))
    }),
);
