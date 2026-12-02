//! The declaration grammar's own tables: one row per word, control, glyph, format, clause, subtype, uniform type,
//! default word and read-side name, each with the grammar version that introduced it. The parser ([`super::declare`])
//! refuses a word these tables do not hold and takes its version rule and its error lists from them, and the author's
//! guide's reference ([`reference`]) is written from them, so a row added here is in the guide on its next
//! regeneration and a word the parser accepts that has no row is refused.

use std::fmt::Write as _;

/// One entry of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The word as the source writes it.
    pub word: &'static str,
    /// The shape of the line or clause, as written; `<…>` is a value, `[…]` is optional.
    pub form: &'static str,
    /// What it means, in a sentence.
    pub about: &'static str,
    /// The grammar version that introduced it.
    pub since: u32,
}

const fn row(word: &'static str, form: &'static str, about: &'static str, since: u32) -> Row {
    Row {
        word,
        form,
        about,
        since,
    }
}

/// A table with its heading, the sentence above it and its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub title: String,
    pub intro: String,
    pub rows: Vec<Row>,
}

/// Every declaration line: the assembler's `uniform` and `input`, then those [`super::declare`] reads.
pub const DECLARATIONS: &[Row] = &[
    row("uniform", "// @uniform <name>: <type> = <default> [<lo>, <hi>]", "A parameter: a member of the node's uniform block, read in the code as `uniforms.<name>`. The range is for numbers; the types of version 2 take none.", 1),
    row("input", "// @input <name>", "A wired input, read in the code as `ctx.inputs[<n>]` in declaration order.", 1),
    row("version", "// @version <n>", "The grammar the source is written for, from 1; absent, 1. A later version than the build reads is refused at this line.", 1),
    row("name", "// @name <text>", "The node's title.", 1),
    row("group", "// @group <text>", "The group the node is listed under.", 1),
    row("about", "// @about <text>", "One sentence on what the node does.", 1),
    row("maps", "// @maps <input> [<scale>]", "What the node's input means and its scale, written into the editor's \"maps … → …\" line.", 1),
    row("glyph", "// @glyph <glyph>", "The state glyph drawn under the title.", 1),
    row("control", "// @control <uniform> <control> \"<label>\" [clauses]", "How one uniform is edited; at most one line a uniform.", 1),
    row("id", "// @id <id>", "The node's identity: one to eight segments of `a`–`z`, `A`–`Z`, `0`–`9`, `_` and `-` joined by `/`, never a path.", 1),
    row("author", "// @author <text>", "Who wrote it, for the shaders list.", 1),
    row("licence", "// @licence <text>", "Under what terms it is shared.", 1),
    row("node_version", "// @node_version <n>[.<n>…]", "The node's own version, one to four whole numbers joined by `.`.", 1),
    row("symbol", "// @symbol <text>", "The symbol of the field the node's out-port carries, for labels and legends.", 3),
    row("unit", "// @unit <text>", "The unit of the field the node's out-port carries.", 3),
    row("class", "// @class <code> \"<name>\"", "Names one class code of a categorical field; each code at most once, any number of lines.", 3),
    row("port", "// @port <input> \"<label>\" [clauses]", "What an `@input` says about itself, off the `@input` line so that editing it changes no code key.", 2),
];

/// The controls a `@control` line names.
pub const CONTROLS: &[Row] = &[
    row("slider", "slider", "A scalar with a range.", 1),
    row("log_slider", "log_slider", "An `f32` whose range is above 0, on a log scale.", 1),
    row("stepper", "stepper", "An `i32` or `u32`.", 1),
    row("toggle", "toggle", "An `i32` or `u32`, range none or `[0, 1]`.", 1),
    row("choice", "choice(\"<a>\", \"<b>\", …)", "An `i32` or `u32`: two names or more, range none or `[0, n − 1]`.", 1),
    row("flags", "flags(\"<a>\", …)", "A `u32`, a name per bit from bit 0, 32 at most.", 1),
    row("colour", "colour", "A `vec3<f32>`, linear RGB.", 1),
    row("angle", "angle", "An `f32`, radians.", 1),
    row("gradient", "gradient(<stop>, …)", "A `vec3<f32>`: it and each named `vec3<f32>` uniform, in order, are one gradient's stops, which take no control of their own. With no stop list, the control of a `gradient<N>` uniform (version 2).", 1),
    row("fields", "fields", "A number field per component.", 1),
    row("hidden", "hidden", "Not drawn: a value the host writes.", 1),
    row("list", "list", "A `list<T, N>` uniform: add, remove and edit items.", 2),
    row("lut", "lut", "A `lut<N>` uniform: a curve drawn over `[0, 1]`.", 2),
    row("field", "field", "A `field` uniform: a pick from the fields the source reads.", 2),
    row("image", "image", "An `image` uniform: a pick of an image.", 2),
];

