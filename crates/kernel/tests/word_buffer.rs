//! The word buffer's binding, append and length cap (`kernel::word`), against the reference free-group reducer
//! (`validation::reference::free_group`), which shares no code with the kernel (dd_simstate_payload §0, §2, §3, §6;
//! dd_generation_root §3.3, §3.3a).
//! - The word buffer is a binding of its own, at the sample's own index; a substep with no crossing
//!   touches it not at all (`word_buffer_binding`).
//! - Over a march's substeps, the word buffer's writes equal the crossings, and the per-step path reads
//!   no word outside a crossing: on a synthetic stream (`word_write_count`), on the kept states of the PRL's real
//!   trajectories through the crossing detector (`word_write_count_real_trajectories`), and on a run of the loop
//!   itself from those orbits' initial conditions, the detector wired in (`word_write_count_on_the_march`).
//! - `last_symbol` is the final symbol of the decoded word whenever 1 ≤ length ≤ 76, and every set keeps
//!   `packed_a`'s other bits (`last_symbol_mirror`, `last_symbol_mirror_set_keeps_other_bits`).
//! - The packing is payload §3's closed form, fitting 121 bits, with `length` in `.w` bits 25–31
//!   (`word_horner_packing`).
//! - The append agrees with the reference reducer on random streams, 77-symbol words with a small `W`
//!   among them (`word_vs_reference_reducer`).
//! - A 77th symbol truncates the word to length 127, at a small `W` too; a pop decrements the length
//!   (`word_truncation_sentinel`).
//!
//! Each check takes the append, the hook, the substep or the setter as a function, so its control runs the same check
//! on a faulty one.

use kernel::driver::advance::Lent;
use kernel::driver::march::march_with;
use std::cell::RefCell;
use std::mem::size_of;

use kernel::decode::Ic;
use kernel::driver::advance::Cadence;
use kernel::driver::march::WrapperUniforms;
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::occupant::rk4::Rk4;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    fgw_length_raw, fgw_mixed_radix, fgw_truncated, sd_last_symbol, FreeGroupWord, SimStateFTLE,
    FGW_CAPACITY, FGW_LENGTH_SENTINEL, FGW_NO_SYMBOL, MAX_CROSSINGS_PER_SUBSTEP, SIMSTATE_BINDING,
    SIMSTATE_GROUP, WORD_BINDING, WORD_GROUP,
};
use kernel::word::{
    fgw_append, fgw_decode, on_substep, sample_word, set_last_symbol, state_cuts,
    substep_crossings, CrossingDetector, CrossingHook, CutDistances, FgwAppended, SubstepCrossings,
    WordBuffer,
};
use proptest::prelude::*;
use validation::reference::free_group::{
    closed_form, packed, reduce, Reduced, CONT_SYMBOL, INVERSE,
};
use validation::{negative_control, prop};

/// An append: [`fgw_append`], or a control's faulty one.
type Append = fn([u32; 4], u32, u32, u32) -> FgwAppended;

/// A crossing through the hook: [`CrossingHook::crossing`], or a control's faulty one.
type Crossing = fn(&mut CrossingHook, &mut Counted, u32, u32) -> u32;

/// One substep's word work: [`on_substep`], or a control's faulty one.
type Substep = fn(&mut CrossingHook, &mut Counted, u32, SubstepCrossings) -> u32;

/// A `last_symbol` setter: [`set_last_symbol`], or a control's faulty one.
type Set = fn(u32, u32) -> u32;

/// A logged access to a [`Counted`] word buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Load,
    Store,
}

/// The most accesses a [`Counted`] buffer logs: far above any check's (at most 3 crossings on each of 600 substeps,
/// a load and a store each, or 1200 symbols through the hook), so a faulty loop that never ends (a mutant's) panics
/// here instead of growing the log without bound.
const LOG_BOUND: usize = 1 << 14;

/// A word buffer that logs each access, its kind and index, so a check can count the reads and writes. The log is
/// bounded by [`LOG_BOUND`].
struct Counted {
    words: Vec<FreeGroupWord>,
    log: RefCell<Vec<(Access, usize)>>,
}

impl Counted {
    fn new(words: Vec<FreeGroupWord>) -> Self {
        Self {
            words,
            log: RefCell::new(Vec::new()),
        }
    }

    /// Logs an access; panics past [`LOG_BOUND`] accesses.
    fn log_access(&self, kind: Access, i: usize) {
        let mut log = self.log.borrow_mut();
        assert!(
            log.len() < LOG_BOUND,
            "the word buffer's access log passed its bound, {LOG_BOUND}: a loop that does not end"
        );
        log.push((kind, i));
    }

    /// The accesses logged since the first `from`.
    fn since(&self, from: usize) -> Vec<(Access, usize)> {
        self.log.borrow()[from..].to_vec()
    }
}

impl WordBuffer for Counted {
    fn load(&self, i: usize) -> [u32; 4] {
        self.log_access(Access::Load, i);
        self.words[..].load(i)
    }

    fn store(&mut self, i: usize, w: [u32; 4]) {
        self.log_access(Access::Store, i);
        self.words[..].store(i, w);
    }
}

/// How many of `accesses` are of `kind`.
fn count(accesses: &[(Access, usize)], kind: Access) -> usize {
    accesses.iter().filter(|(k, _)| *k == kind).count()
}

/// The empty word, `prev` none, and `packed_a`.
fn empty(packed_a: u32) -> FgwAppended {
    FgwAppended {
        word: [0; 4],
        prev: FGW_NO_SYMBOL,
        packed_a,
    }
}

/// `a` with each symbol of `stream` appended in turn by `append`.
fn append_all(append: Append, a: FgwAppended, stream: &[u32]) -> FgwAppended {
    stream
        .iter()
        .fold(a, |a, &s| append(a.word, a.prev, a.packed_a, s))
}

/// A freely-reduced word from `raw`: its first value `& 3` the first symbol, each next value mod 3 the digit continuing
/// the symbol before, by the reference's table.
fn reduced_word(raw: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &r in raw {
        let s = match out.last() {
            None => r & 3,
            Some(&p) => CONT_SYMBOL[(r % 3) as usize][p as usize],
        };
        out.push(s);
    }
    out
}

/// A symbol stream from `raw`, a walk that pops: a value whose `% 1000` is below `pop` is the inverse of the walk's last
/// unreduced symbol, a pop; any other continues it with the digit `(value / 1000) % 3` (the first symbol `& 3`).
fn walk(raw: &[u32], pop: u32) -> Vec<u32> {
    let mut stack: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for &r in raw {
        let s = match stack.last() {
            Some(&p) if r % 1000 < pop => {
                stack.pop();
                INVERSE[p as usize]
            }
            Some(&p) => {
                let s = CONT_SYMBOL[((r / 1000) % 3) as usize][p as usize];
                stack.push(s);
                s
            }
            None => {
                let s = (r / 1000) & 3;
                stack.push(s);
                s
            }
        };
        out.push(s);
    }
    out
}

/// Streams of up to 240 symbols: walks popping at rates from none to two in five, which reach the cap at the low rates
/// and pop deep at the high ones, and uniform draws, a quarter of whose symbols cancel.
fn streams() -> impl Strategy<Value = Vec<Vec<u32>>> {
    let walks = (0..400u32, proptest::collection::vec(any::<u32>(), 0..=240))
        .prop_map(|(pop, raw)| walk(&raw, pop));
    let uniform = proptest::collection::vec(0..4u32, 0..=240);
    proptest::collection::vec(prop_oneof![walks, uniform], 1..6)
}

/// A 77-symbol non-cancelling stream whose first 76 have a small `W`: `d₀ = a`, the first `zeros` digits 0, the rest
/// from `raw`; then a 77th symbol continuing the 76th by digit `e`.
fn small_w_77(zeros: usize, raw: &[u32], e: u32) -> Vec<u32> {
    let mut symbols = vec![0];
    for k in 1..FGW_CAPACITY as usize {
        let d = if k <= zeros { 0 } else { raw[k] % 3 };
        let p = symbols[k - 1] as usize;
        symbols.push(CONT_SYMBOL[d as usize][p]);
    }
    let last = *symbols.last().expect("76 symbols") as usize;
    symbols.push(CONT_SYMBOL[(e % 3) as usize][last]);
    symbols
}

/// [`small_w_77`]'s streams: up to 76 leading zero digits, so `W` is as small as 0.
fn small_w_streams() -> impl Strategy<Value = Vec<Vec<u32>>> {
    proptest::collection::vec(
        (
            0..=75usize,
            proptest::collection::vec(any::<u32>(), 76),
            0..3u32,
        )
            .prop_map(|(zeros, raw, e)| small_w_77(zeros, &raw, e)),
        1..6,
    )
}

/// The all-`a` stream of `n` symbols: every digit 0, so `W = 0` at any length.
fn all_a(n: usize) -> Vec<u32> {
    vec![0; n]
}

// ── word_buffer_binding ──────────────────────────────────────────────────────────────────────────────────────────────

/// `packed_a` of sample `j` in [`check_binding`]'s buffers, distinct per sample, `last_symbol` bits clear.
fn packed_a_of(j: usize) -> u32 {
    (0x1357_9b00 ^ (j as u32).wrapping_mul(0x9e37_79b9)) & !(3 << 8)
}

/// The word sample `j` starts with in [`check_binding`]'s buffer: nonzero, distinct per sample, so any write shows.
fn word_of(j: usize) -> [u32; 4] {
    let j = j as u32;
    [j + 1, j ^ 0xdead_beef, !j, j.wrapping_mul(7)]
}

