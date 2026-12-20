//! The survey: deep zoom's layer 0 on the GPU (deep_zoom §3; systems_architecture §5.5), marched by the one loop
//! (`crate::driver::march`), chunked at landings. Each pair module has one march entry ([`super::survey_variants`]);
//! this module holds what they share: the slot layouts, the uniform, the chunk's march ([`march_chunk`]), the lane
//! ([`pair_lane`]), the live-slot list's three passes and the resolve pass.
//!
//! **Records in, never a decode** (lowering Part 3, "The record and table contract"). Each sample's starting state is
//! its record, `(m, r, p)` formed on the CPU in f64 and narrowed once, followed by its stop index `k_stop` in landings
//! ([`record_words`]). The entry reads the record and integrates it; nothing here maps a window point, evaluates a
//! chart or decodes, and `tests/discipline_lint.rs` holds the entry's call graph to that.
//!
//! **Slots** (systems_architecture §5.5). The `SimState` buffer holds every copy, copy-major, and a slot is a global
//! index into it: lane `l` of a workgroup marches the slot the live-slot list gives it. Beside each slot, keyed by the
//! same index: the record, the word, and the mark ([`mark_words`]), which holds the carried regularised state and the
//! loop's [`Mark`], what the next chunk starts from. State never moves between slots.
//!
//! **Chunks end at landings.** A dispatch marches each listed slot from the landing its last chunk stopped on, for at
//! most the uniform's intervals and until its work bound in steps is passed, tested at landings. "Whole" is the
//! unbounded chunk. Concatenated, the chunks are the whole march word for word ([`march_chunk`]).
//!
//! **The live-slot list and the settled count on the GPU** ([`count_lane`], [`scan_lane`], [`scatter_lane`]). After a
//! round, the slots still to march are listed by three passes over blocks of 64 slots: each block counts its live
//! slots, one thread turns the counts into offsets per tile, and each block writes its slots' indices at its offset.
//! The list is in slot order, so lanes of one SIMD group hold neighbouring samples. The host reads the total, one word,
//! never the slots. The list's layout ([`list_header`], [`segment_words`]): a header whose word 0 is the total, then one
//! segment per tile, each 64-word aligned so a tile's dispatch binds its own: the indirect dispatch's three words, the
//! tile's count, then its slots.
//!
//! **No workgroup memory and no atomics**: nothing here is shared between lanes. The passthrough path that compiles
//! Metal's compute with fast-math off gives workgroup memory no length (`engine::compute`), so declaring any would refuse
//! the pipeline there; the scan's one thread does what a shared prefix sum would.
//!
//! **The occupant** is the default, Heggie × RK4 under Eq. 22, at [`FieldValues`], the values the CPU field marches
//! with.

use spirv_std::glam::{UVec3, UVec4};
use spirv_std::spirv;

use crate::decode::Ic;
use crate::detect::collision::CollisionRadius;
use crate::driver::advance::Cadence;
use crate::driver::cadence::monitored;
use crate::driver::cadence::{WordCadence, WrapperCadence};
use crate::driver::carried::Carried;
use crate::driver::march::{march_from, LoopUniforms, Mark, Pair, Start};
use crate::driver::substep::NsubThresholds;
use crate::driver::terminal::finished;
use crate::driver::ticks::Ticks;
use crate::generated::constants::DISPATCH_CHUNK_SUBSTEPS;
use crate::payload::{
    fgw_pack, half, pack_times, set_d_min_unset, set_dmin_pair, set_state, SimStateBase,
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

/// The survey's per-dispatch uniform, four 16-byte rows of words: the loop's values, the collision threshold, the stop
/// option, the slots and the chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct SurveyUniforms {
    /// `x`: the tick `τ`'s f32 bits; `y`: the landings to the horizon; `z`: `N_max`; `w`: the stop option, 1 on and 0
    /// off.
    pub key: UVec4,
    /// `x`: the slots, every copy's; `y`: the horizon's tick, the last landing's; `z`: `r_coll²`'s f32 bits; `w`: its
    /// root's.
    pub slice: UVec4,
    /// `x`: the intervals a chunk takes at most; `y`: its work bound in steps, tested at landings; `z`: bit 0 set where
    /// the word is marched, bit 1 where the checkerboard holds half the texels, bit 2 the phase that marches, bits 16 up
    /// the quad's texels across ([`SurveyUniforms::checkered`]); `w`: the slots of a tile, a multiple of 64.
    pub chunk: UVec4,
    /// `x`: `Δ_sync`'s f32 bits; `y`: `η`'s; `z`: `dt_step`'s; `w`: `none`'s blocks per interval, `M`.
    pub sync: UVec4,
}

