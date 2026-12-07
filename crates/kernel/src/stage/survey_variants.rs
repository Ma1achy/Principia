//! The survey's baked variants: the regularisation, the stepper and the FTLE shadow, one `#[spirv]` entry per pair.
//! The entry [`super::survey`] is the default pair (Heggie × RK4) with no shadow, in the base module; every other pair is
//! an entry here, the stepper `S` under the regularisation `G` as `Composed<S, G>`, the one type [`variant_lane`] is
//! generic over. Only the `none` pairs also have the shadow on.
//!
//! **One module per variant.** Each entry is behind its own cargo feature (`variant_<regularisation>_<stepper>_<plain|ftle>`)
//! and `cargo xtask build-kernel` builds each with `--no-default-features` and that feature alone, so a SPIR-V module holds
//! the one entry, its march and nothing else; the modules compile in parallel, and the engine loads and compiles a pair's
//! module only when the pair is first marched. The host build holds every entry, so each host lane is at its entry's type
//! ([`PLAIN_LANES`]) and [`PLAIN_MODULES`] and [`FTLE_MODULES`] name every module.
//!
//! **Baked, never branched.** The occupant is a type parameter of [`variant_lane`] and [`ftle_lane`] and the shadow is
//! the choice of function, so no uniform holds an occupant or an FTLE flag: [`SurveyUniforms`] is the shared
//! per-dispatch uniform and [`FtleUniforms`] exists only in the entries that march a shadow.
//!
//! **The shadow's own buffer.** An FTLE entry binds one more storage buffer, `shadows`, [`shadow_words`] words a slot,
//! and leaves the `SimState` slot in the base layout, so the resolve pass and the gate read it unchanged and an FTLE-off
//! entry names no shadow state at all. The shadow's sum `S` is the slot's `S` word.
//!
//! **Entry names end in a letter**: naga appends `_` to a name ending in a digit, so `survey_none_rk4` would be written
//! `survey_none_rk4_` and no pipeline would find it; the shadow-off entries end `_plain`.
//!
//! **Not baked: a regularised pair with the shadow.** An occupant that owns its time mapping has no joint shadow march
//! (`driver::producer`), so its shadow would be the failed one and `ftle` would read invalid; those pairs have no
//! shadow entry.
//!
//! **The march stops at `min(k_stop, horizon)`** by shortening the loop values' horizon, and a sample so stopped short
//! is relabelled `running` from `bounded`, as the plain survey labels it. The shadow's march has no stop-index entry, so
//! the shortened horizon and the relabel are what make it write the sample the plain survey writes.
//!
//! No workgroup memory, no storage slice in a struct: the same shape as [`super::survey`].

use spirv_std::glam::{UVec3, UVec4};
use spirv_std::spirv;

use super::survey::{
    march_ordinary, read_record, record_words, slot_finished, state_words, store_state,
    SurveyUniforms,
};
use crate::decode::Ic;
use crate::driver::advance::Advance;
use crate::driver::benettin::{integrate_ftle, BenettinParams};
use crate::driver::substep::NsubThresholds;
use crate::occupant::kdk::Kdk;
use crate::occupant::rk4::Rk4;
use crate::occupant::yoshida4::Yoshida4;
use crate::occupant::yoshida6::Yoshida6;
use crate::payload::{
    sd_state, set_state, SimStateBase, SimStateFTLE, STATE_BOUNDED, STATE_RUNNING,
};
use crate::regularisation::az::AarsethZare;
use crate::regularisation::heggie::Heggie;
use crate::regularisation::logh::LogH;
use crate::regularisation::{Composed, NoRegularisation};
use crate::stage::survey::{FieldAz, FieldLogH, FieldValues};

/// The words of one shadow slot: `r_sh` (6), `p_sh` (6) and the sum `S` (1), padded to 16 so a slot is four
/// 16-byte rows. A structural size of the layout below, not a register constant.
#[inline]
pub fn shadow_words() -> usize {
    16
}

/// The Benettin values of an FTLE entry: `x`: `‖δ₀‖`'s f32 bits; `y`: `n_renorm`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct FtleUniforms {
    /// The values.
    pub shadow: UVec4,
}

impl FtleUniforms {
    /// The uniform of `params`.
    #[inline]
    pub fn new(params: BenettinParams<f32>) -> Self {
        FtleUniforms {
            shadow: UVec4::new(params.delta_0.to_bits(), params.n_renorm, 0, 0),
        }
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

/// The march of one record by the occupant `A` with its shadow, `ic` to `min(k_stop, horizon)`: the FTLE tier's
/// `SimState`, `integrate_ftle`'s.
#[inline]
pub fn march_ftle<A: Advance>(
    ic: &Ic<f32>,
    k_stop: u32,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    f: &FtleUniforms,
) -> SimStateFTLE {
    let mut loop_values = u.loop_values(thresholds);
    if k_stop < loop_values.horizon_steps {
        loop_values.horizon_steps = k_stop;
    }
    let mut out =
        integrate_ftle::<A, f32>(ic, &loop_values, u.radius(), f.params(), u.stop_on_escape());
    if k_stop < u.loop_values(thresholds).horizon_steps && sd_state(out.packed_a) == STATE_BOUNDED {
        out.packed_a = set_state(out.packed_a, STATE_RUNNING);
    }
    out
}

/// The slot of the copy's sample `i`, and whether `i` is a sample of the copy.
#[inline]
fn slot(i: u32, u: &SurveyUniforms) -> (usize, bool) {
    ((u.copy_index() * u.samples() + i) as usize, i < u.samples())
}

/// The lane of the copy's sample `i` marched by the occupant `A`, no shadow: [`super::survey::survey_lane`]'s with the
/// occupant a parameter.
#[inline]
pub fn variant_lane<A: Advance>(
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
        let out = march_ordinary::<A>(&ic, k_stop, u, thresholds);
        store_state(states, at, &out);
    }
}

/// The lane of the copy's sample `i` marched by the occupant `A` with its shadow: the `SimState` in its base layout at
/// the sample's slot, the shadow at the same slot of `shadows`.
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
    let (s, inside) = slot(i, u);
    let at = s * state_words();
    if inside && !slot_finished(states, at, u) {
        let (ic, k_stop) = read_record(records, s * record_words());
        let out = march_ftle::<A>(&ic, k_stop, u, thresholds, f);
        store_state(states, at, &base_of(&out));
        store_shadow(shadows, s * shadow_words(), &out);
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

/// One host lane of an entry: [`variant_lane`] at the entry's type, the CPU arm of the entry.
#[cfg(not(target_arch = "spirv"))]
pub type PlainLane = fn(u32, &SurveyUniforms, &NsubThresholds, &[u32], &mut [u32]);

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
            pub fn $off(
                #[spirv(global_invocation_id)] id: UVec3,
                #[spirv(uniform, descriptor_set = 0, binding = 0)] u: &SurveyUniforms,
                #[spirv(uniform, descriptor_set = 0, binding = 1)] thresholds: &NsubThresholds,
                #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] records: &[u32],
                #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] states: &mut [u32],
            ) {
                variant_lane::<$occupant>(id.x, u, thresholds, records, states);
            }
        )*

        /// Each shadow-off entry's name (the kernel function's, without the module's prefix) and its host lane.
        #[cfg(not(target_arch = "spirv"))]
        pub const PLAIN_LANES: &[(&str, PlainLane)] =
            &[$((stringify!($off), variant_lane::<$occupant> as PlainLane)),*];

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
