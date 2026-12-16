//! Declarations do not change pictures: the code every library row assembles to, its comments and blank lines
//! dropped and naga's numbered phi names renumbered in order of first use, is the code `tests/data/declared_code.txt`
//! holds, one FNV-1a digest per row and view. The rows are every registry entry in its slot, named by id, every
//! built-in source's field and every field's default ramp in either slot with the value ramp's style recolour. Run with
//! `PRINCIPIA_BLESS=1` to rewrite the file after a change that is meant to change code.
//!
//! The digests are of each row assembled with nothing dropped (`assemble::assemble_kept`), so the file pins the code
//! itself; `tests/data/dropped_code.txt` pins, for each row the proof drops something from, the code it assembles to
//! and what was dropped (`assemble::matters`). A row it drops nothing from assembles to its kept code exactly.

use std::fmt::Write as _;
use std::path::PathBuf;

use render::assemble::{self, Kind, Node, Occupant, PortType, Shape, Stain, Tier, View};
use render::codegen::Slot;
use render::colour::defaults::{self, Resolve};
use render::naga_names;
use render::registry::{self, ZERO};
use validation::negative_control;

const FIXTURE: &str = "tests/data/declared_code.txt";
const DROPPED: &str = "tests/data/dropped_code.txt";

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// What feeds a node's in-ports, by the type each takes.
struct Feeds {
    field: Option<usize>,
    colour: Option<usize>,
    value: Option<usize>,
}

/// A node of `kind` and `occupant`, each in-port fed by `feeds`; a variadic node is given two inputs.
fn fed(kind: Kind, occupant: Occupant, feeds: &Feeds) -> Node {
    // A text that does not declare (a hostile row's) is given the one field input a map takes: the stain refuses it.
    let ports = match (
        assemble::declaration(kind, &occupant),
        assemble::occupant_shape(kind, &occupant),
    ) {
        (Ok(d), Ok(shape)) => assemble::in_ports(kind, shape, &d, 2),
        _ => vec![PortType::Field],
    };
    let inputs: Vec<Option<usize>> = ports
        .iter()
        .map(|p| match p {
            PortType::Field => feeds.field,
            PortType::Vec3 => feeds.colour,
            PortType::F32 => feeds.value,
        })
        .collect();
    node(kind, occupant, &inputs)
}

const SHOW: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }";

fn zero() -> Node {
    node(Kind::Source, Occupant::Named(ZERO.to_owned()), &[])
}

/// The graph that shows `occupant`, of the shape `shape`: the zero source, or the shipped number where the node reads
/// values, into the node, with a colour ahead of it where it reads one, into OUT.
fn showing(shape: Shape, occupant: Occupant) -> Vec<Node> {
    let on_zero = Feeds {
        field: Some(0),
        colour: None,
        value: None,
    };
    let show = || fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero);
    let number = || node(Kind::Constant, Occupant::Named("number".into()), &[]);
    let after_show = Feeds {
        field: Some(0),
        colour: Some(1),
        value: None,
    };
    let on_number = Feeds {
        field: None,
        colour: None,
        value: Some(0),
    };
    let nodes = match shape {
        Shape::Source => vec![
            node(Kind::Source, occupant, &[]),
            fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero),
        ],
        Shape::Colour | Shape::Value => vec![zero(), fed(shape.kind(), occupant, &on_zero)],
        Shape::Recolour | Shape::Measure | Shape::Combine => {
            vec![zero(), show(), fed(shape.kind(), occupant, &after_show)]
        }
        Shape::Number | Shape::Swatch => vec![node(Kind::Constant, occupant, &[])],
        Shape::Math | Shape::Compose => vec![number(), fed(shape.kind(), occupant, &on_number)],
    };
    let last = nodes.len() - 1;
    let mut g = nodes;
    g.push(node(Kind::Out, Occupant::None, &[Some(last)]));
    g
}

