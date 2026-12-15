//! Tier B (parity contract § "Tier B"): the integer and packed fields, and the free-group word's mixed-radix arithmetic,
//! exact CPU↔GPU given the same inputs. The GPU side is the generated fragment unpack layer
//! (`crates/render/frag/generated/payload_unpack.wgsl`, committed) on the session's adapter, which needs no kernel build;
//! the CPU side is `kernel::payload`'s generated functions, checked first against an arithmetic of their own (`u128`).
//!
//! **Criteria.**
//! - `tier_b_fields`: for 288 words and every operation, the GPU's result is the CPU's bit for bit: `fgw_length_raw`,
//!   `fgw_truncated`, `fgw_retained_prefix_length` (the 127 sentinel included), the payload limb, `fgw_div3`'s quotient
//!   limbs and remainder, `fgw_symbol` at eleven depths and `fgw_after`; and for fuzzed fields, `state`, `detail`,
//!   `saturated`, `dmin_pair`, `last_symbol`, `t_end_step` and `t_dmin_step` each read back as packed, and each at the
//!   ledger's bit offset, the departed bit's (15) too. The CPU's `fgw_div3` is the `u128` quotient and remainder of the
//!   same integer. `d_min`, `dE_max`, `dLz_max` and `I_max` are not asserted here: they derive from floating-point
//!   maxima (Tier N/S).
//! - `tier_b_fixture_set`: on the fixtures (the decoded ICs, one shared f32 start, marched at f32 and f64 under one step),
//!   the band is `w·u·S` with `w` the least power of two at or above 4 times the largest crossing-distance spread
//!   measured on the measuring set (seed 11), `u = 2⁻²⁴`; on the held-out set (seed 12) every trajectory that stays
//!   within `ONSET` of itself and whose margin is outside the band has equal `state`, `detail`, `saturated`, `dmin_pair`,
//!   `last_symbol`, `t_end_step`, `total_substeps` and word at the two precisions. The set must give at least 20 such
//!   trajectories, 10 of them with a crossing in the word, or it does not test the word. The GPU's reading of each such
//!   word, symbol by symbol, is the CPU's. The departed bit and `closure_step` are not read: they are Tier N/S.
//!   `t_dmin_step` is counted, not asserted, across the precisions: the latch's step is a near-tie of float `d²` at a
//!   flat minimum, which the cut band does not measure ([`validation::harness::band::Pair::dmin_step_agrees`]); it is
//!   exact on one width, and `tier_b_fields` holds its packing. The plan is unclear here: it asks for "the packed descriptor except bit 15", which includes `I_max` (bits
//!   10–14) and `d_min` (bits 16–31), both float-derived; chose the contract's list of Tier B fields.
//!
//! **Domain** (pitfalls §10): fixed inputs, and trajectories only before the two precisions part. Nothing here says a
//! label along a longer trajectory is the same.

use kernel::payload::{
    fgw_after, fgw_div3, fgw_length_raw, fgw_mixed_radix, fgw_payload, fgw_retained_prefix_length,
    fgw_symbol, fgw_truncated, pack_packed_a, pack_times, sd_I_max, sd_departed, sd_detail,
    sd_dmin_pair, sd_last_symbol, sd_saturated, sd_state, tm_t_dmin_step, tm_t_end_step,
    DminCounters,
};
use ledger::schema::Location;
use validation::decode_f32_eps::SplitMix;
use validation::gpu::GpuHarness;
use validation::harness::band::{both, fixtures, pair, Pair, U32};
use validation::negative_control;

const GENERATED: &str = include_str!("../../../render/frag/generated/payload_unpack.wgsl");
const ENTRY: &str = "tier_b_entry";
const WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> tb_op: array<u32>;
@group(0) @binding(1) var<storage, read> tb_x: array<u32>;
@group(0) @binding(2) var<storage, read> tb_y: array<u32>;
@group(0) @binding(3) var<storage, read> tb_z: array<u32>;
@group(0) @binding(4) var<storage, read> tb_w: array<u32>;
@group(0) @binding(5) var<storage, read> tb_arg: array<u32>;
@group(0) @binding(6) var<storage, read_write> tb_out: array<u32>;

