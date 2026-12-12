//! The diffusion view reads the ledger's streaming slope (REQ-RENDER-028; R-17, R-245; dd_simstate_payload §4, §5):
//! a fixture whose co-moments `mean_y` and `C_ty` are streamed through the kernel's Welford update
//! (`kernel::driver::welford`) from series of known slope, one per sample, sampled at the landings, `h = Δ_sync`, at
//! landing counts `n = 0, 1, 2, 3, 10, 40, 64, 80`, each sample's `t_end_step` a tick of 0.001 in its last interval:
//! - `diffusion_sentinel_streaming_reads_the_slope`: through the read side, the predicate `n ≥ 2` reads the landings
//!   of the sample's own `t_end_step`, `n = ⌊t_end_step·τ/Δ_sync⌋`: `n = 0` and `n = 1` read the canonical NaN and are
//!   invalid, whatever `C_ty` holds, and every `n ≥ 2` is valid and reads its series' slope.
//! - `diffusion_sentinel_streaming_renders_the_hatch`: on the GPU, the view hatches `n = 0` and `n = 1` and draws
//!   every valid slope on its ramp, the image its CPU twin.
//!
//! Each test registers its negative control (R-176).

use render::present::Rgb;
use validation::golden_scene::{scene, Colouring, Look, Scene};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::welford::Welford;

/// The canonical quiet NaN an invalid fit reads (R-245; lowering Part 3a).
const QNAN: u32 = 0x7fc0_0000;

/// The ticks of one landing at the scenes' tick 0.001 and `Δ_sync` = 1/8: a tick `t` has completed `t / 125` landings.
const M: u32 = 125;

/// The compiled-in `Δ_sync`, the Welford samples' spacing.
const H: f32 = 0.125;

/// The fixture's landing counts, one per sample: the two invalid counts (fewer than two landings is no fit), the first valid fit, and five more up to
/// the scenes' horizon of 10000 ticks, 80 landings.
const N: [u32; 8] = [0, 1, 2, 3, 10, 40, 64, 80];

/// Each sample's ticks past its last landing: some on the landing, some inside the interval, one at its last tick.
const PAST: [u32; 8] = [0, M - 1, 0, 60, 7, 0, 100, 0];

/// Each sample's series, `y_k = y₀ + b·t_k` at `t_k = k·h`, `k = 1 … n`: its start `y₀` and slope `b`, signed, with
/// every `y` in `[0, 4]`, the range of payload §4's `y` (a squared shape-sphere chord).
const SERIES: [(f32, f32); 8] = [
    (1.0, 7.0),
    (1.5, -9.0),
    (1.0, 10.0),
    (3.5, -8.0),
    (1.0, 2.0),
    (3.5, -0.6),
    (1.0, 0.35),
    (1.0, 0.2),
];

/// An update rule: the kernel's, or a control's faulty one.
type Update = fn(Welford<f32>, f32, u32, f32) -> Welford<f32>;

fn kernel_update(w: Welford<f32>, y: f32, n: u32, h: f32) -> Welford<f32> {
    w.update(y, n, h)
}

/// The fixture: the `diffusion` golden scene with each sample's `t_end_step` inside its `n`-th interval, and `mean_y`
/// and `C_ty` those of its series streamed through `update` at the landings, `h = Δ_sync`.
fn fixture(update: Update) -> Scene {
    let mut s = scene("diffusion").unwrap_or_else(|e| panic!("{e}"));
    for (i, ((&n, &(y0, b)), &past)) in N.iter().zip(&SERIES).zip(&PAST).enumerate() {
        let w = (1..=n).fold(Welford::default(), |w, k| {
            update(w, y0 + b * (k as f32 * H), k, H)
        });
        s.set
            .sample(i as u32)
            .times(n * M + past, 0)
            .mean_y(w.mean_y)
            .C_ty(w.c_ty);
    }
    s.colouring = Colouring::View("diffusion");
    s
}

/// Checks that, through the read side, `n < 2` reads NaN and is invalid, and each `n ≥ 2` is valid and reads its
/// series' slope `b` within `10⁻⁴` relative, f32 rounding: the kernel's stream is within `10⁻⁶` of every slope here,
/// and the post-insertion deviation off by a share of the slope (the control).
fn check_reads(s: &Scene) {
    for (i, (&n, &(_, b))) in N.iter().zip(&SERIES).enumerate() {
        let r = s.read(i as u32);
        if n < 2 {
            assert!(!r.diffusion_slope_valid, "n = {n} is valid");
            assert_eq!(
                r.diffusion.to_bits(),
                QNAN,
                "n = {n} reads {}, not NaN",
                r.diffusion
            );
        } else {
            assert!(r.diffusion_slope_valid, "n = {n} is invalid");
            assert!(
                (r.diffusion - b).abs() <= 1e-4 * b.abs(),
                "n = {n} reads {}, not its series' slope {b}",
                r.diffusion
            );
        }
    }
}

