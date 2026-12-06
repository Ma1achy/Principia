//! The ROUNDTRIP preset on the GPU (TASK-M2-26; REQ-RENDER-025; inverse-encode contract Part 8; R-297): its trip
//! `z → D → E → D`, recomputed wholly in the fragment and compiled as the backend compiles it (fast-math on Metal), read
//! back as words over three scenes, and its WGSL class and colour against the CPU twins.
//!
//! - `roundtrip_preset_residual_within_eps_phys`: over the latent chart's interior, a latent chart framed by clamp
//!   boundaries (`validation::roundtrip_preset::clamp_frame`) and the `(L_z, E)` chart past its edge `s = 1`, 64 × 64
//!   samples each, every untagged residual is within `ε_phys` (REQ-ENC-024), and each sample's class is the CPU
//!   trip's, read off the trip's own reports; a sample at a clamp boundary, where rounding decides the clamp bit, may
//!   be untagged or clamped. The framed chart shows clamps and the `(L_z, E)` chart feasibility tags. Control: a trip
//!   whose free decode reads the encode's `z` with one momentum control moved by 0.05 is past `ε_phys`.
//! - `roundtrip_preset_shape_sphere_both_hemispheres`: over the shape sphere chart's two hemispheres (R-544), each
//!   sample's class is the CPU trip's, and every unclamped
//!   lower-hemisphere sample, kept below the axis by `C` (R-865), is untagged and within `ε_phys` against `C(D(z))`
//!   (inverse-encode Part 4, Part 8's T2). Control: the encode's `z` folded onto `β ≤ π`, the retired mirror step; the
//!   lower hemisphere's trips land on the mirror images.
//! - `roundtrip_preset_golden_renders_its_reference`: each golden scene's render, through the harness and through the
//!   `golden_harness` binary, quantised as the golden runner quantises, is its CPU trip's image, pixel for pixel, and its
//!   words view's classes are the CPU trip's, sample for sample; and
//!   each scene's name finds its chart and no other's. Control: one chart's render held to the other's CPU trip.
//! - `roundtrip_preset_wgsl_is_the_twin`: the view's `roundtrip_class` on every case of the class table, its notices
//!   and its `roundtrip_colour` at the brightness's breakpoints, each class, are the CPU twins' (`Class::of`,
//!   `colour`).
//!   Control: a class function with the clamp test cut.
//! - `roundtrip_preset_tags_follow_what_the_trip_reports`: over foreign physical states (random scale, offset,
//!   orientation and parity, extreme mass ratios, momenta past a clamp), each encoded by the one encode (f32, default
//!   links), `Class::of` on the encode's notices is the clamp tag where the report says `lookup_clamped` and untagged
//!   otherwise; either decode's tag word is the feasibility tag, a non-finite trip invalid. Clamped, plain and plain
//!   lower-half cases are all reached. Control: a notices word with every clamp bit cleared.
//! - `roundtrip_preset_shape_sphere_lower_hemisphere_untagged_cpu`: on a grid of the shape sphere's lower hemisphere
//!   (CPU twin), every unclamped, non-`DEGENERATE` sample is kept below the axis, untagged and within `ε_phys` of
//!   `D(z)` itself, not of its mirror image (from which it is told apart). Control: the encode's `z_β` folded onto the
//!   upper half.
//! - `roundtrip_preset_colour_is_log_scaled_and_red_only_untagged`: an untagged trip within `ε_phys` is black, past it
//!   its red rises by one step per doubling up to full scale; only an untagged trip has red, each tag is visible even
//!   within tolerance and the tags differ. Control: a linear ramp.
//! - `roundtrip_preset_no_kernel_variant`: the kernel's baked variants are the bring-up mode alone and ROUNDTRIP is a
//!   library colour view assembled for the latent and `(L_z, E)` charts. Control: a variant list with a ROUNDTRIP mode.

use kernel::decode::Ic;
use kernel::generated::links::Defaults;
use render::bind::ViewOutput;
use render::presets::roundtrip::{self, colour, Class};
use render::presets::DecodeChart;
use validation::decode_preset::quantise;
use validation::decode_preset::Scene;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::roundtrip_preset::{
    clamp_ambiguous, clamp_frame, expected, golden, golden_chart, golden_name, render, trips,
    trips_view, twins, CHARTS,
};

/// A scene of `side` × `side` one-pixel samples over `chart` at `uniforms`, its `u` extent `extent`.
fn scene(
    chart: DecodeChart,
    uniforms: Option<kernel::stage::decode::DecodeUniforms>,
    extent: f64,
) -> Scene {
    let side = 64u32;
    let depth = 20u32;
    let cells: Vec<[u64; 2]> = (0..side)
        .flat_map(|j| (0..side).map(move |i| [i, j]))
        .map(|ij| {
            let span = [extent, 1.0];
            [0, 1].map(|k| {
                ((f64::from(ij[k]) + 0.5) * span[k] * f64::from(depth).exp2() / f64::from(side))
                    as u64
            })
        })
        .collect();
    let mut s = Scene::new(chart, [side, side], 1, depth, &cells).unwrap();
    if let Some(u) = uniforms {
        s.uniforms = u;
    }
    s
}

