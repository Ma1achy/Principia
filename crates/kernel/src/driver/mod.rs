//! The driver layer: the one loop every regulariser × stepper pair is marched by, around the regulariser box, and the
//! event ticks it stores ([`march`], [`ticks`]); the occupant seam a stepper's block runs through, `ADVANCE`
//! ([`advance`]); the per-step callback the march passes in ([`cadence`]), with the COM projection ([`project`]) and the
//! invariant monitor ([`monitor`]) it runs after every step, and its write of the monitored fields
//! ([`cadence::monitored`]). The substep control under `none` ([`substep`]): the position-quantised `d²`, the `N_sub`
//! bucket over the sim key's threshold table and the per-run substep record; and the host's generator of that table
//! ([`nsub_table`]), which the SPIR-V build does not take. The Welford diffusion's per-landing update and closed-form
//! time moments ([`welford`]; payload §4). The monotone latches `d_min`, `dE_max` and `dLz_max`, local f32s packed to the
//! payload's f16 halves at a persist boundary and reloaded from them at a resume ([`latch`]; payload §1, §2). The FTLE
//! tier's Benettin shadow, the loop's co-march ([`benettin`]). The live shape readout, `θ̃` with its pole hold in
//! `_reserved` ([`shape`]), and the closure registers with their departure gate ([`closure`]). The regularised state a
//! trajectory carries from one interval to the next, in a buffer beside `SimState` ([`carried`]). The payload's
//! producer, which joins the march, the word and the shadow into one call that writes every stored field
//! ([`producer`]; seam 5). Like the physics layer, it allocates nothing (Part 2c rule 5; `cargo xtask lint no-alloc`).

pub mod advance;
pub mod benettin;
pub mod cadence;
pub mod carried;
pub mod closure;
pub mod failure;
pub mod latch;
pub mod march;
pub mod monitor;
#[cfg(not(target_arch = "spirv"))]
pub mod nsub_table;
pub mod producer;
pub mod project;
pub mod shape;
pub mod substep;
pub mod terminal;
pub mod ticks;
pub mod welford;
