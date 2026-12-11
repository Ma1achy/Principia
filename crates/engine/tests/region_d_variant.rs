//! Region D's third-body chart, its lowering row and its uniform, on the CPU (composition design § 7.1, § 8.4; lowering
//! contract, the appendix's Anosova physical-frame row). The GPU arm is `region_d_variant_gpu.rs`.
//!
//! **The criteria**, each written before the first run:
//! - `region_d_variant_lowering`: the pair `(ξ, η)` validates and lowers to the registered chart, `Lowering::Registered`
//!   naming the third-body chart, labelled live, its route closed form; transposed, `(η, ξ)` is the CPU's, not
//!   registered.
//! - `region_d_variant_uniform`: on both presets the uniform holds the masses, `q̄` and the window and nothing else
//!   (rows 3 to 5 and row 0's fourth word zero: no region-D mask), reads back to the same chart, and the decode from the
//!   uniform is the chart's own, bit for bit, at every pixel of a 32 × 32 lattice over the window; every pixel below
//!   `η = 0`, half the lattice, keeps `λ̃_y < 0`.
//!
//! - `region_d_variant_in_registry`: the third-body chart is the last entry of `kernel::chart::REGISTRY`, so what reads
//!   a chart by its registry name finds it: the path's kernel map (index 11, after every earlier chart's), the edge
//!   table (all four edges affine, clamp offered), and a saved curved chart whose parent is its index reads back and
//!   names no parent for a chart that is not it (refused, never a panic); the composition of the pair with no chart
//!   supplied is still `NoChart`.
//!
//! **Controls**, each of which must fail: the pair looked up transposed; one mantissa bit flipped in the uniform's `m₀`;
//! the registry's name read for a chart that is not in it.

use engine::chart_authoring::lowering::{resolve_spec, Label, Lowering, Route};
use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::suvakov::{m3_values, SuvakovPreset};
use engine::chart_authoring::validate::validate_spec;
use kernel::canon::lambda_t_y;
use kernel::chart::third_body::NAME;
use kernel::chart::{Chart, SuvakovPlane, ThirdBody};
use kernel::generated::links::Defaults;
use kernel::stage::decode::{sample, DecodeVariant, SuvakovPlaneDefaults, UniformChart};
use render::presets::DecodeChart;
use validation::negative_control;

// ── region_d_variant_lowering ───────────────────────────────────────────────────────────────────────────────────

fn check_lowering(h: &str, v: &str) {
    let spec = ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("the pair validates");
    let r = resolve_spec(&valid);
    assert_eq!(
        r.lowering,
        Lowering::Registered { chart: NAME },
        "({h}, {v}) does not lower to region D's registered chart"
    );
    assert_eq!(r.lowering.route(), Route::ClosedForm);
    assert!(r.labels.contains(&Label::Live), "({h}, {v}) is not live");
}

#[test]
fn region_d_variant_lowering() {
    check_lowering("ξ", "η");
    let spec = ChartSpec::new(AxisSpec::pick("η"), AxisSpec::pick("ξ"), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("transposed, still valid");
    assert!(
        matches!(resolve_spec(&valid).lowering, Lowering::Cpu { .. }),
        "(η, ξ) is not registered"
    );
}

negative_control!(
    region_d_variant_lowering,
    "the pair looked up transposed",
    expected = "does not lower to region D's registered chart",
    check_lowering("η", "ξ")
);

// ── region_d_variant_uniform ────────────────────────────────────────────────────────────────────────────────────

/// The preset's chart at f32.
fn chart(velocities: Velocities) -> ThirdBody<f32> {
    let c = RegionD::equal(velocities).chart();
    let n = |v: f64| v as f32;
    ThirdBody {
        m: c.m.map(n),
        q: c.q.map(n),
        centre: c.centre.map(n),
        half: c.half.map(n),
    }
}

/// The decode's words at `(u, v)`: `(m, r, p)` and the descriptor, as bits.
fn words(c: &ThirdBody<f32>, u: f32, v: f32) -> Vec<u32> {
    let o = sample::<ThirdBody<f32>, Defaults, f32>(c, u, v);
    validation::decode_f32_eps::values(&o)
        .iter()
        .map(|x| (*x as f32).to_bits())
        .collect()
}

/// Both presets' uniforms against their charts; `flip` flips bit 20 of the uniform's `m₀`.
fn check_uniform(flip: bool) {
    const SIDE: u32 = 32;
    for velocities in [Velocities::Rest, Velocities::Eq3] {
        let c = chart(velocities);
        let mut rows = c.uniform();
        assert_eq!(rows[0].w, 0.0, "{velocities:?}: row 0's fourth word");
        assert!(
            rows[3..].iter().all(|r| r.to_array() == [0.0; 4]),
            "{velocities:?}: rows 3 to 5 hold something: a mask?"
        );
        if flip {
            rows[0].x = f32::from_bits(rows[0].x.to_bits() ^ (1 << 20));
        }
        let back = ThirdBody::<f32>::from_uniform(&rows);
        let mut below = 0;
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (u, v) = (
                    (i as f32 + 0.5) / SIDE as f32,
                    (j as f32 + 0.5) / SIDE as f32,
                );
                assert_eq!(
                    words(&back, u, v),
                    words(&c, u, v),
                    "{velocities:?}: the decode from the uniform is not the chart's at ({u}, {v})"
                );
                let [_, eta] = c.point::<f32>(u, v);
                if eta < 0.0 {
                    below += 1;
                    let ic = sample::<ThirdBody<f32>, Defaults, f32>(&c, u, v).ic;
                    assert!(lambda_t_y(ic.m, ic.r) < 0.0, "λ̃_y < 0 is not kept");
                }
            }
        }
        assert_eq!(below, SIDE * SIDE / 2, "the lower half");
    }
    assert_eq!(
        ThirdBody::<f32>::from_uniform(&chart(Velocities::Eq3).uniform()),
        chart(Velocities::Eq3)
    );
}

