//! Every preset the engine builds, pinned by the code it assembles to: a preset that becomes a whole-graph payload
//! must draw bit for bit as before, so its canonical text and both keys may not move. The pin is a file, one line per
//! preset (`tests/data/preset_pins.txt`); set `BLESS_PRESET_PINS=1` to write it, which a change to a pin must justify.
//! The code's hash is of its text with naga's numbered phi names renumbered in order of first use
//! (`render::naga_names`): a kernel re-emit renumbers them and changes no preset's code.
//!
//! Canonical text, not `Occupant` equality: a custom holding the zero source and the shipped `zero` are two values and
//! one piece of code.

use engine::contract::stain::assembled::{assemble, Tier};
use engine::presets::{self, CoordinateMode};
use engine::stain::StainGraph;
use engine::structural;
use validation::golden_scene::{render_stain, row_scene, scene, showcase, Colouring, Scene};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The hash of a preset's assembled code, naga's phi names renumbered in order of first use.
fn code_hash(code: &str) -> String {
    engine::contract::stain::saved::hash(&render::naga_names::canonical(code))
}

fn line(name: &str, g: &StainGraph) -> String {
    let c = g.canonical().unwrap_or_else(|e| panic!("{name}: {e}"));
    let text = c.render_text();
    let code = assemble(g, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    format!(
        "{name} fragment_key={:016x} render_key={:016x} text_hash={} code_hash={}",
        c.fragment_key(),
        c.render_key(),
        engine::contract::stain::saved::hash(&text),
        code_hash(&code.pipeline),
    )
}

/// Every preset today's code builds, by name.
fn graphs() -> Vec<(String, StainGraph)> {
    let mut out: Vec<(String, StainGraph)> = Vec::new();
    let mut push = |name: String, g: Result<StainGraph, engine::stain::GraphError>| {
        out.push((name.clone(), g.unwrap_or_else(|e| panic!("{name}: {e}"))));
    };
    push("outcome".into(), presets::outcome());
    push("uv_screen".into(), presets::uv_screen());
    push("uv_quad".into(), presets::uv_quad());
    push(
        "coordinate_uv".into(),
        presets::coordinate_view(CoordinateMode::Uv),
    );
    push(
        "coordinate_delta".into(),
        presets::coordinate_view(CoordinateMode::Delta),
    );
    for id in structural::VIEWS {
        push(format!("structural/{id}"), structural::view(id));
    }
    for e in engine::contract::stain::assembled::library().unwrap_or_else(|e| panic!("{e}")) {
        if let Some(g) = e.graph {
            push(format!("library/{}", e.id), Ok(g));
        }
    }
    for p in engine::contract::stain::preset::library().unwrap_or_else(|e| panic!("{e}")) {
        out.push((format!("file/{}", p.id), p.graph));
    }
    out
}

fn pins() -> String {
    let mut s: String = graphs().iter().map(|(n, g)| line(n, g) + "\n").collect();
    s.insert_str(0, "# One line per preset: its keys and the hashes of its canonical text and its assembled code.\n");
    s
}

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/preset_pins.txt");

#[test]
fn preset_pins_hold() {
    let now = pins();
    if std::env::var_os("BLESS_PRESET_PINS").is_some() {
        std::fs::write(FILE, &now).expect("write the pins");
        return;
    }
    let stored = std::fs::read_to_string(FILE).expect("the pin file");
    for (a, b) in stored.lines().zip(now.lines()) {
        assert_eq!(a, b, "a preset's code moved");
    }
    assert_eq!(
        stored.lines().count(),
        now.lines().count(),
        "a preset was added or lost"
    );
}

negative_control!(
    preset_pins_hold,
    "a preset whose graph has one parameter changed no longer matches its pin",
    expected = "a preset's code moved",
    {
        // Another view is not the view that was pinned.
        let g = structural::view("s_depth").expect("a view");
        let stored = std::fs::read_to_string(FILE).expect("the pin file");
        let pinned = stored
            .lines()
            .find(|l| l.starts_with("structural/s_state "))
            .expect("the view's pin");
        assert_eq!(
            pinned,
            line("structural/s_state", &g),
            "a preset's code moved"
        );
    }
);

/// Whether the outcome preset's code, its phi names renumbered as a kernel re-emit renumbers them, keeps its hash,
/// `hash` hashing.
fn check_renumbering_keeps(hash: fn(&str) -> String) {
    let g = presets::outcome().expect("outcome");
    let code = assemble(&g, Tier::FULL).expect("the code").pipeline;
    // Every `phi_N_` becomes `phi_9N_`: one new number per name, none shared.
    let renumbered = code.replace("phi_", "phi_9");
    assert_ne!(
        renumbered, code,
        "the outcome preset's code holds no phi name"
    );
    assert_eq!(
        hash(&renumbered),
        hash(&code),
        "renumbering naga's phi names moved the code hash"
    );
}

#[test]
fn renumbering_naga_phi_names_keeps_the_code_hash() {
    check_renumbering_keeps(code_hash);
}

negative_control!(
    renumbering_naga_phi_names_keeps_the_code_hash,
    "the hash of the code as written, the phi names left as naga numbered them",
    expected = "renumbering naga's phi names moved the code hash",
    check_renumbering_keeps(engine::contract::stain::saved::hash)
);

// ── The pictures ─────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass criteria, written before the runs: each preset drawn over each reference payload gives the image its pin holds.
// A preset whose maths is unchanged by a rebuild draws bit for bit as pinned (`Class::Bitwise`, the whole image's
// hash); a preset whose maths moved is listed in `class` with the largest OKLab distance, over the pinned pixels, it
// may be from the pin, and the run reports the distance it measured. A control: a preset with one parameter changed
// draws other than its pin.

/// How a preset's picture is held to its pin.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Bitwise,
    /// Within this OKLab distance at every pinned pixel.
    OkLab(f64),
}

