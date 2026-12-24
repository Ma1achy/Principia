//! What can change a stain's picture, proved over naga's IR (`render::assemble::matters`), and what its assembly drops.
//!
//! - Every shipped source (each registry entry in its slot, each field's source, each field's default ramp and its
//!   style post) declares no uniform and no input that can never reach its result (`shipped_controls_all_can_matter`).
//! - The proof's answers on fixtures written to be hard: a uniform that reaches only through a branch, only through a
//!   write through a pointer, only as `0 * x`; dead ones beside them; a choice that hides a control
//!   (`proof_on_fixtures`, `standing_names_the_setting`).
//! - On the GPU: every uniform, input, node result and field judged dead, set to NaN, infinity and random bits,
//!   changes no bit of the picture, and the assembly that drops them draws the same bits, over every shipped source
//!   and the fixtures, on two payloads: the presentation view of every row, the debug view of every fixture and of
//!   any row where it drops something else (`dead_things_change_no_bit_*`, in parts so a runner spreads them).
//!
//! Each property has a control arm, the proof's input broken one way: a branch's condition gone, a pointer write gone,
//! `0 * x` folded away, or a planted control that does nothing.

use render::assemble::matters::{self, Standing};
use render::assemble::{self, Kind, Node, Occupant, PortType, Shape, Uniform};
use render::codegen::Slot;
use render::colour::defaults::{self, Resolve};
use render::registry::{self, ZERO};
use validation::negative_control;

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

fn sim_key(name: &str) -> Option<f64> {
    matches!(name, "eps_E" | "eps_L").then_some(1.0 / 1_048_576.0)
}

/// Every shipped source, by name, with the shape of the slot function it defines and its text.
fn shipped() -> Vec<(String, Shape, String)> {
    let mut out = Vec::new();
    for e in registry::registry().unwrap_or_else(|e| panic!("{e}")) {
        out.push((format!("registry {}", e.id), e.slot, e.source));
    }
    for f in assemble::source_fields().unwrap_or_else(|e| panic!("{e}")) {
        let text = assemble::occupant_source(Kind::Source, &Occupant::Field(f.clone()))
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_default();
        out.push((format!("field {f}"), Shape::Source, text));
    }
    let l = ledger::payload::ledger();
    let resolve = Resolve { sim_key: &sim_key };
    for e in ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}")) {
        for slot in [Slot::Colour, Slot::Brightness] {
            let Ok(ramp) = defaults::field_ramp(&e, slot, &resolve) else {
                continue;
            };
            let (kind, occupant) = ramp.occupant();
            let text = assemble::occupant_source(kind, &occupant)
                .unwrap_or_else(|e| panic!("{e}"))
                .unwrap_or_default();
            out.push((
                format!("ramp {} {}", e.name, slot.shape().function()),
                slot.shape(),
                text,
            ));
            if slot == Slot::Brightness {
                out.push((
                    format!("ramp {} style post", e.name),
                    Shape::Recolour,
                    ramp.style_post(),
                ));
            }
        }
    }
    out
}

/// Each source in `sources` with a declared uniform or input that can never reach its result, and which.
fn never_matter(sources: &[(String, Shape, String)]) -> Vec<String> {
    sources
        .iter()
        .filter_map(|(name, kind, text)| {
            let dead =
                matters::never_matters(kind.kind(), text).unwrap_or_else(|e| panic!("{name}: {e}"));
            (!dead.is_empty()).then(|| format!("{name}: {}", dead.join(", ")))
        })
        .collect()
}

fn check_shipped(sources: &[(String, Shape, String)]) {
    let dead = never_matter(sources);
    println!(
        "shipped sources checked: {}; with a control that can never matter: {}",
        sources.len(),
        dead.len()
    );
    assert!(
        dead.is_empty(),
        "a shipped control can never matter: {}",
        dead.join("; ")
    );
}

#[test]
fn shipped_controls_all_can_matter() {
    check_shipped(&shipped());
}

negative_control!(
    shipped_controls_all_can_matter,
    "a shipped source with a planted uniform it never reads fails",
    expected = "a shipped control can never matter",
    {
        let mut s = shipped();
        let (name, kind, text) = s
            .iter()
            .find(|(n, ..)| n == "registry map/outcome_state")
            .cloned()
            .unwrap_or_else(|| panic!("no outcome_state"));
        s.push((
            format!("{name}, planted"),
            kind,
            format!("// @uniform planted: f32 = 0.5 [0, 1]\n{text}"),
        ));
        check_shipped(&s)
    }
);

// ── Fixtures ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// A colour that reads `k` only through a branch: which value it returns.
pub const BRANCH: &str = "// @uniform k: f32 = 0.25 [0, 1]
// @uniform unused: f32 = 0.5 [0, 1]
fn colour(ctx: Ctx) -> vec3<f32> {
    let spare = uniforms.unused * 2.0;
    if (uniforms.k > 0.5) {
        return vec3<f32>(1.0, 0.0, 0.0);
    }
    return vec3<f32>(0.0, 0.0, 1.0);
}
";

/// A colour that reads `k` only through a write through a pointer argument.
// A second `put` of `unused` into a variable nothing reads would count as live: the proof keeps one summary of `put`
// for every call, so what one call's pointer needs another's is given too. That loses no soundness, only a drop.
pub const POINTER: &str = "// @uniform k: f32 = 0.25 [0, 1]
// @uniform unused: f32 = 0.5 [0, 1]
fn put(p: ptr<function, f32>, v: f32) {
    *p = v;
}
fn colour(ctx: Ctx) -> vec3<f32> {
    var x = 0.0;
    var y = uniforms.unused;
    put(&x, uniforms.k);
    return vec3<f32>(x, 0.5, 0.5);
}
";

/// A colour that reads `k` only as `0 * k`, which is NaN when `k` is.
pub const ZERO_TIMES: &str = "// @uniform k: f32 = 0.25 [0, 1]
fn colour(ctx: Ctx) -> vec3<f32> {
    return vec3<f32>(0.5 + 0.0 * uniforms.k, 0.5, 0.5);
}
";