/// The glyphs a `@glyph` line names.
pub const GLYPHS: &[Row] = &[
    row("name", "name", "The node's name, as text.", 1),
    row("dropdown", "dropdown", "The node's name on a dropdown's face.", 1),
    row("swatches", "swatches [\"<control group>\"]", "The colour controls as chips: of the named group, or of the group a choice naming it has chosen, else every colour control.", 1),
    row("ramp", "ramp", "A ramp from full to dark, what a brightness does.", 1),
    row("gradient", "gradient", "The first gradient control's stops.", 1),
    row("none", "none", "Nothing.", 1),
];

/// The clauses a `@control` line takes after its label, each once, in any order.
pub const CONTROL_CLAUSES: &[Row] = &[
    row("in", "in \"<group>\"", "The control group it is drawn in.", 1),
    row("order", "order <integer>", "Sorts the controls for display only; the uniform block keeps declaration order.", 1),
    row("pair", "pair <uniform>", "This control is the low end of a pair whose high end is `<uniform>`'s control; the two stay ordered.", 2),
    row("soft", "soft [<lo>, <hi>]", "The part of the uniform's range the control spans; a value may still be typed anywhere in the range.", 2),
    row("unit", "unit \"<text>\"", "The unit written after the value.", 2),
    row("format", "format <format>", "How the value is written.", 2),
];

/// The formats a `format` clause names.
pub const FORMATS: &[Row] = &[
    row("fixed", "fixed(<0-9>)", "That many decimals.", 2),
    row("percent", "percent", "The value times 100 and a `%`.", 2),
    row("scientific", "scientific", "`1.5e-3`.", 2),
    row("whole", "whole", "No decimals, rounded.", 2),
];

/// The clauses a `@port` line takes after its label.
pub const PORT_CLAUSES: &[Row] = &[
    row(
        "accepts",
        "accepts <subtype> [| <subtype> …]",
        "The field subtypes the port takes; absent, any.",
        2,
    ),
    row(
        "required",
        "required",
        "The node does not work with nothing wired.",
        2,
    ),
    row(
        "optional",
        "optional",
        "The node works with nothing wired.",
        2,
    ),
    row(
        "unit",
        "unit \"<text>\"",
        "The unit of what the port carries.",
        2,
    ),
];

/// The field subtypes a port takes.
pub const SUBTYPES: &[Row] = &[
    row("scalar", "scalar", "One number per sample.", 2),
    row("vector", "vector", "Several numbers per sample.", 2),
    row(
        "categorical",
        "categorical",
        "A class per sample, named by the ledger.",
        2,
    ),
    row("position", "position", "A place in the plane.", 2),
];

/// The types a `@uniform` of version 2 names beyond numbers and short vectors.
pub const UNIFORM_TYPES: &[Row] = &[
    row(
        "gradient",
        "gradient<N>",
        "`2 ≤ count ≤ N` stops, in linear RGB or OKLab, read with `gradientN_at`.",
        2,
    ),
    row(
        "list",
        "list<T, N>",
        "`T` is `f32` or `vec2/3/4<f32>`; up to `N` items.",
        2,
    ),
    row(
        "lut",
        "lut<N>",
        "`N` numbers sampled over `[0, 1]`, read with `lutN_at`.",
        2,
    ),
    row(
        "field",
        "field",
        "A read-side field picked by name, read as the field in the code.",
        2,
    ),
    row("image", "image", "An image's handle, a whole number.", 2),
];

/// The words a `@uniform` default may end in.
pub const DEFAULT_WORDS: &[Row] = &[
    row("any", "= <default> any", "A `field` that may be swapped for one of the other kind.", 2),
    row("scalar", "= <default> scalar", "A `field` chosen among every scalar field a ramp reads.", 2),
    row("baked", "= <default> baked", "A value written into the code, no member of the block, read only as `uniforms.<name>.<word>`. A line `//? when uniforms.<name>.<word>` keeps the line after it only where the word has a value.", 2),
];

/// Names the read side gives a source, each with the version a source must declare to use it. `<N>` is a whole number.
pub const READ_SIDE: &[Row] = &[
    row(
        "gradient<N>_at",
        "gradient<N>_at(g, t)",
        "The gradient `g` at `t`, linear RGB.",
        2,
    ),
    row(
        "lut<N>_at",
        "lut<N>_at(l, x)",
        "The lut `l` at `x` in `[0, 1]`.",
        2,
    ),
];

/// The declaration words [`super::declare`] reads, in table order.
pub fn words() -> impl Iterator<Item = &'static str> {
    DECLARATIONS
        .iter()
        .map(|r| r.word)
        .filter(|w| !matches!(*w, "uniform" | "input"))
}