/// Each `(n, i, stream)`: a `SimState` buffer and a word buffer, `n` samples each, every word and `packed_a` distinct,
/// sample `i`'s word empty; `stream`'s crossings through `cross` on a hook at `i`, each `packed_a` written back to
/// `SimState` `i`. Word `i` is then the reference's packing of `stream`; every other word, and every other `SimState`,
/// is as it was; `SimState` `i` differs at most in `last_symbol`; every access was at `i`.
fn check_binding(cross: Crossing, cases: &[(usize, usize, Vec<u32>)]) {
    for (n, i, stream) in cases {
        let (n, i) = (*n, *i);
        let states: Vec<SimStateFTLE> = (0..n)
            .map(|j| SimStateFTLE {
                packed_a: packed_a_of(j),
                times: j as u32,
                ..SimStateFTLE::default()
            })
            .collect();
        let mut sim = states.clone();
        let mut words = Counted::new(
            (0..n)
                .map(|j| FreeGroupWord {
                    free_group_word: if j == i { [0; 4] } else { word_of(j) },
                })
                .collect(),
        );
        let mut hook = CrossingHook::new(i);
        for &s in stream {
            sim[i].packed_a = cross(&mut hook, &mut words, sim[i].packed_a, s);
        }
        for (j, access) in words.since(0) {
            assert_eq!(
                access, i,
                "sample {i}'s crossing reached index {access} ({j:?})"
            );
        }
        assert_eq!(
            sample_word(&words.words[..], i),
            packed(&reduce(stream)),
            "sample {i}'s word is not the reference's packing of {stream:?}"
        );
        for j in (0..n).filter(|&j| j != i) {
            assert_eq!(
                sample_word(&words.words[..], j),
                word_of(j),
                "sample {i}'s crossings wrote sample {j}'s word"
            );
            assert_eq!(
                sim[j], states[j],
                "sample {i}'s crossings wrote sample {j}'s SimState"
            );
        }
        let mut kept = sim[i];
        kept.packed_a = set_last_symbol(kept.packed_a, 0);
        assert_eq!(kept, states[i], "SimState {i} changed outside last_symbol");
    }
}

/// Cases of [`check_binding`]: 1 to 8 samples, a sample index among them, a stream.
fn binding_cases() -> impl Strategy<Value = Vec<(usize, usize, Vec<u32>)>> {
    proptest::collection::vec(
        (1..=8usize, any::<usize>(), streams()).prop_map(|(n, i, s)| (n, i % n, s.concat())),
        1..6,
    )
}

#[test]
fn word_buffer_binding() {
    // A binding of its own: the word buffer's binding is not the SimState buffer's, in the same group (group 1:
    // SimState at binding 0, the word buffer at binding 1), and its element is the 16 B word, not a SimState member.
    assert_eq!(WORD_GROUP, SIMSTATE_GROUP, "the word buffer's group");
    assert_ne!(
        WORD_BINDING, SIMSTATE_BINDING,
        "the word buffer shares the SimState buffer's binding"
    );
    assert_eq!(size_of::<FreeGroupWord>(), 16, "the word buffer's element");
    // A substep with no crossing touches the word buffer not at all.
    let mut words = Counted::new(vec![FreeGroupWord::default(); 3]);
    let mut hook = CrossingHook::new(1);
    for _ in 0..64 {
        assert_eq!(
            on_substep(&mut hook, &mut words, 0x0a0b, SubstepCrossings::default()),
            0x0a0b
        );
    }
    assert!(
        words.since(0).is_empty(),
        "a substep with no crossing touched the word buffer"
    );
    check_binding(
        |h, w, pa, s| h.crossing(w, pa, s),
        &[(1, 0, all_a(77)), (5, 4, vec![0, 2, 3, 1, 1, 3])],
    );
    prop::run(&binding_cases(), |cases| {
        check_binding(|h, w, pa, s| h.crossing(w, pa, s), &cases);
        Ok(())
    });
}

/// A crossing that writes the word one index up: the next sample's word.
#[cfg(feature = "controls")]
fn cross_next_index(hook: &mut CrossingHook, words: &mut Counted, packed_a: u32, s: u32) -> u32 {
    let n = words.words.len();
    let a = fgw_append(words.load(hook.index), hook.prev, packed_a, s);
    words.store((hook.index + 1) % n, a.word);
    hook.prev = a.prev;
    a.packed_a
}

negative_control!(
    word_buffer_binding,
    "a crossing writing the next sample's word fails the same index",
    expected = "reached index",
    check_binding(cross_next_index, &[(4, 1, vec![2, 0])])
);

// ── word_write_count ─────────────────────────────────────────────────────────────────────────────────────────────────

/// `crossings` (at most [`MAX_CROSSINGS_PER_SUBSTEP`]) as one substep's [`SubstepCrossings`].
fn substep(crossings: &[u32]) -> SubstepCrossings {
    let mut out = SubstepCrossings::default();
    assert!(
        crossings.len() <= MAX_CROSSINGS_PER_SUBSTEP as usize,
        "{crossings:?}: more crossings than one substep holds"
    );
    out.symbols[..crossings.len()].copy_from_slice(crossings);
    out.count = crossings.len() as u32;
    out
}

/// Each march `(i, substeps)` of a sample at index `i` of 4, each substep its crossings' symbols in order, run through
/// `step`: each substep writes the word once per crossing and reads it once per crossing, which the hook's append
/// needs, and not otherwise, all at `i`; the writes over the march equal its crossings; the word is the reference's
/// packing of the crossings.
fn check_write_count(step: Substep, marches: &[(usize, Vec<Vec<u32>>)]) {
    for (i, substeps) in marches {
        let i = *i;
        let mut words = Counted::new(vec![FreeGroupWord::default(); 4]);
        let mut hook = CrossingHook::new(i);
        let mut packed_a = 0;
        for (k, crossings) in substeps.iter().enumerate() {
            let from = words.log.borrow().len();
            packed_a = step(&mut hook, &mut words, packed_a, substep(crossings));
            let accesses = words.since(from);
            assert_eq!(
                count(&accesses, Access::Store),
                crossings.len(),
                "substep {k}, crossings {crossings:?}: word-buffer writes differ from the crossings"
            );
            assert_eq!(
                count(&accesses, Access::Load),
                crossings.len(),
                "substep {k}, crossings {crossings:?}: a word read in the per-step path"
            );
            assert!(
                accesses.iter().all(|&(_, j)| j == i),
                "substep {k}: an access off index {i}: {accesses:?}"
            );
        }
        let all: Vec<u32> = substeps.concat();
        assert_eq!(
            count(&words.since(0), Access::Store),
            all.len(),
            "the march's word-buffer writes differ from its crossing count"
        );
        assert_eq!(
            words.words[i].free_group_word,
            packed(&reduce(&all)),
            "the march's word is not the reference's packing of its crossings"
        );
    }
}

/// A synthetic march: up to 600 substeps, most with no crossing, some with one, a few with two, the capacity (a
/// segment's crossings, one per cut, in order).
fn marches() -> impl Strategy<Value = Vec<(usize, Vec<Vec<u32>>)>> {
    let substep = prop_oneof![
        20 => Just(Vec::new()),
        4 => proptest::collection::vec(0..4u32, 1..=1),
        1 => proptest::collection::vec(0..4u32, 2..=2),
    ];
    proptest::collection::vec(
        (0..4usize, proptest::collection::vec(substep, 0..=600)),
        1..4,
    )
}

/// The fixed march: quiet stretches, a crossing, a cancelling pair within one substep, and 80 crossings past the cap.
fn fixed_march() -> Vec<Vec<u32>> {
    let mut m = vec![vec![], vec![], vec![2], vec![], vec![0, 1], vec![], vec![3]];
    m.extend((0..80).map(|_| vec![0]));
    m.push(vec![]);
    m
}

#[test]
fn word_write_count() {
    check_write_count(on_substep, &[(2, fixed_march())]);
    prop::run(&marches(), |marches| {
        check_write_count(on_substep, &marches);
        Ok(())
    });
}

/// A substep that reads the word every step, as a march checking for truncation before it detects would.
#[cfg(feature = "controls")]
fn substep_reading(
    hook: &mut CrossingHook,
    words: &mut Counted,
    packed_a: u32,
    crossings: SubstepCrossings,
) -> u32 {
    let _ = words.load(hook.index);
    on_substep(hook, words, packed_a, crossings)
}

negative_control!(
    word_write_count,
    "a substep reading the word every step reads it in the per-step path",
    expected = "a word read in the per-step path",
    check_write_count(substep_reading, &[(0, vec![vec![], vec![1]])])
);

// ── word_write_count on real trajectories ────────────────────────────────────────────────────────────────────────────

/// `fixtures/crossings/prl_orbits.json`'s ten orbits.
fn prl_orbits() -> Vec<serde_json::Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/crossings/prl_orbits.json"
    );
    let text = std::fs::read_to_string(path).expect("read the PRL orbits fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    doc["orbits"].as_array().expect("orbits").clone()
}

/// One accepted substep through the detector into the word: [`CrossingDetector::accept_into`], or a control's faulty
/// one.
type Accept =
    fn(&mut CrossingDetector<f64>, CutDistances<f64>, &mut CrossingHook, &mut Counted, u32) -> u32;

fn accept_into(
    detector: &mut CrossingDetector<f64>,
    end: CutDistances<f64>,
    hook: &mut CrossingHook,
    words: &mut Counted,
    packed_a: u32,
) -> u32 {
    detector.accept_into(end, hook, words, packed_a)
}

