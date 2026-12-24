//! The GPU's quad source on the host: the survey field's bookkeeping, and the source's keying, without a GPU. The
//! survey's march here is [`OnCpu`], the lane functions the GPU's entries are compiled from, so what these tests guard
//! is everything of the GPU's quad but the device's arithmetic (that is `tests/flat_grid_gpu.rs`'s `quad_source`, on a GPU).
//!
//! Pass criteria, written before the runs:
//!
//! - The same quad requested from the CPU's source and from the GPU's comes back from each as `Body::Stored` with the
//!   same layout: the same size, `w·h` outcomes and `w·h` records, the same read-side values; the two quads' cache keys
//!   are equal but for the device, and the cache serves neither under the other's key. Control: a GPU source keyed as
//!   the CPU (the device forgotten), whose quad is served to the CPU's key.
//! - The survey field's quad on the host is the CPU field's bit for bit: every sample's outcome and record (its
//!   `SimStateFTLE`, word and `ICDescriptor`) equal, on a quad whose slot count is padded to a flat grid's and on one
//!   that is not, by the default pair and by another. The survey's lane is the loop the CPU field marches, so any
//!   difference is the survey field's assembly. Control: the slots read back in mirrored order.
//! - The survey field's quad at landings 0 and 16 of a horizon of 32 landings is the CPU field's at each bit for bit,
//!   by the default pair and by another, with at least one sample still undecided there (bounded, the label of a march that reaches its
//!   top). Controls: the survey's loop values left at the horizon's landings with each slot stopped at the landing
//!   (its undecided samples then read `running`), and every quad marched to the horizon.
//! - The survey field's copies 1 to 3 of a quad on the host are the CPU field's copies bit for bit, every sample's
//!   outcome and record, and each differs from copy 0. Control: every copy marched at the centres.
//! - The survey kept between landings on the host is the survey from 0 at each: the kept-march check of
//!   `tests_landing` (every landing 0 to 32 then the horizon, and playback's skips, copies 0 and 2, every sample bit for
//!   bit), the kept survey against [`SurveyField`]'s march from 0 on the same lanes; and against the CPU's march from 0
//!   (the lanes are the CPU's loop, so on the host that is bit for bit too). Control: the kept survey's carried states
//!   zeroed in its marks before every landing but its first, so each slot goes on from its stored `SimState` alone;
//!   and, against the CPU, its slots stopped at each landing under the horizon's loop values (undecided samples then
//!   read `running`).
//! - The checkerboard allocates nothing on the survey: copy 0's walk with the checker and without on the kept survey on
//!   the host, its bytes equal after every landing. Control: a kept survey that stashes the held texels' records.
//! - The kept survey on the host checkers the texels the CPU's kept march does: the checkerboard walk of `tests_landing`
//!   (three copies out of step, a cancel, a late copy, a jump of two landings) on the kept survey, every texel's record
//!   the survey's own march from 0 bit for bit at the landing its phase puts it on, as the CPU's are, and the copies at
//!   one landing. The survey's texel landings are the host's record of the parity it set, so only the records test
//!   what the lanes did. Control: the checkered landings dispatched with no parity in the uniform, so the held texels
//!   march.
//! - The source's module identity covers every module it compiles: two builds with the same base module and one
//!   pair's module changed hash apart. Control: an identity of the base module alone, which hashes them alike.
//! - The source compiles the modules it was keyed on: the loader gives a pair's text as read at open, not what is on
//!   disk after a rebuild. Control: a loader that reads the folder when the pair is first marched.
//! - A sim key under an escape rule the survey does not classify by is refused, naming the rule. Control: the default
//!   rule, which is not refused.

use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(feature = "controls")]
use super::Fault;
use super::{gpu_source, OnCpu, SurveyField};
use crate::contract::sim_config::{
    EscapeRule, Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use crate::field::{Cpu, FieldBackend, Stored};
use crate::field_service::Body;
use crate::first_slice::Quad as SliceQuad;
use crate::quadtree::cache::{QuadCache, QuadKey, Source};
use crate::quadtree::device::{Device, Gpu, ModuleHash};
use crate::quadtree::march::Threaded;
use crate::quadtree::planner::{QuadSource, Request};
use crate::quadtree::{Quad, QuadAddress};
use crate::variants::ModuleLoader;
use kernel::chart::Latent;

/// How long a test waits for a delivery the source owes it.
const WAIT: Duration = Duration::from_secs(300);

/// The horizon: long enough that samples collide, escape and stay bound, short enough for the host's lanes.
const HORIZON: f64 = 4.0;

/// The plane the CPU field's tests sample, on its `z_α × z_β` axes, at zero tilts, at `horizon`.
fn view(horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(horizon),
        ..quad.sim_key()
    }
}

