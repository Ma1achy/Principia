//! Branch-cut crossing detection (`kernel::word::crossing`; integrator contract Part 5, the τ tie rule; dd_simstate_payload
//! §3), on the synthetic fixtures of `fixtures/crossings/segments.json`, at f32 and f64: each case gives two cuts'
//! signed distances directly, with no segment gate (both open), so the sort is exercised on cuts with distinct
//! distances. The cuts of symbolic_dynamics_contract §1, which share one distance and choose by segment gate, are
//! checked from positions by `crossing_segment_gate`, `crossing_state_cuts` and `crossing_published_words`.
//! - A double crossing in one substep orders by `τ`; equal `τ` uses the cut ID; an endpoint exactly on the
//!   cut follows the half-open rule (`crossing_order`).
//! - A cross-and-recross inside one macro-step yields both crossings, and the word they leave
//!   (`crossing_every_substep`).
//! - A segment crossing both cuts near their shared endpoint appends in `τ` order, distances below f32's
//!   product range included; the product comparison against the exact one (`crossing_tau_sort`).
//! - Endpoints exactly on a cut, `−0` and subnormals among them, give no duplicate or missed crossing
//!   (`crossing_half_open`), on the CPU; the GPU arm is not tested here.
//! - The segment gate (integrator contract Part 5): read at the substep's non-negative endpoint, exclusive gates
//!   crossing one cut at most (`crossing_segment_gate`).
//! - §1's cuts from positions: `d`'s sign against the shape sphere's `n_w`, the classifier against the exact longest
//!   side, and loops about each collision point reading `A`, `b` and Appendix B's `aB` (`crossing_state_cuts`).
//! - The published words' cross-check: ten orbits of the PRL's Table I read their published words up to the
//!   symmetries [`symmetry`] allows, from `fixtures/crossings/prl_orbits.json` (`crossing_published_words`).
//! - §1's body map: of the six labellings of those orbits, only ours and its outer swap read the published words
//!   (`crossing_body_relabelling`).
//! - A march that starts on the cut, or a rounding from it, each way (`crossing_start_on_cut`), and what a coarse
//!   substep reads wrongly (`crossing_substep_limits`), from `fixtures/crossings/position_marches.json` (integrator
//!   contract Part 5).
//! - No subnormal `d` feeds the side: a distance below the normal range reads zero though its float would
//!   round up to the least normal (`crossing_no_subnormal_distance`).
//!
//! Each check takes the detector as a function, so its control runs the same check on a faulty one.

use kernel::payload::{fgw_length_raw, sd_last_symbol, FreeGroupWord, FGW_NO_SYMBOL};
use kernel::real::IeeeBits;
use kernel::word::crossing::{negative, product_less, reads_as_zero, signed_distance};
use kernel::word::{
    fgw_decode, set_last_symbol, state_cuts, substep_crossings, CrossingDetector, CrossingHook,
    CutDistances,
};
use proptest::prelude::*;
use validation::reference::free_group::reduce;
use validation::{negative_control, prop};

/// A float the fixtures are read at: f32 or f64, each fixture value exact at both.
trait Fixture: IeeeBits {
    fn of(v: f64) -> Self;
    /// `v` rounded to the precision, not required exact.
    fn of_rounded(v: f64) -> Self;
    /// The negative subnormal of least magnitude, and the negative normal of least magnitude.
    fn negative_subnormal() -> Self;
    fn negative_least_normal() -> Self;
}

impl Fixture for f32 {
    fn of(v: f64) -> f32 {
        let x = v as f32;
        assert_eq!(f64::from(x), v, "the fixture value {v} is not exact at f32");
        x
    }
    fn of_rounded(v: f64) -> f32 {
        v as f32
    }
    fn negative_subnormal() -> f32 {
        f32::from_bits(0x8000_0001)
    }
    fn negative_least_normal() -> f32 {
        -f32::MIN_POSITIVE
    }
}

impl Fixture for f64 {
    fn of(v: f64) -> f64 {
        v
    }
    fn of_rounded(v: f64) -> f64 {
        v
    }
    fn negative_subnormal() -> f64 {
        f64::from_bits(0x8000_0000_0000_0001)
    }
    fn negative_least_normal() -> f64 {
        -f64::MIN_POSITIVE
    }
}

/// A detector: one accepted substep's crossings, in order, from the cuts' distances at its start and its end, as
/// symbol codes. [`substep_crossings`], or a control's faulty one.
type Detect<T> = fn(CutDistances<T>, CutDistances<T>) -> Vec<u32>;

fn detect<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
    let c = substep_crossings(start, end);
    c.symbols[..c.count as usize].to_vec()
}

fn symbol(s: &str) -> u32 {
    match s {
        "a" => 0,
        "A" => 1,
        "b" => 2,
        "B" => 3,
        _ => panic!("{s} is not a symbol"),
    }
}

/// One fixture case: the cuts' distances at a march's accepted endpoints, and each substep's crossings.
struct Case {
    name: String,
    fixture: String,
    endpoints: Vec<(f64, f64)>,
    crossings: Vec<Vec<u32>>,
}

fn cases() -> Vec<Case> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/crossings/segments.json"
    );
    let text = std::fs::read_to_string(path).expect("read the crossings fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| Case {
            name: c["name"].as_str().expect("name").into(),
            fixture: c["fixture"].as_str().expect("fixture").into(),
            endpoints: c["endpoints"]
                .as_array()
                .expect("endpoints")
                .iter()
                .map(|e| (e[0].as_f64().expect("a"), e[1].as_f64().expect("b")))
                .collect(),
            crossings: c["crossings"]
                .as_array()
                .expect("crossings")
                .iter()
                .map(|s| {
                    s.as_array()
                        .expect("a substep")
                        .iter()
                        .map(|x| symbol(x.as_str().expect("a symbol")))
                        .collect()
                })
                .collect(),
        })
        .collect()
}

/// The fixture's cases of `fixture`; at least one.
fn fixture(fixture: &str) -> Vec<Case> {
    let cases: Vec<Case> = cases()
        .into_iter()
        .filter(|c| c.fixture == fixture)
        .collect();
    assert!(!cases.is_empty(), "no fixture case is {fixture:?}");
    cases
}

fn at<T: Fixture>(e: (f64, f64)) -> CutDistances<T> {
    CutDistances::ungated(T::of(e.0), T::of(e.1))
}

/// Each case's substeps through `detect`, at `T`: each substep's crossings are the fixture's.
fn check_cases<T: Fixture>(detect: Detect<T>, cases: &[Case]) {
    for case in cases {
        for (i, pair) in case.endpoints.windows(2).enumerate() {
            let got = detect(at::<T>(pair[0]), at::<T>(pair[1]));
            assert_eq!(
                got,
                case.crossings[i],
                "{} at {}, substep {i}: crossings out of order or miscounted",
                case.name,
                T::NAME
            );
        }
    }
}

// ── crossing_order ───────────────────────────────────────────────────────────────────────────────────────────────────

fn check_order(d32: Detect<f32>, d64: Detect<f64>) {
    let mut cases = fixture("double crossing in one substep");
    cases.extend(fixture("endpoint exactly on a cut"));
    check_cases(d32, &cases);
    check_cases(d64, &cases);
}

#[test]
fn crossing_order() {
    check_order(detect::<f32>, detect::<f64>);
}

/// A detector with the fixed cut-ID priority alone: `a`'s crossing first, whatever the `τ`.
#[cfg(feature = "controls")]
fn by_cut_id<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
    let mut out = detect(start, end);
    out.sort_by_key(|&s| s >> 1);
    out
}

negative_control!(
    crossing_order,
    "the fixed cut-ID priority alone puts a's crossing first when b's τ is less",
    expected = "crossings out of order or miscounted",
    check_order(by_cut_id::<f32>, by_cut_id::<f64>)
);

// ── crossing_every_substep ───────────────────────────────────────────────────────────────────────────────────────────

/// A march: its crossings, in order, from the cuts' distances at its accepted endpoints. The detector at every
/// accepted substep, or a control's faulty one.
type March = fn(&[CutDistances<f64>]) -> Vec<Vec<u32>>;

/// The sample's `packed_a` before its march: every bit set but `last_symbol`'s, so a write outside it shows.
const PACKED_A: u32 = 0xFFFF_FCFF;

/// [`CrossingDetector`], fed each accepted substep, appending into a one-sample word buffer through its hook: each
/// substep's crossings, and the word they leave, which must be the stream freely reduced.
fn every_substep(endpoints: &[CutDistances<f64>]) -> Vec<Vec<u32>> {
    let mut detector = CrossingDetector::new(endpoints[0]);
    let mut words = [FreeGroupWord {
        free_group_word: [0; 4],
    }];
    let mut hook = CrossingHook::new(0);
    let mut out = Vec::new();
    let mut packed_a = PACKED_A;
    for &end in &endpoints[1..] {
        let mut probe = detector;
        let c = probe.accept(end);
        out.push(c.symbols[..c.count as usize].to_vec());
        packed_a = detector.accept_into(end, &mut hook, &mut words[..], packed_a);
        assert_eq!(
            detector, probe,
            "accept_into moved the detector differently"
        );
    }
    let stream: Vec<u32> = out.concat();
    let reduced = reduce(&stream);
    let word = words[0].free_group_word;
    assert_eq!(fgw_length_raw(word), reduced.length(), "the word's length");
    assert_eq!(
        fgw_decode(word).collect::<Vec<_>>(),
        reduced.symbols,
        "the word is not the crossings freely reduced"
    );
    assert_eq!(
        hook.prev,
        reduced.symbols.last().copied().unwrap_or(FGW_NO_SYMBOL),
        "the hook's prev"
    );
    assert_eq!(
        set_last_symbol(packed_a, 0),
        set_last_symbol(PACKED_A, 0),
        "accept_into changed packed_a outside last_symbol"
    );
    if !reduced.symbols.is_empty() {
        assert_eq!(
            sd_last_symbol(packed_a),
            hook.prev,
            "last_symbol is not the word's last symbol"
        );
    }
    out
}

fn check_every_substep(march: March) {
    for case in fixture("cross-and-recross inside one macro-step") {
        let endpoints: Vec<_> = case.endpoints.iter().map(|&e| at::<f64>(e)).collect();
        let got: Vec<u32> = march(&endpoints).concat();
        assert_eq!(
            got,
            case.crossings.concat(),
            "{}: a crossing inside the macro-step was missed",
            case.name
        );
    }
}

#[test]
fn crossing_every_substep() {
    check_every_substep(every_substep);
    // The first case's word: a and its recrossing cancel, though both are detected.
    let case = &fixture("cross-and-recross inside one macro-step")[0];
    let endpoints: Vec<_> = case.endpoints.iter().map(|&e| at::<f64>(e)).collect();
    assert_eq!(every_substep(&endpoints).concat(), vec![0, 1]);
}

/// Detection once per macro-step: its two endpoints only.
#[cfg(feature = "controls")]
fn per_macro_step(endpoints: &[CutDistances<f64>]) -> Vec<Vec<u32>> {
    vec![detect(endpoints[0], endpoints[endpoints.len() - 1])]
}

negative_control!(
    crossing_every_substep,
    "detection once per macro-step misses a cross-and-recross inside it",
    expected = "a crossing inside the macro-step was missed",
    check_every_substep(per_macro_step)
);

// ── crossing_tau_sort ────────────────────────────────────────────────────────────────────────────────────────────────

/// The exact order of `|x₁|·|y₁|` and `|x₂|·|y₂|`, f32 operands, each product exact in f64 (48 significant bits).
fn exact_order(x1: f32, y1: f32, x2: f32, y2: f32) -> std::cmp::Ordering {
    let p1 = f64::from(x1.abs()) * f64::from(y1.abs());
    let p2 = f64::from(x2.abs()) * f64::from(y2.abs());
    p1.partial_cmp(&p2).expect("finite")
}

/// A normal or zero f32 of either sign, over the whole exponent range, subnormals read as zero.
fn operand() -> impl Strategy<Value = f32> {
    prop_oneof![
        1 => Just(0.0f32),
        1 => Just(-0.0f32),
        1 => (1u32..0x0080_0000).prop_map(f32::from_bits),
        4 => (0x0080_0000u32..0x7F80_0000, any::<bool>())
            .prop_map(|(bits, neg)| f32::from_bits(bits | if neg { 0x8000_0000 } else { 0 })),
        // Exponents −1 to 2 only, so the products' exponents often meet and the significands' product decides.
        4 => (0x3F00_0000u32..0x4100_0000, any::<bool>())
            .prop_map(|(bits, neg)| f32::from_bits(bits | if neg { 0x8000_0000 } else { 0 })),
    ]
}