/// Each orbit's kept states as a march through `accept`: at every substep the word-buffer writes equal the crossings
/// an independent replay of the detector counts, and over the march too, which are not none; the word holds them.
fn check_real_trajectories(accept: Accept) {
    for orbit in prl_orbits() {
        let name = orbit["name"].as_str().expect("name");
        let states: Vec<[[f64; 2]; 3]> = orbit["states"]
            .as_array()
            .expect("states")
            .iter()
            .map(|s| {
                let body = |k: usize| [s[k][0].as_f64().expect("x"), s[k][1].as_f64().expect("y")];
                [body(0), body(1), body(2)]
            })
            .collect();
        let mut words = Counted::new(vec![FreeGroupWord::default()]);
        let mut hook = CrossingHook::new(0);
        let mut detector = CrossingDetector::new(state_cuts(&states[0]));
        let mut packed_a = 0;
        let mut all = Vec::new();
        for (k, pair) in states.windows(2).enumerate() {
            let c = substep_crossings(state_cuts(&pair[0]), state_cuts(&pair[1]));
            let want = &c.symbols[..c.count as usize];
            let from = words.log.borrow().len();
            packed_a = accept(
                &mut detector,
                state_cuts(&pair[1]),
                &mut hook,
                &mut words,
                packed_a,
            );
            let accesses = words.since(from);
            assert_eq!(
                count(&accesses, Access::Store),
                want.len(),
                "{name}, substep {k}: word-buffer writes differ from the detected crossings"
            );
            assert_eq!(
                count(&accesses, Access::Load),
                want.len(),
                "{name}, substep {k}: a word read in the per-step path"
            );
            all.extend_from_slice(want);
        }
        assert!(!all.is_empty(), "{name}: no crossing detected");
        assert_eq!(
            words.words[0].free_group_word,
            packed(&reduce(&all)),
            "{name}: the word is not the reference's packing of its crossings"
        );
    }
}

#[test]
fn word_write_count_real_trajectories() {
    check_real_trajectories(accept_into);
}

/// A detector whose crossings never reach the word: it detects, and leaves the buffer alone.
#[cfg(feature = "controls")]
fn accept_dropping(
    detector: &mut CrossingDetector<f64>,
    end: CutDistances<f64>,
    _hook: &mut CrossingHook,
    _words: &mut Counted,
    packed_a: u32,
) -> u32 {
    detector.accept(end);
    packed_a
}

negative_control!(
    word_write_count_real_trajectories,
    "a detector that never reaches the word writes fewer times than it detects",
    expected = "word-buffer writes differ from the detected crossings",
    check_real_trajectories(accept_dropping)
);

/// A cadence that records the positions it sees and can end the run after `stop_after` calls.
struct Recording {
    r: Vec<[[f64; 2]; 3]>,
    stop_after: usize,
}

impl Cadence<f64> for Recording {
    fn after_step(&mut self, state: &mut State<f64>, _geom: &mut Geom<f64>) {
        self.r.push(state.r);
    }
    fn done(&self) -> bool {
        self.r.len() >= self.stop_after
    }
}

/// An orbit's Table I row as the loop's input (G = m = 1, as the table gives it): its `(m, r, p)` in our body labels
/// (ours 0, 1, 2 = Table I's 1, 3, 2), and its period.
fn table_i_ic(orbit: &serde_json::Value) -> (Ic<f64>, f64) {
    let row = &orbit["table_i"];
    let (vx, vy, t) = (
        row["vx"].as_f64().expect("vx"),
        row["vy"].as_f64().expect("vy"),
        row["T"].as_f64().expect("T"),
    );
    let ic = Ic {
        m: [1.0; 3],
        r: [[-1.0, 0.0], [0.0, 0.0], [1.0, 0.0]],
        p: [[vx, vy], [-2.0 * vx, -2.0 * vy], [vx, vy]],
    };
    (ic, t)
}

/// A loop run from `ic` with its word at index 0 of `words`: [`march_word`], or a control's faulty one.
type WordMarch = fn(
    &Ic<f64>,
    &WrapperUniforms<f64>,
    &mut Recording,
    &mut Counted,
) -> kernel::payload::SimStateBaseOf<f64>;

fn word_march(
    ic: &Ic<f64>,
    uniforms: &WrapperUniforms<f64>,
    cadence: &mut Recording,
    words: &mut Counted,
) -> kernel::payload::SimStateBaseOf<f64> {
    crate::march_support::word::<Rk4, f64, _, _>(ic, uniforms, cadence, 0, words)
}

/// One period's `uniforms`, at the 1e-3 macro-step the contract's default horizon has.
fn period_uniforms(t: f64) -> WrapperUniforms<f64> {
    WrapperUniforms {
        dt_macro: 1e-3,
        horizon_steps: (t / 1e-3).ceil() as u32,
        n_max: NsubConfig::DEFAULT.n_max,
        thresholds: thresholds(&NsubConfig::DEFAULT).expect("the default sim key generates"),
    }
}

/// Each orbit, marched by the loop for one period: the cadence runs at every accepted substep, the word-buffer
/// writes equal the crossings a replay over those same substeps counts, and are not none; the word and `last_symbol`
/// hold them. Reading the published class from this march is checked against the literature's classes by the
/// validation's word-calculus gate (`validation/tests/word_calculus.rs`).
fn check_on_the_march(march: WordMarch) {
    for orbit in prl_orbits() {
        let name = orbit["name"].as_str().expect("name");
        let (ic, t) = table_i_ic(&orbit);
        let mut words = Counted::new(vec![FreeGroupWord::default()]);
        let mut recording = Recording {
            r: Vec::new(),
            stop_after: usize::MAX,
        };
        let out = march(&ic, &period_uniforms(t), &mut recording, &mut words);
        assert_eq!(
            recording.r.len(),
            out.total_substeps as usize,
            "{name}: the cadence did not run at every accepted substep"
        );
        let mut last = ic.r;
        let mut all = Vec::new();
        for r in &recording.r {
            let c = substep_crossings(state_cuts(&last), state_cuts(r));
            all.extend_from_slice(&c.symbols[..c.count as usize]);
            last = *r;
        }
        assert!(!all.is_empty(), "{name}: the march detected no crossing");
        assert_eq!(
            count(&words.since(0), Access::Store),
            all.len(),
            "{name}: the march's word-buffer writes differ from its detected crossings"
        );
        assert_eq!(
            count(&words.since(0), Access::Load),
            all.len(),
            "{name}: a word read in the march's per-step path"
        );
        let reduced = reduce(&all);
        assert_eq!(
            words.words[0].free_group_word,
            packed(&reduced),
            "{name}: the word is not the reference's packing of its crossings"
        );
        let symbols = reduced.symbols.as_slice();
        if let Some(&s) = symbols.last() {
            assert_eq!(
                sd_last_symbol(out.packed_a),
                s,
                "{name}: last_symbol does not mirror the word"
            );
        }
    }
}

#[test]
fn word_write_count_on_the_march() {
    check_on_the_march(word_march);

    // A terminal in the inner cadence ends the run through the loop as it does without a word; every other
    // descriptor field is the wrapper's.
    let orbit = &prl_orbits()[0];
    let (ic, t) = table_i_ic(orbit);
    let mut words = Counted::new(vec![FreeGroupWord::default()]);
    let mut stopping = Recording {
        r: Vec::new(),
        stop_after: 7,
    };
    let uniforms = period_uniforms(t);
    let out = word_march(&ic, &uniforms, &mut stopping, &mut words);
    assert_eq!(
        out.total_substeps, 7,
        "the inner cadence's done ends the run"
    );
    let mut plain = Recording {
        r: Vec::new(),
        stop_after: 7,
    };
    let unwired = march_with::<Rk4, f64, _>(
        &ic,
        &crate::march_support::grid::<Rk4, _>(&uniforms),
        Lent(&mut plain),
    )
    .0;
    assert_eq!(
        out.packed_a, unwired.packed_a,
        "with no crossing yet, the word leaves the descriptor as the wrapper wrote it"
    );
    assert_eq!(out.r, unwired.r, "the word changes no state");
}

/// The loop with no word: detection unwired, the state of the code before the wiring.
#[cfg(feature = "controls")]
fn unwired_march(
    ic: &Ic<f64>,
    uniforms: &WrapperUniforms<f64>,
    cadence: &mut Recording,
    _words: &mut Counted,
) -> kernel::payload::SimStateBaseOf<f64> {
    march_with::<Rk4, f64, _>(
        ic,
        &crate::march_support::grid::<Rk4, _>(uniforms),
        Lent(cadence),
    )
    .0
}

negative_control!(
    word_write_count_on_the_march,
    "a wrapper run with detection unwired writes no crossing to the word",
    expected = "the march's word-buffer writes differ from its detected crossings",
    check_on_the_march(unwired_march)
);

/// Marches whose every substep holds [`MAX_CROSSINGS_PER_SUBSTEP`] crossings, the capacity: two, one per cut.
fn full_marches() -> impl Strategy<Value = Vec<(usize, Vec<Vec<u32>>)>> {
    let substep = proptest::collection::vec(0..4u32, MAX_CROSSINGS_PER_SUBSTEP as usize);
    proptest::collection::vec(
        (0..4usize, proptest::collection::vec(substep, 1..=60)),
        1..4,
    )
}

#[test]
fn word_write_count_at_capacity() {
    assert_eq!(
        MAX_CROSSINGS_PER_SUBSTEP, 2,
        "one crossing per cut, two cuts"
    );
    // Full substeps: a cancelling pair, a push pair, a pair crossing the cap.
    let mut full = vec![vec![0, 1], vec![2, 0], vec![3, 1]];
    full.extend((0..40).map(|_| vec![0, 0]));
    check_write_count(on_substep, &[(1, full)]);
    prop::run(&full_marches(), |marches| {
        check_write_count(on_substep, &marches);
        Ok(())
    });
}

/// A substep that appends only its first crossing.
#[cfg(feature = "controls")]
fn substep_first_only(
    hook: &mut CrossingHook,
    words: &mut Counted,
    packed_a: u32,
    crossings: SubstepCrossings,
) -> u32 {
    let first = SubstepCrossings {
        count: crossings.count.min(1),
        ..crossings
    };
    on_substep(hook, words, packed_a, first)
}