/// A post with two field inputs, reading the first and a field, ignoring the second and another field's read.
pub const INPUTS: &str = "// @input a
// @input b
// @uniform gain: f32 = 0.5 [0, 1]
// @uniform unused: vec3<f32> = (0.1, 0.2, 0.3)
fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {
    let ignored = ctx.inputs[1].x + ctx.sample.ftle + uniforms.unused.y;
    return rgb * uniforms.gain + vec3<f32>(ctx.inputs[0].x * 0.01, f32(ctx.sample.state) * 0.01, 0.0);
}
";

/// A colour whose dead reads of `x` and `n` sit where a constant zero would not compile: a divisor, a remainder's and
/// a logarithm's argument.
pub const DIVISOR: &str = "// @uniform gain: f32 = 0.5 [0, 1]
// @uniform x: f32 = 2.0 [1, 4]
// @uniform n: i32 = 3 [1, 9]
fn colour(ctx: Ctx) -> vec3<f32> {
    let a = 1.0 / uniforms.x;
    let b = 7 % uniforms.n;
    let c = log(uniforms.x);
    return vec3<f32>(uniforms.gain);
}
";

/// A colour whose choice decides which of two colours it draws.
pub const CHOICE: &str = r#"// @uniform mode: u32 = 0
// @control mode choice("first", "second") "Mode"
// @uniform first: vec3<f32> = (1.0, 0.0, 0.0)
// @control first colour "First"
// @uniform second: vec3<f32> = (0.0, 0.0, 1.0)
// @control second colour "Second"
fn colour(ctx: Ctx) -> vec3<f32> {
    if (uniforms.mode == 0u) {
        return uniforms.first;
    }
    return uniforms.second;
}
"#;

/// A colour that reads one gradient, and holds a second, a list and a lut it never reads into its result.
pub const GRADIENTS: &str = "// @uniform gain: f32 = 0.5 [0, 1]
// @uniform ramp: gradient<8> = oklab 0:(0.25, 0.0, 0.0) 1:(0.875, 0.0, 0.0)
// @uniform spare: gradient<4> = linear 0:(0.0, 0.0, 0.0) 1:(1.0, 1.0, 1.0)
// @uniform unused_list: list<vec3<f32>, 4> = [(1.0, 0.0, 0.0)]
// @uniform unused_lut: lut<8> = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 1.0]
fn colour(ctx: Ctx) -> vec3<f32> {
    let unused = gradient4_at(uniforms.spare, 0.5) + uniforms.unused_list.items[0u].xyz * 0.0;
    return gradient8_at(uniforms.ramp, ctx.inputs[0].x) * uniforms.gain;
}
";

fn live(kind: Kind, text: &str) -> Vec<bool> {
    matters::shader(kind, text)
        .unwrap_or_else(|e| panic!("{e}"))
        .never()
        .uniforms
}

fn check_fixtures(branch: &str) {
    // Pass criteria, written before the first run: `k` is live in BRANCH, POINTER and ZERO_TIMES; `unused` is dead in
    // BRANCH and POINTER; in INPUTS input `a`, `gain` and the field `state` are live, input `b`, `unused` and `ftle`
    // dead; CHOICE's three uniforms are all live.
    assert_eq!(
        live(Kind::Map, branch),
        [true, false],
        "the proof on BRANCH"
    );
    assert_eq!(
        live(Kind::Map, POINTER),
        [true, false],
        "the proof on POINTER"
    );
    assert_eq!(
        live(Kind::Map, ZERO_TIMES),
        [true],
        "the proof on ZERO_TIMES"
    );
    let s = matters::shader(Kind::Map, INPUTS).unwrap_or_else(|e| panic!("{e}"));
    let r = s.never();
    assert_eq!(r.uniforms, [true, false], "the proof on INPUTS");
    assert_eq!(r.inputs, [true, false], "the proof on INPUTS");
    assert_eq!(r.values, [true], "the proof on INPUTS");
    assert!(
        r.fields.contains("state") && !r.fields.contains("ftle"),
        "the proof on INPUTS: {:?}",
        r.fields
    );
    assert_eq!(
        live(Kind::Map, CHOICE),
        [true, true, true],
        "the proof on CHOICE"
    );
}

#[test]
fn proof_on_fixtures() {
    check_fixtures(BRANCH);
}

negative_control!(
    proof_on_fixtures,
    "BRANCH with its condition gone: `k` is dead",
    expected = "the proof on BRANCH",
    check_fixtures(&BRANCH.replace("uniforms.k > 0.5", "false"))
);

// A picture cannot show this one on every backend: lavapipe draws `0.5 + 0.0 * k` as 0.5 for `k` NaN or infinite,
// folding the product itself. The proof must not: an IEEE backend draws NaN.
fn check_zero_times(text: &str) {
    assert_eq!(
        live(Kind::Map, text),
        [true],
        "the proof judged `0 * k`'s `k` dead"
    );
}

#[test]
fn zero_times_reaches() {
    // Pass criterion: `k` in `0.0 * k` can reach the picture.
    check_zero_times(ZERO_TIMES);
}

negative_control!(
    zero_times_reaches,
    "ZERO_TIMES with `0 * x` folded to 0: `k` is dead",
    expected = "judged `0 * k`'s `k` dead",
    check_zero_times(&ZERO_TIMES.replace("0.5 + 0.0 * uniforms.k", "0.5"))
);

/// DIVISOR assembled: its dead `x` and `n` are dropped and it compiles.
fn check_divisor(text: &str) {
    let stain = Stain::new(showing(Shape::Colour, Occupant::Custom(text.into())))
        .unwrap_or_else(|e| panic!("{e}"));
    let f = assemble::assemble(&stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("the dropping assembly of DIVISOR does not compile: {e}"));
    let gone: Vec<&str> = f
        .dropped
        .uniforms
        .iter()
        .map(|(_, u)| u.name.as_str())
        .collect();
    assert_eq!(gone, ["x", "n"], "DIVISOR's dead uniforms");
}

#[test]
fn a_dead_divisor_assembles() {
    // Pass criterion: DIVISOR's `x` and `n` are dropped, and the assembly that drops them compiles.
    check_divisor(DIVISOR);
}