/// The products' comparison: `less` against the exact order at f32, where a subnormal reads as zero. Exactly less is
/// less or (by the one rounding) a tie; a tie or greater is never less; and at f64, on normal products that neither
/// overflow nor underflow, it is the plain product comparison.
fn check_product_less(
    less32: fn(f32, f32, f32, f32) -> bool,
    less64: fn(f64, f64, f64, f64) -> bool,
) {
    let flush = |x: f32| if x.is_subnormal() { 0.0 } else { x };
    prop::run(
        &(operand(), operand(), operand(), operand()),
        |(x1, y1, x2, y2)| {
            let exact = exact_order(flush(x1), flush(y1), flush(x2), flush(y2));
            let less = less32(x1, y1, x2, y2);
            let more = less32(x2, y2, x1, y1);
            prop_assert!(
                !(less && more),
                "both orders hold: {x1:e}·{y1:e} against {x2:e}·{y2:e}"
            );
            match exact {
                std::cmp::Ordering::Less => {
                    prop_assert!(!more, "{x1:e}·{y1:e} < {x2:e}·{y2:e} read as greater")
                }
                std::cmp::Ordering::Equal => {
                    prop_assert!(!less && !more, "{x1:e}·{y1:e} = {x2:e}·{y2:e} not a tie")
                }
                std::cmp::Ordering::Greater => {
                    prop_assert!(!less, "{x1:e}·{y1:e} > {x2:e}·{y2:e} read as less")
                }
            }
            let w = |x: f32| f64::from(x) * 2f64.powi(100);
            let (u1, v1, u2, v2) = (w(flush(x1)), w(flush(y1)), w(flush(x2)), w(flush(y2)));
            let plain = (u1 * v1).abs() < (u2 * v2).abs();
            prop_assert_eq!(
                less64(u1, v1, u2, v2),
                plain,
                "f64 against the plain product"
            );
            Ok(())
        },
    );
    // The boundaries: equal exponents, significands one ulp apart, and one exponent apart with the significands reversed.
    let one_up = f32::from_bits(1.5f32.to_bits() + 1);
    assert!(less32(1.5, 1.0, one_up, 1.0), "one ulp apart");
    assert!(!less32(1.5, 1.0, 1.5, 1.0), "equal is not less");
    assert!(less32(1.75, 1.0, 1.0, 2.0), "one exponent apart");
    assert!(
        less32(1.0, 1.75, 1.5, 1.5),
        "1.75 < 2.25: a significands' product past 2 carries into the exponent"
    );
    assert!(!less32(1.5, 1.5, 1.0, 1.75), "2.25 > 1.75");
    assert!(
        less64(1.0, 1.75, 1.5, 1.5) && !less64(1.5, 1.5, 1.0, 1.75),
        "2.25 against 1.75 at f64"
    );
    assert!(!less32(1.0, 2.0, 1.75, 1.0), "one exponent apart, reversed");
    assert!(
        less32(0.0, 1.0, 1.0, 1.0),
        "zero is less than a nonzero product"
    );
    assert!(
        !less32(1.0, 1.0, 0.0, 1.0),
        "a nonzero product is not less than zero"
    );
    assert!(!less32(0.0, 1.0, 1.0, 0.0), "two zeros tie");
    // A zero factor beside the largest finite one is zero, whichever factor it is: never zero's exponent field plus
    // the largest exponent, which would read as about 1, above 0.5.
    let big = f32::MAX;
    assert!(
        less32(0.0, big, 0.5, 1.0) && less32(big, 0.0, 0.5, 1.0),
        "a zero factor beside a large one"
    );
    assert!(
        !less32(0.5, 1.0, 0.0, big) && !less32(0.5, 1.0, big, 0.0),
        "a zero factor beside a large one"
    );
    assert!(
        less64(0.0, f64::MAX, 0.5, 1.0) && less64(f64::MAX, 0.0, 0.5, 1.0),
        "a zero factor beside a large one at f64"
    );
}

fn check_tau_sort(d32: Detect<f32>, d64: Detect<f64>) {
    let cases = fixture("crossing both cuts near their shared endpoint");
    check_cases(d32, &cases);
    check_cases(d64, &cases);
    // A near-tie one ulp apart: `a` from −1 to `x`, `b` from −1 to the float above `x`, so `τ_b < τ_a` by an ulp and
    // `b` first; with the two swapped, `a` first. No tolerance merges them.
    for x in [0.75f32, 1.0, 3.0] {
        let up = f32::from_bits(x.to_bits() + 1);
        let start = CutDistances::ungated(-1.0f32, -1.0);
        assert_eq!(
            d32(start, CutDistances::ungated(x, up)),
            vec![2, 0],
            "crossings out of order or miscounted: an ulp-apart near-tie"
        );
        assert_eq!(
            d32(start, CutDistances::ungated(up, x)),
            vec![0, 2],
            "crossings out of order or miscounted: an ulp-apart near-tie"
        );
    }
}

#[test]
fn crossing_tau_sort() {
    // The significand, read from the bits: in [1, 2), the sign dropped.
    for (x, s) in [(1.5f64, 1.5f64), (-6.0, 1.5), (0.75, 1.5), (1.0, 1.0)] {
        assert_eq!(x.significand(), s, "significand of {x} at f64");
        assert_eq!(
            (x as f32).significand(),
            s as f32,
            "significand of {x} at f32"
        );
    }
    check_tau_sort(detect::<f32>, detect::<f64>);
    check_product_less(product_less::<f32>, product_less::<f64>);
}

/// The `τ` order by the plain cross products, which underflow at f32 for distances of order 2⁻¹⁰⁰ and tie.
#[cfg(feature = "controls")]
fn plain_products<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
    let mut out = detect(start, end);
    if out.len() == 2 {
        let abs = |x: T| if x < T::default() { -x } else { x };
        let b_first = abs(start.b) * abs(end.a) < abs(start.a) * abs(end.b);
        out.sort_by_key(|&s| (s >> 1 == 0) == b_first);
    }
    out
}

negative_control!(
    crossing_tau_sort,
    "the plain cross products underflow at f32 and tie, putting a first",
    expected = "crossings out of order or miscounted",
    check_tau_sort(plain_products::<f32>, plain_products::<f64>)
);

// ── crossing_half_open ───────────────────────────────────────────────────────────────────────────────────────────────

/// A side change of `a` alone over each substep of `ds`, as the detector counts it.
fn a_stream<T: IeeeBits>(detect: Detect<T>, ds: &[T]) -> Vec<Vec<u32>> {
    ds.windows(2)
        .map(|w| {
            detect(
                CutDistances::ungated(w[0], T::default()),
                CutDistances::ungated(w[1], T::default()),
            )
        })
        .collect()
}

/// No duplicate or missed crossing over `ds`, `a`'s distances, at most one crossing a substep: the crossings are
/// exactly the substeps whose endpoints' sides differ, alternating generator and inverse, so the stream reduces to the
/// one symbol, or none, that the first and last endpoints' sides call for.
fn check_sequence<T: Fixture>(detect: Detect<T>, ds: &[T]) {
    let side = |d: T| negative(d);
    let per_substep = a_stream(detect, ds);
    for (i, c) in per_substep.iter().enumerate() {
        let changes = side(ds[i]) != side(ds[i + 1]);
        assert_eq!(
            c.len(),
            usize::from(changes),
            "a duplicate or missed crossing at substep {i} of {ds:?}"
        );
    }
    let reduced = reduce(&per_substep.concat()).symbols;
    let expected = match (side(ds[0]), side(ds[ds.len() - 1])) {
        (true, false) => vec![0],
        (false, true) => vec![1],
        _ => vec![],
    };
    assert_eq!(
        reduced, expected,
        "a duplicate or missed crossing over {ds:?}"
    );
}

fn check_half_open<T: Fixture>(detect: Detect<T>) {
    check_cases(detect, &fixture("endpoint exactly on a cut"));
    // −0 and the subnormals read as zero, on the cut; the least negative normal is negative.
    let sub = T::negative_subnormal();
    let normal = T::negative_least_normal();
    let (neg, pos) = (T::of(-1.0), T::of(1.0));
    let zero = T::default();
    assert!(
        reads_as_zero(sub) && reads_as_zero(-sub) && reads_as_zero(-zero) && reads_as_zero(zero)
    );
    assert!(!reads_as_zero(normal) && !reads_as_zero(-normal));
    assert!(
        negative(normal) && negative(neg),
        "a negative normal is on the negative side"
    );
    assert!(
        !negative(sub)
            && !negative(-zero)
            && !negative(zero)
            && !negative(-normal)
            && !negative(pos),
        "zero, a subnormal and a positive are on the non-negative side"
    );
    for ds in [
        vec![neg, sub, pos],
        vec![neg, sub, neg],
        vec![pos, sub, neg],
        vec![neg, -zero, sub, -sub, normal],
        vec![normal, sub, normal, zero, normal],
    ] {
        check_sequence(detect, &ds);
    }
    assert_eq!(
        a_stream(detect, &[neg, sub, pos]),
        vec![vec![0], vec![]],
        "a duplicate or missed crossing"
    );
    assert_eq!(
        a_stream(detect, &[normal, -normal]),
        vec![vec![0]],
        "a duplicate or missed crossing"
    );
    let values = [neg, pos, zero, -zero, sub, -sub, normal, -normal];
    prop::run(&proptest::collection::vec(0..values.len(), 2..24), |idx| {
        let ds: Vec<T> = idx.iter().map(|&i| values[i]).collect();
        check_sequence(detect, &ds);
        Ok(())
    });
}

#[test]
fn crossing_half_open() {
    check_half_open(detect::<f32>);
    check_half_open(detect::<f64>);
}

/// A detector where zero is neither side: a crossing counted on each strict sign change, `d < 0` to `d > 0` and back,
/// so a segment from or to the cut is never counted.
#[cfg(feature = "controls")]
fn strict_sign<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
    let zero = T::default();
    let mut out = Vec::new();
    for (d0, d1, g) in [(start.a, end.a, 0), (start.b, end.b, 2)] {
        if d0 < zero && d1 > zero {
            out.push(g);
        } else if d0 > zero && d1 < zero {
            out.push(g + 1);
        }
    }
    out
}

negative_control!(
    crossing_half_open,
    "counting strict sign changes misses a crossing through an endpoint on the cut",
    expected = "crossings out of order or miscounted",
    check_half_open(strict_sign::<f64>)
);

// ── crossing_segment_gate (integrator contract Part 5, the segment gate) ───────────────────────────────────────────────

/// One endpoint of §1's cuts: the shared distance `d`, and the body between, which opens cut `a`'s gate (body 0) or cut
/// `b`'s (body 2), or neither (body 1).
fn shared(d: f64, between: u32) -> CutDistances<f64> {
    CutDistances {
        a: d,
        b: d,
        gate_a: between == 0,
        gate_b: between == 2,
    }
}

/// The gate read at the substep's non-negative endpoint: in the positive sense the end's, in the negative the start's;
/// the on-cut endpoint (`d = 0`, `−0`) is the non-negative one; one crossing at most, the gates being exclusive.
fn check_segment_gate(detect: Detect<f64>) {
    let (neg, pos, zero) = (-1.0, 1.0, 0.0);
    // (start d, start body, end d, end body, crossings)
    let cases: [(f64, u32, f64, u32, &[u32]); 14] = [
        // Positive sense: the end's gate.
        (neg, 1, pos, 0, &[0]),
        (neg, 1, pos, 2, &[2]),
        (neg, 0, pos, 1, &[]),
        (neg, 2, pos, 1, &[]),
        (neg, 0, zero, 2, &[2]),
        (neg, 2, -zero, 0, &[0]),
        // Negative sense: the start's gate.
        (pos, 0, neg, 1, &[1]),
        (pos, 2, neg, 1, &[3]),
        (pos, 1, neg, 0, &[]),
        (zero, 2, neg, 0, &[3]),
        (-zero, 0, neg, 2, &[1]),
        // No side change: no crossing, whatever the gates.
        (neg, 0, neg, 2, &[]),
        (pos, 0, zero, 2, &[]),
        // Both gates of one endpoint can't open together; across the two endpoints only the non-negative one counts.
        (neg, 2, pos, 0, &[0]),
    ];
    for (d0, k0, d1, k1, want) in cases {
        assert_eq!(
            detect(shared(d0, k0), shared(d1, k1)),
            want.to_vec(),
            "the segment gate: d {d0} (body {k0} between) to {d1} (body {k1})"
        );
    }
}

#[test]
fn crossing_segment_gate() {
    check_segment_gate(detect::<f64>);
}

/// A detector that reads each gate at the substep's start, whatever the sense.
#[cfg(feature = "controls")]
fn gate_at_start(start: CutDistances<f64>, end: CutDistances<f64>) -> Vec<u32> {
    detect(
        start,
        CutDistances {
            gate_a: start.gate_a,
            gate_b: start.gate_b,
            ..end
        },
    )
}