negative_control!(
    word_write_count_at_capacity,
    "a substep appending only its first crossing drops the second at the capacity",
    expected = "word-buffer writes differ from the crossings",
    check_write_count(substep_first_only, &[(3, vec![vec![2, 0]])])
);

// ── last_symbol_mirror ───────────────────────────────────────────────────────────────────────────────────────────────

/// Each `(packed_a, stream)`: after each crossing of `stream` appended from the empty word with `packed_a`, where
/// 1 ≤ length ≤ 76, `last_symbol` is the final symbol of `decode(W)`; at every length, `packed_a`'s other bits are its
/// first ones.
fn check_mirror(append: Append, cases: &[(u32, Vec<u32>)]) {
    for (pa, stream) in cases {
        let mut a = empty(*pa);
        for (k, &s) in stream.iter().enumerate() {
            a = append(a.word, a.prev, a.packed_a, s);
            let length = fgw_length_raw(a.word);
            if (1..=FGW_CAPACITY).contains(&length) {
                let last = fgw_decode(a.word)
                    .take(FGW_CAPACITY as usize)
                    .last()
                    .expect("a word of length ≥ 1");
                assert_eq!(
                    sd_last_symbol(a.packed_a),
                    last,
                    "{stream:?}[..={k}], length {length}: last_symbol is not the final symbol of decode(W)"
                );
            }
            assert_eq!(
                a.packed_a & !(3 << 8),
                pa & !(3 << 8),
                "{stream:?}[..={k}]: packed_a's other bits changed"
            );
        }
    }
}

/// Cases of [`check_mirror`]: any `packed_a`, a stream.
fn mirror_cases() -> impl Strategy<Value = Vec<(u32, Vec<u32>)>> {
    proptest::collection::vec(
        (any::<u32>(), streams()).prop_map(|(pa, s)| (pa, s.concat())),
        1..6,
    )
}

#[test]
fn last_symbol_mirror() {
    // Lengths 1 and 76, the ends of the range, and a pop from each.
    let mut to_76 = reduced_word(&(0..76).map(|k| k * 7 + 1).collect::<Vec<u32>>());
    to_76.push(INVERSE[to_76[75] as usize]);
    check_mirror(
        fgw_append,
        &[
            (u32::MAX, to_76),
            (0, vec![3, 0, 1, 2, 2]),
            (0xffff_fcff, all_a(80)),
        ],
    );
    prop::run(&mirror_cases(), |cases| {
        check_mirror(fgw_append, &cases);
        Ok(())
    });
}

/// An append whose cancellation-pop leaves `last_symbol` at the popped symbol.
#[cfg(feature = "controls")]
fn append_pop_unmirrored(word: [u32; 4], prev: u32, packed_a: u32, s: u32) -> FgwAppended {
    let a = fgw_append(word, prev, packed_a, s);
    if fgw_length_raw(a.word) < fgw_length_raw(word) {
        FgwAppended { packed_a, ..a }
    } else {
        a
    }
}

negative_control!(
    last_symbol_mirror,
    "a pop that does not mirror the new prev leaves last_symbol stale",
    expected = "last_symbol is not the final symbol of decode(W)",
    check_mirror(append_pop_unmirrored, &[(0, vec![0, 2, 3])])
);

/// Each `(packed_a, sym)`, `sym` a symbol code: `set(packed_a, sym)` holds `sym` in `last_symbol` and every other bit of
/// `packed_a`.
fn check_set(set: Set, cases: &[(u32, u32)]) {
    for &(pa, sym) in cases {
        let out = set(pa, sym);
        assert_eq!(sd_last_symbol(out), sym, "set({pa:#x}, {sym}): last_symbol");
        assert_eq!(
            out & !(3 << 8),
            pa & !(3 << 8),
            "set({pa:#x}, {sym}): packed_a's other bits changed"
        );
    }
}

#[test]
fn last_symbol_mirror_set_keeps_other_bits() {
    check_set(
        set_last_symbol,
        &[(0, 3), (u32::MAX, 0), (0x0000_0300, 1), (0xffff_fcff, 2)],
    );
    prop::run(
        &proptest::collection::vec((any::<u32>(), 0..4u32), 1..32),
        |cases| {
            check_set(set_last_symbol, &cases);
            Ok(())
        },
    );
}

/// A setter that also clears descriptor bit 10, a reserved bit next to `last_symbol`.
#[cfg(feature = "controls")]
fn set_clearing_bit_10(pa: u32, sym: u32) -> u32 {
    set_last_symbol(pa, sym) & !(1 << 10)
}

negative_control!(
    last_symbol_mirror_set_keeps_other_bits,
    "a setter clearing bit 10 changes packed_a's other bits",
    expected = "packed_a's other bits changed",
    check_set(set_clearing_bit_10, &[(u32::MAX, 1)])
);

// ── word_horner_packing ──────────────────────────────────────────────────────────────────────────────────────────────

/// `W` as the word's 121 payload bits hold it: `x`, `y`, `z`, then `.w` bits 0–24.
fn payload_bits(w: [u32; 4]) -> u128 {
    u128::from(w[0])
        | u128::from(w[1]) << 32
        | u128::from(w[2]) << 64
        | u128::from(w[3] & 0x01ff_ffff) << 96
}

/// Each freely-reduced word of `words`, appended from empty one symbol at a time: after `k` symbols the word's 121
/// payload bits hold payload §3's closed form of those `k`, which fits 121 bits, its `length` field (`.w` bits 25–31)
/// holds `k`, and the whole word is the reference's packing.
fn check_packing(append: Append, words: &[Vec<u32>]) {
    for symbols in words {
        let mut a = empty(0);
        assert_eq!(fgw_length_raw(a.word), 0, "the empty word's length");
        for k in 0..symbols.len() {
            a = append(a.word, a.prev, a.packed_a, symbols[k]);
            let prefix = &symbols[..=k];
            let w = closed_form(prefix);
            assert!(w < 1 << 121, "{prefix:?}: W = {w} does not fit 121 bits");
            assert_eq!(
                payload_bits(a.word),
                w,
                "{prefix:?} packs otherwise than the closed form"
            );
            assert_eq!(
                a.word[3] >> 25,
                k as u32 + 1,
                "{prefix:?}: the length field"
            );
            let reduced = Reduced {
                symbols: prefix.to_vec(),
                truncated: false,
            };
            assert_eq!(a.word, packed(&reduced), "{prefix:?}: the word");
        }
    }
}

#[test]
fn word_horner_packing() {
    // The largest W, d₀ = B and every digit 2, is 4·3⁷⁵ − 1, above 2¹²⁰: the payload's top bit, `.w` bit 24, is used
    // next to the length field.
    let mut largest = vec![3];
    for k in 1..76 {
        let p = largest[k - 1] as usize;
        largest.push(CONT_SYMBOL[2][p]);
    }
    let w = closed_form(&largest);
    assert_eq!(w, 4 * 3u128.pow(75) - 1, "the largest word's W");
    assert!(w >= 1 << 120, "the largest W uses bit 120");
    check_packing(fgw_append, &[largest, all_a(76), vec![1; 76]]);
    prop::run(
        &proptest::collection::vec(proptest::collection::vec(any::<u32>(), 76), 1..6),
        |raws| {
            let words: Vec<Vec<u32>> = raws.iter().map(|r| reduced_word(r)).collect();
            check_packing(fgw_append, &words);
            Ok(())
        },
    );
}

/// An append whose first symbol is not stored: `W₁ = 0`, whatever `d₀`.
#[cfg(feature = "controls")]
fn append_dropping_d0(word: [u32; 4], prev: u32, packed_a: u32, s: u32) -> FgwAppended {
    let a = fgw_append(word, prev, packed_a, s);
    if fgw_length_raw(word) == 0 && fgw_length_raw(a.word) == 1 {
        FgwAppended {
            word: kernel::payload::fgw_pack([0; 4], 1),
            ..a
        }
    } else {
        a
    }
}

negative_control!(
    word_horner_packing,
    "an append dropping d₀ packs otherwise than the closed form",
    expected = "packs otherwise than the closed form",
    check_packing(append_dropping_d0, &[vec![3, 3, 1]])
);

// ── word_vs_reference_reducer ────────────────────────────────────────────────────────────────────────────────────────

/// Each stream of `streams`, appended from empty: after every symbol, the word is the reference reducer's packing of
/// the stream so far, and `prev` its last symbol (none for the empty word, the 76th once truncated).
fn check_vs_reference(append: Append, streams: &[Vec<u32>]) {
    for stream in streams {
        let mut a = empty(0);
        for (k, &s) in stream.iter().enumerate() {
            a = append(a.word, a.prev, a.packed_a, s);
            let r = reduce(&stream[..=k]);
            assert_eq!(
                a.word,
                packed(&r),
                "{stream:?}[..={k}]: the word differs from the reference reducer's"
            );
            assert_eq!(
                a.prev,
                r.symbols.last().copied().unwrap_or(FGW_NO_SYMBOL),
                "{stream:?}[..={k}]: prev differs from the reference reducer's last symbol"
            );
        }
    }
}

#[test]
fn word_vs_reference_reducer() {
    let mut cap_pop = all_a(76);
    cap_pop.extend([1, 0, 0]);
    check_vs_reference(fgw_append, &[all_a(77), all_a(90), cap_pop, vec![1; 77]]);
    prop::run(&streams(), |streams| {
        check_vs_reference(fgw_append, &streams);
        Ok(())
    });
    prop::run(&small_w_streams(), |streams| {
        check_vs_reference(fgw_append, &streams);
        Ok(())
    });
}

