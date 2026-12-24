//! The site-blend node (colour_composition §1.1, §2; dd_colouring §3.2): kernels, blend space, swatches, static site
//! sets and the vMF engine. Every pass criterion is written here before the run that measures it, and none is moved.
//!
//! **siteblend_kernels**
//! - The vMF weights are shift-invariant: weights of `d` and of `d + c` (c = −3, 5), normalised, agree within 1e-12; and
//!   at `d = 100`, κ = 12 the weights are finite where the unsubtracted `exp(κd)` is not.
//! - `topk(1, ks)` equals `nearest` exactly (every weight) for ks ∈ {1, 8, 20} on a battery of directions including a
//!   tie between two sites, which both break toward the first.
//! - `topk(2, 8)` at n̂ = (0.8, 0.6, 0): the normalised weights are `1/(1 + e^{−1.6})` on +x and `1/(1 + e^{1.6})` on
//!   +y, within 1e-12, and exactly 0 on the other four.
//! - The node's code made as `nearest` holds no `exp`; made as `vmf` it does.
//!
//! **blend_space**
//! - Two sites with hues 0° and 120° at (L, C) = the preset's, weighted equally: the OKLab midpoint's chroma is
//!   `C·cos 60° = C/2` within 1e-12, below both endpoints' C; the RGB-space midpoint is another colour, its linear
//!   channels differing from the OKLab one's by more than 1e-3 in some channel.
//! - At a site with large weight on it the mean is that site's colour, in either space, within 1e-9.
//!
//! **swatch_sets**
//! - Full-OKLab hues at +x, −x, +y, −y, +z, −z are 0°, 180°, 120°, 300°, 240°, 60°; Okabe–Ito 250°, 70°, 30°, 210°,
//!   170°, 350°; each within 1e-9° of its row, at the preset L and C.
//! - golden-angle consecutive hues are 137.5077640500378° apart (the smaller arc; the step is 360°·φ_g) within 1e-9°; the
//!   Okabe–Ito cycle repeats after 8; a gradient has its ends and the mean between at its middle; a LUT sampled at
//!   `i/N` has lightness `∛(i/N)` on a grey LUT within 1e-8 (the published matrices' row sum is short of 1 by 6.5e-9), and
//!   each swatch is, bit for bit, the library's conversion of the LUT's colour.
//!
//! **static_sites**
//! - Every generator's output is unit within 1e-12; the icosahedron's vertices each have five neighbours at dot 1/√5,
//!   five at −1/√5 and an antipode; the Fibonacci lattice has `n_z,i = 1 − 2i/(N − 1)` and consecutive azimuths
//!   `π(√5 − 1)` apart; a ring has consecutive dots `cos(2π/N)`, lies on the equator at tilt 0 and on the pole at tilt 1.
//! - The node builds no site per pixel: its code holds no trig, square root or power, and reads the sites from the
//!   `sites` list; the list's default is the generator's output, as text.
//!
//! **vmf_engine**
//! - Opposing poles at a midpoint (n_x = 0) give a = b = 0 within 1e-12; the six full-OKLab poles do at ±(1,1,1)/√3,
//!   where the three axes' weight differences are equal and their hue directions sum to zero, and not at +z (chroma
//!   above 0.01).
//! - κ = 200 gives the nearest pole's colour within 1e-9.
//! - `blend(R n̂, R·poles) = blend(n̂, poles)` within 1e-12 for a rotation about (1, 2, 3)/√14 by 0.7 rad.
//! - The engine written as `C·Σ w cos θ / Σ w` equals the node's mean of swatches within 1e-12; the node's code holds no
//!   `atan`.
//!
//! **the drawn node** (GPU): for each setting the draw at each direction equals the mirror within 5e-4 in each linear
//! channel (f32 `exp`, cube and sRGB transfer against f64), and a direction that is not finite draws the invalid colour.

use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
use render::colour::site_blend::{self, Kernel, Preset, Space};
use render::colour::space::oklab_to_linear;
use render::colour::{sites, swatch};
use validation::negative_control;

/// A colour or a direction.
type V3 = [f64; 3];
/// A blend of weights and swatches.
type Blend<'a> = &'a dyn Fn(Space, &[f64], &[V3]) -> V3;
type MeanLab<'a> = &'a dyn Fn(&[f64], &[V3]) -> V3;

const DEG: f64 = std::f64::consts::PI / 180.0;

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / n)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} is not {b} within {tol}");
}

fn near3(a: [f64; 3], b: [f64; 3], tol: f64, what: &str) {
    for k in 0..3 {
        near(a[k], b[k], tol, what);
    }
}

