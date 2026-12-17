//! Chart position's colour slot on the CPU (`render::chart_position::slot`): the bases, the layers, the brightness
//! occupants and the Torus, against the state map's SM6, SM11 and SM12.
//!
//! **Criteria, written before the runs.**
//! - Slot: each quotient offers exactly SM11's Gradients, tilings and layers (the sphere no flat tile edges and no
//!   rings); layers compose in slot order (grid over checkerboard differs from checkerboard over grid where both are in
//!   band); a layer at 0 % opacity leaves the base's colour bitwise; a layer at 100 % is its own colour; a layer a
//!   quotient does not offer is refused; every `CPS_*` calibration the shader declares equals its register entry in f32.
//! - Injective: binning the one-to-one Gradient's OKLab at `δ = 2·10⁻³` per axis over a 300 × 300 grid on each
//!   quotient, two points sharing a bin lie within the bin's extent mapped back through the map: `δ·√(Σ 1/slope²)` in
//!   the quotient's embedding (plane 0.0298, sphere 0.0314, cylinder 0.0356; the simplex's from its 2 × 2 map). Gamut:
//!   0 samples of any offered Gradient, Palette swatch or layer colour outside linear sRGB `[0, 1]` (to `10⁻¹²`) over a
//!   200 × 200 grid on each quotient.
//! - Site blend shared: the sphere's Site blend, axes6 · Full · vMF κ 3 · OKLab, through the slot and through the colour
//!   node's twin, equals Shape n̂'s `Preset::colour` over 300 seeded shapes: 0 differing bits.
//! - Palette neighbours: on every quotient and every tiling it offers, index swatches at 6 across, two grid neighbours in
//!   different tiles never share a colour (0 pairs), with at least 100 boundary pairs per tiling.
//! - Whole periods: on the cylinder, every tiling × every count (4 … 24) × 200 seeded points × both swatch sets, the
//!   Palette's colour at `θ` and `θ + 2π` agree bitwise: 0 differ.
//! - Brightness: Displacement is 0.18 at the start and 0.84 across a quotient's diameter on every quotient, 0.51 at a
//!   quarter of the sphere's; Left its starting tile is 0.30 within the tile and 0.78 out of it, compares the Torus's
//!   period cell under a Torus base, and a move once round the cylinder stays in its tile; two quotients are refused.
//! - Torus: one period on in either axis is the same colour to `10⁻¹²` over `[−10, 11]²` at aspects 0.5, 1 and 1.6 and
//!   every Repeats, and round `θ` and along `s` on the cylinder; within a period `(X, Y)` is recovered from the colour to
//!   `10⁻⁹` over a 240 × 240 grid (one-to-one) with the signed radial chroma `(a, b)·(cos 2πX, sin 2πX)` read from the
//!   map's output above 0; 0 samples out of gamut and none a clamp would change. Under a Torus base at every Repeats a
//!   move of one period along X or Y reads 0.78 and one within the period cell 0.30.
//! - Left points: a simplex field with `u` or `v` at `±EDGE` (each side of each, the four corners, 40 points) reads
//!   masses on the simplex, each in `[0, 1]` and summing to 1 within `10⁻¹²`, equal to the masses at the edge it left
//!   by; in the View frame, a left axis compacts to `tanh((u − c)/h)` at `u = ±10⁶` for both signs of `h` (0 differ).

use std::collections::HashMap;
use std::f64::consts::{PI, SQRT_2, TAU};

use render::chart_position::slot::{
    displacement, embed, gradient_lab, in_band, left_tile, n_theta, offered_gradients,
    offered_layers, offered_tilings, palette_lab, pattern, position_lab, swatch, tile_of, tile_xy,
    torus_at, torus_constants, torus_period, Base, Colour, Geometry, Gradient, Lab, Layer,
    LayerColour, NodeParams, Palette, Pattern, Point, Quotient, Refused, Slot, Spacing, Swatches,
    Tile, Tiling, LAYER_N, REPEATS,
};
use render::chart_position::{code, result_colour_with, Settings, Status};
use render::colour::site_blend::{self, Kernel, Preset, Space};
use render::colour::space::oklab_to_linear;
use validation::negative_control;

const SHADER: &str = include_str!("../shaders/wgsl/frag/colour/chart_position_result.wgsl");

/// What a control breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The simplex's masses formed from the raw field.
    RawMasses,
    /// A View-frame left axis compacted to `sign(u)`, whatever the half-width's sign.
    SignIgnored,
    /// Layers composed as a set, in a fixed order whatever the slot's.
    Unordered,
    /// Flat tile edges offered on the sphere.
    FlatLayerOnSphere,
    /// The shader's Torus radius one thousandth off the register's.
    ShaderDrift,
    /// The sphere's 3D map at a fixed lightness: `n̂` and its mirror share a colour.
    FixedL,
    /// The plane's colour from a closed hue circle along `x` alone.
    HueOnLine,
    /// Every Gradient's chroma tripled.
    Saturated,
    /// A second Site blend: the prototype's similarity `−½|n̂ − p|²` in place of `n̂·p`.
    SecondBlend,
    /// A two-colouring by `(i + j + o) mod 2`.
    TwoColour,
    /// The cylinder's tiles counted 4 round `θ`, not a multiple of 6.
    SeamUnclosed,
    /// The plane's tiling at 4 across in place of the cylinder's round `θ`.
    PlaneTiling,
    /// The Palette's tile compared under a Torus base.
    PaletteUnderTorus,
    /// Displacement read from the colour's OKLab distance.
    ColourAsDistance,
    /// A point on another quotient cast to the first's and compared.
    SilentCast,
    /// One period read as `n + 1` across.
    OffByOne,
    /// The Torus's tube as wide as its ring, `R = r`.
    TubeIsRing,
    /// The Torus's radii ×1.10, past the gamut.
    Wide,
    /// The radii ×1.10 with a per-pixel clamp over them.
    WideClamped,
    /// The Torus's lightness and chroma radii exchanged: the tube self-intersecting.
    Swapped,
    /// The Torus's period computed in compacted units.
    Compacted,
}