/// An append whose capacity is numeric overflow: at 76 symbols a push still fits 121 bits pushes on, to length 77.
#[cfg(feature = "controls")]
fn append_overflow_cap(word: [u32; 4], prev: u32, packed_a: u32, s: u32) -> FgwAppended {
    use kernel::payload::{continuation_index, fgw_pack, inverse};
    let v = fgw_mixed_radix(word);
    if fgw_length_raw(word) == FGW_CAPACITY && s != inverse(prev) && v[3] < 1 << 23 {
        FgwAppended {
            word: fgw_pack(
                kernel::word::fgw_mul3_add(v, continuation_index(prev, s)),
                FGW_CAPACITY + 1,
            ),
            prev: s,
            packed_a: set_last_symbol(packed_a, s),
        }
    } else {
        fgw_append(word, prev, packed_a, s)
    }
}

negative_control!(
    word_vs_reference_reducer,
    "an overflow-capped append keeps a small-W 77-symbol word",
    expected = "the word differs from the reference reducer's",
    check_vs_reference(append_overflow_cap, &[all_a(77)])
);

// ── word_truncation_sentinel ─────────────────────────────────────────────────────────────────────────────────────────

/// Each `(symbols, e, later)`, `symbols` a 76-symbol freely-reduced word: appended from empty it reads length 76; a
/// pop there reads 75, as each pop on down to the empty word decrements the length; a 77th symbol continuing it by
/// digit `e` reads length 127, `fgw_truncated`, `W` kept; after it, the inverse of its 76th symbol and each of `later`
/// leave the word as it is.
fn check_sentinel(append: Append, cases: &[(Vec<u32>, u32, Vec<u32>)]) {
    for (symbols, e, later) in cases {
        let full = append_all(append, empty(0), symbols);
        assert_eq!(
            fgw_length_raw(full.word),
            76,
            "{symbols:?}: the length at the cap"
        );
        let mut popped = full;
        for n in (0..76).rev() {
            let s = INVERSE[popped.prev as usize];
            popped = append(popped.word, popped.prev, popped.packed_a, s);
            assert_eq!(
                fgw_length_raw(popped.word),
                n,
                "{symbols:?}: a pop does not decrement the length to {n}"
            );
        }
        let last = symbols[75] as usize;
        let t = append(
            full.word,
            full.prev,
            full.packed_a,
            CONT_SYMBOL[*e as usize][last],
        );
        assert_eq!(
            (fgw_length_raw(t.word), fgw_truncated(t.word)),
            (FGW_LENGTH_SENTINEL, true),
            "{symbols:?}: a 77th symbol does not read length 127"
        );
        assert_eq!(
            fgw_mixed_radix(t.word),
            fgw_mixed_radix(full.word),
            "{symbols:?}: truncation changed W"
        );
        let after = append_all(append, t, &[&[INVERSE[last]][..], later].concat());
        assert_eq!(
            after.word, t.word,
            "{symbols:?}: a crossing after truncation changed the word"
        );
    }
}

/// Cases of [`check_sentinel`]: a random 76-symbol word or a small-`W` one, a digit, a later stream.
fn sentinel_cases() -> impl Strategy<Value = Vec<(Vec<u32>, u32, Vec<u32>)>> {
    let word = prop_oneof![
        proptest::collection::vec(any::<u32>(), 76).prop_map(|r| reduced_word(&r)),
        (0..=75usize, proptest::collection::vec(any::<u32>(), 76))
            .prop_map(|(z, r)| small_w_77(z, &r, 0)[..76].to_vec()),
    ];
    proptest::collection::vec(
        (word, 0..3u32, proptest::collection::vec(0..4u32, 0..40)),
        1..6,
    )
}

#[test]
fn word_truncation_sentinel() {
    // `W = 0` (all `a`) and `W = 3⁷⁵` (all `A`): small numbers, 76 symbols.
    check_sentinel(
        fgw_append,
        &[(all_a(76), 0, vec![1, 1, 0]), (vec![1; 76], 2, vec![0])],
    );
    prop::run(&sentinel_cases(), |cases| {
        check_sentinel(fgw_append, &cases);
        Ok(())
    });
}

/// An append whose cap is one late: it pushes a 77th symbol, and truncates only a 78th.
#[cfg(feature = "controls")]
fn append_late_cap(word: [u32; 4], prev: u32, packed_a: u32, s: u32) -> FgwAppended {
    use kernel::payload::{continuation_index, fgw_pack, inverse};
    if fgw_length_raw(word) == FGW_CAPACITY && s != inverse(prev) {
        FgwAppended {
            word: fgw_pack(
                kernel::word::fgw_mul3_add(fgw_mixed_radix(word), continuation_index(prev, s)),
                FGW_CAPACITY + 1,
            ),
            prev: s,
            packed_a: set_last_symbol(packed_a, s),
        }
    } else {
        fgw_append(word, prev, packed_a, s)
    }
}

negative_control!(
    word_truncation_sentinel,
    "an append capping at 77 does not read 127 on the 77th symbol",
    expected = "a 77th symbol does not read length 127",
    check_sentinel(append_late_cap, &[(all_a(76), 0, vec![])])
);

/// The word buffer's binding, the append through the crossing hook, and the length cap,
/// written from the requirements and dd_simstate_payload §0, §2, §3, §6, not from the implementation. Every
/// expectation comes from a model written here from payload §3 alone:
/// - the frozen table (`inverse = [1,0,3,2]`, `cont_symbol[e][prev]`), symbol codes `a = 0, A = 1, b = 2, B = 3`;
/// - free reduction as a symbol stack with payload §3's append rules (ignore once truncated; pop on the inverse; at 76
///   symbols a non-cancelling symbol truncates; otherwise push);
/// - `W` by payload §3's closed form `W = d₀·3^(ℓ−1) + Σ_{k=1}^{ℓ−1} e_k·3^(ℓ−1−k)` (a sum of powers, not the Horner
///   step), laid out by payload §3's `.w` bit map: low 96 bits in x, y, z, the next 25 in `.w[0:24]`, length in
///   `.w[25:31]`.
///
/// - `binding_*`: the word buffer is a binding of its own (its own binding slot, 16 B entries, SimState
///   128 / 176 B with no word member); a crossing of sample `i` touches only index `i`; a substep with no crossing
///   touches the buffer not at all.
/// - `write_count_*`: over lockstep marches of several samples, word-buffer writes == crossings
///   on every substep, and no read on a substep with no crossing.
/// - `last_symbol_*`: after every crossing, with 1 ≤ length ≤ 76, `last_symbol` (packed_a bits
///   8–9) is the word's final symbol; bits 0–7 and 10–31 never change; after truncation packed_a is frozen.
/// - `packing_*`: random reduced words of 1…76 symbols pack as the closed form, within 121 bits,
///   the length field their length; the largest 76-symbol word needs bit 120; `fgw_mul3_add` is `3v + e`.
/// - `vs_reference_*`: random streams (cancellation-heavy, at-the-cap wobbles, small-W 77-symbol words) agree
///   with the model after every symbol; `validation::reference::free_group` agrees with the model.
/// - `truncation_*`: a 77th non-cancelling symbol reads 127 for small W (W = 0 included); a
///   cancelling one at 76 pops; pops from 76 to 0 decrement the length by one; truncated words ignore every later
///   crossing; a 75-symbol word of large W is not truncated by its 76th.
///
/// Every word access goes through a logging buffer whose log is capped, so a mutant that loops panics fast. Each check
/// takes the code under test as a function pointer; its negative control runs the same check with one fault.
mod binding_and_cap {
    use std::cell::RefCell;
    use std::mem::{align_of, size_of};

    use kernel::payload::{
        fgw_length_raw, fgw_reduced_length_valid, fgw_retained_prefix_length, fgw_truncated,
        FreeGroupWord, SimStateBase, SimStateFTLE, MAX_CROSSINGS_PER_SUBSTEP, SIMSTATE_BINDING,
        SIMSTATE_GROUP, WORD_BINDING, WORD_GROUP,
    };
    use kernel::word::{
        fgw_mul3_add, on_substep, sample_word, CrossingHook, SubstepCrossings, WordBuffer,
    };
    use proptest::prelude::*;
    use validation::reference::free_group as pr_ref;
    use validation::{negative_control, prop};

    // ── The model, from payload §3 ───────────────────────────────────────────────────────────────────────────────────

    const INV: [u32; 4] = [1, 0, 3, 2];
    const CONT: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
    const CAP: usize = 76;
    const SENTINEL: u32 = 127;

    fn digit(prev: u32, next: u32) -> u128 {
        (0..3usize)
            .find(|&e| CONT[e][prev as usize] == next)
            .expect("a reduced word never continues a symbol with its inverse") as u128
    }

    /// Payload §3's closed form, as a sum of powers of 3.
    fn closed_form(syms: &[u32]) -> u128 {
        let l = syms.len() as u32;
        if l == 0 {
            return 0;
        }
        let mut w = syms[0] as u128 * 3u128.pow(l - 1);
        for k in 1..syms.len() {
            w += digit(syms[k - 1], syms[k]) * 3u128.pow(l - 1 - k as u32);
        }
        w
    }

    fn layout(w: u128, length: u32) -> [u32; 4] {
        assert!(w < 1u128 << 121, "the model's W exceeds 121 bits");
        [
            w as u32,
            (w >> 32) as u32,
            (w >> 64) as u32,
            (w >> 96) as u32 | (length << 25),
        ]
    }

    #[derive(Clone, Debug, Default)]
    struct Model {
        syms: Vec<u32>,
        truncated: bool,
    }

    impl Model {
        fn push(&mut self, s: u32) {
            if self.truncated {
            } else if self.syms.last() == Some(&INV[s as usize]) {
                self.syms.pop();
            } else if self.syms.len() == CAP {
                self.truncated = true;
            } else {
                self.syms.push(s);
            }
        }
        fn length(&self) -> u32 {
            if self.truncated {
                SENTINEL
            } else {
                self.syms.len() as u32
            }
        }
        fn packed(&self) -> [u32; 4] {
            layout(closed_form(&self.syms), self.length())
        }
    }