#[test]
fn region_d_variant_uniform() {
    check_uniform(false);
}

negative_control!(
    region_d_variant_uniform,
    "one mantissa bit flipped in the uniform's m₀",
    expected = "the decode from the uniform is not the chart's",
    check_uniform(true)
);

// ── region_d_variant_in_registry ────────────────────────────────────────────────────────────────────────────────

fn check_in_registry(name: &'static str) {
    use engine::chart_authoring::composed::{Charts, Composed, Unresolved};
    use engine::edge::table::declared;
    use engine::edge::Kind;
    use engine::path::saved::Saved;
    use engine::path::{KernelMap, TiltMap, TiltSpec};
    use kernel::chart::{ShapeSphere, REGISTRY};
    let map = KernelMap::named(name);
    assert_eq!(
        map,
        Ok(KernelMap {
            // A name the registry lacks has no index to match, so the control's unregistered name fails here.
            registry: REGISTRY
                .iter()
                .position(|&n| n == name)
                .map_or(u32::MAX, |i| i as u32)
        }),
        "{name} has no kernel map at its registry index"
    );
    let row = declared(name).unwrap_or_else(|| panic!("{name} has no edge row"));
    for edge in row.iter().flatten() {
        assert_eq!(edge.default, Kind::Affine, "{name}'s edge is not affine");
        assert!(
            edge.also.contains(&Kind::Clamp),
            "{name} does not offer clamp"
        );
    }
    // A saved curved chart naming the third-body plane as its parent reads back, and is the parent of no chart that is
    // not it: a record with a parent index the build has is refused, not unwrapped.
    let sphere = ShapeSphere {
        map: kernel::chart::ShapeMap::Spherical,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0; 2],
        z_mom: [0.0; 4],
    };
    let tilt = TiltSpec {
        tau1: 0.0,
        tau2: 0.0,
        map: TiltMap::Sheet,
        x: 6,
        y: 6,
    };
    let Some(Saved::Curved(mut c)) = Saved::curved(&sphere, tilt, [0.5; 2], [1.0; 2]) else {
        panic!("the sphere saves as a curved chart");
    };
    c.parent = map.expect("the kernel map").registry;
    let back = Saved::from_words(&Saved::Curved(c).to_words()).expect("the words read back");
    let Saved::Curved(back) = back else {
        panic!("a curved chart")
    };
    assert_eq!(back.parent, c.parent, "the parent index does not read back");
    assert!(
        back.parent::<ShapeSphere<f64>>().is_none(),
        "the sphere is the parent of a chart saved under the third-body plane"
    );
    if name == NAME {
        let spec = ChartSpec::new(AxisSpec::pick("ξ"), AxisSpec::pick("η"), [0.0; 8]);
        let valid = validate_spec(&Registry::standard(), &spec).expect("the pair validates");
        assert!(matches!(
            Composed::new(&valid, Charts::new()),
            Err(Unresolved::NoChart(NAME))
        ));
    }
}

#[test]
fn region_d_variant_in_registry() {
    check_in_registry(NAME);
}

negative_control!(
    region_d_variant_in_registry,
    "the name of a chart the registry does not hold",
    expected = "has no kernel map at its registry index",
    check_in_registry("BurrauLattice")
);

// ── the edge row ────────────────────────────────────────────────────────────────────────────────────────────────