/// A GPU's identity: any will do, the source only reports it.
fn gpu() -> Device {
    Gpu::web("test", "host-lanes", ModuleHash::of("fn main() {}"))
}

/// The request for the quad at `address`, `n` texels across, keyed on `source`'s device.
fn request(anchor: &SimConfig, n: usize, source: &dyn QuadSource) -> Request {
    let quad = Quad {
        address: QuadAddress {
            level: 1,
            i: 1,
            j: 0,
        },
        n,
    };
    Request {
        quad,
        sim: quad.sim(anchor),
        key: QuadKey::from(anchor, &quad, Source::Real(source.device())),
        checker: None,
    }
}

/// Submits `request` to `source` and waits for its one delivery: the stored body.
fn deliver(source: &mut dyn QuadSource, request: &Request) -> Stored {
    let job = source.submit(request);
    let end = Instant::now() + WAIT;
    loop {
        let out = source.poll(1);
        if let Some(d) = out.into_iter().next() {
            assert_eq!(d.job, job, "the delivery is the job's");
            match d.result.expect("the quad is computed") {
                Body::Stored(s) => return s,
                Body::Outcomes { why, .. } => panic!("no records: {why}"),
            }
        }
        assert!(Instant::now() < end, "the quad was never delivered");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// ---- The same quad from either source: one layout, two keys. -----------------------------------------------------

fn check_layout_and_keys(gpu_device: Device) {
    let anchor = view(HORIZON);
    let mut cpu = Threaded::with_workers(Arc::new(Cpu), 1);
    let mut on_gpu = gpu_source(SurveyField::new(OnCpu), gpu_device);
    let (to_cpu, to_gpu) = (request(&anchor, 12, &cpu), request(&anchor, 12, &on_gpu));
    let (a, b) = (deliver(&mut cpu, &to_cpu), deliver(&mut on_gpu, &to_gpu));
    println!(
        "layout: CPU {:?} {} outcomes {} records; GPU source {:?} {} outcomes {} records",
        a.field.size,
        a.field.outcomes.len(),
        a.records.len(),
        b.field.size,
        b.field.outcomes.len(),
        b.records.len()
    );
    assert_eq!(a.field.size, b.field.size, "the quads' sizes differ");
    let n = a.field.size[0] * a.field.size[1];
    assert_eq!(
        (a.field.outcomes.len(), a.records.len()),
        (n, n),
        "the CPU's quad is not one outcome and one record a sample"
    );
    assert_eq!(
        (b.field.outcomes.len(), b.records.len()),
        (n, n),
        "the GPU's quad is not one outcome and one record a sample"
    );
    assert_eq!(a.read, b.read, "the read-side values differ");
    let (ka, kb) = (to_cpu.key.clone(), to_gpu.key.clone());
    assert_eq!(
        (&ka.sim, ka.address, ka.n),
        (&kb.sim, kb.address, kb.n),
        "the keys differ but for the device"
    );
    let mut cache = QuadCache::default();
    cache.insert(kb.clone(), Body::Stored(b));
    assert!(
        cache.get(&ka).is_none(),
        "the GPU's quad is served to the CPU's key"
    );
    cache.insert(ka.clone(), Body::Stored(a));
    assert!(
        cache.get(&kb).is_some() && cache.get(&ka).is_some(),
        "the cache holds the two quads apart"
    );
}

#[test]
fn the_same_quad_from_either_source_fills_one_layout_and_keys_apart_by_device() {
    check_layout_and_keys(gpu());
}

validation::negative_control!(
    the_same_quad_from_either_source_fills_one_layout_and_keys_apart_by_device,
    "a GPU source keyed as the CPU serves its quad to the CPU's key",
    expected = "the GPU's quad is served to the CPU's key",
    {
        check_layout_and_keys(Device::Cpu);
    }
);

// ---- The survey field on the host is the CPU field, bit for bit. --------------------------------------------------

fn check_bits(field: &SurveyField<OnCpu>) {
    let pairs = [
        Integrator::default(),
        Integrator {
            regularisation: Regularisation::LogH,
            stepper: Stepper::Kdk,
        },
    ];
    for integrator in pairs {
        for n in [8, 12] {
            let sim = SimConfig {
                integrator,
                ..view(HORIZON)
            };
            let cpu = Cpu.stored(&sim, [n, n]).expect("the CPU's quad");
            let survey = field.stored(&sim, [n, n]).expect("the survey's quad");
            let mut differ = 0;
            for i in 0..n * n {
                if cpu.field.outcomes[i] != survey.field.outcomes[i]
                    || cpu.records[i] != survey.records[i]
                {
                    differ += 1;
                }
            }
            println!(
                "{integrator:?} at {n}×{n}: {differ} of {} samples differ from the CPU's; classes {:?}",
                n * n,
                cpu.field.histogram()
            );
            assert_eq!(
                differ, 0,
                "the survey's quad differs from the CPU's on the host"
            );
            assert_eq!(cpu.read, survey.read, "the read-side values differ");
        }
    }
}

#[test]
fn the_survey_quad_on_the_host_is_the_cpus_bit_for_bit() {
    check_bits(&SurveyField::new(OnCpu));
}

validation::negative_control!(
    the_survey_quad_on_the_host_is_the_cpus_bit_for_bit,
    "the slots read back in mirrored order",
    expected = "the survey's quad differs from the CPU's on the host",
    {
        check_bits(&SurveyField::faulty(OnCpu, Fault::Reversed));
    }
);

// ---- The survey field at a landing is the CPU field's at it. ------------------------------------------------------

/// The landings asked for: the first, and half the horizon's, short of its top.
const LANDINGS: [u32; 2] = [0, 16];

fn check_landing_bits(field: &SurveyField<OnCpu>) {
    let pairs = [
        Integrator::default(),
        Integrator {
            regularisation: Regularisation::LogH,
            stepper: Stepper::Kdk,
        },
    ];
    for (integrator, landing) in pairs.into_iter().flat_map(|i| LANDINGS.map(|l| (i, l))) {
        let sim = SimConfig {
            integrator,
            ..view(HORIZON)
        };
        let n = 8;
        let at = |backend: &dyn FieldBackend| {
            backend
                .stored_at(&sim, [n, n], 0, Some(landing), &crate::field::Cancel::new())
                .expect("the quad at the landing")
                .expect("a quad with no cancel set")
        };
        let (cpu, survey) = (at(&Cpu), at(field));
        let undecided = cpu
            .field
            .outcomes
            .iter()
            .filter(|o| o.state == kernel::payload::STATE_BOUNDED)
            .count();
        let differ = (0..n * n)
            .filter(|&i| {
                cpu.field.outcomes[i] != survey.field.outcomes[i]
                    || cpu.records[i] != survey.records[i]
            })
            .count();
        println!(
            "{integrator:?} at landing {landing}: {undecided} of {} undecided, {differ} differ from the CPU's; classes \
             CPU {:?}, survey {:?}",
            n * n,
            cpu.field.histogram(),
            survey.field.histogram()
        );
        assert!(
            undecided > 0,
            "no sample is undecided at the landing: the check is vacuous"
        );
        assert_eq!(
            differ, 0,
            "the survey's quad at a landing differs from the CPU's on the host"
        );
        assert_eq!(cpu.read, survey.read, "the read-side values differ");
    }
}

#[test]
fn the_survey_quad_at_a_landing_on_the_host_is_the_cpus_bit_for_bit() {
    check_landing_bits(&SurveyField::new(OnCpu));
}

#[cfg(feature = "controls")]
mod landing_uncapped {
    use super::*;
    validation::negative_control!(
        the_survey_quad_at_a_landing_on_the_host_is_the_cpus_bit_for_bit,
        "the survey's loop values left at the horizon's landings, each slot stopped at the landing",
        expected = "the survey's quad at a landing differs from the CPU's on the host",
        {
            check_landing_bits(&SurveyField::faulty(OnCpu, Fault::UncappedKey));
        }
    );
}

#[cfg(feature = "controls")]
mod landing_ignored {
    use super::*;
    validation::negative_control!(
        the_survey_quad_at_a_landing_on_the_host_is_the_cpus_bit_for_bit,
        "every quad marched to the horizon",
        expected = "the survey's quad at a landing differs from the CPU's on the host",
        {
            check_landing_bits(&SurveyField::faulty(OnCpu, Fault::IgnoreLanding));
        }
    );
}

// ---- The survey field's copies are the CPU field's. ---------------------------------------------------------------

fn check_copies(field: &SurveyField<OnCpu>) {
    let sim = view(HORIZON);
    let n = 8;
    let at = |backend: &dyn FieldBackend, copy| {
        backend
            .stored_copy_until(&sim, [n, n], copy, &crate::field::Cancel::new())
            .expect("a copy of the quad")
            .expect("a copy with no cancel set")
    };
    let centres = at(&Cpu, 0);
    for copy in 1..=3 {
        let cpu = at(&Cpu, copy);
        assert!(
            cpu.records != centres.records,
            "the CPU's copy {copy} of this fixture is its centres"
        );
        let survey = at(field, copy);
        let differ = (0..n * n)
            .filter(|&i| {
                cpu.field.outcomes[i] != survey.field.outcomes[i]
                    || cpu.records[i] != survey.records[i]
            })
            .count();
        println!(
            "copy {copy}: {differ} of {} samples differ from the CPU's",
            n * n
        );
        assert_eq!(differ, 0, "the survey's copy {copy} differs from the CPU's");
        assert_eq!(cpu.read, survey.read, "the read-side values differ");
    }
}

#[test]
fn the_survey_fields_copies_are_the_cpus_bit_for_bit() {
    check_copies(&SurveyField::new(OnCpu));
}

validation::negative_control!(
    the_survey_fields_copies_are_the_cpus_bit_for_bit,
    "every copy marched at the centres",
    expected = "the survey's copy 1 differs from the CPU's",
    {
        check_copies(&SurveyField::faulty(OnCpu, Fault::IgnoreCopy));
    }
);

// ---- What the survey does not march is refused. -------------------------------------------------------------------

fn check_refused(rule: EscapeRule) {
    let mut sim = view(1.0);
    sim.escape.rule = rule;
    let why = SurveyField::new(OnCpu)
        .stored(&sim, [2, 2])
        .expect_err("the escape rule is refused")
        .to_string();
    assert!(why.contains(&format!("{rule:?}")), "{why}");
}

#[test]
fn an_escape_rule_the_survey_does_not_classify_by_is_refused() {
    check_refused(EscapeRule::Chazy);
}

validation::negative_control!(
    an_escape_rule_the_survey_does_not_classify_by_is_refused,
    "the default rule is marched, not refused",
    expected = "the escape rule is refused",
    {
        check_refused(EscapeRule::default());
    }
);

// ---- The identity covers every module the source compiles, and the source compiles what it is keyed on. ------------

/// Writes a build of `base` and, for the first pair with a module of its own, `variant` into `dir`: that pair.
fn write_build(dir: &std::path::Path, base: &str, variant: &str) -> crate::variants::SurveyVariant {
    let v = crate::variants::SurveyVariant::all()
        .into_iter()
        .find(|v| !v.ftle && v.integrator != Integrator::default())
        .expect("a pair with a module of its own");
    std::fs::create_dir_all(dir.join(v.wgsl_path()).parent().expect("a parent"))
        .expect("the build's folders");
    std::fs::write(dir.join("survey.wgsl"), base).expect("the base module");
    std::fs::write(dir.join(v.wgsl_path()), variant).expect("the pair's module");
    v
}

/// A folder of its own for each call: the tests and their controls run as threads of one process under `cargo test`.
fn scratch(name: &str) -> std::path::PathBuf {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "principia-modules-{}-{name}-{call}",
        std::process::id()
    ))
}