fn sim_key(name: &str) -> Option<f64> {
    matches!(name, "eps_E" | "eps_L").then_some(1.0 / 1_048_576.0)
}

/// Every row, by its name, as a graph.
fn rows() -> Vec<(String, Vec<Node>)> {
    let mut out = Vec::new();
    for e in registry::registry().unwrap_or_else(|e| panic!("{e}")) {
        let occupant = Occupant::Named(e.name().to_owned());
        out.push((format!("registry {}", e.id), showing(e.slot, occupant)));
    }
    for f in assemble::source_fields().unwrap_or_else(|e| panic!("{e}")) {
        out.push((
            format!("field {f}"),
            showing(Shape::Source, Occupant::Field(f)),
        ));
    }
    let l = ledger::payload::ledger();
    let resolve = Resolve { sim_key: &sim_key };
    for e in ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}")) {
        for slot in [Slot::Colour, Slot::Brightness] {
            let Ok(ramp) = defaults::field_ramp(&e, slot, &resolve) else {
                continue;
            };
            let (_, occupant) = ramp.occupant();
            let mut g = showing(slot.shape(), occupant);
            if slot == Slot::Brightness {
                let out = g.pop().expect("OUT");
                let p = g.len();
                g.push(fed(
                    Kind::Map,
                    Occupant::Custom(ramp.style_post()),
                    &Feeds {
                        field: Some(0),
                        colour: out.inputs[0],
                        value: None,
                    },
                ));
                g.push(node(Kind::Out, Occupant::None, &[Some(p)]));
            }
            out.push((format!("ramp {} {}", e.name, slot.shape().function()), g));
        }
    }
    out
}

/// `source` with every `//` comment, trailing white space and blank line dropped: WGSL has no string literal, so a
/// `//` always opens a comment.
fn code(source: &str) -> String {
    let mut out = String::new();
    for line in source.lines() {
        let line = line
            .split_once("//")
            .map_or(line, |(code, _)| code)
            .trim_end();
        if !line.trim().is_empty() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The digest of `source`'s code: comments and blank lines dropped, naga's numbered phi names renumbered in order of
/// first use (`render::naga_names`), so a kernel re-emit that renumbers them moves no pin.
fn hash(source: &str) -> u64 {
    ledger::version::fnv1a64(naga_names::canonical(&code(source)).as_bytes())
}

/// Row `name`'s digest lines, `<view> <row>: <digest>`, with `edit` applied to every custom occupant's text: the kept
/// code's, and, where the proof drops something, the dropped code's with what was dropped.
fn digest(
    name: &str,
    mut g: Vec<Node>,
    edit: &(dyn Fn(&str) -> String + Sync),
) -> (String, String) {
    let mut out = String::new();
    let mut dropped = String::new();
    for n in &mut g {
        if let Occupant::Custom(text) = &n.occupant {
            n.occupant = Occupant::Custom(edit(text));
        }
    }
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{name}: {e}"));
    for view in [View::Presentation, View::Debug] {
        let kept = assemble::assemble_kept(&stain, Tier::FULL, view)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let f = assemble::assemble_view(&stain, Tier::FULL, view)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let hash = |f: &assemble::Fragment| hash(&f.source);
        let _ = writeln!(out, "{view:?} {name}: {:016x}", hash(&kept));
        if f.source != kept.source {
            let d = &f.dropped;
            let uniforms: Vec<String> = d
                .uniforms
                .iter()
                .map(|(n, u)| format!("{n}.{}", u.name))
                .collect();
            let fields: Vec<&String> = kept
                .fields
                .iter()
                .filter(|x| !f.fields.contains(x))
                .collect();
            let _ = writeln!(
                dropped,
                "{view:?} {name}: {:016x} nodes {:?} inputs {:?} uniforms {uniforms:?} fields {fields:?}",
                hash(&f),
                d.nodes,
                d.inputs
            );
        }
    }
    (out, dropped)
}

/// Every row's digest lines, in the rows' order, the rows assembled on every core: the kept code's, and the dropped.
fn digests(edit: &(dyn Fn(&str) -> String + Sync)) -> (String, String) {
    let rows = rows();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let chunk = rows.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|(name, g)| digest(name, g.clone(), edit))
                        .fold((String::new(), String::new()), |(a, b), (c, d)| {
                            (a + &c, b + &d)
                        })
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .fold((String::new(), String::new()), |(a, b), (c, d)| {
                (a + &c, b + &d)
            })
    })
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

