//! The golden harness's synthetic scenes (`validation::golden_scene`; RQ-229; TASK-M1-09) and their binary,
//! `golden_harness`: each scene holds the samples its case documents, reads each field through the kernel's read side,
//! sets its node's params, renders its CPU twin on the GPU, and stays clear of every rounding tie; the binary lists the
//! scenes and writes a scene's render in the float image's format. The renders' meaning, per acceptance line, is
//! `render/tests/numeric_views.rs`'s.
//!
//! Each test registers its negative control (R-176).

use std::process::Command;

use kernel::payload::SimState;
use render::present::Rgb;
use validation::decode_preset::twin_margin;
use validation::golden_scene::{self, encode_image, scene, tie_margin, Colouring, Look, Scene};
use validation::gpu::GpuHarness;
use validation::negative_control;

fn named(name: &str) -> Scene {
    scene(name).unwrap_or_else(|e| panic!("{e}"))
}

/// A look's kind: `I`nvalid, `L`iteral, `N`ot yet, `R`amp, `O`verride, `F`lat, `B`ackground, `P`resentation's invalid
/// colour, `D`rift view.
fn kind(l: Look) -> char {
    match l {
        Look::Background => 'B',
        Look::PresentInvalid => 'P',
        Look::Invalid => 'I',
        Look::Literal(_) => 'L',
        Look::NotYet => 'N',
        Look::Ramp { .. } => 'R',
        Look::Override => 'O',
        Look::Flat(_) => 'F',
        Look::Drift { .. } => 'D',
    }
}

/// The kinds of `s`'s samples.
fn kinds(s: &Scene) -> String {
    (0..s.context.grid.sample_count())
        .map(|i| kind(s.look(i).unwrap_or_else(|e| panic!("{e}"))))
        .collect()
}

/// Each scene: its field and its samples' kinds.
const SCENES: [(&str, &str, &str); 29] = [
    ("ftle", "ftle", "IIRRRRRR"),
    ("diffusion", "diffusion", "IIRRRRRR"),
    ("de_max_failed", "dE_max", "RRRRRRRR"),
    ("dlz_max_failed", "dLz_max", "RRRRRRRR"),
    ("d_min", "d_min", "NNIRRRRR"),
    ("length_view", "length", "RRRRRRRL"),
    ("length_ramp", "length", "RRRRRRRP"),
    ("length_ramp_override", "length", "RRRRRRRO"),
    ("d_min_ramp", "d_min", "PNPPRRRR"),
    ("d_min_ramp_override", "d_min", "ONOORRRR"),
    ("outcome", "state", "FFFFFFFFFFFFFFFFBBBBFFB"),
    ("outcome_edited", "state", "FFFFFFFFFFFFFFFFBBBBFFB"),
    ("state_view", "state", "FFFFFF"),
    ("detail_view", "detail", "FFFFFFFFFFFFFFFFFF"),
    ("e_0_signed", "E_0", "RRRRRRRR"),
    ("lz_0_signed", "Lz_0", "RRRRRRRR"),
    ("c_ty_signed", "C_ty", "RRRRRRRR"),
    ("k_0", "K_0", "RRRRRRRR"),
    ("v_0", "V_0", "RRRRRRRR"),
    ("virial_ratio", "virial_ratio", "RRRRRRRR"),
    ("set_state", "state", "FFFFFFFF"),
    ("known_escaper", "state", "FFFFFFFF"),
    ("energy_drift_ramp", "energy_drift", "DDDDDDDD"),
    ("adversarial_state", "state", "FFFFFFFF"),
    ("adversarial_detail", "detail", "FFFFFFFF"),
    ("adversarial_saturated", "saturated", "FFFFFFFF"),
    ("adversarial_dmin_pair", "dmin_pair", "FLFFFLFF"),
    ("adversarial_last_symbol", "last_symbol", "FFFIIFFF"),
    ("forced_failure", "detail", "FFFFFFFF"),
];

/// The scenes not coloured by a catalogue view: the field ramps' and the outcome palette's.
const NOT_VIEWS: [&str; 7] = [
    "length_ramp",
    "length_ramp_override",
    "d_min_ramp",
    "d_min_ramp_override",
    "outcome",
    "outcome_edited",
    "known_escaper",
];

/// Checks that scene `name` colours `field` and shows `want`'s kinds.
fn check_scene(name: &str, field: &str, want: &str) {
    let s = named(name);
    assert_eq!(s.name, name);
    assert_eq!(s.field(), field, "`{name}`'s field");
    let view = matches!(s.colouring, Colouring::View(_));
    assert_eq!(
        view,
        !NOT_VIEWS.contains(&name),
        "`{name}` is coloured by a view: {view}"
    );
    assert_eq!(
        kinds(&s),
        want,
        "`{name}`'s samples show {}, not {want}",
        kinds(&s)
    );
}

#[test]
fn golden_scene_scenes_hold_their_samples() {
    assert_eq!(golden_scene::NAMES.len(), SCENES.len());
    for ((name, field, want), listed) in SCENES.iter().zip(golden_scene::NAMES) {
        assert_eq!(*name, listed, "the scenes' order");
        check_scene(name, field, want);
    }
    for name in ["de_max_failed", "dlz_max_failed"] {
        let s = named(name);
        let t = |i| match s.look(i) {
            Ok(Look::Ramp { t, .. }) => t,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            (t(0), t(7)),
            (0.0, 1.0),
            "`{name}`: 0.0 and the largest drift end the range"
        );
    }
}

negative_control!(
    golden_scene_scenes_hold_their_samples,
    "the override scene expected to draw its NaN #141418, as the default scene does, fails the check",
    expected = "`d_min_ramp_override`'s samples show",
    check_scene("d_min_ramp_override", "d_min", "PNPPRRRR")
);

#[test]
fn golden_scene_unknown_is_refused() {
    match scene("no_such_scene") {
        Ok(_) => panic!("an unknown scene loaded"),
        Err(e) => assert!(
            e.contains("no golden scene `no_such_scene`; the scenes are ftle, diffusion"),
            "{e}"
        ),
    }
    let mut s = named("length_view");
    s.colouring = Colouring::View("no_such_field");
    check_colour_refused(&s, "the catalogue has no view of `no_such_field`");
}

/// Checks that `s`'s colour is refused naming `why`.
fn check_colour_refused(s: &Scene, why: &str) {
    match s.colour() {
        Ok(_) => panic!("`{}`'s colour is accepted", s.field()),
        Err(e) => assert!(e.contains(why), "{e}"),
    }
}

negative_control!(
    golden_scene_unknown_is_refused,
    "a catalogued field's view is accepted",
    expected = "`ftle`'s colour is accepted",
    {
        let mut s = named("length_view");
        s.colouring = Colouring::View("ftle");
        check_colour_refused(&s, "the catalogue has no view");
    }
);

