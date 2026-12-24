//! The Chazy energy stains (drill-down §10.5, §12.2 items 4 to 6): the presets `chazy_final_energy` and
//! `chazy_structure_energy` drawn over physical states (`validation::chazy_scene`), whose classes the kernel gives.
//!
//! Pass criteria, written before the run. L is OKLab lightness of the drawn linear colour, `L(b) = 0.3 + 0.6·b`.
//! - `chazy_b_no_hue`: B's OKLab chroma is at most 0.009, and at most 0.009 under Replace-L at L = 0.3, 0.6 and 0.9.
//! - `chazy_energy_recovers_transient`: in the seven classes × energy, a transient sample draws L above 0.6 = L(½) and
//!   the same three positions at rest below it; the transient whose far body is bound to its pair above; a B-so-far
//!   whose far body arrives faster than escape speed below. All four are one class, B.
//! - `chazy_energy_cells`: each cell of the scene has its stated class and row from the kernel, and draws its class's
//!   `(a, b)` within 1e-4 at a lightness in its band: dark below `L(b(1 − ε))`, light above `L(b(1 + ε))`, middle
//!   between, ε the classifier's parabolic band, 0.05. No dispersal sample is dark. A sample with no energy, a
//!   collision or a failure, draws its flat stain's colour bit for bit. The whole picture is the CPU twin's within
//!   1e-5 a channel (`chazy_energy_twin`).
//! - `chazy_energy_values`: the lightness and the mask nodes agree with their twins bit for bit at q = 0, a subnormal,
//!   ½, 1, 2, 1e30, ±∞, −1 and NaN.
//! - `chazy_unmeasured`: records with no lane draw the "not yet" grey or its dot at every sample that ended well, in
//!   every stain that reads the lane; a collision stays magenta and a failure `#141418`.
//! - `both_lanes_in_one_stain`: a colour that reads the interval steps and the Chazy lane draws each sample's own two
//!   values, exactly.

use ledger::display;
use render::assemble::{self, Kind, Node, Stain, Tier};
use render::colour::chazy::{self, FINAL};
use render::colour::combine::{replace_l, LRange};
use render::pipeline_cache::{FrameInputs, NodeKey};
use render::present::{self, Rgb};
use render::stain_view::{Records, StainView};
use validation::chazy_scene::{self, Band, Cell, Scene};
use validation::classifier::{ChazyCfg, Final, Structure};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;
use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};

const RANGE: LRange = LRange {
    l_min: 0.3,
    l_max: 0.9,
};

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn scene(name: &str) -> Scene {
    chazy_scene::scene(name).unwrap_or_else(|e| panic!("{e}"))
}

/// Each sample's colour in `s` as drawn.
fn drawn(s: &Scene) -> Vec<Rgb> {
    let h = gpu();
    let image = s
        .render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    s.samples(&image)
}

/// The graph of source `source` into colour map `map`: the flat stain.
fn flat(source: &str, map: &str) -> StainGraph {
    flat_to(source, Occupant::Named(map.to_owned()))
}

/// The graph of source `source` into the colour map `map`.
fn flat_to(source: &str, map: Occupant) -> StainGraph {
    let mut g = StainGraph::new();
    let a = g
        .add(NodeKind::Source, Occupant::Named(source.to_owned()))
        .unwrap_or_else(|e| panic!("{e}"));
    let b = g.add(NodeKind::Map, map).unwrap_or_else(|e| panic!("{e}"));
    g.connect(a, b, 0).unwrap_or_else(|e| panic!("{e}"));
    g.connect(b, NodeId(0), 0).unwrap_or_else(|e| panic!("{e}"));
    g
}

fn flat_of(name: &str) -> StainGraph {
    if name == chazy_scene::NAMES[0] {
        flat("chazy_final", "chazy_final_motion")
    } else {
        flat("chazy_structure", "chazy_structure_map")
    }
}

