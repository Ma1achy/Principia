//! The march on a GPU against itself (docs/design/principia_one_march.md, "Guards", guard 2): a march cut into chunks
//! at landings against the production chunking, and the rounds dispatched over the GPU-built live-slot list against the rounds
//! dispatched over every slot, on the same device (`engine::flat_grid::Survey::rounds`). The GPU is the harness's:
//! lavapipe in CI, Metal on the Mac. Timings measured here are the adapter's that ran them, never a GPU's.
//!
//! **The criteria, fixed before any run.** Both arms of each comparison are the same kernel arithmetic on the same
//! device, so the words are compared exactly: every `SimState` word, every mark word (the carried state and where the
//! march stopped) and every word of the branch word, of every sample.
//! - Every chunking gives the production chunking's words: for every pair entry, chunks of 1, 2, 3 and 7 intervals leave
//!   the words the register's chunk (`Chunk::MARCH`, what `Survey::march` dispatches) leaves, on a quad of fixtures (the
//!   figure-eight, a hierarchical triple, a close encounter and a perturbed figure-eight) to `T = 2`, sixteen landings;
//!   and each chunk size took more than one round. No arm dispatches an unbounded chunk: a dispatch that runs for
//!   seconds trips a driver's watchdog, which loses the device in every process on the card.
//! - Compacted equals uncompacted: rounds of two intervals over the live-slot list leave the words rounds over every slot
//!   leave, and so do rounds over every slot in reverse order: slot identity rides the index, and lanes share nothing.
//!
//! **Controls.** A chunk that re-registers (the carried state cleared between rounds) must fail, on the Heggie and logH
//! pairs: `none` carries nothing and Aarseth–Zare re-registers at every landing by design. A list that gives slot 0's
//! lane slot 1 (one slot marched twice a round, another never) must fail.

use std::path::Path;
use std::sync::OnceLock;

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
use engine::first_slice::{narrow, uniforms, MarchKey};
use engine::flat_grid::{Chunk, FlatGrid, Index, Slots, Survey, SurveyPipelines};
use kernel::decode::Ic;
use kernel::stage::survey::{carried_words, mark_words, state_words};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The chunk sizes, in intervals.
const CHUNKS: [u32; 4] = [1, 2, 3, 7];

fn modules() -> engine::variants::ModuleLoader {
    engine::variants::ModuleLoader::from_dir(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv"),
    )
}

fn wgsl() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("target/spirv/survey.wgsl"),
    )
    .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

fn key() -> MarchKey {
    uniforms(2.0).unwrap_or_else(|e| panic!("{e}"))
}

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

/// One quad: the figure-eight, a hierarchical triple, a close encounter and a perturbed (chaotic) figure-eight, each
/// repeated over the quad's lanes, every record to the horizon.
fn slots(k: &MarchKey) -> (FlatGrid, Slots) {
    let eight = validation::drift::figure_eight().ic;
    let mut perturbed = eight;
    perturbed.p[2][0] += 0.12;
    let ics = [
        narrow(&eight),
        narrow(&hierarchy()),
        narrow(&validation::drift::close_encounter().ic),
        narrow(&perturbed),
    ];
    let g = FlatGrid::new(0);
    let mut slots = Slots::with_capacity(g.samples());
    for i in 0..g.samples() {
        slots.push(&ics[i % ics.len()], None, k.radius, u32::MAX);
    }
    (g, slots)
}

/// The one device of this process, and the survey pipelines the comparisons share: a pipeline is a shader compile of
/// minutes on lavapipe.
fn harness() -> &'static GpuHarness {
    static HARNESS: OnceLock<GpuHarness> = OnceLock::new();
    HARNESS.get_or_init(|| GpuHarness::new().unwrap_or_else(|e| panic!("{e}")))
}

fn shared() -> &'static SurveyPipelines {
    static PIPELINES: OnceLock<SurveyPipelines> = OnceLock::new();
    PIPELINES.get_or_init(|| {
        SurveyPipelines::new(harness().device(), &wgsl(), modules(), FastMath::default())
            .unwrap_or_else(|e| panic!("{e}"))
    })
}

