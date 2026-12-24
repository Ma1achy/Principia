//! The one assembler (render contract Part 2; lowering contract Part 2, Part 3a): a stain graph lowers to one fragment
//! source, `[prelude][node functions][shade()]`. Built-in, debug and custom occupants all reach it as WGSL text through
//! [`assemble`], the one entry point; there is no second compile path (REQ-RENDER-010).
//!
//! **The graph** ([`Stain`]) is a list of nodes in an order where every wire runs forward, so it is acyclic by
//! construction. It is typed and general: any number of sources, maps, combiners, constants and maths, reroutes, and one
//! `OUT`. A wire carries a field, a colour or a value; a value is accepted wherever a colour is, as grey, and nothing
//! else converts. A wire that does not fit its port is a problem on the node ([`Stain::problems`]), and the assembler
//! reads that port as unwired, so every graph renders. Its canonical form ([`Stain::canonical`]) is what the fragment key
//! hashes and what is assembled: the nodes `OUT` reads, a reroute passed over, in depth-first order. The engine's
//! stain-graph type (`engine::stain`) lowers to it.
//!
//! **The slot functions** each occupant defines, by [`Shape`]: `fn source(ctx: Ctx) -> Field`; a map's
//! `fn colour(ctx: Ctx) -> vec3<f32>` (linear RGB), `fn value(ctx: Ctx) -> f32` (nominal [0, 1]),
//! `fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32>` or `fn measure(ctx: Ctx, rgb: vec3<f32>) -> f32`; a combiner's
//! `fn combine(ctx: Ctx) -> vec3<f32>`; a constant's `fn number(ctx: Ctx) -> f32` or `fn swatch(ctx: Ctx) ->
//! vec3<f32>`; a maths node's `fn math(ctx: Ctx) -> f32` or `fn compose(ctx: Ctx) -> vec3<f32>`. The compiled module
//! is checked against them. `OUT` has no occupant: it is `shade()`'s return. Every wired input reaches the node as
//! `ctx.inputs[k]`, a field as it is, a colour as `vec4(rgb, 0)` and a value, which stands for a grey, as
//! `vec4(v, v, v, 0)`; `ctx.input_count` is how many are wired. An occupant reads the read-side `SimState` by plain
//! member access, `ctx.sample.ftle`, at every tier (lowering Part 3a), and its uniforms as `uniforms.<name>`, declared in
//! the file's header ([`Declaration`]; gui_state_contract §3). It reads the pixel's post-flip UV as `ctx.screen.uv` and
//! its sample's quad-local coordinate and quad as `ctx.quad.uv`, `ctx.quad.centre` and `ctx.quad.half_width`
//! (colour_composition §3's lanes; deep_zoom §1's c and h), which `shade_at`'s caller fills from the raster and the
//! per-quad frames, its quad's `RenderQuad` metadata as the rest of `ctx.quad`, its within-tile coordinate as
//! `ctx.tile.uv`, and its sample's chart classification as `ctx.validity.forbidden`, which `shade_at`'s caller fills
//! from the chart, CPU-side.
//!
//! **Identity.** A node whose occupant is None, a map one of whose inputs is absent, or a combiner or maths node with
//! nothing wired, is the identity: it leaves no value, and what reads it reads an absent input. An `OUT` with nothing
//! behind it draws the flat mid-grey OKLab (0.6, 0, 0), and a combiner skips an absent input. So every graph renders.
//!
//! **The fallback** (render_gui_spec §13; REQ-RENDER-072). A node list that is no graph ([`Stain::new`] refuses it)
//! still renders: [`assemble_or_fallback`] gives it the defined fallback, the same template with no node function and
//! a `shade()` that returns one flat error tint ([`codegen::fallback`]), and the reason it was refused. The walk is
//! the one walk: the fallback is its `shade()` with no node to visit, never a second path (REQ-RENDER-010; R-814).
//!
//! **The read side (R-378).** The assembler derives the stain's field set from its IR ([`field_set`]), every member
//! of the read-side `SimState` the live nodes read, the word as `word` or as only the components `word.x` … `word.w`
//! it reads, and generates the unpack layer and read side at its tier for that set through
//! `ledger::gen::read::assemble`, never the checked-in full-fill `read_side.wgsl`. A field `sample_read` does not
//! fill reads 0, a plausible value with no validity signal, so [`assemble_reading`] refuses a stain that reads a field
//! its set misses. Nothing a node writes may name the stored buffers or `sample_read` (R-343).
//!
//! **Two variants (R-41's baked variants; R-467 D5, R-470 G4; REQ-COL-108, REQ-COL-109).** A stain assembles as a
//! presentation view, the default ([`assemble`]), or as View › Debug view ([`assemble_view`] with [`View::Debug`]), the
//! render's own debug-view flag, which its caller sets from `RenderState`'s `debug_view`. The debug variant adds one arm
//! after the walk ([`DEBUG_ARM`]): the hatch for a pixel the chart classifies as not a system, the NaN / Inf style for a
//! non-finite sample, `debug_invalid` for any other failure, every system pixel as the stain draws it, each counted
//! into [`DEBUG_COUNTS_GROUP`]'s storage buffer for the legend's "Debug" key. The presentation variant has no arm and no
//! flag bit: its `note_non_finite()`, the hook a node calls where it reads a non-finite value, does nothing.

use std::collections::{BTreeSet, HashMap};
use std::fmt::{self, Write as _};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::codegen;
use crate::colour::combine::MID_GREY_L;
use crate::lex::{lines, tokens, Tok};
use crate::loops;
use ledger::gen::{self as generate, prelude, read};
use ledger::schema::{Entry, Scale, Word};
use naga::valid::{Capabilities, FunctionInfo, ModuleInfo, ValidationFlags, Validator};
use naga::{Block, Expression, Function, Handle, Module, Statement, TypeInner};

pub use ledger::gen::read::Tier;

/// The colour-space maps the prelude lacks, linear sRGB → OKLab and the maps built on it (dd_colouring §3.1;
/// render_gui_spec §10.1), hand-written; they follow the prelude at assembly, so every node may call them.
const COLOUR_SPACE: &str = include_str!("../shaders/wgsl/lib/colour_space.wgsl");

/// The presentation layer, hand-written; it follows the prelude at assembly (render contract Part 5).
const PRESENT: &str = include_str!("../shaders/wgsl/lib/present.wgsl");

/// The compactions and ramps of the field ramp (dd_colouring §3.6; colour_composition §1.2), hand-written; they follow
/// the prelude at assembly, so every node may call them (TASK-M7-05).
const COMPACTION: &str = crate::colour::field_ramp::COMPACTION_WGSL;
const RAMP: &str = crate::colour::field_ramp::RAMP_WGSL;

/// The drift views' presentation, `dbg_drift` and `dbg_suspect` (render contract Part 5; TASK-M3-05), hand-written;
/// it calls the compactions and ramps, so it follows them at assembly.
pub const DRIFT: &str = include_str!("../shaders/wgsl/lib/drift.wgsl");

/// The categorical palettes and the categorical filter (colour_composition §1.4; dd_colouring §3.7), hand-written;
/// they follow the presentation layer at assembly, whose Okabe–Ito table they read, so every node may call them
/// (TASK-M7-08).
const PALETTE: &str = crate::colour::palette::WGSL;

/// The functions generated stain code calls by name, after the palettes (`stain_lib.wgsl`).
const STAIN_LIB: &str = crate::colour::stain_lib::WGSL;

/// The most inputs a node takes, the length of `ctx.inputs`: a combiner or a maths node takes up to this many.
pub const MAX_INPUTS: usize = 8;

/// Names a node may not write: the stored buffers and the read side's readers of them (R-343, R-378), `ic_read` and
/// each `ic_read_<member>` too (RQ-227), and the debug view's counts and its note (REQ-COL-109), which only its arm
/// writes.
const RESERVED: [&str; 6] = [
    "simstate_buffer",
    "word_buffer",
    "sample_read",
    "ic_buffer",
    "debug_counts",
    "debug_non_finite",
];

/// View › Debug view's arm (R-467 D5, R-470 G4; REQ-COL-109), the debug variant's one addition:
/// `debug_view(forbidden, sample, frag_xy, rgb)` over the stain's colour, `note_non_finite()`, and the counts' storage buffer at [`DEBUG_COUNTS_GROUP`]. Its CPU
/// twin is [`crate::debug_view`].
pub const DEBUG_ARM: &str = include_str!("../shaders/wgsl/stain/debug_view.wgsl");

/// The presentation variant's `note_non_finite()`: nothing (R-470 G4: no debug arm).
const PRESENTATION_HOOK: &str = "
// The presentation variant notes nothing: it has no debug arm (R-470 G4), and draws a non-finite value as the stain's
// invalid treatment does, `#141418` by default (R-467).
fn note_non_finite() {}
";

/// The debug variant's counts' bind group and binding (REQ-COL-109): `array<atomic<u32>, 3>`, read-write storage, the
/// pixels drawn in "forbidden (chart)", "decode or sim failure" and "NaN / Inf", in that order. Group 3, past the
/// harness's three (applied per R-369: the corpus gives the counts no binding).
pub const DEBUG_COUNTS_GROUP: u32 = 3;
pub const DEBUG_COUNTS_BINDING: u32 = 0;

/// Which variant a stain assembles to (R-41; R-467 D5, R-470 G4): a presentation view, or View › Debug view, the
/// render's debug-view flag, which its caller sets from `RenderState`'s `debug_view`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    /// A presentation view: no debug arm (REQ-COL-108).
    #[default]
    Presentation,
    /// View › Debug view: the arm [`DEBUG_ARM`] over the stain (REQ-COL-109).
    Debug,
}

/// The read side's `ICDescriptor` reader, and the prefix of its per-member readers (RQ-227).
const IC_READ: &str = "ic_read";

// ── The graph's vocabulary ───────────────────────────────────────────────────────────────────────────────────────

/// A node kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A read-side field, no inputs.
    Source,
    /// One input into a colour or a value, by the mode its occupant is.
    Map,
    /// Colours or values into a colour.
    Combiner,
    /// A number or a colour, no inputs.
    Constant,
    /// Values into a value, or into a colour (compose).
    Math,
    /// A bend point: its input, unchanged.
    Reroute,
    /// The image: the one node with no output.
    Out,
}

impl Kind {
    /// The kind's name, as the canonical form writes it.
    pub const fn name(self) -> &'static str {
        match self {
            Kind::Source => "source",
            Kind::Map => "map",
            Kind::Combiner => "combiner",
            Kind::Constant => "constant",
            Kind::Math => "math",
            Kind::Reroute => "reroute",
            Kind::Out => "out",
        }
    }

    /// The shapes an occupant of this kind may have.
    pub const fn shapes(self) -> &'static [Shape] {
        match self {
            Kind::Source => &[Shape::Source],
            Kind::Map => &[Shape::Colour, Shape::Value, Shape::Recolour, Shape::Measure],
            Kind::Combiner => &[Shape::Combine],
            Kind::Constant => &[Shape::Number, Shape::Swatch],
            Kind::Math => &[Shape::Math, Shape::Compose],
            Kind::Reroute | Kind::Out => &[],
        }
    }

    /// Whether the kind's occupants are optional: None is the identity.
    pub const fn takes_occupant(self) -> bool {
        !self.shapes().is_empty()
    }
}

/// What an occupant is: the one slot function it defines, which says what it takes and what it gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    /// `source(ctx) -> Field`.
    Source,
    /// A field into a colour: `colour(ctx) -> vec3<f32>`.
    Colour,
    /// A field into a value: `value(ctx) -> f32`.
    Value,
    /// A colour into a colour: `recolour(ctx, rgb) -> vec3<f32>`.
    Recolour,
    /// A colour into a value: `measure(ctx, rgb) -> f32`.
    Measure,
    /// Colours or values into a colour: `combine(ctx) -> vec3<f32>`.
    Combine,
    /// A number: `number(ctx) -> f32`.
    Number,
    /// A colour: `swatch(ctx) -> vec3<f32>`.
    Swatch,
    /// Values into a value: `math(ctx) -> f32`.
    Math,
    /// Values into a colour: `compose(ctx) -> vec3<f32>`.
    Compose,
}

impl Shape {
    /// Every shape, in the order a text that defines two is refused by.
    pub const ALL: [Shape; 10] = [
        Shape::Source,
        Shape::Colour,
        Shape::Value,
        Shape::Recolour,
        Shape::Measure,
        Shape::Combine,
        Shape::Number,
        Shape::Swatch,
        Shape::Math,
        Shape::Compose,
    ];

