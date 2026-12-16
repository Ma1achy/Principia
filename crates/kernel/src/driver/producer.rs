//! The payload's producer (dd_integrator §4, seam 5: "every field of the generation-root ledger written, per its
//! metadata"): [`produce`], one call that writes every stored field of a sample, the FTLE tier's `SimState` and its
//! word, from the decoded IC and the sim key. It is the join of the paths that each write part of the payload:
//! the dispatch-time label ([`crate::detect::t0`]), the one loop's march with its monitored write
//! ([`super::march`], [`super::cadence::monitored`]), the word's crossing cadence ([`super::cadence::WordCadence`]) and the Benettin shadow
//! ([`super::benettin`]). The narrower entry points each leave the other's fields at their zero: `march_word` stores no
//! `S`, `r_sh` or `p_sh`, and `march_ftle` no `last_symbol` or word.
//!
//! **One writer per field** ([`WRITERS`], on the host only). The ledger names a field; the table names the one function
//! that stores the value a sample that ran ends with. The failed-state values of every field come from one other
//! writer, `super::failure`'s (`sim_failed`, `decode_failed`, `failed_shadow`; payload §1), and the unset values a
//! march starts from (`d_min` unset, `dmin_pair` 3) are the march's initial word, replaced by the measured writer
//! whenever the cadence latched anything. The plan is unclear here: it asks for every field "written, per its metadata"
//! with one writer, while the failure path and the initial word also write fields by design; chose to name, per field,
//! the function whose output holds its final value on a measured sample, and to keep the failure path as the one writer
//! of every failed-state value, because that is the split the code already has and the bitwise and resume tests rely
//! on.

use super::advance::Lent;
use super::benettin::{Absolute, Benettin, BenettinParams};
use super::cadence::{monitored, WordCadence, WrapperCadence};
use super::carried::Carried;
use super::failure::{decode_failed, failed_shadow};
use super::march::{march, LoopUniforms, Pair, WrapperReal};
use crate::decode::{Degenerate, Ic};
use crate::detect::collision::CollisionRadius;
use crate::detect::t0::t0;
use crate::generated::links::LinkReal;
use crate::payload::{fgw_pack, SimStateBaseOf, SimStateFTLEOf, STATE_DECODE_FAILED};
use crate::real::IeeeBits;
use crate::regularisation::interval::Regulariser;
use crate::word::WordBuffer;

/// The stored sample of `ic`, tagged `degenerate` by the decoder or not, under the loop's values `u`, collision
/// threshold `radius` and Benettin values `params`, by the pair `P`: the FTLE tier's `SimState`, with the sample's word
/// written at `index` in `words`, under the sim key's stop option `stop_on_escape` (`super::cadence`'s note: off, the
/// default, the escape label is live; on, the first label ends the march and stays, the word and `S` with it).
///
/// - An IC [`t0`] labels `decode_failed` is never marched: its `SimState` is [`decode_failed`]'s, the shadow the failed
///   one ([`failed_shadow`]), and its word empty.
/// - Every other IC is marched once on the one loop: the march's own cadence ([`WrapperCadence::with_radius`]) wrapped
///   in the word's ([`WordCadence`]), with the shadow as the loop's co-march; then `last_symbol` mirrored from the
///   word, the monitored and detected fields written ([`monitored`]) and the shadow's `r_sh`, `p_sh` and `S`
///   ([`Benettin::write`]). The word cadence only reads the state, so every field but `last_symbol` is
///   [`super::benettin::march_ftle`]'s, bit for bit, and `last_symbol` and the word are
///   [`super::march::march_word`]'s.
/// - Under a regulariser that does not march the co-march ([`Regulariser::CO_MARCH`]) no shadow is marched: its joint
///   march is not built, so the shadow is the failed one ([`failed_shadow`]) and `ftle` reads invalid.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn produce<P, R, B>(
    ic: &Ic<R>,
    degenerate: Option<Degenerate>,
    u: &LoopUniforms<R>,
    radius: CollisionRadius,
    params: BenettinParams<R>,
    index: usize,
    words: &mut B,
    stop_on_escape: bool,
) -> SimStateFTLEOf<R>
where
    P: Pair,
    R: WrapperReal + LinkReal + IeeeBits,
    B: WordBuffer + ?Sized,
{
    // The word starts empty (`WordCadence::new`'s precondition), and a sample that is never marched keeps it so.
    words.store(index, fgw_pack([0; 4], 0));
    let start = t0(ic, degenerate, &radius);
    if start.state == STATE_DECODE_FAILED {
        return failed_shadow(decode_failed::<R>(start.detail));
    }
    let cadence =
        WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius).stopping_on_escape(stop_on_escape);
    let worded = WordCadence::new(cadence, &ic.r, index, Lent(words));
    let mut carried = Carried::unregistered();
    if <P::Reg as Regulariser>::CO_MARCH {
        let mut shadow = Benettin::<R, Absolute>::new(ic, radius, params);
        let (out, worded) = march::<P::Reg, P::Step, R, _, _>(
            ic,
            u,
            worded,
            &mut shadow,
            &mut carried,
            u.landings,
            u32::MAX,
        );
        shadow.write(written(out, worded))
    } else {
        let (out, worded) = march::<P::Reg, P::Step, R, _, ()>(
            ic,
            u,
            worded,
            &mut (),
            &mut carried,
            u.landings,
            u32::MAX,
        );
        failed_shadow(written(out, worded))
    }
}

