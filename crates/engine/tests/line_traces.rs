//! Where the figure's traces run (principia_lines §8). Pass criteria, written before the runs:
//!
//! - **`line_traces`, the first vertex.** On the shape chart, flat and tilted, the line of each texel of an 8 × 8 quad
//!   starts at the texel's chart point, bit for bit. Control: the same line placed with no start given, which begins at
//!   the encode of the decode. How far apart the two are is measured and reported.
//! - **A start the encode doesn't give back.** On the momentum plane with nothing held, with `L_z` held at 0 and at 0.3,
//!   and under the `tanh_q` momentum link, the trace of each texel whose every state is on the chart is one piece with no
//!   seam; with nothing held it still starts at its texel, bit for bit. Control: the line started at the texel whatever
//!   its state's encode.
//! - **A kept orbit is the one kept.** The first state of a kept orbit's run, and every one after it, is bit for bit
//!   that of the trace it was kept from, for each of 64 texels of the momentum plane: with `q_max` at 2 to 8, `L_z` held
//!   and not, under `tanh_q`, and with the link, the hold or `q_max` changed after keeping. Control: the orbit marched
//!   from the sample's latent point, which must start more than `1e-5` away somewhere.
//! - **A tilted axis is read whole.** On a chart whose horizontal axis is `0.8` along a mass control and `0.6` along the
//!   shape's, a run crosses more than `0.05` of the plane in `u`. Control: the axis read by its dominant named coordinate
//!   alone, the mass, which no run changes, so the line stands still in `u`.
//! - **Leaving and coming back.** On a plane of two momentum controls, a run whose shown momentum passes `q_max` and
//!   returns has no place at exactly the vertices where a shown control is clamped, and its line has two or more pieces.
//!   Control: a placer that joins the pieces along the clamp.
//! - **`shared_projection_callers`, the line trace.** Every vertex of a run on the latent chart, flat, tilted and on
//!   momenta, and on the third-body plane, has the status and the point, bit for bit, of `kernel::encode::project`
//!   called here. Controls: a copy whose chart centre is `1e-6` off, and a projection written outside `crates/kernel`.
//! - **`line_traces_blend`.** On both blend pairs, at `s = 0.25`, `0.5` and `0.75`: a hover trace starts at its pixel, bit
//!   for bit; the state of a pixel, placed with no start given, is within the lock's tolerance of the blend's image at
//!   its place, and that place is the pixel, or the frame folds and the pixel is one of the places. At `s = 0` and `1`
//!   every vertex is, bit for bit, the end chart's own. Controls: at `s = 0.5` the start chart's own reading of the
//!   pixel's state; at `s = 0` the blend read at `s = 1e-6`.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use engine::contract::links::{switched, Block};
use engine::contract::sim_config::{ChartId, Horizon, Links, Plane, SimConfig};
use engine::field::chart::Held;
use engine::hover::blend::OnBlend;
use engine::hover::path::{ic_of, line, Line, Placer, Point, Vertex};
use engine::hover::{ic_key, orbit_key, run, sample, trace, HoverKey, Trace};
use engine::path::blend::{Leaves, Pixel};
use kernel::chart::lock_solve::Map as _;
use kernel::decode::Ic;
use kernel::encode::encode;
use kernel::encode::place::{blocks, Place, Status};
use kernel::encode::project::{project, Projected};
use kernel::generated::links::Defaults;
use validation::negative_control;

use crate::blend_pairs::{pair1, pair2, settings, Frame, STEP, TOLERANCE};
use crate::path_shim::sim_of;

const Z0: [f64; 8] = [0.18, 0.317_576_94, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333];
const SIDE: usize = 8;

fn never() -> bool {
    false
}

fn axis(parts: &[(usize, f64)]) -> [f64; 8] {
    let mut q = [0.0; 8];
    for &(k, v) in parts {
        q[k] = v;
    }
    q
}

fn sim(q1: [f64; 8], q2: [f64; 8], horizon: f64) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(horizon),
        ..sim_of(&Plane { z0: Z0, q1, q2 })
    }
}