    /// The function an occupant of this shape defines.
    pub const fn function(self) -> &'static str {
        match self {
            Shape::Source => "source",
            Shape::Colour => "colour",
            Shape::Value => "value",
            Shape::Recolour => "recolour",
            Shape::Measure => "measure",
            Shape::Combine => "combine",
            Shape::Number => "number",
            Shape::Swatch => "swatch",
            Shape::Math => "math",
            Shape::Compose => "compose",
        }
    }

    /// The kind whose occupant this is.
    pub const fn kind(self) -> Kind {
        match self {
            Shape::Source => Kind::Source,
            Shape::Colour | Shape::Value | Shape::Recolour | Shape::Measure => Kind::Map,
            Shape::Combine => Kind::Combiner,
            Shape::Number | Shape::Swatch => Kind::Constant,
            Shape::Math | Shape::Compose => Kind::Math,
        }
    }

    /// The type on the node's out-port.
    pub const fn output(self) -> PortType {
        match self {
            Shape::Source => PortType::Field,
            Shape::Colour | Shape::Recolour | Shape::Combine | Shape::Swatch | Shape::Compose => {
                PortType::Vec3
            }
            Shape::Value | Shape::Measure | Shape::Number | Shape::Math => PortType::F32,
        }
    }

    /// The slot function's parameter and result types, as [`header`] normalises them.
    fn signature(self) -> (&'static [&'static str], &'static str) {
        match self {
            Shape::Source => (&["Ctx"], "vec4<f32>"),
            Shape::Colour | Shape::Combine | Shape::Swatch | Shape::Compose => {
                (&["Ctx"], "vec3<f32>")
            }
            Shape::Value | Shape::Number | Shape::Math => (&["Ctx"], "f32"),
            Shape::Recolour => (&["Ctx", "vec3<f32>"], "vec3<f32>"),
            Shape::Measure => (&["Ctx", "vec3<f32>"], "f32"),
        }
    }

    /// Whether the node's first in-port is a colour, ahead of its field inputs.
    pub const fn takes_colour(self) -> bool {
        matches!(self, Shape::Recolour | Shape::Measure)
    }

    /// Whether the node reads its inputs only through `ctx.inputs` and so takes any number of them.
    pub const fn variadic(self) -> bool {
        matches!(self, Shape::Combine | Shape::Math | Shape::Compose)
    }
}

/// A wire-carried type: a ctx field, a colour (linear RGB) or a value (nominal [0, 1]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortType {
    Field,
    Vec3,
    F32,
}

impl PortType {
    /// Whether an in-port of this type takes a wire out of a `from` port: the same type, or a value into a colour, as
    /// grey. Nothing else converts.
    pub const fn takes(self, from: PortType) -> bool {
        matches!(
            (self, from),
            (PortType::Field, PortType::Field)
                | (PortType::Vec3, PortType::Vec3 | PortType::F32)
                | (PortType::F32, PortType::F32)
        )
    }
}

/// A `field` port's subtype (render_gui_spec Part II §3): a tag the inspector reads, never a wire gate (§6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subtype {
    Scalar,
    Vector,
    Categorical,
}

/// What occupies a node (render contract Part 2: custom is an occupant, not a kind).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Occupant {
    /// The identity (colour_composition §4.1; render_gui_spec §13); `OUT`'s only occupant.
    None,
    /// The built-in source of a read-side field, by its member name (render_gui_spec Part II §3.1: "which ctx field").
    Field(String),
    /// A shipped source, by its name in its slot (`registry::Entry::name`): `pass_through`, `debug/generated/state`.
    Named(String),
    /// A custom occupant's WGSL, as written.
    Custom(String),
}

// ── The declaration format (gui_state_contract §3; REQ-GEN-027) ──────────────────────────────────────────────────

pub mod declare;
pub mod grammar;
pub mod matters;
pub mod params;

pub use declare::{code_text, key_text, Control, ControlLine, Described, Glyph, Pictogram};

/// A uniform's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UniformType {
    F32,
    I32,
    U32,
    Vec2,
    Vec3,
    Vec4,
    /// `gradient<N>`: two to `N` stops, positions and colours ([`params`]).
    Gradient(u8),
    /// `list<T, N>`: up to `N` items of `width` numbers each.
    List {
        width: u8,
        max: u8,
    },
    /// `lut<N>`: `N` numbers sampled over `[0, 1]`.
    Lut(u16),
    /// `field`: a read-side field the node's code reads, chosen by the stain.
    Field,
    /// `image`: an image's handle.
    Image,
}

impl UniformType {
    /// The word of [`grammar::UNIFORM_TYPES`] a non-numeric parameter type is written with; a number
    /// type is `""`.
    pub fn word(self) -> &'static str {
        match self {
            UniformType::Gradient(_) => "gradient",
            UniformType::List { .. } => "list",
            UniformType::Lut(_) => "lut",
            UniformType::Field => "field",
            UniformType::Image => "image",
            _ => "",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "f32" => UniformType::F32,
            "i32" => UniformType::I32,
            "u32" => UniformType::U32,
            "vec2<f32>" => UniformType::Vec2,
            "vec3<f32>" => UniformType::Vec3,
            "vec4<f32>" => UniformType::Vec4,
            _ => return None,
        })
    }

    /// The type as WGSL writes it.
    pub fn wgsl(self) -> String {
        if let Some(name) = params::struct_name(self) {
            return name;
        }
        self.scalar_wgsl().to_owned()
    }

    const fn scalar_wgsl(self) -> &'static str {
        match self {
            UniformType::F32 => "f32",
            UniformType::I32 => "i32",
            UniformType::U32 => "u32",
            UniformType::Vec2 => "vec2<f32>",
            UniformType::Vec3 => "vec3<f32>",
            UniformType::Vec4 => "vec4<f32>",
            UniformType::Image | UniformType::Field => "u32",
            UniformType::Gradient(_) | UniformType::List { .. } | UniformType::Lut(_) => "",
        }
    }

    /// Its number of components; a new type's value has no fixed number, so 0.
    pub const fn components(self) -> usize {
        match self {
            UniformType::Gradient(_)
            | UniformType::List { .. }
            | UniformType::Lut(_)
            | UniformType::Field
            | UniformType::Image => 0,
            UniformType::F32 | UniformType::I32 | UniformType::U32 => 1,
            UniformType::Vec2 => 2,
            UniformType::Vec3 => 3,
            UniformType::Vec4 => 4,
        }
    }

    /// Whether `v` is a value of a component of this type: an integer in range for `i32` and `u32`; for an `f32`
    /// component, a number that rounds to a finite `f32`, as a WGSL `f32` literal does, so nothing beyond `f32::MAX`
    /// but its rounding: `1e39` is refused, and `3.4028235e38`, `f32::MAX` as Rust writes it, is `f32::MAX`.
    fn holds(self, v: f64) -> bool {
        match self {
            UniformType::I32 => {
                v.fract() == 0.0 && (-2_147_483_648.0..=2_147_483_647.0).contains(&v)
            }
            UniformType::U32 => v.fract() == 0.0 && (0.0..=4_294_967_295.0).contains(&v),
            // `as` rounds to nearest, and to infinity past f32::MAX's rounding interval.
            _ => (v as f32).is_finite(),
        }
    }
}

/// One `uniformSchema` entry: `// @uniform <name>: <type> = <default> [<lo>, <hi>]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Uniform {
    pub name: String,
    pub ty: UniformType,
    /// One value per component.
    pub default: Vec<f64>,
    /// The control's range, scalar types only.
    pub range: Option<(f64, f64)>,
    /// A `field` that may be swapped for a field of the other kind, a vector for a scalar: its code reads it with
    /// `as_field`, which fits either. Written `= <field> any`.
    pub any_kind: bool,
    /// A `field` chosen among every scalar field a ramp reads ([`ramp_fields`]), with its validity, not among the fields
    /// a source reads. Written `= <field> scalar`.
    pub scalars: bool,
    /// Written into the code where the node is made, never bound: a `field` always is, and any other uniform written
    /// `= <default> baked`. Its value reaches the code only through the words of [`params::specialise`], so choosing
    /// another is another code.
    pub baked: bool,
}

impl Uniform {
    /// Whether the uniform is written into the code rather than bound in the node's block.
    pub fn is_baked(&self) -> bool {
        self.baked || self.ty == UniformType::Field
    }

    /// The fields a `field` uniform chooses among, by their place in its value.
    pub fn field_names(&self) -> Result<Vec<String>, AssembleError> {
        if self.scalars {
            ramp_fields()
        } else {
            source_fields()
        }
    }

    /// Whether `value` is a value of this uniform: one number per component, each of the type, within the range.
    pub fn admits(&self, value: &[f64]) -> bool {
        if self.scalars {
            return value.len() == 1
                && value[0].fract() == 0.0
                && value[0] >= 0.0
                && ramp_fields().is_ok_and(|f| (value[0] as usize) < f.len());
        }
        if let Some(ok) = params::admits(self.ty, value) {
            // A field is swapped for one of its default's kind, a vector for a vector and a scalar for a scalar: the
            // code that reads it does not change with it.
            return ok
                && (self.ty != UniformType::Field
                    || self.any_kind
                    || self
                        .default
                        .first()
                        .is_some_and(|&d| params::same_field_kind(d, value[0])));
        }
        value.len() == self.ty.components()
            && value.iter().all(|&v| {
                self.ty.holds(v) && self.range.is_none_or(|(lo, hi)| (lo..=hi).contains(&v))
            })
    }
}

/// One field input: `// @input <name> [<lo>, <hi>]`, the bracket its `inputDomains` entry, inherited when absent.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: String,
    pub domain: Option<(f64, f64)>,
}

/// An occupant's declarations: its `uniformSchema`, its field inputs with their `inputDomains`, and what it says about
/// itself for the editor ([`declare`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declaration {
    pub uniforms: Vec<Uniform>,
    pub inputs: Vec<Input>,
    pub described: Described,
}

impl Declaration {
    /// The declarations in `source`: each line whose text, leading WGSL white space (`is_space`) removed, starts
    /// `// @` as a real line comment, not inside a block comment, its lines split at WGSL's line breaks (`lines`), where
    /// naga ends the declaration's comment. The text
    /// before `//` is WGSL source, so its white space is WGSL's, not Unicode's. Any word after `@` but `uniform`,
    /// `input` and [`grammar::words`] is refused, as is a malformed line, a name declared twice, or a control or glyph
    /// [`declare`] refuses.
    pub fn parse(source: &str) -> Result<Declaration, AssembleError> {
        let mut out = Declaration::default();
        let all = lines(source);
        let comments = declare::line_comments(source);
        for (k, line) in all.iter().enumerate() {
            let Some(rest) = declare::declaration_rest(source, line, &comments) else {
                continue;
            };
            let bad = |why: &str| AssembleError::Declaration {
                line: k + 1,
                why: format!("`{}`: {why}", line.trim()),
            };
            let (word, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            match word {
                "uniform" => match uniform(rest) {
                    Ok(u) => out.uniforms.push(u),
                    Err(why) => return Err(bad(&why)),
                },
                "input" => out.inputs.push(input(rest).map_err(|w| bad(&w))?),
                w if grammar::words().any(|x| x == w) => {
                    match declare::read(w, rest, k + 1, &mut out.described) {
                        Err(declare::Refusal(why)) => return Err(bad(&why)),
                        Ok(()) => continue,
                    }
                }
                _ => {
                    return Err(bad(&format!(
                        "a declaration is `@{}`",
                        grammar::DECLARATIONS
                            .iter()
                            .map(|r| r.word)
                            .collect::<Vec<_>>()
                            .join("`, `@")
                    )))
                }
            }
            let names: Vec<&str> = match word {
                "uniform" => out.uniforms.iter().map(|u| u.name.as_str()).collect(),
                _ => out.inputs.iter().map(|i| i.name.as_str()).collect(),
            };
            if names[..names.len() - 1].contains(names.last().unwrap_or(&"")) {
                return Err(bad("the name is declared twice"));
            }
            let block: Vec<Uniform> = out
                .uniforms
                .iter()
                .filter(|u| !u.is_baked())
                .cloned()
                .collect();
            let size = crate::pipeline_cache::block_layout(&block).1;
            if word == "uniform" && size > params::BLOCK_MAX {
                return Err(bad(&format!(
                    "the uniforms take {size} bytes; a node's block is at most {}",
                    params::BLOCK_MAX
                )));
            }
        }
        declare::check(&out.described, &out.uniforms, &out.inputs).map_err(
            |(line, declare::Refusal(why))| AssembleError::Declaration {
                line,
                why: format!("`{}`: {why}", all[line - 1].trim()),
            },
        )?;
        Ok(out)
    }
}

/// `<name>: <type> = <default>` then an optional `[<lo>, <hi>]`; the non-numeric types ([`params`]) read
/// their default as their own text, and take no range.
fn uniform(rest: &str) -> Result<Uniform, String> {
    let (rest, baked) = match rest.trim_end().strip_suffix(" baked") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let (name, rest) = rest.split_once(':').ok_or("no `:` after the name")?;
    let name = identifier(name)?;
    if let Some(ty) = params::parse_type(rest.split_once('=').map_or(rest, |(t, _)| t))? {
        let (_, default) = rest.split_once('=').ok_or("no `=` before the default")?;
        let any_kind = ty == UniformType::Field && default.trim_end().ends_with(" any");
        let scalars = ty == UniformType::Field && default.trim_end().ends_with(" scalar");
        let default = if any_kind {
            default.trim_end().trim_end_matches("any")
        } else if scalars {
            default.trim_end().trim_end_matches("scalar")
        } else {
            default
        };
        let default = if scalars {
            let name = default.trim();
            let at = ramp_fields()
                .map_err(|e| e.to_string())?
                .iter()
                .position(|f| f == name)
                .ok_or_else(|| format!("`{name}` is no scalar field a ramp reads"))?;
            vec![at as f64]
        } else {
            params::parse_default(ty, default)?
        };
        let u = Uniform {
            name,
            ty,
            default,
            range: None,
            any_kind,
            scalars,
            baked,
        };
        if !u.admits(&u.default) {
            return Err(format!(
                "the default is not a value of the type: {}",
                params::why_not(ty, &u.default)
            ));
        }
        return Ok(u);
    }
    let (ty, rest) = rest.split_once('=').ok_or("no `=` before the default")?;
    let ty =
        UniformType::parse(ty.trim()).ok_or("the type is not f32, i32, u32 or vec2/3/4<f32>")?;
    let rest = rest.trim();
    let (default, rest) = match rest.strip_prefix('(') {
        Some(inner) => {
            let (list, rest) = inner.split_once(')').ok_or("an unclosed `(`")?;
            (numbers(list)?, rest)
        }
        None => {
            let end = rest.find(['[', ' ']).unwrap_or(rest.len());
            (vec![number(&rest[..end])?], &rest[end..])
        }
    };
    let range = bracket(rest)?;
    let u = Uniform {
        name,
        ty,
        default,
        range,
        any_kind: false,
        scalars: false,
        baked,
    };
    if u.range.is_some() && ty.components() > 1 {
        return Err("a range is for a scalar uniform".into());
    }
    if !u.admits(&u.default) {
        return Err("the default is not a value of the type within the range".into());
    }
    Ok(u)
}

/// `<name>` then an optional `[<lo>, <hi>]`.
fn input(rest: &str) -> Result<Input, String> {
    let rest = rest.trim();
    let end = rest.find(['[', ' ']).unwrap_or(rest.len());
    Ok(Input {
        name: identifier(&rest[..end])?,
        domain: bracket(&rest[end..])?,
    })
}

/// An optional `[<lo>, <hi>]` with `lo < hi`, and nothing after it.
fn bracket(rest: &str) -> Result<Option<(f64, f64)>, String> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    let inner = rest
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .ok_or("expected `[<lo>, <hi>]` and nothing after it")?;
    match numbers(inner)?[..] {
        [lo, hi] if lo < hi => Ok(Some((lo, hi))),
        _ => Err("a range is two numbers, `lo < hi`".into()),
    }
}

