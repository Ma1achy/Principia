//! The word buffer's append and decode (`kernel::word`) and the generated word accessors' Rust target
//! (`kernel::payload`), against payload §3's rules computed here independently: the mixed-radix `W` by its Horner
//! recurrence in u128, and free reduction by a stack (dd_simstate_payload §3, §6; dd_generation_root §3.3, §3.3a).
//! - Random freely-reduced words up to 76 symbols pack as payload §3 lays them out and decode back; a push
//!   at 76 symbols truncates the word to length 127, `fgw_truncated`, the retained prefix 76 (`word_roundtrip`).
//! - `decode(append(s))` is the freely reduced `s` for random streams up to 76 symbols, and for fixed ones
//!   (`word_decode_reduced`); a decode replaying a corrupted continuation-table entry, or one dropping a base-3 digit,
//!   fails it (pitfalls §9).
//! - On the Rust target: the truncated fixture word (`fixtures/words/truncated.txt`) and the
//!   accessors at lengths 0, 1, 76 and 127; `ledger/tests/all/word_accessors.rs` holds the WGSL target to the same.
//! - The two targets' `fgw_symbol` and accessors agree on the GPU (`word_accessors_rust_and_wgsl_agree`).
//!
//! Each check takes the append or the decode as a function, so its control runs the same check on one with a fault.

use std::mem::{align_of, size_of};

use kernel::payload::{
    continuation_symbol, fgw_div3, fgw_length_raw, fgw_reduced_length, fgw_reduced_length_valid,
    fgw_retained_prefix_length, fgw_symbol, fgw_truncated, sd_last_symbol, sd_last_symbol_valid,
    FreeGroupWord, SimStateBase, SimStateFTLE, FGW_CAPACITY, FGW_LENGTH_SENTINEL, FGW_NO_SYMBOL,
    INVERSE,
};
use kernel::word::{fgw_append, fgw_decode, fgw_mul3_add, FgwAppended};
use proptest::prelude::*;
use validation::gpu::GpuHarness;
use validation::{negative_control, prop};

/// An append: [`fgw_append`], or a control's faulty one.
type Append = fn([u32; 4], u32, u32, u32) -> FgwAppended;

/// A decode: [`fgw_decode`] collected, or a control's faulty one.
type Decode = fn([u32; 4]) -> Vec<u32>;

/// [`fgw_decode`] collected, at most one symbol past the capacity, so a decode that never ends fails rather than
/// hangs.
fn decode(w: [u32; 4]) -> Vec<u32> {
    fgw_decode(w).take(FGW_CAPACITY as usize + 1).collect()
}

/// `packed_a`'s bits outside `last_symbol` (bits 8–9) the appends start from, so a check sees they are kept.
const PACKED_A: u32 = 0xa5c3_0c3a;

/// The empty word, `prev` none, and [`PACKED_A`], each symbol of `stream` appended in turn.
fn append_all(append: Append, stream: &[u32]) -> FgwAppended {
    stream.iter().fold(
        FgwAppended {
            word: [0; 4],
            prev: FGW_NO_SYMBOL,
            packed_a: PACKED_A,
        },
        |a, &s| append(a.word, a.prev, a.packed_a, s),
    )
}

/// `stream` freely reduced by a stack, as payload §3 defines it: a symbol after its inverse cancels both; a push onto
/// 76 symbols truncates, after which every symbol is ignored. The reduced symbols and whether it truncated.
fn reduce(stream: &[u32]) -> (Vec<u32>, bool) {
    let mut stack: Vec<u32> = Vec::new();
    for &s in stream {
        if stack.last().is_some_and(|&p| s == INVERSE[p as usize]) {
            stack.pop();
        } else if stack.len() == 76 {
            return (stack, true);
        } else {
            stack.push(s);
        }
    }
    (stack, false)
}

/// The digit of payload §3's frozen table that continues `prev` with `next`: `cont_symbol[e][prev] == next`.
fn digit(prev: u32, next: u32) -> u32 {
    let table = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
    (0..3)
        .find(|&e| table[e as usize][prev as usize] == next)
        .expect("a reduced word never continues a symbol with its inverse")
}

/// The word payload §3 packs `symbols` (freely reduced) into: `W = d₀`, then `W = 3W + e_k`, in u128; its low 96 bits in
/// `x`, `y`, `z`, its high bits in `.w` bits 0–24, `length` in bits 25–31.
fn packed(symbols: &[u32], length: u32) -> [u32; 4] {
    let w = symbols
        .windows(2)
        .fold(symbols.first().map_or(0u128, |&d| d.into()), |w, p| {
            3 * w + u128::from(digit(p[0], p[1]))
        });
    assert!(w < 1 << 121, "W fits 121 bits");
    [
        w as u32,
        (w >> 32) as u32,
        (w >> 64) as u32,
        (w >> 96) as u32 | (length << 25),
    ]
}

/// A freely-reduced word from `raw`: its first value the first symbol, each next value mod 3 the digit continuing the
/// symbol before.
fn reduced_word(raw: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &r in raw {
        let s = match out.last() {
            None => r & 3,
            Some(&p) => continuation_symbol(p, r % 3),
        };
        out.push(s);
    }
    out
}

// ── word_roundtrip ───────────────────────────────────────────────────────────────────────────────────────────────────

/// Each freely-reduced word in `words` (up to 76 symbols), appended from empty, is payload §3's packing of it, reads its
/// length through every accessor, decodes back, and gives each symbol by `fgw_symbol`; `prev` is its last symbol and
/// `last_symbol` mirrors it, every other bit of `packed_a` kept.
fn check_roundtrip(append: Append, decode: Decode, words: &[Vec<u32>]) {
    for symbols in words {
        let n = symbols.len() as u32;
        let a = append_all(append, symbols);
        let w = a.word;
        assert_eq!(
            w,
            packed(symbols, n),
            "{symbols:?} packs otherwise than payload §3"
        );
        assert_eq!(
            (
                fgw_length_raw(w),
                fgw_truncated(w),
                fgw_retained_prefix_length(w)
            ),
            (n, false, n),
            "{symbols:?}: length, truncated, retained prefix"
        );
        assert_eq!(
            (fgw_reduced_length(w), fgw_reduced_length_valid(w)),
            (n, true),
            "{symbols:?}: the reduced crossing count"
        );
        assert_eq!(decode(w), *symbols, "{symbols:?} does not decode back");
        let by_k: Vec<u32> = (0..n).map(|k| fgw_symbol(w, k)).collect();
        assert_eq!(by_k, *symbols, "fgw_symbol of {symbols:?}");
        assert_eq!(
            (fgw_symbol(w, n), fgw_symbol(w, n + 7)),
            (FGW_NO_SYMBOL, FGW_NO_SYMBOL),
            "fgw_symbol past {symbols:?}"
        );
        assert_eq!(
            a.packed_a & !(3 << 8),
            PACKED_A & !(3 << 8),
            "packed_a's other bits"
        );
        if let Some(&last) = symbols.last() {
            assert_eq!(
                (a.prev, sd_last_symbol(a.packed_a), sd_last_symbol_valid(n)),
                (last, last, true),
                "{symbols:?}: prev and its last_symbol mirror"
            );
        }
    }
}

/// Words of up to 76 symbols, each from a raw draw ([`reduced_word`]).
fn reduced_words() -> impl Strategy<Value = Vec<Vec<u32>>> {
    proptest::collection::vec(proptest::collection::vec(any::<u32>(), 0..=76), 1..8)
        .prop_map(|raws| raws.iter().map(|r| reduced_word(r)).collect())
}

#[test]
fn word_roundtrip_random_reduced_words_accessors() {
    prop::run(&reduced_words(), |words| {
        check_roundtrip(fgw_append, decode, &words);
        Ok(())
    });
}

/// A decode that pops one base-3 digit too few, so `d₀` is read off a larger residue.
#[cfg(feature = "controls")]
fn decode_short(w: [u32; 4]) -> Vec<u32> {
    let mut d = decode(w);
    if let Some(first) = d.first_mut() {
        let mut v = kernel::payload::fgw_mixed_radix(w);
        for _ in 2..fgw_retained_prefix_length(w) {
            v = fgw_div3(v).0;
        }
        *first = v[0];
    }
    d
}