/// The shape chart `z_α × z_β`.
fn shape(horizon: f64) -> SimConfig {
    sim(axis(&[(0, 1.0)]), axis(&[(1, 1.0)]), horizon)
}

/// The shape chart with its horizontal axis tilted into the first mass control, which leads it.
fn tilted(horizon: f64) -> SimConfig {
    sim(axis(&[(0, 0.6), (6, 0.8)]), axis(&[(1, 1.0)]), horizon)
}

/// The plane of the first two momentum controls.
fn momenta(horizon: f64) -> SimConfig {
    sim(axis(&[(2, 1.0)]), axis(&[(3, 1.0)]), horizon)
}

fn third_body(horizon: f64) -> SimConfig {
    let mut s = shape(horizon);
    s.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("masses");
    s
}

const VIEW: [f64; 4] = [-0.5, -0.5, 1.5, 1.5];

fn hovered(sim: &SimConfig, texel: [usize; 2], budget: Option<u32>) -> Trace {
    trace(
        &HoverKey {
            sim: sim.clone(),
            size: [SIDE, SIDE],
            texel,
            budget,
            gap: 0.002,
            view: VIEW,
            start: None,
        },
        &never,
    )
    .expect("a trace")
}

/// The line through the vertices alone: at this gap no piece is split.
fn bare(placer: &dyn Placer, vertices: &[Vertex], start: Option<[f64; 2]>) -> Line {
    line(placer, vertices, start, f64::MAX, VIEW)
}

fn bits(p: [f64; 2]) -> [u64; 2] {
    p.map(f64::to_bits)
}

// ── The first vertex ───────────────────────────────────────────────────────────────────────────────────────────────

fn check_first_vertex(given: bool) {
    let mut worst = 0.0f64;
    for sim in [shape(1.0), tilted(1.0)] {
        let chart = Held::of(&sim).expect("a chart");
        for texel in (0..SIDE * SIDE).map(|i| [i % SIDE, i / SIDE]) {
            let t = hovered(&sim, texel, Some(1));
            let again = chart.place(&t.ic64, None).at.expect("a place");
            for (a, b) in again.iter().zip(&t.uv) {
                worst = worst.max((a - b).abs());
            }
            let first = if given { t.points[0] } else { Some(again) };
            assert_eq!(
                first.map(bits),
                Some(bits(t.uv)),
                "texel {texel:?}: the line does not start on the pixel"
            );
        }
    }
    eprintln!(
        "line_traces: the encode of a pixel's decode is at most {worst:.2e} of the plane from it"
    );
}

#[test]
fn line_traces_start_on_the_hovered_pixel() {
    check_first_vertex(true);
}

negative_control!(
    line_traces_start_on_the_hovered_pixel,
    "the first state placed as every other, by its encode",
    expected = "does not start on the pixel",
    check_first_vertex(false)
);

/// `sim` with `L_z` held at `lz`.
fn held(mut sim: SimConfig, lz: f64) -> SimConfig {
    sim.chart.lz_star = Some(lz);
    sim
}

/// `sim` under the `tanh_q` momentum link.
fn tanh_q(mut sim: SimConfig) -> SimConfig {
    let links = &mut sim.links;
    *Block::Momenta.of_mut(links) = switched(Block::Momenta.of(links), "tanh_q");
    sim
}