fn numbers(list: &str) -> Result<Vec<f64>, String> {
    list.split(',').map(number).collect()
}

/// A WGSL decimal literal, unsuffixed, finite: Rust's `f64` syntax, whose only words, `inf`, `infinity` and `nan`, are
/// not finite.
fn number(s: &str) -> Result<f64, String> {
    let s = s.trim();
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err(format!("`{s}` is not a number")),
    }
}

/// An ASCII WGSL identifier (gui_state_contract §3): an ASCII letter or `_`, then ASCII letters, digits or `_`; not
/// `_` alone and not beginning `__`, which WGSL does not take as identifiers.
fn identifier(s: &str) -> Result<String, String> {
    let s = s.trim();
    let mut chars = s.chars();
    let ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && s != "_"
        && !s.starts_with("__");
    if ok {
        Ok(s.to_owned())
    } else {
        Err(format!("`{s}` is not a name"))
    }
}

// ── Occupants and wires ───────────────────────────────────────────────────────────────────────────────────────────

/// The WGSL types of the read-side members a built-in source may read (lowering Part 3a): the scalars, `f32`, `u32`
/// and `bool`, and the vector `vec3<f32>`, which a `Field` carries in `.xyz` (render_gui_spec Part II §3, §5: the
/// shape n̂ source).
const SOURCE_TYPES: [&str; 4] = ["f32", "u32", "bool", "vec3<f32>"];

/// The read-side fields a built-in source may read: the scalar members, `f32`, `u32` or `bool`, and the vector
/// members, `vec3<f32>` (lowering Part 3a; render_gui_spec Part II §5).
pub fn source_fields() -> Result<Vec<String>, AssembleError> {
    let (words, entries) = ledger()?;
    Ok(read::members(words, entries)
        .into_iter()
        .filter(|m| SOURCE_TYPES.contains(&m.wgsl))
        .map(|m| m.name)
        .collect())
}

/// Every scalar field a field ramp reads, in the ledger's order: the members of the read side and of the initial
/// conditions and the word, each as [`crate::colour::field_ramp::ScalarField`] reads it with its validity.
pub fn ramp_fields() -> Result<Vec<String>, AssembleError> {
    static KEPT: OnceLock<Vec<String>> = OnceLock::new();
    if let Some(k) = KEPT.get() {
        return Ok(k.clone());
    }
    let (_, entries) = ledger()?;
    let names: Vec<String> = entries
        .iter()
        .filter(|e| crate::colour::field_ramp::ScalarField::payload(e.name).is_ok())
        .map(|e| e.name.to_owned())
        .collect();
    Ok(KEPT.get_or_init(|| names).clone())
}

/// The subtype of a built-in source's field (render_gui_spec Part II §5: "picking the field sets the out-port's
/// subtype"): vector for a `vec3<f32>`; categorical for a `bool` or a field the ledger scales as categorical or as a
/// flag (dd_generation_root §3.8 `scale`); scalar otherwise; or the field is none.
pub fn field_subtype(field: &str) -> Result<Subtype, AssembleError> {
    let (_, entries) = ledger()?;
    let wgsl = field_type(field)?;
    let scale = entries.iter().find(|e| e.name == field).map(|e| e.scale);
    Ok(match (wgsl, scale) {
        ("vec3<f32>", _) => Subtype::Vector,
        ("bool", _) | (_, Some(Scale::Categorical(_) | Scale::Flag)) => Subtype::Categorical,
        _ => Subtype::Scalar,
    })
}