negative_control!(
    a_dead_divisor_assembles,
    "DIVISOR with the dead reads given their type's zero as a constant, which naga folds and refuses",
    expected = "does not compile",
    check_divisor(&DIVISOR.replace("uniforms.x", "(f32())").replace("uniforms.n", "(i32())"))
);

fn standing(text: &str, mode: f64) -> Vec<Standing> {
    let s = matters::shader(Kind::Map, text).unwrap_or_else(|e| panic!("{e}"));
    s.standing(&|u: &Uniform| {
        if u.name == "mode" {
            vec![mode]
        } else {
            u.default.clone()
        }
    })
}

#[test]
fn standing_names_the_setting() {
    // Pass criterion: with `mode` at 0 (first), `second` cannot matter now and setting `mode` to 1 makes it; with
    // `mode` at 1, `first` likewise needs 0; `mode` itself always matters; BRANCH's `unused` never does.
    let at = |mode: f64, uniform: &str, value: f64| {
        let s = standing(CHOICE, mode);
        let names = ["mode", "first", "second"];
        let k = names.iter().position(|n| *n == uniform).unwrap_or(0);
        assert_eq!(s[0], Standing::Matters, "mode at {mode}: {s:?}");
        let other = 3 - k;
        assert_eq!(s[other], Standing::Matters, "mode at {mode}: {s:?}");
        match &s[k] {
            Standing::NotNow { needs: Some(n) } => {
                assert_eq!((n.uniform.as_str(), n.value), ("mode", value), "{s:?}")
            }
            other => panic!("mode at {mode}: `{uniform}` is {other:?}, not dimmed with a setting"),
        }
    };
    at(0.0, "second", 1.0);
    at(1.0, "first", 0.0);
    let s = matters::shader(Kind::Map, BRANCH).unwrap_or_else(|e| panic!("{e}"));
    let b = s.standing(&|u: &Uniform| u.default.clone());
    assert_eq!(b, [Standing::Matters, Standing::Never]);
}

negative_control!(
    standing_names_the_setting,
    "the standing at mode 1 read as mode 0's: `second` matters there",
    expected = "not dimmed with a setting",
    {
        let s = standing(CHOICE, 1.0);
        match &s[2] {
            Standing::NotNow { needs: Some(_) } => {}
            other => panic!("`second` is {other:?}, not dimmed with a setting"),
        }
    }
);
/// What feeds a node's in-ports, by the type each takes.
struct Feeds {
    field: Option<usize>,
    colour: Option<usize>,
    value: Option<usize>,
}