negative_control!(
    crossing_segment_gate,
    "a gate read at the start endpoint names the wrong segment in the positive sense",
    expected = "the segment gate",
    check_segment_gate(gate_at_start)
);

// ── crossing_state_cuts (symbolic_dynamics_contract §1: d, the classifier, the loops) ────────────────────────────────

/// The cuts from positions: [`state_cuts`], or a control's faulty one.
type Cuts<T> = fn(&[[T; 2]; 3]) -> CutDistances<T>;

/// The exact longest-side body of integer positions: the greatest squared separation, the lowest body on a tie.
fn exact_between(r: [[i64; 2]; 3]) -> u32 {
    let sq = |i: usize, j: usize| (r[j][0] - r[i][0]).pow(2) + (r[j][1] - r[i][1]).pow(2);
    let n = [sq(1, 2), sq(2, 0), sq(0, 1)];
    let mut k = 0;
    for j in 1..3 {
        if n[j] > n[k] {
            k = j;
        }
    }
    k as u32
}

/// The exact `d = −((r₁ − r₀) × (r₂ − r₀))` of integer positions.
fn exact_d(r: [[i64; 2]; 3]) -> i64 {
    let u = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let w = [r[2][0] - r[0][0], r[2][1] - r[0][1]];
    -(u[0] * w[1] - u[1] * w[0])
}

/// The bodies between at a loop's samples, and the crossings the loop appends, freely reduced: `n` positions
/// `place(θ)` for `θ` stepping once round from `θ₀`, closed by its first sample again.
fn loop_word<T: Fixture>(cuts: Cuts<T>, place: impl Fn(f64) -> [[f64; 2]; 3]) -> Vec<u32> {
    let n = 64;
    let at = |k: usize| {
        let theta = 0.01 + std::f64::consts::TAU * k as f64 / n as f64;
        let r = place(theta);
        r.map(|p| p.map(|x| T::of_rounded(x)))
    };
    let mut detector = CrossingDetector::new(cuts(&at(0)));
    let mut stream = Vec::new();
    for k in 1..=n {
        let c = detector.accept(cuts(&at(k % n)));
        stream.extend_from_slice(&c.symbols[..c.count as usize]);
    }
    reduce(&stream).symbols
}

fn check_state_cuts<T: Fixture>(cuts: Cuts<T>) {
    // Integer positions, exact at both precisions, at three scales: d against the exact cross product, the
    // classifier against the exact longest side. At f32 the smallest scale puts the squared separations near 2⁻¹⁴⁰,
    // below the normal range, where only the mantissa-and-exponent form keeps them apart.
    let coordinate = -6i64..=6;
    let point = (coordinate.clone(), coordinate);
    prop::run(&[point.clone(), point.clone(), point], |p| {
        let r = [[p[0].0, p[0].1], [p[1].0, p[1].1], [p[2].0, p[2].1]];
        for scale in [-70, 0, 40] {
            let s = 2f64.powi(scale);
            let x = r.map(|q| q.map(|v| T::of(v as f64 * s)));
            let c = cuts(&x);
            let d = exact_d(r);
            // d's float, and its side, as the half-open rule reads it: below the normal range it reads as zero.
            let want_side = d < 0 && !reads_as_zero(T::of_rounded(d as f64 * s * s));
            prop_assert_eq!(
                negative(c.a),
                want_side,
                "d's side at {:?}·2^{}: d = {}",
                r,
                scale,
                d
            );
            prop_assert!(c.a == c.b, "the cuts share d");
            let k = exact_between(r);
            prop_assert_eq!(
                (c.gate_a, c.gate_b),
                (k == 0, k == 2),
                "the classifier at {:?}·2^{}: body {} between",
                r,
                scale,
                k
            );
        }
        Ok(())
    });
    // d's value at scale 1, where it is exact: the cross product itself, negated.
    let r = [[0.0, 0.0], [3.0, 1.0], [-2.0, 5.0]];
    let c = cuts(&r.map(|p| p.map(T::of)));
    assert_eq!(c.a, T::of(-17.0), "d at {r:?}");
    // The classifier's ties and near-ties: two longest sides equal, in each pairing, and one longer by the least step
    // of the squares, in each position.
    for (r, k) in [
        ([[0, 0], [2, 0], [1, 5]], 0), // n₀ = n₁ = 26 > n₂ = 4
        ([[1, 5], [0, 0], [2, 0]], 1), // n₁ = n₂ = 26 > n₀ = 4
        ([[0, 0], [1, 5], [2, 0]], 0), // n₀ = n₂ = 26 > n₁ = 4
        ([[0, 0], [2, 0], [1, 1]], 2), // n₂ = 4 > n₀ = n₁ = 2
        ([[0, 0], [0, 0], [0, 0]], 0), // all zero
        ([[0, 0], [1, 0], [0, 5]], 0), // n₀ = 26 > n₁ = 25 > n₂ = 1
        ([[0, 0], [1, 0], [1, 5]], 1), // n₁ = 26 > n₀ = 25 > n₂ = 1
        ([[0, 0], [1, 5], [1, 0]], 2), // n₂ = 26 > n₀ = 25 > n₁ = 1
    ] {
        assert_eq!(exact_between(r), k, "the reference at {r:?}");
        let x = r.map(|q| q.map(|v| T::of(v as f64)));
        let c = cuts(&x);
        assert_eq!(
            (c.gate_a, c.gate_b),
            (k == 0, k == 2),
            "the classifier at {r:?}: body {k} between"
        );
    }
    // d against the shape sphere's n_w: d has the sign of −n_w, so it is negative on L⁺'s hemisphere.
    prop::run(
        &(
            proptest::array::uniform3(proptest::array::uniform2(-4.0f64..4.0)),
            proptest::array::uniform3(0.1f64..1.0),
        ),
        |(r, m)| {
            let total = m[0] + m[1] + m[2];
            let m = m.map(|x| x / total);
            let w = kernel::shape::shape(r, m)[2];
            prop_assume!(w.abs() > 1e-3);
            let x = r.map(|p| p.map(|v| T::of_rounded(v)));
            prop_assert_eq!(
                negative(cuts(&x).a),
                w > 0.0,
                "d's side against n_w = {} at {:?}",
                w,
                r
            );
            Ok(())
        },
    );
    // Loops about each collision point, ε = 1/8 from it, the third body at distance 1: about P₀₁ (bodies 0 and 1)
    // the loop reads A; about P₁₂, b; about P₀₂, the puncture at infinity, aB, Appendix B's class for it.
    let e = 0.125;
    let ring = move |t: f64| [e * t.cos(), e * t.sin()];
    assert_eq!(
        loop_word(cuts, |t| [[0.0, 0.0], ring(t), [1.0, 0.0]]),
        vec![1],
        "the loop about P01 reads A"
    );
    assert_eq!(
        loop_word(cuts, |t| [[1.0, 0.0], [0.0, 0.0], ring(t)]),
        vec![2],
        "the loop about P12 reads b"
    );
    assert_eq!(
        loop_word(cuts, |t| [[0.0, 0.0], [1.0, 0.0], ring(t)]),
        vec![0, 3],
        "the loop about P02 reads aB"
    );
}

#[test]
fn crossing_state_cuts() {
    check_state_cuts::<f32>(state_cuts::<f32>);
    check_state_cuts::<f64>(state_cuts::<f64>);
}

/// The cuts with `d`'s sign flipped, `+(r₁ − r₀) × (r₂ − r₀)`: positive on `L⁺`'s hemisphere.
#[cfg(feature = "controls")]
fn flipped<T: IeeeBits>(r: &[[T; 2]; 3]) -> CutDistances<T> {
    let c = state_cuts(r);
    CutDistances {
        a: -c.a,
        b: -c.b,
        ..c
    }
}

negative_control!(
    crossing_state_cuts,
    "d signed as +n_w puts L⁺'s hemisphere on the non-negative side",
    expected = "d's side",
    check_state_cuts::<f64>(flipped::<f64>)
);

// ── crossing_published_words ─────────────────────────────────────────────────────────────────────────────────────────

/// A word of letters `a`, `A`, `b`, `B` as symbol codes.
fn codes(word: &str) -> Vec<u32> {
    word.chars().map(|c| symbol(&c.to_string())).collect()
}

/// `w` freely and cyclically reduced: a symbol beside its inverse cancels, then the ends while they are inverses.
fn cyclic(w: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &s in w {
        if out.last() == Some(&(s ^ 1)) {
            out.pop();
        } else {
            out.push(s);
        }
    }
    while out.len() > 1 && out[0] == out[out.len() - 1] ^ 1 {
        out.remove(0);
        out.pop();
    }
    out
}

/// The comparison of `got` against `published` up to the published words' symmetries, both cyclically reduced: the
/// first of conjugacy, the inverse, the `(a, b) ↔ (A, B)` exchange and both that makes `got` a cyclic rotation of
/// `published`.
fn symmetry(got: &[u32], published: &[u32]) -> Option<&'static str> {
    let rotation = |w: &[u32]| {
        w.len() == published.len()
            && (0..published.len().max(1))
                .any(|i| published[i..].iter().chain(&published[..i]).eq(w.iter()))
    };
    let inverse: Vec<u32> = got.iter().rev().map(|s| s ^ 1).collect();
    let exchange: Vec<u32> = got.iter().map(|s| s ^ 1).collect();
    let both: Vec<u32> = inverse.iter().map(|s| s ^ 1).collect();
    [
        ("conjugacy", got.to_vec()),
        ("inverse", inverse),
        ("exchange", exchange),
        ("inverse and exchange", both),
    ]
    .into_iter()
    .find(|(_, w)| rotation(w))
    .map(|(name, _)| name)
}

/// The cuts from each orbit's kept states, through the detector, at f64: the cyclically reduced word is the fixture's,
/// and it matches the published word up to the symmetry the fixture records.
fn check_published_words(cuts: Cuts<f64>) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/crossings/prl_orbits.json"
    );
    let text = std::fs::read_to_string(path).expect("read the PRL orbits fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    let orbits = doc["orbits"].as_array().expect("orbits");
    assert_eq!(orbits.len(), 10, "the fixture's ten orbits");
    for orbit in orbits {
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
        let mut detector = CrossingDetector::new(cuts(&states[0]));
        let mut stream = Vec::new();
        for r in &states[1..] {
            let c = detector.accept(cuts(r));
            stream.extend_from_slice(&c.symbols[..c.count as usize]);
        }
        let got = cyclic(&stream);
        let want = codes(orbit["word"].as_str().expect("word"));
        assert_eq!(got, want, "{name}: the word read is not the fixture's");
        let published = cyclic(&codes(orbit["published"].as_str().expect("published")));
        assert_eq!(
            symmetry(&got, &published),
            Some(orbit["symmetry"].as_str().expect("symmetry")),
            "{name}: the word read is not the published one up to its symmetry"
        );
    }
}

#[test]
fn crossing_published_words() {
    check_published_words(state_cuts::<f64>);
    // The comparison itself, on a word none of whose symmetries is a rotation of it: each symmetry once, and a word
    // that none reaches.
    let w = codes("aabAB");
    assert_eq!(symmetry(&codes("abABa"), &w), Some("conjugacy"));
    assert_eq!(symmetry(&codes("baBAA"), &w), Some("inverse"));
    assert_eq!(symmetry(&codes("AABab"), &w), Some("exchange"));
    assert_eq!(symmetry(&codes("BAbaa"), &w), Some("inverse and exchange"));
    assert_eq!(symmetry(&codes("aabab"), &w), None);
    assert_eq!(symmetry(&codes("aab"), &w), None);
    assert_eq!(cyclic(&codes("BaAab")), codes("a"), "cyclic reduction");
}

/// The cuts with the outer bodies' segments swapped: cut `a` on body 2's segment, `b` on body 0's.
#[cfg(feature = "controls")]
fn swapped_segments(r: &[[f64; 2]; 3]) -> CutDistances<f64> {
    let c = state_cuts(r);
    CutDistances {
        gate_a: c.gate_b,
        gate_b: c.gate_a,
        ..c
    }
}

negative_control!(
    crossing_published_words,
    "cut a on body 2's segment and b on body 0's reads another word",
    expected = "the word read is not the fixture's",
    check_published_words(swapped_segments)
);

// ── crossing_body_relabelling (symbolic_dynamics_contract §1, the body map) ──────────────────────────────────────────

