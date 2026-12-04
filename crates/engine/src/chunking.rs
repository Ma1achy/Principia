//! Bounded dispatch: a long march split into chunks, each small enough to return before a driver's watchdog, with the
//! march carried between them and the result word for word the one long dispatch's.
//!
//! **The bound is on work, counted.** A thread stops a chunk at the first macro-step boundary where it has taken
//! [`DISPATCH_CHUNK_SUBSTEPS`] substeps in the dispatch (`kernel::stage::survey::march_chunk`), so its work in one
//! dispatch is under the bound plus one macro-step's. Don't derive a macro-step count from `N_max` and call it the
//! bound: the survey's occupant, Heggie, owns its time mapping and takes as many steps in a macro-step as its step rule
//! asks, so `N_max` caps nothing there. A macro-step is the unit a chunk ends on.
//!
//! **One mechanism for both sides.** A chunk is `march_chunk`: the GPU's `survey_chunk` entry and the CPU's [`Marching`]
//! call the same lane, each reading the slot and the carried buffer the last chunk wrote. The CPU side yields to its
//! caller between rounds ([`Marching::run`]), so a long CPU march does not hold a thread or a frame for its whole
//! length.
//!
//! **The number of dispatches is not known beforehand**: a thread that meets a hard stretch takes fewer macro-steps in
//! a dispatch. A round is repeated until every slot is settled (`slot_settled`); each round takes at least one
//! macro-step of every unsettled slot, so no more than the horizon's rounds are ever needed.

use kernel::decode::Ic;
use kernel::driver::carried::Carried;
use kernel::driver::substep::NsubThresholds;
use kernel::stage::survey::{
    carried_words, fresh, read_record, record_words, slot_settled, state_words, store_carried,
    survey_chunk_lane, ChunkUniforms, SurveyUniforms,
};
use ledger::constants::DISPATCH_CHUNK_SUBSTEPS;

use crate::compute::ComputeError;
use crate::pool::Pool;

/// The substeps one thread may march in one dispatch, the register's `dispatch_chunk_substeps`.
pub const CHUNK_SUBSTEPS: u32 = DISPATCH_CHUNK_SUBSTEPS.number() as u32;

/// A chunk of no substeps would stop every march before its first macro-step and so never advance it: refused.
pub fn check_work(work: u32) -> Result<(), ComputeError> {
    if work == 0 {
        return Err(ComputeError(
            "a chunk bound of 0 substeps never advances the march".into(),
        ));
    }
    Ok(())
}

/// A set of samples marched chunk by chunk on the CPU, in the buffers the GPU's chunked survey uses: the records, the
/// slots and the carried states, one copy.
pub struct Marching {
    records: Vec<u32>,
    states: Vec<u32>,
    carried: Vec<u32>,
    u: SurveyUniforms,
    thresholds: NsubThresholds,
}

impl Marching {
    /// The march of `records` from `states` (their slots, [`fresh`] for a sample to march), each sample's carried state
    /// unregistered, under `u` and `thresholds`. The uniform's `samples` is set to the samples held.
    pub fn new(
        records: Vec<u32>,
        states: Vec<u32>,
        mut u: SurveyUniforms,
        thresholds: NsubThresholds,
    ) -> Self {
        let n = records.len() / record_words();
        assert_eq!(states.len(), n * state_words(), "one slot per record");
        u.slice.x = n as u32;
        u.slice.y = 0;
        let mut carried = vec![0; n * carried_words()];
        for s in 0..n {
            store_carried(
                &mut carried,
                s * carried_words(),
                &Carried::<f32>::unregistered(),
            );
        }
        Marching {
            records,
            states,
            carried,
            u,
            thresholds,
        }
    }

    /// Every sample marched from [`fresh`] slots: `ics` with their stop indices `k_stops`.
    pub fn from_ics(ics: &[(Ic<f32>, u32)], u: SurveyUniforms, thresholds: NsubThresholds) -> Self {
        let mut records = vec![0; ics.len() * record_words()];
        let mut states = vec![0; ics.len() * state_words()];
        for (s, (ic, k_stop)) in ics.iter().enumerate() {
            let at = s * record_words();
            kernel::stage::decode::write_ic_at(&mut records, at, ic);
            records[at + kernel::stage::decode::ic_words()] = *k_stop;
            kernel::stage::survey::store_state(&mut states, s * state_words(), &fresh());
        }
        Marching::new(records, states, u, thresholds)
    }

    /// One round: every sample marches one chunk of `work` substeps, on `pool`, each through the kernel's chunk lane on a
    /// copy of its own slot, so the round is the GPU dispatch's, sample for sample.
    pub fn round(&mut self, pool: &Pool, work: u32) -> Result<(), ComputeError> {
        check_work(work)?;
        let (rw, sw, cw) = (record_words(), state_words(), carried_words());
        let n = self.records.len() / rw;
        let chunk = ChunkUniforms::new(&self.u, work);
        // A one-sample copy per lane: the lane indexes slot 0 of the buffers it is handed.
        let mut one = chunk;
        one.slice.x = 1;
        let marched = pool.map::<_, ComputeError>(n, |s| {
            let record = self.records[s * rw..(s + 1) * rw].to_vec();
            let mut state = self.states[s * sw..(s + 1) * sw].to_vec();
            let mut carried = self.carried[s * cw..(s + 1) * cw].to_vec();
            survey_chunk_lane(0, &one, &self.thresholds, &record, &mut state, &mut carried);
            Ok((state, carried))
        })?;
        for (s, (state, carried)) in marched.into_iter().enumerate() {
            self.states[s * sw..(s + 1) * sw].copy_from_slice(&state);
            self.carried[s * cw..(s + 1) * cw].copy_from_slice(&carried);
        }
        Ok(())
    }

    /// Whether every sample is settled: finished, or at its stop ([`slot_settled`]).
    pub fn settled(&self) -> bool {
        let (rw, sw) = (record_words(), state_words());
        (0..self.records.len() / rw).all(|s| {
            let (_, k_stop) = read_record(&self.records, s * rw);
            slot_settled(&self.states, s * sw, k_stop, &self.u)
        })
    }

    /// Rounds of `work` substeps until every sample is settled, calling `yield_now(rounds)` after each: the caller's
    /// chance to draw a frame, answer input or stop (return `false`) between chunks. At least one round runs, so a
    /// sample stopped at 0 is labelled. Returns the rounds run.
    pub fn run(
        &mut self,
        pool: &Pool,
        work: u32,
        mut yield_now: impl FnMut(u32) -> bool,
    ) -> Result<u32, ComputeError> {
        let mut rounds = 0;
        // Each round takes a macro-step of every unsettled sample, so the horizon's rounds are all there can be.
        let most = self.u.key.y.max(1);
        while rounds < most {
            self.round(pool, work)?;
            rounds += 1;
            let carry_on = yield_now(rounds);
            if self.settled() || !carry_on {
                break;
            }
        }
        Ok(rounds)
    }

    /// Resets every sample's carried state to unregistered, as a march that kept none between chunks would.
    pub fn forget_carried(&mut self) {
        let c = Carried::<f32>::unregistered();
        for s in 0..self.carried.len() / carried_words() {
            store_carried(&mut self.carried, s * carried_words(), &c);
        }
    }

    /// The slots' words, [`state_words`] per sample.
    pub fn states(&self) -> &[u32] {
        &self.states
    }

    /// The carried states' words, [`carried_words`] per sample.
    pub fn carried(&self) -> &[u32] {
        &self.carried
    }
}