#[cfg_attr(not(feature = "controls"), allow(dead_code))]
/// Each fault must fail `check` with a panic naming `trips`, the assertion it breaks; then panics `expected`.
fn every_fault_fails(expected: &str, faults: &[(Fault, &str)], check: fn(Fault)) {
    for &(fault, trips) in faults {
        let message = std::panic::catch_unwind(|| check(fault))
            .err()
            .map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| panic!("the control {fault:?} passed the check"));
        assert!(
            message.contains(trips),
            "the control {fault:?} failed for another reason: {message}"
        );
    }
    panic!("{expected}");
}

/// splitmix64's next value in `[0, 1)`.
fn rng(seed: u64) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn layer(pattern: Pattern, colour: LayerColour, opacity: f64) -> Layer {
    Layer {
        pattern,
        n: 6,
        colour,
        opacity,
    }
}

fn gradient(kind: Gradient, repeats: u32) -> Slot {
    Slot {
        base: Base::Gradient { kind, repeats },
        ..Slot::default()
    }
}

fn lab(slot: &Slot, p: &Point) -> Lab {
    slot.colour(p)
        .unwrap_or_else(|e| panic!("{p:?}: {e}"))
        .lab()
}

// ── The slot ────────────────────────────────────────────────────────────────────────────────────────────────────

/// A quotient and the Gradients, tilings and layers it offers.
type Offered = (
    Quotient,
    &'static [Gradient],
    &'static [Tiling],
    &'static [Pattern],
);

fn check_slot(fault: Fault) {
    use Gradient as G;
    use Pattern as P;
    use Tiling as T;
    // SM11's tables, as the spec gives them.
    const FLAT_LAYERS: [Pattern; 9] = [
        P::Grid,
        P::Checker,
        P::HexEdges,
        P::TriEdges,
        P::BrickEdges,
        P::StripesX,
        P::StripesY,
        P::Rings,
        P::Dots,
    ];
    let want: [Offered; 4] = [
        (
            Quotient::Sphere,
            &[G::OneToOne, G::First, G::Second],
            &[T::LatLon, T::Fibonacci, T::StripesX, T::StripesY],
            &[
                P::Grid,
                P::Checker,
                P::StripesX,
                P::StripesY,
                P::FibEdges,
                P::Dots,
            ],
        ),
        (
            Quotient::Plane,
            &[G::OneToOne, G::Torus, G::First, G::Second, G::Radial],
            &[
                T::Square,
                T::Hexagons,
                T::Triangles,
                T::Brick,
                T::StripesX,
                T::StripesY,
            ],
            &FLAT_LAYERS,
        ),
        (
            Quotient::Cylinder,
            &[G::OneToOne, G::Torus, G::First, G::Second],
            &[
                T::Square,
                T::Hexagons,
                T::Triangles,
                T::Brick,
                T::StripesX,
                T::StripesY,
            ],
            &FLAT_LAYERS,
        ),
        (
            Quotient::Simplex,
            &[G::OneToOne, G::First, G::Second],
            &[T::Triangles, T::StripesX, T::StripesY],
            &FLAT_LAYERS,
        ),
    ];
    for (q, gradients, tilings, layers) in want {
        let offered_layers = |q: Quotient| -> &'static [Pattern] {
            if fault == Fault::FlatLayerOnSphere {
                offered_layers(Quotient::Plane)
            } else {
                offered_layers(q)
            }
        };
        assert_eq!(
            offered_gradients(q),
            gradients,
            "{q:?}: the Gradients offered"
        );
        assert_eq!(offered_tilings(q), tilings, "{q:?}: the tilings offered");
        assert_eq!(offered_layers(q), layers, "{q:?}: the layers offered");
    }
    let sphere = Point::Sphere([0.0, 0.6, 0.8]);
    let refused = Slot {
        layers: vec![layer(P::HexEdges, LayerColour::Dark, 0.5)],
        ..Slot::default()
    }
    .colour(&sphere);
    assert_eq!(
        refused,
        Err(Refused::Layer(Quotient::Sphere, P::HexEdges)),
        "a flat layer on the sphere is not refused"
    );

    // A plane point in band of both the grid (X = 1.006) and the checkerboard (⌊X⌋ + ⌊Y⌋ = 1).
    let p = Point::chart([(1.0 + 0.006) / 6.0, 0.5 / 6.0]);
    let g = Geometry::default();
    for pat in [P::Grid, P::Checker] {
        assert!(
            in_band(
                &p,
                &g,
                &layer(pat, LayerColour::Dark, 1.0),
                Spacing::ChartUnits
            ),
            "the order point is not in band of {pat:?}"
        );
    }
    let compose = |layers: Vec<Layer>| {
        let mut layers = layers;
        if fault == Fault::Unordered {
            layers.sort_by_key(|l| format!("{:?}", l.pattern));
        }
        lab(
            &Slot {
                layers,
                ..Slot::default()
            },
            &p,
        )
    };
    let grid = layer(P::Grid, LayerColour::Dark, 0.5);
    let checker = layer(P::Checker, LayerColour::Light, 0.5);
    assert_ne!(
        compose(vec![checker, grid]),
        compose(vec![grid, checker]),
        "the layer order does not change the colour"
    );
    let base = lab(&Slot::default(), &p);
    assert_eq!(
        compose(vec![layer(P::Grid, LayerColour::White, 0.0)]).map(f64::to_bits),
        base.map(f64::to_bits),
        "a layer at 0 % opacity changed the colour"
    );
    assert_eq!(
        compose(vec![layer(P::Grid, LayerColour::Black, 1.0)]),
        LayerColour::Black.lab(),
        "a layer at 100 % is not its own colour"
    );

    // The shader's calibrations against the register.
    let shader = if fault == Fault::ShaderDrift {
        SHADER.replace(
            "const CPS_TORUS_R_MAJOR: f32 = 0.074;",
            "const CPS_TORUS_R_MAJOR: f32 = 0.07407;",
        )
    } else {
        SHADER.to_owned()
    };
    let mut read = 0;
    for line in shader.lines() {
        let Some(rest) = line.strip_prefix("const CPS_") else {
            continue;
        };
        let (name, value) = rest
            .split_once(": f32 = ")
            .unwrap_or_else(|| panic!("a CPS constant not an f32: {line}"));
        if matches!(name, "PI" | "TAU" | "SQRT3" | "EDGE") {
            continue;
        }
        let value: f32 = value
            .trim_end_matches(';')
            .parse()
            .unwrap_or_else(|e| panic!("{line}: {e}"));
        if name == "EDGE_INSET" {
            assert!(
                value == render::chart_position::slot::EDGE_INSET as f32 && 1.0 - value < 1.0,
                "the shader's CPS_EDGE_INSET is not the twin's, or f32 rounds 1 − it to 1"
            );
            continue;
        }
        let entry = format!("chart_slot_{}", name.to_lowercase());
        let k = ledger::constants::REGISTER
            .iter()
            .find(|k| k.name == entry)
            .unwrap_or_else(|| panic!("`{entry}` is not in the register"));
        assert_eq!(
            value,
            k.number() as f32,
            "the shader's CPS_{name} is not the register's `{entry}`"
        );
        read += 1;
    }
    assert_eq!(read, 21, "the shader's calibrations read");
}

