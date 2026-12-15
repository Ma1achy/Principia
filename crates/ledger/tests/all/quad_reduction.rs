//! `QuadReduction`, the per-quad summary (dd_generation_root §3.7; TASK-M5-01), its ledger, its generated Rust struct
//! (`crates/engine/src/quadtree/generated.rs`, included here as written) and its generated WGSL struct:
//! - REQ-PAY-075: the bin count is the `class ⊕ detail` code space, each bin a u32 that counts Extreme's 16² × 16 copies
//!   and the bound 2³² − 1 without wrapping (`quad_reduction_histogram_capacity`).
//! - REQ-PAY-075: a copy's bin index reads `detail` only in a state payload §2 gives it a meaning, in the generated Rust
//!   and WGSL alike (`quad_reduction_layout_bin_index_*`).
//! - REQ-PAY-077: the ledger is §3.7's "Layout and §3.8 entries" table, and the generated Rust and WGSL layouts and
//!   accessors match it (`quad_reduction_layout_*`).
//! - REQ-REF-006, REQ-REF-007, REQ-REF-008, REQ-REF-052: the member list and types are §3.7's, with no `spread_t_end`
//!   and no CPU metadata, and the escape-time entries carry R-418's no-escape sentinels, +∞ and −∞, as their binary16
//!   bits `0x7c00` and `0xfc00` (`quad_reduction_members_*`).
//! - REQ-PAY-089: `size_of::<QuadReduction>()` is the aligned sum of its member list, and the WGSL size agrees
//!   (`quad_reduction_size_*`).
//! - REQ-GEN-030: the generated Rust and WGSL `f16` accessors read the same binary16 value as f32, and no generated
//!   WGSL declares `enable f16` or an f16 value (`layout_static_f16_*`).
//!
//! Each test registers its negative control (R-176).

use std::mem::{offset_of, size_of};
use std::path::Path;

use ledger::gen::rust;
use ledger::payload;
use ledger::reduction::{self, RUST_PATH, WGSL_PATH};
use ledger::schema::{
    Bound, Consumer, Entry, EntryBuilder, FieldType, Ledger, Location, Overflow, Provenance, Scale,
    Span, Storage, Struct,
};
use naga::{ArraySize, Module, Scalar, ScalarKind, TypeInner};
use validation::gpu::GpuHarness;
use validation::negative_control;

use Bound::{Closed, Unbounded};

/// The generated Rust struct and accessors, as checked in.
mod generated {
    include!("../../../engine/src/quadtree/generated.rs");
}

use generated::*;

fn root() -> &'static Path {
    crate::repo_root()
}

fn checked_in(path: &str) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn generation_root() -> String {
    checked_in("docs/design/principia_dd_generation_root.md")
}

fn parse(source: &str) -> Module {
    naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)))
}

/// `ledger`'s entries, validated.
fn entries(ledger: &Ledger) -> Vec<Entry> {
    reduction::validated(ledger).unwrap_or_else(|e| panic!("{e}"))
}

/// The entry named `name` of `ledger`, for a test to change.
fn entry<'a>(ledger: &'a mut Ledger, name: &str) -> &'a mut EntryBuilder {
    ledger
        .entries
        .iter_mut()
        .find(|e| e.name == Some(name))
        .unwrap_or_else(|| panic!("the ledger has no entry `{name}`"))
}

