//! The survey's baked variants: one march entry per regularisation × stepper pair, each on the one loop
//! ([`super::survey::pair_lane`], chunked at landings), and the `none` pairs' entries with the FTLE shadow beside the
//! sample. The default pair (Heggie × RK4) is in the base module; every other pair's entry is here, the stepper `S`
//! under the regularisation `G` as `Composed<S, G>`, the one type the lane is generic over.
//!
//! **One module per variant.** Each entry is behind its own cargo feature (`variant_<regularisation>_<stepper>_<plain|ftle>`)
//! and `cargo xtask build-kernel` builds each with `--no-default-features` and that feature alone, so a SPIR-V module holds
//! the one entry, its march and nothing else; the modules compile in parallel, and the engine loads and compiles a pair's
//! module only when the pair is first marched. The host build holds every entry, so each host lane is at its entry's type
//! ([`PLAIN_LANES`]) and [`PLAIN_MODULES`] and [`FTLE_MODULES`] name every module.
//!
//! **Baked, never branched.** The occupant is a type parameter of [`super::survey::pair_lane`] and [`ftle_lane`] and the
//! shadow is the choice of function, so no uniform holds an occupant or an FTLE flag: [`SurveyUniforms`] is the shared
//! per-dispatch uniform and [`FtleUniforms`] exists only in the entries that march a shadow.
//!
//! **The shadow's entries march through the wrapper**, whole, with no chunk: the shadow's own state between chunks (its
//! cadence and its renormalisation count) is not kept in a slot yet. Each binds one more storage buffer, `shadows`,
//! [`shadow_words`] words a slot, and leaves the `SimState` slot in the base layout, so the resolve pass and the gate read
//! it unchanged and an FTLE-off entry names no shadow state at all. The shadow's sum `S` is the slot's `S` word.
//!
//! **Entry names end in a letter**: naga appends `_` to a name ending in a digit, so `survey_none_rk4` would be written
//! `survey_none_rk4_` and no pipeline would find it; the shadow-off entries end `_plain`.
//!
//! **Not baked: a regularised pair with the shadow.** An occupant that owns its time mapping has no joint shadow march
//! (`driver::producer`), so its shadow would be the failed one and `ftle` would read invalid; those pairs have no
//! shadow entry.
//!
//! **The stripped entry** ([`survey_stripped_heggie_rk4_bare`]) is a measurement's, never the app's: Heggie × RK4 on the
//! loop under a cadence that does nothing, so the step and the interval's skeleton are all it runs.
//!
//! No workgroup memory, no storage slice in a struct: the same shape as [`super::survey`].

use spirv_std::glam::{UVec3, UVec4};
use spirv_std::spirv;

use super::survey::{
    load_state, pair_lane, read_record, record_words, state_words, store_state, SurveyUniforms,
};
use crate::decode::Ic;
use crate::driver::advance::{Advance, Cadence};
use crate::driver::benettin::{integrate_ftle, BenettinParams};
use crate::driver::carried::Carried;
use crate::driver::march::march;
use crate::driver::substep::NsubThresholds;
use crate::driver::terminal::finished;
use crate::driver::ticks::Ticks;
use crate::driver::wrapper::WrapperUniforms;
use crate::occupant::kdk::Kdk;
use crate::occupant::rk4::Rk4;
use crate::occupant::yoshida4::Yoshida4;
use crate::occupant::yoshida6::Yoshida6;
use crate::occupant::{Geom, State};
use crate::payload::{
    sd_state, set_state, SimStateBase, SimStateFTLE, STATE_BOUNDED, STATE_RUNNING,
};
use crate::regularisation::az::AarsethZare;
use crate::regularisation::heggie::Heggie;
use crate::regularisation::logh::LogH;
use crate::regularisation::{Composed, NoRegularisation};
use crate::stage::survey::{FieldAz, FieldLogH, FieldValues, SurveyOccupant};

/// The words of one shadow slot: `r_sh` (6), `p_sh` (6) and the sum `S` (1), padded to 16 so a slot is four
/// 16-byte rows. A structural size of the layout below, not a register constant.
#[inline]
pub fn shadow_words() -> usize {
    16
}