/// Checks that scene `name`'s `value` is the kernel read's `want` of each sample.
fn check_value(s: &Scene, want: impl Fn(&kernel::payload::SimState) -> (f32, bool)) {
    for i in 0..8 {
        let (v, gate) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
        let (w, g) = want(&s.read(i));
        assert_eq!(
            (v.to_bits(), gate),
            (w.to_bits(), g),
            "`{}` sample {i}: the value is not the field's read",
            s.name
        );
    }
}

#[test]
fn golden_scene_value_reads_the_field() {
    check_value(&named("ftle"), |r| (r.ftle, r.ftle_valid));
    check_value(&named("diffusion"), |r| {
        (r.diffusion, r.diffusion_slope_valid)
    });
    check_value(&named("de_max_failed"), |r| (r.dE_max, true));
    check_value(&named("dlz_max_failed"), |r| (r.dLz_max, true));
    check_value(&named("d_min"), |r| (r.d_min, true));
    check_value(&named("length_ramp"), |r| {
        (golden_scene::fgw_length_raw(r.word) as f32, true)
    });
    let mut s = named("length_view");
    for i in 0..8 {
        s.set.sample(i).dmin_pair(i % 4);
    }
    s.colouring = Colouring::View("dmin_pair");
    check_value(&s, |r| (r.dmin_pair as f32, true));
}

negative_control!(
    golden_scene_value_reads_the_field,
    "dLz_max's scene read as dE_max differs",
    expected = "the value is not the field's read",
    check_value(&named("dlz_max_failed"), |r| (r.dE_max, true))
);

/// Checks scene `name`'s params: `want`.
fn check_params(name: &str, want: &[(&str, Vec<f64>)]) {
    let got = named(name).params().unwrap_or_else(|e| panic!("{e}"));
    let got: Vec<(&str, Vec<f64>)> = got.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
    assert_eq!(got, want, "`{name}`'s params");
}

#[test]
fn golden_scene_params_are_the_nodes() {
    let s = named("ftle");
    let values: Vec<f32> = (0..8)
        .map(|i| s.value(i).unwrap_or_else(|e| panic!("{e}")).0)
        .collect();
    assert_eq!(
        s.params().unwrap_or_else(|e| panic!("{e}")),
        vec![("u_range".to_owned(), vec![0.15f32.into(), 3.05f32.into()])],
        "ftle's measured range, over {values:?}"
    );
    check_params("length_ramp", &[("INVALID_OVERRIDE", vec![0.0])]);
    check_params("length_ramp_override", &[("INVALID_OVERRIDE", vec![1.0])]);
    let mut pair = named("length_view");
    pair.colouring = Colouring::View("dmin_pair");
    assert!(pair.params().unwrap_or_else(|e| panic!("{e}")).is_empty());
}

negative_control!(
    golden_scene_params_are_the_nodes,
    "the override scene's params are not the pattern's",
    expected = "`length_ramp_override`'s params",
    check_params("length_ramp_override", &[("INVALID_OVERRIDE", vec![0.0])])
);

#[test]
fn golden_scene_pixels_are_the_samples_tile() {
    let s = named("ftle");
    assert_eq!(s.size(), (64, 8));
    for i in 0..8 {
        check_tile(&s, i, 8 * i);
    }
}

/// Checks that sample `i`'s pixels are the 8 × 8 tile from column `x0`.
fn check_tile(s: &Scene, i: u32, x0: u32) {
    let px = s.pixels(i);
    let want: Vec<(u32, u32)> = (0..8)
        .flat_map(|y| (x0..x0 + 8).map(move |x| (x, y)))
        .collect();
    assert_eq!(px, want, "sample {i}'s pixels are not its tile");
}

negative_control!(
    golden_scene_pixels_are_the_samples_tile,
    "sample 1's pixels are not sample 0's tile",
    expected = "sample 1's pixels are not its tile",
    check_tile(&named("ftle"), 1, 0)
);

/// The largest per-channel difference between a render and its twin the check allows.
const TOL: f64 = 1e-5;

/// Checks `image` against `s`'s twin.
fn check_twin(s: &Scene, image: &[[f32; 4]]) {
    let want = s.expected().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(image.len(), want.len());
    for (k, (got, want)) in image.iter().zip(&want).enumerate() {
        let near = (0..3).all(|c| (f64::from(got[c]) - want[c]).abs() <= TOL) && got[3] == 1.0;
        assert!(
            near,
            "`{}` pixel {k}: {got:?} differs from its CPU twin {want:?}",
            s.name
        );
    }
}

#[test]
fn golden_scene_renders_its_twin() {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for name in golden_scene::NAMES {
        let s = named(name);
        let image = s
            .render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"));
        check_twin(&s, &image);
    }
}

negative_control!(
    golden_scene_renders_its_twin,
    "the override scene's render against the pattern scene's twin differs",
    expected = "differs from its CPU twin",
    {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let image = named("length_ramp_override")
            .render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"));
        check_twin(&named("length_ramp"), &image);
    }
);

/// Checks that `pixels` sit `want` 8-bit steps from a tie, within 1e-9.
fn check_margin(pixels: &[Rgb], want: f64) {
    let got = tie_margin(pixels);
    assert!(
        got == want || (got - want).abs() < 1e-9,
        "the margin is {got}, not {want}"
    );
}

#[test]
fn golden_scene_tie_margin_measures_the_nearest_tie() {
    check_margin(&[[0.0, 0.0, 0.0]], 0.5);
    check_margin(&[[1.0, 1.0, 1.0]], 0.5);
    check_margin(&[[2.0, -1.0, 0.0]], 0.5);
    check_margin(&[[0.25 / 255.0, 0.0, 1.0]], 0.25);
    check_margin(&[[0.0, 0.0, 0.0], [0.0, 10.4 / 255.0, 0.0]], 0.1);
    check_margin(&[], f64::INFINITY);
}

#[test]
fn golden_twin_margin_leaves_out_only_an_exact_half() {
    let near = 0.5 + 1e-6;
    assert_eq!(twin_margin(&[[0.5, 0.5, 0.5]]), 0.5);
    assert!(twin_margin(&[[0.5, near, 0.0]]) < 1e-3);
    assert!(twin_margin(&[[0.5, 0.2, 0.0]]) > 0.0);
}

negative_control!(
    golden_twin_margin_leaves_out_only_an_exact_half,
    "a channel one part in a million off a half is a tie",
    expected = "assertion",
    assert!(twin_margin(&[[0.5, 0.5 + 1e-6, 0.0]]) >= 0.02)
);

negative_control!(
    golden_scene_tie_margin_measures_the_nearest_tie,
    "a pixel half a step up sits on a tie",
    expected = "the margin is",
    check_margin(&[[0.5 / 255.0, 0.0, 0.0]], 0.5)
);

/// Checks that `bytes` is `MAGIC`, `width`, `height` and `pixels`.
fn check_image(bytes: &[u8], width: u32, height: u32, pixels: &[[f32; 4]]) {
    let mut want = golden_scene::MAGIC.to_vec();
    want.extend(width.to_le_bytes());
    want.extend(height.to_le_bytes());
    for p in pixels {
        for c in p {
            want.extend(c.to_le_bytes());
        }
    }
    assert!(
        bytes == want.as_slice(),
        "the image's bytes are not the format's"
    );
}

