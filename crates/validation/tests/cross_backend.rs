//! The kernel cross-backend check (TASK-M4-27; REQ-VAL-347; R-686, R-690, R-649): the comparison over synthetic records,
//! the read-back at f32 on every input of the fixture, and the measurement gate. No test here needs a GPU, and none
//! asserts a rate on a real backend: those are measurements. Each test registers the control that must make it fail
//! (R-176). Most controls are a record changed before `compare`, so that nothing in the crate carries a switch for them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use engine::contract::fast_math::StageMode;
use engine::decode_dispatch::uniform_words;
use kernel::canon::Canonical;
use kernel::chart::Latent;
use kernel::stage::decode::{DecodeUniforms, DecodeVariant, LatentDefaults, UniformChart};
use validation::cross_backend::{
    backend_of, build_inputs, chart_of, check_read_back, compare, compiled, control_verdict,
    driver_of, listed, os_build, record_cpu, sw_vers_answer, with_points, Batch, Comparison, Count,
    Emits, Group, Inputs, Kind, Listed, PairOutcome, Part, Record, Row, Word, CANON_ENTRY, CPU,
    DOMAIN, LIST, NAME, NOT_EMITTED,
};
use validation::gate::report::Verdict;
use validation::gate::{self, GateConfig, GateSpec};
use validation::gpu::AdapterInfo;
use validation::negative_control;

const ENTRY: &str = "stage_branch_read_latent_defaults";
const N: u32 = 4;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn m01() -> &'static Listed {
    listed("M01_TINY").expect("M01_TINY is on the list")
}

/// A row of `M01_TINY` at the masses `m`, as the written form evaluates it.
fn push_m01(g: &mut Group, input: u32, m: [f32; 2]) {
    let operands = m.map(f32::to_bits);
    let (outcome, bits) = m01().evaluate(&operands).expect("of the first kind");
    let words = [operands.as_slice(), bits.as_slice()].concat();
    g.push(input, None, outcome, &words);
}

fn m01_group() -> Group {
    let mut g = Group {
        entry: ENTRY.to_owned(),
        branch: "M01_TINY".to_owned(),
        kind: Kind::AddMul,
        operands: 2,
        bits: 4,
        rows: Vec::new(),
    };
    for i in 0..N {
        push_m01(&mut g, i, [0.25 + i as f32, 0.5]);
    }
    g
}

fn record(backend: &str, groups: Vec<Group>) -> Record {
    Record {
        commit: "control".to_owned(),
        backend: backend.to_owned(),
        adapter: format!("{backend}: an adapter line"),
        driver: format!("{backend} 1.2.3"),
        fast_math: "setting off; compute compiled off".to_owned(),
        hardware_label: None,
        inputs_hash: "00aa".to_owned(),
        inputs: N,
        canon_operands: Vec::new(),
        groups,
    }
}

fn clean(backend: &str) -> Record {
    record(backend, vec![m01_group()])
}

/// Row `row`'s word `at` in `r`'s first group.
fn word(r: &mut Record, row: usize, at: usize) -> &mut u32 {
    let g = &mut r.groups[0];
    let stride = 3 + g.operands + g.bits;
    &mut g.rows[row * stride + at]
}

/// Sets row `row`'s outcome.
fn set_read(r: &mut Record, row: usize, v: u32) {
    *word(r, row, 2) = v;
}

/// Row `row`'s operand or bit word: `at` counts from the operands.
fn flip(r: &mut Record, row: usize, at: usize) {
    *word(r, row, 3 + at) ^= 1;
}

const BIT_MANTISSA: usize = 2;
const BIT_EXPONENT: usize = 3;

fn none(_: &mut Record) {}

fn standing_word(c: &Comparison, d: &str) -> Word {
    c.standing(d).expect("a standing").word
}

fn check_self() {
    let c = compare(&[clean(CPU), clean("Metal")]).unwrap();
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!(p.rate(), "0 of 4", "a record against itself disagreed");
    assert_eq!(p.outcome, PairOutcome::Pass);
    assert_eq!(control_verdict(&c), Verdict::Pass);
}

#[test]
fn cross_backend_compare_self_reads_zero() {
    check_self();
}

negative_control!(
    cross_backend_compare_self_reads_zero,
    "the assertion is live: a pair that does disagree does not read 0",
    expected = "a record against itself disagreed",
    {
        let mut b = clean("Metal");
        set_read(&mut b, 0, 1);
        let c = compare(&[clean(CPU), b]).unwrap();
        assert_eq!(
            c.pair(CPU, "Metal").unwrap().rate(),
            "0 of 4",
            "a record against itself disagreed"
        );
    }
);

fn check_flipped(strip: fn(&mut Record)) {
    let mut b = clean("Metal");
    set_read(&mut b, 2, 1);
    let mut a = clean(CPU);
    strip(&mut a);
    strip(&mut b);
    let c = compare(&[a, b]).unwrap();
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!(p.rate(), "1 of 4", "the flipped outcome was not counted");
    assert_eq!(p.disagreed, [2], "the flipped input is not the one named");
    assert_eq!(p.outcome, PairOutcome::Unexplained);
    assert!(c
        .markdown(&|i| format!("input {i}"))
        .contains("- input 2\n"));
    assert_eq!(control_verdict(&c), Verdict::Fail);
}

/// One outcome column ignored.
#[cfg(feature = "controls")]
fn blank_outcomes(r: &mut Record) {
    for row in 0..N as usize {
        set_read(r, row, 0);
    }
}

#[test]
fn cross_backend_compare_flipped_reads_one() {
    check_flipped(none);
}

negative_control!(
    cross_backend_compare_flipped_reads_one,
    "a compare that ignores one outcome column",
    expected = "the flipped outcome was not counted",
    check_flipped(blank_outcomes)
);

#[test]
fn cross_backend_compare_refuses_different_inputs() {
    check_refused();
}

fn check_refused() {
    let mut b = clean("Metal");
    b.inputs_hash = "00bb".to_owned();
    let e = compare(&[clean(CPU), b]).expect_err("a pair over different inputs was compared");
    assert!(e.contains("different inputs"), "{e}");
}

negative_control!(
    cross_backend_compare_refuses_different_inputs,
    "the two hashes alike: nothing to refuse",
    expected = "a pair over different inputs was compared",
    {
        let e = compare(&[clean(CPU), clean("Metal")]).map(|_| ());
        e.expect_err("a pair over different inputs was compared");
    }
);

/// Two records of one backend, the second on another driver and failing: the report keys by backend, so it would show
/// the first's standing and hide the second's failure. The set is refused, naming both drivers.
fn check_one_backend_twice(second: &str) {
    let first = clean("Metal");
    let mut other = clean(second);
    other.driver = "Metal 9.9.9".to_owned();
    flip(&mut other, 0, 2);
    for records in [
        [first.clone(), other.clone(), clean(CPU)],
        [first.clone(), clean(CPU), other.clone()],
        [clean(CPU), first.clone(), other.clone()],
    ] {
        let e = compare(&records)
            .map(|_| ())
            .expect_err("two records of one backend were compared");
        assert!(e.contains("Metal: two records"), "{e}");
        assert!(
            e.contains("Metal 1.2.3") && e.contains("Metal 9.9.9"),
            "{e}"
        );
    }
}

#[test]
fn cross_backend_compare_refuses_one_backend_twice() {
    check_one_backend_twice("Metal");
}

negative_control!(
    cross_backend_compare_refuses_one_backend_twice,
    "the second record on another backend: nothing to refuse",
    expected = "two records of one backend were compared",
    check_one_backend_twice("lavapipe")
);

#[test]
fn cross_backend_compare_refuses_rows_that_do_not_line_up() {
    let mut cut = clean("Metal");
    cut.groups[0].rows.pop();
    let e = compare(&[clean(CPU), cut]).unwrap_err();
    assert!(e.contains("cut short"), "{e}");

    let mut shape = clean("Metal");
    shape.groups[0].operands = 1;
    shape.groups[0].bits = 5;
    let e = compare(&[clean(CPU), shape]).unwrap_err();
    assert!(e.contains("different rows"), "{e}");

    // A canon row's operands are the record's; each must be there, its last word the boundary.
    let mut canon = clean(CPU);
    let g = &mut canon.groups[0];
    (g.operands, g.bits) = (0, 1);
    g.rows = vec![1, NOT_EMITTED, 0, 7];
    canon.canon_operands = vec![0; 17];
    let e = compare(std::slice::from_ref(&canon)).unwrap_err();
    assert!(e.contains("no operands"), "{e}");
    canon.canon_operands.push(0);
    compare(&[canon]).expect("the last input's operands are all there");

    // The last row is the one that reaches furthest, not the first.
    let mut two = clean(CPU);
    let g = &mut two.groups[0];
    (g.operands, g.bits) = (0, 1);
    g.rows = vec![0, NOT_EMITTED, 0, 7, 3, NOT_EMITTED, 0, 7];
    two.canon_operands = vec![0; 35];
    let e = compare(&[two]).unwrap_err();
    assert!(e.contains("no operands"), "{e}");
}

negative_control!(
    cross_backend_compare_refuses_rows_that_do_not_line_up,
    "rows that do line up",
    expected = "a row cut short was compared",
    {
        compare(&[clean(CPU), clean("Metal")]).expect_err("a row cut short was compared");
    }
);

/// Level 2, no fork.
fn check_bits(strip: fn(&mut Record)) {
    let mut b = clean("Metal");
    flip(&mut b, 1, 2 + BIT_MANTISSA);
    let mut a = clean(CPU);
    strip(&mut a);
    strip(&mut b);
    let c = compare(&[a, b]).unwrap();
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!(p.rate(), "0 of 4", "bits alone counted as a disagreement");
    assert_eq!(
        standing_word(&c, "Metal"),
        Word::Unverified,
        "differing bits at identical operands did not read unverified"
    );
    assert_eq!(Word::Unverified.text(), "unverified, not supported");
    assert_eq!(p.level_2, 1);
    assert_eq!(p.outcome, PairOutcome::Unexplained, "it read PASS");
    let s = c.standing("Metal").unwrap();
    assert_eq!(
        s.counts.values().map(|c| c.n).sum::<u64>(),
        4,
        "a failing row reached the test, so it counts in N"
    );
}

/// A compare that reads only outcomes.
#[cfg(feature = "controls")]
fn drop_bits(r: &mut Record) {
    let g = &mut r.groups[0];
    let stride = 3 + g.operands + g.bits;
    let keep = 3 + g.operands;
    g.rows = g
        .rows
        .chunks(stride)
        .flat_map(|w| w[..keep].to_vec())
        .collect();
    g.bits = 0;
}

#[test]
fn cross_backend_compare_bits_alone_fail_the_driver() {
    check_bits(none);
}

negative_control!(
    cross_backend_compare_bits_alone_fail_the_driver,
    "a compare that reads only outcomes",
    expected = "differing bits at identical operands did not read unverified",
    check_bits(drop_bits)
);

#[test]
fn cross_backend_compare_a_fork_at_identical_bits_fails() {
    let mut b = clean("Metal");
    set_read(&mut b, 3, 1);
    let c = compare(&[clean(CPU), b]).unwrap();
    let s = c.standing("Metal").unwrap();
    assert_eq!(s.word, Word::Unverified);
    assert_eq!(s.failures[0].level, 3, "a comparison fork reads level 3");
    assert_eq!(c.pair(CPU, "Metal").unwrap().level_3, 1);
}

negative_control!(
    cross_backend_compare_a_fork_at_identical_bits_fails,
    "the fork at differing bits as well: level 2",
    expected = "a comparison fork reads level 3",
    {
        let mut b = clean("Metal");
        set_read(&mut b, 3, 1);
        flip(&mut b, 3, 2 + BIT_MANTISSA);
        let c = compare(&[clean(CPU), b]).unwrap();
        let s = c.standing("Metal").unwrap();
        assert_eq!(s.failures[0].level, 3, "a comparison fork reads level 3");
    }
);

#[test]
fn cross_backend_compare_differing_operands_are_no_evidence() {
    let mut b = clean("Metal");
    for row in 0..N as usize {
        flip(&mut b, row, 0);
        flip(&mut b, row, 2 + BIT_MANTISSA);
        set_read(&mut b, row, 1);
    }
    let c = compare(&[clean(CPU), b]).unwrap();
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(0));
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!(p.level_1, 4);
    assert_eq!(p.rate(), "4 of 4");
    assert_eq!(p.outcome, PairOutcome::Unexplained);
}

negative_control!(
    cross_backend_compare_differing_operands_are_no_evidence,
    "the same bits at identical operands convict",
    expected = "differing operands convicted a driver",
    {
        let mut b = clean("Metal");
        flip(&mut b, 0, 2 + BIT_MANTISSA);
        let c = compare(&[clean(CPU), b]).unwrap();
        assert_ne!(
            standing_word(&c, "Metal"),
            Word::Unverified,
            "differing operands convicted a driver"
        );
    }
);

fn check_wide(refile: fn(&mut Record)) {
    let mut b = clean("Metal");
    flip(&mut b, 0, 2 + BIT_EXPONENT);
    let mut a = clean(CPU);
    refile(&mut a);
    refile(&mut b);
    let c = compare(&[a, b]).unwrap();
    assert_eq!(
        standing_word(&c, "Metal"),
        Word::Unverified,
        "a Wide input differing in its exponent alone did not read unverified"
    );
}

/// A list that files a `Wide` input under `other operation`.
#[cfg(feature = "controls")]
fn as_other(r: &mut Record) {
    r.groups[0].kind = Kind::Other;
}

