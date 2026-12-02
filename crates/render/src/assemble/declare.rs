//! What a node's own source says about it, for the editor: one comment line per declaration, beside the `@uniform`
//! and `@input` lines the assembler reads ([`super::Declaration::parse`]). A built-in's file and a custom's text are
//! read alike, so a custom that declares itself is drawn as a built-in is. A source selects from the fixed sets
//! below; it never carries UI code.
//!
//! ```text
//! // @version 1
//! // @name Outcome palette
//! // @group Colour
//! // @about One colour per outcome class, from the sample's state and detail.
//! // @maps outcome class [categorical]
//! // @glyph swatches "sRGB palette"
//! // @control swatch_set choice("sRGB palette", "OKLab-uniform") "Swatch set"
//! // @control bounded colour "bounded / nothing yet" in "sRGB palette" order 2
//! ```
//!
//! - `@name`, `@group`, `@about`, `@maps`: the rest of the line, trimmed, not empty, no `"`. `@maps` is what the
//!   node's input means and its scale; the editor writes it into its "maps … → …" line.
//! - `@glyph <glyph>`, one of [`Glyph`]'s words: `name`, `dropdown`, `swatches` (optionally `"<control group>"`,
//!   the colour controls of that group as chips, or of the group a choice naming it has chosen, else every colour
//!   control), `ramp`, `gradient` (the first gradient control) and `none`.
//! - `@control <uniform> <control> "<label>" [in "<group>"] [order <integer>]`, one per uniform at most, the uniform
//!   declared anywhere in the source by `@uniform`. The controls are [`Control`]'s: `slider` (a scalar with a range),
//!   `log_slider` (an `f32` whose range is above 0), `stepper` (`i32` or `u32`), `toggle` (`i32` or `u32`, range
//!   none or `[0, 1]`), `choice("a", "b", …)` (`i32` or `u32`, two names or more, range none or `[0, n − 1]`),
//!   `flags("a", …)` (`u32`, a name per bit from bit 0, 32 at most), `colour` (`vec3<f32>`, linear RGB), `angle` (`f32`,
//!   radians), `gradient(<stop>, …)` (`vec3<f32>`: it and each named `vec3<f32>` uniform, in order, are one gradient's
//!   stops, which take no control of their own), `fields` (a number per component) and `hidden` (not drawn: a value
//!   the host writes). `order` sorts the controls for display only; the uniform block keeps declaration order.
//! - Grammar version 2 (`// @version 2` first) adds to a `@control`, after its label, any of `in`, `order`, and
//!   `pair <uniform>` (this control is the low end of a pair whose high end is `<uniform>`'s control; the two stay
//!   ordered), `soft [<lo>, <hi>]` (the part of the uniform's range the control spans), `unit "<text>"` and
//!   `format fixed(<0-9>) | percent | scientific | whole`; the controls `list`, `lut`, `field` and `image`, and
//!   `gradient` with no stops, for a uniform of the types in [`super::params`]; and `@port <input> "<label>"
//!   [accepts <subtype> | …] [required | optional] [unit "<text>"]`, what an `@input` says about itself. The `@port`
//!   line is not code, as no declaration here is, so a label or a subtype edit changes no key.
//! - Grammar version 2 also lets a `@uniform` default end in a word: `any` (a `field` that may be swapped for one of
//!   the other kind), `scalar` (a `field` chosen among every scalar field a ramp reads) and `baked` (a value written
//!   into the code, no member of the block, read only as `uniforms.<name>.<word>`); and a line `//? when
//!   uniforms.<name>.<word>`, which is a plain comment to WGSL, keeps the line after it only where the word has a value.
//! - Grammar version 3 (`// @version 3` first) adds what a node's out-port reads as, the same things a field's
//!   description gives a field: `@symbol <text>` and `@unit <text>`, texts as `@name` is, and `@class <code> "<name>"`,
//!   one line per class of a categorical output, each code once. Like every declaration they are not code.
//! - `@id`, `@author`, `@licence`, `@node_version`: who the node is, for the shaders list and a saved stain's label,
//!   never for the picture. `@id <id>` is one to eight segments of `a`–`z`, `A`–`Z`, `0`–`9`, `_` and `-`, joined by
//!   `/`, at most [`ID_MAX`] bytes, no segment a Windows device name (`con`, `nul`, `com1`, …): never a path, so it
//!   cannot climb out of a folder (`..`), name a root, a drive or a device. A folder refuses a file whose id differs
//!   from an earlier file's only in case, which a case-insensitive disk would make one file. `@author` and `@licence` are texts as `@name` is. `@node_version` is the node's own
//!   version, one to four whole numbers joined by `.` (`2`, `1.4.0`), compared part by part ([`node_version_order`]).
//! - `@version <n>`: the grammar the source is written for, from 1; absent, it is 1. A build reads every version up to
//!   its own, [`VERSION`], and refuses a later one at its line, naming it, so a later grammar is recognised by its
//!   `@version` line and never misread. A later version may add words and controls; a word keeps its meaning.
//!
//! A declaration is a real line comment: a `// @` line inside a `/* … */` is that comment's text, read as nothing and
//! left as it is. An unknown word, control or glyph, a malformed line, a line given twice, a control naming no declared uniform or not
//! fitting its type, and a glyph with nothing to draw are refused with their line. These lines are not code: the
//! assembler places a source with them blanked ([`code_text`]) and the fragment and render keys hash it with them
//! removed ([`key_text`]), so editing one changes no picture and forces no recompile, and a source that only gains them
//! keeps its key.

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::grammar::{self, CONTROLS, FORMATS, GLYPHS, SUBTYPES};
use super::{Uniform, UniformType};
use crate::lex::{is_line_break, is_space, tokens, Tok};