/// The packed width of the payload ledger's `name` (`sample_descriptor`'s `state` and `detail`, §3.1).
fn payload_width(name: &str) -> u32 {
    payload::ledger()
        .entries
        .iter()
        .find(|e| e.name == Some(name))
        .and_then(|e| match e.location {
            Some(Location::Packed { width, .. }) => Some(width),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the payload ledger has no packed `{name}`"))
}

// ---------------------------------------------------------------------------------------------------------------
// REQ-PAY-075: the bin count and each bin's capacity.

/// Extreme's provisional `N` and `E` (memory_tiers §4; R-137, R-398): 16² footprints of 16 copies.
const EXTREME_COPIES: u64 = 16 * 16 * 16;

/// Medium's `N` and `E` (memory_tiers §4): 16² footprints of 2 copies.
const MEDIUM_COPIES: u64 = 16 * 16 * 2;

/// What a bin `bits` wide reads after counting `copies` copies, one at a time: the count modulo 2^bits, as unsigned
/// addition wraps.
fn counted(bits: u32, copies: u64) -> u64 {
    copies % (1u64 << bits)
}

/// The histogram's bins are the joint `class ⊕ detail` set: 2^(`state` + `detail` widths) of them, one per code of
/// `dominant_outcome`, which holds that code; each bin is a u32, stored as a full u32 slot; and a bin of `bin_bits`,
/// the ledger's bin width, counts each of `copies` without wrapping.
fn check_capacity(ledger: &Ledger, bin_bits: u32, copies: &[u64]) {
    let es = entries(ledger);
    let code = payload_width("state") + payload_width("detail");
    let bins = 1u32 << code;
    assert_eq!(
        (bins, reduction::bins(), reduction::class_detail_bits()),
        (32, 32, 5),
        "the bin count is not the 5-bit class ⊕ detail code space"
    );
    let get = |name| {
        es.iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no `{name}`"))
    };
    let histogram = get("class_histogram");
    assert_eq!(
        (&histogram.ty, &histogram.location),
        (
            &FieldType::Vector {
                component: Box::new(FieldType::UBits),
                k: bins,
            },
            &Location::Scalar(0),
        ),
        "class_histogram is not one u-bits bin per class ⊕ detail code at a scalar index"
    );
    let dominant = get("dominant_outcome");
    assert_eq!(
        (&dominant.location, dominant.scale, dominant.range.hi),
        (
            &Location::Packed {
                word: "qr_w0",
                offset: 0,
                width: code,
            },
            Scale::Categorical(bins),
            Bound::Closed(f64::from(bins - 1)),
        ),
        "dominant_outcome is not the class ⊕ detail code, one category per bin"
    );
    let stored = reduction::quad_reduction().members[0];
    assert_eq!(
        (stored.name, stored.storage),
        ("class_histogram", Storage::U32Array(bins)),
        "each bin is not a full u32 slot"
    );
    let capacity = (1u64 << bin_bits) - 1;
    assert_eq!(
        (histogram.range.lo, histogram.range.hi),
        (Bound::Closed(0.0), Bound::Closed(capacity as f64)),
        "a bin's range is not its width's"
    );
    assert_eq!(
        reduction::bin_capacity(),
        u64::from(u32::MAX),
        "a bin counts up to 2³² − 1 (R-410)"
    );
    for &n in copies {
        assert_eq!(
            counted(bin_bits, n),
            n,
            "a {bin_bits}-bit bin wraps at {n} copies"
        );
    }
    let mut bin = 0u32;
    for _ in 0..EXTREME_COPIES {
        bin = bin.wrapping_add(1);
    }
    assert_eq!(u64::from(bin), EXTREME_COPIES, "a u32 bin wraps at 4096");
}

/// The width of a bin, from the ledger's histogram range: ⌈log₂(greatest + 1)⌉.
fn bin_bits(ledger: &Ledger) -> u32 {
    let es = entries(ledger);
    let histogram = es
        .iter()
        .find(|e| e.name == "class_histogram")
        .expect("histogram");
    match histogram.range.hi {
        Bound::Closed(hi) => (hi + 1.0).log2().ceil() as u32,
        other => panic!("the histogram's range has no closed greatest value: {other:?}"),
    }
}

#[test]
fn quad_reduction_histogram_capacity() {
    let l = reduction::ledger();
    let bound = u64::from(u32::MAX);
    check_capacity(&l, bin_bits(&l), &[MEDIUM_COPIES, EXTREME_COPIES, bound]);
    let doc = generation_root();
    assert!(
        doc.contains("**Dispatch asserts `N² × (E+1) ≤ 2³² − 1`**"),
        "§3.7 does not state the bound (R-410)"
    );
}

negative_control!(
    quad_reduction_histogram_capacity,
    "§3.7's former u8 bin wraps at Medium's 16² × 2 = 512 copies",
    expected = "a 8-bit bin wraps at 512 copies",
    {
        let mut l = reduction::ledger();
        entry(&mut l, "class_histogram").range = Some(ledger::schema::Range::int(0, 255));
        check_capacity(&l, bin_bits(&l), &[MEDIUM_COPIES]);
    }
);

negative_control!(
    quad_reduction_histogram_capacity_bins_short,
    "18 bins, only the codes payload §2 names, are not the 5-bit code space",
    expected = "class_histogram is not one u-bits bin per class ⊕ detail code",
    {
        let mut l = reduction::ledger();
        entry(&mut l, "class_histogram").ty = Some(FieldType::Vector {
            component: Box::new(FieldType::UBits),
            k: 18,
        });
        check_capacity(&l, 32, &[EXTREME_COPIES]);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-PAY-075: a copy's bin index reads `detail` only in a state payload §2 gives it a meaning.

/// Whether payload §2 gives `detail` a meaning in each `state` code 0–7, as §2 writes it ("meaningful only for
/// `state ∈ {escape, collision, sim_failed, decode_failed}`", codes 0, 2, 4, 5), not read from the ledger.
const DETAIL_READ: [bool; 8] = [true, false, true, false, true, true, false, false];

/// `1 − max_k f_k` over `bins` (§3.7's impurity grain).
fn impurity(bins: &[u32]) -> f64 {
    let total: u32 = bins.iter().sum();
    let max = bins.iter().copied().max().unwrap_or(0);
    1.0 - f64::from(max) / f64::from(total)
}

/// `bin` is §3.7's bin index: two bounded copies whose stray `detail` bits differ share a bin, so a quad bounded
/// everywhere is pure; and at every `state` 0–7 and `detail` 0–3 the index is `state | detail << 3` where payload §2
/// gives `detail` a meaning, `state` elsewhere (bounded, running, reserved). The ledger's states agree, and §3.7
/// states the rule.
fn check_bin_index(bin: fn(u32, u32) -> u32) {
    let mut bins = [0u32; 32];
    for detail in [0, 2] {
        bins[bin(1, detail) as usize] += 1;
    }
    assert_eq!(
        impurity(&bins),
        0.0,
        "two bounded copies with different stray detail bits are split: a quad bounded everywhere reads impure"
    );
    for state in 0..8u32 {
        for detail in 0..4u32 {
            let want = if DETAIL_READ[state as usize] {
                state | detail << 3
            } else {
                state
            };
            let got = bin(state, detail);
            assert_eq!(
                got, want,
                "qr_class_histogram_bin({state}, {detail}) is {got}, not {want}"
            );
        }
    }
    let reads: Vec<u32> = (0..8).filter(|&s| DETAIL_READ[s as usize]).collect();
    assert_eq!(
        reduction::detail_states(),
        reads,
        "the ledger's detail-reading states are not payload §2's"
    );
    assert!(
        generation_root().contains("**A copy's bin index is `state | d << 3`, where `d` is"),
        "§3.7 does not state the bin index"
    );
}

#[test]
fn quad_reduction_layout_bin_index_zeroes_unread_detail() {
    check_bin_index(qr_class_histogram_bin);
}

negative_control!(
    quad_reduction_layout_bin_index_zeroes_unread_detail,
    "the raw `state | detail << 3` splits two bounded copies whose stray detail bits differ",
    expected = "two bounded copies with different stray detail bits are split",
    check_bin_index(|state, detail| state | detail << 3)
);

negative_control!(
    quad_reduction_layout_bin_index_running_reads_detail,
    "an index that zeroes only bounded's detail splits running copies",
    expected = "qr_class_histogram_bin(3, 1) is 11, not 3",
    check_bin_index(|state, detail| if state == 1 {
        state
    } else {
        state | detail << 3
    })
);

/// The test kernel: the generated WGSL bin index of the code `a[i]`, its `state` in bits 0–2 and `detail` in 3–4.
const BIN_KERNEL: &str = r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(64)
fn t_bin(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= arrayLength(&a) { return; }
    out[i] = qr_class_histogram_bin(a[i] & 7u, a[i] >> 3u);
}
";

/// The generated WGSL bin index of `wgsl_src`, run on the GPU at every 5-bit code, is the generated Rust one.
fn check_wgsl_bin_index(wgsl_src: &str) {
    let codes: Vec<u32> = (0..32).collect();
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = gpu.run_wgsl(&format!("{wgsl_src}\n{BIN_KERNEL}"), "t_bin", &[&codes]);
    for (&c, &g) in codes.iter().zip(&got) {
        let want = qr_class_histogram_bin(c & 7, c >> 3);
        assert_eq!(
            g, want,
            "WGSL qr_class_histogram_bin of code {c} is {g}, the Rust one {want}"
        );
    }
}

#[test]
fn quad_reduction_layout_bin_index_wgsl_matches_rust() {
    check_wgsl_bin_index(&checked_in(WGSL_PATH));
}

negative_control!(
    quad_reduction_layout_bin_index_wgsl_matches_rust,
    "a WGSL bin index that reads detail in every state disagrees with the Rust one",
    expected = "WGSL qr_class_histogram_bin of code 9 is 9, the Rust one 1",
    check_wgsl_bin_index(&checked_in(WGSL_PATH).replace(
        "state == 0u || state == 2u || state == 4u || state == 5u",
        "true"
    ))
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-REF-006, REQ-REF-007, REQ-REF-008, REQ-REF-052: the member list and types.

/// A member's §3.7 type, from its entry: `u32 × N` for the histogram, `u8`, `u16`, `2 bits` and `packed` (the 5-bit
/// `class ⊕ detail`) for unsigned bits by width, `f16` for one binary16 value, `f32` for a scalar f32.
fn section_type(e: &Entry) -> &'static str {
    match (&e.ty, &e.location) {
        (FieldType::Vector { component, .. }, Location::Scalar(_))
            if **component == FieldType::UBits =>
        {
            "u32 × N"
        }
        (FieldType::UBits, Location::Packed { width: 8, .. }) => "u8",
        (FieldType::UBits, Location::Packed { width: 16, .. }) => "u16",
        (FieldType::UBits, Location::Packed { width: 2, .. }) => "2 bits",
        (FieldType::UBits, Location::Packed { width: 5, .. }) => "packed",
        (FieldType::F16, Location::Packed { width: 16, .. }) => "f16",
        (FieldType::F32, Location::Scalar(_)) => "f32",
        _ => "not a §3.7 type",
    }
}

/// REQ-REF-006's validity members and REQ-REF-052's `n_unresolved`, with their types.
const VALIDITY: [(&str, &str); 10] = [
    ("suspect_fraction", "f16"),
    ("saturated_fraction", "f16"),
    ("valid_sample_count", "u16"),
    ("coherence", "f32"),
    ("escape_time_min", "f16"),
    ("escape_time_max", "f16"),
    ("retrograde_fraction", "f16"),
    ("mean_orbit_count_spread", "f16"),
    ("n_unresolved", "u16"),
    ("n_seam", "u16"),
];

/// The CPU-side quad metadata, §3.7's names and the engine's (REQ-REF-008), and the conditional `spread_t_end`
/// (REQ-REF-007): none is a member.
const NOT_MEMBERS: [&str; 10] = [
    "spread_t_end",
    "priority",
    "cacheAge",
    "cache_age",
    "lifecycle",
    "computeCostMs",
    "compute_cost_ms",
    "gentime",
    "id",
    "running_max_divergence",
];

/// The ledger's members are §3.7's member list ([`payload::QUAD_REDUCTION`]), each of its §3.7 type;
/// the validity members and `n_unresolved` have REQ-REF-006's and REQ-REF-052's types; no member is `spread_t_end` or
/// CPU metadata; and the generated struct `s`, Rust `rust_src` and WGSL `wgsl_src` hold every member, by its struct
/// member or its accessor, and none of the non-members.
fn check_members(ledger: &Ledger, s: &Struct, rust_src: &str, wgsl_src: &str) {
    let es = entries(ledger);
    // The ledger is in layout order (§3.7's "Layout and §3.8 entries"), §3.7's tables in theirs: compared by name.
    let mut listed: Vec<(String, &str)> = es
        .iter()
        .map(|e| (e.name.to_owned(), section_type(e)))
        .collect();
    let mut section: Vec<(String, &str)> = payload::QUAD_REDUCTION
        .iter()
        .map(|m| (m.name.replace("[N]", ""), m.ty.unwrap_or("<none>")))
        .collect();
    listed.sort();
    section.sort();
    assert_eq!(listed, section, "the ledger's members differ from §3.7's");
    for (name, ty) in VALIDITY {
        assert!(
            listed.contains(&(name.to_owned(), ty)),
            "`{name}` is not a {ty} member (REQ-REF-006, REQ-REF-052)"
        );
    }
    let struct_names: Vec<&str> = s.members.iter().map(|m| m.name).collect();
    for name in NOT_MEMBERS {
        let found = es.iter().any(|e| e.name == name)
            || struct_names.contains(&name)
            || rust_src.contains(&format!("pub {name}:"))
            || rust_src.contains(&format!("qr_{name}("))
            || wgsl_src.contains(&format!("    {name}:"))
            || wgsl_src.contains(&format!("qr_{name}("));
        assert!(
            !found,
            "`{name}` is in the GPU struct (REQ-REF-007, REQ-REF-008)"
        );
    }
    for e in &es {
        let held = match e.location {
            Location::Packed { .. } => {
                rust_src.contains(&format!("pub fn qr_{}(w: u32)", e.name))
                    && wgsl_src.contains(&format!("fn qr_{}(w: u32)", e.name))
            }
            _ => {
                struct_names.contains(&e.name)
                    && rust_src.contains(&format!("    pub {}: ", e.name))
                    && wgsl_src.contains(&format!("    {}: ", e.name))
            }
        };
        assert!(held, "the generated struct does not hold `{}`", e.name);
    }
}

#[test]
fn quad_reduction_members_are_section_3_7() {
    check_members(
        &reduction::ledger(),
        &reduction::quad_reduction(),
        &checked_in(RUST_PATH),
        &checked_in(WGSL_PATH),
    );
}

negative_control!(
    quad_reduction_members_are_section_3_7,
    "a ledger with escape_time_min a u16 differs from §3.7",
    expected = "the ledger's members differ from §3.7's",
    {
        let mut l = reduction::ledger();
        let e = entry(&mut l, "escape_time_min");
        e.ty = Some(FieldType::UBits);
        e.range = Some(ledger::schema::Range::int(0, 65535));
        e.overflow = None;
        check_members(
            &l,
            &reduction::quad_reduction(),
            &checked_in(RUST_PATH),
            &checked_in(WGSL_PATH),
        );
    }
);

negative_control!(
    quad_reduction_members_cpu_metadata,
    "a generated struct with a `priority` member holds CPU metadata",
    expected = "`priority` is in the GPU struct",
    check_members(
        &reduction::ledger(),
        &reduction::quad_reduction(),
        &checked_in(RUST_PATH).replace(
            "    pub coherence: f32,",
            "    pub coherence: f32,\n    pub priority: f32,"
        ),
        &checked_in(WGSL_PATH),
    )
);

negative_control!(
    quad_reduction_members_missing_accessor,
    "a WGSL without `qr_level` does not hold `level`",
    expected = "the generated struct does not hold `level`",
    check_members(
        &reduction::ledger(),
        &reduction::quad_reduction(),
        &checked_in(RUST_PATH),
        &checked_in(WGSL_PATH).replace("fn qr_level(w: u32)", "fn qr_depth(w: u32)"),
    )
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-REF-006, R-418: with no copy escaped, `escape_time_min` holds +∞ and `escape_time_max` −∞, each its reduction's
// identity, as their entries' sentinels, tested by their bits in both languages; "no escape" reads `_min > _max`.

/// The two escape-time entries carry +∞ and −∞; the generated Rust declares their binary16 bits `0x7c00` and `0xfc00`
/// and tests each by its own bits only, at its own half of `qr_w7`; the stored pair reads `_min > _max`; and the WGSL
/// `wgsl_src` declares the same bits and reads the same halves.
fn check_escape_sentinels(ledger: &Ledger, wgsl_src: &str) {
    let es = entries(ledger);
    let sentinel = |name: &str| es.iter().find(|e| e.name == name).and_then(|e| e.sentinel);
    assert_eq!(
        (sentinel("escape_time_min"), sentinel("escape_time_max")),
        (Some(f64::INFINITY), Some(f64::NEG_INFINITY)),
        "the escape-time entries' sentinels are not +∞ and −∞ (R-418)"
    );
    assert_eq!(
        (
            QR_ESCAPE_TIME_MIN_SENTINEL_BITS,
            QR_ESCAPE_TIME_MAX_SENTINEL_BITS
        ),
        (0x7c00, 0xfc00),
        "the generated escape-time sentinels are not binary16 +∞ and −∞"
    );
    let (lo, hi) = (
        binary16(QR_ESCAPE_TIME_MIN_SENTINEL_BITS as u16),
        binary16(QR_ESCAPE_TIME_MAX_SENTINEL_BITS as u16),
    );
    assert!(lo > hi, "no escape does not read _min > _max: {lo} ≤ {hi}");
    for (half, min, max) in [
        (0x7c00, true, false),
        (0xfc00, false, true),
        (0x7bff, false, false),
        (0xfbff, false, false),
        (0x0000, false, false),
        (0x7e00, false, false),
    ] {
        assert_eq!(
            (
                qr_escape_time_min_is_sentinel(half),
                qr_escape_time_max_is_sentinel(half << 16)
            ),
            (min, max),
            "the escape-time sentinel tests at bits {half:#06x}"
        );
        assert!(
            !qr_escape_time_min_is_sentinel(half << 16) && !qr_escape_time_max_is_sentinel(half),
            "an escape-time sentinel test reads the other half of qr_w7 at {half:#06x}"
        );
    }
    for line in [
        "const QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 = 0x7c00u;",
        "const QR_ESCAPE_TIME_MAX_SENTINEL_BITS: u32 = 0xfc00u;",
        "fn qr_escape_time_min_is_sentinel(w: u32) -> bool { return extractBits(w, 0u, 16u) == QR_ESCAPE_TIME_MIN_SENTINEL_BITS; }",
        "fn qr_escape_time_max_is_sentinel(w: u32) -> bool { return extractBits(w, 16u, 16u) == QR_ESCAPE_TIME_MAX_SENTINEL_BITS; }",
    ] {
        assert!(wgsl_src.contains(line), "the WGSL does not declare `{line}`");
    }
}

#[test]
fn quad_reduction_members_escape_time_sentinels() {
    check_escape_sentinels(&reduction::ledger(), &checked_in(WGSL_PATH));
}

negative_control!(
    quad_reduction_members_escape_time_sentinels,
    "R-418's option (d), +∞ for both, is not escape_time_max's identity",
    expected = "the escape-time entries' sentinels are not +∞ and −∞",
    {
        let mut l = reduction::ledger();
        *entry(&mut l, "escape_time_max") = entry(&mut l, "escape_time_max")
            .clone()
            .sentinel(f64::INFINITY);
        check_escape_sentinels(&l, &checked_in(WGSL_PATH));
    }
);

negative_control!(
    quad_reduction_members_escape_time_sentinels_wgsl,
    "a WGSL escape_time_max sentinel of +∞'s bits is not −∞",
    expected = "the WGSL does not declare `const QR_ESCAPE_TIME_MAX_SENTINEL_BITS",
    check_escape_sentinels(
        &reduction::ledger(),
        &checked_in(WGSL_PATH).replace(
            "QR_ESCAPE_TIME_MAX_SENTINEL_BITS: u32 = 0xfc00u",
            "QR_ESCAPE_TIME_MAX_SENTINEL_BITS: u32 = 0x7c00u"
        )
    )
);

/// An f16 member's sentinel `value` generates as its exact binary16 bits `bits` in both languages, or, where binary16
/// does not hold it exactly (`None`), refuses to build, naming the member.
fn check_f16_sentinel(value: f64, bits: Option<&str>) {
    let mut l = reduction::ledger();
    *entry(&mut l, "escape_time_min") = entry(&mut l, "escape_time_min").clone().sentinel(value);
    let files = reduction::files(&l, &reduction::quad_reduction());
    let (rust_src, wgsl_src) = (&files[0].contents, &files[1].contents);
    match bits {
        Some(b) => {
            assert!(
                rust_src.contains(&format!(
                    "pub const QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 = {b};"
                )) && wgsl_src.contains(&format!(
                    "const QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 = {b}u;"
                )),
                "the sentinel {value:?} does not generate as {b}"
            );
            assert!(
                !rust_src.contains("compile_error!") && !wgsl_src.contains("const_assert false"),
                "the sentinel {value:?} refuses to build"
            );
        }
        None => assert!(
            rust_src.contains("compile_error!(\"`escape_time_min` has a sentinel")
                && wgsl_src.contains("const_assert false; // `escape_time_min` has a sentinel")
                && !rust_src.contains("QR_ESCAPE_TIME_MIN_SENTINEL_BITS"),
            "the sentinel {value:?}, which binary16 does not hold, builds"
        ),
    }
}

#[test]
fn quad_reduction_members_f16_sentinel_is_its_exact_binary16_bits() {
    for (value, bits) in [
        (f64::INFINITY, Some("0x7c00")),
        (f64::NEG_INFINITY, Some("0xfc00")),
        (1.0, Some("0x3c00")),
        (-2.0, Some("0xc000")),
        (0.333_251_953_125, Some("0x3555")),
        (65504.0, Some("0x7bff")),
        (2f64.powi(-24), Some("0x0001")),
        (2f64.powi(-14) - 2f64.powi(-24), Some("0x03ff")),
        (-0.0, Some("0x8000")),
        (0.0, Some("0x0000")),
        (0.1, None),
        (98304.0, None),
        (f64::NAN, None),
    ] {
        check_f16_sentinel(value, bits);
    }
}

negative_control!(
    quad_reduction_members_f16_sentinel_is_its_exact_binary16_bits,
    "0.1, which binary16 rounds to 0x2e66, is not held exactly",
    expected = "does not generate as 0x2e66",
    check_f16_sentinel(0.1, Some("0x2e66"))
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-PAY-077: the ledger is §3.7's layout table, and the generated layouts and accessors match it.

/// The rows of §3.7's "Layout and §3.8 entries" table in `doc`: member, location, type, scale, range, sentinel ·
/// overflow.
fn section_table(doc: &str) -> Vec<[String; 6]> {
    doc.lines()
        .skip_while(|l| *l != "#### Layout and §3.8 entries")
        .skip(1)
        .take_while(|l| !l.starts_with("#"))
        .filter_map(|l| {
            let cells: Vec<String> = l.split('|').map(|c| c.trim().to_owned()).collect();
            let name = cells
                .get(1)?
                .strip_prefix('`')?
                .strip_suffix('`')?
                .to_owned();
            Some([
                name,
                cells.get(2)?.clone(),
                cells.get(3)?.clone(),
                cells.get(4)?.clone(),
                cells.get(5)?.clone(),
                cells.get(6)?.clone(),
            ])
        })
        .collect()
}

fn type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::UBits => "u-bits".to_owned(),
        FieldType::F32 => "f32".to_owned(),
        FieldType::F16 => "f16".to_owned(),
        FieldType::F16Pair => "f16-pair".to_owned(),
        FieldType::Log16 => "log16".to_owned(),
        FieldType::Fixed16 => "fixed16".to_owned(),
        FieldType::Vector { component, k } => format!("vector({}, {k})", type_name(component)),
    }
}

/// An entry as the table writes it.
fn row(e: &Entry) -> [String; 6] {
    let location = match e.location {
        Location::Packed {
            word,
            offset,
            width,
        } => format!("({word}, {offset}, {width})"),
        Location::Scalar(k) => format!("scalar-index {k}"),
        Location::Derived { .. } => "derived".to_owned(),
    };
    let scale = match e.scale {
        Scale::Lin => "lin".to_owned(),
        Scale::Log => "log".to_owned(),
        Scale::Cyclic => "cyclic".to_owned(),
        Scale::Diverging => "diverging".to_owned(),
        Scale::Categorical(n) => format!("categorical({n})"),
        Scale::Flag => "flag".to_owned(),
    };
    let lo = match e.range.lo {
        Bound::Closed(x) => format!("[{x}"),
        Bound::Open(x) => format!("({x}"),
        Bound::Unbounded => "(−∞".to_owned(),
    };
    let hi = match e.range.hi {
        Bound::Closed(x) => format!("{x}]"),
        Bound::Open(x) => format!("{x})"),
        Bound::Unbounded => "∞)".to_owned(),
    };
    let sentinel = e.sentinel.map(|s| match s {
        f64::INFINITY => "sentinel +∞".to_owned(),
        f64::NEG_INFINITY => "sentinel −∞".to_owned(),
        _ => format!("sentinel {s}"),
    });
    let overflow = e.overflow.map(|o| match o {
        Overflow::Inf => "overflow inf".to_owned(),
        Overflow::Saturate => "overflow saturate".to_owned(),
    });
    let extra: Vec<String> = sentinel.into_iter().chain(overflow).collect();
    let extra = if extra.is_empty() {
        "—".to_owned()
    } else {
        extra.join(" · ")
    };
    [
        e.name.to_owned(),
        location,
        type_name(&e.ty),
        scale,
        format!("{lo}, {hi}"),
        extra,
    ]
}

/// The ledger's entries are `doc`'s §3.7 table, row by row, and every entry is `provenance: reduction` read by the
/// scheduler and the debug tooling, as the table's preamble says.
fn check_table(doc: &str, ledger: &Ledger) {
    let es = entries(ledger);
    let rows: Vec<[String; 6]> = es.iter().map(row).collect();
    assert_eq!(
        section_table(doc),
        rows,
        "the ledger differs from §3.7's layout table"
    );
    for e in &es {
        assert_eq!(
            (e.provenance, e.consumers.as_slice()),
            (
                ledger::schema::Provenance::Reduction,
                [
                    ledger::schema::Consumer::Scheduler,
                    ledger::schema::Consumer::Debug
                ]
                .as_slice()
            ),
            "`{}` is not a reduction read by the scheduler and the debug tooling",
            e.name
        );
    }
}

#[test]
fn quad_reduction_layout_ledger_is_the_section_3_7_table() {
    check_table(&generation_root(), &reduction::ledger());
}

negative_control!(
    quad_reduction_layout_ledger_is_the_section_3_7_table,
    "a table with alpha_area in qr_w3's low half differs from the ledger",
    expected = "the ledger differs from §3.7's layout table",
    check_table(
        &generation_root().replace(
            "| `alpha_area` | (qr_w3, 16, 16) |",
            "| `alpha_area` | (qr_w3, 0, 16) |"
        ),
        &reduction::ledger()
    )
);

/// One generated struct member: its name, its byte offset and its type as the language writes it.
type Laid = (String, u32, String);

/// The Rust struct as compiled: each member's offset by `offset_of!` and its type, and the struct's size.
fn rust_layout() -> (Vec<Laid>, usize) {
    let m = |name: &str, at: usize, ty: &str| (name.to_owned(), at as u32, ty.to_owned());
    (
        vec![
            m(
                "class_histogram",
                offset_of!(QuadReduction, class_histogram),
                "[u32; 32]",
            ),
            m("qr_w0", offset_of!(QuadReduction, qr_w0), "u32"),
            m("qr_w1", offset_of!(QuadReduction, qr_w1), "u32"),
            m("qr_w2", offset_of!(QuadReduction, qr_w2), "u32"),
            m("qr_w3", offset_of!(QuadReduction, qr_w3), "u32"),
            m("qr_w4", offset_of!(QuadReduction, qr_w4), "u32"),
            m("qr_w5", offset_of!(QuadReduction, qr_w5), "u32"),
            m("qr_w6", offset_of!(QuadReduction, qr_w6), "u32"),
            m("qr_w7", offset_of!(QuadReduction, qr_w7), "u32"),
            m("qr_w8", offset_of!(QuadReduction, qr_w8), "u32"),
            m("qr_w9", offset_of!(QuadReduction, qr_w9), "u32"),
            m(
                "running_mean_divergence",
                offset_of!(QuadReduction, running_mean_divergence),
                "f32",
            ),
            m(
                "first_divergence_t",
                offset_of!(QuadReduction, first_divergence_t),
                "f32",
            ),
            m("coherence", offset_of!(QuadReduction, coherence), "f32"),
        ],
        size_of::<QuadReduction>(),
    )
}

/// The WGSL struct `QuadReduction` in `source` as naga lays it out: each member's offset and type, and its size.
fn wgsl_layout(source: &str) -> (Vec<Laid>, u32) {
    let module = parse(source);
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("QuadReduction"))
        .expect("the WGSL declares QuadReduction");
    let TypeInner::Struct { members, span } = &ty.inner else {
        panic!("QuadReduction is not a struct")
    };
    let name_of = |h: naga::Handle<naga::Type>| match &module.types[h].inner {
        TypeInner::Scalar(Scalar {
            kind: ScalarKind::Uint,
            width: 4,
        }) => "u32".to_owned(),
        TypeInner::Scalar(Scalar {
            kind: ScalarKind::Float,
            width: 4,
        }) => "f32".to_owned(),
        TypeInner::Array {
            base,
            size: naga::ArraySize::Constant(n),
            ..
        } if matches!(
            module.types[*base].inner,
            TypeInner::Scalar(Scalar {
                kind: ScalarKind::Uint,
                width: 4
            })
        ) =>
        {
            format!("[u32; {n}]")
        }
        other => format!("{other:?}"),
    };
    let laid = members
        .iter()
        .map(|m| (m.name.clone().unwrap_or_default(), m.offset, name_of(m.ty)))
        .collect();
    (laid, *span)
}

/// The ledger's struct as the emitters lay it out: each member's offset and its storage's Rust type, and its size.
fn ledger_layout(s: &Struct) -> (Vec<Laid>, u32) {
    let (offsets, size) = rust::offsets(s);
    let laid = s
        .members
        .iter()
        .zip(offsets)
        .map(|(m, at)| (m.name.to_owned(), at, m.storage.rust()))
        .collect();
    (laid, size)
}

/// The generated Rust and WGSL structs lay out `s` member for member; each scalar-located entry of `ledger` is the
/// member at byte 4·slot, stored as its type; each packed word is one u32 member; and every member is one of these.
fn check_layouts(ledger: &Ledger, s: &Struct, wgsl_src: &str) {
    let (want, size) = ledger_layout(s);
    let (rust_members, rust_size) = rust_layout();
    assert_eq!(
        (&rust_members, rust_size),
        (&want, size as usize),
        "the generated Rust QuadReduction differs from the ledger's layout"
    );
    assert_eq!(
        wgsl_layout(wgsl_src),
        (want.clone(), size),
        "the generated WGSL QuadReduction differs from the ledger's layout"
    );
    let es = entries(ledger);
    for (m, &(ref name, at, _)) in s.members.iter().zip(&want) {
        let word = ledger.words.iter().find(|w| w.name == m.name);
        let scalar = es.iter().find(|e| e.name == m.name);
        let ok = match (word, scalar) {
            (Some(w), None) => w.bits == 32 && m.storage == Storage::U32,
            (None, Some(e)) => {
                let fits = match (&e.ty, m.storage) {
                    (FieldType::F32, Storage::F32) => true,
                    (FieldType::Vector { component, k }, Storage::U32Array(n)) => {
                        **component == FieldType::UBits && *k == n
                    }
                    _ => false,
                };
                fits && e.location == Location::Scalar(at / 4)
            }
            _ => false,
        };
        assert!(
            ok,
            "`QuadReduction.{name}` at byte {at} is not its ledger word or entry"
        );
    }
    for w in &ledger.words {
        assert!(
            s.members.iter().any(|m| m.name == w.name),
            "word `{}` is not a QuadReduction member",
            w.name
        );
    }
}

#[test]
fn quad_reduction_layout_rust_and_wgsl_match_the_ledger() {
    check_layouts(
        &reduction::ledger(),
        &reduction::quad_reduction(),
        &checked_in(WGSL_PATH),
    );
}

negative_control!(
    quad_reduction_layout_rust_and_wgsl_match_the_ledger,
    "a WGSL struct with first_divergence_t and coherence swapped differs from the ledger",
    expected = "the generated WGSL QuadReduction differs from the ledger's layout",
    check_layouts(
        &reduction::ledger(),
        &reduction::quad_reduction(),
        &checked_in(WGSL_PATH).replace(
            "    first_divergence_t: f32,\n    coherence: f32,",
            "    coherence: f32,\n    first_divergence_t: f32,"
        ),
    )
);

negative_control!(
    quad_reduction_layout_scalar_off_its_slot,
    "a ledger with coherence at slot 40 is off the struct's member at byte 176",
    expected = "`QuadReduction.coherence` at byte 176 is not its ledger word or entry",
    {
        let mut l = reduction::ledger();
        entry(&mut l, "coherence").location = Some(Location::Scalar(40));
        check_layouts(&l, &reduction::quad_reduction(), &checked_in(WGSL_PATH));
    }
);

negative_control!(
    quad_reduction_layout_word_not_a_member,
    "a ledger with an eleventh word the struct does not store",
    expected = "word `qr_w10` is not a QuadReduction member",
    {
        let mut l = reduction::ledger();
        let mut w = l.words[1].clone();
        w.name = "qr_w10";
        w.reserved = vec![ledger::schema::Span {
            offset: 0,
            width: 32,
        }];
        l.words.push(w);
        check_layouts(&l, &reduction::quad_reduction(), &checked_in(WGSL_PATH));
    }
);

/// A ledger the static check refuses gives files that fail to build, naming the field: a `compile_error!` and a
/// `const_assert false`; and the emitter writes nothing for a layout that is not the payload's.
fn check_refused_files(l: &Ledger, field: &str) {
    let files = reduction::files(l, &reduction::quad_reduction());
    assert_eq!(files.len(), 2, "the emitter's files");
    assert!(
        files[0].contents.starts_with("compile_error!(") && files[0].contents.contains(field),
        "the Rust file of a refused ledger builds: {}",
        files[0].contents
    );
    assert!(
        files[1].contents.starts_with("const_assert false; //")
            && files[1].contents.contains(field),
        "the WGSL file of a refused ledger builds: {}",
        files[1].contents
    );
    assert!(
        reduction::emit(&l.words, &entries(&reduction::ledger())).is_empty(),
        "the emitter writes QuadReduction for a layout that is not the payload's"
    );
}

#[test]
fn quad_reduction_layout_refused_ledger_fails_to_build() {
    let mut l = reduction::ledger();
    entry(&mut l, "level").location = Some(Location::Packed {
        word: "qr_w0",
        offset: 8,
        width: 7,
    });
    check_refused_files(&l, "level");
}

negative_control!(
    quad_reduction_layout_refused_ledger_fails_to_build,
    "the ledger as written generates, so its files build",
    expected = "the Rust file of a refused ledger builds",
    check_refused_files(&reduction::ledger(), "level")
);

/// The f32 value of the binary16 bits `h`, from IEEE 754's definition: sign, a 5-bit exponent biased by 15, a 10-bit
/// significand; subnormal at exponent 0, ±∞ and NaN at 31.
fn binary16(h: u16) -> f32 {
    let sign = if h & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exp = i32::from((h >> 10) & 0x1f);
    let man = f64::from(h & 0x3ff);
    let magnitude = match exp {
        0 => man * 2f64.powi(-24),
        31 if man == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1.0 + man / 1024.0) * 2f64.powi(exp - 15),
    };
    (sign * magnitude) as f32
}

/// A generated accessor, by kind: unsigned bits as a `u32`, or one binary16 value as f32.
#[derive(Clone, Copy)]
enum Accessor {
    Bits(fn(u32) -> u32),
    Half(fn(u32) -> f32),
}

/// The generated Rust accessors, by member.
fn rust_accessors() -> Vec<(&'static str, Accessor)> {
    use Accessor::{Bits, Half};
    vec![
        ("dominant_outcome", Bits(qr_dominant_outcome)),
        ("spread_winner", Bits(qr_spread_winner)),
        ("level", Bits(qr_level)),
        ("outcome_impurity", Half(qr_outcome_impurity)),
        ("terminated_fraction", Half(qr_terminated_fraction)),
        ("spread_shape", Half(qr_spread_shape)),
        ("spread_event", Half(qr_spread_event)),
        ("error_ratio", Half(qr_error_ratio)),
        ("roundtrip_error", Half(qr_roundtrip_error)),
        ("alpha_area", Half(qr_alpha_area)),
        ("alpha_energy", Half(qr_alpha_energy)),
        ("worst_energy_drift", Half(qr_worst_energy_drift)),
        ("n_unresolved", Bits(qr_n_unresolved)),
        ("suspect_fraction", Half(qr_suspect_fraction)),
        ("saturated_fraction", Half(qr_saturated_fraction)),
        ("valid_sample_count", Bits(qr_valid_sample_count)),
        ("escape_time_min", Half(qr_escape_time_min)),
        ("escape_time_max", Half(qr_escape_time_max)),
        ("retrograde_fraction", Half(qr_retrograde_fraction)),
        ("mean_orbit_count_spread", Half(qr_mean_orbit_count_spread)),
        ("n_seam", Bits(qr_n_seam)),
    ]
}

/// The packed members of `ledger`, each `(name, offset, width, is f16)`, in the ledger's order.
fn packed_members(ledger: &Ledger) -> Vec<(&'static str, u32, u32, bool)> {
    entries(ledger)
        .iter()
        .filter_map(|e| match e.location {
            Location::Packed { offset, width, .. } => {
                Some((e.name, offset, width, e.ty == FieldType::F16))
            }
            _ => None,
        })
        .collect()
}

/// The binary16 patterns the accessors are read at: zeros, the smallest subnormal and the largest, the smallest
/// normal, 1, a third, the finite extremes ±65504, ±∞, and −2.
const HALVES: [u16; 12] = [
    0x0000, 0x8000, 0x0001, 0x03ff, 0x0400, 0x3c00, 0x3555, 0x7bff, 0xfbff, 0x7c00, 0xfc00, 0xc000,
];

/// The word with `value` in bits `offset .. offset + width` and every other bit set, so an accessor that reads past
/// its bits reads ones.
fn word_with(offset: u32, width: u32, value: u32) -> u32 {
    let mask = (u32::MAX >> (32 - width)) << offset;
    !mask | ((value << offset) & mask)
}

/// Each generated Rust accessor of `accessors` reads its member's bits per `ledger`: unsigned bits as their value, an
/// f16 as its binary16 value widened to f32, at every value or pattern, with every other bit of the word set.
fn check_rust_accessors(ledger: &Ledger, accessors: &[(&str, Accessor)]) {
    let packed = packed_members(ledger);
    let names: Vec<&str> = accessors.iter().map(|a| a.0).collect();
    let want: Vec<&str> = packed.iter().map(|p| p.0).collect();
    assert_eq!(names, want, "the Rust accessors are not the packed members");
    for (&(name, offset, width, _), &(_, accessor)) in packed.iter().zip(accessors) {
        match accessor {
            Accessor::Bits(read) => {
                let top = u32::MAX >> (32 - width);
                for v in [0, 1, top / 2, top - 1, top] {
                    let got = read(word_with(offset, width, v));
                    assert_eq!(got, v, "Rust qr_{name} reads {got}, not {v}");
                }
            }
            Accessor::Half(read) => {
                for h in HALVES {
                    let got = read(word_with(offset, width, u32::from(h)));
                    let want = binary16(h);
                    assert_eq!(
                        got.to_bits(),
                        want.to_bits(),
                        "Rust qr_{name} reads {got} at {h:#06x}, not {want}"
                    );
                }
            }
        }
    }
}

#[test]
fn quad_reduction_layout_rust_accessors_read_the_ledger_bits() {
    check_rust_accessors(&reduction::ledger(), &rust_accessors());
}

negative_control!(
    quad_reduction_layout_rust_accessors_read_the_ledger_bits,
    "a ledger with error_ratio in qr_w2's low half is not where its accessor reads",
    expected = "Rust qr_spread_event reads",
    {
        let mut l = reduction::ledger();
        entry(&mut l, "spread_event").location = Some(Location::Packed {
            word: "qr_w2",
            offset: 16,
            width: 16,
        });
        entry(&mut l, "error_ratio").location = Some(Location::Packed {
            word: "qr_w2",
            offset: 0,
            width: 16,
        });
        check_rust_accessors(&l, &rust_accessors());
    }
);

/// The test kernel: for case `i`, the accessor of member `i % members` of the word `a[i]`, an f16's value by its bits.
fn accessor_kernel(packed: &[(&str, u32, u32, bool)]) -> String {
    let mut cases = String::new();
    for (j, &(name, _, _, half)) in packed.iter().enumerate() {
        let read = if half {
            format!("bitcast<u32>(qr_{name}(w))")
        } else {
            format!("qr_{name}(w)")
        };
        cases.push_str(&format!("        case {j}u: {{ out[i] = {read}; }}\n"));
    }
    format!(
        r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(64)
fn t_accessors(@builtin(global_invocation_id) id: vec3<u32>) {{
    let i = id.x;
    if i >= arrayLength(&a) {{ return; }}
    let w = a[i];
    switch i % {}u {{
{cases}        default: {{ out[i] = 0u; }}
    }}
}}
",
        packed.len()
    )
}

/// The generated WGSL accessors of `wgsl_src`, run on the GPU, read each word as the generated Rust accessors do: the
/// same unsigned value, and the same binary16 value as f32, bit for bit, at every pattern of [`HALVES`] in an f16's
/// bits and in the other half of its word.
fn check_wgsl_accessors(wgsl_src: &str) {
    let packed = packed_members(&reduction::ledger());
    let accessors = rust_accessors();
    let m = packed.len();
    let mut words = Vec::new();
    for (k, &h) in HALVES.iter().enumerate() {
        let other = u32::from(HALVES[(k + 5) % HALVES.len()]);
        for &(_, offset, width, _) in &packed {
            let mask = (u32::MAX >> (32 - width)) << offset;
            let background = other | (other << 16);
            words.push((background & !mask) | ((u32::from(h) << offset) & mask));
        }
    }
    let module = format!("{wgsl_src}\n{}", accessor_kernel(&packed));
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = gpu.run_wgsl(&module, "t_accessors", &[&words]);
    for (i, &w) in words.iter().enumerate() {
        let (name, accessor) = accessors[i % m];
        let want = match accessor {
            Accessor::Bits(read) => read(w),
            Accessor::Half(read) => read(w).to_bits(),
        };
        assert_eq!(
            got[i], want,
            "WGSL qr_{name}({w:#010x}) reads {:#010x}, the Rust accessor {want:#010x}",
            got[i]
        );
    }
}

#[test]
fn layout_static_f16_rust_and_wgsl_accessors_read_the_same_value() {
    check_wgsl_accessors(&checked_in(WGSL_PATH));
}

negative_control!(
    layout_static_f16_rust_and_wgsl_accessors_read_the_same_value,
    "a WGSL error_ratio that reads the word's low half reads another value than the Rust accessor",
    expected = "WGSL qr_error_ratio(",
    check_wgsl_accessors(&checked_in(WGSL_PATH).replace(
        "fn qr_error_ratio(w: u32) -> f32 { return unpack2x16float(extractBits(w, 16u, 16u)).x; }",
        "fn qr_error_ratio(w: u32) -> f32 { return unpack2x16float(w).x; }"
    ))
);

/// No generated WGSL in `sources` declares `enable f16` or holds an f16 value: its text has no `enable f16`, and naga's
/// module of it has no 16-bit float type (R-317).
fn check_no_f16(sources: &[(&str, String)]) {
    for (path, source) in sources {
        assert!(
            !source.contains("enable f16"),
            "{path} declares `enable f16` (R-317)"
        );
        let module = parse(source);
        for (_, ty) in module.types.iter() {
            let half = matches!(
                ty.inner,
                TypeInner::Scalar(Scalar {
                    kind: ScalarKind::Float,
                    width: 2
                }) | TypeInner::Vector {
                    scalar: Scalar {
                        kind: ScalarKind::Float,
                        width: 2
                    },
                    ..
                }
            );
            assert!(!half, "{path} holds an f16 value (R-317)");
        }
    }
}

#[test]
fn layout_static_f16_generated_wgsl_declares_no_f16() {
    check_no_f16(&[(WGSL_PATH, checked_in(WGSL_PATH))]);
}

negative_control!(
    layout_static_f16_generated_wgsl_declares_no_f16,
    "a WGSL that enables f16 and widens through an f16 value must fail",
    expected = "declares `enable f16`",
    check_no_f16(&[(WGSL_PATH, format!("enable f16;\n{}", checked_in(WGSL_PATH)))])
);

negative_control!(
    layout_static_f16_generated_wgsl_holds_an_f16_value,
    "a WGSL with an f16 constant, its `enable` spaced past the text check, holds an f16 value",
    expected = "holds an f16 value",
    check_no_f16(&[(
        WGSL_PATH,
        format!(
            "enable  f16;\n{}\nconst QR_HALF: f16 = 1.0h;\n",
            checked_in(WGSL_PATH)
        )
    )])
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-PAY-089: the size.

/// `size_of::<QuadReduction>()` and the generated `QUAD_REDUCTION_SIZE` are the aligned sum of the ledger's member
/// list `s`, as are naga's size of the WGSL struct and §3.7's stated size; and the bin count constant is the ledger's.
fn check_size(s: &Struct, wgsl_src: &str, doc: &str) {
    let sum: u32 = s.members.iter().map(|m| m.storage.size()).sum();
    let aligned = sum.next_multiple_of(s.align) as usize;
    assert_eq!(
        (size_of::<QuadReduction>(), QUAD_REDUCTION_SIZE),
        (aligned, aligned),
        "the Rust QuadReduction is not the aligned sum of its member list"
    );
    assert_eq!(
        wgsl_layout(wgsl_src).1 as usize,
        aligned,
        "the WGSL QuadReduction's size is not the Rust one"
    );
    assert!(
        doc.contains(&format!("**{aligned} B, aligned to {}**", s.align)),
        "§3.7 does not state the measured {aligned} B"
    );
    assert_eq!(
        CLASS_HISTOGRAM_BINS,
        reduction::bins() as usize,
        "the generated bin count is not the ledger's"
    );
    assert_eq!(
        QuadReduction::default().class_histogram.len(),
        CLASS_HISTOGRAM_BINS,
        "the Rust histogram does not hold one bin per code"
    );
}

#[test]
fn quad_reduction_size_is_the_aligned_member_list() {
    check_size(
        &reduction::quad_reduction(),
        &checked_in(WGSL_PATH),
        &generation_root(),
    );
    println!(
        "size_of::<QuadReduction>() = {} B",
        size_of::<QuadReduction>()
    );
}

negative_control!(
    quad_reduction_size_is_the_aligned_member_list,
    "a member list with one more f32 sums past the generated struct",
    expected = "the Rust QuadReduction is not the aligned sum of its member list",
    check_size(
        &{
            let mut s = reduction::quad_reduction();
            s.members.push(ledger::schema::Member {
                name: "extra",
                storage: Storage::F32,
            });
            s
        },
        &checked_in(WGSL_PATH),
        &generation_root()
    )
);

negative_control!(
    quad_reduction_size_wgsl_disagrees,
    "a WGSL struct with a 33-bin histogram is larger than the Rust one",
    expected = "the WGSL QuadReduction's size is not the Rust one",
    check_size(
        &reduction::quad_reduction(),
        &checked_in(WGSL_PATH).replace("array<u32, 32>", "array<u32, 33>"),
        &generation_root()
    )
);

// ---------------------------------------------------------------------------------------------------------------
// `first_divergence_t`'s sentinel (REQ-PAY-094): +∞, tested by its bits in both languages.

/// The Rust sentinel test holds at +∞'s bits only, and the WGSL declares the same bits.
fn check_sentinel(wgsl_src: &str) {
    assert_eq!(
        QR_FIRST_DIVERGENCE_T_SENTINEL_BITS,
        f32::INFINITY.to_bits(),
        "first_divergence_t's sentinel is not +∞"
    );
    for (v, is) in [
        (f32::INFINITY, true),
        (f32::MAX, false),
        (0.0, false),
        (f32::NEG_INFINITY, false),
        (f32::NAN, false),
    ] {
        assert_eq!(
            qr_first_divergence_t_is_sentinel(v),
            is,
            "qr_first_divergence_t_is_sentinel({v}) is not {is}"
        );
    }
    assert!(
        wgsl_src.contains("const QR_FIRST_DIVERGENCE_T_SENTINEL_BITS: u32 = 0x7f800000u;"),
        "the WGSL sentinel is not +∞'s bits"
    );
}

#[test]
fn quad_reduction_layout_first_divergence_t_sentinel_is_infinity() {
    check_sentinel(&checked_in(WGSL_PATH));
}

negative_control!(
    quad_reduction_layout_first_divergence_t_sentinel_is_infinity,
    "a WGSL sentinel of −1's bits is not +∞",
    expected = "the WGSL sentinel is not +∞'s bits",
    check_sentinel(&checked_in(WGSL_PATH).replace("0x7f800000u", "0xbf800000u"))
);

fn built_entries(l: &Ledger) -> Vec<Entry> {
    l.entries
        .iter()
        .map(|b| {
            b.build()
                .unwrap_or_else(|e| panic!("incomplete entry: {e:?}"))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// §3.7's "Layout and §3.8 entries" table, transcribed.

/// A member's location in the table.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Packed(&'static str, u32, u32),
    Scalar(u32),
}

/// The type column.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ty {
    UBits,
    F16,
    F32,
    VectorUBits(u32),
}

/// The "sentinel · overflow" column.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extra {
    None,
    Inf,
    Saturate,
    SentinelPosInf,
    /// "sentinel +∞ · overflow saturate".
    SentinelPosInfSaturate,
    /// "sentinel −∞ · overflow saturate".
    SentinelNegInfSaturate,
}

type Row = (&'static str, At, Ty, Scale, Bound, Bound, Extra);

const INF: f64 = f64::INFINITY;

fn table() -> Vec<Row> {
    use At::{Packed as P, Scalar as S};
    use Extra as X;
    use Scale::*;
    use Ty::*;
    let u32max = 4_294_967_295.0;
    vec![
        (
            "class_histogram",
            S(0),
            VectorUBits(32),
            Lin,
            Closed(0.0),
            Closed(u32max),
            X::None,
        ),
        (
            "dominant_outcome",
            P("qr_w0", 0, 5),
            UBits,
            Categorical(32),
            Closed(0.0),
            Closed(31.0),
            X::None,
        ),
        (
            "spread_winner",
            P("qr_w0", 5, 2),
            UBits,
            Categorical(2),
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "level",
            P("qr_w0", 8, 8),
            UBits,
            Lin,
            Closed(0.0),
            Closed(255.0),
            X::None,
        ),
        (
            "outcome_impurity",
            P("qr_w0", 16, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "terminated_fraction",
            P("qr_w1", 0, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "spread_shape",
            P("qr_w1", 16, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "spread_event",
            P("qr_w2", 0, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "error_ratio",
            P("qr_w2", 16, 16),
            F16,
            Log,
            Closed(0.0),
            Unbounded,
            X::Inf,
        ),
        (
            "roundtrip_error",
            P("qr_w3", 0, 16),
            F16,
            Log,
            Closed(0.0),
            Unbounded,
            X::Inf,
        ),
        (
            "alpha_area",
            P("qr_w3", 16, 16),
            F16,
            Diverging,
            Unbounded,
            Unbounded,
            X::Inf,
        ),
        (
            "alpha_energy",
            P("qr_w4", 0, 16),
            F16,
            Lin,
            Unbounded,
            Unbounded,
            X::Inf,
        ),
        (
            "worst_energy_drift",
            P("qr_w4", 16, 16),
            F16,
            Log,
            Closed(0.0),
            Unbounded,
            X::Inf,
        ),
        (
            "n_unresolved",
            P("qr_w5", 0, 16),
            UBits,
            Lin,
            Closed(0.0),
            Closed(65535.0),
            X::None,
        ),
        (
            "suspect_fraction",
            P("qr_w5", 16, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "saturated_fraction",
            P("qr_w6", 0, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "valid_sample_count",
            P("qr_w6", 16, 16),
            UBits,
            Lin,
            Closed(0.0),
            Closed(65535.0),
            X::None,
        ),
        (
            "escape_time_min",
            P("qr_w7", 0, 16),
            F16,
            Lin,
            Closed(0.0),
            Unbounded,
            X::SentinelPosInfSaturate,
        ),
        (
            "escape_time_max",
            P("qr_w7", 16, 16),
            F16,
            Lin,
            Closed(0.0),
            Unbounded,
            X::SentinelNegInfSaturate,
        ),
        (
            "retrograde_fraction",
            P("qr_w8", 0, 16),
            F16,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "mean_orbit_count_spread",
            P("qr_w8", 16, 16),
            F16,
            Lin,
            Closed(0.0),
            Unbounded,
            X::Saturate,
        ),
        (
            "n_seam",
            P("qr_w9", 0, 16),
            UBits,
            Lin,
            Closed(0.0),
            Closed(65535.0),
            X::None,
        ),
        (
            "running_mean_divergence",
            S(42),
            F32,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
        (
            "first_divergence_t",
            S(43),
            F32,
            Lin,
            Closed(0.0),
            Unbounded,
            X::SentinelPosInf,
        ),
        (
            "coherence",
            S(44),
            F32,
            Lin,
            Closed(0.0),
            Closed(1.0),
            X::None,
        ),
    ]
}

/// An entry as a row of the table, or why it can't be one.
fn as_row(e: &Entry) -> Row {
    let at = match e.location {
        Location::Packed {
            word,
            offset,
            width,
        } => At::Packed(word, offset, width),
        Location::Scalar(i) => At::Scalar(i),
        Location::Derived { .. } => panic!("`{}` is derived, not stored", e.name),
    };
    let ty = match &e.ty {
        FieldType::UBits => Ty::UBits,
        FieldType::F16 => Ty::F16,
        FieldType::F32 => Ty::F32,
        FieldType::Vector { component, k } if **component == FieldType::UBits => {
            Ty::VectorUBits(*k)
        }
        other => panic!("`{}` has type {other:?}, not one §3.7's table uses", e.name),
    };
    let extra = match (e.overflow, e.sentinel) {
        (None, None) => Extra::None,
        (Some(Overflow::Inf), None) => Extra::Inf,
        (Some(Overflow::Saturate), None) => Extra::Saturate,
        (None, Some(s)) if s.to_bits() == INF.to_bits() => Extra::SentinelPosInf,
        (Some(Overflow::Saturate), Some(s)) if s.to_bits() == INF.to_bits() => {
            Extra::SentinelPosInfSaturate
        }
        (Some(Overflow::Saturate), Some(s)) if s.to_bits() == (-INF).to_bits() => {
            Extra::SentinelNegInfSaturate
        }
        other => panic!(
            "`{}` has sentinel · overflow {other:?}, not one §3.7's table uses",
            e.name
        ),
    };
    (e.name, at, ty, e.scale, e.range.lo, e.range.hi, extra)
}

fn check_transcribed_table(l: &Ledger) {
    let es = built_entries(l);
    let got: Vec<Row> = es.iter().map(as_row).collect();
    let want = table();
    for w in &want {
        let g = got.iter().find(|g| g.0 == w.0);
        assert_eq!(g, Some(w), "the ledger's `{}` is not §3.7's row", w.0);
    }
    assert_eq!(
        got.len(),
        want.len(),
        "the ledger has members §3.7's table has not"
    );
    for e in &es {
        assert_eq!(
            e.provenance,
            Provenance::Reduction,
            "`{}` is not provenance: reduction",
            e.name
        );
        for c in [Consumer::Scheduler, Consumer::Debug] {
            assert!(
                e.consumers.contains(&c),
                "`{}` is not read by {c:?}",
                e.name
            );
        }
    }
    // The packed words: qr_w0 … qr_w9, 32 bits each, with only qr_w0's bit 7 and qr_w9's upper half reserved.
    let names: Vec<&str> = l.words.iter().map(|w| w.name).collect();
    assert_eq!(
        names,
        [
            "qr_w0", "qr_w1", "qr_w2", "qr_w3", "qr_w4", "qr_w5", "qr_w6", "qr_w7", "qr_w8",
            "qr_w9"
        ]
    );
    for w in &l.words {
        assert_eq!(w.bits, 32, "`{}` is not 32 bits", w.name);
        let want: Vec<Span> = match w.name {
            "qr_w0" => vec![Span {
                offset: 7,
                width: 1,
            }],
            "qr_w9" => vec![Span {
                offset: 16,
                width: 16,
            }],
            _ => vec![],
        };
        assert_eq!(
            w.reserved, want,
            "`{}` reserves other bits than §3.7's",
            w.name
        );
    }
}

#[test]
fn quad_reduction_layout_ledger_is_section_3_7_table() {
    check_transcribed_table(&reduction::ledger());
}

negative_control!(
    quad_reduction_layout_ledger_is_section_3_7_table,
    "a ledger with spread_winner at bits 6–7 is not §3.7's row",
    expected = "the ledger's `spread_winner` is not §3.7's row",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("spread_winner"))
            .unwrap();
        e.location = Some(Location::Packed {
            word: "qr_w0",
            offset: 6,
            width: 2,
        });
        check_transcribed_table(&l);
    }
);

negative_control!(
    quad_reduction_layout_sentinel_nan,
    "a first_divergence_t sentinel of NaN is not §3.7's +∞",
    expected = "`first_divergence_t` has sentinel · overflow",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("first_divergence_t"))
            .unwrap();
        *e = e.clone().sentinel(f64::NAN);
        check_transcribed_table(&l);
    }
);

negative_control!(
    quad_reduction_layout_escape_time_max_option_d,
    "an escape_time_max sentinel of +∞ is not §3.7's −∞ row",
    expected = "the ledger's `escape_time_max` is not §3.7's row",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("escape_time_max"))
            .unwrap();
        *e = e.clone().sentinel(f64::INFINITY);
        check_transcribed_table(&l);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// The validity members and n_unresolved, by type.

const VALIDITY_WIDTHS: [(&str, Ty, u32); 9] = [
    ("suspect_fraction", Ty::F16, 16),
    ("saturated_fraction", Ty::F16, 16),
    ("valid_sample_count", Ty::UBits, 16),
    ("coherence", Ty::F32, 32),
    ("escape_time_min", Ty::F16, 16),
    ("escape_time_max", Ty::F16, 16),
    ("retrograde_fraction", Ty::F16, 16),
    ("mean_orbit_count_spread", Ty::F16, 16),
    ("n_unresolved", Ty::UBits, 16),
];

fn check_validity(l: &Ledger, s: &ledger::schema::Struct) {
    let rows: Vec<Row> = built_entries(l).iter().map(as_row).collect();
    for (name, ty, bits) in VALIDITY_WIDTHS {
        let r = rows
            .iter()
            .find(|r| r.0 == name)
            .unwrap_or_else(|| panic!("no member `{name}`"));
        assert_eq!(r.2, ty, "`{name}` is not §3.7's type");
        match r.1 {
            At::Packed(_, _, w) => assert_eq!(w, bits, "`{name}` is {w} bits, not {bits}"),
            At::Scalar(_) => {
                assert_eq!(bits, 32, "`{name}` is a scalar slot, not {bits} bits");
                let m = s
                    .members
                    .iter()
                    .find(|m| m.name == name)
                    .unwrap_or_else(|| panic!("no struct member `{name}`"));
                assert_eq!(
                    m.storage,
                    ledger::schema::Storage::F32,
                    "`{name}` is not stored as f32"
                );
            }
        }
    }
}

#[test]
fn quad_reduction_members_validity_and_n_unresolved_types() {
    check_validity(&reduction::ledger(), &reduction::quad_reduction());
}

negative_control!(
    quad_reduction_members_validity_and_n_unresolved_types,
    "an n_unresolved 8 bits wide is not §3.7's u16",
    expected = "`n_unresolved` is 8 bits, not 16",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("n_unresolved"))
            .unwrap();
        e.location = Some(Location::Packed {
            word: "qr_w5",
            offset: 0,
            width: 8,
        });
        check_validity(&l, &reduction::quad_reduction());
    }
);

// ---------------------------------------------------------------------------------------------------------------
// Every f16 member's range lies within ±65504 or states its overflow.

fn check_f16_ranges(l: &Ledger) {
    for e in built_entries(l).iter().filter(|e| e.ty == FieldType::F16) {
        for end in [e.range.lo, e.range.hi] {
            match end {
                Closed(v) | Bound::Open(v) => {
                    assert!(
                        v.abs() <= 65504.0,
                        "`{}`'s range end {v} lies beyond ±65504",
                        e.name
                    )
                }
                Unbounded => assert!(
                    e.overflow.is_some(),
                    "`{}` has an unbounded end and states no overflow",
                    e.name
                ),
            }
        }
    }
}

#[test]
fn quad_reduction_f16_members_within_f16_or_overflow() {
    check_f16_ranges(&reduction::ledger());
}

negative_control!(
    quad_reduction_f16_members_within_f16_or_overflow,
    "an error_ratio unbounded above with no overflow",
    expected = "`error_ratio` has an unbounded end and states no overflow",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("error_ratio"))
            .unwrap();
        e.overflow = None;
        check_f16_ranges(&l);
    }
);

// ---------------------------------------------------------------------------------------------------------------
// Bin count and bin capacity.

/// `class ⊕ detail`'s width from the payload ledger: `state` must sit at bits 0–2 and `detail` at 3–4 (§3.1).
fn class_detail_width() -> u32 {
    let mut width = 0;
    for (name, want_offset, want_width) in [("state", 0, 3), ("detail", 3, 2)] {
        let e = ledger::payload::ledger()
            .entries
            .into_iter()
            .find(|e| e.name == Some(name))
            .unwrap_or_else(|| panic!("no payload entry `{name}`"));
        match e.location {
            Some(Location::Packed {
                offset, width: w, ..
            }) => {
                assert_eq!(
                    (offset, w),
                    (want_offset, want_width),
                    "`{name}` is not at §3.1's bits"
                );
                width += w;
            }
            other => panic!("`{name}` is at {other:?}"),
        }
    }
    width
}

/// The most copies a bin whose range ends at `hi` counts without wrapping is checked against each of `copies`.
fn check_bin_capacity(hi: Bound, copies: &[u64]) {
    let Closed(hi) = hi else {
        panic!("the bin's range has no closed greatest value")
    };
    for &n in copies {
        assert!(
            n as f64 <= hi,
            "a bin of greatest value {hi} cannot count {n} copies"
        );
    }
}

/// N² × (E+1) with N the samples per quad side and E+1 the copies per footprint.
fn copies(n: u64, e: u64) -> u64 {
    n * n * (e + 1)
}

#[test]
fn quad_reduction_histogram_capacity_bins_and_bound() {
    let width = class_detail_width();
    assert_eq!(width, 5, "class ⊕ detail is 5 bits (§3.1)");
    let rows: Vec<Row> = built_entries(&reduction::ledger())
        .iter()
        .map(as_row)
        .collect();
    let hist = rows
        .iter()
        .find(|r| r.0 == "class_histogram")
        .expect("class_histogram");
    assert_eq!(
        hist.2,
        Ty::VectorUBits(1 << width),
        "one bin per class ⊕ detail code"
    );
    assert_eq!(reduction::bins(), 32);
    // dominant_outcome holds a bin index: its range is every code.
    let dom = rows
        .iter()
        .find(|r| r.0 == "dominant_outcome")
        .expect("dominant_outcome");
    assert_eq!((dom.4, dom.5), (Closed(0.0), Closed(31.0)));
    // Each bin is a u32: the range ends at 2³² − 1, and the generated WGSL stores it as array<u32, 32>.
    assert_eq!(
        hist.5,
        Closed(4_294_967_295.0),
        "a bin's range is not a u32's"
    );
    assert_eq!(reduction::bin_capacity(), (1 << 32) - 1);
    check_bin_capacity(hist.5, &[copies(16, 15), copies(16, 1), (1 << 32) - 1]);
    assert_eq!(copies(16, 15), 4096);
    let module = parse(&checked_in(WGSL_PATH));
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("QuadReduction"))
        .unwrap();
    let TypeInner::Struct { members, .. } = &ty.inner else {
        panic!()
    };
    let m = members
        .iter()
        .find(|m| m.name.as_deref() == Some("class_histogram"))
        .unwrap();
    match &module.types[m.ty].inner {
        TypeInner::Array {
            base,
            size: ArraySize::Constant(n),
            ..
        } => {
            assert_eq!(n.get(), 32);
            assert_eq!(
                module.types[*base].inner,
                TypeInner::Scalar(Scalar {
                    kind: ScalarKind::Uint,
                    width: 4
                }),
                "a WGSL bin is not a u32"
            );
        }
        other => panic!("class_histogram is {other:?}"),
    }
    // §3.7 states the bound and that dispatch asserts it.
    let doc = checked_in("docs/design/principia_dd_generation_root.md");
    assert!(
        doc.contains("N² × (E+1) ≤ 2³² − 1"),
        "§3.7 does not state the bound"
    );
}

negative_control!(
    quad_reduction_histogram_capacity_bins_and_bound,
    "§3.7's former u8 bin cannot count Medium's 16² × 2 = 512 copies",
    expected = "a bin of greatest value 255 cannot count 512 copies",
    check_bin_capacity(Closed(255.0), &[copies(16, 1)])
);

// ---------------------------------------------------------------------------------------------------------------
// The generated WGSL struct.

/// §3.7's struct: member, byte offset, WGSL type.
const WGSL_STRUCT_LAYOUT: [(&str, u32, &str); 14] = [
    ("class_histogram", 0, "array<u32, 32>"),
    ("qr_w0", 128, "u32"),
    ("qr_w1", 132, "u32"),
    ("qr_w2", 136, "u32"),
    ("qr_w3", 140, "u32"),
    ("qr_w4", 144, "u32"),
    ("qr_w5", 148, "u32"),
    ("qr_w6", 152, "u32"),
    ("qr_w7", 156, "u32"),
    ("qr_w8", 160, "u32"),
    ("qr_w9", 164, "u32"),
    ("running_mean_divergence", 168, "f32"),
    ("first_divergence_t", 172, "f32"),
    ("coherence", 176, "f32"),
];

const WGSL_NOT_MEMBERS: [&str; 11] = [
    "spread_t_end",
    "priority",
    "cacheAge",
    "cache_age",
    "lifecycle",
    "computeCostMs",
    "compute_cost_ms",
    "gentime",
    "id",
    "running_max_divergence",
    "divergence_trend",
];

fn check_wgsl_struct(source: &str) {
    let module = parse(source);
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("QuadReduction"))
        .expect("the WGSL declares QuadReduction");
    let TypeInner::Struct { members, span } = &ty.inner else {
        panic!("not a struct")
    };
    let mut got = Vec::new();
    for m in members {
        let name = m.name.clone().unwrap_or_default();
        assert!(
            !WGSL_NOT_MEMBERS.contains(&name.as_str()),
            "`{name}` is a WGSL QuadReduction member"
        );
        let t = match &module.types[m.ty].inner {
            TypeInner::Scalar(Scalar {
                kind: ScalarKind::Uint,
                width: 4,
            }) => "u32".to_owned(),
            TypeInner::Scalar(Scalar {
                kind: ScalarKind::Float,
                width: 4,
            }) => "f32".to_owned(),
            TypeInner::Array {
                base,
                size: ArraySize::Constant(n),
                ..
            } if module.types[*base].inner
                == TypeInner::Scalar(Scalar {
                    kind: ScalarKind::Uint,
                    width: 4,
                }) =>
            {
                format!("array<u32, {n}>")
            }
            other => {
                panic!("`{name}` is {other:?}: not a fixed-size scalar or the fixed histogram")
            }
        };
        got.push((name, m.offset, t));
    }
    let want: Vec<(String, u32, String)> = WGSL_STRUCT_LAYOUT
        .iter()
        .map(|&(n, o, t)| (n.to_owned(), o, t.to_owned()))
        .collect();
    assert_eq!(got, want, "the WGSL QuadReduction is not §3.7's layout");
    assert_eq!(*span, 180, "the WGSL QuadReduction is {span} B, not 180");
    // The ledger names no excluded member either.
    for e in &reduction::ledger().entries {
        let n = e.name.unwrap_or_default();
        assert!(
            !WGSL_NOT_MEMBERS.contains(&n),
            "`{n}` is a ledger QuadReduction member"
        );
    }
}

#[test]
fn quad_reduction_size_wgsl_is_180_with_section_3_7_offsets() {
    check_wgsl_struct(&checked_in(WGSL_PATH));
    // §3.7 and the docs citing it give the measured size.
    for path in [
        "docs/design/principia_dd_generation_root.md",
        "docs/design/principia_systems_architecture.md",
        "docs/contracts/principia_render_contract.md",
        "docs/contracts/principia_canonical_spec.md",
    ] {
        let doc = checked_in(path);
        assert!(
            doc.contains("180 B"),
            "{path} does not state QuadReduction's 180 B"
        );
    }
}

negative_control!(
    quad_reduction_size_wgsl_is_180_with_section_3_7_offsets,
    "a WGSL struct with a spread_t_end member",
    expected = "`spread_t_end` is a WGSL QuadReduction member",
    check_wgsl_struct(&checked_in(WGSL_PATH).replace(
        "    coherence: f32,",
        "    coherence: f32,\n    spread_t_end: f32,"
    ))
);

negative_control!(
    quad_reduction_size_wgsl_runtime_array,
    "a WGSL histogram that grows with the sample count (a runtime-sized array) is not a fixed-size member",
    expected = "not a fixed-size scalar or the fixed histogram",
    check_wgsl_struct(
        &checked_in(WGSL_PATH)
            .replace("    class_histogram: array<u32, 32>,\n", "")
            .replace("    coherence: f32,", "    coherence: f32,\n    class_histogram: array<u32>,")
    )
);

negative_control!(
    quad_reduction_size_wgsl_u8_sized,
    "a WGSL histogram of 8 u32s (u8 bins packed four to a word) is the old 80 B struct",
    expected = "the WGSL QuadReduction is not §3.7's layout",
    check_wgsl_struct(&checked_in(WGSL_PATH).replace("array<u32, 32>", "array<u32, 8>"))
);

// ---------------------------------------------------------------------------------------------------------------
// No generated WGSL declares `enable f16` or an f16 value.

/// `source` without its `//` comments.
fn code(source: &str) -> String {
    source
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_no_f16_in_file(path: &str, source: &str) {
    let c = code(source);
    assert!(!c.contains("enable f16"), "{path} declares `enable f16`");
    let token = c
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|t| t == "f16" || t == "vec2h" || t == "vec3h" || t == "vec4h");
    assert!(!token, "{path} names an f16 type");
    let module = parse(source);
    for (_, t) in module.types.iter() {
        let half = |s: &Scalar| s.kind == ScalarKind::Float && s.width == 2;
        let bad = match &t.inner {
            TypeInner::Scalar(s) => half(s),
            TypeInner::Vector { scalar, .. } | TypeInner::Matrix { scalar, .. } => half(scalar),
            _ => false,
        };
        assert!(!bad, "{path} holds an f16 type {:?}", t.inner);
    }
}

#[test]
fn layout_static_f16_generated_wgsl_has_no_f16() {
    for path in [
        "crates/render/frag/generated/quad_reduction.wgsl",
        "crates/render/frag/generated/payload_unpack.wgsl",
    ] {
        check_no_f16_in_file(path, &checked_in(path));
    }
}

negative_control!(
    layout_static_f16_generated_wgsl_has_no_f16,
    "an accessor returning an f16 value names the f16 type",
    expected = "names an f16 type",
    check_no_f16_in_file(
        "quad_reduction.wgsl",
        &checked_in(WGSL_PATH).replace(
            "fn qr_error_ratio(w: u32) -> f32 { return unpack2x16float(extractBits(w, 16u, 16u)).x; }",
            "fn qr_error_ratio(w: u32) -> f32 { let h: f16 = f16(0.0); return unpack2x16float(extractBits(w, 16u, 16u)).x; }"
        )
    )
);

// ---------------------------------------------------------------------------------------------------------------
// On the GPU: the WGSL accessors read binary16 values whose bits are known, widened to f32,
// and unsigned members at §3.7's bits.

/// §3.7's packed members: name, offset, width, f16.
const PACKED: [(&str, u32, u32, bool); 21] = [
    ("dominant_outcome", 0, 5, false),
    ("spread_winner", 5, 2, false),
    ("level", 8, 8, false),
    ("outcome_impurity", 16, 16, true),
    ("terminated_fraction", 0, 16, true),
    ("spread_shape", 16, 16, true),
    ("spread_event", 0, 16, true),
    ("error_ratio", 16, 16, true),
    ("roundtrip_error", 0, 16, true),
    ("alpha_area", 16, 16, true),
    ("alpha_energy", 0, 16, true),
    ("worst_energy_drift", 16, 16, true),
    ("n_unresolved", 0, 16, false),
    ("suspect_fraction", 16, 16, true),
    ("saturated_fraction", 0, 16, true),
    ("valid_sample_count", 16, 16, false),
    ("escape_time_min", 0, 16, true),
    ("escape_time_max", 16, 16, true),
    ("retrograde_fraction", 0, 16, true),
    ("mean_orbit_count_spread", 16, 16, true),
    ("n_seam", 0, 16, false),
];

/// Normal binary16 values and infinities with their f32 bits (IEEE 754); subnormals and NaN are left out, as a GPU
/// may flush or canonicalise them.
const KNOWN_HALVES: [(u16, u32); 9] = [
    (0x0000, 0x0000_0000), // 0
    (0x3c00, 0x3f80_0000), // 1
    (0x3800, 0x3f00_0000), // 0.5
    (0xc000, 0xc000_0000), // −2
    (0x7bff, 0x477f_e000), // 65504
    (0xfbff, 0xc77f_e000), // −65504
    (0x7c00, 0x7f80_0000), // +∞
    (0x0400, 0x3880_0000), // 2⁻¹⁴
    (0x5a66, 0x434c_c000), // 204.75, §3.7's measured error_ratio 204.8 to binary16
];

fn kernel() -> String {
    let mut cases = String::new();
    for (j, &(name, _, _, half)) in PACKED.iter().enumerate() {
        let r = if half {
            format!("bitcast<u32>(qr_{name}(w))")
        } else {
            format!("qr_{name}(w)")
        };
        cases.push_str(&format!("        case {j}u: {{ out[i] = {r}; }}\n"));
    }
    format!(
        r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(64)
fn t_read(@builtin(global_invocation_id) id: vec3<u32>) {{
    let i = id.x;
    if i >= arrayLength(&a) {{ return; }}
    let w = a[i];
    switch i % {n}u {{
{cases}        default: {{ out[i] = 0xffffffffu; }}
    }}
}}
",
        n = PACKED.len()
    )
}

fn check_gpu(wgsl: &str) {
    let mut words = Vec::new();
    let mut want = Vec::new();
    for (k, &(h, f)) in KNOWN_HALVES.iter().enumerate() {
        let background = [0u32, u32::MAX, 0xa5a5_a5a5][k % 3];
        for &(_, offset, width, half) in &PACKED {
            let max = u32::MAX >> (32 - width);
            let v = if half {
                u32::from(h)
            } else {
                (0x9e37_79b9u32.rotate_left(k as u32)) & max
            };
            let mask = max << offset;
            words.push((background & !mask) | ((v << offset) & mask));
            want.push(if half { f } else { v });
        }
    }
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = gpu.run_wgsl(&format!("{wgsl}\n{}", kernel()), "t_read", &[&words]);
    for (i, (&g, &w)) in got.iter().zip(&want).enumerate() {
        let name = PACKED[i % PACKED.len()].0;
        assert_eq!(
            g, w,
            "WGSL qr_{name}({:#010x}) reads {g:#010x}, not {w:#010x}",
            words[i]
        );
    }
}

#[test]
fn layout_static_f16_wgsl_accessors_read_known_binary16() {
    check_gpu(&checked_in(WGSL_PATH));
}

negative_control!(
    layout_static_f16_wgsl_accessors_read_known_binary16,
    "a WGSL alpha_area reading the low half of qr_w3 reads roundtrip_error's bits",
    expected = "WGSL qr_alpha_area(",
    check_gpu(&checked_in(WGSL_PATH).replace(
        "fn qr_alpha_area(w: u32) -> f32 { return unpack2x16float(extractBits(w, 16u, 16u)).x; }",
        "fn qr_alpha_area(w: u32) -> f32 { return unpack2x16float(extractBits(w, 0u, 16u)).x; }"
    ))
);

// ---------------------------------------------------------------------------------------------------------------
// On the GPU: with no copy escaped, `qr_w7` holds binary16 +∞ (0x7c00) in its low half and −∞
// (0xfc00) in its high half. The generated WGSL accessors read them as f32 +∞ and −∞; each is its reduction's
// identity (min(+∞, t) = t, max(−∞, t) = t for every recorded time t, which saturation keeps finite); "no escape"
// reads `_min > _max`, and no word holding a recorded escape does; the generated sentinel tests fire on those bits
// only. The floats are compared on the CPU, from the bits the GPU returns: WGSL lets a shader assume no infinities,
// so no comparison of ±∞ is made in the shader.

/// binary16 `h`'s value by IEEE 754, written here from the definition, not the implementation's.
fn half_value(h: u16) -> f64 {
    let s = if h >> 15 == 1 { -1.0 } else { 1.0 };
    let e = i32::from((h >> 10) & 0x1f);
    let m = f64::from(h & 0x3ff);
    s * match (e, m == 0.0) {
        (0, _) => m * 2f64.powi(-24),
        (31, true) => f64::INFINITY,
        (31, false) => f64::NAN,
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    }
}

/// Recorded escape times as binary16 bits: 0, the smallest subnormal, 1, 204.75 and 65504 (an escape time past f16's
/// range, saturated). Each is finite and ≥ 0, in `[0, ∞)` (§3.7).
const ESCAPES: [u16; 5] = [0x0000, 0x0001, 0x3c00, 0x5a66, 0x7bff];

fn escape_kernel() -> &'static str {
    r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(64)
fn t_escape(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= arrayLength(&a) { return; }
    let w = a[i];
    switch i % 4u {
        case 0u: { out[i] = bitcast<u32>(qr_escape_time_min(w)); }
        case 1u: { out[i] = bitcast<u32>(qr_escape_time_max(w)); }
        case 2u: { out[i] = select(0u, 1u, qr_escape_time_min_is_sentinel(w)); }
        default: { out[i] = select(0u, 1u, qr_escape_time_max_is_sentinel(w)); }
    }
}
"
}

