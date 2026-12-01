//! Region D's baked entry and its lowering row, on the CPU (composition design § 7.1, § 8.4; lowering contract,
//! the appendix's Anosova physical-frame row). The GPU arm is `region_d_variant_gpu.rs`.
//!
//! **The criteria**, each written before the first run:
//! - `region_d_variant_lowering`: the pair `(ξ, η)` validates and lowers to its baked entry, `Lowering::Baked` naming
//!   the third-body chart and `ThirdBodyDefaults::ENTRY`, labelled live, its route closed form; the entry is among
//!   `variants::BAKED` and under the cap; transposed, `(η, ξ)` is the CPU's, not baked.
//! - `region_d_variant_uniform`: on both presets the uniform holds the masses, `q̄` and the window and nothing else
//!   (rows 3 to 5 and row 0's fourth word zero: no region-D mask), reads back to the same chart, and the decode from the
//!   uniform is the chart's own, bit for bit, at every pixel of a 32 × 32 lattice over the window; every pixel below
//!   `η = 0`, half the lattice, keeps `λ̃_y < 0`.
//!
//! - `region_d_variant_outside_registry`: the third-body chart is outside `kernel::chart::REGISTRY`, so what reads a
//!   chart by its registry name refuses it cleanly, never panics: the path's kernel map (`WrongMap`), the edge table (no
//!   row), and the composition of the pair with no chart supplied (`NoChart`).
//!
//! **Controls**, each of which must fail: the pair looked up transposed; one mantissa bit flipped in the uniform's `m₀`;
//! the refusals read for the shape sphere, a registry chart.

use engine::chart_authoring::lowering::{resolve_spec, Label, Lowering, Route};
use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::validate::validate_spec;
use engine::variants::{beyond_gallery, cap, BAKED};
use kernel::canon::lambda_t_y;
use kernel::chart::third_body::NAME;
use kernel::chart::ThirdBody;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{sample, DecodeVariant, ThirdBodyDefaults, UniformChart};
use validation::negative_control;

// ── region_d_variant_lowering ───────────────────────────────────────────────────────────────────────────────────

fn check_lowering(h: &str, v: &str) {
    let spec = ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("the pair validates");
    let r = resolve_spec(&valid);
    assert_eq!(
        r.lowering,
        Lowering::Baked {
            chart: NAME,
            entry: ThirdBodyDefaults::ENTRY
        },
        "({h}, {v}) does not lower to region D's baked entry"
    );
    assert_eq!(r.lowering.route(), Route::ClosedForm);
    assert!(r.labels.contains(&Label::Live), "({h}, {v}) is not live");
    assert!(BAKED.contains(&ThirdBodyDefaults::ENTRY));
    beyond_gallery(BAKED, cap()).expect("the baked entries are within the cap");
}

#[test]
fn region_d_variant_lowering() {
    check_lowering("ξ", "η");
    let spec = ChartSpec::new(AxisSpec::pick("η"), AxisSpec::pick("ξ"), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("transposed, still valid");
    assert!(
        matches!(resolve_spec(&valid).lowering, Lowering::Cpu { .. }),
        "(η, ξ) is not baked"
    );
}

negative_control!(
    region_d_variant_lowering,
    "the pair looked up transposed",
    expected = "does not lower to region D's baked entry",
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

// ── region_d_variant_outside_registry ───────────────────────────────────────────────────────────────────────────

fn check_outside(name: &'static str) {
    use engine::chart_authoring::composed::{Charts, Composed, Unresolved};
    use engine::path::{KernelMap, PathError};
    assert_eq!(
        KernelMap::named(name),
        Err(PathError::WrongMap),
        "{name} has a kernel map"
    );
    assert_eq!(
        engine::edge::table::declared(name),
        None,
        "{name} has an edge row"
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
fn region_d_variant_outside_registry() {
    check_outside(NAME);
}

negative_control!(
    region_d_variant_outside_registry,
    "the refusals read for the shape sphere, a registry chart",
    expected = "ShapeSphere has a kernel map",
    check_outside("ShapeSphere")
);
