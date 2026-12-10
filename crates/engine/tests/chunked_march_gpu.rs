//! The chunked survey on a GPU (`engine::flat_grid::Survey::run_chunked`, `kernel::stage::survey::survey_chunk`): a
//! march cut into bounded dispatches against the one long dispatch of the same records on the same device. The GPU is
//! the harness's: lavapipe in CI. Timings measured here are the adapter's that ran them, never a GPU's.
//!
//! **The criterion, fixed before any run.** Both arms are the same kernel arithmetic on the same device, so the words
//! are compared exactly, not within a tolerance: every `SimState` word of every sample after the chunked march is the
//! word the one dispatch leaves, for each work bound in [`WORKS`], chaotic fixtures included (a difference is a
//! carried register the chunk lost, not amplified round-off). And the chunked march took more than one dispatch, so
//! the equality is not the unchunked entry run twice.
//!
//! The chunked entry exists only in a kernel built with it; a module without it fails the test.

use std::path::Path;
use std::sync::OnceLock;

use engine::contract::fast_math::FastMath;
use engine::first_slice::{narrow, uniforms, MarchKey};
use engine::flat_grid::{FlatGrid, Slots, Survey, SurveyPipelines};
use kernel::decode::Ic;
use kernel::stage::survey::state_words;
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The work bounds in substeps a thread: two that cut the march into several dispatches (these fixtures take about 810
/// substeps to the horizon, under one a macro-step, so a bound must be in the hundreds to cut them), one that never
/// fires.
const WORKS: [u32; 3] = [100, 400, 1_000_000_000];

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
    uniforms(1.0).unwrap_or_else(|e| panic!("{e}"))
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
/// repeated over the quad's lanes.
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
        slots.push(
            &ics[i % ics.len()],
            None,
            k.radius,
            k.loop_values.horizon_steps,
        );
    }
    (g, slots)
}