fn check_no_false_break(forced: bool) {
    let cases = [
        ("nothing held", momenta(1.0)),
        ("L_z held at 0", held(momenta(1.0), 0.0)),
        ("L_z held at 0.3", held(momenta(1.0), 0.3)),
        ("tanh_q", tanh_q(momenta(1.0))),
    ];
    for (name, sim) in cases {
        let chart = Held::of(&sim).expect("a chart");
        let (mut on_chart, mut broken, mut off) = (0, 0, 0.0f64);
        for texel in (0..SIDE * SIDE).map(|i| [i % SIDE, i / SIDE]) {
            let t = hovered(&sim, texel, Some(20));
            let places: Vec<_> = t
                .vertices
                .iter()
                .map(|v| chart.place(&ic_of(&v.state), None).at)
                .collect();
            if places.iter().any(Option::is_none) {
                continue;
            }
            on_chart += 1;
            off = off.max(distance(places[0].expect("placed"), t.uv));
            let (whole, seams) = if forced {
                let l = line(&chart, &t.vertices, Some(t.uv), 0.002, VIEW);
                (l.points.iter().all(|p| p.at.is_some()), l.seams)
            } else {
                (t.points.iter().all(Option::is_some), t.seams)
            };
            broken += usize::from(!whole || seams > 0);
            if name == "nothing held" {
                assert_eq!(t.points[0].map(bits), Some(bits(t.uv)), "{texel:?}");
            }
        }
        eprintln!(
            "line_traces, {name}: {broken} of {on_chart} runs on the chart are broken; the farthest texel from its \
             state's encode is {off:.2e}"
        );
        assert!(on_chart > 0, "{name}: no run stays on the chart");
        assert_eq!(broken, 0, "{name}: a run on the chart is broken");
    }
}

#[test]
fn line_traces_whole_where_the_encode_moves_the_start() {
    check_no_false_break(false);
}

negative_control!(
    line_traces_whole_where_the_encode_moves_the_start,
    "every line started at its texel",
    expected = "a run on the chart is broken",
    check_no_false_break(true)
);

/// `sim` with the momentum link's `q_max` at `q`.
fn q_max(mut sim: SimConfig, q: f64) -> SimConfig {
    let link = Block::Momenta.of_mut(&mut sim.links);
    *link.params.get_mut("q_max").expect("the link's q_max") = q;
    sim
}

/// The bits of every number of a state.
fn state_bits(s: &Ic<f64>) -> Vec<u64> {
    s.m.iter()
        .chain(s.r.as_flattened())
        .chain(s.p.as_flattened())
        .map(|x| x.to_bits())
        .collect()
}

/// The key a kept orbit had by its latent point, read under the default links with no hold.
fn latent_key(now: &SimConfig, z: [f64; 8]) -> HoverKey {
    let mut key = ic_key(now, z).expect("a key");
    key.sim.links = Links::defaults();
    key.sim.chart.lz_star = None;
    key
}

fn check_kept(by_latent: bool) {
    let plain = || momenta(1.0);
    let mut cases = vec![
        ("tanh_q".to_owned(), tanh_q(plain()), tanh_q(plain())),
        ("tanh_q after keeping".into(), plain(), tanh_q(plain())),
        ("L_z held after keeping".into(), plain(), held(plain(), 0.3)),
        ("q_max 8, then 2".into(), q_max(plain(), 8.0), plain()),
    ];
    for q in 2..=8 {
        let free = q_max(plain(), f64::from(q));
        let hold = held(free.clone(), 0.3);
        cases.push((format!("q_max {q}"), free.clone(), free));
        cases.push((format!("q_max {q}, L_z held"), hold.clone(), hold));
    }
    let mut other = 0;
    for (name, then, now) in cases {
        let (mut off, mut worst) = (0, 0.0f64);
        for texel in (0..SIDE * SIDE).map(|i| [i % SIDE, i / SIDE]) {
            let from = hovered(&then, texel, Some(2));
            let kept = sample::of(&from, from.uv, 0.0, 1.0);
            let mut key = if by_latent {
                latent_key(&now, kept.ic)
            } else {
                orbit_key(&now, &kept.start).expect("a key")
            };
            key.budget = Some(2);
            let marched = trace(&key, &never).expect("a trace");
            let first = ic_of(&marched.vertices[0].state);
            let same = state_bits(&first) == state_bits(&from.ic64);
            if !by_latent {
                assert_eq!(
                    marched.vertices, from.vertices,
                    "{name}, {texel:?}: the run"
                );
            }
            let apart = |a: &[[f64; 2]; 3], b: &[[f64; 2]; 3]| {
                let pairs = a.as_flattened().iter().zip(b.as_flattened());
                pairs.fold(0.0f64, |w, (a, b)| w.max((a - b).abs()))
            };
            worst = worst
                .max(apart(&first.r, &from.ic64.r))
                .max(apart(&first.p, &from.ic64.p));
            off += usize::from(!same);
        }
        eprintln!(
            "line_traces, kept under {name}: {off} of 64 start elsewhere, by up to {worst:.2e}"
        );
        other = other.max(if worst > 1e-5 { off } else { 0 });
        assert!(
            by_latent || off == 0,
            "{name}: {off} orbits are not the ones kept"
        );
    }
    assert_eq!(other, 0, "not the orbits that were kept");
}

