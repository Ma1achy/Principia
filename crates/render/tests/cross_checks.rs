//! The cross-check views (render contract Part 6, "Cross-check views"), on synthetic payloads, each written with the
//! criterion it is held to before its first run:
//!
//! - `winding_consistency`: `θ̃` at ±0.1, ±1.9, ±2.1, ±3.95 and 100.5 turns, `±0`, and the two f32 on either side of one
//!   turn, read the count and sense of the f64 reference, and the view agrees at every one; a non-finite `θ̃` is hatched.
//!   Control: the read side's count rounded instead of floored, which the view must draw red.
//! - `welford_crosscheck`: the fragment's slope is the CPU read side's slope of the same accumulators to 4 f32 ε, and
//!   the view agrees on fits of real sequences `y ∈ [0, 4]`, at 2, 3, 40 and 520 landings and between two; fewer than
//!   two landings are hatched. Controls: a co-moment 64 times its fit's, as one whose closed form lost `Δ_sync²` is,
//!   drawn red; and the slope recomputed over the ticks.
//! - `word_bookkeeping`: words appended from known crossings hold the length of the freely reduced sequence, and the view
//!   agrees; a word that overflowed is amber; a length one short, a length one long, and another last symbol are red.
//!   Control: the length never checked against the integer.
//! - `word_bookkeeping_misses_a_leading_a`: what the view can't show. `abb`, `a` and the empty word (`last_symbol` 0) with
//!   a length one long, and `aab` and `a` with one one short, are green, since each is the same integer and last symbol
//!   as the word with an `a` more or fewer in front. `abb` one short, and an empty word one long whose `last_symbol` still
//!   reads `b`, are red. Control: the same words with `a` and `b` exchanged.
//! - `drift_shape_flags_a_broken_latch`: a maximum below its drift is red, for the energy and for `L_z`, and one at it or
//!   above it is not, one that its storage rounds down by the most included. Control: the view that draws the ratio alone.

use render::present::{self, Rgb};
use render::registry;
use validation::golden_scene::{
    appended, fgw_length_raw, row_scene, Colouring, Scene, FGW_NO_SYMBOL,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

const TICKS_PER_LANDING: u32 = 125;
const DELTA_SYNC: f64 = 0.125;

/// What a check view shows at a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    Agrees,
    Disagrees,
    Hatch,
    Truncated,
    /// Any other colour.
    Other,
}

fn source(id: &str) -> String {
    registry::registry()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("no registry entry `{id}`"))
        .source
}

fn scene(n: usize, wgsl: String, params: &[(&str, f64)]) -> Scene {
    let params = params
        .iter()
        .map(|(k, v)| ((*k).to_owned(), vec![*v]))
        .collect();
    row_scene("cross checks", n as u32, Colouring::Probe(wgsl, params))
        .unwrap_or_else(|e| panic!("{e}"))
}

fn render(s: &Scene) -> Vec<[f32; 4]> {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    s.render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// What each sample of `s` shows, by the first of its pixels.
fn shown(s: &Scene, n: usize) -> Vec<Shown> {
    let image = render(s);
    let near = |a: Rgb, b: Rgb| a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-5);
    (0..n as u32)
        .map(|i| {
            let (x, y) = s.pixels(i)[0];
            let p = image[(y * s.size().0 + x) as usize];
            let got = [p[0], p[1], p[2]].map(f64::from);
            let at = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            if near(got, present::dbg_flag(true)) {
                Shown::Agrees
            } else if near(got, present::dbg_flag(false)) {
                Shown::Disagrees
            } else if near(got, present::debug_invalid(at)) {
                Shown::Hatch
            } else if near(got, present::srgb8([214, 158, 46])) {
                Shown::Truncated
            } else {
                Shown::Other
            }
        })
        .collect()
}

/// The WGSL expression `e` over `ctx` at each of the first `n` samples, `fill` writing them.
fn read(n: usize, e: &str, fill: &dyn Fn(&mut Scene)) -> Vec<f32> {
    let mut s = scene(
        n,
        format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>({e}, 0.0, 0.0); }}\n"),
        &[],
    );
    fill(&mut s);
    let image = render(&s);
    (0..n as u32)
        .map(|i| {
            let (x, y) = s.pixels(i)[0];
            image[(y * s.size().0 + x) as usize][0]
        })
        .collect()
}

/// The view `id`, `edit` its source, over `n` samples `fill` writes.
fn view(
    id: &str,
    n: usize,
    params: &[(&str, f64)],
    edit: &dyn Fn(String) -> String,
    fill: &dyn Fn(&mut Scene),
) -> Vec<Shown> {
    let mut s = scene(n, edit(source(id)), params);
    fill(&mut s);
    shown(&s, n)
}

