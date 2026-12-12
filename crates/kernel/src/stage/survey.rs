//! The survey entry: deep zoom's layer 0 on the GPU (deep_zoom §3; systems_architecture §5.5). A flat grid of equal
//! quads covers the view, each quad dispatched as one workgroup of `N² = 64` threads (`N = 8`), one thread per texel,
//! so lane `l` of workgroup `q` is sample `64·q + l` of the copy, the quad's texels row by row.
//!
//! **Records in, never a decode** (lowering Part 3, "The record and table contract"). Each sample's starting state is
//! its record, `(m, r, p)` formed on the CPU in f64 and narrowed once, followed by its stop index `k_stop`
//! ([`record_words`]). The entry reads the record and integrates it; nothing here maps a window point, evaluates a
//! chart or decodes, and `tests/discipline_lint.rs` holds the entry's call graph to that.
//!
//! **One copy per dispatch** (systems_architecture §5.5). The `SimState` buffer holds every copy, copy-major: slot
//! `copy_index·samples + i`. `copy_index` is a uniform ([`SurveyUniforms::slice`]); the entry has no loop over copies,
//! and the host dispatches it once per copy. [`resolve`] runs after the copies, the only writer of the quad's
//! `QuadReduction`.
//!
//! **In place** (scheduler_contract Part 1). The march writes each sample's own slot of the `SimState` buffer; there is
//! no second `SimState` buffer. A slot the latch calls finished (`crate::driver::terminal::finished`) is not touched,
//! so a `sim_failed`, `decode_failed` or `collision` sample, or one `bounded` at the horizon, is never marched again.
//! The host writes every slot before the first dispatch: [`fresh`] for a sample to march, the decode's failed state for
//! one whose decode failed, so the kernel reads no decode tag. The plan is unclear here (the march is in place and
//! re-dispatch is gated); chose to march an unfinished slot from its record to `k_stop` on each dispatch of the
//! unchunked entries, because resuming Heggie without its carried state re-registers (pitfalls §4). A march cut
//! across dispatches is [`survey_chunk`]'s, which keeps the carried state in a buffer of its own.
//!
//! **The word buffer** is its own binding, bound only by [`survey_word`]: the same march through
//! `integrate_word_owned_to`, crossing detection at every accepted substep, the sample's word kept in a local ([`OneWord`])
//! and stored at its slot when the march ends. [`survey`] binds no word buffer and its `SimState` words are the
//! same.
//!
//! **No workgroup memory**: nothing here is shared between lanes. The passthrough path that compiles Metal's compute
//! with fast-math off gives workgroup memory no length (`engine::compute`), so declaring any would refuse the
//! pipeline there.
//!
//! **The occupant** is the default, Heggie × RK4 under Eq. 22, at [`FieldValues`], the values the CPU field marches
//! with.

use spirv_std::glam::{UVec3, UVec4};
use spirv_std::spirv;

use crate::decode::Ic;
use crate::detect::collision::CollisionRadius;
use crate::driver::advance::Advance;
use crate::driver::cadence::WrapperCadence;
use crate::driver::carried::Carried;
use crate::driver::substep::NsubThresholds;
use crate::driver::terminal::finished;
use crate::driver::wrapper::{
    integrate_detecting_to, integrate_owned_for_work, integrate_resumed_owned_work,
    integrate_word_owned_to, monitored, WrapperUniforms,
};
use crate::payload::{
    half, pack_times, set_d_min_unset, set_dmin_pair, set_state, tm_t_end_step, SimStateBase,
    SD_DMIN_PAIR_SENTINEL, SIM_STATE_BASE_SIZE, STATE_RUNNING,
};
use crate::regularisation::az::{AzConfig, AzParams, AzReal};
use crate::regularisation::heggie::{HgConfig, HgParams, DEFAULT_TIME};
use crate::regularisation::logh::{LhConfig, LhParams};
use crate::regularisation::pairs::DefaultOccupant;
use crate::regularisation::pairs::LogHMode;
use crate::regularisation::sync::delta_ref;
use crate::stage::decode::{ic_words, read_ic_at};
use crate::word::WordBuffer;

/// Heggie's step-control values the survey marches with, at either width: the CPU field's
/// (`engine::field::heggie_params`) at f32. The plan is unclear here: Heggie's values are calibrations with no register
/// entry; chose the CPU field's, so the GPU marches the occupant the CPU reference marches, and f64's `tiny` is the
/// reference `1e-300`.
#[derive(Clone, Copy, Debug)]
pub struct FieldValues;