/// The no-escape word `none` and every word recording escapes (`_min` ≤ `_max`, both from [`ESCAPES`]) read through
/// the WGSL `wgsl` on the GPU, checked against the no-escape identities.
fn check_no_escape_gpu(wgsl: &str, none: u32) {
    let mut words = vec![none];
    for &lo in &ESCAPES {
        for &hi in &ESCAPES {
            if half_value(lo) <= half_value(hi) {
                words.push(u32::from(hi) << 16 | u32::from(lo));
            }
        }
    }
    let input: Vec<u32> = words.iter().flat_map(|&w| [w; 4]).collect();
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = gpu.run_wgsl(
        &format!("{wgsl}\n{}", escape_kernel()),
        "t_escape",
        &[&input],
    );
    for (k, &w) in words.iter().enumerate() {
        let r = &got[4 * k..4 * k + 4];
        let (min, max) = (f32::from_bits(r[0]), f32::from_bits(r[1]));
        let (min_s, max_s) = (r[2] == 1, r[3] == 1);
        if k == 0 {
            assert_eq!(
                (r[0], r[1]),
                (0x7f80_0000, 0xff80_0000),
                "no escape ({w:#010x}) does not read +∞ and −∞"
            );
            assert!(min > max, "no escape ({w:#010x}) does not read _min > _max");
            for &t in &ESCAPES {
                let t = half_value(t) as f32;
                assert_eq!(
                    (min.min(t).to_bits(), max.max(t).to_bits()),
                    (t.to_bits(), t.to_bits()),
                    "no escape's ({w:#010x}) pair is not the min and max reductions' identities at {t}"
                );
            }
            assert!(
                min_s && max_s,
                "no escape ({w:#010x}) is not each escape time's sentinel"
            );
        } else {
            let (lo, hi) = (half_value(w as u16), half_value((w >> 16) as u16));
            assert_eq!(
                (f64::from(min), f64::from(max)),
                (lo, hi),
                "WGSL reads {w:#010x}'s escape times as ({min}, {max})"
            );
            assert!(
                min <= max,
                "a recorded escape ({w:#010x}) reads _min > _max"
            );
            assert!(
                !min_s && !max_s,
                "a recorded escape ({w:#010x}) reads as an escape-time sentinel"
            );
        }
    }
}