#[test]
fn cross_backend_compare_a_wide_exponent_alone_fails() {
    check_wide(none);
}

negative_control!(
    cross_backend_compare_a_wide_exponent_alone_fails,
    "a list that files a Wide input under other operation",
    expected = "a Wide input differing in its exponent alone did not read unverified",
    check_wide(as_other)
);

#[test]
fn cross_backend_compare_other_operation_earns_no_word() {
    // An `fma` form, which one driver fuses and another rounds as two operations (R-547): a row of the second kind
    // differing in its bits at identical operands.
    let mut a = clean(CPU);
    a.groups[0].branch = "an fma form".to_owned();
    a.groups[0].kind = Kind::Other;
    let mut b = a.clone();
    b.backend = "Metal".to_owned();
    flip(&mut b, 0, 2 + BIT_MANTISSA);
    let c = compare(&[a, b]).unwrap();
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(0));
    let s = c.standing("Metal").unwrap();
    assert_eq!(s.counts.values().map(|c| c.other).sum::<u64>(), 4);
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!((p.other, p.level_2), (1, 0));
    assert!(c
        .markdown(&|i| format!("{i}"))
        .contains("| an fma form | stage_branch_read_latent_defaults |  | 0 | 0 | 4 | 0 |"));
}

negative_control!(
    cross_backend_compare_other_operation_earns_no_word,
    "the same row filed as the first kind convicts",
    expected = "an other-operation row convicted a driver",
    {
        let mut b = clean("Metal");
        flip(&mut b, 0, 2 + BIT_MANTISSA);
        let c = compare(&[clean(CPU), b]).unwrap();
        assert_ne!(
            standing_word(&c, "Metal"),
            Word::Unverified,
            "an other-operation row convicted a driver"
        );
    }
);

#[test]
fn cross_backend_compare_names_the_driver_that_differs() {
    // Level 2: lavapipe's bits differ from the written form on CPU f32, and Metal's don't.
    let mut l = clean("lavapipe");
    flip(&mut l, 1, 2 + BIT_MANTISSA);
    let c = compare(&[clean(CPU), clean("Metal"), l]).unwrap();
    assert_eq!(standing_word(&c, "lavapipe"), Word::Unverified);
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(4));
    assert_eq!(standing_word(&c, CPU), Word::Arbiter);
    assert_eq!(c.standing("lavapipe").unwrap().failures[0].input, 1);
    assert_eq!(
        c.pair("Metal", "lavapipe").unwrap().outcome,
        PairOutcome::Unexplained
    );
    assert_eq!(c.pair(CPU, "Metal").unwrap().outcome, PairOutcome::Pass);

    // Level 3: the one whose outcome differs.
    let mut m = clean("Metal");
    set_read(&mut m, 2, 1);
    let c = compare(&[clean(CPU), m, clean("lavapipe")]).unwrap();
    assert_eq!(standing_word(&c, "Metal"), Word::Unverified);
    assert_eq!(standing_word(&c, "lavapipe"), Word::NoFailure(4));
}

negative_control!(
    cross_backend_compare_names_the_driver_that_differs,
    "the arbiter's own record moved, so the other driver reads as the one differing",
    expected = "the driver named is not the one that differs",
    {
        let mut cpu = clean(CPU);
        flip(&mut cpu, 1, 2 + BIT_MANTISSA);
        let c = compare(&[cpu, clean("Metal")]).unwrap();
        assert_eq!(
            standing_word(&c, "Metal"),
            Word::NoFailure(4),
            "the driver named is not the one that differs"
        );
    }
);

/// Two GPUs at masses CPU f32's run didn't reach.
fn shared_operands() -> (Record, Record) {
    let mut gpu = m01_group();
    gpu.rows.clear();
    for i in 0..N {
        push_m01(&mut gpu, i, [2.0 + i as f32, 0.75]);
    }
    (
        record("Metal", vec![gpu.clone()]),
        record("lavapipe", vec![gpu]),
    )
}

fn check_arbitrated() {
    let (metal, mut lava) = shared_operands();
    flip(&mut lava, 1, 2 + BIT_MANTISSA);
    let c = compare(&[clean(CPU), metal, lava]).unwrap();
    assert_eq!(
        standing_word(&c, "lavapipe"),
        Word::Unverified,
        "the host's evaluation named no driver"
    );
    let m = c.standing("Metal").unwrap();
    assert_eq!(m.word, Word::NoFailure(0));
    let count = m.counts[&("M01_TINY".to_owned(), ENTRY.to_owned())];
    assert_eq!(
        count,
        Count {
            n: 0,
            level_1: 0,
            other: 0,
            arbitrated: 4,
            arbitrated_failed: 0,
        }
    );
    assert_eq!(c.pair("Metal", "lavapipe").unwrap().level_2, 1);
    let l = c.standing("lavapipe").unwrap();
    assert_eq!(l.failures[0].level, 2);
    let count = l.counts[&("M01_TINY".to_owned(), ENTRY.to_owned())];
    assert_eq!(
        (count.n, count.arbitrated, count.arbitrated_failed),
        (0, 3, 1),
        "a failure off CPU f32's operands is outside N"
    );
}

#[test]
fn cross_backend_compare_shared_operands_go_to_the_host() {
    check_arbitrated();

    // Level 3, at the shared operands: both bits right, one outcome moved.
    let (metal, mut lava) = shared_operands();
    set_read(&mut lava, 2, 1);
    let c = compare(&[clean(CPU), metal, lava]).unwrap();
    assert_eq!(c.standing("lavapipe").unwrap().failures[0].level, 3);
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(0));

    // No CPU f32 record: the host evaluates every shared operand.
    let (metal, mut lava) = shared_operands();
    flip(&mut lava, 0, 2 + BIT_MANTISSA);
    let c = compare(&[metal, lava]).unwrap();
    assert_eq!(standing_word(&c, "lavapipe"), Word::Unverified);
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(0));

    // A branch the list doesn't hold has no written form to evaluate: no evidence.
    let (mut metal, mut lava) = shared_operands();
    metal.groups[0].branch = "not on the list".to_owned();
    lava.groups[0].branch = "not on the list".to_owned();
    flip(&mut lava, 0, 2 + BIT_MANTISSA);
    let c = compare(&[metal, lava]).unwrap();
    assert_eq!(standing_word(&c, "lavapipe"), Word::NoFailure(0));
}

negative_control!(
    cross_backend_compare_shared_operands_go_to_the_host,
    "the operands shared by no second GPU: nothing to arbitrate",
    expected = "the host's evaluation named no driver",
    {
        let (_, mut lava) = shared_operands();
        flip(&mut lava, 1, 2 + BIT_MANTISSA);
        let c = compare(&[clean(CPU), lava]).unwrap();
        assert_eq!(
            standing_word(&c, "lavapipe"),
            Word::Unverified,
            "the host's evaluation named no driver"
        );
    }
);

/// A driver's rows all level 1, its N read through `count`.
fn check_level_1(n_of: fn(&Count) -> u64) {
    let mut b = clean("Metal");
    for row in 0..N as usize {
        flip(&mut b, row, 0);
    }
    let c = compare(&[clean(CPU), b]).unwrap();
    let s = c.standing("Metal").unwrap();
    let n: u64 = s.counts.values().map(n_of).sum();
    assert_eq!(n, 0, "N counted rows that never reached the test");
    assert_eq!(s.word, Word::NoFailure(0));
    assert_eq!(s.word.text(), "no failure in 0");
}

#[test]
fn cross_backend_compare_all_level_1_reads_no_failure_in_zero() {
    check_level_1(|c| c.n);
}

negative_control!(
    cross_backend_compare_all_level_1_reads_no_failure_in_zero,
    "a compare whose N counts all rows",
    expected = "N counted rows that never reached the test",
    check_level_1(|c| c.n + c.level_1 + c.other)
);

#[test]
fn cross_backend_compare_clean_driver_shows_its_counts() {
    let mut other = m01_group();
    other.branch = "pole_v0".to_owned();
    other.kind = Kind::Other;
    (other.operands, other.bits) = (0, 0);
    other.rows = vec![0, NOT_EMITTED, 1];
    let groups = vec![m01_group(), other];
    let mut b = record("Metal", groups.clone());
    flip(&mut b, 3, 0);
    let c = compare(&[record(CPU, groups), b]).unwrap();
    let s = c.standing("Metal").unwrap();
    assert_eq!(s.word, Word::NoFailure(3));
    let at = |b: &str| s.counts[&(b.to_owned(), ENTRY.to_owned())];
    assert_eq!((at("M01_TINY").n, at("M01_TINY").level_1), (3, 1));
    assert_eq!(at("pole_v0").other, 1);
    let text = c.markdown(&|i| format!("input {i}"));
    assert!(text.contains(&format!("| M01_TINY | {ENTRY} | + and × | 3 | 1 | 0 | 0 |")));
    assert!(text.contains(&format!(
        "| pole_v0 | {ENTRY} | other operation | 0 | 0 | 1 | 0 |"
    )));
    assert!(text.contains("### Metal: no failure in 3"));
    assert!(text.ends_with("### CPU f32: the arbiter\n"), "{text}");
    for word in ["verified\n", "supported\n"] {
        assert!(!text.contains(word), "{word}");
    }
}

negative_control!(
    cross_backend_compare_clean_driver_shows_its_counts,
    "a driver with a failure",
    expected = "a clean driver did not read its N",
    {
        let mut b = clean("Metal");
        flip(&mut b, 3, 2 + BIT_MANTISSA);
        let c = compare(&[clean(CPU), b]).unwrap();
        assert_eq!(
            standing_word(&c, "Metal"),
            Word::NoFailure(4),
            "a clean driver did not read its N"
        );
    }
);

#[test]
fn cross_backend_compare_lists_every_pair_and_not_run() {
    let c = compare(&[clean(CPU), clean("Metal"), clean("lavapipe")]).unwrap();
    assert_eq!(c.pairs.len(), 3);
    let text = c.markdown(&|i| format!("input {i}"));
    for pair in [
        "NVIDIA Vulkan / Metal",
        "NVIDIA Vulkan / lavapipe",
        "NVIDIA Vulkan / CPU f32",
    ] {
        assert!(
            text.contains(&format!("| {pair} | not run | not run |")),
            "{pair}"
        );
    }
    assert!(text.contains("| Metal / lavapipe | 0 of 4 |"));
    assert!(
        !text.contains("| Metal / Metal |"),
        "a backend paired with itself"
    );
    assert!(text.contains("### NVIDIA Vulkan: not run"));
    assert!(text.contains(DOMAIN), "the header states the domain");
    assert!(DOMAIN.contains("does not answer the trajectory question"));
    assert_eq!(c.pair("lavapipe", "Metal"), c.pair("Metal", "lavapipe"));
    assert!(c.pair("NVIDIA Vulkan", CPU).is_none());
    assert!(c.standing("NVIDIA Vulkan").is_none());
}

negative_control!(
    cross_backend_compare_lists_every_pair_and_not_run,
    "a record for the backend the row says wasn't run",
    expected = "a backend with a record read not run",
    {
        let c = compare(&[clean(CPU), clean("NVIDIA Vulkan")]).unwrap();
        let text = c.markdown(&|i| format!("input {i}"));
        assert!(
            text.contains("### NVIDIA Vulkan: not run"),
            "a backend with a record read not run"
        );
    }
);

#[test]
fn cross_backend_compare_a_backend_off_the_list_is_listed() {
    let c = compare(&[clean(CPU), clean("Some GPU")]).unwrap();
    let text = c.markdown(&|i| format!("input {i}"));
    assert!(text.contains("| CPU f32 / Some GPU | 0 of 4 |"));
    assert!(text.contains("| Metal / Some GPU | not run |"));
}

negative_control!(
    cross_backend_compare_a_backend_off_the_list_is_listed,
    "a pair that was run",
    expected = "a run pair read not run",
    {
        let c = compare(&[clean(CPU), clean("Metal")]).unwrap();
        let text = c.markdown(&|i| format!("input {i}"));
        assert!(
            text.contains("| Metal / CPU f32 | not run |"),
            "a run pair read not run"
        );
    }
);

#[test]
fn cross_backend_compare_domain_names_its_entry() {
    let mut labelled = clean("NVIDIA Vulkan");
    labelled.hardware_label = Some("possibly faulty hardware".to_owned());
    let c = compare(&[clean(CPU), labelled]).unwrap();
    let s = c.standing("NVIDIA Vulkan").unwrap();
    for part in [
        "the compute stage",
        "setting off",
        ENTRY,
        "NVIDIA Vulkan: an adapter line",
        "driver NVIDIA Vulkan 1.2.3",
        "hardware label: possibly faulty hardware",
    ] {
        assert!(s.domain.contains(part), "{part} is not in {}", s.domain);
    }
    assert!(!c.standing(CPU).unwrap().domain.contains("hardware label"));
    assert_eq!(c.records[0][5], "none");
    assert_eq!(c.records[1][5], "possibly faulty hardware");
}

negative_control!(
    cross_backend_compare_domain_names_its_entry,
    "no hardware label",
    expected = "a standing's domain lost its label",
    {
        let c = compare(&[clean(CPU), clean("NVIDIA Vulkan")]).unwrap();
        assert!(
            c.standing("NVIDIA Vulkan")
                .unwrap()
                .domain
                .contains("hardware label"),
            "a standing's domain lost its label"
        );
    }
);

