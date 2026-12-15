//! The synthetic payload harness's CPU side (TASK-M1-06; debug tooling plan step 0b): the bytes it uploads are the
//! generated structs' layouts, member for member at the ledger's offsets, and its setters write through the generated
//! pack routines, so the generated accessors read back what was set (REQ-TOOL-014). Each test registers its negative
//! control (R-176).

use engine::synthetic::{ic_words, simstate_base_words, simstate_words, Synthetic, QUAD_WORDS};
use kernel::payload::{
    fgw_reduced_length, pa_d_min, pa_d_min_is_unset, pb_dE_max, sd_detail, sd_dmin_pair,
    sd_saturated, sd_state, tm_t_dmin_step, tm_t_end_step, ICDescriptor, SimStateFTLE,
    STATE_RUNNING,
};
use ledger::gen::rust::offsets;
use ledger::quad::RENDER_QUAD;
use ledger::schema::Struct;
use render::raster::Grid;
use validation::negative_control;

fn grid() -> Grid {
    Grid::new([2, 1], 2, 1, 1).expect("the test grid")
}

fn ledger_struct(name: &str) -> Struct {
    ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the ledger has no `{name}`"))
}

/// Every member of `SimStateFTLE` set to its own marker: the k-th f32 component `k + 1`, the u32s and u16s distinct
/// bit patterns.
fn marked_simstate() -> SimStateFTLE {
    let mut k = 0.0f32;
    let mut next = || {
        k += 1.0;
        k
    };
    let mut group = || [[next(), next()], [next(), next()], [next(), next()]];
    SimStateFTLE {
        r: group(),
        p: group(),
        r_sh: group(),
        p_sh: group(),
        S: 25.0,
        theta: 26.0,
        mean_y: 27.0,
        C_ty: 28.0,
        E_0: 29.0,
        Lz_0: 30.0,
        packed_a: 0xa1a1_a1a1,
        packed_b: 0xb2b2_b2b2,
        times: 0xc3c3_c3c3,
        total_substeps: 0xd4d4_d4d4,
        // the budget word and the regularised drift (payload §1; TASK-M3-41): a marker each
        budget_bits: 0xf6f6_f6f6,
        dE_reg: 0xa7a7_a7a7,
        closure_min: 35.0,
        closure_step: 0x1234,
        _reserved: 0x5678,
        coll_floor_bits: 0xe5e5_e5e5,
        // the escape rule's lagged n̂ register, three Reals where the 4 B `_pad` stood (TASK-M3-12): a marker each
        _nhat_lag_0: 36.0,
        _nhat_lag_1: 37.0,
        _nhat_lag_2: 38.0,
        // the re-boot's two registers (payload §1, "Payload purity"; TASK-M3-21): a marker each
        _dmin_d2: 0xc8c8_c8c8,
        _march_bits: 0xd9d9_d9d9,
        ..SimStateFTLE::default()
    }
}

/// The marker [`marked_simstate`] gives `member`'s first word.
fn simstate_marker(member: &str) -> u32 {
    match member {
        "r" => 1.0f32.to_bits(),
        "p" => 7.0f32.to_bits(),
        "r_sh" => 13.0f32.to_bits(),
        "p_sh" => 19.0f32.to_bits(),
        "S" => 25.0f32.to_bits(),
        "theta" => 26.0f32.to_bits(),
        "mean_y" => 27.0f32.to_bits(),
        "C_ty" => 28.0f32.to_bits(),
        "E_0" => 29.0f32.to_bits(),
        "Lz_0" => 30.0f32.to_bits(),
        "packed_a" => 0xa1a1_a1a1,
        "packed_b" => 0xb2b2_b2b2,
        "times" => 0xc3c3_c3c3,
        "total_substeps" => 0xd4d4_d4d4,
        "budget_bits" => 0xf6f6_f6f6,
        "dE_reg" => 0xa7a7_a7a7,
        "closure_min" => 35.0f32.to_bits(),
        "closure_step" => 0x1234,
        "_reserved" => 0x5678,
        "coll_floor_bits" => 0xe5e5_e5e5,
        "_nhat_lag_0" => 36.0f32.to_bits(),
        "_nhat_lag_1" => 37.0f32.to_bits(),
        "_nhat_lag_2" => 38.0f32.to_bits(),
        "_dmin_d2" => 0xc8c8_c8c8,
        "_march_bits" => 0xd9d9_d9d9,
        other => panic!("no marker for `{other}`"),
    }
}

/// `words`, the bytes a struct uploads as, hold each of the ledger struct `s`'s members at its offset, read by
/// `marker`, and are its size.
fn check_layout(s: &Struct, words: &[u32], marker: impl Fn(&str) -> u32) {
    let (offs, size) = offsets(s);
    assert_eq!(
        words.len() as u32 * 4,
        size,
        "the uploaded `{}` is not the ledger's size",
        s.name
    );
    for (m, &at) in s.members.iter().zip(&offs) {
        // `ICDescriptor`'s declared padding holds no value to find
        if m.name == "_pad" {
            continue;
        }
        let word = words[at as usize / 4];
        let got = if at % 4 == 2 {
            word >> 16
        } else if m.storage == ledger::schema::Storage::U16 {
            word & 0xffff
        } else {
            word
        };
        assert_eq!(
            got,
            marker(m.name),
            "the uploaded `{}.{}` is not at the ledger's offset {at}",
            s.name,
            m.name
        );
    }
}

