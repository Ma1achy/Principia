//! `prin node`: the checker runs the app's parser and compiler and reports at the author's line; the guide's reference
//! is the grammar's tables as they are now.

use std::path::{Path, PathBuf};
use std::process::Command;

use engine::render::assemble::grammar::{self, Table};
use engine::render::assemble::Kind;
use validation::negative_control;

// The CLI's own module, so the tests and the binary run one report and one guide.
#[allow(dead_code)]
#[path = "../src/node.rs"]
mod node;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/node")
        .join(name)
}

fn text_of(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// ── Every built-in is accepted ────────────────────────────────────────────────────────────────────────────────────

/// Pass criterion: `check_source` accepts every shipped source in its slot, and there are more than 80 of them.
fn every_built_in_is_accepted(sources: &[(String, Kind, String)]) {
    let mut refused = Vec::new();
    for (id, kind, text) in sources {
        let (lines, ok) = node::report(id, text, Some(*kind));
        if !ok {
            refused.push(lines.join(" "));
        }
    }
    assert!(
        sources.len() > 80,
        "only {} shipped sources were found",
        sources.len()
    );
    assert!(refused.is_empty(), "refused: {refused:#?}");
}

fn shipped() -> Vec<(String, Kind, String)> {
    engine::render::registry::registry()
        .expect("the registry")
        .into_iter()
        .map(|e| (e.id, e.slot, e.source))
        .collect()
}

#[test]
fn node_check_accepts_every_built_in() {
    every_built_in_is_accepted(&shipped());
}

negative_control!(
    node_check_accepts_every_built_in,
    "a built-in with one unreadable declaration line",
    expected = "refused",
    {
        let mut sources = shipped();
        sources[0].2.insert_str(0, "// @sparkle\n");
        every_built_in_is_accepted(&sources);
    },
);

// ── Each malformed fixture is refused at its line ─────────────────────────────────────────────────────────────────

/// (file, the line its problem is on or none, a word its message holds). Written before the run.
const MALFORMED: [(&str, Option<usize>, &str); 8] = [
    ("unknown_word.wgsl", Some(3), "a declaration is"),
    ("control_does_not_fit.wgsl", Some(5), "does not fit"),
    ("later_grammar.wgsl", Some(1), "declaration grammar 99"),
    ("version_two_name.wgsl", Some(5), "lut8_at"),
    ("wgsl_error.wgsl", Some(6), "expected expression"),
    ("no_slot_function.wgsl", None, "defines none of"),
    ("type_error.wgsl", Some(6), "is invalid"),
    ("unknown_name.wgsl", Some(3), "not_a_function"),
];

/// [`node::report`]'s signature.
type Report = fn(&str, &str, Option<Kind>) -> (Vec<String>, bool);

/// [`node::report`] as a checker that put a compiler problem at the assembled module's line, not the author's, would
/// write it.
#[cfg(feature = "controls")]
fn report_at_assembled_line(name: &str, text: &str, kind: Option<Kind>) -> (Vec<String>, bool) {
    let (mut lines, ok) = node::report(name, text, kind);
    if let Err(p) = engine::render::custom::check_source(text, kind) {
        let assembled = p
            .message
            .find("wgsl:")
            .map(|at| &p.message[at + 5..])
            .and_then(|rest| {
                rest.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
            });
        if let (Some(line), Some(assembled)) = (p.line, assembled) {
            lines[0] = lines[0].replacen(&format!(":{line}: "), &format!(":{assembled}: "), 1);
        }
    }
    (lines, ok)
}

fn malformed_are_refused_at_their_line(report: Report, read: fn(&str, String) -> String) {
    for (file, line, word) in MALFORMED {
        let name = fixture(file).display().to_string();
        let (lines, ok) = report(&name, &read(file, text_of(&fixture(file))), None);
        assert!(!ok, "{file} was accepted");
        let want = match line {
            Some(l) => format!("{name}:{l}: "),
            None => format!("{name}: "),
        };
        assert!(
            lines[0].starts_with(&want) && lines[0].contains(word),
            "{file}: wanted `{want}…{word}…`, got `{}`",
            lines[0]
        );
    }
}

#[test]
fn node_check_refuses_each_malformed_fixture_at_its_line() {
    malformed_are_refused_at_their_line(node::report, |_, text| text);
}

negative_control!(
    node_check_refuses_each_malformed_fixture_at_its_line,
    "an unknown word the parser would not refuse: the fixture's word is one it knows",
    expected = "unknown_word.wgsl was accepted",
    malformed_are_refused_at_their_line(node::report, |file, text| {
        if file == "unknown_word.wgsl" {
            text.replace("// @colour red", "// @about red")
        } else {
            text
        }
    }),
);

negative_control!(
    node_check_refuses_each_malformed_fixture_at_its_line_not_the_assembled_one,
    "a compiler problem reported at the assembled module's line",
    expected = "wgsl_error.wgsl: wanted",
    malformed_are_refused_at_their_line(report_at_assembled_line, |_, text| text),
);

// ── The command ───────────────────────────────────────────────────────────────────────────────────────────────────

fn prin(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_prin"))
        .args(args)
        .output()
        .expect("prin does not run");
    (
        out.status.code().expect("a status"),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn the_command_says_so(file: &str, status: i32) {
    let path = fixture(file);
    let (code, out) = prin(&["node", "check", path.to_str().expect("a path")]);
    assert_eq!(code, status, "{file}: {out}");
}

fn the_command_exits_by_the_result() {
    the_command_says_so("wgsl_error.wgsl", 1);
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../render/tests/data/node_complete.wgsl");
    let (code, out) = prin(&["node", "check", example.to_str().expect("a path")]);
    assert_eq!(
        (code, out.contains(": ok, a colour node")),
        (0, true),
        "{out}"
    );
    let (code, _) = prin(&["node", "check", "no/such/file.wgsl"]);
    assert_eq!(code, 2);
    let (code, _) = prin(&["node", "check", "--slot", "sparkle", "x.wgsl"]);
    assert_eq!(code, 2);
}

#[test]
fn node_check_exits_by_the_result() {
    the_command_exits_by_the_result();
}

negative_control!(
    node_check_exits_by_the_result,
    "a malformed file expected to pass",
    expected = "wgsl_error.wgsl",
    the_command_says_so("wgsl_error.wgsl", 0),
);

// ── The guide is current ──────────────────────────────────────────────────────────────────────────────────────────

fn committed_guide() -> String {
    text_of(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/principia_node_guide.md"),
    )
}

/// Pass criterion: `guide` made from `tables` is the committed file byte for byte.
fn guide_is_current(tables: &[Table]) {
    let made = node::guide_with(&grammar::reference_of(
        engine::render::assemble::declare::VERSION,
        tables,
    ));
    assert!(
        made == committed_guide(),
        "the guide is stale: regenerate it with `cargo run -p prin -- node guide > docs/design/principia_node_guide.md`"
    );
}

#[test]
fn the_generated_reference_is_current() {
    guide_is_current(&grammar::tables());
}

negative_control!(
    the_generated_reference_is_current,
    "a declaration word added to the grammar without regenerating the guide",
    expected = "the guide is stale",
    {
        let mut tables = grammar::tables();
        tables[0].rows.push(grammar::Row {
            word: "sparkle",
            form: "// @sparkle",
            about: "A word the guide has not seen.",
            since: 3,
        });
        guide_is_current(&tables);
    },
);

/// Pass criterion: each table's every word and the example's text are in `guide`.
fn guide_holds_every_row_and_the_example(guide: &str) {
    for t in grammar::tables() {
        for r in &t.rows {
            assert!(
                guide.contains(&format!("| `{}` |", r.word)),
                "{}: `{}` is not in the guide",
                t.title,
                r.word
            );
        }
    }
    assert!(
        guide.contains(node::EXAMPLE.trim_end()),
        "the example is not in the guide"
    );
}

#[test]
fn the_guide_holds_every_row_and_the_example() {
    guide_holds_every_row_and_the_example(&committed_guide());
}

negative_control!(
    the_guide_holds_every_row_and_the_example,
    "a guide with a row removed",
    expected = "is not in the guide",
    guide_holds_every_row_and_the_example(&committed_guide().replace("| `log_slider` |", "")),
);