/// The words after the one long dispatch.
fn whole(h: &GpuHarness, p: &SurveyPipelines, k: &MarchKey) -> Vec<u32> {
    let (g, slots) = slots(k);
    let s = Survey::new(h.device(), &g, k, 0, &slots, false).unwrap_or_else(|e| panic!("{e}"));
    s.run(h.device(), h.queue(), p)
        .unwrap_or_else(|e| panic!("{e}"));
    s.states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The words after the chunked march at `work` substeps a thread a dispatch, and the rounds it took.
fn chunked(h: &GpuHarness, p: &SurveyPipelines, k: &MarchKey, work: u32) -> (Vec<u32>, u32) {
    let (g, slots) = slots(k);
    let mut s = Survey::new(h.device(), &g, k, 0, &slots, false).unwrap_or_else(|e| panic!("{e}"));
    s.enable_chunking(h.device(), work)
        .unwrap_or_else(|e| panic!("{e}"));
    let rounds = s
        .run_chunked(h.device(), h.queue(), p, |_| true)
        .unwrap_or_else(|e| panic!("{e}"));
    let words = s
        .states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    (words, rounds)
}

/// The one device of this process, and the survey pipelines the comparison shares: a pipeline is a shader compile of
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

/// One sample's differing words: `(word, chunked, one dispatch)`.
type Words = Vec<(usize, u32, u32)>;

/// The words of `got` that differ from `want`, per sample: `(sample, [(word, got, want)])`, the first few of each.
fn differing(got: &[u32], want: &[u32], sw: usize, shift: usize) -> Vec<(usize, Words)> {
    let n = got.len() / sw;
    (0..n)
        .filter_map(|s| {
            let against = (s + shift) % n;
            let words: Vec<_> = (0..sw)
                .filter(|&w| got[s * sw + w] != want[against * sw + w])
                .map(|w| (w, got[s * sw + w], want[against * sw + w]))
                .collect();
            (!words.is_empty()).then_some((s, words))
        })
        .collect()
}

/// The check: the chunked march at each bound is the one dispatch's words, and a bound that cuts the march took more than
/// one round; `compare_other_sample` is the control's seeded fault, each sample compared with its neighbour's words.
///
/// Every bound is run before the verdict, and the verdict names, per bound, the rounds taken, how many samples differ
/// and which words of the first of them: a bound that never cuts the march (one dispatch with no resume) that differs
/// is a compile difference between the two entries, and one that matches only where nothing resumes is a resume's.
fn check_equal(compare_other_sample: bool) {
    let (h, p) = (harness(), shared());
    assert!(
        p.chunked(),
        "gpu chunk: the kernel's module has no chunked survey entry"
    );
    let k = key();
    let one = whole(h, p, &k);
    let sw = state_words();
    let shift = usize::from(compare_other_sample);
    let mut report = Vec::new();
    for work in WORKS {
        let (words, rounds) = chunked(h, p, &k, work);
        if work < 1_000_000 {
            assert!(
                rounds > 1,
                "gpu chunk: a bound of {work} took {rounds} round"
            );
        }
        let bad = differing(&words, &one, sw, shift);
        if let Some((s, w)) = bad.first() {
            report.push(format!(
                "a bound of {work}: {rounds} rounds, {} of {} samples differ; sample {s} words {:?} (word, chunked, \
                 one dispatch)",
                bad.len(),
                words.len() / sw,
                &w[..w.len().min(8)]
            ));
        }
    }
    assert!(
        report.is_empty(),
        "gpu chunk: the chunked words are not the one dispatch's: {}",
        report.join("; ")
    );
}

#[test]
fn chunked_march_gpu_equals_one_dispatch() {
    check_equal(false);
}

negative_control!(
    chunked_march_gpu_equals_one_dispatch,
    "the chunked words compared with another sample's one-dispatch words",
    expected = "gpu chunk:",
    check_equal(true)
);

/// The survey's pipelines are shader compiles, the longest wait of every GPU test: a set creates none with itself, and
/// an entry once, when a march first needs it. A chunked march needs the chunked entry and the resolve pass. `eager` is
/// the count of pipelines a new set is expected to hold; the set is a private one on the shared device, so what the
/// other tests have created is not counted.
fn check_lazy_pipelines(eager: usize) {
    let h = harness();
    let p = SurveyPipelines::new(h.device(), &wgsl(), modules(), FastMath::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.created(),
        eager,
        "gpu chunk: pipelines created by SurveyPipelines::new"
    );
    let k = key();
    // One round: a bound no fixture reaches.
    chunked(h, &p, &k, 1_000_000_000);
    assert_eq!(
        p.created(),
        eager + 2,
        "gpu chunk: pipelines created once a chunked march ran"
    );
    chunked(h, &p, &k, 1_000_000_000);
    assert_eq!(
        p.created(),
        eager + 2,
        "gpu chunk: a second chunked march created a pipeline again"
    );
}

#[test]
fn survey_pipelines_create_the_chunked_entry_on_first_use() {
    check_lazy_pipelines(0);
}

negative_control!(
    survey_pipelines_create_the_chunked_entry_on_first_use,
    "the count of a set that creates the word-buffer and chunked entries up front",
    expected = "pipelines created by SurveyPipelines::new",
    check_lazy_pipelines(4)
);

/// A module without the chunked entry refuses a chunked march with an error naming the entry, creating no pipeline: no
/// compile is attempted, so the module's text is not parsed at all. `module` is the control's: a module that has it.
fn check_missing_entry(module: &str) {
    let h = harness();
    let p = SurveyPipelines::new(h.device(), module, modules(), FastMath::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let k = key();
    let (g, slots) = slots(&k);
    let mut s = Survey::new(h.device(), &g, &k, 0, &slots, false).unwrap_or_else(|e| panic!("{e}"));
    s.enable_chunking(h.device(), 100)
        .unwrap_or_else(|e| panic!("{e}"));
    let err = s
        .run_chunked(h.device(), h.queue(), &p, |_| true)
        .expect_err("gpu chunk: a module without the chunked entry ran a chunked march");
    assert!(
        err.0.contains("the module has no"),
        "gpu chunk: the refusal does not name the missing entry: {}",
        err.0
    );
    assert_eq!(
        p.created(),
        0,
        "gpu chunk: pipelines created by a refused chunked march"
    );
}

#[test]
fn a_module_without_the_chunked_entry_refuses_cleanly() {
    check_missing_entry("");
}

negative_control!(
    a_module_without_the_chunked_entry_refuses_cleanly,
    "a module that holds the chunked entry, whose refusal is a compile error",
    expected = "does not name the missing entry",
    check_missing_entry(&format!(
        "fn {}() {{}}",
        engine::flat_grid::SURVEY_CHUNK_ENTRY
    ))
);