impl SurveyUniforms {
    /// The uniform of the loop values `values` (their thresholds bound apart), the collision threshold `radius`, the
    /// stop option and `slots` slots in tiles of `tile`: the whole march in one chunk, the word not marched.
    #[inline]
    pub fn new(
        values: &LoopUniforms<f32>,
        radius: CollisionRadius,
        stop_on_escape: bool,
        slots: u32,
        tile: u32,
    ) -> Self {
        let horizon = Ticks::new(values.delta_sync, values.tick).landing(values.landings);
        SurveyUniforms {
            key: UVec4::new(
                values.tick.to_bits(),
                values.landings,
                values.n_max,
                u32::from(stop_on_escape),
            ),
            slice: UVec4::new(
                slots,
                horizon,
                radius.squared().to_bits(),
                radius.root().to_bits(),
            ),
            chunk: UVec4::new(u32::MAX, u32::MAX, 0, tile),
            sync: UVec4::new(
                values.delta_sync.to_bits(),
                values.eta.to_bits(),
                values.dt_step.to_bits(),
                values.blocks,
            ),
        }
    }

    /// With chunks of at most `intervals` intervals, each ended at the first landing past `work` steps.
    #[inline]
    pub fn chunked(self, intervals: u32, work: u32) -> Self {
        SurveyUniforms {
            chunk: UVec4::new(intervals, work, self.chunk.z, self.chunk.w),
            ..self
        }
    }

    /// In tiles of `tile` slots, a positive multiple of 64.
    #[inline]
    pub fn tiled(self, tile: u32) -> Self {
        SurveyUniforms {
            chunk: UVec4::new(self.chunk.x, self.chunk.y, self.chunk.z, tile),
            ..self
        }
    }

    /// With the word marched or not.
    #[inline]
    pub fn marching_words(self, on: bool) -> Self {
        SurveyUniforms {
            chunk: UVec4::new(
                self.chunk.x,
                self.chunk.y,
                (self.chunk.z & !1) | u32::from(on),
                self.chunk.w,
            ),
            ..self
        }
    }

    /// With the checkerboard over a quad `width` texels across (below 65536), slot `s` its texel `(s mod width,
    /// s / width)`: the texels whose `x + y + phase` is even march, the rest are held where they stand one landing
    /// behind the top ([`slot_settled`]). `None` marches every slot. The phase is the quad address's and the landing's
    /// parity, never the copy's, so every copy of a texel holds or marches together.
    #[inline]
    pub fn checkered(self, checker: Option<(u32, u32)>) -> Self {
        let bits = match checker {
            Some((phase, width)) => 2 | ((phase & 1) << 2) | (width << 16),
            None => 0,
        };
        SurveyUniforms {
            chunk: UVec4::new(
                self.chunk.x,
                self.chunk.y,
                (self.chunk.z & 1) | bits,
                self.chunk.w,
            ),
            ..self
        }
    }

    /// Whether the checkerboard holds slot `s`'s texel this landing, where it stands one landing behind the top.
    #[inline]
    pub fn held(&self, s: u32) -> bool {
        let z = self.chunk.z;
        let width = z >> 16;
        if z & 2 == 0 || width == 0 {
            return false;
        }
        (s % width + s / width + ((z >> 2) & 1)) & 1 == 1
    }