negative_control!(
    word_roundtrip_random_reduced_words_accessors,
    "a decode that pops one digit too few misreads d₀",
    expected = "does not decode back",
    check_roundtrip(fgw_append, decode_short, &[vec![1, 2, 1, 3, 0]])
);

/// Each 76-symbol word of `words`, with its next symbol `s` (not the inverse of its last): the push truncates it to the
/// sentinel 127, `fgw_truncated`, its retained prefix 76 and every word-derived validity false, its 76 symbols kept and
/// decoding as before, `prev` and `last_symbol` frozen; then every crossing, a cancelling one included, is ignored.
fn check_truncation(append: Append, words: &[(Vec<u32>, u32)]) {
    for (symbols, s) in words {
        assert_eq!(symbols.len(), 76, "a full word");
        let full = append_all(append, symbols);
        let cut = append(full.word, full.prev, full.packed_a, *s);
        let w = cut.word;
        assert_eq!(
            (
                fgw_length_raw(w),
                fgw_truncated(w),
                fgw_retained_prefix_length(w)
            ),
            (FGW_LENGTH_SENTINEL, true, FGW_CAPACITY),
            "a push at 76 symbols is not the truncation: {symbols:?} then {s}"
        );
        assert_eq!(
            (FGW_LENGTH_SENTINEL, FGW_CAPACITY),
            (127, 76),
            "the sentinel and cap"
        );
        assert_eq!(w, packed(symbols, 127), "the truncated word keeps W");
        assert!(
            !fgw_reduced_length_valid(w) && !sd_last_symbol_valid(fgw_length_raw(w)),
            "a truncated word's reduced length and last symbol read valid"
        );
        assert_eq!(decode(w), *symbols, "the retained prefix decodes");
        assert_eq!(
            (cut.prev, cut.packed_a),
            (full.prev, full.packed_a),
            "the truncating push moved prev or last_symbol"
        );
        for later in [INVERSE[full.prev as usize], *s, 0, 3] {
            assert_eq!(
                append(w, cut.prev, cut.packed_a, later),
                cut,
                "a crossing after truncation is not ignored"
            );
        }
    }
}

/// 76-symbol words, each with a next symbol that is not its last's inverse.
fn full_words() -> impl Strategy<Value = Vec<(Vec<u32>, u32)>> {
    proptest::collection::vec(
        (proptest::collection::vec(any::<u32>(), 76), any::<u32>()),
        1..4,
    )
    .prop_map(|draws| {
        draws
            .iter()
            .map(|(raw, r)| {
                let symbols = reduced_word(raw);
                let s = continuation_symbol(symbols[75], r % 3);
                (symbols, s)
            })
            .collect()
    })
}

#[test]
fn word_roundtrip_a_push_at_the_cap_truncates_to_127() {
    prop::run(&full_words(), |words| {
        check_truncation(fgw_append, &words);
        Ok(())
    });
}

/// An append whose cap is one symbol late: it pushes a 77th.
#[cfg(feature = "controls")]
fn append_late_cap(word: [u32; 4], prev: u32, packed_a: u32, s: u32) -> FgwAppended {
    if fgw_length_raw(word) == 76 && s != INVERSE[prev as usize] {
        let v = fgw_mul3_add(kernel::payload::fgw_mixed_radix(word), digit(prev, s));
        let mut w = v;
        w[3] = (v[3] & 0x01ff_ffff) | (77 << 25);
        return FgwAppended {
            word: w,
            prev: s,
            packed_a: kernel::word::set_last_symbol(packed_a, s),
        };
    }
    fgw_append(word, prev, packed_a, s)
}

negative_control!(
    word_roundtrip_a_push_at_the_cap_truncates_to_127,
    "an append that pushes a 77th symbol does not truncate",
    expected = "a push at 76 symbols is not the truncation",
    check_truncation(append_late_cap, &[(reduced_word(&[0; 76]), 2)])
);

/// `fgw_mul3_add` is `3v + e` and `fgw_div3` undoes it, over all four limbs, against u128 arithmetic.
fn check_mul3_div3(mul: fn([u32; 4], u32) -> [u32; 4], cases: &[([u32; 4], u32)]) {
    let wide = |v: [u32; 4]| {
        v.iter()
            .rev()
            .fold(0u128, |w, &l| (w << 32) | u128::from(l))
    };
    for &(v, e) in cases {
        let got = mul(v, e);
        assert_eq!(
            wide(got),
            3 * wide(v) + u128::from(e),
            "3·{v:x?} + {e} is not {got:x?}"
        );
        assert_eq!(fgw_div3(got), (v, e), "div3 does not undo mul3_add");
    }
}

#[test]
fn word_roundtrip_mul3_add_and_div3() {
    let limbs = (any::<[u32; 3]>(), 0u32..1 << 30, 0u32..3);
    prop::run(&proptest::collection::vec(limbs, 1..16), |cases| {
        let cases: Vec<([u32; 4], u32)> = cases
            .iter()
            .map(|&(l, top, e)| ([l[0], l[1], l[2], top], e))
            .collect();
        check_mul3_div3(fgw_mul3_add, &cases);
        Ok(())
    });
}

negative_control!(
    word_roundtrip_mul3_add_and_div3,
    "a mul3_add that drops the carry between limbs must fail",
    expected = "is not",
    check_mul3_div3(
        |v, e| {
            let mut out = fgw_mul3_add([v[0], 0, 0, 0], e);
            for (o, l) in out.iter_mut().zip(v).skip(1) {
                *o = l.wrapping_mul(3);
            }
            out
        },
        &[([u32::MAX, 0, 0, 0], 0)]
    )
);

// ── word_decode_reduced ───────────────────────────────────────────────────────────────────────────────────────────────

/// Each stream of `streams` (any symbols, up to 76), appended from empty, decodes as its free reduction ([`reduce`]),
/// its length that reduction's; `prev` and `last_symbol` are its last symbol.
fn check_decode_reduced(decode: Decode, streams: &[Vec<u32>]) {
    for stream in streams {
        let (want, truncated) = reduce(stream);
        assert!(!truncated, "a stream of {} truncated", stream.len());
        let a = append_all(fgw_append, stream);
        assert_eq!(
            decode(a.word),
            want,
            "decode(append(s)) is not the free reduction of s = {stream:?}"
        );
        assert_eq!(
            fgw_length_raw(a.word),
            want.len() as u32,
            "the reduced length of {stream:?}"
        );
        if let Some(&last) = want.last() {
            assert_eq!(
                (a.prev, sd_last_symbol(a.packed_a)),
                (last, last),
                "prev and last_symbol after {stream:?}"
            );
        }
    }
}

/// Streams of up to 76 symbols, cancelling ones weighted in: each symbol is the inverse of the one before it a third
/// of the time.
fn streams() -> impl Strategy<Value = Vec<Vec<u32>>> {
    proptest::collection::vec(proptest::collection::vec((0u32..4, 0u32..3), 0..=76), 1..8).prop_map(
        |draws| {
            draws
                .iter()
                .map(|d| {
                    let mut out: Vec<u32> = Vec::new();
                    for &(s, c) in d {
                        let s = match out.last() {
                            Some(&p) if c == 0 => INVERSE[p as usize],
                            _ => s,
                        };
                        out.push(s);
                    }
                    out
                })
                .collect()
        },
    )
}

#[test]
fn word_decode_reduced_random_streams_prev_and_last_symbol() {
    prop::run(&streams(), |streams| {
        check_decode_reduced(decode, &streams);
        Ok(())
    });
}

/// A decode replaying through payload §3's table with `cont_symbol[1][a]` corrupted from `b` to `B`.
#[cfg(feature = "controls")]
fn decode_corrupt_table(w: [u32; 4]) -> Vec<u32> {
    replay(
        w,
        |prev, e| {
            if (prev, e) == (0, 1) {
                3
            } else {
                continuation_symbol(prev, e)
            }
        },
        0,
        3,
    )
}