/// The grammar version this build reads.
pub const VERSION: u32 = 3;

/// The longest `@id`, in bytes.
pub const ID_MAX: usize = 128;

/// The state glyph a node draws under its title.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    /// The node's name, as text.
    Name,
    /// The node's name on a dropdown's face.
    Dropdown,
    /// The colour controls as chips: those of the named control group, or every one.
    Swatches(Option<String>),
    /// A ramp from full to dark, what a brightness does.
    Ramp,
    /// The first gradient control's stops.
    Gradient,
    /// Nothing.
    None,
}

/// The control a uniform is edited with.
// The plan is unclear here; chose to add `flags` and `hidden` to the brief's set, because `class_mask` is a bit mask and
// a measured `u_range` is written by the host, not a person.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Slider,
    LogSlider,
    Stepper,
    Toggle,
    /// Named values, 0 first.
    Choice(Vec<String>),
    /// A name per bit, bit 0 first.
    Flags(Vec<String>),
    Colour,
    Angle,
    /// The other stops after this uniform, by uniform name.
    // The plan is unclear here; chose a gradient of `vec3` uniform stops, because that is what `ramp_lerp` and
    // `ramp_diverging` take; a node's custom-stop ramp is no uniform yet.
    // A gradient with no stop list is the control of a `gradient<N>` uniform, which holds its own stops.
    Gradient(Vec<String>),
    Fields,
    Hidden,
    /// A `list<T, N>` uniform: add, remove and edit items (grammar version 2).
    List,
    /// A `lut<N>` uniform: a curve drawn over `[0, 1]`.
    Curve,
    /// A `field` uniform: a pick from the fields a source reads.
    FieldPicker,
    /// An `image` uniform: a pick of an image.
    ImagePicker,
}

/// How a number control writes its value, a fixed set a source chooses from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// `n` decimals, 0 to 9.
    Fixed(u8),
    /// The value times 100 and a `%`.
    Percent,
    /// `1.5e-3`.
    Scientific,
    /// No decimals, rounded.
    Whole,
}

impl Format {
    fn parse(c: &mut Cursor) -> Result<Format, Refusal> {
        let word = c
            .word()
            .map_or_else(|| refuse(Check::Malformed, "expected a format"), Ok)?;
        if grammar::find(FORMATS, word).is_none() {
            return refuse(
                Check::Control,
                format!("`{word}` is no format: {}", grammar::list(FORMATS)),
            );
        }
        Ok(match word {
            "percent" => Format::Percent,
            "scientific" => Format::Scientific,
            "whole" => Format::Whole,
            "fixed" => {
                let n = c.list(|c| {
                    c.word()
                        .and_then(|w| w.parse::<u8>().ok())
                        .filter(|n| *n <= 9)
                        .map_or_else(|| refuse(Check::Malformed, "decimals are 0 to 9"), Ok)
                })?;
                match n[..] {
                    [n] => Format::Fixed(n),
                    _ => return refuse(Check::Malformed, "`fixed` takes one number of decimals"),
                }
            }
            other => {
                return refuse(
                    Check::Control,
                    format!("`{other}` is a row of the formats table the parser has no arm for"),
                )
            }
        })
    }
}

impl Control {
    /// The control's word.
    pub fn word(&self) -> &'static str {
        match self {
            Control::Slider => "slider",
            Control::LogSlider => "log_slider",
            Control::Stepper => "stepper",
            Control::Toggle => "toggle",
            Control::Choice(_) => "choice",
            Control::Flags(_) => "flags",
            Control::Colour => "colour",
            Control::Angle => "angle",
            Control::Gradient(_) => "gradient",
            Control::Fields => "fields",
            Control::Hidden => "hidden",
            Control::List => "list",
            Control::Curve => "lut",
            Control::FieldPicker => "field",
            Control::ImagePicker => "image",
        }
    }

    /// The control a uniform takes when its source declares none: a slider for a scalar with a range, number fields
    /// otherwise.
    pub fn default_for(u: &Uniform) -> Control {
        match u.ty {
            UniformType::Gradient(_) => return Control::Gradient(Vec::new()),
            UniformType::List { .. } => return Control::List,
            UniformType::Lut(_) => return Control::Curve,
            UniformType::Field => return Control::FieldPicker,
            UniformType::Image => return Control::ImagePicker,
            _ => {}
        }
        if u.ty.components() == 1 && u.range.is_some() {
            Control::Slider
        } else {
            Control::Fields
        }
    }
}

/// One `@control` line.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlLine {
    pub uniform: String,
    pub control: Control,
    pub label: String,
    pub group: Option<String>,
    // The plan is unclear here; chose display order only, a control without one at its uniform's place, because the
    // uniform block's layout must not move with a label.
    pub order: Option<i64>,
    /// The uniform this control's value may not exceed: the two are one low and high pair, and the editor keeps them
    /// ordered (grammar version 2).
    pub pair: Option<String>,
    /// The part of the uniform's range the control spans; a value may still be typed anywhere in the range.
    pub soft: Option<(f64, f64)>,
    /// The unit written after the value.
    pub unit: Option<String>,
    pub format: Option<Format>,
    /// Its line in the source, 1-based.
    pub line: usize,
}

