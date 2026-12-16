//! The colour-independence check (pitfalls §1.2 (c); REQ-VAL-012; TASK-M1-14): one fixture slice, from one payload,
//! rendered in event, greyscale and hue modes (colour_composition §4.1; REQ-COL-067, REQ-COL-068), has one edge map in
//! all three (debug_tooling_plan §G, "The edge map"; REQ-VAL-182), so a structure that survives every mode is the
//! physics's, not the colouring's:
//! - the three modes' edge maps agree, and are the field's own class boundaries; a payload perturbed between modes
//!   fails (`colour_independence_edge_maps_agree`);
//! - each mode is the one §4.1 defines: event the outcome palette, greyscale the None-colour row `OKLab(L = B, 0, 0)`
//!   at `B = (r + ½)/K`, hue the hue wheel at `t = r/K` with the brightness None, `K = 9` ranked as R-448 ranks the
//!   outcome class, `running` and `sim_failed` at rank 0 (R-446), and a forbidden or `decode_failed` sample the canvas
//!   background in every mode (R-467, R-511) (`colour_independence_modes_are_the_defined_ones`);
//! - the map is taken on the render, so a mode that gives two classes one colour loses their edge and fails
//!   (`colour_independence_a_merging_mode_fails`).
//!
//! The slice is eight by eight samples, one quad each, each tile 8 px: a bounded dome ringed by collision and escape
//! basins, wedges of triple outcomes, a band of collisions at t = 0 in their pair's class (R-445), a `decode_failed`
//! corner, blank (R-511), a 2 × 2 block of `sim_failed` samples and a pair of running ones, both in the bounded /
//! nothing yet class (R-446), and a block of samples in a forbidden chart region, blank (R-467). The renders take a
//! background of this file's own, [`BG`], apart from every class in every mode. The modes are
//! `support/outcome_modes.rs`'s.
//! Each test registers its negative control (R-176).

use std::collections::BTreeSet;

use render::assemble::Occupant;
use render::bind::Context;
use render::present::{self, Rgb};
use render::raster::Grid;
use validation::golden_scene::{render_stain_with, Inputs, STATE_DECODE_FAILED, STATE_SIM_FAILED};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::synthetic::Synthetic;

use super::outcome_modes as modes;
use modes::{event, greyscale, hue, hue_colour, stain, Mode, K};

/// The slice's side in samples, and each tile's side in pixels.
const SIDE: u32 = 8;
const TILE: u32 = 8;

/// The edge detector's threshold in OKLab (debug_tooling_plan §G): in the gap between the render's float error and the
/// least distance a mode puts between two appearances.
const TAU: f64 = 0.01;

/// The canvas background the renders take, linear RGB: a value of this file's own, exact in f32 and over 5τ in OKLab
/// from every class in every mode, so the blank samples are a class of their own.
const BG: [f32; 3] = [0.25, 0.125, 0.0625];

/// The slice, rows from the top: each character a sample, `b` bounded; `1`, `2`, `3` the collisions of pair 2 (shown
/// collision 1–2), 1 (1–3) and 0 (2–3); `o` a collision of pair 0 at t = 0, class `3`'s (R-445); `t` a triple
/// collision; `y`, `m`, `c` the escapes of body 0, 1 and 2 (shown body 1, 2, 3); `j` a triple ejection; `d`
/// `decode_failed`, blank (R-511); `R` running and `F` `sim_failed`, class `b`'s (R-446); `X` a `decode_failed` sample
/// in a forbidden chart region, blank (R-467). The bounded dome meets the triple ejection, ranked first and last, which a hue at
/// `r/(K − 1)` would give one colour.
const SLICE: [&str; 8] = [
    "yyymmmcc", "yy11mmcc", "y1bbbjmc", "22bbbjtc", "22bbRRt3", "oo2FF333", "oXXFF3cc", "dXXyymmc",
];

/// A sample's payload `(state, detail, t_end_step)`, whether its chart point is forbidden, and its class: its rank in
/// the outcome field (colour_composition §4.1, R-448: bounded / nothing yet 0; collision 1–2, 1–3, 2–3; triple
/// collision; escape body 1, 2, 3; triple ejection 8), `None` for a blank sample, `decode_failed` or forbidden.
fn class(c: char) -> ((u32, u32, u32), bool, Option<u32>) {
    let valid = |p, r| (p, false, Some(r));
    match c {
        'b' => valid((1, 0, 1000), 0),
        '1' => valid((2, 2, 40), 1),
        '2' => valid((2, 1, 40), 2),
        '3' => valid((2, 0, 40), 3),
        'o' => valid((2, 0, 0), 3),
        't' => valid((2, 3, 40), 4),
        'y' => valid((0, 0, 120), 5),
        'm' => valid((0, 1, 120), 6),
        'c' => valid((0, 2, 120), 7),
        'j' => valid((0, 3, 120), 8),
        'd' => ((STATE_DECODE_FAILED, 1, 0), false, None),
        'R' => valid((3, 0, 20), 0),
        'F' => valid((STATE_SIM_FAILED, 0, 40), 0),
        'X' => ((STATE_DECODE_FAILED, 1, 0), true, None),
        other => panic!("no class `{other}`"),
    }
}

