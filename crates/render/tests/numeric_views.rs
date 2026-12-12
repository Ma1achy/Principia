//! The numeric field views and the field ramps, rendered through the golden harness's scenes
//! (`validation::golden_scene`; TASK-M1-09):
//! - REQ-RENDER-023: a sample with state = failed and a stored 0.0 renders the ramp colour of 0.0, not the invalid
//!   colour (`debug_fields_raw_*`);
//! - REQ-GEN-012: a diffusion with n < 2 reads NaN and renders the hatch, distinct from a valid slope on the ramp; the
//!   stored sentinels `dmin_pair` 3 and `length` 127 round-trip bit-exact and render as their literal values; `d_min`'s
//!   unset +∞ renders in the "not yet" style, the grey with its dot stipple (R-399; `diffusion_invalid_fit_*`);
//! - REQ-TOOL-023: `d_min`, `dE_max` and `dLz_max` pack and unpack within f16 eps, and their views render their CPU
//!   twins, the unset `d_min` in the "not yet" style (`f16_scalar_views_*`);
//! - REQ-COL-001: the field ramps' invalid lane, the pattern by default and the override colour changing only the
//!   invalid pixels (`field_ramp_*`);
//! - REQ-RENDER-084 (R-400, R-403; TASK-M1-17): `E_0`, `Lz_0` and `C_ty`, whose declared ranges span zero, render on
//!   `ramp_coolwarm`, 0 at the neutral and the two signs on its two sides; `K_0`, `V_0` and `virial_ratio` on
//!   `ramp_viridis`, increasing, `K_0`'s minimum and `V_0`'s most negative value at the dark end, in the views'
//!   default, auto mode (`range_scenes_*`);
//! - every golden scene renders its CPU twin, far enough from every rounding tie that one reference holds on every
//!   backend (`golden_scenes_*`);
//! - REQ-COL-070 (R-436; TASK-M2-31): `rho_ratio` at `+∞` and `V_0` and `E_0` at `−∞` draw the hatch, the image
//!   bit-identical to the one with a NaN in their place, so the measured range left as it was; and `d_min` at its unset
//!   `+∞` draws the "not yet" style, bit-identical to the field ramp's, so the order (the unset line before the
//!   non-finite guard) holds on the GPU (`non_finite_*`).
//!
//! Each test registers its negative control (R-176).

use ledger::gen::numeric::Ramp;
use render::colour::field_ramp::FieldRamp;
use render::present::Rgb;
use validation::golden_scene::{
    self, f16_bits_to_f32, f32_to_f16_bits, fgw_length_raw, row_scene, scene, Colouring, Look,
    Scene, SimState, RANGE_SCENES, STATE_SIM_FAILED,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The largest per-channel difference, linear RGB, between a render and its CPU twin: the renders sit within 6e-7 of
/// their twins on Metal, so 1e-5 leaves a margin and still parts every two looks a test tells apart.
const TOL: f64 = 1e-5;

/// The least distance, in 8-bit steps, of any golden scene's twin from a rounding tie ([`golden_scene::tie_margin`]):
/// some sixty times the 1.5e-4 steps (6e-7 × 255) the renders sit from their twins. A pixel the fragment returns
/// unchanged from a uniform, an outcome swatch, is the same bits on every backend and is not measured
/// (`Scene::tie_checked`; `render/tests/outcome_state.rs` checks its bits).
const MIN_TIE_MARGIN: f64 = 0.01;

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn named(name: &str) -> Scene {
    scene(name).unwrap_or_else(|e| panic!("{e}"))
}

fn render(h: &GpuHarness, s: &Scene) -> Vec<Rgb> {
    s.render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| [p[0], p[1], p[2]].map(f64::from))
        .collect()
}

fn look(s: &Scene, i: u32) -> Look {
    s.look(i).unwrap_or_else(|e| panic!("{e}"))
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
}

/// Checks that every pixel of sample `i` of `image` is `want`'s colour there.
fn check_sample(s: &Scene, image: &[Rgb], i: u32, want: Look, what: &str) {
    let width = s.size().0;
    for (x, y) in s.pixels(i) {
        let got = image[(y * width + x) as usize];
        let colour = want.colour([x, y]);
        assert!(
            near(got, colour),
            "pixel ({x}, {y}) of sample {i} of `{}` is {got:?}, not {what} {colour:?}",
            s.name
        );
    }
}

/// Checks that every pixel of `image` is its CPU twin's ([`Scene::expected`]).
fn check_twin(s: &Scene, image: &[Rgb]) {
    let want = s.expected().unwrap_or_else(|e| panic!("{e}"));
    let width = s.size().0 as usize;
    assert_eq!(image.len(), want.len(), "`{}`: the render's size", s.name);
    for (k, (got, want)) in image.iter().zip(&want).enumerate() {
        assert!(
            near(*got, *want),
            "pixel ({}, {}) of `{}` is {got:?}, which differs from its CPU twin {want:?}",
            k % width,
            k / width,
            s.name
        );
    }
}

/// `image` with sample `i`'s pixels drawn as `look`: the controls' wrong renders.
fn painted(s: &Scene, image: &[Rgb], i: u32, look: Look) -> Vec<Rgb> {
    let width = s.size().0;
    let mut out = image.to_vec();
    for (x, y) in s.pixels(i) {
        out[(y * width + x) as usize] = look.colour([x, y]);
    }
    out
}

/// The ramp's look at the bottom of the measured range: the colour 0.0 takes when it is the scene's least value.
const RAMP_AT_ZERO: Look = Look::Ramp {
    ramp: Ramp::Viridis,
    t: 0.0,
};

/// The CPU read of sample `i` of `s`, through the kernel's read side.
fn read(s: &Scene, i: u32) -> SimState {
    s.read(i)
}