/// Payload §3's decode written out with `cont` as the continuation table, popping `skip` digits too few, and `d₀` the
/// residue `& mask` (3 masks it; `u32::MAX` leaves it unmasked); each continuation replays from the symbol masked.
#[cfg(feature = "controls")]
fn replay(w: [u32; 4], cont: fn(u32, u32) -> u32, skip: u32, mask: u32) -> Vec<u32> {
    let length = fgw_retained_prefix_length(w);
    let mut v = kernel::payload::fgw_mixed_radix(w);
    let mut digits = Vec::new();
    for _ in (1 + skip)..length {
        let (q, e) = fgw_div3(v);
        v = q;
        digits.push(e);
    }
    let mut out = Vec::new();
    if length > 0 {
        out.push(v[0] & mask);
    }
    for (k, &e) in digits.iter().rev().enumerate() {
        out.push(cont(out[k] & 3, e));
    }
    out
}

negative_control!(
    word_decode_reduced_random_streams_prev_and_last_symbol,
    "a decode through a continuation table with one corrupted entry must fail",
    expected = "is not the free reduction",
    check_decode_reduced(decode_corrupt_table, &[vec![0, 2, 3, 2]])
);

/// Fixed streams: the empty one, a cancellation to empty, cancellations at the head and inside, every pair of
/// symbols, a 76-symbol word, and 38 symbols followed by their inverses in reverse, 76 that reduce to nothing.
fn fixed_streams() -> Vec<Vec<u32>> {
    let mut out = vec![
        vec![],
        vec![0, 1],
        vec![2, 3, 3, 2, 0],
        vec![0, 2, 1, 0, 3, 2, 2, 1],
        reduced_word(&(0..76).collect::<Vec<u32>>()),
        (0..38)
            .map(|k| k % 4)
            .chain((0..38).rev().map(|k| INVERSE[k % 4]))
            .collect(),
    ];
    for a in 0..4 {
        for b in 0..4 {
            out.push(vec![a, b]);
        }
    }
    out
}

#[test]
fn word_decode_reduced_fixed_streams() {
    check_decode_reduced(decode, &fixed_streams());
}

negative_control!(
    word_decode_reduced_fixed_streams,
    "a decode that drops a base-3 digit must fail",
    expected = "is not the free reduction",
    check_decode_reduced(|w| replay(w, continuation_symbol, 1, 3), &fixed_streams())
);

// ── fgw_decode and fgw_symbol agree on every word ─────────────────────────────────────────────────────────────

/// [`fgw_decode`] collected, at most one symbol past `w`'s retained prefix, so a decode that never ends fails rather
/// than hangs.
fn decode_any(w: [u32; 4]) -> Vec<u32> {
    fgw_decode(w)
        .take(fgw_retained_prefix_length(w) as usize + 1)
        .collect()
}

/// Each word of `words`, any `[u32; 4]` (its `d₀` above 3 included, which `fgw_append` never writes), decodes to
/// `fgw_symbol` at each `k` of its retained prefix: the symbol values are total and masked.
fn check_decode_agrees(decode: Decode, words: &[[u32; 4]]) {
    for &w in words {
        let by_k: Vec<u32> = (0..fgw_retained_prefix_length(w))
            .map(|k| fgw_symbol(w, k))
            .collect();
        assert_eq!(
            decode(w),
            by_k,
            "fgw_decode and fgw_symbol differ on {w:x?}"
        );
    }
}

/// `W` with `length` in `.w` bits 25–31.
fn with_length(w: [u32; 4], length: u32) -> [u32; 4] {
    [w[0], w[1], w[2], (w[3] & ((1 << 25) - 1)) | (length << 25)]
}

/// Words whose `d₀` is out of range: `W = 5` at length 1, `W = 12` (`d₀ = 4`, [`FGW_NO_SYMBOL`]) at length 2, and
/// `W = 5·3⁶⁹` (`d₀ = 5`) at length 70.
fn out_of_range_words() -> Vec<[u32; 4]> {
    let w = (0..69).fold(5u128, |w, _| 3 * w);
    vec![
        with_length([5, 0, 0, 0], 1),
        with_length([12, 0, 0, 0], 2),
        with_length(
            [
                w as u32,
                (w >> 32) as u32,
                (w >> 64) as u32,
                (w >> 96) as u32,
            ],
            70,
        ),
    ]
}

/// Any `[u32; 4]`, every bit of `W` arbitrary, at any `length_raw`, 0…127: payload §3's 0…76 and 127, truncated, and
/// the 77…126 it leaves unused, which the decode reads as `fgw_symbol` does.
fn any_words() -> impl Strategy<Value = Vec<[u32; 4]>> {
    proptest::collection::vec((any::<[u32; 4]>(), 0u32..=127), 1..16)
        .prop_map(|draws| draws.iter().map(|&(w, n)| with_length(w, n)).collect())
}

#[test]
fn word_decode_agrees_with_fgw_symbol_on_any_word() {
    prop::run(&any_words(), |words| {
        check_decode_agrees(decode_any, &[out_of_range_words(), words].concat());
        Ok(())
    });
}

negative_control!(
    word_decode_agrees_with_fgw_symbol_on_any_word,
    "a decode that leaves d₀ unmasked must fail",
    expected = "fgw_decode and fgw_symbol differ",
    check_decode_agrees(
        |w| replay(w, continuation_symbol, 0, u32::MAX),
        &out_of_range_words()
    )
);

/// A decode that pushes all `length − 1` popped digits onto a 128-bit integer, which wraps past 80 of them, as
/// [`fgw_decode`] would without its cap at 77 popped digits.
#[cfg(feature = "controls")]
fn decode_wrapping(w: [u32; 4]) -> Vec<u32> {
    let length = fgw_retained_prefix_length(w);
    let m = kernel::payload::fgw_mixed_radix(w);
    let mut v = m
        .iter()
        .rev()
        .fold(0u128, |v, &l| (v << 32) | u128::from(l));
    let mut digits = 0u128;
    for _ in 1..length {
        digits = digits.wrapping_mul(3).wrapping_add(v % 3);
        v /= 3;
    }
    let mut out: Vec<u32> = Vec::new();
    if length > 0 {
        out.push(v as u32 & 3);
    }
    for _ in 1..length {
        out.push(continuation_symbol(out[out.len() - 1], (digits % 3) as u32));
        digits /= 3;
    }
    out
}

/// Fixed limbs, `W` all ones (2¹²¹ − 1, its top digit at position 76) and a mixed pattern, at every `length_raw` past
/// the cap, 77…127, where more digits are read than `W` can make nonzero.
fn long_words() -> Vec<[u32; 4]> {
    let limbs = [
        [u32::MAX; 4],
        [0x19a9_5bab, 0x2ee0_ae18, 0x90e0_5326, 0xd579_6857],
    ];
    limbs
        .iter()
        .flat_map(|&w| (77..=127).map(move |n| with_length(w, n)))
        .collect()
}

#[test]
fn word_decode_agrees_with_fgw_symbol_past_the_cap() {
    check_decode_agrees(decode_any, &long_words());
}

negative_control!(
    word_decode_agrees_with_fgw_symbol_past_the_cap,
    "a decode whose popped digits overflow at a length_raw of 77…126 must fail",
    expected = "fgw_decode and fgw_symbol differ",
    check_decode_agrees(decode_wrapping, &long_words())
);

// ── The truncated fixture word ───────────────────────────────────────────────────────────────────────────────────

/// `fixtures/words/truncated.txt`: the stream, the packed word and the retained prefix.
struct Fixture {
    stream: Vec<u32>,
    word: [u32; 4],
    prefix: Vec<u32>,
}

fn fixture() -> Fixture {
    let text = include_str!("../../../fixtures/words/truncated.txt");
    let field = |key: &str| -> Vec<&str> {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('='))
            .unwrap_or_else(|| panic!("the fixture has no `{key}`"))
            .split_whitespace()
            .collect()
    };
    let symbols = |key: &str| -> Vec<u32> {
        field(key)
            .iter()
            .map(|s| {
                ["a", "A", "b", "B"]
                    .iter()
                    .position(|c| c == s)
                    .expect("a symbol") as u32
            })
            .collect()
    };
    let word: Vec<u32> = field("word")
        .iter()
        .map(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).expect("hex"))
        .collect();
    Fixture {
        stream: symbols("stream"),
        word: word.try_into().expect("four u32s"),
        prefix: symbols("prefix"),
    }
}