fn check_modules_keyed(identity: fn(&super::Modules) -> ModuleHash) {
    let root = scratch("keyed");
    let (a, b) = (root.join("a"), root.join("b"));
    write_build(&a, "base", "pair, first build");
    write_build(&b, "base", "pair, second build");
    let read = (super::Modules::read(&a), super::Modules::read(&b));
    let _ = std::fs::remove_dir_all(&root);
    let (ma, mb) = (read.0.expect("build a"), read.1.expect("build b"));
    assert_ne!(
        identity(&ma),
        identity(&mb),
        "two builds with different pair modules share a module identity"
    );
}

#[test]
fn the_module_identity_covers_every_module_the_source_compiles() {
    check_modules_keyed(|m| m.hash());
}

validation::negative_control!(
    the_module_identity_covers_every_module_the_source_compiles,
    "an identity of the base module alone",
    expected = "two builds with different pair modules share a module identity",
    {
        check_modules_keyed(|m| ModuleHash::of(&m.base));
    }
);

fn check_loader_serves_the_snapshot(loader: fn(&super::Modules, &std::path::Path) -> ModuleLoader) {
    let dir = scratch("snapshot");
    let v = write_build(&dir, "base", "pair, first build");
    let modules = super::Modules::read(&dir).expect("the build");
    let load = loader(&modules, &dir);
    std::fs::write(dir.join(v.wgsl_path()), "pair, rebuilt after open").expect("a rebuild");
    let loaded = load.load(v);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        loaded.expect("the pair's module"),
        "pair, first build",
        "the loader read the module from disk, not the text it was keyed on"
    );
}

