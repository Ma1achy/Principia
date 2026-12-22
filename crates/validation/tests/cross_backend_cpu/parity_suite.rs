//! The parity suite's parts that need no device: the scenes' marks, the Tier S judge, the onset and the label flips, each
//! with a CPU f32 march in the GPU's place.
//!
//! **The criteria.**
//! - Each scene's mark under each pair is the one measured, and the regular scenes end in an escape, a collision and
//!   bounded, so each kind of end is held.
//! - Tier S: a march with bodies 0 and 1 swapped, the same system rounded its own way, is UNEXPLAINED on no scene; each
//!   planted fault is on at least one. The chaotic scenes' differences never fail it.
//! - The onset: the CPU's own trace in the device's place has none on a regular scene, and is whole.
//! - The flips on the mask: the probes explain at least nine in ten of the swapped march's, and at most half of those of a
//!   march whose force is summed over one pair, at most 24 flips of each.
//!
//! **Domain**: the scenes to `T = 50`, and the zero view at `N = 16`, `T = 10`, `N = 8` in the
//! probes' controls.

use std::collections::BTreeMap;
use std::path::PathBuf;

use engine::inspector::gpu_trace::{OnHost, Rounds};
use validation::negative_control;
use validation::parity::flips::{beside, Batch, Record};
use validation::parity::onset::{measure, Onset, Scatter};
use validation::parity::scenes::{self, first, slots, Mark, Measured, Scene};
use validation::parity::{tier_s, Verdict};
use validation::three_arm::{cpu_f32, cpu_f64, faulty, landing_ticks, End, Fault, Occupant};

const PAIRS: [Occupant; 2] = [Occupant::Default, Occupant::NoneKdk];

fn load() -> Vec<Scene> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    scenes::load(&root).unwrap_or_else(|e| panic!("{e}"))
}

/// Each scene's mark is the one measured, and the regular scenes end in all three ways, each under both pairs.
fn check_marks(scenes: &[Scene]) {
    let mut ends = PAIRS.map(|_| Vec::new());
    for (occupant, ends) in PAIRS.into_iter().zip(&mut ends) {
        for s in scenes {
            let m = Measured::of(s, occupant);
            println!("{} under {occupant:?}: {m:?}", s.name);
            assert_eq!(
                m.mark(),
                Some(s.mark(occupant)),
                "{} under {occupant:?} is not as marked: {m:?}",
                s.name
            );
            if s.mark(occupant) == Mark::Regular {
                ends.push(m.end.class.0);
            }
        }
    }
    for (occupant, ends) in PAIRS.into_iter().zip(&ends) {
        for (state, name) in [
            (kernel::payload::STATE_ESCAPE, "an escape"),
            (kernel::payload::STATE_BOUNDED, "bounded"),
            (kernel::payload::STATE_COLLISION, "a collision"),
        ] {
            assert!(
                ends.contains(&state),
                "no regular scene ends in {name} under {occupant:?}"
            );
        }
    }
}

#[test]
fn parity_suite_scenes_are_as_marked() {
    check_marks(&load());
}

negative_control!(
    parity_suite_scenes_are_as_marked,
    "a chaotic scene marked regular",
    expected = "burrau under NoneKdk is not as marked",
    {
        let mut scenes = load();
        scenes.retain(|s| s.name == "burrau");
        scenes[0].none_kdk = Mark::Regular;
        check_marks(&scenes);
    }
);

#[cfg(feature = "controls")]
mod no_collision {
    use super::*;
    negative_control!(
        parity_suite_scenes_are_as_marked,
        "a set with no regular scene that collides",
        expected = "no regular scene ends in a collision",
        {
            let mut scenes = load();
            scenes.retain(|s| ["figure-eight", "ejection"].contains(&s.name.as_str()));
            check_marks(&scenes);
        }
    );
}

/// Tier S with `fault`'s march in the GPU's place, the ends changed by `edit` and the scenes by `mark`.
fn tier_s(
    occupant: Occupant,
    fault: Fault,
    mark: impl Fn(&mut Vec<Scene>),
    edit: impl Fn(&mut Vec<End>),
) {
    let mut scenes = load();
    let case = scenes::case(occupant);
    let once = first(&slots(&case, &scenes), scenes.len());
    let (f32s, f64s) = (cpu_f32(&case, &once), cpu_f64(&case, &once));
    let mut gpu = faulty(&case, &once, fault).repeat(2);
    edit(&mut gpu);
    mark(&mut scenes);
    let landing = landing_ticks(&case.key());
    let report = tier_s::judge(&scenes, occupant, landing, &gpu, &f32s, &f64s);
    println!("{fault:?}: {report}");
    report.check();
}