#[test]
fn synthetic_bytes_match_the_generated_simstate_layout() {
    check_layout(
        &ledger_struct("SimStateFTLE"),
        &simstate_words(&marked_simstate()),
        simstate_marker,
    );
}

negative_control!(
    synthetic_bytes_match_the_generated_simstate_layout,
    "words with S and theta swapped are off the ledger's offsets",
    expected = "is not at the ledger's offset",
    {
        let mut w = simstate_words(&marked_simstate());
        w.swap(24, 25);
        check_layout(&ledger_struct("SimStateFTLE"), &w, simstate_marker)
    }
);

/// The no-FTLE tier's stored variant (lowering Part 3a; TASK-M1-19): `SimStateBase`, the sample less its shadow.
#[test]
fn synthetic_base_bytes_match_the_generated_base_layout() {
    check_layout(
        &ledger_struct("SimStateBase"),
        &simstate_base_words(&marked_simstate()),
        simstate_marker,
    );
}

negative_control!(
    synthetic_base_bytes_match_the_generated_base_layout,
    "the full tier's words, shadow and all, read as SimStateBase",
    expected = "the uploaded `SimStateBase` is not the ledger's size",
    check_layout(
        &ledger_struct("SimStateBase"),
        &simstate_words(&marked_simstate()),
        simstate_marker,
    )
);

/// Checks that `set`'s `SimState` bytes at the tier with FTLE `has_ftle` are each sample's `words`, in sample order.
fn check_tier_bytes(set: &Synthetic, has_ftle: bool, words: fn(&SimStateFTLE) -> Vec<u32>) {
    let want: Vec<u8> = (0..set.grid().sample_count())
        .flat_map(|i| words(set.simstate(i)))
        .flat_map(u32::to_le_bytes)
        .collect();
    assert!(
        set.bytes_at(has_ftle).simstate == want,
        "bytes_at({has_ftle}) is not each sample's words in its tier's variant"
    );
}

#[test]
fn synthetic_bytes_at_each_tier_are_its_variant() {
    let mut set = Synthetic::flat(grid(), 0);
    set.sample(1).theta(2.5).total_substeps(9);
    check_tier_bytes(&set, true, simstate_words);
    check_tier_bytes(&set, false, simstate_base_words);
    assert!(
        set.bytes() == set.bytes_at(true),
        "bytes() is not the full tier's"
    );
}

negative_control!(
    synthetic_bytes_at_each_tier_are_its_variant,
    "the no-FTLE tier's bytes expected in the full tier's variant",
    expected = "bytes_at(false) is not each sample's words",
    check_tier_bytes(&Synthetic::flat(grid(), 0), false, simstate_words)
);

fn marked_ic() -> ICDescriptor {
    ICDescriptor {
        m0: 1.0,
        m1: 2.0,
        m2: 3.0,
        q_mass: 4.0,
        rho_mag: 5.0,
        lambda_mag: 6.0,
        rho_ratio: 7.0,
        rho_angle: 8.0,
        K_0: 9.0,
        V_0: 10.0,
        virial_ratio: 11.0,
        r_min_pair_0: 12.0,
        ..ICDescriptor::default()
    }
}

fn ic_marker(member: &str) -> u32 {
    let order = [
        "m0",
        "m1",
        "m2",
        "q_mass",
        "rho_mag",
        "lambda_mag",
        "rho_ratio",
        "rho_angle",
        "K_0",
        "V_0",
        "virial_ratio",
        "r_min_pair_0",
    ];
    let k = order
        .iter()
        .position(|n| *n == member)
        .unwrap_or_else(|| panic!("no marker for `{member}`"));
    (k as f32 + 1.0).to_bits()
}

#[test]
fn synthetic_bytes_match_the_generated_ic_layout() {
    check_layout(
        &ledger_struct("ICDescriptor"),
        &ic_words(&marked_ic()),
        ic_marker,
    );
}

negative_control!(
    synthetic_bytes_match_the_generated_ic_layout,
    "words with K_0 and V_0 swapped are off the ledger's offsets",
    expected = "is not at the ledger's offset",
    {
        let mut w = ic_words(&marked_ic());
        w.swap(8, 9);
        check_layout(&ledger_struct("ICDescriptor"), &w, ic_marker)
    }
);

/// A quad set member by member through its named setters, each to its slot's index plus one (as bits for an f32).
fn marked_quad(set: &mut Synthetic) {
    for (k, f) in RENDER_QUAD.iter().enumerate() {
        let mut q = set.quad(1);
        let done = match f.storage {
            ledger::schema::Storage::F32 => q.f32(f.name, k as f32 + 1.0).map(|_| ()),
            _ => q.u32(f.name, k as u32 + 1).map(|_| ()),
        };
        done.unwrap_or_else(|e| panic!("{e}"));
    }
}