/// The fixture's stream appends to its word; the word reads truncated, every word-derived validity false, its
/// retained prefix 76, the prefix decoding and read by `fgw_symbol` as the fixture's.
fn check_truncated_fixture(append: Append, f: &Fixture) {
    let a = append_all(append, &f.stream);
    assert_eq!(
        a.word, f.word,
        "the fixture's stream does not append to its word"
    );
    let w = f.word;
    assert!(fgw_truncated(w), "the fixture word is not truncated");
    assert!(
        !fgw_reduced_length_valid(w),
        "fgw_reduced_length_valid is true"
    );
    assert!(
        !sd_last_symbol_valid(fgw_length_raw(w)),
        "sd_last_symbol_valid is true"
    );
    assert_eq!(
        fgw_retained_prefix_length(w),
        76,
        "the retained prefix length"
    );
    assert_eq!(decode(w), f.prefix, "the retained prefix");
    let by_k: Vec<u32> = (0..80).map(|k| fgw_symbol(w, k)).collect();
    let mut want = f.prefix.clone();
    want.extend([FGW_NO_SYMBOL; 4]);
    assert_eq!(by_k, want, "fgw_symbol of the retained prefix");
}

#[test]
fn truncated_word_validity_rust_fixture() {
    check_truncated_fixture(fgw_append, &fixture());
}

negative_control!(
    truncated_word_validity_rust_fixture,
    "an append whose cap is one symbol late does not truncate the fixture's stream",
    expected = "does not append to its word",
    check_truncated_fixture(append_late_cap, &fixture())
);

/// A word of `length_raw` `length`, its symbols `a b a b …` where it has any.
fn word_of_length(length: u32) -> [u32; 4] {
    if length == 127 {
        return fixture().word;
    }
    append_all(
        fgw_append,
        &(0..length).map(|k| 2 * (k % 2)).collect::<Vec<u32>>(),
    )
    .word
}

/// The accessors at `length_raw` 0, 1, 76 and 127: `(length_raw, truncated, reduced valid, reduced, retained prefix,
/// last symbol valid)`.
const AT_LENGTHS: [(u32, [u32; 6]); 4] = [
    (0, [0, 0, 1, 0, 0, 0]),
    (1, [1, 0, 1, 1, 1, 1]),
    (76, [76, 0, 1, 76, 76, 1]),
    (127, [127, 1, 0, 127, 76, 0]),
];

/// A read of the six accessors [`AT_LENGTHS`] lists, a bool as 0 or 1.
type Accessors = fn([u32; 4]) -> [u32; 6];

fn accessors(w: [u32; 4]) -> [u32; 6] {
    let n = fgw_length_raw(w);
    [
        n,
        fgw_truncated(w).into(),
        fgw_reduced_length_valid(w).into(),
        fgw_reduced_length(w),
        fgw_retained_prefix_length(w),
        sd_last_symbol_valid(n).into(),
    ]
}

fn check_at_lengths(read: Accessors) {
    for (length, want) in AT_LENGTHS {
        assert_eq!(
            read(word_of_length(length)),
            want,
            "the accessors at length {length}"
        );
    }
}

#[test]
fn word_accessors_rust_at_lengths_0_1_76_127() {
    check_at_lengths(accessors);
}

negative_control!(
    word_accessors_rust_at_lengths_0_1_76_127,
    "a retained prefix that exposes 127 must fail",
    expected = "the accessors at length 127",
    check_at_lengths(|w| {
        let mut r = accessors(w);
        r[4] = fgw_length_raw(w);
        r
    })
);

// ── The word buffer's element (Rust) ─────────────────────────────────────────────────────────────────────

/// The element is `size` bytes aligned to `align`, and no `SimState` variant's fields, by their derived `Debug`
/// (`debugs`), name the word.
fn check_split(size: usize, align: usize, debugs: &[String]) {
    assert_eq!(
        (size, align),
        (16, 16),
        "the word buffer's element is one vec4<u32>, 16 B"
    );
    for d in debugs {
        assert!(
            !d.contains("word"),
            "a SimState variant holds the word, which lives in its own buffer: {d}"
        );
    }
}

#[test]
fn word_buffer_split_rust_element_and_simstate() {
    check_split(
        size_of::<FreeGroupWord>(),
        align_of::<FreeGroupWord>(),
        &[
            format!("{:?}", SimStateFTLE::default()),
            format!("{:?}", SimStateBase::default()),
        ],
    );
}

negative_control!(
    word_buffer_split_rust_element_and_simstate,
    "a SimState that holds the word must fail",
    expected = "a SimState variant holds the word",
    check_split(
        16,
        16,
        &["SimStateFTLE { free_group_word: [0, 0, 0, 0] }".to_owned()]
    )
);

// ── The two targets agree (GPU) ───────────────────────────────────────────────────────────────────────────────────────

const LAYER_WGSL: &str = include_str!("../../render/frag/generated/payload_unpack.wgsl");
const ENTRY_WGSL: &str = include_str!("../../ledger/tests/word_entry.wgsl");

/// The selector `word_entry.wgsl` reads: the word's index and what to read of it.
fn sel(case: usize, what: u32) -> u32 {
    ((case as u32) << 8) | what
}

/// What the entry reads for `what` through the Rust target: [`accessors`]' six, then `fgw_symbol(w, what − 6)`.
fn rust_read(w: [u32; 4], what: u32) -> u32 {
    match what {
        0..=5 => accessors(w)[what as usize],
        k => fgw_symbol(w, k - 6),
    }
}

/// Each word of `words`, read on the GPU through `layer` (the generated unpack layer) for each of its six accessors and
/// `fgw_symbol` at each `k` up to past its retained prefix, equals the Rust target's read.
fn check_agree(gpu: &GpuHarness, layer: &str, words: &[[u32; 4]], seed: u64) {
    let module = format!("{layer}\n{ENTRY_WGSL}");
    let mut sels = Vec::new();
    for (c, w) in words.iter().enumerate() {
        let past = fgw_retained_prefix_length(*w) + 2;
        sels.extend((0..6 + past).map(|what| sel(c, what)));
    }
    let flat: Vec<u32> = words.iter().flatten().copied().collect();
    let got = gpu.run_wgsl(&module, "t_word_read", &[&sels, &flat]);
    for (&s, &g) in sels.iter().zip(&got) {
        let (w, what) = (words[(s >> 8) as usize], s & 0xff);
        assert_eq!(
            g,
            rust_read(w, what),
            "WGSL and Rust differ reading {what} of {w:x?} (seed {seed})"
        );
    }
}

/// Random words, freely reduced and of every length up to 76, then the fixture's truncated word and the empty word.
fn agree_words(seed: u64) -> Vec<[u32; 4]> {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as u32
    };
    let mut out: Vec<[u32; 4]> = (0..48)
        .map(|_| {
            let n = next() % 77;
            let raw: Vec<u32> = (0..n).map(|_| next()).collect();
            append_all(fgw_append, &reduced_word(&raw)).word
        })
        .collect();
    out.extend([fixture().word, [0; 4]]);
    out
}

#[test]
fn word_accessors_rust_and_wgsl_agree() {
    let gpu = GpuHarness::new().expect("a GPU device");
    let seed = prop::seed();
    check_agree(&gpu, LAYER_WGSL, &agree_words(seed), seed);
}

negative_control!(
    word_accessors_rust_and_wgsl_agree,
    "a WGSL fgw_symbol composing from the wrong identity must fail",
    expected = "WGSL and Rust differ",
    {
        let from = "var perm = 0xe4u;";
        assert_eq!(
            LAYER_WGSL.matches(from).count(),
            1,
            "the layer has one `{from}`"
        );
        check_agree(
            &GpuHarness::new().expect("a GPU device"),
            &LAYER_WGSL.replacen(from, "var perm = 0xe1u;", 1),
            &agree_words(1),
            1,
        )
    }
);

/// The word buffer's append, decode and Rust word accessors, written from payload §3, §5, §6 (dd_simstate_payload),
/// not from the implementation. Every expectation comes from a reference model written here from the corpus alone: -
/// the frozen table transcribed from payload §3 (`inverse = [1,0,3,2]`, `cont_symbol[e][prev]`), symbol codes `a = 0,
/// A = 1, b = 2, B = 3`; - `W` built by payload §3's Horner recurrence `W₁ = d₀, W_{k+1} = 3·W_k + e_k` in a u128,
/// laid out as payload §3's `.w` bit map says (low 96 bits in x, y, z; the next 25 in `.w[0:24]`; length in
/// `.w[25:31]`); - payload §3's append (empty, pop, cap, push, and ignore once truncated) over a symbol vector.
mod word_buffer_decode {
    use kernel::payload::*;
    use kernel::word::{fgw_append, fgw_decode, FgwAppended};
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    // ── The reference model, from payload §3 ──────────────────────────────────────────────────────────────────────────

