//! The named synthetic fixture set's accessor tests (`engine::fixtures`; debug tooling plan, "Principle"; TASK-M1-14),
//! paired with its renders, the golden suite `m1-synthetic`:
//! - REQ-TOOL-018: each fixture's samples read back through the generated accessors as the values written, the
//!   descriptor's fields, `d_min`'s bits, the step count, the word and the current energy drift
//!   (`fixtures_accessors_*`);
//! - PIT-9: the adversarial descriptor's raw words are compared whole, so a contaminated reserved bit, which every
//!   accessor masks, fails the check (`fixtures_adversarial_*`);
//! - REQ-PAY-024: no stored value of the fixtures is NaN, and the only non-finite one is `d_min`'s unset f16 `+inf`,
//!   `0x7C00` in bits 16–31 of `packed_a`, held only by a failed sample or one before its first step (R-79, R-271;
//!   `stored_values_no_nan`).
//!
//! Each test registers its negative control (R-176).

use engine::fixtures::{self, Known, NAMES, UNSET};
use engine::synthetic::Synthetic;
use kernel::payload::roundtrip::{roundtrip_ctl, PackedA};
use kernel::payload::{
    canonical_nan, f16_bits_to_f32, fgw_length_raw, log16_to_f32, pb_dE_max, pb_dLz_max, sd_detail,
    sd_dmin_pair, sd_last_symbol, sd_saturated, sd_state, sim_state_from_ftle, tm_t_dmin_step,
    tm_t_end_step, ReadParams, PACKED_A_RESERVED, STATE_COLLISION, STATE_DECODE_FAILED,
    STATE_ESCAPE, STATE_SIM_FAILED,
};
use ledger::gen::rust::offsets;
use ledger::schema::Storage;
use render::raster::Grid;
use validation::negative_control;

/// A row of eight fresh samples, one quad each.
fn row() -> Synthetic {
    Synthetic::flat(Grid::new([8, 1], 1, 0, 8).expect("the row"), 0)
}

/// The fixture `name`, filled into a fresh row.
fn filled(name: &str) -> Synthetic {
    let mut set = row();
    fixtures::fill(name, &mut set).unwrap_or_else(|e| panic!("{e}"));
    set
}

fn known(name: &str) -> Vec<Known> {
    fixtures::known(name).unwrap_or_else(|e| panic!("{e}"))
}

/// Sample `i` of `set` through the kernel's read side, a FULL-tier read with the sample's own masses.
fn read(set: &mut Synthetic, i: u32) -> kernel::payload::SimState {
    let ic = set.ic(i);
    let masses = [ic.m0, ic.m1, ic.m2];
    let params = ReadParams {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        delta_sync: 0.125,
    };
    sim_state_from_ftle(
        set.simstate(i),
        set.word(i),
        true,
        canonical_nan(),
        false,
        masses,
        &params,
    )
}

/// The fields `k` holds, as the descriptor parity check takes them.
fn fields(k: &Known) -> PackedA {
    PackedA {
        state: k.state,
        detail: k.detail,
        saturated: k.saturated,
        dmin_pair: k.dmin_pair,
        last_symbol: k.last_symbol,
        i_max: 0,
        departed: false,
        d_min: f16_bits_to_f32(k.d_min),
    }
}

/// Checks that each sample of `set` reads back as `want`'s row through the generated accessors: each descriptor field,
/// `d_min`'s bits, `t_end_step`, the word's length and the current energy drift, within 10⁻⁶.
fn check_accessors(name: &str, set: &mut Synthetic, want: &[Known]) {
    for (i, k) in (0u32..).zip(want) {
        let s = *set.simstate(i);
        let w = s.packed_a;
        let got = (
            sd_state(w),
            sd_detail(w),
            sd_saturated(w),
            sd_dmin_pair(w),
            sd_last_symbol(w),
        );
        let wanted = (k.state, k.detail, k.saturated, k.dmin_pair, k.last_symbol);
        assert_eq!(got, wanted, "`{name}` sample {i}: the descriptor's fields");
        assert_eq!(
            w >> 16,
            u32::from(k.d_min),
            "`{name}` sample {i}: d_min's bits"
        );
        assert_eq!(
            tm_t_end_step(s.times),
            k.t_end_step,
            "`{name}` sample {i}: t_end_step"
        );
        assert_eq!(
            tm_t_dmin_step(s.times),
            if k.state == STATE_COLLISION {
                k.t_end_step
            } else {
                k.t_end_step / 2
            },
            "`{name}` sample {i}: t_dmin_step, a collision's its last step, any other's half of t_end_step"
        );
        let (de_max, dlz_max) = (pb_dE_max(s.packed_b), pb_dLz_max(s.packed_b));
        if k.failed() {
            assert_eq!(
                (de_max, dlz_max),
                (0.0, 0.0),
                "`{name}` sample {i}: a failed sample's drift latches"
            );
        } else {
            assert!(
                de_max >= k.drift.abs() + 0.04 && dlz_max > 0.0,
                "`{name}` sample {i}: the latches {de_max}, {dlz_max} are not above the current drift {}",
                k.drift
            );
        }
        assert_eq!(
            fgw_length_raw(set.word(i)),
            k.length,
            "`{name}` sample {i}: the word's length"
        );
        let drift = read(set, i).energy_drift;
        assert!(
            (drift - k.drift).abs() <= 1e-6,
            "`{name}` sample {i}: the energy drift reads {drift}, not {}",
            k.drift
        );
    }
}

#[test]
fn fixtures_accessors_return_the_known_values() {
    for name in NAMES {
        check_accessors(name, &mut filled(name), &known(name));
    }
}

negative_control!(
    fixtures_accessors_return_the_known_values,
    "the known escaper read as escaping body 2, not body 1, fails the check",
    expected = "the descriptor's fields",
    {
        let mut want = known("known_escaper");
        want[1].detail = 2;
        check_accessors("known_escaper", &mut filled("known_escaper"), &want);
    }
);

/// Checks that the energy-drift fixture's drifts rise in even steps of 0.4 from its first, as its samples read them.
fn check_ramp(set: &mut Synthetic) {
    let drifts: Vec<f32> = (0..8).map(|i| read(set, i).energy_drift).collect();
    for (k, pair) in drifts.windows(2).enumerate() {
        assert!(
            (pair[1] - pair[0] - 0.4).abs() <= 2e-6,
            "the drift does not rise by 0.4 from sample {k}: {drifts:?}"
        );
    }
}

#[cfg(feature = "controls")]
mod fixtures_accessors_energy_drift_is_a_ramp {
    use super::*;

    negative_control!(
        fixture_energy_drift_is_a_ramp,
        "the set state's samples, which hold no drift, are no ramp",
        expected = "does not rise by 0.4",
        check_ramp(&mut filled("set_state"))
    );
}

/// Checks that the energy-drift fixture's drifts run from negative to positive, so the ramp reads both signs of the
/// drift.
fn check_crosses_zero(set: &mut Synthetic) {
    let drifts: Vec<f32> = (0..8).map(|i| read(set, i).energy_drift).collect();
    assert!(
        drifts[0] < 0.0 && drifts[7] > 0.0,
        "the drift does not cross zero: {drifts:?}"
    );
}

#[test]
fn fixtures_accessors_energy_drift_crosses_zero() {
    check_crosses_zero(&mut filled("energy_drift_ramp"));
}

negative_control!(
    fixtures_accessors_energy_drift_crosses_zero,
    "the known escaper's samples, which hold no drift, do not cross zero",
    expected = "does not cross zero",
    check_crosses_zero(&mut filled("known_escaper"))
);