fn check_trips(view: &str) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let scenes = [
        ("latent", scene(DecodeChart::Latent, None, 1.0), None),
        (
            "latent framed by clamps",
            scene(DecodeChart::Latent, Some(clamp_frame()), 1.0),
            Some(Class::Clamp),
        ),
        (
            "(L_z, E) past s = 1",
            scene(DecodeChart::InvariantLE, None, 1.5),
            Some(Class::Feasibility),
        ),
    ];
    let mut report = Vec::new();
    for (name, s, shows) in &scenes {
        let gpu_trips = trips_view(s, gpu.device(), gpu.queue(), view).unwrap();
        let cpu = twins(s).unwrap();
        let ambiguous: Vec<u32> = clamp_ambiguous(s)
            .unwrap()
            .into_iter()
            .map(|a| a.0)
            .collect();
        let mut worst = 0.0f64;
        let mut counts = [0usize; 5];
        for (q, (g, c)) in gpu_trips.iter().zip(&cpu).enumerate() {
            counts[g.class as usize] += 1;
            if g.class == Class::Untagged {
                assert!(
                    g.ratio <= 1.0,
                    "{name}: sample {q} at {:?} is {} ε_phys, past ε_phys, untagged",
                    s.point(q as u32),
                    g.ratio
                );
                worst = worst.max(g.ratio);
            }
            if ambiguous.contains(&(q as u32)) {
                assert!(
                    matches!(g.class, Class::Untagged | Class::Clamp),
                    "{name}: sample {q} at a clamp boundary is {:?}",
                    g.class
                );
            } else {
                assert_eq!(
                    (g.class, g.notices, g.tags),
                    (c.class, c.notices, c.tags),
                    "{name}: sample {q} at {:?}: the fragment's trip is not the CPU's",
                    s.point(q as u32)
                );
            }
        }
        if let Some(tag) = shows {
            assert!(counts[*tag as usize] > 0, "{name} shows no {tag:?}");
        }
        report.push(format!(
            "{name}: classes {counts:?}, worst untagged {worst:.4} ε_phys"
        ));
    }
    println!(
        "roundtrip_preset_residual_within_eps_phys: {}",
        report.join("; ")
    );
}

#[test]
fn roundtrip_preset_residual_within_eps_phys() {
    check_trips(roundtrip::words().view());
}

negative_control!(
    roundtrip_preset_residual_within_eps_phys,
    "a free decode of the encode's z with a momentum control moved by 0.05 must be past ε_phys",
    expected = "past ε_phys",
    check_trips(&{
        let view = roundtrip::words().view().to_owned();
        let moved = view.replace(
            "let back = frag_decode_free(e.z);",
            "var zm = e.z;\n    zm[2] = zm[2] + 0.05;\n    let back = frag_decode_free(zm);",
        );
        assert_ne!(moved, view, "the control's edit did not apply");
        moved
    })
);

// ── The shape sphere's two hemispheres (R-544) ──────────────────────────────────────────────────────────────────────

/// The shape sphere chart over both hemispheres, 64 × 64 samples of the spherical map, `v < ½` the lower: every trip is
/// the CPU twin's, every untagged residual is
/// within `ε_phys`, and every unclamped lower-hemisphere sample, which `C` keeps below the axis (no mirror step, R-865),
/// is untagged and within `ε_phys`, measured against `C(D(z))`. *Was:* every lower-hemisphere sample the encode
/// mirrored, its decode off `C`'s section.
fn check_shape_sphere(view: &str) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let s = scene(DecodeChart::ShapeSphere, None, 1.0);
    let gpu_trips = trips_view(&s, gpu.device(), gpu.queue(), view).unwrap();
    let cpu = twins(&s).unwrap();
    let ambiguous: Vec<u32> = clamp_ambiguous(&s)
        .unwrap()
        .into_iter()
        .map(|a| a.0)
        .collect();
    let (mut lower, mut upper, mut worst) = (0usize, 0usize, 0.0f64);
    let mut counts = [0usize; 5];
    for (q, (g, c)) in gpu_trips.iter().zip(&cpu).enumerate() {
        let p = s.point(q as u32);
        counts[g.class as usize] += 1;
        if p[1] < 0.5 && g.class != Class::Clamp {
            lower += 1;
            assert_eq!(
                g.class,
                Class::Untagged,
                "lower hemisphere sample {q} at {p:?}: tagged, not held to ε_phys"
            );
            assert!(
                g.ratio <= 1.0,
                "lower hemisphere sample {q} at {p:?}: {} ε_phys against C(D(z)), past ε_phys",
                g.ratio
            );
        }
        if p[1] > 0.5 {
            upper += 1;
        }
        if g.class == Class::Untagged {
            worst = worst.max(g.ratio);
            assert!(
                g.ratio <= 1.0,
                "sample {q} at {p:?} is {} ε_phys, past ε_phys, untagged",
                g.ratio
            );
        }
        if !ambiguous.contains(&(q as u32)) {
            assert_eq!(
                (g.class, g.notices, g.tags),
                (c.class, c.notices, c.tags),
                "sample {q} at {p:?}: the fragment's trip is not the CPU's"
            );
        }
    }
    assert!(
        lower * 4 > gpu_trips.len() && upper * 4 > gpu_trips.len(),
        "the scene covers too little of either hemisphere: {lower} lower, {upper} upper"
    );
    println!(
        "roundtrip_preset_shape_sphere_both_hemispheres: classes {counts:?}, {lower} unclamped lower-hemisphere \
         samples, worst untagged {worst:.4} ε_phys"
    );
}