/// One `@port` line: what an `@input` says about itself, kept off the `@input` line so that editing it changes no code
/// key (grammar version 2).
// The plan is unclear here; chose a line of its own, `@port`, for the label, subtypes, optionality and unit the brief
// puts on `@input`, because `@input` lines are hashed into the code key and a label edit must compile nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct PortLine {
    pub input: String,
    pub label: String,
    /// The subtypes it takes; empty for any.
    pub accepts: Vec<Accepts>,
    /// Whether the node works with nothing wired.
    pub optional: bool,
    pub unit: Option<String>,
    pub line: usize,
}

/// A field subtype a port takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Accepts {
    Scalar,
    Vector,
    Categorical,
    Position,
}

impl Accepts {
    pub fn word(self) -> &'static str {
        match self {
            Accepts::Scalar => "scalar",
            Accepts::Vector => "vector",
            Accepts::Categorical => "categorical",
            Accepts::Position => "position",
        }
    }
}

/// What a source declares about itself; each part `None` where it declares nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Described {
    pub version: Option<u32>,
    pub name: Option<String>,
    pub group: Option<String>,
    pub about: Option<String>,
    pub maps: Option<String>,
    /// The glyph and its line.
    pub glyph: Option<(Glyph, usize)>,
    pub controls: Vec<ControlLine>,
    pub ports: Vec<PortLine>,
    pub id: Option<String>,
    pub author: Option<String>,
    pub licence: Option<String>,
    pub node_version: Option<String>,
    /// The out-port's symbol (grammar version 3).
    pub symbol: Option<String>,
    /// The out-port's unit (grammar version 3).
    pub unit: Option<String>,
    /// A categorical out-port's classes, each its code and name, in declaration order (grammar version 3).
    pub classes: Vec<(u32, String)>,
}

/// A refusal's kind, each a check a test's control can lift ([`probe`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// A word after `@` that is no declaration.
    Word,
    /// A control word outside the fixed set.
    Control,
    /// A glyph word outside the fixed set, or a glyph with nothing to draw.
    Glyph,
    /// A line that does not parse, is given twice or names no declared uniform.
    Malformed,
    /// A control that does not fit its uniform.
    Fit,
    /// A grammar version this build does not read.
    Version,
    /// A `@uniform` of one of version 2's types (`gradient`, `list`, `lut`, `field`, `image`) with a bad size, default
    /// or place.
    Param,
    /// A `// @` line inside a block comment, which is comment text, not a declaration. Lifted, every line reads by its
    /// own text alone, as the controls' arm of the block-comment test.
    Comment,
    /// A read-side name of a later grammar version than the source declares.
    ReadSide,
    /// A read-side name the source defines itself, which is its own and no read-side name. Lifted, a definition is
    /// refused as a use is.
    OwnName,
}

/// A test's control's reach into the checks, on this thread only: one check lifted.
#[cfg(feature = "controls")]
pub mod probe {
    use std::cell::Cell;

    use super::Check;

    thread_local! {
        static LIFTED: Cell<Option<Check>> = const { Cell::new(None) };
    }

    /// `f` run with `check` lifted.
    pub fn without<T>(check: Check, f: impl FnOnce() -> T) -> T {
        let before = LIFTED.with(|l| l.replace(Some(check)));
        let out = f();
        LIFTED.with(|l| l.set(before));
        out
    }

    pub(super) fn lifted(check: Check) -> bool {
        LIFTED.with(|l| l.get() == Some(check))
    }
}

/// Whether `check` is applied.
pub(super) fn on(check: Check) -> bool {
    #[cfg(feature = "controls")]
    {
        !probe::lifted(check)
    }
    #[cfg(not(feature = "controls"))]
    {
        let _ = check;
        true
    }
}

/// A refusal at a line: its check and why.
pub(super) struct Refusal(pub Check, pub String);

fn refuse<T>(check: Check, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(check, why.into()))
}

/// Reads the declaration `word` (one of [`grammar::words`]) with the rest of its line `rest`, at `line`, into `out`.
pub(super) fn read(
    word: &str,
    rest: &str,
    line: usize,
    out: &mut Described,
    grammar: u32,
) -> Result<(), Refusal> {
    // Every declaration word is held to the version its table row says, here and nowhere else.
    if let Some(row) = grammar::find(grammar::DECLARATIONS, word) {
        needs(grammar, row.since, &format!("`@{word}`"))?;
    }
    let twice = |set: bool| {
        if set {
            refuse(Check::Malformed, format!("`@{word}` is given twice"))
        } else {
            Ok(())
        }
    };
    match word {
        "version" => {
            twice(out.version.is_some())?;
            let v: u32 = rest.trim().parse().ok().filter(|&v| v >= 1).map_or_else(
                || refuse(Check::Malformed, "a version is a whole number from 1"),
                Ok,
            )?;
            if v > VERSION {
                return refuse(
                    Check::Version,
                    format!(
                        "the source is written for declaration grammar {v}; this build reads up to {VERSION}"
                    ),
                );
            }
            out.version = Some(v);
        }
        "name" | "group" | "about" | "maps" | "author" | "licence" => {
            let slot = match word {
                "name" => &mut out.name,
                "group" => &mut out.group,
                "about" => &mut out.about,
                "author" => &mut out.author,
                "licence" => &mut out.licence,
                _ => &mut out.maps,
            };
            twice(slot.is_some())?;
            *slot = Some(text(rest)?);
        }
        "id" => {
            twice(out.id.is_some())?;
            out.id = Some(node_id(rest.trim()).map_err(|why| Refusal(Check::Malformed, why))?);
        }
        "node_version" => {
            twice(out.node_version.is_some())?;
            let v = rest.trim();
            if node_version_parts(v).is_none() {
                return refuse(
                    Check::Malformed,
                    "a node version is one to four whole numbers joined by `.`",
                );
            }
            out.node_version = Some(v.to_owned());
        }
        "glyph" => {
            twice(out.glyph.is_some())?;
            out.glyph = Some((glyph(rest)?, line));
        }
        "port" => out.ports.push(port(rest, line)?),
        "symbol" | "unit" => {
            let slot = if word == "symbol" {
                &mut out.symbol
            } else {
                &mut out.unit
            };
            twice(slot.is_some())?;
            *slot = Some(text(rest)?);
        }
        "class" => {
            let mut c = Cursor(rest);
            let code = c.word().and_then(|w| w.parse::<u32>().ok()).map_or_else(
                || refuse(Check::Malformed, "a class's code is a whole number"),
                Ok,
            )?;
            let name = c.quoted()?;
            if !c.done() {
                return refuse(
                    Check::Malformed,
                    "expected `<code> \"<name>\"` and nothing after",
                );
            }
            if out.classes.iter().any(|(k, _)| *k == code) {
                return refuse(Check::Malformed, format!("class {code} is given twice"));
            }
            out.classes.push((code, name));
        }
        _ => out.controls.push(control(rest, line, grammar)?),
    }
    Ok(())
}