    /// Payload §3's frozen `inverse`.
    const INV: [u32; 4] = [1, 0, 3, 2];
    /// Payload §3's frozen `cont_symbol[e][prev]`.
    const CONT: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
    /// Payload §3's capacity and sentinel.
    const CAP: usize = 76;
    const SENTINEL: u32 = 127;

    /// The digit `e` with `CONT[e][prev] == next`.
    fn ref_digit(prev: u32, next: u32) -> u32 {
        (0..3u32)
            .find(|&e| CONT[e as usize][prev as usize] == next)
            .expect("next is a legal continuation of prev")
    }

    /// `W` of a freely-reduced word by the Horner recurrence.
    fn ref_w(word: &[u32]) -> u128 {
        let mut w: u128 = 0;
        for (k, &s) in word.iter().enumerate() {
            w = if k == 0 {
                s as u128
            } else {
                3 * w + ref_digit(word[k - 1], s) as u128
            };
        }
        w
    }

    /// The packed `vec4<u32>` of `W` and a length field, per payload §3's bit map.
    fn ref_layout(w: u128, length: u32) -> [u32; 4] {
        assert!(w < 1u128 << 121, "W exceeds the 121-bit budget");
        [
            w as u32,
            (w >> 32) as u32,
            (w >> 64) as u32,
            ((w >> 96) as u32 & 0x01ff_ffff) | (length << 25),
        ]
    }

    fn ref_pack(word: &[u32]) -> [u32; 4] {
        ref_layout(ref_w(word), word.len() as u32)
    }