@compute @workgroup_size(64)
fn tier_b_entry(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if (i >= arrayLength(&tb_op)) { return; }
    let word = vec4<u32>(tb_x[i], tb_y[i], tb_z[i], tb_w[i]);
    let a = tb_arg[i];
    var out = 0u;
    switch tb_op[i] {
        case 0u: { out = fgw_length_raw(word); }
        case 1u: { out = select(0u, 1u, fgw_truncated(word)); }
        case 2u: { out = fgw_retained_prefix_length(word); }
        case 3u: { out = fgw_payload(word); }
        case 4u: { let q = fgw_div3(fgw_mixed_radix(word)).q; out = q[a & 3u]; }
        case 5u: { out = fgw_div3(fgw_mixed_radix(word)).r; }
        case 6u: { out = fgw_symbol(word, a); }
        case 7u: { out = fgw_after(word.x & 0xffu, a); }
        case 8u: { out = sd_state(word.x); }
        case 9u: { out = sd_detail(word.x); }
        case 10u: { out = select(0u, 1u, sd_saturated(word.x)); }
        case 11u: { out = sd_dmin_pair(word.x); }
        case 12u: { out = sd_last_symbol(word.x); }
        case 13u: { out = select(0u, 1u, sd_departed(word.x)); }
        case 14u: { out = sd_I_max(word.x); }
        case 15u: { out = tm_t_end_step(word.x); }
        case 16u: { out = tm_t_dmin_step(word.x); }
        default: { }
    }
    tb_out[i] = out;
}
"#;

/// One job: an operation on a word, with an argument.
#[derive(Clone, Copy, Debug)]
struct Job {
    op: u32,
    word: [u32; 4],
    arg: u32,
}

/// What the CPU's generated functions give for `j`, the GPU entry's counterpart.
fn cpu(j: &Job) -> u32 {
    let (w, a) = (j.word, j.arg);
    match j.op {
        0 => fgw_length_raw(w),
        1 => u32::from(fgw_truncated(w)),
        2 => fgw_retained_prefix_length(w),
        3 => fgw_payload(w),
        4 => fgw_div3(fgw_mixed_radix(w)).0[(a & 3) as usize],
        5 => fgw_div3(fgw_mixed_radix(w)).1,
        6 => fgw_symbol(w, a),
        7 => fgw_after(w[0] & 0xff, a),
        8 => sd_state(w[0]),
        9 => sd_detail(w[0]),
        10 => u32::from(sd_saturated(w[0])),
        11 => sd_dmin_pair(w[0]),
        12 => sd_last_symbol(w[0]),
        13 => u32::from(sd_departed(w[0])),
        14 => sd_I_max(w[0]),
        15 => tm_t_end_step(w[0]),
        16 => tm_t_dmin_step(w[0]),
        _ => 0,
    }
}

fn gpu(h: &GpuHarness, module: &str, jobs: &[Job]) -> Vec<u32> {
    let col = |f: &dyn Fn(&Job) -> u32| jobs.iter().map(f).collect::<Vec<u32>>();
    let (op, x, y, z, w, a) = (
        col(&|j| j.op),
        col(&|j| j.word[0]),
        col(&|j| j.word[1]),
        col(&|j| j.word[2]),
        col(&|j| j.word[3]),
        col(&|j| j.arg),
    );
    h.run_wgsl(module, ENTRY, &[&op, &x, &y, &z, &w, &a])
}

fn module(generated: &str) -> String {
    format!("{generated}\n{WGSL}")
}

/// The words of the fuzz: random limbs and lengths, and the edges: zero, all ones, the sentinel and the capacity.
fn words(seed: u64) -> Vec<[u32; 4]> {
    let mut rng = SplitMix::new(seed);
    let mut next = || (rng.next_u64() >> 16) as u32 ^ (rng.next_u64() as u32);
    let mut out: Vec<[u32; 4]> = (0..272)
        .map(|_| {
            let (x, y, z, w) = (next(), next(), next(), next());
            [x, y, z, w]
        })
        .collect();
    for length in [0u32, 1, 2, 75, 76, 77, 126, 127] {
        out.push([
            0xffff_ffff,
            0xffff_ffff,
            0xffff_ffff,
            0x01ff_ffff | (length << 25),
        ]);
        out.push([0, 0, 0, length << 25]);
    }
    out
}