/// The Benettin values of an FTLE entry: `x`: `‖δ₀‖`'s f32 bits; `y`: `n_renorm`; `z`: the wrapper's horizon in
/// macro-steps of the tick, which the shadow's march walks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct FtleUniforms {
    /// The values.
    pub shadow: UVec4,
}

impl FtleUniforms {
    /// The uniform of `params` over a horizon of `horizon_steps` macro-steps.
    #[inline]
    pub fn new(params: BenettinParams<f32>, horizon_steps: u32) -> Self {
        FtleUniforms {
            shadow: UVec4::new(params.delta_0.to_bits(), params.n_renorm, horizon_steps, 0),
        }
    }

    /// The wrapper's horizon in macro-steps.
    #[inline]
    pub fn horizon_steps(&self) -> u32 {
        self.shadow.z
    }

    /// The Benettin values.
    #[inline]
    pub fn params(&self) -> BenettinParams<f32> {
        BenettinParams {
            delta_0: f32::from_bits(self.shadow.x),
            n_renorm: self.shadow.y,
        }
    }
}

/// The base layout's `SimState` of the FTLE tier's `s`: every member the two share, `S` the shadow's sum.
#[inline]
pub fn base_of(s: &SimStateFTLE) -> SimStateBase {
    SimStateBase {
        r: s.r,
        p: s.p,
        S: s.S,
        theta: s.theta,
        mean_y: s.mean_y,
        C_ty: s.C_ty,
        E_0: s.E_0,
        Lz_0: s.Lz_0,
        packed_a: s.packed_a,
        packed_b: s.packed_b,
        times: s.times,
        total_substeps: s.total_substeps,
        budget_bits: s.budget_bits,
        dE_reg: s.dE_reg,
        closure_min: s.closure_min,
        closure_step: s.closure_step,
        _reserved: s._reserved,
        coll_floor_bits: s.coll_floor_bits,
        _nhat_lag_0: s._nhat_lag_0,
        _nhat_lag_1: s._nhat_lag_1,
        _nhat_lag_2: s._nhat_lag_2,
        _dmin_d2: s._dmin_d2,
        _march_bits: s._march_bits,
        _tail: Default::default(),
    }
}

/// Writes the shadow of `s` into `out` from word `at`: `r_sh`, `p_sh`, then `S`, the rest 0.
#[inline]
pub fn store_shadow(out: &mut [u32], at: usize, s: &SimStateFTLE) {
    out[at] = s.r_sh[0][0].to_bits();
    out[at + 1] = s.r_sh[0][1].to_bits();
    out[at + 2] = s.r_sh[1][0].to_bits();
    out[at + 3] = s.r_sh[1][1].to_bits();
    out[at + 4] = s.r_sh[2][0].to_bits();
    out[at + 5] = s.r_sh[2][1].to_bits();
    out[at + 6] = s.p_sh[0][0].to_bits();
    out[at + 7] = s.p_sh[0][1].to_bits();
    out[at + 8] = s.p_sh[1][0].to_bits();
    out[at + 9] = s.p_sh[1][1].to_bits();
    out[at + 10] = s.p_sh[2][0].to_bits();
    out[at + 11] = s.p_sh[2][1].to_bits();
    out[at + 12] = s.S.to_bits();
}

/// The wrapper's loop values of `u` and `f`: the tick its macro-step, `f`'s horizon.
#[inline]
fn wrapper_values(
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    f: &FtleUniforms,
) -> WrapperUniforms<f32> {
    let values = u.loop_values(thresholds);
    WrapperUniforms {
        dt_macro: values.tick,
        horizon_steps: f.horizon_steps(),
        n_max: values.n_max,
        thresholds: *thresholds,
    }
}