impl HgConfig for FieldValues {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
        HgParams {
            eta,
            delta_sync,
            delta_ref: delta_ref::<R>(),
            tiny: R::at_width(1e-37, 1e-300),
            predictive_f: R::at_width(0.02, 0.02),
            step_budget_rate: R::at_width(4e4, 4e4),
            n_min: 100_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
            time: DEFAULT_TIME,
        }
    }
}

/// Aarseth–Zare's values for the survey: [`FieldValues`]'s, field for field. The other regularised entries
/// ([`super::survey_variants`]) march at the values the default is measured at, so a pair differs from the default's in
/// its regularisation alone.
#[derive(Clone, Copy, Debug)]
pub struct FieldAz;

impl AzConfig for FieldAz {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R> {
        let v = <FieldValues as HgConfig>::params::<R>(delta_sync, eta);
        AzParams {
            eta: v.eta,
            delta_sync: v.delta_sync,
            tiny: v.tiny,
            predictive_f: v.predictive_f,
            step_budget_rate: v.step_budget_rate,
            n_min: v.n_min,
            clamp: v.clamp,
            secant_tries: v.secant_tries,
            bisect_tries: v.bisect_tries,
        }
    }
}

/// logH's values for the survey, in its logH mode: [`FieldValues`]'s, field for field (see [`FieldAz`]).
#[derive(Clone, Copy, Debug)]
pub struct FieldLogH;

impl LhConfig for FieldLogH {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> LhParams<R> {
        let v = <FieldValues as HgConfig>::params::<R>(delta_sync, eta);
        LhParams {
            eta: v.eta,
            delta_sync: v.delta_sync,
            delta_ref: v.delta_ref,
            tiny: v.tiny,
            predictive_f: v.predictive_f,
            step_budget_rate: v.step_budget_rate,
            n_min: v.n_min,
            clamp: v.clamp,
            secant_tries: v.secant_tries,
            bisect_tries: v.bisect_tries,
            mode: LogHMode::LogH,
        }
    }
}

/// The survey's occupant: Heggie × RK4 under Eq. 22 at [`FieldValues`].
pub type SurveyOccupant = DefaultOccupant<FieldValues>;

/// The survey's per-dispatch uniform, two 16-byte rows of words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SurveyUniforms {
    /// `x`: `dt_macro`'s f32 bits; `y`: `horizon_steps`; `z`: `N_max`; `w`: the stop option, 1 on and 0 off.
    pub key: UVec4,
    /// `x`: the samples in one copy, `64 ×` the quads; `y`: `copy_index`; `z`: `r_coll²`'s f32 bits; `w`: its root's.
    pub slice: UVec4,
}

impl SurveyUniforms {
    /// The uniform of the loop values `loop_values` (their thresholds bound apart), the collision threshold `radius`,
    /// the stop option, `samples` per copy and the copy `copy_index`.
    #[inline]
    pub fn new(
        loop_values: &WrapperUniforms<f32>,
        radius: CollisionRadius,
        stop_on_escape: bool,
        samples: u32,
        copy_index: u32,
    ) -> Self {
        SurveyUniforms {
            key: UVec4::new(
                loop_values.dt_macro.to_bits(),
                loop_values.horizon_steps,
                loop_values.n_max,
                u32::from(stop_on_escape),
            ),
            slice: UVec4::new(
                samples,
                copy_index,
                radius.squared().to_bits(),
                radius.root().to_bits(),
            ),
        }
    }

    /// The loop values, with `thresholds` the dispatch's table.
    #[inline]
    pub fn loop_values(&self, thresholds: &NsubThresholds) -> WrapperUniforms<f32> {
        WrapperUniforms {
            dt_macro: f32::from_bits(self.key.x),
            horizon_steps: self.key.y,
            n_max: self.key.z,
            thresholds: *thresholds,
        }
    }

    /// The collision threshold.
    #[inline]
    pub fn radius(&self) -> CollisionRadius {
        CollisionRadius::from_parts(f32::from_bits(self.slice.z), f32::from_bits(self.slice.w))
    }

    /// The stop option.
    #[inline]
    pub fn stop_on_escape(&self) -> bool {
        self.key.w != 0
    }