/// The class of the tile in column `x`, row `y` from the top, of `slice`.
fn at(slice: &[&str; 8], x: u32, y: u32) -> char {
    slice[y as usize].as_bytes()[x as usize] as char
}

fn grid() -> Grid {
    Grid::new([SIDE, SIDE], 1, 0, TILE).expect("the slice's grid")
}

/// The sample whose tile is column `x`, row `y` from the top.
fn sample_at(x: u32, y: u32) -> u32 {
    grid().cell(x * TILE + TILE / 2, y * TILE + TILE / 2).sample
}

/// The payload of `slice`: each sample its class's `state`, `detail` and `t_end_step`, and its chart classification.
fn payload(slice: &[&str; 8]) -> Synthetic {
    let mut set = Synthetic::flat(grid(), 3);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let ((state, detail, t), forbidden, _) = class(at(slice, x, y));
            let i = sample_at(x, y);
            set.sample(i).state(state).detail(detail).times(t, 0);
            set.set_forbidden(i, forbidden);
        }
    }
    set
}

fn context() -> Context {
    Context {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        z: [0.0; 8],
        grid: grid(),
        chart_id: 0,
        time: 0.0,
        ensemble_spread: 0.0,
        out_of_chart: false,
        valid_sample_count: 1,
        delta_sync: 0.125,
    }
}

/// `slice` rendered in `mode`: each pixel's OKLab, rows from the top.
fn render(h: &GpuHarness, slice: &[&str; 8], mode: &Mode) -> Vec<Rgb> {
    render_stain_with(
        h.device(),
        h.queue(),
        &stain(mode),
        &payload(slice),
        &context(),
        &|_, _| None,
        Inputs {
            background: BG,
            ..Inputs::default()
        },
    )
    .unwrap_or_else(|e| panic!("{}: {e}", mode.name))
    .pixels
    .into_iter()
    .map(|p| present::linear_to_oklab([p[0], p[1], p[2]].map(f64::from)))
    .collect()
}

/// The largest OKLab distance between the tiles `a` and `b`, pixel by pixel at the same place in each.
fn tile_distance(lab: &[Rgb], a: (u32, u32), b: (u32, u32)) -> f64 {
    let width = SIDE * TILE;
    let px =
        |(x, y): (u32, u32), u: u32, v: u32| lab[((y * TILE + v) * width + x * TILE + u) as usize];
    let mut most = 0.0f64;
    for v in 0..TILE {
        for u in 0..TILE {
            let (p, q) = (px(a, u, v), px(b, u, v));
            let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            most = most.max(d);
        }
    }
    most
}

/// An edge: two tiles that share a side, `(column, row)` from the top left, the first before the second.
type Edge = ((u32, u32), (u32, u32));

/// Every pair of tiles that share a side.
fn neighbours() -> Vec<Edge> {
    let mut out = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            if x + 1 < SIDE {
                out.push(((x, y), (x + 1, y)));
            }
            if y + 1 < SIDE {
                out.push(((x, y), (x, y + 1)));
            }
        }
    }
    out
}

/// The edge map of a render (debug_tooling_plan §G): the adjacent tiles whose appearances differ by more than τ.
fn edge_map(lab: &[Rgb]) -> BTreeSet<Edge> {
    neighbours()
        .into_iter()
        .filter(|&(a, b)| tile_distance(lab, a, b) > TAU)
        .collect()
}

/// The class boundaries of `slice`: the adjacent tiles of two classes, the blank samples a class of their own.
fn boundaries(slice: &[&str; 8]) -> BTreeSet<Edge> {
    let kind = |x, y| class(at(slice, x, y)).2;
    neighbours()
        .into_iter()
        .filter(|&((ax, ay), (bx, by))| kind(ax, ay) != kind(bx, by))
        .collect()
}

/// Checks the gap τ sits in on `mode`'s render `lab` (debug_tooling_plan §G), from the render alone: every two adjacent
/// tiles differ by under 10⁻⁵, the render's float error, or by over 5τ, and there are some of each.
fn check_gap(mode: &str, lab: &[Rgb]) {
    let (mut alike, mut apart) = (0, 0);
    for (a, b) in neighbours() {
        let d = tile_distance(lab, a, b);
        if d < 1e-5 {
            alike += 1;
        } else if d > 5.0 * TAU {
            apart += 1;
        } else {
            panic!("{mode}: tiles {a:?} and {b:?} differ by {d}, inside the gap around τ = {TAU}");
        }
    }
    assert!(
        alike > 0 && apart > 0,
        "{mode}: {alike} adjacent pairs alike and {apart} apart; the gap is not measured"
    );
}