/// How many of the fixture's orbits, read with their bodies permuted by `perm`, are the published word up to
/// [`symmetry`]'s symmetries.
fn orbits_matching(cuts: Cuts<f64>, perm: [usize; 3]) -> usize {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/crossings/prl_orbits.json"
    );
    let text = std::fs::read_to_string(path).expect("read the PRL orbits fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    doc["orbits"]
        .as_array()
        .expect("orbits")
        .iter()
        .filter(|orbit| {
            let states: Vec<[[f64; 2]; 3]> = orbit["states"]
                .as_array()
                .expect("states")
                .iter()
                .map(|s| {
                    let body = |k: usize| {
                        [
                            s[perm[k]][0].as_f64().expect("x"),
                            s[perm[k]][1].as_f64().expect("y"),
                        ]
                    };
                    [body(0), body(1), body(2)]
                })
                .collect();
            let mut detector = CrossingDetector::new(cuts(&states[0]));
            let mut stream = Vec::new();
            for r in &states[1..] {
                let c = detector.accept(cuts(r));
                stream.extend_from_slice(&c.symbols[..c.count as usize]);
            }
            let published = cyclic(&codes(orbit["published"].as_str().expect("published")));
            symmetry(&cyclic(&stream), &published).is_some()
        })
        .count()
}

/// §1's measurement: all ten orbits under ours (0, 1, 2 = Table I's 1, 3, 2) and its outer swap, none under the other
/// four, Table I's literal labelling among them.
fn check_body_relabelling(cuts: Cuts<f64>) {
    for (perm, want) in [
        ([0, 1, 2], 10),
        ([2, 1, 0], 10),
        ([0, 2, 1], 0),
        ([1, 0, 2], 0),
        ([1, 2, 0], 0),
        ([2, 0, 1], 0),
    ] {
        assert_eq!(
            orbits_matching(cuts, perm),
            want,
            "ours {perm:?}: how many orbits read their published word"
        );
    }
}

#[test]
fn crossing_body_relabelling() {
    check_body_relabelling(state_cuts::<f64>);
}

/// The cuts on the middle body's segment and body 2's: cut `a` where body 1 is between.
#[cfg(feature = "controls")]
fn middle_segment(r: &[[f64; 2]; 3]) -> CutDistances<f64> {
    let c = state_cuts(r);
    CutDistances {
        gate_a: !c.gate_a && !c.gate_b,
        ..c
    }
}

negative_control!(
    crossing_body_relabelling,
    "cut a on the middle body's segment reads no orbit's published word",
    expected = "how many orbits read their published word",
    check_body_relabelling(middle_segment)
);

// ── crossing_start_on_cut, crossing_substep_limits (integrator contract Part 5) ──────────────────────────────────────

/// The cases of `fixtures/crossings/position_marches.json` named `fixture`, at the precision `T`: the march from each
/// case's states appends its letters, in order, the first state only seeding the detector.
fn check_position_marches<T: Fixture>(cuts: Cuts<T>, fixture: &str) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/crossings/position_marches.json"
    );
    let text = std::fs::read_to_string(path).expect("read the position marches fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    let cases: Vec<&serde_json::Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .filter(|c| c["fixture"] == fixture)
        .collect();
    assert!(!cases.is_empty(), "no case of fixture {fixture}");
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let states: Vec<[[T; 2]; 3]> = case["states"]
            .as_array()
            .expect("states")
            .iter()
            .map(|s| {
                let body = |k: usize| {
                    [
                        T::of(s[k][0].as_f64().expect("x")),
                        T::of(s[k][1].as_f64().expect("y")),
                    ]
                };
                [body(0), body(1), body(2)]
            })
            .collect();
        let mut detector = CrossingDetector::new(cuts(&states[0]));
        let mut got = Vec::new();
        for r in &states[1..] {
            let c = detector.accept(cuts(r));
            got.extend_from_slice(&c.symbols[..c.count as usize]);
        }
        assert_eq!(
            got,
            codes(case["letters"].as_str().expect("letters")),
            "{name}: the march's letters"
        );
    }
}

#[test]
fn crossing_start_on_cut() {
    check_position_marches::<f32>(state_cuts::<f32>, "start");
    check_position_marches::<f64>(state_cuts::<f64>, "start");
}

negative_control!(
    crossing_start_on_cut,
    "d signed the other way reads the start's other direction",
    expected = "the march's letters",
    check_position_marches::<f64>(flipped::<f64>, "start")
);

#[test]
fn crossing_substep_limits() {
    check_position_marches::<f32>(state_cuts::<f32>, "limit");
    check_position_marches::<f64>(state_cuts::<f64>, "limit");
}

negative_control!(
    crossing_substep_limits,
    "d signed the other way reads a coarse substep's letter inverted",
    expected = "the march's letters",
    check_position_marches::<f64>(flipped::<f64>, "limit")
);

// ── crossing_no_subnormal_distance (gpu_determinism_note, rule 6) ────────────────────────────────────────────────────

/// A distance from positions: [`signed_distance`], or a control's faulty one.
type Distance<T> = fn(&[[T; 2]; 3]) -> T;

/// `d = −y·|x|` at positions on the axes, `r₁ = (0, y)`, `r₂ = (−|x|, 0)`, its operands exact, against the side and
/// value it must read: at the normal range's foot the least normal, negative; one ulp of `y` below it zero, though
/// its float rounds up to the least normal at a backend keeping subnormals (`round_up`); a whole binade below, zero.
fn check_no_subnormal_distance<T: Fixture>(
    distance: Distance<T>,
    half_range: f64,
    below_two: f64,
    least: f64,
) {
    let zero = T::of(0.0);
    let at = |y: f64, x: f64| distance(&[[zero, zero], [zero, T::of(y)], [T::of(-x), zero]]);
    let x = half_range;
    let foot = at(half_range, x);
    assert_eq!(foot, T::of(-least), "the least normal is exact");
    assert!(negative(foot), "the least normal is on the negative side");
    let round_up = at(below_two * half_range / 2.0, x);
    assert_eq!(
        round_up.exponent(),
        zero.exponent(),
        "a distance below the normal range does not read as zero"
    );
    assert!(
        !negative(round_up),
        "a distance below the normal range is on the cut"
    );
    assert!(
        !negative(at(half_range / 2.0, x)),
        "a binade below is on the cut"
    );
    assert!(negative(at(1.0, 1.0)), "an ordinary distance");
}

#[test]
fn crossing_no_subnormal_distance() {
    // f32: `(2 − 2⁻²³)·2⁻⁶⁴ × 2⁻⁶³`, the code review's value; f64: `(2 − 2⁻⁵²)·2⁻⁵¹² × 2⁻⁵¹¹`.
    check_no_subnormal_distance::<f32>(
        signed_distance::<f32>,
        2f64.powi(-63),
        2.0 - 2f64.powi(-23),
        f64::from(f32::MIN_POSITIVE),
    );
    check_no_subnormal_distance::<f64>(
        signed_distance::<f64>,
        2f64.powi(-511),
        2.0 - 2f64.powi(-52),
        f64::MIN_POSITIVE,
    );
}

/// `d` as plain float arithmetic: the product rounds to the least normal where the exact value is below it, so a
/// keeping backend reads the negative side and a flushing one would not.
#[cfg(feature = "controls")]
fn rounded_distance(r: &[[f32; 2]; 3]) -> f32 {
    (r[1][1] - r[0][1]) * (r[2][0] - r[0][0]) - (r[1][0] - r[0][0]) * (r[2][1] - r[0][1])
}

negative_control!(
    crossing_no_subnormal_distance,
    "plain arithmetic's product rounds up to the least normal, so a branch reads a backend-dependent side",
    expected = "does not read as zero",
    check_no_subnormal_distance::<f32>(
        rounded_distance,
        2f64.powi(-63),
        2.0 - 2f64.powi(-23),
        f64::from(f32::MIN_POSITIVE),
    )
);

/// Branch-cut crossing detection and the τ tie rule, written from the requirements and the
/// contract text, not from the implementation. Every expectation comes from a model written here:
/// - `tau_against_the_formula`: the crossing order against the statement's own
///   `τ = d₀/(d₀ − d₁)`, as exact rationals over integer distances, and unchanged when a cut's distances are scaled by a
///   power of two (`τ` does not depend on the scale), over the whole exponent range.
/// - `tau_is_chronological`: `τ` is the crossing's time: one substep's order equals
///   the order the same straight segment gives when subdivided; and the segment run backwards reads the inverse symbols
///   in the reverse order.
/// - `tie_tolerance_is_the_working_precision`: the tolerance is the working precision's rounding
///   of the two products (integrator contract Part 5, "The tie tolerance").
/// - `half_open_literal`: the statement's literal rule, `d < 0` then `d ≥ 0` and the reverse, on
///   each of two independent cuts, over marches of arbitrary doubles with zeros among them.
/// - `double_crossing_reaches_the_word`: a double crossing is appended to the word in
///   `τ` order through the hook, one load and one store per crossing, none on a quiet substep.
/// - `syzygy_known_answers`: hand-worked collinear configurations of §1, from
///   positions: each segment, each sense, an endpoint exactly on the equator, and the gate at the non-negative endpoint.
/// - `cuts_invariances`: `d` and the classifier read positions only: translation, rotation, scale
///   over the whole exponent range; exchanging bodies 0 and 2 negates `d` and exchanges the gates.
/// - `march_reversed_reads_the_inverse`: a march run backwards reads the inverse word, symbol by
///   symbol, endpoints on the equator included, which is what the gate at the non-negative endpoint is for.
/// - `prl_fixture_against_appendix_c`: the fixture's published words against Table I's printed
///   form; §1's stated tally of symmetries; the kernel's word against Appendix C's digit reading (`a = 12, A = 21,
///   b = 32, B = 23`, `11 = 22 = 33 = empty`) done separately here by plain arithmetic; and §1's claim for the other
///   outer-body order.
///
/// Each check takes the code under test as a function, so its negative control runs the same check on a faulty
/// one.
mod detection_and_tie {
    use kernel::payload::{fgw_length_raw, FreeGroupWord, FGW_NO_SYMBOL};
    use kernel::real::IeeeBits;
    use kernel::word::{
        fgw_decode, state_cuts, substep_crossings, CrossingDetector, CrossingHook, CutDistances,
        SubstepCrossings, WordBuffer,
    };
    use proptest::prelude::*;
    use std::cell::Cell;
    use std::cmp::Ordering;
    use validation::{negative_control, prop};

    const A: u32 = 0;
    const INV_A: u32 = 1;
    const B: u32 = 2;
    const INV_B: u32 = 3;

    /// A float the tests run at.
    trait Q: IeeeBits {
        /// `v`, exact where the test's values are.
        fn of(v: f64) -> Self;
        /// A power of two whose factors keep every test value normal and finite, at this precision.
        const SCALE: i32;
        /// Two products apart by more than `2^−TOL_BITS` relative are not rounded together; an integer distance of up to 25
        /// bits times another is exact at f64, so its bound lies past any gap there.
        const TOL_BITS: u32;
    }

    impl Q for f32 {
        fn of(v: f64) -> f32 {
            v as f32
        }
        const SCALE: i32 = 100;
        const TOL_BITS: u32 = 22;
    }

    impl Q for f64 {
        fn of(v: f64) -> f64 {
            v
        }
        const SCALE: i32 = 900;
        const TOL_BITS: u32 = 60;
    }

    type Detect<T> = fn(CutDistances<T>, CutDistances<T>) -> Vec<u32>;