    // ── The logging word buffer ──────────────────────────────────────────────────────────────────────────────────────

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Op {
        Load(usize),
        Store(usize),
    }

    /// Far above any check here (each check has at most ~1500 crossings); a looping mutant panics here.
    const LOG_CAP: usize = 20_000;

    struct Logged {
        words: Vec<FreeGroupWord>,
        log: RefCell<Vec<Op>>,
    }

    impl Logged {
        fn new(n: usize) -> Self {
            Self {
                words: vec![FreeGroupWord::default(); n],
                log: RefCell::new(Vec::new()),
            }
        }
        fn record(&self, op: Op) {
            let mut log = self.log.borrow_mut();
            assert!(
                log.len() < LOG_CAP,
                "the test: the access log passed its cap"
            );
            log.push(op);
        }
        fn ops_since(&self, from: usize) -> Vec<Op> {
            self.log.borrow()[from..].to_vec()
        }
        fn len(&self) -> usize {
            self.log.borrow().len()
        }
        fn raw(&self, i: usize) -> [u32; 4] {
            self.words[i].free_group_word
        }
    }

    impl WordBuffer for Logged {
        fn load(&self, i: usize) -> [u32; 4] {
            self.record(Op::Load(i));
            self.words[..].load(i)
        }
        fn store(&mut self, i: usize, w: [u32; 4]) {
            self.record(Op::Store(i));
            self.words[..].store(i, w);
        }
    }

    type Substep = fn(&mut CrossingHook, &mut Logged, u32, SubstepCrossings) -> u32;

    /// A substep's crossings, in order, as the march hands them to `on_substep`: at most
    /// [`MAX_CROSSINGS_PER_SUBSTEP`] (one per cut, payload §3), the unused slots zero.
    fn substep_crossings(c: &[u32]) -> SubstepCrossings {
        assert!(
            c.len() <= MAX_CROSSINGS_PER_SUBSTEP as usize,
            "the test: a substep drew more crossings than the capacity"
        );
        let mut out = SubstepCrossings::default();
        out.symbols[..c.len()].copy_from_slice(c);
        out.count = c.len() as u32;
        out
    }
    type Cross = fn(&mut CrossingHook, &mut Logged, u32, u32) -> u32;

    fn real_substep(h: &mut CrossingHook, b: &mut Logged, pa: u32, c: SubstepCrossings) -> u32 {
        on_substep(h, b, pa, c)
    }

    fn real_cross(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        h.crossing(b, pa, s)
    }

    // ── Strategies ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A reduced word of `1..=max` symbols from a first symbol and digits.
    fn reduced_word(min: usize, max: usize) -> impl Strategy<Value = Vec<u32>> {
        (
            0u32..4,
            proptest::collection::vec(0usize..3, (min - 1)..max),
        )
            .prop_map(|(d0, es)| {
                let mut w = vec![d0];
                for e in es {
                    let p = *w.last().unwrap();
                    w.push(CONT[e][p as usize]);
                }
                w
            })
    }

    /// A stream where, at each symbol, the inverse of the model's last symbol is likely (cancellation-heavy).
    fn cancelling_stream() -> impl Strategy<Value = Vec<u32>> {
        proptest::collection::vec((0u32..4, 0u32..3), 0..240).prop_map(|draws| {
            let mut m = Model::default();
            let mut out = Vec::new();
            for (s, coin) in draws {
                let s = match (coin, m.syms.last()) {
                    (0, Some(&p)) => INV[p as usize],
                    _ => s,
                };
                m.push(s);
                out.push(s);
            }
            out
        })
    }

    /// A stream that reaches 76 symbols and then wobbles at the cap: a reduced 76-symbol word, then a random tail.
    fn at_cap_stream() -> impl Strategy<Value = Vec<u32>> {
        (
            reduced_word(76, 76),
            proptest::collection::vec(0u32..4, 0..16),
        )
            .prop_map(|(mut w, tail)| {
                w.extend(tail);
                w
            })
    }

    /// A 77-symbol stream of small W: `a` (d₀ = 0), `zeros` zero digits (more `a`), then a short reduced tail, so the first
    /// 76 have W < 3^(76 − zeros); then a 77th non-cancelling symbol.
    fn small_w_77() -> impl Strategy<Value = Vec<u32>> {
        (
            60usize..=75,
            proptest::collection::vec(0usize..3, 0..16),
            0usize..3,
        )
            .prop_map(|(zeros, es, e77)| {
                let mut w = vec![0u32; zeros.min(CAP)];
                let mut i = 0;
                while w.len() < CAP {
                    let p = *w.last().unwrap();
                    w.push(CONT[*es.get(i).unwrap_or(&0)][p as usize]);
                    i += 1;
                }
                let p = *w.last().unwrap();
                w.push(CONT[e77][p as usize]);
                w
            })
    }

    fn any_stream() -> impl Strategy<Value = Vec<u32>> {
        prop_oneof![
            proptest::collection::vec(0u32..4, 0..240),
            cancelling_stream(),
            at_cap_stream(),
            small_w_77(),
        ]
    }

    /// A lockstep march: `n` samples, each a list of substeps, each with 0 to `MAX_CROSSINGS_PER_SUBSTEP` (2, one per cut)
    /// crossings (mostly none).
    fn march() -> impl Strategy<Value = Vec<Vec<Vec<u32>>>> {
        let substep = prop_oneof![
            6 => Just(Vec::new()),
            2 => proptest::collection::vec(0u32..4, 1..=1),
            1 => proptest::collection::vec(0u32..4, 2..=MAX_CROSSINGS_PER_SUBSTEP as usize),
        ];
        proptest::collection::vec(proptest::collection::vec(substep, 0..120), 1..=5)
    }

    // ── The binding, its index, the write count ──────────────────────────────────────────────────────────────────────

    /// Runs a lockstep march: for each substep index, each sample in turn. On every substep: writes == crossings; no access
    /// at all with no crossing; reads ≤ crossings; every access at the sample's own index; and every word in the buffer is
    /// the model's (compared at once, never accumulated).
    fn check_march(step: Substep, march: &[Vec<Vec<u32>>]) -> Result<(), TestCaseError> {
        let n = march.len();
        let mut buf = Logged::new(n);
        let mut hooks: Vec<CrossingHook> = (0..n).map(CrossingHook::new).collect();
        let mut models = vec![Model::default(); n];
        let mut pa = vec![0u32; n];
        let mut crossings = 0usize;
        let steps = march.iter().map(Vec::len).max().unwrap_or(0);
        for t in 0..steps {
            for i in 0..n {
                let Some(c) = march[i].get(t) else { continue };
                let from = buf.len();
                pa[i] = step(&mut hooks[i], &mut buf, pa[i], substep_crossings(c));
                let ops = buf.ops_since(from);
                for op in &ops {
                    let (Op::Load(j) | Op::Store(j)) = *op;
                    prop_assert_eq!(
                        j,
                        i,
                        "a crossing of sample {} touched the word at index {}",
                        i,
                        j
                    );
                }
                if c.is_empty() {
                    prop_assert!(
                        ops.is_empty(),
                        "the word buffer was touched on a substep with no crossing: {:?}",
                        ops
                    );
                }
                let stores = ops.iter().filter(|o| matches!(o, Op::Store(_))).count();
                let loads = ops.len() - stores;
                prop_assert_eq!(
                    stores,
                    c.len(),
                    "word-buffer writes != crossings on a substep"
                );
                prop_assert!(
                    loads <= c.len(),
                    "more word reads than crossings on a substep"
                );
                crossings += c.len();
                for &s in c {
                    models[i].push(s);
                }
                for (j, m) in models.iter().enumerate() {
                    prop_assert_eq!(
                        buf.raw(j),
                        m.packed(),
                        "the word at index {} is not the model's",
                        j
                    );
                }
            }
        }
        let stores = buf
            .log
            .borrow()
            .iter()
            .filter(|o| matches!(o, Op::Store(_)))
            .count();
        prop_assert_eq!(
            stores,
            crossings,
            "word-buffer writes over the march != crossings"
        );
        for (i, m) in models.iter().enumerate() {
            prop_assert_eq!(
                sample_word(&buf, i),
                m.packed(),
                "sample_word({}) is not the model's word",
                i
            );
        }
        Ok(())
    }

    #[test]
    fn binding_same_index() {
        prop::run(&march(), |m| check_march(real_substep, &m));
    }

    /// A substep whose hook points at the next sample's word.
    #[cfg(feature = "controls")]
    fn substep_next_index(
        h: &mut CrossingHook,
        b: &mut Logged,
        pa: u32,
        c: SubstepCrossings,
    ) -> u32 {
        let mut other = *h;
        other.index = (h.index + 1) % b.words.len().max(1);
        let out = on_substep(&mut other, b, pa, c);
        h.prev = other.prev;
        out
    }

    negative_control!(
    binding_same_index,
    "a hook writing the next sample's word must fail (needs a march of 2+ samples with a crossing)",
    expected = "touched the word at index",
    check_march(substep_next_index, &[vec![vec![0]], vec![vec![]]]).unwrap()
);

    #[test]
    fn write_count_equals_crossings() {
        prop::run(&march(), |m| check_march(real_substep, &m));
    }

    /// A substep that reads the word every substep, crossing or not.
    #[cfg(feature = "controls")]
    fn substep_reading_always(
        h: &mut CrossingHook,
        b: &mut Logged,
        pa: u32,
        c: SubstepCrossings,
    ) -> u32 {
        let _ = b.load(h.index);
        on_substep(h, b, pa, c)
    }

    negative_control!(
        write_count_equals_crossings,
        "a per-step path that reads the word on every substep must fail",
        expected = "touched on a substep with no crossing",
        prop::run(&march(), |m| check_march(substep_reading_always, &m))
    );