#[test]
fn line_traces_kept_orbit_is_the_one_kept() {
    check_kept(false);
}

negative_control!(
    line_traces_kept_orbit_is_the_one_kept,
    "marched from its latent point, which the default links' encode clamps",
    expected = "not the orbits that were kept",
    check_kept(true)
);

// ── A tilted axis ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The horizontal axis read by the one control it leans on most; the vertical as it is.
struct Dominant(Plane);

impl Placer for Dominant {
    fn place(&self, state: &Ic<f64>, _previous: Option<[f64; 2]>) -> Point {
        let z = encode::<Defaults, f64>(state).z.z;
        let read = |q: &[f64; 8]| {
            let k = (0..8)
                .max_by(|&a, &b| q[a].abs().total_cmp(&q[b].abs()))
                .expect("eight controls");
            (z[k] - self.0.z0[k]) / q[k]
        };
        Point {
            at: Some([read(&self.0.q1), read(&self.0.q2)]),
            ink: 1.0,
        }
    }
}

fn check_tilted(dominant: bool) {
    let sim = tilted(4.0);
    let t = hovered(&sim, [3, 5], None);
    let placer: Box<dyn Placer> = if dominant {
        Box::new(Dominant(sim.plane.clone()))
    } else {
        Box::new(Held::of(&sim).expect("a chart"))
    };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in bare(&*placer, &t.vertices, None).points {
        if let Some([u, _]) = p.at {
            (lo, hi) = (lo.min(u), hi.max(u));
        }
    }
    eprintln!(
        "line_traces: the tilted run spans {:.3} of the plane in u",
        hi - lo
    );
    assert!(hi - lo > 0.05, "the trace stands still on the tilted axis");
}

#[test]
fn line_traces_move_along_a_tilted_axis() {
    check_tilted(false);
}

negative_control!(
    line_traces_move_along_a_tilted_axis,
    "the axis read by its dominant named coordinate",
    expected = "stands still on the tilted axis",
    check_tilted(true)
);

// ── Leaving and coming back ────────────────────────────────────────────────────────────────────────────────────────

/// The shared projection of `state` on the latent plane `sim` shows.
fn shared(sim: &SimConfig, state: &Ic<f64>) -> Projected<f64> {
    let e = encode::<Defaults, f64>(state);
    match Held::of(sim).expect("a chart") {
        Held::Latent(c) => project::<Defaults, f64, _>(&c, &e, 0.0),
        Held::ThirdBody(c) => project::<Defaults, f64, _>(&c, &e, 0.0),
        _ => panic!("not a chart a trace is placed on"),
    }
}

/// Joins the line along the clamp: a state is placed wherever its shown controls have a value.
struct Joined<'a>(&'a SimConfig);

impl Placer for Joined<'_> {
    fn place(&self, state: &Ic<f64>, _previous: Option<[f64; 2]>) -> Point {
        let p = shared(self.0, state);
        Point {
            at: p.placed.then_some(p.point),
            ink: 1.0,
        }
    }
}

fn pieces(line: &Line) -> usize {
    let mut n = 0;
    let mut on = false;
    for p in &line.points {
        n += usize::from(p.at.is_some() && !on);
        on = p.at.is_some();
    }
    n
}