#[test]
fn diffusion_sentinel_streaming_reads_the_slope() {
    check_reads(&fixture(kernel_update));
}

#[cfg(feature = "controls")]
/// The update with the post-insertion time deviation `t_n − mean_t(n) = (n − 1)·h/2`, which payload §4 rules out.
fn post_insertion(w: Welford<f32>, y: f32, n: u32, h: f32) -> Welford<f32> {
    let mean_y = w.mean_y + (y - w.mean_y) / n as f32;
    Welford {
        mean_y,
        c_ty: w.c_ty + (n as f32 - 1.0) * h / 2.0 * (y - mean_y),
    }
}

negative_control!(
    diffusion_sentinel_streaming_reads_the_slope,
    "co-moments streamed with the post-insertion time deviation read a slope not their series'",
    expected = "not its series' slope",
    check_reads(&fixture(post_insertion))
);

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// `s` rendered, linear RGB.
fn render(h: &GpuHarness, s: &Scene) -> Vec<Rgb> {
    s.render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| [p[0], p[1], p[2]].map(f64::from))
        .collect()
}

/// The largest per-channel difference, linear RGB, between a render and its CPU twin, as `numeric_views.rs` has it:
/// the renders sit within 6e-7 of their twins on Metal.
const TOL: f64 = 1e-5;

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
}

/// Checks the render `image` of `s`: samples with `n < 2` hatched, every other on its ramp, and every pixel its CPU
/// twin's.
fn check_render(s: &Scene, image: &[Rgb]) {
    let width = s.size().0;
    for (i, &n) in N.iter().enumerate() {
        let look = s.look(i as u32).unwrap_or_else(|e| panic!("{e}"));
        if n < 2 {
            assert_eq!(look, Look::Invalid, "n = {n}'s look");
        } else {
            assert!(
                matches!(look, Look::Ramp { .. }),
                "n = {n}'s look is {look:?}"
            );
        }
        for (x, y) in s.pixels(i as u32) {
            let got = image[(y * width + x) as usize];
            let want = look.colour([x, y]);
            assert!(
                near(got, want),
                "pixel ({x}, {y}) of n = {n} is {got:?}, not its look's {want:?}"
            );
        }
    }
}

#[test]
fn diffusion_sentinel_streaming_renders_the_hatch() {
    let s = fixture(kernel_update);
    check_render(&s, &render(&gpu(), &s));
}

negative_control!(
    diffusion_sentinel_streaming_renders_the_hatch,
    "a view drawing n = 1 on the ramp, as a divided slope would place it, is not the hatch",
    expected = "not its look's",
    {
        let s = fixture(kernel_update);
        let mut image = render(&gpu(), &s);
        let width = s.size().0;
        let wrong = Look::Ramp {
            ramp: ledger::gen::numeric::Ramp::Coolwarm,
            t: 0.5,
        };
        for (x, y) in s.pixels(1) {
            image[(y * width + x) as usize] = wrong.colour([x, y]);
        }
        check_render(&s, &image);
    }
);

