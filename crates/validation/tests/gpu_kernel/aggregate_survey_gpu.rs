//! The prebake on a device, and the aggregate survey's report there (`validation::survey`).
//!
//! **Criterion**, written before the run: `prebake_gpu_is_the_whole_grid`: over the zero view to `T = 10`, 2 × 2 quads of
//! 8 × 8 samples marched and stitched on the device are its own 16 × 16 field, every record bit for bit: a quad's
//! samples do not depend on what else is dispatched with them. Control: the prebake at half the time.
//!
//! The survey against the CPU's is printed, never asserted: `gate aggregate-survey --run` is the measurement, on the
//! grids it is worth quoting at.

use std::path::Path;

use engine::field::{Cancel, Cpu, FieldBackend};
use engine::prebake::Prebake;
use validation::gate::survey::{gpu_field, read, report};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::survey::{judge, Survey, CASES};

fn check(t: f64) -> Survey {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let field = gpu_field(&gpu).unwrap_or_else(|e| panic!("{e}"));
    let sim = CASES[0].sim();
    let baked = Prebake::new(&sim, 1, 8)
        .and_then(|p| p.at_time(t))
        .and_then(|p| p.run(&field, &Cancel::new()))
        .expect("the prebake")
        .expect("not cancelled");
    let whole = field.stored(&sim, [16, 16]).expect("the field");
    for (i, (a, b)) in baked.records.iter().zip(&whole.records).enumerate() {
        assert!(a == b, "sample {i} is not the whole grid's");
    }
    println!("{}", gpu.adapter_info());
    Survey::of(&baked)
}

#[test]
fn prebake_gpu_is_the_whole_grid() {
    let case = CASES[0];
    let on_gpu = check(case.t);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let table = read(&root).unwrap_or_else(|e| panic!("{e}"));
    let row = table.row(case, 16).expect("the row");
    let on_cpu = case.survey(&Cpu, 16, 0).expect("the CPU's survey");
    let on_f64 = case.survey_f64(16);
    let lines = judge(&on_gpu, &on_cpu, &on_f64, row).unwrap_or_else(|e| panic!("{e}"));
    print!(
        "{case}, 16 × 16\n{}",
        report(&table, case, [&on_gpu, &on_cpu, &on_f64], &lines)
    );
}

negative_control!(
    prebake_gpu_is_the_whole_grid,
    "the prebake at half the time",
    expected = "is not the whole grid's",
    {
        check(CASES[0].t / 2.0);
    }
);