fn quad_marker(member: &str) -> u32 {
    let k = RENDER_QUAD
        .iter()
        .position(|f| f.name == member)
        .unwrap_or_else(|| panic!("no marker for `{member}`"));
    match RENDER_QUAD[k].storage {
        ledger::schema::Storage::F32 => (k as f32 + 1.0).to_bits(),
        _ => k as u32 + 1,
    }
}

#[test]
fn synthetic_bytes_match_the_generated_quad_layout() {
    let mut set = Synthetic::flat(grid(), 4);
    marked_quad(&mut set);
    let bytes = set.bytes();
    assert_eq!(bytes.quad.len(), 2 * QUAD_WORDS * 4, "two quads' bytes");
    let words: Vec<u32> = bytes.quad[QUAD_WORDS * 4..]
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    check_layout(&ledger::quad::render_quad(), &words, quad_marker);
    assert_eq!(
        set.quad_words(0)[0],
        4,
        "the flat layout's quad 0 is not at depth 4"
    );
    let err = set.quad(0).f32("quad_depth", 1.0).err();
    assert!(
        err.is_some(),
        "an f32 written to the u32 quad_depth was accepted"
    );
}

negative_control!(
    synthetic_bytes_match_the_generated_quad_layout,
    "the quad's words with two members swapped are off the ledger's offsets",
    expected = "is not at the ledger's offset",
    {
        let mut set = Synthetic::flat(grid(), 4);
        marked_quad(&mut set);
        let mut w = set.quad_words(1);
        w.swap(0, 1);
        check_layout(&ledger::quad::render_quad(), &w, quad_marker)
    }
);

/// Sample 2 set through every setter reads back, through the generated accessors, as it was set; `fresh` is a sample
/// left at the flat layout's defaults.
fn check_setters(set: &Synthetic, fresh: u32) {
    let s = set.simstate(2);
    let a = s.packed_a;
    assert_eq!(
        (sd_state(a), sd_detail(a), sd_saturated(a), sd_dmin_pair(a)),
        (2, 1, true, 0),
        "the descriptor does not read back as set"
    );
    assert_eq!(pa_d_min(a), 0.5, "d_min does not read back as set");
    assert_eq!(
        pb_dE_max(s.packed_b),
        0.25,
        "dE_max does not read back as set"
    );
    assert_eq!(
        (tm_t_end_step(s.times), tm_t_dmin_step(s.times)),
        (700, 300),
        "times do not read back as set"
    );
    assert_eq!(
        fgw_reduced_length(set.word(2)),
        5,
        "the word's length does not read back as set"
    );
    let f = set.simstate(fresh).packed_a;
    assert!(
        sd_state(f) == STATE_RUNNING && pa_d_min_is_unset(f) && sd_dmin_pair(f) == 3,
        "a fresh sample is not running with d_min unset and dmin_pair at its sentinel"
    );
    assert_eq!(set.counters().read(), (0, 0), "a d_min pack was counted");
}

fn set_sample_2() -> Synthetic {
    let mut set = Synthetic::flat(grid(), 0);
    set.sample(2)
        .state(2)
        .detail(1)
        .saturated(true)
        .dmin_pair(0)
        .d_min(0.5)
        .drift_max(0.25, 0.125)
        .times(700, 300)
        .word([9, 0, 0, 0], 5);
    set
}

#[test]
fn synthetic_setters_write_through_the_pack_routines() {
    check_setters(&set_sample_2(), 0);
}

negative_control!(
    synthetic_setters_write_through_the_pack_routines,
    "sample 2 read back as the fresh sample fails",
    expected = "a fresh sample is not running",
    check_setters(&set_sample_2(), 2)
);

/// Every sample of `set` has equal masses summing to 1, the flat layout's fresh `ICDescriptor`.
fn check_fresh_masses(set: &mut Synthetic) {
    for i in 0..set.grid().sample_count() {
        let d = set.ic(i);
        let (m0, m1, m2) = (d.m0, d.m1, d.m2);
        assert!(
            m0 == m1 && m1 == m2 && ((m0 + m1 + m2) - 1.0).abs() <= f32::EPSILON,
            "sample {i}'s masses ({m0}, {m1}, {m2}) are not equal and summing to 1"
        );
    }
}

#[test]
fn synthetic_flat_masses_are_equal_and_sum_to_1() {
    check_fresh_masses(&mut Synthetic::flat(grid(), 0));
}

negative_control!(
    synthetic_flat_masses_are_equal_and_sum_to_1,
    "a sample whose m0 is set to 1 fails the check",
    expected = "are not equal and summing to 1",
    {
        let mut set = Synthetic::flat(grid(), 0);
        set.ic(3).m0 = 1.0;
        check_fresh_masses(&mut set)
    }
);