mod diffusion_reads_t_end {
    use render::present::{self, Rgb};
    use validation::golden_scene::{scene, Colouring, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const QNAN: u32 = 0x7fc0_0000;
    const U32: f64 = f32::EPSILON as f64 / 2.0;
    const TOL: f64 = 1e-5;

    /// The ticks of one landing at the scenes' tick 0.001: a tick `t` has completed `t / 125` landings.
    const M: u32 = 125;

    /// The compiled-in `Δ_sync`, the Welford samples' spacing `h`.
    const H: f64 = 0.125;

    /// Per sample: `t_end_step`, the other time field `t_dmin_step`, each a tick, and `C_ty`; the landings of the two
    /// differ on every sample.
    const SAMPLES: [(u32, u32, f32); 8] = [
        (0, 7 * M + 30, 3.5e2),
        (M + 10, 9 * M, -2.0e-1),
        (2 * M + 3, M, 4.0e-6),
        (3 * M, 40 * M, -7.5e-5),
        (11 * M + 90, 2 * M, 2.2e-3),
        (50 * M + 1, 4 * M, -1.3e-1),
        (64 * M, 3 * M, 9.0e1),
        (80 * M, 80 * M - 1, 4.4e2),
    ];

    fn fixture() -> Scene {
        let mut s = scene("diffusion").unwrap_or_else(|e| panic!("{e}"));
        for (i, &(n, other, c)) in SAMPLES.iter().enumerate() {
            s.set.sample(i as u32).times(n, other).C_ty(c);
        }
        s.colouring = Colouring::View("diffusion");
        s
    }

    /// `C_tt(n)` in f64 (payload §4).
    fn c_tt(n: u32, h: f64) -> f64 {
        let n = f64::from(n);
        h * h * n * (n * n - 1.0) / 12.0
    }

    /// Checks each sample's read against the slope over the landings `count(t_end_step, t_dmin_step)`: NaN below 2,
    /// else `C_ty/C_tt` within `7u` relative (five roundings of `C_tt`, its division, and `h`'s square is exact).
    fn check_reads(s: &Scene, count: fn(u32, u32) -> u32) {
        for (i, &(n_end, other, c)) in SAMPLES.iter().enumerate() {
            let n = count(n_end, other);
            let r = s.read(i as u32);
            if n < 2 {
                assert!(!r.diffusion_slope_valid, "sample {i}, n = {n}: valid");
                assert_eq!(r.diffusion.to_bits(), QNAN, "sample {i}, n = {n}: not NaN");
            } else {
                let want = f64::from(c) / c_tt(n, H);
                assert!(r.diffusion_slope_valid, "sample {i}, n = {n}: invalid");
                assert!(
                    (f64::from(r.diffusion) - want).abs() <= 7.0 * U32 * want.abs(),
                    "sample {i}, n = {n}: reads {}, not C_ty/C_tt(n) = {want}",
                    r.diffusion
                );
            }
        }
    }

    #[test]
    fn diffusion_reads_t_end_step() {
        check_reads(&fixture(), |t, _| t / M);
    }

    negative_control!(
        diffusion_reads_t_end_step,
        "the slope over the sample's other time field, t_dmin_step, is not what it reads",
        expected = "sample 0, n = 7",
        check_reads(&fixture(), |_, other| other / M)
    );

    mod per_tick {
        use super::*;

        negative_control!(
            diffusion_reads_t_end_step,
            "the slope over every tick, the per-step form, is not what it reads",
            expected = "sample 1, n = 135",
            check_reads(&fixture(), |t, _| t)
        );
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn render(s: &Scene) -> Vec<Rgb> {
        let h = gpu();
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect()
    }

    fn near(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    fn hatch(x: u32, y: u32) -> Rgb {
        present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5])
    }

    /// Checks that the samples whose landings are `hatched` are drawn with the hatch at every pixel, and every other
    /// sample off it at some.
    fn check_hatch(s: &Scene, image: &[Rgb], hatched: fn(u32) -> bool) {
        let width = s.size().0;
        for (i, &(t, ..)) in SAMPLES.iter().enumerate() {
            let n = t / M;
            let px = s.pixels(i as u32);
            let on = px
                .iter()
                .filter(|&&(x, y)| near(image[(y * width + x) as usize], hatch(x, y)))
                .count();
            if hatched(n) {
                assert_eq!(on, px.len(), "sample {i}, n = {n}: not hatched");
            } else {
                assert!(on < px.len(), "sample {i}, n = {n}: hatched");
            }
        }
    }

    #[test]
    fn diffusion_view_hatches_below_two() {
        let s = fixture();
        check_hatch(&s, &render(&s), |n| n < 2);
    }

    negative_control!(
        diffusion_view_hatches_below_two,
        "n = 2, the first valid fit, is not hatched",
        expected = "n = 2: not hatched",
        {
            let s = fixture();
            check_hatch(&s, &render(&s), |n| n < 3);
        }
    );

    /// `mean_y` values across its declared range, both ends included.
    const MEAN_Y: [f32; 8] = [0.0, 0.3, 0.9, 1.5, 2.0, 2.7, 3.4, 4.0];

    fn mean_y_scene() -> Scene {
        let mut s = scene("diffusion").unwrap_or_else(|e| panic!("{e}"));
        for (i, &v) in MEAN_Y.iter().enumerate() {
            s.set.sample(i as u32).times(10, 0).mean_y(v);
        }
        s.colouring = Colouring::View("mean_y");
        s
    }

    /// Checks every pixel of sample `i` against `want(v)`.
    fn check_mean_y(s: &Scene, image: &[Rgb], want: fn(f64) -> Rgb) {
        let width = s.size().0;
        for (i, &v) in MEAN_Y.iter().enumerate() {
            let c = want(f64::from(v));
            for (x, y) in s.pixels(i as u32) {
                let got = image[(y * width + x) as usize];
                assert!(near(got, c), "mean_y = {v} draws {got:?}, not {c:?}");
            }
        }
    }

    #[test]
    fn mean_y_view_viridis_fixed() {
        let s = mean_y_scene();
        check_mean_y(&s, &render(&s), |v| present::ramp_viridis(v / 4.0));
    }

    negative_control!(
        mean_y_view_viridis_fixed,
        "the requirement's provisional cool-warm over the symmetric [−4, 4] is not what the view draws",
        expected = "draws",
        {
            let s = mean_y_scene();
            check_mean_y(&s, &render(&s), |v| present::ramp_coolwarm((v + 4.0) / 8.0));
        }
    );
}
