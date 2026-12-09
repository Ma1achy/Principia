//! A shader opens as a graph: the text of a graph gives the graph back, an edit inside one function changes that node
//! alone, and text with no graph form stays code and still draws. Pass criteria, fixed before the first run:
//! - Every row (every registry entry in its slot, every built-in source's field, every field's default ramp in either
//!   slot with the brightness ramp's style post) written as text and opened from that text alone gives the same nodes,
//!   kinds, wires and occupants (`Stain` equality, which holds each node's code and declarations), and the same code
//!   assembled with nothing dropped, bit for bit, on every eighth row (assembling all of them takes minutes). Zero rows
//!   may differ.
//! - Appending a constant to the code of node `k` of a row, in the text, gives that row with node `k`'s occupant the
//!   custom text of its code with the constant, and every other node (kind, occupant, wires) equal. Zero rows, zero
//!   nodes may differ. A row from each kind of slot still assembles with the edit.
//! - Text that is no graph's (a whole `shade`, a graph text with a line added, a block with no end, a wire to a node
//!   the text lacks) opens as code, or as a graph whose wires the assembler refuses; the stain it was opened over
//!   assembles to the same code after.
//! - A text with no header and one slot function opens as one node of that slot's kind; two slot functions, none, or a
//!   function of the wrong signature do not.

use render::assemble::{self, Kind, Node, Occupant, PortType, Shape, Stain, Tier, View};
use render::codegen::Slot;
use render::colour::defaults::{self, Resolve};
use render::graph_text::{self, Opened};
use render::registry::{self, ZERO};
use validation::negative_control;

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
    let number = || node(Kind::Constant, Occupant::Named("number".into()), &[]);
    let mut g = match shape {
        Shape::Source => vec![
            node(Kind::Source, occupant, &[]),
            fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero),
        ],
        Shape::Colour | Shape::Value => vec![zero(), fed(shape.kind(), occupant, &on_zero)],
        Shape::Recolour | Shape::Measure | Shape::Combine => vec![
            zero(),
            fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero),
            fed(shape.kind(), occupant, &after_show),
        ],
        Shape::Number | Shape::Swatch => vec![node(Kind::Constant, occupant, &[])],
        Shape::Math | Shape::Compose => vec![number(), fed(shape.kind(), occupant, &on_number)],
    };
    let last = g.len() - 1;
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
                let feeds = Feeds {
                    field: Some(0),
                    colour: out.inputs[0],
                    value: None,
                };
                g.push(fed(Kind::Map, Occupant::Custom(ramp.style_post()), &feeds));
                g.push(node(Kind::Out, Occupant::None, &[Some(p)]));
            }
            out.push((format!("ramp {} {}", e.name, slot.shape().function()), g));
        }
    }
    out
}

/// One row in this many is assembled as well as compared.
const SAMPLE: usize = 8;
static SAMPLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The edit made to a node's code: a constant of its own.
const EDIT: &str = "\nconst EDITED_BY_HAND: f32 = 1.0;";

/// Row `name` written, `edit` applied to the text, opened from the text alone; the stain it gives must be the row.
fn check_round_trip(name: &str, g: Vec<Node>, edit: &dyn Fn(&str) -> String) {
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{name}: {e}"));
    let text = graph_text::write(&graph_text::entries_of(&stain))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let Opened::Graph(entries) = graph_text::open(&edit(&text)) else {
        panic!("{name}: the round trip changed the graph: its text is code");
    };
    let back = graph_text::stain_of(&entries);
    let back = back.unwrap_or_else(|e| panic!("{name}: the round trip changed the graph: {e}"));
    assert!(back == stain, "{name}: the round trip changed the graph");
    // `Stain` equality holds each node's code, so the assembled code is the same; assembling every row twice takes
    // minutes, so one row in `SAMPLE` is assembled and compared as well.
    if SAMPLED
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(SAMPLE)
    {
        let kept = |s: &Stain| {
            assemble::assemble_kept(s, Tier::FULL, View::Presentation).map(|f| f.source)
        };
        assert!(
            kept(&back).unwrap_or_default() == kept(&stain).unwrap_or_default(),
            "{name}: the round trip changed the code"
        );
    }
}