#[test]
fn roundtrip_preset_shape_sphere_both_hemispheres() {
    check_shape_sphere(roundtrip::words().view());
}

negative_control!(
    roundtrip_preset_shape_sphere_both_hemispheres,
    "the encode's z folded onto β ≤ π, C's retired mirror step, sends each lower-hemisphere sample to its mirror image",
    expected = "lower hemisphere sample",
    check_shape_sphere(&{
        let view = roundtrip::words().view().to_owned();
        let folded = view.replace(
            "let back = frag_decode_free(e.z);",
            "var zm = e.z;\n    if (zm[1] > 3.14159265) { zm[1] = 6.28318531 - zm[1]; }\n    let back = frag_decode_free(zm);",
        );
        assert_ne!(folded, view, "the control's edit did not apply");
        folded
    })
);

// ── The golden scenes on the GPU ───────────────────────────────────────────────────────────────────────────────────

/// Each golden scene's render against `against`'s chart's CPU trip (its own but in the control).
fn check_golden(against: fn(DecodeChart) -> DecodeChart) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for chart in CHARTS {
        assert_eq!(
            golden_chart(&golden_name(chart)),
            Some(chart),
            "{chart:?}'s scene name"
        );
        let scene = golden(chart).unwrap();
        let classes: Vec<Class> = trips(&scene, gpu.device(), gpu.queue())
            .unwrap()
            .iter()
            .map(|t| t.class)
            .collect();
        let cpu: Vec<Class> = twins(&golden(against(chart)).unwrap())
            .unwrap()
            .iter()
            .map(|t| t.class)
            .collect();
        assert_eq!(
            classes, cpu,
            "{chart:?}: the rendered golden is not the CPU trip's, its classes differ"
        );
        let pixels = render(&scene, gpu.device(), gpu.queue()).unwrap();
        let got = quantise(
            &pixels
                .iter()
                .map(|p| [0, 1, 2].map(|k| f64::from(p[k])))
                .collect::<Vec<_>>(),
        );
        let want = quantise(&expected(&golden(against(chart)).unwrap()).unwrap());
        assert_eq!(got.len(), want.len());
        let differ = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        assert_eq!(
            differ, 0,
            "{chart:?}: the rendered golden is not the CPU trip's, {differ} pixels differ"
        );
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_golden_harness"))
            .args(["--scene", &golden_name(chart)])
            .output()
            .expect("run golden_harness");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let (w, h) = scene.size();
        assert_eq!(
            out.stdout,
            validation::golden_scene::encode_image(w, h, &pixels),
            "{chart:?}: golden_harness's image is not the harness's render"
        );
    }
    for name in [
        "roundtrip-preset-none",
        "decode-preset-latent",
        "roundtrip-preset-shape_sphere",
    ] {
        assert_eq!(golden_chart(name), None, "`{name}` names a ROUNDTRIP scene");
    }
}

#[test]
fn roundtrip_preset_golden_renders_its_reference() {
    check_golden(|c| c);
}

negative_control!(
    roundtrip_preset_golden_renders_its_reference,
    "a render held to the other chart's CPU trip must differ",
    expected = "the rendered golden is not the CPU trip's",
    check_golden(|c| match c {
        DecodeChart::Latent => DecodeChart::InvariantLE,
        _ => DecodeChart::Latent,
    })
);

// ── The class and colour in WGSL ───────────────────────────────────────────────────────────────────────────────────

/// `(invalid, tag, tag_free, notices)` the class table covers, each class's tests at their bits and neighbours; pixel
/// `x` reads case `x % 15`.
const CLASS_CASES: [(bool, u32, u32, u32); 15] = [
    (true, 4, 4, 0xffff),
    (true, 0, 0, 0),
    (false, 4, 0, 0xff03),
    (false, 0, 1, 0xff03),
    (false, 0, 0, 0x0003),
    (false, 0, 0, 0x0102),
    (false, 0, 0, 0x8000),
    (false, 0, 0, 0x0001),
    (false, 0, 0, 0x0002),
    (false, 0, 0, 0x0006),
    (false, 0, 0, 0x0004),
    (false, 0, 0, 0x00fc),
    (false, 0, 0, 0x0001_0000),
    (false, 0, 0, 0x0302),
    (false, 0, 0, 0),
];

/// The ratios the colour is checked at: within, at and just past `ε_phys`, mid-span, full scale and past it.
const RATIOS: [f32; 6] = [0.5, 1.0, 1.001, 4096.0, 16_777_216.0, 1.0e9];

/// A view of pixel `x`: its class case's `roundtrip_class` and its colour case's `roundtrip_colour`, by `x`, as words.
fn class_view(snippet: &str) -> String {
    let cases: Vec<String> = CLASS_CASES
        .iter()
        .map(|(i, t, f, n)| format!("vec4<u32>({}u, {t}u, {f}u, {n}u)", u32::from(*i)))
        .collect();
    let ratios: Vec<String> = RATIOS.iter().map(|r| format!("{r:?}")).collect();
    format!(
        "{snippet}
const CLASS_CASES = array<vec4<u32>, {n}>({cases});
const RATIOS = array<f32, {m}>({ratios});
const CLASS_CODES = array<u32, 4>(0u, 1u, 2u, 4u);
fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{
    let x = u32(l.screen.pixel.x);
    let c = CLASS_CASES[x % {n}u];
    let cls = roundtrip_class(c.x != 0u, c.y, c.z, c.w);
    var t: RoundTrip;
    t.kind = CLASS_CODES[x % 4u];
    t.ratio = RATIOS[(x / 4u) % {m}u];
    let frag_xy = vec2<f32>(l.screen.pixel) + vec2<f32>(0.5);
    let rgb = roundtrip_colour(t, frag_xy);
    return vec4<u32>(cls, bitcast<u32>(rgb.x), bitcast<u32>(rgb.y), bitcast<u32>(rgb.z));
}}
",
        n = CLASS_CASES.len(),
        cases = cases.join(", "),
        m = RATIOS.len(),
        ratios = ratios.join(", "),
    )
}

