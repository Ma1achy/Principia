//! The decode dispatch's host-side arithmetic (`engine::decode_dispatch`; TASK-M2-06), with no device:
//! - `decode_dispatch_check_samples`: a dispatch covers `n` samples at 64 per workgroup within the device's workgroup
//!   count and storage-binding size, each limit met exactly and refused one past it, and `n` within u32.
//! - `decode_dispatch_uniform_words`: the uniform's words are the chart's six rows, in order, as f32 bits, then the
//!   flags word and its padding, then the energy row (`η_E`'s switch and `E*`'s bits).
//! - `decode_dispatch_held_row`: the engine's held uniform carries `L*` as the kernel's f32 bits, and the kernel's entry
//!   run on it lands `L_z` on `L*` where the energy-only row leaves the rest start at `L_z = 0`, agreeing with the CPU's
//!   f64 held decode.

use engine::contract::sim_config::Window;
use engine::decode_dispatch::{check_samples, decode_held_with, held_uniforms, uniform_words};
use engine::first_slice::Quad;
use kernel::chart::{InvariantLE, Latent, MassSimplex};
use kernel::decode::Ic;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{
    descriptor_words, entry, ic_words, read_ic, DecodeUniforms, MassSimplexDefaults, UniformChart,
};
use validation::negative_control;

/// Limits with `groups` workgroups per dimension and `bytes` per storage binding, the rest wgpu's defaults.
fn limits(groups: u32, bytes: u64) -> wgpu::Limits {
    wgpu::Limits {
        max_compute_workgroups_per_dimension: groups,
        max_storage_buffer_binding_size: bytes,
        ..wgpu::Limits::default()
    }
}

type Check = fn(usize, &wgpu::Limits) -> Result<u32, engine::compute::ComputeError>;

fn check_counts(check: Check) {
    let ok = |n: usize, l: &wgpu::Limits| check(n, l).map_err(|e| e.0);
    let wide = limits(u32::MAX, u64::MAX);
    assert_eq!(ok(0, &wide), Ok(0), "no samples");
    // Two workgroups: 128 samples fit, 129 need a third.
    let two = limits(2, u64::MAX);
    assert_eq!(ok(128, &two), Ok(128), "128 samples in two workgroups");
    let past = ok(129, &two).expect_err("129 samples in two workgroups");
    assert!(past.contains("3 workgroups"), "{past}");
    // A descriptor buffer of exactly 64 samples' bytes: 64 fit, 65 do not.
    let bytes = (64 * descriptor_words() * 4) as u64;
    let store = limits(u32::MAX, bytes);
    assert_eq!(ok(64, &store), Ok(64), "64 samples in a {bytes} B binding");
    let past = ok(65, &store).expect_err("65 samples in a 64-sample binding");
    assert!(
        past.contains(&format!("over the device's {bytes} B")),
        "{past}"
    );
    // The sample count is a u32: u32::MAX is one, one more is not.
    let max = u32::MAX as usize;
    assert_eq!(ok(max, &wide), Ok(u32::MAX), "u32::MAX samples");
    let past = ok(max + 1, &wide).expect_err("u32::MAX + 1 samples");
    assert!(past.contains("over u32"), "{past}");
}

#[test]
fn decode_dispatch_check_samples() {
    check_counts(check_samples);
}

negative_control!(
    decode_dispatch_check_samples,
    "a check that counts workgroups by truncating division must fail",
    expected = "129 samples in two workgroups",
    check_counts(|n, l| {
        if n / 64 > l.max_compute_workgroups_per_dimension as usize {
            return Err(engine::compute::ComputeError("over".into()));
        }
        check_samples(n.min(64), l).map(|_| n as u32)
    })
);

fn check_words(words: fn(&DecodeUniforms) -> Vec<u32>) {
    let chart = Latent {
        z0: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
        q1: [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0],
        q2: [17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0, 24.0],
    };
    let mut u = DecodeUniforms {
        chart: chart.uniform(),
        ..DecodeUniforms::default()
    };
    u.flags.x = 1;
    u.energy = kernel::stage::decode::energy(Some(2.5));
    let got = words(&u);
    let mut want: Vec<u32> = chart
        .z0
        .iter()
        .chain(&chart.q1)
        .chain(&chart.q2)
        .map(|x| x.to_bits())
        .collect();
    want.extend([1, 0, 0, 0]);
    want.extend([1, 2.5f32.to_bits(), 0, 0]);
    assert_eq!(got, want, "the uniform's words");
    assert_eq!(
        got.len() * 4,
        size_of::<DecodeUniforms>(),
        "the uniform's size"
    );
}

#[test]
fn decode_dispatch_uniform_words() {
    check_words(uniform_words);
}

negative_control!(
    decode_dispatch_uniform_words,
    "words with the flags before the chart must fail",
    expected = "the uniform's words",
    check_words(|u| {
        let mut w = uniform_words(u);
        w.rotate_right(4);
        w
    })
);

/// `L_z = Σ (x·p_y − y·p_x)` of `ic`, at f64.
fn lz(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum()
}