    /// Free reduction of a stream of crossings, no cap.
    fn ref_reduce(stream: &[u32]) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for &s in stream {
            if out.last() == Some(&INV[s as usize]) {
                out.pop();
            } else {
                out.push(s);
            }
        }
        out
    }

    /// Payload §3's append over a stream, with the cap: the retained symbols and whether truncated.
    fn ref_append(stream: &[u32]) -> (Vec<u32>, bool) {
        let mut out: Vec<u32> = Vec::new();
        let mut truncated = false;
        for &s in stream {
            if truncated {
                continue;
            }
            if out.last() == Some(&INV[s as usize]) {
                out.pop();
            } else if out.len() == CAP {
                truncated = true;
            } else {
                out.push(s);
            }
        }
        (out, truncated)
    }

    /// The packed word the reference append leaves.
    fn ref_word(stream: &[u32]) -> [u32; 4] {
        let (word, truncated) = ref_append(stream);
        let packed = ref_pack(&word);
        if truncated {
            [
                packed[0],
                packed[1],
                packed[2],
                (packed[3] & 0x01ff_ffff) | (SENTINEL << 25),
            ]
        } else {
            packed
        }
    }

    // ── The implementation under test, as function pointers ───────────────────────────────────────────────────────────

    type Append = fn([u32; 4], u32, u32, u32) -> FgwAppended;
    type Decode = fn([u32; 4]) -> Vec<u32>;

    fn decode(w: [u32; 4]) -> Vec<u32> {
        fgw_decode(w).collect()
    }

    /// Runs `append` over `stream` from the empty word with `packed_a`, checking after every crossing that the cache in
    /// `packed_a` bits 8–9 holds the last retained symbol and every other bit of `packed_a` is untouched.
    fn run(append: Append, stream: &[u32], packed_a: u32) -> FgwAppended {
        let mut st = FgwAppended {
            word: [0; 4],
            prev: 0,
            packed_a,
        };
        for (i, &s) in stream.iter().enumerate() {
            st = append(st.word, st.prev, st.packed_a, s);
            let (want, truncated) = ref_append(&stream[..=i]);
            assert_eq!(
                st.packed_a & !(0b11 << 8),
                packed_a & !(0b11 << 8),
                "the append changed packed_a outside last_symbol (payload §3, §6)"
            );
            if let Some(&last) = want.last() {
                if !truncated {
                    assert_eq!(
                        st.prev, last,
                        "prev is not the last symbol after crossing {i}"
                    );
                    assert_eq!(
                        (st.packed_a >> 8) & 3,
                        last,
                        "last_symbol does not mirror prev after crossing {i} (payload §3)"
                    );
                }
            }
        }
        st
    }

    // ── Strategies ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A freely-reduced word: a length weighted to the edges 0, 1, 75, 76, a first symbol, then digits.
    fn reduced_word() -> impl Strategy<Value = Vec<u32>> {
        let len = prop_oneof![Just(0usize), Just(1), Just(75), Just(76), 0usize..=76];
        (len, 0u32..4, proptest::collection::vec(0u32..3, 75)).prop_map(|(len, d0, es)| {
            let mut w = Vec::with_capacity(len);
            for k in 0..len {
                let s = if k == 0 {
                    d0
                } else {
                    CONT[es[k - 1] as usize][w[k - 1] as usize]
                };
                w.push(s);
            }
            w
        })
    }

    /// A raw crossing stream of up to 76 symbols, cancellation-heavy: each crossing is, by a coin, the inverse of the one
    /// before it or any symbol.
    fn stream(max: usize) -> impl Strategy<Value = Vec<u32>> {
        proptest::collection::vec((any::<bool>(), 0u32..4), 0..=max).prop_map(|draws| {
            let mut out: Vec<u32> = Vec::with_capacity(draws.len());
            for (cancel, s) in draws {
                let s = match out.last() {
                    Some(&p) if cancel => INV[p as usize],
                    _ => s,
                };
                out.push(s);
            }
            out
        })
    }

    // ── The round trip ────────────────────────────────────────────────────────────────────────────────────────────────

    fn check_roundtrip(
        append: Append,
        dec: Decode,
        word: &[u32],
        packed_a: u32,
    ) -> Result<(), TestCaseError> {
        let st = run(append, word, packed_a);
        let want = ref_pack(word);
        prop_assert_eq!(
            st.word,
            want,
            "the packed word is not payload §3's Horner W for {:?}",
            word
        );
        prop_assert_eq!(
            dec(st.word),
            word.to_vec(),
            "decode(append(word)) is not the word"
        );
        prop_assert_eq!(
            dec(want),
            word.to_vec(),
            "decode of the reference-packed word is not the word"
        );
        prop_assert_eq!(fgw_length_raw(st.word), word.len() as u32);
        prop_assert!(
            !fgw_truncated(st.word),
            "a word of {} symbols reads truncated",
            word.len()
        );
        prop_assert_eq!(fgw_retained_prefix_length(st.word), word.len() as u32);
        for (k, &s) in word.iter().enumerate() {
            prop_assert_eq!(fgw_symbol(st.word, k as u32), s, "fgw_symbol at {}", k);
        }
        Ok(())
    }

    #[test]
    fn word_roundtrip_random_reduced_words_edge_lengths() {
        prop::run(&(reduced_word(), any::<u32>()), |(w, pa)| {
            check_roundtrip(fgw_append, decode, &w, pa)
        });
    }

    /// `decode` that drops the last base-3 digit: the word less its last symbol.
    #[cfg(feature = "controls")]
    fn decode_dropping_a_digit(w: [u32; 4]) -> Vec<u32> {
        let mut out = decode(w);
        if out.len() > 1 {
            let last = out.len() - 1;
            out[last] = out[last - 1];
        }
        out
    }

    negative_control!(
        word_roundtrip_random_reduced_words_edge_lengths,
        "a decode that replays the last digit as 0 (drops it) must fail the round trip",
        expected = "decode(append(word)) is not the word",
        prop::run(&(reduced_word(), any::<u32>()), |(w, pa)| {
            check_roundtrip(fgw_append, decode_dropping_a_digit, &w, pa)
        })
    );

    /// 76 symbols need all 121 bits (the largest 76-symbol `W` sets bit 120, `.w` bit 24) and 77 cannot fit; that
    /// largest word round-trips, and `.w` bit 24 set does not read as truncated (no flag bit).
    fn check_capacity(append: Append, dec: Decode) {
        let largest = 4u128 * 3u128.pow(75) - 1;
        assert!(largest < 1u128 << 121, "76 symbols do not fit 121 bits");
        assert!(largest >= 1u128 << 120, "76 symbols do not reach bit 120");
        // The largest 77-symbol W, 4·3^76 − 1, reaches 2^121.
        assert!(
            4u128 * 3u128.pow(76) > 1u128 << 121,
            "77 symbols fit 121 bits"
        );
        assert_eq!(
            1 + (119.0 / 3f64.log2()).floor() as usize,
            CAP,
            "payload §3's capacity formula"
        );
        // d₀ = B, then digit 2 throughout: B a b A B a … (CONT[2]).
        let mut word = vec![3u32];
        while word.len() < CAP {
            word.push(CONT[2][*word.last().unwrap() as usize]);
        }
        assert_eq!(ref_w(&word), largest);
        let st = run(append, &word, 0);
        assert_eq!(
            st.word,
            ref_pack(&word),
            "the largest 76-symbol word packs wrong"
        );
        assert_eq!(st.word[3] >> 24 & 1, 1, ".w bit 24 is payload and set here");
        assert!(
            !fgw_truncated(st.word),
            "a full 76-symbol word with .w bit 24 set reads truncated"
        );
        assert!(fgw_reduced_length_valid(st.word));
        assert_eq!(
            dec(st.word),
            word,
            "the largest 76-symbol word does not decode"
        );
    }

    #[test]
    fn word_roundtrip_capacity_needs_all_121_bits() {
        check_capacity(fgw_append, decode);
    }

    /// An append that keeps only 120 bits of W: a 121-bit budget cut by one.
    #[cfg(feature = "controls")]
    fn append_120_bits(word: [u32; 4], prev: u32, pa: u32, s: u32) -> FgwAppended {
        let mut st = fgw_append(word, prev, pa, s);
        st.word[3] &= !(1 << 24);
        st
    }

    negative_control!(
        word_roundtrip_capacity_needs_all_121_bits,
        "an append that loses .w bit 24 must fail",
        expected = "the largest 76-symbol word packs wrong",
        check_capacity(append_120_bits, decode)
    );

    /// Truncation is the sentinel alone: for every raw length 0…127, under any payload, `fgw_truncated` is true only at
    /// 127, `fgw_length_raw` returns the raw field, and the retained prefix is the raw length, 127 clamped to 76.
    fn check_sentinel(
        truncated: fn([u32; 4]) -> bool,
        payload: [u32; 4],
    ) -> Result<(), TestCaseError> {
        for raw in 0..=127u32 {
            let w = [
                payload[0],
                payload[1],
                payload[2],
                (payload[3] & 0x01ff_ffff) | (raw << 25),
            ];
            prop_assert_eq!(fgw_length_raw(w), raw);
            prop_assert_eq!(
                truncated(w),
                raw == 127,
                "fgw_truncated is wrong at length_raw {}",
                raw
            );
            prop_assert_eq!(fgw_reduced_length_valid(w), raw != 127);
            prop_assert_eq!(
                fgw_retained_prefix_length(w),
                if raw == 127 { 76 } else { raw }
            );
        }
        Ok(())
    }

    #[test]
    fn word_roundtrip_truncation_is_the_sentinel_alone() {
        prop::run(&any::<[u32; 4]>(), |p| check_sentinel(fgw_truncated, p));
    }

    negative_control!(
        word_roundtrip_truncation_is_the_sentinel_alone,
        "a truncation read as length > 76 must fail",
        expected = "fgw_truncated is wrong at length_raw",
        prop::run(&any::<[u32; 4]>(), |p| check_sentinel(
            |w| fgw_length_raw(w) > 76,
            p
        ))
    );

    /// The cap, not `W`'s size, truncates: 76 `a`s pack `W = 0`, and a 77th `a` sets the sentinel, keeping `W`; every
    /// later crossing, the cancelling `A` among them, is ignored and leaves the word, `prev` and `packed_a` as they were.
    /// A pop at 76 symbols is a pop, not a truncation.
    fn check_cap(append: Append) {
        let a76 = vec![0u32; CAP];
        let st = run(append, &a76, 0xdead_0000);
        assert_eq!(
            st.word,
            [0, 0, 0, 76 << 25],
            "76 a's are not W = 0 at length 76"
        );
        let t = append(st.word, st.prev, st.packed_a, 0);
        assert_eq!(
            t.word,
            [0, 0, 0, SENTINEL << 25],
            "a push at the cap does not set the sentinel with W kept"
        );
        for s in [1u32, 0, 2, 3] {
            let u = append(t.word, t.prev, t.packed_a, s);
            assert_eq!(
                u, t,
                "a crossing after truncation ({s}) changed the word, prev or packed_a"
            );
        }
        // A full word, then the inverse of its last symbol: a pop to 75, not truncation.
        let mut word: Vec<u32> = vec![2];
        while word.len() < CAP {
            word.push(CONT[1][*word.last().unwrap() as usize]);
        }
        let st = run(append, &word, 0);
        let last = *word.last().unwrap();
        let p = append(st.word, st.prev, st.packed_a, INV[last as usize]);
        assert_eq!(
            p.word,
            ref_pack(&word[..CAP - 1]),
            "the inverse at 76 symbols is not a pop"
        );
        assert_eq!(p.prev, word[CAP - 2]);
    }

    #[test]
    fn word_roundtrip_cap_not_magnitude() {
        check_cap(fgw_append);
    }

    /// An append that truncates on the inverse at the cap (cap tested before free reduction).
    #[cfg(feature = "controls")]
    fn append_cap_first(word: [u32; 4], prev: u32, pa: u32, s: u32) -> FgwAppended {
        if fgw_length_raw(word) == 76 {
            return FgwAppended {
                word: [
                    word[0],
                    word[1],
                    word[2],
                    (word[3] & 0x01ff_ffff) | (127 << 25),
                ],
                prev,
                packed_a: pa,
            };
        }
        fgw_append(word, prev, pa, s)
    }

    negative_control!(
        word_roundtrip_cap_not_magnitude,
        "an append that checks the cap before the free reduction must fail",
        expected = "the inverse at 76 symbols is not a pop",
        check_cap(append_cap_first)
    );

    // ── Decode is the free reduction ──────────────────────────────────────────────────────────────────────────────────

    fn check_decode_reduced(
        append: Append,
        dec: Decode,
        s: &[u32],
        pa: u32,
    ) -> Result<(), TestCaseError> {
        let st = run(append, s, pa);
        let want = ref_reduce(s);
        prop_assert_eq!(
            dec(st.word),
            want.clone(),
            "decode(append(s)) is not the free reduction of {:?}",
            s
        );
        prop_assert_eq!(
            st.word,
            ref_pack(&want),
            "append(s) is not the Horner W of the reduced s"
        );
        prop_assert_eq!(fgw_length_raw(st.word), want.len() as u32);
        Ok(())
    }

    #[test]
    fn word_decode_reduced_random_streams_horner_packed() {
        prop::run(&(stream(76), any::<u32>()), |(s, pa)| {
            check_decode_reduced(fgw_append, decode, &s, pa)
        });
    }

    /// An append whose continuation index for `prev = a` swaps digits 1 and 2 (a corrupted table cell).
    #[cfg(feature = "controls")]
    fn append_corrupt_table(word: [u32; 4], prev: u32, pa: u32, s: u32) -> FgwAppended {
        let st = fgw_append(word, prev, pa, s);
        let len = fgw_length_raw(word);
        if (1..76).contains(&len) && prev == 0 && (s == 2 || s == 3) {
            let other = if s == 2 { 3 } else { 2 };
            let alt = fgw_append(word, prev, pa, other);
            return FgwAppended {
                word: alt.word,
                prev: st.prev,
                packed_a: st.packed_a,
            };
        }
        st
    }

    negative_control!(
        word_decode_reduced_random_streams_horner_packed,
        "an append with a corrupted continuation-table cell must fail",
        expected = "decode(append(s)) is not the free reduction",
        prop::run(&(stream(76), any::<u32>()), |(s, pa)| {
            check_decode_reduced(append_corrupt_table, decode, &s, pa)
        })
    );

    /// Longer streams, past the cap: the append matches the reference append, truncation and all, and decode gives the
    /// retained prefix.
    fn check_long(append: Append, s: &[u32]) -> Result<(), TestCaseError> {
        let st = run(append, s, 0);
        prop_assert_eq!(
            st.word,
            ref_word(s),
            "the append over a long stream is not payload §3's"
        );
        let (kept, _) = ref_append(s);
        prop_assert_eq!(decode(st.word), kept);
        Ok(())
    }

    #[test]
    fn word_decode_reduced_long_streams_with_cap() {
        // Biased away from cancellation so the cap is reached: any symbol, the inverse never forced.
        let s = proptest::collection::vec(0u32..4, 0..=300);
        prop::run(&s, |s| check_long(fgw_append, &s));
    }

    /// An append that drops a push at the cap without setting the sentinel (the cap ignored as truncation).
    #[cfg(feature = "controls")]
    fn append_no_cap(word: [u32; 4], prev: u32, pa: u32, s: u32) -> FgwAppended {
        if fgw_length_raw(word) == 76 && s != INV[prev as usize & 3] {
            return FgwAppended {
                word,
                prev,
                packed_a: pa,
            };
        }
        fgw_append(word, prev, pa, s)
    }

    negative_control!(
        word_decode_reduced_long_streams_with_cap,
        "an append that ignores the cap must fail",
        expected = "the append over a long stream is not payload",
        prop::run(
            &proptest::collection::vec(0u32..4, 0..=300),
            |s| check_long(append_no_cap, &s)
        )
    );

    // ── A truncated word ──────────────────────────────────────────────────────────────────────────────────────────────

    fn check_truncated(last_valid: fn(u32) -> bool, w: [u32; 4]) {
        assert!(fgw_truncated(w), "the word is not truncated");
        assert!(
            !fgw_reduced_length_valid(w),
            "fgw_reduced_length_valid is true for a truncated word"
        );
        assert!(
            !last_valid(fgw_length_raw(w)),
            "sd_last_symbol_valid is true for a truncated word"
        );
        assert_eq!(
            fgw_retained_prefix_length(w),
            76,
            "the retained prefix length is not 76"
        );
        assert_eq!(
            decode(w).len(),
            76,
            "decode of a truncated word is not its 76 retained symbols"
        );
    }

    /// A truncated word built from a stream of our own: `ab` repeated to the cap, one more push, then crossings.
    fn truncated_stream() -> Vec<u32> {
        let mut s: Vec<u32> = (0..CAP).map(|k| if k % 2 == 0 { 0 } else { 2 }).collect();
        s.extend([0, 1, 3, 2, 1]);
        s
    }

    #[test]
    fn truncated_word_validity_rust() {
        let s = truncated_stream();
        let st = run(fgw_append, &s, 0);
        assert_eq!(st.word, ref_word(&s));
        check_truncated(sd_last_symbol_valid, st.word);
        // sd_last_symbol_valid's whole truth table: valid iff 1 ≤ len and len ≠ 127.
        for len in 0..=127u32 {
            assert_eq!(
                sd_last_symbol_valid(len),
                len >= 1 && len != 127,
                "sd_last_symbol_valid at {len}"
            );
        }
    }

    negative_control!(
        truncated_word_validity_rust,
        "an sd_last_symbol_valid that only tests len >= 1 must fail on a truncated word",
        expected = "sd_last_symbol_valid is true for a truncated word",
        check_truncated(|len| len >= 1, run(fgw_append, &truncated_stream(), 0).word)
    );

    /// `fixtures/words/truncated.txt`, parsed: (stream, word, prefix).
    fn fixture(text: &str) -> (Vec<u32>, [u32; 4], Vec<u32>) {
        let field = |key: &str| -> Vec<String> {
            text.lines()
                .filter(|l| !l.starts_with('#'))
                .find_map(|l| {
                    let (k, v) = l.split_once('=')?;
                    (k.trim() == key).then(|| v.split_whitespace().map(str::to_owned).collect())
                })
                .unwrap_or_else(|| panic!("the fixture has no `{key}`"))
        };
        let sym = |s: &String| {
            ["a", "A", "b", "B"]
                .iter()
                .position(|c| c == s)
                .expect("a symbol") as u32
        };
        let word: Vec<u32> = field("word")
            .iter()
            .map(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).expect("hex"))
            .collect();
        (
            field("stream").iter().map(sym).collect(),
            word.try_into().expect("four u32s"),
            field("prefix").iter().map(sym).collect(),
        )
    }

    fn fixture_text() -> String {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/words/truncated.txt"
        );
        std::fs::read_to_string(path).expect("fixtures/words/truncated.txt")
    }

    /// The fixture recomputed by the reference: its stream truncates, its word is the reference's word, its prefix the
    /// reference's retained symbols; the read accessors read it as truncated.
    fn check_fixture(text: &str) {
        let (stream, word, prefix) = fixture(text);
        let (kept, truncated) = ref_append(&stream);
        assert!(truncated, "the fixture stream does not truncate");
        assert_eq!(
            word,
            ref_word(&stream),
            "the fixture word is not payload §3's append of its stream"
        );
        assert_eq!(
            prefix, kept,
            "the fixture prefix is not the retained symbols"
        );
        check_truncated(sd_last_symbol_valid, word);
        assert_eq!(decode(word), prefix);
    }

    #[test]
    fn truncated_word_validity_fixture_recomputed() {
        check_fixture(&fixture_text());
    }

    negative_control!(
        truncated_word_validity_fixture_recomputed,
        "a fixture word with one payload bit flipped must fail",
        expected = "the fixture word is not payload",
        check_fixture(&fixture_text().replace("word = 0xf9839ad5", "word = 0xf9839ad4"))
    );

    // ── The accessors (Rust target) ───────────────────────────────────────────────────────────────────────────────────

    /// The accessors on words of length 0, 1, 76 and 127, against payload §6's definitions; and on random appended words
    /// the reduced crossing count (the reference reduction's length) equals `fgw_reduced_length` when valid.
    fn check_lengths(prefix: fn([u32; 4]) -> u32) {
        let w76: Vec<u32> = (0..CAP).map(|k| if k % 2 == 0 { 2 } else { 0 }).collect();
        let cases: [([u32; 4], u32, bool, u32); 4] = [
            (ref_pack(&[]), 0, true, 0),
            (ref_pack(&[3]), 1, true, 1),
            (ref_pack(&w76), 76, true, 76),
            (ref_word(&truncated_stream()), 127, false, 76),
        ];
        for (w, raw, valid, retained) in cases {
            assert_eq!(fgw_length_raw(w), raw, "fgw_length_raw at {raw}");
            assert_eq!(fgw_truncated(w), raw == 127, "fgw_truncated at {raw}");
            assert_eq!(
                fgw_reduced_length_valid(w),
                valid,
                "fgw_reduced_length_valid at {raw}"
            );
            if valid {
                assert_eq!(fgw_reduced_length(w), raw, "fgw_reduced_length at {raw}");
            }
            assert_eq!(prefix(w), retained, "fgw_retained_prefix_length at {raw}");
            assert_eq!(
                sd_last_symbol_valid(raw),
                raw >= 1 && raw != 127,
                "sd_last_symbol_valid at {raw}"
            );
        }
    }

    #[test]
    fn word_accessor_names_rust_lengths_0_1_76_127() {
        check_lengths(fgw_retained_prefix_length);
        prop::run(&stream(76), |s| {
            let st = run(fgw_append, &s, 0);
            prop_assert!(fgw_reduced_length_valid(st.word));
            prop_assert_eq!(fgw_reduced_length(st.word), ref_reduce(&s).len() as u32);
            Ok(())
        });
    }

    negative_control!(
        word_accessor_names_rust_lengths_0_1_76_127,
        "a retained prefix that does not clamp 127 must fail",
        expected = "fgw_retained_prefix_length at 127",
        check_lengths(fgw_length_raw)
    );

    // ── The buffer split (Rust target) ────────────────────────────────────────────────────────────────────────────────

    fn check_split(word: (usize, usize), ftle: (usize, usize), base: (usize, usize)) {
        assert_eq!(
            word,
            (16, 16),
            "the word buffer element is not exactly 16 B"
        );
        assert_eq!(
            ftle,
            (176, 8),
            "SimStateFTLE is not 176 B at align 8 (payload §0)"
        );
        assert_eq!(
            base,
            (128, 8),
            "SimStateBase is not 128 B at align 8 (payload §0)"
        );
    }

    #[test]
    fn word_buffer_split_rust_sizes() {
        use std::mem::{align_of, size_of};
        check_split(
            (size_of::<FreeGroupWord>(), align_of::<FreeGroupWord>()),
            (size_of::<SimStateFTLE>(), align_of::<SimStateFTLE>()),
            (size_of::<SimStateBase>(), align_of::<SimStateBase>()),
        );
    }

    /// A `SimStateFTLE` with the word inline: 16-aligned, padded.
    #[cfg(feature = "controls")]
    #[repr(C)]
    struct InlineWord {
        _s: SimStateFTLE,
        _w: FreeGroupWord,
    }

    negative_control!(
        word_buffer_split_rust_sizes,
        "a SimState with the word inline must fail",
        expected = "SimStateFTLE is not 176 B at align 8",
        {
            use std::mem::{align_of, size_of};
            check_split(
                (size_of::<FreeGroupWord>(), align_of::<FreeGroupWord>()),
                (size_of::<InlineWord>(), align_of::<InlineWord>()),
                (size_of::<SimStateBase>(), align_of::<SimStateBase>()),
            )
        }
    );
}