#[test]
fn golden_scene_image_format() {
    let pixels = [[0.25, 0.5, 1.0, 1.0], [-1.0, 2.0, 0.0, 0.5]];
    check_image(&encode_image(2, 1, &pixels), 2, 1, &pixels);
    assert_eq!(encode_image(0, 0, &[]).len(), 16);
}

negative_control!(
    golden_scene_image_format,
    "an image with width and height swapped is not the format's",
    expected = "not the format's",
    {
        let pixels = [[0.25, 0.5, 1.0, 1.0], [-1.0, 2.0, 0.0, 0.5]];
        check_image(&encode_image(1, 2, &pixels), 2, 1, &pixels);
    }
);

fn harness(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_golden_harness"))
        .args(args)
        .output()
        .expect("run golden_harness")
}

/// Checks that `golden_harness --scene name` writes the scene's render in the image format.
fn check_binary(name: &str, against: &str) {
    let out = harness(&["--scene", name]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let s = named(against);
    let pixels = s
        .render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let (w, hgt) = s.size();
    check_image(&out.stdout, w, hgt, &pixels);
}

#[test]
fn golden_scene_binary_writes_the_render() {
    check_binary("length_view", "length_view");
    let list = harness(&["--list"]);
    assert!(list.status.success());
    let names: Vec<String> = String::from_utf8_lossy(&list.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    let mut want: Vec<String> = golden_scene::NAMES.map(str::to_owned).to_vec();
    let debug = golden_scene::debug_cases().unwrap_or_else(|e| panic!("{e}"));
    want.extend(debug.iter().map(|c| c.name.clone()));
    want.extend(validation::structural_scene::NAMES.map(str::to_owned));
    want.extend(validation::shape_scene::NAMES.map(str::to_owned));
    want.extend(validation::check_scene::NAMES.map(str::to_owned));
    want.extend(render::presets::DecodeChart::ALL.map(validation::decode_preset::golden_name));
    want.extend(
        validation::roundtrip_preset::CHARTS.map(validation::roundtrip_preset::golden_name),
    );
    want.extend(validation::chazy_scene::NAMES.map(str::to_owned));
    assert_eq!(
        names, want,
        "--list prints the scenes, the debug views' after, the structural ones, the shape sphere's, the DECODE \
         preset's, the ROUNDTRIP preset's, the Chazy energy scenes last"
    );
    for (args, why) in [
        (
            &["--scene", "no_such_scene"][..],
            "no golden scene `no_such_scene`",
        ),
        (&["--scene"][..], "unrecognised arguments `--scene`"),
        (&[][..], "usage: golden_harness (--scene <name> | --list)"),
    ] {
        let out = harness(args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?} succeeded");
        assert!(
            err.contains("golden_harness: ") && err.contains(why),
            "{args:?}: {err}"
        );
    }
}

negative_control!(
    golden_scene_binary_writes_the_render,
    "the binary's ramp scene is not the view scene's render",
    expected = "not the format's",
    check_binary("length_ramp", "length_view")
);

/// Checks that scene `name`'s samples `from…` read `want`, each within `rel` of it, relative.
fn check_values(name: &str, from: u32, want: &[f32], rel: f32) {
    let s = named(name);
    for (k, &w) in want.iter().enumerate() {
        let i = from + k as u32;
        let v = s.value(i).unwrap_or_else(|e| panic!("{e}")).0;
        assert!(
            (v - w).abs() <= rel * w.abs(),
            "`{name}` sample {i} reads {v}, not {w}"
        );
    }
}

/// `x` rounded to f16, as the payload stores it.
fn f16(x: f32) -> f32 {
    golden_scene::f16_bits_to_f32(golden_scene::f32_to_f16_bits(x))
}

/// The scenes' documented values: `ftle` is `S` (n = 100, dt = 0.01); `diffusion` at n = 2 is 0.6 and the next slope is
/// negative; the f16 drifts and `d_min` are their values rounded to f16, `dLz_max` 0.6 of `dE_max`'s; the word lengths.
#[test]
fn golden_scene_values_are_the_scenes() {
    check_values("ftle", 2, &[0.15, 0.4, 0.85, 1.35, 2.15, 3.05], 1e-5);
    check_values("diffusion", 2, &[0.6], 1e-5);
    let slope = named("diffusion")
        .value(3)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    assert!(
        slope < 0.0,
        "`diffusion` sample 3 is a negative slope: {slope}"
    );
    let drifts = [3e-6f32, 4.6e-4, 7.1e-3, 0.06, 0.55, 4.0, 90.0];
    // The drift latches are `log16` since R-632 (payload §2): each reads back as its own `log16` value.
    let log16 = |v: f32| kernel::payload::log16_to_f32(kernel::payload::f32_to_log16(v));
    check_values("de_max_failed", 1, &drifts.map(log16), 0.0);
    check_values("dlz_max_failed", 1, &drifts.map(|v| log16(v * 0.6)), 0.0);
    check_values("d_min", 4, &[2.5e-3f32, 0.07, 0.6, 1.7].map(f16), 0.0);
    check_values(
        "length_view",
        0,
        &[0.0, 9.0, 23.0, 38.0, 51.0, 64.0, 76.0, 127.0],
        0.0,
    );
}

negative_control!(
    golden_scene_values_are_the_scenes,
    "a positive slope where the scene has n = 2's 0.6 is not the scene's",
    expected = "reads",
    check_values("diffusion", 2, &[-0.6], 1e-5)
);

/// The range scenes' documented values (R-400, R-403; TASK-M1-17), each sample's read of its field: the signed fields
/// on both sides of 0 with 0 among them, `K_0` and `virial_ratio` from 0 up, `V_0` physical, every value ≤ 0. Their
/// references and tie margins are made from these values.
const RANGE_VALUES: [(&str, [f32; 8]); 6] = [
    (
        "e_0_signed",
        [-1.3, -0.85, -0.4, -0.1, 0.0, 0.25, 0.76, 1.05],
    ),
    (
        "lz_0_signed",
        [-0.9, -0.6, -0.32, 0.0, 0.15, 0.45, 0.78, 1.2],
    ),
    (
        "c_ty_signed",
        [-2e-3, -1.2e-3, -5e-4, 0.0, 3e-4, 9e-4, 1.5e-3, 2.4e-3],
    ),
    ("k_0", [0.0, 0.05, 0.2, 0.36, 0.6, 0.9, 1.2, 1.6]),
    ("v_0", [-2.4, -1.9, -1.5, -1.12, -0.8, -0.55, -0.3, -0.12]),
    ("virial_ratio", [0.0, 0.3, 0.62, 0.9, 1.0, 1.3, 1.8, 2.5]),
];

#[test]
fn golden_scene_range_scenes_read_their_values() {
    for (name, values) in RANGE_VALUES {
        check_values(name, 0, &values, 0.0);
    }
}

negative_control!(
    golden_scene_range_scenes_read_their_values,
    "`V_0`'s most negative value with its sign dropped is not the scene's",
    expected = "`v_0` sample 0 reads -2.4, not 2.4",
    check_values("v_0", 0, &[2.4], 0.0)
);

/// Checks that `d_min`'s NaN sample, 2, holds the f16 quiet NaN in its high half and keeps the low half of its word
/// (its state, detail and pair) as the valid samples have it.
fn check_nan_word(s: &Scene) {
    let w = s.set.simstate(2).packed_a;
    let valid = s.set.simstate(4).packed_a;
    assert_eq!(
        w >> 16,
        0x7e00,
        "`{}` sample 2's d_min bits: {w:#010x}",
        s.name
    );
    assert_eq!(
        w & 0xffff,
        valid & 0xffff,
        "`{}` sample 2's low half is not a valid sample's: {w:#010x}",
        s.name
    );
}

#[test]
fn golden_scene_d_min_nan_keeps_its_word() {
    check_nan_word(&named("d_min"));
}

negative_control!(
    golden_scene_d_min_nan_keeps_its_word,
    "a NaN sample whose low half is all ones is not the scene's",
    expected = "low half is not a valid sample's",
    {
        let mut s = named("d_min");
        let w = s.set.simstate(2).packed_a;
        s.set.sample(2).packed_a(w | 0xffff);
        check_nan_word(&s);
    }
);

/// Checks that `s`'s twin, `read`, reads sample 2 with the masses of its `ICDescriptor`: `energy_drift`, the read's
/// one mass-dependent value, is the kernel's for those masses. Sample 2 is given a finite energy and masses other than
/// thirds first.
fn check_masses(mut s: Scene, read: impl Fn(&Scene, u32) -> SimState) {
    s.set
        .sample(2)
        .r([[1.0, 0.0], [-0.5, 0.5], [-0.5, -0.5]])
        .p([[0.0, 0.3], [0.2, -0.1], [-0.2, -0.2]])
        .E_0(-1.0);
    let ic = s.set.ic(2);
    (ic.m0, ic.m1, ic.m2) = (0.5, 0.25, 0.25);
    let ic = *s.set.ic(2);
    let c = &s.context;
    let params = kernel::payload::ReadParams {
        dt_macro: c.dt_macro,
        delta_0: c.delta_0,
        n_renorm: c.n_renorm,
        horizon_steps: c.horizon_steps,
        delta_sync: 0.125,
    };
    let want = kernel::payload::sim_state_from_ftle(
        s.set.simstate(2),
        s.set.word(2),
        true,
        kernel::payload::canonical_nan(),
        false,
        [ic.m0, ic.m1, ic.m2],
        &params,
    )
    .energy_drift;
    let got = read(&s, 2).energy_drift;
    assert!(
        want.is_finite(),
        "sample 2's energy drift is finite: {want}"
    );
    assert_eq!(
        got.to_bits(),
        want.to_bits(),
        "`{}`'s twin reads an energy drift of {got}, not the sample's masses' {want}",
        s.name
    );
}

#[test]
fn golden_scene_read_uses_the_sample_masses() {
    check_masses(named("ftle"), Scene::read);
}

negative_control!(
    golden_scene_read_uses_the_sample_masses,
    "a twin that reads with thirds, not the sample's masses",
    expected = "not the sample's masses'",
    check_masses(named("ftle"), |s, i| s.read_with(i, [1.0 / 3.0; 3]))
);

/// Checks that `s`, whose field `Scene::value` doesn't list, refuses to read it: its value and its look are each an
/// error naming the field, never another field's reading, and its params measure nothing from it. Every field a
/// numeric view colours is listed (TASK-M1-12), so an unlisted field is one with no numeric view, whose params hold
/// no measured `u_range`.
fn check_unlisted(s: &Scene, field: &str) {
    let why = format!("its field `{field}` has no read in `Scene::value`");
    match s.value(0) {
        Ok(v) => panic!("`{}` reads `{field}` as {v:?}", s.name),
        Err(e) => assert!(e.contains(&why), "{e}"),
    }
    match s.look(0) {
        Ok(l) => panic!("`{}` shows `{field}` as {l:?}", s.name),
        Err(e) => assert!(e.contains(&why), "{e}"),
    }
    let params = s.params().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        params.is_empty(),
        "`{}` measures `{field}`'s params as {params:?}",
        s.name
    );
}

#[test]
fn golden_scene_unlisted_field_is_an_error() {
    let mut s = named("ftle");
    s.colouring = Colouring::View("Lz_drift");
    check_unlisted(&s, "Lz_drift");
    for name in golden_scene::NAMES {
        let s = named(name);
        assert!(s.value(0).is_ok(), "`{name}` reads its own field");
    }
}

negative_control!(
    golden_scene_unlisted_field_is_an_error,
    "a scene of a listed field, which reads",
    expected = "reads `ftle` as",
    check_unlisted(&named("ftle"), "ftle")
);

/// Checks that `s`, coloured by the `ICDescriptor` member `rho_angle`, reads each sample's own value of it, as set.
fn check_ic_reads(s: &Scene, want: &[f32]) {
    for (i, &w) in want.iter().enumerate() {
        let (v, gate) = s.value(i as u32).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (v.to_bits(), gate),
            (w.to_bits(), true),
            "`rho_angle` sample {i} reads {v}, not {w}"
        );
    }
}