#[test]
fn tier_s_structural_default() {
    tier_s(Occupant::Default, Fault::BodiesSwapped, |_| (), |_| ());
}

negative_control!(
    tier_s_structural_default,
    "a start with a sign swapped",
    expected = "UNEXPLAINED in t_end",
    tier_s(Occupant::Default, Fault::DecodeSign, |_| (), |_| ())
);

#[test]
fn tier_s_structural_none_kdk() {
    tier_s(Occupant::NoneKdk, Fault::BodiesSwapped, |_| (), |_| ());
}

negative_control!(
    tier_s_structural_none_kdk,
    "a force summed over one pair",
    expected = "UNEXPLAINED in class",
    tier_s(Occupant::NoneKdk, Fault::OnePairForce, |_| (), |_| ())
);

#[cfg(feature = "controls")]
mod sign {
    use super::*;
    negative_control!(
        tier_s_structural_none_kdk,
        "a start with a sign swapped",
        expected = "UNEXPLAINED in t_end",
        tier_s(Occupant::NoneKdk, Fault::DecodeSign, |_| (), |_| ())
    );
}

#[cfg(feature = "controls")]
mod landing_off {
    use super::*;
    negative_control!(
        tier_s_structural_default,
        "the landing off",
        expected = "UNEXPLAINED in",
        tier_s(Occupant::Default, Fault::LandingOff, |_| (), |_| ())
    );
}

#[cfg(feature = "controls")]
mod inertia {
    use super::*;
    negative_control!(
        tier_s_structural_default,
        "the inertia without the third body",
        expected = "i_max: GPU",
        tier_s(
            Occupant::Default,
            Fault::InertiaWithoutThird,
            |_| (),
            |_| ()
        )
    );
}

#[cfg(feature = "controls")]
mod chaotic_held {
    use super::*;
    negative_control!(
        tier_s_structural_none_kdk,
        "every chaotic scene held as if regular",
        expected = "UNEXPLAINED in class",
        tier_s(
            Occupant::NoneKdk,
            Fault::BodiesSwapped,
            |s| s.iter_mut().for_each(|s| s.none_kdk = Mark::Regular),
            |_| ()
        )
    );
}

#[cfg(feature = "controls")]
mod lanes {
    use super::*;
    negative_control!(
        tier_s_structural_default,
        "one copy of a chaotic scene a step longer than the other",
        expected = "its copies end differently in different lanes",
        tier_s(
            Occupant::Default,
            Fault::BodiesSwapped,
            |_| (),
            |gpu| gpu.last_mut().expect("a slot").substeps += 1
        )
    );
}

#[cfg(feature = "controls")]
mod cap_bit {
    use super::*;
    negative_control!(
        tier_s_structural_default,
        "the step cap's bit set where no cap was reached",
        expected = "UNEXPLAINED in capped",
        tier_s(Occupant::Default, Fault::CapBit, |_| (), |_| ())
    );
}

/// The onset of each regular scene, `rounds` in the device's place, its start changed by `f`.
fn onsets(rounds: &dyn Rounds, f: impl Fn(&mut kernel::decode::Ic<f32>)) {
    for s in load().iter().filter(|s| s.default == Mark::Regular) {
        let mut given = s.ic();
        f(&mut given);
        let o = measure(rounds, s, &given).unwrap_or_else(|e| panic!("{e}"));
        println!("{o}");
        assert!(
            !o.blocks(),
            "a regular scene's trace leaves f64's or stops short: {o}"
        );
    }
}

#[test]
fn parity_suite_regular_scenes_have_no_onset() {
    onsets(&OnHost, |_| ());
}

negative_control!(
    parity_suite_regular_scenes_have_no_onset,
    "a start whose third body is on the other side in y",
    expected = "a regular scene's trace leaves f64's",
    onsets(&OnHost, |ic| ic.r[2][1] = -ic.r[2][1] + 0.1)
);

#[cfg(feature = "controls")]
mod short_trace {
    use super::*;
    use engine::contract::sim_config::Integrator;
    use engine::first_slice::MarchKey;
    use engine::flat_grid::Slots;
    use engine::inspector::gpu_trace::Left;

    /// The host's lanes, every mark they hand back all zeros: a slot that was never marched.
    struct NoLandings;