#[test]
fn the_source_compiles_the_modules_it_was_keyed_on() {
    check_loader_serves_the_snapshot(|m, _| m.loader());
}

validation::negative_control!(
    the_source_compiles_the_modules_it_was_keyed_on,
    "a loader that reads the folder when a pair is first marched",
    expected = "the loader read the module from disk, not the text it was keyed on",
    {
        check_loader_serves_the_snapshot(|_, dir| ModuleLoader::from_dir(dir));
    }
);

// ---- The survey kept between landings is the survey from 0 at each. ------------------------------------------------

fn kept_by(
    field: SurveyField<OnCpu>,
) -> impl Fn(&SimConfig, [usize; 2], u32) -> Box<dyn crate::field::Kept> {
    move |sim, size, copy| {
        field
            .kept(sim, size, copy)
            .expect("the survey keeps its march")
            .expect("the kept survey")
    }
}

#[test]
fn the_kept_survey_on_the_host_is_the_survey_from_zero_at_every_landing() {
    let reference = SurveyField::new(OnCpu);
    crate::quadtree::tests_landing::check_kept(&kept_by(SurveyField::new(OnCpu)), &reference);
}

#[test]
fn the_kept_survey_on_the_host_is_the_cpus_march_from_zero_at_every_landing() {
    crate::quadtree::tests_landing::check_kept(&kept_by(SurveyField::new(OnCpu)), &Cpu);
}