#[test]
fn chart_position_slot() {
    check_slot(Fault::None);
}

negative_control!(
    chart_position_slot,
    "layers composed as a set, a flat layer offered on the sphere and a shader calibration off the register must each \
     fail",
    expected = "every slot control failed",
    every_fault_fails(
        "every slot control failed",
        &[(Fault::Unordered, "the layer order does not change the colour"), (Fault::FlatLayerOnSphere, "Sphere: the layers offered"), (Fault::ShaderDrift, "is not the register's")],
        check_slot
    )
);

// ── One-to-one and in gamut ────────────────────────────────────────────────────────────────────────────────────

/// An `n × n` grid of points on `q`.
fn grid(q: Quotient, n: usize) -> Vec<Point> {
    let at = |i: usize| (i as f64 + 0.5) / n as f64;
    let mut out = Vec::with_capacity(n * n);
    for i in 0..n {
        for j in 0..n {
            out.push(match q {
                Quotient::Plane => Point::chart([-1.0 + 3.0 * at(i), -1.0 + 3.0 * at(j)]),
                Quotient::Sphere => {
                    let z = 2.0 * at(i) - 1.0;
                    let r = (1.0 - z * z).sqrt();
                    let t = TAU * at(j);
                    Point::Sphere([r * libm::cos(t), r * libm::sin(t), z])
                }
                Quotient::Cylinder => Point::Cylinder {
                    theta: TAU * at(i),
                    v: -2.0 + 4.0 * at(j),
                },
                Quotient::Simplex => Point::simplex_uv([at(i), at(j)]),
            });
        }
    }
    out
}

fn register(name: &str) -> f64 {
    ledger::constants::REGISTER
        .iter()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not in the register"))
        .number()
}

/// The largest distance in the embedding between two points whose one-to-one colours share a bin of width `delta`.
fn bound(q: Quotient, delta: f64) -> f64 {
    let diagonal =
        |slopes: &[f64]| delta * slopes.iter().map(|s| 1.0 / (s * s)).sum::<f64>().sqrt();
    match q {
        Quotient::Plane => {
            let c = register("chart_slot_plane_c");
            diagonal(&[c, c])
        }
        Quotient::Sphere => {
            let c = register("chart_slot_sphere_c");
            diagonal(&[c, c, register("chart_slot_sphere_l_slope")])
        }
        Quotient::Cylinder => {
            let c = register("chart_slot_cylinder_c");
            diagonal(&[c, c, register("chart_slot_cylinder_l_slope")])
        }
        Quotient::Simplex => {
            // (a, b) = C·Σ mᵢ(cos hᵢ, sin hᵢ) on the plane Σ Δmᵢ = 0, in the orthonormal basis e₁, e₂ of that plane.
            let c = register("chart_slot_simplex_c");
            let h = [0.5, TAU / 3.0 + 0.5, 2.0 * TAU / 3.0 + 0.5];
            let e = [
                [1.0 / SQRT_2, -1.0 / SQRT_2, 0.0],
                [1.0 / 6f64.sqrt(), 1.0 / 6f64.sqrt(), -2.0 / 6f64.sqrt()],
            ];
            let col = |b: [f64; 3]| {
                [
                    c * (0..3).map(|i| b[i] * libm::cos(h[i])).sum::<f64>(),
                    c * (0..3).map(|i| b[i] * libm::sin(h[i])).sum::<f64>(),
                ]
            };
            let (m1, m2) = (col(e[0]), col(e[1]));
            let det = m1[0] * m2[1] - m2[0] * m1[1];
            [[delta, delta], [delta, -delta]]
                .iter()
                .map(|d| {
                    let x = (m2[1] * d[0] - m2[0] * d[1]) / det;
                    let y = (-m1[1] * d[0] + m1[0] * d[1]) / det;
                    x.hypot(y)
                })
                .fold(0.0, f64::max)
        }
    }
}

