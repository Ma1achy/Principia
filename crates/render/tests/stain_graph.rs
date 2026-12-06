//! The stain graph to the fragment shader (TASK-M7-12; render_gui_spec Part II §2, §4, §5, §7, §13;
//! colour_composition §4.1, §4.2), each stain written as a node list (render never depends on engine,
//! systems_architecture §7.1) and drawn through the assembled `shade()` on the GPU:
//! - REQ-RENDER-071: graphs with each of colour and brightness absent and with 0, 1 and 3 posts assemble to a
//!   fragment whose `shade()` follows the wiring, statement by statement, and draws what the wiring gives
//!   (`stain_codegen_wiring_*`);
//! - REQ-GUI-027: deleting the colour node of a two-slot graph leaves the combiner's in-port dangling, which renders as
//!   None, the greyscale of the brightness; so do a deleted source and a deleted mid-chain post render by identity
//!   (`stain_delete_mid_node_*`);
//! - REQ-GUI-024: picking a vector field sets the source's subtype to vector; one source wired to a colour and a
//!   brightness node renders both; the margin node has two field in-ports, both reaching its colour, blanks a pixel
//!   that is not a system and draws a failed or non-finite sample `#141418` (`stain_fanout_*`; R-813; R-467, R-470,
//!   R-511). The margin's colour map is R-962's, the grey ramp of `top1 − top2` clamped to [0, 1], held over its
//!   whole range by one test (`stain_fanout_margin_map_is_the_grey_ramp`; REQ-GUI-436);
//! - REQ-COL-025: a 9th post in the chain is refused, the chain composes in declaration order, and reordering two
//!   posts or inserting one changes the output accordingly (`post_chain_order_*`);
//! - REQ-RENDER-072, REQ-RENDER-081: a node list that is no graph renders the defined fallback, never an error, and
//!   the fallback's proposed colour is distinguishable from the both-None mid-grey, the invalid hatch and `#141418`
//!   by its OKLab distance to each (`stain_fallback_*`; R-814). The engine's edit-sequence property is
//!   `crates/engine/tests/stain_always_renderable.rs`.
//!
//! The draws read no buffer: the test's entry fills the context's sample itself, `n = (0.25, 0.5, 0.75)`,
//! `ftle = 0.5` and `diffusion = 0.125`, values exact in binary, as are the posts' constants, so every draw but one
//! through OKLab is compared bit for bit with its mirror here. Every check takes its subject as an argument, and its
//! negative control runs it on a wrong one (R-176).

use ledger::gen::prelude;
use render::assemble::{
    self, AssembleError, Fragment, Kind, Node, Occupant, PortType, Rendered, Stain, Subtype, Tier,
    View,
};
use render::codegen::fallback;
use render::colour::combine::MID_GREY_L;
use render::colour::space;
use render::pipeline_cache::{block_layout, encode};
use render::present;
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

// ── The draw ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The sample the entry fills: `n`, `ftle` and `diffusion`.
const N: [f32; 3] = [0.25, 0.5, 0.75];
const FTLE: f32 = 0.5;
const DIFFUSION: f32 = 0.125;

/// The entry appended to an assembled stain: `shade()`'s colour at the pixel, its bits, for the sample above, then
/// `sample`'s statements, which set what a draw's sample holds beyond it (its `state`, its validity lane, a field).
fn entry(sample: &str) -> String {
    format!(
        r"
@fragment
fn t_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{
    var ctx: Ctx;
    ctx.frag_xy = pos.xy;
    ctx.sample.n = vec3<f32>(0.25, 0.5, 0.75);
    ctx.sample.ftle = 0.5;
    ctx.sample.diffusion = 0.125;
    {sample}
    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);
}}
"
    )
}

/// `fragment` drawn: `shade()`'s linear RGB at one pixel, each node's uniforms at their defaults.
fn draw(gpu: &GpuHarness, fragment: &Fragment) -> [f32; 3] {
    draw_sample(gpu, fragment, "", [0.0; 3])
}

/// [`draw`] for a sample `sample`'s statements alter ([`entry`]), the canvas background `background`.
fn draw_sample(
    gpu: &GpuHarness,
    fragment: &Fragment,
    sample: &str,
    background: [f32; 3],
) -> [f32; 3] {
    let source = fragment.source.clone() + &entry(sample);
    let mut kinds = vec![BindingKind::Uniform];
    kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
    let kernel = gpu
        .fragment(&source, "t_shade", &[&kinds], 1, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    let blocks: Vec<Vec<u32>> = fragment
        .uniforms
        .iter()
        .map(|block| {
            let (offsets, size) = block_layout(&block.uniforms);
            let mut bytes = vec![0u8; size as usize];
            for (u, &at) in block.uniforms.iter().zip(&offsets) {
                let value = encode(u.ty, &u.default);
                bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
            }
            bytes
                .chunks(4)
                .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                .collect()
        })
        .collect();
    let prelude_words = prelude::uniform_words_with(0, background);
    let mut group: Vec<&[u32]> = vec![&prelude_words];
    group.extend(blocks.iter().map(|w| &w[..]));
    let px = kernel.draw(&[&group]).unwrap_or_else(|e| panic!("{e}"));
    [px[0][0], px[0][1], px[0][2]].map(f32::from_bits)
}

fn stain(nodes: &[Node]) -> Stain {
    Stain::new(nodes.to_vec()).unwrap_or_else(|e| panic!("{e}"))
}

fn assembled(nodes: &[Node]) -> Fragment {
    assemble::assemble(&stain(nodes), Tier::FULL).unwrap_or_else(|e| panic!("{e}"))
}

/// The statements of `shade()`'s body in `source`, each trimmed and without its comment, down to its `return`.
fn shade_body(source: &str) -> Vec<String> {
    let start = "fn shade(ctx: Ctx) -> vec3<f32> {\n";
    let at = source.find(start).expect("shade()") + start.len();
    let body = &source[at..];
    let end = body.find("\n}\n").expect("shade()'s end");
    body[..end]
        .lines()
        .map(|l| l.split("//").next().unwrap_or_default().trim().to_owned())
        .collect()
}

/// The bound on a colour drawn through OKLab against its mirror, per OKLab axis: a few f32 ε of the GPU's evaluation,
/// as `tests/combiner.rs` bounds the same maps.
const TOL_LAB: f64 = 1e-6;

fn wide(x: [f32; 3]) -> [f64; 3] {
    x.map(f64::from)
}

/// Whether the linear colour `got` is OKLab `want` within [`TOL_LAB`] on each axis.
fn is_oklab(got: [f32; 3], want: [f64; 3]) -> bool {
    let lab = space::linear_to_oklab(wide(got));
    (0..3).all(|k| (lab[k] - want[k]).abs() <= TOL_LAB)
}

// ── The occupants ────────────────────────────────────────────────────────────────────────────────────────────────

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

fn custom(text: &str) -> Occupant {
    Occupant::Custom(text.to_owned())
}

fn builtin(id: &str) -> Occupant {
    Occupant::Named(id.to_owned())
}

fn field(name: &str) -> Occupant {
    Occupant::Field(name.to_owned())
}

/// A colour of its field's three lanes, and a brightness of its field's first.
const COLOUR: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return ctx.inputs[0].xyz; }";
const BRIGHTNESS: &str =
    "fn brightness(ctx: Ctx) -> f32 { handles_validity(); return ctx.inputs[0].x; }";

/// Three posts no two of which commute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Post {
    Halve,
    Lift,
    Rotate,
}

impl Post {
    fn occupant(self) -> Occupant {
        custom(match self {
            Post::Halve => "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.5; }",
            Post::Lift => {
                "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb + vec3<f32>(0.125); }"
            }
            Post::Rotate => "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb.yzx; }",
        })
    }

    /// The post's mirror, in f32.
    fn apply(self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        match self {
            Post::Halve => [r * 0.5, g * 0.5, b * 0.5],
            Post::Lift => [r + 0.125, g + 0.125, b + 0.125],
            Post::Rotate => [g, b, r],
        }
    }
}

/// `posts` applied to `rgb` in order.
fn chained(rgb: [f32; 3], posts: &[Post]) -> [f32; 3] {
    posts.iter().fold(rgb, |c, p| p.apply(c))
}

/// The flat mid-grey, both slots None (colour_composition §4.1), linear, in f32.
fn mid_grey() -> [f32; 3] {
    present::ramp_grey(MID_GREY_L).map(|c| c as f32)
}

// ── REQ-RENDER-071: shade() follows the wiring ───────────────────────────────────────────────────────────────────

/// One wiring: whether a colour and a brightness feed the combiner, and the post chain.
#[derive(Clone, Debug)]
struct Wiring {
    colour: bool,
    brightness: bool,
    posts: Vec<Post>,
}

/// The wiring as a node list: one source of `n`, the colour and the brightness it feeds where the wiring has them, the
/// Multiply combiner, the posts each fed by the node before it, and `OUT`. With `posts` in place of the wiring's.
fn wiring_nodes(w: &Wiring, posts: &[Post]) -> Vec<Node> {
    let mut g = vec![node(Kind::Source, field("n"), &[])];
    let slot = |g: &mut Vec<Node>, live: bool, kind: Kind, text: &str| {
        live.then(|| {
            g.push(node(kind, custom(text), &[Some(0)]));
            g.len() - 1
        })
    };
    let c = slot(&mut g, w.colour, Kind::Colour, COLOUR);
    let b = slot(&mut g, w.brightness, Kind::Brightness, BRIGHTNESS);
    g.push(node(Kind::Combiner, builtin("multiply"), &[c, b]));
    for p in posts {
        let before = g.len() - 1;
        g.push(node(Kind::Post, p.occupant(), &[Some(before)]));
    }
    let before = g.len() - 1;
    g.push(node(Kind::Out, Occupant::None, &[Some(before)]));
    g
}