/// A row whose stage outcome differs while the read-back's words are equal, then `strip`.
fn check_production_only(strip: fn(&mut Record)) {
    let g = |stage: u32| {
        let mut g = m01_group();
        let stride = 9;
        g.rows[stride + 1] = stage;
        g
    };
    let mut a = record(CPU, vec![g(0)]);
    let mut b = record("Metal", vec![g(1)]);
    strip(&mut a);
    strip(&mut b);
    let c = compare(&[a, b]).unwrap();
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!(p.rate(), "1 of 4", "it does not count in the rate");
    assert_eq!(
        (p.level_1, p.level_2, p.level_3),
        (0, 0, 0),
        "a production-only difference took a level"
    );
    assert_eq!(p.production_only, 1);
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(4));
    assert_eq!(p.outcome, PairOutcome::Unexplained);
}

/// A compare that takes the outcome from the stage and the bits from the read-back.
#[cfg(feature = "controls")]
fn stage_as_read(r: &mut Record) {
    let g = &mut r.groups[0];
    for w in g.rows.chunks_mut(9) {
        if w[1] != NOT_EMITTED {
            w[2] = w[1];
        }
    }
}

#[test]
fn cross_backend_compare_production_only_difference() {
    check_production_only(none);
}

negative_control!(
    cross_backend_compare_production_only_difference,
    "a compare taking the outcome from the stage and the bits from the read-back",
    expected = "a production-only difference took a level",
    check_production_only(stage_as_read)
);

#[test]
fn cross_backend_compare_a_row_reached_on_one_side() {
    let mut b = clean("Metal");
    b.groups[0].rows.drain(9..18);
    let c = compare(&[clean(CPU), b]).unwrap();
    let p = c.pair(CPU, "Metal").unwrap();
    assert_eq!((p.rate().as_str(), p.one_side), ("1 of 4", 1));
    assert_eq!(p.disagreed, [1]);
    assert_eq!(p.outcome, PairOutcome::Unexplained);
    assert_eq!((p.level_1, p.level_2, p.level_3), (0, 0, 0));
    assert_eq!(standing_word(&c, "Metal"), Word::NoFailure(3));

    // A branch one record has no group for at all.
    let extra = clean(CPU);
    let mut plain = clean("Metal");
    plain.groups.clear();
    let c = compare(&[extra, plain]).unwrap();
    assert_eq!(c.pair(CPU, "Metal").unwrap().rate(), "4 of 4");
    assert!(c.standing("Metal").unwrap().counts.is_empty());

    // An empty group is a group with no rows.
    let mut empty = clean("Metal");
    empty.groups[0].rows.clear();
    assert!(empty.groups[0].is_empty());
    assert!(!clean(CPU).groups[0].is_empty());
    assert_eq!(clean(CPU).groups[0].len(), 4);
}

negative_control!(
    cross_backend_compare_a_row_reached_on_one_side,
    "both sides reach it",
    expected = "a row reached on one side did not disagree",
    {
        let c = compare(&[clean(CPU), clean("Metal")]).unwrap();
        assert_eq!(
            c.pair(CPU, "Metal").unwrap().one_side,
            1,
            "a row reached on one side did not disagree"
        );
    }
);

#[test]
fn cross_backend_compare_a_row_names_its_source() {
    let row = |stage| Row {
        input: 0,
        stage,
        read_outcome: 0,
        operands: &[],
        bits: &[],
    };
    assert_eq!((row(None).outcome(), row(None).source()), (0, "read-back"));
    assert_eq!(
        (row(Some(1)).outcome(), row(Some(1)).source()),
        (1, "stage")
    );
}

negative_control!(
    cross_backend_compare_a_row_names_its_source,
    "the read-back's outcome taken for the stage's",
    expected = "a stage outcome was not taken",
    assert_eq!(
        Row {
            input: 0,
            stage: None,
            read_outcome: 0,
            operands: &[],
            bits: &[],
        }
        .outcome(),
        1,
        "a stage outcome was not taken"
    )
);

#[test]
fn cross_backend_compare_a_cell_keeps_its_table() {
    let mut r = clean("Metal");
    r.adapter = "adapter: a | backend: b".to_owned();
    let text = compare(&[r]).unwrap().markdown(&|i| format!("{i}"));
    assert!(text.contains("| adapter: a \\| backend: b |"), "{text}");
}

negative_control!(
    cross_backend_compare_a_cell_keeps_its_table,
    "an adapter line with no bar in it",
    expected = "a bar went unescaped",
    {
        let text = compare(&[clean("Metal")])
            .unwrap()
            .markdown(&|i| format!("{i}"));
        assert!(text.contains("\\|"), "a bar went unescaped");
    }
);

#[test]
fn cross_backend_compare_failures_print_with_their_first_input() {
    let mut b = clean("Metal");
    flip(&mut b, 1, 2 + BIT_MANTISSA);
    flip(&mut b, 3, 2 + BIT_MANTISSA);
    let text = compare(&[clean(CPU), b])
        .unwrap()
        .markdown(&|i| format!("input {i}"));
    assert!(
        text.contains(&format!(
            "Failure: level 2, M01_TINY through {ENTRY}: 2 rows, the first input 1."
        )),
        "{text}"
    );
    assert!(text.contains("### Metal: unverified, not supported"));
}

negative_control!(
    cross_backend_compare_failures_print_with_their_first_input,
    "a clean pair",
    expected = "no failure line",
    {
        let text = compare(&[clean(CPU), clean("Metal")])
            .unwrap()
            .markdown(&|i| format!("{i}"));
        assert!(text.contains("Failure: level"), "no failure line");
    }
);

#[test]
fn cross_backend_compare_hex_reads_what_it_wrote() {
    let r = clean("Metal");
    let text = serde_json::to_string(&r).unwrap();
    assert_eq!(serde_json::from_str::<Record>(&text).unwrap(), r);
    assert_eq!(
        serde_json::to_string(&Kind::Other).unwrap(),
        "\"other operation\""
    );
    assert_eq!(Kind::AddMul.word(), "+ and ×");
    assert_eq!(Kind::Other.word(), "other operation");
    let with_rows = |rows: &str| text.replace(r#""rows":""#, &format!(r#""rows":"{rows}"#));
    let e = serde_json::from_str::<Record>(&with_rows("000"))
        .expect_err("hex words not a multiple of eight were read")
        .to_string();
    assert!(e.contains("not a multiple of 8"), "{e}");
    let e = serde_json::from_str::<Record>(&with_rows("0000000z"))
        .expect_err("words that aren't hex were read")
        .to_string();
    assert!(e.contains("not hex"), "{e}");
}

negative_control!(
    cross_backend_compare_hex_reads_what_it_wrote,
    "whole words: nothing to refuse",
    expected = "hex words not a multiple of eight were read",
    {
        let text = serde_json::to_string(&clean("Metal")).unwrap();
        let ok = text.replace(r#""rows":""#, r#""rows":"00000000"#);
        serde_json::from_str::<Record>(&ok)
            .expect_err("hex words not a multiple of eight were read");
    }
);

/// Its list as the module's note reads it: the kinds, one input each.
#[test]
fn cross_backend_compare_the_list_is_the_written_forms() {
    for b in [
        "skip",
        "coincidence",
        "rho_zero",
        "rho_x_zero",
        "rho_y_zero",
        "lambda_signs",
    ] {
        let l = listed(b).unwrap();
        assert!(
            l.canon && l.kind == Kind::AddMul && l.arbiter.is_some(),
            "{b}"
        );
    }
    for b in [
        "M01_TINY",
        "INVARIANT_INFEASIBLE",
        "angle_cross_zero",
        "angle_dot_zero",
        "angle_dot_negative",
    ] {
        let l = listed(b).unwrap();
        assert!(
            !l.canon && l.kind == Kind::AddMul && l.arbiter.is_some(),
            "{b}"
        );
    }
    let mut other = 0;
    for l in LIST.iter().filter(|l| l.kind == Kind::Other) {
        assert!(
            l.arbiter.is_none() && (l.operands, l.bits) == (0, 0),
            "{}",
            l.name
        );
        other += 1;
    }
    assert_eq!(other, 6);
    assert!(listed("sphere_inverse_pole").unwrap().kind == Kind::Other);
    assert!(listed("no such").is_none());
    let names: std::collections::BTreeSet<_> = LIST.iter().map(|l| l.name).collect();
    assert_eq!(names.len(), LIST.len());
}

negative_control!(
    cross_backend_compare_the_list_is_the_written_forms,
    "a branch of the second kind read as the first",
    expected = "the sphere's select is not of the second kind",
    assert!(
        listed("sphere_inverse_pole").unwrap().kind == Kind::AddMul,
        "the sphere's select is not of the second kind"
    )
);

fn canonical(rescaled: bool, clamped: bool) -> Canonical<f32> {
    let ic = kernel::decode::Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        p: [[0.0; 2]; 3],
    };
    Canonical {
        rescaled,
        clamped,
        ..kernel::canon::canonicalise(&ic)
    }
}

#[test]
fn cross_backend_read_back_stage_emissions() {
    let c = canonical(true, false);
    let at = |b: &str, c: &Canonical<f32>| listed(b).unwrap().canon_stage_outcome(c);
    assert_eq!(at("skip", &c), Some(1));
    assert_eq!(at("rho_zero", &c), Some(0));
    let c = canonical(false, true);
    assert_eq!(at("skip", &c), Some(0));
    assert_eq!(at("rho_zero", &c), Some(1));
    // C has no mirror step (R-865): no branch of that name is listed.
    assert!(listed("mirror").is_none());
    assert_eq!(at("coincidence", &c), None);
    assert_eq!(at("rho_x_zero", &c), None);

    // The tag: 0 none; 1 M₀₁; 4 and 5 the construction's; 2 and 3 the energy's.
    let tag = |b: &str, t: u32| listed(b).unwrap().stage_outcome(t);
    let m = "M01_TINY";
    let (i, e, u) = (
        "INVARIANT_INFEASIBLE",
        "ENERGY_INFEASIBLE",
        "ENERGY_UNSCALABLE",
    );
    assert_eq!(
        [0, 1, 2, 3, 4, 5].map(|t| tag(m, t)),
        [0, 1, 0, 0, 0, 0].map(Some)
    );
    assert_eq!(
        [0, 1, 2, 3, 4, 5].map(|t| tag(i, t)),
        [Some(0), None, Some(0), Some(0), Some(1), Some(0)]
    );
    assert_eq!(
        [0, 1, 2, 3, 4, 5].map(|t| tag(e, t)),
        [Some(0), None, Some(1), Some(0), None, None]
    );
    assert_eq!(
        [0, 1, 2, 3, 4, 5].map(|t| tag(u, t)),
        [Some(0), None, Some(0), Some(1), None, None]
    );
    assert_eq!(tag("pole_v0", 0), None);
    assert_eq!(listed("skip").unwrap().stage, Emits::Rescaled);
}

negative_control!(
    cross_backend_read_back_stage_emissions,
    "a tag read as speaking for a later block it masks",
    expected = "a masked block spoke",
    assert_eq!(
        listed("ENERGY_INFEASIBLE").unwrap().stage_outcome(1),
        Some(0),
        "a masked block spoke"
    )
);

#[test]
fn cross_backend_read_back_a_branch_not_reached_is_not_read() {
    let l = m01();
    let mut words = vec![0; l.at + 4 + l.operands + l.bits];
    assert_eq!(l.read(&words), None);
    words[l.at] = 1;
    assert!(l.read(&words).is_some());
    words[l.at] = 2;
    assert_eq!(l.read(&words), None);
    let other = listed("pole_v0").unwrap();
    assert_eq!(other.evaluate(&[]), None);
}

negative_control!(
    cross_backend_read_back_a_branch_not_reached_is_not_read,
    "a present word raised",
    expected = "a raised present word was not read",
    {
        let l = m01();
        let mut words = vec![0; l.at + 4 + l.operands + l.bits];
        words[l.at] = 1;
        assert_eq!(l.read(&words), None, "a raised present word was not read");
    }
);

#[test]
fn cross_backend_read_back_arbiters_evaluate_their_own_form() {
    // Each decode input against its written form, at a value either side of its test.
    let eval = |b: &str, ops: &[f32]| {
        let bits: Vec<u32> = ops.iter().map(|x| x.to_bits()).collect();
        listed(b).unwrap().evaluate(&bits).unwrap().0
    };
    assert_eq!(eval("M01_TINY", &[0.25, 0.25]), 0);
    assert_eq!(eval("M01_TINY", &[0.0, 0.0]), 1);
    assert_eq!(eval("INVARIANT_INFEASIBLE", &[1.0, 1.0]), 0);
    assert_eq!(eval("INVARIANT_INFEASIBLE", &[1.0, 2.0]), 1);
    // The seed is no branch under R-934: R-82's two seed reads left the list.
    assert!(listed("seed_z_alpha").is_none() && listed("seed_nu").is_none());
}

negative_control!(
    cross_backend_read_back_arbiters_evaluate_their_own_form,
    "M₀₁ not tiny",
    expected = "the tag read raised",
    {
        let bits = [0.25f32.to_bits(), 0.25f32.to_bits()];
        let (outcome, _) = m01().evaluate(&bits).unwrap();
        assert_eq!(outcome, 1, "the tag read raised");
    }
);

/// The fixture, CPU f32's record of it, once per test process.
fn cpu_record() -> &'static Record {
    static RECORD: std::sync::OnceLock<Record> = std::sync::OnceLock::new();
    RECORD.get_or_init(|| {
        let inputs = Inputs::load(root()).expect("the fixture");
        record_cpu(&inputs, "test").expect("CPU f32's run")
    })
}