/// A node of `kind` and `occupant`, each in-port fed by `feeds`; a variadic node is given two inputs.
fn fed(kind: Kind, occupant: Occupant, feeds: &Feeds) -> Node {
    let d = assemble::declaration(kind, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let shape = assemble::occupant_shape(kind, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let inputs: Vec<Option<usize>> = assemble::in_ports(kind, shape, &d, 2)
        .iter()
        .map(|p| match p {
            PortType::Field => feeds.field,
            PortType::Vec3 => feeds.colour,
            PortType::F32 => feeds.value,
        })
        .collect();
    node(kind, occupant, &inputs)
}

/// A graph showing `occupant`, a node of the shape `shape`, as `declared_code.rs` shows each row: over the zero
/// source, or the shipped number where the node reads values, with a colour ahead of it where it reads one, into OUT.
pub fn showing(shape: Shape, occupant: Occupant) -> Vec<Node> {
    let show = Occupant::Custom(
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }"
            .into(),
    );
    let zero = || node(Kind::Source, Occupant::Named(ZERO.to_owned()), &[]);
    let number = || node(Kind::Constant, Occupant::Named("number".into()), &[]);
    let on_zero = Feeds {
        field: Some(0),
        colour: None,
        value: None,
    };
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
    let mut g = match shape {
        Shape::Source => vec![
            node(Kind::Source, occupant, &[]),
            fed(Kind::Map, show, &on_zero),
        ],
        Shape::Colour | Shape::Value => vec![zero(), fed(shape.kind(), occupant, &on_zero)],
        Shape::Recolour | Shape::Measure | Shape::Combine => {
            vec![
                zero(),
                fed(Kind::Map, show, &on_zero),
                fed(shape.kind(), occupant, &after_show),
            ]
        }
        Shape::Number | Shape::Swatch => vec![node(Kind::Constant, occupant, &[])],
        Shape::Math | Shape::Compose => vec![number(), fed(shape.kind(), occupant, &on_number)],
    };
    let last = g.len() - 1;
    g.push(node(Kind::Out, Occupant::None, &[Some(last)]));
    g
}

// ── On the GPU: nothing judged dead changes a bit ─────────────────────────────────────────────────────────────────

use render::assemble::{Fragment, Stain, Tier, View};
use render::bind;
use render::headless::{self, Draw, Target};
use render::pipeline_cache::{block_layout, encode};
use validation::golden_scene::{self, Scene};
use validation::gpu::GpuHarness;

/// The payloads every row is drawn over: the outcome scene's states, failures and not-a-system samples, and the
/// detail view's, whose words, FTLEs and flags vary sample by sample.
fn payloads() -> Vec<Scene> {
    ["outcome", "detail_view"]
        .into_iter()
        .map(|n| golden_scene::scene(n).unwrap_or_else(|e| panic!("{e}")))
        .collect()
}

/// A round of poison. Every input, node result and field judged dead is poisoned pixel by pixel, NaN, +infinity,
/// -infinity or random bits by the pixel's place and the round's salt, so every tile holds each; every dead uniform
/// is poisoned in its block, one value a round: NaN, then ±infinity by component, then random bits.
#[derive(Clone, Copy, Debug)]
struct Poison {
    salt: u32,
}

const ROUNDS: [Poison; 3] = [Poison { salt: 0 }, Poison { salt: 1 }, Poison { salt: 2 }];

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

impl Poison {
    /// The bits of component `k` of a dead uniform this round: an `f32`'s, or an integer's.
    fn bits(self, k: u32, float: bool) -> u32 {
        match (self.salt, float) {
            (0, true) => 0x7fc0_0000,
            (1, true) => [0x7f80_0000, 0xff80_0000][k as usize % 2],
            (0, false) => 0xffff_ffff,
            (1, false) => 0x8000_0000,
            _ => hash(0x9e37_79b9 ^ k.wrapping_mul(0x2545_f491)),
        }
    }

    /// A WGSL expression of type `ty` poisoned this round at the pixel `at`, never a constant expression: WGSL refuses
    /// a non-finite one.
    fn wgsl(self, ty: &str, at: &str) -> String {
        let salt = self.salt;
        let scalar = |k: u32, s: &str| match s {
            "f32" => format!("poison_f32({at}, {k}u, {salt}u)"),
            "u32" => format!("poison_u32({at}, {k}u, {salt}u)"),
            "i32" => format!("bitcast<i32>(poison_u32({at}, {k}u, {salt}u))"),
            "bool" => format!("((poison_u32({at}, {k}u, {salt}u) & 1u) == 1u)"),
            other => panic!("no poison for `{other}`"),
        };
        if let Some(inner) = ty.strip_prefix("array<").and_then(|t| t.strip_suffix('>')) {
            let (elem, n) = inner
                .rsplit_once(',')
                .unwrap_or_else(|| panic!("no length in `{ty}`"));
            let n: usize = n.trim().parse().unwrap_or_else(|e| panic!("`{ty}`: {e}"));
            let parts: Vec<String> = (0..n).map(|_| self.wgsl(elem.trim(), at)).collect();
            return format!("{ty}({})", parts.join(", "));
        }
        if let Some(inner) = ty.strip_prefix("vec").and_then(|t| t.get(2..t.len() - 1)) {
            let n: u32 = ty[3..4].parse().unwrap_or(4);
            let parts: Vec<String> = (0..n).map(|k| scalar(k, inner)).collect();
            return format!("{ty}({})", parts.join(", "));
        }
        scalar(0, ty)
    }
}

/// The helpers a poisoned source calls: NaN, ±infinity or random bits by the pixel's place, component and salt.
const POISON_FNS: &str = "
fn poison_hash(n: u32) -> u32 {
    var x = n ^ (n >> 16u);
    x = x * 0x7feb352du;
    x = x ^ (x >> 15u);
    x = x * 0x846ca68bu;
    return x ^ (x >> 16u);
}
fn poison_u32(xy: vec2<f32>, k: u32, salt: u32) -> u32 {
    let n = u32(xy.x) * 7u + u32(xy.y) * 13u + k * 3u + salt;
    switch n % 4u {
        case 0u { return 0x7fc00000u; }
        case 1u { return 0x7f800000u; }
        case 2u { return 0xff800000u; }
        default { return poison_hash(n); }
    }
}
fn poison_f32(xy: vec2<f32>, k: u32, salt: u32) -> f32 { return bitcast<f32>(poison_u32(xy, k, salt)); }
";

/// The type of member `name` of the struct `ty` as `source` declares it.
fn member_type(source: &str, ty: &str, name: &str) -> String {
    let start = source
        .find(&format!("struct {ty} {{"))
        .unwrap_or_else(|| panic!("no struct {ty}"));
    let body = &source[start
        ..source[start..]
            .find('}')
            .map_or(source.len(), |e| start + e)];
    body.lines()
        .filter_map(|l| l.trim().strip_prefix(&format!("{name}:")))
        .map(|t| t.trim().trim_end_matches(',').to_owned())
        .next()
        .unwrap_or_else(|| panic!("no member {name} of {ty}"))
}

/// `kept`'s source with everything `dropped` names as dead poisoned `p`: each dead node's result, each dead wire's
/// value and each dead field as its read side hands it to the stain. Its dead uniforms are poisoned in their blocks.
fn poisoned(kept: &Fragment, dropped: &Fragment, p: Poison) -> String {
    fn swap(s: &mut String, from: &str, to: &str) {
        assert!(s.contains(from), "the kept source has no `{from}`");
        *s = s.replacen(from, to, 1);
    }
    let mut s = kept.source.clone();
    let d = &dropped.dropped;
    let at = "ctx.frag_xy";
    for &i in &d.nodes {
        // The dead node's result: its statement is replaced by one of the type the dropped source names for it.
        let head = format!("    let v{i} = ");
        let ty = dropped
            .source
            .lines()
            .find_map(|l| l.strip_prefix(&head))
            .map(|rest| match rest.trim_end_matches(';') {
                "vec4<f32>()" => "vec4<f32>",
                "vec3<f32>()" => "vec3<f32>",
                "0.0" => "f32",
                other => panic!("node {i}'s dropped stand-in is `{other}`"),
            })
            .unwrap_or_else(|| panic!("the dropped source has no node {i}"));
        let start = s
            .find(&head)
            .unwrap_or_else(|| panic!("the kept source has no node {i}"));
        let end = start + s[start..].find(';').expect("a statement");
        s.replace_range(start..end, &format!("{head}{}", p.wgsl(ty, at)));
    }
    for &(i, k) in &d.inputs {
        let wire = format!("    c{i}.inputs[{k}] = ");
        let start = s.find(&wire).unwrap_or_else(|| panic!("no wire `{wire}`"));
        let end = start + s[start..].find(';').unwrap_or(0);
        s.replace_range(start..end, &format!("{wire}{}", p.wgsl("vec4<f32>", at)));
    }
    // In `shade_at`, before the context's pixel is set: the argument's.
    let at = "frag_xy";
    let mut fields = String::new();
    for f in kept.fields.iter().filter(|f| !dropped.fields.contains(f)) {
        let (path, ty) = match f.strip_prefix("ic.") {
            Some(m) => (format!("ctx.ic.{m}"), member_type(&s, "ICDescriptor", m)),
            None if f.starts_with("word.") => (format!("ctx.sample.{f}"), "u32".to_owned()),
            None => (format!("ctx.sample.{f}"), member_type(&s, "SimState", f)),
        };
        fields.push_str(&format!("    {path} = {};\n", p.wgsl(&ty, at)));
    }
    let after = "    ctx.ic = ic_read(i);\n";
    swap(&mut s, after, &format!("{after}{fields}"));
    s.push_str(POISON_FNS);
    s
}

/// Draws `fragment` over `scene`'s payload into an `Rgba32Float` target, each node block holding its declared defaults
/// but where `bits(node, uniform)` gives a uniform's raw component bits, which may be any bits at all.
fn draw(
    h: &GpuHarness,
    fragment: &Fragment,
    source: &str,
    scene: &Scene,
    bits: &dyn Fn(usize, &Uniform) -> Option<Vec<u32>>,
) -> Vec<u32> {
    use wgpu::util::DeviceExt;
    let device = h.device();
    let module = bind::preset_module(source);
    let bytes = scene.set.bytes_at(Tier::FULL.has_ftle);
    let bound = bind::upload(device, &bytes.payload().read_by(source), &scene.context);
    let buffer = |label: &str, contents: &[u8], usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage,
        })
    };
    let words: Vec<u8> =
        ledger::gen::prelude::uniform_words_with(scene.context.grid.e, [0.1, 0.2, 0.3])
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
    let first = ledger::gen::prelude::uniforms_binding();
    let mut buffers = vec![(
        first.binding,
        buffer("prelude", &words, wgpu::BufferUsages::UNIFORM),
    )];
    for block in &fragment.uniforms {
        let (offsets, size) = block_layout(&block.uniforms);
        let mut contents = vec![0u8; size as usize];
        for (u, &at) in block.uniforms.iter().zip(&offsets) {
            let v: Vec<u8> = match bits(block.node, u) {
                Some(b) => b.iter().flat_map(|w| w.to_le_bytes()).collect(),
                None => encode(u.ty, &u.default),
            };
            contents[at as usize..at as usize + v.len()].copy_from_slice(&v);
        }
        buffers.push((
            block.binding,
            buffer("node", &contents, wgpu::BufferUsages::UNIFORM),
        ));
    }
    let entry = |binding: u32, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let entries: Vec<_> = buffers
        .iter()
        .map(|(b, _)| entry(*b, wgpu::BufferBindingType::Uniform))
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &entries,
    });
    let group_entries: Vec<_> = buffers
        .iter()
        .map(|(b, buf)| wgpu::BindGroupEntry {
            binding: *b,
            resource: buf.as_entire_binding(),
        })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &group_entries,
    });
    let counts = buffer("counts", &[0u8; 12], wgpu::BufferUsages::STORAGE);
    let counts_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[entry(
            assemble::DEBUG_COUNTS_BINDING,
            wgpu::BufferBindingType::Storage { read_only: false },
        )],
    });
    let counts_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &counts_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: assemble::DEBUG_COUNTS_BINDING,
            resource: counts.as_entire_binding(),
        }],
    });
    let [_, l1, l2] = bound.layout_refs();
    let [_, g1, g2] = bound.group_refs();
    let mut layouts = vec![&layout, l1, l2];
    let mut groups = vec![&group, g1, g2];
    if fragment.debug_arm {
        layouts.push(&counts_layout);
        groups.push(&counts_group);
    }
    let (width, height) = scene.context.grid.target();
    let image = headless::render(
        device,
        h.queue(),
        &Draw {
            module: &module,
            entry: bind::PRESET_ENTRY,
            layouts: &layouts,
            groups: &groups,
        },
        Target {
            width,
            height,
            format: wgpu::TextureFormat::Rgba32Float,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    image
        .bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

/// The rows: every shipped source shown as `declared_code.rs` shows it, and the fixtures.
fn rows() -> Vec<(String, Vec<Node>)> {
    let mut out: Vec<(String, Vec<Node>)> = Vec::new();
    for (name, shape, text) in shipped() {
        let occupant = match name.strip_prefix("registry ") {
            Some(_) => Occupant::Custom(text),
            None => match name.strip_prefix("field ") {
                Some(f) => Occupant::Field(f.to_owned()),
                None => Occupant::Custom(text),
            },
        };
        out.push((name, showing(shape, occupant)));
    }
    out.extend(fixture_rows());
    out
}

fn fixture_rows() -> Vec<(String, Vec<Node>)> {
    vec![
        (
            "fixture branch".into(),
            showing(Shape::Colour, Occupant::Custom(BRANCH.into())),
        ),
        (
            "fixture pointer".into(),
            showing(Shape::Colour, Occupant::Custom(POINTER.into())),
        ),
        (
            "fixture zero times".into(),
            showing(Shape::Colour, Occupant::Custom(ZERO_TIMES.into())),
        ),
        (
            "fixture inputs".into(),
            showing(Shape::Colour, Occupant::Custom(INPUTS.into())),
        ),
        (
            "fixture divisor".into(),
            showing(Shape::Colour, Occupant::Custom(DIVISOR.into())),
        ),
        (
            "fixture choice".into(),
            showing(Shape::Colour, Occupant::Custom(CHOICE.into())),
        ),
        (
            "fixture gradients".into(),
            showing(Shape::Colour, Occupant::Custom(GRADIENTS.into())),
        ),
    ]
}

/// What a run of [`check_rows`] found: rows drawn, rows with something dropped, and each thing poisoned.
#[derive(Default, Debug)]
struct Tally {
    rows: usize,
    dropped_rows: usize,
    uniforms: usize,
    inputs: usize,
    nodes: usize,
    fields: usize,
    draws: usize,
    /// The rows, by view, the proof could not follow: in them nothing is judged dead.
    unfollowed: Vec<String>,
    /// The rows whose debug view drops what their presentation view does, not drawn again.
    debug_as_presented: usize,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.rows += o.rows;
        self.dropped_rows += o.dropped_rows;
        self.uniforms += o.uniforms;
        self.inputs += o.inputs;
        self.nodes += o.nodes;
        self.fields += o.fields;
        self.draws += o.draws;
        self.unfollowed.extend(o.unfollowed.iter().cloned());
        self.debug_as_presented += o.debug_as_presented;
    }
}

/// How a row's graph is assembled in a view with what was judged dead dropped.
type Dropping = fn(&[Node], View) -> Fragment;

/// The shipped assembly that drops.
fn dropping(g: &[Node], view: View) -> Fragment {
    let stain = Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{e}"));
    assemble::assemble_view(&stain, Tier::FULL, view).unwrap_or_else(|e| panic!("{e}"))
}

/// `g` with each custom node's text passed through `edit`.
#[cfg(feature = "controls")]
fn with_text(g: &[Node], edit: impl Fn(&str) -> String) -> Vec<Node> {
    g.iter()
        .map(|n| match &n.occupant {
            Occupant::Custom(t) => Node {
                occupant: Occupant::Custom(edit(t)),
                ..n.clone()
            },
            _ => n.clone(),
        })
        .collect()
}

/// The assembly that drops, of the graph with each branch's condition gone: what a proof that did not demand
/// conditions would judge dead is dropped, though the picture it is drawn beside still reads it.
#[cfg(feature = "controls")]
fn dropping_without_conditions(g: &[Node], view: View) -> Fragment {
    dropping(
        &with_text(g, |t| t.replace("uniforms.k > 0.5", "false")),
        view,
    )
}

/// The assembly that drops, of the graph with each write through a pointer gone, as above.
#[cfg(feature = "controls")]
fn dropping_without_pointer_writes(g: &[Node], view: View) -> Fragment {
    dropping(
        &with_text(g, |t| t.replace("put(&x, uniforms.k);", "put(&x, 0.0);")),
        view,
    )
}

/// Row `name` in each view, over `scene`: drawn kept at its defaults, kept with everything judged dead poisoned, a
/// round for each way a dead uniform is poisoned (one where there is none), and dropped; each the same bits as the
/// first.
fn check_row(
    h: &GpuHarness,
    name: &str,
    g: &[Node],
    scene: &Scene,
    t: &mut Tally,
    every_view: bool,
    dropping: Dropping,
) {
    let stain = Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{name}: {e}"));
    t.rows += 1;
    let mut presented = None;
    for view in [View::Presentation, View::Debug] {
        let kept = assemble::assemble_kept(&stain, Tier::FULL, view)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let dropped = dropping(g, view);
        let d = &dropped.dropped;
        let gone: Vec<&String> = kept
            .fields
            .iter()
            .filter(|f| !dropped.fields.contains(f))
            .collect();
        let fewer = gone.len();
        // The debug arm reads the sample itself, so what it shares with the stain is live in it: where the debug view
        // drops what the presentation view does, the poison reaches the arm through nothing the first draw did not
        // test. Drawing it again would double the sweep's GPU time for no new path.
        let this = (
            d.clone(),
            gone.into_iter().cloned().collect::<Vec<String>>(),
        );
        if view == View::Debug && !every_view && presented.as_ref() == Some(&this) {
            t.debug_as_presented += 1;
            continue;
        }
        presented = Some(this);
        if d.nodes.is_empty() && d.inputs.is_empty() && d.uniforms.is_empty() && fewer == 0 {
            assert_eq!(
                kept.source, dropped.source,
                "{name} {view:?}: nothing dropped, yet the code changed"
            );
            continue;
        }
        if view == View::Presentation {
            t.dropped_rows += 1;
            t.uniforms += d.uniforms.len();
            t.inputs += d.inputs.len();
            t.nodes += d.nodes.len();
            t.fields += fewer;
        }
        let want = draw(h, &kept, &kept.source, scene, &|_, _| None);
        let rounds = if d.uniforms.is_empty() {
            &ROUNDS[..1]
        } else {
            &ROUNDS[..]
        };
        for &p in rounds {
            let source = poisoned(&kept, &dropped, p);
            let bits = |node: usize, u: &Uniform| {
                d.uniforms
                    .iter()
                    .any(|(n, v)| *n == node && v == u)
                    .then(|| {
                        let float = !matches!(
                            u.ty,
                            assemble::UniformType::I32 | assemble::UniformType::U32
                        );
                        // A gradient, list or lut has no components: poison each word of its struct.
                        let words = match u.ty.components() {
                            0 => render::assemble::params::align_size(u.ty).1 as u32 / 4,
                            n => n as u32,
                        };
                        (0..words).map(|k| p.bits(k, float)).collect()
                    })
            };
            let got = draw(h, &kept, &source, scene, &bits);
            t.draws += 1;
            let differ = got.iter().zip(&want).filter(|(a, b)| a != b).count();
            assert!(
                differ == 0,
                "{name} {view:?} on `{}`: poisoning what was judged dead ({p:?}) changed a bit of {differ} \
                 channel(s); dropped {d:?}",
                scene.name
            );
        }
        let got = draw(h, &dropped, &dropped.source, scene, &|_, _| None);
        t.draws += 2;
        let differ = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        assert!(
            differ == 0,
            "{name} {view:?} on `{}`: the assembly that drops changed a bit of {differ} channel(s)",
            scene.name
        );
    }
}

/// Every row checked ([`check_row`]), over the payloads in turn, the rows shared among threads on one device.
fn check_rows(h: &GpuHarness, rows: &[(String, Vec<Node>)]) -> Tally {
    let scenes = payloads();
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(1);
    let rows: Vec<(usize, &(String, Vec<Node>))> = rows.iter().enumerate().collect();
    let chunk = rows.len().div_ceil(threads).max(1);
    let mut t = Tally::default();
    std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks(chunk)
            .map(|part| {
                let scenes = &scenes;
                s.spawn(move || {
                    let mut t = Tally::default();
                    for (k, (name, g)) in part {
                        let fixture = name.starts_with("fixture ");
                        check_row(
                            h,
                            name,
                            g,
                            &scenes[k % scenes.len()],
                            &mut t,
                            fixture,
                            dropping,
                        );
                    }
                    t
                })
            })
            .collect();
        for handle in handles {
            t.add(
                &handle
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e)),
            );
        }
    });
    t
}