/// The shape of the occupant text `text` in a node of `kind`: the one slot function among `kind`'s shapes it defines.
pub fn shape_of(kind: Kind, text: &str) -> Result<Shape, AssembleError> {
    let defined = defined_functions(text)?;
    let found: Vec<Shape> = kind
        .shapes()
        .iter()
        .copied()
        .filter(|s| defined.iter().any(|d| d == s.function()))
        .collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(AssembleError::Slot(format!(
            "a {} occupant defines one of {}",
            kind.name(),
            kind.shapes()
                .iter()
                .map(|s| format!("`fn {}`", s.function()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
        _ => Err(AssembleError::Slot(format!(
            "a {} occupant defines one slot function; this defines {}",
            kind.name(),
            found
                .iter()
                .map(|s| format!("`fn {}`", s.function()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// The shape `occupant` gives a node of `kind`, `None` for the identity.
pub fn occupant_shape(kind: Kind, occupant: &Occupant) -> Result<Option<Shape>, AssembleError> {
    occupant_source(kind, occupant)?
        .map(|t| shape_of(kind, &t))
        .transpose()
}

/// The WGSL `occupant` gives a node of `kind`, or `None` for the identity: a shipped source's file, named by id from
/// the registry (`registry::named`), and a custom's text alike, a field's source generated from its field. An
/// occupant the kind does not take, or a name no file gives the kind, is refused.
pub fn occupant_source(kind: Kind, occupant: &Occupant) -> Result<Option<String>, AssembleError> {
    let refuse = |what: &str| {
        Err(AssembleError::Occupant(format!(
            "a {} node does not take {what}",
            kind.name()
        )))
    };
    match (kind, occupant) {
        (Kind::Out | Kind::Reroute, Occupant::None) => Ok(None),
        (Kind::Out | Kind::Reroute, _) => refuse("an occupant"),
        (_, Occupant::None) => Ok(None),
        (Kind::Source, Occupant::Field(f)) => {
            field_type(f)?;
            let shipped = crate::registry::named(Kind::Source, FIELD_SOURCE)
                .map_err(|e| AssembleError::Occupant(e.to_string()))?;
            let at = shipped.source.find(FIELD_DEFAULT).ok_or_else(|| {
                AssembleError::Occupant(format!("`{FIELD_SOURCE}` declares no `{FIELD_DEFAULT}`"))
            })?;
            let mut text = shipped.source.clone();
            text.replace_range(
                at..at + FIELD_DEFAULT.len(),
                &format!("// @uniform field: field = {f} any"),
            );
            Ok(Some(text))
        }
        (_, Occupant::Field(_)) => refuse("a field: only a source does"),
        (_, Occupant::Named(id)) => crate::registry::named(kind, id)
            .map(|e| Some(e.source.clone()))
            .map_err(|e| AssembleError::Occupant(e.to_string())),
        (_, Occupant::Custom(text)) => {
            shape_of(kind, text)?;
            Ok(Some(text.clone()))
        }
    }
}

/// The shipped source of a read-side field, and the line of it that holds the field it defaults to.
const FIELD_SOURCE: &str = "field";
const FIELD_DEFAULT: &str = "// @uniform field: field = state any";

/// `text` of a node with the declaration `d`, each baked uniform written into its code as it defaults, the only value a
/// node can have where nothing chose another ([`params::specialise`]).
fn at_defaults(text: String, d: &Declaration) -> Result<String, AssembleError> {
    let baked: Vec<&Uniform> = d.uniforms.iter().filter(|u| u.is_baked()).collect();
    if baked.is_empty() {
        return Ok(text);
    }
    params::specialise(&text, &baked, &|u| u.default.clone())
}

/// The code `occupant` runs in a node of `kind` where no stain chose a field: [`occupant_source`] with each `field`
/// uniform written in as its default.
pub fn occupant_code(kind: Kind, occupant: &Occupant) -> Result<Option<String>, AssembleError> {
    let Some(text) = occupant_source(kind, occupant)? else {
        return Ok(None);
    };
    let d = declaration_of(kind, Some(&text))?;
    at_defaults(text, &d).map(Some)
}

/// Whether `a` and `b` are the same code: the same tokens, comments and white space aside, so one that differs only
/// in a label draws the same picture.
pub fn same_code(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Option<Vec<String>> {
        Some(
            lex(s)
                .ok()?
                .into_iter()
                .filter(|t| !matches!(t.0, Tok::Comment | Tok::Space))
                .map(|(_, x, y)| s[x..y].to_owned())
                .collect(),
        )
    };
    matches!((words(a), words(b)), (Some(x), Some(y)) if x == y)
}

/// A built-in source's field's WGSL type, or the field is none.
fn field_type(field: &str) -> Result<&'static str, AssembleError> {
    let (words, entries) = ledger()?;
    read::members(words, entries)
        .into_iter()
        .find(|m| m.name == field && SOURCE_TYPES.contains(&m.wgsl))
        .map(|m| m.wgsl)
        .ok_or_else(|| AssembleError::Occupant(format!("`{field}` is no field a source reads")))
}

/// `occupant`'s declarations in a node of `kind`, checked against the kind: a source, a constant and a combiner declare
/// no field input; a map declares one to [`MAX_INPUTS`] (one that declares none has one, `field`, its domain
/// inherited); a maths node declares the inputs it takes, or none where it takes any number; an occupant the kind does
/// not take is refused.
pub fn declaration(kind: Kind, occupant: &Occupant) -> Result<Declaration, AssembleError> {
    declaration_of(kind, occupant_source(kind, occupant)?.as_deref())
}

/// [`declaration`] of a node of `kind` whose occupant's text is `source`, `None` for the identity.
fn declaration_of(kind: Kind, source: Option<&str>) -> Result<Declaration, AssembleError> {
    let declared = declaration_of_text(kind, source)?;
    if matches!(kind, Kind::Combiner | Kind::Math | Kind::Constant)
        && declared.uniforms.iter().any(|u| u.ty == UniformType::Field)
    {
        return Err(AssembleError::Occupant(format!(
            "a {} node has no context to read a field from: it declares no `field` uniform",
            kind.name()
        )));
    }
    Ok(declared)
}

fn declaration_of_text(kind: Kind, source: Option<&str>) -> Result<Declaration, AssembleError> {
    let Some(source) = source else {
        let mut d = Declaration::default();
        if kind == Kind::Map {
            d.inputs.push(default_input());
        }
        return Ok(d);
    };
    let mut d = Declaration::parse(source)?;
    // A field is written into each `uniforms.<name>` read, so a node that reads its uniforms any other way (whole, or
    // through a pointer) cannot hold one.
    if d.uniforms.iter().any(|u| u.ty == UniformType::Field)
        && matters::without_uniforms(source, &[], "").is_none()
    {
        return Err(AssembleError::Occupant(
            "a node with a `field` uniform reads its uniforms only as `uniforms.<name>`".into(),
        ));
    }
    let shape = shape_of(kind, source)?;
    if kind == Kind::Map && d.inputs.is_empty() {
        d.inputs.push(default_input());
    }
    let most = match shape {
        Shape::Source | Shape::Number | Shape::Swatch | Shape::Combine => 0,
        _ => MAX_INPUTS,
    };
    if d.inputs.len() > most {
        return Err(AssembleError::Occupant(format!(
            "a {} node takes at most {most} input(s); this occupant declares {}",
            kind.name(),
            d.inputs.len()
        )));
    }
    Ok(d)
}

fn default_input() -> Input {
    Input {
        name: "field".into(),
        domain: None,
    }
}

/// The in-ports of a node of `kind` whose occupant has the shape `shape` (`None` for the identity) and `declaration`,
/// in order, `given` of them where the node takes any number: a map's colour first where it takes one, then its field
/// inputs; a combiner's colours or values; a maths node's values; `OUT`'s one colour; a reroute's one, of any type.
pub fn in_ports(
    kind: Kind,
    shape: Option<Shape>,
    declaration: &Declaration,
    given: usize,
) -> Vec<PortType> {
    let declared = declaration.inputs.len();
    match (kind, shape) {
        (Kind::Source | Kind::Constant, _) => Vec::new(),
        (Kind::Map, Some(s)) => {
            let fields = vec![PortType::Field; declared];
            if s.takes_colour() {
                [vec![PortType::Vec3], fields].concat()
            } else {
                fields
            }
        }
        (Kind::Map, None) => vec![PortType::Field],
        (Kind::Combiner, _) => vec![PortType::Vec3; if declared > 0 { declared } else { given }],
        (Kind::Math, Some(Shape::Compose)) => {
            vec![PortType::F32; if declared > 0 { declared } else { 3 }]
        }
        (Kind::Math, _) => vec![PortType::F32; if declared > 0 { declared } else { given }],
        (Kind::Out, _) => vec![PortType::Vec3],
        (Kind::Reroute, _) => vec![PortType::Field],
    }
}

/// The type on a node's out-port, `None` for `OUT` and for the identity, whose output is absent.
pub fn out_type(kind: Kind, shape: Option<Shape>) -> Option<PortType> {
    match (kind, shape) {
        (Kind::Out, _) => None,
        (Kind::Source, _) => Some(PortType::Field),
        (_, Some(s)) => Some(s.output()),
        (Kind::Combiner, None) => Some(PortType::Vec3),
        (Kind::Map | Kind::Constant | Kind::Math | Kind::Reroute, None) => None,
    }
}

/// Whether a wire out of a `from` out-port may feed an in-port of type `port` of a `to` node: the types agree, a
/// value being accepted as grey where a colour is; a reroute takes any. A wire that fails this is a problem on the
/// node it enters, not a refusal ([`Stain::problems`]).
pub fn check_wire(from: PortType, to: Kind, port: PortType) -> Result<(), AssembleError> {
    if to == Kind::Reroute || port.takes(from) {
        return Ok(());
    }
    Err(AssembleError::Wire(format!(
        "a {from:?} out-port cannot feed a {port:?} in-port of a {} node",
        to.name()
    )))
}

/// Whether in-port `port` of an occupant with `declaration` is a field input whose `@port` line accepts a value too.
pub fn takes_value(declaration: &Declaration, shape: Option<Shape>, port: usize) -> bool {
    let skip = usize::from(shape.is_some_and(Shape::takes_colour));
    port.checked_sub(skip)
        .and_then(|k| declaration.inputs.get(k))
        .is_some_and(|input| {
            declaration
                .described
                .ports
                .iter()
                .any(|p| p.input == input.name && p.accepts.contains(&declare::Accepts::Value))
        })
}

// ── The graph ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// One node: its kind, its occupant, and the node feeding each in-port, by position, `None` where absent.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Node {
    pub kind: Kind,
    pub occupant: Occupant,
    pub inputs: Vec<Option<usize>>,
}

/// A wire that does not fit its port: the assembler reads that port as unwired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub node: usize,
    pub port: usize,
    /// The type the in-port takes and the type that arrived.
    pub wants: PortType,
    pub got: PortType,
}

/// A stain graph the assembler takes, checked at construction ([`Stain::new`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Stain {
    nodes: Vec<Node>,
    declarations: Vec<Declaration>,
    /// Each node's occupant's text, read once at construction: what is declared, keyed and assembled is one text.
    texts: Vec<Option<String>>,
    /// Each node's shape, `None` for a node with no occupant.
    shapes: Vec<Option<Shape>>,
    problems: Vec<Problem>,
}

impl Stain {
    /// `nodes` as a stain, or why not: an occupant its kind does not take or a malformed declaration; a node whose
    /// inputs are not its in-ports; a wire that runs backward (from a later node or itself, so a cycle cannot be
    /// written); or other than one `OUT`. A wire that breaks the port types is no refusal: it is a [`Problem`], and its
    /// port reads as unwired.
    pub fn new(nodes: Vec<Node>) -> Result<Stain, AssembleError> {
        let mut declarations = Vec::new();
        let mut texts = Vec::new();
        let mut shapes = Vec::new();
        let mut problems = Vec::new();
        let mut types: Vec<Option<PortType>> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let text = occupant_source(n.kind, &n.occupant)?;
            let d = declaration_of(n.kind, text.as_deref())?;
            let shape = match (&text, n.kind) {
                (Some(t), Kind::Source) => {
                    shape_of(n.kind, t)?;
                    Some(Shape::Source)
                }
                (Some(t), _) => Some(shape_of(n.kind, t)?),
                (None, _) => None,
            };
            let ports = in_ports(n.kind, shape, &d, n.inputs.len());
            if ports.len() != n.inputs.len() {
                return Err(AssembleError::Wire(format!(
                    "node {i} ({}) has {} in-port(s); {} input(s) given",
                    n.kind.name(),
                    ports.len(),
                    n.inputs.len()
                )));
            }
            for (k, (&port, input)) in ports.iter().zip(&n.inputs).enumerate() {
                let Some(j) = *input else { continue };
                if j >= i {
                    return Err(AssembleError::Cycle(format!(
                        "node {i} reads node {j}: every wire runs forward, so the graph is acyclic"
                    )));
                }
                let Some(got) = types[j] else { continue };
                let value = got == PortType::F32 && takes_value(&d, shape, k);
                if !value && check_wire(got, n.kind, port).is_err() {
                    problems.push(Problem {
                        node: i,
                        port: k,
                        wants: port,
                        got,
                    });
                }
            }
            // A reroute gives the type that arrives at it.
            let out = match n.kind {
                Kind::Reroute => n.inputs.first().copied().flatten().and_then(|j| types[j]),
                kind => out_type(kind, shape),
            };
            types.push(out);
            // The text made at the defaults declares what its block holds: a line a `//? when` hid declares nothing.
            let made = text.clone().map(|t| at_defaults(t, &d)).transpose()?;
            let d = if made == text {
                d
            } else {
                declaration_of(n.kind, made.as_deref())?
            };
            texts.push(made);
            declarations.push(d);
            shapes.push(shape);
        }
        let outs = nodes.iter().filter(|n| n.kind == Kind::Out).count();
        if outs != 1 {
            return Err(AssembleError::Singleton(format!(
                "a stain has one out node; this one has {outs}"
            )));
        }
        Ok(Stain {
            nodes,
            declarations,
            texts,
            shapes,
            problems,
        })
    }

    /// The nodes, in order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The declarations of node `i`'s occupant.
    pub fn declaration(&self, i: usize) -> &Declaration {
        &self.declarations[i]
    }

    /// Node `i`'s occupant's WGSL as written, `None` for the identity: the code its key hashes and it assembles.
    pub fn text(&self, i: usize) -> Option<&str> {
        self.texts[i].as_deref()
    }

    /// Node `i`'s shape, `None` for a node with no occupant.
    pub fn shape(&self, i: usize) -> Option<Shape> {
        self.shapes[i]
    }

    /// The wires that do not fit their ports.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    fn out(&self) -> usize {
        self.nodes
            .iter()
            .position(|n| n.kind == Kind::Out)
            .unwrap_or(0)
    }

    /// The node that feeds in-port `k` of node `i`: past reroutes, and none where the port is unwired, its wire is a
    /// problem, or what feeds it is the identity.
    fn feeder(&self, i: usize, k: usize, identity: &[bool]) -> Option<usize> {
        let mut at = self.nodes[i].inputs.get(k).copied().flatten()?;
        if self.problems.iter().any(|p| p.node == i && p.port == k) {
            return None;
        }
        while self.nodes[at].kind == Kind::Reroute {
            at = self.nodes[at].inputs.first().copied().flatten()?;
        }
        (!identity[at]).then_some(at)
    }

    /// Whether each node is the identity: its occupant None, a map with an input absent (a recolour or measure: its colour absent), a fixed-arity maths node with an input absent, a
    /// combiner or a variadic maths node with every input absent, or a reroute with nothing behind it.
    fn identity(&self) -> Vec<bool> {
        let mut out: Vec<bool> = Vec::with_capacity(self.nodes.len());
        for (i, n) in self.nodes.iter().enumerate() {
            let live: Vec<bool> = (0..n.inputs.len())
                .map(|k| self.feeder(i, k, &out).is_some())
                .collect();
            let is = match n.kind {
                Kind::Out => false,
                Kind::Constant => n.occupant == Occupant::None,
                Kind::Source => n.occupant == Occupant::None,
                Kind::Reroute => !live.first().copied().unwrap_or(false),
                _ if n.occupant == Occupant::None => true,
                // A recolour or measure needs its colour; its field inputs are optional, read as absent where unwired.
                Kind::Map if self.shapes[i].is_some_and(Shape::takes_colour) => !live[0],
                Kind::Map => live.iter().any(|l| !l),
                Kind::Combiner => !live.iter().any(|&l| l),
                Kind::Math => {
                    if self.declarations[i].inputs.is_empty()
                        && self.shapes[i] != Some(Shape::Compose)
                    {
                        !live.iter().any(|&l| l)
                    } else {
                        live.iter().any(|l| !l)
                    }
                }
            };
            out.push(is);
        }
        out
    }

    /// The live nodes, those `OUT` reads through, past reroutes and the identity, in depth-first order: each node after
    /// the nodes that feed it, `OUT` last. Also each node's live feeders by in-port, `None` where absent; a node that
    /// takes any number of inputs lists only the present ones.
    fn walk(&self) -> (Vec<usize>, Vec<Vec<Option<usize>>>) {
        let identity = self.identity();
        let feeders: Vec<Vec<Option<usize>>> = (0..self.nodes.len())
            .map(|i| {
                let all: Vec<Option<usize>> = (0..self.nodes[i].inputs.len())
                    .map(|k| self.feeder(i, k, &identity))
                    .collect();
                if matches!(self.nodes[i].kind, Kind::Combiner | Kind::Math)
                    && self.declarations[i].inputs.is_empty()
                {
                    all.into_iter().filter(Option::is_some).collect()
                } else {
                    all
                }
            })
            .collect();
        let mut order = Vec::new();
        let mut seen = vec![false; self.nodes.len()];
        let out = self.out();
        // Iterative post-order: wires run forward, so a node's feeders have lower positions.
        let mut stack = vec![(out, 0usize)];
        seen[out] = true;
        while let Some((i, k)) = stack.pop() {
            match feeders[i].iter().flatten().nth(k).copied() {
                Some(j) => {
                    stack.push((i, k + 1));
                    if !seen[j] {
                        seen[j] = true;
                        stack.push((j, 0));
                    }
                }
                None => order.push(i),
            }
        }
        (order, feeders)
    }

    /// The canonical form (lowering contract Part 5; render contract Part 3): the live nodes, those `OUT` depends on
    /// with the identity and the reroutes dropped, each after the nodes that feed it, `OUT` last, each wired by
    /// position. The order the nodes were given in is not in it.
    pub fn canonical(&self) -> Canonical {
        let (order, feeders) = self.walk();
        let at = |i: usize| order.iter().position(|&o| o == i);
        let mut nodes: Vec<Node> = Vec::with_capacity(order.len());
        for &i in &order {
            let n = &self.nodes[i];
            nodes.push(Node {
                kind: n.kind,
                occupant: n.occupant.clone(),
                inputs: feeders[i].iter().map(|j| j.and_then(at)).collect(),
            });
        }
        let declarations = order
            .iter()
            .map(|&i| self.declarations[i].clone())
            .collect();
        let texts = order.iter().map(|&i| self.texts[i].clone()).collect();
        let shapes = order.iter().map(|&i| self.shapes[i]).collect();
        Canonical {
            order,
            stain: Stain {
                nodes,
                declarations,
                texts,
                shapes,
                problems: Vec::new(),
            },
        }
    }

    /// Node `i`'s field inputs, in port order, past its colour input where it has one.
    fn field_inputs(&self, i: usize) -> Vec<Option<usize>> {
        let skip = usize::from(self.shapes[i].is_some_and(Shape::takes_colour));
        self.nodes[i].inputs[skip..].to_vec()
    }
}

/// A stain's canonical form ([`Stain::canonical`]): its live nodes in canonical order, as a stain.
#[derive(Clone, Debug, PartialEq)]
pub struct Canonical {
    order: Vec<usize>,
    stain: Stain,
}

impl Canonical {
    /// Each canonical node's position in the stain it was taken from.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// The form as a stain: its nodes in canonical order.
    pub fn stain(&self) -> &Stain {
        &self.stain
    }

    /// The form's text (lowering contract Part 5): `{"nodes":[…]}`, each node `{"inputs":[…],"kind":…,"occupant":…}`,
    /// its occupant `null` for the identity, else `{"code":…}`, the code it runs as [`key_text`] gives it, its
    /// descriptive lines removed, in JCS (RFC 8785: keys sorted, no white space, strings escaped as ECMAScript's
    /// `JSON.stringify` escapes them). The fragment key's input.
    ///
    /// Who wrote the code is not in it: a shipped source, the same text pasted as a custom and a field's generated
    /// source are keyed alike, so one code compiles once.
    // Don't put a shipped source's id or a field's name in it: the same code would compile twice, and a shipped file
    // that changed under its id would keep its old key.
    pub fn text(&self) -> String {
        let mut out = String::from("{\"nodes\":[");
        for (k, n) in self.stain.nodes.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            out.push_str("{\"inputs\":[");
            for (m, input) in n.inputs.iter().enumerate() {
                if m > 0 {
                    out.push(',');
                }
                match input {
                    Some(j) => {
                        let _ = write!(out, "{j}");
                    }
                    None => out.push_str("null"),
                }
            }
            out.push_str("],\"kind\":");
            json_string(n.kind.name(), &mut out);
            out.push_str(",\"occupant\":");
            let Some(code) = self.stain.text(k) else {
                out.push_str("null}");
                continue;
            };
            out.push('{');
            json_string("code", &mut out);
            out.push(':');
            json_string(&key_text(code), &mut out);
            out.push_str("}}");
        }
        out.push_str("]}");
        out
    }

    /// The fragment key (lowering contract Part 5): the 64-bit FNV-1a hash of [`Canonical::text`]'s UTF-8 bytes.
    pub fn fragment_key(&self) -> u64 {
        ledger::version::fnv1a64(self.text().as_bytes())
    }
}

/// `s` as a JSON string, escaped as JCS escapes it (RFC 8785 §3.2.2.2): `"` and `\` escaped, the control characters
/// as `\b`, `\t`, `\n`, `\f`, `\r` or `\u00xx`, every other character as itself.
fn json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ── Assembly ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// One node's uniform block: `n<i>_Uniforms`, bound at `@group(group) @binding(binding)` as `n<i>_uniforms`, holding
/// `uniforms` in declaration order.
#[derive(Clone, Debug, PartialEq)]
pub struct UniformBlock {
    pub node: usize,
    pub group: u32,
    pub binding: u32,
    pub uniforms: Vec<Uniform>,
}

/// An assembled stain: its WGSL, the read-side fields its `sample_read` fills, its nodes' uniform blocks, whether
/// it carries a debug arm, which binds the counts at [`DEBUG_COUNTS_GROUP`], and what the proof left out of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    pub source: String,
    pub fields: Vec<String>,
    pub uniforms: Vec<UniformBlock>,
    pub debug_arm: bool,
    pub dropped: Dropped,
}

/// What provably cannot change a stain's picture, and so is left out of its assembly ([`matters`]): nodes whose result
/// nothing reads, never emitted; field inputs the node never reads, never wired; uniforms the node never reads, out of
/// its block, a read of one in dead code given its type's zero. Each by its node's canonical position.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dropped {
    pub nodes: Vec<usize>,
    /// (node, field input).
    pub inputs: Vec<(usize, usize)>,
    pub uniforms: Vec<(usize, Uniform)>,
}

impl Dropped {
    /// Node `i`'s uniforms left out.
    pub fn uniforms_of(&self, i: usize) -> Vec<&Uniform> {
        self.uniforms
            .iter()
            .filter(|(n, _)| *n == i)
            .map(|(_, u)| u)
            .collect()
    }
}

/// The one assembler entry point (render contract Part 2): `stain` at `tier`, a presentation view, its read side
/// filling the fields its IR reads ([`field_set`]), refused where any step fails ([`assemble_reading`]).
pub fn assemble(stain: &Stain, tier: Tier) -> Result<Fragment, AssembleError> {
    assemble_view(stain, tier, View::Presentation)
}

/// [`assemble`] as the variant `view` (R-41; R-467 D5, R-470 G4): the debug view's with [`DEBUG_ARM`].
pub fn assemble_view(stain: &Stain, tier: Tier, view: View) -> Result<Fragment, AssembleError> {
    assemble_arm(
        stain,
        tier,
        match view {
            View::Presentation => None,
            View::Debug => Some(DEBUG_ARM),
        },
    )
}

/// What a node list renders as ([`assemble_or_fallback`]): its fragment, and, where the list is no graph and the
/// fragment is the fallback's, why it was refused.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub fragment: Fragment,
    pub invalid: Option<AssembleError>,
}

/// `nodes` as a fragment, whatever they are (render_gui_spec §13, "Always-renderable"; REQ-RENDER-072): a graph
/// ([`Stain::new`] takes it) assembles as `view` ([`assemble_view`]); a node list that is no graph, which the editor's
/// fixed `OUT` and combiner and the identity rules leave unreachable, renders the defined fallback ([`fallback`]) and
/// carries the refusal. An error is returned only where a graph's assembly fails, an occupant's WGSL that does not
/// compile among them: that is a node's failure, not an invalid graph, and the runtime keeps that node's last valid
/// occupant ([`crate::pipeline_cache`]; gui_state_contract §5).
pub fn assemble_or_fallback(
    nodes: Vec<Node>,
    tier: Tier,
    view: View,
) -> Result<Rendered, AssembleError> {
    match Stain::new(nodes) {
        Ok(stain) => Ok(Rendered {
            fragment: assemble_view(&stain, tier, view)?,
            invalid: None,
        }),
        Err(why) => Ok(Rendered {
            fragment: fallback(tier)?,
            invalid: Some(why),
        }),
    }
}

/// The invalid-graph fallback's fragment at `tier` (render_gui_spec §13; [`codegen::fallback`]): the template with no
/// node function, its `shade()` returning the fallback's flat colour at every pixel. It reads no field and has no
/// uniform block; it has no debug arm in either view, so it is flat there too and binds no counts. It is a function
/// of the tier alone, so each tier's is assembled once and kept.
pub fn fallback(tier: Tier) -> Result<Fragment, AssembleError> {
    static KEPT: OnceLock<Mutex<HashMap<Tier, Fragment>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Mutex::default);
    // A poisoned lock still holds whole fragments: each is inserted complete.
    if let Some(f) = kept
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&tier)
    {
        return Ok(f.clone());
    }
    let mut source = head(tier, &[])?;
    source.push_str(&shade_functions(
        &format!("    {}\n", codegen::fallback::statement()),
        false,
    ));
    source.push_str(PRESENTATION_HOOK);
    compile(&source)?;
    let fragment = Fragment {
        source,
        fields: Vec::new(),
        uniforms: Vec::new(),
        debug_arm: false,
        dropped: Dropped::default(),
    };
    kept.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(tier, fragment.clone());
    Ok(fragment)
}

