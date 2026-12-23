//! The interval steps a kept march counts (`engine::field::interval_steps`), against marches from `t = 0`: at landing
//! `k` a sample's steps are its stored total at `k` less its total at `k − 1`, each total from a march of its own
//! ([`FieldBackend::stored_at`]), exactly, on the CPU and through the survey's lanes. Held to that:
//!
//! - played landing by landing, jumped to, and asked again at the landing it stands on;
//! - with the records and outcomes of the kept march unchanged, bit for bit;
//! - after a checkered landing, whose own steps are not given, at the next whole one;
//! - at landing 0, where no interval has ended, 0 for every sample;
//! - asked again after a cancel, the records `stored_at`'s too: a landing played to, a jump cancelled in either of its two
//!   goes, a landing it already stood on, and one past a landing that was cancelled
//!   (`interval_steps_survive_a_cancelled_landing`).
//!
//! A jump's job reads as done only once it is delivered (`a_jump_is_not_done_before_its_delivery`): its first go marches
//! every sample, and counted whole there it would show a finished quad with an interval still to march.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use engine::checkerboard::Checker;
use engine::contract::sim_config::SimConfig;
use engine::field::interval_steps::Counted;
use engine::field::{Cancel, Cpu, FieldBackend, FieldError, Kept, Stored};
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

/// A kept march whose `n`-th call from now is cancelled as it starts, `n` the count in `cancel_at`, 0 for none.
struct CancelledAt {
    inner: Box<dyn Kept>,
    cancel_at: Arc<AtomicUsize>,
}

impl Kept for CancelledAt {
    fn stands(&self) -> Option<u32> {
        self.inner.stands()
    }

    fn top(&self) -> u32 {
        self.inner.top()
    }

    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let left = self.cancel_at.load(Ordering::Relaxed);
        self.cancel_at
            .store(left.saturating_sub(1), Ordering::Relaxed);
        if left == 1 {
            cancel.set();
        }
        self.inner.to_checkered(landing, checker, cancel)
    }

    fn texels(&self) -> &[u32] {
        self.inner.texels()
    }

    fn marched(&self) -> usize {
        self.inner.marched()
    }

    fn bytes(&self) -> usize {
        self.inner.bytes()
    }

    fn outside(&self) -> bool {
        self.inner.outside()
    }
}

/// What the march is asked: a landing, the call into the kept march cancelled there (0 for none), and the landing asked
/// for next where it was cancelled.
const CANCELLED: [(u32, usize, u32); 6] = [
    (1, 0, 1),
    // Played to: one go, cancelled.
    (2, 1, 2),
    // A jump, cancelled in its second go, then in its first.
    (9, 2, 9),
    (14, 1, 14),
    // The landing it stands on.
    (14, 1, 14),
    // Cancelled, and the playhead gone on.
    (15, 1, 16),
];

fn check_cancelled(field: &dyn FieldBackend, counted: fn(Box<dyn Kept>) -> Counted) {
    let sim = zero_view(10.0);
    let cancel_at = Arc::new(AtomicUsize::new(0));
    let mut kept = counted(Box::new(CancelledAt {
        inner: field
            .kept(&sim, SIZE, 0)
            .expect("a backend that keeps its march")
            .expect("the kept march"),
        cancel_at: cancel_at.clone(),
    }));
    for (k, call, next) in CANCELLED {
        if call > 0 {
            cancel_at.store(call, Ordering::Relaxed);
            let got = kept.to(Some(k), &Cancel::new()).expect("the landing");
            assert!(got.is_none(), "landing {k}: call {call} was not cancelled");
        }
        let got = kept
            .to(Some(next), &Cancel::new())
            .expect("the landing")
            .expect("a march nothing cancelled");
        let (now, before) = (at(field, &sim, next), at(field, &sim, next - 1));
        assert!(
            got.records == now.records && got.field == now.field && got.read == now.read,
            "landing {next}: a cancel changed the records"
        );
        let want: Vec<u32> = now
            .records
            .iter()
            .zip(&before.records)
            .map(|(a, b)| a.sim.total_substeps - b.sim.total_substeps)
            .collect();
        assert!(
            want.iter().any(|&n| n > 0),
            "landing {next}: nothing marched"
        );
        assert_eq!(
            got.steps,
            Some(want),
            "landing {next}: the steps after a cancel"
        );
    }
}

#[test]
fn interval_steps_survive_a_cancelled_landing() {
    check_cancelled(&Cpu, Counted::new);
    check_cancelled(&SurveyField::new(OnCpu), Counted::new);
}

negative_control!(
    interval_steps_survive_a_cancelled_landing,
    "the totals dropped at a cancelled landing",
    expected = "the steps after a cancel",
    check_cancelled(&Cpu, Counted::forgetting)
);

/// A jump to landing 9 in two goes, by `jump`: some samples are counted, never all of them, until the job is delivered.
fn check_progress(jump: &dyn Fn(Box<dyn Kept>, &Cancel)) {
    let samples = (SIZE[0] * SIZE[1]) as u64;
    let cancel = Cancel::new();
    cancel.expect(samples);
    let inner = Cpu
        .kept(&zero_view(10.0), SIZE, 0)
        .expect("a backend that keeps its march")
        .expect("the kept march");
    jump(inner, &cancel);
    let (done, total) = cancel.progress();
    assert!(done > 0, "a jump counted nothing");
    assert!(done < total, "a jump read as done before its delivery");
    cancel.finished(samples);
    assert_eq!(cancel.progress(), (samples, samples));
}

#[test]
fn a_jump_is_not_done_before_its_delivery() {
    check_progress(&|inner, cancel| {
        let got = Counted::new(inner).to(Some(9), cancel);
        assert!(got.expect("the landing").is_some());
    });
}

negative_control!(
    a_jump_is_not_done_before_its_delivery,
    "two goes that share the job's own count",
    expected = "a jump read as done before its delivery",
    check_progress(&|mut inner, cancel| {
        for k in [8, 9] {
            assert!(inner.to(Some(k), cancel).expect("the landing").is_some());
        }
    })
);
