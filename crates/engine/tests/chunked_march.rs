//! Bounded dispatch on the CPU (`engine::chunking`): a march split into chunks, each carrying the slot and the
//! regularised state to the next, is the one long march word for word; a chunk's work is bounded by substeps counted,
//! not by a macro-step count; the CPU yields between chunks. The GPU's arm is `tests/chunked_march_gpu.rs`.
//!
//! **The criteria, fixed before any run.**
//! - `chunked_march_equals_one_dispatch`: for each fixture, each work bound in [`WORKS`] and each stop, every word of
//!   every sample's slot after the rounds is exactly the word `kernel::stage::survey::march` writes in one call (exact,
//!   no tolerance: the march is deterministic and a chunk reloads every register from the slot);
//! - `chunked_march_work_bound`: with the bound `B`, in every round every sample's substeps (the slot's `total_substeps`
//!   difference) are at most `B - 1 + m`, `m` the most substeps one macro-step of that sample takes (measured by a run
//!   at `B = 1`, which takes one macro-step a round); and the bound is reached in some round of a long march, so the
//!   test has seen it stop a chunk;
//! - `chunked_march_refuses_a_zero_bound`: a bound of 0 is refused;
//! - `chunked_march_yields`: the callback runs once per round, counting up, and `false` stops the march after that
//!   round.
//!
//! Each criterion's control seeds the violation it guards: chunks that drop the carried state (a re-registration,
//! pitfalls §4), chunks that ignore the bound, a bound of 1, and a callback that cannot stop the march.

use engine::chunking::Marching;
use engine::first_slice::{narrow, uniforms, MarchKey};
use engine::flat_grid::survey_uniforms;
use engine::pool::Pool;
use kernel::decode::Ic;
use kernel::stage::survey::{load_state, march, state_words, store_state, SurveyUniforms};
use validation::negative_control;

/// The work bounds, in substeps a thread: one (a macro-step a round), a few, a middling one, one that never fires.
const WORKS: [u32; 5] = [1, 7, 100, 4096, 1_000_000_000];

/// The horizon, 1: a thousand macro-steps at the default `dt_macro`.
const T: f64 = 1.0;

fn key() -> MarchKey {
    uniforms(T).unwrap_or_else(|e| panic!("{e}"))
}

fn pool() -> Pool {
    Pool::with_threads(std::num::NonZeroUsize::new(2).unwrap()).unwrap_or_else(|e| panic!("{e}"))
}

/// A hierarchical triple: an inner binary, a light third body far out.
fn hierarchy() -> Ic<f64> {
    let m: [f64; 3] = [0.45, 0.45, 0.1];
    let a: f64 = 0.2;
    let v = ((m[0] + m[1]) / a).sqrt();
    let mut ic = Ic {
        m,
        r: [[-a / 2.0, 0.0], [a / 2.0, 0.0], [3.0, 0.0]],
        p: [[0.0, -m[0] * v / 2.0], [0.0, m[1] * v / 2.0], [0.0, 0.0]],
    };
    let total: f64 = m.iter().sum();
    let com = [0, 1].map(|k| (0..3).map(|j| m[j] * ic.r[j][k]).sum::<f64>() / total);
    for r in &mut ic.r {
        r[0] -= com[0];
        r[1] -= com[1];
    }
    kernel::canon::canonicalise(&ic).ic
}

/// The fixtures: periodic, hierarchical, a close encounter, a perturbed figure-eight that goes chaotic, a third body
/// flung out (an escape), and a start inside the collision radius.
fn fixtures() -> Vec<(&'static str, Ic<f32>)> {
    let eight = validation::drift::figure_eight().ic;
    let mut perturbed = eight;
    perturbed.p[2][0] += 0.12;
    let mut flung = hierarchy();
    flung.p[2][0] = 4.0;
    flung.p[2][1] = 1.0;
    let mut inside = eight;
    inside.r[1] = [inside.r[0][0] + 1e-5, inside.r[0][1]];
    vec![
        ("the figure-eight", narrow(&eight)),
        ("a hierarchical triple", narrow(&hierarchy())),
        (
            "a close encounter",
            narrow(&validation::drift::close_encounter().ic),
        ),
        ("a perturbed figure-eight", narrow(&perturbed)),
        ("a body flung out", narrow(&flung)),
        ("a start inside r_coll", narrow(&inside)),
    ]
}

/// The fixtures' marching set under `k_stop`.
fn marching(k: &MarchKey, k_stop: u32) -> (Marching, SurveyUniforms, Vec<Ic<f32>>) {
    let fx = fixtures();
    let u = survey_uniforms(k, fx.len() as u32, 0).expect("the survey uniform");
    let ics: Vec<_> = fx.iter().map(|(_, ic)| (*ic, k_stop)).collect();
    let m = Marching::from_ics(&ics, u, k.loop_values.thresholds);
    (m, u, fx.into_iter().map(|(_, ic)| ic).collect())
}

/// Rounds of `work` substeps until every sample is settled, the carried state forgotten between rounds where
/// `drop_carried`, each round's `total_substeps` per sample handed to `each`.
fn drive(m: &mut Marching, work: u32, drop_carried: bool, mut each: impl FnMut(&[u32])) -> u32 {
    let pool = pool();
    let mut rounds = 0;
    loop {
        m.round(&pool, work).unwrap_or_else(|e| panic!("{e}"));
        rounds += 1;
        if drop_carried {
            m.forget_carried();
        }
        each(m.states());
        assert!(rounds <= 2000, "a march that does not settle");
        if m.settled() {
            return rounds;
        }
    }
}