/// The kernel's decode of the mass simplex at `uv` under the uniform `u`, run off the device as the compute entry runs it,
/// widened to f64.
fn kernel_decode(u: &DecodeUniforms, uv: &[[f32; 2]]) -> Vec<Ic<f64>> {
    let flat: Vec<f32> = uv.iter().flatten().copied().collect();
    let mut ic = vec![0u32; uv.len() * ic_words()];
    let mut tags = vec![0u32; uv.len()];
    let mut descriptors = vec![0u32; uv.len() * descriptor_words()];
    for i in 0..uv.len() {
        entry::<MassSimplexDefaults>(i as u32, u, &flat, &mut ic, &mut tags, &mut descriptors);
    }
    assert!(tags.iter().all(|t| *t == 0), "a sample decoded degenerate");
    (0..uv.len())
        .map(|i| {
            let n = read_ic(&ic, i);
            Ic {
                m: n.m.map(f64::from),
                r: n.r.map(|v| v.map(f64::from)),
                p: n.p.map(|v| v.map(f64::from)),
            }
        })
        .collect()
}

/// `L*` exact at f32, held on the mass simplex at the Burrau shape: the engine's uniform row, the kernel's f32 decode
/// under it and the CPU's f64 held decode of the same f32 point. Criteria, written before the run: the row's words are
/// `(2, 0, bits(L*), 0)`; the kernel's `L_z` is within `1e-6` of `L*` and the CPU's within `1e-14`; the two decodes
/// agree in every momentum within `1e-6`; with the hold's bit off the kernel's rest start has `|L_z| < 1e-30`.
fn check_held_row(row: fn(&MassSimplex<f32>, f32) -> DecodeUniforms) {
    let held = 0.25f32;
    let chart = MassSimplex {
        nu0: 0.5f32,
        eps_m: 1e-4f32,
    };
    let u = row(&chart, held);
    assert_eq!(
        u.energy.to_array(),
        [2, 0, held.to_bits(), 0],
        "the held row's words"
    );
    let quad = Quad {
        chart,
        window: Window::SQUARE,
        size: [6, 6],
    };
    let uv: Vec<[f32; 2]> = (0..quad.len())
        .map(|i| quad.uv(i).map(|x| x as f32))
        .collect();
    let key = quad.sim_key();
    let off = held_uniforms(&chart, 0, None, None);
    assert!(
        kernel_decode(&off, &uv)
            .iter()
            .all(|ic| lz(ic).abs() < 1e-30),
        "the rest start has angular momentum with no hold"
    );
    let gpu = kernel_decode(&u, &uv);
    for (i, g) in gpu.iter().enumerate() {
        let cpu = decode_held_with::<_, Defaults>(
            &chart,
            uv[i].map(f64::from),
            &key,
            None,
            Some(f64::from(held)),
        )
        .expect("a held decode")
        .ic;
        assert!(
            (lz(&cpu) - f64::from(held)).abs() < 1e-14,
            "the CPU's L_z is off L* at sample {i}"
        );
        assert!(
            (lz(g) - f64::from(held)).abs() < 1e-6,
            "the kernel's L_z is off L* at sample {i}: {}",
            lz(g)
        );
        for b in 0..3 {
            for k in 0..2 {
                assert!(
                    (g.p[b][k] - cpu.p[b][k]).abs() < 1e-6,
                    "the kernel's and the CPU's momenta differ at sample {i}"
                );
            }
        }
    }
}

#[test]
fn decode_dispatch_held_row() {
    check_held_row(|c, l| held_uniforms(c, 0, None, Some(l)));
}

negative_control!(
    decode_dispatch_held_row,
    "the energy-only row, which carries no L_z target, leaves the rest start at L_z = 0",
    expected = "the held row's words",
    check_held_row(|c, _| held_uniforms(c, 0, None, None))
);

/// The chart with `L_z` as an axis refuses a hold on the CPU, where the kernel's entry would read the row and ignore it.
fn check_axis_chart_refuses(lz_star: Option<f64>) {
    let chart = InvariantLE(kernel::chart::invariant::Invariant {
        z_cfg: [0.0f32; 2],
        z_mass: [0.0f32; 2],
        k_max: 0.2f32,
        gamma_k: 1.0f32,
    });
    let quad = Quad {
        chart,
        window: Window::SQUARE,
        size: [1, 1],
    };
    let got = decode_held_with::<_, Defaults>(&chart, [0.5, 0.5], &quad.sim_key(), None, lz_star);
    assert!(
        got.is_err(),
        "the (L_z, E) chart decoded under a held L_z instead of refusing it"
    );
}

#[test]
fn decode_held_refuses_an_axis_chart() {
    check_axis_chart_refuses(Some(0.25));
}

negative_control!(
    decode_held_refuses_an_axis_chart,
    "with no hold the (L_z, E) chart decodes, so the refusal check finds nothing to refuse",
    expected = "instead of refusing it",
    check_axis_chart_refuses(None)
);