/// `id` where it is a node id (`@id`), else why not.
pub fn node_id(id: &str) -> Result<String, String> {
    let segment = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    let parts: Vec<&str> = id.split('/').collect();
    if id.len() > ID_MAX || parts.len() > 8 || !parts.iter().all(|s| segment(s)) {
        return Err(format!(
            "an id is one to eight segments of `a`-`z`, `A`-`Z`, `0`-`9`, `_` and `-`, joined by `/`, at most {ID_MAX} bytes"
        ));
    }
    // An id becomes a file's name, and Windows opens a device for these names whatever follows them.
    let device = |s: &str| {
        matches!(s, "con" | "prn" | "aux" | "nul")
            || (s.len() == 4
                && (s.starts_with("com") || s.starts_with("lpt"))
                && matches!(s.as_bytes()[3], b'1'..=b'9'))
    };
    if let Some(d) = parts.iter().find(|s| device(s)) {
        return Err(format!(
            "`{d}` names a device on Windows, so no segment of an id is it"
        ));
    }
    Ok(id.to_owned())
}

/// A node version's parts, where `v` is one (`@node_version`).
fn node_version_parts(v: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = v
        .split('.')
        .map(|p| {
            (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect();
    parts.filter(|p| (1..=4).contains(&p.len()))
}

/// How node version `a` compares with `b`, part by part, a missing part 0 (`1.2` is `1.2.0`); `None` where either is
/// not one.
pub fn node_version_order(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let (a, b) = (node_version_parts(a)?, node_version_parts(b)?);
    let at = |p: &[u32], k: usize| p.get(k).copied().unwrap_or(0);
    Some(
        (0..4)
            .map(|k| at(&a, k).cmp(&at(&b, k)))
            .fold(std::cmp::Ordering::Equal, std::cmp::Ordering::then),
    )
}

/// A free text: the line's rest, trimmed, not empty, with no `"` or control character.
fn text(rest: &str) -> Result<String, Refusal> {
    let t = rest.trim();
    if t.is_empty() || t.contains('"') || t.chars().any(char::is_control) {
        return refuse(
            Check::Malformed,
            "a text is the rest of the line, not empty and with no `\"`",
        );
    }
    Ok(t.to_owned())
}

/// A cursor over a line's rest.
struct Cursor<'a>(&'a str);

impl<'a> Cursor<'a> {
    fn skip(&mut self) {
        self.0 = self.0.trim_start();
    }

    fn done(&mut self) -> bool {
        self.skip();
        self.0.is_empty()
    }

    /// A run of ASCII letters, digits and `_`.
    fn word(&mut self) -> Option<&'a str> {
        self.skip();
        let end = self
            .0
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(self.0.len());
        let (w, rest) = self.0.split_at(end);
        self.0 = rest;
        (!w.is_empty()).then_some(w)
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip();
        match self.0.strip_prefix(c) {
            Some(rest) => {
                self.0 = rest;
                true
            }
            None => false,
        }
    }

    /// A `"…"` string, not empty, with no control character.
    fn quoted(&mut self) -> Result<String, Refusal> {
        let bad = || refuse(Check::Malformed, "expected a `\"…\"` text, not empty");
        if !self.eat('"') {
            return bad();
        }
        let Some(end) = self.0.find('"') else {
            return bad();
        };
        let s = self.0[..end].trim();
        self.0 = &self.0[end + 1..];
        if s.is_empty() || s.chars().any(char::is_control) {
            return bad();
        }
        Ok(s.to_owned())
    }

    /// `(<item>, …)`, each read by `item`.
    fn list<T>(
        &mut self,
        mut item: impl FnMut(&mut Self) -> Result<T, Refusal>,
    ) -> Result<Vec<T>, Refusal> {
        if !self.eat('(') {
            return refuse(Check::Malformed, "expected `(` after the control");
        }
        let mut out = vec![item(self)?];
        while self.eat(',') {
            out.push(item(self)?);
        }
        if !self.eat(')') {
            return refuse(Check::Malformed, "expected `)` closing the list");
        }
        Ok(out)
    }
}

/// Refuses `what` where the source is written for a grammar before `since`: the later version's words say so first.
fn needs(grammar: u32, since: u32, what: &str) -> Result<(), Refusal> {
    if grammar < since && on(Check::Version) {
        return refuse(
            Check::Version,
            format!(
                "{what} is grammar version {since}: the source declares `// @version {since}` first"
            ),
        );
    }
    Ok(())
}

/// `<input> "<label>" [accepts <subtype> | …] [required | optional] [unit "<text>"]`.
fn port(rest: &str, line: usize) -> Result<PortLine, Refusal> {
    let mut c = Cursor(rest);
    let input = c
        .word()
        .and_then(|w| super::identifier(w).ok())
        .map_or_else(|| refuse(Check::Malformed, "expected the input's name"), Ok)?;
    let label = c.quoted()?;
    let (mut accepts, mut optional, mut unit) = (Vec::new(), None, None);
    while let Some(clause) = c.clone_word().map(str::to_owned) {
        c.word();
        if grammar::find(grammar::PORT_CLAUSES, &clause).is_none() {
            return refuse(
                Check::Malformed,
                format!(
                    "`{clause}` is no port clause: {}",
                    grammar::list(grammar::PORT_CLAUSES)
                ),
            );
        }
        match clause.as_str() {
            "accepts" => {
                if !accepts.is_empty() {
                    return refuse(Check::Malformed, "`accepts` is given twice");
                }
                loop {
                    let word = c.word().filter(|w| grammar::find(SUBTYPES, w).is_some());
                    let a = match word {
                        Some("scalar") => Accepts::Scalar,
                        Some("vector") => Accepts::Vector,
                        Some("categorical") => Accepts::Categorical,
                        Some("position") => Accepts::Position,
                        _ => {
                            return refuse(
                                Check::Malformed,
                                format!("a subtype is {}", grammar::list(SUBTYPES)),
                            )
                        }
                    };
                    if accepts.contains(&a) {
                        return refuse(Check::Malformed, "a subtype is named twice");
                    }
                    accepts.push(a);
                    if !c.eat('|') {
                        break;
                    }
                }
            }
            "required" | "optional" => {
                if optional.is_some() {
                    return refuse(Check::Malformed, "`required` or `optional`, once");
                }
                optional = Some(clause == "optional");
            }
            "unit" => {
                if unit.is_some() {
                    return refuse(Check::Malformed, "`unit` is given twice");
                }
                unit = Some(c.quoted()?);
            }
            _ => {
                return refuse(
                    Check::Malformed,
                    "expected `[accepts <subtype> | …] [required | optional] [unit \"<text>\"]` and nothing after",
                )
            }
        }
    }
    Ok(PortLine {
        input,
        label,
        accepts,
        optional: optional.unwrap_or(false),
        unit,
        line,
    })
}

fn glyph(rest: &str) -> Result<Glyph, Refusal> {
    let mut c = Cursor(rest);
    let word = c
        .word()
        .map_or_else(|| refuse(Check::Malformed, "expected a glyph"), Ok)?;
    if grammar::find(GLYPHS, word).is_none() {
        return refuse(
            Check::Glyph,
            format!("`{word}` is no glyph: {}", grammar::list(GLYPHS)),
        );
    }
    let g = match word {
        "name" => Glyph::Name,
        "dropdown" => Glyph::Dropdown,
        "swatches" if c.done() => Glyph::Swatches(None),
        "swatches" => Glyph::Swatches(Some(c.quoted()?)),
        "ramp" => Glyph::Ramp,
        "gradient" => Glyph::Gradient,
        "none" => Glyph::None,
        other => {
            return refuse(
                Check::Glyph,
                format!("`{other}` is a row of the glyphs table the parser has no arm for"),
            )
        }
    };
    if !c.done() {
        return refuse(Check::Malformed, "nothing may follow the glyph");
    }
    Ok(g)
}

fn control(rest: &str, line: usize, grammar: u32) -> Result<ControlLine, Refusal> {
    let mut c = Cursor(rest);
    let uniform = c
        .word()
        .and_then(|w| super::identifier(w).ok())
        .map_or_else(
            || refuse(Check::Malformed, "expected the uniform's name"),
            Ok,
        )?;
    let word = c
        .word()
        .map_or_else(|| refuse(Check::Malformed, "expected a control"), Ok)?;
    let names = |c: &mut Cursor| c.list(Cursor::quoted);
    // A word the table does not hold is refused whatever the match below reads, and one it holds is read as its row's
    // version says: the table is the grammar.
    let Some(row) = grammar::find(CONTROLS, word) else {
        return refuse(
            Check::Control,
            format!("`{word}` is no control: {}", grammar::list(CONTROLS)),
        );
    };
    needs(grammar, row.since, &format!("the `{word}` control"))?;
    let control = match word {
        "slider" => Control::Slider,
        "log_slider" => Control::LogSlider,
        "stepper" => Control::Stepper,
        "toggle" => Control::Toggle,
        "choice" => Control::Choice(names(&mut c)?),
        "flags" => Control::Flags(names(&mut c)?),
        "colour" => Control::Colour,
        "angle" => Control::Angle,
        "gradient" if c.clone_char() != Some('(') => {
            needs(grammar, 2, "a `gradient` control with no stops")?;
            Control::Gradient(Vec::new())
        }
        "gradient" => Control::Gradient(c.list(|c| {
            c.word()
                .and_then(|w| super::identifier(w).ok())
                .map_or_else(
                    || refuse(Check::Malformed, "a stop is a uniform's name"),
                    Ok,
                )
        })?),
        "fields" => Control::Fields,
        "hidden" => Control::Hidden,
        "list" | "lut" | "field" | "image" => match word {
            "list" => Control::List,
            "lut" => Control::Curve,
            "field" => Control::FieldPicker,
            _ => Control::ImagePicker,
        },
        other => {
            return refuse(
                Check::Control,
                format!("`{other}` is a row of the controls table the parser has no arm for"),
            )
        }
    };
    let label = c.quoted()?;
    let (mut group, mut order, mut pair, mut soft, mut unit, mut format) =
        (None, None, None, None, None, None);
    // The tail's clauses, each at most once, in any order.
    while let Some(clause) = c.clone_word().map(str::to_owned) {
        let twice = |set: bool| {
            if set {
                refuse(Check::Malformed, format!("`{clause}` is given twice"))
            } else {
                Ok(())
            }
        };
        c.word();
        if grammar::find(grammar::CONTROL_CLAUSES, &clause).is_none() {
            return refuse(
                Check::Malformed,
                format!(
                    "`{clause}` is no control clause: {}",
                    grammar::list(grammar::CONTROL_CLAUSES)
                ),
            );
        }
        match clause.as_str() {
            "in" => {
                twice(group.is_some())?;
                group = Some(c.quoted()?);
            }
            "order" => {
                twice(order.is_some())?;
                c.skip();
                let end = c.0.find(|ch: char| is_space(ch)).unwrap_or(c.0.len());
                order = Some(
                    c.0[..end]
                        .parse::<i64>()
                        .or_else(|_| refuse(Check::Malformed, "an order is a whole number"))?,
                );
                c.0 = &c.0[end..];
            }
            "pair" | "soft" | "unit" | "format" => {
                let since = grammar::find(grammar::CONTROL_CLAUSES, &clause).map_or(2, |r| r.since);
                needs(grammar, since, &format!("`{clause}`"))?;
                match clause.as_str() {
                    "pair" => {
                        twice(pair.is_some())?;
                        pair = Some(
                            c.word()
                                .and_then(|w| super::identifier(w).ok())
                                .map_or_else(
                                    || refuse(Check::Malformed, "`pair` names the uniform of the high end"),
                                    Ok,
                                )?,
                        );
                    }
                    "soft" => {
                        twice(soft.is_some())?;
                        soft = Some(c.range()?);
                    }
                    "unit" => {
                        twice(unit.is_some())?;
                        unit = Some(c.quoted()?);
                    }
                    _ => {
                        twice(format.is_some())?;
                        format = Some(Format::parse(&mut c)?);
                    }
                }
            }
            _ => {
                return refuse(
                    Check::Malformed,
                    "expected `[in \"<group>\"] [order <n>] [pair <u>] [soft [<lo>, <hi>]] [unit \"<u>\"] \
                     [format <f>]` and nothing after",
                )
            }
        }
    }
    if let Control::Choice(n) | Control::Flags(n) = &control {
        if (1..n.len()).any(|k| n[..k].contains(&n[k])) {
            return refuse(Check::Malformed, "a value is named twice");
        }
    }
    Ok(ControlLine {
        uniform,
        control,
        label,
        group,
        order,
        pair,
        soft,
        unit,
        format,
        line,
    })
}

impl Cursor<'_> {
    /// The next character, not taken.
    fn clone_char(&self) -> Option<char> {
        self.0.trim_start().chars().next()
    }

    /// `[<lo>, <hi>]`, `lo < hi`.
    fn range(&mut self) -> Result<(f64, f64), Refusal> {
        self.skip();
        let bad = || refuse(Check::Malformed, "a range is `[<lo>, <hi>]`, `lo < hi`");
        let Some(inner) = self.0.strip_prefix('[').and_then(|r| r.split_once(']')) else {
            return bad();
        };
        self.0 = inner.1;
        match super::numbers(inner.0).map_err(|_| ()).ok().as_deref() {
            Some(&[lo, hi]) if lo < hi => Ok((lo, hi)),
            _ => bad(),
        }
    }

    /// The next word, not taken.
    fn clone_word(&self) -> Option<&str> {
        Cursor(self.0).word()
    }
}