/// A fixture row checked over every payload.
#[cfg(feature = "controls")]
fn check_fixture(h: &GpuHarness, name: &str, dropping: Dropping) {
    let (_, g) = fixture_rows()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no fixture `{name}`"));
    for scene in payloads() {
        check_row(h, name, &g, &scene, &mut Tally::default(), true, dropping);
    }
}

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// The parts the rows are checked in, so a test runner spreads them.
const PARTS: usize = 16;

/// Part `part` of the rows: each row whose place is `part` modulo [`PARTS`].
fn part(part: usize) -> Vec<(String, Vec<Node>)> {
    rows()
        .into_iter()
        .enumerate()
        .filter(|(k, _)| k % PARTS == part)
        .map(|(_, r)| r)
        .collect()
}

fn check_part(k: usize) {
    // Pass criterion: no channel of any pixel differs, by a single bit, between a row drawn kept at its defaults and
    // drawn with what was judged dead poisoned, or drawn as the assembly that drops it.
    let h = gpu();
    let started = std::time::Instant::now();
    let t = check_rows(&h, &part(k));
    println!("part {k}: {t:?}, in {:.1?}", started.elapsed());
}

/// The fixture row `name` checked with what is dropped judged from the graph with its input broken.
#[cfg(feature = "controls")]
fn broken(name: &str, dropping: Dropping) {
    check_fixture(&gpu(), name, dropping);
}