/// The binary collisions of `rows`, by sample index. The adversarial descriptor, a bit pattern drawn only on the
/// sub-field views, is not a physical sample and is left out.
fn binary_collisions(rows: &[Known]) -> impl Iterator<Item = (u32, &Known)> {
    (0u32..)
        .zip(rows)
        .filter(|(_, k)| k.state == STATE_COLLISION && k.detail != 3 && k.descriptor.is_none())
}

/// Checks that each binary collision of `rows` is one the detector could have fired: its `d_min` below the default
/// `r_coll` = 10⁻³ (integrator contract Part 7), being the separation that crossed it (dd_integrator §3.6).
fn check_collision_d_min(name: &str, rows: &[Known]) {
    for (i, k) in binary_collisions(rows) {
        let d = f16_bits_to_f32(k.d_min);
        assert!(
            d < 1e-3,
            "`{name}` sample {i}: a binary collision's d_min {d} is not below r_coll = 1e-3"
        );
    }
}

#[test]
fn fixtures_collisions_d_min_below_r_coll() {
    let mut seen = 0;
    for name in NAMES {
        let rows = known(name);
        seen += binary_collisions(&rows).count();
        check_collision_d_min(name, &rows);
    }
    assert_eq!(
        seen, 2,
        "the fixtures' binary collisions are set_state's and known_escaper's"
    );
}

negative_control!(
    fixtures_collisions_d_min_below_r_coll,
    "a binary collision whose d_min, 2.5e-3, is above r_coll fails the check",
    expected = "is not below r_coll",
    {
        let mut rows = known("set_state");
        rows[2].d_min = kernel::payload::f32_to_f16_bits(2.5e-3);
        check_collision_d_min("set_state", &rows);
    }
);

/// Checks that each escape of `rows` outside the adversarial descriptor comes once the settling window could complete:
/// escape needs a full window of history (payload §2, R-29), 0.4 time units, so at least 40 steps at the harness's
/// `dt_macro` 0.01.
fn check_escape_window(name: &str, rows: &[Known]) {
    for (i, k) in (0u32..).zip(rows) {
        if k.state == STATE_ESCAPE && k.descriptor.is_none() {
            assert!(
                k.t_end_step >= 40,
                "`{name}` sample {i}: an escape at step {} comes before the settling window completes",
                k.t_end_step
            );
        }
    }
}

#[test]
fn fixtures_escapes_complete_the_settling_window() {
    for name in NAMES {
        check_escape_window(name, &known(name));
    }
}

negative_control!(
    fixtures_escapes_complete_the_settling_window,
    "an escape at step 39, one short of the window, fails the check",
    expected = "before the settling window completes",
    {
        let mut rows = known("known_escaper");
        rows[4].t_end_step = 39;
        check_escape_window("known_escaper", &rows);
    }
);

/// Checks that each binary collision of `set`, filled from `rows`, has its closest approach at the collision step,
/// `t_dmin_step == t_end_step` (payload §2): no earlier step came within `r_coll`, or the collision would have fired
/// then.
fn check_collision_t_dmin(name: &str, set: &mut Synthetic, rows: &[Known]) {
    for (i, _) in binary_collisions(rows) {
        let times = set.simstate(i).times;
        assert_eq!(
            tm_t_dmin_step(times),
            tm_t_end_step(times),
            "`{name}` sample {i}: a binary collision's closest approach is not its collision step"
        );
    }
}

#[test]
fn fixtures_collisions_closest_at_the_collision_step() {
    for name in NAMES {
        check_collision_t_dmin(name, &mut filled(name), &known(name));
    }
}

negative_control!(
    fixtures_collisions_closest_at_the_collision_step,
    "a binary collision whose closest approach is half its collision step fails the check",
    expected = "is not its collision step",
    {
        let rows = known("known_escaper");
        let mut set = filled("known_escaper");
        set.sample(6).times(40, 20);
        check_collision_t_dmin("known_escaper", &mut set, &rows);
    }
);

/// Checks that `Known::failed` holds exactly for the failed codes, `sim_failed` (4) and `decode_failed` (5), of the
/// eight `state` codes (payload §2), and for none of the reserved 6 and 7.
fn check_failed(failed: &[u32]) {
    let base = known("set_state")[0];
    for state in 0..8 {
        let k = Known { state, ..base };
        assert_eq!(
            k.failed(),
            failed.contains(&state),
            "state {state}: failed() is {}",
            k.failed()
        );
    }
}

#[test]
fn fixtures_known_failed_is_states_4_and_5() {
    check_failed(&[STATE_SIM_FAILED, STATE_DECODE_FAILED]);
}

negative_control!(
    fixtures_known_failed_is_states_4_and_5,
    "a reserved code counted as failed is refused",
    expected = "state 6: failed() is false",
    check_failed(&[STATE_SIM_FAILED, STATE_DECODE_FAILED, 6])
);

/// Checks that every sample of every fixture holds the shared configuration in the CoM frame, positions and momenta
/// each summing to zero within 10⁻⁶ with no body at the origin, its shadow's momenta the state's and its shadow's
/// positions the state's but body 0's x, between 0.5 and 2 × 10⁻⁶ ahead.
fn check_frame(name: &str, set: &Synthetic) {
    for i in 0..8 {
        let s = set.simstate(i);
        for (what, v) in [("positions", s.r), ("momenta", s.p)] {
            let sum = [0, 1].map(|c| v.iter().map(|b| b[c]).sum::<f32>());
            assert!(
                sum.iter().all(|x| x.abs() <= 1e-6) && v.iter().all(|b| b != &[0.0, 0.0]),
                "`{name}` sample {i}: the {what} {v:?} are not in the CoM frame"
            );
        }
        let dx = s.r_sh[0][0] - s.r[0][0];
        let mut r_sh = s.r_sh;
        r_sh[0][0] = s.r[0][0];
        assert!(
            (5e-7..=2e-6).contains(&dx) && r_sh == s.r && s.p_sh == s.p,
            "`{name}` sample {i}: the shadow {:?}, {:?} is not the state offset in body 0's x",
            s.r_sh,
            s.p_sh
        );
    }
}

#[test]
fn fixtures_configuration_is_in_the_com_frame() {
    for name in NAMES {
        check_frame(name, &filled(name));
    }
}

negative_control!(
    fixtures_configuration_is_in_the_com_frame,
    "a sample whose positions are shifted off the CoM frame is refused",
    expected = "are not in the CoM frame",
    {
        let mut set = filled("set_state");
        let r = set.simstate(2).r;
        set.sample(2).r(r.map(|b| [b[0] + 0.1, b[1]]));
        check_frame("set_state", &set);
    }
);

/// Checks each adversarial sample's raw `packed_a` whole against the packing of the fields it holds
/// (`roundtrip_ctl`), and any reserved bit clear (since R-545 `packed_a` has none: bits 10–14 are `I_max`'s level, 0 in
/// these samples, and 15 the departed bit): a raw-word comparison, which a bit a field check masks still fails
/// (pitfalls §9).
fn check_raw_words(set: &Synthetic, want: &[Known]) {
    for (i, k) in (0u32..).zip(want) {
        let w = set.simstate(i).packed_a;
        for (at, width) in PACKED_A_RESERVED {
            assert_eq!(
                (w >> at) & ((1 << width) - 1),
                0,
                "adversarial sample {i}: a reserved bit is set in {w:#010x}"
            );
        }
        assert!(
            roundtrip_ctl(&fields(k), w),
            "adversarial sample {i}: the raw word {w:#010x} is not the packing of its fields"
        );
    }
}

#[test]
fn fixtures_adversarial_raw_words_are_their_fields_packed() {
    check_raw_words(
        &filled("adversarial_descriptor"),
        &known("adversarial_descriptor"),
    );
}