fn as_built(s: String) -> String {
    s
}

// ── The winding ──────────────────────────────────────────────────────────────────────────────────────────────────

fn check_winding(edit: &dyn Fn(String) -> String) {
    use std::f32::consts::TAU;
    let turn = |t: f32| t * TAU;
    let thetas = [
        0.0,
        -0.0,
        turn(0.1),
        turn(-0.1),
        turn(1.9),
        turn(-1.9),
        turn(2.1),
        turn(-2.1),
        turn(3.95),
        turn(-3.95),
        turn(100.5),
        TAU.next_down(),
        TAU.next_up(),
        f32::NAN,
        f32::NEG_INFINITY,
    ];
    let finite = thetas.len() - 2;
    let fill = |s: &mut Scene| {
        for (i, &t) in (0u32..).zip(&thetas) {
            s.set.sample(i).theta(t);
        }
    };
    let counts = read(thetas.len(), "f32(orbit_count(ctx.sample.theta))", &fill);
    let senses = read(
        thetas.len(),
        "select(0.0, 1.0, retrograde(ctx.sample.theta))",
        &fill,
    );
    let drawn = view("debug/checks/winding", thetas.len(), &[], edit, &fill);
    for (i, &theta) in thetas.iter().enumerate().take(finite) {
        // One turn is 2π rounded up to an f32: the f32 count floors over that rounded turn.
        let want = (f64::from(theta).abs() / f64::from(TAU)).floor() as f32;
        assert_eq!(counts[i], want, "θ̃ = {theta}: the count");
        assert_eq!(
            senses[i],
            f32::from(u8::from(theta < 0.0)),
            "θ̃ = {theta}: the sense"
        );
        assert_eq!(drawn[i], Shown::Agrees, "θ̃ = {theta}: the winding view");
    }
    for i in finite..thetas.len() {
        assert_eq!(drawn[i], Shown::Hatch, "θ̃ = {}", thetas[i]);
    }
}

#[test]
fn winding_consistency() {
    check_winding(&as_built);
}

negative_control!(
    winding_consistency,
    "the count rounded to the nearest turn",
    expected = "the winding view",
    check_winding(&|s| s.replace(
        "f32(orbit_count(theta))",
        "f32(orbit_count(theta + sign(theta) * 3.1415927))"
    ))
);

// ── The diffusion fit ────────────────────────────────────────────────────────────────────────────────────────────

/// The Welford accumulators `(ȳ, C_ty)` of `ys` sampled at `h, 2h, …`, in f64, from the whole sequence.
fn accumulators(ys: &[f64], h: f64) -> (f64, f64) {
    let n = ys.len() as f64;
    let mean = ys.iter().sum::<f64>() / n;
    let t_mean = h * (n + 1.0) / 2.0;
    let c_ty = ys
        .iter()
        .enumerate()
        .map(|(i, y)| (h * (i + 1) as f64 - t_mean) * (y - mean))
        .sum();
    (mean, c_ty)
}

/// Checks the diffusion cross-check on fits, `C_ty` scaled by `scale`, the view's source through `edit`.
fn check_welford(scale: f64, edit: &dyn Fn(String) -> String) {
    // `y` a ramp from 0, a saturated climb, an oscillation and a step from 0 to 4, all in [0, 4].
    let shapes: [fn(f64) -> f64; 4] = [
        |x| 3.6 * x,
        |x| 2.0 * (1.0 - (-6.0 * x).exp()),
        |x| 2.0 - 1.9 * (9.0 * x).cos(),
        |x| if x < 0.5 { 0.0 } else { 4.0 },
    ];
    // Landings, and ticks past the last.
    let ends = [(0u32, 0u32), (1, 60), (2, 0), (3, 40), (40, 0), (520, 7)];
    let mut cases = Vec::new();
    for shape in shapes {
        for (n, past) in ends {
            let ys: Vec<f64> = (1..=n)
                .map(|i| shape(f64::from(i) / f64::from(n)))
                .collect();
            let (mean, c_ty) = if n == 0 {
                (0.0, 0.0)
            } else {
                accumulators(&ys, DELTA_SYNC)
            };
            cases.push((
                n,
                n * TICKS_PER_LANDING + past,
                mean as f32,
                (scale * c_ty) as f32,
            ));
        }
    }
    let fill = |s: &mut Scene| {
        for (i, &(_, t, mean, c_ty)) in (0u32..).zip(&cases) {
            s.set.sample(i).times(t, 0).mean_y(mean).C_ty(c_ty);
        }
    };
    let slopes = read(cases.len(), "ctx.sample.diffusion", &fill);
    let drawn = view("debug/checks/diffusion", cases.len(), &[], edit, &fill);
    for (i, &(n, _, _, c_ty)) in cases.iter().enumerate() {
        if n < 2 {
            assert_eq!(drawn[i], Shown::Hatch, "case {i}: no fit at {n} landings");
            continue;
        }
        let m = f64::from(n);
        let want = f64::from(c_ty) / (DELTA_SYNC * DELTA_SYNC * m * (m * m - 1.0) / 12.0);
        let got = f64::from(slopes[i]);
        assert!(
            (got - want).abs() <= 4.0 * f64::from(f32::EPSILON) * want.abs(),
            "case {i}, {n} landings: the fragment's slope is {got}, not {want}"
        );
        assert_eq!(
            drawn[i],
            Shown::Agrees,
            "case {i}, {n} landings: the diffusion view"
        );
    }
}