    /// The samples in one copy.
    #[inline]
    pub fn samples(&self) -> u32 {
        self.slice.x
    }

    /// The copy this dispatch marches.
    #[inline]
    pub fn copy_index(&self) -> u32 {
        self.slice.y
    }
}

/// The words of one record: the `(m, r, p)` of [`ic_words`], then `k_stop`.
#[inline]
pub fn record_words() -> usize {
    ic_words() + 1
}

/// The words of one `SimStateBase` slot, its stored size at f32 over 4: 32.
#[inline]
pub fn state_words() -> usize {
    SIM_STATE_BASE_SIZE / 4
}

/// The slot a sample takes before its first march: `running` at `t_end_step = 0`, `d_min` unset and `dmin_pair` its
/// sentinel, every other word 0. A zeroed slot would read `escape` (state 0), which the latch calls finished under the
/// stop option, so the host writes this one.
#[inline]
pub fn fresh() -> SimStateBase {
    SimStateBase {
        packed_a: set_dmin_pair(
            set_d_min_unset(set_state(0, STATE_RUNNING)),
            SD_DMIN_PAIR_SENTINEL,
        ),
        times: pack_times(0, 0),
        ..SimStateBase::default()
    }
}

#[inline]
fn put(out: &mut [u32], at: usize, v: f32) {
    out[at] = v.to_bits();
}

#[inline]
fn get(words: &[u32], at: usize) -> f32 {
    f32::from_bits(words[at])
}

/// Writes `s` into `out` from word `at` in the stored layout: every member in the ledger's order, one word each,
/// `closure_step` and `_reserved` sharing one, `closure_step` in its low half. Word by word, never by `offset_of!`:
/// on the GPU the struct is a value whose 16-bit members are u32s (`crate::payload::U16Field`), so its offsets past
/// them are not the stored layout's. `engine`'s `tests/flat_grid.rs` holds these words to the host struct's bytes.
#[inline]
pub fn store_state(out: &mut [u32], at: usize, s: &SimStateBase) {
    put(out, at, s.r[0][0]);
    put(out, at + 1, s.r[0][1]);
    put(out, at + 2, s.r[1][0]);
    put(out, at + 3, s.r[1][1]);
    put(out, at + 4, s.r[2][0]);
    put(out, at + 5, s.r[2][1]);
    put(out, at + 6, s.p[0][0]);
    put(out, at + 7, s.p[0][1]);
    put(out, at + 8, s.p[1][0]);
    put(out, at + 9, s.p[1][1]);
    put(out, at + 10, s.p[2][0]);
    put(out, at + 11, s.p[2][1]);
    put(out, at + 12, s.S);
    put(out, at + 13, s.theta);
    put(out, at + 14, s.mean_y);
    put(out, at + 15, s.C_ty);
    put(out, at + 16, s.E_0);
    put(out, at + 17, s.Lz_0);
    out[at + 18] = s.packed_a;
    out[at + 19] = s.packed_b;
    out[at + 20] = s.times;
    out[at + 21] = s.total_substeps;
    out[at + 22] = s.budget_bits;
    out[at + 23] = s.dE_reg;
    put(out, at + 24, s.closure_min);
    out[at + 25] = (u32::from(s.closure_step) & 0xffff) | (u32::from(s._reserved) << 16);
    out[at + 26] = s.coll_floor_bits;
    put(out, at + 27, s._nhat_lag_0);
    put(out, at + 28, s._nhat_lag_1);
    put(out, at + 29, s._nhat_lag_2);
    out[at + 30] = s._dmin_d2;
    out[at + 31] = s._march_bits;
}