/// The counts made into `counted`'s counter pair, one NaN stored unset and two negatives floored, read back from
/// `read`'s: the set holds one pair, across reads, as the frame's owner reads its pair back after the packs (R-288,
/// R-294).
fn check_one_pair(counted: &Synthetic, read: &Synthetic) {
    counted.counters().increment_nan_unset();
    counted.counters().increment_negative_floored();
    counted.counters().increment_negative_floored();
    assert_eq!(
        read.counters().read(),
        (1, 2),
        "the set's d_min counters do not read back the counts made into them"
    );
}

#[test]
fn synthetic_counters_are_the_sets_one_pair() {
    let set = Synthetic::flat(grid(), 0);
    check_one_pair(&set, &set);
}

negative_control!(
    synthetic_counters_are_the_sets_one_pair,
    "counts made into one set's pair, read back from another's, are not there",
    expected = "do not read back the counts made into them",
    check_one_pair(&Synthetic::flat(grid(), 0), &Synthetic::flat(grid(), 0))
);

/// The generated quad reduction's layout, accessors and sentinels.
/// Each test has a registered negative control.
mod quad_reduction_layout {
    use std::mem::{align_of, offset_of, size_of};

    use engine::quadtree::*;
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // The layout, transcribed from §3.7's "Layout and §3.8 entries".

    /// The struct's members in order with their 4-byte slot and their slot count.
    const SLOTS: [(&str, usize, usize); 14] = [
        ("class_histogram", 0, 32),
        ("qr_w0", 32, 1),
        ("qr_w1", 33, 1),
        ("qr_w2", 34, 1),
        ("qr_w3", 35, 1),
        ("qr_w4", 36, 1),
        ("qr_w5", 37, 1),
        ("qr_w6", 38, 1),
        ("qr_w7", 39, 1),
        ("qr_w8", 40, 1),
        ("qr_w9", 41, 1),
        ("running_mean_divergence", 42, 1),
        ("first_divergence_t", 43, 1),
        ("coherence", 44, 1),
    ];

    /// The aligned sum of the member list with `bin_bytes`-byte histogram bins: 32 bins, ten u32 words, three f32s,
    /// rounded up to the alignment 4.
    fn member_list_size(bin_bytes: usize) -> usize {
        let sum = 32 * bin_bytes + 10 * 4 + 3 * 4;
        sum.div_ceil(4) * 4
    }

    /// The compiled struct is `size` bytes, aligned to 4, with each member at byte 4·slot.
    fn check_size(size: usize, offsets: &[(&str, usize)]) {
        assert_eq!(size, 180, "QuadReduction is {size} B, not §3.7's 180 B");
        assert_eq!(
            size,
            member_list_size(4),
            "QuadReduction's size is not the aligned sum of its member list with u32 bins"
        );
        for (&(name, slot, _), &(got_name, at)) in SLOTS.iter().zip(offsets) {
            assert_eq!(got_name, name);
            assert_eq!(at, 4 * slot, "`{name}` is at byte {at}, not 4·{slot}");
        }
        let last = SLOTS[SLOTS.len() - 1];
        assert_eq!(
            4 * (last.1 + last.2),
            size,
            "the slots leave padding at the end"
        );
    }

    fn offsets() -> Vec<(&'static str, usize)> {
        vec![
            (
                "class_histogram",
                offset_of!(QuadReduction, class_histogram),
            ),
            ("qr_w0", offset_of!(QuadReduction, qr_w0)),
            ("qr_w1", offset_of!(QuadReduction, qr_w1)),
            ("qr_w2", offset_of!(QuadReduction, qr_w2)),
            ("qr_w3", offset_of!(QuadReduction, qr_w3)),
            ("qr_w4", offset_of!(QuadReduction, qr_w4)),
            ("qr_w5", offset_of!(QuadReduction, qr_w5)),
            ("qr_w6", offset_of!(QuadReduction, qr_w6)),
            ("qr_w7", offset_of!(QuadReduction, qr_w7)),
            ("qr_w8", offset_of!(QuadReduction, qr_w8)),
            ("qr_w9", offset_of!(QuadReduction, qr_w9)),
            (
                "running_mean_divergence",
                offset_of!(QuadReduction, running_mean_divergence),
            ),
            (
                "first_divergence_t",
                offset_of!(QuadReduction, first_divergence_t),
            ),
            ("coherence", offset_of!(QuadReduction, coherence)),
        ]
    }

    #[test]
    fn quad_reduction_size_is_180_aligned_4() {
        check_size(size_of::<QuadReduction>(), &offsets());
        assert_eq!(
            align_of::<QuadReduction>(),
            4,
            "QuadReduction is aligned to 4"
        );
        assert_eq!(QUAD_REDUCTION_SIZE, 180, "QUAD_REDUCTION_SIZE is not 180");
        assert_eq!(CLASS_HISTOGRAM_BINS, 32, "the bin count is 2⁵ = 32");
        assert_eq!(
            size_of::<[u32; CLASS_HISTOGRAM_BINS]>(),
            4 * 32,
            "the histogram is 32 u32s"
        );
    }