fn one_to_one(fault: Fault, p: &Point) -> Lab {
    let mut lab = position_lab(p);
    match (fault, p) {
        (Fault::FixedL, Point::Sphere(_)) => lab[0] = register("chart_slot_sphere_l0"),
        (Fault::HueOnLine, Point::Plane { s, .. }) => {
            lab = render::chart_position::slot::hue(PI * (s[0] + 1.0));
        }
        _ => {}
    }
    lab
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn in_gamut(lab: Lab) -> bool {
    oklab_to_linear(lab)
        .iter()
        .all(|&x| (-1e-12..=1.0 + 1e-12).contains(&x))
}

fn check_injective(fault: Fault) {
    let delta = 2e-3;
    for q in Quotient::ALL {
        let b = bound(q, delta);
        let mut bins: HashMap<[i64; 3], Vec<Vec<f64>>> = HashMap::new();
        for p in grid(q, 300) {
            let key = one_to_one(fault, &p).map(|x| libm::floor(x / delta) as i64);
            bins.entry(key).or_default().push(embed(&p));
        }
        let mut worst = 0.0f64;
        for points in bins.values() {
            for (i, a) in points.iter().enumerate() {
                for c in &points[i + 1..] {
                    worst = worst.max(distance(a, c));
                }
            }
        }
        println!(
            "{q:?}: {} bins, the widest bin spans {worst:.4} in the embedding, bound {b:.4}",
            bins.len()
        );
        assert!(
            worst <= b + 1e-12,
            "{q:?}: two points {worst:.4} apart share a colour bin (bound {b:.4}): not one-to-one"
        );
    }
}

fn check_gamut(fault: Fault) {
    for q in Quotient::ALL {
        let mut out = 0;
        let mut seen = 0;
        let points = grid(q, 200);
        let mut look = |lab: Lab| {
            seen += 1;
            if !in_gamut(lab) {
                out += 1;
            }
        };
        for p in &points {
            for &g in offered_gradients(q) {
                let mut lab = gradient_lab(p, &Geometry::default(), g, 2).expect("offered");
                if fault == Fault::Saturated {
                    lab = [lab[0], 3.0 * lab[1], 3.0 * lab[2]];
                }
                look(lab);
            }
            for &tiling in offered_tilings(q) {
                for swatches in [Swatches::Index, Swatches::Golden] {
                    let pal = Palette {
                        tiling,
                        n: 6,
                        swatches,
                        spacing: Spacing::ChartUnits,
                    };
                    look(palette_lab(p, &Geometry::default(), &pal));
                }
            }
        }
        for c in LayerColour::ALL {
            look(c.lab());
        }
        println!("{q:?}: {out} of {seen} colours out of gamut");
        assert_eq!(out, 0, "{q:?}: {out} of {seen} colours out of gamut");
    }
}

#[test]
fn chart_position_injective() {
    check_injective(Fault::None);
    check_gamut(Fault::None);
}

negative_control!(
    chart_position_injective,
    "the sphere's map at a fixed lightness, a closed hue circle along a line and a tripled chroma must each fail",
    expected = "every one-to-one control failed",
    every_fault_fails(
        "every one-to-one control failed",
        &[(Fault::FixedL, "not one-to-one"), (Fault::HueOnLine, "not one-to-one"), (Fault::Saturated, "colours out of gamut")],
        |f| {
            check_injective(f);
            check_gamut(f);
        }
    )
);

// ── The sphere's Site blend is Shape n̂'s ─────────────────────────────────────────────────────────────────────────

fn check_site_blend_shared(fault: Fault) {
    let (l, c) = render::colour::swatch::preset_lc();
    let preset = Preset {
        kernel: Kernel::Vmf { kappa: 3.0 },
        space: Space::Oklab,
        sites: render::colour::sites::axes6(),
        colours: render::colour::swatch::full_oklab(l, c),
    };
    let params = NodeParams {
        base: 1,
        ..NodeParams::default()
    };
    let slot = params.slot(Quotient::Sphere);
    assert_eq!(
        slot.base,
        Base::SphereSites(preset.clone()),
        "the node's sphere Site blend"
    );
    let window = Settings::default().window;
    let mut next = rng(0x5EED_0048);
    let mut differ = 0;
    for _ in 0..300 {
        let v = [next() - 0.5, next() - 0.5, next() - 0.5];
        let r = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let n32 = v.map(|x| (x / r) as f32);
        let n = n32.map(f64::from);
        let shape_n = preset.colour(n);
        let through_slot = if fault == Fault::SecondBlend {
            let d: Vec<f64> = preset
                .sites
                .iter()
                .map(|p| -0.5 * distance(p, &n).powi(2))
                .collect();
            site_blend::mean(
                preset.space,
                &site_blend::weights(preset.kernel, &d),
                &preset.colours,
            )
        } else {
            match slot.colour(&Point::Sphere(n)) {
                Ok(Colour::Linear(rgb)) => rgb,
                other => panic!("the slot's Site blend is not linear sRGB: {other:?}"),
            }
        };
        let f = [
            n32[0],
            n32[1],
            n32[2],
            code(Status::On, render::chart_position::Quotient::Sphere),
        ];
        let node = result_colour_with(f, &params, &window, [0.0; 3], [0.0; 3]).expect("a colour");
        let want = shape_n.map(|x| x as f32);
        if through_slot.map(f64::to_bits) != shape_n.map(f64::to_bits)
            || node.map(f32::to_bits) != want.map(f32::to_bits)
        {
            differ += 1;
        }
    }
    println!("the sphere's Site blend: {differ} of 300 shapes differ from Shape n̂'s");
    assert_eq!(
        differ, 0,
        "{differ} of 300 shapes differ from Shape n̂'s Site blend"
    );
}

#[test]
fn chart_position_site_blend_shared() {
    check_site_blend_shared(Fault::None);
}

negative_control!(
    chart_position_site_blend_shared,
    "a second Site blend, the prototype's −½|n̂ − p|², must fail",
    expected = "differ from Shape n̂'s Site blend",
    check_site_blend_shared(Fault::SecondBlend)
);

// ── Palette neighbours differ ───────────────────────────────────────────────────────────────────────────────────

/// The Palette's tile and colour of `p`, under `fault`. A cylinder tile's `i` is reduced to one turn (`n` tiles round
/// `θ`, a brick row's `n/2`), so a tile straddling the seam is one tile.
fn palette(fault: Fault, p: &Point, pal: &Palette) -> (Tile, Lab) {
    let g = Geometry::default();
    let turn = |t: Tile, n: i64| {
        let per = if pal.tiling == Tiling::Brick {
            n / 2
        } else {
            n
        };
        Tile {
            i: t.i.rem_euclid(per),
            ..t
        }
    };
    if let (Fault::SeamUnclosed, Point::Cylinder { theta, .. }) = (fault, p) {
        let [_, y] = tile_xy(p, &g, pal.n, Spacing::ChartUnits);
        let t = pattern(pal.tiling, theta / TAU * 4.0, y);
        return (turn(t, 4), swatch(Swatches::Index, t.i, t.j, 0));
    }
    let mut t = tile_of(p, &g, pal.tiling, pal.n, pal.spacing);
    if let Point::Cylinder { .. } = p {
        t = turn(t, i64::from(n_theta(pal.n)));
    }
    if fault == Fault::TwoColour && !t.cell {
        let k = (t.i + t.j + t.o).rem_euclid(2) as f64;
        return (t, [0.72, 0.08 * k, 0.0]);
    }
    (t, palette_lab(p, &g, pal))
}

fn check_neighbours(fault: Fault) {
    let n = 400;
    for q in Quotient::ALL {
        // A grid in the quotient's own coordinates; θ wraps on the sphere and the cylinder.
        let at = |i: usize, j: usize| -> Point {
            let (x, y) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
            match q {
                Quotient::Plane => Point::chart([-0.5 + 2.0 * x, -0.5 + 2.0 * y]),
                Quotient::Sphere => {
                    let z = 2.0 * y - 1.0;
                    let r = (1.0 - z * z).sqrt();
                    Point::Sphere([r * libm::cos(TAU * x), r * libm::sin(TAU * x), z])
                }
                Quotient::Cylinder => Point::Cylinder {
                    theta: TAU * x,
                    v: -0.5 + 2.0 * y,
                },
                Quotient::Simplex => Point::simplex_uv([x, y]),
            }
        };
        let wraps = matches!(q, Quotient::Sphere | Quotient::Cylinder);
        for &tiling in offered_tilings(q) {
            let pal = Palette {
                tiling,
                n: 6,
                swatches: Swatches::Index,
                spacing: Spacing::ChartUnits,
            };
            let cells: Vec<(Tile, Lab)> = (0..n * n)
                .map(|k| palette(fault, &at(k / n, k % n), &pal))
                .collect();
            let (mut pairs, mut shared) = (0, 0);
            for i in 0..n {
                for j in 0..n {
                    let a = &cells[i * n + j];
                    let mut right = vec![];
                    if i + 1 < n {
                        right.push((i + 1) * n + j);
                    } else if wraps {
                        right.push(j);
                    }
                    if j + 1 < n {
                        right.push(i * n + j + 1);
                    }
                    for b in right.into_iter().map(|k| &cells[k]) {
                        if a.0 != b.0 {
                            pairs += 1;
                            if a.1 == b.1 {
                                shared += 1;
                            }
                        }
                    }
                }
            }
            println!("{q:?} {tiling:?}: {pairs} boundary pairs, {shared} share a colour");
            assert!(
                pairs >= 100,
                "{q:?} {tiling:?}: only {pairs} boundary pairs"
            );
            assert_eq!(
                shared, 0,
                "{q:?} {tiling:?}: {shared} of {pairs} neighbouring tiles share a colour"
            );
        }
    }
}

#[test]
fn palette_neighbours_differ() {
    check_neighbours(Fault::None);
}

negative_control!(
    palette_neighbours_differ,
    "a two-colouring and a seam counted 4 round θ must each fail",
    expected = "every neighbour control failed",
    every_fault_fails(
        "every neighbour control failed",
        &[
            (Fault::TwoColour, "neighbouring tiles share a colour"),
            (Fault::SeamUnclosed, "neighbouring tiles share a colour")
        ],
        check_neighbours
    )
);

// ── Whole periods round the cylinder ───────────────────────────────────────────────────────────────────────────

fn check_whole_periods(fault: Fault) {
    let g = Geometry::default();
    let mut next = rng(0x5EED_6000);
    let (mut compared, mut differ) = (0, 0);
    for &tiling in offered_tilings(Quotient::Cylinder) {
        for n in LAYER_N {
            for swatches in [Swatches::Index, Swatches::Golden] {
                let pal = Palette {
                    tiling,
                    n,
                    swatches,
                    spacing: Spacing::ChartUnits,
                };
                for _ in 0..200 {
                    let (theta, v) = (TAU * next(), -1.0 + 3.0 * next());
                    let colour = |turns: f64| {
                        if fault == Fault::PlaneTiling {
                            let u = [theta / TAU + turns, v];
                            palette_lab(
                                &Point::Plane { u, s: [0.0; 2] },
                                &g,
                                &Palette { n: 4, ..pal },
                            )
                        } else {
                            palette_lab(
                                &Point::Cylinder {
                                    theta: theta + TAU * turns,
                                    v,
                                },
                                &g,
                                &pal,
                            )
                        }
                    };
                    compared += 1;
                    if colour(0.0).map(f64::to_bits) != colour(1.0).map(f64::to_bits) {
                        differ += 1;
                    }
                }
            }
        }
    }
    println!("round the cylinder: {differ} of {compared} colours differ one turn on");
    assert_eq!(
        differ, 0,
        "{differ} of {compared} colours differ one turn round θ"
    );
}

#[test]
fn whole_periods() {
    check_whole_periods(Fault::None);
}

negative_control!(
    whole_periods,
    "the plane's tiling at 4 across in place of round θ must fail",
    expected = "colours differ one turn round θ",
    check_whole_periods(Fault::PlaneTiling)
);

// ── The brightness occupants ───────────────────────────────────────────────────────────────────────────────────

fn check_brightness(fault: Fault) {
    let disp = |now: &Point, start: &Point| -> Result<f64, Refused> {
        match fault {
            Fault::ColourAsDistance => {
                let d = distance(&position_lab(now), &position_lab(start));
                Ok(0.18 + 0.66 * (d / (0.5 * now.quotient().diameter())).min(1.0))
            }
            Fault::SilentCast if now.quotient() != start.quotient() => {
                let cast = match *start {
                    Point::Sphere(n) => Point::Plane {
                        u: [n[0], n[1]],
                        s: [n[0], n[1]],
                    },
                    p => p,
                };
                displacement(now, &cast)
            }
            _ => displacement(now, start),
        }
    };
    let close = |got: f64, want: f64, what: &str| {
        assert!(
            (got - want).abs() <= 1e-12,
            "{what}: B = {got}, want {want}"
        );
    };
    let far = 1e9;
    let diametric: [(Point, Point); 4] = [
        (
            Point::Sphere([0.0, 0.0, 1.0]),
            Point::Sphere([0.0, 0.0, -1.0]),
        ),
        (Point::chart([-far, -far]), Point::chart([far, far])),
        (
            Point::Cylinder { theta: 0.0, v: far },
            Point::Cylinder { theta: PI, v: -far },
        ),
        (
            Point::Simplex([1.0, 0.0, 0.0]),
            Point::Simplex([0.0, 1.0, 0.0]),
        ),
    ];
    for (a, b) in diametric {
        let q = a.quotient();
        close(
            disp(&a, &a).expect("one quotient"),
            0.18,
            &format!("{q:?}: at the start"),
        );
        close(
            disp(&a, &b).expect("one quotient"),
            0.84,
            &format!("{q:?}: across the diameter"),
        );
    }
    // A chord of a quarter of the sphere's diameter, 2 sin(α/2) = 1/2.
    let alpha = 2.0 * libm::asin(0.25);
    let quarter = Point::Sphere([libm::sin(alpha), 0.0, libm::cos(alpha)]);
    close(
        disp(&quarter, &Point::Sphere([0.0, 0.0, 1.0])).expect("one quotient"),
        0.51,
        "a quarter of the sphere's diameter",
    );
    assert!(
        disp(&Point::chart([0.5, 0.5]), &Point::Sphere([0.0, 0.0, 1.0])).is_err(),
        "mixed quotients are not refused"
    );

    // Left its starting tile.
    let left = |slot: &Slot, now: &Point, start: &Point| -> f64 {
        if fault == Fault::PaletteUnderTorus {
            left_tile(&Slot::default(), now, start).expect("one quotient")
        } else {
            left_tile(slot, now, start).expect("one quotient")
        }
    };
    for repeats in REPEATS {
        let torus = gradient(Gradient::Torus, repeats);
        let p = 1.0 / f64::from(repeats);
        let at = |x: f64, y: f64| Point::chart([x * p, y * p]);
        let start = at(0.25, 0.25);
        let cases = [
            (at(0.75, 0.75), 0.30, "within the Torus's period cell"),
            (at(1.25, 0.25), 0.78, "a period on along X"),
            (at(0.25, 1.25), 0.78, "a period on along Y"),
        ];
        for (now, want, what) in cases {
            close(
                left(&torus, &now, &start),
                want,
                &format!("{repeats} across: {what}"),
            );
        }
    }
    let start = Point::chart([0.05, 0.05]);
    let palette = Slot::default();
    close(
        left(&palette, &Point::chart([0.10, 0.10]), &start),
        0.30,
        "within the tile",
    );
    close(
        left(&palette, &Point::chart([0.30, 0.10]), &start),
        0.78,
        "out of the tile",
    );
    let c0 = Point::Cylinder { theta: 0.3, v: 0.4 };
    let c1 = Point::Cylinder {
        theta: 0.3 + TAU,
        v: 0.4,
    };
    close(left(&palette, &c1, &c0), 0.30, "once round the cylinder");
    assert!(
        matches!(
            left_tile(&palette, &c0, &Point::chart([0.5, 0.5])),
            Err(Refused::Mixed(..))
        ),
        "a tile on another quotient is not refused"
    );
}

#[test]
fn chart_position_brightness() {
    check_brightness(Fault::None);
}

negative_control!(
    chart_position_brightness,
    "the Palette's tile under a Torus base, a colour read as a distance and a mixed quotient cast silently must each \
     fail",
    expected = "every brightness control failed",
    every_fault_fails(
        "every brightness control failed",
        &[(Fault::PaletteUnderTorus, "within the Torus's period cell"), (Fault::ColourAsDistance, "across the diameter"), (Fault::SilentCast, "mixed quotients are not refused")],
        check_brightness
    )
);

// ── The Torus ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The Torus's colour at `(X, Y)` under `fault`, and the radii it was made with.
fn torus(fault: Fault, xy: [f64; 2]) -> (Lab, (f64, f64, f64, f64)) {
    let (big_r, r, l0, rl) = torus_constants();
    let k = match fault {
        Fault::TubeIsRing => (r, r, l0, rl),
        Fault::Wide | Fault::WideClamped => (1.10 * big_r, 1.10 * r, l0, rl),
        Fault::Swapped => (big_r, rl, l0, r),
        _ => return (torus_at(xy), (big_r, r, l0, rl)),
    };
    let th = TAU * (xy[0] - libm::floor(xy[0]));
    let ph = TAU * (xy[1] - libm::floor(xy[1]));
    let cc = k.0 + k.1 * libm::cos(ph);
    let lab = [
        k.2 + k.3 * libm::sin(ph),
        cc * libm::cos(th),
        cc * libm::sin(th),
    ];
    if fault == Fault::WideClamped {
        let rgb = oklab_to_linear(lab).map(|x| x.clamp(0.0, 1.0));
        return (render::colour::space::linear_to_oklab(rgb), k);
    }
    (lab, k)
}

fn check_torus(fault: Fault) {
    // The seam: one period on in either axis, on the plane at each aspect and Repeats, and on the cylinder.
    let mut next = rng(0x5EED_7040);
    let mut worst = 0.0f64;
    for aspect in [0.5, 1.0, 1.6] {
        for repeats in REPEATS {
            let slot = Slot {
                geometry: Geometry {
                    aspect,
                    ..Geometry::default()
                },
                ..gradient(Gradient::Torus, repeats)
            };
            let mut period =
                torus_period(Quotient::Plane, &slot.geometry, repeats).expect("the plane");
            if fault == Fault::OffByOne {
                period[0] *= f64::from(repeats) / f64::from(repeats + 1);
            }
            for _ in 0..200 {
                let u = [-10.0 + 21.0 * next(), -10.0 + 21.0 * next()];
                // A period computed in compacted units: the Torus read at `s`, not at `u`.
                let colour = |u: [f64; 2]| match (fault, Point::chart(u)) {
                    (Fault::Compacted, Point::Plane { s, .. }) => torus_at([
                        (s[0] + 1.0) / 2.0 * f64::from(repeats),
                        (s[1] + 1.0) / 2.0 * f64::from(repeats),
                    ]),
                    (_, p) => lab(&slot, &p),
                };
                let here = colour(u);
                for on in [[u[0] + period[0], u[1]], [u[0], u[1] + period[1]]] {
                    worst = worst.max(distance(&here, &colour(on)));
                }
            }
        }
    }
    for repeats in REPEATS {
        let slot = gradient(Gradient::Torus, repeats);
        let mut period =
            torus_period(Quotient::Cylinder, &slot.geometry, repeats).expect("the cylinder");
        if fault == Fault::OffByOne {
            period[1] *= f64::from(repeats) / f64::from(repeats + 1);
        }
        for _ in 0..200 {
            let (theta, v) = (-10.0 + 21.0 * next(), -10.0 + 21.0 * next());
            let at = |theta, v| lab(&slot, &Point::Cylinder { theta, v });
            let here = at(theta, v);
            worst = worst.max(distance(&here, &at(theta + period[0], v)));
            worst = worst.max(distance(&here, &at(theta, v + period[1])));
        }
    }
    println!("the Torus one period on: largest OKLab difference {worst:.3e}");
    assert!(
        worst <= 1e-12,
        "one period on is not the same colour: {worst:.3e}"
    );

    // One-to-one within a period: (X, Y) recovered from the colour, and the signed radial chroma
    // (a, b)·(cos 2πX, sin 2πX), read from the map's output, above 0; no sample out of gamut or moved by a clamp.
    let n = 240;
    let (mut off, mut min_c, mut out) = (0.0f64, f64::INFINITY, 0);
    for i in 0..n {
        for j in 0..n {
            let xy = [i as f64 / n as f64, j as f64 / n as f64];
            let (c, (big_r, r, l0, rl)) = torus(fault, xy);
            let chroma = c[1].hypot(c[2]);
            let cos_phi = (chroma - big_r) / r;
            let sin_phi = (c[0] - l0) / rl;
            let wrap = |x: f64| x - libm::floor(x);
            let x = wrap(libm::atan2(c[2], c[1]) / TAU);
            let y = wrap(libm::atan2(sin_phi, cos_phi) / TAU);
            let gap = |a: f64, b: f64| {
                let d = (a - b).abs();
                d.min(1.0 - d)
            };
            off = off.max(gap(x, xy[0])).max(gap(y, xy[1]));
            let th = TAU * xy[0];
            min_c = min_c.min(c[1] * libm::cos(th) + c[2] * libm::sin(th));
            let rgb = oklab_to_linear(c);
            if !in_gamut(c) || rgb.map(|x| x.clamp(0.0, 1.0)) != rgb {
                out += 1;
            }
        }
    }
    println!(
        "the Torus within a period: (X, Y) recovered to {off:.3e}, radial chroma at least {min_c:.4}, {out} of {} out \
         of gamut",
        n * n
    );
    assert!(
        off <= 1e-9,
        "(X, Y) is not recovered from the colour: off by {off:.3e}"
    );
    assert!(min_c > 0.0, "the radial chroma reaches {min_c}");
    assert_eq!(out, 0, "{out} of {} Torus colours out of gamut", n * n);
}

#[test]
fn chart_position_torus() {
    check_torus(Fault::None);
}

negative_control!(
    chart_position_torus,
    "a period one count off, a period in compacted units, a tube as wide as its ring, L and chroma swapped, the radii \
     ×1.10, and the radii ×1.10 under a clamp must each fail",
    expected = "every Torus control failed",
    every_fault_fails(
        "every Torus control failed",
        &[(Fault::OffByOne, "one period on is not the same colour"), (Fault::Compacted, "one period on is not the same colour"), (Fault::TubeIsRing, "is not recovered from the colour"), (Fault::Swapped, "is not recovered from the colour"), (Fault::Wide, "Torus colours out of gamut"), (Fault::WideClamped, "is not recovered from the colour")],
        check_torus
    )
);

// ── Left points ──────────────────────────────────────────────────────────────────────────────────────────────────

fn check_left_points(fault: Fault) {
    use render::chart_position::{compact, point, simplex_edge, Window, EDGE};
    let window = Window {
        centre: [0.4, 0.55],
        half: [0.3, -0.25],
    };
    let simplex = render::chart_position::Quotient::Simplex;
    let mut next = rng(0x1EF7);
    let mut cases: Vec<[f32; 2]> = Vec::new();
    for side in [EDGE, -EDGE] {
        for _ in 0..9 {
            cases.push([side, next() as f32]);
            cases.push([next() as f32, side]);
        }
        cases.push([side, EDGE]);
        cases.push([side, -EDGE]);
    }
    for uv in &cases {
        let f = [uv[0], uv[1], 0.0, code(Status::Left, simplex)];
        let Some(Point::Simplex(mut m)) = point(f, &window) else {
            panic!("a left simplex field is not a simplex point");
        };
        if fault == Fault::RawMasses {
            let Point::Simplex(raw) = Point::simplex_uv(uv.map(f64::from)) else {
                unreachable!()
            };
            m = raw;
        }
        let at_edge = Point::simplex_uv(uv.map(simplex_edge));
        assert!(
            m.iter().all(|x| (0.0..=1.0).contains(x))
                && (m.iter().sum::<f64>() - 1.0).abs() <= 1e-12
                && Point::Simplex(m) == at_edge,
            "{uv:?}: the masses {m:?} are off the simplex, or not the edge's {at_edge:?}"
        );
    }
    let mut differ = 0;
    for k in 0..2 {
        for side in [1.0f32, -1.0] {
            for half in [0.3f32, -0.3] {
                let mut w = window;
                w.half[k] = half;
                let mut f = [
                    0.2,
                    0.7,
                    1.0,
                    code(Status::Left, render::chart_position::Quotient::Plane),
                ];
                f[k] = side * EDGE;
                let mut got = compact(f, k, false, &w);
                if fault == Fault::SignIgnored {
                    got = side;
                }
                f[k] = side * 1e6;
                if got != compact(f, k, false, &w) {
                    differ += 1;
                }
            }
        }
    }
    assert_eq!(
        differ, 0,
        "View-frame left axes compacted off the limit of tanh((u − c)/h)"
    );
}

#[test]
fn left_points_take_the_edge() {
    check_left_points(Fault::None);
}

negative_control!(
    left_points_take_the_edge,
    "masses formed from the raw field, and a View-frame left axis ignoring the half-width's sign, must each fail",
    expected = "every left-point control failed",
    every_fault_fails(
        "every left-point control failed",
        &[
            (Fault::RawMasses, "are off the simplex"),
            (Fault::SignIgnored, "compacted off the limit"),
        ],
        check_left_points
    )
);