/// The `SimStateBase` [`store_state`] wrote from word `at` of `words`.
#[inline]
pub fn load_state(words: &[u32], at: usize) -> SimStateBase {
    let shared = words[at + 25];
    SimStateBase {
        r: [
            [get(words, at), get(words, at + 1)],
            [get(words, at + 2), get(words, at + 3)],
            [get(words, at + 4), get(words, at + 5)],
        ],
        p: [
            [get(words, at + 6), get(words, at + 7)],
            [get(words, at + 8), get(words, at + 9)],
            [get(words, at + 10), get(words, at + 11)],
        ],
        S: get(words, at + 12),
        theta: get(words, at + 13),
        mean_y: get(words, at + 14),
        C_ty: get(words, at + 15),
        E_0: get(words, at + 16),
        Lz_0: get(words, at + 17),
        packed_a: words[at + 18],
        packed_b: words[at + 19],
        times: words[at + 20],
        total_substeps: words[at + 21],
        budget_bits: words[at + 22],
        dE_reg: words[at + 23],
        closure_min: get(words, at + 24),
        closure_step: half(shared),
        _reserved: half(shared >> 16),
        coll_floor_bits: words[at + 26],
        _nhat_lag_0: get(words, at + 27),
        _nhat_lag_1: get(words, at + 28),
        _nhat_lag_2: get(words, at + 29),
        _dmin_d2: words[at + 30],
        _march_bits: words[at + 31],
        _tail: Default::default(),
    }
}

/// Whether the slot from word `at` of `states` is finished under `u` (`crate::driver::terminal::finished`): the gate
/// every dispatch reads before it marches.
#[inline]
pub fn slot_finished(states: &[u32], at: usize, u: &SurveyUniforms) -> bool {
    let s = load_state(states, at);
    finished(
        s.packed_a,
        s.times,
        s.budget_bits,
        u.key.y,
        u.stop_on_escape(),
    )
}

/// The record from word `at` of `records`: its `(m, r, p)` and `k_stop`.
#[inline]
pub fn read_record(records: &[u32], at: usize) -> (Ic<f32>, u32) {
    (read_ic_at(records, at), records[at + ic_words()])
}

/// The march of one record, `ic` to `k_stop`, under `u` and `thresholds`: the wrapper's, at f32, with its own
/// cadence, the default escape rule and the key's collision threshold and stop option. The CPU reference calls this
/// same function.
#[inline]
pub fn march(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
) -> SimStateBase {
    march_ordinary::<SurveyOccupant>(ic, k_stop, u, thresholds)
}

/// [`march`] by the occupant `A`: the baked variants' march ([`super::survey_variants`]).
#[inline]
pub fn march_ordinary<A: Advance>(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
) -> SimStateBase {
    integrate_detecting_to::<A, f32>(
        ic,
        &u.loop_values(thresholds),
        u.radius(),
        k_stop,
        u.stop_on_escape(),
    )
}

/// The words of one sample's carried regularised state ([`Carried`] at f32): its fourteen floats, then its four counts.
#[inline]
pub fn carried_words() -> usize {
    18
}

/// Writes `c` into `out` from word `at`, in [`Carried`]'s field order.
#[inline]
pub fn store_carried(out: &mut [u32], at: usize, c: &Carried<f32>) {
    let mut k = 0;
    while k < 14 {
        out[at + k] = c.x[k].to_bits();
        k += 1;
    }
    out[at + 14] = c.steps;
    out[at + 15] = c.re_registrations;
    out[at + 16] = c.registered;
    out[at + 17] = c.reserved;
}

/// The carried state from word `at` of `words`, [`store_carried`]'s inverse.
#[inline]
pub fn load_carried(words: &[u32], at: usize) -> Carried<f32> {
    let mut c = Carried::<f32>::unregistered();
    let mut k = 0;
    while k < 14 {
        c.x[k] = f32::from_bits(words[at + k]);
        k += 1;
    }
    c.steps = words[at + 14];
    c.re_registrations = words[at + 15];
    c.registered = words[at + 16];
    c.reserved = words[at + 17];
    c
}

/// The chunked survey's per-dispatch uniform: [`SurveyUniforms`]' two rows, then `chunk.x`, the substeps a thread may
/// take in one dispatch before it stops at the next macro-step boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct ChunkUniforms {
    /// [`SurveyUniforms::key`].
    pub key: UVec4,
    /// [`SurveyUniforms::slice`].
    pub slice: UVec4,
    /// `x`: the work bound in substeps; `y`, `z`, `w` zero.
    pub chunk: UVec4,
}

impl ChunkUniforms {
    /// `survey` with a bound of `work` substeps a thread per dispatch.
    #[inline]
    pub fn new(survey: &SurveyUniforms, work: u32) -> Self {
        ChunkUniforms {
            key: survey.key,
            slice: survey.slice,
            chunk: UVec4::new(work, 0, 0, 0),
        }
    }

    /// The survey uniform inside.
    #[inline]
    pub fn survey(&self) -> SurveyUniforms {
        SurveyUniforms {
            key: self.key,
            slice: self.slice,
        }
    }
}