    negative_control!(
        quad_reduction_size_is_180_aligned_4,
        "the struct §3.7 described with u8 bins (84 B) is not the u32-binned 180 B",
        expected = "QuadReduction is 84 B, not §3.7's 180 B",
        check_size(member_list_size(1), &offsets())
    );

    negative_control!(
        quad_reduction_member_off_its_slot,
        "coherence at byte 172 is off slot 44",
        expected = "`coherence` is at byte 172, not 4·44",
        {
            let mut o = offsets();
            o[13].1 = 172;
            check_size(180, &o);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the bin counts N² × (E+1) copies without wrapping.

    /// Counts `copies` footprint copies into one bin, one at a time as a histogram does, by `add` (the bin type's wrapping
    /// add); the bin must read `copies` afterwards.
    fn count_into<T: Copy + Into<u64>>(zero: T, one: T, add: fn(T, T) -> T, copies: u64) {
        let mut bin = zero;
        for _ in 0..copies {
            bin = add(bin, one);
        }
        let got: u64 = bin.into();
        assert_eq!(
            got, copies,
            "a bin counting {copies} copies reads {got}: it wrapped"
        );
    }

    /// Sets a bin of a real `QuadReduction` to `copies` and reads it back.
    fn store_in_bin(copies: u64) {
        let mut q = QuadReduction::default();
        let k = CLASS_HISTOGRAM_BINS - 1;
        q.class_histogram[k] = u32::try_from(copies)
            .unwrap_or_else(|_| panic!("a QuadReduction bin cannot hold {copies} copies"));
        assert_eq!(u64::from(q.class_histogram[k]), copies);
    }

    /// Extreme (provisional): N = 16 samples per quad side, E = 15, so N² × (E+1) copies per quad.
    const EXTREME: u64 = 16 * 16 * 16;
    /// Medium: N = 16, E = 1.
    const MEDIUM: u64 = 16 * 16 * 2;
    /// The bound §3.7 states and dispatch asserts: N² × (E+1) ≤ 2³² − 1.
    const BOUND: u64 = (1 << 32) - 1;

    #[test]
    fn quad_reduction_histogram_capacity_u32_bins() {
        assert_eq!(EXTREME, 4096);
        count_into(0u32, 1u32, u32::wrapping_add, EXTREME);
        count_into(0u32, 1u32, u32::wrapping_add, MEDIUM);
        store_in_bin(EXTREME);
        store_in_bin(BOUND);
        // One past the bound is the first count a u32 bin cannot hold; dispatch refuses it.
        let q = QuadReduction::default();
        assert_eq!(
            q.class_histogram[0].wrapping_add(u32::MAX).wrapping_add(1),
            0,
            "2³² copies wraps a u32 bin, so the bound is exactly 2³² − 1"
        );
        // At N = 32 (a 1024-invocation workgroup, memory_tiers §5) the bound allows E + 1 up to ⌊(2³² − 1)/1024⌋, about
        // 4.19 M copies per footprint (§3.7).
        assert_eq!(BOUND / (32 * 32), 4_194_303);
    }

    negative_control!(
        quad_reduction_histogram_capacity_u32_bins,
        "§3.7's former u8 bin wraps at Medium's 16² × 2 = 512 copies",
        expected = "a bin counting 512 copies reads 0: it wrapped",
        count_into(0u8, 1u8, u8::wrapping_add, MEDIUM)
    );

    negative_control!(
        quad_reduction_histogram_capacity_past_bound,
        "2³² copies is past what a u32 bin holds",
        expected = "a QuadReduction bin cannot hold 4294967296 copies",
        store_in_bin(BOUND + 1)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the packed accessors read §3.7's bits.

    /// A packed member's accessor, unsigned bits or an f16 widened to f32.
    #[derive(Clone, Copy)]
    enum Read {
        Bits(fn(u32) -> u32),
        Half(fn(u32) -> f32),
    }

    /// §3.7's packed members: name, word index (`qr_w<i>`), offset, width, accessor.
    fn packed() -> Vec<(&'static str, usize, u32, u32, Read)> {
        use Read::{Bits, Half};
        vec![
            ("dominant_outcome", 0, 0, 5, Bits(qr_dominant_outcome)),
            ("spread_winner", 0, 5, 2, Bits(qr_spread_winner)),
            ("level", 0, 8, 8, Bits(qr_level)),
            ("outcome_impurity", 0, 16, 16, Half(qr_outcome_impurity)),
            (
                "terminated_fraction",
                1,
                0,
                16,
                Half(qr_terminated_fraction),
            ),
            ("spread_shape", 1, 16, 16, Half(qr_spread_shape)),
            ("spread_event", 2, 0, 16, Half(qr_spread_event)),
            ("error_ratio", 2, 16, 16, Half(qr_error_ratio)),
            ("roundtrip_error", 3, 0, 16, Half(qr_roundtrip_error)),
            ("alpha_area", 3, 16, 16, Half(qr_alpha_area)),
            ("alpha_energy", 4, 0, 16, Half(qr_alpha_energy)),
            ("worst_energy_drift", 4, 16, 16, Half(qr_worst_energy_drift)),
            ("n_unresolved", 5, 0, 16, Bits(qr_n_unresolved)),
            ("suspect_fraction", 5, 16, 16, Half(qr_suspect_fraction)),
            ("saturated_fraction", 6, 0, 16, Half(qr_saturated_fraction)),
            ("valid_sample_count", 6, 16, 16, Bits(qr_valid_sample_count)),
            ("escape_time_min", 7, 0, 16, Half(qr_escape_time_min)),
            ("escape_time_max", 7, 16, 16, Half(qr_escape_time_max)),
            (
                "retrograde_fraction",
                8,
                0,
                16,
                Half(qr_retrograde_fraction),
            ),
            (
                "mean_orbit_count_spread",
                8,
                16,
                16,
                Half(qr_mean_orbit_count_spread),
            ),
        ]
    }

    /// binary16 bit patterns with their values, known independently of any decoder (IEEE 754 binary16).
    const HALVES: [(u16, f32); 11] = [
        (0x0000, 0.0),
        (0x8000, -0.0),
        (0x3c00, 1.0),
        (0x3800, 0.5),
        (0xc000, -2.0),
        (0x7bff, 65504.0),
        (0xfbff, -65504.0),
        (0x7c00, f32::INFINITY),
        (0x0001, f32::from_bits(0x3380_0000)), // 2⁻²⁴, the least subnormal
        (0x0400, f32::from_bits(0x3880_0000)), // 2⁻¹⁴, the least normal
        (0x5a66, 204.75),                      // §3.7's measured error_ratio, 204.8, to binary16
    ];

    /// `value` at bits `offset.. offset + width` of a word whose other bits are `background`.
    fn place(background: u32, offset: u32, width: u32, value: u32) -> u32 {
        let mask = (u32::MAX >> (32 - width)) << offset;
        (background & !mask) | ((value << offset) & mask)
    }

    fn check_accessors(members: &[(&str, usize, u32, u32, Read)]) {
        for &(name, _, offset, width, read) in members {
            for background in [0u32, u32::MAX, 0xa5a5_a5a5, 0x5a5a_5a5a] {
                match read {
                    Read::Bits(f) => {
                        let max = u32::MAX >> (32 - width);
                        for v in [0, 1, max, max / 3, max ^ (max >> 1)] {
                            let w = place(background, offset, width, v);
                            assert_eq!(f(w), v, "qr_{name}({w:#010x}) does not read {v}");
                        }
                    }
                    Read::Half(f) => {
                        for (h, want) in HALVES {
                            let w = place(background, offset, width, u32::from(h));
                            assert_eq!(
                                f(w).to_bits(),
                                want.to_bits(),
                                "qr_{name}({w:#010x}) does not read binary16 {h:#06x} = {want}"
                            );
                        }
                        let nan = place(background, offset, width, 0x7e00);
                        assert!(
                            f(nan).is_nan(),
                            "qr_{name} does not read binary16 NaN as NaN"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn quad_reduction_layout_accessors_read_section_3_7_bits() {
        check_accessors(&packed());
        // The members tile each word: every bit is some member's, except qr_w0's reserved bit 7.
        for word in 0..9 {
            let mut used = 0u32;
            for &(name, w, offset, width, _) in &packed() {
                if w == word {
                    let mask = (u32::MAX >> (32 - width)) << offset;
                    assert_eq!(
                        used & mask,
                        0,
                        "`{name}` overlaps another member of qr_w{word}"
                    );
                    used |= mask;
                }
            }
            let reserved = if word == 0 { 1 << 7 } else { 0 };
            assert_eq!(used | reserved, u32::MAX, "qr_w{word} has uncovered bits");
        }
    }

    negative_control!(
        quad_reduction_layout_accessors_read_section_3_7_bits,
        "level placed at bit 7, qr_w0's reserved bit, is not where its accessor reads",
        expected = "qr_level(",
        {
            let mut m = packed();
            m[2].2 = 7;
            check_accessors(&m[2..3]);
        }
    );

    negative_control!(
        quad_reduction_layout_half_read_from_the_wrong_half,
        "error_ratio read from qr_w2's low half reads spread_event's bits",
        expected = "qr_error_ratio(",
        {
            let mut m = packed();
            m[7].4 = Read::Half(qr_spread_event);
            check_accessors(&m[7..8]);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // `first_divergence_t`'s sentinel, +∞ by its bits.

    fn check_sentinel(bits: u32, is_sentinel: fn(f32) -> bool) {
        assert_eq!(
            bits, 0x7f80_0000,
            "first_divergence_t's sentinel bits {bits:#010x} are not +∞'s"
        );
        assert!(!f32::from_bits(bits).is_nan(), "the sentinel is NaN");
        assert!(is_sentinel(f32::INFINITY), "+∞ is not read as the sentinel");
        // Every crossing time is finite and ≥ 0; NaN is the invalid value; −∞ and other infinity-adjacent bits are not it.
        for v in [
            0.0f32,
            -0.0,
            1.0,
            16.0,
            1.0e30,
            f32::MAX,
            f32::MIN_POSITIVE,
            f32::NEG_INFINITY,
            f32::NAN,
            f32::from_bits(0x7f80_0001),
            f32::from_bits(0xff80_0000),
        ] {
            assert!(
                !is_sentinel(v),
                "{v:?} ({:#010x}) is read as the sentinel",
                v.to_bits()
            );
        }
    }

    #[test]
    fn quad_reduction_first_divergence_t_sentinel_is_infinity() {
        check_sentinel(
            QR_FIRST_DIVERGENCE_T_SENTINEL_BITS,
            qr_first_divergence_t_is_sentinel,
        );
    }

    negative_control!(
    quad_reduction_first_divergence_t_sentinel_is_infinity,
    "a sentinel test by float comparison `v >= f32::MAX` takes f32::MAX, a crossing time, for the sentinel",
    expected = "is read as the sentinel",
    check_sentinel(0x7f80_0000, |v| v >= f32::MAX)
);

    negative_control!(
        quad_reduction_first_divergence_t_sentinel_nan,
        "a NaN sentinel is the invalid value",
        expected = "are not +∞'s",
        check_sentinel(0x7fc0_0000, |v| v.is_nan())
    );

    // ---------------------------------------------------------------------------------------------------------------
    // the GPU struct's members are exactly §3.7's; the CPU metadata lives in `QuadMeta`.

    /// The names `Debug` prints for a value's fields, in order: `Name { a: …, b: … }`, nested values skipped.
    fn field_names(debug: &str) -> Vec<String> {
        let inner = &debug[debug.find('{').expect("a struct") + 1..debug.rfind('}').unwrap()];
        let mut names = Vec::new();
        let mut depth = 0;
        let mut token = String::new();
        for c in inner.chars() {
            match c {
                '[' | '(' | '{' => depth += 1,
                ']' | ')' | '}' => depth -= 1,
                ':' if depth == 0 => {
                    let n = token.trim().trim_start_matches(',').trim().to_owned();
                    names.push(n);
                    token.clear();
                    continue;
                }
                ',' if depth == 0 => {
                    token.clear();
                    continue;
                }
                _ => {}
            }
            if depth == 0 {
                token.push(c);
            }
        }
        names
    }

    /// Not `QuadReduction` members: the conditional `spread_t_end`, the CPU quad metadata in both spellings
    /// , the omitted `id`, the per-footprint latch and the dropped trend member (§3.7).
    const NOT_MEMBERS: [&str; 13] = [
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
        "parent_child_disagreement",
        "alpha",
    ];

    fn check_gpu_members(debug: &str) {
        let names = field_names(debug);
        for n in &names {
            assert!(
                !NOT_MEMBERS.contains(&n.as_str()),
                "`{n}` is a QuadReduction member"
            );
        }
        let want: Vec<&str> = SLOTS.iter().map(|s| s.0).collect();
        assert_eq!(names, want, "QuadReduction's members are not §3.7's layout");
    }

    #[test]
    fn quad_reduction_holds_no_cpu_metadata_or_spread_t_end() {
        check_gpu_members(&format!("{:?}", QuadReduction::default()));
        // The CPU metadata has its own struct, one per quad beside the reduction (§3.7, "Not reduction fields").
        let meta = QuadMeta {
            priority: 0.5,
            cache_age: 3,
            lifecycle: 2,
            compute_cost_ms: 1.25,
            gentime: 7,
        };
        let names = field_names(&format!("{meta:?}"));
        for want in [
            "priority",
            "cache_age",
            "lifecycle",
            "compute_cost_ms",
            "gentime",
        ] {
            assert!(names.iter().any(|n| n == want), "QuadMeta has no `{want}`");
        }
    }

    negative_control!(
        quad_reduction_holds_no_cpu_metadata_or_spread_t_end,
        "a QuadReduction with a gentime member",
        expected = "`gentime` is a QuadReduction member",
        check_gpu_members(&format!("{:?}", QuadReduction::default()).replacen(
            "coherence: ",
            "gentime: 0, coherence: ",
            1
        ))
    );

    negative_control!(
        quad_reduction_holds_no_spread_t_end,
        "a QuadReduction with a spread_t_end member",
        expected = "`spread_t_end` is a QuadReduction member",
        check_gpu_members(&format!("{:?}", QuadReduction::default()).replacen(
            "coherence: ",
            "spread_t_end: 0.0, coherence: ",
            1
        ))
    );
}

/// The no-escape identities of the quad reduction.
/// Each test has a registered negative control.
mod quad_reduction_no_escape {
    use engine::quadtree::*;
    use validation::negative_control;

    /// binary16 `h`'s value by IEEE 754 (sign, 5-bit exponent biased by 15, 10-bit significand), written here from the
    /// definition.
    fn half(h: u16) -> f64 {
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

    /// Recorded escape times, binary16 bits, each finite and in `[0, ∞)`: 0, the smallest subnormal, 2⁻¹⁴, 0.5, 1,
    /// 204.75 and 65504 (a saturated time).
    const ESCAPES: [u16; 7] = [0x0000, 0x0001, 0x0400, 0x3800, 0x3c00, 0x5a66, 0x7bff];

    /// The `qr_w7` a quad stores after folding the escape times `times` from the starting pair (`min0`, `max0`), each a
    /// binary16 pattern, by the min and max reductions with no branch, read back through the generated accessors.
    fn reduce(min0: u16, max0: u16, times: &[u16]) -> u32 {
        let start = u32::from(max0) << 16 | u32::from(min0);
        let (mut lo, mut hi) = (qr_escape_time_min(start), qr_escape_time_max(start));
        for &t in times {
            let t = half(t) as f32;
            lo = lo.min(t);
            hi = hi.max(t);
        }
        // Back to binary16: every value here is a binary16 value or ±∞, so the pattern is found exactly.
        let bits = |v: f32| {
            (0..=u16::MAX)
                .find(|&h| half(h).to_bits() == f64::from(v).to_bits())
                .unwrap_or_else(|| panic!("{v} is not a binary16 value"))
        };
        u32::from(bits(hi)) << 16 | u32::from(bits(lo))
    }

    /// Every subset of [`ESCAPES`] (the empty one first) reduced from (`min0`, `max0`), checked against.
    fn check_no_escape(min0: u16, max0: u16) {
        for mask in 0u32..(1 << ESCAPES.len()) {
            let times: Vec<u16> = (0..ESCAPES.len())
                .filter(|i| mask >> i & 1 == 1)
                .map(|i| ESCAPES[i])
                .collect();
            let w = reduce(min0, max0, &times);
            let (lo, hi) = (qr_escape_time_min(w), qr_escape_time_max(w));
            if times.is_empty() {
                assert_eq!(
                    (w & 0xffff, w >> 16),
                    (0x7c00, 0xfc00),
                    "a quad with no escaped copy stores {w:#010x}, not +∞ and −∞"
                );
                assert!(lo > hi, "no escape does not read _min > _max: {lo} ≤ {hi}");
                assert!(
                    qr_escape_time_min_is_sentinel(w) && qr_escape_time_max_is_sentinel(w),
                    "no escape ({w:#010x}) is not each escape time's sentinel"
                );
            } else {
                let want_lo = times.iter().map(|&t| half(t)).fold(f64::INFINITY, f64::min);
                let want_hi = times
                    .iter()
                    .map(|&t| half(t))
                    .fold(f64::NEG_INFINITY, f64::max);
                assert_eq!(
                (f64::from(lo), f64::from(hi)),
                (want_lo, want_hi),
                "the reductions from the stored identities over {times:#06x?} are not the times' min and max"
            );
                assert!(
                    lo <= hi,
                    "a quad with escaped copies {times:#06x?} reads _min > _max"
                );
                assert!(
                !qr_escape_time_min_is_sentinel(w) && !qr_escape_time_max_is_sentinel(w),
                "a quad with escaped copies {times:#06x?} reads as an escape-time sentinel ({w:#010x})"
            );
            }
        }
    }

    #[test]
    fn quad_reduction_no_escape_identities_rust() {
        // The generated constants are the bits and decode to +∞ and −∞.
        assert_eq!(
            (
                QR_ESCAPE_TIME_MIN_SENTINEL_BITS,
                QR_ESCAPE_TIME_MAX_SENTINEL_BITS
            ),
            (0x7c00, 0xfc00)
        );
        assert_eq!(half(QR_ESCAPE_TIME_MIN_SENTINEL_BITS as u16), f64::INFINITY);
        assert_eq!(
            half(QR_ESCAPE_TIME_MAX_SENTINEL_BITS as u16),
            f64::NEG_INFINITY
        );
        check_no_escape(
            QR_ESCAPE_TIME_MIN_SENTINEL_BITS as u16,
            QR_ESCAPE_TIME_MAX_SENTINEL_BITS as u16,
        );
    }

    negative_control!(
        quad_reduction_no_escape_identities_rust,
        "the option of +∞ as escape_time_max's start, is not the max reduction's identity",
        expected = "a quad with no escaped copy stores 0x7c007c00, not +∞ and −∞",
        check_no_escape(0x7c00, 0x7c00)
    );

    negative_control!(
    quad_reduction_no_escape_identities_rust_zero_start,
    "a max reduction starting at 0, a recorded time, makes no escape read like an escape at t = 0",
    expected = "not +∞ and −∞",
    check_no_escape(0x7c00, 0x0000)
);

    negative_control!(
        quad_reduction_no_escape_identities_rust_finite_min,
        "a min reduction starting at 65504, the saturated time, is not the identity",
        expected = "not +∞ and −∞",
        check_no_escape(0x7bff, 0xfc00)
    );
}