/// The statements `shade()` holds for the wiring, in the canonical numbering: the source where a live node reads it,
/// the colour, the brightness, the combiner by the truth table's row, each post in chain order, and `OUT`'s return.
fn wiring_statements(w: &Wiring) -> Vec<String> {
    /// Node `next`'s context, with its one field input wired to the source where `wired`; the node's number.
    fn context(out: &mut Vec<String>, next: &mut usize, wired: bool) -> usize {
        let i = *next;
        *next += 1;
        out.push(format!("var c{i} = ctx;"));
        if wired {
            out.push(format!("c{i}.inputs[0] = f0;"));
        }
        i
    }
    let mut out = Vec::new();
    let mut next = 0;
    if w.colour || w.brightness {
        out.push("let f0 = n0_source(ctx);".to_owned());
        next = 1;
    }
    if w.colour {
        let i = context(&mut out, &mut next, true);
        out.push(format!("let rgb = n{i}_colour(c{i});"));
    }
    if w.brightness {
        let i = context(&mut out, &mut next, true);
        out.push(format!("let b = n{i}_brightness(c{i});"));
    }
    let combiner = next;
    next += 1;
    out.push(match (w.colour, w.brightness) {
        (true, true) => format!("var out = n{combiner}_combine(rgb, b);"),
        (true, false) => "var out = rgb;".to_owned(),
        (false, true) => format!("var out = n{combiner}_combine(vec3<f32>(1.0), b);"),
        (false, false) => "var out = ramp_grey(0.6);".to_owned(),
    });
    for _ in &w.posts {
        let i = context(&mut out, &mut next, false);
        out.push(format!("out = n{i}_post(c{i}, out);"));
    }
    out.push("return out;".to_owned());
    out
}

/// What the wiring draws: the truth table's row under Multiply, on the entry's sample, then the posts in order.
fn wiring_colour(w: &Wiring) -> [f32; 3] {
    let combined = match (w.colour, w.brightness) {
        (true, true) => N.map(|c| c * N[0]),
        (true, false) => N,
        (false, true) => [N[0]; 3],
        (false, false) => mid_grey(),
    };
    chained(combined, &w.posts)
}

/// Each of colour and brightness present and absent, with 0, 1 and 3 posts, built by `nodes`: the assembled `shade()`
/// holds the wiring's statements and no other, and draws the wiring's colour, bit for bit, or within an f32 ε or two
/// of it where the combiner's output is the mid-grey, a constant the shader compiler may fold in another order.
fn check_wiring(nodes: fn(&Wiring) -> Vec<Node>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let chains: [&[Post]; 3] = [&[], &[Post::Lift], &[Post::Halve, Post::Lift, Post::Rotate]];
    for (colour, brightness) in [(true, true), (true, false), (false, true), (false, false)] {
        for posts in chains {
            let w = Wiring {
                colour,
                brightness,
                posts: posts.to_vec(),
            };
            let fragment = assembled(&nodes(&w));
            assert_eq!(
                shade_body(&fragment.source),
                wiring_statements(&w),
                "{w:?}: shade() does not follow the wiring"
            );
            let (got, want) = (draw(&gpu, &fragment), wiring_colour(&w));
            let near = (0..3).all(|k| (got[k] - want[k]).abs() <= 4.0 * f32::EPSILON);
            assert!(
                if colour || brightness {
                    got.map(f32::to_bits) == want.map(f32::to_bits)
                } else {
                    near
                },
                "{w:?}: shade() draws {got:?}; the wiring gives {want:?}"
            );
        }
    }
}

#[test]
fn stain_codegen_wiring_shade_follows_the_graph() {
    check_wiring(|w| wiring_nodes(w, &w.posts));
}

negative_control!(
    stain_codegen_wiring_shade_follows_the_graph,
    "a graph whose chain lacks its last post is not the wiring's",
    expected = "shade() does not follow the wiring",
    check_wiring(|w| wiring_nodes(w, &w.posts[..w.posts.len().saturating_sub(1)]))
);

/// The wiring's draw alone, on `wiring_colour`'s mirror given as `colour_of`: a control's hook for the draw.
fn check_wiring_draw(colour_of: fn(&Wiring) -> [f32; 3]) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let w = Wiring {
        colour: true,
        brightness: true,
        posts: vec![Post::Halve, Post::Lift, Post::Rotate],
    };
    let got = draw(&gpu, &assembled(&wiring_nodes(&w, &w.posts)));
    assert_eq!(
        got.map(f32::to_bits),
        colour_of(&w).map(f32::to_bits),
        "{w:?}: shade() draws {got:?}, not the mirror's colour"
    );
}

#[test]
fn stain_codegen_wiring_draws_the_chain_in_order() {
    check_wiring_draw(wiring_colour);
}

negative_control!(
    stain_codegen_wiring_draws_the_chain_in_order,
    "the chain applied in reverse is another colour",
    expected = "not the mirror's colour",
    check_wiring_draw(|w| {
        let mut reversed = w.clone();
        reversed.posts.reverse();
        wiring_colour(&reversed)
    })
);

// ── REQ-GUI-027: a deleted mid-graph node's consumers read None ──────────────────────────────────────────────────

/// A two-slot graph: a source of `n` (0) into a colour (1) and a brightness (2), Replace-L (3), `OUT` (4).
fn two_slot() -> Vec<Node> {
    vec![
        node(Kind::Source, field("n"), &[]),
        node(Kind::Colour, custom(COLOUR), &[Some(0)]),
        node(Kind::Brightness, custom(BRIGHTNESS), &[Some(0)]),
        node(Kind::Combiner, builtin("replace_l"), &[Some(1), Some(2)]),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ]
}

/// `nodes` with node `i` deleted (render_gui_spec §7, "Delete node"): the node and its wires go, so each in-port it
/// fed dangles, and the later nodes move up one place.
fn deleted(nodes: &[Node], i: usize) -> Vec<Node> {
    let mut out = nodes.to_vec();
    out.remove(i);
    for n in &mut out {
        for input in &mut n.inputs {
            *input = match *input {
                Some(j) if j == i => None,
                Some(j) if j > i => Some(j - 1),
                other => other,
            };
        }
    }
    out
}

/// `nodes` with node `i` ghosted (colour_composition §4.1: "node "removal" sets None"): its occupant None, its wires
/// kept.
fn ghosted(nodes: &[Node], i: usize) -> Vec<Node> {
    let mut out = nodes.to_vec();
    out[i].occupant = Occupant::None;
    out
}

/// The colour node of the two-slot graph removed by `remove`: the graph still assembles, to the very source of the
/// graph that never had a colour, and draws the greyscale of the brightness, `OKLab(L = B, 0, 0)` with `B = n.x`.
fn check_delete_colour(remove: fn(&[Node], usize) -> Vec<Node>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let before = draw(&gpu, &assembled(&two_slot()));
    assert!(
        !is_oklab(before, [f64::from(N[0]), 0.0, 0.0]),
        "the two-slot graph is already grey: {before:?}"
    );
    let fragment = assembled(&remove(&two_slot(), 1));
    let got = draw(&gpu, &fragment);
    assert!(
        is_oklab(got, [f64::from(N[0]), 0.0, 0.0]),
        "the colour deleted: shade() draws OKLab {:?}, not the greyscale of the brightness ({}, 0, 0)",
        space::linear_to_oklab(wide(got)),
        N[0]
    );
    let never = vec![
        node(Kind::Source, field("n"), &[]),
        node(Kind::Brightness, custom(BRIGHTNESS), &[Some(0)]),
        node(Kind::Combiner, builtin("replace_l"), &[None, Some(1)]),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ];
    assert_eq!(
        fragment.source,
        assembled(&never).source,
        "the colour deleted is not the graph without a colour"
    );
}

#[test]
fn stain_delete_mid_node_the_colour_gives_the_greyscale_of_the_brightness() {
    check_delete_colour(deleted);
    check_delete_colour(ghosted);
}

negative_control!(
    stain_delete_mid_node_the_colour_gives_the_greyscale_of_the_brightness,
    "deleting the brightness instead keeps the colour as it is, which is no greyscale",
    expected = "not the greyscale of the brightness",
    check_delete_colour(|g, _| deleted(g, 2))
);

/// Other mid-graph deletions, each by `remove`, each still drawn by identity (render_gui_spec §13): the source, so the
/// colour's and the brightness's in-ports dangle and both are None, the flat mid-grey; the brightness, the colour as
/// it is; and the middle post of three, whose successor's colour in-port dangles and reads the combiner, the chain
/// before it empty.
fn check_delete_others(remove: fn(&[Node], usize) -> Vec<Node>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = draw(&gpu, &assembled(&remove(&two_slot(), 0)));
    assert!(
        is_oklab(got, [MID_GREY_L, 0.0, 0.0]),
        "the source deleted: shade() draws OKLab {:?}, not the mid-grey of both None",
        space::linear_to_oklab(wide(got))
    );
    let got = draw(&gpu, &assembled(&remove(&two_slot(), 2)));
    assert_eq!(
        got.map(f32::to_bits),
        N.map(f32::to_bits),
        "the brightness deleted: shade() draws {got:?}, not the colour as it is"
    );
    let w = Wiring {
        colour: true,
        brightness: false,
        posts: vec![Post::Halve, Post::Lift, Post::Rotate],
    };
    // The source 0, the colour 1, the combiner 2, the posts 3, 4 and 5.
    let got = draw(&gpu, &assembled(&remove(&wiring_nodes(&w, &w.posts), 4)));
    assert_eq!(
        got.map(f32::to_bits),
        Post::Rotate.apply(N).map(f32::to_bits),
        "the middle post deleted: shade() draws {got:?}, not the last post on the combiner's colour"
    );
}

#[test]
fn stain_delete_mid_node_every_deletion_renders_by_identity() {
    check_delete_others(deleted);
}

negative_control!(
    stain_delete_mid_node_every_deletion_renders_by_identity,
    "a deletion that removes nothing leaves the graph drawing as it did",
    expected = "the source deleted",
    check_delete_others(|g, _| g.to_vec())
);

// ── REQ-GUI-024: sources, fan-out and multi-source ───────────────────────────────────────────────────────────────

/// Picking a field sets the source's out-port subtype (render_gui_spec §5), `cases` each a field and its subtype; and
/// a source of the vector field carries its three lanes, which a colour reads and draws.
fn check_subtypes(cases: &[(&str, Subtype)]) {
    let fields = assemble::source_fields().expect("the fields");
    for &(name, want) in cases {
        assert!(
            fields.iter().any(|f| f == name),
            "`{name}` is no field a source picks"
        );
        assert_eq!(
            assemble::field_subtype(name),
            Ok(want),
            "picking `{name}` does not set the subtype {want:?}"
        );
    }
    let gpu = GpuHarness::new().expect("a GPU device");
    let w = Wiring {
        colour: true,
        brightness: false,
        posts: Vec::new(),
    };
    let got = draw(&gpu, &assembled(&wiring_nodes(&w, &[])));
    assert_eq!(
        got.map(f32::to_bits),
        N.map(f32::to_bits),
        "a source of the vector field `n` does not carry its three lanes"
    );
}

#[test]
fn stain_fanout_picking_a_vector_field_sets_subtype_vector() {
    check_subtypes(&[
        ("n", Subtype::Vector),
        ("ftle", Subtype::Scalar),
        ("state", Subtype::Categorical),
    ]);
}

