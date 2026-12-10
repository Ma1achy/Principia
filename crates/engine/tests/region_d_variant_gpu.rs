//! Region D's decode entry on the GPU (composition design § 8.2, § 8.4; `kernel::stage::decode::ThirdBodyDefaults`), from
//! the WGSL `cargo xtask build-kernel` wrote. CI runs this file in the `gpu-kernel` job. The CPU half, the lowering row
//! and the uniform, is `region_d_variant.rs`.
//!
//! **The criteria**, each written before the first run:
//! - `region_d_variant_gpu`: on both presets (exact rest and eq. 3, equal masses), at every pixel of a 48 × 48 lattice
//!   over the whole window, the lower half included, the GPU decode against the CPU decode of the same source at f32
//!   (`kernel::stage::decode::sample`) on the same f32 chart: the tag word equal, and each of the 27 continuous values
//!   within the decode's f32 factor (`decode-f32-eps`'s threshold, 256 eps, by `validation::decode_f32_eps::error`). And
//!   the GPU's own state is the pixel's, unfolded: wherever `η ≠ 0`, `λ̃_y` has `η`'s sign; its plane point
//!   (`kernel::chart::third_body::plane_at`) is the pixel's `(ξ, η)` within `10⁻⁴`; and `in_region_d` of that point is
//!   `in_region_d` of the pixel, away from D's edges. The pixels inside D and the bitwise count are printed.
//!
//! - `free_fall_plane_gpu`: the free-fall plane the field decodes (`engine::field::chart::third_body`, `q̄ = 0`, its own
//!   window the identity, so a pixel's `(u, v)` is its `(ξ, η)`), at equal masses and at 3:4:5, on a 48 × 48 lattice
//!   over `[−1.5, 1.5]²`: the same comparison as above (tag equal, 27 values within the decode's f32 factor, the GPU's
//!   state at the pixel's plane point within `10⁻⁴`, `η`'s sign kept). The GPU's `δ` offset and `I = 1` rescale are the
//!   CPU's at f32. This half could not be run where it was written (no adapter): it compiles and is unrun.
//!
//! The plan is unclear here: it asks for the GPU decode bit for bit with the CPU's at f32, but the GPU's last bits are
//! not the CPU's; chose the decode's f32 factor, with the bitwise count printed as a measurement.
//!
//! **Controls**, each of which must fail: the GPU's states folded onto `η ≥ 0`, as a decode through canonicalise with
//! its mirror step would leave them, so every `η < 0` pixel lands on its `(ξ, −η)` partner; one mantissa bit of the
//! uniform's `η` half-width flipped (bit 20, an `η` scale `2⁻³` off); the CPU reference decoded `10⁻³` off the pixel
//! in `u`, which only the factor's comparison reads.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::path::{Path, PathBuf};

use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::DecodeStage;
use kernel::canon::{lambda_t_y, reflect};
use kernel::chart::third_body::plane_at;
use kernel::chart::ThirdBody;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{sample, DecodeMode, DecodeOut, ThirdBodyDefaults};
use validation::decode_f32_eps::{error, values, QUANTITIES};
use validation::gpu::GpuHarness;
use validation::import::in_region_d;
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The WGSL `cargo xtask build-kernel` wrote.
fn wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/kernel.wgsl"))
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
}

/// The decode's f32 factor, in f32 eps: `decode-f32-eps`'s threshold.
fn factor() -> f64 {
    validation::gate::config(&root(), "decode-f32-eps")
        .expect("decode-f32-eps's gate.json")
        .threshold
        .value
}

/// The lattice's side: even, so no pixel centre sits on `ξ = 0` or `η = 0`.
const SIDE: u32 = 48;

/// The preset's chart at f32, as the uniform holds it.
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

/// The lattice's pixel centres, `(u, v)`.
fn lattice() -> Vec<[f32; 2]> {
    lattice_over(0.0, 1.0)
}

/// The pixel centres of a `SIDE × SIDE` lattice over `[lo, hi]²`.
fn lattice_over(lo: f32, hi: f32) -> Vec<[f32; 2]> {
    let at = |k: u32| lo + (hi - lo) * (k as f32 + 0.5) / SIDE as f32;
    (0..SIDE)
        .flat_map(|j| (0..SIDE).map(move |i| [at(i), at(j)]))
        .collect()
}