/// A tight eccentric pair and a far light body: the pair's momentum passes `q_max` at each closest approach.
fn eccentric() -> Ic<f64> {
    let (a, e) = (0.05f64, 0.8f64);
    let m = [0.495, 0.495, 0.01];
    let far = 10.0;
    let pair = m[0] + m[1];
    let v = (pair / a * (1.0 - e) / (1.0 + e)).sqrt();
    let p = m[0] * m[1] / pair * v;
    let x = a * (1.0 + e) / 2.0;
    let y = -m[2] * far;
    Ic {
        m,
        r: [[-x, y], [x, y], [0.0, far + y]],
        p: [[0.0, -p], [0.0, p], [0.0, 0.0]],
    }
}

fn check_break(joined: bool) {
    let sim = momenta(0.5);
    let run = run(&eccentric(), None, &sim, None, &never).expect("a run");
    let clamped: Vec<bool> = run
        .vertices
        .iter()
        .map(|v| encode::<Defaults, f64>(&ic_of(&v.state)).blocks.clamped & 0b1100 != 0)
        .collect();
    let left = clamped.windows(2).filter(|w| !w[0] && w[1]).count();
    let back = clamped.windows(2).filter(|w| w[0] && !w[1]).count();
    eprintln!("line_traces: the run leaves the momentum plane {left} times and comes back {back}");
    assert!(
        !clamped[0] && left > 0 && back > 0,
        "the run does not leave and return: the test cannot fire"
    );
    let chart = Held::of(&sim).expect("a chart");
    let drawn = if joined {
        bare(&Joined(&sim), &run.vertices, None)
    } else {
        bare(&chart, &run.vertices, None)
    };
    assert!(
        pieces(&drawn) > back,
        "{} pieces: the line is joined across the outside",
        pieces(&drawn)
    );
    for (k, (v, c)) in run.vertices.iter().zip(&clamped).enumerate() {
        let shown = chart.place(&ic_of(&v.state), None).at.is_some();
        assert_eq!(shown, !c, "vertex {k}: shown where a control is clamped");
    }
}

#[test]
fn line_traces_break_where_a_shown_control_is_clamped() {
    check_break(false);
}

negative_control!(
    line_traces_break_where_a_shown_control_is_clamped,
    "a line drawn along the clamp",
    expected = "joined across the outside",
    check_break(true)
);

/// A run re-placed on another plane is the line of its states there: a kept orbit follows the plane with no march.
fn check_line_on(moved: bool) {
    let sim = shape(2.0);
    let t = hovered(&sim, [3, 5], None);
    let mut to = tilted(2.0);
    to.plane.z0[1] += 0.1;
    let shown = if moved { &to } else { &sim };
    let drawn = t.line_on(shown, 0.002, VIEW).expect("a line");
    for (time, at) in &drawn.marks {
        let k = t.times.iter().position(|x| x == time).expect("a boundary");
        let p = shared(&to, &t.states[k]);
        let want = (p.placed && !p.leaves).then_some(p.point);
        assert_eq!(
            drawn.points[*at].at.map(bits),
            want.map(bits),
            "t = {time}: not where the new plane shows the state"
        );
    }
}

#[test]
fn line_traces_follow_the_plane() {
    check_line_on(true);
}

negative_control!(
    line_traces_follow_the_plane,
    "the line left on the plane it was hovered on",
    expected = "not where the new plane shows the state",
    check_line_on(false)
);

// ── The shared projection ──────────────────────────────────────────────────────────────────────────────────────────

/// A copy of the projection with one constant changed: the chart's centre a little off.
fn nudged(sim: &SimConfig) -> SimConfig {
    let mut s = sim.clone();
    s.plane.z0[0] += 1e-6;
    s
}

fn check_shared(copy: bool) {
    let mut compared = 0;
    for sim in [shape(4.0), tilted(4.0), momenta(4.0), third_body(4.0)] {
        let t = hovered(&sim, [3, 5], None);
        let of = if copy { nudged(&sim) } else { sim.clone() };
        let chart = Held::of(&of).expect("a chart");
        for (k, v) in t.vertices.iter().enumerate() {
            let state = ic_of(&v.state);
            let p = shared(&sim, &state);
            let want = (p.placed && !p.leaves).then_some(p.point);
            assert_eq!(
                chart.place(&state, None).at.map(bits),
                want.map(bits),
                "vertex {k}: not the kernel's projection"
            );
            compared += 1;
        }
    }
    eprintln!("shared_projection_callers (line trace): {compared} vertices, every status and point equal bit for bit");
}