negative_control!(
    fixtures_adversarial_raw_words_are_their_fields_packed,
    "the adversarial descriptor with bit 12, `I_max`'s, contaminated fails the raw-word check",
    expected = "is not the packing of its fields",
    {
        let mut set = filled("adversarial_descriptor");
        let w = set.simstate(5).packed_a;
        set.sample(5).packed_a(w | (1 << 12));
        check_raw_words(&set, &known("adversarial_descriptor"));
    }
);

/// Checks that setting bit `bit` of each adversarial sample's `packed_a` changes none of the fields this check compares
/// (`state`, `detail`, `saturated`, `dmin_pair`, `last_symbol`, `d_min`): the masking that makes a check of the
/// unpacked fields blind to it (pitfalls §9).
fn check_masked(bit: u32) {
    let set = filled("adversarial_descriptor");
    for i in 0..8 {
        let w = set.simstate(i).packed_a;
        let (a, b) = (PackedA::unpack(w), PackedA::unpack(w | (1 << bit)));
        assert!(
            (a.state, a.detail, a.saturated, a.dmin_pair, a.last_symbol)
                == (b.state, b.detail, b.saturated, b.dmin_pair, b.last_symbol)
                && a.d_min.to_bits() == b.d_min.to_bits(),
            "bit {bit} of adversarial sample {i} changes an unpacked field"
        );
    }
}

#[test]
fn fixtures_adversarial_reserved_bits_are_masked_by_the_unpack() {
    // `packed_a` has no reserved span since R-545; bits 10–14, `I_max`'s level, are the ones the compared fields mask.
    assert!(PACKED_A_RESERVED.is_empty(), "packed_a's reserved spans");
    for bit in 10..15 {
        check_masked(bit);
    }
}

negative_control!(
    fixtures_adversarial_reserved_bits_are_masked_by_the_unpack,
    "bit 9, the last symbol's top bit, is read by its accessor",
    expected = "changes an unpacked field",
    check_masked(9)
);

/// The f32 at byte `at` of `bytes`, little-endian.
fn f32_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

/// Checks the f16 half `h` of the word `member`, at `bits` of sample `i`: never NaN, and finite but where it is
/// `d_min`'s half holding the unset `+inf`, `0x7C00` exactly, on a failed sample (`failed`: `sim_failed` or
/// `decode_failed`) or one before its first step (`t_end_step == 0`, no step completed; R-271).
fn check_half(
    i: u32,
    member: &str,
    bits: &str,
    h: u16,
    d_min: bool,
    failed: bool,
    t_end_step: u32,
) {
    let v = f16_bits_to_f32(h);
    assert!(
        !v.is_nan(),
        "sample {i}: {member} {bits} holds the f16 NaN {h:#06x}"
    );
    if v.is_finite() {
        return;
    }
    assert!(
        d_min && h == UNSET,
        "sample {i}: {member} {bits} holds the non-finite {h:#06x}, which only d_min's unset +inf may"
    );
    assert!(
        failed || t_end_step == 0,
        "sample {i}: d_min's unset +inf is held by a sample neither failed nor before its first step"
    );
}

/// Checks that the drift half `h` (bits `bits` of `member`, a `log16` pair) of sample `i`, read by `read`, is finite:
/// a non-finite value there is one only d_min's unset +inf may be. The check reads with the kernel's `log16_to_f32`;
/// the controls pass another reader.
fn check_drift_half(i: u32, member: &str, bits: &str, h: u16, read: fn(u16) -> f32) {
    let v = read(h);
    assert!(
        v.is_finite(),
        "sample {i}: {member} {bits} holds the non-finite {h:#06x} ({v}), which only d_min's unset +inf may"
    );
}

/// Checks [`check_drift_half`] on every one of the 2^16 patterns a drift half can store, read by `read`.
///
/// Every `log16` code decodes to a finite value (payload §2), so no stored bits put a non-finite value in a drift
/// half and the stored-value check cannot fail there, whatever a writer stores. This checks that construction over
/// the whole code space; it fails the day a code decodes non-finite.
fn check_every_drift_code(read: fn(u16) -> f32) {
    for h in 0..=u16::MAX {
        check_drift_half(0, "packed_b", "bits 0–15", h, read);
    }
}

/// Checks every stored value of `set`'s first `n` samples, member by member by the ledger's layout of `SimStateFTLE`
/// and `ICDescriptor`: every f32 is not NaN and finite; `packed_a`'s top half, `d_min`, is an f16 held to
/// [`check_half`]; both halves of `packed_b` and `dE_reg` are `log16` codes held to [`check_drift_half`]; the other
/// words are integers. A member the check has no rule for fails it, so a new member is not passed unread.
fn check_stored(set: &Synthetic, n: u32) {
    let bytes = set.bytes();
    let structs = ledger::payload::structs();
    for (name, data) in [
        ("SimStateFTLE", &bytes.simstate),
        ("ICDescriptor", &bytes.ic),
    ] {
        let s = structs
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("the ledger has no `{name}`"));
        let (at, size) = offsets(s);
        for i in 0..n {
            let base = (i * size) as usize;
            let sample = set.simstate(i);
            // Failed: `sim_failed` or `decode_failed`, the states whose `d_min` payload §1 defines as unset; a
            // reserved code is untrusted (payload §2) but not one of them.
            let failed = matches!(
                sd_state(sample.packed_a),
                STATE_SIM_FAILED | STATE_DECODE_FAILED
            );
            let t_end_step = tm_t_end_step(sample.times);
            for (m, &off) in s.members.iter().zip(&at) {
                let o = base + off as usize;
                let floats = match m.storage {
                    Storage::F32 => 1,
                    Storage::Vec2x3 => 6,
                    Storage::U32 => {
                        let w = u32::from_le_bytes(data[o..o + 4].try_into().expect("four bytes"));
                        let (lo, hi) = ((w & 0xffff) as u16, (w >> 16) as u16);
                        match m.name {
                            "packed_a" => {
                                check_half(i, m.name, "bits 16–31", hi, true, failed, t_end_step)
                            }
                            // The drift latches, `log16` (payload §2): every code is a finite value, and NaN is
                            // stored as 0.0, so a stored half reads finite.
                            "packed_b" | "dE_reg" => {
                                for (bits, h) in [("bits 0–15", lo), ("bits 16–31", hi)] {
                                    check_drift_half(i, m.name, bits, h, log16_to_f32);
                                }
                            }
                            // The budget word: a flag and two counts, its reserved bit 31 zero (payload §2; R-603).
                            "budget_bits" => assert!(
                                w >> 31 == 0,
                                "sample {i}: `budget_bits` {w:#x} has its reserved bit set"
                            ),
                            "times" | "total_substeps" => {}
                            // The collision floor's code, 0 to 145, its reserved bits zero (payload §2; R-973).
                            "coll_floor_bits" => assert!(
                                w <= 145,
                                "sample {i}: `coll_floor_bits` {w:#x} is not a code with its reserved bits zero"
                            ),
                            // The re-boot's exact `d_min` latch, an f32's bits (payload §1, "Payload purity"; TASK-M3-21): a
                            // squared separation, so finite and non-negative; NaN never stored (R-79); 0 on a failed
                            // sample.
                            "_dmin_d2" => {
                                let d2 = f32::from_bits(w);
                                assert!(
                                    d2.is_finite() && d2 >= 0.0,
                                    "sample {i}: `_dmin_d2` stores {d2}, not a finite squared separation"
                                );
                            }
                            // The re-boot's march bits (payload §2): two floor codes, 0 to 145 each, the reported flag at
                            // bit 16, bits 17–31 zero.
                            "_march_bits" => assert!(
                                w >> 17 == 0 && (w & 0xff) <= 145 && ((w >> 8) & 0xff) <= 145,
                                "sample {i}: `_march_bits` {w:#x} is not two floor codes and a flag"
                            ),
                            other => panic!("`{name}.{other}`: no rule for this u32 member"),
                        }
                        0
                    }
                    Storage::U16 | Storage::Pad(_) => 0,
                    Storage::U32x4 | Storage::U32Array(_) => {
                        panic!("`{name}.{}`: no rule for this member", m.name)
                    }
                };
                for k in 0..floats {
                    let v = f32_at(data, o + 4 * k);
                    assert!(
                        v.is_finite(),
                        "sample {i}: `{name}.{}` component {k} stores {v}, not a finite value",
                        m.name
                    );
                }
            }
        }
    }
}