/// The no-escape `qr_w7`: `_max`'s −∞ in the high half, `_min`'s +∞ in the low.
const NO_ESCAPE: u32 = 0xfc00_7c00;

#[test]
fn quad_reduction_members_no_escape_reads_identities_on_gpu() {
    check_no_escape_gpu(&checked_in(WGSL_PATH), NO_ESCAPE);
}

negative_control!(
    quad_reduction_members_no_escape_reads_identities_on_gpu,
    "+∞ in both halves is not escape_time_max's identity",
    expected = "does not read +∞ and −∞",
    check_no_escape_gpu(&checked_in(WGSL_PATH), 0x7c00_7c00)
);

negative_control!(
    quad_reduction_members_no_escape_sentinel_test_bits,
    "a WGSL escape_time_max sentinel test against +∞'s bits misses the no-escape word",
    expected = "is not each escape time's sentinel",
    check_no_escape_gpu(
        &checked_in(WGSL_PATH).replace(
            "const QR_ESCAPE_TIME_MAX_SENTINEL_BITS: u32 = 0xfc00u;",
            "const QR_ESCAPE_TIME_MAX_SENTINEL_BITS: u32 = 0x7c00u;"
        ),
        NO_ESCAPE
    )
);

negative_control!(
    quad_reduction_members_saturated_escape_is_no_sentinel,
    "a WGSL escape_time_min sentinel test that reads only the exponent takes a NaN or saturated pattern for no escape",
    expected = "reads as an escape-time sentinel",
    check_no_escape_gpu(
        &checked_in(WGSL_PATH).replace(
            "fn qr_escape_time_min_is_sentinel(w: u32) -> bool { return extractBits(w, 0u, 16u) == QR_ESCAPE_TIME_MIN_SENTINEL_BITS; }",
            "fn qr_escape_time_min_is_sentinel(w: u32) -> bool { return extractBits(w, 10u, 5u) >= 30u; }"
        ),
        NO_ESCAPE
    )
);