/// [`assemble`] with the debug arm `arm`, WGSL defining
/// `debug_view(forbidden: bool, s: SimState, frag_xy: vec2<f32>, rgb: vec3<f32>) -> vec3<f32>` and `note_non_finite()`, or none, the presentation variant: [`assemble_view`]'s step, open so a test's control can
/// assemble an altered arm.
pub fn assemble_arm(
    stain: &Stain,
    tier: Tier,
    arm: Option<&str>,
) -> Result<Fragment, AssembleError> {
    assemble_placed(stain, tier, arm, false)
}

/// [`assemble_view`] with nothing the proof finds dead left out: every node, wire and uniform, and every field its IR
/// names. The picture is the same bit for bit; a test sets what [`Fragment::dropped`] names here to anything at all.
pub fn assemble_kept(stain: &Stain, tier: Tier, view: View) -> Result<Fragment, AssembleError> {
    let arm = match view {
        View::Presentation => None,
        View::Debug => Some(DEBUG_ARM),
    };
    let every = every_field()?;
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    let (source, _) = source(stain, tier, &every, arm, false, &Dropped::default(), true)?;
    let (module, info) = compile(&source)?;
    let fields: Vec<String> = fields_read(&module, &info).into_iter().collect();
    let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
    assemble_reading_arm(stain, tier, &fields, arm, false, &Dropped::default())
}

/// [`assemble`] with each occupant placed as written, its descriptive lines kept rather than blanked ([`code_text`]):
/// the check that those lines are not code, since naga must make one module of the two.
pub fn assemble_written(stain: &Stain, tier: Tier) -> Result<Fragment, AssembleError> {
    assemble_placed(stain, tier, None, true)
}

/// [`assemble_arm`], each occupant placed as written where `written`, else with its descriptive lines blanked.
fn assemble_placed(
    stain: &Stain,
    tier: Tier,
    arm: Option<&str>,
    written: bool,
) -> Result<Fragment, AssembleError> {
    let (fields, dropped) = plan(stain, tier, arm, written)?;
    let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
    assemble_reading_arm(stain, tier, &fields, arm, written, &dropped)
}

/// The stain's field set: every member of the read-side `SimState` its live nodes read into its picture, by
/// naga's IR of the stain assembled with every field filled, the word as `word` or as only the components it reads,
/// and each member of `ctx.ic` it reads as `ic.<member>` ([`fields_read`], less what the proof finds cannot reach the
/// picture, [`matters::live_fields`]).
pub fn field_set(stain: &Stain, tier: Tier) -> Result<Vec<String>, AssembleError> {
    field_set_arm(stain, tier, None, false)
}

/// [`field_set`] with the debug arm `arm`, whose reads join the stain's.
fn field_set_arm(
    stain: &Stain,
    tier: Tier,
    arm: Option<&str>,
    written: bool,
) -> Result<Vec<String>, AssembleError> {
    plan(stain, tier, arm, written).map(|(fields, _)| fields)
}

/// Every field the read side can fill: each read-side member and each `ic.<member>`.
fn every_field() -> Result<Vec<String>, AssembleError> {
    let (words, entries) = ledger()?;
    let mut every: Vec<String> = read::members(words, entries)
        .into_iter()
        .map(|m| m.name)
        .collect();
    every.extend(read::ic_fields());
    Ok(every)
}

/// The stain's field set and what its assembly may leave out, from the proof over its IR assembled with every field
/// filled and nothing dropped.
// Don't drop on a node's present settings (question 2): a pipeline is shared by every stain of its key, and settings are
// not in the key.
fn plan(
    stain: &Stain,
    tier: Tier,
    arm: Option<&str>,
    written: bool,
) -> Result<(Vec<String>, Dropped), AssembleError> {
    let every = every_field()?;
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    let (source, _) = source(stain, tier, &every, arm, written, &Dropped::default(), true)?;
    let (module, info) = compile(&source)?;
    let held = matters::Held::new();
    let proof = matters::Proof::new(&module, &info, &matters::STAIN_ROOTS, &held);
    let fields = matters::live_fields(&module, &proof, fields_read(&module, &info));
    let dropped = matters::dropped(stain, &proof, written)?;
    Ok((fields.into_iter().collect(), dropped))
}

/// [`assemble`]'s second step: `stain` at `tier` with a read side whose `sample_read` fills `fields`, compiled;
/// refused when the compiled stain reads a field `fields` misses,
/// which `sample_read` would leave reading 0 (R-378).
pub fn assemble_reading(
    stain: &Stain,
    tier: Tier,
    fields: &[&str],
) -> Result<Fragment, AssembleError> {
    assemble_reading_arm(stain, tier, fields, None, false, &Dropped::default())
}