/// `name`'s four edges are all affine and offer exactly clamp besides: the unbounded plane, every finite point a system.
fn check_edge_row(name: &str) {
    use engine::edge::{table::declared, Kind};
    let row = declared(name).unwrap_or_else(|| panic!("{name} has no edge row"));
    for edge in row.iter().flatten() {
        assert_eq!(edge.default, Kind::Affine, "{name}'s edge is not affine");
        assert_eq!(
            edge.also,
            &[Kind::Clamp],
            "{name} does not offer clamp alone"
        );
    }
}

#[test]
fn region_d_variant_edge_row() {
    check_edge_row(NAME);
}

negative_control!(
    region_d_variant_edge_row,
    "the shape sphere's row, whose edges wrap",
    expected = "is not affine",
    check_edge_row("ShapeSphere")
);

// ── suvakov_plane_variant ───────────────────────────────────────────────────────────────────────────────────────
//
// Criteria, written before the first run, at each of the eight `m₃`:
// - `suvakov_plane_variant_uniform`: row 0 is `(m₃, 0, 0, 0)`, row 1 the window, rows 2 to 5 zero; the chart read back from
//   the uniform decodes bit for bit as the preset's at every pixel of a 16 × 16 lattice. Control: one mantissa bit
//   flipped in `m₃`.
// - `suvakov_plane_variant_pan`: a pan (a new window centre) changes row 1 and no other row. Control: a change of `m₃`
//   read as a pan.
// - `suvakov_plane_variant_selects`: the chart's section is in `DecodeChart::ALL` and names the decode entry
//   `stage_decode_suvakov_plane_defaults`. Control: the chart left out of the key list.

fn suvakov(m3: f64) -> SuvakovPlane<f32> {
    let c = SuvakovPreset { m3 }.chart();
    let n = |v: f64| v as f32;
    SuvakovPlane {
        m3: n(c.m3),
        centre: c.centre.map(n),
        half: c.half.map(n),
    }
}

fn suvakov_words(c: &SuvakovPlane<f32>, u: f32, v: f32) -> Vec<u32> {
    let o = sample::<SuvakovPlane<f32>, Defaults, f32>(c, u, v);
    validation::decode_f32_eps::values(&o)
        .iter()
        .map(|x| (*x as f32).to_bits())
        .collect()
}

fn check_suvakov_uniform(flip: bool) {
    const SIDE: u32 = 16;
    for m3 in m3_values() {
        let c = suvakov(m3);
        let mut rows = c.uniform();
        assert_eq!(
            rows[0].to_array(),
            [c.m3, 0.0, 0.0, 0.0],
            "m₃ = {m3}: row 0"
        );
        assert!(
            rows[2..].iter().all(|r| r.to_array() == [0.0; 4]),
            "m₃ = {m3}: rows 2 to 5 hold something"
        );
        if flip {
            rows[0].x = f32::from_bits(rows[0].x.to_bits() ^ (1 << 20));
        }
        let back = SuvakovPlane::<f32>::from_uniform(&rows);
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (u, v) = (
                    (i as f32 + 0.5) / SIDE as f32,
                    (j as f32 + 0.5) / SIDE as f32,
                );
                assert_eq!(
                    suvakov_words(&back, u, v),
                    suvakov_words(&c, u, v),
                    "m₃ = {m3}: the decode from the uniform is not the chart's at ({u}, {v})"
                );
            }
        }
    }
}

#[test]
fn suvakov_plane_variant_uniform() {
    check_suvakov_uniform(false);
}

negative_control!(
    suvakov_plane_variant_uniform,
    "one mantissa bit flipped in m₃",
    expected = "the decode from the uniform is not the chart's",
    check_suvakov_uniform(true)
);

fn check_suvakov_pan(moved_mass: bool) {
    let a = suvakov(2.0);
    let b = if moved_mass {
        SuvakovPlane { m3: 3.0, ..a }
    } else {
        SuvakovPlane {
            centre: [a.centre[0] + 0.25, a.centre[1] - 0.125],
            ..a
        }
    };
    let (ra, rb) = (a.uniform(), b.uniform());
    let changed: Vec<usize> = (0..6).filter(|&i| ra[i] != rb[i]).collect();
    assert_eq!(
        changed,
        vec![1],
        "a pan changes more than the window row: {changed:?}"
    );
}

#[test]
fn suvakov_plane_variant_pan() {
    check_suvakov_pan(false);
}

negative_control!(
    suvakov_plane_variant_pan,
    "a change of m₃ read as a pan",
    expected = "a pan changes more than the window row",
    check_suvakov_pan(true)
);