/// Every pair with an entry, the default first.
fn pairs() -> Vec<Integrator> {
    let mut all = vec![Integrator::default()];
    for regularisation in Regularisation::ALL {
        for stepper in Stepper::ALL {
            let i = Integrator {
                regularisation,
                stepper,
            };
            if i != Integrator::default() && engine::variants::plain_entry(i).is_some() {
                all.push(i);
            }
        }
    }
    all
}

/// What a march leaves: the slots, the marks and the words.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Left {
    states: Vec<u32>,
    marks: Vec<u32>,
    words: Vec<u32>,
}

/// The fault a control seeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    /// The carried state cleared after every round: each chunk re-registers.
    Reregister,
}

/// `pair` marched in rounds of `chunk` over `index`, at most `cap` rounds, with `fault` seeded: what it leaves and the
/// rounds it took.
fn run(pair: Integrator, chunk: Chunk, index: &Index, fault: Fault, cap: u32) -> (Left, u32) {
    let (h, p, k) = (harness(), shared(), key());
    let (g, slots) = slots(&k);
    let s = Survey::new(h.device(), &g, &k, 0, &slots, true)
        .unwrap_or_else(|e| panic!("{e}"))
        .marching(pair);
    let rounds = s
        .rounds(h.device(), h.queue(), p, chunk, index, None, |round, _| {
            if fault == Fault::Reregister {
                let mut marks = s
                    .marks(h.device(), h.queue())
                    .unwrap_or_else(|e| panic!("{e}"));
                for m in marks.chunks_mut(mark_words()) {
                    m[..carried_words()].fill(0);
                }
                s.write_marks(h.queue(), &marks);
            }
            round < cap
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let left = Left {
        states: s
            .states(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}")),
        marks: s
            .marks(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}")),
        words: s
            .words(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("the word buffer"),
    };
    (left, rounds)
}

/// One differing word: the buffer, the word, the arm under test's and the reference's.
type Diff = (&'static str, usize, u32, u32);

/// The first sample whose words differ between `got` and `want`, and the first few of its differing words.
fn first_difference(got: &Left, want: &Left) -> Option<(usize, Vec<Diff>)> {
    let n = got.states.len() / state_words();
    (0..n).find_map(|s| {
        let mut words = Vec::new();
        for (name, a, b, per) in [
            ("state", &got.states, &want.states, state_words()),
            ("mark", &got.marks, &want.marks, mark_words()),
            ("word", &got.words, &want.words, 4),
        ] {
            for w in 0..per {
                let (x, y) = (a[s * per + w], b[s * per + w]);
                if x != y {
                    words.push((name, w, x, y));
                }
            }
        }
        words.truncate(8);
        (!words.is_empty()).then_some((s, words))
    })
}

/// Every chunking gives the production chunking's words, for `pairs`, with `fault` seeded in the cut arms only.
fn check_chunked(pairs: &[Integrator], fault: Fault) {
    shared()
        .prepare_marches(pairs)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut report = Vec::new();
    for &pair in pairs {
        let (production, _) = run(pair, Chunk::MARCH, &Index::Compacted, Fault::None, u32::MAX);
        for n in CHUNKS {
            let (cut, rounds) = run(pair, Chunk::intervals(n), &Index::Compacted, fault, 64);
            assert!(
                rounds > 1,
                "gpu chunk: {pair:?} in chunks of {n} took {rounds} round"
            );
            if let Some((s, words)) = first_difference(&cut, &production) {
                report.push(format!(
                    "{pair:?} in chunks of {n} ({rounds} rounds): sample {s} {words:?} (buffer, word, chunked, \
                     production)"
                ));
            }
        }
    }
    assert!(
        report.is_empty(),
        "gpu chunk: the chunked words are not the production chunking's: {}",
        report.join("; ")
    );
}

#[test]
fn every_chunking_gives_the_production_words_for_every_pair() {
    check_chunked(&pairs(), Fault::None);
}

negative_control!(
    every_chunking_gives_the_production_words_for_every_pair,
    "the Heggie and logH pairs' chunks re-registering at their first landing",
    expected = "gpu chunk: the chunked words",
    check_chunked(
        &[
            Integrator::default(),
            Integrator {
                regularisation: Regularisation::LogH,
                stepper: Stepper::Rk4,
            },
        ],
        Fault::Reregister,
    )
);

/// Compacted equals uncompacted for the default pair: rounds of two intervals over `against` against rounds over the
/// live-slot list, at most `cap` rounds past the compacted arm's.
fn check_compacted(against: Index) {
    let pair = Integrator::default();
    let chunk = Chunk::intervals(2);
    let (compacted, rounds) = run(pair, chunk, &Index::Compacted, Fault::None, u32::MAX);
    assert!(rounds > 1, "compaction: the march took {rounds} round");
    let (got, _) = run(pair, chunk, &against, Fault::None, rounds + 2);
    if let Some((s, words)) = first_difference(&got, &compacted) {
        panic!(
            "compaction: rounds over {against:?} differ from the compacted rounds: sample {s} {words:?} (buffer, \
             word, under test, compacted)"
        );
    }
}

#[test]
fn compacted_equals_uncompacted() {
    check_compacted(Index::Every);
    let n = FlatGrid::new(0).samples() as u32;
    check_compacted(Index::Mapped((0..n).rev().collect()));
}

negative_control!(
    compacted_equals_uncompacted,
    "a list giving slot 0's lane slot 1",
    expected = "compaction: rounds over",
    {
        let n = FlatGrid::new(0).samples() as u32;
        let mut map: Vec<u32> = (0..n).collect();
        map[0] = 1;
        check_compacted(Index::Mapped(map));
    }
);

/// The survey's pipelines are shader compiles, the longest wait of every GPU test: a set creates none with itself, and
/// an entry once, when a march first needs it. A whole frame needs its pair's entry, the list's three passes and the
/// resolve pass. `eager` is the count of pipelines a new set is expected to hold; the set is a private one on the shared
/// device, so what the other tests have created is not counted.
fn check_lazy_pipelines(eager: usize) {
    let h = harness();
    let p = SurveyPipelines::new(h.device(), &wgsl(), modules(), FastMath::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.created(),
        eager,
        "gpu chunk: pipelines created by SurveyPipelines::new"
    );
    if eager > 0 {
        p.prepare_marches(&[Integrator::default()])
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let k = key();
    let (g, slots) = slots(&k);
    let s = Survey::new(h.device(), &g, &k, 0, &slots, false).unwrap_or_else(|e| panic!("{e}"));
    s.run(h.device(), h.queue(), &p)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.created(),
        5,
        "gpu chunk: pipelines created once a frame ran"
    );
    s.run(h.device(), h.queue(), &p)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.created(),
        5,
        "gpu chunk: a second frame created a pipeline again"
    );
}

#[test]
fn survey_pipelines_create_each_entry_on_first_use() {
    check_lazy_pipelines(0);
}

negative_control!(
    survey_pipelines_create_each_entry_on_first_use,
    "the count of a set expected to hold one entry before any march",
    expected = "pipelines created by SurveyPipelines::new",
    check_lazy_pipelines(1)
);

/// Criterion, written before the run: after `prepare` on a new set, a whole frame of the default pair creates no
/// pipeline, so a test that times a frame after `SurveyPipelines::prepare_frame` times dispatches, not compiles.
fn check_frame_prepared(prepare: fn(&SurveyPipelines)) {
    let h = harness();
    let p = SurveyPipelines::new(h.device(), &wgsl(), modules(), FastMath::default())
        .unwrap_or_else(|e| panic!("{e}"));
    prepare(&p);
    let before = p.created();
    let k = key();
    let (g, slots) = slots(&k);
    let s = Survey::new(h.device(), &g, &k, 0, &slots, false).unwrap_or_else(|e| panic!("{e}"));
    s.run(h.device(), h.queue(), &p)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.created(),
        before,
        "gpu chunk: a frame created a pipeline after the set was prepared"
    );
}

#[test]
fn survey_pipelines_prepare_a_whole_frame() {
    check_frame_prepared(|p| {
        p.prepare_frame(Integrator::default())
            .unwrap_or_else(|e| panic!("{e}"))
    });
}

negative_control!(
    survey_pipelines_prepare_a_whole_frame,
    "a set prepared with the march entry alone",
    expected = "a frame created a pipeline after the set was prepared",
    check_frame_prepared(|p| {
        p.prepare_marches(&[Integrator::default()])
            .unwrap_or_else(|e| panic!("{e}"))
    })
);