/// Whether the slot at word `at` needs no further chunk: finished, or at the macro-step it stops on, `k_stop` or the
/// horizon. A slot not yet marched at all is never settled by this alone (a stop of 0 is settled before its first
/// march): the host runs one dispatch before it asks.
#[inline]
pub fn slot_settled(states: &[u32], at: usize, k_stop: u32, u: &SurveyUniforms) -> bool {
    let limit = if k_stop < u.key.y { k_stop } else { u.key.y };
    let completed = tm_t_end_step(load_state(states, at).times);
    slot_finished(states, at, u) || completed >= limit
}

/// One chunk of a record's march: from `stored`, the slot as the last chunk left it, with `carried`, its regularised
/// state, until `work` substeps have been taken or the march reaches `k_stop` or the horizon, whichever is first. The
/// chunk ends at a macro-step boundary: the first at which `work` substeps have been taken, so a thread's work in one
/// dispatch is under `work` plus one macro-step's. A macro-step is the unit: an occupant that owns its time mapping
/// (Heggie) takes as many steps in one as its step rule asks, bounded only by its own cumulative budget, so the bound
/// is on the work between boundaries and not a per-macro-step cap. Concatenated, the chunks are [`march`] to `k_stop`
/// word for word: a slot at its first macro-step with nothing registered starts from the record, as [`march`] does, and
/// any other resumes through `integrate_resumed_owned_work`, which reloads every register the loop keeps between
/// macro-steps from the slot. Don't march a slot from its record on every chunk: the cost is then quadratic in the
/// chunks and a chunk no longer bounds the dispatch.
#[inline]
pub fn march_chunk(
    ic: &Ic<f32>,
    k_stop: u32,
    work: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    stored: &SimStateBase,
    carried: &mut Carried<f32>,
) -> SimStateBase {
    let completed = tm_t_end_step(stored.times);
    let limit = if k_stop < u.key.y { k_stop } else { u.key.y };
    let fresh_start = completed == 0 && carried.registered == 0;
    if completed >= limit && !fresh_start {
        return *stored;
    }
    // Every macro-step still to take: the work bound, not a macro-step count, ends the chunk.
    let steps = limit - completed;
    let loop_values = u.loop_values(thresholds);
    let cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, u.radius())
        .stopping_on_escape(u.stop_on_escape());
    // Both arms own the cadence: a borrowed one is a pointer in a struct, which naga refuses.
    let (out, cadence) = if fresh_start {
        integrate_owned_for_work::<SurveyOccupant, f32, _>(
            ic,
            &loop_values,
            cadence,
            carried,
            steps,
            work,
        )
    } else {
        integrate_resumed_owned_work::<SurveyOccupant, f32, _>(
            ic,
            &loop_values,
            cadence,
            stored,
            carried,
            steps,
            work,
        )
    };
    monitored(out, &cadence)
}

/// The lane of the copy's sample `i` for [`survey_chunk`]: [`survey_lane`] marching one chunk of the slot.
#[inline]
pub fn survey_chunk_lane(
    i: u32,
    u: &ChunkUniforms,
    thresholds: &NsubThresholds,
    records: &[u32],
    states: &mut [u32],
    carried: &mut [u32],
) {
    let survey = u.survey();
    let (s, inside) = slot(i, &survey);
    let at = s * state_words();
    if inside && !slot_finished(states, at, &survey) {
        let (ic, k_stop) = read_record(records, s * record_words());
        let stored = load_state(states, at);
        let mut c = load_carried(carried, s * carried_words());
        let out = march_chunk(&ic, k_stop, u.chunk.x, &survey, thresholds, &stored, &mut c);
        store_state(states, at, &out);
        store_carried(carried, s * carried_words(), &c);
    }
}

/// The chunked survey entry: [`survey`] taking at most about `chunk.x` substeps a thread per dispatch ([`march_chunk`]),
/// the slot and the carried buffer holding the march between dispatches. The host dispatches it until every slot is
/// settled ([`slot_settled`]); a slot finished or at its stop is not touched.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn survey_chunk(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &ChunkUniforms,
    #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] carried: &mut [u32],
) {
    survey_chunk_lane(id.x, u, thresholds, records, states, carried);
}