#[test]
fn stored_values_no_nan() {
    for name in NAMES {
        check_stored(&filled(name), 8);
    }
}

negative_control!(
    stored_values_no_nan,
    "a forced failure storing the NaN that failed it, in its phase state, fails the check",
    expected = "not a finite value",
    {
        let mut set = filled("forced_failure");
        set.sample(2).r([[f32::NAN, 0.0], [0.0, 0.0], [0.0, 0.0]]);
        check_stored(&set, 8);
    }
);

#[test]
fn stored_values_no_nan_dmin_nan() {
    // The unset bits are allowed on the adversarial descriptor's decode_failed sample 3, which is unstepped.
    check_stored(&filled("adversarial_descriptor"), 8);
}

negative_control!(
    stored_values_no_nan_dmin_nan,
    "an f16 NaN in d_min's half fails the check",
    expected = "holds the f16 NaN",
    {
        let mut set = filled("adversarial_descriptor");
        let w = set.simstate(3).packed_a;
        set.sample(3).packed_a((w & 0xffff) | (0x7e00 << 16));
        check_stored(&set, 8);
    }
);

#[test]
fn stored_values_no_nan_misplaced_inf() {
    // A failed sample's latches: `dE_max` and `dLz_max` 0.0, `d_min` unset.
    check_stored(&filled("forced_failure"), 8);
    check_every_drift_code(log16_to_f32);
}

negative_control!(
    stored_values_no_nan_misplaced_inf,
    "dE_max's half read as an f16 (as before log16), where 0x7C00 is +inf in a half that is not d_min's",
    expected = "which only d_min's unset +inf may",
    {
        check_every_drift_code(f16_bits_to_f32);
    }
);

#[test]
fn stored_values_no_nan_unset_only_failed_or_unstepped() {
    // Every fixture's unset `d_min` sits on a failed sample or an unstepped one.
    for name in NAMES {
        let want = known(name);
        for (i, k) in want.iter().enumerate() {
            assert!(
                k.d_min != UNSET || k.failed() || k.t_end_step == 0,
                "`{name}` sample {i} is unset but neither failed nor unstepped"
            );
        }
        check_stored(&filled(name), 8);
    }
}

negative_control!(
    stored_values_no_nan_unset_only_failed_or_unstepped,
    "a stepped, running sample holding the unset +inf fails the check",
    expected = "neither failed nor before its first step",
    {
        let mut set = filled("set_state");
        set.sample(3).d_min(f32::INFINITY);
        check_stored(&set, 8);
    }
);

#[test]
fn stored_values_no_nan_negative_inf() {
    check_stored(&filled("set_state"), 8);
}

negative_control!(
    stored_values_no_nan_negative_inf,
    "f16 −inf in d_min's half, a non-finite value other than the unset +inf, fails the check",
    expected = "which only d_min's unset +inf may",
    {
        let mut set = filled("set_state");
        let w = set.simstate(4).packed_a;
        set.sample(4).packed_a((w & 0xffff) | (0xfc00 << 16));
        check_stored(&set, 8);
    }
);

/// Checks that a failed sample's latches are the defined failed-state values: `dE_max = dLz_max = 0.0` and `d_min`
/// unset (payload §1; R-271).
fn check_failed_state(set: &Synthetic, want: &[Known]) {
    for (i, k) in (0u32..).zip(want) {
        if !k.failed() {
            continue;
        }
        let s = set.simstate(i);
        assert_eq!(
            s.packed_b, 0,
            "failed sample {i}: dE_max and dLz_max are not 0.0"
        );
        assert_eq!(
            s.packed_a >> 16,
            u32::from(UNSET),
            "failed sample {i}: d_min is not unset"
        );
    }
}

#[test]
fn fixtures_forced_failure_holds_the_failed_state() {
    check_failed_state(&filled("forced_failure"), &known("forced_failure"));
}

negative_control!(
    fixtures_forced_failure_holds_the_failed_state,
    "a failed sample keeping a nonzero drift latch fails the check",
    expected = "are not 0.0",
    {
        let mut set = filled("forced_failure");
        set.sample(6).drift_max(0.5, 0.0);
        check_failed_state(&set, &known("forced_failure"));
    }
);

/// Checks that the fixtures refuse an unknown name, and that filling `set`, a row of `n` samples, is refused as short.
fn check_refused(set: &mut Synthetic, n: u32) {
    match fixtures::known("no_such_fixture") {
        Ok(_) => panic!("an unknown fixture loaded"),
        Err(e) => assert!(e.contains("no synthetic fixture `no_such_fixture`"), "{e}"),
    }
    match fixtures::fill("set_state", set) {
        Ok(()) => panic!("a fixture filled a row of {n} samples"),
        Err(e) => assert!(
            e.contains(&format!("needs 8 samples, the set has {n}")),
            "{e}"
        ),
    }
}

#[test]
fn fixtures_unknown_or_short_set_is_refused() {
    check_refused(
        &mut Synthetic::flat(Grid::new([7, 1], 1, 0, 8).expect("the row"), 0),
        7,
    );
}

negative_control!(
    fixtures_unknown_or_short_set_is_refused,
    "a row of eight samples is not short",
    expected = "a fixture filled a row of 8 samples",
    check_refused(&mut row(), 8)
);

/// The fixtures' values, accessors and stored-value checks.
/// - debug tooling plan, "Principle", "Synthetic-first": the named synthetic fixtures (a set `state`, a
///   known escaper, a ramp in `energy_drift`, a bitwise-adversarial descriptor, a forced-failure sample) hold what they
///   name, and the generated accessors return the stored values, checked against payload §2's bit layout decoded here
///   by hand (`accessors_*`, `fixture_*`).
/// - with its verify conformed to no stored value of the synthetic and forced-failure samples is
///   NaN, and the only non-finite stored value is `d_min`'s unset f16 +inf, `0x7C00` in bits 16–31 of `packed_a`, held
///   only by a failed sample (`sim_failed` or `decode_failed`, payload §2) or one before its first step
///   (`t_end_step == 0`, payload §2 `times`: "initial: 0"). The scanner below is this file's own, written from payload
///   §1 and §2 and; each misplacement (wrong half, wrong word, wrong sign, wrong sample, f32 +inf) is a control
///   (`stored_values_no_nan_*`). The grep half of the verify: generated Rust and WGSL decide no validity by
///   `isnan` (`no_isnan_in_generated_validity_logic`).
///
/// Each test registers its negative control.
mod fixture_values {
    use std::path::{Path, PathBuf};

    use engine::fixtures;
    use engine::synthetic::Synthetic;
    use kernel::payload::{
        canonical_nan, pb_dE_max, pb_dLz_max, sd_detail, sd_dmin_pair, sd_last_symbol,
        sd_saturated, sd_state, sim_state_from_ftle, tm_t_dmin_step, tm_t_end_step, ReadParams,
        SimStateFTLE,
    };
    use render::raster::Grid;
    use validation::negative_control;