/// Tests: the decode and `fgw_symbol` on any `[u32; 4]`, every `length_raw` 0…127, each held to an independent
/// reference written from payload §3 alone (dd_simstate_payload), not to each other.
mod any_word {
    #[cfg(feature = "controls")]
    use kernel::payload::{
        continuation_symbol, fgw_div3, fgw_mixed_radix, fgw_retained_prefix_length,
    };
    use kernel::payload::{fgw_symbol, FGW_NO_SYMBOL};
    use kernel::word::fgw_decode;
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    /// Payload §3's frozen `cont_symbol[e][prev]`.
    const CONT: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];

    /// `W` as payload §3's bit map lays it out: x, y, z, then `.w` bits 0–24.
    fn ref_w_of(w: [u32; 4]) -> u128 {
        u128::from(w[0])
            | u128::from(w[1]) << 32
            | u128::from(w[2]) << 64
            | u128::from(w[3] & 0x01ff_ffff) << 96
    }

    /// The retained prefix's length: `.w` bits 25–31, 127 clamped to 76.
    fn ref_len(w: [u32; 4]) -> u32 {
        match w[3] >> 25 {
            127 => 76,
            n => n,
        }
    }

    /// `⌊W / 3^p⌋`, 0 once `3^p` exceeds `W`'s 121 bits.
    fn ref_div_pow3(w: u128, p: u32) -> u128 {
        // 3^80 < 2^127 < 3^81; W < 2^121 < 3^77, so any p ≥ 77 gives 0.
        if p >= 77 {
            0
        } else {
            w / 3u128.pow(p)
        }
    }

    /// The retained prefix's symbols by the Horner recurrence read backwards.
    fn ref_decode(w: [u32; 4]) -> Vec<u32> {
        let len = ref_len(w);
        let big = ref_w_of(w);
        let mut out = Vec::with_capacity(len as usize);
        for k in 0..len {
            let q = ref_div_pow3(big, len - 1 - k);
            let s = if k == 0 {
                (q & 3) as u32
            } else {
                CONT[(q % 3) as usize][out[k as usize - 1] as usize]
            };
            out.push(s);
        }
        out
    }

    type Decode = fn([u32; 4]) -> Vec<u32>;
    type Symbol = fn([u32; 4], u32) -> u32;

    /// [`fgw_decode`] collected, at most a few past the retained prefix, so a decode that never ends fails, not hangs.
    fn decode(w: [u32; 4]) -> Vec<u32> {
        fgw_decode(w).take(ref_len(w) as usize + 3).collect()
    }

    fn check(dec: Decode, sym: Symbol, w: [u32; 4]) -> Result<(), TestCaseError> {
        let want = ref_decode(w);
        prop_assert_eq!(
            dec(w),
            want.clone(),
            "fgw_decode is not payload §3's decode of {:x?} (length_raw {})",
            w,
            w[3] >> 25
        );
        for k in 0..want.len() as u32 {
            prop_assert_eq!(
                sym(w, k),
                want[k as usize],
                "fgw_symbol is not payload §3's symbol {} of {:x?}",
                k,
                w
            );
        }
        for k in [want.len() as u32, want.len() as u32 + 1, 127, u32::MAX] {
            prop_assert_eq!(
                sym(w, k),
                FGW_NO_SYMBOL,
                "fgw_symbol past the prefix is not FGW_NO_SYMBOL"
            );
        }
        Ok(())
    }

    /// Any `[u32; 4]`, its length field drawn from all of 0…127 or, as often, from 77…127.
    fn any_word() -> impl Strategy<Value = [u32; 4]> {
        let len = prop_oneof![
            0u32..=127,
            77u32..=127,
            Just(77),
            Just(78),
            Just(126),
            Just(127)
        ];
        (any::<[u32; 4]>(), len)
            .prop_map(|(w, n)| [w[0], w[1], w[2], (w[3] & 0x01ff_ffff) | (n << 25)])
    }

    #[test]
    fn word_any_decode_matches_reference() {
        prop::run(&any_word(), |w| check(decode, fgw_symbol, w));
    }

    /// The previous round's decode: every `length − 1` digit pushed onto a 128-bit integer, which wraps past 80 of them,
    /// and `d₀` the residue unmasked.
    #[cfg(feature = "controls")]
    fn decode_uncapped(w: [u32; 4]) -> Vec<u32> {
        let length = fgw_retained_prefix_length(w);
        let mut v = fgw_mixed_radix(w);
        let mut digits = [0u32; 4];
        for _ in 1..length {
            let (q, e) = fgw_div3(v);
            v = q;
            digits = kernel::word::fgw_mul3_add(digits, e);
        }
        let mut out: Vec<u32> = Vec::new();
        if length > 0 {
            out.push(v[0]);
        }
        for _ in 1..length {
            let (q, e) = fgw_div3(digits);
            digits = q;
            out.push(continuation_symbol(out[out.len() - 1] & 3, e));
        }
        out
    }

    negative_control!(
        word_any_decode_matches_reference,
        "the uncapped, unmasked decode must fail on arbitrary words",
        expected = "fgw_decode is not payload §3's decode",
        prop::run(&any_word(), |w| check(decode_uncapped, fgw_symbol, w))
    );

    /// Payloads for every length: zero, all ones (`W = 2¹²¹ − 1`), the largest 76-symbol `W`, one bit at the top, one at
    /// the bottom, and a mixed pattern.
    fn payloads() -> Vec<[u32; 4]> {
        let largest76 = 4u128 * 3u128.pow(75) - 1;
        vec![
            [0; 4],
            [u32::MAX, u32::MAX, u32::MAX, 0x01ff_ffff],
            [
                largest76 as u32,
                (largest76 >> 32) as u32,
                (largest76 >> 64) as u32,
                (largest76 >> 96) as u32,
            ],
            [0, 0, 0, 1 << 24],
            [1, 0, 0, 0],
            [0x9e37_79b9, 0x7f4a_7c15, 0xf39c_c060, 0x01a5_e3b1],
        ]
    }

    fn check_every_length(dec: Decode, sym: Symbol) {
        for p in payloads() {
            for n in 0..=127u32 {
                let w = [p[0], p[1], p[2], (p[3] & 0x01ff_ffff) | (n << 25)];
                if let Err(e) = check(dec, sym, w) {
                    panic!("{e}");
                }
            }
        }
    }

    #[test]
    fn word_any_every_length() {
        check_every_length(decode, fgw_symbol);
    }

    /// `fgw_symbol` reading `d₀` without its 2-bit mask, `W`'s top digits beyond it leaking in: the mask dropped.
    #[cfg(feature = "controls")]
    fn symbol_unmasked(w: [u32; 4], k: u32) -> u32 {
        let s = fgw_symbol(w, k);
        if k == 0 && s != FGW_NO_SYMBOL {
            let len = ref_len(w);
            let mut v = fgw_mixed_radix(w);
            for _ in 1..len.min(78) {
                v = fgw_div3(v).0;
            }
            v[0]
        } else {
            s
        }
    }

    negative_control!(
        word_any_every_length,
        "an fgw_symbol whose d₀ is unmasked must fail",
        expected = "fgw_symbol is not payload §3's symbol 0",
        check_every_length(decode, symbol_unmasked)
    );
}