fn check_code(got: &str) {
    check_file(FIXTURE, got);
}

fn check_file(file: &str, got: &str) {
    if std::env::var_os("PRINCIPIA_BLESS").is_some() {
        std::fs::write(fixture(file), got).unwrap_or_else(|e| panic!("{e}"));
    }
    let want = std::fs::read_to_string(fixture(file)).unwrap_or_else(|e| panic!("{e}"));
    let differ: Vec<&str> = got
        .lines()
        .filter(|l| !want.lines().any(|w| w == *l))
        .collect();
    assert!(
        differ.is_empty() && got.lines().count() == want.lines().count(),
        "the assembled code changed: {} row(s) differ, first {:?}; {} rows now, {} stored",
        differ.len(),
        differ.first(),
        got.lines().count(),
        want.lines().count()
    );
}

#[test]
fn declared_code_is_unchanged() {
    let (kept, dropped) = digests(&|t| t.to_owned());
    check_code(&kept);
    check_file(DROPPED, &dropped);
}

negative_control!(
    declared_code_is_unchanged,
    "one statement more in every custom occupant changes the code",
    expected = "the assembled code changed",
    check_code(&digests(&|t| format!("{t}\nconst DECLARED_CONTROL: f32 = 1.0;\n")).0)
);

// ── The blanked text is the text as written ───────────────────────────────────────────────────────────────────────