    fn detect<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
        let c = substep_crossings(start, end);
        c.symbols[..c.count as usize].to_vec()
    }

    /// `2^k`, exact for `k` within f64's normal range.
    fn two_to(k: i32) -> f64 {
        2f64.powi(k)
    }

    /// The cuts' distances at one endpoint, integers scaled by each cut's own power of two.
    fn at<T: Q>(a: i64, ka: i32, b: i64, kb: i32) -> CutDistances<T> {
        CutDistances::ungated(T::of(a as f64 * two_to(ka)), T::of(b as f64 * two_to(kb)))
    }

    /// One cut crossed over a segment, as integers `(d₀, d₁)`: one side strictly negative, the other non-negative.
    fn crossed_cut() -> impl Strategy<Value = (i64, i64)> {
        let m = || prop_oneof![1i64..=16, 1i64..=(1 << 24)];
        (m(), prop_oneof![1 => Just(0i64), 6 => m()], any::<bool>()).prop_map(
            |(neg, nonneg, positive)| {
                if positive {
                    (-neg, nonneg)
                } else {
                    (nonneg, -neg)
                }
            },
        )
    }

    /// `τ = d₀/(d₀ − d₁)` as a rational with a positive denominator.
    fn tau(c: (i64, i64)) -> (i128, i128) {
        let n = c.0 as i128;
        let den = (c.0 - c.1) as i128;
        if den < 0 {
            (-n, -den)
        } else {
            (n, den)
        }
    }

    fn tau_order(a: (i64, i64), b: (i64, i64)) -> Ordering {
        let (na, da) = tau(a);
        let (nb, db) = tau(b);
        (na * db).cmp(&(nb * da))
    }

    /// The cut's symbol from its crossing's sense: negative → non-negative is the generator.
    fn symbol(c: (i64, i64), generator: u32) -> u32 {
        if c.0 < 0 {
            generator
        } else {
            generator + 1
        }
    }

    // ── tau_against_the_formula ──────────────────────────────────────────────────────────────────────────────────

    fn check_tau<T: Q>(detect: Detect<T>) {
        let k = || -T::SCALE..=T::SCALE;
        prop::run(
            &(crossed_cut(), crossed_cut(), k(), k()),
            |(ca, cb, ka, kb)| {
                let got = detect(at::<T>(ca.0, 0, cb.0, 0), at::<T>(ca.1, 0, cb.1, 0));
                let a_first = vec![symbol(ca, A), symbol(cb, B)];
                let b_first = vec![symbol(cb, B), symbol(ca, A)];
                match tau_order(ca, cb) {
                    Ordering::Less | Ordering::Equal => {
                        prop_assert_eq!(&got, &a_first, "τ order, τ_a ≤ τ_b: {:?} {:?}", ca, cb)
                    }
                    Ordering::Greater => {
                        let p1 = (cb.0 as i128 * ca.1 as i128).abs();
                        let p2 = (ca.0 as i128 * cb.1 as i128).abs();
                        if (p2 - p1) << T::TOL_BITS > p2 {
                            prop_assert_eq!(
                                &got,
                                &b_first,
                                "τ order, τ_b < τ_a: {:?} {:?}",
                                ca,
                                cb
                            );
                        } else {
                            prop_assert!(got == a_first || got == b_first, "τ order: {:?}", got);
                        }
                    }
                }
                // The cuts scaled apart: τ is unchanged, so the order is.
                let scaled = detect(at::<T>(ca.0, ka, cb.0, kb), at::<T>(ca.1, ka, cb.1, kb));
                prop_assert_eq!(
                    scaled,
                    got,
                    "τ order changes under scale 2^{} and 2^{}: {:?} {:?}",
                    ka,
                    kb,
                    ca,
                    cb
                );
                Ok(())
            },
        );
    }

    #[test]
    fn tau_against_the_formula() {
        check_tau::<f32>(detect::<f32>);
        check_tau::<f64>(detect::<f64>);
    }

    /// The fixed cut-ID priority alone.
    #[cfg(feature = "controls")]
    fn by_cut_id<T: IeeeBits>(start: CutDistances<T>, end: CutDistances<T>) -> Vec<u32> {
        let mut out = detect(start, end);
        out.sort_by_key(|&s| s >> 1);
        out
    }

    negative_control!(
        tau_against_the_formula,
        "the cut-ID priority alone is not the τ order",
        expected = "τ order",
        check_tau::<f64>(by_cut_id::<f64>)
    );

    // ── tau_is_chronological ─────────────────────────────────────────────────────────────────────────────────────

    fn check_chronological(detect: Detect<f64>) {
        const N: i64 = 64;
        prop::run(&(crossed_cut(), crossed_cut()), |(ca, cb)| {
            prop_assume!(tau_order(ca, cb) != Ordering::Equal);
            let point =
                |k: i64| at::<f64>((N - k) * ca.0 + k * ca.1, 0, (N - k) * cb.0 + k * cb.1, 0);
            let whole = detect(point(0), point(N));
            prop_assert_eq!(whole.len(), 2, "both cuts are crossed: {:?} {:?}", ca, cb);
            let mut subdivided = Vec::new();
            for k in 0..N {
                subdivided.extend(detect(point(k), point(k + 1)));
            }
            prop_assert_eq!(
                &whole,
                &subdivided,
                "the order is not chronological: {:?} {:?}",
                ca,
                cb
            );
            // τ ↦ 1 − τ backwards: the inverse symbols, in the reverse order.
            let back: Vec<u32> = whole.iter().rev().map(|s| s ^ 1).collect();
            prop_assert_eq!(
                detect(point(N), point(0)),
                back,
                "the order is not chronological backwards: {:?} {:?}",
                ca,
                cb
            );
            Ok(())
        });
    }

    #[test]
    fn tau_is_chronological() {
        check_chronological(detect::<f64>);
    }

    /// The order by `τ` descending: the products' comparison with its operands exchanged.
    #[cfg(feature = "controls")]
    fn descending(start: CutDistances<f64>, end: CutDistances<f64>) -> Vec<u32> {
        let mut out = detect(start, end);
        if out.len() == 2 {
            out.reverse();
        }
        out
    }

    negative_control!(
        tau_is_chronological,
        "τ descending is not the crossings' order in time",
        expected = "the order is not chronological",
        check_chronological(descending)
    );

    // ── tie_tolerance_is_the_working_precision ───────────────────────────────────────────────────────────────────

    fn check_tolerance(d32: Detect<f32>, d64: Detect<f64>) {
        // |d₀,b|·|d₁,a| = 1 + 2⁻²² against |d₀,a|·|d₁,b| = (1 + 2⁻²³)² = 1 + 2⁻²² + 2⁻⁴⁶, so τ_b < τ_a by about 2⁻⁴⁶: the
        // two products round to one value at f32, a tie, a first; they stay apart at f64, b first.
        let d0a = -(1.0 + two_to(-23));
        let d1a = 1.0;
        let d0b = -(1.0 + two_to(-22));
        let d1b = 1.0 + two_to(-23);
        let s32 = CutDistances::ungated(d0a as f32, d0b as f32);
        let e32 = CutDistances::ungated(d1a as f32, d1b as f32);
        assert_eq!(
            d32(s32, e32),
            vec![A, B],
            "the products round together at f32: the tie-break, a first"
        );
        assert_eq!(
            d64(
                CutDistances::ungated(d0a, d0b),
                CutDistances::ungated(d1a, d1b)
            ),
            vec![B, A],
            "the products stay apart at f64: b first"
        );
        // One ulp of a product apart at f32 is not a tie: 1 against 1 + 2⁻²³.
        let up = 1.0 + two_to(-23);
        assert_eq!(
            d32(
                CutDistances::ungated(-up as f32, -1.0),
                CutDistances::ungated(1.0, 1.0)
            ),
            vec![B, A],
            "a product an ulp past the other at f32 is not a tie"
        );
    }

    #[test]
    fn tie_tolerance_is_the_working_precision() {
        check_tolerance(detect::<f32>, detect::<f64>);
    }

    /// A tolerance read at f64 from f32's distances: no rounding merges the products, so no tie at f32.
    #[cfg(feature = "controls")]
    fn wide_products(start: CutDistances<f32>, end: CutDistances<f32>) -> Vec<u32> {
        let wide = |c: CutDistances<f32>| CutDistances::ungated(f64::from(c.a), f64::from(c.b));
        detect(wide(start), wide(end))
    }

    negative_control!(
        tie_tolerance_is_the_working_precision,
        "products formed past the working precision do not tie",
        expected = "the products round together at f32",
        check_tolerance(wide_products, detect::<f64>)
    );

    // ── half_open_literal ────────────────────────────────────────────────────────────────────────────────────────

    /// A normal float of either sign or a zero of either sign: the domain on which "`d < 0`" is the literal comparison.
    fn distance() -> impl Strategy<Value = f64> {
        prop_oneof![
            1 => Just(0.0f64),
            1 => Just(-0.0f64),
            4 => (-1e30f64..1e30).prop_filter("normal at f32", |x| x.abs() > 1e-30),
            4 => (1u32..=64, any::<bool>()).prop_map(|(x, n)| if n { -f64::from(x) } else { f64::from(x) }),
        ]
    }

    fn check_half_open<T: Q>(detect: Detect<T>) {
        let march = proptest::collection::vec((distance(), distance()), 2..32);
        prop::run(&march, |march| {
            let ds: Vec<(T, T)> = march.iter().map(|d| (T::of(d.0), T::of(d.1))).collect();
            let zero = T::default();
            let mut net = [0i32; 2];
            for w in ds.windows(2) {
                let got = detect(
                    CutDistances::ungated(w[0].0, w[0].1),
                    CutDistances::ungated(w[1].0, w[1].1),
                );
                let mut want = Vec::new();
                for (d0, d1, generator, slot) in [(w[0].0, w[1].0, A, 0), (w[0].1, w[1].1, B, 1)] {
                    if d0 < zero && d1 >= zero {
                        want.push(generator);
                        net[slot] += 1;
                    } else if d0 >= zero && d1 < zero {
                        want.push(generator + 1);
                        net[slot] -= 1;
                    }
                }
                let mut sorted = got.clone();
                sorted.sort_unstable();
                prop_assert_eq!(sorted, want, "the half-open rule at {:?}", w);
            }
            // Telescoping: no duplicate and no miss, from the march's two ends alone.
            let side = |d: T| i32::from(d < zero);
            let (first, last) = (ds[0], ds[ds.len() - 1]);
            prop_assert_eq!(
                net[0],
                side(first.0) - side(last.0),
                "the half-open rule: a's net"
            );
            prop_assert_eq!(
                net[1],
                side(first.1) - side(last.1),
                "the half-open rule: b's net"
            );
            Ok(())
        });
    }

    #[test]
    fn half_open_literal() {
        check_half_open::<f32>(detect::<f32>);
        check_half_open::<f64>(detect::<f64>);
    }

    /// The other half-open convention: `d ≤ 0` is the negative side, so a touch of the cut from above counts.
    #[cfg(feature = "controls")]
    fn closed_below(start: CutDistances<f64>, end: CutDistances<f64>) -> Vec<u32> {
        let mut out = Vec::new();
        for (d0, d1, g) in [(start.a, end.a, A), (start.b, end.b, B)] {
            if d0 <= 0.0 && d1 > 0.0 {
                out.push(g);
            } else if d0 > 0.0 && d1 <= 0.0 {
                out.push(g + 1);
            }
        }
        out
    }

    negative_control!(
        half_open_literal,
        "d ≤ 0 as the negative side is the other half-open rule",
        expected = "the half-open rule",
        check_half_open::<f64>(closed_below)
    );

    // ── double_crossing_reaches_the_word ─────────────────────────────────────────────────────────────────────────

    /// One sample's word, counting its accesses.
    struct Counting {
        word: FreeGroupWord,
        loads: Cell<u32>,
        stores: u32,
    }

    impl WordBuffer for Counting {
        fn load(&self, i: usize) -> [u32; 4] {
            assert_eq!(i, 0, "the hook's index");
            self.loads.set(self.loads.get() + 1);
            self.word.free_group_word
        }
        fn store(&mut self, i: usize, w: [u32; 4]) {
            assert_eq!(i, 0, "the hook's index");
            self.stores += 1;
            self.word.free_group_word = w;
        }
    }

    type Feed = fn(
        &mut CrossingDetector<f64>,
        CutDistances<f64>,
        &mut CrossingHook,
        &mut Counting,
        u32,
    ) -> u32;

    fn check_word(feed: Feed) {
        let at = |a: f64, b: f64| CutDistances::ungated(a, b);
        let mut detector = CrossingDetector::new(at(-3.0, -1.0));
        let mut hook = CrossingHook::new(0);
        let mut words = Counting {
            word: FreeGroupWord {
                free_group_word: [0; 4],
            },
            loads: Cell::new(0),
            stores: 0,
        };
        // τ_b = 1/4 before τ_a = 3/4.
        let packed = feed(&mut detector, at(1.0, 1.0), &mut hook, &mut words, 0);
        let got: Vec<u32> = fgw_decode(words.word.free_group_word).collect();
        assert_eq!(got, vec![B, A], "the word is not in τ order");
        assert_eq!(
            (words.loads.get(), words.stores),
            (2, 2),
            "two crossings, two appends"
        );
        assert_eq!(hook.prev, A, "prev is the word's last symbol");
        // A quiet substep neither reads nor writes.
        let packed = feed(&mut detector, at(2.0, 2.0), &mut hook, &mut words, packed);
        assert_eq!(
            (words.loads.get(), words.stores),
            (2, 2),
            "a quiet substep touched the word"
        );
        // Back over both, τ_a = 2/5 before τ_b = 2/3: A cancels the a on top, then B the b, and the word is empty.
        feed(&mut detector, at(-3.0, -1.0), &mut hook, &mut words, packed);
        assert_eq!(
            fgw_length_raw(words.word.free_group_word),
            0,
            "the word is not in τ order: the recrossing does not cancel it"
        );
        assert_eq!(hook.prev, FGW_NO_SYMBOL, "the empty word's prev");
        assert_eq!(
            (words.loads.get(), words.stores),
            (4, 4),
            "two crossings, two appends"
        );
    }

    #[test]
    fn double_crossing_reaches_the_word() {
        check_word(|d, e, h, w, p| d.accept_into(e, h, w, p));
    }

    /// The substep's two crossings appended in the opposite order.
    #[cfg(feature = "controls")]
    fn reversed_feed(
        d: &mut CrossingDetector<f64>,
        e: CutDistances<f64>,
        h: &mut CrossingHook,
        w: &mut Counting,
        p: u32,
    ) -> u32 {
        let c: SubstepCrossings = d.accept(e);
        let order: Vec<u32> = c.symbols[..c.count as usize]
            .iter()
            .rev()
            .copied()
            .collect();
        let mut p = p;
        for s in order {
            p = h.crossing(w, p, s);
        }
        p
    }

    negative_control!(
        double_crossing_reaches_the_word,
        "the crossings appended against τ make another word",
        expected = "the word is not in τ order",
        check_word(reversed_feed)
    );

    // ── Positions: §1's cuts ─────────────────────────────────────────────────────────────────────────────────────────────

    type Cuts<T> = fn(&[[T; 2]; 3]) -> CutDistances<T>;

    /// The named body at `(0, y)`, the two others at `(−1, 0)` and `(1, 0)`, the lower index on the left; `d` is worked by
    /// hand for each in `check_syzygies`.
    fn bridge(between: usize, y: f64) -> [[f64; 2]; 3] {
        match between {
            0 => [[0.0, y], [-1.0, 0.0], [1.0, 0.0]],
            1 => [[-1.0, 0.0], [0.0, y], [1.0, 0.0]],
            _ => [[-1.0, 0.0], [1.0, 0.0], [0.0, y]],
        }
    }

    fn march<T: Q>(cuts: Cuts<T>, states: &[[[f64; 2]; 3]]) -> Vec<Vec<u32>> {
        let of = |r: &[[f64; 2]; 3]| cuts(&r.map(|p| p.map(T::of)));
        let mut detector = CrossingDetector::new(of(&states[0]));
        states[1..]
            .iter()
            .map(|r| {
                let c: SubstepCrossings = detector.accept(of(r));
                c.symbols[..c.count as usize].to_vec()
            })
            .collect()
    }

    // ── syzygy_known_answers ─────────────────────────────────────────────────────────────────────────────────────

    fn check_syzygies<T: Q>(cuts: Cuts<T>) {
        // Worked from d = −((r₁ − r₀) × (r₂ − r₀)) by hand. bridge(0, y): u = (−1, −y), w = (1, −y), u × w = 2y, d = −2y.
        // bridge(2, y): u = (2, 0), w = (1, y), u × w = 2y, d = −2y. bridge(1, y): u = (1, y), w = (2, 0), u × w = −2y, d = 2y.
        // So y > 0 is d < 0 (L⁺'s hemisphere) for bodies 0 and 2. Body 0 between is cut a, body 2 cut b, body 1 neither.
        let e: &[u32] = &[];
        for (body, gen, inv) in [(0usize, A, INV_A), (2, B, INV_B)] {
            let path = |ys: &[f64]| -> Vec<_> { ys.iter().map(|&y| bridge(body, y)).collect() };
            let cases: [(&[f64], &[&[u32]]); 6] = [
                (&[1.0, -1.0], &[&[gen]]),
                (&[-1.0, 1.0], &[&[inv]]),
                // An endpoint exactly on the equator is on the non-negative side, counted once.
                (&[1.0, 0.0, -1.0], &[&[gen], e]),
                (&[-1.0, 0.0, 1.0], &[e, &[inv]]),
                // A touch from L⁺'s side crosses and recrosses; a touch from L⁻'s side does not cross.
                (&[1.0, 0.0, 1.0], &[&[gen], &[inv]]),
                (&[-1.0, 0.0, -1.0], &[e, e]),
            ];
            for (ys, want) in cases {
                let want: Vec<Vec<u32>> = want.iter().map(|s| s.to_vec()).collect();
                assert_eq!(
                    march(cuts, &path(ys)),
                    want,
                    "the syzygy of body {body} between, y through {ys:?} at {}",
                    T::NAME
                );
            }
        }
        // Body 1 between: the segment that is no cut (Appendix C's 22 = empty).
        for ys in [[1.0, -1.0], [-1.0, 1.0]] {
            let path = [bridge(1, ys[0]), bridge(1, ys[1])];
            assert_eq!(
                march(cuts, &path),
                vec![Vec::<u32>::new()],
                "the syzygy of body 1 between is not a cut"
            );
        }
        // The other outer order, bodies 1 and 2 exchanged: u × w changes sign, so the sense is the other way round.
        let swapped = |y: f64| [[0.0, y], [1.0, 0.0], [-1.0, 0.0]];
        assert_eq!(
            march(cuts, &[swapped(-1.0), swapped(1.0)]),
            vec![vec![A]],
            "the syzygy of body 0 between, orientation from the labels, not the plane"
        );
        // Across a substep the classifier differs: the gate is the non-negative endpoint's. d = −2 at bridge(0, 1), +2 at
        // bridge(2, −1), so positive sense, the end reads body 2; and backwards, negative sense, the start reads body 2.
        assert_eq!(
            march(cuts, &[bridge(0, 1.0), bridge(2, -1.0)]),
            vec![vec![B]],
            "the gate at the non-negative endpoint"
        );
        assert_eq!(
            march(cuts, &[bridge(2, -1.0), bridge(0, 1.0)]),
            vec![vec![INV_B]],
            "the gate at the non-negative endpoint"
        );
    }

    #[test]
    fn syzygy_known_answers() {
        check_syzygies::<f32>(state_cuts::<f32>);
        check_syzygies::<f64>(state_cuts::<f64>);
    }

    /// Cut `a` where body 1 is between (`P₀₁`–`P₁₂`), not body 0.
    #[cfg(feature = "controls")]
    fn wrong_cut(r: &[[f64; 2]; 3]) -> CutDistances<f64> {
        let mid = [r[1], r[0], r[2]];
        let c = state_cuts(r);
        CutDistances {
            gate_a: state_cuts(&mid).gate_a,
            ..c
        }
    }

    negative_control!(
        syzygy_known_answers,
        "the middle body's segment as cut a",
        expected = "the syzygy of body",
        check_syzygies::<f64>(wrong_cut)
    );

    // ── cuts_invariances ─────────────────────────────────────────────────────────────────────────────────────────

    /// The classifier's body from integer positions, and whether its greatest squared separation is unique.
    fn longest(r: [[i64; 2]; 3]) -> (u32, bool) {
        let sq = |i: usize, j: usize| (r[j][0] - r[i][0]).pow(2) + (r[j][1] - r[i][1]).pow(2);
        let n = [sq(1, 2), sq(2, 0), sq(0, 1)];
        let top = *n.iter().max().expect("three");
        let k = n.iter().position(|&x| x == top).expect("the greatest");
        (k as u32, n.iter().filter(|&&x| x == top).count() == 1)
    }

    fn doubled_area(r: [[i64; 2]; 3]) -> i64 {
        let u = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let w = [r[2][0] - r[0][0], r[2][1] - r[0][1]];
        u[0] * w[1] - u[1] * w[0]
    }

    fn check_invariances<T: Q>(cuts: Cuts<T>) {
        let c = || -6i64..=6;
        let point = || (c(), c());
        prop::run(
            &((point(), point(), point()), (c(), c())),
            |((p0, p1, p2), (tx, ty))| {
                let r = [[p0.0, p0.1], [p1.0, p1.1], [p2.0, p2.1]];
                let real = |r: [[i64; 2]; 3], s: f64| r.map(|q| q.map(|v| T::of(v as f64 * s)));
                let base = cuts(&real(r, 1.0));
                let (k, unique) = longest(r);
                let gates = (k == 0, k == 2);

                let moved = r.map(|q| [q[0] + tx, q[1] + ty]);
                let turned = r.map(|q| [-q[1], q[0]]);
                for (name, image) in [("translation", moved), ("rotation", turned)] {
                    let x = cuts(&real(image, 1.0));
                    prop_assert_eq!(x.a, base.a, "d under {} of {:?}", name, r);
                    prop_assert_eq!(
                        (x.gate_a, x.gate_b),
                        (base.gate_a, base.gate_b),
                        "the classifier under {} of {:?}",
                        name,
                        r
                    );
                }

                // The whole exponent range: the classifier at every scale; d's side where d is not below the normal range.
                for s in [T::SCALE, 40, 1, -40, -T::SCALE] {
                    let x = cuts(&real(r, two_to(s)));
                    prop_assert_eq!(
                        (x.gate_a, x.gate_b),
                        gates,
                        "the classifier at scale 2^{} of {:?}",
                        s,
                        r
                    );
                    if s >= 0 {
                        let area = doubled_area(r);
                        let negative = kernel::word::crossing::negative(x.a);
                        prop_assert_eq!(negative, area > 0, "d's side at scale 2^{} of {:?}", s, r);
                    }
                }

                // Bodies 0 and 2 exchanged: the triangle's orientation reverses, and the two named segments exchange.
                let swap = cuts(&real([r[2], r[1], r[0]], 1.0));
                prop_assert_eq!(
                    swap.a,
                    T::of(doubled_area(r) as f64),
                    "d under bodies 0 and 2 exchanged, {:?}",
                    r
                );
                prop_assert_eq!(
                    base.a,
                    T::of(-doubled_area(r) as f64),
                    "d from positions, {:?}",
                    r
                );
                if unique {
                    prop_assert_eq!(
                        (swap.gate_a, swap.gate_b),
                        (base.gate_b, base.gate_a),
                        "the gates under bodies 0 and 2 exchanged, {:?}",
                        r
                    );
                }
                Ok(())
            },
        );
    }

    #[test]
    fn cuts_invariances() {
        check_invariances::<f32>(state_cuts::<f32>);
        check_invariances::<f64>(state_cuts::<f64>);
    }

    /// The classifier on the plain float squares, which underflow together at a small enough scale and tie.
    #[cfg(feature = "controls")]
    fn plain_gates(r: &[[f32; 2]; 3]) -> CutDistances<f32> {
        let sq = |i: usize, j: usize| {
            let (x, y) = (r[j][0] - r[i][0], r[j][1] - r[i][1]);
            x * x + y * y
        };
        let n = [sq(1, 2), sq(2, 0), sq(0, 1)];
        let k = (0..3).fold(0, |k, j| if n[j] > n[k] { j } else { k });
        CutDistances {
            gate_a: k == 0,
            gate_b: k == 2,
            ..state_cuts(r)
        }
    }

    negative_control!(
        cuts_invariances,
        "the plain squares tie below the normal range",
        expected = "the classifier at scale",
        check_invariances::<f32>(plain_gates)
    );

    // ── march_reversed_reads_the_inverse ─────────────────────────────────────────────────────────────────────────

    /// A reader of a march from positions: the crossings it appends, in order.
    type Read = fn(&[[[f64; 2]; 3]]) -> Vec<u32>;

    fn read_at<T: Q>(states: &[[[f64; 2]; 3]]) -> Vec<u32> {
        march(state_cuts::<T>, states).concat()
    }

    fn check_reversal(read: Read) {
        // Small integer coordinates, so an endpoint exactly on the equator is common.
        let c = || (-3i32..=3).prop_map(f64::from);
        let state = || proptest::array::uniform3((c(), c()).prop_map(|(x, y)| [x, y]));
        prop::run(&proptest::collection::vec(state(), 2..24), |states| {
            let mut back = states.clone();
            back.reverse();
            let inverse: Vec<u32> = read(&states).iter().rev().map(|s| s ^ 1).collect();
            prop_assert_eq!(
                read(&back),
                inverse,
                "the march backwards does not read the inverse: {:?}",
                states
            );
            Ok(())
        });
    }

    #[test]
    fn march_reversed_reads_the_inverse() {
        check_reversal(read_at::<f32>);
        check_reversal(read_at::<f64>);
    }

    /// The gate read at the start of every substep, not at its non-negative endpoint.
    #[cfg(feature = "controls")]
    fn gate_at_start(states: &[[[f64; 2]; 3]]) -> Vec<u32> {
        states
            .windows(2)
            .flat_map(|w| {
                let (s, e) = (state_cuts(&w[0]), state_cuts(&w[1]));
                detect(
                    s,
                    CutDistances {
                        gate_a: s.gate_a,
                        gate_b: s.gate_b,
                        ..e
                    },
                )
            })
            .collect()
    }

    negative_control!(
        march_reversed_reads_the_inverse,
        "a gate read at each substep's start depends on the march's direction",
        expected = "the march backwards does not read the inverse",
        check_reversal(gate_at_start)
    );

    // ── prl_fixture_against_appendix_c ───────────────────────────────────────────────────────────────────────────

    fn codes(w: &str) -> Vec<u32> {
        w.chars()
            .map(|c| match c {
                'a' => A,
                'A' => INV_A,
                'b' => B,
                'B' => INV_B,
                _ => panic!("{c} is no letter"),
            })
            .collect()
    }

    fn cyclic(w: &[u32]) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for &s in w {
            if out.last() == Some(&(s ^ 1)) {
                out.pop();
            } else {
                out.push(s);
            }
        }
        let mut lo = 0;
        let mut hi = out.len();
        while hi - lo > 1 && out[lo] == out[hi - 1] ^ 1 {
            lo += 1;
            hi -= 1;
        }
        out[lo..hi].to_vec()
    }

    fn is_rotation(w: &[u32], of: &[u32]) -> bool {
        w.len() == of.len()
            && (0..of.len().max(1)).any(|i| of[i..].iter().chain(&of[..i]).eq(w.iter()))
    }

    /// Table I's printed form written out: `(u)n` is `u` `n` times, a bare `(u)` once, letters themselves.
    fn expand(printed: &str) -> String {
        let mut out = String::new();
        let mut rest = printed;
        while let Some(c) = rest.chars().next() {
            if c == '(' {
                let close = rest.find(')').expect("a closing bracket");
                let body = &rest[1..close];
                rest = &rest[close + 1..];
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                rest = &rest[digits.len()..];
                out.push_str(&body.repeat(digits.parse().unwrap_or(1)));
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        out
    }

    /// Appendix C's reading, done by plain arithmetic: at each sign change of the orientation the digit of the body between
    /// (ours 0, 1, 2 its 1, 2, 3), the segment read at the non-negative endpoint; digits paired from a crossing out of `L⁺`'s
    /// side; `a = 12, A = 21, b = 32, B = 23`, and `22 = empty` so that `pq = (p2)(2q)`.
    fn appendix_c(states: &[[[f64; 2]; 3]]) -> Vec<u32> {
        let area = |r: &[[f64; 2]; 3]| {
            (r[1][0] - r[0][0]) * (r[2][1] - r[0][1]) - (r[1][1] - r[0][1]) * (r[2][0] - r[0][0])
        };
        let digit = |r: &[[f64; 2]; 3]| {
            let sq = |i: usize, j: usize| (r[j][0] - r[i][0]).powi(2) + (r[j][1] - r[i][1]).powi(2);
            let n = [sq(1, 2), sq(2, 0), sq(0, 1)];
            (0..3).fold(0, |k, j| if n[j] > n[k] { j } else { k }) + 1
        };
        let mut crossings: Vec<(bool, usize)> = Vec::new();
        for w in states.windows(2) {
            let (s0, s1) = (area(&w[0]), area(&w[1]));
            if (s0 > 0.0) != (s1 > 0.0) {
                let out_of_l_plus = s0 > 0.0;
                crossings.push((
                    out_of_l_plus,
                    digit(if out_of_l_plus { &w[1] } else { &w[0] }),
                ));
            }
        }
        if !crossings[0].0 {
            crossings.rotate_left(1);
        }
        assert_eq!(crossings.len() % 2, 0, "the orbit's syzygies pair up");
        let mut word = Vec::new();
        for pair in crossings.chunks(2) {
            assert!(
                pair[0].0 && !pair[1].0,
                "the syzygies alternate hemispheres"
            );
            match pair[0].1 {
                1 => word.push(A),
                3 => word.push(B),
                _ => {}
            }
            match pair[1].1 {
                1 => word.push(INV_A),
                3 => word.push(INV_B),
                _ => {}
            }
        }
        cyclic(&word)
    }

    fn read(cuts: Cuts<f64>, states: &[[[f64; 2]; 3]]) -> Vec<u32> {
        cyclic(&march(cuts, states).concat())
    }

    fn check_fixture(cuts: Cuts<f64>) {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/crossings/prl_orbits.json"
        );
        let text = std::fs::read_to_string(path).expect("read the fixture");
        let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
        let orbits = doc["orbits"].as_array().expect("orbits");
        let mut tally = [0usize; 2];
        for orbit in orbits {
            let name = orbit["name"].as_str().expect("name");
            let published = orbit["published"].as_str().expect("published");
            assert_eq!(
                expand(orbit["table_i"]["word"].as_str().expect("printed")),
                published,
                "{name}: the published word is not Table I's printed form"
            );
            match orbit["symmetry"].as_str().expect("symmetry") {
                "conjugacy" => tally[0] += 1,
                "inverse" => tally[1] += 1,
                other => panic!("{name}: §1 names no orbit read up to {other}"),
            }
            let states: Vec<[[f64; 2]; 3]> = orbit["states"]
                .as_array()
                .expect("states")
                .iter()
                .map(|s| {
                    let body =
                        |k: usize| [s[k][0].as_f64().expect("x"), s[k][1].as_f64().expect("y")];
                    [body(0), body(1), body(2)]
                })
                .collect();
            let got = read(cuts, &states);
            assert!(
                is_rotation(&got, &appendix_c(&states)),
                "{name}: the word read is not Appendix C's reading"
            );
            // §1: "the other outer-body order reads each of the ten orbits below within those symmetries too".
            let other: Vec<_> = states.iter().map(|r| [r[2], r[1], r[0]]).collect();
            let got = read(cuts, &other);
            let want = cyclic(&codes(published));
            let inverse: Vec<u32> = got.iter().rev().map(|s| s ^ 1).collect();
            let exchange: Vec<u32> = got.iter().map(|s| s ^ 1).collect();
            let both: Vec<u32> = inverse.iter().map(|s| s ^ 1).collect();
            assert!(
                [&got, &inverse, &exchange, &both]
                    .iter()
                    .any(|w| is_rotation(w, &want)),
                "{name}: the other outer-body order is not within the symmetries"
            );
        }
        assert_eq!(
            tally,
            [8, 2],
            "§1's tally: eight up to cyclic permutation, two up to the inverse"
        );
    }

    #[test]
    fn prl_fixture_against_appendix_c() {
        check_fixture(state_cuts::<f64>);
    }

    /// Cut `a` read on body 1's segment.
    #[cfg(feature = "controls")]
    fn body_one_is_a(r: &[[f64; 2]; 3]) -> CutDistances<f64> {
        wrong_cut(r)
    }

    negative_control!(
        prl_fixture_against_appendix_c,
        "another segment as cut a is not Appendix C's reading",
        expected = "the word read is not Appendix C's reading",
        check_fixture(body_one_is_a)
    );
}