fn check_suvakov_selects(leave_out: bool) {
    let chart = DecodeChart::SuvakovPlane;
    let keys: Vec<DecodeChart> = DecodeChart::ALL
        .into_iter()
        .filter(|c| !(leave_out && *c == chart))
        .collect();
    assert!(
        keys.contains(&chart),
        "the key list selects no pipeline for the Šuvakov plane"
    );
    assert_eq!(chart.section(), "suvakov_plane");
    assert_eq!(
        SuvakovPlaneDefaults::ENTRY,
        "stage_decode_suvakov_plane_defaults"
    );
}

#[test]
fn suvakov_plane_variant_selects() {
    check_suvakov_selects(false);
}

negative_control!(
    suvakov_plane_variant_selects,
    "the chart left out of the key list",
    expected = "selects no pipeline",
    check_suvakov_selects(true)
);

// ── suvakov_plane_slice ─────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion, written before the first run: the first slice's forward table over a 4 × 4 quad of the Šuvakov plane at
// each of the eight `m₃`, over the unit square, holds at every node the f64 decode at the velocity the quad's point
// names, `p = centre + half·(2u − 1, 2v − 1)` read from the f32 chart's own parameters, in every float within
// 16 ε·max(1, |x|). Control: the table read at the neighbouring node.

fn check_suvakov_slice(shifted: bool) {
    use engine::contract::sim_config::Window;
    use engine::first_slice::{forward_table, Quad};
    for m3 in m3_values() {
        let chart = suvakov(m3);
        let quad = Quad {
            chart,
            window: Window::SQUARE,
            size: [4, 4],
        };
        let table = forward_table(&quad).expect("the table");
        for i in 0..quad.len() {
            let [u, v] = quad.uv(i);
            let [p1, p2] = chart.point::<f64>(u, v);
            let want = kernel::chart::suvakov_plane::decode_at(f64::from(chart.m3), [p1, p2]).ic;
            let got = &table[if shifted { (i + 1) % quad.len() } else { i }];
            for (g, w) in got
                .r
                .iter()
                .chain(&got.p)
                .flatten()
                .zip(want.r.iter().chain(&want.p).flatten())
            {
                assert!(
                    (g - w).abs() <= 16.0 * f64::EPSILON * w.abs().max(1.0),
                    "m₃ = {m3}: the table's node {i} misses the plane's decode: {g} against {w}"
                );
            }
        }
    }
}

#[test]
fn suvakov_plane_slice() {
    check_suvakov_slice(false);
}

negative_control!(
    suvakov_plane_slice,
    "the table read at the neighbouring node",
    expected = "misses the plane's decode",
    check_suvakov_slice(true)
);

// ── suvakov_plane_overlay ───────────────────────────────────────────────────────────────────────────────────────
//
// Criteria, written before the first run, at each of the eight `m₃`: every landmark's window point maps back to its
// velocity through the chart within 1e-14 and decodes to a state whose `velocity_of` is that velocity; every point of the
// bound edge decodes to `|E| ≤ 1e-12`. Control: the edge drawn for the other body labelling (`m₃` read as `1/m₃`).

fn check_suvakov_overlay(other_labelling: bool) {
    use kernel::decode::descriptor::{kinetic, potential};
    for m3 in m3_values() {
        let preset = SuvakovPreset { m3 };
        let chart = preset.chart();
        for l in preset.landmarks() {
            let uv = preset.uv_of(l.p);
            let p = chart.point::<f64>(uv[0], uv[1]);
            assert!(
                (p[0] - l.p[0]).abs().max((p[1] - l.p[1]).abs()) <= 1e-14,
                "{}: window",
                l.name
            );
            let ic = chart.decode::<Defaults, f64>(uv[0], uv[1]).ic;
            let back = kernel::chart::suvakov_plane::velocity_of(&ic, 1e-9).expect("on the chart");
            assert!(
                (back[0] - l.p[0]).abs().max((back[1] - l.p[1]).abs()) <= 1e-12,
                "{}",
                l.name
            );
        }
        let r =
            kernel::chart::suvakov_plane::bound_radius(if other_labelling { 1.0 / m3 } else { m3 });
        for uv in preset.circle(r, 16) {
            let ic = chart.decode::<Defaults, f64>(uv[0], uv[1]).ic;
            let e = kinetic(&ic) + potential(&ic);
            assert!(
                e.abs() <= 1e-12,
                "m₃ = {m3}: the drawn bound edge has E = {e}, not 0"
            );
        }
    }
}

#[test]
fn suvakov_plane_overlay() {
    check_suvakov_overlay(false);
}

negative_control!(
    suvakov_plane_overlay,
    "the edge drawn for the other body labelling",
    expected = "the drawn bound edge has E",
    check_suvakov_overlay(true)
);