fn check_wgsl(snippet: &str) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let width = 30u32;
    let s = Scene::lattice(DecodeChart::Latent, [width, 1], 10).unwrap();
    let image = s
        .draw_view(
            gpu.device(),
            gpu.queue(),
            &class_view(snippet),
            ViewOutput::Words,
        )
        .unwrap();
    for x in 0..width {
        let w = image.words(x, 0);
        let (invalid, tag, tag_free, notices) = CLASS_CASES[x as usize % CLASS_CASES.len()];
        let want = Class::of(!invalid, tag, tag_free, notices);
        assert_eq!(
            Class::from_code(w[0]),
            Some(want),
            "the WGSL class of (invalid {invalid}, tags {tag}, {tag_free}, notices {notices:#x})"
        );
        let class = Class::from_code([0, 1, 2, 4][x as usize % 4]).unwrap();
        let ratio = f64::from(RATIOS[(x as usize / 4) % RATIOS.len()]);
        let want = colour(class, ratio, [f64::from(x) + 0.5, 0.5]);
        let got = [w[1], w[2], w[3]].map(|b| f64::from(f32::from_bits(b)));
        assert!(
            got.iter().zip(&want).all(|(g, c)| (g - c).abs() <= 1e-5),
            "the WGSL colour of {class:?} at ratio {ratio}: {got:?}, not {want:?}"
        );
    }
}

#[test]
fn roundtrip_preset_wgsl_is_the_twin() {
    check_wgsl(&roundtrip::snippet());
}

negative_control!(
    roundtrip_preset_wgsl_is_the_twin,
    "a WGSL class with the clamp test cut must be found",
    expected = "the WGSL class",
    check_wgsl(&{
        let s = roundtrip::snippet();
        let cut = s.replace("if ((notices & 0xff01u) != 0u) {", "if (false) {");
        assert_ne!(cut, s, "the control's edit did not apply");
        cut
    })
);

// ── The CPU twin on foreign states (stateless encode/decode of single states; no trajectory) ──────────────────────

/// A small deterministic generator (SplitMix64), so the states are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `[lo, hi)`.
    fn in_range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// A foreign physical state of kind `kind`: 0 ordinary, 1 an extreme mass ratio, 2 huge momenta, 3 a near-coincident
/// inner pair; random offset, orientation, scale and parity.
fn foreign_state(rng: &mut Rng, kind: u32) -> Ic<f32> {
    let mut w = [
        rng.in_range(0.2, 1.0),
        rng.in_range(0.2, 1.0),
        rng.in_range(0.2, 1.0),
    ];
    if kind == 1 {
        w[(rng.next() % 3) as usize] = 1e-9;
    }
    let total: f64 = w.iter().sum();
    let m = w.map(|x| x / total);
    let mut r = [[0.0f64; 2]; 3];
    for ri in &mut r {
        *ri = [rng.in_range(-2.0, 2.0), rng.in_range(-2.0, 2.0)];
    }
    if kind == 3 {
        r[1] = [r[0][0] + 1e-9, r[0][1]];
    }
    let pscale = if kind == 2 { 1e6 } else { 1.0 };
    let p0 = [
        rng.in_range(-1.0, 1.0) * pscale,
        rng.in_range(-1.0, 1.0) * pscale,
    ];
    let p1 = [
        rng.in_range(-1.0, 1.0) * pscale,
        rng.in_range(-1.0, 1.0) * pscale,
    ];
    let mut p = [p0, p1, [-(p0[0] + p1[0]), -(p0[1] + p1[1])]];
    // Rigid motion, scale and parity: rotate, reflect, scale and offset positions; rotate and reflect momenta.
    let th = rng.in_range(0.0, std::f64::consts::TAU);
    let (c, s) = (th.cos(), th.sin());
    let flip = if rng.next().is_multiple_of(2) {
        1.0
    } else {
        -1.0
    };
    let scale = rng.in_range(0.1, 10.0);
    let off = [rng.in_range(-5.0, 5.0), rng.in_range(-5.0, 5.0)];
    let rot = |v: [f64; 2]| [c * v[0] - s * v[1] * flip, s * v[0] + c * v[1] * flip];
    for ri in &mut r {
        let v = rot(*ri);
        *ri = [scale * v[0] + off[0], scale * v[1] + off[1]];
    }
    for pi in &mut p {
        *pi = rot(*pi);
    }
    Ic {
        m: m.map(|x| x as f32),
        r: r.map(|v| v.map(|x| x as f32)),
        p: p.map(|v| v.map(|x| x as f32)),
    }
}

// ── The class follows what the trip reports ─────────────────────────────────────────────────────────────────────────