/// Checks `d`'s controls and glyph against the source's `uniforms`: each control names a declared uniform once and
/// fits it, a gradient's stops are its own, and the glyph has something to draw. A refusal carries its line.
pub(super) fn check(
    d: &Described,
    uniforms: &[Uniform],
    inputs: &[super::Input],
) -> Result<(), (usize, Refusal)> {
    let find = |name: &str| uniforms.iter().find(|u| u.name == name);
    for (k, c) in d.controls.iter().enumerate() {
        let at = |r: Refusal| (c.line, r);
        let Some(u) = find(&c.uniform) else {
            if on(Check::Malformed) {
                return Err(at(Refusal(
                    Check::Malformed,
                    format!("no `@uniform {}` is declared", c.uniform),
                )));
            }
            continue;
        };
        if on(Check::Malformed) && d.controls[..k].iter().any(|o| o.uniform == c.uniform) {
            return Err(at(Refusal(
                Check::Malformed,
                format!("`{}` has a control already", c.uniform),
            )));
        }
        if on(Check::Fit) {
            fits(c, u, &find).map_err(|why| at(Refusal(Check::Fit, why)))?;
            relates(c, u, &d.controls, &find).map_err(|why| at(Refusal(Check::Fit, why)))?;
        }
        if let Control::Gradient(stops) = &c.control {
            for s in stops.iter().filter(|s| **s != c.uniform) {
                if on(Check::Malformed) && d.controls.iter().any(|o| &o.uniform == s) {
                    return Err(at(Refusal(
                        Check::Malformed,
                        format!("the stop `{s}` has a control of its own"),
                    )));
                }
                let earlier = d.controls[..k]
                    .iter()
                    .any(|o| matches!(&o.control, Control::Gradient(t) if t.contains(s)));
                if on(Check::Malformed) && earlier {
                    return Err(at(Refusal(
                        Check::Malformed,
                        format!("the stop `{s}` is a stop of another gradient"),
                    )));
                }
            }
        }
    }
    for (k, p) in d.ports.iter().enumerate() {
        let at = |why: String| (p.line, Refusal(Check::Malformed, why));
        if on(Check::Malformed) && !inputs.iter().any(|i| i.name == p.input) {
            return Err(at(format!("no `@input {}` is declared", p.input)));
        }
        if on(Check::Malformed) && d.ports[..k].iter().any(|o| o.input == p.input) {
            return Err(at(format!("`{}` has a `@port` already", p.input)));
        }
    }
    if let Some((g, line)) = &d.glyph {
        let colour_in = |group: &Option<String>| {
            d.controls
                .iter()
                .any(|c| c.control == Control::Colour && (group.is_none() || &c.group == group))
        };
        let empty = match g {
            Glyph::Swatches(group) => !colour_in(group),
            Glyph::Gradient => !d
                .controls
                .iter()
                .any(|c| matches!(c.control, Control::Gradient(_))),
            _ => false,
        };
        if empty && on(Check::Glyph) {
            return Err((
                *line,
                Refusal(
                    Check::Glyph,
                    "the glyph has nothing to draw: no control of its kind".into(),
                ),
            ));
        }
    }
    Ok(())
}