/// The march's `out` with `last_symbol` mirrored from the word and the monitored fields written.
#[inline]
fn written<R, W>(
    out: SimStateBaseOf<R>,
    worded: WordCadence<R, WrapperCadence<R>, W>,
) -> SimStateBaseOf<R>
where
    R: WrapperReal + LinkReal + IeeeBits,
    W: WordBuffer,
{
    let packed_a = worded.mirror_last_symbol(out.packed_a);
    let (cadence, _) = worded.into_parts();
    monitored(SimStateBaseOf { packed_a, ..out }, &cadence)
}

/// One row of [`WRITERS`]: a ledger field and the one function that stores its value on a measured sample, by its
/// module under `crates/kernel/src` and its name as declared there (`fn <function>`).
#[cfg(not(target_arch = "spirv"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writer {
    /// The ledger entry's name (`ledger::payload`).
    pub field: &'static str,
    /// The writer's source file, relative to `crates/kernel/src`.
    pub file: &'static str,
    /// The writer's name, as `fn <function>` declares it in `file`.
    pub function: &'static str,
}

#[cfg(not(target_arch = "spirv"))]
const fn w(field: &'static str, file: &'static str, function: &'static str) -> Writer {
    Writer {
        field,
        file,
        function,
    }
}

/// Every stored ledger field, the `SimState`'s, the word's and the `ICDescriptor`'s, with its one writer on a measured
/// sample (the module's note). A derived field has no writer: it is computed at read from the stored fields it names.
#[cfg(not(target_arch = "spirv"))]
pub const WRITERS: &[Writer] = &[
    // The march's own write: the state where it stopped, the Welford co-moments, the counts and the budget's flag.
    w("r", "driver/march.rs", "finish"),
    w("p", "driver/march.rs", "finish"),
    w("mean_y", "driver/march.rs", "finish"),
    w("C_ty", "driver/march.rs", "finish"),
    w("total_substeps", "driver/march.rs", "finish"),
    w("t_end_step", "driver/march.rs", "finish"),
    w(
        "budget_exhausted",
        "regularisation/budget.rs",
        "latch_exhausted",
    ),
    // The step cap's flag: only the one loop's march writes it.
    w("interval_capped", "driver/march.rs", "finish"),
    // The shape readout's registers and the departed bit.
    w("theta", "driver/shape.rs", "store"),
    w("closure_min", "driver/shape.rs", "store"),
    w("closure_step", "driver/shape.rs", "store"),
    w("departed", "driver/shape.rs", "store"),
    // The monitored and detected fields, written after the march from the cadence it ran with.
    w("E_0", "driver/cadence.rs", "written"),
    w("Lz_0", "driver/cadence.rs", "written"),
    // `saturated` is the substep law's `N_max` bit, OR-ed here with the regularised march's counted signals:
    // this is the write the stored bit ends with.
    w("saturated", "driver/cadence.rs", "written"),
    w("dmin_pair", "driver/cadence.rs", "written"),
    w("t_dmin_step", "driver/cadence.rs", "written"),
    w("coll_floor", "driver/cadence.rs", "written"),
    // The Chazy latch's stored level (chazy drill-down §6).
    w("I_max", "driver/cadence.rs", "written"),
    w("state", "detect/label.rs", "write"),
    w("detail", "detect/label.rs", "write"),
    w("d_min", "driver/latch.rs", "persist"),
    w("dE_max", "driver/latch.rs", "persist"),
    w("dLz_max", "driver/latch.rs", "persist"),
    w("dE_reg_final", "driver/latch.rs", "persist_de_reg"),
    w("dE_reg_max", "driver/latch.rs", "persist_de_reg"),
    w("floor_hits", "regularisation/budget.rs", "write"),
    w("cap_hits", "regularisation/budget.rs", "write"),
    // The word and its mirror.
    w("last_symbol", "driver/cadence.rs", "mirror_last_symbol"),
    w("payload", "word/append.rs", "fgw_append"),
    w("length", "word/append.rs", "fgw_append"),
    // The FTLE tier's shadow.
    w("r_sh", "driver/benettin.rs", "write"),
    w("p_sh", "driver/benettin.rs", "write"),
    w("S", "driver/benettin.rs", "write"),
    // The decode's `ICDescriptor` (dd_decoder §3.6): every field from the decoded `(m, r, p)`, `rho_angle` from the
    // configuration block's `Φ`, which replaces the one `fields` was handed.
    w("m0", "decode/descriptor.rs", "fields"),
    w("m1", "decode/descriptor.rs", "fields"),
    w("m2", "decode/descriptor.rs", "fields"),
    w("q_mass", "decode/descriptor.rs", "fields"),
    w("rho_mag", "decode/descriptor.rs", "fields"),
    w("lambda_mag", "decode/descriptor.rs", "fields"),
    w("rho_ratio", "decode/descriptor.rs", "fields"),
    w("rho_angle", "decode/descriptor.rs", "config_angle"),
    w("K_0", "decode/descriptor.rs", "fields"),
    w("V_0", "decode/descriptor.rs", "fields"),
    w("virial_ratio", "decode/descriptor.rs", "fields"),
    w("r_min_pair_0", "decode/descriptor.rs", "fields"),
];