/// How a run is broken, for the controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Break {
    None,
    /// The GPU's states folded onto `η ≥ 0`.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    Fold,
    /// One mantissa bit of the uniform's `η` half-width flipped.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    Bit,
    /// The CPU reference decoded `10⁻³` off the pixel in `u`.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    Offset,
    /// One mantissa bit of the GPU uniform's first mass flipped.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    Mass,
}

/// Whether the plane point `(ξ, η)` is within `10⁻³` of one of D's edges, where `in_region_d` may round either way.
fn near_edge(xi: f64, eta: f64) -> bool {
    let lens = (xi.abs() + 0.5).powi(2) + eta * eta - 1.0;
    xi.abs() < 1e-3 || eta.abs() < 1e-3 || lens.abs() < 1e-3
}

/// One preset's run against the CPU at f32, and the GPU state's own checks.
fn check(h: &GpuHarness, stage: &DecodeStage<ThirdBodyDefaults>, name: &str, how: Break) {
    let cpu_chart = chart(match name {
        "rest" => Velocities::Rest,
        _ => Velocities::Eq3,
    });
    check_chart(h, stage, name, how, &cpu_chart, &lattice(), true);
}

/// `cpu_chart` decoded at `uv` on the GPU against the CPU at f32. `in_d` asks the lattice to reach Region D and applies
/// its membership check.
fn check_chart(
    h: &GpuHarness,
    stage: &DecodeStage<ThirdBodyDefaults>,
    name: &str,
    how: Break,
    cpu_chart: &ThirdBody<f32>,
    uv: &[[f32; 2]],
    in_d: bool,
) {
    let cpu_chart = *cpu_chart;
    let mut gpu_chart = cpu_chart;
    if how == Break::Bit {
        gpu_chart.half[1] = f32::from_bits(gpu_chart.half[1].to_bits() ^ (1 << 20));
    }
    if how == Break::Mass {
        gpu_chart.m[0] = f32::from_bits(gpu_chart.m[0].to_bits() ^ (1 << 20));
    }
    let mut gpu: Vec<DecodeOut<f32>> = stage
        .run(h.device(), h.queue(), &gpu_chart, DecodeMode::Full, uv)
        .expect("the dispatch");
    if how == Break::Fold {
        for o in &mut gpu {
            o.ic = reflect(&o.ic, lambda_t_y(o.ic.m, o.ic.r) < 0.0);
        }
    }
    let f = factor();
    let mut worst = [(0.0f64, 0usize); 27];
    let (mut bitwise, mut inside, mut below) = (0usize, 0usize, 0usize);
    for (i, (&[u, v], g)) in uv.iter().zip(&gpu).enumerate() {
        let off = if how == Break::Offset { 1e-3 } else { 0.0 };
        let c = sample::<ThirdBody<f32>, Defaults, f32>(&cpu_chart, u + off, v);
        let [xi, eta] = cpu_chart.point::<f64>(f64::from(u), f64::from(v));
        assert_eq!(
            kernel::stage::decode::tag(g.degenerate),
            kernel::stage::decode::tag(c.degenerate),
            "{name}: pixel {i} ({xi}, {eta}): the GPU's tag is not the CPU's"
        );
        let (gv, cv) = (values(g), values(&c));
        if gv.iter().zip(&cv).all(|(a, b)| a.to_bits() == b.to_bits()) {
            bitwise += 1;
        }
        for k in 0..27 {
            let e = error(gv[k], cv[k]);
            if e > worst[k].0 || e.is_nan() {
                worst[k] = (e, i);
            }
        }
        if eta < 0.0 {
            below += 1;
        }
        if how == Break::Mass {
            // The mass break is read by the comparison against the CPU alone: the GPU's own state is consistent with its
            // own masses.
            continue;
        }
        let lty = f64::from(lambda_t_y(g.ic.m, g.ic.r));
        assert!(
            lty * eta > 0.0,
            "{name}: pixel {i} ({xi}, {eta}): the GPU's λ̃_y is {lty}, so the pixel lands on its (ξ, −η) partner"
        );
        let wide = kernel::decode::Ic {
            m: g.ic.m.map(f64::from),
            r: g.ic.r.map(|p| p.map(f64::from)),
            p: g.ic.p.map(|p| p.map(f64::from)),
        };
        let p = plane_at(&wide);
        assert!(
            (p[0] - xi).abs() <= 1e-4 && (p[1] - eta).abs() <= 1e-4,
            "{name}: pixel {i} ({xi}, {eta}): the GPU's state is at {p:?}, not the pixel's point"
        );
        if in_d && !near_edge(xi, eta) {
            assert_eq!(
                in_region_d(p[0], p[1]),
                in_region_d(xi, eta),
                "{name}: pixel {i} ({xi}, {eta}): in_region_d of the GPU's state is not the pixel's"
            );
        }
        inside += usize::from(in_region_d(xi, eta));
    }
    let (k, (e, at)) = worst
        .iter()
        .copied()
        .enumerate()
        .fold((0, (0.0, 0)), |a, b| if b.1 .0 > a.1 .0 { b } else { a });
    eprintln!(
        "region_d_variant_gpu: {name} on {}: {} pixels, {below} below η = 0, {inside} inside D; {bitwise} bit for bit \
         with the CPU at f32; worst {e:.2} eps ({} at pixel {at}), factor {f}",
        h.adapter_info().name,
        uv.len(),
        QUANTITIES[k]
    );
    for (k, (e, at)) in worst.iter().enumerate().filter(|(_, w)| w.0 > 0.0) {
        eprintln!(
            "region_d_variant_gpu: {name}: {} worst {e:.2} eps at pixel {at}",
            QUANTITIES[k]
        );
    }
    assert!(
        below > 0 && (inside > 0 || !in_d),
        "{name}: the lattice misses the lower half or D"
    );
    assert!(
        e <= f,
        "{name}: {} is {e:.2} eps from the CPU's at pixel {at}, outside the decode's f32 factor {f}",
        QUANTITIES[k]
    );
}

