//! The edge walk on the GPU (`kernel::chart::band`, `kernel::stage::decode`): the decode stage's f32 build over the
//! Burrau charts, each pixel's refusal read against the chart's f64 twin and the f32 band at the warp's floor. The CPU
//! arm is `crates/kernel/tests/f32_band_label.rs`; this one is run where the shader decodes these charts, in the GPU
//! job.
//!
//! **The walk.** The `(ν, K)`, `(θ, K)` and `(θ, L_z)` charts at their default parameters but the held value: `K_max`
//! on the first two and `K` on the third (the chart's own held `K`), each at 0, 1e-20, 1.5e-19, 1, 1e19 and the
//! neighbours one float up and down; `u` on the CPU walk's grid with the floats next to its ends; `v` the floor row and
//! the first 32 floats above it, the floats next to 1, and a 65-point grid. The GPU decodes each pixel; a refusal is a
//! `DEGENERATE` tag or a non-finite `(m, r, p)`. The held `L_z` of the CPU arm's `HeldLz` has no stage entry, so the
//! `(ν, K)` chart is walked in its `K_max` instead; the plan is unclear here, and this is the held quantity the stage
//! can take.
//!
//! **The criteria, fixed before the first run.**
//! 1. every pixel the GPU refuses and its f64 twin accepts is in the band: the f32 chart on the CPU labels it
//!    rounding (`Band::Rounding`), never `System` (the CPU accepts what the GPU refuses: unexplained) and never
//!    edge;
//! 2. no pixel the GPU accepts fails its f64 twin's check (`validate`): no accepted non-system;
//! 3. the walk is not vacuous: at least one pixel is refused by the GPU, so the controls can fire.
//!
//! **Controls**: a band refusal drawn as the edge (every rounding label read as edge); an accepted non-system (every
//! GPU refusal read as accepted).

use std::path::Path;

use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::DecodeStage;
use kernel::chart::band::{band, Band};
use kernel::chart::{Burrau, BurrauThetaK, BurrauThetaLz, Chart, ValidationResult};
use kernel::stage::decode::{
    BurrauDefaults, BurrauThetaKDefaults, BurrauThetaLzDefaults, DecodeMode, DecodeVariant,
};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::roundtrip::charts;

fn wgsl() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join("target/spirv/kernel.wgsl"))
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Plain,
    #[cfg(feature = "controls")]
    EdgeDrawn,
    #[cfg(feature = "controls")]
    AcceptAll,
}

fn around(xs: &[f32]) -> Vec<f32> {
    let mut out = Vec::new();
    for &x in xs {
        let b = x.to_bits();
        out.extend([
            f32::from_bits(b),
            f32::from_bits(b + 1),
            f32::from_bits(b.saturating_sub(1)),
        ]);
    }
    out.sort_by(f32::total_cmp);
    out.dedup();
    out
}

fn pixels() -> Vec<[f32; 2]> {
    let mut us: Vec<f32> = (0..=32).map(|k| k as f32 / 32.0).collect();
    us.extend([f32::from_bits(1), f32::from_bits(0x3f7f_ffff)]);
    let mut vs: Vec<f32> = (0..32u32).map(f32::from_bits).collect();
    vs.extend((0..4u32).map(|k| f32::from_bits(0x3f80_0000 - k)));
    vs.extend((0..=64).map(|k| k as f32 / 64.0));
    us.iter()
        .flat_map(|&u| vs.iter().map(move |&v| [u, v]))
        .collect()
}

#[derive(Default, Debug)]
struct Tally {
    pixels: u64,
    refused: u64,
    rounding: u64,
    edge: u64,
}

