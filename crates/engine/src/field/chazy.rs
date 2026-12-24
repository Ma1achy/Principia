//! The Chazy fields of stored records, read by the kernel's own classifier (`kernel::chazy`): what a stain's Chazy lane
//! holds (`render::chazy_lane`) and what the legend counts, so the picture and its key are one rule's answer.
//!
//! A record holds what the classifier reads: the live `r` and `p`, `E_0`, the stored level of `I_max`, the masses and,
//! through the descriptor's mass-weighted magnitudes, `R_0` ([`r_0`]). Records that hold outcomes alone do not, so they
//! get no lane.

use std::mem::{offset_of, size_of};

use kernel::chazy::{
    fold_final, fold_status, fold_structure, i_max_decode, label_of, q_of, ChazyCfg, DecidedLatch,
    Final, Motion, Playhead, Status,
};
use kernel::payload::{
    sd_I_max, sd_state, ICDescriptor, SimStateFTLE, STATE_COLLISION, STATE_DECODE_FAILED,
    STATE_SIM_FAILED,
};
use render::chazy_lane::{Chazy, Decided};

use super::record::{Record, RecordBytes};
use super::rows::{Column, Row};
use super::{FieldError, Marcher, Poll, Stored};
use crate::contract::sim_config::SimConfig;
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

    fn label(&self) -> Motion {
        label_of(
            self.m,
            self.r,
            self.p,
            self.e_0,
            self.r_0,
            sd_I_max(self.packed_a),
        )
    }

    /// The class two playheads are compared by: the coarse label's code; a collision and a failure, which are no label,
    /// their own, past them all.
    fn coarse(&self) -> u32 {
        match sd_state(self.packed_a) {
            s @ (STATE_COLLISION | STATE_SIM_FAILED | STATE_DECODE_FAILED) => {
                Motion::ALL.len() as u32 + s
            }
            _ => self.label().coarse().code(),
        }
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
        let label = self.label();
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
            decided: Decided::NotMeasured,
            changed: None,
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
///
/// `before` holds the same samples at the previous playhead, which says whose class changed since: samples that started
/// elsewhere compare with nothing, so it is ignored where its starts differ.
pub fn lane(bytes: &RecordBytes, before: Option<&RecordBytes>) -> Vec<u8> {
    let before = before.filter(|b| same_starts(bytes, b));
    let sims = elements_of(&bytes.simstate);
    let held = before.map(|b| elements_of(&b.simstate));
    let ics = bytes.ic.as_chunks::<{ size_of::<ICDescriptor>() }>().0;
    let cores = if cfg!(target_arch = "wasm32") {
        1
    } else {
        crate::pool::available().get()
    };
    let part = sims.len().div_ceil(cores).max(CHUNK);
    if sims.len() <= part {
        return elements(sims, held, ics);
    }
    std::thread::scope(|s| {
        let parts: Vec<_> = sims
            .chunks(part)
            .zip(ics.chunks(part))
            .enumerate()
            .map(|(k, (sims, ics))| {
                let held = held.map(|h| &h[k * part..k * part + sims.len()]);
                s.spawn(move || elements(sims, held, ics))
            })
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

type SimBytes = [u8; size_of::<SimStateFTLE>()];
type IcBytes = [u8; size_of::<ICDescriptor>()];

fn elements_of(simstate: &[u8]) -> &[SimBytes] {
    simstate.as_chunks().0
}

/// Whether two playheads' records are the same samples: the same starts, in the same order.
fn same_starts(a: &RecordBytes, b: &RecordBytes) -> bool {
    a.ic == b.ic && a.simstate.len() == b.simstate.len()
}

/// What the classifier reads of the stored elements `sim` and `ic`.
fn stored_inputs(sim: &SimBytes, ic: &IcBytes) -> Inputs {
    let word = |e: &[u8], at: usize| {
        let mut w = [0; 4];
        w.copy_from_slice(&e[at..at + 4]);
        u32::from_le_bytes(w)
    };
    let real = |e: &[u8], at: usize| f32::from_bits(word(e, at));
    let bodies =
        |e: &[u8], at: usize| [0, 1, 2].map(|k| [0, 1].map(|c| real(e, at + 8 * k + 4 * c)));
    Inputs {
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
    }
}

/// The lane elements of the samples whose stored elements are `sims` and `ics`, and were `before` at the previous
/// playhead.
fn elements(sims: &[SimBytes], before: Option<&[SimBytes]>, ics: &[IcBytes]) -> Vec<u8> {
    let samples = sims.iter().zip(ics).enumerate().map(|(k, (sim, ic))| {
        let now = stored_inputs(sim, ic);
        now.marched().then(|| Chazy {
            changed: before.map(|b| stored_inputs(&b[k], ic).coarse() != now.coarse()),
            ..now.read()
        })
    });
    render::chazy_lane::bytes(samples)
}

/// An offline run of `sim`'s field: its records at the horizon and, sample by sample, when its class was decided, the
/// label read at every landing of the march. The app's runs keep one playhead's records and cannot say.
pub fn decided(sim: &SimConfig, size: [usize; 2]) -> Result<(Stored, Vec<Decided>), FieldError> {
    let marcher = Marcher::new(sim, size, true)?;
    let every: Vec<u32> = (0..=marcher.top()).collect();
    let step = marcher.grid().values.delta_sync;
    let samples = super::shared_pool()?.map(size[0] * size[1], |i| {
        let mut column = Column::new(i, every.len());
        column
            .window(&every)
            .map_err(|e| FieldError::Shape(format!("{e:?}")))?;
        while column.poll(&marcher, u32::MAX)? != Poll::Done {}
        let mut latch = DecidedLatch::new();
        let mut last = None;
        for &k in &every {
            let Row::Ready((outcome, record)) = column.row(k) else {
                return Err(FieldError::Shape(format!("row {k} was not marched")));
            };
            latch.observe(inputs(record).label(), k as f32 * step);
            last = Some((*outcome, *record));
        }
        let (outcome, record) =
            last.ok_or_else(|| FieldError::Shape("a run of no landing".to_owned()))?;
        // A collision or a failure ends the motion, whose class is then of no orbit that goes on.
        let ended = matches!(
            sd_state(record.sim.packed_a),
            STATE_COLLISION | STATE_SIM_FAILED | STATE_DECODE_FAILED
        );
        let decided = latch
            .decided()
            .filter(|_| !ended)
            .map_or(Decided::Never, Decided::At);
        Ok::<_, FieldError>((outcome, record, decided))
    })?;
    let mut decided = Vec::with_capacity(samples.len());
    let (mut outcomes, mut records) = (Vec::new(), Vec::new());
    for (o, r, d) in samples {
        outcomes.push(o);
        records.push(r);
        decided.push(d);
    }
    Ok((marcher.stored(outcomes, records)?, decided))
}

/// The lane of an offline run ([`decided`]).
pub fn decided_lane(stored: &Stored, decided: &[Decided]) -> Vec<u8> {
    render::chazy_lane::bytes(
        stored
            .records
            .iter()
            .zip(decided)
            .map(|(r, &decided)| Some(Chazy { decided, ..read(r) })),
    )
}

/// Whether the graph's node sources read the lane, so a frame that draws none of them computes none.
pub fn wanted<'a>(sources: impl IntoIterator<Item = &'a str>) -> bool {
    sources
        .into_iter()
        .any(|text| render::sample_lane::Lane::Chazy.reads(text))
}
