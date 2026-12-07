//! Tier N on the session's adapter (parity contract § "Tier N", § 4): the kernel's decode and step entries run through
//! native in-process `wgpu`, the spread per quantity class measured and printed as the rows of the tolerance file, and
//! the run on held-out inputs judged against the committed rows. Needs `cargo xtask build-kernel`; CI runs it in the
//! `gpu-kernel` job on lavapipe, and the Mac and the Windows runner on their own adapters.
//!
//! **Criteria.**
//! - `tier_n_gpu_measures_every_class`: every class on both arms has samples, none of them all left out, and a finite
//!   spread under 0.1, a mechanics bound that says the arms decoded and stepped the same states, not a tolerance: a class
//!   beyond it is a harness fault to find, never a bound to move. The rows are printed.
//! - `tier_n_gpu_within_rows`: on the held-out inputs no class on either arm is beyond its measured row. A class whose
//!   backend has no measured row is reported `NOT MEASURED` and checked against nothing.
//! - The control for the first: the GPU's decode of one set of inputs measured against the CPU's decode of another is
//!   far beyond that mechanics bound.
//!
//! **Domain** (pitfalls §10): fixed inputs, one decode or one step, and short chains in which every arm takes the same
//! decisions. Nothing here says anything about a label along a long trajectory.

use validation::gpu::GpuHarness;
use validation::harness::tier_n::{
    backend_id, check, decode_measures, decodes, measure, measure_seeds, Table, Verdict, ARMS,
    BACKENDS, CLASSES, DECODES, GATE_SEED, MEASURE_SEEDS,
};
use validation::harness::{cpu_decode_only, Decode, Parity};
use validation::negative_control;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const MECHANICS: f64 = 0.1;

fn measures(skew: u64) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let parity = Parity::new(&gpu, &root()).unwrap_or_else(|e| panic!("{e}"));
    let adapter = gpu.adapter_info().to_string();
    let backend = backend_id(gpu.adapter_info());
    println!("{adapter}\nbackend row: {backend}");
    let measured = if skew == 0 {
        measure_seeds(&parity, &MEASURE_SEEDS).unwrap_or_else(|e| panic!("{e}"))
    } else {
        let inputs = decodes(DECODES, MEASURE_SEEDS[0]);
        let other = decodes(DECODES, MEASURE_SEEDS[0] + skew);
        let got = parity
            .gpu_decode_only(Decode::Free, &inputs)
            .unwrap_or_else(|e| panic!("{e}"));
        decode_measures("f32", &got, &cpu_decode_only::<f32>(Decode::Free, &other))
    };
    for m in &measured {
        println!(
            "{backend} {} {}: {} samples, {} left out, median {:.3e}, p99 {:.3e}, spread {:.3e}",
            m.arm, m.class, m.samples, m.excluded, m.median, m.p99, m.max
        );
        assert!(
            m.samples > 0,
            "{} {}: every sample was left out",
            m.arm,
            m.class
        );
        assert!(
            m.max.is_finite() && m.max < MECHANICS,
            "{} {}: the spread {:e} is beyond the mechanics bound: the arms are not reading the same states",
            m.arm,
            m.class,
            m.max
        );
    }
    if skew == 0 {
        for arm in ARMS {
            for class in CLASSES {
                assert!(
                    measured.iter().any(|m| m.arm == arm && m.class == class),
                    "no measurement of {arm} {class}"
                );
            }
        }
        let table = Table::parse(
            &std::fs::read_to_string(root().join("fixtures/gates/tier_n_tolerances.toml"))
                .expect("the tolerance file"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        println!(
            "\n{}",
            table.with_measured(&backend, &adapter, &measured).render()
        );
        assert!(BACKENDS.contains(&backend.as_str()) || backend == "vulkan");
    }
}

#[test]
fn tier_n_gpu_measures_every_class() {
    measures(0);
}

negative_control!(
    tier_n_gpu_measures_every_class,
    "the GPU's decode of one set of inputs against the CPU's decode of another is beyond the mechanics bound",
    expected = "the arms are not reading the same states",
    measures(1)
);

#[test]
fn tier_n_gpu_within_rows() {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let parity = Parity::new(&gpu, &root()).unwrap_or_else(|e| panic!("{e}"));
    let adapter = gpu.adapter_info().to_string();
    let backend = backend_id(gpu.adapter_info());
    let table = Table::parse(
        &std::fs::read_to_string(root().join("fixtures/gates/tier_n_tolerances.toml"))
            .expect("the tolerance file"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let measured = measure(&parity, GATE_SEED).unwrap_or_else(|e| panic!("{e}"));
    let mut beyond = Vec::new();
    for arm in ARMS {
        for line in check(&table, &backend, &adapter, arm, &measured) {
            println!("{line}");
            if line.verdict == Verdict::Fail {
                beyond.push(line.to_string());
            }
        }
    }
    assert!(
        beyond.is_empty(),
        "beyond their rows:\n{}",
        beyond.join("\n")
    );
}

negative_control!(
    tier_n_gpu_within_rows,
    "a row tightened to a tenth of its tolerance (never done to the file) fails the held-out run",
    expected = "beyond their rows",
    {
        let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let parity = Parity::new(&gpu, &root()).unwrap_or_else(|e| panic!("{e}"));
        let adapter = gpu.adapter_info().to_string();
        let backend = backend_id(gpu.adapter_info());
        let measured = measure(&parity, GATE_SEED).unwrap_or_else(|e| panic!("{e}"));
        // A table whose every row for this backend is measured and tighter than the run's own error.
        let tight = Table::default().with_measured(&backend, &adapter, &measured);
        let mut tight = tight;
        for r in tight
            .rows
            .iter_mut()
            .filter(|r| r.backend == backend && r.measured)
        {
            r.spread = 0.0;
            r.tolerance /= 1e3;
        }
        let mut beyond = 0;
        for arm in ARMS {
            beyond += check(&tight, &backend, &adapter, arm, &measured)
                .iter()
                .filter(|l| l.verdict == Verdict::Fail)
                .count();
        }
        assert!(beyond == 0, "beyond their rows: {beyond} classes");
    }
);