/// A scene of `rho_angle`, the sample `i`'s angle `0.25 + i`.
fn rho_angle_scene() -> (Scene, Vec<f32>) {
    let mut s = named("ftle");
    s.colouring = Colouring::View("rho_angle");
    let want: Vec<f32> = (0..8).map(|i| 0.25 + i as f32).collect();
    for (i, &w) in want.iter().enumerate() {
        s.set.ic(i as u32).rho_angle = w;
    }
    (s, want)
}

#[test]
fn golden_scene_reads_ic_members() {
    let (s, want) = rho_angle_scene();
    check_ic_reads(&s, &want);
    let params = s.params().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(params.len(), 1, "a view's one param, `u_range`: {params:?}");
    let mut s = named("ftle");
    s.colouring = Colouring::View("_pad");
    let e = s.value(0).expect_err("`_pad` is no f32 member, so no read");
    assert!(e.contains("its field `_pad` has no read"), "{e}");
}

negative_control!(
    golden_scene_reads_ic_members,
    "angles other than the samples' own",
    expected = "`rho_angle` sample 0 reads 0.25, not 1.25",
    {
        let (s, want) = rho_angle_scene();
        check_ic_reads(&s, &want.iter().map(|w| w + 1.0).collect::<Vec<_>>());
    }
);