/// The branch-cut detector's wiring, the detector on a real march, written from the requirements and
/// contract §1, not from the implementation. Path A does not apply: these ICs enter the loop directly, as
/// physical `(m, r, p)`.
/// - `rotations_inside_a_macro_step`: a close pair turning several times per macro-step, so several
///   crossings fall inside one macro-step of a real march. Hand-worked from §1, with `u` the pair's separation and the
///   third body far along it: `d` follows `u`'s sine; one of the pair's two alignments per turn has an outer body of the
///   pair between, and appends one letter, the other has body 1 between and appends none. So `n` turns read one letter
///   `n` times, its sense fixed by the sense of rotation, and `n` is Kepler's count.
/// - `word_leaves_the_run_alone`: every occupant, at the sample's own index, against
///   an unwired run: the state and every descriptor bit but `last_symbol` unchanged, the neighbours untouched, and the
///   word the one a literal reading of §1, in plain float arithmetic here, gives over the same substeps.
/// - The word's truncation through the loop (`march_truncates`): past 76 letters the word holds the
///   truncation sentinel and its retained prefix.
/// - The published-class cross-check on the kernel's own substeps (`march_reads_the_published_class`): the ten
///   orbits of Table I at the finer step the word-calculus test's note records as reading all ten. That word-calculus
///   test itself is not here.
///
/// Each check takes the march as a function, so its negative control runs the same check on a faulty one.
mod detector_march {
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::advance::Lent;
    use kernel::driver::march::Pair;

