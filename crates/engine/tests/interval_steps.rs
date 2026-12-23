//! The interval steps a kept march counts (`engine::field::interval_steps`), against marches from `t = 0`: at landing
//! `k` a sample's steps are its stored total at `k` less its total at `k − 1`, each total from a march of its own
//! ([`FieldBackend::stored_at`]), exactly, on the CPU and through the survey's lanes. Held to that:
//!
//! - played landing by landing, jumped to, and asked again at the landing it stands on;
//! - with the records and outcomes of the kept march unchanged, bit for bit;
//! - after a checkered landing, whose own steps are not given, at the next whole one;
//! - at landing 0, where no interval has ended, 0 for every sample.

use engine::checkerboard::Checker;
use engine::contract::sim_config::SimConfig;
use engine::field::interval_steps::Counted;
use engine::field::{Cancel, Cpu, FieldBackend, Kept, Stored};
use engine::quadtree::gpu::{OnCpu, SurveyField};
use engine::quadtree::QuadAddress;
use validation::negative_control;
use validation::three_arm::zero_view;

const SIZE: [usize; 2] = [8, 8];

/// What the kept march is asked, in order: a landing, checkered or whole.
const ASKED: [(u32, bool); 9] = [
    (0, false),
    (1, false),
    (2, false),
    (2, false),
    (9, false),
    (10, true),
    (11, false),
    (12, false),
    (40, false),
];

fn at(field: &dyn FieldBackend, sim: &SimConfig, k: u32) -> Stored {
    field
        .stored_at(sim, SIZE, 0, Some(k), &Cancel::new())
        .expect("the march from 0")
        .expect("a march nothing cancelled")
}

fn check(field: &dyn FieldBackend, back: u32) {
    let sim = zero_view(10.0);
    let mut kept = Counted::new(
        field
            .kept(&sim, SIZE, 0)
            .expect("a backend that keeps its march")
            .expect("the kept march"),
    );
    let mut seen = 0;
    for (k, checkered) in ASKED {
        let checker = checkered.then(|| Checker::at(QuadAddress::root(), SIZE, k));
        let got = kept
            .to_checkered(Some(k), checker, &Cancel::new())
            .expect("the landing")
            .expect("a march nothing cancelled");
        if checkered {
            assert_eq!(got.steps, None, "landing {k}, checkered, counts no steps");
            continue;
        }
        let now = at(field, &sim, k);
        assert!(
            got.records == now.records && got.field == now.field && got.read == now.read,
            "landing {k}: counting changed the records"
        );
        let before = at(field, &sim, k.saturating_sub(back));
        let want: Vec<u32> = now
            .records
            .iter()
            .zip(&before.records)
            .map(|(a, b)| a.sim.total_substeps - b.sim.total_substeps)
            .collect();
        assert_eq!(got.steps, Some(want.clone()), "landing {k}: the steps");
        seen += usize::from(want.iter().any(|&n| n != want[0]));
    }
    assert!(seen >= 3, "{seen} landings told two samples apart");
}

#[test]
fn interval_steps_are_the_totals_difference() {
    check(&Cpu, 1);
    check(&SurveyField::new(OnCpu), 1);
}

negative_control!(
    interval_steps_are_the_totals_difference,
    "the total less the total two landings back",
    expected = "the steps",
    check(&Cpu, 2)
);