    #[test]
    fn write_count_one_store_per_crossing() {
        // A fixed march: a sample with two crossings (the capacity, one per cut) in one substep, then a pop, empty
        // substeps, a push, a full substep that pushes and pops, beside an idle sample.
        let m = vec![
            vec![vec![0, 2], vec![3], vec![], vec![2], vec![2, 3], vec![]],
            vec![vec![], vec![], vec![]],
        ];
        check_march(real_substep, &m).unwrap();
    }

    /// A substep that applies only the first of its crossings (one write per substep, not per crossing).
    #[cfg(feature = "controls")]
    fn substep_first_only(
        h: &mut CrossingHook,
        b: &mut Logged,
        pa: u32,
        c: SubstepCrossings,
    ) -> u32 {
        let first = SubstepCrossings {
            count: c.count.min(1),
            ..c
        };
        on_substep(h, b, pa, first)
    }

    negative_control!(
        write_count_one_store_per_crossing,
        "a substep that writes once however many crossings it has must fail",
        expected = "word-buffer writes != crossings",
        check_march(
            substep_first_only,
            &[
                vec![vec![0, 2], vec![3], vec![], vec![2], vec![2, 3], vec![]],
                vec![vec![], vec![], vec![]]
            ]
        )
        .unwrap()
    );

    /// The binding's layout: the word buffer has a slot of its own, apart from SimState's; its entry is one 16 B
    /// `vec4<u32>`; SimState is 128 / 176 B at align 8 (with the collision floor's record, the lagged n̂ register and the
    /// re-boot's two u32s), so it holds no 16-aligned word member (payload §0).
    fn check_layout(word_slot: (u32, u32), state_slot: (u32, u32), sizes: [(usize, usize); 3]) {
        assert_ne!(
            word_slot, state_slot,
            "the word buffer shares SimState's binding slot"
        );
        assert_eq!(
            sizes[0],
            (16, 16),
            "the word entry is not one 16 B vec4<u32>"
        );
        assert_eq!(
            sizes[1],
            (128, 8),
            "SimStateBase is not 128 B at align 8 (no word member)"
        );
        assert_eq!(
            sizes[2],
            (176, 8),
            "SimStateFTLE is not 176 B at align 8 (no word member)"
        );
    }

    fn layout_sizes() -> [(usize, usize); 3] {
        [
            (size_of::<FreeGroupWord>(), align_of::<FreeGroupWord>()),
            (size_of::<SimStateBase>(), align_of::<SimStateBase>()),
            (size_of::<SimStateFTLE>(), align_of::<SimStateFTLE>()),
        ]
    }

    #[test]
    fn binding_is_its_own() {
        check_layout(
            (WORD_GROUP, WORD_BINDING),
            (SIMSTATE_GROUP, SIMSTATE_BINDING),
            layout_sizes(),
        );
    }

    negative_control!(
        binding_is_its_own,
        "a word inline in SimState (its size grown by 16 B, its slot SimState's) must fail",
        expected = "shares SimState's binding slot",
        check_layout(
            (SIMSTATE_GROUP, SIMSTATE_BINDING),
            (SIMSTATE_GROUP, SIMSTATE_BINDING),
            layout_sizes()
        )
    );

    // ── last_symbol mirrors prev ─────────────────────────────────────────────────────────────────────────────────────

    /// Streams through the hook one crossing at a time from `pa0`. After every crossing: with 1 ≤ length ≤ 76,
    /// `last_symbol` is the model's final symbol; bits other than 8–9 are `pa0`'s; once truncated, packed_a is unchanged.
    fn check_mirror(cross: Cross, stream: &[u32], pa0: u32) -> Result<(), TestCaseError> {
        let mut buf = Logged::new(1);
        let mut hook = CrossingHook::new(0);
        let mut m = Model::default();
        let mut pa = pa0;
        for &s in stream {
            let was_truncated = m.truncated;
            let before = pa;
            pa = cross(&mut hook, &mut buf, pa, s);
            m.push(s);
            prop_assert_eq!(buf.raw(0), m.packed(), "the word is not the model's");
            prop_assert_eq!(
                pa & !(0b11 << 8),
                pa0 & !(0b11 << 8),
                "a packed_a bit other than 8–9 changed"
            );
            let len = fgw_length_raw(buf.raw(0));
            if (1..=76).contains(&len) {
                prop_assert_eq!(
                    (pa >> 8) & 3,
                    *m.syms.last().unwrap(),
                    "last_symbol is not the word's final symbol"
                );
            }
            if was_truncated {
                prop_assert_eq!(
                    pa,
                    before,
                    "packed_a changed on a crossing after truncation"
                );
            }
        }
        Ok(())
    }

    fn mirror_cases() -> impl Strategy<Value = (Vec<u32>, u32)> {
        (any_stream(), any::<u32>())
    }

    #[test]
    fn last_symbol_mirrors_prev() {
        prop::run(&mirror_cases(), |(s, pa)| check_mirror(real_cross, &s, pa));
    }

    /// A crossing that leaves last_symbol as it was on a pop (mirrors only the push).
    #[cfg(feature = "controls")]
    fn cross_pop_unmirrored(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        let before = fgw_length_raw(b.raw(h.index));
        let out = h.crossing(b, pa, s);
        let after = fgw_length_raw(b.raw(h.index));
        if after < before {
            (out & !(0b11 << 8)) | (pa & (0b11 << 8))
        } else {
            out
        }
    }

    negative_control!(
        last_symbol_mirrors_prev,
        "a pop that does not mirror the new prev must fail",
        expected = "last_symbol is not the word's final symbol",
        // a b A: after the pop of b by B, last_symbol must be a (0), not b (2).
        check_mirror(cross_pop_unmirrored, &[0, 2, 3], 0).unwrap()
    );

    #[test]
    fn last_symbol_keeps_other_bits() {
        prop::run(&mirror_cases(), |(s, pa)| check_mirror(real_cross, &s, pa));
    }

    /// A crossing whose set also clears bit 10, the first reserved descriptor bit.
    #[cfg(feature = "controls")]
    fn cross_clearing_bit_10(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        h.crossing(b, pa, s) & !(1 << 10)
    }

    negative_control!(
        last_symbol_keeps_other_bits,
        "a set that clobbers a reserved bit must fail",
        expected = "a packed_a bit other than 8–9 changed",
        check_mirror(cross_clearing_bit_10, &[0], u32::MAX).unwrap()
    );

    // ── The Horner packing in 121 bits ───────────────────────────────────────────────────────────────────────────────

    /// Pushes the reduced `word` through the hook and checks the stored word bit for bit against the closed form, W within
    /// 121 bits, the length field `word.len()`.
    fn check_packing(cross: Cross, word: &[u32]) -> Result<(), TestCaseError> {
        let mut buf = Logged::new(1);
        let mut hook = CrossingHook::new(0);
        let mut pa = 0;
        for &s in word {
            pa = cross(&mut hook, &mut buf, pa, s);
        }
        let w = closed_form(word);
        prop_assert!(w < 1u128 << 121, "a 76-symbol word does not fit 121 bits");
        let got = buf.raw(0);
        prop_assert_eq!(
            got,
            layout(w, word.len() as u32),
            "packing is not the closed form for {:?}",
            word
        );
        prop_assert_eq!(
            got[3] >> 25,
            word.len() as u32,
            "the length field is not .w bits 25–31"
        );
        Ok(())
    }

    #[test]
    fn packing_closed_form() {
        prop::run(
            &prop_oneof![reduced_word(76, 76), reduced_word(1, 76)],
            |w| check_packing(real_cross, &w),
        );
        // The extremes: the largest 76-symbol W (B, then digit 2 throughout) needs bit 120; all-`a` is W = 0.
        let mut big = vec![3u32];
        while big.len() < CAP {
            let p = *big.last().unwrap();
            big.push(CONT[2][p as usize]);
        }
        assert!(
            closed_form(&big) >= 1u128 << 120,
            "the largest word does not reach bit 120"
        );
        assert_eq!(closed_form(&big), 4 * 3u128.pow(75) - 1);
        check_packing(real_cross, &big).unwrap();
        check_packing(real_cross, &[0; CAP]).unwrap();
    }

    /// A crossing that loses `.w` bit 24, W's bit 120.
    #[cfg(feature = "controls")]
    fn cross_losing_bit_120(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        let out = h.crossing(b, pa, s);
        let mut w = b.raw(h.index);
        w[3] &= !(1 << 24);
        b.words[h.index].free_group_word = w;
        out
    }

    negative_control!(
        packing_closed_form,
        "a packing without W's top bit must fail on the largest word",
        expected = "packing is not the closed form",
        {
            let mut big = vec![3u32];
            while big.len() < CAP {
                let p = *big.last().unwrap();
                big.push(CONT[2][p as usize]);
            }
            check_packing(cross_losing_bit_120, &big).unwrap()
        }
    );

    type Mul3 = fn([u32; 4], u32) -> [u32; 4];

    fn check_mul3(mul3: Mul3, v: u128, e: u32) -> Result<(), TestCaseError> {
        let limbs = [
            v as u32,
            (v >> 32) as u32,
            (v >> 64) as u32,
            (v >> 96) as u32,
        ];
        let r = mul3(limbs, e);
        let got = r[0] as u128 | (r[1] as u128) << 32 | (r[2] as u128) << 64 | (r[3] as u128) << 96;
        prop_assert_eq!(got, 3 * v + e as u128, "fgw_mul3_add is not 3v + e");
        Ok(())
    }

    #[test]
    fn packing_mul3_add() {
        prop::run(&(0u128..(1u128 << 126), 0u32..3), |(v, e)| {
            check_mul3(fgw_mul3_add, v, e)
        });
        // Carries through every limb.
        check_mul3(fgw_mul3_add, (1u128 << 126) - 1, 2).unwrap();
        check_mul3(
            fgw_mul3_add,
            0x5555_5555_5555_5555_5555_5555_5555_5555 >> 1,
            2,
        )
        .unwrap();
    }