negative_control!(
    stain_fanout_picking_a_vector_field_sets_subtype_vector,
    "the vector field read as a scalar is not its subtype",
    expected = "picking `n` does not set the subtype",
    check_subtypes(&[("n", Subtype::Scalar)])
);

/// One source wired to a colour and a brightness node, `nodes`: the canonical form holds the one source, feeding
/// both; `shade()` calls it once; and the draw is the colour times the brightness, both read from that source.
fn check_fanout(nodes: Vec<Node>) {
    let canonical = stain(&nodes).canonical();
    let form = canonical.stain().nodes();
    let sources: Vec<usize> = (0..form.len())
        .filter(|&i| form[i].kind == Kind::Source)
        .collect();
    assert_eq!(sources.len(), 1, "one source: {form:?}");
    for kind in [Kind::Colour, Kind::Brightness] {
        let fed = form
            .iter()
            .find(|n| n.kind == kind)
            .map(|n| n.inputs.clone());
        assert_eq!(
            fed,
            Some(vec![Some(sources[0])]),
            "the one source does not feed the {}",
            kind.name()
        );
    }
    let fragment = assemble::assemble(&stain(&nodes), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let calls = shade_body(&fragment.source)
        .iter()
        .filter(|l| l.contains("_source(ctx)"))
        .count();
    assert_eq!(calls, 1, "shade() reads the one source once");
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = draw(&gpu, &fragment);
    assert_eq!(
        got.map(f32::to_bits),
        N.map(|c| c * N[0]).map(f32::to_bits),
        "one source into a colour and a brightness: shade() draws {got:?}, which does not render both"
    );
}

/// The fan-out: `two_slot`'s wiring under Multiply.
fn fanned() -> Vec<Node> {
    let mut g = two_slot();
    g[3].occupant = builtin("multiply");
    g
}

#[test]
fn stain_fanout_one_source_feeds_a_colour_and_a_brightness() {
    check_fanout(fanned());
}

negative_control!(
    stain_fanout_one_source_feeds_a_colour_and_a_brightness,
    "a source wired to the colour alone leaves the brightness dangling",
    expected = "the one source does not feed the brightness",
    check_fanout({
        let mut g = fanned();
        g[2].inputs = vec![None];
        g
    })
);

/// A margin graph: sources of `ftle` (0) and `diffusion` (1) into `occupant`'s in-ports `top1` and `top2`, a colour
/// (2), the pass-through combiner (3) and `OUT` (4).
fn margin_graph(occupant: &Occupant, top1: Option<usize>, top2: Option<usize>) -> Vec<Node> {
    vec![
        node(Kind::Source, field("ftle"), &[]),
        node(Kind::Source, field("diffusion"), &[]),
        node(Kind::Colour, occupant.clone(), &[top1, top2]),
        node(Kind::Combiner, builtin("pass_through"), &[Some(2), None]),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ]
}

/// The margin node `occupant`, a colour (R-813), in what the corpus settles: it declares two field inputs, `top1` and
/// `top2`, so its node has two `field` in-ports and no third; each takes its own wire; both inputs reach the colour,
/// which the margin `top1 − top2` = 0.375 draws apart from the margin 0 of one source wired to both ports, whichever
/// of the two ports the second wire replaces; with one in-port dangling the node is None (render_gui_spec §13). A
/// source keeps no input. Which map draws the margin is not pinned here: R-962 rules it, and [`check_margin_map`]
/// holds it.
fn check_margin(occupant: &Occupant) {
    let d = assemble::declaration(Kind::Colour, occupant).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        assemble::in_ports(Kind::Colour, &d),
        [PortType::Field, PortType::Field],
        "a margin node has two field in-ports"
    );
    let names: Vec<&str> = d.inputs.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["top1", "top2"]);
    let mut three = margin_graph(occupant, Some(0), Some(1));
    three[2].inputs.push(Some(1));
    assert!(
        matches!(Stain::new(three), Err(AssembleError::Wire(_))),
        "a third wire attached to a node of two in-ports"
    );
    let sourced = "// @input a\nfn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }";
    assert!(
        matches!(
            assemble::declaration(Kind::Source, &custom(sourced)),
            Err(AssembleError::Occupant(_))
        ),
        "a source took an input"
    );

    let gpu = GpuHarness::new().expect("a GPU device");
    let wired = |top1: usize, top2: usize| {
        draw(
            &gpu,
            &assembled(&margin_graph(occupant, Some(top1), Some(top2))),
        )
    };
    let margin = wired(0, 1);
    assert_ne!(
        margin,
        wired(0, 0),
        "`top2` rewired from `diffusion` to `ftle` leaves the draw as it was: `top2` does not reach the colour"
    );
    assert_ne!(
        margin,
        wired(1, 1),
        "`top1` rewired from `ftle` to `diffusion` leaves the draw as it was: `top1` does not reach the colour"
    );
    assert_eq!(
        wired(0, 0),
        wired(1, 1),
        "one source wired to both ports is the margin 0, whichever source it is"
    );
    let dangling = stain(&margin_graph(occupant, Some(0), None));
    assert!(
        dangling
            .canonical()
            .stain()
            .nodes()
            .iter()
            .all(|n| n.kind != Kind::Colour),
        "a margin with one in-port dangling is None"
    );
}

#[test]
fn stain_fanout_a_margin_node_has_two_field_ins() {
    check_margin(&builtin("margin"));
}

negative_control!(
    stain_fanout_a_margin_node_has_two_field_ins,
    "a colour declaring one input is no margin node",
    expected = "a margin node has two field in-ports",
    check_margin(&custom(COLOUR))
);

/// The built-in margin `occupant` on its map, R-962's (colour_composition §1.2, "Default ramps by field role";
/// REQ-GUI-436): the greyscale ramp of the margin `top1 − top2` clamped to [0, 1], OKLab `L` equal to the
/// margin, white where `top1` is far above `top2`. The margin 0.375 draws OKLab (0.375, 0, 0); the wires swapped,
/// −0.375, the ramp's black; a margin above 1, 1.875, its white; and the margins 0 (one source in both ports) and 1
/// exactly draw OKLab (0, 0, 0) and (1, 0, 0).
fn check_margin_map(occupant: &Occupant) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let margin = f64::from(FTLE - DIFFUSION);
    let got = draw(&gpu, &assembled(&margin_graph(occupant, Some(0), Some(1))));
    assert!(
        is_oklab(got, [margin, 0.0, 0.0]),
        "the margin draws OKLab {:?}, not R-962's map, top1 − top2 = {margin} on the grey ramp",
        space::linear_to_oklab(wide(got))
    );
    let got = draw(&gpu, &assembled(&margin_graph(occupant, Some(1), Some(0))));
    assert_eq!(
        got, [0.0; 3],
        "the wires swapped, top1 − top2 is below 0: R-962's map draws black"
    );
    let two = assembled(&margin_graph(occupant, Some(0), Some(1)));
    let got = draw_sample(&gpu, &two, MARGIN_ABOVE_1, [0.0; 3]);
    assert!(
        is_oklab(got, [1.0, 0.0, 0.0]),
        "a margin above 1, top1 − top2 = 1.875, draws OKLab {:?}, not R-962's white",
        space::linear_to_oklab(wide(got))
    );
    let got = draw(&gpu, &assembled(&margin_graph(occupant, Some(0), Some(0))));
    assert!(
        is_oklab(got, [0.0, 0.0, 0.0]),
        "the margin 0 exactly draws OKLab {:?}, not R-962's (0, 0, 0)",
        space::linear_to_oklab(wide(got))
    );
    let got = draw_sample(&gpu, &two, MARGIN_1, [0.0; 3]);
    assert!(
        is_oklab(got, [1.0, 0.0, 0.0]),
        "the margin 1 exactly draws OKLab {:?}, not R-962's (1, 0, 0)",
        space::linear_to_oklab(wide(got))
    );
}

/// The entry's statements that make `top1 − top2` 1 exactly (`ftle` 1.125, `diffusion` 0.125), and above 1, 1.875
/// (`ftle` 2), each exact in binary ([`entry`]).
const MARGIN_1: &str = "ctx.sample.ftle = 1.125;";
const MARGIN_ABOVE_1: &str = "ctx.sample.ftle = 2.0;";

#[test]
fn stain_fanout_margin_map_is_the_grey_ramp() {
    check_margin_map(&builtin("margin"));
}

negative_control!(
    stain_fanout_margin_map_is_the_grey_ramp,
    "a margin drawn on the hue wheel, a hue that turns with the margin, is not on R-962's grey ramp",
    expected = "not R-962's map",
    check_margin_map(&custom(
        "// @input top1\n// @input top2\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return hue_wheel(ctx.inputs[0].x - \
         ctx.inputs[1].x); }"
    ))
);

#[cfg(feature = "controls")]
mod margin_map_diverging {
    use super::*;

    negative_control!(
        stain_fanout_margin_map_is_the_grey_ramp,
        "a margin drawn on a diverging map through a neutral grey, OKLab (0.5, 0, 0) at the margin 0, is not on \
         R-962's grey ramp",
        expected = "not R-962's map",
        check_margin_map(&custom(
            "// @input top1\n// @input top2\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); let m = clamp(ctx.inputs[0].x - \
             ctx.inputs[1].x, -1.0, 1.0); return oklab_to_linear(vec3<f32>(0.5, 0.0, 0.0) + m * vec3<f32>(0.0, \
             0.1, -0.1)); }"
        ))
    );
}

#[cfg(feature = "controls")]
mod margin_map_unclamped {
    use super::*;

    negative_control!(
        stain_fanout_margin_map_is_the_grey_ramp,
        "a margin drawn on the grey ramp not clamped at 1 draws a margin above 1 past white",
        expected = "a margin above 1, top1 − top2 = 1.875, draws OKLab",
        check_margin_map(&custom(
            "// @input top1\n// @input top2\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return oklab_to_linear(vec3<f32>(\
             max(ctx.inputs[0].x - ctx.inputs[1].x, 0.0), 0.0, 0.0)); }"
        ))
    );
}

/// A sample the margin does not draw on its map, as the entry's statements that make it one ([`entry`]).
const FORBIDDEN: &str = "ctx.validity.forbidden = true;";
const DECODE_FAILED: &str = "ctx.sample.state = STATE_DECODE_FAILED;";
const SIM_FAILED: &str = "ctx.sample.state = STATE_SIM_FAILED;";
const RESERVED_6: &str = "ctx.sample.state = 6u;";
const RESERVED_7: &str = "ctx.sample.state = 7u;";
const TOP1_INF: &str = "ctx.sample.ftle = bitcast<f32>(0x7f800000u);";
/// Two finite inputs whose difference is not: `f32::MAX − (−f32::MAX)`.
const OVERFLOW: &str =
    "ctx.sample.ftle = bitcast<f32>(0x7f7fffffu); ctx.sample.diffusion = bitcast<f32>(0xff7fffffu);";