/// One sample's word, the word buffer at the sample's own index, held in a local for the march. The march reaches the
/// buffer only through [`WordBuffer`], and a cadence holding a storage slice is a slice pointer in a struct, which naga
/// refuses, so the entry loads the word into this, marches, and stores it back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OneWord {
    /// The word.
    pub word: [u32; 4],
}

impl WordBuffer for OneWord {
    #[inline]
    fn load(&self, _i: usize) -> [u32; 4] {
        self.word
    }

    #[inline]
    fn store(&mut self, _i: usize, w: [u32; 4]) {
        self.word = w;
    }
}

/// [`march`] with its word: crossing detection at every accepted substep, the crossings appended to `word`, which
/// starts empty. The `SimState` is [`march`]'s but for `last_symbol`, which mirrors the word.
#[inline]
pub fn march_word(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    word: &mut OneWord,
) -> SimStateBase {
    let cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, u.radius())
        .stopping_on_escape(u.stop_on_escape());
    let (out, _, marched) = integrate_word_owned_to::<SurveyOccupant, f32, _, _>(
        ic,
        &u.loop_values(thresholds),
        cadence,
        0,
        *word,
        k_stop,
    );
    *word = marched;
    out
}

/// The slot of the copy's sample `i`, and whether `i` is a sample of the copy.
#[inline]
fn slot(i: u32, u: &SurveyUniforms) -> (usize, bool) {
    ((u.copy_index() * u.samples() + i) as usize, i < u.samples())
}

/// The lane of the copy's sample `i` ([`survey`]): the sample's slot marched in place unless the gate finds it
/// finished.
#[inline]
pub fn survey_lane(
    i: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    records: &[u32],
    states: &mut [u32],
) {
    let (s, inside) = slot(i, u);
    let at = s * state_words();
    if inside && !slot_finished(states, at, u) {
        let (ic, k_stop) = read_record(records, s * record_words());
        let out = march(&ic, k_stop, u, thresholds);
        store_state(states, at, &out);
    }
}

/// One lane of [`survey_word`]: [`survey_lane`] with the sample's word marched and stored at its slot.
#[inline]
pub fn survey_word_lane(
    i: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    records: &[u32],
    states: &mut [u32],
    words: &mut [u32],
) {
    let (s, inside) = slot(i, u);
    let at = s * state_words();
    if inside && !slot_finished(states, at, u) {
        let (ic, k_stop) = read_record(records, s * record_words());
        let mut word = OneWord {
            word: crate::payload::fgw_pack([0; 4], 0),
        };
        let out = march_word(&ic, k_stop, u, thresholds, &mut word);
        store_state(states, at, &out);
        let w = s * 4;
        words[w] = word.word[0];
        words[w + 1] = word.word[1];
        words[w + 2] = word.word[2];
        words[w + 3] = word.word[3];
    }
}

/// The survey entry, symbolic features off: one workgroup per quad, one lane per texel, so the invocation's global
/// `x`, `64·quad + lane`, is the copy's sample; no word buffer bound.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn survey(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
) {
    survey_lane(id.x, u, thresholds, records, states);
}

/// The survey entry, symbolic features on: [`survey`] with the word buffer bound as its own binding.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn survey_word(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] words: &mut [u32],
) {
    survey_word_lane(id.x, u, thresholds, records, states, words);
}

/// The resolve pass's uniform: `x` the quads, `y` the copies dispatched, `z` and `w` zero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct ResolveUniforms {
    /// The counts.
    pub counts: UVec4,
}

/// The resolve pass for quad `quad` of `quads`: its `QuadReduction`, `reductions.len() / quads` words, written whole,
/// after every copy's dispatch, by this pass alone. The reductions over the copies' slots are not built here, so it
/// writes every word 0, a quad with nothing reduced. The plan is unclear here (this task dispatches the pass, and the
/// reductions it computes are later work); chose to write zeros, so the reduction buffer has its one writer from the
/// start.
#[inline]
pub fn resolve_quad(quad: u32, quads: u32, reductions: &mut [u32]) {
    if quad < quads {
        let per = reductions.len() / quads as usize;
        let at = quad as usize * per;
        let mut k = 0;
        while k < per {
            reductions[at + k] = 0;
            k += 1;
        }
    }
}

/// The resolve entry: one lane per quad.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn resolve(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &ResolveUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] reductions: &mut [u32],
) {
    resolve_quad(id.x, u.counts.x, reductions);
}