#[cfg(feature = "controls")]
mod kept_survey_uncapped {
    use super::*;
    validation::negative_control!(
        the_kept_survey_on_the_host_is_the_cpus_march_from_zero_at_every_landing,
        "the kept survey's slots stopped at each landing under the horizon's loop values",
        expected = "differs from the march from 0",
        {
            crate::quadtree::tests_landing::check_kept(
                &kept_by(SurveyField::faulty(OnCpu, Fault::UncappedKey)),
                &Cpu,
            );
        }
    );
}

#[cfg(feature = "controls")]
mod kept_survey_forgets_carried {
    use super::*;
    validation::negative_control!(
        the_kept_survey_on_the_host_is_the_survey_from_zero_at_every_landing,
        "the kept survey's carried states zeroed before every landing but its first",
        expected = "differs from the march from 0",
        {
            let reference = SurveyField::new(OnCpu);
            crate::quadtree::tests_landing::check_kept(
                &kept_by(SurveyField::faulty(OnCpu, Fault::ForgetCarried)),
                &reference,
            );
        }
    );
    validation::negative_control!(
        the_kept_survey_on_the_host_is_the_cpus_march_from_zero_at_every_landing,
        "the kept survey's carried states zeroed before every landing but its first",
        expected = "differs from the march from 0",
        {
            crate::quadtree::tests_landing::check_kept(
                &kept_by(SurveyField::faulty(OnCpu, Fault::ForgetCarried)),
                &Cpu,
            );
        }
    );
}

// ---- The kept survey checkers the texels the CPU does. --------------------------------------------------------------