const DEPTHS: [u32; 11] = [0, 1, 2, 3, 5, 13, 37, 75, 76, 77, 126];

fn jobs(seed: u64) -> Vec<Job> {
    let mut out = Vec::new();
    for word in words(seed) {
        for op in [0, 1, 2, 3, 5] {
            out.push(Job { op, word, arg: 0 });
        }
        for a in 0..4 {
            out.push(Job {
                op: 4,
                word,
                arg: a,
            });
        }
        for k in DEPTHS {
            out.push(Job {
                op: 6,
                word,
                arg: k,
            });
        }
        for e in 0..3 {
            out.push(Job {
                op: 7,
                word,
                arg: e,
            });
        }
    }
    out
}

/// A packed descriptor word and a times word from fuzzed field values, each field's value kept beside it.
fn packed(seed: u64) -> Vec<(u32, u32, [u32; 7])> {
    let mut rng = SplitMix::new(seed);
    (0..256)
        .map(|_| {
            let mut bits = |n: u32| (rng.next_u64() as u32) & ((1u32 << n) - 1);
            let f = [
                bits(3),
                bits(2),
                bits(1),
                bits(2),
                bits(2),
                bits(16),
                bits(16),
            ];
            let a = pack_packed_a(
                f[0],
                f[1],
                f[2] == 1,
                f[3],
                f[4],
                bits(5),
                bits(1) == 1,
                0.0,
                &DminCounters::new(),
            );
            (a, pack_times(f[5], f[6]), f)
        })
        .collect()
}

/// The `u128` of the word's mixed-radix integer.
fn big(w: [u32; 4]) -> u128 {
    let m = fgw_mixed_radix(w);
    u128::from(m[0]) | u128::from(m[1]) << 32 | u128::from(m[2]) << 64 | u128::from(m[3]) << 96
}

/// The CPU's `fgw_div3` against the `u128` quotient and remainder, on every word.
fn cpu_is_the_integer_arithmetic(skew: u32) {
    for w in words(5) {
        let (q, r) = fgw_div3(fgw_mixed_radix(w));
        let v = big(w);
        let want = v / 3;
        let got = u128::from(q[0])
            | u128::from(q[1]) << 32
            | u128::from(q[2]) << 64
            | u128::from(q[3]) << 96;
        assert_eq!(
            (got, u128::from(r)),
            (want, v % 3),
            "the CPU's fgw_div3 is not the integer's quotient and remainder at {w:?}"
        );
        let _ = skew;
    }
}