#[test]
fn cross_backend_read_back_on_every_input_of_the_fixture() {
    let r = cpu_record();
    let checked = check_read_back(r).unwrap();
    assert!(checked as u32 >= r.inputs, "{checked} rows");
    assert_eq!(r.backend, CPU);
    assert!(r.groups.iter().any(|g| g.entry == CANON_ENTRY));
    // Every branch reached somewhere, and each entry the batches run named.
    for l in LIST {
        assert!(
            r.groups.iter().any(|g| g.branch == l.name),
            "{} has no row",
            l.name
        );
    }
    for g in &r.groups {
        assert!(g.entry.starts_with("stage_branch_read_"), "{}", g.entry);
    }
    // M01_TINY runs on every decode input, and each row is its own input's.
    let inputs = Inputs::load(root()).expect("the fixture");
    let mut seen: Vec<u32> = r
        .groups
        .iter()
        .filter(|g| g.branch == "M01_TINY")
        .flat_map(|g| (0..g.len()).map(|n| g.row(n, &r.canon_operands).input))
        .collect();
    seen.sort_unstable();
    let decode = inputs.canon.len() as u32..r.inputs;
    assert_eq!(seen, decode.collect::<Vec<_>>(), "a row is not its input's");
}

/// One group's rows with operand 0 taken from operand 1: a read-back that emits an operand from the wrong body.
#[cfg(feature = "controls")]
fn wrong_body(r: &mut Record) {
    let g = r
        .groups
        .iter_mut()
        .find(|g| g.branch == "M01_TINY")
        .expect("M01_TINY's rows");
    let stride = 3 + g.operands + g.bits;
    for w in g.rows.chunks_mut(stride) {
        w[3] = w[4].wrapping_add(1);
    }
}

negative_control!(
    cross_backend_read_back_on_every_input_of_the_fixture,
    "a read-back that emits one operand from the wrong body",
    expected = "is not its emitted bits",
    {
        let mut r = cpu_record().clone();
        wrong_body(&mut r);
        check_read_back(&r).unwrap();
    }
);

#[test]
fn cross_backend_read_back_a_stage_mismatch_is_named() {
    let mut r = clean(CPU);
    assert_eq!(check_read_back(&r), Ok(4));
    *word(&mut r, 2, 1) = 1;
    let e = check_read_back(&r).unwrap_err();
    assert!(e.contains("is not the stage's 1"), "{e}");
    assert!(e.contains("input 2"), "{e}");

    let mut r = clean(CPU);
    set_read(&mut r, 1, 1);
    assert!(check_read_back(&r).is_err(), "an outcome moved read clean");

    let mut r = clean(CPU);
    r.groups[0].branch = "not on the list".to_owned();
    assert!(check_read_back(&r)
        .unwrap_err()
        .contains("is not on the list"));

    let mut r = clean(CPU);
    r.groups[0].kind = Kind::Other;
    r.groups[0].branch = "pole_v0".to_owned();
    assert_eq!(check_read_back(&r), Ok(4));
}

negative_control!(
    cross_backend_read_back_a_stage_mismatch_is_named,
    "a stage word agreeing with the read-back",
    expected = "a mismatch read clean",
    {
        let mut r = clean(CPU);
        *word(&mut r, 2, 1) = 0;
        check_read_back(&r).expect_err("a mismatch read clean");
    }
);

/// A small fixture.
fn small_inputs() -> Inputs {
    let ic = kernel::decode::Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        p: [[0.0; 2]; 3],
    };
    Inputs {
        canon: vec![ic, ic],
        parts: vec![Part {
            name: "two".to_owned(),
            count: 2,
        }],
        batches: vec![
            Batch {
                entry: "e".to_owned(),
                label: "l".to_owned(),
                uniform: vec![0; 24],
                e_star: None,
                points: 1,
            },
            Batch {
                entry: "f".to_owned(),
                label: "m".to_owned(),
                uniform: vec![0; 24],
                e_star: Some(1),
                points: 2,
            },
        ],
        points: vec![[1, 2], [3, 4], [5, 6]],
    }
}

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fixtures/gates").join(NAME)).unwrap();
    dir
}

#[test]
fn cross_backend_compare_inputs_round_trip_and_name_themselves() {
    let dir = scratch("inputs");
    let i = small_inputs();
    assert_eq!(i.len(), 5);
    assert!(!i.is_empty());
    i.write(&dir).unwrap();
    let back = Inputs::load(&dir).unwrap();
    assert_eq!(back, i);
    assert_eq!(back.hash(), i.hash());
    assert_eq!(i.name(0), "canon two 0");
    assert_eq!(i.name(1), "canon two 1");
    assert_eq!(i.name(2), "e l batch 0 point 0");
    assert_eq!(i.name(3), "f m batch 1 point 0");
    assert_eq!(i.name(4), "f m batch 1 point 1");
    assert_eq!(i.name(5), "input 5");
    assert!(Inputs {
        canon: Vec::new(),
        parts: Vec::new(),
        batches: Vec::new(),
        points: Vec::new(),
    }
    .is_empty());
}

negative_control!(
    cross_backend_compare_inputs_round_trip_and_name_themselves,
    "a name off by one",
    expected = "the second part's name",
    assert_eq!(
        small_inputs().name(2),
        "canon two 2",
        "the second part's name"
    )
);

#[test]
fn cross_backend_compare_the_hash_moves_with_every_field() {
    let base = small_inputs();
    let hash = base.hash();
    let moved = |f: fn(&mut Inputs)| {
        let mut i = small_inputs();
        f(&mut i);
        assert_ne!(i.hash(), hash);
    };
    moved(|i| i.canon[0].m[0] = 0.3);
    moved(|i| i.canon[1].p[2][1] = 0.1);
    moved(|i| i.points[2][1] = 7);
    moved(|i| i.batches[1].e_star = None);
    moved(|i| i.batches[1].e_star = Some(2));
    moved(|i| i.batches[0].e_star = Some(0));
    moved(|i| i.batches[0].uniform[3] = 1);
    moved(|i| i.batches[0].entry = "g".to_owned());
    moved(|i| {
        i.batches[0].points = 2;
        i.batches[1].points = 1;
    });
}

negative_control!(
    cross_backend_compare_the_hash_moves_with_every_field,
    "the same inputs",
    expected = "the hash did not move",
    assert_ne!(
        small_inputs().hash(),
        small_inputs().hash(),
        "the hash did not move"
    )
);

/// The fixture is what the builders give, bit for bit, on every platform: the builders and the decodes they call reach
/// no platform maths call (`kernel::Real`'s f64 and f32 methods are the pinned library's or the kernel's own).
fn check_fixture(inputs: &Inputs) {
    let held = Inputs::load(root()).expect("the fixture");
    assert_eq!(
        held.hash(),
        inputs.hash(),
        "the fixture is not what the builders give"
    );
}

#[test]
fn cross_backend_read_back_fixture_is_the_builders() {
    check_fixture(&build_inputs());
}

negative_control!(
    cross_backend_read_back_fixture_is_the_builders,
    "one state of the builders' moved",
    expected = "the fixture is not what the builders give",
    {
        let mut inputs = build_inputs();
        inputs.canon[7].m[0] += 0.125;
        check_fixture(&inputs);
    }
);

/// A batch with its bits left out: what the builders give on every platform.
fn batch_shape(b: &Batch) -> (String, String, usize, bool, usize) {
    (
        b.entry.clone(),
        b.label.clone(),
        b.uniform.len(),
        b.e_star.is_some(),
        b.points,
    )
}

/// The fixture has the builders' shape: the same runs of states and the same batches.
fn check_fixture_shape(inputs: &Inputs) {
    let held = Inputs::load(root()).expect("the fixture");
    let shape = |i: &Inputs| i.batches.iter().map(batch_shape).collect::<Vec<_>>();
    assert_eq!(held.parts, inputs.parts);
    assert_eq!(held.canon.len(), inputs.canon.len());
    assert_eq!(held.points.len(), inputs.points.len());
    assert!(
        shape(&held) == shape(inputs),
        "the fixture's batches are not the builders'"
    );
}

#[test]
fn cross_backend_read_back_fixture_has_the_builders_shape() {
    check_fixture_shape(&build_inputs());
}

negative_control!(
    cross_backend_read_back_fixture_has_the_builders_shape,
    "a batch of the builders' grown by a point",
    expected = "the fixture's batches are not the builders'",
    {
        let mut inputs = build_inputs();
        inputs.batches[0].points += 1;
        check_fixture_shape(&inputs);
    }
);

#[test]
fn cross_backend_read_back_adapter_names_its_slot() {
    let info = |name: &str, backend| AdapterInfo {
        name: name.to_owned(),
        driver: String::new(),
        driver_info: String::new(),
        backend,
    };
    use wgpu::Backend::{Metal, Vulkan};
    assert_eq!(backend_of(&info("Apple M2", Metal)), "Metal");
    assert_eq!(backend_of(&info("llvmpipe (LLVM 19)", Vulkan)), "lavapipe");
    assert_eq!(
        backend_of(&info("NVIDIA GeForce x", Vulkan)),
        "NVIDIA Vulkan"
    );
    assert_eq!(backend_of(&info("GeForce x", Vulkan)), "NVIDIA Vulkan");
    assert_eq!(backend_of(&info("RTX x", Vulkan)), "NVIDIA Vulkan");
    assert_eq!(backend_of(&info("Other", Vulkan)), "Other");
    // The named slots are Vulkan's: another API on that adapter keeps its adapter's name.
    use wgpu::Backend::{Dx12, Gl};
    let geforce = "NVIDIA GeForce x";
    assert_eq!(backend_of(&info(geforce, Dx12)), geforce);
    assert_eq!(
        backend_of(&info("llvmpipe (LLVM 19)", Gl)),
        "llvmpipe (LLVM 19)"
    );
}

fn check_driver(blank: &str) {
    let info = |driver: &str, driver_info: &str| AdapterInfo {
        name: "Apple M2".to_owned(),
        driver: driver.to_owned(),
        driver_info: driver_info.to_owned(),
        backend: wgpu::Backend::Metal,
    };
    let os = || Some("macOS 1.0 (A1)".to_owned());
    assert_eq!(driver_of(&info("Mesa", "25.2"), os()), "Mesa 25.2");
    assert_eq!(driver_of(&info("", "25.2"), os()), "25.2");
    assert_eq!(driver_of(&info("Mesa", ""), None), "Mesa");
    let stood_in = driver_of(&info(blank, ""), os());
    assert!(
        stood_in.starts_with("macOS 1.0 (A1)"),
        "a blank driver took no OS build: {stood_in}"
    );
    assert_eq!(
        driver_of(&info("", ""), None),
        "not reported by the adapter"
    );
}

#[test]
fn cross_backend_read_back_a_blank_driver_takes_the_os_build() {
    check_driver("");
}

negative_control!(
    cross_backend_read_back_a_blank_driver_takes_the_os_build,
    "an adapter that reports a driver",
    expected = "a blank driver took no OS build",
    check_driver("Mesa")
);

fn check_os_build(want: bool) {
    assert_eq!(
        os_build().map(|b| b.starts_with("macOS ") && b.ends_with(')')),
        want.then_some(true),
        "the machine's OS build is not as this platform gives it"
    );
}

#[test]
fn cross_backend_read_back_os_build_is_macos_alone() {
    check_os_build(cfg!(target_os = "macos"));
}

negative_control!(
    cross_backend_read_back_os_build_is_macos_alone,
    "the other platform's answer",
    expected = "the machine's OS build is not as this platform gives it",
    check_os_build(!cfg!(target_os = "macos"))
);

#[test]
fn cross_backend_read_back_sw_vers_answers_only_on_success() {
    assert_eq!(
        sw_vers_answer(false, b"Usage: sw_vers\n"),
        None,
        "a failing run's usage became an answer"
    );
    assert_eq!(
        sw_vers_answer(true, b" 27.0.1\n").as_deref(),
        Some("27.0.1")
    );
    assert_eq!(sw_vers_answer(true, b" \n"), None, "nothing is no answer");
    assert_eq!(sw_vers_answer(false, b""), None);
}

negative_control!(
    cross_backend_read_back_sw_vers_answers_only_on_success,
    "a run that failed, read as one that succeeded",
    expected = "a failing run's usage became an answer",
    assert_eq!(
        sw_vers_answer(true, b"Usage: sw_vers\n"),
        None,
        "a failing run's usage became an answer"
    )
);

fn check_compiled(canon: StageMode) {
    let modes = [
        ("stage_decode_latent_defaults".to_owned(), StageMode::Off),
        ("stage_branch_read_canon".to_owned(), canon),
    ];
    assert_eq!(
        compiled(&modes),
        "compute compiled off",
        "a mode was not off"
    );
}

#[test]
fn cross_backend_read_back_compiled_names_any_entry_not_off() {
    check_compiled(StageMode::Off);
    assert_eq!(compiled(&[]), "compute compiled off");
    let on = [("stage_branch_read_canon".to_owned(), StageMode::On)];
    assert_eq!(
        compiled(&on),
        "compiled otherwise: stage_branch_read_canon: On"
    );
}

negative_control!(
    cross_backend_read_back_compiled_names_any_entry_not_off,
    "canon's read-back compiled on",
    expected = "a mode was not off",
    check_compiled(StageMode::On)
);

fn check_angle_kind(branch: &str) {
    let l = listed(branch).expect("on the list");
    assert_eq!(l.kind, Kind::AddMul, "{branch} is not of the first kind");
    assert_eq!(l.operands, 4);
    // ρ̃ = (2, 3), λ̃ = (5, −7): the cross 2·(−7) − 3·5 = −29, the dot 2·5 + 3·(−7) = −11.
    let operands = [2.0f32, 3.0, 5.0, -7.0].map(f32::to_bits);
    let (outcome, bits) = l.evaluate(&operands).expect("an arbiter");
    let (want_outcome, want) = match branch {
        "angle_cross_zero" => (0, -29.0f32),
        "angle_dot_zero" => (0, -11.0),
        _ => (1, -11.0),
    };
    assert_eq!((outcome, bits), (want_outcome, vec![want.to_bits()]));
}