/// The row of `word` in `table`.
pub fn find(table: &'static [Row], word: &str) -> Option<&'static Row> {
    table.iter().find(|r| r.word == word)
}

/// `table`'s words as a sentence list, `a, b or c`.
pub fn list(table: &[Row]) -> String {
    let words: Vec<&str> = table.iter().map(|r| r.word).collect();
    match words.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, head)) => format!("{} or {last}", head.join(", ")),
        None => String::new(),
    }
}

/// The grammar version of the read-side name `ident`, or `None` where `ident` is not one. `gradient<N>_at` is
/// `gradient`, digits, `_at`.
pub fn read_side_since(ident: &str) -> Option<u32> {
    READ_SIDE.iter().find_map(|r| {
        let (head, tail) = r.word.split_once("<N>")?;
        let digits = ident.strip_prefix(head)?.strip_suffix(tail)?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(r.since)
    })
}

/// The tables as the guide shows them.
pub fn tables() -> Vec<Table> {
    let t = |title: &str, intro: &str, rows: &[Row]| Table {
        title: title.into(),
        intro: intro.into(),
        rows: rows.to_vec(),
    };
    vec![
        t("Declaration lines", "Each is a real line comment, `// @<word> …`, one to a line. Anything else after `@` is refused at its line.", DECLARATIONS),
        t("Controls", "What a `@control` line names after the uniform. A control must fit its uniform's type.", CONTROLS),
        t("Control clauses", "After the label, each at most once, in any order.", CONTROL_CLAUSES),
        t("Formats", "For a `format` clause.", FORMATS),
        t("Glyphs", "For a `@glyph` line.", GLYPHS),
        t("Port clauses", "After a `@port` line's label, each at most once.", PORT_CLAUSES),
        t("Subtypes", "For an `accepts` clause.", SUBTYPES),
        t("Uniform types", "Beyond numbers and short vectors; each takes no range.", UNIFORM_TYPES),
        t("Default words", "The last word of a `@uniform` default.", DEFAULT_WORDS),
        t("Read-side names", "Names the read side gives the code. A source reads one only when it declares the version that introduced it. A function the source defines under the same name is its own.", READ_SIDE),
    ]
    .into_iter()
    .chain(field_tables())
    .collect()
}

/// The fields a `field` parameter picks, from the ledger: those a source may read, then the scalars a `scalar` field
/// picks among.
// The plan is unclear here; chose to list every field at version 1, because the ledger carries no grammar version for
// a field, so a source of an older version is never refused one.
fn field_tables() -> Vec<Table> {
    static KEPT: std::sync::OnceLock<Vec<Table>> = std::sync::OnceLock::new();
    KEPT.get_or_init(field_tables_once).clone()
}

fn field_tables_once() -> Vec<Table> {
    let mut out = Vec::new();
    let rows = |names: Vec<String>| -> Vec<Row> {
        names
            .into_iter()
            .map(|n| {
                let about = super::field_subtype(&n).map_or_else(
                    |_| "A scalar the ramps read.".to_owned(),
                    |s| format!("A {s:?} field.").to_lowercase(),
                );
                // Row words are `&'static str`: the ledger's names live for the program, so they are leaked, once (`KEPT`).
                let word: &'static str = Box::leak(n.into_boxed_str());
                Row {
                    word,
                    form: word,
                    about: Box::leak(about.into_boxed_str()),
                    since: 1,
                }
            })
            .collect()
    };
    if let Ok(names) = super::source_fields() {
        out.push(Table { title: "Fields".into(), intro: "What a `field` parameter picks, from the ledger. A new field appears here when the ledger gains it.".into(), rows: rows(names) });
    }
    if let Ok(names) = super::ramp_fields() {
        out.push(Table {
            title: "Scalar fields".into(),
            intro: "What a `field` parameter whose default ends in `scalar` picks among.".into(),
            rows: rows(names),
        });
    }
    out
}

/// The guide's reference section: the version, then each of `tables`, written from nothing but them.
pub fn reference_of(version: u32, tables: &[Table]) -> String {
    let mut out = format!("This build reads declaration grammar up to version {version}.\n");
    for t in tables {
        let _ = write!(
            out,
            "\n### {}\n\n{}\n\n| Word | Form | Meaning | Since |\n|---|---|---|---|\n",
            t.title, t.intro
        );
        for r in &t.rows {
            let _ = writeln!(
                out,
                "| `{}` | `{}` | {} | {} |",
                r.word,
                r.form.replace('|', "\\|"),
                r.about.replace('|', "\\|"),
                r.since
            );
        }
    }
    out
}

/// The guide's reference section for this build.
pub fn reference() -> String {
    reference_of(super::declare::VERSION, &tables())
}