/// The march of one record by the occupant `A` with its shadow, `ic` to `k_stop` landings or the horizon, whichever is
/// first: the FTLE tier's `SimState`, `integrate_ftle`'s. The wrapper walks macro-steps of the tick, so a stop short of
/// the horizon is its landing's tick.
#[inline]
pub fn march_ftle<A: Advance>(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    f: &FtleUniforms,
) -> SimStateFTLE {
    let whole = wrapper_values(u, thresholds, f);
    let mut loop_values = whole;
    if k_stop < u.landings() {
        let at = Ticks::new(f32::from_bits(u.sync.x), whole.dt_macro).landing(k_stop);
        if at < loop_values.horizon_steps {
            loop_values.horizon_steps = at;
        }
    }
    let mut out =
        integrate_ftle::<A, f32>(ic, &loop_values, u.radius(), f.params(), u.stop_on_escape());
    // Relabel only a march the stop shortened. Don't compare `k_stop` with the horizon here: one counts landings, the
    // other ticks, and a record stopped at the last landing would read short.
    if loop_values.horizon_steps < whole.horizon_steps && sd_state(out.packed_a) == STATE_BOUNDED {
        out.packed_a = set_state(out.packed_a, STATE_RUNNING);
    }
    out
}

/// The lane of slot `i` marched by the occupant `A` with its shadow, whole: the `SimState` in its base layout at the
/// slot, the shadow at the same slot of `shadows`. A finished slot is not touched.
#[inline]
pub fn ftle_lane<A: Advance>(
    i: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    f: &FtleUniforms,
    records: &[u32],
    states: &mut [u32],
    shadows: &mut [u32],
) {
    let s = i as usize;
    let at = s * state_words();
    if i < u.slots() {
        let stored = load_state(states, at);
        let done = finished(
            stored.packed_a,
            stored.times,
            stored.budget_bits,
            f.horizon_steps(),
            u.stop_on_escape(),
        );
        if !done {
            let (ic, k_stop) = read_record(records, s * record_words());
            let out = march_ftle::<A>(&ic, k_stop, u, thresholds, f);
            store_state(states, at, &base_of(&out));
            store_shadow(shadows, s * shadow_words(), &out);
        }
    }
}

/// One compiled module of the survey's variants: the pair, the shadow, the cargo feature of `kernel` that bakes its entry
/// (and nothing else of the survey), and the entry's name as naga writes it. The one table `xtask build-kernel` builds
/// from and the engine loads from.
#[cfg(not(target_arch = "spirv"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantModule {
    /// The regularisation's id (`engine::contract::sim_config::Regularisation::id`): the module's outer folder.
    pub regularisation: &'static str,
    /// The stepper's id: the module's inner folder.
    pub stepper: &'static str,
    /// Whether the Benettin shadow is marched beside each sample.
    pub ftle: bool,
    /// The `kernel` feature that bakes this module's entry.
    pub feature: &'static str,
    /// The entry's name as naga writes it: `stage_survey_variants_` and the kernel function's name.
    pub entry: &'static str,
}

/// One host lane of an entry: [`pair_lane`] at the entry's type, the CPU arm of the entry.
#[cfg(not(target_arch = "spirv"))]
pub type PlainLane =
    fn(u32, &SurveyUniforms, &NsubThresholds, &[u32], &mut [u32], &mut [u32], &mut [u32], &[u32]);

/// Each pair's entry with the shadow off, one module apiece. An entry exists in the SPIR-V only when its feature is
/// built (`kernel` with `--no-default-features`): the host build holds them all, so each host lane is at its entry's type.
/// [`PLAIN_LANES`] and [`PLAIN_MODULES`] are written by the macro that writes the entries, so a lane or a module cannot
/// name another type than its entry's.
macro_rules! entries {
    ($($feature:literal, $reg:literal, $stepper:literal, $occupant:ty, $off:ident;)*) => {
        $(
            /// The entry of the pair with the shadow off.
            #[cfg(any(not(target_arch = "spirv"), feature = $feature))]
            #[spirv(compute(threads(64)))]
            #[allow(clippy::too_many_arguments)]
            pub fn $off(
                #[spirv(global_invocation_id)] id: UVec3,
                #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
                #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
                #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] marks: &mut [u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 5)] words: &mut [u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 6)] list: &[u32],
            ) {
                pair_lane::<$occupant>(id.x, u, thresholds, records, states, marks, words, list);
            }
        )*

        /// Each shadow-off entry's name (the kernel function's, without the module's prefix) and its host lane.
        #[cfg(not(target_arch = "spirv"))]
        pub const PLAIN_LANES: &[(&str, PlainLane)] =
            &[$((stringify!($off), pair_lane::<$occupant> as PlainLane)),*];

        /// The module of each shadow-off entry.
        #[cfg(not(target_arch = "spirv"))]
        pub const PLAIN_MODULES: &[VariantModule] = &[$(VariantModule {
            regularisation: $reg,
            stepper: $stepper,
            ftle: false,
            feature: $feature,
            entry: concat!("stage_survey_variants_", stringify!($off)),
        }),*];
    };
}