/// Colour occupants built to break the blanking: declaration-looking lines inside block comments, nested and
/// unclosed, for every word and with every kind of line break, beside the worked example's real declarations.
fn hostile() -> Vec<(String, String)> {
    let in_block = "fn colour(ctx: Ctx) -> vec3<f32> {\n    var c = vec3<f32>(1.0, 0.0, 0.0);\n    /* see the note\n    \
                    // @name x */\n    c = vec3<f32>(0.0, 1.0, 0.0); // */\n    return c;\n}\n";
    let nested = "fn colour(ctx: Ctx) -> vec3<f32> {\n    var c = vec3<f32>(1.0, 0.0, 0.0);\n    /* outer /* inner */\n    \
                  // @control k slider \"K\" */\n    c = vec3<f32>(0.0, 1.0, 0.0); // */\n    return c;\n}\n";
    let declares_in_block = "/*\n// @uniform k: f32 = 1.0\n// @input other\n// @glyph sparkle\n// @maps y\n*/\n\
                             fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }\n";
    let unclosed = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); }\n/* never closed\n// @name x\n";
    let after_code = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); } // @name x\n";
    let mut out = vec![
        ("in a block comment".to_owned(), in_block.to_owned()),
        ("in a nested block comment".to_owned(), nested.to_owned()),
        (
            "every word in a block comment".to_owned(),
            declares_in_block.to_owned(),
        ),
        (
            "in an unclosed block comment".to_owned(),
            unclosed.to_owned(),
        ),
        ("after code on its line".to_owned(), after_code.to_owned()),
        (
            "the worked example".to_owned(),
            include_str!("data/every_control.wgsl").to_owned(),
        ),
    ];
    for brk in [
        "\r\n", "\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}",
    ] {
        for (name, text) in [
            ("in a block comment", in_block),
            ("in a nested one", nested),
        ] {
            out.push((
                format!("{name}, broken by {brk:?}"),
                text.replace('\n', brk),
            ));
        }
    }
    out
}

/// `source` as naga's module, written out as SPIR-V, or why naga refused it.
fn module(source: &str) -> Result<Vec<u32>, String> {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let m = naga::front::wgsl::parse_str(source).map_err(|e| e.to_string())?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&m)
        .map_err(|e| e.to_string())?;
    naga::back::spv::write_vec(&m, &info, &naga::back::spv::Options::default(), None)
        .map_err(|e| e.to_string())
}

/// How a graph is made into its pair of naga modules, blanked and as written.
type Modules = fn(&[Node]) -> [Result<Vec<u32>, String>; 2];

/// What `g` assembles to, blanked and as written, as naga's modules; each refusal as one, so a source both refuse
/// agrees.
fn modules(g: &[Node]) -> [Result<Vec<u32>, String>; 2] {
    let stain = match Stain::new(g.to_vec()) {
        Ok(s) => s,
        Err(e) => return [Err(e.to_string()), Err(e.to_string())],
    };
    let blanked = assemble::assemble(&stain, Tier::FULL).map_err(|e| e.to_string());
    let written = assemble::assemble_written(&stain, Tier::FULL).map_err(|e| e.to_string());
    [blanked, written].map(|f| {
        f.and_then(|f| module(&f.source))
            .map_err(|_| "refused".to_owned())
    })
}

/// `text` with each line that opens `// @` blanked by its own text alone, as a reader that did not look for the
/// block comment around it would: the line breaks stay.
#[cfg(feature = "controls")]
fn blanked_by_line(text: &str) -> String {
    let is_break = |c: char| {
        matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    };
    let mut out = String::new();
    let mut line = String::new();
    for c in text.chars().chain(Some('\n')) {
        if is_break(c) {
            if !line.trim_start().starts_with("// @") {
                out.push_str(&line);
            }
            line.clear();
            out.push(c);
        } else {
            line.push(c);
        }
    }
    out.pop();
    out
}

/// [`modules`] with the blanked side made by [`blanked_by_line`] in place of the assembler's blanking.
#[cfg(feature = "controls")]
fn modules_blanked_by_line(g: &[Node]) -> [Result<Vec<u32>, String>; 2] {
    let by_line: Vec<Node> = g
        .iter()
        .map(|n| match &n.occupant {
            Occupant::Custom(t) => Node {
                occupant: Occupant::Custom(blanked_by_line(t)),
                ..n.clone()
            },
            _ => n.clone(),
        })
        .collect();
    let [_, written] = modules(g);
    let [_, by_line] = modules(&by_line);
    [by_line, written]
}

/// The rows whose blanked text and text as written naga makes into different modules, `modules` making the pair.
fn differing(rows: &[(String, Vec<Node>)], modules: Modules) -> Vec<String> {
    rows.iter()
        .filter(|(_, g)| {
            let [a, b] = modules(g);
            a != b
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// For every row and every hostile source, naga's module of the blanked text is the module of the text as written,
/// the rows split over `threads` threads, `modules` making each pair.
fn check_blanked_is_written(rows: &[(String, Vec<Node>)], threads: usize, modules: Modules) {
    let differ: Vec<String> = if threads <= 1 {
        differing(rows, modules)
    } else {
        let chunk = rows.len().div_ceil(threads).max(1);
        std::thread::scope(|s| {
            let handles: Vec<_> = rows
                .chunks(chunk)
                .map(|part| s.spawn(move || differing(part, modules)))
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    };
    assert!(
        differ.is_empty(),
        "blanking changed naga's module of {} source(s): {differ:?}",
        differ.len()
    );
}

/// The hostile rows of `rows`.
fn hostile_rows(rows: &[(String, Vec<Node>)]) -> impl Iterator<Item = &(String, Vec<Node>)> {
    rows.iter().filter(|(n, _)| n.starts_with("hostile: "))
}

fn every_row() -> Vec<(String, Vec<Node>)> {
    let mut all = rows();
    for (name, text) in hostile() {
        all.push((
            format!("hostile: {name}"),
            showing(Shape::Colour, Occupant::Custom(text)),
        ));
    }
    all
}

#[test]
fn declared_lines_blanked_are_the_text_as_written() {
    let rows = every_row();
    let refused: Vec<&str> = hostile_rows(&rows)
        .filter(|(_, g)| modules(g)[0].is_err())
        .map(|(n, _)| n.as_str())
        .collect();
    eprintln!(
        "{} sources compared as naga modules; refused both ways: {refused:?}",
        rows.len()
    );
    assert!(
        refused.len() <= 1,
        "the hostile sources are refused, so they test nothing: {refused:?}"
    );
    check_blanked_is_written(
        &rows,
        std::thread::available_parallelism().map_or(1, usize::from),
        modules,
    );
}

negative_control!(
    declared_lines_blanked_are_the_text_as_written,
    "every line read by its own text alone, as before, on the hostile sources that rule accepts",
    expected = "blanking changed naga's module",
    check_blanked_is_written(
        &hostile()
            .into_iter()
            .map(|(n, t)| (n, Occupant::Custom(t)))
            .filter(|(_, o)| assemble::declaration(Kind::Map, o).is_ok())
            .map(|(n, o)| (n, showing(Shape::Colour, o)))
            .collect::<Vec<_>>(),
        1,
        modules_blanked_by_line,
    )
);

// ── The digest is blind to naga's phi numbering and to nothing else ──────────────────────────────────────────────

/// The byte spans of every whole token `prefix<digits>suffix` in `text`, scanned here by bytes, apart from
/// `naga_names`, so a scan that missed a name there is not missed here too.
fn spans(text: &str, prefix: &str, suffix: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let word = |i: usize| {
        b.get(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
    };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(off) = text[from..].find(prefix) {
        let s = from + off;
        from = s + 1;
        let mut e = s + prefix.len();
        while b.get(e).is_some_and(u8::is_ascii_digit) {
            e += 1;
        }
        let digits = e > s + prefix.len();
        if digits && text[e..].starts_with(suffix) {
            e += suffix.len();
            if (s == 0 || !word(s - 1)) && !word(e) {
                out.push((s, e));
            }
        }
    }
    out
}

/// The distinct tokens `spans` finds, in order of first occurrence.
fn distinct(text: &str, prefix: &str, suffix: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (s, e) in spans(text, prefix, suffix) {
        if !out.iter().any(|n| *n == text[s..e]) {
            out.push(text[s..e].to_owned());
        }
    }
    out
}

/// `text` with the token at each span of `prefix<digits>suffix` replaced by `to(index of the span, token)`.
fn retoken(
    text: &str,
    prefix: &str,
    suffix: &str,
    mut to: impl FnMut(usize, &str) -> String,
) -> String {
    let mut out = String::new();
    let mut at = 0;
    for (i, (s, e)) in spans(text, prefix, suffix).into_iter().enumerate() {
        out.push_str(&text[at..s]);
        out.push_str(&to(i, &text[s..e]));
        at = e;
    }
    out.push_str(&text[at..]);
    out
}

/// The name and kept code of the first row whose code holds at least two of naga's phi names, two `_eN` and two
/// `param_N`.
fn phi_row() -> (String, String) {
    rows()
        .into_iter()
        .find_map(|(name, g)| {
            let stain = Stain::new(g).ok()?;
            let kept = assemble::assemble_kept(&stain, Tier::FULL, View::Presentation).ok()?;
            let s = kept.source;
            let enough = |p: &str, x: &str| distinct(&s, p, x).len() >= 2;
            (enough("phi_", "_") && enough("_e", "") && enough("param_", "")).then_some((name, s))
        })
        .expect("a row whose code holds naga's phi names")
}

/// `text` with its phi names renumbered as a re-emit renumbers them: each distinct name given a new number, the order
/// of the numbers reversed.
fn renumbered(text: &str) -> String {
    let names = distinct(text, "phi_", "_");
    let n = names.len();
    retoken(text, "phi_", "_", |_, t| {
        let k = names.iter().position(|x| x == t).expect("a found name");
        format!("phi_{}_", 900_000 + 7 * (n - 1 - k))
    })
}

/// Whether renumbering the phi names of a row's code leaves its digest, `hash` digesting.
fn check_renumbering_keeps(hash: fn(&str) -> u64) {
    let (name, source) = phi_row();
    let moved = renumbered(&source);
    let names = distinct(&source, "phi_", "_");
    assert!(
        distinct(&moved, "phi_", "_")
            .iter()
            .all(|n| !names.contains(n)),
        "{name}: the renumbering renamed every phi name"
    );
    eprintln!(
        "{name}: {} phi names, {} uses renumbered",
        names.len(),
        spans(&source, "phi_", "_").len()
    );
    assert_eq!(
        hash(&moved),
        hash(&source),
        "{name}: renumbering naga's phi names moved the digest"
    );
}

#[test]
fn renumbering_naga_phi_names_keeps_the_digest() {
    check_renumbering_keeps(hash);
}

/// The digest of `source`'s code as written, naga's numbering and all.
#[cfg(feature = "controls")]
fn raw_hash(source: &str) -> u64 {
    ledger::version::fnv1a64(code(source).as_bytes())
}

negative_control!(
    renumbering_naga_phi_names_keeps_the_digest,
    "the digest of the code as written, the phi names left as naga numbered them",
    expected = "renumbering naga's phi names moved the digest",
    check_renumbering_keeps(raw_hash)
);

/// `text` with the last use of the first distinct `prefix<digits>suffix` token made a use of the second: a read or
/// write moved from one variable to another.
fn moved_use(text: &str, prefix: &str, suffix: &str) -> String {
    let names = distinct(text, prefix, suffix);
    let last = spans(text, prefix, suffix)
        .iter()
        .rposition(|&(s, e)| text[s..e] == names[0])
        .expect("a use");
    retoken(text, prefix, suffix, |i, t| {
        if i == last {
            names[1].clone()
        } else {
            t.to_owned()
        }
    })
}

/// Changes to what a row's code does, each by name.
fn real_changes(text: &str) -> Vec<(&'static str, String)> {
    let names = distinct(text, "phi_", "_");
    vec![
        (
            "one addition made a subtraction",
            text.replacen(" + ", " - ", 1),
        ),
        (
            "two phi variables merged into one",
            retoken(text, "phi_", "_", |_, t| {
                if t == names[1] {
                    names[0].clone()
                } else {
                    t.to_owned()
                }
            }),
        ),
        (
            "one use of a phi variable moved to another",
            moved_use(text, "phi_", "_"),
        ),
        (
            "one use of an `_eN` moved to another",
            moved_use(text, "_e", ""),
        ),
        (
            "one use of a `param_N` moved to another",
            moved_use(text, "param_", ""),
        ),
    ]
}

/// Whether every real change to a row's code moves its digest, `hash` digesting.
fn check_real_changes_move(hash: fn(&str) -> u64) {
    let (name, source) = phi_row();
    for (what, changed) in real_changes(&source) {
        assert_ne!(changed, source, "{name}: {what} changed no text");
        assert_ne!(
            hash(&changed),
            hash(&source),
            "{name}: a real change kept the digest: {what}"
        );
    }
}

#[test]
fn a_real_change_moves_the_digest() {
    check_real_changes_move(hash);
}

/// The digest with every phi name's number erased, so all phi variables are one name: blind to numbering, and to which
/// variable a use names.
#[cfg(feature = "controls")]
fn erased_hash(source: &str) -> u64 {
    let erased = retoken(&code(source), "phi_", "_", |_, _| "phi__".to_owned());
    ledger::version::fnv1a64(erased.as_bytes())
}

negative_control!(
    a_real_change_moves_the_digest,
    "the digest with every phi name's number erased, which merges every phi variable into one",
    expected = "a real change kept the digest",
    check_real_changes_move(erased_hash)
);