#[test]
fn shared_projection_callers_line_trace() {
    check_shared(false);
}

negative_control!(
    shared_projection_callers_line_trace,
    "a copy with its chart's centre moved",
    expected = "not the kernel's projection",
    check_shared(true)
);

/// The functions of `text` that project a state (named `project…`, reading an `Ic` or an `Encoded`) and do not call the
/// kernel's.
fn hand_written(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("fn project") {
        let body = &text[at..];
        let end = body.find("\n}").unwrap_or(body.len());
        let body = &body[..end];
        let signature = &body[..body.find('{').unwrap_or(body.len())];
        let reads = signature.contains("Ic<") || signature.contains("Encoded<");
        let kernels = ["project::<", "project_at::<"];
        if reads && !kernels.iter().any(|call| body.contains(call)) {
            let name = signature["fn ".len()..].split(['(', '<']).next();
            out.extend(name.map(str::to_owned));
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every crate's `src` but the kernel's. The WGSL the kernel's build emits is in `crates/render/wgsl`, outside `src`.
fn check_symbols(extra: &str) {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).expect("the crates") {
        let dir = entry.expect("an entry").path();
        if dir.join("src").is_dir() && !dir.ends_with("kernel") {
            sources(&dir.join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "the sources were not found");
    let mut found = hand_written(extra);
    for f in files {
        let text = std::fs::read_to_string(&f).expect("a source");
        found.extend(
            hand_written(&text)
                .into_iter()
                .map(|n| format!("{}: {n}", f.display())),
        );
    }
    assert!(
        found.is_empty(),
        "projections written outside the kernel: {found:?}"
    );
}

#[test]
fn shared_projection_callers_no_second_projection() {
    check_symbols("");
}

negative_control!(
    shared_projection_callers_no_second_projection,
    "a projection of a state written by hand",
    expected = "projections written outside the kernel",
    check_symbols(
        "fn project_state(e: &Encoded<f64>) -> [f64; 2] {\n    [e.z.z[0], e.z.z[1]]\n}\n"
    )
);

// ── On a blend ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The pixels each blend is read at.
const PIXELS: [[f64; 2]; 4] = [[0.31, 0.62], [0.52, 0.47], [0.68, 0.71], [0.44, 0.23]];

/// What a control changes.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The start chart's own reading at `s = 0.5`.
    EndReading,
    /// `s = 0` read by the blend at `1e-6`.
    NearEnd,
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// An end chart's own placement.
struct Own<'a, C>(&'a C);

impl<C: Place> Placer for Own<'_, C> {
    fn place(&self, state: &Ic<f64>, _previous: Option<[f64; 2]>) -> Point {
        let p = self.0.place::<Defaults, 1>(state, &[[0.5; 2]], &settings());
        Point {
            at: (p.status == Status::Placed).then_some(p.point),
            ink: 1.0,
        }
    }
}

/// The seeds that stand in for the backwards table's answers: a coarse grid over the picture.
fn grid() -> [[f64; 2]; 25] {
    std::array::from_fn(|k| [0.1 + 0.2 * (k % 5) as f64, 0.1 + 0.2 * (k / 5) as f64])
}

fn check_blend<L: Leaves, A: Place, B: Place>(frame: &Frame<L, A, B>, fault: Fault) {
    let shares: &[f64] = match fault {
        Fault::None => &[0.0, 0.25, 0.5, 0.75, 1.0],
        Fault::EndReading => &[0.5],
        Fault::NearEnd => &[0.0],
    };
    for &s in shares {
        let blend = frame.zero.at(s).expect("a share");
        let read = if fault == Fault::NearEnd { 1e-6 } else { s };
        let read = frame.zero.at(read).expect("a share");
        let placer = OnBlend::<Defaults, _, _, _, 25> {
            blend: &read,
            leaves: &frame.leaves,
            ends: (&frame.ends.0, &frame.ends.1),
            step: STEP,
            seeds: grid(),
            settings: settings(),
            links: PhantomData,
        };
        let (mut worst, mut off, mut folded, mut placed, mut vertices) = (0.0f64, 0.0f64, 0, 0, 0);
        for at in PIXELS {
            let Ok(Pixel::State { decoded, .. }) = blend.decode(&frame.leaves, at) else {
                panic!("{} s = {s}: {at:?} shows no system", frame.name);
            };
            let sim = shape(0.5);
            let run = run(&decoded.ic, decoded.degenerate, &sim, None, &never).expect("a run");
            let own = Own(&frame.ends.0);
            let reader: &dyn Placer = if fault == Fault::EndReading {
                &own
            } else {
                &placer
            };
            let start = (fault != Fault::EndReading).then_some(at);
            let hover = bare(reader, &run.vertices, start);
            assert_eq!(
                hover.points[0].at.map(bits),
                Some(bits(at)),
                "{} s = {s}: the trace does not start on the pixel",
                frame.name
            );
            vertices += hover.points.len();
            placed += hover.points.iter().filter(|p| p.at.is_some()).count();
            if s == 0.0 || s == 1.0 {
                let own = if s == 0.0 {
                    bare(&own, &run.vertices, start)
                } else {
                    bare(&Own(&frame.ends.1), &run.vertices, start)
                };
                for (k, (a, b)) in hover.points.iter().zip(&own.points).enumerate() {
                    assert_eq!(
                        a.at.map(bits),
                        b.at.map(bits),
                        "{} s = {s}: vertex {k} is not the end chart's own",
                        frame.name
                    );
                }
                assert_eq!(hover.points.len(), own.points.len());
                continue;
            }
            // The pixel's own state, as a pinned trace starts: no place given.
            let p = placer
                .place(&decoded.ic, None)
                .at
                .unwrap_or_else(|| panic!("{} s = {s}: {at:?} is not placed", frame.name));
            let map = engine::blend_place::BlendMap {
                blend: &blend,
                leaves: &frame.leaves,
                step: STEP,
            };
            let there = map.value(p).expect("a system at the place");
            let residual = there
                .iter()
                .zip(&blocks(&decoded.ic))
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt();
            worst = worst.max(residual);
            assert!(
                residual <= TOLERANCE,
                "{} s = {s}: {at:?} placed {residual:.2e} off its state",
                frame.name
            );
            let all = placer.from(&decoded.ic, &placer.seeds);
            let nearest = all.points[..all.count]
                .iter()
                .map(|q| distance(*q, at))
                .fold(distance(p, at), f64::min);
            folded += usize::from(all.count > 1);
            off = off.max(nearest);
            assert!(
                nearest <= 1e-6,
                "{} s = {s}: {at:?} is placed {nearest:.2e} from its pixel",
                frame.name
            );
        }
        eprintln!(
            "line_traces_blend, {} s = {s}: {placed} of {vertices} vertices placed; pixels' states: worst residual \
             {worst:.2e} (tolerance {TOLERANCE:.2e}), farthest from the pixel {off:.2e}, {folded} folded",
            frame.name
        );
    }
}

#[test]
fn line_traces_blend_latent_to_sphere() {
    check_blend(&pair1(), Fault::None);
}

#[test]
fn line_traces_blend_invariant_to_sphere() {
    check_blend(&pair2(), Fault::None);
}

negative_control!(
    line_traces_blend_latent_to_sphere,
    "the start chart's own reading at s = 0.5",
    expected = "does not start on the pixel",
    check_blend(&pair1(), Fault::EndReading)
);

negative_control!(
    line_traces_blend_invariant_to_sphere,
    "s = 0 read by the blend at 1e-6",
    expected = "is not the end chart's own",
    check_blend(&pair2(), Fault::NearEnd)
);