/// Checks that the edge maps of `renders`, each a mode's name and its render, agree, the gap measured on each first,
/// and are `slice`'s class boundaries.
fn check_agree(slice: &[&str; 8], renders: &[(&str, Vec<Rgb>)]) {
    for (mode, lab) in renders {
        check_gap(mode, lab);
    }
    let (first, base) = (renders[0].0, edge_map(&renders[0].1));
    for (mode, lab) in renders {
        if let Some(e) = base.symmetric_difference(&edge_map(lab)).next() {
            panic!("the edge maps differ: {first} and {mode} disagree at the tiles {e:?}");
        }
    }
    assert_eq!(
        base,
        boundaries(slice),
        "the edge map is not the slice's class boundaries"
    );
}

#[test]
fn colour_independence_edge_maps_agree() {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let renders: Vec<(&str, Vec<Rgb>)> = [event(), greyscale(), hue()]
        .iter()
        .map(|m| (m.name, render(&h, &SLICE, m)))
        .collect();
    check_agree(&SLICE, &renders);
}

negative_control!(
    colour_independence_edge_maps_agree,
    "the greyscale render made from a payload perturbed between modes",
    expected = "the edge maps differ",
    {
        // The slice with the escape at column 1, row 0 turned to body 1's, which moves the boundary between them.
        let perturbed = [
            "ymymmmcc", "yy11mmcc", "y1bbbjmc", "22bbbjtc", "22bbRRt3", "oo2FF333", "oXXFF3cc",
            "dXXyymmc",
        ];
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let renders = vec![
            ("event", render(&h, &SLICE, &event())),
            ("greyscale", render(&h, &perturbed, &greyscale())),
            ("hue", render(&h, &SLICE, &hue())),
        ];
        check_agree(&SLICE, &renders);
    }
);

/// What `mode` draws at pixel `(px, py)` of a tile of class `c`, by colour_composition §4.1 and §1.4, linear RGB: a
/// blank sample the background [`BG`] in every mode; event mode the outcome palette's swatch of the class's rank, which is its
/// index in `SWATCHES` (R-448); greyscale and hue mode the rank's lightness and hue.
fn defined(mode: &str, c: char) -> Rgb {
    let Some(r) = class(c).2 else {
        return BG.map(f64::from);
    };
    match mode {
        "greyscale" => present::ramp_grey((f64::from(r) + 0.5) / f64::from(K)),
        "hue" => present::hue_wheel(f64::from(r) / f64::from(K)),
        _ => present::srgb8(render::colour::outcome::SWATCHES[r as usize].srgb8),
    }
}