// ── B has no hue ────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_no_hue(b: Rgb) {
    let chroma = |c: Rgb| {
        let [_, x, y] = present::linear_to_oklab(c);
        x.hypot(y)
    };
    let mut seen = vec![("as it is".to_owned(), chroma(b))];
    for (t, l) in [(0.0, 0.3), (0.5, 0.6), (1.0, 0.9)] {
        seen.push((format!("at L = {l}"), chroma(replace_l(RANGE, b, t))));
    }
    for (at, c) in seen {
        println!("chroma {at}: {c:.5} (≤ 0.009)");
        assert!(c <= 0.009, "chroma {c:.4} {at} is above 0.009");
    }
}

#[test]
fn chazy_b_no_hue() {
    check_no_hue(chazy::shipped(&FINAL).swatch(0, 0).linear);
}

negative_control!(
    chazy_b_no_hue,
    "H's cyan has a hue, well above the bound",
    expected = "is above 0.009",
    check_no_hue(present::srgb8([0x14, 0xbb, 0xc2]))
);

// ── the transient, recovered ────────────────────────────────────────────────────────────────────────────────────────

fn check_transient(graph: Option<StainGraph>) {
    let mut s = scene("chazy_final_energy");
    if let Some(g) = graph {
        s = chazy_scene::of(g, s.cells).unwrap_or_else(|e| panic!("{e}"));
    }
    let colours = drawn(&s);
    for (name, above) in [
        ("transient", true),
        ("B-so-far at rest", false),
        ("transient, one body far out", true),
        ("B-so-far, one body arriving", false),
    ] {
        let i = s
            .cells
            .iter()
            .position(|c| c.name == name)
            .unwrap_or_else(|| panic!("no cell {name}"));
        let f = s.fields(i);
        assert_eq!(f.final_motion, Final::B.code(), "{name} is not in class B");
        let l = present::linear_to_oklab(colours[i])[0];
        println!("{name}: q = {:.4}, L = {l:.4} (parabolic 0.6)", f.q);
        assert_eq!(
            l > 0.6,
            above,
            "{name} is on the wrong side of the parabolic middle: L = {l}"
        );
    }
}

#[test]
fn chazy_energy_recovers_transient() {
    check_transient(None);
}

negative_control!(
    chazy_energy_recovers_transient,
    "the flat seven-class stain draws a transient as it draws a bound system",
    expected = "transient is on the wrong side",
    check_transient(Some(flat("chazy_final", "chazy_final_motion")))
);

// ── every cell ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The drawn colours `colours` against each cell's class, row, hue and band; `name` the stain's.
fn check_cells(name: &str, colours: &[Rgb], flat: &[Rgb]) {
    let mut s = scene(name);
    let eps = ChazyCfg::<f64>::defaults().eps;
    let l_of = |q: f64| RANGE.l_min + (RANGE.l_max - RANGE.l_min) * q / (1.0 + q);
    let (lo, hi) = (l_of(1.0 - eps), l_of(1.0 + eps));
    for i in 0..s.cells.len() {
        let c: Cell = s.cells[i];
        let f = s.fields(i);
        assert_eq!(f.final_motion, c.class.code(), "{}: its class", c.name);
        if c.band == Band::Own {
            assert_eq!(
                colours[i], flat[i],
                "{name}, {}: relit, though it has no energy",
                c.name
            );
            continue;
        }
        assert_eq!(f.structure, c.row.code(), "{}: its row", c.name);
        let own = present::linear_to_oklab(chazy_scene::class_colour(name, &c, f));
        let [l, a, b] = present::linear_to_oklab(colours[i]);
        println!(
            "{name}, {}: q = {:.4}, L = {l:.4}, bands {lo:.4} and {hi:.4}",
            c.name, f.q
        );
        assert!(
            (a - own[1]).abs() <= 1e-4 && (b - own[2]).abs() <= 1e-4,
            "{name}, {}: its hue is not its class's",
            c.name
        );
        let band = if l < lo {
            Band::Dark
        } else if l > hi {
            Band::Light
        } else {
            Band::Mid
        };
        assert_eq!(band, c.band, "{name}, {}: L = {l}", c.name);
        assert!(
            c.row != Structure::Dispersal || band != Band::Dark,
            "a dispersal is dark"
        );
    }
}