/// [`assemble_reading`] with the debug arm `arm`.
fn assemble_reading_arm(
    stain: &Stain,
    tier: Tier,
    fields: &[&str],
    arm: Option<&str>,
    written: bool,
    dropped: &Dropped,
) -> Result<Fragment, AssembleError> {
    let (source, uniforms) = source(stain, tier, fields, arm, written, dropped, true)?;
    let (module, info) = compile(&source)?;
    if let Err(loops::Unbounded { at }) = loops::check(&module) {
        return Err(AssembleError::Loop {
            line: node_line(&source, at),
        });
    }
    let filled = |f: &str| {
        fields.contains(&f)
            || f.strip_prefix("word.").is_some() && fields.contains(&"word")
            || f == "word"
                && read::WORD_COMPONENTS
                    .iter()
                    .all(|c| fields.contains(&&*format!("word.{c}")))
    };
    // A read the proof finds cannot reach the picture may read 0: only the reads that can must be filled.
    let held = matters::Held::new();
    let proof = matters::Proof::new(&module, &info, &matters::STAIN_ROOTS, &held);
    let reads = matters::live_fields(&module, &proof, fields_read(&module, &info));
    if let Some(missing) = reads.into_iter().find(|f| !filled(f)) {
        return Err(AssembleError::UnfilledField(missing));
    }
    let mut fields: Vec<String> = fields.iter().map(|&f| f.to_owned()).collect();
    fields.sort();
    fields.dedup();
    Ok(Fragment {
        source,
        fields,
        uniforms,
        debug_arm: arm.is_some(),
        dropped: dropped.clone(),
    })
}

/// The ledger's words and its validated entries.
type Ledger = (Vec<Word>, Vec<Entry>);

/// The ledger's words and validated entries, the read side's inputs.
fn ledger() -> Result<(&'static [Word], &'static [Entry]), AssembleError> {
    static LEDGER: OnceLock<Result<Ledger, String>> = OnceLock::new();
    let got = LEDGER.get_or_init(|| {
        let l = ledger::payload::ledger();
        generate::validate(&l)
            .map(|entries| (l.words, entries))
            .map_err(|e| e.to_string())
    });
    match got {
        Ok((w, e)) => Ok((w.as_slice(), e.as_slice())),
        Err(why) => Err(AssembleError::Ledger(why.clone())),
    }
}

/// The stain's context (render contract Part 1's `RenderContext`, its lanes as M1 fills them; R-369), its `inputs`
/// [`MAX_INPUTS`] long: a file of its own, so `cargo xtask lint wgsl` lints the generated debug views after it.
pub const CONTEXT: &str = include_str!("../shaders/wgsl/stain/context.wgsl");

/// What precedes the node functions at `tier`: the prelude, the maps and layers that follow it, the read side filling
/// `fields`, and the stain's context.
fn head(tier: Tier, fields: &[&str]) -> Result<String, AssembleError> {
    let (words, entries) = ledger()?;
    let read_side = read::assemble(words, entries, tier, fields).map_err(AssembleError::Field)?;
    Ok(format!(
        "{}\n{COLOUR_SPACE}\n{PRESENT}\n{COMPACTION}\n{RAMP}\n{DRIFT}\n{PALETTE}\n{STAIN_LIB}\n{read_side}\n// ── The stain (TASK-M1-04): context, node functions, shade() ──\n{}",
        prelude::wgsl(tier),
        CONTEXT
    ))
}

/// `stain`'s WGSL at `tier`, its read side filling `fields`, with the debug arm `arm` or the presentation variant's
/// hook, and its uniform blocks; each occupant as written where `written`, else its descriptive lines blanked; what
/// `dropped` names left out.
fn source(
    stain: &Stain,
    tier: Tier,
    fields: &[&str],
    arm: Option<&str>,
    written: bool,
    dropped: &Dropped,
    standard: bool,
) -> Result<(String, Vec<UniformBlock>), AssembleError> {
    let mut out = head(tier, fields)?;
    // The canonical form's stain: its live nodes only, numbered in canonical order, so two wirings of one graph
    // assemble to one source.
    let canonical = stain.canonical();
    let stain = canonical.stain();
    let live: Vec<usize> = (0..stain.nodes.len())
        .filter(|&i| stain.nodes[i].kind != Kind::Out)
        .collect();
    for &i in &live {
        if let Some(text) = stain.text(i) {
            crate::allow::refuse_held(text)?;
        }
    }
    let projecting = live
        .iter()
        .filter(|&&i| !dropped.nodes.contains(&i))
        .filter_map(|&i| {
            stain
                .text(i)
                .map(|text| (text, stain.declarations[i].uniforms.as_slice()))
        });
    out.push_str(&projection(projecting)?);
    out.push_str(&crate::colour::scalar_field::library(
        live.iter()
            .filter(|i| !dropped.nodes.contains(i))
            .filter_map(|&i| stain.text(i)),
    ));
    let (lanes, set_sample) = crate::sample_lane::placed(
        live.iter()
            .filter(|&&i| !dropped.nodes.contains(&i))
            .filter_map(|&i| stain.text(i)),
    );
    out.push_str(&lanes);
    let first = prelude::uniforms_binding();
    let mut uniforms = Vec::new();
    let mut standard_nodes: Vec<usize> = Vec::new();
    // The structs of the new parameter types, once each, before the first node that holds one: a dropped uniform's
    // struct too, since the dropped block names it.
    let mut library: Vec<UniformType> = Vec::new();
    for &i in &live {
        if dropped.nodes.contains(&i) {
            continue;
        }
        let n = &stain.nodes[i];
        let text = stain.text(i).unwrap_or_default();
        let text = if written {
            std::borrow::Cow::Borrowed(text)
        } else {
            code_text(text)
        };
        let gone = dropped.uniforms_of(i);
        let new: Vec<UniformType> = stain.declarations[i]
            .uniforms
            .iter()
            .map(|u| u.ty)
            .filter(|t| params::struct_name(*t).is_some() && !library.contains(t))
            .collect();
        out.push_str(&params::library(&new));
        library.extend(new);
        let defaults: Vec<&Uniform> = stain.declarations[i]
            .uniforms
            .iter()
            .filter(|u| u.is_baked())
            .collect();
        let text = std::borrow::Cow::Owned(params::specialise(&text, &defaults, &|u| {
            u.default.clone()
        })?);
        let text = match gone.is_empty() {
            true => text,
            false => {
                // Don't give a dropped uniform a constant: naga folds constant expressions, and `1.0 / f32()` is
                // refused. A zero private struct reads zero at run time.
                let _ = writeln!(
                    out,
                    "\n// Node {i}'s uniforms that cannot change the picture: never bound, each read zero."
                );
                let _ = writeln!(out, "struct n{i}_Dropped {{");
                for u in &gone {
                    let _ = writeln!(out, "    {}: {},", u.name, u.ty.wgsl());
                }
                let _ = writeln!(out, "}}\nvar<private> n{i}_dropped: n{i}_Dropped;");
                let to = format!("n{i}_dropped");
                std::borrow::Cow::Owned(matters::without_uniforms(&text, &gone, &to).ok_or_else(
                    || {
                        AssembleError::Occupant(
                            "a dropped uniform is read other than as `uniforms.<name>`".into(),
                        )
                    },
                )?)
            }
        };
        // A baked uniform is written into the node's code, so it has no member.
        let schema: Vec<Uniform> = stain.declarations[i]
            .uniforms
            .iter()
            .filter(|u| !gone.contains(u) && !u.is_baked())
            .cloned()
            .collect();
        let schema = &schema;
        let mut extra = Vec::new();
        if !schema.is_empty() {
            let binding = first.binding + 1 + uniforms.len() as u32;
            let _ = writeln!(
                out,
                "\n// Node {i}'s uniforms (its `uniformSchema`, gui_state_contract §3)."
            );
            let _ = writeln!(out, "struct n{i}_Uniforms {{");
            for u in schema {
                let _ = writeln!(out, "    {}: {},", u.name, u.ty.wgsl());
            }
            let _ = writeln!(
                out,
                "}}\n@group({}) @binding({binding}) var<uniform> n{i}_uniforms: n{i}_Uniforms;",
                first.group
            );
            uniforms.push(UniformBlock {
                node: i,
                group: first.group,
                binding,
                uniforms: schema.clone(),
            });
            extra.push("uniforms");
        }
        if calls_by_name(&text, &[UPSTREAM]) {
            out.push_str(&upstream(stain, &live, i, dropped, &standard_nodes));
            extra.push(UPSTREAM);
        }
        let _ = writeln!(
            out,
            "\n// Node {i}: {}, {}.",
            n.kind.name(),
            label(&n.occupant)
        );
        let shape = stain.shape(i).unwrap_or(Shape::Colour);
        out.push_str(&prefixed(&text, &format!("n{i}_"), shape, &extra)?);
        // The debug variant draws no standard treatment: its arm is the instrument's own check of every pixel.
        if standard
            && arm.is_none()
            && stain
                .shape(i)
                .is_some_and(|s| wrapped(s, stain.text(i).unwrap_or_default()))
        {
            out.push_str(&standard_treatment(
                i,
                stain.shape(i).unwrap_or(Shape::Colour),
            ));
            standard_nodes.push(i);
        }
    }
    let walk = shade(stain, &live, arm.is_some(), dropped, &standard_nodes);
    out.push_str(&walk.replacen(
        SHADE_AT_BEGINS,
        &format!("{SHADE_AT_BEGINS}{set_sample}"),
        1,
    ));
    out.push_str(arm.unwrap_or(PRESENTATION_HOOK));
    Ok((out, uniforms))
}

/// The Chart position block (`crate::chart_position::block_for`) the node texts `nodes`, each with its declared
/// uniforms, need: none where no node calls the target's projection. A stain holds one target, the binding's.
pub(crate) fn projection<'a>(
    nodes: impl Iterator<Item = (&'a str, &'a [Uniform])>,
) -> Result<String, AssembleError> {
    let mut chosen: Option<(u32, u32)> = None;
    for (text, uniforms) in nodes {
        if !crate::chart_position::projects(text) {
            continue;
        }
        let value = |name: &str| {
            uniforms
                .iter()
                .find(|u| u.name == name)
                .and_then(|u| u.default.first())
                .map(|&v| v as u32)
                .ok_or_else(|| {
                    AssembleError::Occupant(format!(
                        "a node that calls `{}` declares no baked `{name}`",
                        crate::chart_position::PLACE_FN
                    ))
                })
        };
        let this = (value("target")?, value("view")?);
        match chosen {
            Some(c)
                if crate::chart_position::resolve(c.0, c.1)
                    != crate::chart_position::resolve(this.0, this.1) =>
            {
                return Err(AssembleError::Occupant(
                    "two Chart position nodes with different charts: a stain holds one target"
                        .into(),
                ))
            }
            _ => chosen = Some(this),
        }
    }
    match chosen {
        Some((target, view)) => {
            crate::chart_position::block_for(target, view).map_err(AssembleError::Occupant)
        }
        None => Ok(String::new()),
    }
}

fn label(occupant: &Occupant) -> String {
    match occupant {
        Occupant::None => "None".into(),
        Occupant::Field(f) => format!("the built-in source of `{f}`"),
        Occupant::Named(id) => format!("built-in `{id}`"),
        Occupant::Custom(_) => "custom".into(),
    }
}

/// Whether the node text `text` calls one of the functions `names` and it is not its own.
pub(crate) fn calls_by_name(text: &str, names: &[&str]) -> bool {
    // The word is looked for before the text is lexed: most texts hold none.
    let names: Vec<&str> = names.iter().copied().filter(|n| text.contains(n)).collect();
    if names.is_empty() {
        return false;
    }
    let toks = tokens(text).0;
    let sig: Vec<&str> = toks
        .iter()
        .filter(|(t, ..)| !matches!(t, Tok::Comment | Tok::Space))
        .map(|&(_, a, b)| &text[a..b])
        .collect();
    names.iter().any(|n| {
        let called = sig.windows(2).any(|w| w[0] == *n && w[1] == "(");
        called && !sig.windows(2).any(|w| w[0] == "fn" && w[1] == *n)
    })
}

/// The function a node calls for what arrives at its first in-port at another context, `upstream(at) -> vec4<f32>`:
/// how a derivative or an average reads its input beside the sample. The assembler writes one for each node that calls
/// it ([`upstream`]).
pub const UPSTREAM: &str = "upstream";

/// Node `i`'s `upstream(at)`: the walk of the nodes behind its first in-port, run again on the context `at`, packed as
/// an input is; the zero field where nothing is wired.
// Don't give a node its inputs' values at a few fixed places instead: the node chooses where, by its own parameters.
fn upstream(
    stain: &Stain,
    live: &[usize],
    i: usize,
    dropped: &Dropped,
    standard: &[usize],
) -> String {
    let from = stain.nodes[i].inputs.first().copied().flatten();
    let mut behind = BTreeSet::new();
    let mut next: Vec<usize> = from.into_iter().collect();
    while let Some(j) = next.pop() {
        if behind.insert(j) {
            next.extend(stain.nodes[j].inputs.iter().flatten());
        }
    }
    let nodes: Vec<usize> = live
        .iter()
        .copied()
        .filter(|j| behind.contains(j))
        .collect();
    // The walk's nodes set only the inputs they are wired; `at` still holds the caller's.
    format!(
        "\n// What arrives at node {i}'s first in-port at the context `at`.\n\
         fn n{i}_{UPSTREAM}(at: Ctx) -> vec4<f32> {{\n    \
         var ctx = at;\n    \
         ctx.inputs = array<Field, {MAX_INPUTS}>();\n    \
         ctx.input_count = 0u;\n\
         {}    return {};\n}}\n",
        walk(stain, &nodes, dropped, standard),
        from.map_or_else(|| "vec4<f32>()".to_owned(), |j| packed(stain, j)),
    )
}