    use kernel::decode::Ic;
    use kernel::driver::advance::Cadence;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::march_detecting;
    use kernel::driver::march::march_with;
    use kernel::driver::march::WrapperReal;
    use kernel::driver::march::WrapperUniforms;
    use kernel::driver::nsub_table::{thresholds, NsubConfig};
    use kernel::generated::links::LinkReal;
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{Geom, State};
    use kernel::payload::{
        fgw_length_raw, sd_last_symbol, set_last_symbol, FreeGroupWord, FGW_CAPACITY,
        FGW_LENGTH_SENTINEL,
    };
    use kernel::real::IeeeBits;
    use kernel::word::fgw_decode;
    use validation::negative_control;

    const A: u32 = 0;
    const INV_A: u32 = 1;
    const B: u32 = 2;
    const INV_B: u32 = 3;

    /// Separation of the close pair; its Kepler period at G = 1 and unit masses is `2π√(s³/2)`.
    const S: f64 = 2e-3;

    fn period() -> f64 {
        2.0 * std::f64::consts::PI * (S * S * S / 2.0).sqrt()
    }

    fn uniforms<R>(dt: R, steps: u32) -> WrapperUniforms<R> {
        WrapperUniforms {
            dt_macro: dt,
            horizon_steps: steps,
            n_max: NsubConfig::DEFAULT.n_max,
            thresholds: thresholds(&NsubConfig::DEFAULT).expect("the default sim key generates"),
        }
    }

    /// A float the rotation runs at.
    trait Q: WrapperReal + LinkReal + IeeeBits {
        fn of(v: f64) -> Self;
    }
    impl Q for f32 {
        fn of(v: f64) -> f32 {
            v as f32
        }
    }
    impl Q for f64 {
        fn of(v: f64) -> f64 {
            v
        }
    }

    /// The close pair `pair`, a circular orbit starting with the higher body minus the lower along +y, turning anticlockwise
    /// or not; the third body at rest at `(far, 0)`. For pair (0, 1), `r₁ − r₀` turning anticlockwise from +y reaches −x, body
    /// 0 between, in a quarter period, with `d` falling: `A`. For pair (1, 2), `r₁ − r₂` starts along −y and reaches +x, body 2
    /// between, in a quarter period anticlockwise, with `d` rising: `b`. Clockwise each takes three quarters and inverts.
    fn rotation<R: Q>(pair: [usize; 2], far: f64, anticlockwise: bool) -> Ic<R> {
        let v = (2.0 / S).sqrt() / 2.0;
        let v = if anticlockwise { v } else { -v };
        let mut r = [[0.0f64; 2]; 3];
        let mut p = [[0.0f64; 2]; 3];
        r[pair[0]] = [0.0, -S / 2.0];
        r[pair[1]] = [0.0, S / 2.0];
        p[pair[0]] = [v, 0.0];
        p[pair[1]] = [-v, 0.0];
        r[3 - pair[0] - pair[1]] = [far, 0.0];
        let of = |x: [[f64; 2]; 3]| x.map(|b| b.map(R::of));
        Ic {
            m: [R::of(1.0); 3],
            r: of(r),
            p: of(p),
        }
    }

    /// A loop run with its word: `march_word`, or a control's faulty one.
    type RotationMarch<R> = fn(&Ic<R>, &WrapperUniforms<R>, &mut [FreeGroupWord]) -> u32;

    fn wired<R: Q>(ic: &Ic<R>, u: &WrapperUniforms<R>, words: &mut [FreeGroupWord]) -> u32 {
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        crate::march_support::word::<Rk4, R, _, _>(ic, u, &mut cadence, 0, words).total_substeps
    }

    /// The cases of the rotation: pair, far body's place, sense, the letter §1 gives, and the fraction of a period to the
    /// first alignment that appends it, from a start at `u` along +y.
    const ROTATIONS: [([usize; 2], f64, bool, u32, f64); 4] = [
        ([0, 1], 1.0, true, INV_A, 0.25),
        ([0, 1], 1.0, false, A, 0.75),
        ([1, 2], -1.0, true, B, 0.25),
        ([1, 2], -1.0, false, INV_B, 0.75),
    ];

    fn check_rotations<R: Q>(march: RotationMarch<R>) {
        // 20.5 turns, over 8 macro-steps: more than two turns per macro-step, and the run ends a quarter period from the
        // nearest appending alignment in every case, so the count has no edge to fall on.
        let t = 20.5 * period();
        let steps = 8u32;
        for (pair, far, anticlockwise, letter, first) in ROTATIONS {
            let ic = rotation::<R>(pair, far, anticlockwise);
            let mut words = [FreeGroupWord::default()];
            let substeps = march(
                &ic,
                &uniforms(R::of(t / f64::from(steps)), steps),
                &mut words,
            );
            assert!(
                substeps > steps,
                "{pair:?}: the macro-steps are not divided into substeps"
            );
            let turns = 20.5 - first;
            let want = turns.floor() as usize + 1;
            assert!(want > steps as usize, "more letters than macro-steps");
            let got: Vec<u32> = fgw_decode(words[0].free_group_word).collect();
            assert_eq!(
                got,
                vec![letter; want],
                "{pair:?}, anticlockwise {anticlockwise}: the word is not one letter per turn"
            );
        }
    }