/// `word` is the notices word the class reads, from the encode's own and whether the state is in the lower half
/// (`λ̃_y < 0` after `C`): the encode's own word in the test.
fn check_tags(word: fn(u32, bool) -> u32) {
    let mut rng = Rng(0x2026_0226);
    let (mut clamped, mut plain, mut plain_lower, mut lower) = (0, 0, 0, 0);
    for i in 0..4000u32 {
        let x = foreign_state(&mut rng, i % 4);
        let e = kernel::encode::encode::<Defaults, f32>(&x);
        let own = kernel::stage::encode::notices(&e.report);
        let below = e.canonical.lambda_t_y < 0.0;
        lower += usize::from(below);
        let notices = word(own, below);
        let cl = e.report.lookup_clamped();
        let got = Class::of(true, 0, 0, notices);
        if cl {
            clamped += 1;
            assert_eq!(got, Class::Clamp, "state {i}: clamped, not tagged clamp");
        } else {
            plain += 1;
            plain_lower += usize::from(below);
            assert_eq!(
                got,
                Class::Untagged,
                "state {i}: nothing reported, tagged {got:?}"
            );
        }
        // A DEGENERATE decode on either side is the feasibility tag, whatever the encode reported.
        for reason in 1..=5u32 {
            assert_eq!(
                Class::of(true, reason, 0, notices),
                Class::Feasibility,
                "state {i}: first decode tag {reason}"
            );
            assert_eq!(
                Class::of(true, 0, reason, notices),
                Class::Feasibility,
                "state {i}: free decode tag {reason}"
            );
        }
        assert_eq!(
            Class::of(false, 0, 0, notices),
            Class::Invalid,
            "state {i}: a non-finite trip"
        );
    }
    println!(
        "roundtrip_preset_cpu_tags: clamped {clamped}, plain {plain} ({plain_lower} in the lower half), lower half {lower}"
    );
    assert!(clamped > 0, "no state reached a clamp");
    assert!(plain > 0, "no state was plain");
    assert!(
        plain_lower > 0 && plain_lower < plain,
        "the plain states do not reach both halves: {plain_lower} of {plain} in the lower half"
    );
}

#[test]
fn roundtrip_preset_tags_follow_what_the_trip_reports() {
    check_tags(|notices, _| notices);
}

negative_control!(
    roundtrip_preset_tags_follow_what_the_trip_reports,
    "a notices word with every clamp bit cleared, a class blind to clamps, tags no clamped state",
    expected = "clamped, not tagged clamp",
    check_tags(|notices, _| notices & !roundtrip::CLAMPED)
);

// ── The colour ───────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_colour(colour: fn(Class, f64, [f64; 2]) -> [f64; 3]) {
    let xy = [3.5, 7.5];
    // Within tolerance, untagged is black.
    for r in [0.0, 1e-6, 0.25, 0.5, 0.999, 1.0] {
        assert_eq!(
            colour(Class::Untagged, r, xy),
            [0.0; 3],
            "untagged within ε_phys at ratio {r} is not black"
        );
    }
    // Past it: only red, rising, by an equal step for every doubling (log-scaled), up to a full scale.
    let red = |r: f64| {
        let c = colour(Class::Untagged, r, xy);
        assert_eq!(
            (c[1], c[2]),
            (0.0, 0.0),
            "untagged at ratio {r} has a non-red channel: {c:?}"
        );
        c[0]
    };
    assert!(red(1.5) > 0.0, "a residual past ε_phys is not red");
    let step = red(4.0) - red(2.0);
    assert!(step > 0.0, "the red does not rise with the residual");
    let mut r = 2.0;
    let mut saturated = false;
    while r < 1e30 {
        let (a, b) = (red(r), red(2.0 * r));
        assert!(b >= a, "the red falls from ratio {r} to {}", 2.0 * r);
        if b < 1.0 && !saturated {
            assert!(
                ((b - a) - step).abs() <= 1e-9,
                "not log-scaled: doubling from ratio {r} adds {} red, not {step}",
                b - a
            );
        } else {
            saturated = true;
        }
        r *= 2.0;
    }
    assert!(
        saturated && red(1e30) <= 1.0,
        "the red never reaches a full scale"
    );
    // Tags: no red at any residual, visible within tolerance, distinct from each other.
    let tags = [Class::Feasibility, Class::Clamp];
    for t in tags {
        for r in [0.0, 0.5, 1.0, 2.0, 1e3, 1e9, 1e30] {
            let c = colour(t, r, xy);
            assert_eq!(c[0], 0.0, "{t:?} at ratio {r} has red: {c:?}");
            assert!(
                c.iter().any(|v| *v > 0.0),
                "{t:?} at ratio {r} is black, its tag invisible"
            );
        }
    }
    for (i, a) in tags.iter().enumerate() {
        for b in &tags[i + 1..] {
            assert_ne!(
                colour(*a, 0.5, xy),
                colour(*b, 0.5, xy),
                "{a:?} and {b:?} draw alike"
            );
        }
    }
}

#[test]
fn roundtrip_preset_colour_is_log_scaled_and_red_only_untagged() {
    check_colour(roundtrip::colour);
}

negative_control!(
    roundtrip_preset_colour_is_log_scaled_and_red_only_untagged,
    "a linear ramp past ε_phys is not log-scaled",
    expected = "not log-scaled",
    check_colour(|c, r, xy| match c {
        Class::Untagged => [((r - 1.0).max(0.0) / 1e6).min(1.0), 0.0, 0.0],
        other => roundtrip::colour(other, r, xy),
    })
);