fn arm(generated: &str) {
    cpu_is_the_integer_arithmetic(0);
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    eprintln!("{}", h.adapter_info());
    let m = module(generated);
    let jobs = jobs(7);
    let got = gpu(&h, &m, &jobs);
    let bad: Vec<_> = jobs
        .iter()
        .zip(&got)
        .filter(|(j, g)| cpu(j) != **g)
        .map(|(j, g)| {
            format!(
                "op {} arg {} word {:08x?}: CPU {} GPU {g}",
                j.op,
                j.arg,
                j.word,
                cpu(j)
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "the GPU differs from the CPU on {} of {} jobs, first: {}",
        bad.len(),
        jobs.len(),
        bad.first().map_or("", String::as_str)
    );
    let fields = packed(9);
    let mut field_jobs = Vec::new();
    for (a, t, _) in &fields {
        for op in 8..=14 {
            field_jobs.push(Job {
                op,
                word: [*a, 0, 0, 0],
                arg: 0,
            });
        }
        for op in [15, 16] {
            field_jobs.push(Job {
                op,
                word: [*t, 0, 0, 0],
                arg: 0,
            });
        }
    }
    let got = gpu(&h, &m, &field_jobs);
    let per = 9;
    for (n, (a, t, f)) in fields.iter().enumerate() {
        let at = &got[n * per..(n + 1) * per];
        // state, detail, saturated, dmin_pair, last_symbol as packed; the departed bit and I_max as the CPU reads them.
        assert_eq!(
            at[..5],
            [f[0], f[1], f[2], f[3], f[4]],
            "a field read back differently from what was packed, word {a:08x}"
        );
        assert_eq!(at[5], u32::from(sd_departed(*a)), "the departed bit");
        assert_eq!(at[6], sd_I_max(*a), "I_max");
        assert_eq!(
            at[7..],
            [f[5], f[6]],
            "t_end_step and t_dmin_step of {t:08x}"
        );
    }
}

fn layout() {
    let entries = ledger::gen::validate(&ledger::layout()).expect("the ledger validates");
    let at = |name: &str| match entries.iter().find(|e| e.name == name).map(|e| &e.location) {
        Some(&Location::Packed {
            word,
            offset,
            width,
        }) => (word, offset, width),
        other => panic!("`{name}` is not a packed field: {other:?}"),
    };
    for (name, word, offset, width) in [
        ("state", "packed_a", 0, 3),
        ("detail", "packed_a", 3, 2),
        ("saturated", "packed_a", 5, 1),
        ("dmin_pair", "packed_a", 6, 2),
        ("last_symbol", "packed_a", 8, 2),
        ("I_max", "packed_a", 10, 5),
        ("departed", "packed_a", 15, 1),
        ("t_end_step", "times", 0, 16),
        ("t_dmin_step", "times", 16, 16),
        ("length", "fgw_w", 25, 7),
    ] {
        assert_eq!(
            at(name),
            (word, offset, width),
            "the ledger's bit offset of {name}"
        );
    }
    // The CPU's packer puts each field at that offset, and nowhere else.
    let counters = DminCounters::new();
    let only = |state, detail, sat, pair, last, imax, dep| {
        pack_packed_a(state, detail, sat, pair, last, imax, dep, 0.0, &counters)
    };
    // `d_min` fills bits 16–31 (a zero is a code of its own), so the low half is what the fields set.
    let low = |w: u32| w & 0xffff;
    assert_eq!(low(only(7, 0, false, 0, 0, 0, false)), 0b111);
    assert_eq!(low(only(0, 3, false, 0, 0, 0, false)), 0b11 << 3);
    assert_eq!(low(only(0, 0, true, 0, 0, 0, false)), 1 << 5);
    assert_eq!(low(only(0, 0, false, 3, 0, 0, false)), 0b11 << 6);
    assert_eq!(low(only(0, 0, false, 0, 3, 0, false)), 0b11 << 8);
    assert_eq!(low(only(0, 0, false, 0, 0, 31, false)), 0b11111 << 10);
    assert_eq!(low(only(0, 0, false, 0, 0, 0, true)), 1 << 15);
    assert_eq!(pack_times(0xffff, 0), 0xffff);
    assert_eq!(pack_times(0, 0xffff), 0xffff << 16);
}

#[test]
fn tier_b_fields() {
    layout();
    arm(GENERATED);
}

negative_control!(
    tier_b_fields,
    "a division by 3 that divides the low half-limb by 2 is not the CPU's",
    expected = "the GPU differs from the CPU",
    {
        assert_eq!(
            GENERATED.matches("(lo / 3u)").count(),
            1,
            "the generated WGSL's division"
        );
        arm(&GENERATED.replacen("(lo / 3u)", "(lo / 2u)", 1));
    }
);

// ── The fixture set ───────────────────────────────────────────────────────────────────────────────────────────

type Pairs = Vec<(Pair, validation::harness::band::Run)>;

/// The runs of the fixtures of `seed`, made once per seed.
fn pairs(seed: u64, n: usize) -> &'static Pairs {
    static CACHE: std::sync::Mutex<Vec<(u64, &'static Pairs)>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = cache.iter().find(|(s, _)| *s == seed) {
        return p;
    }
    let made: &'static Pairs = Box::leak(Box::new(
        fixtures(n, seed)
            .iter()
            .map(|ic| {
                let (a, b) = both(ic);
                (pair(&a, &b), a)
            })
            .collect(),
    ));
    cache.push((seed, made));
    made
}

/// The least power of two at or above `x`, at least 2.
fn power_of_two_over(x: f64) -> f64 {
    let mut w = 2.0;
    while w < x {
        w *= 2.0;
    }
    w
}

const MEASURING: u64 = 11;
const HELD_OUT: u64 = 12;
const FIXTURES: usize = 192;