const TOP2_NAN: &str = "ctx.sample.diffusion = bitcast<f32>(0x7fc00000u);";

/// The margin's two wirings its guards are drawn over: two sources, the margin 0.375, and one source fanned into both
/// ports, the margin 0, which an unguarded map draws at its zero.
fn margin_wirings(occupant: &Occupant) -> [(&'static str, Fragment); 2] {
    [
        (
            "two sources",
            assembled(&margin_graph(occupant, Some(0), Some(1))),
        ),
        (
            "one source in both ports",
            assembled(&margin_graph(occupant, Some(0), Some(0))),
        ),
    ]
}

/// The margin `occupant` over a pixel that is not a system (render contract "Presentation layer"; render_gui_spec §G1,
/// §13; R-467, R-470, R-511): a sample the chart classifies as forbidden and a `decode_failed` sample draw the canvas
/// background, the caller's, its bits, never a place on the map, whatever the two inputs hold; and a sample that is
/// neither draws something else.
fn check_margin_blank(occupant: &Occupant) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let background = present::canvas_background();
    for (wiring, fragment) in margin_wirings(occupant) {
        for (what, sample) in [
            ("a forbidden sample", FORBIDDEN),
            ("a decode_failed sample", DECODE_FAILED),
            (
                "a forbidden sample whose state is sim_failed",
                "ctx.validity.forbidden = true; ctx.sample.state = STATE_SIM_FAILED;",
            ),
        ] {
            let got = draw_sample(&gpu, &fragment, sample, background);
            assert_eq!(
                got.map(f32::to_bits),
                background.map(f32::to_bits),
                "{what}, {wiring}: the margin draws {got:?}, not the canvas background {background:?}"
            );
        }
        let got = draw_sample(&gpu, &fragment, "", background);
        assert_ne!(
            got, background,
            "a valid sample, {wiring}: the margin draws the canvas background"
        );
    }
}

#[test]
fn stain_fanout_margin_blanks_a_pixel_that_is_not_a_system() {
    check_margin_blank(&builtin("margin"));
}

negative_control!(
    stain_fanout_margin_blanks_a_pixel_that_is_not_a_system,
    "a margin with no guard, as it was first built, draws a forbidden sample on its map",
    expected = "a forbidden sample, two sources: the margin draws",
    check_margin_blank(&custom(
        "// @input top1
// @input top2
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return ramp_grey(ctx.inputs[0].x - ctx.inputs[1].x); }"
    ))
);

/// The margin `occupant` over a sample with no value (render contract "Presentation layer"; R-467, R-511): a
/// `sim_failed` sample and a reserved `state` code (6, 7), whatever the inputs hold, and a margin that is not finite
/// (an input `+∞` or NaN) draw the presentation views' `#141418`, its bits, never the hatch and never a place on the
/// map; `running`, the code under `sim_failed`, is a sample like any other and draws what a valid sample does.
fn check_margin_invalid(occupant: &Occupant) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let background = present::canvas_background();
    let invalid = present::present_invalid().map(|c| c as f32);
    for (wiring, fragment) in margin_wirings(occupant) {
        for (what, sample) in [
            ("a sim_failed sample", SIM_FAILED),
            ("a reserved state code, 6", RESERVED_6),
            ("a reserved state code, 7", RESERVED_7),
            ("a top1 of +∞", TOP1_INF),
            ("a top2 of NaN", TOP2_NAN),
            ("a difference that overflows", OVERFLOW),
        ] {
            // One source in both ports reads `ftle` alone, so `diffusion` does not reach it. Its `top1` of +∞ is
            // ∞ − ∞, which a backend's fast-math may fold to 0: the margin tests its inputs' bits too, so it draws
            // #141418 on every backend.
            if wiring == "one source in both ports" && [TOP2_NAN, OVERFLOW].contains(&sample) {
                continue;
            }
            let got = draw_sample(&gpu, &fragment, sample, background);
            assert_eq!(
                got.map(f32::to_bits),
                invalid.map(f32::to_bits),
                "{what}, {wiring}: the margin draws {got:?}, not #141418, {invalid:?}"
            );
        }
        let valid = draw_sample(&gpu, &fragment, "", background);
        let running = draw_sample(
            &gpu,
            &fragment,
            "ctx.sample.state = STATE_RUNNING;",
            background,
        );
        assert_eq!(
            running, valid,
            "a running sample, {wiring}: not drawn as a valid sample is"
        );
    }
}

#[test]
fn stain_fanout_margin_draws_a_failed_sample_invalid() {
    check_margin_invalid(&builtin("margin"));
}

negative_control!(
    stain_fanout_margin_draws_a_failed_sample_invalid,
    "a margin that blanks a pixel that is not a system and tests no more draws a sim_failed sample on its map",
    expected = "a sim_failed sample, two sources: the margin draws",
    check_margin_invalid(&custom(
        "// @input top1
// @input top2
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) { return canvas_background(); }
    return ramp_grey(ctx.inputs[0].x - ctx.inputs[1].x);
}"
    ))
);

// ── REQ-COL-025: the post chain ──────────────────────────────────────────────────────────────────────────────────

/// A colour of `n` through the pass-through combiner and the chain `posts`, each post `occupant_of` it.
fn chain_nodes(posts: &[Post], occupant_of: fn(usize, Post) -> Occupant) -> Vec<Node> {
    let mut g = vec![
        node(Kind::Source, field("n"), &[]),
        node(Kind::Colour, custom(COLOUR), &[Some(0)]),
        node(Kind::Combiner, builtin("pass_through"), &[Some(1), None]),
    ];
    for (k, &p) in posts.iter().enumerate() {
        let before = g.len() - 1;
        g.push(node(Kind::Post, occupant_of(k, p), &[Some(before)]));
    }
    let before = g.len() - 1;
    g.push(node(Kind::Out, Occupant::None, &[Some(before)]));
    g
}

/// Chains of 0 to 9 posts, the post at each place `occupant_of` it: up to the bound, 8 (colour_composition §4.2), the
/// chain is a stain, and the 8-post chain draws its posts in declaration order; a 9th post is refused as the chain's
/// bound.
fn check_bound(occupant_of: fn(usize, Post) -> Occupant) {
    assert_eq!(assemble::MAX_POSTS, 8);
    let posts: Vec<Post> = [Post::Halve, Post::Lift, Post::Rotate]
        .into_iter()
        .cycle()
        .take(9)
        .collect();
    for len in 0..=8 {
        let made = Stain::new(chain_nodes(&posts[..len], occupant_of));
        assert!(made.is_ok(), "a chain of {len} posts is refused: {made:?}");
    }
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = draw(&gpu, &assembled(&chain_nodes(&posts[..8], occupant_of)));
    assert_eq!(
        got.map(f32::to_bits),
        chained(N, &posts[..8]).map(f32::to_bits),
        "the 8-post chain draws {got:?}, not its posts in declaration order"
    );
    let ninth = Stain::new(chain_nodes(&posts, occupant_of));
    assert!(
        matches!(ninth, Err(AssembleError::PostChain(_))),
        "a 9th post was not refused as the chain's bound: {ninth:?}"
    );
}

#[test]
fn post_chain_order_a_ninth_post_is_refused() {
    check_bound(|_, p| p.occupant());
}

negative_control!(
    post_chain_order_a_ninth_post_is_refused,
    "a 9th post that is None is no post of the live chain, and is taken",
    expected = "a 9th post was not refused",
    check_bound(|k, p| if k == 8 { Occupant::None } else { p.occupant() })
);

/// The chain's posts in `shade()`'s body, by the order of their calls: each call's node, in canonical numbering.
fn post_calls(fragment: &Fragment) -> Vec<String> {
    shade_body(&fragment.source)
        .into_iter()
        .filter(|l| l.contains("_post("))
        .collect()
}

/// Two posts, then the two reordered, then a third inserted between them, each chain built by `nodes`: every chain
/// draws its posts in its own order, so the reorder and the insert each change the output to the mirror's.
fn check_order(nodes: fn(&[Post]) -> Vec<Node>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let chains: [&[Post]; 3] = [
        &[Post::Halve, Post::Lift],
        &[Post::Lift, Post::Halve],
        &[Post::Halve, Post::Rotate, Post::Lift],
    ];
    let mut drawn = Vec::new();
    for posts in chains {
        let fragment = assembled(&nodes(posts));
        assert_eq!(
            post_calls(&fragment).len(),
            posts.len(),
            "{posts:?}: shade() does not call each post once"
        );
        let got = draw(&gpu, &fragment);
        assert_eq!(
            got.map(f32::to_bits),
            chained(N, posts).map(f32::to_bits),
            "{posts:?}: the chain draws {got:?}, not its posts in declaration order"
        );
        drawn.push(got);
    }
    assert_ne!(drawn[0], drawn[1], "reordering two posts changed nothing");
    assert_ne!(drawn[0], drawn[2], "inserting a post changed nothing");
}

#[test]
fn post_chain_order_reorder_and_insert_change_the_output() {
    check_order(|posts| chain_nodes(posts, |_, p| p.occupant()));
}

negative_control!(
    post_chain_order_reorder_and_insert_change_the_output,
    "a chain wired in one fixed order whatever its declaration is not the reordered chain",
    expected = "not its posts in declaration order",
    check_order(|posts| {
        let mut sorted = posts.to_vec();
        sorted.sort();
        chain_nodes(&sorted, |_, p| p.occupant())
    })
);

// ── REQ-RENDER-072, REQ-RENDER-081: the fallback ─────────────────────────────────────────────────────────────────

/// Whether a refusal is the one a case expects.
type Refusal = fn(&AssembleError) -> bool;