/// R-690: a kind is read on the expression's own operands, and `rho_angle`'s are `+`, `−` and `×` on the emitted `ρ̃`, `λ̃`.
/// #393's select stays `other operation`, by the task's name.
#[test]
fn cross_backend_read_back_rho_angle_is_of_the_first_kind() {
    for branch in ["angle_cross_zero", "angle_dot_zero", "angle_dot_negative"] {
        check_angle_kind(branch);
    }
    assert_eq!(listed("sphere_inverse_pole").unwrap().kind, Kind::Other);
}

negative_control!(
    cross_backend_read_back_rho_angle_is_of_the_first_kind,
    "a branch of the other kind",
    expected = "is not of the first kind",
    check_angle_kind("sphere_inverse_pole")
);

negative_control!(
    cross_backend_read_back_adapter_names_its_slot,
    "an unknown adapter taken for lavapipe",
    expected = "the unknown adapter kept its name",
    assert_eq!(
        "lavapipe",
        backend_of(&AdapterInfo {
            name: "Other".to_owned(),
            driver: String::new(),
            driver_info: String::new(),
            backend: wgpu::Backend::Vulkan,
        }),
        "the unknown adapter kept its name"
    )
);

const MEASURED: &str = r#"{ "gate": "m", "inputs": ["a.json"],
    "measurement": { "requirement": "REQ-VAL-347", "ruling": "R-649" } }"#;

fn check_loads(text: &str) {
    let spec = GateSpec::parse(text).expect("the measurement did not load");
    let GateSpec::Measurement(m) = spec else {
        panic!("not a measurement");
    };
    assert_eq!(m.gate, "m");
    assert_eq!(m.measurement.ruling, "R-649");
    assert_eq!(m.measurement.requirement, "REQ-VAL-347");
}

#[test]
fn measurement_gate_loads_and_lists() {
    check_loads(MEASURED);
    let GateSpec::Measurement(held) = gate::spec(root(), NAME).unwrap() else {
        panic!("the gate is not a measurement");
    };
    assert_eq!(held.gate, NAME);
    gate::list(root()).unwrap();
    gate::run(root(), NAME, &scratch("run").join("out")).unwrap();
    let e = gate::config(root(), NAME).unwrap_err();
    assert!(e.contains("has no threshold"), "{e}");
    let e = GateConfig::parse(MEASURED).unwrap_err();
    assert!(e.contains("has no threshold"), "{e}");
}

negative_control!(
    measurement_gate_loads_and_lists,
    "a measurement naming no source",
    expected = "the measurement did not load",
    check_loads(&MEASURED.replace("REQ-VAL-347", ""))
);

#[test]
fn measurement_gate_with_a_threshold_is_refused() {
    check_both(r#""threshold": { "value": 1.0, "status": "confirmed" }, "#);
    check_both(r#""min_regions": { "value": 1 }, "#);
    check_both(r#""randomise_bound": { "value": null, "population": "in_ball" }, "#);
    let e = GateSpec::parse(
        r#"{ "gate": "m", "inputs": [], "measurement": { "requirement": "REQ-VAL-347", "ruling": "R-649" } }"#,
    )
    .unwrap_err();
    assert!(e.contains("no inputs"), "{e}");
    let e = GateSpec::parse(r#"{ "gate": "m", "inputs": ["a"] }"#).unwrap_err();
    assert!(e.contains("missing field `threshold`"), "{e}");
}

fn check_both(field: &str) {
    let text = MEASURED.replacen("\"inputs\"", &format!("{field}\"inputs\""), 1);
    let e = match GateSpec::parse(&text) {
        Err(e) => e,
        Ok(_) => panic!("a measurement with a threshold loaded"),
    };
    assert!(e.contains("a measurement names no threshold"), "{e}");
}

negative_control!(
    measurement_gate_with_a_threshold_is_refused,
    "no field beside the measurement",
    expected = "a measurement with a threshold loaded",
    check_both("")
);

/// A scratch workspace holding the control `name` with `expected` set to `expected`.
fn with_control(dir: &Path, expected: &str) {
    let gate_dir = dir.join("fixtures/gates").join(NAME);
    let mut control: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            root()
                .join("fixtures/gates")
                .join(NAME)
                .join("control-flipped.json"),
        )
        .unwrap(),
    )
    .unwrap();
    control["expected"] = expected.into();
    std::fs::write(gate_dir.join("c.json"), control.to_string()).unwrap();
    std::fs::write(
        gate_dir.join("gate.json"),
        format!(
            r#"{{ "gate": "{NAME}", "inputs": ["c.json"],
                 "measurement": {{ "requirement": "REQ-VAL-347", "ruling": "R-649" }} }}"#
        ),
    )
    .unwrap();
}

fn check_off_expected(expected: &str) {
    let dir = scratch("control");
    with_control(&dir, expected);
    let e = gate::run(&dir, NAME, &dir.join("out")).expect_err("the gate passed");
    assert!(e.contains("c.json gave fail"), "{e}");
}

#[test]
fn measurement_gate_a_control_off_its_expected_fails() {
    check_off_expected("pass");
    let dir = scratch("control-ok");
    with_control(&dir, "fail");
    gate::run(&dir, NAME, &dir.join("out")).expect("a control on its expected");
    assert!(dir.join("out").join(NAME).join("c.json.md").exists());
}

negative_control!(
    measurement_gate_a_control_off_its_expected_fails,
    "the control on its expected",
    expected = "the gate passed",
    check_off_expected("fail")
);