// ---------------------------------------------------------------------------------------------------------------
// An f16 member's sentinel is generated as its exact binary16 bits, in both languages, or the
// build is refused naming the member. Checked over binary16 patterns across the whole range, decoded by
// `half_value` above, not by the generator's own conversion.

/// The emitted sentinel constant of `escape_time_min` in `src` after `prefix`, parsed as a hex number.
fn emitted_bits(src: &str, prefix: &str) -> Option<u32> {
    let rest = &src[src.find(prefix)? + prefix.len()..];
    let hex = rest.trim_start().strip_prefix("0x")?;
    let digits: String = hex
        .chars()
        .take_while(|c| c.is_ascii_hexdigit() || *c == '_')
        .filter(|c| *c != '_')
        .collect();
    u32::from_str_radix(&digits, 16).ok()
}

/// `escape_time_min` given the sentinel `value` emits a constant that decodes to `value` exactly, the same in Rust and
/// WGSL, or, where no binary16 value equals it, a refusal in both naming the member.
fn check_sentinel_exact(value: f64) {
    let mut l = reduction::ledger();
    let e = l
        .entries
        .iter_mut()
        .find(|e| e.name == Some("escape_time_min"))
        .unwrap();
    *e = e.clone().sentinel(value);
    let files = reduction::files(&l, &reduction::quad_reduction());
    let rust = files
        .iter()
        .find(|f| f.path.extension() == Some("rs".as_ref()))
        .expect("a Rust file");
    let wgsl = files
        .iter()
        .find(|f| f.path.extension() == Some("wgsl".as_ref()))
        .expect("a WGSL file");
    let r = emitted_bits(&rust.contents, "QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 =");
    let w = emitted_bits(&wgsl.contents, "QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 =");
    // NaN is never held: storage holds no NaN sentinel.
    let held =
        !value.is_nan() && (0..=u16::MAX).any(|h| half_value(h).to_bits() == value.to_bits());
    if held {
        let r = r.unwrap_or_else(|| panic!("the sentinel {value:?} emits no Rust constant"));
        assert_eq!(
            Some(r),
            w,
            "Rust and WGSL emit different bits for {value:?}"
        );
        assert!(
            r <= 0xffff,
            "the sentinel {value:?} emits {r:#x}, wider than binary16"
        );
        assert_eq!(
            half_value(r as u16).to_bits(),
            value.to_bits(),
            "the sentinel {value:?} emits {r:#06x}, which is {}",
            half_value(r as u16)
        );
    } else {
        assert!(
            r.is_none()
                && w.is_none()
                && rust.contents.contains("compile_error!(\"`escape_time_min`")
                && wgsl.contents.contains("const_assert false; // `escape_time_min`"),
            "the sentinel {value:?}, which binary16 does not hold, is not refused naming the member"
        );
    }
}