/// The type on node `i`'s out-port.
fn type_of(stain: &Stain, i: usize) -> PortType {
    out_type(stain.nodes[i].kind, stain.shapes[i]).unwrap_or(PortType::Vec3)
}

/// Node `j`'s value `v<j>` as a context input: a field as it is, a colour with a zero fourth lane, a value as a grey.
fn packed(stain: &Stain, j: usize) -> String {
    match type_of(stain, j) {
        PortType::Field => format!("v{j}"),
        PortType::Vec3 => format!("vec4<f32>(v{j}, 0.0)"),
        PortType::F32 => format!("vec4<f32>(v{j}, v{j}, v{j}, 0.0)"),
    }
}

/// Node `j`'s value `v<j>` as a colour.
fn coloured(stain: &Stain, j: usize) -> String {
    match type_of(stain, j) {
        PortType::F32 => format!("vec3<f32>(v{j})"),
        _ => format!("v{j}"),
    }
}

/// The statements that give each of `nodes`, in order, its value `v<i>` from the context `ctx` and the values before it.
fn walk(stain: &Stain, nodes: &[usize], dropped: &Dropped, standard: &[usize]) -> String {
    let mut out = String::new();
    for &i in nodes {
        let n = &stain.nodes[i];
        let shape = stain.shapes[i].unwrap_or(Shape::Colour);
        if dropped.nodes.contains(&i) {
            // A dropped node is still named: what reads it provably does not read it into the picture, so its type's
            // zero stands in.
            let zero = match type_of(stain, i) {
                PortType::Field => "vec4<f32>()",
                PortType::Vec3 => "vec3<f32>()",
                PortType::F32 => "0.0",
            };
            let _ = writeln!(out, "    let v{i} = {zero};");
            continue;
        }
        let _ = writeln!(out, "    var c{i} = ctx;");
        let skip = usize::from(shape.takes_colour());
        let fields: Vec<(usize, usize)> = n
            .inputs
            .iter()
            .enumerate()
            .skip(skip)
            .filter_map(|(k, j)| j.map(|j| (k - skip, j)))
            .collect();
        for &(k, j) in &fields {
            if !dropped.inputs.contains(&(i, k)) {
                let _ = writeln!(out, "    c{i}.inputs[{k}] = {};", packed(stain, j));
            }
        }
        if shape.variadic() {
            let _ = writeln!(out, "    c{i}.input_count = {}u;", n.inputs.len());
        }
        let function = if standard.contains(&i) {
            format!("n{i}_standard")
        } else {
            format!("n{i}_{}", shape.function())
        };
        let rgb = if shape.takes_colour() {
            let j = n
                .inputs
                .first()
                .copied()
                .flatten()
                .map_or_else(|| "vec3<f32>()".to_owned(), |j| coloured(stain, j));
            format!(", {j}")
        } else {
            String::new()
        };
        let _ = writeln!(out, "    let v{i} = {function}(c{i}{rgb});");
    }
    out
}

/// `shade(ctx)`, which walks the live nodes in canonical order, each after the nodes that feed it, and returns what
/// `OUT` reads: a colour as it is, a value as a grey, nothing as the flat mid-grey; with `shade_at` and `shade_sample`
/// ([`shade_functions`]).
fn shade(
    stain: &Stain,
    live: &[usize],
    debug: bool,
    dropped: &Dropped,
    standard: &[usize],
) -> String {
    let mut out = walk(stain, live, dropped, standard);
    let gone = |i: usize| dropped.nodes.contains(&i);
    let tail = stain.nodes[stain.out()].inputs.first().copied().flatten();
    match tail {
        Some(j) => {
            // A value map gives NaN where it has no value, so a ramp after it draws the invalid colour; one that
            // reaches OUT unmapped must not leave NaN in the picture.
            let may_be_nan = live.iter().any(|&i| {
                !gone(i)
                    && stain.nodes[i].kind == Kind::Map
                    && stain.shapes[i].is_some_and(|s| s.output() == PortType::F32)
                    && stain.texts[i]
                        .as_deref()
                        .is_some_and(|t| t.contains("canonical_nan()"))
            });
            if may_be_nan {
                let _ = writeln!(
                    out,
                    "    let shown = {};\n    let out = select(PRESENT_INVALID, shown, is_finite(shown.x) && is_finite(shown.y) && is_finite(shown.z));",
                    coloured(stain, j)
                );
            } else {
                let _ = writeln!(out, "    let out = {};", coloured(stain, j));
            }
        }
        None => {
            let _ = writeln!(
                out,
                "    let out = ramp_grey({}); // nothing behind OUT: the flat mid-grey OKLab ({}, 0, 0)",
                MID_GREY_L, MID_GREY_L
            );
        }
    }
    shade_functions(&out, debug)
}

/// How `shade_at`'s body begins ([`shade_functions`]).
const SHADE_AT_BEGINS: &str = "    var ctx: Ctx;\n";

/// `shade(ctx)` with the body `walk`, the statements that leave the graph's colour in `out`, a graph's walk ([`shade`])
/// or the fallback's one statement ([`fallback`]); `shade_at`, which reads sample `i` into a context with its screen,
/// quad, tile and validity lanes and shades it; and `shade_sample`, the same with the screen, quad and tile lanes
/// absent (the absence NaN) and the validity lane unclassified, no sample forbidden, for a pass that places no quad
/// (REQ-COL-102). With `debug`, `shade_at` returns the debug view's arm over the walk's colour,
/// `debug_view(ctx.validity.forbidden, ctx.sample, ctx.frag_xy, shade(ctx))`.
fn shade_functions(walk: &str, debug: bool) -> String {
    let mut out = String::from(
        "\n// The generated walk of the graph, in backbone order (render contract Part 2): sources → colour / brightness \
         → combiner → (post)* → OUT.\nfn shade(ctx: Ctx) -> vec3<f32> {\n",
    );
    out.push_str(walk);
    out.push_str(
        "    return out; // OUT\n}\n\n\
         // Sample `i` read through the generated read side into a context at pixel `frag_xy`, its `ICDescriptor` too\n\
         // (`ctx.ic`, only the members the stain reads), with its screen, quad, tile and validity lanes, and shaded.\n\
         // The read side's arguments are its own (`ledger::gen::read`); `has_ensemble` is the prelude's uniform (R-145).\n\
         fn shade_at(i: u32, frag_xy: vec2<f32>, screen: CtxScreen, quad: CtxQuad, tile: CtxTile, validity: CtxValidity, ensemble_spread: f32, masses: vec3<f32>, params: ReadParams) -> vec3<f32> {\n    \
         var ctx: Ctx;\n    \
         ctx.sample = sample_read(i, ensemble_spread, has_ensemble(), masses, params);\n    \
         ctx.ic = ic_read(i);\n    \
         ctx.frag_xy = frag_xy;\n    \
         ctx.screen = screen;\n    \
         ctx.quad = quad;\n    \
         ctx.tile = tile;\n    \
         ctx.validity = validity;\n    \
         ctx.params = params;\n",
    );
    // The debug variant draws its arm over the walk's colour; the presentation variant returns the walk's (R-470 G4).
    out.push_str(if debug {
        "    return debug_view(ctx.validity.forbidden, ctx.sample, ctx.frag_xy, shade(ctx));\n}\n\n"
    } else {
        "    return shade(ctx);\n}\n\n"
    });
    out.push_str(
        "// Sample `i` shaded at pixel `frag_xy` where no raster places it in a target, a quad and a tile: its screen,\n\
         // quad and tile lanes hold the absence NaN, the canonical quiet NaN (`is_absent_nan`), each u32 member its\n\
         // bits (`ctx_quad_absent`, `ctx_tile_absent`), and no chart classification reaches it\n\
         // (`ctx_validity_unclassified`).\n\
         fn shade_sample(i: u32, frag_xy: vec2<f32>, ensemble_spread: f32, masses: vec3<f32>, params: ReadParams) -> vec3<f32> {\n    \
         let absent = vec2<f32>(canonical_nan());\n    \
         return shade_at(i, frag_xy, CtxScreen(absent), ctx_quad_absent(), ctx_tile_absent(), ctx_validity_unclassified(), ensemble_spread, masses, params);\n}\n",
    );
    out
}

// ── Node functions: one per node, its names prefixed ──────────────────────────────────────────────────────────────

/// The name a source uses to say it draws not-a-system, invalid and not-yet-run pixels itself: it calls
/// `handles_validity();`, or declares `const HANDLES_VALIDITY: bool = true;` where a call has no place. The assembler
/// wraps every other colour and brightness node in the standard treatment ([`standard_treatment`]).
pub const HANDLES_VALIDITY: &str = "handles_validity";

/// The constant form of the marker, for a source where a call has no place; a different name, so a source that is linted
/// beside the context's own `handles_validity` does not redefine it.
pub const HANDLES_VALIDITY_CONST: &str = "HANDLES_VALIDITY";

/// Whether `text` says it handles validity itself: it names [`HANDLES_VALIDITY`] outside a comment.
pub fn handles_validity(text: &str) -> bool {
    tokens(text).0.iter().any(|(t, a, b)| {
        *t == Tok::Ident
            && matches!(
                text.get(*a..*b),
                Some(HANDLES_VALIDITY | HANDLES_VALIDITY_CONST)
            )
    })
}

/// Whether a node of `shape` with source `text` is wrapped in the standard treatment: a map of a field into a colour or
/// a value that does not handle validity itself. Everything else takes a colour or a value already treated.
pub fn wrapped(shape: Shape, text: &str) -> bool {
    matches!(shape, Shape::Colour | Shape::Value) && !handles_validity(text)
}

/// Node `i`'s standard treatment, `n<i>_standard`, which `shade()` calls in place of its slot function: a sample the
/// chart classifies as not a system, or a `decode_failed` one, is the canvas background; a `sim_failed` sample or a
/// reserved state is the presentation views' invalid colour, or a value's zero; any other sample is the node's.
// Don't compute the node first and select: a node that divides or loops on a failed sample's garbage would still run.
// The plan is unclear here; chose to leave a `running` sample to the node, because the outcome palette and the field
// ramps draw it by their own map, so the standard treatment would have to be opted out of by every shipped colour.
fn standard_treatment(i: usize, shape: Shape) -> String {
    let (ty, blank, invalid) = match shape {
        Shape::Value => ("f32", "0.0", "0.0"),
        _ => ("vec3<f32>", "canvas_background()", "PRESENT_INVALID"),
    };
    let slot = shape.function();
    format!(
        "\n// Node {i}'s standard treatment of samples that are not a system or failed.\n\
         fn n{i}_standard(ctx: Ctx) -> {ty} {{\n    \
         if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {{ return {blank}; }}\n    \
         if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {{ return {invalid}; }}\n    \
         return n{i}_{slot}(ctx);\n}}\n"
    )
}

/// `s` as [`tokens`]: refused where a block comment is never closed.
fn lex(s: &str) -> Result<Vec<(Tok, usize, usize)>, AssembleError> {
    match tokens(s) {
        (toks, true) => Ok(toks),
        (_, false) => Err(AssembleError::Compile("an unclosed `/*` comment".into())),
    }
}

/// The names of the functions `text` defines, in order: each name after `fn`, comments skipped (the registry reads
/// a debug occupant's slot from them, gui_state_contract §3).
pub fn defined_functions(text: &str) -> Result<Vec<String>, AssembleError> {
    let toks = lex(text)?;
    let sig: Vec<&str> = toks
        .iter()
        .filter(|(t, ..)| !matches!(t, Tok::Comment | Tok::Space))
        .map(|&(_, a, b)| &text[a..b])
        .collect();
    Ok(sig
        .windows(2)
        .filter(|w| w[0] == "fn")
        .map(|w| w[1].to_owned())
        .collect())
}