/// Checks that scene `name`'s samples shown exactly (`Scene::exact`) are those `want` marks `x`, and that
/// `Scene::tie_checked` holds the twin's pixels of every other sample, in order, and none of theirs.
fn check_exact(name: &str, want: &str) {
    let s = named(name);
    let got: String = (0..s.context.grid.sample_count())
        .map(|i| match s.exact(i).unwrap_or_else(|e| panic!("{e}")) {
            true => 'x',
            false => '.',
        })
        .collect();
    assert_eq!(got, want, "`{name}`'s exact samples");
    let (width, height) = s.size();
    let all = s.expected().unwrap_or_else(|e| panic!("{e}"));
    let kept: Vec<Rgb> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .zip(all)
        .filter(|((x, y), _)| want.as_bytes()[s.context.grid.cell(*x, *y).sample as usize] != b'x')
        .map(|(_, c)| c)
        .collect();
    assert_eq!(
        s.tie_checked().unwrap_or_else(|e| panic!("{e}")),
        kept,
        "`{name}`'s tie-checked pixels"
    );
}

/// The outcome scenes' swatches are exact, their running and failed samples among them (`#141418`, R-446), and so are
/// their `decode_failed` and forbidden samples, the background uniform, a value the harness records (R-467, R-511); no
/// other scene's sample is exact, the view scenes' flat colours included, which the fragment computes.
#[test]
fn golden_scene_exact_samples_are_the_swatches() {
    for name in ["outcome", "outcome_edited"] {
        check_exact(name, "xxxxxxxxxxxxxxxxxxxxxxx");
    }
    check_exact("state_view", "......");
    check_exact("detail_view", "..................");
    check_exact("ftle", "........");
    check_exact("length_ramp_override", "........");
}

negative_control!(
    golden_scene_exact_samples_are_the_swatches,
    "the forbidden sample, drawn in the background uniform, taken as computed, as the hatch was",
    expected = "`outcome`'s exact samples",
    check_exact("outcome", "xxxxxxxxxxxxxxxxxxxxxx.")
);

/// Checks that scene `name`'s swatches are the palette's defaults, but `edits`.
fn check_swatches(name: &str, edits: &[(usize, [u8; 3])]) {
    let mut want = render::colour::outcome::defaults();
    for &(k, c) in edits {
        want[k] = c;
    }
    assert_eq!(named(name).swatches(), want, "`{name}`'s swatches");
}

#[test]
fn golden_scene_outcome_edit_sets_its_swatch() {
    use render::colour::outcome;
    let (param, c) = golden_scene::OUTCOME_EDIT;
    let k = outcome::index(param).expect("the edited swatch is the palette's");
    assert_ne!(outcome::defaults()[k], c, "the edit changes its swatch");
    check_swatches("outcome", &[]);
    check_swatches("outcome_edited", &[(k, c)]);
    check_swatches("ftle", &[]);
    let mut s = named("outcome");
    s.colouring = Colouring::Outcome {
        edit: Some(("no_such_swatch", c)),
    };
    assert_eq!(
        s.swatches(),
        outcome::defaults(),
        "an edit of no swatch changes none"
    );
}

negative_control!(
    golden_scene_outcome_edit_sets_its_swatch,
    "the edited scene's swatches taken for the defaults",
    expected = "`outcome_edited`'s swatches",
    check_swatches("outcome_edited", &[])
);

/// Checks that the outcome scene's colour node holds `want`, and a view scene's its view's text, as custom WGSL.
fn check_occupant(want: &render::assemble::Occupant) {
    use render::assemble::Occupant;
    let got = named("outcome")
        .occupant()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&got, want, "the outcome scene's occupant");
    let s = named("state_view");
    assert_eq!(
        s.occupant().unwrap_or_else(|e| panic!("{e}")),
        Occupant::Custom(s.colour().unwrap_or_else(|e| panic!("{e}"))),
        "a view scene's occupant"
    );
}