fn check_every_cell(swap: bool) {
    for name in chazy_scene::NAMES {
        let s = scene(name);
        let plain =
            chazy_scene::of(flat_of(name), s.cells.clone()).unwrap_or_else(|e| panic!("{e}"));
        let (mut lit, unlit) = (drawn(&s), drawn(&plain));
        if swap {
            lit.clone_from(&unlit);
        }
        check_cells(name, &lit, &unlit);
    }
}

#[test]
fn chazy_energy_cells() {
    check_every_cell(false);
}

negative_control!(
    chazy_energy_cells,
    "the flat stains, their lightness the swatches', leave the bands",
    expected = "L = ",
    check_every_cell(true)
);

fn check_twin(of: &str) {
    for name in chazy_scene::NAMES {
        let want = chazy_scene::expected(if of.is_empty() { name } else { of })
            .unwrap_or_else(|e| panic!("{e}"));
        let mut worst = 0.0f64;
        for (g, w) in drawn(&scene(name)).iter().zip(&want) {
            for k in 0..3 {
                worst = worst.max((g[k] - w[k]).abs());
            }
        }
        println!("{name}: the picture is {worst:.2e} from its twin (≤ 1e-5)");
        assert!(worst <= 1e-5, "{name}: {worst:e} from its CPU twin");
    }
}

#[test]
fn chazy_energy_twin() {
    check_twin("");
}

negative_control!(
    chazy_energy_twin,
    "the final-motion picture is not the structure picture's twin",
    expected = "from its CPU twin",
    check_twin("chazy_structure_energy")
);

// ── the two value nodes ─────────────────────────────────────────────────────────────────────────────────────────────