#[test]
fn measurement_gate_a_control_not_reading_as_it_says_is_refused() {
    let dir = scratch("reads");
    with_control(&dir, "refused");
    let path = dir.join("fixtures/gates").join(NAME).join("c.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["reads"] = serde_json::json!(["words the report doesn't hold"]);
    std::fs::write(&path, v.to_string()).unwrap();
    gate::run(&dir, NAME, &dir.join("out")).expect("the control is refused, as it expects");
}

negative_control!(
    measurement_gate_a_control_not_reading_as_it_says_is_refused,
    "the words the report does hold",
    expected = "c.json gave fail",
    {
        let dir = scratch("reads-control");
        with_control(&dir, "refused");
        gate::run(&dir, NAME, &dir.join("out")).unwrap();
    }
);

/// `--compare` over records disagreeing on every input, at the worst rate, `after` run on them.
fn check_compare_cannot_fail(after: fn(&[Record]) -> Result<(), String>) {
    let dir = scratch("compare");
    let inputs = small_inputs();
    inputs.write(&dir).unwrap();
    let stamp = |r: &mut Record| {
        r.inputs_hash = inputs.hash();
        r.inputs = inputs.len() as u32;
    };
    let mut a = clean(CPU);
    let mut b = clean("Metal");
    stamp(&mut a);
    stamp(&mut b);
    for row in 0..N as usize {
        set_read(&mut b, row, 1);
        flip(&mut b, row, 2 + BIT_MANTISSA);
    }
    let write = |name: &str, r: &Record| {
        let path = dir.join(name);
        std::fs::write(&path, serde_json::to_string(r).unwrap()).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (x, y) = (write("a.json", &a), write("b.json", &b));
    let args = ["--compare", x.as_str(), y.as_str()];
    gate::run_flags(&dir, NAME, &args).expect("a record under --compare failed the gate");
    after(&[a, b]).expect("a record under --compare failed the gate");
    let text = std::fs::read_to_string(dir.join("fixtures/gates").join(NAME).join("comparison.md"))
        .unwrap();
    assert!(text.contains("4 of 5"), "{text}");
    assert!(
        text.contains("### Metal: unverified, not supported"),
        "{text}"
    );
    assert!(text.contains("- canon two 0\n"), "{text}");
}

#[test]
fn measurement_gate_a_record_under_compare_cannot_fail() {
    check_compare_cannot_fail(|_| Ok(()));
}

negative_control!(
    measurement_gate_a_record_under_compare_cannot_fail,
    "a compare that judges a record against 0",
    expected = "a record under --compare failed the gate",
    check_compare_cannot_fail(|records| match compare(records) {
        Ok(c) if control_verdict(&c) == Verdict::Pass => Ok(()),
        _ => Err("over 0".to_owned()),
    })
);

/// `--compare` on a record whose hash is `hash`, against the fixture.
fn check_off_fixture(hash: fn(&Inputs) -> String) {
    let dir = scratch("off");
    let inputs = small_inputs();
    inputs.write(&dir).unwrap();
    let mut r = clean(CPU);
    r.inputs_hash = hash(&inputs);
    let path = dir.join("a.json");
    std::fs::write(&path, serde_json::to_string(&r).unwrap()).unwrap();
    let e = gate::run_flags(&dir, NAME, &["--compare", path.to_str().unwrap()])
        .expect_err("a record off the fixture was compared");
    assert!(e.contains("not the fixture's"), "{e}");
}

#[test]
fn measurement_gate_compare_refuses_records_off_the_fixture() {
    check_off_fixture(|_| "00aa".to_owned());
}

negative_control!(
    measurement_gate_compare_refuses_records_off_the_fixture,
    "a record on the fixture",
    expected = "a record off the fixture was compared",
    check_off_fixture(Inputs::hash)
);

fn check_flag_refused(root: &Path, args: &[&str], reads: &str) {
    let e = gate::run_flags(root, NAME, args).expect_err("the flags were not refused");
    assert!(e.contains(reads), "{e}");
}

#[test]
fn measurement_gate_flags_are_refused_where_they_are_not_its_own() {
    for args in [
        vec!["--compare"],
        vec!["--replay", "x"],
        vec!["--replay-state", "x"],
        vec!["--nothing"],
    ] {
        check_flag_refused(root(), &args, "unrecognised flags");
    }
    let args = ["--record", "x.json", "--nothing"];
    check_flag_refused(root(), &args, "--record: unrecognised flags");
    let e = gate::run_flags(root(), "rate-delta", &["--record", "x"]).unwrap_err();
    assert!(e.contains("not a measurement gate"), "{e}");
}

negative_control!(
    measurement_gate_flags_are_refused_where_they_are_not_its_own,
    "flags it does take",
    expected = "the flags were not refused",
    check_flag_refused(&scratch("flags"), &["--write-inputs"], "")
);

/// A scratch workspace with the small fixture, at a commit.
fn committed() -> (PathBuf, Inputs) {
    let dir = scratch("record");
    let inputs = small_inputs();
    inputs.write(&dir).unwrap();
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=x",
            "-c",
            "user.email=x@x",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    ] {
        let git = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .status()
            .unwrap();
        assert!(git.success());
    }
    (dir, inputs)
}

fn check_record(flags: &[&str], label: Option<&str>) {
    let (dir, inputs) = committed();
    let file = dir.join("out.json");
    let args = [&["--record", file.to_str().unwrap()], flags].concat();
    gate::run_flags(&dir, NAME, &args).expect("--record");
    let r: Record = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(r.backend, CPU);
    assert_eq!(r.hardware_label.as_deref(), label, "the label was not kept");
    assert_eq!(r.commit.len(), 40, "{}", r.commit);
    assert_eq!((r.inputs_hash, r.inputs), (inputs.hash(), 5));
    assert_eq!(r.canon_operands.len(), 2 * 9);
    assert!(r.groups.iter().all(|g| g.entry == CANON_ENTRY));
}

#[test]
fn measurement_gate_a_record_keeps_its_label() {
    check_record(&["--cpu-f32"], None);
    check_record(&["--cpu-f32", "--hardware-label", "a card"], Some("a card"));
    check_record(&["--hardware-label", "a card", "--cpu-f32"], Some("a card"));
    // No GPU flag: the adapter's run, which a scratch workspace has no kernel for.
    let (dir, _) = committed();
    for flags in [vec![], vec!["--hardware-label", "a card"]] {
        let file = dir.join("out.json");
        let args = [&["--record", file.to_str().unwrap()], flags.as_slice()].concat();
        let e = gate::run_flags(&dir, NAME, &args).unwrap_err();
        assert!(!e.contains("unrecognised"), "{e}");
    }
    let e = gate::run_flags(
        root(),
        NAME,
        &["--record", "/nowhere/at/all.json", "--cpu-f32"],
    );
    assert!(e.is_err());
}

negative_control!(
    measurement_gate_a_record_keeps_its_label,
    "the label asked for, none given",
    expected = "the label was not kept",
    check_record(&["--cpu-f32"], Some("a card"))
);

#[test]
fn measurement_gate_a_workspace_with_no_commit_records_nothing() {
    let dir = scratch("no-commit");
    small_inputs().write(&dir).unwrap();
    // A directory under no repository: `CARGO_TARGET_TMPDIR` may sit in one, so its `.git` is a file that points nowhere.
    std::fs::write(dir.join(".git"), "gitdir: /nowhere\n").unwrap();
    let e = gate::run_flags(&dir, NAME, &["--record", "x.json", "--cpu-f32"])
        .expect_err("a record was keyed by no commit");
    assert!(e.contains("git rev-parse"), "{e}");
}

negative_control!(
    measurement_gate_a_workspace_with_no_commit_records_nothing,
    "a workspace at a commit",
    expected = "a record was keyed by no commit",
    {
        let (dir, _) = committed();
        let file = dir.join("out.json");
        let args = ["--record", file.to_str().unwrap(), "--cpu-f32"];
        gate::run_flags(&dir, NAME, &args).expect_err("a record was keyed by no commit");
    }
);

fn gate_binary(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_gate"))
        .arg("--root")
        .arg(root())
        .args(args)
        .output()
        .expect("the gate binary")
}

fn check_binary_refuses(args: &[&str]) {
    let out = gate_binary(args);
    assert!(!out.status.success(), "the binary took {args:?}");
    let e = String::from_utf8_lossy(&out.stderr);
    assert!(e.contains("unrecognised"), "{e}");
}

#[test]
fn measurement_gate_the_binary_takes_a_name_then_its_flags() {
    let out = gate_binary(&["--list"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("measurement"), "{text}");
    let bad = gate_binary(&[NAME, "--nothing"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unrecognised flags"));
    check_binary_refuses(&["--nothing", "--write-inputs"]);
}

negative_control!(
    measurement_gate_the_binary_takes_a_name_then_its_flags,
    "words the binary does take",
    expected = "the binary took",
    check_binary_refuses(&["--list"])
);

/// A batch of `chart` over nothing, to read back.
fn batch_of(chart: &Latent<f32>) -> Batch {
    let u = DecodeUniforms {
        chart: chart.uniform(),
        ..Default::default()
    };
    Batch {
        entry: LatentDefaults::ENTRY.to_owned(),
        label: "a chart".to_owned(),
        uniform: uniform_words(&u)[..24].to_vec(),
        e_star: None,
        points: 0,
    }
}

fn check_chart_round_trips(z: fn(usize) -> f32) {
    let chart = Latent {
        z0: core::array::from_fn(z),
        q1: core::array::from_fn(|i| 2.0 + i as f32),
        q2: core::array::from_fn(|i| 3.0 + i as f32),
    };
    let back: Latent<f32> = chart_of(&batch_of(&chart));
    assert_eq!(
        (back.z0, back.q1, back.q2),
        (chart.z0, chart.q1, chart.q2),
        "a chart did not round-trip"
    );
}

#[test]
fn cross_backend_read_back_a_chart_round_trips_its_uniform() {
    check_chart_round_trips(|i| 1.0 + i as f32);
}

negative_control!(
    cross_backend_read_back_a_chart_round_trips_its_uniform,
    "a chart that is not equal to itself",
    expected = "a chart did not round-trip",
    check_chart_round_trips(|_| f32::NAN)
);

fn check_points(want: [f32; 2]) {
    let mut i = small_inputs();
    i.points = vec![[1.0f32, 2.0], [3.0, 4.0], [5.0, 6.0]]
        .into_iter()
        .map(|p| p.map(f32::to_bits))
        .collect();
    let held = with_points(&i);
    assert_eq!(held.len(), 2);
    assert_eq!(
        (held[0].0, held[0].2.as_slice()),
        (0, [[1.0, 2.0]].as_slice())
    );
    assert_eq!(held[1].0, 1);
    assert_eq!(held[1].2[1], want, "a later batch's points are not its own");
}

#[test]
fn cross_backend_read_back_each_batch_takes_its_points() {
    check_points([5.0, 6.0]);
}

negative_control!(
    cross_backend_read_back_each_batch_takes_its_points,
    "the first batch's point",
    expected = "a later batch's points are not its own",
    check_points([1.0, 2.0])
);

fn check_written_inputs(args: &[&str]) {
    let dir = scratch("write-inputs");
    gate::run_flags(&dir, NAME, args).expect("--write-inputs");
    let held = Inputs::load(&dir).expect("the inputs were not written");
    assert_eq!(held.hash(), build_inputs().hash());
}

#[test]
fn measurement_gate_write_inputs_writes_the_builders() {
    check_written_inputs(&["--write-inputs"]);
}

negative_control!(
    measurement_gate_write_inputs_writes_the_builders,
    "a flag that is not it",
    expected = "--write-inputs",
    check_written_inputs(&["--write"])
);

fn check_no_workspace(run: fn(&Path) -> Result<(), String>, dir: &Path) {
    run(dir).expect_err("a workspace with no gates read clean");
}

#[test]
fn measurement_gate_a_workspace_with_no_gate_files_fails() {
    let dir = scratch("no-gates");
    check_no_workspace(gate::list, &dir);
    check_no_workspace(|d| gate::run_all(d, &d.join("out")), &dir);
}

negative_control!(
    measurement_gate_a_workspace_with_no_gate_files_fails,
    "the workspace that has them",
    expected = "a workspace with no gates read clean",
    check_no_workspace(gate::list, root())
);

/// The compare gate on random records and the fixture's rows.
mod compare_model {
    use std::collections::{BTreeMap, BTreeSet, HashMap};
    use std::path::Path;

    use kernel::stage::branch_read::BranchVariant;
    use kernel::stage::decode as stage;
    use kernel::stage::decode::{
        BurrauDefaults, BurrauThetaDeltaMDefaults, BurrauThetaKDefaults, BurrauThetaLzDefaults,
        EuclidPlaneDefaults, InvariantLEDefaults, InvariantLKDefaults, LatentDefaults,
        LatentStickBreaking, MassSimplexDefaults, MixedMu1AlphaDefaults, ShapeSphereDefaults,
    };
    use validation::cross_backend::{
        chart_of, compare, listed, record_cpu, with_points, Comparison, Group, Inputs, Kind,
        Listed, PairOutcome, Record, Word, BACKENDS, CPU, DOMAIN, NAME,
    };
    use validation::decode_f32_eps::SplitMix;
    use validation::negative_control;

    const ENTRY: &str = "stage_branch_read_latent_defaults";
    const HASH: &str = "qa";

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    fn m01() -> &'static Listed {
        listed("M01_TINY").expect("M01_TINY is on the list")
    }

    fn pole() -> &'static Listed {
        listed("pole_rho_ratio").expect("pole_rho_ratio is on the list")
    }

    fn empty(l: &Listed) -> Group {
        Group {
            entry: ENTRY.to_owned(),
            branch: l.name.to_owned(),
            kind: l.kind,
            operands: l.operands,
            bits: l.bits,
            rows: Vec::new(),
        }
    }

    fn record(backend: &str, inputs: u32, groups: Vec<Group>) -> Record {
        Record {
            commit: "qa".to_owned(),
            backend: backend.to_owned(),
            adapter: format!("{backend}: adapter"),
            driver: format!("{backend} 1.0"),
            fast_math: "setting off; compute compiled off".to_owned(),
            hardware_label: None,
            inputs_hash: HASH.to_owned(),
            inputs,
            canon_operands: Vec::new(),
            groups,
        }
    }

    fn operands_at(i: u32) -> [u32; 2] {
        [0.25 + i as f32 / 16.0, 0.5].map(f32::to_bits)
    }

    // ── The rate counts inputs ───────────────────────────────────────────────────────────────────────────────────────

    /// Two branches on each of 4 inputs; on `b`, input 1's two rows flipped, and input 3's first.
    fn two_rows_each() -> (Record, Record) {
        let build = |flips: &[(u32, usize)], backend: &str| {
            let (mut first, mut second) = (empty(m01()), empty(pole()));
            for i in 0..4 {
                let ops = operands_at(i);
                let (outcome, bits) = m01().evaluate(&ops).unwrap();
                let flip = |k: usize| u32::from(flips.contains(&(i, k)));
                first.push(i, None, outcome ^ flip(0), &[ops.to_vec(), bits].concat());
                second.push(i, None, flip(1), &[]);
            }
            record(backend, 4, vec![first, second])
        };
        (build(&[], CPU), build(&[(1, 0), (1, 1), (3, 0)], "Metal"))
    }

    fn check_rate(rate: fn(&Record, &Record) -> String) {
        let (a, b) = two_rows_each();
        assert_eq!(rate(&a, &b), "2 of 4", "the rate does not count inputs");
    }

    #[test]
    fn qa_rate_counts_inputs_not_rows() {
        check_rate(|a, b| {
            compare(&[a.clone(), b.clone()])
                .unwrap()
                .pair(CPU, "Metal")
                .unwrap()
                .rate()
        });
    }

    negative_control!(
        qa_rate_counts_inputs_not_rows,
        "a rate over rows",
        expected = "the rate does not count inputs",
        check_rate(|a, b| {
            let rows =
                |r: &Record| -> Vec<u32> { r.groups.iter().flat_map(|g| g.rows.clone()).collect() };
            let differing = rows(a)
                .iter()
                .zip(rows(b))
                .filter(|(x, y)| **x != *y)
                .count();
            format!("{differing} of 8")
        })
    );

    // ── A model of the statement, on random records ──────────────────────────────────────────────────────────────────

    /// What a driver does to one input's `M01_TINY` row.
    #[derive(Clone, Copy, PartialEq)]
    enum Move {
        Clean,
        /// Operands of its own: upstream.
        Upstream,
        /// Operands another GPU may share, its bits and outcome the written form's.
        Shared,
        /// The same, its bits off the written form.
        SharedBits,
        /// The same, its outcome off the written form.
        SharedOutcome,
        /// CPU f32's operands, its bits off.
        Bits,
        /// CPU f32's operands and bits, its outcome off.
        Outcome,
        /// Only the stage's outcome off.
        Stage,
        /// No row.
        Dropped,
    }

    const MOVES: [Move; 9] = [
        Move::Clean,
        Move::Upstream,
        Move::Shared,
        Move::SharedBits,
        Move::SharedOutcome,
        Move::Bits,
        Move::Outcome,
        Move::Stage,
        Move::Dropped,
    ];

    fn pick(rng: &mut SplitMix) -> Move {
        // Mostly clean, so that a driver with no failure occurs.
        if rng.uniform(0.0, 1.0) < 0.8 {
            Move::Clean
        } else {
            MOVES[(rng.uniform(0.0, MOVES.len() as f32) as usize).min(MOVES.len() - 1)]
        }
    }

    fn gpu_record(backend: &str, moves: &[Move], poles: &[u32]) -> Record {
        let (mut first, mut second) = (empty(m01()), empty(pole()));
        for (i, mv) in (0u32..).zip(moves) {
            second.push(i, None, poles[i as usize], &[]);
            let ops = match mv {
                Move::Upstream => {
                    [0.125f32 + i as f32 / 64.0, 0.75 + backend.len() as f32].map(f32::to_bits)
                }
                Move::Shared | Move::SharedBits | Move::SharedOutcome => {
                    [0.125f32 + i as f32 / 64.0, 0.625].map(f32::to_bits)
                }
                _ => operands_at(i),
            };
            let (outcome, mut bits) = m01().evaluate(&ops).unwrap();
            let mut read = outcome;
            let mut on_stage = outcome;
            match mv {
                Move::Bits | Move::SharedBits => bits[0] ^= 1,
                Move::Outcome | Move::SharedOutcome => read ^= 1,
                Move::Stage => on_stage ^= 1,
                _ => {}
            }
            if *mv != Move::Dropped {
                first.push(i, Some(on_stage), read, &[ops.to_vec(), bits].concat());
            }
        }
        record(backend, moves.len() as u32, vec![first, second])
    }

    /// The row of `branch` at `input` in `r`, as `(stage, read, operands, bits)`.
    type Seen = (Option<u32>, u32, Vec<u32>, Vec<u32>);

    fn seen(r: &Record, branch: &str, input: u32) -> Option<Seen> {
        let g = r.groups.iter().find(|g| g.branch == branch)?;
        (0..g.len())
            .map(|n| g.row(n, &r.canon_operands))
            .find(|row| row.input == input)
            .map(|row| {
                (
                    row.stage,
                    row.read_outcome,
                    row.operands.to_vec(),
                    row.bits.to_vec(),
                )
            })
    }

    /// What the statement and the task's notes give a driver: `(failed, n, level_1, other)`. N counts `+ and ×` evaluations
    /// with operands bit-identical to CPU f32's; `count_all` is the control's, a compare whose N counts all rows.
    fn model_driver(
        me: &Record,
        cpu: Option<&Record>,
        others: &[&Record],
        inputs: u32,
        count_all: bool,
    ) -> (bool, u64, u64, u64) {
        let (mut failed, mut n, mut level_1, mut other) = (false, 0, 0, 0);
        for i in 0..inputs {
            other += u64::from(seen(me, pole().name, i).is_some());
            let Some((_, read, ops, bits)) = seen(me, m01().name, i) else {
                continue;
            };
            n += u64::from(count_all);
            let arbiter = cpu.and_then(|c| seen(c, m01().name, i));
            if let Some((_, c_read, _, c_bits)) = arbiter.filter(|c| c.2 == ops) {
                failed |= bits != c_bits || read != c_read;
                n += u64::from(!count_all);
            } else if others
                .iter()
                .any(|o| seen(o, m01().name, i).is_some_and(|s| s.2 == ops))
            {
                let (outcome, written) = m01().evaluate(&ops).unwrap();
                failed |= bits != written || read != outcome;
            } else {
                level_1 += 1;
            }
        }
        (failed, n, level_1, other)
    }

    /// The inputs the statement says disagree: a row's outcome is the stage's where it emits one, otherwise the read-back's.
    fn model_disagreed(a: &Record, b: &Record, inputs: u32) -> Vec<u32> {
        let outcome = |s: Option<Seen>| s.map(|s| s.0.unwrap_or(s.1));
        (0..inputs)
            .filter(|&i| {
                [m01().name, pole().name]
                    .iter()
                    .any(|l| outcome(seen(a, l, i)) != outcome(seen(b, l, i)))
            })
            .collect()
    }

    fn words_of(c: &Comparison) -> BTreeMap<String, Word> {
        c.standings
            .iter()
            .map(|s| (s.driver.clone(), s.word))
            .collect()
    }

    fn rates_of(c: &Comparison) -> BTreeMap<BTreeSet<String>, (Vec<u32>, PairOutcome)> {
        c.pairs
            .iter()
            .map(|p| {
                (
                    BTreeSet::from([p.a.clone(), p.b.clone()]),
                    (p.disagreed.clone(), p.outcome),
                )
            })
            .collect()
    }

    fn check_model(count_all: bool) {
        const INPUTS: u32 = 8;
        let mut rng = SplitMix::new(0x0347);
        let (mut failed_seen, mut clean_seen, mut pass_seen) = (0, 0, 0);
        for case in 0..1500 {
            let cpu_moves = vec![Move::Clean; INPUTS as usize];
            let moves =
                |rng: &mut SplitMix| -> Vec<Move> { (0..INPUTS).map(|_| pick(rng)).collect() };
            let (m_moves, l_moves) = (moves(&mut rng), moves(&mut rng));
            let poles = |rng: &mut SplitMix| -> Vec<u32> {
                (0..INPUTS)
                    .map(|_| u32::from(rng.uniform(0.0, 1.0) < 0.05))
                    .collect()
            };
            let base = vec![0; INPUTS as usize];
            let c = gpu_record(CPU, &cpu_moves, &base);
            let m = gpu_record("Metal", &m_moves, &poles(&mut rng));
            let l = gpu_record("lavapipe", &l_moves, &poles(&mut rng));
            let with_cpu = case % 4 != 0;
            let records: Vec<Record> = if with_cpu {
                vec![c.clone(), m.clone(), l.clone()]
            } else {
                vec![m.clone(), l.clone()]
            };
            let got = compare(&records).expect("the records are alike");
            let arbiter = with_cpu.then_some(&c);
            let drivers = [(&m, &l), (&l, &m)];
            let mut unverified = BTreeSet::new();
            for (me, other) in drivers {
                let (failed, n, level_1, others) =
                    model_driver(me, arbiter, &[other], INPUTS, count_all);
                let s = got.standing(&me.backend).unwrap();
                let want = if failed {
                    unverified.insert(me.backend.clone());
                    failed_seen += 1;
                    Word::Unverified
                } else {
                    clean_seen += 1;
                    Word::NoFailure(n)
                };
                assert_eq!(s.word, want, "case {case}: {}'s word", me.backend);
                let count: u64 = s.counts.values().map(|c| c.n).sum();
                assert_eq!(count, n, "case {case}: {}'s N", me.backend);
                let upstream: u64 = s.counts.values().map(|c| c.level_1).sum();
                assert_eq!(upstream, level_1, "case {case}: {}'s level 1", me.backend);
                let beside: u64 = s.counts.values().map(|c| c.other).sum();
                assert_eq!(beside, others, "case {case}: {}'s other count", me.backend);
            }
            for pair in records
                .iter()
                .enumerate()
                .flat_map(|(k, a)| records[k + 1..].iter().map(move |b| (a, b)))
            {
                let (a, b) = pair;
                let p = got.pair(&a.backend, &b.backend).unwrap();
                let want = model_disagreed(a, b, INPUTS);
                assert_eq!(
                    p.rate(),
                    format!("{} of {INPUTS}", want.len()),
                    "case {case}: {} / {}",
                    a.backend,
                    b.backend
                );
                assert_eq!(p.disagreed, want, "case {case}");
                let pass = want.is_empty()
                    && !unverified.contains(&a.backend)
                    && !unverified.contains(&b.backend);
                pass_seen += u32::from(pass);
                let outcome = if pass {
                    PairOutcome::Pass
                } else {
                    PairOutcome::Unexplained
                };
                assert_eq!(
                    p.outcome, outcome,
                    "case {case}: {} / {}",
                    a.backend, b.backend
                );
            }
            // The order the records are given in changes nothing.
            let mut turned = records.clone();
            turned.reverse();
            let back = compare(&turned).unwrap();
            assert_eq!(
                words_of(&back),
                words_of(&got),
                "case {case}: the words moved"
            );
            assert_eq!(
                rates_of(&back),
                rates_of(&got),
                "case {case}: the rates moved"
            );
        }
        // The model reached each reading, so none of it is vacuous.
        assert!(failed_seen > 100 && clean_seen > 100 && pass_seen > 100);
    }

    #[test]
    fn qa_compare_is_the_statement_on_random_records() {
        check_model(false);
    }

    negative_control!(
        qa_compare_is_the_statement_on_random_records,
        "a model whose N counts all rows, not those at CPU f32's operands",
        expected = "'s word",
        check_model(true)
    );

    /// The row of `M01_TINY` at input 0 of `moves`-built records: the two GPUs' readings from one [`Move`] each.
    fn one_input(cpu: Option<Move>, metal: Move, lavapipe: Move) -> Vec<Record> {
        let row = |name: &str, m: Move| gpu_record(name, &[m], &[0]);
        let mut records: Vec<Record> = cpu.iter().map(|m| row(CPU, *m)).collect();
        records.push(row("Metal", metal));
        records.push(row("lavapipe", lavapipe));
        records
    }

    fn check_neither_reached(rows: &[Record]) {
        let c = compare(rows).unwrap();
        let p = c.pair("Metal", "lavapipe").unwrap();
        assert_eq!(
            (p.rate().as_str(), p.one_side),
            ("0 of 1", 0),
            "a row neither of the pair reached counted against the pair"
        );
        assert_eq!(p.outcome, PairOutcome::Pass);
    }

    /// "An input disagrees if any of its rows' outcomes does": a row only a third record holds is no row of this pair's.
    #[test]
    fn qa_a_row_neither_of_a_pair_reached_is_no_disagreement() {
        check_neither_reached(&one_input(Some(Move::Clean), Move::Dropped, Move::Dropped));
    }

    negative_control!(
        qa_a_row_neither_of_a_pair_reached_is_no_disagreement,
        "a row one of the pair reached",
        expected = "a row neither of the pair reached counted against the pair",
        check_neither_reached(&one_input(Some(Move::Clean), Move::Clean, Move::Dropped))
    );

    fn check_n_off_cpu(metal: Move, lavapipe: Move) {
        let rows = one_input(Some(Move::Clean), metal, lavapipe);
        let c = compare(&rows).unwrap();
        let s = c.standing("lavapipe").unwrap();
        let n: u64 = s.counts.values().map(|c| c.n).sum();
        assert_eq!(
            n, 0,
            "N counted an evaluation whose operands are not CPU f32's"
        );
    }

    /// N counts "only evaluations of kind + and × with operands bit-identical to CPU f32's" (REQ-VAL-347): a row the host
    /// arbitrates, at operands CPU f32's run didn't produce, is outside it whether it agrees or fails.
    #[test]
    fn qa_n_holds_no_row_off_cpu_operands() {
        check_n_off_cpu(Move::Shared, Move::Shared);
        check_n_off_cpu(Move::Shared, Move::SharedBits);
        check_n_off_cpu(Move::Shared, Move::SharedOutcome);
    }

    negative_control!(
        qa_n_holds_no_row_off_cpu_operands,
        "a row at CPU f32's operands",
        expected = "N counted an evaluation whose operands are not CPU f32's",
        check_n_off_cpu(Move::Clean, Move::Clean)
    );

    // ── The words ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Fails where `text` claims a driver verified or supported: "never verified or supported" (REQ-VAL-347).
    fn check_no_claim(text: &str) {
        let rest = text
            .to_lowercase()
            .replace("unverified, not supported", "")
            .replace("driver unverified", "");
        for word in ["verified", "supported", "certified", "passes"] {
            assert!(!rest.contains(word), "the report claims `{word}`");
        }
    }

    /// A report with each reading in it: Metal fails, lavapipe has none, NVIDIA has no record.
    fn synthetic_report() -> String {
        let (a, b) = two_rows_each();
        let mut c = a.clone();
        c.backend = "lavapipe".to_owned();
        compare(&[a, b, c])
            .unwrap()
            .markdown(&|i| format!("input {i}"))
    }

    #[test]
    fn qa_report_never_claims_verified_or_supported() {
        let text = synthetic_report();
        assert!(text.contains("unverified, not supported"));
        assert!(text.contains("no failure in"));
        assert!(text.contains("not run"));
        check_no_claim(&text);
    }

    negative_control!(
        qa_report_never_claims_verified_or_supported,
        "a report that calls a clean driver verified",
        expected = "the report claims `verified`",
        check_no_claim(&synthetic_report().replace("no failure in", "verified in"))
    );

    // ── The real fixture's rows ──────────────────────────────────────────────────────────────────────────────────────

    fn cpu_record() -> &'static (Inputs, Record) {
        static RECORD: std::sync::OnceLock<(Inputs, Record)> = std::sync::OnceLock::new();
        RECORD.get_or_init(|| {
            let inputs = Inputs::load(root()).expect("the fixture");
            let r = record_cpu(&inputs, "qa").expect("CPU f32's run");
            (inputs, r)
        })
    }

    /// CPU f32's record as a driver's.
    fn as_driver(r: &Record) -> Record {
        let mut d = r.clone();
        d.backend = "Metal".to_owned();
        d
    }

    fn rows_of(r: &Record, kind: Kind) -> u64 {
        let rows = r.groups.iter().filter(|g| g.kind == kind);
        rows.map(|g| g.len() as u64).sum()
    }

    fn group_mut<'a>(r: &'a mut Record, entry: &str, branch: &str) -> &'a mut Group {
        r.groups
            .iter_mut()
            .find(|g| g.entry == entry && g.branch == branch)
            .expect("the group")
    }

    fn check_counts(total: fn(&Record) -> u64) {
        let (inputs, cpu) = cpu_record();
        let c = compare(&[cpu.clone(), as_driver(cpu)]).unwrap();
        let p = c.pair(CPU, "Metal").unwrap();
        assert_eq!(p.rate(), format!("0 of {}", inputs.len()));
        assert_eq!(p.outcome, PairOutcome::Pass);
        let s = c.standing("Metal").unwrap();
        assert_eq!(
            s.word,
            Word::NoFailure(total(cpu)),
            "N is not the first kind's rows"
        );
        let other: u64 = s.counts.values().map(|c| c.other).sum();
        assert_eq!(other, rows_of(cpu, Kind::Other));
        assert_eq!(s.counts.len(), cpu.groups.len(), "a group has no count");
    }

    #[test]
    fn qa_real_rows_against_themselves_read_zero_of_the_inputs() {
        check_counts(|r| rows_of(r, Kind::AddMul));
    }

    negative_control!(
        qa_real_rows_against_themselves_read_zero_of_the_inputs,
        "a compare whose N counts all rows",
        expected = "N is not the first kind's rows",
        check_counts(|r| rows_of(r, Kind::AddMul) + rows_of(r, Kind::Other))
    );

    const BURRAU: &str = "stage_branch_read_burrau_defaults";

    /// The seed is no branch under R-934, so `seed_nu`'s two-sum rows are gone; the exact row on the Burrau entry used here
    /// is `angle_dot_negative`, whose bit word is the dot `ρ̃₀λ̃₀ + ρ̃₁λ̃₁` as rounded: that word one ulp off with its sign
    /// and zero-ness unchanged is what a driver that contracts the sum into an fma gives, a difference of bits at identical
    /// operands with the outcome unmoved. Returns the row's input; no change where `rewrite` is false.
    fn fold_error_term(d: &mut Record, rewrite: bool) -> u32 {
        let g = group_mut(d, BURRAU, FOLDED);
        let stride = 3 + g.operands + g.bits;
        let at = (0..g.len())
            .find(|n| {
                let w = g.rows[n * stride + stride - 1];
                w & 0x7fff_ffff > 1 && w & 0x7f80_0000 != 0x7f80_0000
            })
            .expect("a row whose dot is a nonzero finite float");
        if rewrite {
            g.rows[at * stride + stride - 1] ^= 1;
        }
        g.rows[at * stride]
    }

    /// The exact branch [`fold_error_term`] rewrites.
    const FOLDED: &str = "angle_dot_negative";

    fn check_folded(rewrite: bool) {
        let (_, cpu) = cpu_record();
        let mut d = as_driver(cpu);
        let input = fold_error_term(&mut d, rewrite);
        let c = compare(&[cpu.clone(), d]).unwrap();
        let p = c.pair(CPU, "Metal").unwrap();
        assert!(p.disagreed.is_empty(), "a rewrite that moves no outcome");
        let s = c.standing("Metal").unwrap();
        assert_eq!(s.word, Word::Unverified, "the bits alone did not fail it");
        assert_eq!(p.outcome, PairOutcome::Unexplained);
        assert_eq!(p.level_2, 1);
        assert_eq!(s.failures.len(), 1);
        let f = &s.failures[0];
        assert_eq!(
            (f.branch.as_str(), f.entry.as_str(), f.level, f.input),
            (FOLDED, BURRAU, 2, input)
        );
        assert!(!c.markdown(&|i| format!("input {i}")).contains(
            "| Metal / CPU f32 | 0 of 236346 | 0.000e0 | 0 | 1 | 0 | 0 | 0 | 0 | PASS |"
        ));
    }

    #[test]
    fn qa_real_rows_a_folded_error_term_fails_the_driver() {
        check_folded(true);
    }

    negative_control!(
        qa_real_rows_a_folded_error_term_fails_the_driver,
        "no rewrite",
        expected = "the bits alone did not fail it",
        check_folded(false)
    );

    /// An operand of canon's input `k` moved: the words every canon row of that input shares.
    fn move_canon_operand(d: &mut Record, k: usize) {
        d.canon_operands[k * kernel::stage::branch_read::CANON_OPERANDS + 3] ^= 1;
    }

    fn check_upstream(moved: fn(&mut Record, usize)) {
        let (_, cpu) = cpu_record();
        let mut d = as_driver(cpu);
        moved(&mut d, 7);
        let c = compare(&[cpu.clone(), d]).unwrap();
        let p = c.pair(CPU, "Metal").unwrap();
        // Canon's six branches: skip, coincidence, rho_zero, rho_x_zero, rho_y_zero and lambda_signs, the signs of λ̃ that
        // choose the encode's case of β, decided in C since the mirror branch went with C's mirror step (TASK-M2-57).
        let canon_rows = 6;
        assert_eq!(
            p.level_1, canon_rows,
            "canon's rows don't share their operands"
        );
        assert_eq!(p.level_2, 0);
        assert_eq!(
            c.standing("Metal").unwrap().word,
            Word::NoFailure(rows_of(cpu, Kind::AddMul) - canon_rows),
            "an upstream difference moved N or the word"
        );
    }

    #[test]
    fn qa_real_rows_an_upstream_operand_is_no_evidence() {
        check_upstream(move_canon_operand);
    }

    negative_control!(
        qa_real_rows_an_upstream_operand_is_no_evidence,
        "no operand moved",
        expected = "canon's rows don't share their operands",
        check_upstream(|_, _| {})
    );

    /// The row's stage word of `skip`, canon's input `k`, flipped.
    fn flip_skip_stage(d: &mut Record, k: usize) {
        let g = group_mut(d, kernel_canon_entry(), "skip");
        let stride = 3 + g.operands + g.bits;
        g.rows[k * stride + 1] ^= 1;
    }

    fn kernel_canon_entry() -> &'static str {
        validation::cross_backend::CANON_ENTRY
    }

    fn check_production_only(flip: fn(&mut Record, usize)) {
        let (inputs, cpu) = cpu_record();
        let mut d = as_driver(cpu);
        flip(&mut d, 7);
        let c = compare(&[cpu.clone(), d]).unwrap();
        let p = c.pair(CPU, "Metal").unwrap();
        assert_eq!(p.disagreed, [7], "the stage's outcome is not in the rate");
        assert_eq!(p.production_only, 1);
        assert_eq!((p.level_1, p.level_2, p.level_3), (0, 0, 0));
        assert_eq!(p.outcome, PairOutcome::Unexplained);
        assert!(matches!(
            c.standing("Metal").unwrap().word,
            Word::NoFailure(_)
        ));
        assert!(inputs.name(7).starts_with("canon "), "{}", inputs.name(7));
    }

    #[test]
    fn qa_real_rows_a_stage_difference_is_production_only() {
        check_production_only(flip_skip_stage);
    }

    negative_control!(
        qa_real_rows_a_stage_difference_is_production_only,
        "no stage word moved",
        expected = "the stage's outcome is not in the rate",
        check_production_only(|_, _| {})
    );

    // ── Every tag reaches a record ───────────────────────────────────────────────────────────────────────────────────

    /// `(read entry, input, tag)` of every decode sample of `V` in the fixture, from the production stage's source at f32.
    fn tags<V: BranchVariant>(inputs: &Inputs, out: &mut Vec<(String, u32, u32)>) {
        let mut at = inputs.canon.len() as u32;
        for (_, b, uv) in with_points(inputs) {
            if b.entry == V::ENTRY {
                let chart = chart_of::<V::Chart>(b);
                let e = b.e_star.map(f32::from_bits);
                let read = b.entry.replacen("stage_decode_", "stage_branch_read_", 1);
                for (k, p) in uv.iter().enumerate() {
                    let s = stage::sample_with::<V::Chart, V::Links, f32>(&chart, p[0], p[1], e);
                    out.push((read.clone(), at + k as u32, stage::tag(s.degenerate)));
                }
            }
            at += b.points as u32;
        }
    }

    fn all_tags(inputs: &Inputs) -> Vec<(String, u32, u32)> {
        let mut out = Vec::with_capacity(inputs.points.len());
        tags::<LatentDefaults>(inputs, &mut out);
        tags::<LatentStickBreaking>(inputs, &mut out);
        tags::<InvariantLEDefaults>(inputs, &mut out);
        tags::<InvariantLKDefaults>(inputs, &mut out);
        tags::<MassSimplexDefaults>(inputs, &mut out);
        tags::<BurrauDefaults>(inputs, &mut out);
        tags::<EuclidPlaneDefaults>(inputs, &mut out);
        tags::<MixedMu1AlphaDefaults>(inputs, &mut out);
        tags::<BurrauThetaKDefaults>(inputs, &mut out);
        tags::<BurrauThetaLzDefaults>(inputs, &mut out);
        tags::<BurrauThetaDeltaMDefaults>(inputs, &mut out);
        tags::<ShapeSphereDefaults>(inputs, &mut out);
        out
    }

    /// The branch a tag word raises, by its name in the decoder's tag list: the tag the stage emits must be a row of it.
    fn branch_of(tag: u32) -> Option<&'static str> {
        use kernel::decode::degenerate::Degenerate as D;
        match stage::untag(tag).expect("a tag the stage writes") {
            Some(D::M01Tiny) => Some("M01_TINY"),
            Some(D::EnergyInfeasible) => Some("ENERGY_INFEASIBLE"),
            Some(D::EnergyUnscalable) => Some("ENERGY_UNSCALABLE"),
            Some(D::InvariantInfeasible) => Some("INVARIANT_INFEASIBLE"),
            Some(D::NoQualifyingSeed) | None => None,
        }
    }

    fn check_tags_reach(r: &Record, inputs: &Inputs) {
        let mut held: HashMap<(&str, &str), HashMap<u32, Option<u32>>> = HashMap::new();
        for g in r
            .groups
            .iter()
            .filter(|g| g.kind == Kind::AddMul || g.branch.starts_with("ENERGY"))
        {
            let rows = (0..g.len()).map(|n| g.row(n, &r.canon_operands));
            held.insert(
                (&g.entry, &g.branch),
                rows.map(|row| (row.input, row.stage)).collect(),
            );
        }
        let (mut raised, mut unlisted) = (0u64, 0u64);
        for (entry, input, tag) in all_tags(inputs) {
            unlisted += u64::from(tag == 5);
            let Some(branch) = branch_of(tag) else {
                continue;
            };
            raised += 1;
            let row = held
                .get(&(entry.as_str(), branch))
                .and_then(|rows| rows.get(&input));
            assert_eq!(
            row,
            Some(&Some(1)),
            "tag {tag} on input {input} through {entry} is not a row of {branch}: a tag the record does not hold"
        );
        }
        assert!(raised > 0);
        println!("{raised} tags raised; {unlisted} of NO_QUALIFYING_SEED, which the task's list does not name");
    }

    #[test]
    fn qa_every_tag_the_stage_raises_is_a_row() {
        let (inputs, r) = cpu_record();
        check_tags_reach(r, inputs);
    }

    negative_control!(
        qa_every_tag_the_stage_raises_is_a_row,
        "a record with a branch's rows left out",
        expected = "a tag the record does not hold",
        {
            let (inputs, r) = cpu_record();
            let mut cut = r.clone();
            cut.groups.retain(|g| g.branch != "INVARIANT_INFEASIBLE");
            check_tags_reach(&cut, inputs);
        }
    );

    // ── The committed report ─────────────────────────────────────────────────────────────────────────────────────────

    fn comparison_md() -> String {
        std::fs::read_to_string(
            root()
                .join("fixtures/gates")
                .join(NAME)
                .join("comparison.md"),
        )
        .expect("comparison.md is committed")
    }

    /// A table's cells, a `\|` inside a cell kept.
    fn cells(line: &str) -> Vec<String> {
        line.replace("\\|", "¦")
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.replace('¦', "|"))
            .collect()
    }

    /// The data rows of the table under `heading`.
    fn table(text: &str, heading: &str) -> Vec<Vec<String>> {
        let at = text.find(heading).expect("the heading");
        text[at..]
            .lines()
            .skip_while(|l| !l.starts_with('|'))
            .take_while(|l| l.starts_with('|'))
            .skip(2)
            .map(cells)
            .collect()
    }

    /// `name`'s standing line, `### name: …`.
    fn standing_line<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        let head = format!("### {name}: ");
        text.lines()
            .filter_map(|l| l.strip_prefix(head.as_str()))
            .find(|l| !l.contains(" of "))
    }

    fn check_report(text: &str, inputs: &Inputs) {
        assert!(
            text.contains(&format!("hash `{}`", inputs.hash())),
            "the report is not over the committed inputs"
        );
        assert!(text.contains(DOMAIN), "the header is not the domain");
        let recorded: Vec<String> = table(text, "## Records")
            .iter()
            .map(|r| r[0].trim().to_owned())
            .collect();
        for needed in ["Metal", "lavapipe", CPU] {
            assert!(recorded.iter().any(|r| r == needed), "no {needed} record");
        }
        // Every backend pair, once, and "not run" exactly where a record is missing.
        let rows = table(text, "## Disagreement rate, per backend pair");
        let mut want = BTreeSet::new();
        for (i, a) in BACKENDS.iter().enumerate() {
            for b in &BACKENDS[i + 1..] {
                want.insert(format!("{a} / {b}"));
            }
        }
        let got: BTreeSet<String> = rows.iter().map(|r| r[0].trim().to_owned()).collect();
        assert_eq!(got, want, "not every backend pair is listed");
        assert_eq!(rows.len(), want.len());
        for r in &rows {
            let name = r[0].trim();
            let ran = name.split(" / ").all(|b| recorded.iter().any(|x| x == b));
            let rate = r[1].trim();
            if !ran {
                assert_eq!(rate, "not run", "{name}");
                continue;
            }
            let (d, n) = rate.split_once(" of ").expect("d of N");
            let (d, n): (f64, usize) = (d.parse().unwrap(), n.parse().unwrap());
            assert_eq!(n, inputs.len(), "{name}: the denominator is not the inputs");
            assert_eq!(r[2].trim(), format!("{:.3e}", d / n as f64), "{name}");
            let pass = r.last().unwrap().trim() == "PASS";
            let word = |b: &str| standing_line(text, b).unwrap_or("").to_owned();
            let failed = name
                .split(" / ")
                .any(|b| word(b) == "unverified, not supported");
            assert_eq!(pass, d == 0.0 && !failed, "{name}: its outcome");
        }
        // Each driver's word, and N the sum of its table's.
        for b in BACKENDS {
            let Some(line) = standing_line(text, b) else {
                panic!("{b} has no standing");
            };
            if !recorded.iter().any(|r| r == b) {
                assert_eq!(line, "not run", "{b}");
            } else if b == CPU {
                assert_eq!(line, "the arbiter");
            } else {
                let at = text.find(&format!("### {b}: ")).unwrap();
                let body = &text[at..];
                let domain = body
                    .lines()
                    .find(|l| l.starts_with("Domain: "))
                    .expect("a domain");
                for part in [
                    "the compute stage",
                    "setting off",
                    "read through",
                    "stage_branch_read_canon",
                ] {
                    assert!(domain.contains(part), "{b}'s domain lacks `{part}`");
                }
                let sum: u64 = table(body, "| branch input |")
                    .iter()
                    .map(|r| r[3].trim().parse::<u64>().unwrap())
                    .sum();
                assert!(sum > 0, "{b} reached no evaluation");
                if let Some(n) = line.strip_prefix("no failure in ") {
                    assert_eq!(n.parse::<u64>().unwrap(), sum, "{b}'s N is not its table's");
                } else {
                    assert_eq!(line, "unverified, not supported", "{b}");
                }
            }
        }
        check_no_claim(text);
    }

    fn outstanding_nvidia_state() -> String {
        let path = root()
            .join("fixtures/gates")
            .join(NAME)
            .join("outstanding.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        v["runs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["requirement"] == "REQ-VAL-347")
            .expect("REQ-VAL-347's row")["state"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn qa_committed_comparison_is_the_report_the_requirement_names() {
        let (inputs, _) = cpu_record();
        let text = comparison_md();
        check_report(&text, inputs);
        let has_nvidia = table(&text, "## Records")
            .iter()
            .any(|r| r[0].trim() == "NVIDIA Vulkan");
        assert_eq!(
            outstanding_nvidia_state() == "not run",
            !has_nvidia,
            "outstanding.json and comparison.md disagree about NVIDIA's record"
        );
    }

    negative_control!(
        qa_committed_comparison_is_the_report_the_requirement_names,
        "a report over other inputs",
        expected = "the report is not over the committed inputs",
        {
            let (inputs, _) = cpu_record();
            check_report(&comparison_md().replace("hash `", "hash `0"), inputs);
        }
    );

    /// Every recorded driver has a version: "adapter and driver version" (REQ-VAL-347), the words of its domain attaching to
    /// that driver (the task's notes).
    fn check_drivers(text: &str) {
        for r in table(text, "## Records") {
            assert!(
                !r[3].trim().is_empty(),
                "{}'s record has no driver version",
                r[0].trim()
            );
        }
    }

    #[test]
    fn qa_committed_comparison_names_each_drivers_version() {
        check_drivers(&comparison_md());
    }

    negative_control!(
    qa_committed_comparison_names_each_drivers_version,
    "a record with a blank driver",
    expected = "record has no driver version",
    check_drivers("## Records\n\n| b | c | a | d | f | h |\n|---|---|---|---|---|---|\n| X | c | a |   | f | h |\n")
);
}