macro_rules! parts {
    ($($test:ident: $k:expr, $dropping:ident, $fixture:literal;)*) => {$(
        #[test]
        fn $test() {
            check_part($k);
        }

        negative_control!(
            $test,
            "what a broken proof would judge dead is dropped, though it reaches the picture, and the picture changes",
            expected = "changed a bit",
            broken($fixture, $dropping)
        );
    )*};
}

parts! {
    dead_things_change_no_bit_0: 0, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_1: 1, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_2: 2, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_3: 3, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_4: 4, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_5: 5, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_6: 6, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_7: 7, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_8: 8, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_9: 9, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_10: 10, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_11: 11, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_12: 12, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_13: 13, dropping_without_pointer_writes, "fixture pointer";
    dead_things_change_no_bit_14: 14, dropping_without_conditions, "fixture branch";
    dead_things_change_no_bit_15: 15, dropping_without_pointer_writes, "fixture pointer";
}

/// What the proof drops over every row, a presentation view, counted without drawing, the rows shared among threads;
/// and the rows, by view, it could not follow.
fn tally() -> Tally {
    let rows = rows();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let chunk = rows.len().div_ceil(threads).max(1);
    let mut t = Tally::default();
    std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    let mut t = Tally::default();
                    for (name, g) in part {
                        tally_row(name, g, &mut t);
                    }
                    t
                })
            })
            .collect();
        for h in handles {
            t.add(&h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        }
    });
    t
}