    /// The five fixtures the task's Goal names, by the names `engine::fixtures` gives them.
    const NAMED: [&str; 5] = [
        "set_state",
        "known_escaper",
        "energy_drift_ramp",
        "adversarial_descriptor",
        "forced_failure",
    ];

    /// Payload §2's state codes.
    const ESCAPE: u32 = 0;
    const RUNNING: u32 = 3;
    const SIM_FAILED: u32 = 4;
    const DECODE_FAILED: u32 = 5;

    /// f16 +inf, `d_min`'s unset bits.
    const F16_POS_INF: u16 = 0x7c00;

    /// A row of eight fresh samples, one quad each.
    fn row() -> Synthetic {
        Synthetic::flat(Grid::new([8, 1], 1, 0, 8).expect("the row"), 0)
    }

    fn filled(name: &str) -> Synthetic {
        let mut set = row();
        fixtures::fill(name, &mut set).unwrap_or_else(|e| panic!("{name}: {e}"));
        set
    }

    /// Bits `lo.. lo + width` of `w`.
    fn bits(w: u32, lo: u32, width: u32) -> u32 {
        (w >> lo) & ((1u32 << width) - 1)
    }

    /// The value of the f16 bit pattern `h`, decoded here from IEEE 754 binary16 (no shared helper).
    fn f16_value(h: u16) -> f64 {
        let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
        let exp = i32::from((h >> 10) & 0x1f);
        let man = f64::from(h & 0x3ff);
        match exp {
            0 => sign * man * 2f64.powi(-24),
            31 if man == 0.0 => sign * f64::INFINITY,
            31 => f64::NAN,
            _ => sign * (1.0 + man / 1024.0) * 2f64.powi(exp - 15),
        }
    }