    /// The loop values, with `thresholds` the dispatch's table.
    #[inline]
    pub fn loop_values(&self, thresholds: &NsubThresholds) -> LoopUniforms<f32> {
        LoopUniforms {
            delta_sync: f32::from_bits(self.sync.x),
            eta: f32::from_bits(self.sync.y),
            dt_step: f32::from_bits(self.sync.z),
            blocks: self.sync.w,
            tick: f32::from_bits(self.key.x),
            landings: self.key.y,
            n_max: self.key.z,
            thresholds: *thresholds,
            interval_cap: DISPATCH_CHUNK_SUBSTEPS,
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

    /// The landings to the horizon.
    #[inline]
    pub fn landings(&self) -> u32 {
        self.key.y
    }

    /// The horizon's tick: a stored `t_end_step` there is the horizon reached.
    #[inline]
    pub fn horizon_tick(&self) -> u32 {
        self.slice.y
    }

    /// The slots, every copy's.
    #[inline]
    pub fn slots(&self) -> u32 {
        self.slice.x
    }

    /// The intervals a chunk takes at most.
    #[inline]
    pub fn intervals(&self) -> u32 {
        self.chunk.x
    }

    /// The chunk's work bound in steps.
    #[inline]
    pub fn work(&self) -> u32 {
        self.chunk.y
    }

    /// Whether the word is marched.
    #[inline]
    pub fn words(&self) -> bool {
        self.chunk.z & 1 != 0
    }

    /// The slots of a tile.
    #[inline]
    pub fn tile(&self) -> u32 {
        self.chunk.w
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

/// The words of one slot's mark: its carried regularised state ([`carried_words`]), then the loop's [`Mark`] (the
/// landings, then the positions and momenta the cadence last left), then 1 once the slot has been marched.
#[inline]
pub fn mark_words() -> usize {
    32
}

/// One slot's mark (the module's note): what the next chunk starts from beside the slot's `SimState`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlotMark {
    /// The carried regularised state.
    pub carried: Carried<f32>,
    /// Where the loop stopped.
    pub mark: Mark<f32>,
    /// Whether the slot has been marched: a slot never marched starts from its record.
    pub marched: bool,
}

/// Writes `m` into `out` from word `at`, in [`mark_words`]' order.
#[inline]
pub fn store_mark(out: &mut [u32], at: usize, m: &SlotMark) {
    store_carried(out, at, &m.carried);
    let at = at + carried_words();
    out[at] = m.mark.k;
    put(out, at + 1, m.mark.r[0][0]);
    put(out, at + 2, m.mark.r[0][1]);
    put(out, at + 3, m.mark.r[1][0]);
    put(out, at + 4, m.mark.r[1][1]);
    put(out, at + 5, m.mark.r[2][0]);
    put(out, at + 6, m.mark.r[2][1]);
    put(out, at + 7, m.mark.p[0][0]);
    put(out, at + 8, m.mark.p[0][1]);
    put(out, at + 9, m.mark.p[1][0]);
    put(out, at + 10, m.mark.p[1][1]);
    put(out, at + 11, m.mark.p[2][0]);
    put(out, at + 12, m.mark.p[2][1]);
    out[at + 13] = u32::from(m.marched);
}

/// The mark from word `at` of `words`, [`store_mark`]'s inverse.
#[inline]
pub fn load_mark(words: &[u32], at: usize) -> SlotMark {
    let c = at + carried_words();
    SlotMark {
        carried: load_carried(words, at),
        mark: Mark {
            k: words[c],
            r: [
                [get(words, c + 1), get(words, c + 2)],
                [get(words, c + 3), get(words, c + 4)],
                [get(words, c + 5), get(words, c + 6)],
            ],
            p: [
                [get(words, c + 7), get(words, c + 8)],
                [get(words, c + 9), get(words, c + 10)],
                [get(words, c + 11), get(words, c + 12)],
            ],
        },
        marched: words[c + 13] != 0,
    }
}

/// Whether slot `s` is settled under `u`: finished (`crate::driver::terminal::finished`, at the horizon's tick), or
/// marched to the landing it stops at, `min(k_stop, landings)`, or held by the checkerboard ([`SurveyUniforms::held`])
/// where it stands exactly one landing behind the top. A slot never marched is settled only when finished,
/// so a stop of 0 is still marched once, which writes its monitored fields. Don't hold a slot further behind: it would
/// fall two landings back, and the skew the checkerboard allows is one. The gate every lane reads before it marches,
/// and what the live-slot list leaves out. Reads the five words it needs, not the slots.
#[inline]
pub fn slot_settled(
    records: &[u32],
    states: &[u32],
    marks: &[u32],
    s: usize,
    u: &SurveyUniforms,
) -> bool {
    let at = s * state_words();
    let k_stop = records[s * record_words() + ic_words()];
    let mark = s * mark_words() + carried_words();
    let limit = if k_stop < u.landings() {
        k_stop
    } else {
        u.landings()
    };
    let marched = marks[mark + 13] != 0;
    finished(
        states[at + 18],
        states[at + 20],
        states[at + 22],
        u.horizon_tick(),
        u.stop_on_escape(),
    ) || (marched && marks[mark] >= limit)
        || (marched && u.held(s as u32) && marks[mark] + 1 == u.landings())
}

/// The record from word `at` of `records`: its `(m, r, p)` and `k_stop`.
#[inline]
pub fn read_record(records: &[u32], at: usize) -> (Ic<f32>, u32) {
    (read_ic_at(records, at), records[at + ic_words()])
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

/// One chunk of a slot's march by the pair `P`: from the landing `mark` holds (or from the record `ic` where the slot was
/// never marched), at most `u.intervals()` intervals and no further than `k_stop` and the horizon, ending at the first
/// landing past `u.work()` steps. `stored` is the slot as the last chunk left it; `mark` and `word` are updated in place.
/// Concatenated, the chunks are the whole march word for word: the cadence built from the record is handed `stored`
/// ([`Cadence::resume`]), the loop starts from [`Start::resumed`], and the carried state goes on from the mark. Don't
/// start a chunk's carried state unregistered: Heggie and logH would re-register at its first landing and leave the
/// whole march's trajectory.
#[inline]
pub fn march_chunk<P: Pair>(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    stored: &SimStateBase,
    mark: &mut SlotMark,
    word: &mut OneWord,
) -> SimStateBase {
    let values = u.loop_values(thresholds);
    let fresh = !mark.marched;
    let start = if fresh {
        Start::fresh(ic)
    } else {
        Start::resumed(ic, stored, &mark.mark)
    };
    let mut carried = if fresh {
        Carried::unregistered()
    } else {
        mark.carried
    };
    let mut cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, u.radius())
        .stopping_on_escape(u.stop_on_escape());
    if !fresh {
        Cadence::resume(&mut cadence, stored);
    }
    let seed = if fresh { 0 } else { stored.packed_a };
    let cadence = WordCadence::resumed(cadence, &start.seen_r(), 0, *word, seed).live(u.words());
    let limit = if k_stop < values.landings {
        k_stop
    } else {
        values.landings
    };
    let k = start.landings();
    // Written out, not `saturating_sub`: rust-gpu leaves that intrinsic unlowered (`crate::driver::advance`).
    #[allow(clippy::implicit_saturating_sub)]
    let room = if limit > k { limit - k } else { 0 };
    let end = k + if u.intervals() < room {
        u.intervals()
    } else {
        room
    };
    let (out, cadence, m) = march_from::<P::Reg, P::Step, f32, _, ()>(
        &values,
        cadence,
        &mut (),
        &mut carried,
        start,
        end,
        u.work(),
    );
    let packed_a = cadence.mirror_last_symbol(out.packed_a);
    let (cadence, marched) = cadence.into_parts();
    *word = marched;
    *mark = SlotMark {
        carried,
        mark: m,
        marched: true,
    };
    monitored(SimStateBase { packed_a, ..out }, &cadence)
}

/// The whole march of one record by the pair `P`, `ic` to `k_stop` landings, no word: [`march_chunk`] from a slot never
/// marched, in the unbounded chunk. The CPU reference of a whole round.
#[inline]
pub fn march_record<P: Pair>(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
) -> SimStateBase {
    let whole = u.chunked(u32::MAX, u32::MAX).marching_words(false);
    let mut mark = SlotMark::default();
    let mut word = OneWord {
        word: fgw_pack([0; 4], 0),
    };
    march_chunk::<P>(
        ic,
        k_stop,
        &whole,
        thresholds,
        &fresh(),
        &mut mark,
        &mut word,
    )
}

/// [`march_record`] by the default pair.
#[inline]
pub fn march(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
) -> SimStateBase {
    march_record::<SurveyOccupant>(ic, k_stop, u, thresholds)
}

/// One sample's word, the word buffer at the sample's own index, held in a local for the march. The march reaches the
/// buffer only through [`WordBuffer`], and a cadence holding a storage slice is a slice pointer in a struct, which naga
/// refuses, so the lane loads the word into this, marches, and stores it back.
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

/// The lane `i` of a march dispatch by the pair `P` over `list`, one tile's segment of the live-slot list (the module's
/// note): the slot `list[4 + i]`, where `i` is below the segment's count, marched one chunk ([`march_chunk`]) unless
/// it is settled ([`slot_settled`]), its `SimState`, mark and (where marched) word written back. The CPU reference
/// calls this same function.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn pair_lane<P: Pair>(
    i: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    records: &[u32],
    states: &mut [u32],
    marks: &mut [u32],
    words: &mut [u32],
    list: &[u32],
) {
    if i < list[3] {
        let s = list[4 + i as usize] as usize;
        if s < u.slots() as usize && !slot_settled(records, states, marks, s, u) {
            let at = s * state_words();
            let (ic, k_stop) = read_record(records, s * record_words());
            let stored = load_state(states, at);
            let mut mark = load_mark(marks, s * mark_words());
            let on = u.words();
            let w = s * 4;
            let mut word = OneWord {
                word: if on {
                    [words[w], words[w + 1], words[w + 2], words[w + 3]]
                } else {
                    fgw_pack([0; 4], 0)
                },
            };
            let out = march_chunk::<P>(&ic, k_stop, u, thresholds, &stored, &mut mark, &mut word);
            store_state(states, at, &out);
            store_mark(marks, s * mark_words(), &mark);
            if on {
                words[w] = word.word[0];
                words[w + 1] = word.word[1];
                words[w + 2] = word.word[2];
                words[w + 3] = word.word[3];
            }
        }
    }
}

/// The words of the live-slot list's header: its word 0 is the total of live slots, the one word the host reads. One
/// 256-byte segment, a structural size of the layout, not a register constant.
#[inline]
pub fn list_header() -> usize {
    64
}

/// The words of one tile's segment of the list: the indirect dispatch's three words, the count, then a slot index per
/// slot of the tile, rounded up to 64 words so each segment is bound at a 256-byte offset.
#[inline]
pub fn segment_words(tile: u32) -> usize {
    (4 + tile as usize).div_ceil(64) * 64
}

/// The word of the list at which tile `t`'s segment starts.
#[inline]
pub fn segment_at(t: u32, tile: u32) -> usize {
    list_header() + t as usize * segment_words(tile)
}

/// The blocks of 64 slots the list's passes run over: one thread each.
#[inline]
pub fn blocks(slots: u32) -> u32 {
    slots.div_ceil(64)
}

/// The count pass over block `b`: its live slots counted into `counts[b]`.
#[inline]
pub fn count_lane(
    b: u32,
    u: &SurveyUniforms,
    records: &[u32],
    states: &[u32],
    marks: &[u32],
    counts: &mut [u32],
) {
    let n = u.slots();
    if b < blocks(n) {
        let mut live = 0;
        let mut j = 0;
        while j < 64 {
            let s = b * 64 + j;
            if s < n && !slot_settled(records, states, marks, s as usize, u) {
                live += 1;
            }
            j += 1;
        }
        counts[b as usize] = live;
    }
}

/// The scan, one thread (lane 0): each tile's block counts turned into offsets within its segment, the segment's
/// header written (`⌈count/64⌉` workgroups, 1, 1, then the count), and the total at the list's word 0.
#[inline]
pub fn scan_lane(i: u32, u: &SurveyUniforms, counts: &mut [u32], list: &mut [u32]) {
    if i == 0 {
        let n = blocks(u.slots());
        let per_tile = u.tile() / 64;
        let (mut b, mut t, mut total) = (0u32, 0u32, 0u32);
        while b < n {
            let last = if (t + 1) * per_tile < n {
                (t + 1) * per_tile
            } else {
                n
            };
            let mut offset = 0;
            while b < last {
                let c = counts[b as usize];
                counts[b as usize] = offset;
                offset += c;
                b += 1;
            }
            let at = segment_at(t, u.tile());
            list[at] = offset.div_ceil(64);
            list[at + 1] = 1;
            list[at + 2] = 1;
            list[at + 3] = offset;
            total += offset;
            t += 1;
        }
        list[0] = total;
    }
}

/// The scatter pass over block `b`: its live slots' indices written, in slot order, at its offset in its tile's
/// segment.
#[inline]
pub fn scatter_lane(
    b: u32,
    u: &SurveyUniforms,
    records: &[u32],
    states: &[u32],
    marks: &[u32],
    offsets: &[u32],
    list: &mut [u32],
) {
    let n = u.slots();
    if b < blocks(n) {
        let mut at = segment_at(b * 64 / u.tile(), u.tile()) + 4 + offsets[b as usize] as usize;
        let mut j = 0;
        while j < 64 {
            let s = b * 64 + j;
            if s < n && !slot_settled(records, states, marks, s as usize, u) {
                list[at] = s;
                at += 1;
            }
            j += 1;
        }
    }
}

/// The count pass's entry: one lane per block of 64 slots.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn compact_count(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] states: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] marks: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] counts: &mut [u32],
) {
    count_lane(id.x, u, records, states, marks, counts);
}

/// The scan's entry: one workgroup, its lane 0 the scan.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn compact_scan(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] counts: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] list: &mut [u32],
) {
    scan_lane(id.x, u, counts, list);
}

/// The scatter pass's entry: one lane per block of 64 slots.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn compact_scatter(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] states: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] marks: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] offsets: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 5)] list: &mut [u32],
) {
    scatter_lane(id.x, u, records, states, marks, offsets, list);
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