fn tally_row(name: &str, g: &[Node], t: &mut Tally) {
    let stain = Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let kept = assemble::assemble_kept(&stain, Tier::FULL, View::Presentation)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let f = assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    let d = &f.dropped;
    t.rows += 1;
    t.dropped_rows += usize::from(kept.source != f.source);
    t.uniforms += d.uniforms.len();
    t.inputs += d.inputs.len();
    t.nodes += d.nodes.len();
    t.fields += kept.fields.iter().filter(|x| !f.fields.contains(x)).count();
    for view in [View::Presentation, View::Debug] {
        if !matters::followed(&stain, Tier::FULL, view).unwrap_or_else(|e| panic!("{name}: {e}")) {
            t.unfollowed.push(format!("{name} {view:?}"));
        }
    }
}

fn check_each_kind(t: &Tally) {
    assert!(
        t.unfollowed.is_empty(),
        "the proof could not follow {:?}",
        t.unfollowed
    );
    assert!(
        t.uniforms > 0 && t.inputs > 0 && t.nodes > 0 && t.fields > 0,
        "not every kind is dropped somewhere: {t:?}"
    );
}

#[test]
fn something_of_each_kind_is_dropped() {
    // Pass criterion: the proof follows every row in both views, so none passes the picture tests for having nothing
    // judged dead; and over the rows at least one uniform, input, node and field is dropped, so those tests poison
    // something of each kind.
    let t = tally();
    println!("{t:?}");
    check_each_kind(&t);
}

negative_control!(
    something_of_each_kind_is_dropped,
    "the tally with its dropped uniforms taken away",
    expected = "not every kind is dropped somewhere",
    check_each_kind(&Tally {
        uniforms: 0,
        ..tally()
    })
);

// ── Question 3: what can change a stain's picture ─────────────────────────────────────────────────────────────────

fn changes(colour: &str) -> matters::Changes {
    let g = showing(Shape::Colour, Occupant::Custom(colour.into()));
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{e}"));
    matters::stain_changes(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"))
}

fn check_changes(cases: &[(&str, &str, bool, bool, bool)]) {
    for &(name, colour, data, pixel, constant) in cases {
        let c = changes(colour);
        assert_eq!(
            (!c.fields.is_empty(), c.pixel, c.constant()),
            (data, pixel, constant),
            "{name}: what can change the picture: {c:?}"
        );
    }
}

/// Each colour: whether it reads a field, the pixel's place, and nothing at all.
const CHANGES: [(&str, &str, bool, bool, bool); 4] = [
    ("flat", "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); }", false, false, true),
    (
        "a field",
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.sample.d_min); }",
        true,
        false,
        false,
    ),
    (
        "a pixel",
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.frag_xy.x); }",
        false,
        true,
        false,
    ),
    (
        "a field read into nothing",
        "fn colour(ctx: Ctx) -> vec3<f32> { let x = ctx.sample.d_min + ctx.frag_xy.y; return vec3<f32>(0.5); }",
        false,
        false,
        true,
    ),
];

#[test]
fn what_changes_the_picture() {
    // Pass criterion: as `CHANGES` says, for each of its four colours.
    check_changes(&CHANGES);
}

negative_control!(
    what_changes_the_picture,
    "the field read into nothing, expected to change the picture",
    expected = "what can change the picture",
    check_changes(&[(
        "a field read into nothing",
        CHANGES[3].1,
        true,
        false,
        false
    )])
);

// ── The standard treatment of invalid pixels, on the GPU ──────────────────────────────────────────────────────────

/// A colour with no validity code: the sample's `d_min` as grey, whatever the sample is.
const PLAIN: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.sample.d_min); }";