/// Node lists that are no graph, each with the refusal [`Stain::new`] gives it.
fn invalid_graphs() -> Vec<(&'static str, Vec<Node>, Refusal)> {
    let post = |from: usize| node(Kind::Post, Post::Halve.occupant(), &[Some(from)]);
    let combiner = || node(Kind::Combiner, builtin("multiply"), &[None, None]);
    let out = |from: usize| node(Kind::Out, Occupant::None, &[Some(from)]);
    vec![
        ("no node at all", Vec::new(), |e| {
            matches!(e, AssembleError::Singleton(_))
        }),
        ("no OUT", vec![combiner()], |e| {
            matches!(e, AssembleError::Singleton(_))
        }),
        ("two combiners", vec![combiner(), combiner(), out(1)], |e| {
            matches!(e, AssembleError::Singleton(_))
        }),
        ("no combiner", vec![out(0)], |e| {
            matches!(e, AssembleError::Cycle(_))
        }),
        (
            "a cycle between two posts",
            vec![combiner(), post(2), post(1), out(2)],
            |e| matches!(e, AssembleError::Cycle(_)),
        ),
        (
            "a brightness wired to OUT",
            vec![
                node(Kind::Brightness, Occupant::None, &[None]),
                combiner(),
                out(0),
            ],
            |e| matches!(e, AssembleError::Wire(_)),
        ),
        (
            "a colour wired past the combiner",
            vec![
                node(Kind::Colour, Occupant::None, &[None]),
                combiner(),
                out(0),
            ],
            |e| matches!(e, AssembleError::Backbone(_)),
        ),
        (
            "nine posts",
            chain_nodes(&[Post::Halve; 9], |_, p| p.occupant()),
            |e| matches!(e, AssembleError::PostChain(_)),
        ),
        (
            "the combiner None",
            vec![node(Kind::Combiner, Occupant::None, &[None, None]), out(0)],
            |e| matches!(e, AssembleError::Occupant(_)),
        ),
    ]
}

/// Every node list renders through `render`, never an error (render_gui_spec §13): a list that is no graph gives the
/// fallback's fragment, with its refusal, which draws the fallback's flat colour, bit for bit, in either view, with
/// no node function, no uniform block, no field and no debug arm; a graph gives its own assembly and no refusal.
fn check_fallback(render: fn(Vec<Node>, View) -> Result<Rendered, AssembleError>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let want = fallback::linear();
    for view in [View::Presentation, View::Debug] {
        for (what, nodes, refusal) in invalid_graphs() {
            assert!(Stain::new(nodes.clone()).is_err(), "{what} is a graph");
            let rendered = render(nodes, view)
                .unwrap_or_else(|e| panic!("{what}: an invalid graph did not render: {e}"));
            assert!(
                rendered.invalid.as_ref().is_some_and(refusal),
                "{what}: the refusal is {:?}",
                rendered.invalid
            );
            let f = &rendered.fragment;
            assert!(
                f.uniforms.is_empty() && f.fields.is_empty() && !f.debug_arm,
                "{what}: the fallback binds {:?}, reads {:?}, debug arm {}",
                f.uniforms,
                f.fields,
                f.debug_arm
            );
            let got = draw(&gpu, f);
            assert_eq!(
                got.map(f32::to_bits),
                want.map(f32::to_bits),
                "{what}, {view:?}: drawn {got:?}, not the fallback's colour {want:?}"
            );
        }
        let graph = two_slot();
        let rendered = render(graph.clone(), view).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rendered.invalid, None, "a graph was refused");
        assert_eq!(
            Ok(rendered.fragment),
            assemble::assemble_view(&stain(&graph), Tier::FULL, view),
            "a graph does not render as its own assembly"
        );
    }
}

#[test]
fn stain_fallback_an_invalid_graph_renders_the_fallback() {
    check_fallback(|nodes, view| assemble::assemble_or_fallback(nodes, Tier::FULL, view));
    assert_eq!(
        assemble::fallback(Tier::FULL)
            .map(|f| shade_body(&f.source))
            .unwrap_or_else(|e| panic!("{e}")),
        ["var out = vec3<f32>(0.0, 1.0, 0.0);", "return out;"],
        "the fallback's shade() is its one statement"
    );
    // Each tier's fallback is its own, the first time it is asked for and every time after.
    for _ in 0..2 {
        for tier in Tier::ALL {
            let f = assemble::fallback(tier).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                f.source.starts_with(&prelude::wgsl(tier)),
                "the fallback at {tier:?} is not that tier's"
            );
        }
    }
}

negative_control!(
    stain_fallback_an_invalid_graph_renders_the_fallback,
    "the both-None mid-grey in an invalid graph's place is not the fallback",
    expected = "not the fallback's colour",
    check_fallback(|nodes, view| {
        let rendered = assemble::assemble_or_fallback(nodes, Tier::FULL, view)?;
        if rendered.invalid.is_none() {
            return Ok(rendered);
        }
        let grey = stain(&[
            node(Kind::Combiner, builtin("multiply"), &[None, None]),
            node(Kind::Out, Occupant::None, &[Some(0)]),
        ]);
        Ok(Rendered {
            fragment: assemble::assemble(&grey, Tier::FULL)?,
            invalid: rendered.invalid,
        })
    })
);

/// The least OKLab distance proposed between the fallback and each colour it must be told from (R-71; REQ-RENDER-081:
/// the human confirms the fallback, and with it this floor, at the M7 gate).
const MIN_DISTANCE: f64 = 0.2;

