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
//! - `region_d_variant_in_registry`: the third-body chart is an entry of `kernel::chart::REGISTRY`, so what reads
//!   a chart by its registry name finds it: the path's kernel map (its index in the registry), the edge
//!   table (all four edges affine, clamp offered), and a saved curved chart whose parent is its index reads back and
//!   names no parent for a chart that is not it (refused, never a panic); the composition of the pair with no chart
//!   supplied is still `NoChart`.
//!
//! **Controls**, each of which must fail: the pair looked up transposed; one mantissa bit flipped in the uniform's `m₀`;
//! the registry's name read for a chart that is not in it.

use engine::chart_authoring::lowering::{resolve_spec, Label, Lowering, Route};
use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::validate::validate_spec;
use kernel::canon::lambda_t_y;
use kernel::chart::third_body::NAME;
use kernel::chart::ThirdBody;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{sample, UniformChart};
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
            registry: REGISTRY
                .iter()
                .position(|n| *n == NAME)
                .expect("the registry names the third-body chart") as u32
        }),
        "{name} has no kernel map at the third-body chart's registry index"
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
    expected = "has no kernel map at the third-body chart's registry index",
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