/// The presets held to an OKLab distance instead of bit for bit, each with the distance its rebuild may move a pixel by.
const TOLERANT: &[(&str, f64)] = &[];

/// The class of the preset `name`: bitwise unless `TOLERANT` says otherwise.
fn class(name: &str) -> Class {
    TOLERANT
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(Class::Bitwise, |&(_, limit)| Class::OkLab(limit))
}

/// The reference payloads: eight samples filling the showcase payload's fields in two orders, and the outcome
/// scene's samples, one per state and detail.
fn payloads() -> Vec<(&'static str, Scene)> {
    let mut a = row_scene("showcase", 8, Colouring::View("state")).expect("a row");
    showcase(&mut a.set, 0);
    let mut b = row_scene("showcase_nudged", 8, Colouring::View("state")).expect("a row");
    showcase(&mut b.set, 7);
    vec![
        ("showcase", a),
        ("showcase_nudged", b),
        ("outcome", scene("outcome").expect("the outcome scene")),
    ]
}

/// The pixels a picture's pin keeps: every fifth column of every third row, so a pattern repeating over 8 or 4 pixels
/// is met at every phase.
fn kept(width: usize, height: usize) -> Vec<usize> {
    (0..height)
        .step_by(3)
        .flat_map(|y| (0..width).step_by(5).map(move |x| y * width + x))
        .collect()
}

/// One preset drawn on one payload: the hash of every pixel's bits and the kept pixels' channels.
fn picture(gpu: &GpuHarness, g: &StainGraph, payload: &Scene) -> (u64, Vec<[f32; 4]>) {
    let c = g.canonical().expect("the canonical form");
    let image = render_stain(
        gpu.device(),
        gpu.queue(),
        c.stain(),
        &payload.set,
        &payload.context,
        &|node, name| c.nodes[node].params.get(name).cloned(),
    )
    .expect("the draw");
    let bytes: Vec<u8> = image
        .iter()
        .flat_map(|p| p.iter().flat_map(|v| v.to_bits().to_le_bytes()))
        .collect();
    let (w, h) = payload.size();
    let keep = kept(w as usize, h as usize);
    (
        ledger::version::fnv1a64(&bytes),
        keep.iter().map(|&i| image[i]).collect(),
    )
}

fn picture_line(
    gpu: &GpuHarness,
    name: &str,
    g: &StainGraph,
    label: &str,
    payload: &Scene,
) -> String {
    let (hash, kept) = picture(gpu, g, payload);
    let px: Vec<String> = kept
        .iter()
        .map(|p| {
            p.iter()
                .map(|v| format!("{:08x}", v.to_bits()))
                .collect::<Vec<_>>()
                .join("")
        })
        .collect();
    format!("{name} {label} hash={hash:016x} {}", px.join(","))
}

/// The parts the presets are drawn in, a test each: each preset is pipelines to compile, and in one test they take most
/// of what a balanced CI shard does.
const PARTS: usize = 4;

/// The presets part `part` draws: one in [`PARTS`] of `all`.
fn part_of<T>(all: Vec<T>, part: usize) -> Vec<T> {
    all.into_iter().skip(part).step_by(PARTS).collect()
}

/// The lines of `graphs`, one per payload.
fn picture_lines(graphs: &[(String, StainGraph)]) -> Vec<String> {
    let gpu = GpuHarness::new().expect("a GPU device");
    let payloads = payloads();
    graphs
        .iter()
        .flat_map(|(name, g)| {
            payloads
                .iter()
                .map(|(label, payload)| picture_line(&gpu, name, g, label, payload))
                .collect::<Vec<_>>()
        })
        .collect()
}

const PICTURES_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/preset_pictures.txt"
);