/// The fallback colour `srgb8` against what it must be distinguishable from (render_gui_spec §13; R-467; R-814): the
/// both-None mid-grey `OKLab(0.6, 0, 0)`, the invalid hatch's two colours and the presentation view's `#141418`, each
/// by its Euclidean distance in OKLab, at least [`MIN_DISTANCE`]. Run with `--nocapture` for the distances.
fn check_distances(srgb8: [u8; 3]) {
    let lab = |linear: [f64; 3]| space::linear_to_oklab(linear);
    let colour = lab(present::srgb8(srgb8));
    let hatch = [
        present::debug_invalid([0.5, 0.5]),
        present::debug_invalid([4.5, 0.5]),
    ];
    assert_ne!(hatch[0], hatch[1], "the hatch's two colours");
    let others = [
        ("the both-None mid-grey", [MID_GREY_L, 0.0, 0.0]),
        ("the invalid hatch's first colour", lab(hatch[0])),
        ("the invalid hatch's second colour", lab(hatch[1])),
        (
            "the presentation view's #141418",
            lab(present::present_invalid()),
        ),
    ];
    for (what, other) in others {
        let d = (0..3)
            .map(|k| (colour[k] - other[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        eprintln!("the fallback {srgb8:02X?} to {what}: OKLab distance {d:.4}");
        assert!(
            d >= MIN_DISTANCE,
            "the fallback {srgb8:02X?} is {d:.4} from {what} in OKLab, under {MIN_DISTANCE}"
        );
    }
}

#[test]
fn stain_fallback_colour_is_distinguishable() {
    check_distances(fallback::SRGB8);
    assert_eq!(fallback::SRGB8, [0x00, 0xff, 0x00]);
    assert_eq!(fallback::linear(), [0.0, 1.0, 0.0]);
}

negative_control!(
    stain_fallback_colour_is_distinguishable,
    "a flat grey fallback sits on the both-None mid-grey",
    expected = "from the both-None mid-grey in OKLab",
    check_distances([0x80, 0x80, 0x80])
);

mod stain_graph_draws {
    use std::path::Path;

    use ledger::gen::prelude;
    use render::assemble::{
        self, AssembleError, Fragment, Kind, Node, Occupant, PortType, Rendered, Stain, Tier, View,
    };
    use render::pipeline_cache::{block_layout, encode};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── The draw ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The sample a draw's entry fills.
    #[derive(Clone, Copy, Debug)]
    struct Sample {
        n: [f32; 3],
        ftle: f32,
        diffusion: f32,
    }

    const SAMPLE: Sample = Sample {
        n: [0.5, 0.25, 0.125],
        ftle: 0.75,
        diffusion: 0.375,
    };

    /// `fragment` drawn over a `side` × `side` target for the sample `s`: `shade()`'s linear RGB at each pixel, each
    /// node's uniforms at their defaults.
    fn draw_all(gpu: &GpuHarness, fragment: &Fragment, s: Sample, side: u32) -> Vec<[f32; 3]> {
        let entry = format!(
            "\n@fragment\nfn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    var ctx: Ctx;\n    \
             ctx.frag_xy = pos.xy;\n    ctx.sample.n = vec3<f32>({:?}, {:?}, {:?});\n    ctx.sample.ftle = {:?};\n    \
             ctx.sample.diffusion = {:?};\n    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}}\n",
            s.n[0], s.n[1], s.n[2], s.ftle, s.diffusion
        );
        let source = fragment.source.clone() + &entry;
        let mut kinds = vec![BindingKind::Uniform];
        kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
        let kernel = gpu
            .fragment(&source, "qa_shade", &[&kinds], side, side)
            .unwrap_or_else(|e| panic!("the fragment does not compile to a draw: {e}"));
        let blocks: Vec<Vec<u32>> = fragment
            .uniforms
            .iter()
            .map(|block| {
                let (offsets, size) = block_layout(&block.uniforms);
                let mut bytes = vec![0u8; size as usize];
                for (u, &at) in block.uniforms.iter().zip(&offsets) {
                    let value = encode(u.ty, &u.default);
                    bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
                }
                bytes
                    .chunks(4)
                    .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                    .collect()
            })
            .collect();
        let prelude_words = prelude::uniform_words(0);
        let mut group: Vec<&[u32]> = vec![&prelude_words];
        group.extend(blocks.iter().map(|w| &w[..]));
        let px = kernel
            .draw(&[&group])
            .unwrap_or_else(|e| panic!("the fragment does not draw: {e}"));
        assert_eq!(px.len(), (side * side) as usize, "one colour per pixel");
        px.iter()
            .map(|p| [p[0], p[1], p[2]].map(f32::from_bits))
            .collect()
    }

    /// One pixel of `fragment` for the sample `s`.
    fn draw(gpu: &GpuHarness, fragment: &Fragment, s: Sample) -> [f32; 3] {
        draw_all(gpu, fragment, s, 1)[0]
    }

    fn assembled(nodes: &[Node]) -> Fragment {
        let stain = Stain::new(nodes.to_vec()).unwrap_or_else(|e| panic!("no graph: {e}"));
        assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("no fragment: {e}"))
    }

    fn bits(c: [f32; 3]) -> [u32; 3] {
        c.map(f32::to_bits)
    }

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    /// the requirement's round-trip tolerance, read from the gate's configuration, with its requirement checked.
    fn tolerance() -> f64 {
        let config = validation::gate::config(root(), "oklab-roundtrip")
            .expect("the oklab-roundtrip gate config");
        assert_eq!(config.threshold.requirement, "REQ-COL-049");
        config.threshold.value
    }

    // ── The occupants ────────────────────────────────────────────────────────────────────────────────────────────────

    fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    fn custom(text: &str) -> Occupant {
        Occupant::Custom(text.to_owned())
    }

    fn builtin(id: &str) -> Occupant {
        Occupant::Named(id.to_owned())
    }

    fn field(name: &str) -> Occupant {
        Occupant::Field(name.to_owned())
    }

    /// A colour of its field's three lanes, and a brightness of its field's first.
    const COLOUR: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
    const BRIGHTNESS: &str = "fn brightness(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";

    /// Three posts, each exact in f32: a rotation of the channels and two scalings by a power of two. The rotation
    /// commutes with neither scaling.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Post {
        Rotate,
        QuarterG,
        HalveR,
    }

    impl Post {
        fn occupant(self) -> Occupant {
            custom(match self {
                Post::Rotate => "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb.yzx; }",
                Post::QuarterG => {
                    "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * vec3<f32>(1.0, 0.25, 1.0); }"
                }
                Post::HalveR => {
                    "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * vec3<f32>(0.5, 1.0, 1.0); }"
                }
            })
        }

        fn apply(self, [r, g, b]: [f32; 3]) -> [f32; 3] {
            match self {
                Post::Rotate => [g, b, r],
                Post::QuarterG => [r, g * 0.25, b],
                Post::HalveR => [r * 0.5, g, b],
            }
        }
    }

    // ── source(s) → colour? / brightness? → combiner → (post)* → OUT ─────────────────────────────────

    /// The pipeline of render_gui_spec §2 as a node list: a source of `n` (0) and a source of `ftle` (1); the colour, fed
    /// by `n`, where `colour`; the brightness, fed by source `brightness_from`, where `brightness`; the Multiply combiner;
    /// `posts`, each fed by the node before it; and `OUT`.
    fn pipeline(
        colour: bool,
        brightness: bool,
        posts: &[Post],
        brightness_from: usize,
    ) -> Vec<Node> {
        let mut g = vec![
            node(Kind::Source, field("n"), &[]),
            node(Kind::Source, field("ftle"), &[]),
        ];
        let c = colour.then(|| {
            g.push(node(Kind::Colour, custom(COLOUR), &[Some(0)]));
            g.len() - 1
        });
        let b = brightness.then(|| {
            g.push(node(
                Kind::Brightness,
                custom(BRIGHTNESS),
                &[Some(brightness_from)],
            ));
            g.len() - 1
        });
        g.push(node(Kind::Combiner, builtin("multiply"), &[c, b]));
        for p in posts {
            let before = g.len() - 1;
            g.push(node(Kind::Post, p.occupant(), &[Some(before)]));
        }
        let before = g.len() - 1;
        g.push(node(Kind::Out, Occupant::None, &[Some(before)]));
        g
    }

    /// Each of colour and brightness present and absent, with 0, 1 and 3 posts, the pipeline built by `build`: with no
    /// post the draw is colour_composition §4.1's Multiply row (`C · B`; `C · 1`; `white · B`; the flat mid-grey
    /// `OKLab(0.6, 0, 0)`), `C` the field `n` and `B` the field `ftle`; with posts, the draw is the posts applied, in
    /// their order, to the draw without them.
    fn check_pipeline(build: fn(bool, bool, &[Post]) -> Vec<Node>) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let tol = tolerance();
        let (c, b) = (SAMPLE.n, SAMPLE.ftle);
        for (colour, brightness) in [(true, true), (true, false), (false, true), (false, false)] {
            let base = draw(&gpu, &assembled(&build(colour, brightness, &[])), SAMPLE);
            let row = match (colour, brightness) {
                (true, true) => Some(c.map(|x| x * b)),
                (true, false) => Some(c),
                (false, true) => Some([b; 3]),
                (false, false) => None,
            };
            match row {
                Some(want) => assert_eq!(
                    bits(base),
                    bits(want),
                    "colour {colour}, brightness {brightness}: shade() draws {base:?}, not the truth table's {want:?}"
                ),
                None => {
                    let grey = 0.6f64.powi(3);
                    assert!(
                        base.iter().all(|&x| (f64::from(x) - grey).abs() <= tol),
                        "both None: shade() draws {base:?}, not the truth table's flat mid-grey, linear {grey}"
                    );
                }
            }
            let chains: [&[Post]; 2] = [
                &[Post::QuarterG],
                &[Post::QuarterG, Post::Rotate, Post::HalveR],
            ];
            for posts in chains {
                let got = draw(&gpu, &assembled(&build(colour, brightness, posts)), SAMPLE);
                let want = posts.iter().fold(base, |x, p| p.apply(x));
                assert_eq!(
                    bits(got),
                    bits(want),
                    "colour {colour}, brightness {brightness}, posts {posts:?}: shade() draws {got:?}, not the chain \
                     in order on the combiner's colour, {want:?}"
                );
            }
        }
    }

    #[test]
    fn wiring_each_slot_absent_and_each_chain_length_draws_the_pipeline() {
        check_pipeline(|colour, brightness, posts| pipeline(colour, brightness, posts, 1));
        // The chain's order is seen: the three posts in another order draw another colour.
        let forward = [Post::QuarterG, Post::Rotate, Post::HalveR]
            .iter()
            .fold(SAMPLE.n, |x, p| p.apply(x));
        let backward = [Post::HalveR, Post::Rotate, Post::QuarterG]
            .iter()
            .fold(SAMPLE.n, |x, p| p.apply(x));
        assert_ne!(forward, backward);
    }

    negative_control!(
        wiring_each_slot_absent_and_each_chain_length_draws_the_pipeline,
        "a brightness wired to the colour's source is not the pipeline's: B is then n.x, not ftle",
        expected = "not the truth table's",
        check_pipeline(|colour, brightness, posts| pipeline(colour, brightness, posts, 0))
    );

    // ── fan-out to any number of consumers ──────────────────────────────────────────────────────────────

    /// A colour of its field's first lane and two constants.
    const TINT: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x, 1.0, 0.25); }";
    /// A post with a field in after its colour: the colour times the field.
    const MASK: &str = "// @input mask
    fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ctx.inputs[0].x; }";

    /// One source of `ftle` (0) wired to five consumers: a colour (1), a brightness (2) and, after the Multiply combiner
    /// (3), three masking posts (4, 5, 6), the last one's field in wired where `last`; then `OUT`.
    fn fanned(last: bool) -> Vec<Node> {
        vec![
            node(Kind::Source, field("ftle"), &[]),
            node(Kind::Colour, custom(TINT), &[Some(0)]),
            node(Kind::Brightness, custom(BRIGHTNESS), &[Some(0)]),
            node(Kind::Combiner, builtin("multiply"), &[Some(1), Some(2)]),
            node(Kind::Post, custom(MASK), &[Some(3), Some(0)]),
            node(Kind::Post, custom(MASK), &[Some(4), Some(0)]),
            node(Kind::Post, custom(MASK), &[Some(5), last.then_some(0)]),
            node(Kind::Out, Occupant::None, &[Some(6)]),
        ]
    }

    /// `nodes`, [`fanned`]'s: the one source's value reaches each of its five consumers, so the draw is
    /// `(f, 1, 0.25) · f · f · f · f`, `f` the field `ftle`.
    fn check_fanout(nodes: Vec<Node>) {
        let sources = nodes.iter().filter(|n| n.kind == Kind::Source).count();
        assert_eq!(sources, 1, "the graph holds one source");
        let gpu = GpuHarness::new().expect("a GPU device");
        let f = SAMPLE.ftle;
        let got = draw(&gpu, &assembled(&nodes), SAMPLE);
        let want = [f, 1.0, 0.25].map(|x| x * f * f * f * f);
        assert_eq!(
            bits(got),
            bits(want),
            "one source into five consumers: shade() draws {got:?}, not {want:?}"
        );
    }

    #[test]
    fn fanout_one_source_feeds_five_consumers() {
        check_fanout(fanned(true));
    }

    negative_control!(
        fanout_one_source_feeds_five_consumers,
        "with the fifth consumer's wire missing, the source's value does not reach it",
        expected = "one source into five consumers",
        check_fanout(fanned(false))
    );

    // ── a margin node has two field ins ──────────────────────────────────────────────────────────

    /// A margin graph: sources of `ftle` (0) and `diffusion` (1), the colour `occupant` (2) with `top1` and `top2` its
    /// two in-ports' wires, the pass-through combiner (3) and `OUT` (4).
    fn margin_graph(occupant: &Occupant, top1: usize, top2: usize) -> Vec<Node> {
        vec![
            node(Kind::Source, field("ftle"), &[]),
            node(Kind::Source, field("diffusion"), &[]),
            node(Kind::Colour, occupant.clone(), &[Some(top1), Some(top2)]),
            node(Kind::Combiner, builtin("pass_through"), &[Some(2), None]),
            node(Kind::Out, Occupant::None, &[Some(3)]),
        ]
    }

    /// The margin node `occupant`, a colour (render_gui_spec §5): it has two `field` in-ports and no other; a
    /// source has none (§3.1); and its colour is a function of the margin `top1 − top2` that both inputs reach: two
    /// samples of one margin, 0.375, draw one colour, and the margins 0.375, 0 (both ports wired from the one source, §5:
    /// fan-out is free) and −0.375 (the wires swapped) do not all draw the same.
    fn check_margin(occupant: &Occupant) {
        let d = assemble::declaration(Kind::Colour, occupant).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            assemble::in_ports(Kind::Colour, &d),
            [PortType::Field, PortType::Field],
            "a margin node has two field in-ports"
        );
        let source =
            assemble::declaration(Kind::Source, &field("ftle")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            assemble::in_ports(Kind::Source, &source),
            [],
            "a source keeps no input"
        );

        let gpu = GpuHarness::new().expect("a GPU device");
        let other = Sample {
            ftle: 0.5,
            diffusion: 0.125,
            ..SAMPLE
        };
        assert_eq!(SAMPLE.ftle - SAMPLE.diffusion, other.ftle - other.diffusion);
        let fragment = assembled(&margin_graph(occupant, 0, 1));
        let (one, two) = (draw(&gpu, &fragment, SAMPLE), draw(&gpu, &fragment, other));
        assert_eq!(
            bits(one),
            bits(two),
            "two samples of one margin draw {one:?} and {two:?}: the colour is no function of top1 − top2"
        );
        let zero = draw(&gpu, &assembled(&margin_graph(occupant, 0, 0)), SAMPLE);
        let swapped = draw(&gpu, &assembled(&margin_graph(occupant, 1, 0)), SAMPLE);
        assert!(
            one != zero || one != swapped,
            "the margins 0.375, 0 and −0.375 all draw {one:?}: the two inputs do not reach the colour"
        );
    }

    #[test]
    fn margin_node_has_two_field_ins_and_draws_their_difference() {
        check_margin(&builtin("margin"));
        // "a `colour` (or `post`) occupant declaring two `// @input`s". A post's two field ins follow its colour.
        let post = custom(
            "// @input top1\n// @input top2\nfn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * (ctx.inputs[0].x \
             - ctx.inputs[1].x); }",
        );
        let d = assemble::declaration(Kind::Post, &post).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            assemble::in_ports(Kind::Post, &d),
            [PortType::Vec3, PortType::Field, PortType::Field]
        );
        let gpu = GpuHarness::new().expect("a GPU device");
        let nodes = vec![
            node(Kind::Source, field("ftle"), &[]),
            node(Kind::Source, field("diffusion"), &[]),
            node(Kind::Source, field("n"), &[]),
            node(Kind::Colour, custom(COLOUR), &[Some(2)]),
            node(Kind::Combiner, builtin("pass_through"), &[Some(3), None]),
            node(Kind::Post, post, &[Some(4), Some(0), Some(1)]),
            node(Kind::Out, Occupant::None, &[Some(5)]),
        ];
        let got = draw(&gpu, &assembled(&nodes), SAMPLE);
        let margin = SAMPLE.ftle - SAMPLE.diffusion;
        assert_eq!(bits(got), bits(SAMPLE.n.map(|x| x * margin)));
    }

    negative_control!(
        margin_node_has_two_field_ins_and_draws_their_difference,
        "a colour of two inputs that draws the first alone is no margin",
        expected = "the colour is no function of top1 − top2",
        check_margin(&custom(
            "// @input top1\n// @input top2\nfn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }"
        ))
    );

    // ── an invalid graph shows a defined fallback, never a crash ─────────────────────────────────────

    /// A graph: `n` as the colour, `ftle` as the brightness, Multiply.
    fn graph() -> Vec<Node> {
        pipeline(true, true, &[], 1)
    }

    /// The graph with both slots None: the flat mid-grey.
    fn both_none() -> Vec<Node> {
        vec![
            node(Kind::Combiner, builtin("multiply"), &[None, None]),
            node(Kind::Out, Occupant::None, &[Some(0)]),
        ]
    }

    /// Node lists that are no graph by render_gui_spec §4 and §6: the fixed singletons broken, a wire of the wrong type,
    /// a wire to no node, a cycle, and in-ports a node does not have.
    fn invalid_lists() -> Vec<(&'static str, Vec<Node>)> {
        let combiner = |inputs: &[Option<usize>]| node(Kind::Combiner, builtin("multiply"), inputs);
        let out = |from: usize| node(Kind::Out, Occupant::None, &[Some(from)]);
        let post = |from: usize| node(Kind::Post, Post::Rotate.occupant(), &[Some(from)]);
        vec![
            (
                "a wire from a node the list does not hold",
                vec![combiner(&[None, None]), out(7)],
            ),
            (
                "a source wired straight into OUT",
                vec![
                    node(Kind::Source, field("n"), &[]),
                    combiner(&[None, None]),
                    out(0),
                ],
            ),
            (
                "a colour reading a colour",
                vec![
                    node(Kind::Colour, custom(COLOUR), &[Some(1)]),
                    node(Kind::Colour, custom(COLOUR), &[None]),
                    combiner(&[Some(0), None]),
                    out(2),
                ],
            ),
            (
                "a post reading itself",
                vec![combiner(&[None, None]), post(1), out(1)],
            ),
            (
                "a combiner of three in-ports",
                vec![combiner(&[None, None, None]), out(0)],
            ),
            (
                "an OUT with no in-port",
                vec![
                    combiner(&[None, None]),
                    node(Kind::Out, Occupant::None, &[]),
                ],
            ),
            ("two OUTs", vec![combiner(&[None, None]), out(0), out(0)]),
            (
                "an OUT alone",
                vec![node(Kind::Out, Occupant::None, &[None])],
            ),
            (
                "a brightness in the colour's place",
                vec![
                    node(Kind::Brightness, custom(BRIGHTNESS), &[None]),
                    combiner(&[Some(0), None]),
                    out(1),
                ],
            ),
        ]
    }

    /// The side of the target the fallback's flatness is read over: 8 px, a whole period of the requirement's hatch (stripes
    /// 4 px wide across x + y), so a pattern in the fallback's place is seen.
    const SIDE: u32 = 8;

    /// Every node list renders through `render`, in either view (render_gui_spec §13): a list that is no graph renders,
    /// with the reason it is none, and all such lists draw one colour, the same at every pixel, which is neither the
    /// colour a graph here draws nor the both-None mid-grey; a graph renders as itself, with no refusal.
    fn check_invalid_lists_render(render: fn(Vec<Node>, View) -> Result<Rendered, AssembleError>) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let graph_colour = draw(&gpu, &assembled(&graph()), SAMPLE);
        let grey = draw(&gpu, &assembled(&both_none()), SAMPLE);
        let mut drawn: Vec<(String, [f32; 3])> = Vec::new();
        for view in [View::Presentation, View::Debug] {
            for (what, nodes) in invalid_lists() {
                assert!(
                    Stain::new(nodes.clone()).is_err(),
                    "{what}: the list is a graph"
                );
                let rendered = render(nodes, view).unwrap_or_else(|e| {
                    panic!("{what}, {view:?}: an invalid graph did not render: {e}")
                });
                assert!(
                    rendered.invalid.is_some(),
                    "{what}, {view:?}: rendered with no reason given"
                );
                let source = &rendered.fragment.source;
                let colour = match drawn.iter().find(|(s, _)| s == source) {
                    Some(&(_, colour)) => colour,
                    None => {
                        let pixels = draw_all(&gpu, &rendered.fragment, SAMPLE, SIDE);
                        assert!(
                            pixels.iter().all(|&p| bits(p) == bits(pixels[0])),
                            "{what}, {view:?}: the fallback is not flat: {pixels:?}"
                        );
                        drawn.push((source.clone(), pixels[0]));
                        pixels[0]
                    }
                };
                assert!(
                    colour.iter().all(|x| x.is_finite()),
                    "{what}, {view:?}: the fallback draws {colour:?}"
                );
                assert_eq!(
                    bits(colour),
                    bits(drawn[0].1),
                    "{what}, {view:?}: drawn {colour:?}, not the one defined fallback {:?}",
                    drawn[0].1
                );
                assert!(
                    colour != graph_colour && colour != grey,
                    "{what}, {view:?}: the fallback {colour:?} is a colour a graph draws"
                );
            }
            let rendered =
                render(graph(), view).unwrap_or_else(|e| panic!("a graph did not render: {e}"));
            assert_eq!(rendered.invalid, None, "a graph was refused");
            if view == View::Presentation {
                assert_eq!(
                    bits(draw(&gpu, &rendered.fragment, SAMPLE)),
                    bits(graph_colour),
                    "a graph does not render as itself"
                );
            }
        }
    }

    #[test]
    fn invalid_node_lists_render_one_flat_fallback() {
        check_invalid_lists_render(|nodes, view| {
            assemble::assemble_or_fallback(nodes, Tier::FULL, view)
        });
    }

    negative_control!(
        invalid_node_lists_render_one_flat_fallback,
        "an assembler with no fallback refuses a list that is no graph, which then does not render",
        expected = "an invalid graph did not render",
        check_invalid_lists_render(|nodes, view| {
            let stain = Stain::new(nodes)?;
            Ok(Rendered {
                fragment: assemble::assemble_view(&stain, Tier::FULL, view)?,
                invalid: None,
            })
        })
    );

    // ── the fallback is told from the colours it must not be read as ─────────────────────────────────

    /// The sRGB transfer's inverse (IEC 61966-2-1), to 8 bits.
    fn srgb8(linear: [f32; 3]) -> [u8; 3] {
        linear.map(|c| {
            let c = f64::from(c).clamp(0.0, 1.0);
            let e = if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            (e * 255.0).round() as u8
        })
    }

    /// OKLab of an 8-bit sRGB colour, through the crate's conversion: for the printed distances only.
    fn oklab(c: [u8; 3]) -> [f64; 3] {
        render::present::linear_to_oklab(render::present::srgb8(c))
    }

    /// `fallback`, a fragment standing as the invalid graph's, drawn: its displayed colour, 8-bit sRGB, is none of the
    /// colours the requirement lists: the both-None flat mid-grey, as a graph with both slots None draws it; the invalid
    /// hatch's violet `#9B00FF` and cyan `#48FFFF`; the presentation view's `#141418`. The
    /// OKLab distance to each is printed (`--nocapture`); how far is far enough is the proposal's, for the M7 gate.
    fn check_told_apart(fallback: &Fragment) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let colour = srgb8(draw(&gpu, fallback, SAMPLE));
        let grey = srgb8(draw(&gpu, &assembled(&both_none()), SAMPLE));
        let reserved = [
            ("the both-None mid-grey", grey),
            ("the invalid hatch's violet", [0x9b, 0x00, 0xff]),
            ("the invalid hatch's cyan", [0x48, 0xff, 0xff]),
            ("the presentation view's #141418", [0x14, 0x14, 0x18]),
        ];
        for (what, other) in reserved {
            let (a, b) = (oklab(colour), oklab(other));
            let d = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
            eprintln!("the fallback {colour:02X?} to {what} {other:02X?}: OKLab distance {d:.4}");
            assert_ne!(
                colour, other,
                "the fallback {colour:02X?} is not told from {what}"
            );
        }
    }

    #[test]
    fn fallback_is_told_from_the_reserved_colours() {
        let rendered = assemble::assemble_or_fallback(Vec::new(), Tier::FULL, View::Presentation)
            .unwrap_or_else(|e| panic!("no node at all did not render: {e}"));
        assert!(rendered.invalid.is_some(), "no node at all is a graph");
        check_told_apart(&rendered.fragment);
    }

    negative_control!(
        fallback_is_told_from_the_reserved_colours,
        "the both-None mid-grey in the fallback's place is not told from itself",
        expected = "is not told from the both-None mid-grey",
        check_told_apart(&assembled(&both_none()))
    );
}