    impl Rounds for NoLandings {
        fn rounds(
            &self,
            key: &MarchKey,
            integrator: Integrator,
            slots: &Slots,
            each: &mut dyn FnMut(&[u32]) -> bool,
        ) -> Result<Option<Left>, String> {
            let none = |marks: &[u32]| vec![0; marks.len()];
            let run = OnHost.rounds(key, integrator, slots, &mut |marks| each(&none(marks)))?;
            Ok(run.map(|left| Left {
                marks: none(&left.marks),
                ..left
            }))
        }

        fn on_gpu(&self) -> bool {
            false
        }
    }

    negative_control!(
        parity_suite_regular_scenes_have_no_onset,
        "a device that marches but hands back no landing",
        expected = "UNEXPLAINED: device never of 1 landings, 1 compared",
        onsets(&NoLandings, |_| ())
    );
}

/// The onset's verdicts on chaotic onsets by hand, `end` the landing a trace that never parts counts as.
fn check_verdicts(end: u32) {
    let of = |device: [Option<u32>; 2], cpu: [u32; 3]| {
        Onset {
            name: "by hand".to_owned(),
            mark: Mark::Chaotic,
            device: device[0],
            chord: 0.0,
            compared: 0,
            landings: 0,
            scatter: Some(Scatter {
                twin: device[1],
                cpu: cpu.map(Some),
            }),
            end,
        }
        .verdict()
    };
    // The CPU's range is 100 to 110, so 90 to 120 passes.
    let cpu = [100, 104, 110];
    assert_eq!(of([Some(90), Some(90)], cpu), Verdict::Pass);
    assert_eq!(of([Some(89), Some(89)], cpu), Verdict::Unexplained);
    assert_eq!(of([Some(89), Some(100)], cpu), Verdict::Explained);
    assert_eq!(of([Some(121), Some(121)], cpu), Verdict::Unexplained);
    // One landing where the CPU's three are the same.
    assert_eq!(of([Some(101), None], [100; 3]), Verdict::Pass);
    assert_eq!(of([Some(102), Some(102)], [100; 3]), Verdict::Unexplained);
    assert_eq!(
        of([None, None], cpu),
        Verdict::Unexplained,
        "a trace that never parts is not one that parted in the CPU's range"
    );
}

#[test]
fn parity_suite_onset_verdicts() {
    check_verdicts(400);
}

negative_control!(
    parity_suite_onset_verdicts,
    "a trace that never parts counted as parting in the CPU's range",
    expected = "a trace that never parts",
    check_verdicts(105)
);

/// Of at most 24 of a stand-in's flips on the regular mask of the zero view at `n`², how many the probes explain, of how many probed.
fn explained(fault: Fault, n: usize) -> (usize, usize) {
    let batch = Batch::zero_view(Occupant::NoneKdk, 10.0, n);
    let (f32s, f64s) = (
        cpu_f32(&batch.case, &batch.slots),
        cpu_f64(&batch.case, &batch.slots),
    );
    let mut record = Record {
        commit: String::new(),
        backend: "stand-in".to_owned(),
        adapter: String::new(),
        batches: BTreeMap::new(),
    };
    record.insert(&batch, &faulty(&batch.case, &batch.slots, fault));
    let b = beside(&batch, &[record], &f32s, &f64s, 24).unwrap_or_else(|e| panic!("{e}"));
    println!("{fault:?}: {}", b.markdown());
    let n = b
        .probes
        .keys()
        .filter(|&&i| b.verdict_at(i) == Verdict::Explained)
        .count();
    (n, b.probes.len())
}

fn check_probes(healthy: Fault, n: usize) {
    let (n, of) = explained(healthy, n);
    assert!(of > 0, "no flip to explain");
    assert!(
        10 * n >= 9 * of,
        "the probes explain {n} of {of} flips of a march with nothing wrong"
    );
}

#[test]
fn parity_suite_probes_explain_rounding() {
    check_probes(Fault::BodiesSwapped, 16);
}

negative_control!(
    parity_suite_probes_explain_rounding,
    "a march whose force is summed over one pair called healthy",
    expected = "flips of a march with nothing wrong",
    check_probes(Fault::OnePairForce, 8)
);

fn check_unexplained(fault: Fault, n: usize) {
    let (n, of) = explained(fault, n);
    assert!(
        2 * n <= of,
        "the probes explain {n} of {of} of a fault's flips"
    );
}

#[test]
fn parity_suite_probes_do_not_explain_a_fault() {
    check_unexplained(Fault::OnePairForce, 16);
}

negative_control!(
    parity_suite_probes_do_not_explain_a_fault,
    "a healthy march's flips, which the probes do explain",
    expected = "of a fault's flips",
    check_unexplained(Fault::BodiesSwapped, 8)
);