/// Whether control `c` fits its uniform `u`; `find` finds a gradient's stops.
fn fits<'u>(
    c: &ControlLine,
    u: &Uniform,
    find: &dyn Fn(&str) -> Option<&'u Uniform>,
) -> Result<(), String> {
    use UniformType::{Vec3, F32, I32, U32};
    let whole = matches!(u.ty, I32 | U32);
    let ok = match &c.control {
        Control::Slider => u.ty.components() == 1 && u.range.is_some(),
        Control::LogSlider => u.ty == F32 && u.range.is_some_and(|(lo, _)| lo > 0.0),
        Control::Stepper => whole,
        Control::Toggle => whole && u.range.is_none_or(|r| r == (0.0, 1.0)),
        Control::Choice(n) => {
            whole && n.len() >= 2 && u.range.is_none_or(|r| r == (0.0, (n.len() - 1) as f64))
        }
        Control::Flags(n) => u.ty == U32 && n.len() <= 32,
        Control::Colour => u.ty == Vec3,
        Control::Angle => u.ty == F32,
        Control::Gradient(stops) if stops.is_empty() => matches!(u.ty, UniformType::Gradient(_)),
        Control::List => matches!(u.ty, UniformType::List { .. }),
        Control::Curve => matches!(u.ty, UniformType::Lut(_)),
        Control::FieldPicker => u.ty == UniformType::Field,
        Control::ImagePicker => u.ty == UniformType::Image,
        Control::Gradient(stops) => {
            u.ty == Vec3
                && stops.iter().enumerate().all(|(k, s)| {
                    s != &u.name && !stops[..k].contains(s) && find(s).is_some_and(|v| v.ty == Vec3)
                })
        }
        Control::Fields | Control::Hidden => {
            !matches!(
                u.ty,
                UniformType::Field | UniformType::Image | UniformType::Gradient(_)
            ) || c.control == Control::Hidden
        }
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`{}` does not fit `{}`, a {}{}",
            c.control.word(),
            u.name,
            u.ty.wgsl(),
            u.range
                .map_or(String::new(), |(lo, hi)| format!(" in [{lo}, {hi}]"))
        ))
    }
}