/// `text` with its `//` comments and blank lines dropped.
fn code(text: &str) -> String {
    text.lines()
        .map(|l| l.split_once("//").map_or(l, |(c, _)| c).trim_end())
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The directions the batteries draw: off every site's tie.
fn directions() -> Vec<[f64; 3]> {
    [
        [0.9, 0.3, 0.1],
        [-0.2, 0.7, 0.5],
        [0.1, -0.8, -0.4],
        [0.35, 0.35, 0.9],
        [-0.6, -0.5, 0.2],
        [0.0, 0.2, -1.0],
    ]
    .map(unit)
    .to_vec()
}

// ── siteblend_kernels ─────────────────────────────────────────────────────────────────────────────────────────────

fn normalised(w: &[f64]) -> Vec<f64> {
    let s: f64 = w.iter().sum();
    w.iter().map(|x| x / s).collect()
}

fn check_shift_invariant(weights: &dyn Fn(Kernel, &[f64]) -> Vec<f64>) {
    let d = [0.9, 0.3, -0.4, 0.55, -0.9, 0.1];
    for kappa in [0.5, 6.0, 12.0] {
        let k = Kernel::Vmf { kappa };
        let base = normalised(&weights(k, &d));
        for c in [-3.0, 5.0] {
            let shifted: Vec<f64> = d.iter().map(|x| x + c).collect();
            let got = normalised(&weights(k, &shifted));
            for (a, b) in base.iter().zip(&got) {
                assert!(
                    (a - b).abs() <= 1e-12,
                    "the weights are not shift-invariant: κ {kappa}, shift {c}: {a} against {b}"
                );
            }
        }
    }
    let big = weights(Kernel::Vmf { kappa: 12.0 }, &[100.0, 99.0]);
    assert!(
        big.iter().all(|x| x.is_finite()),
        "the weights are not finite at d = 100, κ = 12: {big:?}"
    );
}

#[test]
fn siteblend_kernels_vmf_weights_are_shift_invariant() {
    check_shift_invariant(&site_blend::weights);
}

negative_control!(
    siteblend_kernels_vmf_weights_are_shift_invariant,
    "weights without the d_max subtraction overflow at large d",
    expected = "not finite",
    check_shift_invariant(&|k, d| match k {
        Kernel::Vmf { kappa } => d.iter().map(|x| (kappa * x).exp()).collect(),
        other => site_blend::weights(other, d),
    })
);

fn check_topk1_is_nearest(topk: &dyn Fn(f64, &[f64]) -> Vec<f64>) {
    let poles = sites::axes6();
    let mut dirs = directions();
    // A tie: equidistant from +x and +y, both nearer than every other pole.
    dirs.push(unit([1.0, 1.0, 0.0]));
    for n in dirs {
        let d: Vec<f64> = poles.iter().map(|p| dot(*p, n)).collect();
        let nearest = site_blend::weights(Kernel::Nearest, &d);
        for ks in [1.0, 8.0, 20.0] {
            let got = topk(ks, &d);
            assert_eq!(
                got, nearest,
                "topk(1, {ks}) differs from nearest at {n:?}: {got:?} against {nearest:?}"
            );
        }
    }
    assert_eq!(
        site_blend::weights(Kernel::Nearest, &[0.5, 0.5, 0.1]),
        [1.0, 0.0, 0.0],
        "a tie goes to the first site"
    );
}

#[test]
fn siteblend_kernels_topk_of_one_is_nearest() {
    check_topk1_is_nearest(&|ks, d| site_blend::weights(Kernel::TopK { k: 1, ks }, d));
}

negative_control!(
    siteblend_kernels_topk_of_one_is_nearest,
    "a top-k that breaks a tie toward the last site differs from nearest",
    expected = "topk(1",
    check_topk1_is_nearest(&|ks, d| {
        let mut rev: Vec<f64> = d.to_vec();
        rev.reverse();
        let mut w = site_blend::weights(Kernel::TopK { k: 1, ks }, &rev);
        w.reverse();
        w
    })
);

fn check_topk2(k: usize) {
    let poles = sites::axes6();
    let n = [0.8, 0.6, 0.0];
    let d: Vec<f64> = poles.iter().map(|p| dot(*p, n)).collect();
    let w = normalised(&site_blend::weights(Kernel::TopK { k, ks: 8.0 }, &d));
    for i in [1, 3, 4, 5] {
        assert_eq!(
            w[i], 0.0,
            "site {i} is outside the top two and has weight {}",
            w[i]
        );
    }
    near(
        w[0],
        1.0 / (1.0 + (-1.6f64).exp()),
        1e-12,
        "the nearest site's weight",
    );
    near(
        w[2],
        1.0 / (1.0 + 1.6f64.exp()),
        1e-12,
        "the second site's weight",
    );
}

#[test]
fn siteblend_kernels_topk_is_a_softmax_over_the_k_largest() {
    check_topk2(2);
}

negative_control!(
    siteblend_kernels_topk_is_a_softmax_over_the_k_largest,
    "keeping three sites gives the equator site a weight",
    expected = "outside the top two",
    check_topk2(3)
);

fn node_text(kernel: Kernel) -> String {
    Preset {
        kernel,
        ..Preset::vmf_oklab(3.0)
    }
    .node_text()
    .unwrap_or_else(|e| panic!("{e}"))
}

fn check_no_exp(text: &str) {
    assert!(
        !code(text).contains("exp"),
        "the code contains `exp`: {}",
        code(text)
    );
}

#[test]
fn siteblend_kernels_nearest_code_has_no_exp() {
    check_no_exp(&node_text(Kernel::Nearest));
    // The other two do: the check can see an `exp`.
    for k in [Kernel::Vmf { kappa: 3.0 }, Kernel::TopK { k: 2, ks: 8.0 }] {
        assert!(code(&node_text(k)).contains("exp("), "{k:?} has no `exp`");
    }
}

negative_control!(
    siteblend_kernels_nearest_code_has_no_exp,
    "the vMF node's code holds an `exp`",
    expected = "contains `exp`",
    check_no_exp(&node_text(Kernel::Vmf { kappa: 3.0 }))
);

/// Every kernel in every space over several site counts assembles.
fn check_assembles(text_of: &dyn Fn(Kernel, Space, usize) -> String) {
    for kernel in [
        Kernel::Vmf { kappa: 3.0 },
        Kernel::TopK { k: 3, ks: 8.0 },
        Kernel::Nearest,
    ] {
        for space in [Space::Oklab, Space::Rgb] {
            for count in [1, 6, 12, 32] {
                let stain = drawn(&text_of(kernel, space, count));
                assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| {
                    panic!("{kernel:?} in {space:?} at {count} sites does not assemble: {e}")
                });
            }
        }
    }
}