/// Each pair's entry with the shadow on.
macro_rules! ftle_entries {
    ($($feature:literal, $reg:literal, $stepper:literal, $occupant:ty, $on:ident;)*) => {
        $(
            /// The entry of the pair with the shadow on.
            #[cfg(any(not(target_arch = "spirv"), feature = $feature))]
            #[spirv(compute(threads(64)))]
            pub fn $on(
                #[spirv(global_invocation_id)] id: UVec3,
                #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
                #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
                #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] shadows: &mut [u32],
                #[spirv(uniform, descriptor_set = 0, binding = 5)] f: &FtleUniforms,
            ) {
                ftle_lane::<$occupant>(id.x, u, thresholds, f, records, states, shadows);
            }
        )*

        /// The module of each shadow-on entry.
        #[cfg(not(target_arch = "spirv"))]
        pub const FTLE_MODULES: &[VariantModule] = &[$(VariantModule {
            regularisation: $reg,
            stepper: $stepper,
            ftle: true,
            feature: $feature,
            entry: concat!("stage_survey_variants_", stringify!($on)),
        }),*];
    };
}

// Every pair but the default (Heggie × RK4, `super::survey`, in the base module): each in a module of its own, so a pair
// costs only the build and the pipeline of its own entry. Don't gather entries back into one module: the march is copied
// into every entry and the module then outgrows what a hosted runner builds and loads.
entries! {
    "variant_none_kdk_plain", "none", "kdk", Composed<Kdk, NoRegularisation>, survey_none_kdk_plain;
    "variant_none_yoshida4_plain", "none", "yoshida4", Composed<Yoshida4, NoRegularisation>, survey_none_yoshida4_plain;
    "variant_none_yoshida6_plain", "none", "yoshida6", Composed<Yoshida6, NoRegularisation>, survey_none_yoshida6_plain;
    "variant_none_rk4_plain", "none", "rk4", Composed<Rk4, NoRegularisation>, survey_none_rk4_plain;
    "variant_az_kdk_plain", "aarseth_zare", "kdk", Composed<Kdk, AarsethZare<FieldAz>>, survey_az_kdk_plain;
    "variant_az_yoshida4_plain", "aarseth_zare", "yoshida4", Composed<Yoshida4, AarsethZare<FieldAz>>, survey_az_yoshida4_plain;
    "variant_az_yoshida6_plain", "aarseth_zare", "yoshida6", Composed<Yoshida6, AarsethZare<FieldAz>>, survey_az_yoshida6_plain;
    "variant_az_rk4_plain", "aarseth_zare", "rk4", Composed<Rk4, AarsethZare<FieldAz>>, survey_az_rk4_plain;
    "variant_heggie_kdk_plain", "heggie", "kdk", Composed<Kdk, Heggie<FieldValues>>, survey_heggie_kdk_plain;
    "variant_heggie_yoshida4_plain", "heggie", "yoshida4", Composed<Yoshida4, Heggie<FieldValues>>, survey_heggie_yoshida4_plain;
    "variant_heggie_yoshida6_plain", "heggie", "yoshida6", Composed<Yoshida6, Heggie<FieldValues>>, survey_heggie_yoshida6_plain;
    "variant_logh_kdk_plain", "logh", "kdk", Composed<Kdk, LogH<FieldLogH>>, survey_logh_kdk_plain;
    "variant_logh_yoshida4_plain", "logh", "yoshida4", Composed<Yoshida4, LogH<FieldLogH>>, survey_logh_yoshida4_plain;
    "variant_logh_yoshida6_plain", "logh", "yoshida6", Composed<Yoshida6, LogH<FieldLogH>>, survey_logh_yoshida6_plain;
    "variant_logh_rk4_plain", "logh", "rk4", Composed<Rk4, LogH<FieldLogH>>, survey_logh_rk4_plain;
}