/// Whether control `c`'s `pair`, `soft`, `unit` and `format` fit its uniform `u`: each is for a control of one number;
/// a pair is two of one type, the second with no pair of its own, its default in order; a soft range lies inside the
/// uniform's own.
fn relates<'u>(
    c: &ControlLine,
    u: &Uniform,
    all: &[ControlLine],
    find: &dyn Fn(&str) -> Option<&'u Uniform>,
) -> Result<(), String> {
    let number = matches!(
        c.control,
        Control::Slider | Control::LogSlider | Control::Stepper | Control::Angle | Control::Fields
    ) && u.ty.components() == 1;
    for (word, set) in [
        ("pair", c.pair.is_some()),
        ("soft", c.soft.is_some()),
        ("unit", c.unit.is_some()),
        ("format", c.format.is_some()),
    ] {
        if set && !number {
            return Err(format!(
                "`{word}` is for a control of one number; `{}` is a {} control of a {}",
                u.name,
                c.control.word(),
                u.ty.wgsl()
            ));
        }
    }
    if let Some((lo, hi)) = c.soft {
        let Some((rlo, rhi)) = u.range else {
            return Err(format!("`soft` needs a range on `{}`", u.name));
        };
        if lo < rlo || hi > rhi {
            return Err(format!(
                "the soft range [{lo}, {hi}] is not inside [{rlo}, {rhi}]"
            ));
        }
    }
    if let Some(other) = &c.pair {
        let Some(o) = find(other).filter(|o| o.name != u.name) else {
            return Err(format!("`pair {other}` is no other declared uniform"));
        };
        let theirs = all.iter().find(|l| &l.uniform == other);
        if o.ty != u.ty || o.ty.components() != 1 {
            return Err(format!("`{other}` is not a number of `{}`'s type", u.name));
        }
        if theirs.is_none_or(|t| t.pair.is_some()) {
            return Err(format!(
                "`{other}` needs a control of its own, and no `pair` of its own: the pair is the low end naming the high"
            ));
        }
        if all
            .iter()
            .any(|l| l.pair.as_deref() == Some(other) && l.uniform != u.name)
        {
            return Err(format!("`{other}` is the high end of another pair"));
        }
        if u.default[0] > o.default[0] {
            return Err(format!(
                "the default of `{}` is above `{other}`'s: a pair's low end is not above its high end",
                u.name
            ));
        }
    }
    Ok(())
}