/// `text`, a node's WGSL, with each name it declares at module scope, and each of `extra`, prefixed with `prefix`
/// wherever it is used: not after a `.`, and not a member of a struct it declares. It must define its slot's function;
/// it may not declare a module-scope `var` or `override` or an entry point, whose bindings and stages are the
/// assembler's, nor name the stored buffers or `sample_read` (R-343, R-378).
fn prefixed(
    text: &str,
    prefix: &str,
    shape: Shape,
    extra: &[&str],
) -> Result<String, AssembleError> {
    let toks = lex(text)?;
    let sig: Vec<usize> = (0..toks.len())
        .filter(|&k| !matches!(toks[k].0, Tok::Comment | Tok::Space))
        .collect();
    let at = |k: usize| &text[toks[sig[k]].1..toks[sig[k]].2];
    let refuse = |why: String| Err(AssembleError::Occupant(why));
    let mut declared: Vec<&str> = extra.to_vec();
    let mut members = BTreeSet::new();
    // The brace depth, and whether the braces open are a struct's body, which holds no braces of its own.
    let (mut depth, mut in_struct, mut pending_struct) = (0usize, false, false);
    for k in 0..sig.len() {
        let word = at(k);
        let prev = if k > 0 { at(k - 1) } else { "" };
        match word {
            "{" => {
                depth += 1;
                in_struct = pending_struct;
                pending_struct = false;
            }
            "}" => {
                in_struct = false;
                depth = depth.saturating_sub(1);
            }
            ":" if in_struct => {
                members.insert(sig[k - 1]);
            }
            "fn" | "const" | "struct" | "alias" if depth == 0 => {
                let name = sig
                    .get(k + 1)
                    .filter(|&&t| toks[t].0 == Tok::Ident)
                    .map(|&t| &text[toks[t].1..toks[t].2]);
                let Some(name) = name else {
                    return refuse(format!("`{word}` with no name"));
                };
                if extra.contains(&name) {
                    return refuse(format!(
                        "`{name}` is the assembler's, declared from the uniformSchema"
                    ));
                }
                declared.push(name);
                pending_struct = word == "struct";
            }
            "var" | "override" if depth == 0 => {
                return refuse(format!(
                    "a node declares no module-scope `{word}`: its uniforms come from its uniformSchema"
                ));
            }
            "fragment" | "vertex" | "compute" | "group" | "binding" if prev == "@" => {
                return refuse(format!(
                    "a node declares no `@{word}`: stages and bindings are the assembler's"
                ));
            }
            w if (RESERVED.contains(&w) || is_ic_reader(w)) && toks[sig[k]].0 == Tok::Ident => {
                return refuse(format!(
                    "a node does not name `{w}`: it reads the sample as `ctx.sample` (R-343, R-378)"
                ));
            }
            _ => {}
        }
    }
    {
        let slot = shape.function();
        let Some(k) = (1..sig.len()).find(|&k| at(k) == slot && at(k - 1) == "fn") else {
            return refuse(format!(
                "a {} occupant defines `fn {slot}`",
                shape.kind().name()
            ));
        };
        let words: Vec<&str> = (k + 1..sig.len())
            .map(at)
            .take_while(|&w| w != "{")
            .collect();
        let (params, result) = shape.signature();
        let want = format!("fn({}) -> {result}", params.join(", "));
        let got = header(&words);
        if got != want {
            return Err(AssembleError::Slot(format!(
                "this {} occupant's `{slot}` is `{got}`; a `{slot}` is `{want}` (render contract Part 2)",
                shape.kind().name(),
            )));
        }
    }
    let mut out = String::with_capacity(text.len() + 64);
    let mut previous = "";
    for (k, &(tok, a, b)) in toks.iter().enumerate() {
        let word = &text[a..b];
        if tok == Tok::Ident && previous != "." && !members.contains(&k) && declared.contains(&word)
        {
            out.push_str(prefix);
        }
        out.push_str(word);
        if !matches!(tok, Tok::Comment | Tok::Space) {
            previous = word;
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Whether `text` is a node of `kind`'s code: its names are the node's own and it defines its slot's function with
/// the slot's signature, as the assembler requires of every occupant.
pub fn check_slot(kind: Kind, text: &str) -> Result<(), AssembleError> {
    prefixed(text, "n0_", shape_of(kind, text)?, &[]).map(|_| ())
}

/// A function header's tokens after its name, `( <name>: <type>, … ) -> <type>`, as `fn(<type>, …) -> <type>`, each
/// type with its white space removed and WGSL's predeclared aliases `vec3f` and `vec4f` written out, as is the
/// assembler's `Field`.
fn header(words: &[&str]) -> String {
    let ty = |t: &[&str]| match t.concat().as_str() {
        "vec3f" => "vec3<f32>".to_owned(),
        "vec4f" | "Field" => "vec4<f32>".to_owned(),
        other => other.to_owned(),
    };
    let close = words.iter().position(|&w| w == ")").unwrap_or(words.len());
    let inner = words.get(1..close).unwrap_or_default();
    let params: Vec<String> = inner
        .split(|&w| w == ",")
        .filter(|p| !p.is_empty())
        .map(|p| ty(p.iter().position(|&w| w == ":").map_or(p, |c| &p[c + 1..])))
        .collect();
    let result = words.get(close + 1..).unwrap_or_default();
    let result = match result {
        ["-", ">", rest @ ..] => ty(rest),
        _ => String::new(),
    };
    format!("fn({}) -> {result}", params.join(", "))
}

// ── Compilation and the field set ─────────────────────────────────────────────────────────────────────────────────

/// The line of a node's own source (1-based) that byte `at` of the assembled `source` is on: counted from the line
/// after the last node header before it, since each node's text is placed whole, its line breaks kept.
fn node_line(source: &str, at: usize) -> Option<usize> {
    let before = source.get(..at)?;
    let header = before.match_indices("\n// Node ").filter_map(|(i, m)| {
        let rest = &before[i + m.len()..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        (digits > 0 && rest[digits..].starts_with(": ")).then_some(i)
    });
    let from = header.last()? + 1;
    let after = &before[from..];
    // The header is one line; the node's first line follows it.
    Some(after.matches('\n').count())
}

/// `source` parsed and validated by naga with naga's default capabilities and `SHADER_FLOAT16_IN_FLOAT32`, which the
/// unpack layer's `unpack2x16float` needs (core WGSL; render contract Part 5); an error names the line.
fn compile(source: &str) -> Result<(Module, ModuleInfo), AssembleError> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| AssembleError::Compile(e.emit_to_string(source)))?;
    let mut capabilities = Capabilities::default();
    capabilities.insert(Capabilities::SHADER_FLOAT16_IN_FLOAT32);
    let info = Validator::new(ValidationFlags::all(), capabilities)
        .validate(&module)
        .map_err(|e| AssembleError::Compile(e.emit_to_string(source)))?;
    Ok((module, info))
}

/// Each `Call` in `block`, nested blocks included: the callee and its arguments.
fn calls(block: &Block, out: &mut Vec<(Handle<Function>, Vec<Handle<Expression>>)>) {
    for s in block.iter() {
        match s {
            Statement::Call {
                function,
                arguments,
                ..
            } => out.push((*function, arguments.clone())),
            Statement::Block(b) => calls(b, out),
            Statement::If { accept, reject, .. } => {
                calls(accept, out);
                calls(reject, out);
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                calls(body, out);
                calls(continuing, out);
            }
            Statement::Switch { cases, .. } => cases.iter().for_each(|c| calls(&c.body, out)),
            _ => {}
        }
    }
}

/// The components of the `vec4<u32>` value `e` in `f` that are read: each `.x` … `.w` taken of it, and through each
/// function it is passed to, that function's reads of its argument; all four if it is used any other way.
fn components(
    module: &Module,
    info: &ModuleInfo,
    f: &Function,
    fn_info: &FunctionInfo,
    e: Handle<Expression>,
) -> [bool; 4] {
    let mut out = [false; 4];
    let mut uses = 0;
    for (_, x) in f.expressions.iter() {
        if let Expression::AccessIndex { base, index } = *x {
            if base == e {
                out[index as usize] = true;
                uses += 1;
            }
        }
    }
    let mut cs = Vec::new();
    calls(&f.body, &mut cs);
    for (callee, args) in cs {
        for (k, &a) in args.iter().enumerate() {
            if a != e {
                continue;
            }
            uses += 1;
            let g = &module.functions[callee];
            let arg = g
                .expressions
                .iter()
                .find(|(_, x)| matches!(x, Expression::FunctionArgument(j) if *j as usize == k))
                .map(|(h, _)| h);
            let inner = arg.map_or([true; 4], |h| components(module, info, g, &info[callee], h));
            for (o, i) in out.iter_mut().zip(inner) {
                *o |= i;
            }
        }
    }
    if fn_info[e].ref_count > uses {
        return [true; 4];
    }
    out
}

/// Whether `name` is the read side's `ICDescriptor` reader or one of its per-member readers (RQ-227).
fn is_ic_reader(name: &str) -> bool {
    name.strip_prefix(IC_READ)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
}

/// The handle of the type named `name` in `module`.
fn named_type(module: &Module, name: &str) -> Option<Handle<naga::Type>> {
    module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .map(|(h, _)| h)
}

/// The read-side fields the stain in `module` reads, by naga's IR: each member of the read-side `SimState` taken in
/// any function but `sample_read`, which fills it; the word as `word`, or as `word.x` … `word.w` where only those
/// components are read (`components`); and each member of `ICDescriptor` taken in any function but the read side's
/// `ic_read` and `ic_read_<member>`, which fill it, as `ic.<member>` (RQ-227). These are the fields its `sample_read`
/// and `ic_read` must fill (R-378).
pub fn fields_read(module: &Module, info: &ModuleInfo) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let struct_of = |h: Option<Handle<naga::Type>>| {
        h.and_then(|h| match &module.types[h].inner {
            TypeInner::Struct { members, .. } => Some((h, members.clone())),
            _ => None,
        })
    };
    let simstate = struct_of(named_type(module, "SimState"));
    let ic = struct_of(named_type(module, read::IC_STRUCT));
    let mut read = |f: &Function, fn_info: &FunctionInfo, reader: bool| {
        for (h, x) in f.expressions.iter() {
            let Expression::AccessIndex { base, index } = *x else {
                continue;
            };
            let of = match *fn_info[base].ty.inner_with(&module.types) {
                TypeInner::Struct { .. } => fn_info[base].ty.handle(),
                TypeInner::Pointer { base, .. } => Some(base),
                _ => None,
            };
            let name = |members: &[naga::StructMember]| {
                members[index as usize].name.clone().unwrap_or_default()
            };
            if let Some((t, members)) = &ic {
                if of == Some(*t) && !reader {
                    out.insert(format!("ic.{}", name(members)));
                }
            }
            let Some((t, members)) = &simstate else {
                continue;
            };
            if of != Some(*t) || f.name.as_deref() == Some("sample_read") {
                continue;
            }
            let name = name(members);
            if name != "word" {
                out.insert(name);
                continue;
            }
            let parts = components(module, info, f, fn_info, h);
            if parts.iter().all(|&p| p) {
                out.insert(name);
            } else {
                for (c, _) in parts.iter().enumerate().filter(|(_, &p)| p) {
                    out.insert(format!("word.{}", read::WORD_COMPONENTS[c]));
                }
            }
        }
    };
    for (h, f) in module.functions.iter() {
        read(f, &info[h], f.name.as_deref().is_some_and(is_ic_reader));
    }
    for (k, ep) in module.entry_points.iter().enumerate() {
        read(&ep.function, info.get_entry_point(k), false);
    }
    if out.contains("word") {
        out.retain(|f| !f.starts_with("word."));
    }
    out
}

// ── Errors ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Why a stain was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssembleError {
    /// A wire whose out-port type is not its in-port's, or a node whose inputs are not its in-ports.
    Wire(String),
    /// A wire that breaks the backbone.
    Backbone(String),
    /// A wire that runs backward, which a cycle needs.
    Cycle(String),
    /// Other than one combiner and one `OUT`.
    Singleton(String),
    /// A post chain longer than [`MAX_POSTS`].
    PostChain(String),
    /// An occupant its slot does not take, or WGSL a node may not hold.
    Occupant(String),
    /// A malformed declaration line (1-based).
    Declaration { line: usize, why: String },
    /// A slot function with the wrong signature.
    Slot(String),
    /// The ledger did not validate.
    Ledger(String),
    /// A field name the read side does not have.
    Field(String),
    /// naga refused the assembled WGSL.
    Compile(String),
    /// The stain reads a field its read side does not fill (R-378).
    UnfilledField(String),
    /// A loop of a node that is not bounded ([`crate::loops`]), at this line (1-based) of the node's own source.
    Loop { line: Option<usize> },
}

impl fmt::Display for AssembleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssembleError::Declaration { line, why } => write!(f, "declaration, line {line}: {why}"),
            AssembleError::Loop { .. } => f.write_str("loop not bounded"),
            AssembleError::UnfilledField(field) => write!(
                f,
                "the stain reads `{field}`, which its field set misses: `sample_read` would leave it reading 0 (R-378)"
            ),
            AssembleError::Wire(s)
            | AssembleError::Backbone(s)
            | AssembleError::Cycle(s)
            | AssembleError::Singleton(s)
            | AssembleError::PostChain(s)
            | AssembleError::Occupant(s)
            | AssembleError::Slot(s)
            | AssembleError::Ledger(s)
            | AssembleError::Field(s)
            | AssembleError::Compile(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for AssembleError {}
