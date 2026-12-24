//! The Chazy fields of stored records, read by the kernel's own classifier (`kernel::chazy`): what a stain's Chazy lane
//! holds (`render::chazy_lane`) and what the legend counts, so the picture and its key are one rule's answer.
//!
//! A record holds what the classifier reads: the live `r` and `p`, `E_0`, the stored level of `I_max`, the masses and,
//! through the descriptor's mass-weighted magnitudes, `R_0` ([`r_0`]). Records that hold outcomes alone do not, so they
//! get no lane.

use std::mem::{offset_of, size_of};

use kernel::chazy::{
    fold_final, fold_status, fold_structure, i_max_decode, label_of, q_of, ChazyCfg, Final,
    Playhead, Status,
};
use kernel::payload::{sd_I_max, sd_state, ICDescriptor, SimStateFTLE, STATE_COLLISION};
use render::chazy_lane::Chazy;

use super::record::{Record, RecordBytes};
use crate::forward_table::CHUNK;

/// What the classifier reads of a record.
#[derive(Clone, Copy)]
struct Inputs {
    packed_a: u32,
    m: [f32; 3],
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
    e_0: f32,
    r_0: f32,
}

/// `R_0`, the starting hyperradius `√(I_0/M)`, from the descriptor's magnitudes: they are mass-weighted Jacobi lengths,
/// `√μ_ρ·|ρ|` and `√μ_λ·|λ|` at `M = 1`, so the sum of their squares is `I_0`.
pub fn r_0(ic: &ICDescriptor) -> f32 {
    r_0_of(ic.rho_mag, ic.lambda_mag)
}

fn r_0_of(rho: f32, lambda: f32) -> f32 {
    (rho * rho + lambda * lambda).sqrt()
}

impl Inputs {
    /// Whether the record is a marched sample's: every start has a size, and the zero record a picture holds where a quad
    /// is still to come has none. Its zeros would read as a parabolic bound orbit.
    fn marched(&self) -> bool {
        self.r_0 > 0.0
    }

    /// The fields. One classification serves all four: `chazy_final`, `chazy_status`, `chazy_structure` and `chazy_q`
    /// each classify again.
    fn read(&self) -> Chazy {
        let Inputs {
            packed_a,
            m,
            r,
            p,
            e_0,
            r_0,
        } = *self;
        let level = sd_I_max(packed_a);
        let label = label_of(m, r, p, e_0, r_0, level);
        let row = fold_structure(label);
        let i_0 = (m[0] + m[1] + m[2]) * r_0 * r_0;
        let ph = Playhead::from_momenta(m, r, p, e_0, r_0, i_max_decode(level, i_0));
        let q = q_of(&ph, row, ChazyCfg::defaults().eps);
        let (final_motion, status) = if sd_state(packed_a) == STATE_COLLISION {
            (Final::Collision, Status::Collision)
        } else {
            (fold_final(label), fold_status(label))
        };
        Chazy {
            final_motion: final_motion.code(),
            status: status.code(),
            structure: row.code(),
            q,
        }
    }
}

/// The Chazy fields of `record` at the state it holds.
pub fn read(record: &Record) -> Chazy {
    inputs(record).read()
}

/// [`read`], or none for the zero record of a quad still to come.
pub fn measured(record: &Record) -> Option<Chazy> {
    let i = inputs(record);
    i.marched().then(|| i.read())
}

fn inputs(record: &Record) -> Inputs {
    let Record { sim, ic, .. } = record;
    Inputs {
        packed_a: sim.packed_a,
        m: [ic.m0, ic.m1, ic.m2],
        r: sim.r,
        p: sim.p,
        e_0: sim.E_0,
        r_0: r_0(ic),
    }
}

/// The Chazy lane of `bytes`' samples, in their order: [`read`] over the elements at the ledger's offsets, split over
/// the cores. Not on the shared pool: its workers may be marching, and the frame waits for this.
pub fn lane(bytes: &RecordBytes) -> Vec<u8> {
    let sims = bytes
        .simstate
        .as_chunks::<{ size_of::<SimStateFTLE>() }>()
        .0;
    let ics = bytes.ic.as_chunks::<{ size_of::<ICDescriptor>() }>().0;
    let cores = if cfg!(target_arch = "wasm32") {
        1
    } else {
        crate::pool::available().get()
    };
    let part = sims.len().div_ceil(cores).max(CHUNK);
    if sims.len() <= part {
        return elements(sims, ics);
    }
    std::thread::scope(|s| {
        let parts: Vec<_> = sims
            .chunks(part)
            .zip(ics.chunks(part))
            .map(|(sims, ics)| s.spawn(move || elements(sims, ics)))
            .collect();
        parts
            .into_iter()
            .flat_map(|p| {
                p.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// The lane elements of the samples whose stored elements are `sims` and `ics`.
fn elements(
    sims: &[[u8; size_of::<SimStateFTLE>()]],
    ics: &[[u8; size_of::<ICDescriptor>()]],
) -> Vec<u8> {
    let word = |e: &[u8], at: usize| {
        let mut w = [0; 4];
        w.copy_from_slice(&e[at..at + 4]);
        u32::from_le_bytes(w)
    };
    let real = |e: &[u8], at: usize| f32::from_bits(word(e, at));
    let bodies =
        |e: &[u8], at: usize| [0, 1, 2].map(|k| [0, 1].map(|c| real(e, at + 8 * k + 4 * c)));
    let samples = sims.iter().zip(ics).map(|(sim, ic)| {
        let i = Inputs {
            packed_a: word(sim, offset_of!(SimStateFTLE, packed_a)),
            m: [
                real(ic, offset_of!(ICDescriptor, m0)),
                real(ic, offset_of!(ICDescriptor, m1)),
                real(ic, offset_of!(ICDescriptor, m2)),
            ],
            r: bodies(sim, offset_of!(SimStateFTLE, r)),
            p: bodies(sim, offset_of!(SimStateFTLE, p)),
            e_0: real(sim, offset_of!(SimStateFTLE, E_0)),
            r_0: r_0_of(
                real(ic, offset_of!(ICDescriptor, rho_mag)),
                real(ic, offset_of!(ICDescriptor, lambda_mag)),
            ),
        };
        i.marched().then(|| i.read())
    });
    render::chazy_lane::bytes(samples)
}

/// Whether the graph's node sources read the lane, so a frame that draws none of them computes none.
pub fn wanted<'a>(sources: impl IntoIterator<Item = &'a str>) -> bool {
    sources
        .into_iter()
        .any(|text| render::sample_lane::Lane::Chazy.reads(text))
}