/// `text` without its first declaring line.
#[cfg(feature = "controls")]
fn drop_a_declaration(text: &str) -> String {
    let mut dropped = false;
    text.lines()
        .filter(|l| {
            let hit = !dropped && l.starts_with("// @uniform");
            dropped |= hit;
            !hit
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

#[test]
fn graph_to_text_to_graph_is_the_identity_on_every_row() {
    let rows = rows();
    assert!(rows.len() > 100, "{} rows", rows.len());
    for (name, g) in rows {
        check_round_trip(&name, g, &|t| t.to_owned());
    }
}

negative_control!(
    graph_to_text_to_graph_is_the_identity_on_every_row,
    "a declaration dropped from the text",
    expected = "the round trip changed the graph",
    {
        let mut hit = 0;
        for (name, g) in rows() {
            let has = g.iter().any(|n| {
                assemble::occupant_source(n.kind, &n.occupant)
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.contains("// @uniform"))
            });
            if has {
                hit += 1;
                check_round_trip(&name, g, &|t| drop_a_declaration(t));
            }
        }
        assert!(hit > 0, "no row declares a uniform");
    }
);

/// The text of row `g` with node `k`'s block, and each of `also`, ended by the edit.
fn edited(text: &str, blocks: &[usize]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("// @node ") {
            at += 1;
        }
        if line == "// @end\n" && blocks.contains(&(at - 1)) {
            out.pop();
            out.push_str(EDIT);
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

/// Editing the code of node `k` of `g` in its text, and also that of `also`, opens as `g` with node `k` alone changed.
fn check_edit_changes_one(name: &str, g: &[Node], k: usize, also: &[usize]) {
    let stain = Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let was = graph_text::entries_of(&stain);
    let text = graph_text::write(&was).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut blocks = vec![k];
    blocks.extend_from_slice(also);
    let Opened::Graph(now) = graph_text::open(&edited(&text, &blocks)) else {
        panic!("{name}: the edit of node {k} made the text code");
    };
    assert_eq!(now.len(), was.len(), "{name}: nodes came or went");
    for (j, (a, b)) in was.iter().zip(&now).enumerate() {
        if j == k {
            let source = assemble::occupant_source(a.kind, &a.occupant)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .unwrap_or_default();
            assert!(
                (a.kind, &a.inputs, a.id) == (b.kind, &b.inputs, b.id)
                    && b.occupant == Occupant::Custom(format!("{source}{EDIT}")),
                "{name}: node {k} is not its code with the edit: {:?}",
                b.occupant
            );
        } else {
            assert!(a == b, "{name}: an edit of node {k} changed node {j}");
        }
    }
}

/// The nodes of `g` with code to edit.
fn editable(g: &[Node]) -> Vec<usize> {
    (0..g.len())
        .filter(|&k| {
            matches!(
                assemble::occupant_source(g[k].kind, &g[k].occupant),
                Ok(Some(_))
            )
        })
        .collect()
}

#[test]
fn an_edit_inside_one_function_changes_that_node_only() {
    let mut edits = 0;
    for (name, g) in rows() {
        for k in editable(&g) {
            check_edit_changes_one(&name, &g, k, &[]);
            edits += 1;
        }
    }
    assert!(edits > 400, "{edits} edits");
    // The edited graph still assembles, over one row of each slot.
    for kind in [
        Kind::Source,
        Kind::Map,
        Kind::Combiner,
        Kind::Constant,
        Kind::Math,
    ] {
        let (name, g) = rows()
            .into_iter()
            .find(|(_, g)| {
                g.iter()
                    .any(|n| n.kind == kind && n.occupant != Occupant::None)
            })
            .expect("a row of every slot");
        let stain = Stain::new(g.clone()).unwrap_or_else(|e| panic!("{e}"));
        let k = g
            .iter()
            .position(|n| n.kind == kind && n.occupant != Occupant::None)
            .expect("the node");
        let text =
            graph_text::write(&graph_text::entries_of(&stain)).unwrap_or_else(|e| panic!("{e}"));
        let Opened::Graph(entries) = graph_text::open(&edited(&text, &[k])) else {
            panic!("{name}: code");
        };
        let s = graph_text::stain_of(&entries).unwrap_or_else(|e| panic!("{name}: {e}"));
        assemble::assemble(&s, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

negative_control!(
    an_edit_inside_one_function_changes_that_node_only,
    "an edit that reaches the next node's code too",
    expected = "changed node",
    {
        let (name, g) = rows()
            .into_iter()
            .find(|(_, g)| editable(g).len() >= 2)
            .expect("a row with two nodes of code");
        let ks = editable(&g);
        check_edit_changes_one(&name, &g, ks[0], &[ks[1]]);
    }
);

/// A stain of the first row, and its text.
fn first() -> (Stain, String) {
    let (_, g) = rows().remove(0);
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{e}"));
    let text = graph_text::write(&graph_text::entries_of(&stain)).unwrap_or_else(|e| panic!("{e}"));
    (stain, text)
}

/// Whether `text` stays code, with `stain` still assembling to the code it did.
fn check_stays_code(text: &str, stain: &Stain) {
    let before = assemble::assemble(stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    match graph_text::open(text) {
        Opened::Code(_) => {}
        Opened::Graph(entries) if graph_text::stain_of(&entries).is_err() => {}
        other => panic!("opened as a graph or a node, not code: {:?}", other),
    }
    let after = assemble::assemble(stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    assert!(before == after, "the stain drew other code after");
}

#[test]
fn a_shader_with_no_graph_form_stays_code_and_still_draws() {
    let (stain, text) = first();
    let whole = "fn shade(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(0.5);\n}\n";
    check_stays_code(whole, &stain);
    check_stays_code(&format!("{text}// stray\n"), &stain);
    check_stays_code(&text.replace("// @end\n", ""), &stain);
    check_stays_code(&text.replace("<- 0", "<- 9"), &stain);
    check_stays_code(&format!("// a note\n{text}"), &stain);
    check_stays_code("", &stain);
}

negative_control!(
    a_shader_with_no_graph_form_stays_code_and_still_draws,
    "a graph's own text offered as code",
    expected = "opened as a graph or a node",
    {
        let (stain, text) = first();
        check_stays_code(&text, &stain);
    }
);

#[test]
fn one_function_of_ours_opens_as_one_node() {
    let colour = "fn colour(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(ctx.inputs[0].x);\n}\n";
    assert_eq!(
        graph_text::open(colour),
        Opened::Single {
            kind: Kind::Map,
            text: colour.to_owned()
        }
    );
    let two = format!("{colour}fn value(ctx: Ctx) -> f32 {{ return 0.5; }}\n");
    assert!(
        matches!(graph_text::open(&two), Opened::Code(_)),
        "two slots are no node"
    );
    let wrong = "fn colour(ctx: Ctx) -> f32 { return 0.5; }\n";
    assert!(
        matches!(graph_text::open(wrong), Opened::Code(_)),
        "a wrong signature is no node"
    );
    assert!(
        matches!(graph_text::open("fn helper() {}\n"), Opened::Code(_)),
        "no slot is no node"
    );
}

negative_control!(
    one_function_of_ours_opens_as_one_node,
    "a whole shade offered as one node",
    expected = "left_of_node",
    {
        let whole = "fn shade(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); }\n";
        assert!(
            matches!(graph_text::open(whole), Opened::Single { .. }),
            "left_of_node"
        );
    }
);

mod stipple_graph_text {

    use render::colour::field_ramp::FieldRamp;
    use validation::golden_scene::{scene, Colouring, Scene, STATE_SIM_FAILED};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    const TOL: f64 = 1e-5;

    /// Payload §2's running state.
    #[cfg(feature = "controls")]
    const STATE_RUNNING: u32 = 3;

    /// the requirement's running grey and the requirement's dot, 8-bit sRGB.
    const GREY: u32 = 0x4E4E4E;
    const DOT: u32 = 0x909090;

    /// The proposal's dot, which the requirement replaced.
    const PROPOSED_DOT: u32 = 0x808080;

    /// the requirement's triple-outcome swatches, superseded by the requirement: the record.
    const M1_TRIPLE_COLLISION: u32 = 0xD6A1FF;
    const M1_TRIPLE_EJECTION: u32 = 0x000097;

    /// the requirement's triple-outcome swatches.
    const TRIPLE_COLLISION: u32 = 0xF29620;
    const TRIPLE_EJECTION: u32 = 0x611597;

    type Rgb = [f64; 3];

    fn rgb8(h: u32) -> [u8; 3] {
        [(h >> 16) as u8, (h >> 8) as u8, h as u8]
    }

    /// IEC 61966-2-1's sRGB decode of an 8-bit channel.
    fn decode8(c: u8) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn linear(h: u32) -> Rgb {
        rgb8(h).map(decode8)
    }

    /// Ottosson's linear sRGB to OKLab.
    fn oklab(h: u32) -> Rgb {
        let [r, g, b] = linear(h);
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let [l, m, s] = [l.cbrt(), m.cbrt(), s.cbrt()];
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_808_380_0 * m - 0.808_675_766_0 * s,
        ]
    }

    fn dist(a: Rgb, b: Rgb) -> f64 {
        a.iter()
            .zip(&b)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f64>()
            .sqrt()
    }

    /// τ: the OKLab distance from `#FF00FF` to `#E034C6`.
    fn tau() -> f64 {
        dist(oklab(0xFF00FF), oklab(0xE034C6))
    }

    // ── : the rendered stipple ─────────────────────────────────────────────────────────────────

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// A rendered image: its width, height and linear RGB pixels, row-major.
    struct Image {
        w: u32,
        h: u32,
        px: Vec<Rgb>,
    }

    fn render(h: &GpuHarness, s: &Scene) -> Image {
        let (w, hh) = s.size();
        let px = s
            .render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect();
        Image { w, h: hh, px }
    }

    /// The harness's eight-sample row, every `d_min` unset: even samples forced failures holding +∞, odd ones unstepped
    ///.
    fn unset_d_min(colouring: Colouring) -> Scene {
        let mut s = scene("length_view").unwrap_or_else(|e| panic!("{e}"));
        s.set = Synthetic::flat(s.context.grid, 0);
        for i in 0..s.context.grid.sample_count() as u32 {
            if i % 2 == 0 {
                s.set
                    .sample(i)
                    .state(STATE_SIM_FAILED)
                    .times(40, 0)
                    .d_min(f32::INFINITY);
            } else {
                s.set.sample(i).times(0, 0);
            }
        }
        s.colouring = colouring;
        s
    }

    /// A row of running samples in the outcome palette.
    #[cfg(feature = "controls")]
    fn running() -> Scene {
        let mut s = scene("detail_view").unwrap_or_else(|e| panic!("{e}"));
        for i in 0..s.context.grid.sample_count() as u32 {
            s.set
                .sample(i)
                .state(STATE_RUNNING)
                .detail(i % 4)
                .times(i * 7, 0);
        }
        s.colouring = Colouring::Outcome { edit: None };
        s
    }

    fn near(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    /// Every pixel of `img`, `what`, is `dot` where bit 1 of `x` and of `y` are both 0, and `grey` elsewhere.
    #[cfg(feature = "controls")]
    fn check_stipple(img: &Image, what: &str, grey: u32, dot: u32) {
        check_stipple_in(img, what, grey, dot, &[]);
    }

    /// [`check_stipple`], but a pixel `failed` marks, a forced failure's in a presentation view, is bounded / nothing
    /// yet's `#141418`.
    fn check_stipple_in(img: &Image, what: &str, grey: u32, dot: u32, failed: &[bool]) {
        assert!(img.w >= 4 && img.h >= 4, "{what}: smaller than one cell");
        for y in 0..img.h {
            for x in 0..img.w {
                let got = img.px[(y * img.w + x) as usize];
                let (want, name) = if failed.get((y * img.w + x) as usize) == Some(&true) {
                    (0x141418, "forced failure's")
                } else if (x | y) & 2 == 0 {
                    (dot, "dot")
                } else {
                    (grey, "grey")
                };
                assert!(
                    near(got, linear(want)),
                    "{what}: pixel ({x}, {y}) is {got:?}, not the {name} #{want:06X}"
                );
            }
        }
    }

    /// Which pixels of [`unset_d_min`]'s row are its forced failures', `sim_failed`.
    fn failed_pixels() -> Vec<bool> {
        let s = unset_d_min(Colouring::View("d_min"));
        let (w, h) = s.size();
        let mut out = vec![false; (w * h) as usize];
        for i in 0..s.context.grid.sample_count() {
            if s.read(i).state == STATE_SIM_FAILED {
                for (x, y) in s.pixels(i) {
                    out[(y * w + x) as usize] = true;
                }
            }
        }
        assert!(
            out.iter().any(|f| *f) && out.iter().any(|f| !*f),
            "the row holds no forced failure or no unstepped sample"
        );
        out
    }

    /// The renders that draw the style: an unset `d_min` in its view and its ramp, with the pixels that draw `#141418`
    /// instead, the ramp's forced failures. The outcome palette's
    /// running samples left the style's scope.
    fn renders(h: &GpuHarness) -> [(Image, &'static str, Vec<bool>); 2] {
        let ramp = FieldRamp::d_min().unwrap_or_else(|e| panic!("{e}"));
        [
            (
                render(h, &unset_d_min(Colouring::View("d_min"))),
                "the d_min view, d_min unset",
                Vec::new(),
            ),
            (
                render(
                    h,
                    &unset_d_min(Colouring::Ramp {
                        ramp,
                        override_on: false,
                    }),
                ),
                "the d_min ramp, d_min unset",
                failed_pixels(),
            ),
        ]
    }

    #[test]
    fn stipple_is_909090_dots_on_4e4e4e() {
        let h = gpu();
        for (img, what, failed) in renders(&h) {
            check_stipple_in(&img, what, GREY, DOT, &failed);
        }
    }

    negative_control!(
        stipple_is_909090_dots_on_4e4e4e,
        "the render still drawing the proposal's #808080 dots is caught",
        expected = "not the dot #808080",
        {
            let h = gpu();
            for (img, what, failed) in renders(&h) {
                check_stipple_in(&img, what, GREY, PROPOSED_DOT, &failed);
            }
        }
    );

    /// the requirement's scope can fail: the outcome palette's running samples are not the stipple, so reading them as it fails.
    #[cfg(feature = "controls")]
    mod stipple_outcome_out_of_scope {
        use super::*;
        negative_control!(
            stipple_is_909090_dots_on_4e4e4e,
            "the outcome palette's running samples, #141418 since the requirement, are not the stipple",
            expected = "the outcome palette, running: pixel (0, 0)",
            {
                let h = gpu();
                check_stipple(
                    &render(&h, &running()),
                    "the outcome palette, running",
                    GREY,
                    DOT,
                );
            }
        );
    }

    /// the requirements Z3's leg can fail: the ramp's forced failures read as the stipple, as if their +∞ were read,
    /// fail.
    #[cfg(feature = "controls")]
    mod stipple_ramp_failures_stippled {
        use super::*;
        negative_control!(
            stipple_is_909090_dots_on_4e4e4e,
            "the d_min ramp's forced failures read as the stipple are caught",
            expected = "the d_min ramp, d_min unset: pixel (0, 0)",
            {
                let h = gpu();
                let [_, (img, what, _)] = renders(&h);
                check_stipple(&img, what, GREY, DOT);
            }
        );
    }

    #[cfg(feature = "controls")]
    mod stipple_phase {
        use super::*;
        negative_control!(
            stipple_is_909090_dots_on_4e4e4e,
            "the render read with the grey and dot swapped, dots at every other phase, is caught",
            expected = "not the dot #4E4E4E",
            {
                let h = gpu();
                for (img, what, failed) in renders(&h) {
                    check_stipple_in(&img, what, DOT, GREY, &failed);
                }
            }
        );
    }

    // ── the bar ─────────────────────────────────────────────────────────────────────────────────────────

    /// No colour at all comes within τ of both `grey` and `dot`: they are more than 2τ apart in OKLab. Every 4 × 4 block,
    /// at every phase, holds four dot pixels and twelve grey ones, which is checked first.
    fn check_no_flat_colour(grey: u32, dot: u32) {
        for oy in 0..4u32 {
            for ox in 0..4u32 {
                let dots = (0..16u32)
                    .filter(|k| ((ox + k % 4) | (oy + k / 4)) & 2 == 0)
                    .count();
                assert_eq!(dots, 4, "the block at phase ({ox}, {oy}) has {dots} dots");
            }
        }
        let d = dist(oklab(grey), oklab(dot));
        let t = tau();
        assert!(
            (t - 0.101).abs() < 5e-4,
            "τ is {t:.4}, not the requirement's 0.101"
        );
        println!(
            "the requirement: #{grey:06X} to #{dot:06X} is {d:.4} in OKLab; any flat colour is at least {:.4} from one of them, \
             τ = {t:.4}",
            d / 2.0
        );
        assert!(
            d / 2.0 > t,
            "#{grey:06X} and #{dot:06X} are {d:.4} apart, so a flat colour midway is within τ = {t:.4} of every pixel \
             of a 4 × 4 block"
        );
    }

    #[test]
    fn no_flat_colour_within_tau_of_a_block() {
        check_no_flat_colour(GREY, DOT);
        // the requirement's reason for the change: with the proposal's dots a colour midway, the grey ramp's, came within τ.
        let d = dist(oklab(GREY), oklab(PROPOSED_DOT));
        assert!(
            d / 2.0 <= tau(),
            "the proposal's #{PROPOSED_DOT:06X} dots already cleared τ ({:.4} each side)",
            d / 2.0
        );
    }

    negative_control!(
        no_flat_colour_within_tau_of_a_block,
        "the proposal's #808080 dots, 0.176 from the grey, leave a flat colour within τ of a block",
        expected = "so a flat colour midway is within τ",
        check_no_flat_colour(GREY, PROPOSED_DOT)
    );

    // ── the triple swatches stay apart from the dot ─────────────────────────────────────────────────────

    /// Each of `swatches` is farther than τ from the dot.
    fn check_apart_from_dot(swatches: &[u32]) {
        let t = tau();
        for &s in swatches {
            let d = dist(oklab(s), oklab(DOT));
            assert!(
                d > t,
                "#{s:06X} is {d:.4} from the dot #{DOT:06X}, within τ = {t:.4}"
            );
        }
    }

    #[test]
    fn triple_swatches_apart_from_the_dot() {
        check_apart_from_dot(&[M1_TRIPLE_COLLISION, M1_TRIPLE_EJECTION]);
        check_apart_from_dot(&[TRIPLE_COLLISION, TRIPLE_EJECTION]);
        // The swatches the occupant declares are the requirement's, which supersede the requirement's.
        let declared: Vec<[u8; 3]> = render::colour::outcome::SWATCHES
            .iter()
            .filter(|s| s.param.starts_with("triple_"))
            .map(|s| s.srgb8)
            .collect();
        assert_eq!(declared, [rgb8(TRIPLE_COLLISION), rgb8(TRIPLE_EJECTION)]);
    }

    negative_control!(
        triple_swatches_apart_from_the_dot,
        "a light grey #9A9A9A is within τ of the dot",
        expected = "from the dot #909090, within",
        check_apart_from_dot(&[0x9A9A9A])
    );

    // ── the banding bound ──────────────────────────────────────────────────────────────────────────────

    fn check_banding_bound(b: f64) {
        assert_eq!(b, 1.0 / 16.0, "the banding bound is not 1/16 of a step");
    }

    #[test]
    fn banding_bound_is_one_sixteenth() {
        check_banding_bound(render::coords::BANDING_BOUND);
    }

    negative_control!(
        banding_bound_is_one_sixteenth,
        "1/8 of a step is not the requirement's bound",
        expected = "the banding bound is not 1/16",
        check_banding_bound(0.125)
    );
}

mod theta_view_text {
    use render::registry;
    use validation::golden_scene::{row_scene, Colouring, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const TOL: f64 = 1e-5;

    const TAU: f64 = std::f64::consts::TAU;

    /// matplotlib 3.8.0's `_twilight_data[0]` (lib/matplotlib/_cm_listed.py).
    /// Typed as the source writes them, parsed for the comparison.
    const MPL_TWILIGHT_0: [&str; 3] = [
        "0.88575015840754434",
        "0.85000924943067835",
        "0.8879736506427196",
    ];

    type Rgb = [f64; 3];

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// A published table's stops, sRGB-encoded, from the ledger's data file `name`.
    fn table(name: &str) -> Vec<Rgb> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ledger/data/lut")
            .join(name);
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
                assert_eq!(v.len(), 3, "a stop is not three channels: {l}");
                [v[0], v[1], v[2]]
            })
            .collect()
    }

    fn twilight() -> Vec<Rgb> {
        let t = table("twilight.txt");
        assert_eq!(t.len(), 510, "matplotlib's twilight has 510 stops");
        assert_eq!(
            t[0],
            MPL_TWILIGHT_0.map(|x| x.parse::<f64>().unwrap()),
            "twilight's stop 0 is not matplotlib 3.8.0's"
        );
        t
    }

    /// IEC 61966-2-1's sRGB decode.
    fn decode(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// The table `stops` at `t` on [0, 1] (clamped): linear interpolation in sRGB between neighbouring stops, decoded.
    fn lookup(stops: &[Rgb], t: f64) -> Rgb {
        let n = stops.len() - 1;
        let x = t.clamp(0.0, 1.0) * n as f64;
        let k = (x.floor() as usize).min(n - 1);
        let f = x - k as f64;
        let (a, b) = (stops[k], stops[k + 1]);
        [0, 1, 2].map(|c| decode(a[c] + (b[c] - a[c]) * f))
    }

    /// The per-channel `[min, max]` of the table over `t ∈ [a, b] ⊂ [0, 1]`: the interpolant is monotone in each channel
    /// between stops, so its extremes are at the ends or at a stop between them.
    fn span(stops: &[Rgb], a: f64, b: f64) -> (Rgb, Rgb) {
        let n = (stops.len() - 1) as f64;
        let mut ts = vec![a, b];
        let (k0, k1) = ((a * n).ceil() as i64, (b * n).floor() as i64);
        ts.extend((k0..=k1).map(|k| k as f64 / n));
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for t in ts {
            let c = lookup(stops, t);
            for i in 0..3 {
                lo[i] = lo[i].min(c[i]);
                hi[i] = hi[i].max(c[i]);
            }
        }
        (lo, hi)
    }

    /// The f32 ULP at `x`.
    fn ulp32(x: f64) -> f64 {
        let a = (x as f32).abs();
        f64::from(f32::from_bits(a.to_bits() + 1)) - f64::from(a)
    }

    /// The f32 error band of the raw the GPU computes for a quotient `q = θ̃/2π`: WGSL's f32 division within 2.5 ULP
    /// (3 here), the f32 constant 2π's relative error times `|q|`, and one unit roundoff for `fract`'s result.
    fn delta(q: f64) -> f64 {
        let c = f64::from(std::f32::consts::TAU);
        3.0 * ulp32(q) + q.abs() * ((c - TAU) / TAU).abs() + f64::from(f32::EPSILON) / 2.0
    }

    /// Checks that `got` lies within `TOL` of the table's colours over raw ∈ `[q − d, q + d]` modulo 1 (fract(x) = x − ⌊x⌋,
    /// so a band crossing a whole turn takes both ends of the table).
    fn check_band(stops: &[Rgb], got: Rgb, q: f64, d: f64, what: &str) {
        let (lo, hi) = (q - d, q + d);
        let bands: Vec<(f64, f64)> = if lo.floor() == hi.floor() {
            vec![(lo - lo.floor(), hi - lo.floor())]
        } else {
            vec![(lo - lo.floor(), 1.0), (0.0, hi - hi.floor())]
        };
        let ok = bands.iter().any(|&(a, b)| {
            let (l, h) = span(stops, a, b);
            (0..3).all(|i| got[i] >= l[i] - TOL && got[i] <= h[i] + TOL)
        });
        let t = q - q.floor();
        assert!(
            ok,
            "{what}: {got:?} is not twilight at fract(θ̃/2π) = {t} ({:?}, raw band ±{d})",
            lookup(stops, t)
        );
    }

    /// A row of `thetas`, coloured by `colouring`.
    fn theta_scene(thetas: &[f32], colouring: Colouring) -> Scene {
        let mut s = row_scene("earlier rows", thetas.len() as u32, colouring)
            .unwrap_or_else(|e| panic!("{e}"));
        for (i, &t) in (0u32..).zip(thetas) {
            s.set.sample(i).theta(t);
        }
        s
    }

    /// Every pixel of every sample of `s`, rendered.
    fn render_tiles(s: &Scene) -> Vec<Vec<Rgb>> {
        let h = gpu();
        let img = s
            .render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"));
        let w = s.size().0;
        (0..s.context.grid.sample_count())
            .map(|i| {
                s.pixels(i)
                    .into_iter()
                    .map(|(x, y)| {
                        let p = img[(y * w + x) as usize];
                        [p[0], p[1], p[2]].map(f64::from)
                    })
                    .collect()
            })
            .collect()
    }

    /// `theta`'s checked-in generated view.
    fn theta_source() -> String {
        registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == "debug/generated/theta")
            .unwrap_or_else(|| panic!("the registry has no `debug/generated/theta`"))
            .source
    }

    // ── raw = fract(θ̃/2π) on twilight ──────────────────────────────────────────────────────────────────────────────────

    /// Positive and negative `θ̃`, below and beyond one turn, none near a whole turn; `−π/2` first. Their raws span
    /// [0.04, 0.995], so an auto range would move every colour.
    const THETAS: [f32; 8] = [
        -std::f32::consts::FRAC_PI_2,
        0.3,
        2.0,
        -2.0,
        15.9,
        -22.7,
        100.5,
        -100.25,
    ];

    /// Checks the row `thetas` rendered as `tiles`: each sample twilight at `fract(θ̃/2π)`, `fract = x − ⌊x⌋` the
    /// reference `wrap` stands for.
    fn check_twilight(thetas: &[f32], tiles: &[Vec<Rgb>], wrap: fn(f64) -> f64) {
        let stops = twilight();
        for (i, (&theta, tile)) in thetas.iter().zip(tiles).enumerate() {
            let q = f64::from(theta) / TAU;
            let r = wrap(q);
            for &got in tile {
                check_band(
                    &stops,
                    got,
                    r,
                    delta(q),
                    &format!("sample {i}, θ̃ = {theta}"),
                );
            }
        }
    }

    #[test]
    fn theta_view_is_twilight_at_fract_of_a_turn() {
        let s = theta_scene(&THETAS, Colouring::View("theta"));
        check_twilight(&THETAS, &render_tiles(&s), |q| q - q.floor());
        // θ̃ = −π/2 is a quarter turn back: raw 0.75.
        let q = f64::from(-std::f32::consts::FRAC_PI_2) / TAU;
        assert!((q - q.floor() - 0.75).abs() < 1e-7, "−π/2 is not raw 0.75");
    }

    negative_control!(
        theta_view_is_twilight_at_fract_of_a_turn,
        "the view with a trunc-based fract (x − trunc x, Rust's f32::fract) fails at negative θ̃",
        expected = "sample 0, θ̃ = -1.5707964",
        {
            let src = theta_source();
            let trunc = src.replace(
                "fract(raw / 6.2831855)",
                "(raw / 6.2831855 - trunc(raw / 6.2831855))",
            );
            assert_ne!(src, trunc, "the view has no fract(raw / 2π) to replace");
            let s = theta_scene(&THETAS, Colouring::Probe(trunc, Vec::new()));
            check_twilight(&THETAS, &render_tiles(&s), |q| q - q.floor())
        }
    );

    #[cfg(feature = "controls")]
    mod theta_view_coolwarm {
        use super::*;
        negative_control!(
            theta_view_is_twilight_at_fract_of_a_turn,
            "the view drawn on ramp_coolwarm, as the requirement left it, fails",
            expected = "is not twilight at fract",
            {
                let src = theta_source();
                let cw = src.replace("ramp_twilight(", "ramp_coolwarm(");
                assert_ne!(src, cw, "the view has no ramp_twilight to replace");
                let s = theta_scene(&THETAS, Colouring::Probe(cw, Vec::new()));
                check_twilight(&THETAS, &render_tiles(&s), |q| q - q.floor())
            }
        );
    }

    #[cfg(feature = "controls")]
    mod theta_view_auto_range {
        use super::*;
        negative_control!(
            theta_view_is_twilight_at_fract_of_a_turn,
            "the view in auto range over the measured raws, not the fixed [0, 1], fails",
            expected = "is not twilight at fract",
            {
                let raws: Vec<f64> = THETAS
                    .iter()
                    .map(|&t| {
                        let q = f64::from(t) / TAU;
                        q - q.floor()
                    })
                    .collect();
                let lo = raws.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = raws.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let params = vec![
                    ("RANGE_AUTO".to_owned(), vec![1.0]),
                    ("u_range".to_owned(), vec![lo, hi]),
                ];
                let s = theta_scene(&THETAS, Colouring::Probe(theta_source(), params));
                check_twilight(&THETAS, &render_tiles(&s), |q| q - q.floor())
            }
        );
    }

    // ── one turn apart, one colour ─────────────────────────────────────────────────────────────────────────────────────

    /// Base values, either sign, each paired with itself one turn on and one turn back.
    const BASES: [f32; 4] = [0.7, -0.7, 4.0, -3.0];

    /// Checks that each base `θ̃` and `θ̃ + k·step` (k = ±1) draw twilight at `fract(θ̃/2π)`, the partner's f32 rounding
    /// (its distance from `θ̃ + k·step`) added to its band: with `step` one turn, the claim of the requirement.
    fn check_one_turn(step: f64) {
        let stops = twilight();
        let mut thetas = Vec::new();
        let mut refs = Vec::new();
        for &b in &BASES {
            for k in [0.0, 1.0, -1.0] {
                let t = (f64::from(b) + k * step) as f32;
                thetas.push(t);
                // The reference is the base's raw: one whole turn on or back is the same raw.
                refs.push((b, k, (f64::from(t) - f64::from(b) - k * step).abs() / TAU));
            }
        }
        let s = theta_scene(&thetas, Colouring::View("theta"));
        let tiles = render_tiles(&s);
        for ((&t, &(b, k, rounding)), tile) in thetas.iter().zip(&refs).zip(&tiles) {
            let qb = f64::from(b) / TAU;
            let q = f64::from(t) / TAU;
            for &got in tile {
                check_band(
                    &stops,
                    got,
                    qb,
                    delta(q) + rounding,
                    &format!("θ̃ = {t}, {k:+} turn from {b}"),
                );
            }
        }
    }

    #[test]
    fn theta_view_one_turn_apart_same_colour() {
        check_one_turn(TAU);
    }

    negative_control!(
        theta_view_one_turn_apart_same_colour,
        "values half a turn apart are not one colour",
        expected = "is not twilight at fract",
        check_one_turn(TAU / 2.0)
    );

    // ── a tiny negative θ̃ wraps to the top of the turn ─────────────────────────────────────────────────────────────────

    /// Tiny negative `θ̃`, each just short of a whole turn back, and one well inside (`−π/2`) to fail a clamp.
    const TINY: [f32; 4] = [-1e-7, -1e-30, -1e-3, -std::f32::consts::FRAC_PI_2];

    fn check_tiny(src: String) {
        let stops = twilight();
        let s = theta_scene(&TINY, Colouring::Probe(src, Vec::new()));
        let tiles = render_tiles(&s);
        for (i, (&theta, tile)) in TINY.iter().zip(&tiles).enumerate() {
            let q = f64::from(theta) / TAU;
            for &got in tile {
                check_band(
                    &stops,
                    got,
                    q,
                    delta(q),
                    &format!("tiny sample {i}, θ̃ = {theta}"),
                );
            }
        }
    }

    #[test]
    fn theta_view_tiny_negative_wraps_to_the_top() {
        check_tiny(theta_source());
    }

    negative_control!(
        theta_view_tiny_negative_wraps_to_the_top,
        "a view that takes |θ̃|, mirroring the retrograde phases, fails at −10⁻³ and −π/2",
        expected = "is not twilight at fract",
        {
            let src = theta_source();
            let mirrored = src.replace("fract(raw / 6.2831855)", "fract(abs(raw) / 6.2831855)");
            assert_ne!(src, mirrored, "the view has no fract(raw / 2π) to replace");
            check_tiny(mirrored)
        }
    );

    // ── the checked-in view and its neighbours ─────────────────────────────────────────────────────────────────────────

    fn generated(field: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("frag/debug/generated")
            .join(format!("{field}.wgsl"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// The one `return ramp_…(` line of a generated view's body.
    fn ramp_of(src: &str) -> &str {
        let lines: Vec<&str> = src
            .lines()
            .filter(|l| l.trim_start().starts_with("return ramp_"))
            .collect();
        assert_eq!(lines.len(), 1, "not one ramp line: {lines:?}");
        let l = lines[0].trim_start().trim_start_matches("return ");
        &l[..l.find('(').unwrap()]
    }

    fn check_theta_header(theta: &str) {
        let header: String = theta
            .lines()
            .take_while(|l| l.starts_with("//"))
            .map(|l| l.trim_start_matches("//").trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            header.contains("scale cyclic"),
            "`theta`'s view does not declare the cyclic scale: {header}"
        );
        assert!(
            theta
                .lines()
                .any(|l| l.trim() == "// @uniform RANGE_AUTO: u32 = 0 [0, 1]"),
            "`theta`'s view does not default to RANGE_AUTO = 0"
        );
        assert_eq!(ramp_of(theta), "ramp_twilight", "`theta`'s ramp");
        for f in ["ftle", "S", "diffusion"] {
            assert_eq!(
                ramp_of(&generated(f)),
                "ramp_coolwarm",
                "`{f}` left ramp_coolwarm"
            );
        }
        // `q_mass`'s range, declared [0, 1], does not span zero, so its view is on
        // ramp_viridis.
        assert_eq!(
            ramp_of(&generated("q_mass")),
            "ramp_viridis",
            "`q_mass` is not on ramp_viridis"
        );
        // `mean_y`'s range, declared [0, 4] from `y`'s definition, does not span zero,
        // so its view is on ramp_viridis.
        assert_eq!(
            ramp_of(&generated("mean_y")),
            "ramp_viridis",
            "`mean_y` is not on ramp_viridis"
        );
    }

    #[test]
    fn theta_generated_header_is_cyclic_fixed() {
        check_theta_header(&generated("theta"));
        // The registry serves the checked-in file.
        assert_eq!(theta_source(), generated("theta"));
    }

    negative_control!(
        theta_generated_header_is_cyclic_fixed,
        "the requirement's theta view, lin on ramp_coolwarm in auto range, fails",
        expected = "does not declare the cyclic scale",
        check_theta_header(
            "// The debug view of `theta`: scalar index 25, f32, scale lin, range\n\
             // (−∞, ∞).\n\
             // @uniform RANGE_AUTO: u32 = 1 [0, 1]\n\
             // @uniform u_range: vec2<f32> = (0.0, 1.0)\n\
             fn colour(ctx: Ctx) -> vec3<f32> {\n\
             \x20   let m = max(abs(uniforms.u_range.x), abs(uniforms.u_range.y));\n\
             \x20   return ramp_coolwarm(range_norm(raw, -m, m, uniforms.RANGE_AUTO != 0u, vec2<f32>(-m, m)));\n\
             }\n"
        )
    );
}