/// The outcome scene's colour is the built-in `outcome_state`; rendered instead from the same text as custom WGSL it
/// draws the same pixels, and from that text with a swatch's name changed, other ones.
#[test]
fn golden_scene_outcome_is_the_built_in() {
    use render::assemble::Occupant;
    use render::colour::outcome;
    check_occupant(&Occupant::Named(outcome::name().to_owned()));
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let s = named("outcome");
    let built_in = s
        .render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let custom = s
        .render_colour(h.device(), h.queue(), outcome::source())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(built_in, custom, "the outcome text rendered as custom WGSL");
    let from = "select(uniforms.escape_body_1, uniforms.oklab_escape_body_1, v)";
    assert!(outcome::source().contains(from));
    let swapped = s
        .render_colour(
            h.device(),
            h.queue(),
            &outcome::source().replace(
                from,
                "select(uniforms.escape_body_2, uniforms.oklab_escape_body_2, v)",
            ),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(built_in, swapped, "the altered text renders other pixels");
}

negative_control!(
    golden_scene_outcome_is_the_built_in,
    "the outcome scene's occupant taken for custom text",
    expected = "the outcome scene's occupant",
    check_occupant(&render::assemble::Occupant::Custom(
        render::colour::outcome::source().to_owned()
    ))
);

/// Checks that scene `name`'s samples read `(state, detail)` as `want` gives them.
fn check_codes(name: &str, want: &[(u32, u32)]) {
    let s = named(name);
    let got: Vec<(u32, u32)> = (0..s.context.grid.sample_count())
        .map(|i| {
            let r = s.read(i);
            (r.state, r.detail)
        })
        .collect();
    assert_eq!(got, want, "`{name}`'s states and details");
}

/// The raw `state` view's scene holds one sample per state, 0–5, each with a different `detail` code from its
/// neighbours' (`i mod 4`), so the view's six colours are shown not to follow `detail`; the `detail` view's holds every
/// code of each state with a meaning, then bounded and running.
#[test]
fn golden_scene_state_and_detail_samples() {
    check_codes(
        "state_view",
        &[(0, 0), (1, 1), (2, 2), (3, 3), (4, 0), (5, 1)],
    );
    let mut want: Vec<(u32, u32)> = [0, 2, 4, 5]
        .into_iter()
        .flat_map(|s| (0..4).map(move |d| (s, d)))
        .collect();
    want.extend([(1, 2), (3, 1)]);
    check_codes("detail_view", &want);
}

negative_control!(
    golden_scene_state_and_detail_samples,
    "the state view's samples taken to share detail code 0",
    expected = "`state_view`'s states and details",
    check_codes(
        "state_view",
        &[(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]
    )
);

/// The `outcome` scene's samples, `(state, detail)` as read back: one per class, the collisions and the triple
/// collision at t = 0, running, `sim_failed` and `decode_failed` of each `detail`, the reserved codes 6 and 7, and the
/// forbidden `decode_failed` sample (R-444 to R-446; TASK-M2-32).
const OUTCOME_CODES: [(u32, u32); 23] = [
    (1, 0),
    (2, 2),
    (2, 1),
    (2, 0),
    (2, 3),
    (0, 0),
    (0, 1),
    (0, 2),
    (0, 3),
    (2, 2),
    (2, 3),
    (3, 0),
    (4, 0),
    (4, 1),
    (4, 2),
    (4, 3),
    (5, 0),
    (5, 1),
    (5, 2),
    (5, 3),
    (6, 0),
    (7, 0),
    (5, 1),
];

#[test]
fn golden_scene_outcome_samples() {
    check_codes("outcome", &OUTCOME_CODES);
    check_codes("outcome_edited", &OUTCOME_CODES);
    assert_eq!(golden_scene::state_code("reserved 6"), 6);
    assert_eq!(golden_scene::state_code("reserved 7"), 7);
    assert_eq!(golden_scene::state_code("sim_failed"), 4);
}

negative_control!(
    golden_scene_outcome_samples,
    "the reserved samples taken to hold code 0",
    expected = "`outcome`'s states and details",
    {
        let mut want = OUTCOME_CODES;
        want[20] = (0, 0);
        check_codes("outcome", &want)
    }
);

/// Checks that `is_structural` holds of each of `ids` and of no id of `not`.
fn check_structural(ids: &[&str], not: &[&str]) {
    for id in ids {
        assert!(
            golden_scene::is_structural(id),
            "`{id}` is a structural view's id"
        );
    }
    for id in not {
        assert!(
            !golden_scene::is_structural(id),
            "`{id}` is no structural view's id"
        );
    }
}

/// The structural views' registry ids are `debug/<view>` for each view of `render::structural::VIEWS` (TASK-M1-13),
/// and no other id: not the view's bare name, a view under another debug directory, a structural scene that is no
/// view, or a field view; and `debug_cases` holds none of them, their cases being the structural scenes.
#[test]
fn golden_scene_structural_views_leave_the_debug_cases() {
    let ids: Vec<String> = render::structural::VIEWS
        .iter()
        .map(|v| format!("debug/{v}"))
        .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    check_structural(
        &ids,
        &[
            "s_depth",
            "debug/generated/s_depth",
            "debug/fallback_tint",
            "debug/s_spread_ensemble",
            "debug/generated/theta",
        ],
    );
    let cases = golden_scene::debug_cases().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        cases.iter().all(|c| !golden_scene::is_structural(&c.id)),
        "a structural view is a debug-views case of the showcase"
    );
}

negative_control!(
    golden_scene_structural_views_leave_the_debug_cases,
    "a structural scene that is no view taken for a structural view",
    expected = "`debug/fallback_tint` is a structural view's id",
    check_structural(&["debug/fallback_tint"], &[])
);

// ── The render's inputs: the canvas background and the debug view (R-467; REQ-COL-108, REQ-COL-109) ───────────────

/// The debug view's counts of `s` as its CPU twin gives them (`render::debug_view::counts`): each pixel's sample, its
/// lane and payload, the outcome palette noting no non-finite value; `r408`, a control's count, leaves the forbidden
/// pixels out, as R-408's statistic does.
fn twin_counts(s: &Scene, r408: bool) -> [u32; 3] {
    let mut pixels = Vec::new();
    for i in 0..s.context.grid.sample_count() {
        let read = s.read(i);
        let sample = render::debug_view::Sample {
            forbidden: s.set.forbidden(i),
            state: read.state,
            detail: read.detail,
            stain_non_finite: false,
        };
        for _ in s.pixels(i) {
            if !(r408 && sample.forbidden) {
                pixels.push(sample);
            }
        }
    }
    render::debug_view::counts(pixels)
}

/// The `outcome` scene through [`golden_scene::render_stain_with`]: by default, the full tier, a presentation view and
/// the recorded background, exactly [`Scene::render`]'s image and no counts; with another background, the samples the
/// scene shows as the background in it and every other pixel unchanged; as View › Debug view, the counts its twin gives
/// (`r408`: the control's), and [`golden_scene::render_fragment`] of the debug variant the same render.
fn check_inputs(r408: bool) {
    use render::assemble::{self, Tier, View};
    use validation::golden_scene::{render_fragment, render_stain_with, Inputs, BACKGROUND};
    let recorded = render::present::srgb8(BACKGROUND).map(|c| c as f32);
    assert_eq!(
        Inputs::default(),
        Inputs {
            tier: Tier::FULL,
            view: View::Presentation,
            background: recorded,
        }
    );
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let s = named("outcome");
    let stain = s.stain().unwrap_or_else(|e| panic!("{e}"));
    let with = |inputs: Inputs| {
        render_stain_with(
            h.device(),
            h.queue(),
            &stain,
            &s.set,
            &s.context,
            &|_, _| None,
            inputs,
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let base = with(Inputs::default());
    assert_eq!(base.counts, None, "a presentation view counts nothing");
    assert!(
        base.pixels
            == s.render(h.device(), h.queue())
                .unwrap_or_else(|e| panic!("{e}")),
        "the default inputs are not the scene's render"
    );
    let other = [0.5, 0.25, 0.125];
    let moved = with(Inputs {
        background: other,
        ..Inputs::default()
    });
    let width = s.size().0;
    for i in 0..s.context.grid.sample_count() {
        let blank = s.look(i).unwrap_or_else(|e| panic!("{e}")) == Look::Background;
        for (x, y) in s.pixels(i) {
            let k = (y * width + x) as usize;
            let want = if blank {
                [other[0], other[1], other[2], 1.0]
            } else {
                base.pixels[k]
            };
            assert_eq!(
                moved.pixels[k], want,
                "sample {i} pixel ({x}, {y}) with another background"
            );
        }
    }
    let debug = with(Inputs {
        view: View::Debug,
        ..Inputs::default()
    });
    assert_eq!(
        debug.counts,
        Some(twin_counts(&s, r408)),
        "the debug view's counts"
    );
    let fragment =
        assemble::assemble_view(&stain, Tier::FULL, View::Debug).unwrap_or_else(|e| panic!("{e}"));
    let again = render_fragment(
        h.device(),
        h.queue(),
        &fragment,
        Tier::FULL,
        &s.set,
        &s.context,
        &|_, _| None,
        recorded,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again, debug, "the debug variant's fragment, rendered");
}

#[test]
fn golden_scene_render_inputs() {
    check_inputs(false);
}

negative_control!(
    golden_scene_render_inputs,
    "counts taken as R-408's statistic, the forbidden pixels out of them, are not the debug view's",
    expected = "the debug view's counts",
    check_inputs(true)
);

/// Checks that the derived drift view's case is at `lin` and the generated drift views' at their defaults.
fn check_drift_cases(cases: &[golden_scene::DebugCase]) {
    let params = |name: &str| {
        cases
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no case `{name}`"))
            .params
            .clone()
    };
    assert_eq!(
        params("derived-energy_drift"),
        [("COMPACTION".to_owned(), vec![1.0])],
        "the derived drift case"
    );
    assert!(params("generated-energy_drift").is_empty());
    assert!(params("generated-Lz_drift").is_empty());
}

#[test]
fn golden_scene_drift_cases_set_their_params() {
    check_drift_cases(golden_scene::debug_cases().expect("the cases"));
}

negative_control!(
    golden_scene_drift_cases_set_their_params,
    "no cases at all",
    expected = "no case",
    check_drift_cases(&[])
);

/// Checks the predicates of a sample with `E_0 = 1` and the latches `(de, dlz)`.
fn check_drift_suspects(de: f32, dlz: f32, want: (bool, bool)) {
    let mut s = golden_scene::row_scene("t", 1, Colouring::View("state")).expect("the scene");
    s.set.sample(0).E_0(1.0).drift_max(de, dlz);
    assert_eq!(
        golden_scene::drift_suspects(&s.read(0)),
        want,
        "the predicates"
    );
}

#[test]
fn golden_scene_drift_suspects_read_the_latches() {
    check_drift_suspects(0.0, 0.0, (false, false));
    check_drift_suspects(1.0, 0.0, (true, false));
    check_drift_suspects(0.0, 1.0, (false, true));
    check_drift_suspects(1.0, 1.0, (true, true));
}

negative_control!(
    golden_scene_drift_suspects_read_the_latches,
    "a quiet sample read as suspect",
    expected = "the predicates",
    check_drift_suspects(0.0, 0.0, (true, true))
);

/// The energy predicate on a non-finite `E_0` with a latch that lights it on any finite one, by `predicates`: unlit, on
/// `E_0`'s bits (R-436), and the `L_z` predicate still read.
fn check_drift_suspects_on_a_non_finite_e_0(
    predicates: fn(&kernel::payload::SimState) -> (bool, bool),
) {
    let mut s = golden_scene::row_scene("t", 1, Colouring::View("state")).expect("the scene");
    for e_0 in [
        f32::NAN,
        f32::from_bits(0xFFC0_0000),
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        s.set.sample(0).E_0(e_0).drift_max(1.0, 1.0);
        assert_eq!(
            predicates(&s.read(0)),
            (false, true),
            "the predicates at E_0 = {e_0:?}"
        );
    }
    // A finite `E_0` is still read as a number: this one's relative drift is 1, which lights.
    s.set.sample(0).E_0(1024.0).drift_max(1024.0, 0.0);
    assert_eq!(predicates(&s.read(0)), (true, false), "a finite E_0");
}

#[test]
fn golden_scene_drift_suspects_test_e_0_on_its_bits() {
    check_drift_suspects_on_a_non_finite_e_0(golden_scene::drift_suspects);
}

negative_control!(
    golden_scene_drift_suspects_test_e_0_on_its_bits,
    "the predicate without the test, whose `max` drops the NaN and divides by the floor",
    expected = "the predicates at E_0 = NaN",
    check_drift_suspects_on_a_non_finite_e_0(|read| (
        kernel::payload::suspect_energy(read.dE_max, read.E_0, 1e-6),
        kernel::payload::suspect_lz(read.dLz_max),
    ))
);

/// Each tile shows its own sample; each golden is its render and can fail.
mod tiles_and_goldens {
    use std::path::{Path, PathBuf};

    use validation::golden_scene::{scene, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    /// The two suites this task adds.
    const SUITES: [&str; 2] = ["m1-synthetic", "m1-subfields"];

    fn golden() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
    }

    /// Each case of the two suites, `(suite/case, harness scene)`, read from the checked-in `case.json` files.
    fn cases() -> Vec<(String, String)> {
        let mut out = Vec::new();
        for suite in SUITES {
            let dir = golden().join(suite);
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .map(|d| {
                    d.expect("an entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .filter(|n| dir.join(n).join("case.json").exists())
                .collect();
            names.sort();
            for n in names {
                let text =
                    std::fs::read_to_string(dir.join(&n).join("case.json")).expect("case.json");
                let j: serde_json::Value = serde_json::from_str(&text).expect("case.json is JSON");
                let harness = j["render"]["harness"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{suite}/{n}: no harness scene"))
                    .to_owned();
                out.push((format!("{suite}/{n}"), harness));
            }
        }
        out
    }

    fn named(name: &str) -> Scene {
        scene(name).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn render(h: &GpuHarness, s: &Scene) -> Vec<[f32; 4]> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{}: {e}", s.name))
    }

    /// Copies sample `from` of `set` over sample `to`: every stored member through the setters, the word, the IC.
    fn copy_sample(set: &mut Synthetic, from: u32, to: u32) {
        let s = *set.simstate(from);
        let word = set.word(from);
        let ic = *set.ic(from);
        set.sample(to)
            .r(s.r)
            .p(s.p)
            .r_sh(s.r_sh)
            .p_sh(s.p_sh)
            .S(s.S)
            .theta(s.theta)
            .mean_y(s.mean_y)
            .C_ty(s.C_ty)
            .E_0(s.E_0)
            .Lz_0(s.Lz_0)
            .packed_a(s.packed_a)
            .packed_b(s.packed_b)
            .times(s.times & 0xffff, s.times >> 16)
            .total_substeps(s.total_substeps)
            .closure_min(s.closure_min)
            .closure_step(s.closure_step)
            .word_raw(word);
        *set.ic(to) = ic;
    }

    /// Checks that each tile of the harness scene `name` is, pixel for pixel, the tile a scene holding sample `pick(i)`
    /// in every sample draws at the same place: the tile shows its own sample, not a neighbour's.
    fn check_own_tiles(h: &GpuHarness, name: &str, pick: fn(u32, u32) -> u32) {
        let s = named(name);
        let n = s.context.grid.sample_count();
        let (width, _) = s.size();
        let image = render(h, &s);
        for i in 0..n {
            let mut uniform = named(name);
            for j in 0..n {
                if j != pick(i, n) {
                    copy_sample(&mut uniform.set, pick(i, n), j);
                }
            }
            let alone = render(h, &uniform);
            for (x, y) in s.pixels(i) {
                let k = (y * width + x) as usize;
                assert!(
                    image[k] == alone[k],
                    "`{name}` tile {i} at ({x}, {y}) is {:?}, its own sample alone draws {:?}",
                    image[k],
                    alone[k]
                );
            }
        }
    }

    #[test]
    fn each_tile_shows_its_own_sample() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let cases = cases();
        assert_eq!(
            cases.len(),
            14,
            "the two suites hold {} cases: {cases:?}",
            cases.len()
        );
        for (_, harness) in &cases {
            check_own_tiles(&h, harness, |i, _| i);
        }
    }

    negative_control!(
        each_tile_shows_its_own_sample,
        "each tile compared with its neighbour's sample alone, as a scrambled read would show it",
        expected = "its own sample alone draws",
        {
            let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            check_own_tiles(&h, "set_state", |i, n| (i + 1) % n);
        }
    );

    /// Bits `lo .. lo + width` of `w`.
    fn bits(w: u32, lo: u32, width: u32) -> u32 {
        (w >> lo) & ((1u32 << width) - 1)
    }

    /// The adversarial scenes: the descriptor written whole, on each sub-field view.
    const ADVERSARIAL: [&str; 5] = [
        "adversarial_state",
        "adversarial_detail",
        "adversarial_saturated",
        "adversarial_dmin_pair",
        "adversarial_last_symbol",
    ];

    /// Payload §2's descriptor fields, `(offset, width)`: `state`, `detail`, `saturated`, `dmin_pair`, `last_symbol`.
    const LAYOUT: [(u32, u32); 5] = [(0, 3), (3, 2), (5, 1), (6, 2), (8, 2)];

    /// Checks that each adversarial scene renders as the scene whose descriptors are rewritten field by field, each field
    /// decoded from the whole word by `layout` and written through its generated setter over a clear word, `d_min`'s
    /// half kept: the same image, bit for bit.
    fn check_fields(h: &GpuHarness, layout: [(u32, u32); 5]) {
        for name in ADVERSARIAL {
            let whole = named(name);
            let mut fields = named(name);
            for i in 0..whole.context.grid.sample_count() {
                let w = whole.set.simstate(i).packed_a;
                let f = layout.map(|(lo, width)| bits(w, lo, width));
                let mut s = fields.set.sample(i);
                s.packed_a(0)
                    .state(f[0])
                    .detail(f[1])
                    .saturated(f[2] == 1)
                    .dmin_pair(f[3])
                    .last_symbol(f[4]);
                let rebuilt = fields.set.simstate(i).packed_a;
                fields
                    .set
                    .sample(i)
                    .packed_a((rebuilt & 0xffff) | (w & 0xffff_0000));
            }
            assert!(
            render(h, &whole) == render(h, &fields),
            "`{name}`: the descriptor written whole renders unlike its fields written one by one"
        );
        }
    }

    #[test]
    fn whole_word_renders_as_its_fields() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        check_fields(&h, LAYOUT);
    }

    negative_control!(
        whole_word_renders_as_its_fields,
        "the fields decoded by a layout with `state` one bit high, as a shifted unpack reads them",
        expected = "renders unlike its fields",
        {
            let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            let mut shifted = LAYOUT;
            shifted[0] = (1, 3);
            check_fields(&h, shifted);
        }
    );

    /// The 8-bit RGB of the PNG at `path`.
    fn read_png(path: &Path) -> Vec<u8> {
        let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut buf = vec![0; reader.output_buffer_size().expect("a small image")];
        let info = reader.next_frame(&mut buf).expect("one frame");
        assert_eq!(
            (info.color_type, info.bit_depth),
            (png::ColorType::Rgb, png::BitDepth::Eight),
            "{}: not 8-bit RGB",
            path.display()
        );
        buf.truncate(info.buffer_size());
        buf
    }

    /// `pixels` as 8-bit RGB, clamped, times 255, half to even.
    fn quantise(pixels: &[[f32; 4]]) -> Vec<u8> {
        pixels
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .map(|c| (f64::from(c).clamp(0.0, 1.0) * 255.0).round_ties_even() as u8)
            .collect()
    }

    /// Flips, in every sample of `s`, the lowest bit of the field its view reads (payload §2), or moves `E_0` by 0.25 for
    /// the energy drift; the outcome palette reads `detail`.
    fn perturb(s: &mut Scene) {
        let field = s.field().rsplit('/').next().unwrap_or("").to_owned();
        let bit = match field.as_str() {
            "state" => Some(0),
            "detail" => Some(3),
            "saturated" => Some(5),
            "dmin_pair" => Some(6),
            "last_symbol" => Some(8),
            "energy_drift" => None,
            other => panic!("`{}`: no perturbation for the field `{other}`", s.name),
        };
        for i in 0..s.context.grid.sample_count() {
            let st = *s.set.simstate(i);
            match bit {
                Some(b) => {
                    s.set.sample(i).packed_a(st.packed_a ^ (1 << b));
                }
                None => {
                    s.set.sample(i).E_0(st.E_0 + 0.25);
                }
            }
        }
    }

    /// Checks that each case renders its reference byte for byte, and that `change` applied to its scene renders
    /// something else.
    fn check_goldens(change: fn(&mut Scene)) {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        for (case, harness) in cases() {
            let want = read_png(&golden().join(&case).join("reference.png"));
            let s = named(&harness);
            assert!(
                quantise(&render(&h, &s)) == want,
                "`{case}` renders unlike its reference"
            );
            let mut changed = named(&harness);
            change(&mut changed);
            assert!(
            quantise(&render(&h, &changed)) != want,
            "`{case}`: a change to its field renders its reference still; the golden cannot fail"
        );
        }
    }

    #[test]
    fn each_golden_is_its_render_and_can_fail() {
        check_goldens(perturb);
    }

    negative_control!(
    each_golden_is_its_render_and_can_fail,
    "a change that flips a reserved bit (10) only, which every unpack masks: no golden can see it",
    expected = "the golden cannot fail",
    check_goldens(|s| {
        for i in 0..s.context.grid.sample_count() {
            let w = s.set.simstate(i).packed_a;
            s.set.sample(i).packed_a(w ^ (1 << 10));
        }
    })
);

    /// Each tile's pixels in `image`, sample by sample.
    fn tiles(s: &Scene, image: &[[f32; 4]]) -> Vec<Vec<[u32; 4]>> {
        let (width, _) = s.size();
        (0..s.context.grid.sample_count())
            .map(|i| {
                s.pixels(i)
                    .into_iter()
                    .map(|(x, y)| image[(y * width + x) as usize].map(f32::to_bits))
                    .collect()
            })
            .collect()
    }

    /// Checks the `state` view over `s`, drawn by its own occupant or by the WGSL `colour` in its place: the tiles of the
    /// six states of payload §2 are pairwise distinct, and no tile of a reserved code (6, 7) is a valid state's.
    fn check_states(h: &GpuHarness, s: &Scene, colour: Option<&str>) {
        let image = match colour {
            Some(c) => s
                .render_colour(h.device(), h.queue(), c)
                .unwrap_or_else(|e| panic!("{e}")),
            None => render(h, s),
        };
        let t = tiles(s, &image);
        let state = |i: usize| bits(s.set.simstate(i as u32).packed_a, 0, 3);
        for a in 0..t.len() {
            for b in 0..t.len() {
                if a == b || state(a) == state(b) || state(a) > 5 {
                    continue;
                }
                assert!(
                    t[a] != t[b],
                    "the state view draws state {} like state {}",
                    state(b),
                    state(a)
                );
            }
        }
    }

    #[test]
    fn state_view_tells_states_apart() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let s = named("set_state");
        let codes: Vec<u32> = (0..8)
            .map(|i| bits(s.set.simstate(i).packed_a, 0, 3))
            .collect();
        assert!(
            (0..8).all(|c| codes.contains(&c)),
            "set_state does not hold every code: {codes:?}"
        );
        check_states(&h, &s, None);
    }

    negative_control!(
        state_view_tells_states_apart,
        "a state colouring that draws sim_failed and decode_failed alike",
        expected = "the state view draws state",
        {
            let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            check_states(
            &h,
            &named("set_state"),
            Some("fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(f32(min(ctx.sample.state, 4u)) / 8.0, 0.25, 0.5); }\n"),
        );
        }
    );
}