/// The value node `node` at each `(q, state)`, from the shader.
fn values(node: &str, samples: &[(f32, u32)]) -> Vec<f32> {
    let named = |s: &str| assemble::Occupant::Named(s.to_owned());
    let stain = Stain::new(vec![
        Node {
            kind: Kind::Source,
            occupant: assemble::Occupant::Field("ftle".to_owned()),
            inputs: vec![],
        },
        Node {
            kind: Kind::Map,
            occupant: named(node),
            inputs: vec![Some(0)],
        },
        Node {
            kind: Kind::Out,
            occupant: assemble::Occupant::None,
            inputs: vec![Some(1)],
        },
    ])
    .unwrap_or_else(|e| panic!("{e}"));
    let fragment = assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let n = samples.len();
    let list = |f: &dyn Fn(&(f32, u32)) -> u32| {
        samples
            .iter()
            .map(|s| format!("{}u", f(s)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let module = format!(
        "{}\nvar<private> QS: array<u32, {n}> = array<u32, {n}>({});\n\
         var<private> STATES: array<u32, {n}> = array<u32, {n}>({});\n\
         @fragment\nfn qa(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    \
         var ctx: Ctx;\n    let i = u32(pos.x);\n    ctx.sample.ftle = bitcast<f32>(QS[i]);\n    \
         ctx.sample.state = STATES[i];\n    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}}\n",
        fragment.source,
        list(&|s| s.0.to_bits()),
        list(&|s| s.1)
    );
    let h = gpu();
    let kernel = h
        .fragment(&module, "qa", &[&[BindingKind::Uniform]], n as u32, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    let prelude = ledger::gen::prelude::uniform_words_with(0, present::canvas_background());
    kernel
        .draw(&[&[&prelude]])
        .unwrap_or_else(|e| panic!("{e}"))
        .iter()
        .map(|p| f32::from_bits(p[0]))
        .collect()
}

fn check_values(energy: fn(f32) -> f32) {
    let qs = [
        0.0,
        1e-40,
        0.5,
        1.0,
        2.0,
        1e30,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        f32::NAN,
    ];
    let samples: Vec<(f32, u32)> = qs
        .iter()
        .flat_map(|&q| (0..8).map(move |s| (q, s)))
        .collect();
    let (lit, has) = (
        values("chazy_energy", &samples),
        values("chazy_has_energy", &samples),
    );
    for (i, &(q, code)) in samples.iter().enumerate() {
        let state = display::State::from_code(code).expect("a state");
        let failed = code > 3;
        // The standard treatment draws a failed sample's value 0, whatever the node.
        let want = if failed { 0.0 } else { energy(q) };
        // A backend may flush a subnormal to 0.
        let flushed = q.is_subnormal() && lit[i] == 0.0;
        assert!(
            lit[i].to_bits() == want.to_bits() || flushed,
            "q = {q} in {state:?} draws the lightness {}, its twin {want}",
            lit[i]
        );
        assert_eq!(
            has[i],
            f32::from(u8::from(chazy::has_energy(state, q, false))),
            "q = {q} in {state:?}: whether it has an energy"
        );
    }
}

#[test]
fn chazy_energy_values() {
    check_values(chazy::energy);
}

negative_control!(
    chazy_energy_values,
    "a lightness that is q clamped to 1 is another curve",
    expected = "its twin",
    check_values(|q| q.clamp(0.0, 1.0))
);

// ── records with no lane ────────────────────────────────────────────────────────────────────────────────────────────

/// The library's energy stains and the three flat ones over the scene's records, whose lane is `given` or none.
fn check_unmeasured(given: bool) {
    let h = gpu();
    let mut graphs: Vec<(String, StainGraph)> = chazy_scene::NAMES
        .iter()
        .map(|n| ((*n).to_owned(), scene(n).graph))
        .collect();
    for (source, map) in [
        ("chazy_final", "chazy_final_motion"),
        ("chazy_status", "chazy_status_map"),
        ("chazy_structure", "chazy_structure_map"),
    ] {
        graphs.push((map.to_owned(), flat(source, map)));
    }
    let s = scene(chazy_scene::NAMES[0]);
    let bytes = s.set.bytes();
    let n = s.cells.len() as u32;
    let code = |c: Rgb| c.map(render::colour::outcome::encode8);
    let styles = [
        code(present::not_yet().map(f64::from)),
        code(present::not_yet_dot().map(f64::from)),
    ];
    for (name, g) in graphs {
        let mut v = StainView::new(
            h.device(),
            h.queue(),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            [n, 1],
            Records {
                simstate: &bytes.simstate,
                word: &bytes.word,
                ic: &bytes.ic,
                steps: None,
            },
            Tier::FULL,
            FrameInputs {
                ensemble: 0,
                ensemble_spread: 0.0,
                masses: [1.0 / 3.0; 3],
                dt_macro: 0.01,
                delta_0: 1e-6,
                n_renorm: 16,
                horizon_steps: 1000,
                delta_sync: 0.125,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        if given {
            let measured = (0..n).map(|_| {
                Some(render::chazy_lane::Chazy {
                    final_motion: 0,
                    status: 0,
                    structure: 0,
                    q: 0.0,
                    decided: render::chazy_lane::Decided::NotMeasured,
                    changed: None,
                })
            });
            v.set_chazy(&render::chazy_lane::bytes(measured))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let canonical = g.canonical().unwrap_or_else(|e| panic!("{e}"));
        let keys: Vec<NodeKey> = (0..canonical.stain().nodes().len() as u64).collect();
        v.set_stain(canonical.stain(), &keys)
            .unwrap_or_else(|e| panic!("{e}"));
        v.wait();
        assert!(v.errors().is_empty(), "{name}: {:?}", v.errors());
        for (key, node) in keys.iter().zip(&canonical.nodes) {
            for (p, value) in &node.params {
                v.set_param(*key, p, value)
                    .unwrap_or_else(|e| panic!("{e}"));
            }
        }
        let image = v.render(n, 1).unwrap_or_else(|e| panic!("{e}"));
        for (i, c) in s.cells.iter().enumerate() {
            let at = &image.bytes[4 * i..4 * i + 3];
            let ok = match c.name {
                "collision" => at == [0xda, 0x85, 0xb6],
                "sim_failed" => at == present::PRESENT_INVALID_SRGB8,
                "decode_failed" => at == present::CANVAS_BACKGROUND_SRGB8,
                _ => styles.iter().any(|s| at == s),
            };
            assert!(ok, "{name}, {}: unmeasured, it draws {at:02X?}", c.name);
        }
    }
}

#[test]
fn chazy_unmeasured() {
    check_unmeasured(false);
}

negative_control!(
    chazy_unmeasured,
    "a lane that reads unmeasured samples as class 0 at rest draws a flat dark field",
    expected = "unmeasured, it draws",
    check_unmeasured(true)
);

// ── two lanes ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A colour that is red where the sample's steps are 1 and green where its `q` is, over records whose steps and `q` are
/// 0 or 1 by turns; `at` the sample whose values each is held to.
fn check_both_lanes(at: fn(u32) -> u32) {
    const READS_BOTH: &str = "fn colour(ctx: Ctx) -> vec3<f32> {\n    handles_validity();\n    \
         return vec3<f32>(interval_steps(), chazy_read().q, 0.0);\n}\n";
    let h = gpu();
    let s = scene(chazy_scene::NAMES[0]);
    let bytes = s.set.bytes();
    let n = s.cells.len() as u32;
    let steps: Vec<u8> = (0..n).flat_map(|i| (i % 2).to_le_bytes()).collect();
    let q = |i: u32| (i / 2) % 2;
    let mut v = StainView::new(
        h.device(),
        h.queue(),
        wgpu::TextureFormat::Rgba8UnormSrgb,
        [n, 1],
        Records {
            simstate: &bytes.simstate,
            word: &bytes.word,
            ic: &bytes.ic,
            steps: Some(&steps),
        },
        Tier::FULL,
        FrameInputs {
            ensemble: 0,
            ensemble_spread: 0.0,
            masses: [1.0 / 3.0; 3],
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            delta_sync: 0.125,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let lane = (0..n).map(|i| {
        Some(render::chazy_lane::Chazy {
            final_motion: 0,
            status: 0,
            structure: 0,
            q: q(i) as f32,
            decided: render::chazy_lane::Decided::NotMeasured,
            changed: None,
        })
    });
    v.set_chazy(&render::chazy_lane::bytes(lane))
        .unwrap_or_else(|e| panic!("{e}"));
    let g = flat_to("chazy_final", Occupant::Custom(READS_BOTH.to_owned()));
    let canonical = g.canonical().unwrap_or_else(|e| panic!("{e}"));
    let keys: Vec<NodeKey> = (0..canonical.stain().nodes().len() as u64).collect();
    v.set_stain(canonical.stain(), &keys)
        .unwrap_or_else(|e| panic!("{e}"));
    v.wait();
    assert!(v.errors().is_empty(), "{:?}", v.errors());
    let image = v.render(n, 1).unwrap_or_else(|e| panic!("{e}"));
    for i in 0..n {
        let got = &image.bytes[4 * i as usize..4 * i as usize + 3];
        let want = [at(i) % 2, q(at(i)), 0].map(|b| 255 * b as u8);
        assert_eq!(got, want, "sample {i} draws another's lanes");
    }
}

#[test]
fn both_lanes_in_one_stain() {
    check_both_lanes(|i| i);
}

negative_control!(
    both_lanes_in_one_stain,
    "each sample held to its neighbour's lanes",
    expected = "draws another's lanes",
    check_both_lanes(|i| i + 1)
);