/// Checks that sample 0 of the `dE_max` or `dLz_max` scene is failed, stores 0.0, and renders the ramp colour of 0.0.
fn check_failed_zero(s: &Scene, image: &[Rgb]) {
    let r = read(s, 0);
    assert_eq!(
        r.state, STATE_SIM_FAILED,
        "`{}`: sample 0 is failed",
        s.name
    );
    let (v, _) = s.value(0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(v.to_bits(), 0, "`{}`: sample 0 stores 0.0", s.name);
    assert_eq!(look(s, 0), RAMP_AT_ZERO, "`{}`: 0.0's look", s.name);
    check_sample(s, image, 0, RAMP_AT_ZERO, "the ramp colour of 0.0");
}

#[test]
fn debug_fields_raw_failed_state_zero_renders_the_ramp_colour_of_zero() {
    let h = gpu();
    for name in ["de_max_failed", "dlz_max_failed"] {
        let s = named(name);
        check_failed_zero(&s, &render(&h, &s));
    }
}

negative_control!(
    debug_fields_raw_failed_state_zero_renders_the_ramp_colour_of_zero,
    "a view masking the failed sample, hatching its 0.0, fails the check",
    expected = "not the ramp colour of 0.0",
    {
        let s = named("de_max_failed");
        let image = render(&gpu(), &s);
        check_failed_zero(&s, &painted(&s, &image, 0, Look::Invalid));
    }
);

/// Checks that sample 3 of the `d_min` scene, failed with a stored 0.0, renders on the ramp at 0.0's place: the debug
/// view shows the stored value literally, masking nothing but NaN.
fn check_d_min_failed_zero(s: &Scene, image: &[Rgb]) {
    assert_eq!(read(s, 3).state, STATE_SIM_FAILED, "sample 3 is failed");
    assert_eq!(
        s.value(3).unwrap_or_else(|e| panic!("{e}")).0.to_bits(),
        0,
        "sample 3 stores 0.0"
    );
    let shown = look(s, 3);
    assert!(
        matches!(
            shown,
            Look::Ramp {
                ramp: Ramp::Viridis,
                ..
            }
        ),
        "`d_min`'s 0.0 is not on the ramp: {shown:?}"
    );
    check_sample(s, image, 3, shown, "the ramp colour of 0.0");
}

#[test]
fn debug_fields_raw_d_min_failed_state_zero_is_on_the_ramp() {
    let s = named("d_min");
    check_d_min_failed_zero(&s, &render(&gpu(), &s));
}

negative_control!(
    debug_fields_raw_d_min_failed_state_zero_is_on_the_ramp,
    "a d_min view hatching the failed sample's 0.0 fails the check",
    expected = "not the ramp colour of 0.0",
    {
        let s = named("d_min");
        let image = render(&gpu(), &s);
        check_d_min_failed_zero(&s, &painted(&s, &image, 3, Look::Invalid));
    }
);

/// Checks the diffusion scene: n = 0 and n = 1 read NaN and render the hatch; n = 2, the first valid fit, renders on
/// the ramp; the two are distinct.
fn check_diffusion(s: &Scene, image: &[Rgb]) {
    for i in [0, 1] {
        let r = read(s, i);
        assert!(!r.diffusion_slope_valid, "sample {i}: n < 2 is invalid");
        assert_eq!(r.diffusion.to_bits(), 0x7fc0_0000, "sample {i}: reads NaN");
        assert_eq!(look(s, i), Look::Invalid, "sample {i}'s look");
        check_sample(s, image, i, Look::Invalid, "the hatch");
    }
    assert!(read(s, 2).diffusion_slope_valid, "sample 2: n = 2 is valid");
    let valid = look(s, 2);
    assert!(
        matches!(valid, Look::Ramp { .. }),
        "n = 2's look is {valid:?}"
    );
    check_sample(s, image, 2, valid, "a valid slope's ramp colour");
    for (x, y) in s.pixels(2) {
        assert!(
            !near(valid.colour([x, y]), Look::Invalid.colour([x, y])),
            "a valid slope's colour at ({x}, {y}) is the hatch's"
        );
    }
}

#[test]
fn diffusion_invalid_fit_reads_nan_and_renders_the_hatch() {
    let s = named("diffusion");
    check_diffusion(&s, &render(&gpu(), &s));
}

negative_control!(
    diffusion_invalid_fit_reads_nan_and_renders_the_hatch,
    "a view drawing n = 1 on the ramp, as a valid slope, fails the check",
    expected = "not the hatch",
    {
        let s = named("diffusion");
        let image = render(&gpu(), &s);
        let wrong = Look::Ramp {
            ramp: Ramp::Coolwarm,
            t: 0.5,
        };
        check_diffusion(&s, &painted(&s, &image, 1, wrong));
    }
);

/// A one-row scene of `dmin_pair`'s view, its samples holding the sentinel 3 and the pairs 0, 1 and 2.
fn dmin_pair_scene() -> Scene {
    let mut s = named("length_view");
    for (i, pair) in [3u32, 0, 1, 2, 3, 0, 1, 2].into_iter().enumerate() {
        s.set.sample(i as u32).word([0; 4], 0).dmin_pair(pair);
    }
    s.colouring = Colouring::View("dmin_pair");
    s
}

/// Checks that `dmin_pair`'s 3 and the word `length`'s 127 round-trip bit-exact through the payload and render as
/// their literal values on the ramp, `dbg_sentinel(3)` and `dbg_sentinel(127)` (R-136).
fn check_sentinels(pair: (&Scene, &[Rgb]), length: (&Scene, &[Rgb])) {
    let (s, image) = pair;
    assert_eq!(read(s, 0).dmin_pair, 3, "`dmin_pair`'s 3 round-trips");
    assert_eq!(
        s.value(0).unwrap_or_else(|e| panic!("{e}")).0.to_bits(),
        3.0f32.to_bits()
    );
    check_sample(s, image, 0, Look::Literal(3.0), "the literal 3");
    let (s, image) = length;
    assert_eq!(
        fgw_length_raw(s.set.word(7)),
        127,
        "the word `length`'s 127 round-trips"
    );
    assert_eq!(look(s, 7), Look::Literal(127.0), "127's look");
    check_sample(s, image, 7, Look::Literal(127.0), "the literal 127");
}

#[test]
fn diffusion_invalid_fit_sentinels_round_trip_and_render_literally() {
    let h = gpu();
    let pair = dmin_pair_scene();
    let length = named("length_view");
    let (a, b) = (render(&h, &pair), render(&h, &length));
    check_sentinels((&pair, &a), (&length, &b));
}

negative_control!(
    diffusion_invalid_fit_sentinels_round_trip_and_render_literally,
    "a length view hatching its sentinel, as an invalid value, fails the check",
    expected = "not the literal 127",
    {
        let h = gpu();
        let pair = dmin_pair_scene();
        let length = named("length_view");
        let (a, b) = (render(&h, &pair), render(&h, &length));
        let b = painted(&length, &b, 7, Look::Invalid);
        check_sentinels((&pair, &a), (&length, &b));
    }
);

/// Checks that `samples` of a `d_min` scene, of samples 0 and 1, a forced failure and an unstepped sample, hold the
/// unset f16 +∞ by its bits and render the "not yet" style, pixel by pixel (R-399). A field view draws both; a ramp,
/// a presentation view, draws the failure `#141418` whatever its payload (R-467, R-511 Z3), so only sample 1.
fn check_unset_not_yet(s: &Scene, image: &[Rgb], samples: &[u32]) {
    for &i in samples {
        let packed = s.set.simstate(i).packed_a;
        assert_eq!(packed >> 16, 0x7c00, "sample {i} holds f16 +inf");
        assert_eq!(look(s, i), Look::NotYet, "sample {i}'s look");
        check_sample(s, image, i, Look::NotYet, "the \"not yet\" style");
    }
}

#[test]
fn diffusion_invalid_fit_d_min_unset_renders_not_yet() {
    let s = named("d_min");
    check_unset_not_yet(&s, &render(&gpu(), &s), &[0, 1]);
}

negative_control!(
    diffusion_invalid_fit_d_min_unset_renders_not_yet,
    "a view drawing the unset d_min in the flat grey, before R-399, fails the check",
    expected = "not the \"not yet\" style",
    {
        let s = named("d_min");
        let image = render(&gpu(), &s);
        let flat = Look::Flat(render::present::not_yet());
        check_unset_not_yet(&s, &painted(&s, &image, 1, flat), &[0, 1]);
    }
);

/// f16's machine epsilon, 2⁻¹⁰.
const F16_EPS: f64 = 1.0 / 1024.0;

/// Checks that each of `values` packs into f16 and unpacks within f16 eps of itself, relative, through `round`.
fn check_f16(values: &[f32], round: impl FnMut(f32) -> f32) {
    let mut round = round;
    for &x in values {
        let y = round(x);
        let err = (f64::from(y) - f64::from(x)).abs();
        assert!(
            err <= F16_EPS * f64::from(x).abs(),
            "{x} unpacks as {y}, not within f16 eps"
        );
    }
}

/// The values the f16 check packs: the scenes', both ends of f16's normal range, and a sweep between.
fn f16_values() -> Vec<f32> {
    let mut v = vec![
        6.103_515_6e-5,
        65504.0,
        2.5e-3,
        0.07,
        0.6,
        1.7,
        4.6e-4,
        90.0,
    ];
    v.extend((0..60).map(|k| 2f32.powf(-14.0 + k as f32 * 0.5) * 1.3));
    v
}

#[test]
fn f16_scalar_views_pack_and_unpack_within_f16_eps() {
    let mut s = named("d_min");
    check_f16(&f16_values(), |x| {
        s.set.sample(4).d_min(x).drift_max(x, x);
        let r = read(&s, 4);
        assert_eq!(r.dE_max.to_bits(), r.dLz_max.to_bits(), "{x}: the drifts");
        // The drifts are `log16` since R-632 (payload §2), to 2⁻⁹ relative; `d_min` stays binary16.
        let off = (f64::from(r.dE_max) - f64::from(x)).abs();
        assert!(
            off <= f64::from(x).abs() / 512.0,
            "{x}: the drifts read {}",
            r.dE_max
        );
        r.d_min
    });
    assert_eq!(
        f16_bits_to_f32(f32_to_f16_bits(f32::INFINITY)),
        f32::INFINITY,
        "the unset value round-trips"
    );
}

negative_control!(
    f16_scalar_views_pack_and_unpack_within_f16_eps,
    "a packing that keeps only seven significand bits, bf16's, is not within f16 eps",
    expected = "not within f16 eps",
    check_f16(&f16_values(), |x| f32::from_bits(x.to_bits() & 0xffff_0000))
);

#[test]
fn f16_scalar_views_render_their_twins() {
    let h = gpu();
    for name in ["d_min", "de_max_failed", "dlz_max_failed"] {
        let s = named(name);
        let image = render(&h, &s);
        check_twin(&s, &image);
        if name == "d_min" {
            check_unset_not_yet(&s, &image, &[0, 1]);
            check_sample(&s, &image, 2, Look::Invalid, "the hatch");
        }
    }
}

negative_control!(
    f16_scalar_views_render_their_twins,
    "a d_min view drawing its NaN on the ramp, as a value, differs from its twin",
    expected = "differs from its CPU twin",
    {
        let s = named("d_min");
        let image = render(&gpu(), &s);
        check_twin(&s, &painted(&s, &image, 2, RAMP_AT_ZERO));
    }
);

/// Checks that the field ramp `base` and its override `over` differ exactly at the samples `base` shows invalid,
/// which `over` draws in the override colour.
fn check_override(base: (&Scene, &[Rgb]), over: (&Scene, &[Rgb])) {
    let (s, a) = base;
    let (o, b) = over;
    let width = s.size().0;
    let mut invalid = 0;
    let mut want = a.to_vec();
    for i in 0..s.context.grid.sample_count() {
        let changed = s.pixels(i).into_iter().any(|(x, y)| {
            let k = (y * width + x) as usize;
            !near(a[k], b[k])
        });
        let is_invalid = matches!(look(s, i), Look::Invalid | Look::PresentInvalid);
        assert_eq!(
            changed, is_invalid,
            "`{}` sample {i}: the override changed it: {changed}, but it is invalid: {is_invalid}",
            s.name
        );
        if is_invalid {
            invalid += 1;
            assert_eq!(look(o, i), Look::Override);
            check_sample(o, b, i, Look::Override, "the override colour");
            want = painted(s, &want, i, Look::Override);
        }
    }
    assert!(invalid > 0, "`{}` has an invalid sample", s.name);
    let same = want.iter().zip(b).all(|(w, g)| near(*w, *g));
    assert!(
        same,
        "`{}` is not `{}` with its invalid samples overridden",
        o.name, s.name
    );
}

#[test]
fn field_ramp_override_changes_only_the_invalid_pixels() {
    let h = gpu();
    for (base, over) in [
        ("length_ramp", "length_ramp_override"),
        ("d_min_ramp", "d_min_ramp_override"),
    ] {
        let (s, o) = (named(base), named(over));
        let (a, b) = (render(&h, &s), render(&h, &o));
        check_override((&s, &a), (&o, &b));
    }
}

negative_control!(
    field_ramp_override_changes_only_the_invalid_pixels,
    "an override that also recolours a valid sample fails the check",
    expected = "the override changed it: true, but it is invalid: false",
    {
        let h = gpu();
        let (s, o) = (named("length_ramp"), named("length_ramp_override"));
        let (a, b) = (render(&h, &s), render(&h, &o));
        let b = painted(&o, &b, 2, Look::Override);
        check_override((&s, &a), (&o, &b));
    }
);

/// Checks the ramps' own legs: `length`'s 127 is invalid on its ramp, drawn `#141418` (R-467), and literal in its
/// view; `d_min`'s NaN and its two forced failures, one holding the unset `+∞` and one 0.0, are invalid, `#141418`
/// (R-467, R-511 Z3), and its unstepped sample's unset value is in the "not yet" style, on the ramp as in the view.
fn check_ramp_legs(length: (&Scene, &[Rgb]), d_min: (&Scene, &[Rgb])) {
    let (s, image) = length;
    assert_eq!(look(s, 7), Look::PresentInvalid, "127 on `length`'s ramp");
    check_sample(s, image, 7, Look::PresentInvalid, "#141418");
    assert_eq!(look(&named("length_view"), 7), Look::Literal(127.0));
    let (s, image) = d_min;
    for i in [0, 2, 3] {
        assert_eq!(
            look(s, i),
            Look::PresentInvalid,
            "sample {i} on `d_min`'s ramp"
        );
        check_sample(s, image, i, Look::PresentInvalid, "#141418");
    }
    check_unset_not_yet(s, image, &[1]);
}

#[test]
fn field_ramp_sentinel_and_nan_are_invalid_and_unset_not_yet() {
    let h = gpu();
    let (l, d) = (named("length_ramp"), named("d_min_ramp"));
    let (a, b) = (render(&h, &l), render(&h, &d));
    check_ramp_legs((&l, &a), (&d, &b));
}

negative_control!(
    field_ramp_sentinel_and_nan_are_invalid_and_unset_not_yet,
    "a length ramp drawing 127 on the ramp, as the view does, fails the check",
    expected = "not #141418",
    {
        let h = gpu();
        let (l, d) = (named("length_ramp"), named("d_min_ramp"));
        let (a, b) = (render(&h, &l), render(&h, &d));
        let a = painted(&l, &a, 7, Look::Literal(127.0));
        check_ramp_legs((&l, &a), (&d, &b));
    }
);

#[test]
fn golden_scenes_render_their_twins() {
    let h = gpu();
    for name in golden_scene::NAMES {
        let s = named(name);
        check_twin(&s, &render(&h, &s));
    }
}

negative_control!(
    golden_scenes_render_their_twins,
    "an ftle view hatching a valid sample differs from its twin",
    expected = "differs from its CPU twin",
    {
        let s = named("ftle");
        let image = render(&gpu(), &s);
        check_twin(&s, &painted(&s, &image, 4, Look::Invalid));
    }
);

/// Checks that `pixels` sit at least [`MIN_TIE_MARGIN`] from every rounding tie.
fn check_tie_free(name: &str, pixels: &[Rgb]) {
    let margin = golden_scene::tie_margin(pixels);
    assert!(
        margin >= MIN_TIE_MARGIN,
        "`{name}` sits {margin} 8-bit steps from a rounding tie, nearer than {MIN_TIE_MARGIN}"
    );
}

#[test]
fn golden_scenes_are_tie_free() {
    for name in golden_scene::NAMES {
        let s = named(name);
        check_tie_free(name, &s.tie_checked().unwrap_or_else(|e| panic!("{e}")));
    }
}

negative_control!(
    golden_scenes_are_tie_free,
    "a pixel at 127.5 / 255 sits on a tie",
    expected = "from a rounding tie",
    check_tie_free("a tie", &[[0.0, 0.0, 127.5 / 255.0]])
);

/// Checks a scene of [`RANGE_SCENES`], `values` its field's samples, against its render `image`: a field whose
/// declared range spans zero on `ramp_coolwarm`, 0 at `t = ½`, the neutral, a negative value below and a positive
/// above; any other on `ramp_viridis`, `t` increasing in the value, its least value at `t = 0`, the dark end; every
/// sample its look's colour.
fn check_range_scene(s: &Scene, values: &[f32; 8], image: &[Rgb]) {
    let signed = matches!(s.field(), "E_0" | "Lz_0" | "C_ty");
    let mut placed = Vec::new();
    for (i, &v) in (0u32..).zip(values) {
        let shown = look(s, i);
        let Look::Ramp { ramp, t } = shown else {
            panic!("`{}` sample {i} is {shown:?}, not on a ramp", s.name);
        };
        let want = if signed {
            Ramp::Coolwarm
        } else {
            Ramp::Viridis
        };
        assert_eq!(ramp, want, "`{}` sample {i}'s ramp", s.name);
        if signed {
            let side = if v == 0.0 {
                t == 0.5
            } else if v < 0.0 {
                t < 0.5
            } else {
                t > 0.5
            };
            assert!(
                side,
                "`{}`: {v} is at t = {t}, not on its side of the neutral",
                s.name
            );
        }
        check_sample(s, image, i, shown, "its ramp colour");
        placed.push((v, t));
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        placed.windows(2).all(|w| w[0].1 < w[1].1),
        "`{}` does not increase in the value: {placed:?}",
        s.name
    );
    if !signed {
        assert_eq!(placed[0].1, 0.0, "`{}`'s least value is not dark", s.name);
    }
}

#[test]
fn range_scenes_follow_the_declared_range() {
    let h = gpu();
    for (name, _, values) in RANGE_SCENES {
        let s = named(name);
        check_range_scene(&s, &values, &render(&h, &s));
    }
}

negative_control!(
    range_scenes_follow_the_declared_range,
    "E_0's zero drawn mid-viridis, as before R-400, is not the neutral",
    expected = "not its ramp colour",
    {
        let (name, _, values) = RANGE_SCENES[0];
        let s = named(name);
        let image = render(&gpu(), &s);
        let mid = Look::Ramp {
            ramp: Ramp::Viridis,
            t: 0.5,
        };
        check_range_scene(&s, &values, &painted(&s, &image, 4, mid));
    }
);

// ── R-436 (TASK-M2-31): a non-finite value draws the hatch on the GPU (REQ-COL-070) ──────────────────────────────────

/// The sample of a pole scene that holds the pole's value.
const POLE: u32 = 3;

/// The pole scenes: each field's view over a row of eight samples, its finite values, the pole's value at [`POLE`]
/// (the 0.0 there is replaced), and the pole's f32 bits: `rho_ratio`'s `+∞` at `α = 0`, `V_0`'s and `E_0`'s `−∞` at the
/// collision pole (dd_decoder §3.6).
const POLES: [(&str, [f32; 8], u32); 3] = [
    (
        "rho_ratio",
        [0.2, 0.55, 1.0, 0.0, 1.7, 3.1, 6.5, 12.0],
        0x7f80_0000,
    ),
    (
        "V_0",
        [-2.3, -1.8, -1.35, 0.0, -0.95, -0.6, -0.4, -0.15],
        0xff80_0000,
    ),
    (
        "E_0",
        [-1.25, -0.8, -0.35, 0.0, 0.2, 0.55, 0.9, 1.15],
        0xff80_0000,
    ),
];

/// `field`'s pole scene, sample [`POLE`] holding the f32 bits `bits`.
fn pole_scene(field: &'static str, values: [f32; 8], bits: u32) -> Scene {
    let mut s = row_scene(field, 8, Colouring::View(field)).unwrap_or_else(|e| panic!("{e}"));
    for (i, v) in (0u32..).zip(values) {
        let v = if i == POLE { f32::from_bits(bits) } else { v };
        match field {
            "rho_ratio" => s.set.ic(i).rho_ratio = v,
            "V_0" => s.set.ic(i).V_0 = v,
            _ => {
                s.set.sample(i).E_0(v);
            }
        }
    }
    s
}

/// The canonical quiet NaN's bits, the reference the pole's hatch is compared with.
const QNAN: u32 = 0x7fc0_0000;

/// Checks that `pole`, `field`'s scene at its pole value, and `nan`, the same scene with NaN in its place, render the
/// same image, bit for bit: the pole's tile the hatch, every other pixel unchanged, the measured range included; and
/// that the pole's sample stores the pole's bits, reads invalid on the twin, and the render is its twin.
fn check_pole(field: &str, (s, pole): (&Scene, &[[f32; 4]]), nan: &[[f32; 4]], bits: u32) {
    let (v, _) = s.value(POLE).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(v.to_bits(), bits, "`{field}`'s pole sample stores {v}");
    assert_eq!(look(s, POLE), Look::Invalid, "`{field}`'s pole's look");
    let width = s.size().0 as usize;
    for (k, (a, b)) in pole.iter().zip(nan).enumerate() {
        assert!(
            a.map(f32::to_bits) == b.map(f32::to_bits),
            "pixel ({}, {}) of `{field}` at {} is {a:?}, not the NaN's {b:?}",
            k % width,
            k / width,
            f32::from_bits(bits)
        );
    }
    assert_eq!(pole.len(), nan.len(), "`{field}`: the images' sizes");
    let image: Vec<Rgb> = pole
        .iter()
        .map(|p| [p[0], p[1], p[2]].map(f64::from))
        .collect();
    check_sample(s, &image, POLE, Look::Invalid, "the hatch");
    check_twin(s, &image);
}

/// `s` rendered with its colouring's WGSL as given, `None`, or with `from` replaced by `to`: the controls' wrong view.
fn render_view(h: &GpuHarness, s: &Scene, edit: Option<(&str, &str)>) -> Vec<[f32; 4]> {
    match edit {
        None => s.render(h.device(), h.queue()),
        Some((from, to)) => {
            let src = s.colour().unwrap_or_else(|e| panic!("{e}"));
            assert!(src.contains(from), "`{}`'s view has no `{from}`", s.name);
            s.render_colour(h.device(), h.queue(), &src.replace(from, to))
        }
    }
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Checks every pole scene, each view rendered with `edit` applied (`None` for the views as generated).
fn check_poles(edit: Option<(&str, &str)>) {
    let h = gpu();
    for (field, values, bits) in POLES {
        let s = pole_scene(field, values, bits);
        let nan = pole_scene(field, values, QNAN);
        let (a, b) = (render_view(&h, &s, edit), render_view(&h, &nan, None));
        check_pole(field, (&s, &a), &b, bits);
    }
}

#[test]
fn non_finite_poles_draw_the_hatch_as_nan_does() {
    check_poles(None);
}

/// The non-finite guard as the views write it, and the NaN-alone guard TASK-M1-09 built: the controls' edit.
#[cfg(feature = "controls")]
const GUARD_TEST: (&str, &str) = (
    "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u",
    "bitcast<u32>(raw) == 0x7fc00000u",
);

negative_control!(
    non_finite_poles_draw_the_hatch_as_nan_does,
    "a guard that tests NaN alone draws `rho_ratio`'s +∞ on the ramp, not the hatch",
    expected = "of `rho_ratio` at inf is",
    check_poles(Some(GUARD_TEST))
);

/// Checks that sample 1 of `s`, the `d_min` scene, unstepped and unset, renders in `view` the "not yet" style bit for
/// bit as in `ramp`, the same scene through `d_min`'s field ramp, which tests its unset value first. Sample 0, a forced
/// failure holding the unset value, is the ramp's `#141418` (R-467, R-511 Z3), so it is not compared.
fn check_unset_order(s: &Scene, view: &[[f32; 4]], ramp: &[[f32; 4]]) {
    let width = s.size().0;
    assert_eq!(look(s, 1), Look::NotYet, "sample 1's look");
    for (x, y) in s.pixels(1) {
        let k = (y * width + x) as usize;
        assert!(
            view[k].map(f32::to_bits) == ramp[k].map(f32::to_bits),
            "pixel ({x}, {y}) of the unset `d_min` is {:?}, not the \"not yet\" style {:?}",
            view[k],
            ramp[k]
        );
    }
}

/// `d_min`'s scene, and the same through its field ramp.
fn d_min_and_ramp() -> (Scene, Scene) {
    let s = named("d_min");
    let mut r = named("d_min");
    r.colouring = Colouring::Ramp {
        ramp: FieldRamp::d_min().unwrap_or_else(|e| panic!("{e}")),
        override_on: false,
    };
    (s, r)
}

#[test]
fn non_finite_d_min_unset_stays_not_yet() {
    let h = gpu();
    let (s, r) = d_min_and_ramp();
    let (view, ramp) = (render_view(&h, &s, None), render_view(&h, &r, None));
    check_unset_order(&s, &view, &ramp);
}

negative_control!(
    non_finite_d_min_unset_stays_not_yet,
    "the guard before `d_min`'s unset line draws its +∞ as the hatch",
    expected = "of the unset `d_min` is",
    {
        let h = gpu();
        let (s, r) = d_min_and_ramp();
        let unset =
            "    if (bitcast<u32>(raw) == 0x7f800000u) { return debug_not_yet(ctx.frag_xy); }\n";
        let src = s.colour().unwrap_or_else(|e| panic!("{e}"));
        let guard = src
            .lines()
            .find(|l| l.contains(GUARD_TEST.0))
            .map(|l| format!("{l}\n"))
            .unwrap_or_else(|| panic!("no guard in `d_min`'s view"));
        let swapped = src
            .replace(unset, "@@")
            .replace(&guard, unset)
            .replace("@@", &guard);
        let view = s
            .render_colour(h.device(), h.queue(), &swapped)
            .unwrap_or_else(|e| panic!("{e}"));
        check_unset_order(&s, &view, &render_view(&h, &r, None));
    }
);

mod numeric_view_colours {
    use render::assemble::Declaration;
    use render::colour::field_ramp::FieldRamp;
    use render::present::{self, Rgb};
    use validation::golden_scene::{fgw_length_raw, scene, Colouring, Scene, STATE_SIM_FAILED};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    const TOL: f64 = 1e-5;
    const TILE: u32 = 8;
    const SAMPLES: u32 = 8;
    const QNAN: u32 = 0x7FC0_0000;
    /// f16 +∞ and the f16 quiet NaN, which `unpack2x16float` widens to the canonical f32 quiet NaN.
    const F16_INF: u32 = 0x7C00;
    const F16_QNAN: u32 = 0x7E00;

    /// the requirement's floor of the log field `f`, `ε_f`: its own constants-register entry, `log_floor_<f>` (the requirement
    /// replaces the single ε = 2⁻²⁴; the requirement).
    fn eps(f: &str) -> f64 {
        let name = format!("log_floor_{f}");
        ledger::constants::REGISTER
            .iter()
            .find(|k| k.name == name)
            .unwrap_or_else(|| panic!("the register holds no `{name}`"))
            .number()
    }

    /// the requirement's log compaction, `dbg_log`'s place.
    fn log_place(x: f64, eps: f64) -> f64 {
        1.0 - 1.0 / (1.0 + (1.0 + x.abs() / eps).ln())
    }

    /// What a pixel must show.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Want {
        Hatch,
        /// The "not yet" style.
        NotYet,
        Viridis(f64),
        /// `ramp_coolwarm`.
        Coolwarm(f64),
        Twilight(f64),
        Literal(f32),
        Flat(Rgb),
    }

    /// A presentation view's invalid colour, bounded / nothing yet's `#141418` (the requirement clause 2, D4; colour_composition
    /// §1.4), decoded here from its 8-bit sRGB code.
    fn present_black() -> Rgb {
        present::srgb8([0x14, 0x14, 0x18])
    }

    impl Want {
        fn at(self, x: u32, y: u32) -> Rgb {
            let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            match self {
                Want::Hatch => present::debug_invalid(frag),
                Want::NotYet => present::debug_not_yet(frag),
                Want::Viridis(t) => present::ramp_viridis(t),
                Want::Coolwarm(t) => present::ramp_coolwarm(t),
                Want::Twilight(t) => present::ramp_twilight(t),
                Want::Literal(v) => present::dbg_sentinel(v, frag),
                Want::Flat(c) => c,
            }
        }
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// A fresh scene of eight samples coloured by `colouring`.
    fn fresh(colouring: Colouring) -> Scene {
        let mut s = scene("length_view").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s.size(), (SAMPLES * TILE, TILE), "the scene's row");
        s.set = Synthetic::flat(s.context.grid, 0);
        s.colouring = colouring;
        s
    }

    fn render(h: &GpuHarness, s: &Scene) -> Vec<Rgb> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect()
    }

    fn near(a: Rgb, b: Rgb) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    /// Sample `i`'s pixels.
    fn tile(i: u32) -> impl Iterator<Item = (u32, u32)> {
        (0..TILE).flat_map(move |y| (TILE * i..TILE * (i + 1)).map(move |x| (x, y)))
    }

    /// Checks that every pixel of sample `i` of `image` is `want`'s.
    fn check(image: &[Rgb], i: u32, want: Want, what: &str) {
        for (x, y) in tile(i) {
            let got = image[(y * SAMPLES * TILE + x) as usize];
            let c = want.at(x, y);
            assert!(
                near(got, c),
                "pixel ({x}, {y}) of sample {i} is {got:?}, which is not {what} {want:?} = {c:?}"
            );
        }
    }

    /// `image` with sample `i` drawn as `want`: the controls' wrong renders.
    #[cfg(feature = "controls")]
    fn painted(image: &[Rgb], i: u32, want: Want) -> Vec<Rgb> {
        let mut out = image.to_vec();
        for (x, y) in tile(i) {
            out[(y * SAMPLES * TILE + x) as usize] = want.at(x, y);
        }
        out
    }

    /// The auto-range places of `raws` (`None` for a sample off the ramp): `(raw − min)/(max − min)` over the ramp's.
    fn auto_places(raws: &[Option<f64>]) -> Vec<Option<f64>> {
        let on: Vec<f64> = raws.iter().flatten().copied().collect();
        let lo = on.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = on.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        raws.iter()
            .map(|r| r.map(|r| if hi > lo { (r - lo) / (hi - lo) } else { 0.0 }))
            .collect()
    }

    /// The auto-range places of `raws` for a field whose declared range spans zero: `(raw + M)/(2M)` over the
    /// symmetric `[−M, M]`, `M` the larger magnitude of the measured min and max, so 0 lands at ½.
    fn symmetric_places(raws: &[Option<f64>]) -> Vec<Option<f64>> {
        let on: Vec<f64> = raws.iter().flatten().copied().collect();
        let lo = on.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = on.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let m = lo.abs().max(hi.abs());
        raws.iter()
            .map(|r| r.map(|r| if m > 0.0 { (r + m) / (2.0 * m) } else { 0.0 }))
            .collect()
    }

    /// `packed_a` of sample `i` with its high half, `d_min`, written as the f16 bits `bits` (a bitwise-adversarial payload,
    /// debug_tooling_plan "Synthetic-first").
    fn d_min_bits(s: &mut Scene, i: u32, bits: u32) {
        let w = s.set.simstate(i).packed_a;
        s.set.sample(i).packed_a((w & 0xffff) | (bits << 16));
    }

    // ── debug fields are raw ──────────────────────────────────────────────────────────────────────────

    /// Stored drift maxima, each exact in f16; sample 0 is a failed sample holding 0.0.
    const DRIFTS: [f32; 8] = [0.0, 0.0009765625, 0.25, 1.0, 8.0, 512.0, 0.5, 6.1035156e-5];

    /// The `dE_max` or `dLz_max` scene: sample 0 failed with 0.0, the rest stepped with [`DRIFTS`].
    fn drift_scene(field: &'static str) -> Scene {
        let mut s = fresh(Colouring::View(field));
        s.set
            .sample(0)
            .state(STATE_SIM_FAILED)
            .times(30, 0)
            .drift_max(0.0, 0.0);
        for i in 1..SAMPLES {
            let v = DRIFTS[i as usize];
            s.set.sample(i).times(30, 0).drift_max(v, v);
        }
        s
    }

    /// Checks each sample of a drift view against its log place under `eps` (RANGE_AUTO = 1: the ledger range is
    /// unbounded), sample 0, failed, at 0.0's: the ramp's start, not the hatch.
    fn check_drift(s: &Scene, image: &[Rgb], eps: f64) {
        let read = s.read(0);
        assert_eq!(read.state, STATE_SIM_FAILED, "sample 0 is failed");
        let raws: Vec<Option<f64>> = DRIFTS
            .iter()
            .map(|&v| Some(log_place(f64::from(v), eps)))
            .collect();
        let places = auto_places(&raws);
        assert_eq!(places[0], Some(0.0), "0.0 is the least place");
        for i in 0..SAMPLES {
            check(
                image,
                i,
                Want::Viridis(places[i as usize].unwrap()),
                "the ramp colour of its stored value",
            );
        }
    }

    #[test]
    fn debug_fields_raw_failed_zero_is_the_ramp_colour_of_zero() {
        let h = gpu();
        for f in ["dE_max", "dLz_max"] {
            let s = drift_scene(f);
            assert_eq!(s.read(0).dE_max.to_bits(), 0, "sample 0 stores 0.0");
            check_drift(&s, &render(&h, &s), eps(f));
        }
    }

    negative_control!(
        debug_fields_raw_failed_zero_is_the_ramp_colour_of_zero,
        "a view masking the failed sample with the hatch is caught",
        expected = "is not the ramp colour of its stored value",
        {
            let s = drift_scene("dE_max");
            let image = painted(&render(&gpu(), &s), 0, Want::Hatch);
            check_drift(&s, &image, eps("dE_max"))
        }
    );

    /// The ε check can fail: the same render read against ε = 2⁻²³.
    #[cfg(feature = "controls")]
    mod debug_fields_raw_eps {
        use super::*;
        negative_control!(
            debug_fields_raw_failed_zero_is_the_ramp_colour_of_zero,
            "the render checked against ε = 2^-23 fails",
            expected = "is not the ramp colour of its stored value",
            {
                let s = drift_scene("dLz_max");
                check_drift(&s, &render(&gpu(), &s), 2f64.powi(-23))
            }
        );
    }

    /// `ftle`'s view: the unstepped sample (`ftle_valid` false) is hatched; the rest on the
    /// ramp at their read value's auto place.
    fn ftle_scene() -> Scene {
        let mut s = fresh(Colouring::View("ftle"));
        s.set.sample(0).times(0, 0);
        for (i, sv) in [
            (1u32, 0.2f32),
            (2, 0.9),
            (3, 1.7),
            (4, 2.4),
            (5, 3.3),
            (6, 0.05),
            (7, 1.1),
        ] {
            let mut sh = [[0.0f32; 2]; 3];
            sh[0][0] = 1e-6;
            // Tick 1000: 8 landings, the scenes' 2-landing renormalisation completed four times.
            s.set.sample(i).times(1000, 0).S(sv).r_sh(sh);
        }
        s
    }

    fn check_ftle(s: &Scene, image: &[Rgb]) {
        let reads: Vec<_> = (0..SAMPLES).map(|i| s.read(i)).collect();
        assert!(!reads[0].ftle_valid, "the unstepped sample's ftle is valid");
        assert_eq!(
            reads[0].ftle.to_bits(),
            QNAN,
            "the unstepped sample's ftle is not the canonical NaN"
        );
        let raws: Vec<Option<f64>> = reads
            .iter()
            .map(|r| (r.ftle.to_bits() != QNAN).then_some(f64::from(r.ftle)))
            .collect();
        assert!(
            raws[1..].iter().all(Option::is_some),
            "a stepped sample's ftle reads NaN"
        );
        let places = symmetric_places(&raws);
        for i in 0..SAMPLES {
            match places[i as usize] {
                None => check(image, i, Want::Hatch, "the hatch of a NaN"),
                Some(t) => check(image, i, Want::Coolwarm(t), "the ramp colour of its value"),
            }
        }
    }

    #[test]
    fn debug_fields_raw_ftle_nan_is_hatched() {
        let s = ftle_scene();
        check_ftle(&s, &render(&gpu(), &s));
    }

    negative_control!(
        debug_fields_raw_ftle_nan_is_hatched,
        "a NaN ftle drawn at the ramp's start is caught",
        expected = "is not the hatch of a NaN",
        {
            let s = ftle_scene();
            let image = painted(&render(&gpu(), &s), 0, Want::Coolwarm(0.0));
            check_ftle(&s, &image)
        }
    );

    /// the requirement's leg of the ftle check can fail: a valid sample drawn on viridis at its place.
    #[cfg(feature = "controls")]
    mod debug_fields_raw_ftle_on_viridis {
        use super::*;
        negative_control!(
            debug_fields_raw_ftle_nan_is_hatched,
            "a zero-spanning ftle drawn on viridis rather than cool-warm is caught",
            expected = "is not the ramp colour of its value",
            {
                let s = ftle_scene();
                let image = render(&gpu(), &s);
                let image = painted(&image, 3, Want::Viridis(0.75));
                check_ftle(&s, &image)
            }
        );
    }

    // ── an invalid diffusion fit is NaN; stored sentinels show their literal value ───────────────────────

    fn diffusion_scene() -> Scene {
        let mut s = fresh(Colouring::View("diffusion"));
        // Each sample's `t_end_step`, a tick of 0.001: `t / 125` landings, so 0, 1, 2, 3, 5, 8, 13 and 1.
        for (i, t, c) in [
            (0u32, 0u32, 2.0e-4f32),
            (1, 125, 2.0e-4),
            (2, 250, 4.0e-5),
            (3, 435, -9.0e-4),
            (4, 625, 3.0e-4),
            (5, 1003, 1.1e-3),
            (6, 1625, 2.6e-3),
            (7, 249, -5.0e-4),
        ] {
            s.set.sample(i).times(t, 0).C_ty(c);
        }
        s
    }

    /// Samples with n < 2 read the canonical NaN, invalid, and are hatched; every other is valid and on the ramp, at its
    /// read slope's auto place, and differs from the hatch.
    fn check_diffusion(s: &Scene, image: &[Rgb]) {
        let reads: Vec<_> = (0..SAMPLES).map(|i| s.read(i)).collect();
        let raws: Vec<Option<f64>> = reads
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let n_lt_2 = matches!(i, 0 | 1 | 7);
                assert_eq!(
                    !r.diffusion_slope_valid, n_lt_2,
                    "sample {i}'s fit validity"
                );
                if n_lt_2 {
                    assert_eq!(
                        r.diffusion.to_bits(),
                        QNAN,
                        "sample {i}, n < 2, does not read NaN"
                    );
                    None
                } else {
                    assert!(
                        r.diffusion.is_finite(),
                        "sample {i}'s valid slope is {}",
                        r.diffusion
                    );
                    Some(f64::from(r.diffusion))
                }
            })
            .collect();
        let places = symmetric_places(&raws);
        for i in 0..SAMPLES {
            match places[i as usize] {
                None => check(image, i, Want::Hatch, "the hatch of an invalid fit"),
                Some(t) => {
                    check(image, i, Want::Coolwarm(t), "the ramp colour of its slope");
                    let (x, y) = tile(i).next().unwrap();
                    assert!(
                        !near(Want::Hatch.at(x, y), Want::Coolwarm(t).at(x, y)),
                        "sample {i}'s valid slope is indistinguishable from the hatch"
                    );
                }
            }
        }
    }

    #[test]
    fn diffusion_invalid_fit_reads_nan_and_is_hatched() {
        let s = diffusion_scene();
        check_diffusion(&s, &render(&gpu(), &s));
    }

    negative_control!(
        diffusion_invalid_fit_reads_nan_and_is_hatched,
        "an n = 1 fit drawn as a −1.0 sentinel on the ramp (the retired reading) is caught",
        expected = "is not the hatch of an invalid fit",
        {
            let s = diffusion_scene();
            let image = painted(&render(&gpu(), &s), 1, Want::Literal(-1.0));
            check_diffusion(&s, &image)
        }
    );

    /// The word `length`'s view over lengths 0…76 and the sentinel 127, and `dmin_pair`'s over 0…2 and the sentinel 3.
    const LENGTHS: [u32; 8] = [0, 11, 127, 30, 47, 76, 64, 127];
    const PAIRS: [u32; 8] = [3, 0, 1, 2, 3, 2, 1, 0];

    fn length_scene() -> Scene {
        let mut s = fresh(Colouring::View("length"));
        for (i, l) in LENGTHS.into_iter().enumerate() {
            s.set.sample(i as u32).word([0; 4], l);
        }
        s
    }

    fn pair_scene() -> Scene {
        let mut s = fresh(Colouring::View("dmin_pair"));
        for (i, p) in PAIRS.into_iter().enumerate() {
            s.set.sample(i as u32).dmin_pair(p);
        }
        s
    }

    /// The sentinels round-trip bit-exact and render as their literal values; the length view's other values sit on its
    /// fixed `[0, 76]` (RANGE_AUTO = 0: the ledger range is bounded).
    fn check_sentinels(length: (&Scene, &[Rgb]), pair: (&Scene, &[Rgb])) {
        let (s, image) = length;
        for (i, l) in LENGTHS.into_iter().enumerate() {
            let i = i as u32;
            assert_eq!(
                fgw_length_raw(s.set.word(i)),
                l,
                "the stored length of sample {i}"
            );
            assert_eq!(
                fgw_length_raw(s.read(i).word),
                l,
                "the read length of sample {i}"
            );
            if l == 127 {
                check(image, i, Want::Literal(127.0), "the literal sentinel");
            } else {
                check(
                    image,
                    i,
                    Want::Viridis(f64::from(l) / 76.0),
                    "the ramp colour of its length",
                );
            }
        }
        let (s, image) = pair;
        for (i, p) in PAIRS.into_iter().enumerate() {
            let i = i as u32;
            assert_eq!(s.read(i).dmin_pair, p, "the read dmin_pair of sample {i}");
            if p == 3 {
                check(image, i, Want::Literal(3.0), "the literal sentinel");
            }
        }
    }

    #[test]
    fn diffusion_invalid_fit_sentinels_round_trip_and_show_literally() {
        let h = gpu();
        let (l, p) = (length_scene(), pair_scene());
        let (a, b) = (render(&h, &l), render(&h, &p));
        check_sentinels((&l, &a), (&p, &b));
    }

    negative_control!(
        diffusion_invalid_fit_sentinels_round_trip_and_show_literally,
        "a dmin_pair 3 drawn as a class rather than its literal value is caught",
        expected = "is not the literal sentinel",
        {
            let h = gpu();
            let (l, p) = (length_scene(), pair_scene());
            let (a, b) = (render(&h, &l), render(&h, &p));
            let b = painted(&b, 4, Want::Flat(present::dbg_cat(3, 3)));
            check_sentinels((&l, &a), (&p, &b))
        }
    );

    /// A second control: the length sentinel scaled onto the clamped ramp.
    #[cfg(feature = "controls")]
    mod diffusion_invalid_fit_scaled {
        use super::*;
        negative_control!(
            diffusion_invalid_fit_sentinels_round_trip_and_show_literally,
            "a length 127 scaled by the range (clamped to the ramp's end) is caught",
            expected = "is not the literal sentinel",
            {
                let h = gpu();
                let (l, p) = (length_scene(), pair_scene());
                let (a, b) = (render(&h, &l), render(&h, &p));
                let a = painted(&a, 2, Want::Viridis(1.0));
                check_sentinels((&l, &a), (&p, &b))
            }
        );
    }

    // ── f16 scalars round-trip within f16 eps ───────────────────────────────────────────────────────────

    /// IEEE 754 binary16's machine epsilon, 2⁻¹⁰.
    const F16_EPS: f64 = 1.0 / 1024.0;

    /// Values across f16's normal range, 2⁻¹⁴ … 65504, log-spaced and off the f16 grid.
    fn f16_values() -> Vec<f32> {
        let (lo, hi) = (2f64.powi(-14).ln(), 65504f64.ln());
        (0..=400)
            .map(|k| (lo + (hi - lo) * f64::from(k) / 400.0).exp() as f32)
            .map(|v| v * 1.000_123)
            .filter(|v| *v <= 65504.0)
            .collect()
    }

    /// The `log16` form's resolution, 2⁻⁹ relative (payload §2): `dE_max` and `dLz_max` are `log16` since the requirement.
    const LOG16_EPS: f64 = 1.0 / 512.0;

    /// Each value written to `d_min` reads back within `eps · |x|`, and to `dE_max` and `dLz_max` within the `log16` form's
    /// resolution scaled as `eps` is from f16's, `eps · |x| · LOG16_EPS / F16_EPS`.
    fn check_f16(values: &[f32], eps: f64) {
        let mut s = fresh(Colouring::View("d_min"));
        for &v in values {
            s.set.sample(0).times(10, 0).d_min(v).drift_max(v, v);
            let r = s.read(0);
            let log16 = eps * LOG16_EPS / F16_EPS;
            for (name, got, eps) in [
                ("d_min", r.d_min, eps),
                ("dE_max", r.dE_max, log16),
                ("dLz_max", r.dLz_max, log16),
            ] {
                let err = (f64::from(got) - f64::from(v)).abs();
                assert!(
                    err <= eps * f64::from(v).abs(),
                    "{name} {v} reads back {got}, off by {err:e}, beyond f16 eps"
                );
            }
        }
    }

    #[test]
    fn f16_scalar_views_round_trip_within_f16_eps() {
        check_f16(&f16_values(), F16_EPS);
    }

    negative_control!(
        f16_scalar_views_round_trip_within_f16_eps,
        "a tolerance of a hundredth of f16 eps, which f16 cannot hold, fails",
        expected = "beyond f16 eps",
        check_f16(&f16_values(), F16_EPS / 100.0)
    );

    // ── : d_min's unset value is "not yet", NaN hatched, the rest on the ramp ──────────────

    /// `d_min`'s scene: 0 a forced failure holding +∞; 1 unstepped (fresh); 2 an f16 NaN; 3 f16's largest finite value;
    /// 4 a failed sample whose stored `d_min` is 0.0; 5–7 valid values.
    fn d_min_scene(colouring: Colouring) -> Scene {
        let mut s = fresh(colouring);
        s.set
            .sample(0)
            .state(STATE_SIM_FAILED)
            .times(40, 0)
            .d_min(f32::INFINITY);
        s.set.sample(1).times(0, 0);
        s.set.sample(2).times(40, 0);
        d_min_bits(&mut s, 2, F16_QNAN);
        s.set.sample(3).times(40, 0).d_min(65504.0);
        s.set.sample(4).state(STATE_SIM_FAILED).times(40, 0);
        d_min_bits(&mut s, 4, 0);
        for (i, v) in [(5u32, 0.5f32), (6, 1.75), (7, 6.1035156e-5)] {
            s.set.sample(i).times(40, 0).d_min(v);
        }
        s
    }

    /// What sample `i` of [`d_min_scene`] holds, by its read bits: `None` for the unset value, `Some(None)` for NaN.
    fn d_min_reads(s: &Scene) -> Vec<Option<Option<f64>>> {
        (0..SAMPLES)
            .map(|i| {
                let v = s.read(i).d_min;
                match v.to_bits() {
                    0x7F80_0000 => None,
                    QNAN => Some(None),
                    _ => Some(Some(f64::from(v))),
                }
            })
            .collect()
    }

    fn check_d_min_view(s: &Scene, image: &[Rgb]) {
        let reads = d_min_reads(s);
        for i in [0u32, 1] {
            assert_eq!(
                s.set.simstate(i).packed_a >> 16,
                F16_INF,
                "sample {i} does not store f16 +inf"
            );
            assert_eq!(
                reads[i as usize], None,
                "sample {i} does not read the unset value"
            );
        }
        assert_eq!(
            reads[2],
            Some(None),
            "sample 2 does not read the canonical NaN"
        );
        assert_eq!(reads[4], Some(Some(0.0)), "sample 4 does not read 0.0");
        let raws: Vec<Option<f64>> = reads
            .iter()
            .map(|r| r.flatten().map(|v| log_place(v, eps("d_min"))))
            .collect();
        let places = auto_places(&raws);
        for i in 0..SAMPLES {
            let want = match reads[i as usize] {
                None => Want::NotYet,
                Some(None) => Want::Hatch,
                Some(Some(_)) => Want::Viridis(places[i as usize].unwrap()),
            };
            check(image, i, want, "d_min's look");
        }
        // The style is not one flat colour, and none of its colours is the hatch's or a ramp colour of this view.
        let mut style: Vec<Rgb> = Vec::new();
        for (x, y) in tile(0) {
            let c = Want::NotYet.at(x, y);
            if !style.iter().any(|s| near(*s, c)) {
                style.push(c);
            }
        }
        assert!(style.len() >= 2, "the \"not yet\" style is one flat colour");
        for grey in style {
            for c in ledger::gen::prelude::hatch().colours.map(present::srgb8) {
                assert!(!near(grey, c), "the \"not yet\" style has a hatch colour");
            }
            for k in 0..=1000 {
                assert!(
                    !near(grey, present::ramp_viridis(f64::from(k) / 1000.0)),
                    "the \"not yet\" style has a colour on the ramp"
                );
            }
        }
    }

    #[test]
    fn f16_scalar_views_d_min_unset_is_grey_nan_hatched() {
        let s = d_min_scene(Colouring::View("d_min"));
        check_d_min_view(&s, &render(&gpu(), &s));
    }

    negative_control!(
        f16_scalar_views_d_min_unset_is_grey_nan_hatched,
        "the unstepped sample's unset d_min hatched as if NaN is caught",
        expected = "is not d_min's look",
        {
            let s = d_min_scene(Colouring::View("d_min"));
            let image = painted(&render(&gpu(), &s), 1, Want::Hatch);
            check_d_min_view(&s, &image)
        }
    );

    #[cfg(feature = "controls")]
    mod f16_scalar_views_unset_on_ramp {
        use super::*;
        negative_control!(
            f16_scalar_views_d_min_unset_is_grey_nan_hatched,
            "the forced failure's unset d_min placed at the ramp's end, as +inf compacts, is caught",
            expected = "is not d_min's look",
            {
                let s = d_min_scene(Colouring::View("d_min"));
                let image = painted(&render(&gpu(), &s), 0, Want::Viridis(1.0));
                check_d_min_view(&s, &image)
            }
        );
    }

    /// the requirement's leg can fail: the unset value drawn in the flat grey, as before the requirement.
    #[cfg(feature = "controls")]
    mod f16_scalar_views_unset_flat_grey {
        use super::*;
        negative_control!(
            f16_scalar_views_d_min_unset_is_grey_nan_hatched,
            "the unset d_min drawn in the flat DBG_NOT_YET grey is caught",
            expected = "is not d_min's look",
            {
                let s = d_min_scene(Colouring::View("d_min"));
                let image = painted(&render(&gpu(), &s), 1, Want::Flat(present::not_yet()));
                check_d_min_view(&s, &image)
            }
        );
    }

    // ── the field ramps' invalid lane ────────────────────────────────────────────────────────────────────

    /// A field ramp scene, its override on or off.
    fn ramp_scene(field: &str, override_on: bool) -> Scene {
        let ramp = match field {
            "length" => FieldRamp::length(),
            _ => FieldRamp::d_min(),
        }
        .unwrap_or_else(|e| panic!("{e}"));
        let c = Colouring::Ramp { ramp, override_on };
        match field {
            "length" => {
                let mut s = fresh(c);
                for (i, l) in LENGTHS.into_iter().enumerate() {
                    s.set.sample(i as u32).word([0; 4], l);
                }
                s
            }
            _ => d_min_scene(c),
        }
    }

    /// The override colour the ramp declares, `INVALID_COLOUR`'s default.
    fn override_colour(s: &Scene) -> Rgb {
        let Colouring::Ramp { ramp, .. } = &s.colouring else {
            unreachable!()
        };
        let d = Declaration::parse(&ramp.wgsl()).unwrap_or_else(|e| panic!("{e:?}"));
        let u = d
            .uniforms
            .iter()
            .find(|u| u.name == "INVALID_COLOUR")
            .expect("the ramp declares INVALID_COLOUR");
        [u.default[0], u.default[1], u.default[2]]
    }

    /// The ramp's look of each sample with the override off, and which samples are invalid.
    fn ramp_wants(field: &str, s: &Scene) -> Vec<(Want, bool)> {
        match field {
            "length" => LENGTHS
                .iter()
                .map(|&l| {
                    if l == 127 {
                        (Want::Flat(present_black()), true)
                    } else {
                        (Want::Viridis(f64::from(l) / 76.0), false)
                    }
                })
                .collect(),
            // A `sim_failed` sample draws `#141418` whatever its payload holds, its unset +∞ and its stored 0.0 included
            // (payload §2: a failed sample's scalars are not read).
            _ => d_min_reads(s)
                .into_iter()
                .enumerate()
                .map(|(i, r)| match r {
                    _ if s.read(i as u32).state == STATE_SIM_FAILED => {
                        (Want::Flat(present_black()), true)
                    }
                    None => (Want::NotYet, false),
                    Some(None) => (Want::Flat(present_black()), true),
                    Some(Some(v)) => (Want::Viridis((v / 2.0).clamp(0.0, 1.0)), false),
                })
                .collect(),
        }
    }

    /// With the override off, the invalid pixels draw `#141418` and the rest are on the ramp (or "not yet"); with it on, the
    /// invalid pixels take the declared override colour, which differs from the hatch, and no other pixel changes.
    fn check_ramp(field: &str, off: (&Scene, &[Rgb]), on: (&Scene, &[Rgb])) {
        let wants = ramp_wants(field, off.0);
        assert!(
            wants.iter().any(|w| w.1),
            "`{field}`'s scene has no invalid sample"
        );
        let over = override_colour(on.0);
        for (i, &(want, invalid)) in wants.iter().enumerate() {
            let i = i as u32;
            check(off.1, i, want, &format!("`{field}`'s ramp look"));
            if invalid {
                check(
                    on.1,
                    i,
                    Want::Flat(over),
                    &format!("`{field}`'s override colour"),
                );
                for (x, y) in tile(i) {
                    assert!(
                        !near(over, Want::Hatch.at(x, y)),
                        "`{field}`: the override colour is the hatch's"
                    );
                }
            } else {
                for (x, y) in tile(i) {
                    let k = (y * SAMPLES * TILE + x) as usize;
                    assert!(
                        near(off.1[k], on.1[k]),
                        "`{field}`: the override changed valid pixel ({x}, {y}) of sample {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn field_ramp_invalid_lane_and_override() {
        let h = gpu();
        for field in ["length", "d_min"] {
            let (off, on) = (ramp_scene(field, false), ramp_scene(field, true));
            let (a, b) = (render(&h, &off), render(&h, &on));
            check_ramp(field, (&off, &a), (&on, &b));
        }
    }

    negative_control!(
        field_ramp_invalid_lane_and_override,
        "an override that also recolours d_min's unset \"not yet\" style is caught",
        expected = "the override changed valid pixel",
        {
            let h = gpu();
            let (off, on) = (ramp_scene("d_min", false), ramp_scene("d_min", true));
            let (a, b) = (render(&h, &off), render(&h, &on));
            let over = override_colour(&on);
            let b = painted(&b, 1, Want::Flat(over));
            check_ramp("d_min", (&off, &a), (&on, &b))
        }
    );

    #[cfg(feature = "controls")]
    mod field_ramp_sentinel_on_ramp {
        use super::*;
        negative_control!(
            field_ramp_invalid_lane_and_override,
            "a field ramp showing length's sentinel 127 literally, as a debug view does, is caught",
            expected = "is not `length`'s ramp look",
            {
                let h = gpu();
                let (off, on) = (ramp_scene("length", false), ramp_scene("length", true));
                let (a, b) = (render(&h, &off), render(&h, &on));
                let a = painted(&a, 2, Want::Literal(127.0));
                check_ramp("length", (&off, &a), (&on, &b))
            }
        );
    }

    /// the control: a field ramp that still hatches its invalid lane (length's 127) is caught
    ///.
    #[cfg(feature = "controls")]
    mod field_ramp_hatches_invalid {
        use super::*;
        negative_control!(
            field_ramp_invalid_lane_and_override,
            "a field ramp drawing length's 127 in the hatch, as before the requirement, is caught",
            expected = "is not `length`'s ramp look",
            {
                let h = gpu();
                let (off, on) = (ramp_scene("length", false), ramp_scene("length", true));
                let (a, b) = (render(&h, &off), render(&h, &on));
                let a = painted(&a, 2, Want::Hatch);
                check_ramp("length", (&off, &a), (&on, &b))
            }
        );
    }

    /// the requirements Z3: a field ramp drawing a forced failure's unset +∞ in the "not yet" stipple, as if its
    /// payload were read, is caught.
    #[cfg(feature = "controls")]
    mod field_ramp_failure_stippled {
        use super::*;
        negative_control!(
            field_ramp_invalid_lane_and_override,
            "a field ramp drawing d_min's forced failure (+inf) in the \"not yet\" stipple is caught",
            expected = "is not `d_min`'s ramp look",
            {
                let h = gpu();
                let (off, on) = (ramp_scene("d_min", false), ramp_scene("d_min", true));
                let (a, b) = (render(&h, &off), render(&h, &on));
                let a = painted(&a, 0, Want::NotYet);
                check_ramp("d_min", (&off, &a), (&on, &b))
            }
        );
    }

    // ── the cyclic period is 2π ─────────────────────────────────────────────────────────────────────────

    /// `rho_angle` values: a phase in turns and a whole number of turns added, negative ones included.
    const ANGLES: [(f64, i32); 8] = [
        (0.1, 0),
        (0.3, 1),
        (0.55, -1),
        (0.8, 3),
        (0.95, -2),
        (0.75, -1),
        (0.42, 2),
        (0.2, -3),
    ];

    fn cyclic_scene() -> Scene {
        let mut s = fresh(Colouring::View("rho_angle"));
        for (i, (phase, k)) in ANGLES.into_iter().enumerate() {
            s.set.ic(i as u32).rho_angle = ((phase + f64::from(k)) * std::f64::consts::TAU) as f32;
        }
        s
    }

    /// Each angle sits on `ramp_twilight` at its phase, `fract(x / period)` (RANGE_AUTO = 0: the fixed [0, 1]).
    fn check_cyclic(image: &[Rgb], period: f64) {
        for (i, (phase, k)) in ANGLES.into_iter().enumerate() {
            let x = ((phase + f64::from(k)) * std::f64::consts::TAU) as f32;
            let t = (f64::from(x) / period).rem_euclid(1.0);
            check(
                image,
                i as u32,
                Want::Twilight(t),
                "the twilight colour of its phase",
            );
        }
    }

    #[test]
    fn cyclic_view_places_whole_turns_together() {
        let s = cyclic_scene();
        check_cyclic(&render(&gpu(), &s), std::f64::consts::TAU);
    }

    negative_control!(
        cyclic_view_places_whole_turns_together,
        "the render read with a period of 360 (degrees) fails",
        expected = "is not the twilight colour of its phase",
        {
            let s = cyclic_scene();
            check_cyclic(&render(&gpu(), &s), 360.0)
        }
    );
}