/// The checkerboard walk of `tests_landing` on the kept survey made by `field`, each texel against the survey's own
/// march from 0 at the landing its phase puts it on.
fn check_checkered_survey(field: SurveyField<OnCpu>) {
    use crate::quadtree::tests_landing::{check_checker, source_phase};
    let reference = SurveyField::new(OnCpu);
    let survey = check_checker(&kept_by(field), &reference, &source_phase);
    println!("{} checkered landings agree", survey.steps.len());
}

/// The survey's allocation, checkered and not: the CPU's walk ([`crate::quadtree::tests_landing::check_allocation`]) on
/// the kept survey. The device's buffers are `survey_bytes` of the slots, whatever the parity.
#[test]
fn checkerboard_memory_the_survey_allocates_nothing() {
    crate::quadtree::tests_landing::check_allocation(&kept_by(SurveyField::new(OnCpu)));
}

validation::negative_control!(
    checkerboard_memory_the_survey_allocates_nothing,
    "a kept survey that stashes the held texels' records",
    expected = "holds other bytes than the whole one",
    crate::quadtree::tests_landing::check_allocation(&kept_by(SurveyField::faulty(
        OnCpu,
        Fault::StashHeld
    )))
);

/// The survey's texels marched against the CPU's over the same walk: a catch-up counts the held texels it brought up
/// on both. A landing right after a cancel is left out: the host can't see where a cancelled survey's slots stopped, so
/// the survey counts every texel there.
fn check_marched_count(field: SurveyField<OnCpu>) {
    use crate::quadtree::tests_landing::{check_checker, cpu_kept, source_phase};
    let reference = SurveyField::new(OnCpu);
    let survey = check_checker(&kept_by(field), &reference, &source_phase);
    let cpu = check_checker(&cpu_kept, &Cpu, &source_phase);
    assert_eq!(
        survey.steps.len(),
        cpu.steps.len(),
        "the walks landed differently"
    );
    let mut caught_up = 0;
    for (s, (got, want)) in survey.steps.iter().zip(&cpu.steps).enumerate() {
        assert_eq!(
            (got.0, got.1),
            (want.0, want.1),
            "the walks landed differently"
        );
        if cpu.after_cancel.contains(&s) {
            continue;
        }
        caught_up += usize::from(want.3 > want.2.iter().filter(|&&t| t == want.1).count());
        assert_eq!(
            got.3, want.3,
            "copy {}'s landing {}: the survey counts {} texels marched, the CPU {}",
            got.0, got.1, got.3, want.3
        );
    }
    assert!(
        caught_up > 0,
        "no landing of the walk caught a held texel up"
    );
}

#[test]
fn checkerboard_e0_the_survey_counts_texels_marched_as_the_cpu_does() {
    check_marched_count(SurveyField::new(OnCpu));
}

validation::negative_control!(
    checkerboard_e0_the_survey_counts_texels_marched_as_the_cpu_does,
    "a kept survey that counts only the texels on the phase",
    expected = "the survey counts",
    check_marched_count(SurveyField::faulty(OnCpu, Fault::CountOnPhase))
);

#[test]
fn the_kept_survey_on_the_host_checkers_the_texels_the_cpu_does() {
    check_checkered_survey(SurveyField::new(OnCpu));
}

validation::negative_control!(
    the_kept_survey_on_the_host_checkers_the_texels_the_cpu_does,
    "the checkered landings dispatched with no parity in the uniform",
    expected = "differs from the march from 0 at its own",
    check_checkered_survey(SurveyField::faulty(OnCpu, Fault::IgnoreParity))
);

/// A packed build's modules are the ones beside the program, and a folder with no base module is no such build.
#[test]
fn modules_are_found_beside_the_program() {
    let dir = std::env::temp_dir().join(format!("principia-shipped-{}", std::process::id()));
    let program = dir.join("principia");
    let kernel = dir.join(super::SHIPPED);
    std::fs::create_dir_all(&kernel).expect("a folder");
    assert_eq!(
        super::shipped_beside(Some(&program)),
        None,
        "an empty folder was taken"
    );
    std::fs::write(kernel.join("survey.wgsl"), "// the base").expect("a module");
    assert_eq!(super::shipped_beside(Some(&program)), Some(kernel.clone()));
    assert_eq!(
        super::Modules::read(&kernel).expect("the modules").base,
        "// the base"
    );
    assert_eq!(super::shipped_beside(None), None);
    std::fs::remove_dir_all(&dir).expect("the folder gone");
}