fn check_presets(how: Break) {
    let h = GpuHarness::new().expect("a GPU device");
    let stage = DecodeStage::<ThirdBodyDefaults>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the third-body entry compiles");
    for name in ["rest", "eq. 3"] {
        check(&h, &stage, name, how);
    }
}

#[test]
fn region_d_variant_gpu() {
    check_presets(Break::None);
}

negative_control!(
    region_d_variant_gpu,
    "the GPU's states folded onto η ≥ 0, as a decode through canonicalise's mirror step leaves them",
    expected = "lands on its (ξ, −η) partner",
    check_presets(Break::Fold)
);

negative_control!(
    region_d_variant_gpu_factor,
    "the CPU reference decoded 1e-3 off the pixel",
    expected = "outside the decode's f32 factor",
    check_presets(Break::Offset)
);

negative_control!(
    region_d_variant_gpu_bit,
    "one mantissa bit flipped in the uniform's η half-width",
    expected = "not the pixel's point",
    check_presets(Break::Bit)
);

/// The free-fall plane at `masses` on the GPU against the CPU at f32 over the 1.5 window.
fn check_free_fall(how: Break) {
    let h = GpuHarness::new().expect("a GPU device");
    let stage = DecodeStage::<ThirdBodyDefaults>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the third-body entry compiles");
    let uv = lattice_over(-1.5, 1.5);
    for (name, m) in [
        ("free fall, equal masses", [1.0, 1.0, 1.0]),
        ("free fall, 3:4:5", [3.0, 4.0, 5.0]),
    ] {
        let sum: f64 = m.iter().sum();
        let chart = engine::field::chart::third_body(m.map(|x| x / sum));
        check_chart(&h, &stage, name, how, &chart, &uv, false);
    }
}

#[test]
fn free_fall_plane_gpu() {
    check_free_fall(Break::None);
}

negative_control!(
    free_fall_plane_gpu,
    "the GPU's first mass with one mantissa bit flipped",
    expected = "outside the decode's f32 factor",
    check_free_fall(Break::Mass)
);