    /// `fgw_mul3_add` dropping the carry into the top limb.
    #[cfg(feature = "controls")]
    fn mul3_no_top_carry(v: [u32; 4], e: u32) -> [u32; 4] {
        let mut r = fgw_mul3_add(v, e);
        r[3] = v[3].wrapping_mul(3);
        r
    }

    negative_control!(
        packing_mul3_add,
        "a multiply losing the carry into limb 3 must fail",
        expected = "fgw_mul3_add is not 3v + e",
        check_mul3(mul3_no_top_carry, (1u128 << 126) - 1, 2).unwrap()
    );

    // ── Against the reference reducer ────────────────────────────────────────────────────────────────────────────────

    /// Streams through the hook; after every symbol, the stored word is the model's, bit for bit.
    fn check_vs_model(cross: Cross, stream: &[u32]) -> Result<(), TestCaseError> {
        let mut buf = Logged::new(1);
        let mut hook = CrossingHook::new(0);
        let mut m = Model::default();
        let mut pa = 0;
        for (k, &s) in stream.iter().enumerate() {
            pa = cross(&mut hook, &mut buf, pa, s);
            m.push(s);
            prop_assert_eq!(
                buf.raw(0),
                m.packed(),
                "the word is not the reference's after symbol {}",
                k
            );
        }
        Ok(())
    }

    #[test]
    fn vs_reference_streams() {
        prop::run(&any_stream(), |s| check_vs_model(real_cross, &s));
    }

    /// A crossing that checks the cap before the free reduction: a cancelling symbol at 76 truncates.
    #[cfg(feature = "controls")]
    fn cross_cap_first(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        let w = b.raw(h.index);
        if fgw_length_raw(w) == 76 {
            let mut t = w;
            t[3] = (t[3] & 0x01ff_ffff) | (SENTINEL << 25);
            b.store(h.index, t);
            return pa;
        }
        h.crossing(b, pa, s)
    }

    negative_control!(
        vs_reference_streams,
        "an append checking the cap before the pop must fail",
        expected = "the word is not the reference's",
        prop::run(&at_cap_stream(), |s| {
            // Force a cancelling symbol right at the cap.
            let mut s = s;
            s.truncate(CAP);
            let last = s[CAP - 1];
            s.push(INV[last as usize]);
            check_vs_model(cross_cap_first, &s)
        })
    );

    #[test]
    fn vs_reference_small_w_77() {
        prop::run(&small_w_77(), |s| check_vs_model(real_cross, &s));
    }

    /// A crossing that truncates on numeric overflow (W ≥ 2^119 before the push), not the length cap.
    #[cfg(feature = "controls")]
    fn cross_overflow_rule(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        let w = b.raw(h.index);
        let len = fgw_length_raw(w);
        if len == 76 && w[3] & 0x01ff_ffff < (1 << 23) {
            // W < 2^119: 3W + e fits, so the overflow rule would push a 77th; show that as length 77.
            let mut t = w;
            t[3] = (t[3] & 0x01ff_ffff) | (77 << 25);
            b.store(h.index, t);
            return pa;
        }
        h.crossing(b, pa, s)
    }

    negative_control!(
    vs_reference_small_w_77,
    "a truncation by numeric overflow instead of the length cap must fail on a small-W 77-symbol word",
    expected = "the word is not the reference's",
    prop::run(&small_w_77(), |s| check_vs_model(cross_overflow_rule, &s))
);

    type Reduce = fn(&[u32]) -> (Vec<u32>, bool, [u32; 4]);

    fn pr_reduce(stream: &[u32]) -> (Vec<u32>, bool, [u32; 4]) {
        let r = pr_ref::reduce(stream);
        let p = pr_ref::packed(&r);
        (r.symbols, r.truncated, p)
    }

    /// The PR's reference reducer (a deliverable) against the model here.
    fn check_pr_reference(reduce: Reduce, stream: &[u32]) -> Result<(), TestCaseError> {
        let mut m = Model::default();
        for &s in stream {
            m.push(s);
        }
        let (syms, truncated, packed) = reduce(stream);
        prop_assert_eq!(
            &syms,
            &m.syms,
            "the reference reducer's symbols are not the model's"
        );
        prop_assert_eq!(
            truncated,
            m.truncated,
            "the reference reducer's truncation is not the model's"
        );
        prop_assert_eq!(
            packed,
            m.packed(),
            "the reference reducer's packing is not the model's"
        );
        Ok(())
    }

    #[test]
    fn vs_reference_pr_reducer() {
        prop::run(&any_stream(), |s| check_pr_reference(pr_reduce, &s));
    }

    #[cfg(feature = "controls")]
    fn pr_reduce_never_truncated(stream: &[u32]) -> (Vec<u32>, bool, [u32; 4]) {
        let (s, _, p) = pr_reduce(stream);
        (s, false, p)
    }

    negative_control!(
        vs_reference_pr_reducer,
        "a reducer that never reports truncation must fail",
        expected = "the reference reducer's truncation is not the model's",
        check_pr_reference(pr_reduce_never_truncated, &[0; 77]).unwrap()
    );

    // ── The truncation sentinel ──────────────────────────────────────────────────────────────────────────────────────

    /// Unit checks of the length cap through the hook:
    /// - `a`×76 (W = 0) and `a`×75 `b` (W = 1) plus each non-cancelling 77th symbol: length 127, `fgw_truncated`,
    ///   reduced length invalid, retained prefix 76, W's bits kept; then every symbol (inverse included) is ignored;
    /// - the inverse at 76 pops to 75, not truncated;
    /// - pops from 76 down to 0 decrement the length by one each;
    /// - a 75-symbol word of large W takes its 76th symbol without truncating.
    fn check_truncation(cross: Cross) {
        let feed = |stream: &[u32]| {
            let mut buf = Logged::new(1);
            let mut hook = CrossingHook::new(0);
            let mut pa = 0;
            let mut lens = Vec::new();
            for &s in stream {
                pa = cross(&mut hook, &mut buf, pa, s);
                lens.push(fgw_length_raw(buf.raw(0)));
            }
            (buf.raw(0), lens)
        };
        let mut w1 = vec![0u32; 75];
        w1.push(2); // a→b is digit 1: W = 1
        for base in [vec![0u32; 76], w1] {
            let last = *base.last().unwrap();
            let w76 = layout(closed_form(&base), 76);
            assert!(closed_form(&base) <= 1, "the fixture's W is not small");
            for s in (0..4).filter(|&s| s != INV[last as usize]) {
                let mut stream = base.clone();
                stream.push(s);
                let (w, _) = feed(&stream);
                assert_eq!(
                    fgw_length_raw(w),
                    127,
                    "a 77th symbol does not read length 127 (W small)"
                );
                assert!(fgw_truncated(w), "a 77th symbol does not read truncated");
                assert!(
                    !fgw_reduced_length_valid(w),
                    "a truncated word's reduced length reads valid"
                );
                assert_eq!(
                    fgw_retained_prefix_length(w),
                    76,
                    "the retained prefix is not 76"
                );
                assert_eq!(w[..3], w76[..3], "truncation changed W's low bits");
                assert_eq!(
                    w[3] & 0x01ff_ffff,
                    w76[3] & 0x01ff_ffff,
                    "truncation changed W's high bits"
                );
                for later in [0u32, 1, 2, 3, INV[last as usize], INV[s as usize]] {
                    let mut more = stream.clone();
                    more.push(later);
                    assert_eq!(
                        feed(&more).0,
                        w,
                        "a crossing after truncation changed the word"
                    );
                }
            }
            let mut pop = base.clone();
            pop.push(INV[last as usize]);
            let (w, _) = feed(&pop);
            assert_eq!(
                fgw_length_raw(w),
                75,
                "the inverse at 76 symbols is not a pop"
            );
        }
        // Pops from 76 down to 0.
        let mut word = vec![1u32];
        while word.len() < CAP {
            let p = *word.last().unwrap();
            word.push(CONT[word.len() % 3][p as usize]);
        }
        let mut stream = word.clone();
        for &s in word.iter().rev() {
            stream.push(INV[s as usize]);
        }
        let (w, lens) = feed(&stream);
        for k in 0..CAP {
            assert_eq!(
                lens[CAP + k],
                (CAP - 1 - k) as u32,
                "a reduction pop does not decrement the length"
            );
        }
        assert_eq!(w, [0; 4], "popping every symbol does not clear the word");
        // 75 symbols of large W, then a 76th: not truncated.
        let mut big = vec![3u32];
        while big.len() < CAP {
            let p = *big.last().unwrap();
            big.push(CONT[2][p as usize]);
        }
        let (w, _) = feed(&big);
        assert_eq!(
            fgw_length_raw(w),
            76,
            "the 76th symbol of a large-W word truncated it"
        );
    }

    #[test]
    fn truncation_sentinel() {
        check_truncation(real_cross);
    }

    /// A crossing whose cap is one late: the 77th symbol reads length 77.
    #[cfg(feature = "controls")]
    fn cross_late_cap(h: &mut CrossingHook, b: &mut Logged, pa: u32, s: u32) -> u32 {
        let out = h.crossing(b, pa, s);
        let mut w = b.raw(h.index);
        if fgw_length_raw(w) == 127 {
            w[3] = (w[3] & 0x01ff_ffff) | (77 << 25);
            b.words[h.index].free_group_word = w;
        }
        out
    }

    negative_control!(
        truncation_sentinel,
        "a cap that lets a 77th symbol in must fail",
        expected = "a 77th symbol does not read length 127",
        check_truncation(cross_late_cap)
    );
}