/// The same colour saying it handles validity itself, with none: bad pixels drawn as data.
const BARE: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.sample.d_min); }";

/// The same colour with the standard treatment written by hand, as a source that handles validity itself writes it.
const BY_HAND: &str = "fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) { return canvas_background(); }
    if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) { return PRESENT_INVALID; }
    return vec3<f32>(ctx.sample.d_min);
}";

/// The margin as it was written before the assembler gave it its guards: both guards in its own code.
const MARGIN_OWN: &str = include_str!("data/margin_own_validity.wgsl");

/// `colour` as the colour node over two sources, `d_min` and `S`, into OUT.
fn over_two_fields(colour: &str) -> Vec<Node> {
    vec![
        node(Kind::Source, Occupant::Field("d_min".into()), &[]),
        node(Kind::Source, Occupant::Field("S".into()), &[]),
        node(
            Kind::Map,
            Occupant::Custom(colour.into()),
            &[Some(0), Some(1)],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ]
}

/// Every payload's picture of `g` in the presentation view, the nodes' blocks at their defaults.
fn pictures(h: &GpuHarness, g: Vec<Node>) -> Vec<Vec<u32>> {
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{e}"));
    let fragment = assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    payloads()
        .iter()
        .map(|scene| draw(h, &fragment, &fragment.source, scene, &|_, _| None))
        .collect()
}

fn check_plain_colour_is_treated(plain: &str) {
    // Pass criterion, written before the first run: over both payloads, which hold samples that are `sim_failed`,
    // `decode_failed` and not a system, the picture of a colour with no validity code is bit for bit the picture of the
    // same colour with the treatment written by hand; and the colour, drawn with no wrapper, is not (so the payloads
    // hold pixels the treatment changes).
    let h = gpu();
    let wrapped = pictures(&h, showing(Shape::Colour, Occupant::Custom(plain.into())));
    let by_hand = pictures(&h, showing(Shape::Colour, Occupant::Custom(BY_HAND.into())));
    assert_eq!(wrapped, by_hand, "a plain colour is not drawn as treated");
    let bare = pictures(&h, showing(Shape::Colour, Occupant::Custom(BARE.into())));
    assert_ne!(
        bare, by_hand,
        "the payloads hold no pixel the standard treatment changes"
    );
}

#[test]
fn a_custom_with_no_validity_code_draws_an_invalid_pixel_as_invalid() {
    check_plain_colour_is_treated(PLAIN);
}

negative_control!(
    a_custom_with_no_validity_code_draws_an_invalid_pixel_as_invalid,
    "the same check on a colour the wrapper passes over: it draws bad pixels as data",
    expected = "a plain colour is not drawn as treated",
    check_plain_colour_is_treated(BARE)
);

fn check_margin_is_as_it_was(unwrapped: bool) {
    // Pass criterion, written before the first run: the shipped margin, which no longer guards itself, draws every
    // pixel of both payloads bit for bit as the margin with both guards in its own code did.
    let h = gpu();
    let shipped = registry::registry()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|e| e.id == "map/margin")
        .unwrap_or_else(|| panic!("no margin"))
        .source;
    assert!(
        !shipped.contains("STATE_SIM_FAILED") && !shipped.contains("ctx.validity"),
        "the shipped margin still guards itself"
    );
    // Said to handle validity itself, the margin is not wrapped either.
    let shipped = if unwrapped {
        format!("{shipped}\nconst HANDLES_VALIDITY: bool = true;\n")
    } else {
        shipped
    };
    let new = pictures(&h, over_two_fields(&shipped));
    let old = pictures(&h, over_two_fields(MARGIN_OWN));
    assert_eq!(new, old, "the margin draws differently from before");
}

#[test]
fn the_margin_without_its_own_guards_draws_as_before() {
    check_margin_is_as_it_was(false);
}

negative_control!(
    the_margin_without_its_own_guards_draws_as_before,
    "the same check on the margin the wrapper passes over: it is drawn unguarded",
    expected = "the margin draws differently from before",
    check_margin_is_as_it_was(true)
);

fn check_marked_builtins_are_untouched(read: fn(String) -> String) {
    // Pass criterion, written before the first run: every shipped colour and brightness that says it handles validity
    // itself assembles with no standard treatment around it, so its picture is the one its own code draws; at least 60
    // are checked, and the margin, which does not say it, is wrapped.
    let mut checked = 0;
    for (name, shape, text) in shipped() {
        if !matches!(shape, Shape::Colour | Shape::Value) {
            continue;
        }
        let marked =
            text.contains("handles_validity();") || text.contains("const HANDLES_VALIDITY");
        let source = pictured_source(shape, read(text));
        let wrapped = source.contains("_standard(c");
        if marked {
            assert!(
                !wrapped,
                "{name} is wrapped though it handles validity itself"
            );
            checked += 1;
        } else {
            assert!(
                wrapped,
                "{name} is not wrapped though it does not say it handles validity"
            );
        }
    }
    assert!(
        checked >= 60,
        "only {checked} marked built-ins were checked"
    );
}

/// `text` without the call or the constant that says it handles validity itself.
#[cfg(feature = "controls")]
fn without_marker(text: String) -> String {
    text.replace("handles_validity();", "")
        .lines()
        .filter(|l| !l.contains("const HANDLES_VALIDITY"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The source `showing(shape, text)` assembles to, kept whole.
fn pictured_source(shape: Shape, text: String) -> String {
    let stain =
        Stain::new(showing(shape, Occupant::Custom(text))).unwrap_or_else(|e| panic!("{e}"));
    assemble::assemble_kept(&stain, Tier::FULL, View::Presentation)
        .unwrap_or_else(|e| panic!("{e}"))
        .source
}

#[test]
fn built_ins_that_handle_validity_are_not_wrapped() {
    check_marked_builtins_are_untouched(|text| text);
}

negative_control!(
    built_ins_that_handle_validity_are_not_wrapped,
    "the built-ins read without their marker, as a wrapper that ignored it would read them",
    expected = "is wrapped though it handles validity itself",
    check_marked_builtins_are_untouched(without_marker)
);
