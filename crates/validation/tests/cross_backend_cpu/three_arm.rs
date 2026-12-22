//! The three-arm judge (`validation::three_arm`) with a CPU f32 march in the GPU's place, so it needs no device: a start
//! moved one ulp and the same system with two bodies swapped stay green, and each fault a GPU build could carry goes red on the criterion it reaches.
//!
//! **Expected margins**, each at least twice the criterion's allowance (`three_arm::MARGIN`):
//! - a force summed over one pair (`none` × KDK): `label`, since body 0 feels nothing and flies off straight;
//! - the inertia without body 2: `i_max`, since what leaves the triple is most often body 2 or leaves it behind;
//! - the landing off (Heggie × RK4): `substeps`, since no interval's last step is cut to the boundary;
//! - the step cap's bit set where no interval hit it: `capped`;
//! - a start whose body 2 is on the other side in `y`: `label`, since it is another triangle.
//!
//! **Domain**: the zero view at `N = 32`, `T = 10`. The horizons and the GPU are `gpu_kernel`'s `three_arm_gpu`. The
//! default pair is regular there, so its floor is 0; `none` × KDK's is not.

use validation::negative_control;
use validation::three_arm::{faulty, judge, landing_ticks, Case, Cpu, Fault, Occupant};

fn check(occupant: Occupant, fault: Fault) {
    let case = Case {
        occupant,
        t: 10.0,
        n: 32,
    };
    let slots = case.records();
    let cpu = Cpu::march(&case, &slots);
    let stand_in = faulty(&case, &slots, fault);
    let report = judge(&stand_in, &cpu, case.n, landing_ticks(&case.key()));
    println!("{case:?}, {fault:?}: {report}");
    report.check();
}

#[test]
fn three_arm_one_ulp_stays_green_under_none_kdk() {
    check(Occupant::NoneKdk, Fault::OneUlp);
}

negative_control!(
    three_arm_one_ulp_stays_green_under_none_kdk,
    "a start with a sign swapped",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::NoneKdk, Fault::DecodeSign)
);

#[test]
fn three_arm_own_force_with_every_pair_stays_green() {
    check(Occupant::NoneKdk, Fault::AllPairsForce);
}

negative_control!(
    three_arm_own_force_with_every_pair_stays_green,
    "the same step, its force summed over one pair",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::NoneKdk, Fault::OnePairForce)
);

#[test]
fn three_arm_swapped_bodies_stay_green() {
    check(Occupant::NoneKdk, Fault::BodiesSwapped);
}

negative_control!(
    three_arm_swapped_bodies_stay_green,
    "the step cap's bit set where no interval hit it",
    expected = "capped UNEXPLAINED, past twice its allowance",
    check(Occupant::NoneKdk, Fault::CapBit)
);

#[test]
fn three_arm_one_ulp_stays_green_under_the_default_pair() {
    check(Occupant::Default, Fault::OneUlp);
}

negative_control!(
    three_arm_one_ulp_stays_green_under_the_default_pair,
    "the landing off",
    expected = "substeps UNEXPLAINED, past twice its allowance",
    check(Occupant::Default, Fault::LandingOff)
);

#[cfg(feature = "controls")]
mod inertia {
    use super::*;
    negative_control!(
        three_arm_one_ulp_stays_green_under_the_default_pair,
        "the inertia without the third body",
        expected = "i_max UNEXPLAINED, past twice its allowance",
        check(Occupant::Default, Fault::InertiaWithoutThird)
    );
}

#[cfg(feature = "controls")]
mod decode_sign {
    use super::*;
    negative_control!(
        three_arm_one_ulp_stays_green_under_the_default_pair,
        "a start with a sign swapped",
        expected = "label UNEXPLAINED, past twice its allowance",
        check(Occupant::Default, Fault::DecodeSign)
    );
}