fn made(kernel: Kernel, space: Space, count: usize) -> String {
    let mut p = Preset::vmf_oklab(3.0);
    p.kernel = kernel;
    p.space = space;
    p.sites = sites::fib(count);
    p.colours = swatch::golden_angle(count, 0.75, 0.12);
    p.node_text().unwrap_or_else(|e| panic!("{e}"))
}

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// `text` as the colour of a stain of the direction `n` and nothing else.
fn drawn(text: &str) -> Stain {
    Stain::new(vec![
        node(Kind::Source, Occupant::Field("n".into()), &[]),
        node(Kind::Map, Occupant::Custom(text.to_owned()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("multiply".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ])
    .unwrap_or_else(|e| panic!("no stain: {e}"))
}

#[test]
fn siteblend_kernels_every_setting_assembles() {
    check_assembles(&made);
}

negative_control!(
    siteblend_kernels_every_setting_assembles,
    "a node calling a function that does not exist does not assemble",
    expected = "does not assemble",
    check_assembles(&|k, s, n| made(k, s, n).replace("dot(n,", "no_such_function(n,"))
);

/// The kernel parameters are bound only under the kernel that reads them.
fn check_declared(kernel: Kernel, want: &[&str]) {
    // The node declares one sharpness; the block the stain binds holds it only where the kernel reads it, the proof
    // having dropped it for `nearest`.
    let fragment = assemble::assemble(&drawn(&node_text(kernel)), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    let got: Vec<&str> = fragment
        .uniforms
        .iter()
        .flat_map(|b| b.uniforms.iter())
        .map(|u| u.name.as_str())
        .filter(|n| *n == "sharpness")
        .collect();
    assert_eq!(got, want, "{kernel:?} declares {got:?}, not {want:?}");
}

#[test]
fn siteblend_kernels_declare_only_what_they_read() {
    check_declared(Kernel::Vmf { kappa: 3.0 }, &["sharpness"]);
    check_declared(Kernel::TopK { k: 2, ks: 8.0 }, &["sharpness"]);
    check_declared(Kernel::Nearest, &[]);
}

negative_control!(
    siteblend_kernels_declare_only_what_they_read,
    "the vMF node does not declare the top-k's sharpness",
    expected = "declares",
    check_declared(Kernel::Vmf { kappa: 3.0 }, &["sharpness", "ks"])
);

/// The node made as a setting holds that setting's values as its defaults: the sharpness, the sites and the colours.
/// Pass criterion: each default equals the setting's, exactly (the text writes the f64 as the f32 the block holds).
fn check_made_holds_the_setting(made_as: Kernel, said: f64) {
    let preset = Preset {
        kernel: made_as,
        space: Space::Rgb,
        sites: sites::ico12(),
        colours: swatch::golden_angle(12, 0.75, 0.12),
    };
    let text = preset.node_text().unwrap_or_else(|e| panic!("{e}"));
    let d = assemble::Declaration::parse(&text).unwrap_or_else(|e| panic!("{e}"));
    let default = |name: &str| {
        d.uniforms
            .iter()
            .find(|u| u.name == name)
            .unwrap_or_else(|| panic!("no `{name}`"))
            .default
            .clone()
    };
    assert_eq!(
        default("sharpness"),
        [said],
        "the made node's sharpness is not the setting's"
    );
    assert_eq!(default("sites").len(), 36, "the made node's sites");
    assert_eq!(default("colours").len(), 36, "the made node's colours");
}

#[test]
fn siteblend_kernels_a_made_node_holds_its_setting() {
    check_made_holds_the_setting(Kernel::Vmf { kappa: 6.0 }, 6.0);
    check_made_holds_the_setting(Kernel::TopK { k: 3, ks: 8.0 }, 8.0);
}

negative_control!(
    siteblend_kernels_a_made_node_holds_its_setting,
    "a node made as κ = 6 does not hold 3",
    expected = "sharpness is not the setting's",
    check_made_holds_the_setting(Kernel::Vmf { kappa: 6.0 }, 3.0)
);

// ── blend_space ───────────────────────────────────────────────────────────────────────────────────────────────────

fn chroma(lab: [f64; 3]) -> f64 {
    (lab[1] * lab[1] + lab[2] * lab[2]).sqrt()
}

fn check_blend_space(blend: Blend) {
    let (l, c) = swatch::preset_lc();
    let colours = swatch::hue_set(l, c, &[0.0, 120.0]);
    let w = [1.0, 1.0];
    let lab = site_blend::mean_lab(&w, &colours);
    near(chroma(lab), c / 2.0, 1e-12, "the OKLab midpoint's chroma");
    assert!(
        chroma(lab) < c,
        "the OKLab midpoint's chroma {} is not below the endpoints' {c}",
        chroma(lab)
    );
    let a = blend(Space::Oklab, &w, &colours);
    let b = blend(Space::Rgb, &w, &colours);
    assert!(
        (0..3).any(|k| (a[k] - b[k]).abs() > 1e-3),
        "oklab and rgb give the same colour: {a:?} and {b:?}"
    );
    // The OKLab output is the OKLab mean, converted.
    near3(
        a,
        oklab_to_linear(lab),
        1e-12,
        "the OKLab blend is the mean of the swatches",
    );
    // At a site the mean is the site's colour, in either space.
    let heavy = [1.0, 1e-12];
    for space in [Space::Oklab, Space::Rgb] {
        near3(
            blend(space, &heavy, &colours),
            oklab_to_linear(colours[0]),
            1e-9,
            "a site's own colour",
        );
    }
}

#[test]
fn blend_space_oklab_and_rgb_differ_and_oklab_desaturates() {
    check_blend_space(&site_blend::mean);
}

negative_control!(
    blend_space_oklab_and_rgb_differ_and_oklab_desaturates,
    "an rgb blend that is the oklab one gives the same colour",
    expected = "give the same colour",
    check_blend_space(&|_, w, c| site_blend::mean(Space::Oklab, w, c))
);

fn check_chroma_not_restored(mean_lab: MeanLab) {
    let (l, c) = swatch::preset_lc();
    let colours = swatch::hue_set(l, c, &[0.0, 180.0]);
    let lab = mean_lab(&[1.0, 1.0], &colours);
    assert!(
        chroma(lab) < 1e-12,
        "the midpoint of opposite hues keeps chroma {}: it is not lower than the endpoints'",
        chroma(lab)
    );
}

#[test]
fn blend_space_midpoint_of_opposite_hues_is_grey() {
    check_chroma_not_restored(&site_blend::mean_lab);
}

negative_control!(
    blend_space_midpoint_of_opposite_hues_is_grey,
    "a blend that averages hue and chroma separately keeps the chroma",
    expected = "keeps chroma",
    check_chroma_not_restored(&|_, c| {
        let (l, ch) = (c[0][0], chroma(c[0]));
        [l, ch, 0.0]
    })
);

// ── swatch_sets ───────────────────────────────────────────────────────────────────────────────────────────────────

fn hue_deg(lab: [f64; 3]) -> f64 {
    lab[2].atan2(lab[1]) / DEG
}

fn angle_apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

fn check_tables(full: &dyn Fn(f64, f64) -> Vec<[f64; 3]>) {
    let (l, c) = swatch::preset_lc();
    let rows: [(&str, Vec<V3>, [f64; 6]); 2] = [
        (
            "Full OKLab",
            full(l, c),
            [0.0, 180.0, 120.0, 300.0, 240.0, 60.0],
        ),
        (
            "Okabe-Ito",
            swatch::okabe_ito(l, c),
            [250.0, 70.0, 30.0, 210.0, 170.0, 350.0],
        ),
    ];
    for (name, set, hues) in rows {
        assert_eq!(set.len(), 6, "{name} has six swatches");
        for (i, (s, h)) in set.iter().zip(hues).enumerate() {
            near(s[0], l, 1e-12, "lightness");
            near(chroma(*s), c, 1e-12, "chroma");
            assert!(
                angle_apart(hue_deg(*s), h) <= 1e-9,
                "{name}: pole {i} has hue {}°, not {h}°",
                hue_deg(*s)
            );
        }
    }
}

#[test]
fn swatch_sets_reproduce_the_hue_tables() {
    check_tables(&swatch::full_oklab);
}

negative_control!(
    swatch_sets_reproduce_the_hue_tables,
    "a Full-OKLab table with the z poles swapped has the wrong hues",
    expected = "has hue",
    check_tables(&|l, c| swatch::hue_set(l, c, &[0.0, 180.0, 120.0, 300.0, 60.0, 240.0]))
);

fn check_generators(golden_apart_deg: f64, lut_at: &dyn Fn(usize, usize) -> f64) {
    let g = swatch::golden_angle(40, 0.75, 0.12);
    for i in 0..39 {
        let apart = angle_apart(hue_deg(g[i + 1]), hue_deg(g[i]));
        near(apart, golden_apart_deg, 1e-9, "the golden-angle separation");
    }
    let oi = swatch::oi_cycle(10);
    assert_eq!(oi[8], oi[0], "the Okabe-Ito cycle repeats after eight");
    assert_ne!(oi[1], oi[0]);
    let (a, b) = ([0.4, 0.1, -0.1], [0.8, -0.1, 0.1]);
    let g3 = swatch::gradient(a, b, 3);
    assert_eq!(g3[0], a);
    near3(g3[2], b, 1e-15, "the gradient's end");
    near3(g3[1], [0.6, 0.0, 0.0], 1e-15, "the gradient's middle");
    let grey = swatch::lut(&|t| [t, t, t], 8);
    for (i, s) in grey.iter().enumerate() {
        // The OKLab matrices are published to ten digits: M₂'s lightness row sums to 0.9999999935, so a grey's L is
        // short of ∛Y by up to 6.5e-9.
        near(s[0], lut_at(i, 8).cbrt(), 1e-8, "the lightness at i/N");
        // The swatch is the colour the LUT gave at i/N, converted by the one conversion the library has: equal to it
        // bit for bit, so the chroma a grey keeps is the matrices' own, not something the generator adds.
        let t = i as f64 / 8.0;
        assert_eq!(
            *s,
            render::colour::space::linear_to_oklab([t, t, t]),
            "the swatch at i/N is not the conversion of the LUT's colour"
        );
    }
}

#[test]
fn swatch_sets_generators_follow_their_definitions() {
    let golden = 360.0 * (2.0 - (1.0 + 5f64.sqrt()) / 2.0);
    check_generators(golden, &|i, n| i as f64 / n as f64);
}

negative_control!(
    swatch_sets_generators_follow_their_definitions,
    "a LUT sampled at i/(N-1) has the wrong lightness",
    expected = "the lightness at i/N",
    check_generators(360.0 * (2.0 - (1.0 + 5f64.sqrt()) / 2.0), &|i, n| i as f64
        / (n - 1) as f64)
);

// ── static_sites ──────────────────────────────────────────────────────────────────────────────────────────────────

fn check_unit(name: &str, set: &[[f64; 3]]) {
    for p in set {
        assert!(
            (dot(*p, *p) - 1.0).abs() <= 1e-12,
            "{name} has a site that is not a unit vector: {p:?}"
        );
    }
}

fn check_ico(ico: &[[f64; 3]]) {
    assert_eq!(ico.len(), 12);
    check_unit("ico12", ico);
    let s = 1.0 / 5f64.sqrt();
    for p in ico {
        let mut dots: Vec<f64> = ico.iter().map(|q| dot(*p, *q)).collect();
        dots.sort_by(f64::total_cmp);
        let want = [-1.0, -s, -s, -s, -s, -s, s, s, s, s, s, 1.0];
        for (g, w) in dots.iter().zip(want) {
            assert!(
                (g - w).abs() <= 1e-12,
                "an icosahedron vertex has dots {dots:?}, not {want:?}"
            );
        }
    }
    let phi = (1.0 + 5f64.sqrt()) / 2.0;
    near3(ico[0], unit([0.0, 1.0, phi]), 1e-12, "the first vertex");
}

#[test]
fn static_sites_ico12_is_the_icosahedron() {
    check_ico(&sites::ico12());
}

negative_control!(
    static_sites_ico12_is_the_icosahedron,
    "vertices built with φ = 1.5 are not an icosahedron",
    expected = "has dots",
    check_ico(
        &sites::ico12()
            .iter()
            .map(|v| unit([v[0], v[1] * 1.2, v[2]]))
            .collect::<Vec<_>>()
    )
);

fn check_fib(fib: &dyn Fn(usize) -> Vec<[f64; 3]>) {
    for n in [12usize, 31, 32] {
        let f = fib(n);
        check_unit("fib", &f);
        for (i, p) in f.iter().enumerate() {
            let nz = 1.0 - 2.0 * i as f64 / (n - 1) as f64;
            near(p[2], nz, 1e-12, "n_z,i");
        }
        for i in 0..n - 1 {
            let (a, b) = (f[i], f[i + 1]);
            // The first and last sites are the poles, which have no azimuth.
            if i >= 1 && i < n - 2 {
                let step = (b[1].atan2(b[0]) - a[1].atan2(a[0])).rem_euclid(std::f64::consts::TAU);
                let want =
                    (std::f64::consts::PI * (5f64.sqrt() - 1.0)).rem_euclid(std::f64::consts::TAU);
                near(step, want, 1e-9, "the golden-angle azimuth step");
            }
        }
    }
}

#[test]
fn static_sites_fibonacci_matches_its_formulas() {
    check_fib(&sites::fib);
}

negative_control!(
    static_sites_fibonacci_matches_its_formulas,
    "a lattice with n_z = 1 - 2i/N has the wrong n_z",
    expected = "n_z,i",
    check_fib(&|n| {
        let mut f = sites::fib(n);
        for (i, p) in f.iter_mut().enumerate() {
            let nz = 1.0 - 2.0 * i as f64 / n as f64;
            let r = (1.0 - nz * nz).sqrt();
            let phi = std::f64::consts::PI * (5f64.sqrt() - 1.0) * i as f64;
            *p = [r * phi.cos(), r * phi.sin(), nz];
        }
        f
    })
);

fn check_ring(ring: &dyn Fn(usize, f64, f64) -> Vec<[f64; 3]>) {
    let n = 7;
    let eq = ring(n, 0.0, 0.0);
    check_unit("ring", &eq);
    for i in 0..n {
        near(eq[i][2], 0.0, 1e-12, "tilt 0 is the equator");
        near(
            dot(eq[i], eq[(i + 1) % n]),
            (std::f64::consts::TAU / n as f64).cos(),
            1e-12,
            "consecutive dots",
        );
    }
    for p in ring(n, 1.0, 0.3) {
        near3(p, [0.0, 0.0, 1.0], 1e-12, "tilt 1 is the pole");
    }
    near3(
        ring(n, 0.0, std::f64::consts::FRAC_PI_2)[0],
        [0.0, 1.0, 0.0],
        1e-12,
        "a quarter turn of rot",
    );
}

#[test]
fn static_sites_ring_matches_its_formula() {
    check_ring(&sites::ring);
}

negative_control!(
    static_sites_ring_matches_its_formula,
    "a tilt scaled by π instead of π/2 does not reach the pole at 1",
    expected = "tilt 1 is the pole",
    check_ring(&|n, tilt, rot| sites::ring(n, tilt * 2.0, rot))
);

#[test]
fn static_sites_axes_and_corners() {
    check_unit("axes6", &sites::axes6());
    check_unit("corner8", &sites::corner8());
    let c = sites::corner8();
    for (i, a) in c.iter().enumerate() {
        for b in &c[i + 1..] {
            assert!(dot(*a, *b) < 1.0 - 1e-9, "corner8 repeats a corner");
        }
    }
    assert_eq!(sites::axes6().len(), 6);
    assert_eq!(c.len(), 8);
}

negative_control!(
    static_sites_axes_and_corners,
    "corners left unnormalised are not unit vectors",
    expected = "not a unit vector",
    check_unit("corner8", &[[1.0, 1.0, 1.0]])
);

/// The node builds no site: its code holds no trig, root or power, and reads the sites from its list.
fn check_sites_are_uniform(text: &str) {
    let c = code(text);
    for word in ["sin(", "cos(", "sqrt(", "pow(", "atan"] {
        assert!(
            !c.contains(word),
            "the node builds sites per pixel: its code holds `{word}`"
        );
    }
    assert!(
        c.contains("uniforms.sites.items["),
        "the node does not read its sites list"
    );
    let d = assemble::Declaration::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let u = d
        .uniforms
        .iter()
        .find(|u| u.name == "sites")
        .expect("a `sites` uniform");
    assert!(
        matches!(u.ty, assemble::UniformType::List { .. }),
        "the sites are not a list uniform"
    );
}

#[test]
fn static_sites_are_bound_as_uniforms() {
    for kernel in [
        Kernel::Vmf { kappa: 3.0 },
        Kernel::TopK { k: 2, ks: 8.0 },
        Kernel::Nearest,
    ] {
        for space in [Space::Oklab, Space::Rgb] {
            check_sites_are_uniform(&made(kernel, space, 12));
        }
    }
}

negative_control!(
    static_sites_are_bound_as_uniforms,
    "a node that builds its Fibonacci sites with sin and cos in the shader",
    expected = "builds sites per pixel",
    check_sites_are_uniform(&made(Kernel::Nearest, Space::Oklab, 12).replace(
        "dot(n, uniforms.sites.items[i].xyz)",
        "dot(n, vec3<f32>(cos(f32(i)), sin(f32(i)), 0.0))"
    ))
);

fn check_shipped_default(set: &[[f64; 3]], colours: &[[f64; 3]]) {
    let shipped = render::registry::named(Kind::Map, site_blend::NODE)
        .unwrap_or_else(|e| panic!("{e}"))
        .source
        .clone();
    for (name, v) in [
        ("sites", sites::flat(set)),
        ("colours", swatch::flat(colours)),
    ] {
        let want = format!(
            "// @uniform {name}: list<vec3<f32>, 32> = {}",
            site_blend::list_text(&v)
        );
        assert!(
            shipped.lines().any(|l| l == want),
            "the shipped default of `{name}` is not the generator's output: want `{want}`"
        );
    }
}

#[test]
fn static_sites_shipped_default_is_the_generators_output() {
    let (l, c) = swatch::preset_lc();
    check_shipped_default(&sites::axes6(), &swatch::full_oklab(l, c));
}

negative_control!(
    static_sites_shipped_default_is_the_generators_output,
    "the Okabe-Ito colours are not the shipped default",
    expected = "is not the generator's output",
    check_shipped_default(&sites::axes6(), &swatch::okabe_ito(0.75, 0.12))
);

// ── vmf_engine ────────────────────────────────────────────────────────────────────────────────────────────────────

fn full_engine(kappa: f64, n: [f64; 3]) -> [f64; 3] {
    let (l, c) = swatch::preset_lc();
    site_blend::vmf_engine(&sites::axes6(), &swatch::FULL_OKLAB_HUES, l, c, kappa, n)
}

fn check_neutral(hues: &[f64; 6]) {
    let (l, c) = swatch::preset_lc();
    // Opposing poles at their midpoint.
    for kappa in [0.5, 6.0, 12.0] {
        let pair = site_blend::vmf_engine(
            &sites::axes6()[..2],
            &[0.0, 180.0],
            l,
            c,
            kappa,
            unit([0.0, 0.6, 0.8]),
        );
        near(pair[1], 0.0, 1e-12, "a of an opposing pair at its midpoint");
        near(pair[2], 0.0, 1e-12, "b of an opposing pair at its midpoint");
        for s in [1.0, -1.0] {
            let lab = site_blend::vmf_engine(&sites::axes6(), hues, l, c, kappa, unit([s, s, s]));
            assert!(
                chroma(lab) <= 1e-12,
                "the six poles are not neutral at ±(1,1,1)/√3: chroma {}",
                chroma(lab)
            );
        }
        let off = site_blend::vmf_engine(&sites::axes6(), hues, l, c, kappa, [0.0, 0.0, 1.0]);
        assert!(
            chroma(off) > 0.01 || kappa < 1.0,
            "the poles are neutral at +z too: chroma {}",
            chroma(off)
        );
    }
}

#[test]
fn vmf_engine_opposing_poles_cancel() {
    check_neutral(&swatch::FULL_OKLAB_HUES);
}

negative_control!(
    vmf_engine_opposing_poles_cancel,
    "a hue table whose y poles are 100° and 280° does not cancel at (1,1,1)",
    expected = "are not neutral",
    check_neutral(&[0.0, 180.0, 100.0, 280.0, 240.0, 60.0])
);

fn check_nearest_at_large_kappa(kappa: f64) {
    let (l, c) = swatch::preset_lc();
    let poles = swatch::full_oklab(l, c);
    let p = Preset::vmf_oklab(kappa);
    for (i, n) in [
        unit([0.9, 0.3, 0.1]),
        unit([-0.8, 0.2, -0.1]),
        unit([0.1, 0.9, 0.3]),
        unit([0.1, -0.9, 0.3]),
        unit([0.2, 0.1, 0.9]),
        unit([0.1, 0.2, -0.9]),
    ]
    .into_iter()
    .enumerate()
    {
        let d: Vec<f64> = p.sites.iter().map(|s| dot(*s, n)).collect();
        let lab = site_blend::mean_lab(&site_blend::weights(p.kernel, &d), &p.colours);
        let engine = full_engine(kappa, n);
        near3(
            lab,
            poles[i],
            1e-9,
            "the mean is not the nearest pole's colour",
        );
        near3(
            engine,
            poles[i],
            1e-9,
            "the engine is not the nearest pole's colour",
        );
    }
}

#[test]
fn vmf_engine_large_kappa_is_the_nearest_pole() {
    check_nearest_at_large_kappa(200.0);
}

negative_control!(
    vmf_engine_large_kappa_is_the_nearest_pole,
    "κ = 0.5 blends all six poles",
    expected = "not the nearest pole's colour",
    check_nearest_at_large_kappa(0.5)
);

fn rotate(v: [f64; 3], axis: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = (angle.sin(), angle.cos());
    let k = unit(axis);
    let kv = [
        k[1] * v[2] - k[2] * v[1],
        k[2] * v[0] - k[0] * v[2],
        k[0] * v[1] - k[1] * v[0],
    ];
    let kd = dot(k, v);
    [0, 1, 2].map(|i| v[i] * c + kv[i] * s + k[i] * kd * (1.0 - c))
}

fn check_equivariant(rotate_n: bool) {
    let (l, c) = swatch::preset_lc();
    let colours = swatch::full_oklab(l, c);
    let axis = [1.0, 2.0, 3.0];
    let poles = sites::axes6();
    let rotated: Vec<[f64; 3]> = poles.iter().map(|p| rotate(*p, axis, 0.7)).collect();
    for n in directions() {
        for kappa in [1.0, 6.0] {
            let k = Kernel::Vmf { kappa };
            let a = blend_lab(k, &poles, &colours, n);
            let n2 = if rotate_n { rotate(n, axis, 0.7) } else { n };
            let b = blend_lab(k, &rotated, &colours, n2);
            near3(a, b, 1e-12, "blend(Rn, R·poles) is not blend(n, poles)");
        }
    }
}

fn blend_lab(k: Kernel, poles: &[[f64; 3]], colours: &[[f64; 3]], n: [f64; 3]) -> [f64; 3] {
    let d: Vec<f64> = poles.iter().map(|p| dot(*p, n)).collect();
    site_blend::mean_lab(&site_blend::weights(k, &d), colours)
}

#[test]
fn vmf_engine_is_rotation_equivariant() {
    check_equivariant(true);
}

negative_control!(
    vmf_engine_is_rotation_equivariant,
    "rotating the poles but not the direction changes the colour",
    expected = "is not blend(n, poles)",
    check_equivariant(false)
);

fn check_engine_is_the_node(hues: &[f64; 6]) {
    let (l, c) = swatch::preset_lc();
    let colours = swatch::full_oklab(l, c);
    for n in directions() {
        for kappa in [0.5, 3.0, 12.0] {
            let lab = blend_lab(Kernel::Vmf { kappa }, &sites::axes6(), &colours, n);
            let engine = site_blend::vmf_engine(&sites::axes6(), hues, l, c, kappa, n);
            near3(lab, engine, 1e-12, "the engine is not the node's mean");
        }
    }
    for kernel in [Kernel::Vmf { kappa: 3.0 }, Kernel::Nearest] {
        assert!(
            !code(&node_text(kernel)).contains("atan"),
            "the blend calls atan2"
        );
    }
}

#[test]
fn vmf_engine_is_the_nodes_mean_without_atan2() {
    check_engine_is_the_node(&swatch::FULL_OKLAB_HUES);
}

negative_control!(
    vmf_engine_is_the_nodes_mean_without_atan2,
    "an engine with the +z and -z hues swapped is not the node's mean",
    expected = "the engine is not the node's mean",
    check_engine_is_the_node(&[0.0, 180.0, 120.0, 300.0, 60.0, 240.0])
);

// ── The drawn node ────────────────────────────────────────────────────────────────────────────────────────────────

pub mod gpu {
    use super::*;
    use ledger::gen::prelude;
    use render::pipeline_cache::{block_layout, encode};
    use validation::gpu::{BindingKind, GpuHarness};

    /// The node `text` drawn for the direction `n`: its linear colour.
    pub fn draw(gpu: &GpuHarness, text: &str, n: [f32; 3]) -> [f32; 3] {
        let fragment = assemble::assemble(&drawn(text), Tier::FULL)
            .unwrap_or_else(|e| panic!("no fragment: {e}"));
        let entry = format!(
            "\n@fragment\nfn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {{\n    var ctx: Ctx;\n    \
             ctx.frag_xy = pos.xy;\n    ctx.sample.n = vec3<f32>(bitcast<f32>({}u), bitcast<f32>({}u), bitcast<f32>({}u));\n    \
             return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}}\n",
            n[0].to_bits(),
            n[1].to_bits(),
            n[2].to_bits()
        );
        let source = fragment.source.clone() + &entry;
        let mut kinds = vec![BindingKind::Uniform];
        kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
        let kernel = gpu
            .fragment(&source, "qa_shade", &[&kinds], 1, 1)
            .unwrap_or_else(|e| panic!("the fragment does not compile to a draw: {e}"));
        let blocks: Vec<Vec<u32>> = fragment
            .uniforms
            .iter()
            .map(|block| {
                let (offsets, size) = block_layout(&block.uniforms);
                let mut bytes = vec![0u8; size as usize];
                for (u, &at) in block.uniforms.iter().zip(&offsets) {
                    let value = encode(u.ty, &u.default);
                    bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
                }
                bytes
                    .chunks(4)
                    .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                    .collect()
            })
            .collect();
        let prelude_words = prelude::uniform_words(0);
        let mut group: Vec<&[u32]> = vec![&prelude_words];
        group.extend(blocks.iter().map(|w| &w[..]));
        let px = kernel
            .draw(&[&group])
            .unwrap_or_else(|e| panic!("the fragment does not draw: {e}"));
        [px[0][0], px[0][1], px[0][2]].map(f32::from_bits)
    }

    fn settings() -> Vec<(&'static str, Preset)> {
        let (l, c) = swatch::preset_lc();
        let base = Preset::vmf_oklab(3.0);
        let with = |kernel, space| Preset {
            kernel,
            space,
            ..base.clone()
        };
        let ico = |kernel, space| Preset {
            kernel,
            space,
            sites: sites::ico12(),
            colours: swatch::golden_angle(12, l, c),
        };
        let fib = |kernel, space| Preset {
            kernel,
            space,
            sites: sites::fib(20),
            colours: swatch::oi_cycle(20),
        };
        vec![
            ("vmf oklab", with(Kernel::Vmf { kappa: 3.0 }, Space::Oklab)),
            ("vmf rgb", with(Kernel::Vmf { kappa: 6.0 }, Space::Rgb)),
            (
                "topk oklab",
                ico(Kernel::TopK { k: 2, ks: 8.0 }, Space::Oklab),
            ),
            ("topk rgb", ico(Kernel::TopK { k: 3, ks: 4.0 }, Space::Rgb)),
            ("nearest oklab", ico(Kernel::Nearest, Space::Oklab)),
            ("nearest rgb", fib(Kernel::Nearest, Space::Rgb)),
            ("vmf fib", fib(Kernel::Vmf { kappa: 12.0 }, Space::Oklab)),
        ]
    }

    fn check_matches(mirror: &dyn Fn(&Preset, [f64; 3]) -> [f64; 3]) {
        let gpu = GpuHarness::new().expect("a GPU device");
        for (name, preset) in settings() {
            let text = preset.node_text().unwrap_or_else(|e| panic!("{e}"));
            for n in directions() {
                let got = draw(&gpu, &text, n.map(|x| x as f32)).map(f64::from);
                let want = mirror(&preset, n);
                for k in 0..3 {
                    assert!(
                        (got[k] - want[k]).abs() <= 5e-4,
                        "the draw differs from the mirror: {name} at {n:?}: {got:?} against {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn siteblend_draw_matches_the_mirror() {
        check_matches(&|p, n| p.colour(n));
    }

    negative_control!(
        siteblend_draw_matches_the_mirror,
        "the mirror of another kernel differs from the draw",
        expected = "the draw differs from the mirror",
        check_matches(&|p, n| Preset {
            kernel: Kernel::Nearest,
            ..p.clone()
        }
        .colour(n))
    );

    fn check_invalid_direction(expected: [f32; 3]) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let text = Preset::vmf_oklab(3.0)
            .node_text()
            .unwrap_or_else(|e| panic!("{e}"));
        for n in [
            [f32::NAN, 0.0, 1.0],
            [0.0, f32::INFINITY, 0.0],
            [0.0, 0.0, f32::NEG_INFINITY],
        ] {
            let got = draw(&gpu, &text, n);
            for k in 0..3 {
                assert!(
                    (got[k] - expected[k]).abs() <= 1e-6,
                    "a direction that is not finite draws {got:?}, not the invalid colour {expected:?}"
                );
            }
        }
    }

    #[test]
    fn siteblend_invalid_direction_draws_the_invalid_colour() {
        check_invalid_direction([0.00699541, 0.00699541, 0.009134059]);
    }

    negative_control!(
        siteblend_invalid_direction_draws_the_invalid_colour,
        "another colour is not the invalid colour",
        expected = "not the invalid colour",
        check_invalid_direction([0.5, 0.5, 0.5])
    );
}

// ── stain_lib.wgsl's site blend ──────────────────────────────────────────────────────────────────────────────────

mod stain_lib_site_blend {
    use super::*;
    use crate::compaction_ramps::stain_lib::eval;
    #[cfg(feature = "controls")]
    use crate::compaction_ramps::stain_lib::mutated;
    use render::colour::stain_lib::{self as twin, SiteKernel, WGSL as LIB};
    use validation::gpu::GpuHarness;

    const BODY: &str = r"
    var s: array<vec3<f32>, 12>;
    var c: array<vec3<f32>, 12>;
    for (var k = 0u; k < 12u; k++) { s[k] = v3(i, 7u + 3u * k); c[k] = v3(i, 43u + 3u * k); }
    let count = u32(arg(i, 0u));
    let p = v3(i, 4u);
    if (arg(i, 79u) == 0.0) {
        out = vec4<f32>(site_blend_2d(p.xy, s, c, count, arg(i, 1u), u32(arg(i, 2u)), u32(arg(i, 3u))), 0.0);
    } else {
        out = vec4<f32>(site_blend_s2(p, s, c, count, arg(i, 1u), u32(arg(i, 2u)), u32(arg(i, 3u))), 0.0);
    }
";

    const KERNELS: [SiteKernel; 6] = [
        SiteKernel::Smooth,
        SiteKernel::Top2,
        SiteKernel::Top3,
        SiteKernel::Nearest,
        SiteKernel::Top4,
        SiteKernel::Top6,
    ];

    /// Twelve sites on the plane (a ring of radius 0.8) or the sphere (the icosahedron), with a swatch each, as the f32
    /// words the shader reads.
    fn sites(sphere: bool) -> Vec<[f64; 3]> {
        if sphere {
            sites::ico12()
        } else {
            (0..12)
                .map(|k| {
                    let a = std::f64::consts::TAU * f64::from(k) / 12.0;
                    [0.8 * a.cos(), 0.8 * a.sin(), 0.0]
                })
                .collect()
        }
    }

    fn case(
        sphere: bool,
        count: usize,
        sharp: f32,
        kernel: SiteKernel,
        space: Space,
        at: [f64; 3],
    ) -> Vec<f32> {
        let colours = swatch::golden_angle(12, 0.7, 0.12);
        let mut c = vec![
            count as f32,
            sharp,
            kernel.code() as f32,
            twin::space_code(space) as f32,
        ];
        c.extend(at.map(|v| v as f32));
        for s in sites(sphere) {
            c.extend(s.map(|v| v as f32));
        }
        for k in colours {
            c.extend(k.map(|v| v as f32));
        }
        c.push(f32::from(sphere));
        c
    }

    fn mean_of(
        sphere: bool,
        count: usize,
        sharp: f64,
        kernel: SiteKernel,
        space: Space,
        at: [f64; 3],
    ) -> V3 {
        let all = sites(sphere);
        let colours = swatch::golden_angle(12, 0.7, 0.12);
        if sphere {
            twin::site_blend_s2(at, &all[..count], &colours[..count], sharp, kernel, space)
        } else {
            let flat: Vec<[f64; 2]> = all[..count].iter().map(|s| [s[0], s[1]]).collect();
            twin::site_blend_2d(
                [at[0], at[1]],
                &flat,
                &colours[..count],
                sharp,
                kernel,
                space,
            )
        }
    }

    /// Pass criterion, written before the run: for every kernel, both blend spaces, the plane and the sphere, 12 sites
    /// and 5, the GPU's blend is within 5e-4 in each linear channel of the twin (f32 `exp`, cube and sRGB transfer
    /// against f64, the bound the drawn node's own check takes).
    fn check_matches_twin(lib: &str) {
        let mut cases = Vec::new();
        for sphere in [false, true] {
            for kernel in KERNELS {
                for space in [Space::Oklab, Space::Rgb] {
                    for count in [12, 5] {
                        // Nudged off the mirror planes of both site sets, where two sites tie.
                        for at in directions() {
                            let at = unit([at[0] + 0.013, at[1] - 0.007, at[2] + 0.004]);
                            let at = if sphere {
                                at
                            } else {
                                [at[0] * 0.9, at[1] * 0.9, 0.0]
                            };
                            cases.push((sphere, count, kernel, space, at));
                        }
                    }
                }
            }
        }
        let words: Vec<Vec<f32>> = cases
            .iter()
            .map(|&(sphere, count, kernel, space, at)| case(sphere, count, 4.0, kernel, space, at))
            .collect();
        let got = eval(&GpuHarness::new().expect("a GPU device"), lib, BODY, &words);
        for (&(sphere, count, kernel, space, at), g) in cases.iter().zip(&got) {
            let want = mean_of(sphere, count, 4.0, kernel, space, at);
            for k in 0..3 {
                assert!(
                    (f64::from(g[k]) - want[k]).abs() <= 5e-4,
                    "site_blend, sphere {sphere}, {count} sites, {kernel:?}, {space:?} at {at:?}: the GPU's {:?} is not the twin's {want:?}",
                    &g[..3]
                );
            }
        }
    }

    #[test]
    fn stain_site_blend_matches_the_twin_in_the_plane_and_on_the_sphere() {
        check_matches_twin(LIB);
    }

    negative_control!(
        stain_site_blend_matches_the_twin_in_the_plane_and_on_the_sphere,
        "weights that ignore the distance are not the twin's",
        expected = "site_blend, sphere",
        check_matches_twin(&mutated(
            LIB,
            "w[pick] = exp(sharpness * (d[pick] - top));",
            "w[pick] = 1.0;"
        ))
    );

    /// Pass criterion: at each site, a sharp kernel (smooth at sharpness 80, whose nearest rival weighs at most e⁻¹³,
    /// and nearest) gives that site's colour, as linear RGB clamped to the gamut, within 1e-4 per channel, in both
    /// spaces, in the plane and on the sphere.
    fn check_at_a_site(lib: &str) {
        let colours = swatch::golden_angle(12, 0.7, 0.12);
        let mut cases = Vec::new();
        for sphere in [false, true] {
            for (kernel, sharp) in [(SiteKernel::Smooth, 80.0), (SiteKernel::Nearest, 1.0)] {
                for space in [Space::Oklab, Space::Rgb] {
                    for (k, s) in sites(sphere).iter().enumerate() {
                        cases.push((sphere, kernel, sharp, space, k, *s));
                    }
                }
            }
        }
        let words: Vec<Vec<f32>> = cases
            .iter()
            .map(|&(sphere, kernel, sharp, space, _, at)| {
                case(sphere, 12, sharp, kernel, space, at)
            })
            .collect();
        let got = eval(&GpuHarness::new().expect("a GPU device"), lib, BODY, &words);
        for (&(sphere, kernel, _, space, k, _), g) in cases.iter().zip(&got) {
            let want = oklab_to_linear(colours[k]).map(|x| x.clamp(0.0, 1.0));
            for c in 0..3 {
                assert!(
                    (f64::from(g[c]) - want[c]).abs() <= 1e-4,
                    "at site {k} (sphere {sphere}, {kernel:?}, {space:?}) the blend {:?} is not the site's colour {want:?}",
                    &g[..3]
                );
            }
        }
    }

    #[test]
    fn stain_site_blend_at_a_site_is_the_sites_colour_for_sharp_kernels() {
        check_at_a_site(LIB);
    }

    negative_control!(
        stain_site_blend_at_a_site_is_the_sites_colour_for_sharp_kernels,
        "weights that ignore the distance blend every site in, not the site's colour",
        expected = "is not the site's colour",
        check_at_a_site(&mutated(
            LIB,
            "w[pick] = exp(sharpness * (d[pick] - top));",
            "w[pick] = 1.0;"
        ))
    );
}