#[test]
fn quad_reduction_members_f16_sentinel_exact_binary16() {
    // ±∞ (the no-escape pair), ±0, every 997th pattern across both signs (NaN patterns skipped: storage stores no NaN
    // sentinel), and values binary16 does not hold: one between two neighbours, one past 65504, one below 2⁻²⁴, NaN.
    let mut values = vec![f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0];
    values.extend(
        (0..=u16::MAX)
            .step_by(997)
            .map(half_value)
            .filter(|v| !v.is_nan()),
    );
    values.extend([1.0 + 2f64.powi(-11), 65520.0, 2f64.powi(-26), f64::NAN]);
    for v in values {
        check_sentinel_exact(v);
    }
}

negative_control!(
    quad_reduction_members_f16_sentinel_exact_binary16,
    "a generator writing the f32 bits' top half (0x3f80 for 1.0, not binary16's 0x3c00) is caught",
    expected = "emits 0x3f80",
    {
        let mut l = reduction::ledger();
        let e = l
            .entries
            .iter_mut()
            .find(|e| e.name == Some("escape_time_min"))
            .unwrap();
        *e = e.clone().sentinel(1.0);
        let files = reduction::files(&l, &reduction::quad_reduction());
        let rust = files
            .iter()
            .find(|f| f.path.extension() == Some("rs".as_ref()))
            .unwrap();
        let wrong = rust.contents.replace(
            "QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 = 0x3c00",
            "QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 = 0x3f80",
        );
        let r = emitted_bits(&wrong, "QR_ESCAPE_TIME_MIN_SENTINEL_BITS: u32 =").unwrap();
        assert_eq!(
            half_value(r as u16).to_bits(),
            1f64.to_bits(),
            "the sentinel 1.0 emits {r:#06x}, which is {}",
            half_value(r as u16)
        );
    }
);