    #[test]
    fn rotations_inside_a_macro_step() {
        check_rotations::<f64>(wired::<f64>);
        check_rotations::<f32>(wired::<f32>);
    }

    /// Records the positions of each substep the loop hands it.
    #[derive(Default)]
    struct Recording {
        r: Vec<[[f64; 2]; 3]>,
    }

    impl Cadence<f64> for Recording {
        fn after_step(&mut self, state: &mut State<f64>, _geom: &mut Geom<f64>) {
            self.r.push(state.r);
        }
        fn done(&self) -> bool {
            false
        }
    }

    /// §1 read literally in plain float arithmetic: `d = −(r₁ − r₀) × (r₂ − r₀)`, `d < 0` then `d ≥ 0` the generator, the
    /// reverse its inverse; the body opposite the longest side, lowest on a tie, at the non-negative endpoint; body 0 is
    /// `a`, body 2 `b`, body 1 no letter. Free reduction is by the last letter.
    fn literal_reading(states: &[[[f64; 2]; 3]]) -> Vec<u32> {
        let d = |r: &[[f64; 2]; 3]| {
            let (u, w) = (
                [r[1][0] - r[0][0], r[1][1] - r[0][1]],
                [r[2][0] - r[0][0], r[2][1] - r[0][1]],
            );
            -(u[0] * w[1] - u[1] * w[0])
        };
        let between = |r: &[[f64; 2]; 3]| {
            let side =
                |i: usize, j: usize| (r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2);
            let sides = [side(1, 2), side(0, 2), side(0, 1)];
            let mut k = 0;
            for i in 1..3 {
                if sides[i] > sides[k] {
                    k = i;
                }
            }
            k
        };
        let mut word: Vec<u32> = Vec::new();
        for pair in states.windows(2) {
            let (d0, d1) = (d(&pair[0]), d(&pair[1]));
            let letter = if d0 < 0.0 && d1 >= 0.0 {
                Some((between(&pair[1]), 0))
            } else if d0 >= 0.0 && d1 < 0.0 {
                Some((between(&pair[0]), 1))
            } else {
                None
            };
            let s = match letter {
                Some((0, sense)) => A + sense,
                Some((2, sense)) => B + sense,
                _ => continue,
            };
            if word.last() == Some(&(s ^ 1)) {
                word.pop();
            } else {
                word.push(s);
            }
        }
        word
    }

    /// Butterfly I, Table I's row, at its period: `(m, r, p)` with its middle body ours 1.
    fn butterfly() -> (Ic<f64>, f64) {
        let (vx, vy, t) = (0.30689, 0.12551, 6.2356);
        (
            Ic {
                m: [1.0; 3],
                r: [[-1.0, 0.0], [0.0, 0.0], [1.0, 0.0]],
                p: [[vx, vy], [-2.0 * vx, -2.0 * vy], [vx, vy]],
            },
            t,
        )
    }

    /// The word's run, at index `SLOT` of a buffer of five: `march_word`, or a control's faulty one.
    type SlotMarch = fn(
        &Ic<f64>,
        &WrapperUniforms<f64>,
        &mut [FreeGroupWord],
    ) -> kernel::payload::SimStateBaseOf<f64>;

    const SLOT: usize = 2;

    fn at_slot<O: Pair>(
        ic: &Ic<f64>,
        u: &WrapperUniforms<f64>,
        words: &mut [FreeGroupWord],
    ) -> kernel::payload::SimStateBaseOf<f64> {
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        crate::march_support::word::<O, f64, _, _>(ic, u, &mut cadence, SLOT, words)
    }

    fn check_leaves_alone<O: Pair>(march: SlotMarch) {
        let (ic, t) = butterfly();
        let dt = 1e-3;
        let u = uniforms(dt, (t / dt).ceil() as u32);
        let plain = march_detecting::<O, f64>(
            &ic,
            &crate::march_support::grid::<O, _>(&u),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let mut words = [FreeGroupWord::default(); 5];
        let out = march(&ic, &u, &mut words);
        assert_eq!(out.r, plain.r, "the word changed the positions");
        assert_eq!(out.p, plain.p, "the word changed the momenta");
        assert_eq!(
            out.total_substeps, plain.total_substeps,
            "the word changed the substeps"
        );
        assert_eq!(out.times, plain.times, "the word changed the times");
        assert_eq!(
            out.packed_b, plain.packed_b,
            "the word changed the descriptor"
        );
        assert_eq!(
            set_last_symbol(out.packed_a, 0),
            set_last_symbol(plain.packed_a, 0),
            "the word changed the descriptor's other bits"
        );
        for (i, w) in words.iter().enumerate() {
            if i != SLOT {
                assert_eq!(
                    w.free_group_word, [0; 4],
                    "a neighbour's word was written at index {i}"
                );
            }
        }

        let mut recording = Recording::default();
        march_with::<O, f64, _>(
            &ic,
            &crate::march_support::grid::<O, _>(&u),
            Lent(&mut recording),
        );
        let mut states = vec![ic.r];
        states.extend_from_slice(&recording.r);
        let want = literal_reading(&states);
        let got: Vec<u32> = fgw_decode(words[SLOT].free_group_word).collect();
        assert!(!want.is_empty(), "the orbit crosses nothing to compare");
        assert_eq!(
            got, want,
            "the stored word is not §1's reading of the same substeps"
        );
        assert_eq!(
            sd_last_symbol(out.packed_a),
            *want.last().expect("not empty"),
            "last_symbol does not mirror the word"
        );
    }

    #[test]
    fn word_leaves_the_run_alone() {
        check_leaves_alone::<Rk4>(at_slot::<Rk4>);
        check_leaves_alone::<Kdk>(at_slot::<Kdk>);
        check_leaves_alone::<Yoshida4>(at_slot::<Yoshida4>);
        check_leaves_alone::<Yoshida6>(at_slot::<Yoshida6>);
        check_leaves_alone::<Euler>(at_slot::<Euler>);
    }

    /// The sample's word written at the neighbour's index.
    #[cfg(feature = "controls")]
    fn wrong_slot(
        ic: &Ic<f64>,
        u: &WrapperUniforms<f64>,
        words: &mut [FreeGroupWord],
    ) -> kernel::payload::SimStateBaseOf<f64> {
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        crate::march_support::word::<Rk4, f64, _, _>(ic, u, &mut cadence, SLOT + 1, words)
    }

    negative_control!(
        word_leaves_the_run_alone,
        "a word written at another sample's index is seen",
        expected = "a neighbour's word was written",
        check_leaves_alone::<Rk4>(wrong_slot)
    );

    // ── Detection only at the macro-step: the control the rotation exists for ────────────────────────────────────────────

    /// The detector fed only each macro-step's last state, read from the run's own substeps: the "once per macro-step"
    /// detection the payload design forbids (dd_simstate_payload), with its letters through §1's literal reading into
    /// the word.
    #[cfg(feature = "controls")]
    fn per_macro_step(ic: &Ic<f64>, u: &WrapperUniforms<f64>, words: &mut [FreeGroupWord]) -> u32 {
        use kernel::word::{state_cuts, CrossingDetector, CrossingHook};
        let mut recording = Recording::default();
        let out = march_with::<Rk4, f64, _>(
            ic,
            &crate::march_support::grid::<Rk4, _>(u),
            Lent(&mut recording),
        )
        .0;
        let per = recording.r.len() / u.horizon_steps as usize;
        let mut detector = CrossingDetector::new(state_cuts(&ic.r));
        let mut hook = CrossingHook::new(0);
        let mut packed_a = 0;
        for r in recording.r.iter().skip(per - 1).step_by(per) {
            packed_a = detector.accept_into(state_cuts(r), &mut hook, words, packed_a);
        }
        out.total_substeps
    }

    negative_control!(
        rotations_inside_a_macro_step,
        "detection once per macro-step loses the turns inside it",
        expected = "the word is not one letter per turn",
        check_rotations::<f64>(per_macro_step)
    );

    // ── march_truncates ──────────────────────────────────────────────────────────────────────────────────────────

    fn check_truncates(march: RotationMarch<f64>) {
        let t = 90.5 * period();
        let steps = 36u32;
        let (pair, far, anticlockwise, letter, _) = ROTATIONS[0];
        let ic = rotation::<f64>(pair, far, anticlockwise);
        let mut words = [FreeGroupWord::default()];
        march(&ic, &uniforms(t / f64::from(steps), steps), &mut words);
        assert_eq!(
            fgw_length_raw(words[0].free_group_word),
            FGW_LENGTH_SENTINEL,
            "more crossings than the capacity did not truncate"
        );
        let got: Vec<u32> = fgw_decode(words[0].free_group_word).collect();
        assert_eq!(
            got,
            vec![letter; FGW_CAPACITY as usize],
            "the retained prefix is not the march's first letters"
        );
    }

    #[test]
    fn march_truncates() {
        check_truncates(wired::<f64>);
    }

    /// The loop with no word.
    #[cfg(feature = "controls")]
    fn unwired(ic: &Ic<f64>, u: &WrapperUniforms<f64>, _words: &mut [FreeGroupWord]) -> u32 {
        march_detecting::<Rk4, f64>(
            ic,
            &crate::march_support::grid::<Rk4, _>(u),
            CollisionRadius::none(),
            false,
            u32::MAX,
        )
        .total_substeps
    }

    negative_control!(
        march_truncates,
        "a run with detection unwired fills no word",
        expected = "did not truncate",
        check_truncates(unwired)
    );

    // ── march_reads_the_published_class ──────────────────────────────────────────────────────────────────────────

    fn codes(w: &str) -> Vec<u32> {
        w.chars()
            .map(|c| match c {
                'a' => A,
                'A' => INV_A,
                'b' => B,
                'B' => INV_B,
                _ => panic!("{c} is no letter"),
            })
            .collect()
    }

    fn cyclic(w: &[u32]) -> Vec<u32> {
        let mut out = w.to_vec();
        while out.len() > 1 && out[0] == out[out.len() - 1] ^ 1 {
            out.remove(0);
            out.pop();
        }
        out
    }

    fn is_rotation(w: &[u32], of: &[u32]) -> bool {
        w.len() == of.len()
            && (0..of.len().max(1)).any(|i| of[i..].iter().chain(&of[..i]).eq(w.iter()))
    }

    /// The ten orbits marched at `dt` through `march_word` with Table I's middle body at `middle`: each reads its
    /// published word, cyclically, or with its inverse, the `(a, b) ↔ (A, B)`
    /// exchange, or both.
    fn check_published(dt: f64, middle: usize) {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/crossings/prl_orbits.json"
        );
        let text = std::fs::read_to_string(path).expect("read the fixture");
        let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
        for orbit in doc["orbits"].as_array().expect("orbits") {
            let name = orbit["name"].as_str().expect("name");
            let row = &orbit["table_i"];
            let (vx, vy, t) = (
                row["vx"].as_f64().expect("vx"),
                row["vy"].as_f64().expect("vy"),
                row["T"].as_f64().expect("T"),
            );
            let (outer0, outer1) = if middle == 1 { (0, 2) } else { (1, 2) };
            let mut r = [[0.0; 2]; 3];
            let mut p = [[0.0; 2]; 3];
            r[outer0] = [-1.0, 0.0];
            r[outer1] = [1.0, 0.0];
            p[outer0] = [vx, vy];
            p[outer1] = [vx, vy];
            p[middle] = [-2.0 * vx, -2.0 * vy];
            let ic = Ic { m: [1.0; 3], r, p };
            let mut words = [FreeGroupWord::default()];
            let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
            crate::march_support::word::<Rk4, f64, _, _>(
                &ic,
                &uniforms(dt, (t / dt).ceil() as u32),
                &mut cadence,
                0,
                &mut words[..],
            );
            let got = cyclic(&fgw_decode(words[0].free_group_word).collect::<Vec<_>>());
            let want = cyclic(&codes(orbit["published"].as_str().expect("published")));
            let inverse: Vec<u32> = got.iter().rev().map(|s| s ^ 1).collect();
            let exchange: Vec<u32> = got.iter().map(|s| s ^ 1).collect();
            let both: Vec<u32> = inverse.iter().map(|s| s ^ 1).collect();
            assert!(
                [&got, &inverse, &exchange, &both]
                    .iter()
                    .any(|w| is_rotation(w, &want)),
                "{name}: the march does not read its published word"
            );
        }
    }

    /// The step is the word-calculus test's note's, which records all ten reading there.
    #[test]
    fn march_reads_the_published_class() {
        check_published(2.5e-4, 1);
    }

    negative_control!(
        march_reads_the_published_class,
        "§1: with the orbit's middle body not ours 1 the word is another",
        expected = "the march does not read its published word",
        check_published(2.5e-4, 0)
    );
}