/// The check: the chunked words are the whole march's, for every work bound, to the horizon and to a stop inside it.
fn check_equal(drop_carried: bool) {
    let k = key();
    let horizon = k.loop_values.horizon_steps;
    let names: Vec<_> = fixtures().into_iter().map(|(n, _)| n).collect();
    for k_stop in [horizon, 400] {
        for work in WORKS {
            let (mut m, u, ics) = marching(&k, k_stop);
            drive(&mut m, work, drop_carried, |_| {});
            for (s, ic) in ics.iter().enumerate() {
                let mut whole = vec![0; state_words()];
                store_state(
                    &mut whole,
                    0,
                    &march(ic, k_stop, &u, &k.loop_values.thresholds),
                );
                let at = s * state_words();
                let chunked = &m.states()[at..at + state_words()];
                assert!(
                    chunked == whole.as_slice(),
                    "chunked march: {} at a bound of {work} to {k_stop} is not the one dispatch's words \
                     (first difference at word {:?})",
                    names[s],
                    chunked.iter().zip(&whole).position(|(a, b)| a != b)
                );
            }
        }
    }
}

#[test]
fn chunked_march_equals_one_dispatch() {
    check_equal(false);
}

negative_control!(
    chunked_march_equals_one_dispatch,
    "chunks that drop the carried regularised state between them",
    expected = "chunked march",
    check_equal(true)
);

/// The most substeps one macro-step of each fixture takes: a march at a bound of 1 takes one macro-step a round, so the
/// round's `total_substeps` difference is that macro-step's.
fn most_in_one_macro_step(k: &MarchKey) -> Vec<u32> {
    let (mut m, _, ics) = marching(k, k.loop_values.horizon_steps);
    let mut before = vec![0u32; ics.len()];
    let mut most = vec![0u32; ics.len()];
    drive(&mut m, 1, false, |states| {
        for s in 0..ics.len() {
            let now = load_state(states, s * state_words()).total_substeps;
            most[s] = most[s].max(now - before[s]);
            before[s] = now;
        }
    });
    most
}

/// The check: marching at `run` substeps a round, every round's work of every sample is under `bound` plus one
/// macro-step's, and the bound stopped a chunk in some round.
fn check_bound(bound: u32, run: u32) {
    let k = key();
    let most = most_in_one_macro_step(&k);
    eprintln!("most substeps in one macro-step, per fixture: {most:?}");
    let (mut m, _, ics) = marching(&k, k.loop_values.horizon_steps);
    let mut before = vec![0u32; ics.len()];
    let mut reached = false;
    drive(&mut m, run, false, |states| {
        for s in 0..ics.len() {
            let now = load_state(states, s * state_words()).total_substeps;
            let did = now - before[s];
            assert!(
                did < bound + most[s],
                "work bound: sample {s} took {did} substeps in one round at a bound of {bound}, one macro-step \
                 at most {}",
                most[s]
            );
            reached |= did >= bound;
            before[s] = now;
        }
    });
    assert!(
        reached,
        "work bound: no round reached the bound {bound}: the test never saw it stop a chunk"
    );
}

#[test]
fn chunked_march_work_bound() {
    check_bound(300, 300);
}

negative_control!(
    chunked_march_work_bound,
    "chunks that run to the horizon whatever the bound",
    expected = "work bound:",
    check_bound(300, 1_000_000_000)
);

/// A bound of `work` is handed to a round: refused where it is 0.
fn check_zero_bound(work: u32) {
    let k = key();
    let (mut m, _, _) = marching(&k, k.loop_values.horizon_steps);
    let refused = m.round(&pool(), work).is_err();
    assert!(
        refused,
        "zero bound: a bound of {work} substeps was not refused"
    );
}

#[test]
fn chunked_march_refuses_a_zero_bound() {
    check_zero_bound(0);
}

negative_control!(
    chunked_march_refuses_a_zero_bound,
    "a bound of one substep, which is a valid march",
    expected = "zero bound:",
    check_zero_bound(1)
);

/// The callback's rounds over a march at 100 substeps a round, `stop_at` the round it answers `false` on,
/// `ignore_stop` reading every answer as `true`.
fn calls(stop_at: Option<u32>, ignore_stop: bool) -> (Vec<u32>, u32) {
    let k = key();
    let (mut m, _, _) = marching(&k, k.loop_values.horizon_steps);
    let mut seen = Vec::new();
    let rounds = m
        .run(&pool(), 100, |r| {
            seen.push(r);
            ignore_stop || Some(r) != stop_at
        })
        .unwrap_or_else(|e| panic!("{e}"));
    (seen, rounds)
}

fn check_yields(ignore_stop: bool) {
    let (all, rounds) = calls(None, ignore_stop);
    assert!(rounds > 3, "yield: the march took only {rounds} rounds");
    assert_eq!(
        all,
        (1..=rounds).collect::<Vec<_>>(),
        "yield: one call per round"
    );
    let (stopped, rounds) = calls(Some(2), ignore_stop);
    assert_eq!(rounds, 2, "yield: `false` stops after its round");
    assert_eq!(stopped, vec![1, 2], "yield: calls up to the stop");
}

#[test]
fn chunked_march_yields() {
    check_yields(false);
}

negative_control!(
    chunked_march_yields,
    "a callback whose stop is ignored",
    expected = "yield:",
    check_yields(true)
);