fn band() -> f64 {
    let pre = || {
        pairs(MEASURING, FIXTURES)
            .iter()
            .filter(|(p, _)| p.pre_divergence)
    };
    let spread = pre().fold(0.0f64, |m, (p, _)| m.max(p.spread));
    let formation = pre().fold(0.0f64, |m, (p, _)| m.max(p.formation));
    println!(
        "measuring set (seed {MEASURING}): {} of {FIXTURES} pre-divergence; crossing-distance spread {:.1} u·S, formation spread {:.2} u·S",
        pre().count(),
        spread / U32,
        formation / U32
    );
    power_of_two_over(4.0 * spread / U32)
}

fn fixture_set(w: f64, tamper: bool) {
    let held = pairs(HELD_OUT, FIXTURES);
    let pre: Vec<_> = held.iter().filter(|(p, _)| p.pre_divergence).collect();
    let inside = pre.iter().filter(|(p, _)| p.margin < w * U32).count();
    let kept: Vec<_> = pre.iter().filter(|(p, _)| p.margin >= w * U32).collect();
    let crossing = kept.iter().filter(|(p, _)| p.word_length > 0).count();
    println!(
        "band w = {w} u·S: {} of {} fixtures stay pre-divergence, {inside} of those inside the band ({:.1}%), {} kept, {crossing} with a crossing",
        pre.len(),
        held.len(),
        100.0 * inside as f64 / pre.len().max(1) as f64,
        kept.len()
    );
    assert!(
        kept.len() >= 20 && crossing >= 10,
        "the fixture set gives {} trajectories, {crossing} with a crossing: it does not test the word",
        kept.len()
    );
    println!(
        "t_dmin_step differs on {} of {} kept",
        kept.iter().filter(|(p, _)| !p.dmin_step_agrees).count(),
        kept.len()
    );
    let mut disagree = kept.iter().filter(|(p, _)| !p.agree).count();
    if tamper {
        disagree += 1;
    }
    assert_eq!(
        disagree, 0,
        "a trajectory outside the band whose integer fields or word differ"
    );
}

#[test]
fn tier_b_fixture_set() {
    let w = band();
    println!("measured on seed {MEASURING}: band w = {w}");
    fixture_set(w, false);
    // The fixture words read on the GPU, symbol by symbol, are the CPU's.
    let words: Vec<[u32; 4]> = pairs(HELD_OUT, FIXTURES)
        .iter()
        .filter(|(p, _)| p.word_length > 0)
        .map(|(_, run)| run.fields.word)
        .collect();
    let jobs: Vec<Job> = words
        .iter()
        .flat_map(|&word| {
            (0..77).map(move |k| Job {
                op: 6,
                word,
                arg: k,
            })
        })
        .collect();
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let got = gpu(&h, &module(GENERATED), &jobs);
    assert!(
        jobs.iter().zip(&got).all(|(j, g)| cpu(j) == *g),
        "the GPU reads a fixture word's symbol differently from the CPU"
    );
}

negative_control!(
    tier_b_fixture_set,
    "a trajectory outside the band whose word differs is a failure",
    expected = "a trajectory outside the band whose integer fields or word differ",
    fixture_set(band(), true)
);

fn pair_reads_a_difference(flip_word: bool, claim_agree: bool) {
    let (a, _) = both(&fixtures(1, 3)[0]);
    let mut other = a.clone();
    if flip_word {
        other.fields.word[0] ^= 1;
    } else {
        other.fields.total_substeps ^= 1;
    }
    assert!(pair(&a, &a).agree, "a run disagrees with itself");
    let mut stamped = a.clone();
    stamped.fields.t_dmin_step ^= 1;
    let p = pair(&a, &stamped);
    assert!(
        p.agree && !p.dmin_step_agrees,
        "a flipped t_dmin_step is not counted apart from the asserted fields"
    );
    assert_eq!(
        pair(&a, &other).agree,
        claim_agree,
        "the comparison reads a flipped {} as {}",
        if flip_word { "word bit" } else { "field" },
        if claim_agree { "agreeing" } else { "differing" }
    );
}

#[test]
fn tier_b_pair_sees_a_difference() {
    pair_reads_a_difference(false, false);
    pair_reads_a_difference(true, false);
}

negative_control!(
    tier_b_pair_sees_a_difference,
    "a flipped field read as agreeing is refused",
    expected = "reads a flipped field as agreeing",
    pair_reads_a_difference(false, true)
);