    /// The fixture `name`'s sample `i`, decoded by payload §2's layout: `state` 0–2, `detail` 3–4, `saturated` 5,
    /// `dmin_pair` 6–7, `last_symbol` 8–9.
    fn decoded(w: u32) -> (u32, u32, bool, u32, u32) {
        (
            bits(w, 0, 3),
            bits(w, 3, 2),
            bits(w, 5, 1) == 1,
            bits(w, 6, 2),
            bits(w, 8, 2),
        )
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // the accessors return the stored values.

    /// Checks that each generated accessor of each named fixture's samples returns the field `layout` decodes from the
    /// stored words, and the f16 and u16 halves are payload §2's.
    fn check_accessors(layout: fn(u32) -> (u32, u32, bool, u32, u32)) {
        for name in NAMED {
            let set = filled(name);
            for i in 0..8 {
                let s = set.simstate(i);
                let w = s.packed_a;
                let got = (
                    sd_state(w),
                    sd_detail(w),
                    sd_saturated(w),
                    sd_dmin_pair(w),
                    sd_last_symbol(w),
                );
                assert_eq!(
                    got,
                    layout(w),
                    "`{name}` sample {i}: an accessor disagrees with the stored bits"
                );
                assert_eq!(
                    tm_t_end_step(s.times),
                    s.times & 0xffff,
                    "`{name}` {i}: t_end_step"
                );
                assert_eq!(
                    tm_t_dmin_step(s.times),
                    s.times >> 16,
                    "`{name}` {i}: t_dmin_step"
                );
                // The drift halves are `log16` since payload §2: the value its bits hold is the form's.
                for (got, h, what) in [
                    (pb_dE_max(s.packed_b), s.packed_b as u16, "dE_max"),
                    (pb_dLz_max(s.packed_b), (s.packed_b >> 16) as u16, "dLz_max"),
                ] {
                    let want = f64::from(kernel::payload::log16_to_f32(h));
                    assert!(
                        f64::from(got) == want || (got.is_nan() && want.is_nan()),
                        "`{name}` {i}: {what} reads {got}, its bits {h:#06x} hold {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn accessors_read_the_payload_layout() {
        check_accessors(decoded);
    }

    negative_control!(
        accessors_read_the_payload_layout,
        "a layout with `detail` and `saturated` read one bit off disagrees with the accessors",
        expected = "an accessor disagrees with the stored bits",
        check_accessors(|w| {
            let (s, _, _, p, l) = decoded(w);
            (s, bits(w, 4, 2), bits(w, 6, 1) == 1, p, l)
        })
    );

    /// Every sample of `set` read back through the kernel's read side: `(energy_drift, H(r, p) − E_0)` computed here in
    /// f64 from the stored state, `G = 1` (integrator dd §3.5), and the f32 tolerance of that difference.
    fn drifts(set: &mut Synthetic) -> Vec<(f32, f64, f64)> {
        let params = ReadParams {
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            delta_sync: 0.125,
        };
        (0..8)
            .map(|i| {
                let ic = *set.ic(i);
                let m = [ic.m0, ic.m1, ic.m2].map(f64::from);
                let s = *set.simstate(i);
                let read = sim_state_from_ftle(
                    &s,
                    set.word(i),
                    true,
                    canonical_nan(),
                    false,
                    [ic.m0, ic.m1, ic.m2],
                    &params,
                );
                let r = s.r.map(|v| v.map(f64::from));
                let p = s.p.map(|v| v.map(f64::from));
                let kinetic: f64 = (0..3)
                    .map(|k| (p[k][0].powi(2) + p[k][1].powi(2)) / (2.0 * m[k]))
                    .sum();
                let potential: f64 = [(0, 1), (0, 2), (1, 2)]
                    .iter()
                    .map(|&(a, b)| {
                        let d = ((r[a][0] - r[b][0]).powi(2) + (r[a][1] - r[b][1]).powi(2)).sqrt();
                        m[a] * m[b] / d
                    })
                    .sum();
                let h = kinetic - potential;
                // f32 evaluation of H and the subtraction: a few ulps of the largest operand.
                let tol =
                    16.0 * f64::from(f32::EPSILON) * (kinetic + potential + f64::from(s.E_0).abs());
                (read.energy_drift, h - f64::from(s.E_0), tol)
            })
            .collect()
    }

    /// Checks that the energy-drift fixture's samples read as a ramp: each sample's `energy_drift` is `H(r, p) − E_0` of its
    /// stored state, the drift rises strictly across the row, in equal steps.
    fn check_ramp(set: &mut Synthetic) {
        let d = drifts(set);
        for (i, &(got, want, tol)) in d.iter().enumerate() {
            assert!(
                (f64::from(got) - want).abs() <= tol,
                "sample {i}: energy_drift reads {got}, the stored state gives {want}"
            );
        }
        let steps: Vec<f64> = d
            .windows(2)
            .map(|w| f64::from(w[1].0) - f64::from(w[0].0))
            .collect();
        let mean = steps.iter().sum::<f64>() / steps.len() as f64;
        assert!(mean > 0.0, "the drift does not rise: steps {steps:?}");
        for (k, s) in steps.iter().enumerate() {
            assert!(
                (s - mean).abs() <= d[k].2 + d[k + 1].2,
                "the drift is not a ramp: step {k} is {s}, the mean step {mean}"
            );
        }
    }

    #[test]
    fn fixture_energy_drift_is_a_ramp() {
        check_ramp(&mut filled("energy_drift_ramp"));
        // The accessors' own reading: even steps of 0.4 from the first.
        super::check_ramp(&mut filled("energy_drift_ramp"));
    }

    negative_control!(
        fixture_energy_drift_is_a_ramp,
        "one sample's E_0 nudged off the ramp",
        expected = "the drift is not a ramp",
        {
            let mut set = filled("energy_drift_ramp");
            let e0 = set.simstate(4).E_0;
            set.sample(4).E_0(e0 - 0.1);
            check_ramp(&mut set);
        }
    );

    /// Checks the set-state fixture: its samples hold every `state` code, the six of payload §2 and the reserved 6 and 7.
    fn check_set_state(set: &Synthetic) {
        let mut codes: Vec<u32> = (0..8)
            .map(|i| bits(set.simstate(i).packed_a, 0, 3))
            .collect();
        codes.sort_unstable();
        assert_eq!(
            codes,
            (0..8).collect::<Vec<_>>(),
            "the set states are not every code"
        );
    }

    #[test]
    fn fixture_set_state_holds_every_code() {
        check_set_state(&filled("set_state"));
    }

    negative_control!(
        fixture_set_state_holds_every_code,
        "a set state written twice",
        expected = "the set states are not every code",
        {
            let mut set = filled("set_state");
            set.sample(7).state(0);
            check_set_state(&set);
        }
    );

    /// Checks the known escaper: an escape of each body (payload §2: `detail` the body id, `3` the triple ejection), each
    /// at a completed step (payload §2: "Escape has no step-0 case"), and no escape in any fixture at step 0.
    fn check_escaper(sets: &[(&str, Synthetic)]) {
        for (name, set) in sets {
            for i in 0..8 {
                let s = set.simstate(i);
                if bits(s.packed_a, 0, 3) == ESCAPE {
                    assert!(
                        tm_t_end_step(s.times) > 0,
                        "`{name}` sample {i} escapes at step 0, which payload §2 rules out"
                    );
                }
            }
        }
        let set = &sets
            .iter()
            .find(|(n, _)| *n == "known_escaper")
            .expect("the escaper")
            .1;
        for body in 0..3 {
            assert!(
                (0..8).any(|i| {
                    let w = set.simstate(i).packed_a;
                    bits(w, 0, 3) == ESCAPE && bits(w, 3, 2) == body
                }),
                "the known escaper has no escape of body {body}"
            );
        }
    }

    #[test]
    fn fixture_known_escaper_escapes_each_body() {
        let sets: Vec<(&str, Synthetic)> = NAMED.iter().map(|&n| (n, filled(n))).collect();
        check_escaper(&sets);
    }

    negative_control!(
        fixture_known_escaper_escapes_each_body,
        "an escape recorded at step 0",
        expected = "escapes at step 0",
        {
            let mut set = filled("known_escaper");
            set.sample(0).times(0, 0);
            check_escaper(&[("known_escaper", set)]);
        }
    );

    /// Checks the bitwise-adversarial descriptor: the descriptor all clear and all set (bits 0–9) are both present, each
    /// field takes its least and greatest value, and the reserved bits 10–15 hold zero (payload §2).
    fn check_adversarial(set: &Synthetic) {
        let lows: Vec<u32> = (0..8).map(|i| set.simstate(i).packed_a & 0xffff).collect();
        assert!(
            lows.contains(&0) && lows.contains(&0x3ff),
            "no all-clear and all-set descriptor: {lows:x?}"
        );
        for (field, lo, width) in [
            ("state", 0, 3),
            ("detail", 3, 2),
            ("saturated", 5, 1),
            ("dmin_pair", 6, 2),
            ("last_symbol", 8, 2),
        ] {
            let vals: Vec<u32> = lows.iter().map(|&w| bits(w, lo, width)).collect();
            let max = (1u32 << width) - 1;
            assert!(
                vals.contains(&0) && vals.contains(&max),
                "`{field}` does not reach 0 and {max}: {vals:?}"
            );
        }
        for (i, &w) in lows.iter().enumerate() {
            assert_eq!(
                bits(w, 10, 6),
                0,
                "sample {i}: a reserved bit is set in {w:#06x}"
            );
        }
    }

    #[test]
    fn fixture_adversarial_descriptor_spans_each_field() {
        check_adversarial(&filled("adversarial_descriptor"));
    }

    negative_control!(
        fixture_adversarial_descriptor_spans_each_field,
        "a contaminated reserved bit (bit 12), which every sd_* accessor masks",
        expected = "a reserved bit is set",
        {
            let mut set = filled("adversarial_descriptor");
            let w = set.simstate(2).packed_a;
            set.sample(2).packed_a(w | 1 << 12);
            check_adversarial(&set);
        }
    );

    /// Checks the forced-failure fixture: every sample is failed, both failed states occur, and each holds payload §1's
    /// failed-state values: `dE_max` and `dLz_max` 0.0, `d_min` the unset bits `0x7C00`.
    fn check_forced_failure(set: &Synthetic) {
        let mut states = std::collections::BTreeSet::new();
        for i in 0..8 {
            let s = set.simstate(i);
            let state = bits(s.packed_a, 0, 3);
            assert!(
                state == SIM_FAILED || state == DECODE_FAILED,
                "sample {i} is not failed: {state}"
            );
            states.insert(state);
            assert_eq!(
                f16_value(s.packed_b as u16),
                0.0,
                "sample {i}: dE_max is not 0.0"
            );
            assert_eq!(
                f16_value((s.packed_b >> 16) as u16),
                0.0,
                "sample {i}: dLz_max is not 0.0"
            );
            assert_eq!(
                (s.packed_a >> 16) as u16,
                F16_POS_INF,
                "sample {i}: d_min is not unset"
            );
        }
        assert_eq!(states.len(), 2, "not both failed states: {states:?}");
    }

    #[test]
    fn fixture_forced_failure_holds_the_failed_state() {
        check_forced_failure(&filled("forced_failure"));
    }

    negative_control!(
        fixture_forced_failure_holds_the_failed_state,
        "a failed sample keeping the drift that failed it in dE_max",
        expected = "dE_max is not 0.0",
        {
            let mut set = filled("forced_failure");
            set.sample(5).drift_max(3.5, 0.0);
            check_forced_failure(&set);
        }
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // no stored NaN; the one non-finite value, and where it may sit.

    /// The members of `SimStateFTLE` and `ICDescriptor` this scanner has a rule for, in the ledger's order. A new member
    /// makes `check_members` fail, so it cannot pass unscanned.
    const SIMSTATE_MEMBERS: [&str; 25] = [
        "r",
        "p",
        "r_sh",
        "p_sh",
        "S",
        "theta",
        "mean_y",
        "C_ty",
        "E_0",
        "Lz_0",
        "packed_a",
        "packed_b",
        "times",
        "total_substeps",
        // the budget word and the regularised drift (payload §1): u32s, no f32, so no float rule
        "budget_bits",
        "dE_reg",
        "closure_min",
        "closure_step",
        "_reserved",
        // the collision floor's u32 record (payload §1): no f32, so no float rule, and no f16
        "coll_floor_bits",
        // the escape rule's lagged n̂ register (payload §1): three f32s, under the float rule
        "_nhat_lag_0",
        "_nhat_lag_1",
        "_nhat_lag_2",
        // the re-boot's exact d_min latch and its march bits (payload §1, "Payload purity"): u32s, no f32, so
        // no float rule
        "_dmin_d2",
        "_march_bits",
    ];
    const IC_MEMBERS: [&str; 13] = [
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
        "_pad",
    ];

    fn check_members() {
        for s in ledger::payload::structs() {
            let names: Vec<&str> = s.members.iter().map(|m| m.name).collect();
            match s.name {
                "SimStateFTLE" => assert_eq!(
                    names, SIMSTATE_MEMBERS,
                    "SimStateFTLE has members this scan has no rule for"
                ),
                "ICDescriptor" => assert_eq!(
                    names, IC_MEMBERS,
                    "ICDescriptor has members this scan has no rule for"
                ),
                _ => {}
            }
        }
    }

    /// The f32 members of a stored `SimStateFTLE`, by name.
    fn simstate_floats(s: &SimStateFTLE) -> Vec<(String, f32)> {
        let mut out = Vec::new();
        for (name, v) in [("r", s.r), ("p", s.p), ("r_sh", s.r_sh), ("p_sh", s.p_sh)] {
            for (k, c) in v.iter().flatten().enumerate() {
                out.push((format!("{name}[{k}]"), *c));
            }
        }
        for (name, v) in [
            ("S", s.S),
            ("theta", s.theta),
            ("mean_y", s.mean_y),
            ("C_ty", s.C_ty),
            ("E_0", s.E_0),
            ("Lz_0", s.Lz_0),
            ("closure_min", s.closure_min),
            ("_nhat_lag_0", s._nhat_lag_0),
            ("_nhat_lag_1", s._nhat_lag_1),
            ("_nhat_lag_2", s._nhat_lag_2),
        ] {
            out.push((name.to_owned(), v));
        }
        out
    }

    /// Checks the first `n` samples of `set`:
    /// - every stored f32, of `SimStateFTLE` and `ICDescriptor`, is finite (no NaN, and no ±inf: the one exception is
    ///   an f16);
    /// - `packed_b`'s two `log16` halves, `dE_max` and `dLz_max`, read finite (every code does: [`check_every_drift_code`]);
    /// - `packed_a`'s bits 0–15 are the descriptor, whose reserved bits 10–15 are zero, so no f16 lands there;
    /// - `packed_a`'s bits 16–31, `d_min`, are never NaN or −inf, and are +inf only as exactly `0x7C00` on a `sim_failed` or
    ///   `decode_failed` sample or one whose `t_end_step` is 0.
    fn check_stored(set: &mut Synthetic, n: u32) {
        check_members();
        for i in 0..n {
            let s = *set.simstate(i);
            for (name, v) in simstate_floats(&s) {
                assert!(!v.is_nan(), "sample {i}: SimState `{name}` is NaN");
                assert!(
                    v.is_finite(),
                    "sample {i}: SimState `{name}` is {v}, not finite"
                );
            }
            let ic = *set.ic(i);
            for (k, v) in [
                ic.m0,
                ic.m1,
                ic.m2,
                ic.q_mass,
                ic.rho_mag,
                ic.lambda_mag,
                ic.rho_ratio,
                ic.rho_angle,
                ic.K_0,
                ic.V_0,
                ic.virial_ratio,
                ic.r_min_pair_0,
            ]
            .into_iter()
            .enumerate()
            {
                assert!(
                    !v.is_nan(),
                    "sample {i}: ICDescriptor `{}` is NaN",
                    IC_MEMBERS[k]
                );
                assert!(
                    v.is_finite(),
                    "sample {i}: ICDescriptor `{}` is {v}, not finite",
                    IC_MEMBERS[k]
                );
            }
            check_drift_half(i, "dE_max", s.packed_b, 0, pb_dE_max);
            check_drift_half(i, "dLz_max", s.packed_b, 16, pb_dLz_max);
            let low = s.packed_a & 0xffff;
            assert_eq!(
                bits(low, 10, 6),
                0,
                "sample {i}: packed_a bits 0–15 hold {low:#06x}, reserved bits set"
            );
            let h = (s.packed_a >> 16) as u16;
            let v = f16_value(h);
            assert!(!v.is_nan(), "sample {i}: d_min holds the f16 NaN {h:#06x}");
            if !v.is_finite() {
                assert_eq!(
                    h, F16_POS_INF,
                    "sample {i}: d_min holds {h:#06x}, not +inf 0x7C00"
                );
                let state = bits(s.packed_a, 0, 3);
                let failed = state == SIM_FAILED || state == DECODE_FAILED;
                assert!(
                failed || tm_t_end_step(s.times) == 0,
                "sample {i}: d_min is unset on a sample neither failed nor before its first step (state {state}, \
                 step {})",
                tm_t_end_step(s.times)
            );
            }
        }
    }

    /// Checks that the drift half `what` of sample `i`'s `packed_b` word `w` (bits `lo.. lo + 16`), read by `read`, is
    /// not NaN and is finite: only d_min may be +inf. `read` is the accessor the views use; the controls pass another.
    fn check_drift_half(i: u32, what: &str, w: u32, lo: u32, read: fn(u32) -> f32) {
        let h = bits(w, lo, 16);
        let v = read(w);
        assert!(!v.is_nan(), "sample {i}: {what} holds NaN, {h:#06x}");
        assert!(
            v.is_finite(),
            "sample {i}: {what} holds the non-finite {h:#06x}; only d_min may be +inf"
        );
    }

    /// Checks [`check_drift_half`] on every one of the 2^16 patterns the half `what` (bits `lo.. lo + 16` of
    /// `packed_b`) can store, read by `read`, the other half zero.
    ///
    /// The drift halves are `log16` codes (payload §2), and every code decodes to a finite value, so no stored bits can
    /// put a NaN or an infinity in them: a stored-value check cannot fail there, whatever a writer stores. This checks
    /// that construction over the whole code space; it fails the day a code decodes non-finite.
    fn check_every_drift_code(what: &str, lo: u32, read: fn(u32) -> f32) {
        for h in 0..=u32::from(u16::MAX) {
            check_drift_half(0, what, h << lo, lo, read);
        }
    }

    #[test]
    fn stored_values_no_nan_every_fixture() {
        for name in NAMED {
            check_stored(&mut filled(name), 8);
        }
    }

    negative_control!(
        stored_values_no_nan_every_fixture,
        "a forced failure storing the NaN energy that failed it in E_0",
        expected = "SimState `E_0` is NaN",
        {
            let mut set = filled("forced_failure");
            set.sample(3).E_0(f32::NAN);
            check_stored(&mut set, 8);
        }
    );

    #[test]
    fn stored_values_no_nan_ic() {
        check_stored(&mut filled("set_state"), 8);
    }

    negative_control!(
        stored_values_no_nan_ic,
        "a NaN in the ICDescriptor",
        expected = "ICDescriptor `K_0` is NaN",
        {
            let mut set = filled("set_state");
            set.ic(1).K_0 = f32::NAN;
            check_stored(&mut set, 8);
        }
    );

    #[test]
    fn stored_values_no_nan_f32_inf() {
        check_stored(&mut filled("known_escaper"), 8);
    }

    negative_control!(
        stored_values_no_nan_f32_inf,
        "an f32 +inf (closure_min): the one +inf is d_min's f16",
        expected = "SimState `closure_min` is inf, not finite",
        {
            let mut set = filled("known_escaper");
            set.sample(2).closure_min(f32::INFINITY);
            check_stored(&mut set, 8);
        }
    );

    #[test]
    fn stored_values_no_nan_dmin_f16_nan() {
        check_stored(&mut filled("adversarial_descriptor"), 8);
    }

    negative_control!(
        stored_values_no_nan_dmin_f16_nan,
        "an f16 NaN, 0x7E00, in d_min's half",
        expected = "d_min holds the f16 NaN",
        {
            let mut set = filled("adversarial_descriptor");
            let w = set.simstate(6).packed_a;
            set.sample(6).packed_a((w & 0xffff) | 0x7e00 << 16);
            check_stored(&mut set, 8);
        }
    );

    #[test]
    fn stored_values_no_nan_inf_not_in_de_max() {
        check_stored(&mut filled("forced_failure"), 8);
        check_every_drift_code("dE_max", 0, pb_dE_max);
    }

    negative_control!(
    stored_values_no_nan_inf_not_in_de_max,
    "dE_max's half read as an f16 (bits 0–15 of packed_b, as before log16), where 0x7C00 is +inf",
    expected = "dE_max holds the non-finite 0x7c00",
    {
        check_every_drift_code("dE_max", 0, |w| kernel::payload::unpack2x16float(w)[0]);
    }
);

    #[test]
    fn stored_values_no_nan_inf_not_in_dlz_max() {
        check_stored(&mut filled("forced_failure"), 8);
        check_every_drift_code("dLz_max", 16, pb_dLz_max);
    }

    negative_control!(
    stored_values_no_nan_inf_not_in_dlz_max,
    "dLz_max's half read as an f16 (bits 16–31 of packed_b, as before log16), where 0x7C00 is +inf",
    expected = "dLz_max holds the non-finite 0x7c00",
    {
        check_every_drift_code("dLz_max", 16, |w| kernel::payload::unpack2x16float(w)[1]);
    }
);

    #[test]
    fn stored_values_no_nan_inf_not_in_descriptor_half() {
        check_stored(&mut filled("forced_failure"), 8);
    }

    negative_control!(
        stored_values_no_nan_inf_not_in_descriptor_half,
        "0x7C00 in bits 0–15 of packed_a, the descriptor's half, not d_min's",
        expected = "reserved bits set",
        {
            let mut set = filled("forced_failure");
            let w = set.simstate(4).packed_a;
            set.sample(4)
                .packed_a((w & 0xffff_0000) | 0x7c00 | bits(w, 0, 10));
            check_stored(&mut set, 8);
        }
    );

    #[cfg(feature = "controls")]
    mod stored_values_no_nan_negative_inf_on_a_failed_sample {
        use super::*;

        negative_control!(
            stored_values_no_nan_inf_not_in_descriptor_half,
            "f16 −inf, 0xFC00, in a failed sample's d_min half",
            expected = "not +inf 0x7C00",
            {
                let mut set = filled("forced_failure");
                let w = set.simstate(2).packed_a;
                set.sample(2).packed_a((w & 0xffff) | 0xfc00 << 16);
                check_stored(&mut set, 8);
            }
        );
    }

    #[test]
    fn stored_values_no_nan_unset_before_first_step() {
        // A fresh row: every sample running, before its first step, `d_min` unset. allows it.
        let mut set = row();
        for i in 0..8 {
            assert_eq!(
                (set.simstate(i).packed_a >> 16) as u16,
                F16_POS_INF,
                "a fresh sample's d_min is unset"
            );
            assert_eq!(bits(set.simstate(i).packed_a, 0, 3), RUNNING);
        }
        check_stored(&mut set, 8);
    }

    negative_control!(
        stored_values_no_nan_unset_before_first_step,
        "a running sample one step in, d_min still unset",
        expected = "neither failed nor before its first step",
        {
            let mut set = row();
            set.sample(5).times(1, 0);
            check_stored(&mut set, 8);
        }
    );

    #[test]
    fn stored_values_no_nan_unset_on_failed_after_steps() {
        // A sim_failed sample many steps in keeps d_min unset: allowed, it is failed.
        let mut set = filled("forced_failure");
        let s = *set.simstate(1);
        assert!(tm_t_end_step(s.times) > 0 && bits(s.packed_a, 0, 3) == SIM_FAILED);
        check_stored(&mut set, 8);
    }

    negative_control!(
    stored_values_no_nan_unset_on_failed_after_steps,
    "a reserved state code, 6, stepped, with d_min unset: untrusted, but not one of payload §2's failed states",
    expected = "neither failed nor before its first step",
    {
        let mut set = filled("forced_failure");
        set.sample(1).state(6);
        check_stored(&mut set, 8);
    }
);

    #[cfg(feature = "controls")]
    mod stored_values_no_nan_unset_on_valid_outcome {
        use super::*;

        negative_control!(
            stored_values_no_nan_f32_inf,
            "an escape at step 120 holding the unset +inf",
            expected = "neither failed nor before its first step",
            {
                let mut set = filled("known_escaper");
                set.sample(0).d_min(f32::INFINITY);
                check_stored(&mut set, 8);
            }
        );
    }

    /// Checks that `d_min` set to `v` through the generated packer stores the bits `want` in bits 16–31 of `packed_a`.
    fn check_unset_bits(v: f32, want: u16) {
        let mut set = row();
        set.sample(0).state(SIM_FAILED).d_min(v);
        let got = (set.simstate(0).packed_a >> 16) as u16;
        assert_eq!(got, want, "d_min({v}) stores {got:#06x}, not {want:#06x}");
    }

    #[test]
    fn unset_is_written_as_its_bits() {
        check_unset_bits(f32::INFINITY, F16_POS_INF);
    }

    negative_control!(
        unset_is_written_as_its_bits,
        "the largest finite f16 is not the unset value",
        expected = "not 0x7c00",
        check_unset_bits(65504.0, F16_POS_INF)
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // the grep: no `isnan` in validity logic of the generated Rust and WGSL.

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Every generated source file: a `.rs` or `.wgsl` whose path, under `crates/`, has a component named `generated`
    /// or `generated.rs`.
    fn generated_files() -> Vec<PathBuf> {
        fn walk(dir: &Path, inside: bool, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for e in entries.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if name == "target" || name.starts_with('.') {
                    continue;
                }
                let here = inside || name == "generated" || name == "generated.rs";
                if p.is_dir() {
                    walk(&p, here, out);
                } else if here && (name.ends_with(".rs") || name.ends_with(".wgsl")) {
                    out.push(p);
                }
            }
        }
        let mut out = Vec::new();
        walk(&root().join("crates"), false, &mut out);
        out.sort();
        out
    }

    /// Checks `text`, the source `path`: WGSL holds no `isnan`/`isNan` at all; in Rust every `is_nan` sits in a function
    /// whose name begins `set_`, a write-side storage guard (refuse or replace a NaN before storing it), never in a
    /// reader, a `has_*` const or a validity predicate.
    fn check_no_isnan(path: &str, text: &str) {
        let wgsl = path.ends_with(".wgsl");
        let mut current_fn = String::new();
        for (k, line) in text.lines().enumerate() {
            if let Some(at) = line.find("fn ") {
                let rest = &line[at + 3..];
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    current_fn = name;
                }
            }
            let code = line.split("//").next().unwrap_or("");
            if wgsl {
                assert!(
                    !code.contains("isnan") && !code.contains("isNan"),
                    "{path}:{}: isnan in generated WGSL",
                    k + 1
                );
            } else if code.contains("is_nan") {
                assert!(
                    current_fn.starts_with("set_"),
                    "{path}:{}: is_nan in `{current_fn}`, which is no write-side guard",
                    k + 1
                );
            }
        }
    }

    #[test]
    fn no_isnan_in_generated_validity_logic() {
        let files = generated_files();
        assert!(
            files
                .iter()
                .any(|p| p.ends_with("kernel/src/payload/generated.rs"))
                && files
                    .iter()
                    .any(|p| p.ends_with("render/frag/generated/payload_unpack.wgsl")),
            "the generated files were not found: {files:?}"
        );
        for p in files {
            let text =
                std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            check_no_isnan(&p.display().to_string(), &text);
        }
    }

    negative_control!(
        no_isnan_in_generated_validity_logic,
        "a generated validity predicate deciding by is_nan",
        expected = "which is no write-side guard",
        check_no_isnan(
            "generated.rs",
            "pub fn ftle_valid(v: f32) -> bool {\n    !v.is_nan()\n}\n"
        )
    );
}