/// The byte offsets in `source` where a real line comment starts, a `//` that WGSL reads as one: never one inside a
/// block comment, whose text it is.
pub(super) fn line_comments(source: &str) -> BTreeSet<usize> {
    let (toks, _) = tokens(source);
    toks.into_iter()
        .filter(|&(t, start, _)| t == Tok::Comment && source[start..].starts_with("//"))
        .map(|(_, start, _)| start)
        .collect()
}

/// The text after `// @` of `line`, a slice of `source`, where its leading WGSL white space is followed by a real line
/// comment (`comments`, [`line_comments`]) opening `// @`. Don't read a line by its own text alone: inside a
/// `/* … */` it is comment text, and blanking it would drop the `*/` it may hold, so the code after it.
pub(super) fn declaration_rest<'s>(
    source: &str,
    line: &'s str,
    comments: &BTreeSet<usize>,
) -> Option<&'s str> {
    let text = line.trim_start_matches(is_space);
    let at = text.as_ptr() as usize - source.as_ptr() as usize;
    if on(Check::Comment) && !comments.contains(&at) {
        return None;
    }
    text.strip_prefix("// @")
}

/// Whether `line`, a slice of `source`, is a declaration this module reads: a real line comment `// @<word>` with
/// `<word>` one of [`grammar::words`].
fn declares(source: &str, line: &str, comments: &BTreeSet<usize>) -> bool {
    declaration_rest(source, line, comments).is_some_and(|rest| {
        let word = rest.split(char::is_whitespace).next().unwrap_or(rest);
        grammar::words().any(|w| w == word)
    })
}

/// The first read-side name in `source`'s code that a later grammar than `grammar` introduced, with its 1-based line
/// and why. A source is read as the version it declares, so a name added later is not silently available to it.
pub(super) fn read_side(source: &str, grammar: u32) -> Option<(usize, String)> {
    if !on(Check::ReadSide) {
        return None;
    }
    let code = code_text(source);
    // A function the source defines under such a name is its own: a source of an older version may already have one.
    let own = super::defined_functions(&code).unwrap_or_default();
    let (toks, _) = tokens(&code);
    toks.into_iter()
        .filter(|&(t, _, _)| t == Tok::Ident)
        .find_map(|(_, start, end)| {
            let name = &code[start..end];
            if on(Check::OwnName) && own.iter().any(|o| o == name) {
                return None;
            }
            let since = grammar::read_side_since(name).filter(|&since| since > grammar)?;
            let before = &code[..start];
            let mut line = 1;
            let mut prev = '\0';
            for c in before.chars() {
                if is_line_break(c) && !(prev == '\r' && c == '\n') {
                    line += 1;
                }
                prev = c;
            }
            Some((
                line,
                format!(
                    "`{name}` is read by grammar version {since}: the source declares `// @version {since}` first"
                ),
            ))
        })
}

/// `source` with each line this module reads blanked, its line breaks kept, so a line number naga reports is the
/// source's: the text the assembler places.
pub fn code_text(source: &str) -> Cow<'_, str> {
    strip(source, true)
}

/// `source` with each line this module reads removed, its line break with it: the text the fragment key hashes. A
/// source that gains or loses only such lines keeps its key, and one that never had any is returned as it is.
pub fn key_text(source: &str) -> Cow<'_, str> {
    strip(source, false)
}

/// `source` with each declaring line blanked, keeping its line break where `keep`, else removed with it.
// The plan is unclear here; chose to remove the lines for the key but blank them for assembly, so an existing source
// keeps its key and naga's line numbers stay the author's.
fn strip(source: &str, keep: bool) -> Cow<'_, str> {
    let comments = line_comments(source);
    let mut out = String::new();
    let mut rest = source;
    let mut found = false;
    while !rest.is_empty() {
        let end = rest.find(is_line_break).unwrap_or(rest.len());
        let (line, tail) = rest.split_at(end);
        let brk = match tail.chars().next() {
            None => 0,
            Some(_) if tail.starts_with("\r\n") => 2,
            Some(ch) => ch.len_utf8(),
        };
        if !declares(source, line, &comments) {
            out.push_str(line);
            out.push_str(&tail[..brk]);
        } else {
            found = true;
            if keep {
                out.push_str(&tail[..brk]);
            }
        }
        rest = &tail[brk..];
    }
    if found {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(source)
    }
}