mod margin_node {
    use std::path::{Path, PathBuf};

    use ledger::gen::prelude;
    use render::assemble::{self, Fragment, Kind, Node, Occupant, Stain, Tier};
    use render::pipeline_cache::{block_layout, encode};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── The draw ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// `top2`, the same for every pixel; `top1` is `TOP2 + margin`.
    const TOP2: f32 = 0.25;

    /// The margins swept, one per pixel, each exact in binary, as is `TOP2 + margin`.
    const MARGINS: [f32; 17] = [
        0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0, // [0, 1], both ends exactly
        -0.125, -0.375, -1.0, -1024.0, // below 0: black
        1.125, 1.875, 4.0, 1024.0, // above 1: white
    ];

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    /// the requirement's OKLab round-trip tolerance, read from the gate's configuration, with its requirement checked.
    fn tolerance() -> f64 {
        let config = validation::gate::config(root(), "oklab-roundtrip")
            .expect("the oklab-roundtrip gate config");
        assert_eq!(config.threshold.requirement, "REQ-COL-049");
        config.threshold.value
    }

    fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    /// The margin graph: sources of `ftle` (0, `top1`) and `diffusion` (1, `top2`), the colour `occupant` (2) wired
    /// `top1` then `top2`, the pass-through combiner (3) and `OUT` (4).
    fn margin_fragment(occupant: &Occupant) -> Fragment {
        let nodes = vec![
            node(Kind::Source, Occupant::Field("ftle".into()), &[]),
            node(Kind::Source, Occupant::Field("diffusion".into()), &[]),
            node(Kind::Colour, occupant.clone(), &[Some(0), Some(1)]),
            node(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(2), None],
            ),
            node(Kind::Out, Occupant::None, &[Some(3)]),
        ];
        let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("no graph: {e}"));
        assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("no fragment: {e}"))
    }

    /// `fragment` drawn over a `MARGINS.len()` × 1 target, pixel `i` a valid sample with `ftle = TOP2 + MARGINS[i]` and
    /// `diffusion = TOP2`: `shade()`'s linear RGB at each pixel, each node's uniforms at their defaults.
    fn draw_margins(gpu: &GpuHarness, fragment: &Fragment) -> Vec<[f32; 3]> {
        let list = MARGINS
            .iter()
            .map(|m| format!("{:?}", TOP2 + m))
            .collect::<Vec<_>>()
            .join(", ");
        let entry = format!(
            "\n@fragment\nfn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
             var qa_top1 = array<f32, {n}>({list});\n    var ctx: Ctx;\n    ctx.frag_xy = pos.xy;\n    \
             ctx.sample.n = vec3<f32>(0.25, 0.5, 0.75);\n    ctx.sample.ftle = qa_top1[u32(pos.x)];\n    \
             ctx.sample.diffusion = {top2:?};\n    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}}\n",
            n = MARGINS.len(),
            top2 = TOP2,
        );
        let source = fragment.source.clone() + &entry;
        let mut kinds = vec![BindingKind::Uniform];
        kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
        let kernel = gpu
            .fragment(&source, "qa_shade", &[&kinds], MARGINS.len() as u32, 1)
            .unwrap_or_else(|e| panic!("the fragment does not compile to a draw: {e}"));
        let blocks: Vec<Vec<u32>> = fragment
            .uniforms
            .iter()
            .map(|block| {
                let (offsets, size) = block_layout(&block.uniforms);
                let mut bytes = vec![0u8; size as usize];
                for (u, &at) in block.uniforms.iter().zip(&offsets) {
                    let value = encode(u.ty, &u.default);
                    bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
                }
                bytes
                    .chunks(4)
                    .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                    .collect()
            })
            .collect();
        let prelude_words = prelude::uniform_words(0);
        let mut group: Vec<&[u32]> = vec![&prelude_words];
        group.extend(blocks.iter().map(|w| &w[..]));
        let px = kernel
            .draw(&[&group])
            .unwrap_or_else(|e| panic!("the fragment does not draw: {e}"));
        assert_eq!(px.len(), MARGINS.len(), "one colour per margin");
        px.iter()
            .map(|p| [p[0], p[1], p[2]].map(f32::from_bits))
            .collect()
    }

    // ── the map, its range and its polarity ─────────────────────────────────────────────────────────────

    /// the requirement's map, from its words: OKLab `L` = the margin clamped to [0, 1], `a` = `b` = 0.
    fn l(margin: f32) -> f64 {
        f64::from(margin).clamp(0.0, 1.0)
    }

    /// The colour occupant `occupant`, wired as the margin, draws every margin of [`MARGINS`] as the requirement's map: a grey
    /// whose OKLab `L`, each linear channel's cube root, is the margin on [0, 1], 0 (black) below and 1 (white) above.
    fn check_margin_map(occupant: &Occupant) {
        let tol = tolerance();
        let gpu = GpuHarness::new().expect("a GPU device");
        let drawn = draw_margins(&gpu, &margin_fragment(occupant));
        for (&m, &rgb) in MARGINS.iter().zip(&drawn) {
            let want = l(m);
            let region = if m < 0.0 {
                "below 0, black"
            } else if m > 1.0 {
                "above 1, white"
            } else {
                "on [0, 1], L = the margin"
            };
            assert!(
                rgb.iter().all(|c| c.is_finite()),
                "the margin {m} draws {rgb:?}, not a colour"
            );
            let l = rgb.map(|c| f64::from(c).cbrt());
            assert!(
                l.iter().all(|&lk| (lk - want).abs() <= tol),
                "the margin {m} ({region}) draws linear {rgb:?}, per-channel OKLab L {l:?}, not the requirement's grey L = {want}"
            );
        }
    }

    #[test]
    fn margin_draws_grey_ramp_over_the_whole_line() {
        check_margin_map(&Occupant::Named("margin".into()));
    }

    /// A two-input colour occupant whose body is `body`, `m` the margin `top1 − top2`: the controls' subjects.
    #[cfg(feature = "controls")]
    fn two_input(body: &str) -> Occupant {
        Occupant::Custom(format!(
            "// @input top1\n// @input top2\nfn colour(ctx: Ctx) -> vec3<f32> {{ let m = ctx.inputs[0].x - \
             ctx.inputs[1].x; {body} }}"
        ))
    }

    negative_control!(
        margin_draws_grey_ramp_over_the_whole_line,
        "the margin on the hue wheel is no grey",
        expected = "not the requirement's grey",
        check_margin_map(&two_input("return hue_wheel(m);"))
    );

    #[cfg(feature = "controls")]
    mod diverging {
        use super::*;

        negative_control!(
            margin_draws_grey_ramp_over_the_whole_line,
            "a diverging map through a neutral grey draws the margin 0 mid-grey, not black",
            expected = "the margin 0 (on [0, 1], L = the margin)",
            check_margin_map(&two_input(
                "let c = clamp(m, -1.0, 1.0); return oklab_to_linear(vec3<f32>(0.5 + 0.5 * c, 0.0, 0.0));"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod unclamped {
        use super::*;

        negative_control!(
            margin_draws_grey_ramp_over_the_whole_line,
            "the ramp unclamped above 1 draws past white",
            expected = "(above 1, white)",
            check_margin_map(&two_input(
                "return oklab_to_linear(vec3<f32>(max(m, 0.0), 0.0, 0.0));"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod unclamped_below {
        use super::*;

        negative_control!(
            margin_draws_grey_ramp_over_the_whole_line,
            "the ramp unclamped below 0 does not draw black",
            expected = "(below 0, black)",
            check_margin_map(&two_input(
                "return oklab_to_linear(vec3<f32>(min(m, 1.0), 0.0, 0.0));"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod reversed {
        use super::*;

        negative_control!(
            margin_draws_grey_ramp_over_the_whole_line,
            "the ramp reversed, white where top2 is far above top1, draws the margin 1/8 black",
            expected = "the margin 0.125 (on [0, 1], L = the margin)",
            check_margin_map(&two_input("return ramp_grey(-m);"))
        );
    }

    #[cfg(feature = "controls")]
    mod not_linear {
        use super::*;

        negative_control!(
            margin_draws_grey_ramp_over_the_whole_line,
            "a ramp that agrees at 0 and 1 but is the margin squared between does not draw L = the margin",
            expected = "(on [0, 1], L = the margin)",
            check_margin_map(&two_input(
                "let c = clamp(m, 0.0, 1.0); return ramp_grey(c * c);"
            ))
        );
    }

    // ── no provisional mark ─────────────────────────────────────────────────────────────────────────────

    /// The open question's id, assembled so that this file does not itself carry it.
    fn question() -> String {
        format!("RQ-{}", 788)
    }

    /// Every file under `dir`, `target` directories skipped.
    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                files(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    /// `texts`, each a name and its text: none names the open question, and none of the `marked` (the margin's shader
    /// and its test) calls anything provisional.
    fn check_unmarked(texts: &[(String, String)], marked: &[&str]) {
        let q = question();
        for (name, text) in texts {
            assert!(
                !text.contains(&q),
                "{name} still names {q}, which the requirement closed"
            );
            if marked.iter().any(|m| name.ends_with(m)) {
                assert!(
                    !text.to_lowercase().contains("provisional"),
                    "{name} still calls the margin's map provisional, which the requirement settled"
                );
            }
        }
    }

    const MARKED: [&str; 2] = [
        "crates/render/shaders/wgsl/frag/colour/margin.wgsl",
        "crates/render/tests/stain_graph.rs",
    ];

    fn crate_texts() -> Vec<(String, String)> {
        let mut paths = Vec::new();
        files(&root().join("crates"), &mut paths);
        let texts: Vec<(String, String)> = paths
            .iter()
            .map(|p| {
                let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                let name = p.to_string_lossy().replace('\\', "/");
                let mut text = String::from_utf8_lossy(&bytes).into_owned();
                // This module names the word it forbids; the rest of the file is the margin's test.
                if name.ends_with("crates/render/tests/stain_graph.rs") {
                    let own = text.find("\nmod margin_node {").expect("this module");
                    text.truncate(own);
                }
                (name, text)
            })
            .collect();
        for m in MARKED {
            assert!(
                texts.iter().any(|(n, _)| n.ends_with(m)),
                "{m} is not among the files read"
            );
        }
        texts
    }

    #[test]
    fn margin_carries_no_provisional_mark() {
        check_unmarked(&crate_texts(), &MARKED);
    }

    negative_control!(
        margin_carries_no_provisional_mark,
        "the shader's old wording, the map provisional pending the question, is refused",
        expected = "still calls the margin's map provisional",
        {
            let mut texts = crate_texts();
            let shader = texts
                .iter_mut()
                .find(|(n, _)| n.ends_with(MARKED[0]))
                .expect("the margin's shader");
            shader.1.push_str("\n// The map is Provisional.\n");
            check_unmarked(&texts, &MARKED)
        }
    );

    #[cfg(feature = "controls")]
    mod names_question {
        use super::*;

        negative_control!(
            margin_carries_no_provisional_mark,
            "a crate file that names the closed question is refused",
            expected = "which the requirement closed",
            {
                let mut texts = crate_texts();
                texts.push((
                    "crates/render/src/elsewhere.rs".into(),
                    format!("// pending {}\n", question()),
                ));
                check_unmarked(&texts, &MARKED)
            }
        );
    }
}