#[test]
fn welford_crosscheck() {
    check_welford(1.0, &as_built);
}

negative_control!(
    welford_crosscheck,
    "a co-moment 64 times its fit's, as one whose closed form lost Δ_sync² is",
    expected = "the diffusion view",
    check_welford(64.0, &as_built)
);

#[test]
fn welford_crosscheck_reads_the_landings() {
    check_welford(1.0, &as_built);
}

negative_control!(
    welford_crosscheck_reads_the_landings,
    "the slope recomputed over the ticks and the tick",
    expected = "the diffusion view",
    check_welford(1.0, &|s| s
        .replace("let m = f32(n);", "let m = f32(ctx.sample.t_end_step);")
        .replace(
            "let h = ctx.params.delta_sync;",
            "let h = ctx.params.dt_macro;"
        ))
);

// ── The word ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// `symbols` freely reduced, `s ^ 1` each symbol's inverse.
fn reduced(symbols: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &s in symbols {
        if out.last() == Some(&(s ^ 1)) {
            out.pop();
        } else {
            out.push(s);
        }
    }
    out
}

fn check_word(edit: &dyn Fn(String) -> String) {
    let cycle = |n: usize| (0..n).map(|j| [0u32, 2, 1, 3][j % 4]).collect::<Vec<_>>();
    let crossings: Vec<Vec<u32>> = vec![
        vec![],
        vec![0],
        vec![3],
        vec![0, 1],
        vec![0, 2, 3, 2, 1],
        vec![2, 2, 0, 3, 1, 1],
        cycle(40),
        cycle(76),
        vec![0; 76],
        vec![2; 77],
    ];
    // (word, last symbol, what the view shows, what it is)
    let mut cases: Vec<([u32; 4], u32, Shown, String)> = Vec::new();
    for c in &crossings {
        let (word, last) = appended(c);
        let want = reduced(c);
        let shows = if want.len() > 76 {
            Shown::Truncated
        } else {
            assert_eq!(
                fgw_length_raw(word) as usize,
                want.len(),
                "{c:?}: the stored length"
            );
            assert_eq!(last, want.last().copied(), "{c:?}: the last symbol");
            Shown::Agrees
        };
        cases.push((
            word,
            last.unwrap_or(FGW_NO_SYMBOL) & 3,
            shows,
            format!("{c:?}"),
        ));
    }
    let (word, last) = appended(&[3, 0, 2, 1, 3]);
    let last = last.expect("a word of five symbols");
    cases.push((
        length_moved(word, 1),
        last,
        Shown::Disagrees,
        "a length one long".into(),
    ));
    cases.push((
        length_moved(word, u32::MAX),
        last,
        Shown::Disagrees,
        "a length one short".into(),
    ));
    cases.push((
        word,
        last ^ 1,
        Shown::Disagrees,
        "another last symbol".into(),
    ));
    let fill = |s: &mut Scene| {
        for (i, (word, last, _, _)) in (0u32..).zip(&cases) {
            s.set.sample(i).word_raw(*word).last_symbol(*last);
        }
    };
    let drawn = view("debug/checks/word", cases.len(), &[], edit, &fill);
    for (got, (_, _, want, what)) in drawn.iter().zip(&cases) {
        assert_eq!(got, want, "{what}: the word view");
    }
}

/// The word's length: the top 7 bits of its last limb.
const LENGTH_AT: u32 = 25;

/// `w` with its length moved `by`, its integer kept.
fn length_moved(w: [u32; 4], by: u32) -> [u32; 4] {
    [
        w[0],
        w[1],
        w[2],
        (w[3] & ((1 << LENGTH_AT) - 1)) | (fgw_length_raw(w).wrapping_add(by) << LENGTH_AT),
    ]
}