// ── No kernel variant ────────────────────────────────────────────────────────────────────────────────────────────────

fn check_variants(variants: &[(&str, bool)]) {
    assert_eq!(
        variants,
        &[("bring_up", true)],
        "the kernel's variants are not exactly the bring-up mode"
    );
    let p = render::presets::library()
        .into_iter()
        .find(|p| p.name() == "ROUNDTRIP")
        .expect("ROUNDTRIP is in the preset library");
    assert_eq!(
        p.output(),
        ViewOutput::Colour,
        "ROUNDTRIP is not a colour view"
    );
    for chart in [DecodeChart::Latent, DecodeChart::InvariantLE] {
        p.module(chart).unwrap_or_else(|e| {
            panic!("ROUNDTRIP does not assemble as a fragment view on {chart:?}: {e}")
        });
    }
}

#[test]
fn roundtrip_preset_no_kernel_variant() {
    check_variants(kernel::bringup::VARIANTS);
}

negative_control!(
    roundtrip_preset_no_kernel_variant,
    "a ROUNDTRIP kernel mode beside the bring-up mode is refused",
    expected = "not exactly the bring-up mode",
    check_variants(&[("bring_up", true), ("roundtrip", true)])
);

// ── The shape sphere's lower hemisphere: the pixel's own system, not its mirror image ───────────────────────────────

/// `‖x − D(z)‖_phys` over `ε_phys`, `z` the encode of `x` at f32, default links; with `fold`, `z_β` folded onto the
/// upper half first where it lies in the lower (`z_β > π/2`, so `β = z_β + π/2 > π`): `z_β → π − z_β`, the mirror's
/// map on `β`, the retired mirror step.
fn fold_trip(x: &Ic<f32>, fold: bool) -> f64 {
    let mut z = kernel::encode::encode::<Defaults, f32>(x).z;
    if fold && z.z[1] > std::f32::consts::FRAC_PI_2 {
        z.z[1] = std::f32::consts::PI - z.z[1];
    }
    let back = kernel::decode::decode::<Defaults, f32>(&z).ic;
    roundtrip::ratio(validation::roundtrip::phys(
        &validation::roundtrip::widen(x),
        &validation::roundtrip::widen(&back),
    ))
}

/// `x` reflected in the `x` axis, positions and momenta: its mirror image.
fn mirror_image(x: &Ic<f32>) -> Ic<f32> {
    Ic {
        m: x.m,
        r: x.r.map(|v| [v[0], -v[1]]),
        p: x.p.map(|v| [v[0], -v[1]]),
    }
}

fn check_shape_sphere_cpu(fold: bool) {
    use kernel::chart::ShapeSphere;
    use kernel::stage::decode::{sample_with, tag, UniformChart};
    use kernel::stage::fragment::FragmentChart;
    let side = 48u32;
    let scene =
        validation::decode_preset::Scene::new(DecodeChart::ShapeSphere, [1, 1], 1, 20, &[[0, 0]])
            .unwrap();
    let u = scene.uniforms;
    let chart = ShapeSphere::<f32>::from_uniform(&u.chart);
    let (mut lower, mut real_mirror) = (0usize, 0usize);
    for j in 0..side {
        for i in 0..side {
            let uv = [
                (i as f32 + 0.5) / side as f32,
                (j as f32 + 0.5) / side as f32,
            ];
            let out = sample_with::<ShapeSphere<f32>, Defaults, f32>(&chart, uv[0], uv[1], None);
            let first = tag(out.degenerate);
            // The twin as the preset reads the shape sphere.
            let t = validation::roundtrip_preset::twin_of(
                &out.ic,
                first,
                <ShapeSphere<f32> as FragmentChart>::ON_SECTION,
            );
            let clamped = t.notices & roundtrip::CLAMPED != 0;
            if uv[1] < 0.5 && !clamped && t.tags == 0 {
                lower += 1;
                let e = kernel::encode::encode::<Defaults, f32>(&out.ic);
                assert!(
                    e.canonical.lambda_t_y < 0.0,
                    "lower hemisphere sample {uv:?}: λ̃_y = {:e}, not kept below the axis",
                    e.canonical.lambda_t_y
                );
                assert_eq!(
                    t.class,
                    Class::Untagged,
                    "lower hemisphere sample {uv:?}: tagged"
                );
                let own = fold_trip(&out.ic, fold);
                if !fold {
                    assert_eq!(
                        own.to_bits(),
                        t.ratio().to_bits(),
                        "lower hemisphere sample {uv:?}: the twin's residual is not the trip's against D(z)"
                    );
                }
                assert!(
                    own <= 1.0,
                    "lower hemisphere sample {uv:?}: {own} ε_phys against D(z), past ε_phys"
                );
                // The mirror image is another system: against it the trip is far off.
                let back = kernel::decode::decode::<Defaults, f32>(&e.z).ic;
                let against_image = roundtrip::ratio(validation::roundtrip::phys(
                    &validation::roundtrip::widen(&mirror_image(&out.ic)),
                    &validation::roundtrip::widen(&back),
                ));
                if against_image > 1.0 {
                    real_mirror += 1;
                }
            }
        }
    }
    println!(
        "roundtrip_preset_cpu_shape_sphere: {lower} unclamped lower-hemisphere samples, {real_mirror} past ε_phys against the mirror image of D(z)"
    );
    assert!(
        lower * 4 > (side * side) as usize,
        "too few unclamped lower-hemisphere samples: {lower}"
    );
    assert!(
        real_mirror * 2 > lower,
        "the mirror image is not told from D(z): {real_mirror} of {lower}"
    );
}