// The shadow is marched beside `none` pairs only (the module's note).
ftle_entries! {
    "variant_none_kdk_ftle", "none", "kdk", Composed<Kdk, NoRegularisation>, survey_none_kdk_ftle;
    "variant_none_yoshida4_ftle", "none", "yoshida4", Composed<Yoshida4, NoRegularisation>, survey_none_yoshida4_ftle;
    "variant_none_yoshida6_ftle", "none", "yoshida6", Composed<Yoshida6, NoRegularisation>, survey_none_yoshida6_ftle;
    "variant_none_rk4_ftle", "none", "rk4", Composed<Rk4, NoRegularisation>, survey_none_rk4_ftle;
}

/// The default pair's entry, Heggie × RK4 under Eq. 22 ([`SurveyOccupant`]), in the base module.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
#[allow(clippy::too_many_arguments)]
pub fn survey_heggie_rk4_plain(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] marks: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 5)] words: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 6)] list: &[u32],
) {
    pair_lane::<SurveyOccupant>(id.x, u, thresholds, records, states, marks, words, list);
}

/// A cadence that does nothing: no projection, no monitor, no detector, never done. The stripped entry's.
///
/// Don't make it a unit struct: the march holds it inside its recorder, and naga refuses a struct member of an empty
/// type.
#[derive(Clone, Copy, Debug, Default)]
pub struct Idle {
    _word: u32,
}

impl<R> Cadence<R> for Idle {
    #[inline]
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}

    #[inline]
    fn done(&self) -> bool {
        false
    }
}

/// The stripped lane `i` over `list`, the measurement's (the module's note): the slot's march by Heggie × RK4 under
/// [`Idle`], whole from its record to `min(k_stop, horizon, u.intervals())` landings, its `SimState` written; no gate, no
/// mark and no word. Its `total_substeps` is the steps it took.
#[inline]
pub fn stripped_lane(
    i: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    records: &[u32],
    states: &mut [u32],
    list: &[u32],
) {
    if i < list[3] {
        let s = list[4 + i as usize] as usize;
        if s < u.slots() as usize {
            let (ic, k_stop) = read_record(records, s * record_words());
            let values = u.loop_values(thresholds);
            let mut end = if k_stop < values.landings {
                k_stop
            } else {
                values.landings
            };
            if u.intervals() < end {
                end = u.intervals();
            }
            let mut carried = Carried::unregistered();
            let (out, _) = march::<Heggie<FieldValues>, Rk4, f32, Idle, ()>(
                &ic,
                &values,
                Idle::default(),
                &mut (),
                &mut carried,
                end,
                u.work(),
            );
            store_state(states, s * state_words(), &out);
        }
    }
}

/// The stripped entry (the module's note), in a module of its own that the app never loads; its bindings are a pair
/// entry's, `marks` and `words` unread.
#[cfg(any(not(target_arch = "spirv"), feature = "variant_stripped_heggie_rk4"))]
#[spirv(compute(threads(64)))]
#[allow(clippy::too_many_arguments)]
pub fn survey_stripped_heggie_rk4_bare(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
    #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] _marks: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 5)] _words: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 6)] list: &[u32],
) {
    stripped_lane(id.x, u, thresholds, records, states, list);
}

/// The stripped entry's module: built by `cargo xtask build-kernel` beside the pairs', loaded only by the measurement.
#[cfg(not(target_arch = "spirv"))]
pub const STRIPPED_MODULE: VariantModule = VariantModule {
    regularisation: "stripped",
    stepper: "heggie_rk4",
    ftle: false,
    feature: "variant_stripped_heggie_rk4",
    entry: "stage_survey_variants_survey_stripped_heggie_rk4_bare",
};