/// Checks that every pixel of `mode`'s render `lab` is within 10⁻⁴ in OKLab of what §4.1 defines for its class.
fn check_defined(mode: &str, lab: &[Rgb]) {
    let width = SIDE * TILE;
    for (k, got) in lab.iter().enumerate() {
        let (px, py) = (k as u32 % width, k as u32 / width);
        let c = at(&SLICE, px / TILE, py / TILE);
        let want = present::linear_to_oklab(defined(mode, c));
        let d = (0..3)
            .map(|i| (got[i] - want[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(
            d < 1e-4,
            "{mode}: pixel ({px}, {py}), class `{c}`, is {got:?} in OKLab, {d} from the defined {want:?}"
        );
    }
}

#[test]
fn colour_independence_modes_are_the_defined_ones() {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for mode in [event(), greyscale(), hue()] {
        check_defined(mode.name, &render(&h, &SLICE, &mode));
    }
}

negative_control!(
    colour_independence_modes_are_the_defined_ones,
    "greyscale under Multiply, white · B, is not OKLab(L = B, 0, 0)",
    expected = "from the defined",
    {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let multiply = Mode {
            combiner: "multiply",
            ..greyscale()
        };
        check_defined("greyscale", &render(&h, &SLICE, &multiply));
    }
);

/// Checks that the edge map of a hue at `t = r/turns` disagrees with event mode's, naming a pair of tiles.
fn check_merging(turns: u32) {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let merging = Mode {
        name: "merging hue",
        colour: Occupant::Custom(hue_colour(turns)),
        ..hue()
    };
    let (a, b) = (
        edge_map(&render(&h, &SLICE, &event())),
        edge_map(&render(&h, &SLICE, &merging)),
    );
    let lost: Vec<&Edge> = a.difference(&b).collect();
    assert!(
        !lost.is_empty(),
        "the hue at r/{turns} keeps every edge of event mode"
    );
    for &&((ax, ay), (bx, by)) in &lost {
        let pair = [at(&SLICE, ax, ay), at(&SLICE, bx, by)];
        let mut ranks = pair.map(|c| class(c).2);
        ranks.sort();
        assert!(
            ranks == [Some(0), Some(K - 1)],
            "the hue at r/{turns} loses the edge between `{}` and `{}`",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn colour_independence_a_merging_mode_fails() {
    // At `t = r/(K − 1)` the bounded / nothing yet class, rank 0, and the triple ejection, rank 8, are one hue: their
    // edges are lost.
    check_merging(K - 1);
}

negative_control!(
    colour_independence_a_merging_mode_fails,
    "hue mode itself, t = r/K, keeps every edge",
    expected = "keeps every edge of event mode",
    check_merging(K)
);

mod colour_independence_ranked {
    use std::collections::BTreeSet;

    use render::assemble::{Kind, Node, Occupant, Stain};
    use render::bind::Context;
    use render::present::{self, Rgb};
    use render::raster::Grid;
    use render::registry::ZERO_SOURCE;
    use validation::golden_scene::render_stain;
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    const COLS: u32 = 16;
    const ROWS: u32 = 8;
    const TILE: u32 = 8;
    /// colour composition §4.1: the outcome field's nine classes.
    const K: u32 = 9;
    /// debug tooling plan §G: the detector's threshold, and the float error it sits above.
    const TAU: f64 = 0.01;
    const FLOAT_ERROR: f64 = 1e-5;

    /// A tile's content: a class of rank `0..K` (§4.1's ranking), or a sample that is no physical outcome.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Cell {
        Class(u32),
        /// `running`.
        Running,
        /// `sim_failed`.
        Failed,
        /// `decode_failed`.
        DecodeFailed,
        /// A reserved state code, 6 or 7.
        Reserved(u32),
    }

    /// The appearance of a `decode_failed` tile: the canvas background, no class.
    const BLANK: u32 = K;

    /// What a tile shows, by §4.1 ("What every mode keeps") as the requirements change it: its class, `running`,
    /// `sim_failed` and the reserved codes being the bounded / nothing yet class, rank 0; `decode_failed` the canvas
    /// background, [`BLANK`].
    fn appearance(c: Cell) -> u32 {
        match c {
            Cell::Class(r) => r,
            Cell::Running | Cell::Failed | Cell::Reserved(_) => 0,
            Cell::DecodeFailed => BLANK,
        }
    }

    /// The canvas background the harness records, 8-bit sRGB.
    fn background8() -> [u8; 3] {
        validation::golden_scene::BACKGROUND
    }

    /// The closing post of greyscale and hue mode as the requirement has it: a `decode_failed` sample draws the canvas
    /// background, every other colour passed on.
    const BLANK_POST: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {
        if (ctx.sample.state == 5u) { return canvas_background(); }
        return rgb;
    }
    ";

    /// The payload of `c` at sample `i`, `(state, detail, t_end_step)`, from colour composition §1.4, the requirement's ranking and
    /// payload §2's codes: bounded; collision 1–2 (pair 2), 1–3 (pair 1), 2–3 (pair 0); triple collision; escapes of
    /// body 1, 2, 3 (`detail` 0, 1, 2); triple ejection. `t_end_step` varies with `i`, a collision's at 0 for every third
    /// `i` (it draws its own class).
    fn payload_of(c: Cell, i: u32) -> (u32, u32, u32) {
        let t = 1 + (i * 37) % 900;
        let tc = if i.is_multiple_of(3) { 0 } else { t };
        match c {
            Cell::Class(0) => (1, i % 4, t),
            Cell::Class(1) => (2, 2, tc),
            Cell::Class(2) => (2, 1, tc),
            Cell::Class(3) => (2, 0, tc),
            Cell::Class(4) => (2, 3, tc),
            Cell::Class(5) => (0, 0, t),
            Cell::Class(6) => (0, 1, t),
            Cell::Class(7) => (0, 2, t),
            Cell::Class(8) => (0, 3, t),
            Cell::Running => (3, i % 4, i % 5),
            Cell::Failed => (4, i % 4, t),
            Cell::DecodeFailed => (5, i % 4, i % 3),
            Cell::Reserved(code) => (code, i % 4, t),
            Cell::Class(r) => panic!("no class of rank {r}"),
        }
    }

    /// An Eulerian circuit of the complete graph on `K` vertices (every degree `K − 1`, even): `K(K − 1)/2 + 1` vertices.
    fn eulerian_circuit() -> Vec<u32> {
        let n = K as usize;
        let mut used = vec![vec![false; n]; n];
        let mut stack = vec![0usize];
        let mut out = Vec::new();
        while let Some(&v) = stack.last() {
            match (0..n).find(|&u| u != v && !used[v][u]) {
                Some(u) => {
                    used[v][u] = true;
                    used[u][v] = true;
                    stack.push(u);
                }
                None => {
                    out.push(v as u32);
                    stack.pop();
                }
            }
        }
        out
    }

    /// The slice, `slice[y][x]`, rows from the top.
    fn slice() -> Vec<Vec<Cell>> {
        let mut seq: Vec<Cell> = eulerian_circuit().into_iter().map(Cell::Class).collect();
        assert_eq!(seq.len(), 37);
        // Running and the failures beside one another, and each beside every class.
        let others = [
            Cell::Running,
            Cell::Failed,
            Cell::DecodeFailed,
            Cell::Reserved(6),
            Cell::Reserved(7),
        ];
        seq.extend(others);
        for r in 1..K {
            seq.extend([others[r as usize % others.len()], Cell::Class(r)]);
        }
        assert!(seq.len() <= 4 * COLS as usize);
        let mut grid = vec![vec![Cell::Class(0); COLS as usize]; ROWS as usize];
        for (k, c) in seq.into_iter().enumerate() {
            let (y, x) = (k / COLS as usize, k % COLS as usize);
            let x = if y % 2 == 0 { x } else { COLS as usize - 1 - x };
            grid[y][x] = c;
        }
        // Rows 4–7: 2 × 2 blocks of every class, running and failure, so each meets itself and its neighbours.
        let all: Vec<Cell> = (0..K)
            .map(Cell::Class)
            .chain([
                Cell::Running,
                Cell::Failed,
                Cell::DecodeFailed,
                Cell::Reserved(6),
                Cell::Reserved(7),
            ])
            .collect();
        for by in 0..2 {
            for bx in 0..8 {
                let c = all[(bx + 5 * by) % all.len()];
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    grid[4 + 2 * by + dy][2 * bx + dx] = c;
                }
            }
        }
        grid
    }

    fn grid() -> Grid {
        Grid::new([COLS, ROWS], 1, 0, TILE).expect("the slice's grid")
    }

    fn sample_at(x: u32, y: u32) -> u32 {
        grid().cell(x * TILE + TILE / 2, y * TILE + TILE / 2).sample
    }

    fn payload(slice: &[Vec<Cell>]) -> Synthetic {
        let mut set = Synthetic::flat(grid(), 4);
        for y in 0..ROWS {
            for x in 0..COLS {
                let i = sample_at(x, y);
                let (state, detail, t) = payload_of(slice[y as usize][x as usize], i);
                set.sample(i).state(state).detail(detail).times(t, 0);
            }
        }
        set
    }

    fn context() -> Context {
        Context {
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            z: [0.0; 8],
            grid: grid(),
            chart_id: 0,
            time: 0.0,
            ensemble_spread: 0.0,
            out_of_chart: false,
            valid_sample_count: 1,
            delta_sync: 0.125,
        }
    }

    /// §4.1's ranking of the outcome class, the requirement's, from `state` and `detail` alone, in WGSL: every state but a collision
    /// or an escape is bounded / nothing yet, rank 0.
    const RANK: &str = "fn qa_rank(ctx: Ctx) -> i32 {
        let s = ctx.sample.state;
        let d = i32(ctx.sample.detail);
        if (s == 2u) {
            if (d == 3) { return 4; }
            return 3 - d;
        }
        if (s == 0u) {
            if (d == 3) { return 8; }
            return 5 + d;
        }
        return 0;
    }
    ";

    /// Greyscale's post before the requirement: `running` in the "not yet" style and `sim_failed` and the reserved codes in the
    /// invalid pattern, which the requirement takes out of the outcome class: a control of
    /// `independence_modes_are_section_4_1_and_rank_failures_zero`.
    #[cfg(feature = "controls")]
    const STYLES_POST: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {
        let s = ctx.sample.state;
        if (s == 5u) { return canvas_background(); }
        if (s == 3u) { return debug_not_yet(ctx.frag_xy); }
        if (s == 4u || s > 5u) { return debug_invalid(ctx.frag_xy); }
        return rgb;
    }
    ";

    /// A mode's stain nodes: its colour and brightness occupants and its post, the combiner Replace-L (§4.1).
    struct Mode {
        name: &'static str,
        colour: Occupant,
        brightness: Occupant,
        post: Option<String>,
    }

    fn event() -> Mode {
        Mode {
            name: "event",
            colour: Occupant::Named(render::colour::outcome::name().to_owned()),
            brightness: Occupant::None,
            post: None,
        }
    }

    /// Greyscale mode, `B = (r + ½)/K` plus `leak` times another payload field, `t_end_step`'s parity: a mode coloured by
    /// something besides the field when `leak` is not 0. Its post draws `decode_failed` blank ([`BLANK_POST`]); no
    /// sample of the outcome class takes a style.
    fn greyscale_with(leak: f32) -> Mode {
        Mode {
            name: "greyscale",
            colour: Occupant::Custom(super::modes::WHITE.to_owned()),
            brightness: Occupant::Custom(format!(
                "{RANK}fn value(ctx: Ctx) -> f32 {{ handles_validity();
        return (f32(qa_rank(ctx)) + 0.5) / {K}.0 + {leak:?} * f32(ctx.sample.t_end_step % 2u);
    }}
    "
            )),
            post: Some(BLANK_POST.to_owned()),
        }
    }

    fn greyscale() -> Mode {
        greyscale_with(0.0)
    }

    /// Hue mode, class `r` at `t = r/turns` on the hue wheel, the brightness None, its post drawing `decode_failed` blank
    /// ([`BLANK_POST`]).
    fn hue_with(turns: u32) -> Mode {
        Mode {
            name: "hue",
            colour: Occupant::Custom(format!(
                "{RANK}fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity();
        return hue_wheel(f32(qa_rank(ctx)) / {turns}.0);
    }}
    "
            )),
            brightness: Occupant::None,
            post: Some(BLANK_POST.to_owned()),
        }
    }

    fn hue() -> Mode {
        hue_with(K)
    }

    fn stain(mode: &Mode) -> Stain {
        let node = |kind, occupant, inputs: Vec<Option<usize>>| Node {
            kind,
            occupant,
            inputs,
        };
        let mut nodes = vec![
            node(
                Kind::Source,
                Occupant::Custom(ZERO_SOURCE.to_owned()),
                vec![],
            ),
            node(Kind::Map, mode.colour.clone(), vec![Some(0)]),
            node(Kind::Map, mode.brightness.clone(), vec![Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("replace_l".to_owned()),
                vec![Some(1), Some(2)],
            ),
        ];
        let mut last = 3;
        if let Some(post) = &mode.post {
            nodes.push(node(
                Kind::Map,
                Occupant::Custom(post.clone()),
                vec![Some(3), Some(0)],
            ));
            last = 4;
        }
        nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
        Stain::new(nodes).unwrap_or_else(|e| panic!("{}: {e}", mode.name))
    }

    /// `slice` rendered in `mode`: each pixel's linear RGB, rows from the top.
    fn render_rgb(h: &GpuHarness, slice: &[Vec<Cell>], mode: &Mode) -> Vec<Rgb> {
        render_stain(
            h.device(),
            h.queue(),
            &stain(mode),
            &payload(slice),
            &context(),
            &|_, _| None,
        )
        .unwrap_or_else(|e| panic!("{}: {e}", mode.name))
        .into_iter()
        .map(|p| [p[0], p[1], p[2]].map(f64::from))
        .collect()
    }

    fn oklab(rgb: &[Rgb]) -> Vec<Rgb> {
        rgb.iter().map(|&c| present::linear_to_oklab(c)).collect()
    }

    fn dist(p: Rgb, q: Rgb) -> f64 {
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
    }

    type Tile = (u32, u32);

    fn px(lab: &[Rgb], (x, y): Tile, u: u32, v: u32) -> Rgb {
        lab[((y * TILE + v) * COLS * TILE + x * TILE + u) as usize]
    }

    /// §G's appearance difference: the largest OKLab distance between pixels at the same place in two tiles.
    fn tile_distance(lab: &[Rgb], a: Tile, b: Tile) -> f64 {
        let mut most = 0.0f64;
        for v in 0..TILE {
            for u in 0..TILE {
                most = most.max(dist(px(lab, a, u, v), px(lab, b, u, v)));
            }
        }
        most
    }

    fn neighbours() -> Vec<(Tile, Tile)> {
        let mut out = Vec::new();
        for y in 0..ROWS {
            for x in 0..COLS {
                if x + 1 < COLS {
                    out.push(((x, y), (x + 1, y)));
                }
                if y + 1 < ROWS {
                    out.push(((x, y), (x, y + 1)));
                }
            }
        }
        out
    }

    /// Measures §G's gap on `lab`: every adjacent pair is alike (under the float error) or apart (over τ), never between.
    fn check_gap(mode: &str, lab: &[Rgb]) {
        for (a, b) in neighbours() {
            let d = tile_distance(lab, a, b);
            assert!(
                !(FLOAT_ERROR..=TAU).contains(&d),
                "{mode}: tiles {a:?} and {b:?} differ by {d}, inside the gap [{FLOAT_ERROR}, {TAU}]"
            );
        }
    }

    fn edge_map(lab: &[Rgb]) -> BTreeSet<(Tile, Tile)> {
        neighbours()
            .into_iter()
            .filter(|&(a, b)| tile_distance(lab, a, b) > TAU)
            .collect()
    }

    /// The slice's class boundaries: adjacent tiles of two appearances.
    fn boundaries(slice: &[Vec<Cell>]) -> BTreeSet<(Tile, Tile)> {
        let at = |(x, y): Tile| appearance(slice[y as usize][x as usize]);
        neighbours()
            .into_iter()
            .filter(|&(a, b)| at(a) != at(b))
            .collect()
    }

    /// Checks the colour-independence claim on `renders`: each mode's gap measured, then each mode's edge map is the
    /// first's, and that map is the slice's class boundaries.
    fn check_agree(slice: &[Vec<Cell>], renders: &[(&str, Vec<Rgb>)]) {
        for (mode, lab) in renders {
            check_gap(mode, lab);
        }
        let base = edge_map(&renders[0].1);
        for (mode, lab) in &renders[1..] {
            let other = edge_map(lab);
            if let Some(e) = base.symmetric_difference(&other).next() {
                panic!(
                    "the edge maps differ: {} and {mode} disagree at {e:?}",
                    renders[0].0
                );
            }
        }
        let truth = boundaries(slice);
        if let Some(e) = base.symmetric_difference(&truth).next() {
            panic!("the edge map is not the field's class boundaries at {e:?}");
        }
    }

    #[test]
    fn independence_slice_meets_every_pair() {
        // The slice is the test's fixture: every pair of classes meets, and every class meets itself.
        let s = slice();
        let mut met = BTreeSet::new();
        for ((ax, ay), (bx, by)) in neighbours() {
            let (a, b) = (s[ay as usize][ax as usize], s[by as usize][bx as usize]);
            met.insert((a.min(b), a.max(b)));
        }
        for r in 0..K {
            for q in r..K {
                assert!(
                    met.contains(&(Cell::Class(r), Cell::Class(q))),
                    "classes {r} and {q} never meet"
                );
            }
        }
    }

    negative_control!(
        independence_slice_meets_every_pair,
        "a slice of one class meets no pair",
        expected = "never meet",
        {
            let s = vec![vec![Cell::Class(0); COLS as usize]; ROWS as usize];
            let mut met = BTreeSet::new();
            for ((ax, ay), (bx, by)) in neighbours() {
                let (a, b) = (s[ay as usize][ax as usize], s[by as usize][bx as usize]);
                met.insert((a.min(b), a.max(b)));
            }
            assert!(
                met.contains(&(Cell::Class(0), Cell::Class(1))),
                "classes 0 and 1 never meet"
            );
        }
    );

    #[test]
    fn independence_edge_maps_agree() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let s = slice();
        let renders: Vec<(&str, Vec<Rgb>)> = [event(), greyscale(), hue()]
            .iter()
            .map(|m| (m.name, oklab(&render_rgb(&h, &s, m))))
            .collect();
        check_agree(&s, &renders);
    }

    negative_control!(
        independence_edge_maps_agree,
        "a greyscale that also reads t_end_step's parity, a colouring not a function of the field alone, gains edges",
        expected = "the edge maps differ",
        {
            let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            let s = slice();
            let renders: Vec<(&str, Vec<Rgb>)> = [event(), greyscale_with(0.03), hue()]
                .iter()
                .map(|m| (m.name, oklab(&render_rgb(&h, &s, m))))
                .collect();
            check_agree(&s, &renders);
        }
    );

    /// linear → 8-bit sRGB (IEC 61966-2-1).
    fn srgb8(c: Rgb) -> [u8; 3] {
        c.map(|v| {
            let v = v.clamp(0.0, 1.0);
            let e = if v <= 0.003_130_8 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (e * 255.0).round() as u8
        })
    }

    /// colour composition §1.4's palette by the requirement's rank, its hex values as the doc gives them.
    const EVENT_HEX: [[u8; 3]; 9] = [
        [0x14, 0x14, 0x18], // bounded / nothing yet
        [0xDE, 0x2D, 0x2D], // collision 1–2
        [0x2E, 0xBC, 0x4E], // collision 1–3
        [0x34, 0x62, 0xE0], // collision 2–3
        [0xF2, 0x96, 0x20], // triple collision
        [0xF0, 0xDE, 0x32], // escape body 1
        [0xE0, 0x34, 0xC6], // escape body 2
        [0x30, 0xC8, 0xDC], // escape body 3
        [0x61, 0x15, 0x97], // triple ejection
    ];

    /// What §4.1 defines for `mode` at pixel `(x, y)` of a tile holding `c`: linear RGB for greyscale and hue's classes;
    /// event's classes are checked in 8-bit sRGB against `EVENT_HEX`. Running, `sim_failed` and the reserved codes are
    /// class 0; `decode_failed` is the canvas background in every mode, 8-bit in event, its OKLab
    /// elsewhere.
    fn check_mode(mode: &str, slice: &[Vec<Cell>], rgb: &[Rgb], turns: u32) {
        let lab = oklab(rgb);
        let width = COLS * TILE;
        // Hue mode's class 0, the reference its others turn from.
        let hue0 = {
            let k = (0..lab.len()).find(|&k| {
                let (x, y) = (k as u32 % width, k as u32 / width);
                slice[(y / TILE) as usize][(x / TILE) as usize] == Cell::Class(0)
            });
            lab[k.expect("a bounded tile")]
        };
        for (k, &got) in lab.iter().enumerate() {
            let (x, y) = (k as u32 % width, k as u32 / width);
            let c = slice[(y / TILE) as usize][(x / TILE) as usize];
            let want = match (appearance(c), mode) {
                (BLANK, "event") => {
                    assert_eq!(
                        srgb8(rgb[k]),
                        background8(),
                        "event: pixel ({x}, {y}), {c:?}, is not the canvas background"
                    );
                    continue;
                }
                (BLANK, _) => present::linear_to_oklab(present::srgb8(background8())),
                (r, "event") => {
                    assert_eq!(
                        srgb8(rgb[k]),
                        EVENT_HEX[r as usize],
                        "event: pixel ({x}, {y}), class {r}, is not §1.4's"
                    );
                    continue;
                }
                (r, "greyscale") => [(f64::from(r) + 0.5) / f64::from(K), 0.0, 0.0],
                (r, _) => {
                    // OKLCH L = 0.75, C = 0.12, the hue r/turns turns past class 0's.
                    let a = std::f64::consts::TAU * f64::from(r) / f64::from(turns);
                    let (h0a, h0b) = (hue0[1], hue0[2]);
                    [
                        0.75,
                        h0a * a.cos() - h0b * a.sin(),
                        h0a * a.sin() + h0b * a.cos(),
                    ]
                }
            };
            assert!(
                dist(got, want) < FLOAT_ERROR,
                "{mode}: pixel ({x}, {y}), {c:?}, is {got:?} in OKLab, not the defined {want:?}"
            );
        }
        if mode == "hue" {
            let chroma = (hue0[1].powi(2) + hue0[2].powi(2)).sqrt();
            assert!(
                (chroma - 0.12).abs() < FLOAT_ERROR,
                "hue: the chroma is {chroma}, not 0.12"
            );
        }
    }

    /// Every mode draws each class as §4.1 defines it. `running`, `sim_failed` and the reserved codes are the bounded
    /// class, rank 0, in every mode and take no style; `decode_failed` is the canvas background.
    #[test]
    fn independence_modes_are_section_4_1_and_rank_failures_zero() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let s = slice();
        for m in [event(), greyscale(), hue()] {
            check_mode(m.name, &s, &render_rgb(&h, &s, &m), K);
        }
    }

    negative_control!(
        independence_modes_are_section_4_1_and_rank_failures_zero,
        "a hue mode at t = r/(K − 1), whose last class wraps onto the first",
        expected = "not the defined",
        {
            let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            let s = slice();
            check_mode("hue", &s, &render_rgb(&h, &s, &hue_with(K - 1)), K);
        }
    );

    #[cfg(feature = "controls")]
    mod independence_styled_failures {
        use super::*;
        negative_control!(
            independence_modes_are_section_4_1_and_rank_failures_zero,
            "greyscale with the styles' post of before the requirement: running and failed samples drawn as styles",
            expected = "not the defined",
            {
                let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
                let s = slice();
                let styled = Mode {
                    post: Some(STYLES_POST.to_owned()),
                    ..greyscale()
                };
                check_mode("greyscale", &s, &render_rgb(&h, &s, &styled), K);
            }
        );
    }

    /// the requirement's controls: a greyscale or hue mode with no blank post, `decode_failed` at rank 0 as before the requirement, fails; and
    /// so does the edge-map check, `decode_failed` then sharing bounded's appearance in two modes but not in event (added
    #[cfg(feature = "controls")]
    mod independence_decode_failed_ranked {
        use super::*;
        negative_control!(
            independence_modes_are_section_4_1_and_rank_failures_zero,
            "greyscale drawing decode_failed at rank 0, as before the requirement, fails",
            expected = "DecodeFailed, is",
            {
                let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
                let s = slice();
                let ranked = Mode {
                    post: None,
                    ..greyscale()
                };
                check_mode("greyscale", &s, &render_rgb(&h, &s, &ranked), K);
            }
        );
    }

    #[cfg(feature = "controls")]
    mod independence_decode_failed_edges {
        use super::*;
        negative_control!(
            independence_edge_maps_agree,
            "hue drawing decode_failed at rank 0, as before the requirement, loses the edges event draws",
            expected = "the edge maps differ",
            {
                let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
                let s = slice();
                let ranked = Mode {
                    post: None,
                    ..hue()
                };
                let renders: Vec<(&str, Vec<Rgb>)> = [event(), greyscale(), ranked]
                    .iter()
                    .map(|m| (m.name, oklab(&render_rgb(&h, &s, m))))
                    .collect();
                check_agree(&s, &renders);
            }
        );
    }
}