#[test]
fn roundtrip_preset_shape_sphere_lower_hemisphere_untagged_cpu() {
    check_shape_sphere_cpu(false);
}

negative_control!(
    roundtrip_preset_shape_sphere_lower_hemisphere_untagged_cpu,
    "the encode's z_β folded onto the upper half, the retired mirror step, sends the lower hemisphere off D(z)",
    expected = "ε_phys against D(z), past ε_phys",
    check_shape_sphere_cpu(true)
);

/// The fragment compiled as the backend compiles it.
mod fragment_as_compiled {
    use kernel::chart::invariant::Invariant;
    use kernel::chart::{InvariantLE, Latent};
    use kernel::decode::Ic;
    use kernel::generated::links::Defaults;
    use kernel::stage::decode::{sample_with, UniformChart};
    use render::bind::ViewOutput;
    use render::presets::roundtrip::{self, Class};
    use render::presets::DecodeChart;
    use validation::decode_preset::Scene;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// SplitMix64: the same slices on every run.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn in_range(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * ((self.next() >> 40) as f32 / (1u64 << 24) as f32)
        }
    }

    /// `side` × `side` one-pixel samples over `chart`, its `u` axis spanning `[0, extent]`.
    fn scene(chart: DecodeChart, side: u32, extent: f64) -> Scene {
        let depth = 20u32;
        let cells: Vec<[u64; 2]> = (0..side)
            .flat_map(|j| (0..side).map(move |i| [i, j]))
            .map(|ij| {
                let span = [extent, 1.0];
                [0, 1].map(|k| {
                    ((f64::from(ij[k]) + 0.5) * span[k] * f64::from(depth).exp2() / f64::from(side))
                        as u64
                })
            })
            .collect();
        Scene::new(chart, [side, side], 1, depth, &cells).unwrap()
    }

    /// One sample's words-view reading: (ratio, class).
    struct Read {
        ratio: f64,
        class: Class,
    }

    /// The words view `view` over `scene`, per sample, and the colour preset `colour_view`'s pixel per sample.
    fn read(
        gpu: &GpuHarness,
        scene: &Scene,
        words_view: &str,
        colour_view: &str,
    ) -> Vec<(Read, [f32; 3])> {
        let words = scene
            .draw_view(gpu.device(), gpu.queue(), words_view, ViewOutput::Words)
            .unwrap();
        let colour = scene
            .draw_view(gpu.device(), gpu.queue(), colour_view, ViewOutput::Colour)
            .unwrap();
        let grid = scene.context.grid;
        let (w, h) = scene.size();
        let mut out: Vec<Option<(Read, [f32; 3])>> = (0..grid.quad_count()).map(|_| None).collect();
        for y in 0..h {
            for x in 0..w {
                let q = grid.cell(x, y).quad as usize;
                let wd = words.words(x, y);
                let c = colour.words(x, y);
                let class = Class::from_code(wd[1])
                    .unwrap_or_else(|| panic!("class code {} is no class", wd[1]));
                out[q] = Some((
                    Read {
                        ratio: f64::from(f32::from_bits(wd[0])),
                        class,
                    },
                    [
                        f32::from_bits(c[0]),
                        f32::from_bits(c[1]),
                        f32::from_bits(c[2]),
                    ],
                ));
            }
        }
        out.into_iter()
            .map(|o| o.expect("a sample drew no pixel"))
            .collect()
    }

    /// `view` with `edit` applied to the trip, checked to have applied.
    fn edited(view: &str, from: &str, to: &str) -> String {
        let out = view.replace(from, to);
        assert_ne!(out, view, "the control's edit did not apply");
        out
    }

    fn widen(x: &Ic<f32>) -> Ic<f64> {
        Ic {
            m: x.m.map(f64::from),
            r: x.r.map(|v| v.map(f64::from)),
            p: x.p.map(|v| v.map(f64::from)),
        }
    }

    // ── Latent slices ────────────────────────────────────────────────────────────────────────────────────────────────────

    fn check_latent(edit: Option<(&str, &str)>) {
        let gpu = gpu();
        let (mut words, mut colour) = (
            roundtrip::words().view().to_owned(),
            roundtrip::preset().view().to_owned(),
        );
        if let Some((from, to)) = edit {
            words = edited(&words, from, to);
            colour = edited(&colour, from, to);
        }
        let mut rng = Rng(0x0343_2026);
        let side = 32u32;
        let mut report = Vec::new();
        let mut clamped = 0usize;
        for slice in 0..9 {
            // Slices 6 to 8 reach 20 along random directions, past every control's clamp (near ±13.8 at ε = 10⁻⁶).
            let wide = if slice < 6 { 1.0 } else { 20.0 };
            let z0: [f32; 8] = std::array::from_fn(|_| rng.in_range(-1.5, 1.5));
            let q1: [f32; 8] = std::array::from_fn(|_| wide * rng.in_range(-1.0, 1.0));
            let q2: [f32; 8] = std::array::from_fn(|_| wide * rng.in_range(-1.0, 1.0));
            let mut s = scene(DecodeChart::Latent, side, 1.0);
            let chart = Latent { z0, q1, q2 };
            s.uniforms.chart = chart.uniform();
            let reads = read(&gpu, &s, &words, &colour);
            let (mut interior, mut worst, mut tagged) = (0usize, 0.0f64, 0usize);
            for (q, (r, rgb)) in reads.iter().enumerate() {
                let p = s.point(q as u32);
                let x = sample_with::<Latent<f32>, Defaults, f32>(&chart, p[0], p[1], None).ic;
                let m = validation::roundtrip::margins(&widen(&x));
                if m.iter().all(|v| *v >= 2.0) {
                    interior += 1;
                    assert_eq!(
                        r.class,
                        Class::Untagged,
                        "slice {slice} sample {q} at {p:?}: interior (margins {m:?}) but tagged"
                    );
                }
                if r.class == Class::Untagged {
                    worst = worst.max(r.ratio);
                    assert!(
                    r.ratio <= 1.0,
                    "slice {slice} sample {q} at {p:?}: untagged residual {} ε_phys, past ε_phys",
                    r.ratio
                );
                } else {
                    tagged += 1;
                }
                if r.class == Class::Clamp {
                    clamped += 1;
                }
                assert_eq!(
                    rgb[0], 0.0,
                    "slice {slice} sample {q}: a red pixel {rgb:?} ({:?})",
                    r.class
                );
                if rgb.iter().any(|v| *v != 0.0) {
                    assert_ne!(
                        r.class,
                        Class::Untagged,
                        "slice {slice} sample {q}: lit {rgb:?} but untagged"
                    );
                }
            }
            assert!(
                slice >= 6 || interior * 2 > reads.len(),
                "slice {slice}: only {interior} of {} samples interior, too few to bite",
                reads.len()
            );
            report.push(format!(
                "slice {slice}: {interior} interior, {tagged} tagged, worst {worst:.3} ε_phys"
            ));
        }
        println!("qa_m226_latent: {}", report.join("; "));
        assert!(clamped > 0, "the wide slices show no clamp boundary");
    }

    #[test]
    fn qa_m226_latent_slices_dark_and_within_eps_phys() {
        check_latent(None);
    }

    negative_control!(
    qa_m226_latent_slices_dark_and_within_eps_phys,
    "an encode of momenta scaled by 1.001 breaks the inverse: the interior goes past ε_phys",
    expected = "past ε_phys",
    check_latent(Some((
        "let e = frag_encode(d.m, d.r, d.p);",
        "let e = frag_encode(d.m, d.r, array<vec2<f32>, 3>(d.p[0] * 1.001, d.p[1] * 1.001, d.p[2] * 1.001));",
    )))
);

    // ── The (L_z, E) feasibility edge ────────────────────────────────────────────────────────────────────────────────────

    fn check_le(edit: Option<(&str, &str)>) {
        let gpu = gpu();
        let (mut words, mut colour) = (
            roundtrip::words().view().to_owned(),
            roundtrip::preset().view().to_owned(),
        );
        if let Some((from, to)) = edit {
            words = edited(&words, from, to);
            colour = edited(&colour, from, to);
        }
        let mut s = scene(DecodeChart::InvariantLE, 40, 1.5);
        let held = InvariantLE::<f32>::from_uniform(&s.uniforms.chart).0;
        s.uniforms.chart = InvariantLE(Invariant {
            z_cfg: [-0.6, 0.5],
            z_mass: [0.1, 0.4],
            ..held
        })
        .uniform();
        let reads = read(&gpu, &s, &words, &colour);
        let (mut outside, mut inside) = (0usize, 0usize);
        for (q, (r, rgb)) in reads.iter().enumerate() {
            let p = s.point(q as u32);
            if p[0] > 1.0 + 1e-3 {
                outside += 1;
                assert_eq!(
                    r.class,
                    Class::Feasibility,
                    "sample {q} at {p:?}: past s = 1, not tagged feasibility"
                );
                assert!(
                    rgb[0] == 0.0 && rgb.iter().any(|v| *v > 0.0),
                    "sample {q} at {p:?}: infeasible but drawn {rgb:?}, not a tag colour"
                );
            } else if p[0] < 1.0 - 1e-3 {
                inside += 1;
                assert_ne!(
                    r.class,
                    Class::Feasibility,
                    "sample {q} at {p:?}: inside s < 1, tagged feasibility"
                );
                if r.class == Class::Untagged {
                    assert!(
                        r.ratio <= 1.0,
                        "sample {q} at {p:?}: untagged {} ε_phys, past ε_phys",
                        r.ratio
                    );
                }
                assert_eq!(rgb[0], 0.0, "sample {q} at {p:?}: a red pixel {rgb:?}");
            }
        }
        assert!(
            outside > 0 && inside > 0,
            "the scene straddles no edge ({inside} inside, {outside} outside)"
        );
        println!("qa_m226_le: {inside} inside, {outside} outside");
    }

    #[test]
    fn qa_m226_le_feasibility_edge_is_tagged() {
        check_le(None);
    }

    negative_control!(
        qa_m226_le_feasibility_edge_is_tagged,
        "with the class's feasibility test cut the infeasible side is not tagged",
        expected = "not tagged feasibility",
        check_le(Some(("if (tag != 0u || tag_free != 0u) {", "if (false) {")))
    );
}