#[test]
fn word_bookkeeping() {
    check_word(&as_built);
}

negative_control!(
    word_bookkeeping,
    "the length and last symbol taken as they are stored",
    expected = "a length one long: the word view",
    check_word(&|s| s.replace("first && last", "true"))
);

/// The words a moved length hides in, their symbols through `letter`.
fn check_hidden_lengths(letter: fn(u32) -> u32) {
    const LONG: u32 = 1;
    const SHORT: u32 = u32::MAX;
    // (symbols, the length's move, `last_symbol` where the word is empty, what the view shows)
    let cases: [(&[u32], u32, u32, Shown); 7] = [
        (&[0, 2, 2], LONG, 0, Shown::Agrees),
        (&[0], LONG, 0, Shown::Agrees),
        (&[], LONG, 0, Shown::Agrees),
        (&[0, 0, 2], SHORT, 0, Shown::Agrees),
        (&[0], SHORT, 0, Shown::Agrees),
        (&[0, 2, 2], SHORT, 0, Shown::Disagrees),
        (&[], LONG, 2, Shown::Disagrees),
    ];
    let fill = |s: &mut Scene| {
        for (i, (symbols, by, empty_last, _)) in (0u32..).zip(&cases) {
            let symbols: Vec<u32> = symbols.iter().map(|&x| letter(x)).collect();
            let (word, last) = appended(&symbols);
            s.set
                .sample(i)
                .word_raw(length_moved(word, *by))
                .last_symbol(last.unwrap_or(*empty_last));
        }
    };
    let drawn = view("debug/checks/word", cases.len(), &[], &as_built, &fill);
    for (got, (symbols, by, _, want)) in drawn.iter().zip(&cases) {
        let way = if *by == LONG { "long" } else { "short" };
        assert_eq!(got, want, "{symbols:?} one {way}: the word view");
    }
}

#[test]
fn word_bookkeeping_misses_a_leading_a() {
    check_hidden_lengths(|s| s);
}

negative_control!(
    word_bookkeeping_misses_a_leading_a,
    "words that start with b, whose length the view does check",
    expected = "[0, 2, 2] one long: the word view",
    check_hidden_lengths(|s| s ^ 2)
);

// ── The drift's shape ────────────────────────────────────────────────────────────────────────────────────────────

/// A latch at `share` of the drift: 1 and above holds it, below does not. The drift, 1.0019 of a power of two, lies just
/// under half a code above one, so its maximum is stored rounded down by nearly the most it can be.
const SHARES: [f32; 5] = [8.0, 1.0, 0.99, 0.5, 0.01];

fn check_drift_shape(edit: &dyn Fn(String) -> String) {
    let r = [[0.6f32, -0.2], [-0.45, 0.55], [-0.15, -0.35]];
    let p = [[0.1f32, 0.3], [-0.25, -0.05], [0.15, -0.25]];
    let m = [0.4f32, 0.35, 0.25];
    let drift = 0.0625f32 * (1.0 + 0.49 / 256.0);
    let e = validation::golden_scene::hamiltonian(r, p, m);
    let l = validation::golden_scene::angular_momentum_z(r, p);
    for quantity in [0.0, 1.0] {
        let fill = |s: &mut Scene| {
            for (i, &share) in (0u32..).zip(&SHARES) {
                let top = drift * share;
                s.set
                    .sample(i)
                    .r(r)
                    .p(p)
                    .E_0(e - drift)
                    .Lz_0(l + drift)
                    .times(500, 0)
                    .drift_max(top, top);
                let ic = s.set.ic(i);
                (ic.m0, ic.m1, ic.m2) = (m[0], m[1], m[2]);
            }
        };
        let drawn = view(
            "debug/accumulators/drift_max_vs_final",
            SHARES.len(),
            &[("u_quantity", quantity)],
            edit,
            &fill,
        );
        for (got, share) in drawn.iter().zip(SHARES) {
            let want = if share < 1.0 {
                Shown::Disagrees
            } else {
                Shown::Other
            };
            assert_eq!(
                *got, want,
                "quantity {quantity}: a maximum of {share} of the drift"
            );
        }
    }
}

#[test]
fn drift_shape_flags_a_broken_latch() {
    check_drift_shape(&as_built);
}

negative_control!(
    drift_shape_flags_a_broken_latch,
    "the ratio drawn, clamped, wherever the maximum stands",
    expected = "a maximum of 0.99 of the drift",
    check_drift_shape(&|s| s.replace("return -1.0;", "return 1.0;"))
);