/// One chart's walk: the GPU's decode of every pixel against `narrow` (the f32 chart the GPU was given) and `wide` (its
/// f64 twin).
fn walk<V, N, W>(h: &GpuHarness, narrow: &N, wide: &W, _read: Read, t: &mut Tally)
where
    V: DecodeVariant<Chart = N>,
    N: Chart,
    W: Chart,
{
    let stage = DecodeStage::<V>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the decode stage's pipeline");
    let px = pixels();
    for chunk in px.chunks(1 << 15) {
        let out = stage
            .run(h.device(), h.queue(), narrow, DecodeMode::Full, chunk)
            .expect("the decode dispatch");
        for (&[u, v], o) in chunk.iter().zip(&out) {
            let finite =
                o.ic.m
                    .iter()
                    .chain(o.ic.r.iter().flatten())
                    .chain(o.ic.p.iter().flatten())
                    .all(|x| x.is_finite());
            #[allow(unused_mut)]
            let mut refused = o.degenerate.is_some() || !finite;
            #[cfg(feature = "controls")]
            if _read == Read::AcceptAll {
                refused = false;
            }
            let wide_ok = wide.validate(f64::from(u), f64::from(v)) == ValidationResult::Valid;
            t.pixels += 1;
            if !refused {
                assert!(
                    wide_ok,
                    "a GPU-accepted pixel is not a system at f64: {} at ({u:e}, {v:e})",
                    narrow.name()
                );
                continue;
            }
            t.refused += 1;
            #[allow(unused_mut)]
            let mut b = if wide_ok {
                band(narrow, wide, u, v)
            } else {
                Band::Edge(kernel::chart::Constraint::BurrauNu)
            };
            #[cfg(feature = "controls")]
            if _read == Read::EdgeDrawn {
                if let Band::Rounding(c) = b {
                    b = Band::Edge(c);
                }
            }
            match b {
                Band::Rounding(_) => t.rounding += 1,
                Band::Edge(_) => {
                    assert!(
                        !wide_ok,
                        "a GPU refusal whose f64 twin is a system is not labelled rounding: {} at ({u:e}, {v:e})",
                        narrow.name()
                    );
                    t.edge += 1;
                }
                Band::System | Band::Unexplained(_) => panic!(
                    "a GPU refusal the f32 band does not explain: {} at ({u:e}, {v:e}), {b:?}",
                    narrow.name()
                ),
            }
        }
    }
}

fn run(read: Read) {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let mut t = Tally::default();
    for held in around(&[0.0, 1e-20, 1.5e-19, 1.0, 1e19]) {
        let (a, a64) = (
            Burrau {
                k_max: held,
                ..charts::burrau::<f32>()
            },
            Burrau {
                k_max: f64::from(held),
                ..charts::burrau::<f64>()
            },
        );
        walk::<BurrauDefaults, _, _>(&h, &a, &a64, read, &mut t);
        let (b, b64) = (
            BurrauThetaK {
                k_max: held,
                ..charts::burrau_theta_k::<f32>()
            },
            BurrauThetaK {
                k_max: f64::from(held),
                ..charts::burrau_theta_k::<f64>()
            },
        );
        walk::<BurrauThetaKDefaults, _, _>(&h, &b, &b64, read, &mut t);
        let (c, c64) = (
            BurrauThetaLz {
                k: held,
                ..charts::burrau_theta_lz::<f32>()
            },
            BurrauThetaLz {
                k: f64::from(held),
                ..charts::burrau_theta_lz::<f64>()
            },
        );
        walk::<BurrauThetaLzDefaults, _, _>(&h, &c, &c64, read, &mut t);
    }
    println!("gpu_f32_band_edge_walk: {t:?}");
    assert!(t.refused > 0, "the walk found no GPU refusal: {t:?}");
}

#[test]
fn gpu_f32_band_edge_walk() {
    run(Read::Plain);
}

negative_control!(
    gpu_f32_band_edge_walk,
    "a band refusal drawn as the edge",
    expected = "is not labelled rounding",
    run(Read::EdgeDrawn)
);

negative_control!(
    gpu_f32_band_edge_walk_accepted,
    "an accepted non-system: every GPU refusal read as accepted",
    expected = "a GPU-accepted pixel is not a system at f64",
    run(Read::AcceptAll)
);