/// OKLab distance between two linear-RGB pixels (the shared colour-space maths).
fn oklab_distance(a: [f32; 4], b: [f32; 4]) -> f64 {
    let lab = |p: [f32; 4]| {
        render::colour::space::linear_to_oklab([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
    };
    let (x, y) = (lab(a), lab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}

fn parse_pixels(text: &str) -> Vec<[f32; 4]> {
    text.split(',')
        .map(|p| {
            let ch = |k: usize| {
                f32::from_bits(u32::from_str_radix(&p[8 * k..8 * k + 8], 16).expect("hex"))
            };
            [ch(0), ch(1), ch(2), ch(3)]
        })
        .collect()
}

/// Whether `line` holds to `pinned`, and the largest OKLab distance measured.
fn holds(line: &str, pinned: &str) -> (bool, f64) {
    let name = line.split(' ').next().unwrap_or_default();
    let (hash_a, px_a) = line.rsplit_once(' ').map_or(("", ""), |(h, p)| (h, p));
    let (hash_b, px_b) = pinned.rsplit_once(' ').map_or(("", ""), |(h, p)| (h, p));
    let worst = parse_pixels(px_a)
        .into_iter()
        .zip(parse_pixels(px_b))
        .map(|(a, b)| oklab_distance(a, b))
        .fold(0.0, f64::max);
    match class(name) {
        Class::Bitwise => (hash_a == hash_b && px_a == px_b, worst),
        Class::OkLab(limit) => (worst <= limit, worst),
    }
}

/// The presets of part `part` draw what the pins hold. Set `BLESS_PRESET_PINS=1` and part 0 writes every part's.
fn check_pictures_hold(part: usize) {
    let all = graphs();
    if std::env::var_os("BLESS_PRESET_PINS").is_some() {
        if part == 0 {
            let head = "# One line per preset and payload: the hash of the image's bits, then the kept pixels' RGBA bits.";
            let text = format!("{head}\n{}\n", picture_lines(&all).join("\n"));
            std::fs::write(PICTURES_FILE, text).expect("write the pictures");
        }
        return;
    }
    let stored = std::fs::read_to_string(PICTURES_FILE).expect("the pictures file");
    assert_eq!(
        stored.lines().skip(1).count(),
        all.len() * payloads().len(),
        "a preset was added or lost"
    );
    check_pinned(&stored, picture_lines(&part_of(all, part)));
}

/// Each of `lines` holds to its line of `stored`. Every line that differs is printed whole, so a backend's pictures can
/// be re-pinned from its log: the pins are bitwise, and each backend draws its own bits.
fn check_pinned(stored: &str, lines: Vec<String>) {
    let pinned: std::collections::HashMap<String, &str> = stored
        .lines()
        .skip(1)
        .map(|l| (l.split(' ').take(2).collect::<Vec<_>>().join(" "), l))
        .collect();
    let mut moved = Vec::new();
    for a in lines {
        let name = a.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let held = pinned.get(&name).map(|b| holds(&a, b));
        if held.is_none_or(|(ok, _)| !ok) {
            eprintln!("PICTURE {a}");
            moved.push((name, held.map(|(_, worst)| worst)));
        }
    }
    if let Some((name, worst)) = moved.first() {
        panic!(
            "a preset's picture moved: {name} (largest OKLab distance {worst:?}), and {} more",
            moved.len() - 1
        );
    }
}

/// `parts` are every preset once.
fn check_picture_parts(parts: &[usize]) {
    let all: Vec<String> = graphs().into_iter().map(|(name, _)| name).collect();
    let mut drawn: Vec<String> = parts
        .iter()
        .flat_map(|&p| part_of(all.clone(), p))
        .collect();
    let mut all = all;
    drawn.sort();
    all.sort();
    assert_eq!(drawn, all, "the parts aren't every preset once");
}

/// Part `part`'s first preset drawn as its second, held to the first's pins.
#[cfg(feature = "controls")]
fn check_swapped_picture(part: usize) {
    let mut some = part_of(graphs(), part).into_iter();
    let (name, _) = some.next().expect("a preset");
    let (_, other) = some.next().expect("another preset");
    let stored = std::fs::read_to_string(PICTURES_FILE).expect("the pictures file");
    check_pinned(&stored, picture_lines(&[(name, other)]));
}

/// The parts' tests, and the check that they are all of them.
macro_rules! parts {
    ($($name:ident = $part:literal),+) => {
        $(
            #[test]
            fn $name() {
                check_pictures_hold($part);
            }

            negative_control!(
                $name,
                "the part's first preset drawn as its second",
                expected = "a preset's picture moved",
                check_swapped_picture($part)
            );
        )+

        #[test]
        fn the_picture_parts_are_every_preset_once() {
            check_picture_parts(&[$($part),+]);
        }

        negative_control!(
            the_picture_parts_are_every_preset_once,
            "a part no test draws",
            expected = "the parts aren't every preset once",
            check_picture_parts(&[$($part),+][1..])
        );
    };
}

parts!(
    preset_pictures_hold_0 = 0,
    preset_pictures_hold_1 = 1,
    preset_pictures_hold_2 = 2,
    preset_pictures_hold_3 = 3
);