/// The `state` names by code, from the payload doc's `sample_descriptor` table ("0 escape · 1 bounded · …").
fn state_names() -> Vec<String> {
    let doc = checked_in("docs/design/principia_dd_simstate_payload.md");
    let row = doc
        .lines()
        .find(|l| l.starts_with("| `state` | 0–2 |"))
        .expect("the payload doc's `state` row");
    let list = row
        .split("mutually-exclusive**:")
        .nth(1)
        .and_then(|s| s.split('.').next())
        .expect("the `state` code list");
    let mut names = Vec::new();
    for (k, item) in list.split('·').enumerate() {
        let mut it = item.split_whitespace();
        let code: usize = it.next().unwrap().parse().unwrap();
        assert_eq!(code, k, "state codes out of order in the payload doc");
        names.push(it.next().unwrap().to_owned());
    }
    assert_eq!(names.len(), 6, "the payload doc names six states");
    names
}

/// Per `state` code 0–7, whether payload §2 gives `detail` a meaning, from its "meaningful only for `state ∈ {…}`".
fn detail_read_from_doc() -> [bool; 8] {
    let doc = checked_in("docs/design/principia_dd_simstate_payload.md");
    let set = doc
        .split("is meaningful only for `state ∈ {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .expect("the payload doc's `detail` meaning rule");
    let names = state_names();
    let mut read = [false; 8];
    for n in set.split(',').map(str::trim) {
        let k = names
            .iter()
            .position(|s| s == n)
            .unwrap_or_else(|| panic!("`{n}` is not a payload state"));
        read[k] = true;
    }
    read
}

/// The doc's bin index of a copy with `state` and `detail`.
fn want_bin(read: &[bool; 8], state: u32, detail: u32) -> u32 {
    if read[state as usize] {
        state | detail << 3
    } else {
        state
    }
}

fn check_rust_bin(bin: fn(u32, u32) -> u32) {
    let read = detail_read_from_doc();
    assert_eq!(
        read,
        [true, false, true, false, true, true, false, false],
        "the payload doc's detail-reading states moved; this test's derivation needs a look"
    );
    for state in 0..8u32 {
        for detail in 0..4u32 {
            let (got, want) = (bin(state, detail), want_bin(&read, state, detail));
            assert_eq!(
                got, want,
                "bin({state}, {detail}) is {got}, the doc gives {want}"
            );
        }
    }

    // A histogram over every 5-bit code, one copy each.
    let mut bins = [0u32; 32];
    for code in 0..32u32 {
        bins[bin(code & 7, code >> 3) as usize] += 1;
    }
    assert_eq!(
        bins.iter().sum::<u32>(),
        32,
        "the bins do not sum to the copy count"
    );
    for state in 0..8u32 {
        for d in 1..4u32 {
            if !read[state as usize] {
                assert_eq!(
                    bins[(state | d << 3) as usize],
                    0,
                    "bin of state {state} with detail {d} is reached, though the state does not read detail"
                );
            }
        }
    }
    for reserved in [6usize, 7] {
        assert_eq!(
            bins[reserved], 4,
            "reserved state {reserved} is not counted in a bin of its own"
        );
    }

    // A quad bounded everywhere, its copies' stray detail bits spread over 0–3.
    let mut bounded = [0u32; 32];
    for copy in 0..512u32 {
        bounded[bin(1, copy % 4) as usize] += 1;
    }
    let (dominant, &max) = bounded
        .iter()
        .enumerate()
        .max_by_key(|&(k, v)| (*v, std::cmp::Reverse(k)))
        .unwrap();
    let impurity = 1.0 - f64::from(max) / 512.0;
    assert_eq!(
        (dominant, impurity),
        (1, 0.0),
        "a quad bounded everywhere reads dominant {dominant}, impurity {impurity}"
    );
}

#[test]
fn quad_reduction_bin_index_rust_is_payload_rule() {
    check_rust_bin(generated::qr_class_histogram_bin);
}

negative_control!(
    quad_reduction_bin_index_rust_is_payload_rule,
    "the raw 5-bit code splits a bounded quad by its stray detail bits",
    expected = "bin(1, 1) is 9, the doc gives 1",
    check_rust_bin(|s, d| s | d << 3)
);

negative_control!(
    quad_reduction_bin_index_reserved_reads_detail,
    "an index that reads detail in the reserved states 6 and 7 is not the doc's",
    expected = "bin(6, 1) is 14, the doc gives 6",
    check_rust_bin(|s, d| if s == 1 || s == 3 { s } else { s | d << 3 })
);

negative_control!(
    quad_reduction_bin_index_escape_drops_detail,
    "an index that drops escape's body id merges the escape classes",
    expected = "bin(0, 1) is 0, the doc gives 8",
    check_rust_bin(|s, d| if s == 2 || s == 4 || s == 5 {
        s | d << 3
    } else {
        s
    })
);

/// The test kernel: the generated WGSL bin index of the code `a[i]`, `state` in bits 0–2 and `detail` in 3–4.
const CODE_BIN_KERNEL: &str = r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(64)
fn t_code_bin(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= arrayLength(&a) { return; }
    out[i] = qr_class_histogram_bin(a[i] & 7u, (a[i] >> 3u) & 3u);
}
";

fn check_wgsl_bin(wgsl: &str) {
    let read = detail_read_from_doc();
    let codes: Vec<u32> = (0..32).collect();
    let gpu = GpuHarness::new().expect("a GPU device");
    let got = gpu.run_wgsl(
        &format!("{wgsl}\n{CODE_BIN_KERNEL}"),
        "t_code_bin",
        &[&codes],
    );
    assert_eq!(got.len(), codes.len());
    for (&c, &g) in codes.iter().zip(&got) {
        let want = want_bin(&read, c & 7, c >> 3);
        assert_eq!(g, want, "WGSL bin of code {c} is {g}, the doc gives {want}");
    }
}

#[test]
fn quad_reduction_bin_index_wgsl_is_payload_rule() {
    check_wgsl_bin(&checked_in(WGSL_PATH));
}

negative_control!(
    quad_reduction_bin_index_wgsl_is_payload_rule,
    "a WGSL index that also reads running's detail is not the doc's",
    expected = "WGSL bin of code 11 is 11, the doc gives 3",
    check_wgsl_bin(&{
        let src = checked_in(WGSL_PATH);
        let at = src
            .find("let d = select(0u, detail, ")
            .expect("the WGSL bin index's select");
        let (head, tail) = src.split_at(at + "let d = select(0u, detail, ".len());
        format!("{head}state == 3u || {tail}")
    })
);

fn check_doc_rule(doc: &str) {
    let rule = doc
        .split("**A copy's bin index is `state | d << 3`, where `d` is")
        .nth(1)
        .expect("§3.7 does not state the bin index");
    let sentence = rule.split("**").next().unwrap();
    for s in ["escape", "collision", "sim_failed", "decode_failed"] {
        assert!(
            sentence.contains(s),
            "§3.7's bin-index rule does not name `{s}`"
        );
    }
    for s in ["bounded", "running"] {
        assert!(
            !sentence.contains(s),
            "§3.7's bin-index rule names `{s}` among the detail-reading states"
        );
    }
    assert!(
        sentence.contains("0 in"),
        "§3.7's bin-index rule does not give d = 0 elsewhere"
    );
}

#[test]
fn quad_reduction_bin_index_doc_states_rule() {
    check_doc_rule(&checked_in("docs/design/principia_dd_generation_root.md"));
}

negative_control!(
    quad_reduction_bin_index_doc_states_rule,
    "a §3.7 whose bin count reads the raw code states no bin-index rule",
    expected = "§3.7 does not state the bin index",
    check_doc_rule("the code `state | detail << 3` that `dominant_outcome` holds")
);
