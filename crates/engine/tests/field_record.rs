//! The CPU field's stored records (`engine::field::record`): each sample's `SimState`, word and `ICDescriptor`, read
//! back through the ledger's CPU read side as the shader reads them.
//!
//! The view is the app's zero view (`gui::real::capture_view`): the latent chart `z_α × z_β` over its default window,
//! `z₀` at the origin, horizon 50, here at 16 × 16 samples. The pass criteria:
//! - **the label**: every record, unpacked by `kernel::payload::sim_state_from_ftle` from the bytes the buffers hold,
//!   reads the field's own outcome, `state` and `detail` equal, on every sample;
//! - **the march's own values**: on every sample the march ran to an end it did not fail on, the stored `r` and `p`,
//!   the read side's shape point `n`, its energy drift against the march's own `E_0` and `t_end_step` equal the
//!   march's (Heggie's `HgAdvanced`, the cadence's monitor, `kernel::shape::shape`) bit for bit, and `t_end_fraction`
//!   is `boundary / k_target`; each record's masses are the march's IC's, bit for bit;
//! - **workers**: the records of one worker and of three are the same, every byte, and the plain field (marched
//!   without the word) has their outcomes;
//! - **no plausible zero**: every record reads `ftle` as the canonical NaN, `ftle_valid` false even where the read side
//!   counts renormalisations, and over the view the values the march computes (`t_end_step`, `theta`, `t_dmin_step`,
//!   `total_substeps`, the word's length) are not all zero;
//! - **settled at dispatch**: a start already inside `r_coll` reads `collision` with its pair, `t_end_step` 0, and a
//!   degenerate decode reads `decode_failed` with its detail;
//! - **a failed decode through the field** (the plane's mass coordinate NaN): each record reads `decode_failed`, every
//!   count 0, and holds the decode stage's own descriptor, narrowed once;
//! - **the shape readout beside the wrapper's**: on an 8 × 8 zero view, every record whose outcome the kernel's wrapper
//!   (`first_slice::march::<HeggieRk4>`, on the loop) shares has the wrapper's `theta`, bit for bit;
//! - **the field on the one loop**: every pair, and Heggie × RK4 with a step budget spent early, marched in the field's
//!   slot from the figure-eight, the figure-eight nudged by `10⁻²`, Burrau's 3–4–5 and a thrown body, under both stop
//!   options, whole, in chunks and at each row of a column, equals the kernel loop's march
//!   (`kernel::stage::survey::march_chunk`, the GPU lane's CPU reference), every word; an escape and a spent budget are
//!   among them.
//!
//! Each has a control arm: a word swapped, the rows flipped, one record changed under the other worker count, the shadow's
//! failed mark replaced by a finite sum, the computed values zeroed, the descriptor zeroed, `theta` moved by one ulp,
//! the reference on the old macro-step grid.

use std::num::NonZeroUsize;
use std::sync::OnceLock;

use engine::contract::sim_config::EscapeRule;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::record::{sample_under, Grid, Record, TIER};
use engine::field::{Cpu, Stored};
use engine::first_slice::{narrow, uniforms, HeggieRk4, Quad};
use engine::pool::Pool;
use kernel::chart::Latent;
use kernel::decode::{Degenerate, Ic};
use kernel::driver::cadence::WrapperCadence;
use kernel::payload::{
    energy_drift, fgw_length_raw, tm_t_end_step, ReadParams, SimState, CANONICAL_QNAN_BITS,
    STATE_COLLISION, STATE_DECODE_FAILED, STATE_SIM_FAILED,
};
use ledger::gen::rust::offsets;
use validation::negative_control;

const SIZE: [usize; 2] = [16, 16];
const HORIZON: f64 = 50.0;

/// The app's zero view at its horizon of 50.
fn zero_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(HORIZON),
        ..quad.sim_key()
    }
}

fn pool(workers: usize) -> Pool {
    Pool::with_threads(NonZeroUsize::new(workers).expect("workers")).expect("the pool")
}

/// The zero view's field and records on `workers` workers.
fn stored_on(workers: usize) -> Stored {
    Cpu.stored_on(&pool(workers), &zero_view(), SIZE)
        .expect("the zero view's records")
}

/// The zero view's records on three workers, computed once for every test and control in this binary.
fn stored() -> &'static Stored {
    static STORED: OnceLock<Stored> = OnceLock::new();
    STORED.get_or_init(|| stored_on(3))
}

/// The zero view's records on one worker, computed once.
fn stored_one() -> &'static Stored {
    static STORED: OnceLock<Stored> = OnceLock::new();
    STORED.get_or_init(|| stored_on(1))
}

/// The ledger struct `name`'s members with their byte offsets, and its size.
fn layout(name: &str) -> (Vec<(&'static str, usize)>, usize) {
    let s = ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == name)
        .expect("the ledger's struct");
    let (at, size) = offsets(&s);
    let members = s
        .members
        .iter()
        .zip(at)
        .map(|(m, at)| (m.name, at as usize))
        .collect();
    (members, size as usize)
}

/// The little-endian u32 at byte `at` of `b`.
fn word_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Record `i` rebuilt from the three buffers' bytes, each member read at the ledger's offset for it, as the shader
/// loads it: every 4-byte member of `SimStateFTLE` and `ICDescriptor` (the one u16 pair, `closure_step` and
/// `_reserved`, read as their shared word), and the word's four.
fn from_bytes(stored: &Stored, i: usize) -> Record {
    let bytes = stored.bytes();
    let (sim_members, sim_size) = layout("SimStateFTLE");
    let (ic_members, ic_size) = layout("ICDescriptor");
    let sim = &bytes.simstate[i * sim_size..(i + 1) * sim_size];
    let ic = &bytes.ic[i * ic_size..(i + 1) * ic_size];
    let at = |members: &[(&str, usize)], name: &str| {
        members
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("the ledger has no `{name}`"))
            .1
    };
    let f = |b: &[u8], members: &[(&str, usize)], name: &str, k: usize| {
        f32::from_bits(word_at(b, at(members, name) + 4 * k))
    };
    let v2 = |name: &str| -> [[f32; 2]; 3] {
        core::array::from_fn(|j| core::array::from_fn(|c| f(sim, &sim_members, name, 2 * j + c)))
    };
    let u = |name: &str| word_at(sim, at(&sim_members, name));
    let s = |name: &str| f(sim, &sim_members, name, 0);
    let d = |name: &str| f(ic, &ic_members, name, 0);
    let pair = u("closure_step");
    let mut out = Record::default();
    out.sim.r = v2("r");
    out.sim.p = v2("p");
    out.sim.r_sh = v2("r_sh");
    out.sim.p_sh = v2("p_sh");
    out.sim.S = s("S");
    out.sim.theta = s("theta");
    out.sim.mean_y = s("mean_y");
    out.sim.C_ty = s("C_ty");
    out.sim.E_0 = s("E_0");
    out.sim.Lz_0 = s("Lz_0");
    out.sim.packed_a = u("packed_a");
    out.sim.packed_b = u("packed_b");
    out.sim.times = u("times");
    out.sim.total_substeps = u("total_substeps");
    out.sim.budget_bits = u("budget_bits");
    out.sim.dE_reg = u("dE_reg");
    out.sim.closure_min = s("closure_min");
    out.sim.closure_step = pair as u16;
    out.sim._reserved = (pair >> 16) as u16;
    out.sim.coll_floor_bits = u("coll_floor_bits");
    out.sim._nhat_lag_0 = s("_nhat_lag_0");
    out.sim._nhat_lag_1 = s("_nhat_lag_1");
    out.sim._nhat_lag_2 = s("_nhat_lag_2");
    out.sim._dmin_d2 = u("_dmin_d2");
    out.sim._march_bits = u("_march_bits");
    out.word = core::array::from_fn(|k| word_at(&bytes.word, 16 * i + 4 * k));
    out.ic.m0 = d("m0");
    out.ic.m1 = d("m1");
    out.ic.m2 = d("m2");
    out.ic.q_mass = d("q_mass");
    out.ic.rho_mag = d("rho_mag");
    out.ic.lambda_mag = d("lambda_mag");
    out.ic.rho_ratio = d("rho_ratio");
    out.ic.rho_angle = d("rho_angle");
    out.ic.K_0 = d("K_0");
    out.ic.V_0 = d("V_0");
    out.ic.virial_ratio = d("virial_ratio");
    out.ic.r_min_pair_0 = d("r_min_pair_0");
    out
}

// ── The label ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Every record of `stored`, rebuilt from the buffers' bytes and unpacked by the read side, reads its sample's outcome,
/// and the bytes rebuild the record exactly.
fn check_label(stored: &Stored) {
    assert_eq!(stored.records.len(), SIZE[0] * SIZE[1]);
    const {
        assert!(
            TIER.has_ftle && TIER.has_word,
            "the records' tier is the full one"
        )
    };
    for (i, (record, outcome)) in stored
        .records
        .iter()
        .zip(&stored.field.outcomes)
        .enumerate()
    {
        let rebuilt = from_bytes(stored, i);
        assert_eq!(
            bits(&rebuilt),
            bits(record),
            "sample {i}'s bytes do not rebuild its record"
        );
        let s = rebuilt.read(&stored.read);
        assert_eq!(
            (s.state, s.detail),
            (outcome.state, outcome.detail),
            "sample {i}'s record does not read its outcome"
        );
    }
}

/// Every field of `r` as bits, so a NaN or a signed zero compares as itself.
fn bits(r: &Record) -> Vec<u32> {
    let s = &r.sim;
    let f = |v: &[[f32; 2]; 3]| v.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>();
    let mut out = [f(&s.r), f(&s.p), f(&s.r_sh), f(&s.p_sh)].concat();
    out.extend(
        [
            s.S,
            s.theta,
            s.mean_y,
            s.C_ty,
            s.E_0,
            s.Lz_0,
            s.closure_min,
            s._nhat_lag_0,
            s._nhat_lag_1,
            s._nhat_lag_2,
        ]
        .map(f32::to_bits),
    );
    out.extend([
        s.packed_a,
        s.packed_b,
        s.times,
        s.total_substeps,
        s.budget_bits,
        s.dE_reg,
        u32::from(s.closure_step),
        u32::from(s._reserved),
        s.coll_floor_bits,
        s._dmin_d2,
        s._march_bits,
    ]);
    out.extend(r.word);
    let d = &r.ic;
    out.extend(
        [
            d.m0,
            d.m1,
            d.m2,
            d.q_mass,
            d.rho_mag,
            d.lambda_mag,
            d.rho_ratio,
            d.rho_angle,
            d.K_0,
            d.V_0,
            d.virial_ratio,
            d.r_min_pair_0,
        ]
        .map(f32::to_bits),
    );
    out
}

#[test]
fn every_record_reads_its_outcome() {
    check_label(stored());
}

negative_control!(
    every_record_reads_its_outcome,
    "packed_a and packed_b swapped in every record, the label is read from the drift latches",
    expected = "does not read its outcome",
    check_label(&{
        let mut s = stored().clone();
        for r in &mut s.records {
            core::mem::swap(&mut r.sim.packed_a, &mut r.sim.packed_b);
        }
        s
    })
);

// ── The march's own values ──────────────────────────────────────────────────────────────────────────────────────────

/// Each sample's decoded IC, as the field decodes and narrows it.
fn ics() -> &'static Vec<(Ic<f32>, Option<Degenerate>)> {
    static ICS: OnceLock<Vec<(Ic<f32>, Option<Degenerate>)>> = OnceLock::new();
    ICS.get_or_init(|| {
        let sim = zero_view();
        let quad = Quad {
            chart: engine::field::latent(&sim),
            window: Window::SQUARE,
            size: SIZE,
        };
        let key = quad.sim_key();
        (0..quad.len())
            .map(|i| {
                let out = engine::decode_dispatch::decode_only_with::<
                    Latent<f32>,
                    kernel::generated::links::Defaults,
                >(&quad.chart, quad.uv(i), &key, None)
                .expect("the decode");
                (narrow(&out.ic), out.degenerate)
            })
            .collect()
    })
}

/// On every sample the march ran to an end it did not fail on, the read side of `stored`'s record gives the march's own
/// state, shape point, energy drift and end, bit for bit; every record's masses are its IC's. Returns how many samples
/// were compared.
fn check_march_values(stored: &Stored) -> usize {
    let key = uniforms(HORIZON).expect("the horizon");
    let grid = Grid::of(&key);
    assert_eq!(stored.read, grid.read());
    let mut compared = 0;
    for (i, ((ic, degenerate), record)) in ics().iter().zip(&stored.records).enumerate() {
        let m = [record.ic.m0, record.ic.m1, record.ic.m2].map(f32::to_bits);
        assert_eq!(
            m,
            ic.m.map(f32::to_bits),
            "sample {i}'s masses are not its IC's"
        );
        let marched = sample_under::<HeggieRk4>(
            EscapeRule::default(),
            &grid,
            ic,
            *degenerate,
            key.radius,
            key.stop_on_escape,
            true,
        );
        if marched.end.is_none() {
            continue;
        }
        let s: SimState = record.read(&stored.read);
        if s.state == STATE_SIM_FAILED {
            continue;
        }
        compared += 1;
        let end = marched.sim;
        let v = |x: [[f32; 2]; 3]| x.map(|c| c.map(f32::to_bits));
        assert_eq!(
            (v(s.r), v(s.p)),
            (v(end.r), v(end.p)),
            "sample {i}'s stored state is not where its march ended"
        );
        assert_eq!(
            s.n.map(f32::to_bits),
            kernel::shape::shape(end.r, ic.m).map(f32::to_bits),
            "sample {i}'s shape point is not its march's"
        );
        let e_0 = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .monitor_state()
            .e_0();
        assert_eq!(
            s.E_0.to_bits(),
            e_0.to_bits(),
            "sample {i}'s E_0 is not its march's"
        );
        assert_eq!(
            s.energy_drift.to_bits(),
            energy_drift(end.r, end.p, ic.m, e_0).to_bits(),
            "sample {i}'s energy drift is not its march's"
        );
        let t_end = tm_t_end_step(end.times);
        assert_eq!(
            s.t_end_step, t_end,
            "sample {i}'s t_end_step is not its march's end"
        );
        assert_eq!(
            s.t_end_fraction.to_bits(),
            (t_end as f32 / stored.read.horizon_steps as f32).to_bits(),
            "sample {i}'s t_end_fraction is not its end over the horizon"
        );
    }
    compared
}

#[test]
fn every_record_holds_its_marchs_own_values() {
    let compared = check_march_values(stored());
    println!("compared {compared} of {} samples", SIZE[0] * SIZE[1]);
    assert!(compared > 0, "no sample's march was compared");
}

negative_control!(
    every_record_holds_its_marchs_own_values,
    "the rows flipped: each record is another sample's",
    expected = "is not",
    {
        let mut s = stored().clone();
        let [w, h] = SIZE;
        s.records = (0..h)
            .rev()
            .flat_map(|y| stored().records[y * w..(y + 1) * w].to_vec())
            .collect();
        check_march_values(&s);
    }
);

// ── Workers ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `a`'s and `b`'s records and outcomes are the same, every byte.
fn check_same(a: &Stored, b: &Stored) {
    assert_eq!(
        a.field, b.field,
        "the outcomes differ between worker counts"
    );
    assert_eq!(a.read, b.read);
    assert!(
        a.bytes() == b.bytes(),
        "the records differ between worker counts"
    );
}

#[test]
fn one_worker_and_three_store_the_same_records() {
    check_same(stored_one(), stored());
    // The plain field, which marches without the word, has the records' outcomes.
    let field = Cpu
        .field_on(&pool(3), &zero_view(), SIZE)
        .expect("the field");
    assert_eq!(
        field,
        stored().field,
        "the plain field's outcomes are not the records'"
    );
}

negative_control!(
    one_worker_and_three_store_the_same_records,
    "one record's last word changed under one worker",
    expected = "the records differ between worker counts",
    check_same(
        &{
            let mut s = stored_one().clone();
            s.records[SIZE[0] * SIZE[1] - 1].word[3] ^= 1;
            s
        },
        stored()
    )
);

// ── No plausible zero ───────────────────────────────────────────────────────────────────────────────────────────────

/// No record reads an FTLE, even where the read side counts renormalisations.
fn check_no_ftle(stored: &Stored) {
    let counted = ReadParams {
        n_renorm: 1,
        delta_0: 1e-6,
        ..stored.read
    };
    for (i, r) in stored.records.iter().enumerate() {
        for params in [stored.read, counted] {
            let s = r.read(&params);
            assert!(
                !s.ftle_valid && s.ftle.to_bits() == CANONICAL_QNAN_BITS,
                "sample {i} reads an FTLE ({} valid {})",
                s.ftle,
                s.ftle_valid
            );
        }
    }
}

#[test]
fn no_record_reads_an_ftle() {
    check_no_ftle(stored());
}

negative_control!(
    no_record_reads_an_ftle,
    "the shadow's failed mark replaced by a finite sum",
    expected = "reads an FTLE",
    check_no_ftle(&{
        let mut s = stored().clone();
        for r in &mut s.records {
            r.sim.S = 0.5;
        }
        s
    })
);

/// Over the view, the values the march computes are not all zero.
fn check_computed(stored: &Stored) {
    let reads: Vec<SimState> = stored
        .records
        .iter()
        .map(|r| r.read(&stored.read))
        .collect();
    let any = |what: &str, f: &dyn Fn(&SimState) -> bool| {
        assert!(reads.iter().any(f), "no sample stores a {what}: all zero");
    };
    any("t_end_step", &|s| s.t_end_step > 0);
    any("theta", &|s| s.theta != 0.0);
    any("t_dmin_step", &|s| s.t_dmin_step > 0);
    any("total_substeps", &|s| s.total_substeps > 0);
    any("mean_y", &|s| s.mean_y != 0.0);
    any("word", &|s| fgw_length_raw(s.word) > 0);
}

#[test]
fn the_computed_values_are_stored() {
    check_computed(stored());
}

negative_control!(
    the_computed_values_are_stored,
    "the march's computed values zeroed, as a record built from the state and label alone would hold them",
    expected = "all zero",
    check_computed(&{
        let mut s = stored().clone();
        for r in &mut s.records {
            r.sim.theta = 0.0;
            r.sim.times = 0;
            r.sim.total_substeps = 0;
            r.sim.mean_y = 0.0;
            r.word = [0; 4];
        }
        s
    })
);

// ── Settled at dispatch ─────────────────────────────────────────────────────────────────────────────────────────────

/// A start whose bodies 0 and 1 are `gap` apart, body 2 far: inside `r_coll` for a small `gap`.
fn close_start(gap: f32) -> Ic<f32> {
    Ic {
        m: [1.0, 1.0, 1.0],
        r: [[-gap / 2.0, 0.0], [gap / 2.0, 0.0], [0.0, 1.0]],
        p: [[0.0, 0.1], [0.0, -0.1], [0.0, 0.0]],
    }
}

/// The record of `ic`, tagged `degenerate`, unpacked: what a sample settled at dispatch stores.
fn settled(ic: &Ic<f32>, degenerate: Option<Degenerate>) -> (engine::field::Outcome, SimState) {
    let key = uniforms(HORIZON).expect("the horizon");
    let grid = Grid::of(&key);
    let s = sample_under::<HeggieRk4>(
        EscapeRule::default(),
        &grid,
        ic,
        degenerate,
        key.radius,
        key.stop_on_escape,
        true,
    );
    let record = Record {
        sim: s.sim,
        word: s.word,
        ic: Default::default(),
    };
    (s.outcome, record.read(&grid.read()))
}

/// A start `gap` apart reads `collision` of pair 2 at `t_end_step` 0, with no march; a degenerate decode reads
/// `decode_failed` with the degenerate's detail.
fn check_settled(gap: f32) {
    let (outcome, s) = settled(&close_start(gap), None);
    assert_eq!(
        (
            outcome.state,
            outcome.detail,
            s.state,
            s.detail,
            s.t_end_step
        ),
        (STATE_COLLISION, 2, STATE_COLLISION, 2, 0),
        "a start inside r_coll does not store its collision at t_end_step 0"
    );
    let (outcome, s) = settled(&close_start(0.5), Some(Degenerate::M01Tiny));
    assert_eq!(
        (outcome.state, s.state, s.detail),
        (
            STATE_DECODE_FAILED,
            STATE_DECODE_FAILED,
            Degenerate::M01Tiny.detail()
        ),
        "a degenerate decode does not store decode_failed"
    );
}

#[test]
fn a_sample_settled_at_dispatch_stores_its_label() {
    check_settled(1e-4);
}

negative_control!(
    a_sample_settled_at_dispatch_stores_its_label,
    "the bodies started outside r_coll: the start is marched",
    expected = "does not store its collision at t_end_step 0",
    check_settled(0.5)
);

// ── The shape readout beside the wrapper's ──────────────────────────────────────────────────────────────────────────

/// The samples of an 8 × 8 zero view the field's records and the kernel's wrapper (`first_slice::march::<HeggieRk4>`,
/// the default occupant at the field's values) both mark with the same outcome, and each one's `theta` from both.
fn thetas() -> &'static Vec<(f32, f32)> {
    static THETAS: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    THETAS.get_or_init(|| {
        let s = Cpu
            .stored_on(&pool(3), &zero_view(), [8, 8])
            .expect("the 8 x 8 records");
        let quad = Quad {
            chart: engine::field::latent(&zero_view()),
            window: Window::SQUARE,
            size: [8, 8],
        };
        let key = quad.sim_key();
        let march_key = uniforms(HORIZON).expect("the horizon");
        (0..quad.len())
            .filter_map(|i| {
                let out = engine::decode_dispatch::decode_only_with::<
                    Latent<f32>,
                    kernel::generated::links::Defaults,
                >(&quad.chart, quad.uv(i), &key, None)
                .expect("the decode");
                let w = engine::first_slice::march::<engine::first_slice::HeggieRk4>(
                    &narrow(&out.ic),
                    &march_key,
                );
                let o = s.field.outcomes[i];
                let same = (
                    kernel::payload::sd_state(w.packed_a),
                    kernel::payload::sd_detail(w.packed_a),
                ) == (o.state, o.detail);
                same.then_some((s.records[i].sim.theta, w.theta))
            })
            .collect()
    })
}

/// Each record's `theta` is the wrapper's, bit for bit.
fn check_theta(pairs: &[(f32, f32)]) {
    assert!(
        !pairs.is_empty(),
        "no sample's outcome agrees with the wrapper's"
    );
    for (i, (field, wrapper)) in pairs.iter().enumerate() {
        assert_eq!(
            field.to_bits(),
            wrapper.to_bits(),
            "sample {i}'s theta {field} is not the wrapper's {wrapper}"
        );
    }
}

#[test]
fn every_records_theta_is_the_wrappers() {
    println!("theta compared on {} of 64 samples", thetas().len());
    check_theta(thetas());
}

negative_control!(
    every_records_theta_is_the_wrappers,
    "one record's theta moved by one unit in the last place",
    expected = "is not the wrapper's",
    check_theta(&{
        let mut t = thetas().clone();
        t[0].0 = f32::from_bits(t[0].0.to_bits() + 1);
        t
    })
);

// ── A failed decode, through the field ──────────────────────────────────────────────────────────────────────────────

/// The zero view with `z₀`'s mass coordinate `z[6]` NaN: every sample's decode fails (`decode_failed`, non-finite
/// decode output), 2 × 2 samples.
fn failed_view() -> Stored {
    let mut sim = zero_view();
    sim.plane.z0[6] = f64::NAN;
    Cpu.stored_on(&pool(1), &sim, [2, 2])
        .expect("the failed view's records")
}

/// Every sample of `stored` a failed decode: its record reads `decode_failed` with its outcome's detail, every count
/// 0, no FTLE, the word unbound to its empty value, and its `ICDescriptor` the decode stage's own for that IC, narrowed
/// once, the masses NaN as the decode left them.
fn check_failed(stored: &Stored) {
    let mut sim = zero_view();
    sim.plane.z0[6] = f64::NAN;
    let quad = Quad {
        chart: engine::field::latent(&sim),
        window: Window::SQUARE,
        size: [2, 2],
    };
    let key = quad.sim_key();
    for (i, (record, outcome)) in stored
        .records
        .iter()
        .zip(&stored.field.outcomes)
        .enumerate()
    {
        let out = engine::decode_dispatch::decode_only_with::<
            Latent<f32>,
            kernel::generated::links::Defaults,
        >(&quad.chart, quad.uv(i), &key, None)
        .expect("the decode");
        let s = record.read(&stored.read);
        assert_eq!(
            (
                outcome.state,
                s.state,
                s.detail,
                s.t_end_step,
                s.total_substeps
            ),
            (
                STATE_DECODE_FAILED,
                STATE_DECODE_FAILED,
                outcome.detail,
                0,
                0
            ),
            "sample {i} does not store its failed decode"
        );
        assert!(!s.ftle_valid && s.ftle.is_nan(), "sample {i} reads an FTLE");
        let expected = engine::field::record::narrow_descriptor(&out.descriptor);
        let b = |d: &kernel::payload::ICDescriptor| {
            [d.m0, d.m1, d.m2, d.K_0, d.V_0, d.r_min_pair_0, d.rho_angle].map(f32::to_bits)
        };
        assert_eq!(
            b(&record.ic),
            b(&expected),
            "sample {i}'s descriptor is not the decode's"
        );
    }
}

#[test]
fn a_failed_decode_stores_the_decodes_descriptor() {
    check_failed(&failed_view());
}

negative_control!(
    a_failed_decode_stores_the_decodes_descriptor,
    "the descriptor left at its zero, a plausible IC",
    expected = "is not the decode's",
    check_failed(&{
        let mut s = failed_view();
        s.records[0].ic = Default::default();
        s
    })
);

// ── The stored words, held ──────────────────────────────────────────────────────────────────────────────────────────

/// Where the zero view's stored words are held: one line per sample, its `SimStateFTLE`, word and `ICDescriptor` as hex
/// u32s, with its outcome.
fn words_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/field_record_words.txt")
}

/// `stored`'s records as the held file's lines.
fn words_text(stored: &Stored) -> String {
    let bytes = stored.bytes();
    let n = stored.records.len();
    let hex = |b: &[u8]| {
        b.chunks(4)
            .map(|w| format!("{:08x}", u32::from_le_bytes([w[0], w[1], w[2], w[3]])))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (sim, word, ic) = (
        bytes.simstate.len() / n,
        bytes.word.len() / n,
        bytes.ic.len() / n,
    );
    let mut out = String::new();
    for (i, o) in stored.field.outcomes.iter().enumerate() {
        out.push_str(&format!(
            "{i} state {} detail {} | {} | {} | {}\n",
            o.state,
            o.detail,
            hex(&bytes.simstate[i * sim..(i + 1) * sim]),
            hex(&bytes.word[i * word..(i + 1) * word]),
            hex(&bytes.ic[i * ic..(i + 1) * ic]),
        ));
    }
    out
}

/// `stored`'s words equal the held file's, line for line; the first line that differs is named.
fn check_held_words(stored: &Stored) {
    let got = words_text(stored);
    if std::env::var_os("PRINCIPIA_BLESS_FIELD_WORDS").is_some() {
        std::fs::write(words_path(), &got).expect("the held words written");
        return;
    }
    let want = std::fs::read_to_string(words_path()).expect("the held words");
    for (g, w) in got.lines().zip(want.lines()) {
        assert_eq!(g, w, "a stored word differs from the held one");
    }
    assert_eq!(
        got.lines().count(),
        want.lines().count(),
        "a stored word differs from the held one: the sample counts differ"
    );
}

/// The zero view's records (16 × 16 at `T = 50`, the default occupant, Heggie × RK4) are the held words, every bit: a
/// change to how the field marches its default occupant moves at least one. To hold new words on purpose:
/// `PRINCIPIA_BLESS_FIELD_WORDS=1 cargo test -p engine --test goldens field_record::held`.
#[test]
fn the_zero_views_records_are_the_held_words() {
    check_held_words(stored());
}

negative_control!(
    the_zero_views_records_are_the_held_words,
    "one bit of one record's total_substeps flipped",
    expected = "a stored word differs from the held one",
    check_held_words(&{
        let mut s = stored().clone();
        s.records[SIZE[0] * SIZE[1] / 2].sim.total_substeps ^= 1;
        s
    })
);

// ── The field on the one loop ─────────────────────────────────────────────────────────────────────────

use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
use engine::field::occupant::FieldValues;
use engine::field::occupant::{FieldAz, FieldLogH};
use engine::field::record::{self, NoTap, Sampled};
use engine::field::Marcher;
use engine::first_slice::MarchKey;
use kernel::detect::collision::CollisionRadius;
use kernel::driver::carried::Carried;
use kernel::driver::failure::failed_shadow;
use kernel::driver::march::{LoopUniforms, Pair};
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::payload::{fgw_pack, STATE_ESCAPE};
use kernel::regularisation::az::{AarsethZare, AzReal};
use kernel::regularisation::heggie::{Heggie, HgConfig, HgParams};
use kernel::regularisation::logh::LogH;
use kernel::regularisation::{Composed, NoRegularisation};
use kernel::stage::survey::{
    fresh as survey_fresh, march_chunk, OneWord, SlotMark, SurveyUniforms,
};

/// Heggie's field values with a step budget spent within a few boundaries: most samples end `running`, the budget
/// latched.
struct Spent;

impl HgConfig for Spent {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
        HgParams {
            eta,
            delta_sync,
            step_budget_rate: R::at_width(1.0, 1.0),
            n_min: SPENT_N_MIN,
            ..<FieldValues as HgConfig>::params::<R>(delta_sync, eta)
        }
    }
}

/// [`Spent`]'s step budget floor.
const SPENT_N_MIN: u32 = 300;

/// `s`'s outcome and its record's words.
fn sampled_bits(s: &Sampled) -> (engine::field::Outcome, Vec<u32>) {
    let r = Record {
        sim: s.sim,
        word: s.word,
        ic: Default::default(),
    };
    (s.outcome, bits(&r))
}

/// The kernel's own march of `ic` by `P` to landing `k_stop` on `values`, the word marched: the GPU lane's CPU
/// reference ([`march_chunk`]) in one unbounded chunk, as the field stores it ([`failed_shadow`]), its words.
fn reference<P: Pair>(
    ic: &Ic<f32>,
    values: &LoopUniforms<f32>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    k_stop: u32,
) -> Vec<u32> {
    let u = SurveyUniforms::new(values, radius, stop_on_escape, 1, 64)
        .chunked(u32::MAX, u32::MAX)
        .marching_words(true);
    let mut mark = SlotMark::default();
    let mut word = OneWord {
        word: fgw_pack([0; 4], 0),
    };
    let out = march_chunk::<P>(
        ic,
        k_stop,
        &u,
        &values.thresholds,
        &survey_fresh(),
        &mut mark,
        &mut word,
    );
    bits(&Record {
        sim: failed_shadow(out),
        word: word.word,
        ic: Default::default(),
    })
}

/// The loop's starts: the figure-eight, the figure-eight nudged by `10⁻²`, Burrau's 3–4–5 at rest, and a body thrown
/// out of a pair, which escapes.
fn loop_starts() -> [(&'static str, Ic<f32>); 4] {
    let (x, y) = (0.970_004_36_f64 as f32, -0.243_087_53_f64 as f32);
    let (vx, vy) = (0.466_203_685_f64 as f32, 0.432_365_73_f64 as f32);
    let eight = Ic {
        m: [1.0; 3],
        r: [[x, y], [-x, -y], [0.0, 0.0]],
        p: [[vx, vy], [vx, vy], [-2.0 * vx, -2.0 * vy]],
    };
    let mut nudged = eight;
    nudged.r[0][0] += 1e-2;
    let b = kernel::burrau::Triple { a: 3, b: 4, c: 5 }.burrau::<f64>();
    let c =
        [0, 1].map(|k| (0..3).map(|i| b.m[i] * b.r[i][k]).sum::<f64>() / b.m.iter().sum::<f64>());
    let burrau = Ic {
        m: b.m.map(|m| m as f32),
        r: b.r.map(|r| [(r[0] - c[0]) as f32, (r[1] - c[1]) as f32]),
        p: [[0.0; 2]; 3],
    };
    let thrown = Ic {
        m: [1.0; 3],
        r: [[-0.5, 0.0], [0.5, 0.0], [0.0, 3.0]],
        p: [[0.0, 0.7], [0.0, -0.7], [0.0, 3.0]],
    };
    [
        ("figure-eight", eight),
        ("figure-eight nudged", nudged),
        ("Burrau", burrau),
        ("thrown", thrown),
    ]
}

/// The horizon the loop's starts are marched to.
const LOOP_HORIZON: f64 = 12.0;

/// The rows a column-mode slot is asked for: every seventh landing to the top.
fn loop_rows(top: u32) -> Vec<u32> {
    (1..=top).filter(|k| k % 7 == 0 || *k == top).collect()
}

/// Each of [`loop_starts`] marched by `P` in the CPU field's slot, under both stop options, equals the kernel loop's
/// march of it on `reference_values`, every word: whole, in chunks of a few steps of work, and at each row of a
/// column. Returns how many marches ended in an escape and how many spent their step budget.
fn check_pair_on_loop<P: Pair + 'static>(
    name: &str,
    reference_values: fn(&MarchKey) -> LoopUniforms<f32>,
) -> (usize, usize) {
    let key = uniforms(LOOP_HORIZON).expect("the horizon");
    let grid = Grid::of(&key);
    let top = grid.steps();
    let values = reference_values(&key);
    let (mut escapes, mut spent) = (0, 0);
    for (start_name, ic) in loop_starts() {
        for stop in [false, true] {
            let at = format!("{name}, {start_name}, stop {stop}");
            let want = reference::<P>(&ic, &values, key.radius, stop, values.landings);
            let begin = || {
                record::start::<P>(
                    EscapeRule::default(),
                    &grid,
                    &ic,
                    None,
                    key.radius,
                    stop,
                    true,
                )
            };
            let whole = sample_under::<P>(
                EscapeRule::default(),
                &grid,
                &ic,
                None,
                key.radius,
                stop,
                true,
            );
            assert!(
                whole.end.is_some(),
                "{at}: the start was settled with no march"
            );
            assert_eq!(
                sampled_bits(&whole).1,
                want,
                "{at}: the field's march is not the loop's"
            );
            let mut slot = begin();
            let mut chunks = 0;
            while !slot.go(37, &mut NoTap) {
                chunks += 1;
            }
            assert!(chunks > 1, "{at}: the march took one chunk");
            assert_eq!(
                sampled_bits(&slot.finish()).1,
                want,
                "{at}: the field's march in chunks is not the loop's"
            );
            let mut column = begin();
            let rows = loop_rows(top);
            column.want(&rows).expect("the rows");
            while !column.go(u32::MAX, &mut NoTap) {}
            let taken = column.take();
            assert!(!taken.is_empty(), "{at}: no row taken");
            for (row, s) in taken {
                assert_eq!(
                    sampled_bits(&s).1,
                    reference::<P>(
                        &ic,
                        &LoopUniforms {
                            landings: row,
                            ..values
                        },
                        key.radius,
                        stop,
                        row
                    ),
                    "{at}, row {row}: the field's row is not the loop's march to it"
                );
            }
            escapes += usize::from(whole.outcome.state == STATE_ESCAPE);
            spent += usize::from(kernel::regularisation::budget::exhausted(
                whole.sim.budget_bits,
            ));
        }
    }
    (escapes, spent)
}

/// Every pair of the Run window's selectors, and Heggie × RK4 with a step budget spent early ([`Spent`]), marched in
/// the CPU field's slot equals the kernel loop's march on `reference_values`, every word. An escape and a spent budget
/// are among the marches, or the check fails.
fn check_field_on_loop(reference_values: fn(&MarchKey) -> LoopUniforms<f32>) {
    let mut escapes = 0;
    macro_rules! pairs {
        ($($p:ty),* $(,)?) => {$(
            escapes += check_pair_on_loop::<$p>(stringify!($p), reference_values).0;
        )*};
    }
    pairs!(
        Composed<Kdk, NoRegularisation>,
        Composed<Yoshida4, NoRegularisation>,
        Composed<Yoshida6, NoRegularisation>,
        Composed<Rk4, NoRegularisation>,
        Composed<Kdk, AarsethZare<FieldAz>>,
        Composed<Yoshida4, AarsethZare<FieldAz>>,
        Composed<Yoshida6, AarsethZare<FieldAz>>,
        Composed<Rk4, AarsethZare<FieldAz>>,
        Composed<Kdk, Heggie<FieldValues>>,
        Composed<Yoshida4, Heggie<FieldValues>>,
        Composed<Yoshida6, Heggie<FieldValues>>,
        HeggieRk4,
        Composed<Kdk, LogH<FieldLogH>>,
        Composed<Yoshida4, LogH<FieldLogH>>,
        Composed<Yoshida6, LogH<FieldLogH>>,
        Composed<Rk4, LogH<FieldLogH>>,
    );
    assert!(escapes > 0, "no march ended in an escape");
    let (_, spent) =
        check_pair_on_loop::<Composed<Rk4, Heggie<Spent>>>("Heggie<Spent> x RK4", reference_values);
    assert!(spent > 0, "no march spent its budget");
}

#[test]
fn the_fields_march_is_the_kernel_loops() {
    check_field_on_loop(|key| Grid::of(key).values);
}

negative_control!(
    the_fields_march_is_the_kernel_loops,
    "the reference marched on the old macro-step grid to the same horizon, a landing every macro-step",
    expected = "is not the loop's",
    check_field_on_loop(|key| LoopUniforms::macro_steps(&key.loop_values))
);

/// The regularisation whose numbers `carried` holds, as each occupant writes its own (`kernel::driver::carried`):
/// Heggie its `(Q, P, h)` and clock, fourteen floats; logH its `B`, `W` and clock, the first three; Aarseth–Zare its
/// first registration's `E` alone, at 12; `none` nothing, unregistered.
fn ran(carried: &Carried<f32>) -> Regularisation {
    let set = |r: core::ops::Range<usize>| carried.x[r].iter().any(|v| *v != 0.0);
    match (carried.registered, set(0..3), set(3..12), set(12..13)) {
        (0, false, false, false) => Regularisation::None,
        (1, false, false, true) => Regularisation::AarsethZare,
        (1, true, false, false) => Regularisation::LogH,
        (1, true, true, true) => Regularisation::Heggie,
        _ => panic!("no occupant writes {carried:?}"),
    }
}

/// The zero view at `T = 3`, 4 × 4, under `integrator`.
fn small_view(integrator: Integrator) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(3.0),
        integrator,
        ..zero_view()
    }
}

/// Every sample of the small view the field marches under `integrator`: each marched one's carried buffer, read as
/// [`ran`], names `want`; where `picture`, the field's outcomes are more than one class.
fn check_ran(integrator: Integrator, want: Regularisation, picture: bool) {
    let m = Marcher::new(&small_view(integrator), [4, 4], true).expect("the march");
    let mut classes = std::collections::BTreeSet::new();
    let mut marched = 0;
    for i in 0..m.len() {
        let (outcome, _, carried) = m.carrying(i, 0).expect("the sample");
        classes.insert(outcome.state);
        if let Some(c) = carried {
            marched += 1;
            assert_eq!(
                ran(&c),
                want,
                "sample {i} under {integrator:?}: another occupant ran"
            );
        }
    }
    assert!(marched > 0, "no sample under {integrator:?} was marched");
    println!("{integrator:?}: classes {classes:?}");
    assert!(
        !picture || classes.len() > 1,
        "{integrator:?}'s field is one class, {classes:?}"
    );
}

/// Every pair of the Run window's selectors marches through the one generic march as itself, a measured-bad pair
/// included; Heggie × RK4, logH × RK4, Aarseth–Zare × RK4 and none × RK4 each make a picture.
#[test]
fn the_selected_regularisation_is_the_one_that_ran() {
    for regularisation in Regularisation::ALL {
        for stepper in Stepper::ALL {
            check_ran(
                Integrator {
                    regularisation,
                    stepper,
                },
                regularisation,
                stepper == Stepper::Rk4,
            );
        }
    }
}

negative_control!(
    the_selected_regularisation_is_the_one_that_ran,
    "logH selected and Heggie's march checked against it, as if the selection were ignored",
    expected = "another occupant ran",
    check_ran(Integrator::default(), Regularisation::LogH, true)
);

const fn pair(regularisation: Regularisation, stepper: Stepper) -> Integrator {
    Integrator {
        regularisation,
        stepper,
    }
}

/// Every pair's field is read in the loop's ticks: its read side's `dt_macro` is the sim key's tick and its
/// `horizon_steps` the horizon's tick, as `read` gives them for a pair.
fn check_ticks(read: impl Fn(Integrator) -> kernel::payload::ReadParams) {
    let key = uniforms(3.0).expect("the horizon");
    for regularisation in Regularisation::ALL {
        for stepper in Stepper::ALL {
            let i = pair(regularisation, stepper);
            let got = read(i);
            assert_eq!(
                (got.dt_macro, got.horizon_steps),
                (key.loop_values.dt_macro, key.loop_values.horizon_steps),
                "{i:?}'s field is not read in the loop's ticks"
            );
        }
    }
}

#[test]
fn every_field_is_read_in_the_loops_ticks() {
    check_ticks(|i| {
        Marcher::new(&small_view(i), [1, 1], false)
            .expect("the march")
            .read()
    });
}

negative_control!(
    every_field_is_read_in_the_loops_ticks,
    "the read side counting landings of Δ_sync, not ticks",
    expected = "is not read in the loop's ticks",
    check_ticks(|i| {
        let key = engine::first_slice::uniforms_for(&small_view(i)).expect("the horizon");
        let g = Grid::of(&key);
        kernel::payload::ReadParams {
            dt_macro: g.quantum(),
            horizon_steps: g.steps(),
            ..g.read()
        }
    })
);

/// The synthetic upload rendered per tile and per lane, and the render's buffers.
/// Each test registers its negative control.
mod tile_and_lane_rendering {
    use std::collections::{HashMap, HashSet};

    use engine::synthetic::Synthetic;
    use kernel::payload::{
        fgw_pack, pa_d_min, pb_dE_max, pb_dLz_max, sd_detail, sd_dmin_pair, sd_last_symbol,
        sd_saturated, sd_state, tm_t_dmin_step, tm_t_end_step,
    };
    use render::bind::{self, Context, ViewOutput};
    use render::headless::{self, Draw, Image, Target};
    use render::raster::Grid;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    // ── Harness ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn context(grid: Grid) -> Context {
        Context {
            dt_macro: 0.015625,
            delta_0: 1e-6,
            n_renorm: 8,
            horizon_steps: 4096,
            z: [1.5, -2.25, 0.125, 3.0, -0.0625, 7.5, 0.75, -9.0],
            grid,
            chart_id: 11,
            time: 1234.5,
            ensemble_spread: 0.375,
            out_of_chart: false,
            valid_sample_count: 3,
            delta_sync: 0.125,
        }
    }

    /// `view` (`fn view(rc: RenderContext, l: Lanes) -> vec4<u32>`) over `set`'s buffers into an `Rgba32Uint` target the
    /// size of `ctx`'s grid.
    fn draw(h: &GpuHarness, set: &Synthetic, ctx: &Context, view: &str) -> Image {
        let module = bind::module(view, ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"));
        let bytes = set.bytes();
        let bound = bind::upload(h.device(), &bytes.payload(), ctx);
        let (width, height) = ctx.grid.target();
        headless::render(
            h.device(),
            h.queue(),
            &Draw {
                module: &module,
                entry: bind::ENTRY,
                layouts: &bound.layout_refs(),
                groups: &bound.group_refs(),
            },
            Target {
                width,
                height,
                format: wgpu::TextureFormat::Rgba32Uint,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn view(body: &str) -> String {
        format!("fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{ return {body}; }}")
    }

    /// `image` with every row moved one pixel right (wrapping): a tile edge off by one.
    #[cfg(feature = "controls")]
    fn shifted(image: &Image) -> Image {
        let size = image.texel_size();
        let row = image.width as usize * size;
        let mut bytes = Vec::with_capacity(image.bytes.len());
        for r in image.bytes.chunks(row) {
            bytes.extend_from_slice(&r[row - size..]);
            bytes.extend_from_slice(&r[..row - size]);
        }
        Image {
            bytes,
            ..image.clone()
        }
    }

    /// `image` with its rows reversed: a Y-down picture.
    #[cfg(feature = "controls")]
    fn flipped(image: &Image) -> Image {
        let row = image.width as usize * image.texel_size();
        let bytes = image.bytes.chunks(row).rev().flatten().copied().collect();
        Image {
            bytes,
            ..image.clone()
        }
    }

    // ── one sample per tile, no interpolation ───────────────────────────────────────────────────────

    /// The grids the rasterisation is checked on: non-square quad counts, N from 1 to 3, E from 0 to 2, tiles of 1, 4
    /// and 5 px.
    fn raster_grids() -> Vec<Grid> {
        [
            ([2, 3], 3, 2, 5),
            ([1, 1], 1, 0, 4),
            ([4, 1], 2, 0, 1),
            ([3, 2], 2, 1, 4),
        ]
        .into_iter()
        .map(|(q, n, e, t)| Grid::new(q, n, e, t).expect("a grid"))
        .collect()
    }

    /// Every sample, copies included, with its own `E_0`, `i + 1`.
    fn unique_e0(grid: Grid) -> Synthetic {
        let mut set = Synthetic::flat(grid, 0);
        for i in 0..grid.sample_count() {
            set.sample(i).E_0(i as f32 + 1.0);
        }
        set
    }

    /// By geometry alone (canonical spec §8): the target is the quads' N·tile_px squares; every pixel's first word is
    /// bit-equal to an `E_0` the CPU wrote (no blend of two samples); every `tile_px` square is one value; and every tile
    /// shows a different sample, so the quads × N² tiles show quads × N² samples.
    fn check_tiles(grid: Grid, written: &HashSet<u32>, image: &Image) {
        let t = grid.tile_px;
        let (w, h) = (image.width, image.height);
        assert_eq!(
            (w, h),
            (grid.quads[0] * grid.n * t, grid.quads[1] * grid.n * t),
            "the target is not the quads' tiles"
        );
        let mut seen: HashMap<u32, (u32, u32)> = HashMap::new();
        for by in 0..h / t {
            for bx in 0..w / t {
                let v = image.words(bx * t, by * t)[0];
                for y in by * t..(by + 1) * t {
                    for x in bx * t..(bx + 1) * t {
                        let p = image.words(x, y)[0];
                        assert!(
                        written.contains(&p),
                        "pixel ({x}, {y}) shows {p:#x}, no sample's value: an interpolated pixel"
                    );
                        assert_eq!(
                            p, v,
                            "tile square ({bx}, {by}) is not one sample: pixel ({x}, {y}) differs"
                        );
                    }
                }
                if let Some(other) = seen.insert(v, (bx, by)) {
                    panic!("tiles {other:?} and ({bx}, {by}) show the same sample");
                }
            }
        }
        assert_eq!(
            seen.len() as u32,
            grid.quad_count() * grid.n * grid.n,
            "the tiles do not show one sample each"
        );
    }

    const E0_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<u32>(rc.sample.E_0), 0u, 0u, 0u);
}";

    fn written_e0(set: &Synthetic) -> HashSet<u32> {
        (0..set.grid().sample_count())
            .map(|i| set.simstate(i).E_0.to_bits())
            .collect()
    }

    #[test]
    fn tile_rasterisation_every_tile_square_is_one_sample() {
        let h = gpu();
        for g in raster_grids() {
            let set = unique_e0(g);
            let image = draw(&h, &set, &context(g), E0_VIEW);
            check_tiles(g, &written_e0(&set), &image);
        }
    }

    negative_control!(
        tile_rasterisation_every_tile_square_is_one_sample,
        "a picture whose tile edges are off by one pixel puts two samples in one tile square",
        expected = "is not one sample",
        {
            let g = Grid::new([2, 3], 3, 2, 5).expect("a grid");
            let set = unique_e0(g);
            let image = draw(&gpu(), &set, &context(g), E0_VIEW);
            check_tiles(g, &written_e0(&set), &shifted(&image))
        }
    );

    /// The lanes' pointers agree with the values drawn: the pixel's `E_0` is the one stored at `ctx.tile.sample_index`,
    /// its `quad_depth` the one written to quad `ctx.quad.index`; `tile_index` is below N², and the N² tiles of one quad
    /// square (N·tile_px px, aligned) all have its quad index and distinct tile indices.
    fn check_pointers(grid: Grid, set: &Synthetic, depths: &[u32], image: &Image) {
        let side = grid.n * grid.tile_px;
        let mut tiles: HashMap<(u32, u32), HashSet<u32>> = HashMap::new();
        let mut quads: HashMap<(u32, u32), u32> = HashMap::new();
        for y in 0..image.height {
            for x in 0..image.width {
                let [sample, e0, quad, packed] = image.words(x, y)[..] else {
                    unreachable!()
                };
                assert!(
                    sample < grid.sample_count(),
                    "pixel ({x}, {y}): sample_index {sample} is past the buffer"
                );
                assert_eq!(
                    set.simstate(sample).E_0.to_bits(),
                    e0,
                    "pixel ({x}, {y}): the sample drawn is not ctx.tile.sample_index's"
                );
                let (depth, tile) = (packed >> 16, packed & 0xffff);
                assert_eq!(
                    depths[quad as usize], depth,
                    "pixel ({x}, {y}): the RenderQuad drawn is not ctx.quad.index's"
                );
                assert!(
                    tile < grid.n * grid.n,
                    "pixel ({x}, {y}): tile_index {tile} ≥ N²"
                );
                let square = (x / side, y / side);
                let q = *quads.entry(square).or_insert(quad);
                assert_eq!(q, quad, "pixel ({x}, {y}): one quad square holds two quads");
                tiles.entry(square).or_default().insert(tile);
            }
        }
        for (square, t) in &tiles {
            assert_eq!(
                t.len() as u32,
                grid.n * grid.n,
                "quad square {square:?} does not hold N² distinct tiles"
            );
        }
        let distinct: HashSet<u32> = quads.values().copied().collect();
        assert_eq!(
            distinct.len() as u32,
            grid.quad_count(),
            "the quad squares are not distinct quads"
        );
    }

    const POINTER_VIEW: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(l.tile.sample_index, bitcast<u32>(rc.sample.E_0), l.quad.index,
        (rc.quad.quad_depth << 16u) | l.tile.tile_index);
}";

    fn depth_set(grid: Grid) -> (Synthetic, Vec<u32>) {
        let mut set = unique_e0(grid);
        let depths: Vec<u32> = (0..grid.quad_count()).map(|q| 100 + 7 * q).collect();
        for (q, d) in depths.iter().enumerate() {
            set.quad(q as u32)
                .u32("quad_depth", *d)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        (set, depths)
    }

    #[test]
    fn tile_rasterisation_lanes_point_at_what_is_drawn() {
        let h = gpu();
        for g in raster_grids() {
            let (set, depths) = depth_set(g);
            let image = draw(&h, &set, &context(g), POINTER_VIEW);
            check_pointers(g, &set, &depths, &image);
        }
    }

    negative_control!(
        tile_rasterisation_lanes_point_at_what_is_drawn,
        "the depths checked against the quads in reverse order fail",
        expected = "is not ctx.quad.index's",
        {
            let g = Grid::new([3, 2], 2, 1, 4).expect("a grid");
            let (set, mut depths) = depth_set(g);
            let image = draw(&gpu(), &set, &context(g), POINTER_VIEW);
            depths.reverse();
            check_pointers(g, &set, &depths, &image)
        }
    );

    // ── the chart/quad lanes' geometry, exact on a dyadic grid ─────────────────────────────────────

    /// Four by four quads of 2 × 2 tiles of 4 px: a 32 × 32 target, every coordinate below dyadic, so exact in f32.
    fn dyadic() -> Grid {
        Grid::new([4, 4], 2, 1, 4).expect("the dyadic grid")
    }

    /// The depth the geometry set is drawn at: 2^DEPTH = 4 quads per axis, so the dyadic grid's quads are the slice's
    /// depth-2 cells from its bottom-left and tile it exactly (`ctx.chart.slice_uv` is the slice's, and every lane stays in
    /// [0, 1]²).
    const DEPTH: u32 = 2;

    const UV_VIEWS: [&str; 3] = [
        "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.tile.uv), bitcast<vec2<u32>>(l.quad.uv));
}",
        "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.chart.slice_uv), bitcast<vec2<u32>>(rc.uv));
}",
        "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(bitcast<vec2<u32>>(l.quad.tl), bitcast<vec2<u32>>(l.quad.centre));
}",
    ];

    fn f(w: u32) -> f32 {
        f32::from_bits(w)
    }

    /// colour_composition §3: `ctx.tile.uv` is the pixel centre's place in its tile, origin at the tile's
    /// bottom-left, `v` upward; `ctx.quad.uv = (vec2(i, j) + ctx.tile.uv) / N` for the tile in column `i`, row `j` of its
    /// quad counted from the quad's bottom-left; `RenderContext.uv` is the within-quad uv; on a flat grid tiling the
    /// slice, `ctx.chart.slice_uv` is the centre's place on the slice, Y-up; the quad's `tl` and `centre` are its top-left
    /// corner (largest `v`) and centre in slice coords, from its frame (§3: `centre` is deep_zoom §1's `c` and
    /// `half_width` its `h = 2^−(ℓ+1)`): the depth-ℓ cell `(i, j)` has `c = ((i, j) + ½)·2^−ℓ`, so `tl = c + (−h, +h) =
    /// (i, j + 1)·2^−ℓ`, and the harness's frame (`Synthetic::quad_frame`) is that cell's. All exact: every quantity is
    /// dyadic.
    fn check_geometry(grid: Grid, set: &Synthetic, images: &[Image; 3]) {
        assert_eq!(
            grid.quads,
            [1 << DEPTH; 2],
            "the geometry grid does not tile the slice at depth {DEPTH}"
        );
        let t = grid.tile_px as f32;
        let n = grid.n as f32;
        let (w, h) = grid.target();
        for y in 0..h {
            for x in 0..w {
                let up = [x as f32 + 0.5, (h - y) as f32 - 0.5];
                let cell = [(up[0] / t).floor(), (up[1] / t).floor()];
                let tile_uv = [(up[0] - cell[0] * t) / t, (up[1] - cell[1] * t) / t];
                let ij = [cell[0] % n, cell[1] % n];
                let quad_uv = [(ij[0] + tile_uv[0]) / n, (ij[1] + tile_uv[1]) / n];
                let qxy = [(cell[0] / n).floor(), (cell[1] / n).floor()];
                let slice = [up[0] / w as f32, up[1] / h as f32];
                let cells = (1u32 << DEPTH) as f32;
                let hw = 0.5 / cells;
                let centre = [(qxy[0] + 0.5) / cells, (qxy[1] + 0.5) / cells];
                let tl = [centre[0] - hw, centre[1] + hw];
                let frame = set.quad_frame(qxy[1] as u32 * grid.quads[0] + qxy[0] as u32);
                assert_eq!(
                    (frame.c, frame.h),
                    (centre.map(f64::from), [f64::from(hw); 2]),
                    "pixel ({x}, {y}): the harness's frame is not the depth-{DEPTH} cell {qxy:?}'s"
                );
                let got: Vec<[f32; 2]> = images
                    .iter()
                    .flat_map(|im| {
                        let v = im.words(x, y);
                        [[f(v[0]), f(v[1])], [f(v[2]), f(v[3])]]
                    })
                    .collect();
                let want = [tile_uv, quad_uv, slice, quad_uv, tl, centre];
                let names = [
                    "ctx.tile.uv",
                    "ctx.quad.uv",
                    "ctx.chart.slice_uv",
                    "RenderContext.uv",
                    "ctx.quad.tl",
                    "ctx.quad.centre",
                ];
                for k in 0..6 {
                    assert_eq!(
                        got[k], want[k],
                        "pixel ({x}, {y}): {} is {:?}, not {:?}",
                        names[k], got[k], want[k]
                    );
                    assert!(
                        got[k].iter().all(|c| (0.0..=1.0).contains(c)),
                        "pixel ({x}, {y}): {} leaves [0, 1]²",
                        names[k]
                    );
                }
            }
        }
    }

    fn draw_geometry(h: &GpuHarness) -> [Image; 3] {
        let g = dyadic();
        let set = Synthetic::flat(g, DEPTH);
        UV_VIEWS.map(|v| draw(h, &set, &context(g), v))
    }

    #[test]
    fn ctx_lanes_tile_and_quad_uv_are_y_up_and_exact() {
        check_geometry(
            dyadic(),
            &Synthetic::flat(dyadic(), DEPTH),
            &draw_geometry(&gpu()),
        );
    }

    negative_control!(
        ctx_lanes_tile_and_quad_uv_are_y_up_and_exact,
        "the picture with its rows reversed, a Y-down v, fails",
        expected = "ctx.tile.uv is",
        {
            let images = draw_geometry(&gpu());
            check_geometry(
                dyadic(),
                &Synthetic::flat(dyadic(), DEPTH),
                &images.map(|i| flipped(&i)),
            )
        }
    );

    // ── the declarations, read from naga's IR ───────────────────────────────────────

    fn parse(wgsl: &str) -> naga::Module {
        naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)))
    }

    /// The WGSL spelling of `ty`: scalars, vectors, arrays and structs by name.
    fn type_name(m: &naga::Module, ty: naga::Handle<naga::Type>) -> String {
        let t = &m.types[ty];
        let scalar = |s: naga::Scalar| match (s.kind, s.width) {
            (naga::ScalarKind::Float, 4) => "f32".to_owned(),
            (naga::ScalarKind::Uint, 4) => "u32".to_owned(),
            (naga::ScalarKind::Sint, 4) => "i32".to_owned(),
            (naga::ScalarKind::Bool, _) => "bool".to_owned(),
            other => format!("{other:?}"),
        };
        match &t.inner {
            naga::TypeInner::Scalar(s) => scalar(*s),
            naga::TypeInner::Vector { size, scalar: s } => {
                format!("vec{}<{}>", *size as u8, scalar(*s))
            }
            naga::TypeInner::Array { base, size, .. } => match size {
                naga::ArraySize::Constant(k) => format!("array<{}, {k}>", type_name(m, *base)),
                _ => format!("array<{}>", type_name(m, *base)),
            },
            naga::TypeInner::Struct { .. } => t.name.clone().unwrap_or_default(),
            other => format!("{other:?}"),
        }
    }

    /// The members of the struct `name` in `m`, each `(name, type)`.
    fn members(m: &naga::Module, name: &str) -> Vec<(String, String)> {
        let (_, t) = m
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("the module declares no struct `{name}`"));
        match &t.inner {
            naga::TypeInner::Struct { members, .. } => members
                .iter()
                .map(|s| (s.name.clone().unwrap_or_default(), type_name(m, s.ty)))
                .collect(),
            _ => panic!("`{name}` is not a struct"),
        }
    }

    fn harness_module() -> String {
        bind::module(&view("vec4<u32>(0u)"), ViewOutput::Words).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Render contract Part 1: `RenderContext`'s members, as naga's IR declares them, are exactly `{sample: SimState, ic:
    /// ICDescriptor, quad: RenderQuad, uv, screen_uv, time}`; `uv` and `screen_uv` are 2-D coordinates and `time` a scalar.
    fn check_render_context(got: &[(String, String)]) {
        let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["sample", "ic", "quad", "uv", "screen_uv", "time"],
            "RenderContext's members are not render contract Part 1's"
        );
        let ty: HashMap<&str, &str> = got.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        for (member, want) in [
            ("sample", "SimState"),
            ("ic", "ICDescriptor"),
            ("quad", "RenderQuad"),
            ("uv", "vec2<f32>"),
            ("screen_uv", "vec2<f32>"),
            ("time", "f32"),
        ] {
            assert_eq!(
                ty[member], want,
                "RenderContext.{member} is not Part 1's {want}"
            );
        }
    }

    fn render_context_members() -> Vec<(String, String)> {
        members(&parse(&harness_module()), "RenderContext")
    }

    #[test]
    fn render_context_members_declared_with_part_1_types() {
        check_render_context(&render_context_members());
    }

    negative_control!(
    render_context_members_declared_with_part_1_types,
    "a RenderContext whose sample is the stored SimStateFTLE, not the read-side SimState, fails",
    expected = "RenderContext.sample is not Part 1's SimState",
    {
        let mut got = render_context_members();
        got[0].1 = "SimStateFTLE".into();
        check_render_context(&got)
    }
);

    /// colour_composition §3's lanes and the fields each row names, transcribed here (`tile/sample` is `tile`), with the
    /// types the row gives (`pixel` and `target_dims` ivec2, the uvs vec2); `None` where the row gives no type. The
    /// payload row's `t_end` is stored as the exact macro-step `t_end_step` (render contract Part 1), and the validity
    /// row's diffusion predicate is `diffusion`'s validity; each is checked under either name.
    /// One §3 field: its name (alternatives split by `|`) and the type the row gives, if any.
    type Field = (&'static str, Option<&'static str>);

    const SECTION_3: [(&str, &[Field]); 6] = [
        (
            "screen",
            &[
                ("pixel", Some("vec2<i32>")),
                ("uv", Some("vec2<f32>")),
                ("target_dims", Some("vec2<i32>")),
            ],
        ),
        (
            "chart",
            &[
                ("slice_uv", Some("vec2<f32>")),
                ("z", None),
                ("chart_id", None),
            ],
        ),
        (
            "quad",
            &[
                ("index", None),
                ("depth", None),
                ("tl", Some("vec2<f32>")),
                ("centre", Some("vec2<f32>")),
                ("uv", Some("vec2<f32>")),
                ("state", None),
                ("impurity", None),
                ("spread", None),
                ("suspect_frac", None),
                ("priority", None),
                ("cache_age", None),
                ("sample_count", None),
            ],
        ),
        (
            "tile",
            &[
                ("tile_index", None),
                ("sample_index", None),
                ("N", None),
                ("E", None),
                ("uv", Some("vec2<f32>")),
            ],
        ),
        (
            "payload",
            &[
                ("state", None),
                ("ftle", None),
                ("energy_drift", None),
                ("Lz_drift", None),
                ("diffusion", None),
                ("d_min", None),
                ("word", None),
                ("t_end|t_end_step", None),
                ("m0", None),
                ("m1", None),
                ("m2", None),
            ],
        ),
        (
            "validity",
            &[
                ("ftle_valid", Some("bool")),
                ("diffusion_valid|diffusion_slope_valid", Some("bool")),
                ("sd_is_failed", Some("bool")),
                ("out_of_chart", Some("bool")),
                ("saturated", Some("bool")),
            ],
        ),
    ];

    /// The 8-D latent `z` has eight components; every field of `SECTION_3` is declared in its lane, with its type; and
    /// every payload-lane field `f` has a bool `f_valid` in the validity lane (§3: "paired with every field").
    fn check_lanes(wgsl: &str) {
        let m = parse(wgsl);
        let lanes = members(&m, "Lanes");
        let names: Vec<&str> = lanes.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            SECTION_3.map(|(l, _)| l),
            "the ctx lanes are not colour_composition §3's"
        );
        let lane = |l: &str| {
            let (_, ty) = lanes.iter().find(|(n, _)| n == l).expect("the lane");
            members(&m, ty)
        };
        for (l, fields) in SECTION_3 {
            let declared = lane(l);
            for (names, ty) in fields {
                let found = names
                    .split('|')
                    .find_map(|n| declared.iter().find(|(d, _)| d == n))
                    .unwrap_or_else(|| panic!("the {l} lane does not declare §3's `{names}`"));
                if let Some(ty) = ty {
                    assert_eq!(&found.1, ty, "ctx.{l}.{} is not §3's {ty}", found.0);
                }
            }
        }
        let z = lane("chart")
            .into_iter()
            .find(|(n, _)| n == "z")
            .map(|(_, t)| t);
        assert_eq!(
            z.as_deref(),
            Some("array<f32, 8>"),
            "ctx.chart.z is not the full 8-D latent"
        );
        let validity = lane("validity");
        for (field, _) in lane("payload") {
            let want = format!("{field}_valid");
            assert!(
                validity.iter().any(|(n, t)| *n == want && t == "bool"),
                "payload field `{field}` has no bool validity `{want}`"
            );
        }
        let ic: Vec<String> = members(&m, "ICDescriptor")
            .into_iter()
            .map(|(n, _)| n)
            .filter(|n| !n.starts_with('_'))
            .collect();
        let payload: Vec<String> = lane("payload").into_iter().map(|(n, _)| n).collect();
        for field in ic {
            assert!(
                payload.contains(&field),
                "the payload lane does not hold the decoded-IC quantity `{field}`"
            );
        }
    }

    #[test]
    fn ctx_lanes_every_section_3_field_declared_and_paired() {
        check_lanes(&harness_module());
    }

    negative_control!(
        ctx_lanes_every_section_3_field_declared_and_paired,
        "a validity lane without `energy_drift_valid` leaves a payload field unpaired",
        expected = "payload field `energy_drift` has no bool validity",
        check_lanes(
            &harness_module()
                .replace("    energy_drift_valid: bool,\n", "")
                .replace(
                    "    l.validity.energy_drift_valid = ",
                    "    let unpaired_energy_drift = "
                )
        )
    );

    // ── the values reach the fragment, both surfaces ────────────────────

    /// One grid for the value tests: four by two quads of 2 × 2 tiles of 2 px, one copy each: a 16 × 8 target, so the
    /// screen coordinates are dyadic and exact in f32.
    fn value_grid() -> Grid {
        Grid::new([4, 2], 2, 1, 2).expect("the value grid")
    }

    /// Sample `i`'s `ICDescriptor` member `k` (render contract Part 1's order).
    fn ic_value(i: u32, k: u32) -> f32 {
        (i * 16 + k) as f32 + 0.5
    }

    /// Quad `q`'s member `k` of dd_generation_root §3.7a's table, transcribed here, as its bits.
    const SECTION_3_7A: [(&str, &str); 10] = [
        ("quad_depth", "u32"),
        ("quad_state", "u32"),
        ("coherence_score", "f32"),
        ("outcome_impurity", "f32"),
        ("ensemble_spread", "f32"),
        ("suspect_fraction", "f32"),
        ("priority_score", "f32"),
        ("ancestor_gap", "u32"),
        ("cache_age", "u32"),
        ("dominant_outcome", "u32"),
    ];

    fn quad_value(q: u32, k: usize) -> u32 {
        match SECTION_3_7A[k].1 {
            "f32" => (q as f32 * 0.25 + k as f32 * 8.0 + 0.125).to_bits(),
            _ => q * 1000 + k as u32,
        }
    }

    /// A bitwise-adversarial `packed_a`: every low-16 bit pattern's state, detail, saturated, dmin_pair and last_symbol
    /// varied with the reserved bits 10–15 set, and a finite f16 `d_min` in the high half.
    fn adversarial_packed_a(i: u32) -> u32 {
        let low = (i.wrapping_mul(0x9e37) ^ 0xfc00) & 0xffff;
        let d_min_f16 = 0x3800 + (i % 0x0400);
        (d_min_f16 << 16) | low
    }

    /// A set with every sample's descriptor adversarial, its times, substeps, closure step, drift maxima and word at the
    /// edges of their ranges, every `ICDescriptor` member and every `RenderQuad` member its own value.
    fn adversarial(grid: Grid) -> Synthetic {
        let mut set = Synthetic::flat(grid, 0);
        for i in 0..grid.sample_count() {
            set.sample(i)
                .packed_a(adversarial_packed_a(i))
                .times(65535 - i, i)
                .total_substeps(u32::MAX - i)
                .closure_step(0xffff - i as u16)
                .drift_max(0.5 * (i % 100) as f32, 2f32.powi(-((i % 10) as i32)))
                .word([i * 3 + 1, 0, 0, 0], 2 + i % 5)
                .E_0(-(i as f32) - 0.25);
            let ic = set.ic(i);
            let m = [
                &mut ic.m0,
                &mut ic.m1,
                &mut ic.m2,
                &mut ic.q_mass,
                &mut ic.rho_mag,
                &mut ic.lambda_mag,
                &mut ic.rho_ratio,
                &mut ic.rho_angle,
                &mut ic.K_0,
                &mut ic.V_0,
                &mut ic.virial_ratio,
                &mut ic.r_min_pair_0,
            ];
            for (k, v) in m.into_iter().enumerate() {
                *v = ic_value(i, k as u32);
            }
        }
        for q in 0..grid.quad_count() {
            for (k, (name, ty)) in SECTION_3_7A.iter().enumerate() {
                let mut quad = set.quad(q);
                let bits = quad_value(q, k);
                match *ty {
                    "f32" => quad.f32(name, f32::from_bits(bits)),
                    _ => quad.u32(name, bits),
                }
                .map(|_| ())
                .unwrap_or_else(|e| panic!("{e}"));
            }
        }
        set
    }

    /// The views of the value tests, each four words, and what each word is.
    fn value_views() -> Vec<(String, [&'static str; 4])> {
        let mut v = vec![
        (
            view("vec4<u32>(rc.sample.state, rc.sample.detail, select(0u, 1u, rc.sample.saturated), rc.sample.dmin_pair)"),
            ["state", "detail", "saturated", "dmin_pair"],
        ),
        (
            view("vec4<u32>(rc.sample.last_symbol, bitcast<u32>(rc.sample.d_min), rc.sample.t_end_step, rc.sample.t_dmin_step)"),
            ["last_symbol", "d_min", "t_end_step", "t_dmin_step"],
        ),
        (
            view("vec4<u32>(rc.sample.total_substeps, rc.sample.closure_step, bitcast<u32>(rc.sample.dE_max), bitcast<u32>(rc.sample.dLz_max))"),
            ["total_substeps", "closure_step", "dE_max", "dLz_max"],
        ),
        (
            view("vec4<u32>(rc.sample.word.x, l.payload.word.x, bitcast<u32>(rc.sample.E_0), bitcast<u32>(rc.time))"),
            ["word.x", "payload.word.x", "E_0", "time"],
        ),
        (
            view("vec4<u32>(select(0u, 1u, l.validity.sd_is_failed), select(0u, 1u, l.validity.saturated), select(0u, 1u, l.validity.out_of_chart), l.tile.N | (l.tile.E << 8u))"),
            ["sd_is_failed", "validity.saturated", "out_of_chart", "N|E"],
        ),
        (
            view("vec4<u32>(l.chart.chart_id, bitcast<u32>(l.chart.z[0]), bitcast<u32>(l.chart.z[7]), l.quad.sample_count)"),
            ["chart_id", "z[0]", "z[7]", "sample_count"],
        ),
        (
            view("vec4<u32>(bitcast<vec2<u32>>(rc.screen_uv), bitcast<vec2<u32>>(vec2<f32>(l.screen.target_dims)))"),
            ["screen_uv.x", "screen_uv.y", "target_dims.x", "target_dims.y"],
        ),
        (
            view("vec4<u32>(l.quad.depth, l.quad.state, bitcast<u32>(l.quad.impurity), bitcast<u32>(l.quad.spread))"),
            ["quad.depth", "quad.state", "quad.impurity", "quad.spread"],
        ),
        (
            view("vec4<u32>(bitcast<u32>(l.quad.suspect_frac), bitcast<u32>(l.quad.priority), l.quad.cache_age, bitcast<vec2<u32>>(vec2<f32>(l.screen.pixel)).x)"),
            ["quad.suspect_frac", "quad.priority", "quad.cache_age", "pixel.x"],
        ),
    ];
        for chunk in SECTION_3_7A.chunks(4) {
            let mut words = Vec::new();
            let mut names = ["", "", "", ""];
            for (k, (name, ty)) in chunk.iter().enumerate() {
                words.push(match *ty {
                    "f32" => format!("bitcast<u32>(rc.quad.{name})"),
                    _ => format!("rc.quad.{name}"),
                });
                names[k] = name;
            }
            while words.len() < 4 {
                words.push("0u".into());
            }
            v.push((view(&format!("vec4<u32>({})", words.join(", "))), names));
        }
        let ic = [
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
        ];
        for (c, chunk) in ic.chunks(4).enumerate() {
            let words: Vec<String> = chunk
                .iter()
                .map(|m| format!("bitcast<u32>(rc.ic.{m})"))
                .collect();
            let names = [
                ["ic0", "ic1", "ic2", "ic3"],
                ["ic4", "ic5", "ic6", "ic7"],
                ["ic8", "ic9", "ic10", "ic11"],
            ][c];
            v.push((view(&format!("vec4<u32>({})", words.join(", "))), names));
        }
        v.push((
        view("vec4<u32>(bitcast<u32>(l.payload.m0), bitcast<u32>(l.payload.m1), bitcast<u32>(l.payload.m2), bitcast<u32>(l.payload.r_min_pair_0))"),
        ["ic0", "ic1", "ic2", "ic11"],
    ));
        v
    }

    /// What the word `what` must be at a pixel whose sample is `i` (copy 0 of its tile, by `ctx.tile.sample_index`) and
    /// quad `q`, at `(x, y)` of a `w × h` target: the hand-chosen value, and, for a packed field, the Rust accessor's
    /// reading of the stored word too (both surfaces).
    fn expected(set: &Synthetic, ctx: &Context, i: u32, q: u32, x: u32, what: &str) -> u32 {
        let s = set.simstate(i);
        let a = adversarial_packed_a(i);
        let both = |accessor: u32, chosen: u32| {
            assert_eq!(
                accessor, chosen,
                "sample {i}: the Rust accessor does not return the hand-chosen `{what}`"
            );
            chosen
        };
        let (w, _) = ctx.grid.target();
        match what {
            "state" => both(sd_state(s.packed_a), a & 0x7),
            "detail" => both(sd_detail(s.packed_a), (a >> 3) & 0x3),
            "saturated" | "validity.saturated" => {
                both(u32::from(sd_saturated(s.packed_a)), (a >> 5) & 1)
            }
            "dmin_pair" => both(sd_dmin_pair(s.packed_a), (a >> 6) & 0x3),
            "last_symbol" => both(sd_last_symbol(s.packed_a), (a >> 8) & 0x3),
            "d_min" => pa_d_min(s.packed_a).to_bits(),
            "t_end_step" => both(tm_t_end_step(s.times), 65535 - i),
            "t_dmin_step" => both(tm_t_dmin_step(s.times), i),
            "total_substeps" => both(s.total_substeps, u32::MAX - i),
            "closure_step" => both(u32::from(s.closure_step), 0xffff - i),
            "dE_max" => both(
                pb_dE_max(s.packed_b).to_bits(),
                (0.5 * (i % 100) as f32).to_bits(),
            ),
            "dLz_max" => both(
                pb_dLz_max(s.packed_b).to_bits(),
                2f32.powi(-((i % 10) as i32)).to_bits(),
            ),
            "word.x" | "payload.word.x" => {
                both(set.word(i)[0], fgw_pack([i * 3 + 1, 0, 0, 0], 2 + i % 5)[0])
            }
            "E_0" => (-(i as f32) - 0.25).to_bits(),
            "time" => ctx.time.to_bits(),
            "sd_is_failed" => u32::from(a & 0x7 >= 4),
            "out_of_chart" => u32::from(ctx.out_of_chart),
            "N|E" => ctx.grid.n | (ctx.grid.e << 8),
            "chart_id" => ctx.chart_id,
            "z[0]" => ctx.z[0].to_bits(),
            "z[7]" => ctx.z[7].to_bits(),
            "sample_count" => ctx.valid_sample_count,
            "screen_uv.x" => ((x as f32 + 0.5) / w as f32).to_bits(),
            "screen_uv.y" => u32::MAX, // either orientation; checked in `check_values`
            "target_dims.x" => (w as f32).to_bits(),
            "target_dims.y" => (ctx.grid.target().1 as f32).to_bits(),
            "pixel.x" => (x as f32).to_bits(),
            "quad.depth" => quad_value(q, 0),
            "quad.state" => quad_value(q, 1),
            "quad.impurity" => quad_value(q, 3),
            "quad.spread" => quad_value(q, 4),
            "quad.suspect_frac" => quad_value(q, 5),
            "quad.priority" => quad_value(q, 6),
            "quad.cache_age" => quad_value(q, 8),
            "" => 0,
            ic if ic.starts_with("ic") => {
                let k: u32 = ic[2..].parse().expect("an ic index");
                ic_value(i, k).to_bits()
            }
            quad => {
                let k = SECTION_3_7A
                    .iter()
                    .position(|(n, _)| *n == quad)
                    .unwrap_or_else(|| panic!("no expectation for `{quad}`"));
                quad_value(q, k)
            }
        }
    }

    /// Each pixel of each view shows its sample's and quad's hand-chosen values, read through `RenderContext` and the
    /// lanes, with the sample and quad the lanes name (`ctx.tile.sample_index`, `ctx.quad.index`, `pointers`).
    /// `screen_uv.y` is `(y + 0.5) / h` from the top or the bottom, one orientation over the whole image (the corpus
    /// names none for the screen).
    fn check_values(
        set: &Synthetic,
        ctx: &Context,
        pointers: &Image,
        images: &[(Image, [&str; 4])],
    ) {
        let (w, h) = ctx.grid.target();
        let mut orientation = None;
        for y in 0..h {
            for x in 0..w {
                let p = pointers.words(x, y);
                let (i, q) = (p[0], p[1]);
                for (image, names) in images {
                    let got = image.words(x, y);
                    for (k, what) in names.iter().enumerate() {
                        if *what == "screen_uv.y" {
                            let down = ((y as f32 + 0.5) / h as f32).to_bits();
                            let up = ((h - y) as f32 - 0.5) / h as f32;
                            let o = if got[k] == down {
                                false
                            } else if got[k] == up.to_bits() {
                                true
                            } else {
                                panic!(
                                    "pixel ({x}, {y}): screen_uv.y {} is neither orientation",
                                    f(got[k])
                                )
                            };
                            assert_eq!(
                                *orientation.get_or_insert(o),
                                o,
                                "pixel ({x}, {y}): screen_uv changes orientation"
                            );
                            continue;
                        }
                        let want = expected(set, ctx, i, q, x, what);
                        assert_eq!(
                        got[k], want,
                        "pixel ({x}, {y}), sample {i}, quad {q}: `{what}` rendered {:#x}, the CPU wrote {want:#x}",
                        got[k]
                    );
                    }
                }
            }
        }
    }

    const POINTERS: &str = "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {
    return vec4<u32>(l.tile.sample_index, l.quad.index, 0u, 0u);
}";

    fn draw_values(
        h: &GpuHarness,
        set: &Synthetic,
        ctx: &Context,
    ) -> (Image, Vec<(Image, [&'static str; 4])>) {
        let pointers = draw(h, set, ctx, POINTERS);
        let images = value_views()
            .into_iter()
            .map(|(v, names)| (draw(h, set, ctx, &v), names))
            .collect();
        (pointers, images)
    }

    #[test]
    fn synthetic_upload_renders_adversarial_set_on_both_surfaces() {
        let h = gpu();
        let g = value_grid();
        let set = adversarial(g);
        for (time, out_of_chart) in [(1234.5, false), (0.0, true)] {
            let ctx = Context {
                time,
                out_of_chart,
                ..context(g)
            };
            let (pointers, images) = draw_values(&h, &set, &ctx);
            check_values(&set, &ctx, &pointers, &images);
        }
    }

    negative_control!(
    synthetic_upload_renders_adversarial_set_on_both_surfaces,
    "the picture drawn at time 1234.5 checked as if the playhead were 0 fails on RenderContext.time",
    expected = "`time` rendered",
    {
        let h = gpu();
        let g = value_grid();
        let set = adversarial(g);
        let ctx = context(g);
        let (pointers, images) = draw_values(&h, &set, &ctx);
        check_values(&set, &Context { time: 0.0, ..ctx }, &pointers, &images)
    }
);

    /// The accessor surface alone: for every sample, the generated Rust accessors read back each hand-chosen packed value
    /// from the stored words (debug tooling plan, "Synthetic-first": "asserting both the accessor returns it and the
    /// shader renders it").
    const PACKED: [&str; 11] = [
        "state",
        "detail",
        "saturated",
        "dmin_pair",
        "last_symbol",
        "t_end_step",
        "t_dmin_step",
        "total_substeps",
        "closure_step",
        "dE_max",
        "word.x",
    ];

    fn check_accessors(set: &Synthetic) {
        let ctx = context(set.grid());
        for i in 0..set.grid().sample_count() {
            for what in PACKED {
                expected(set, &ctx, i, 0, 0, what);
            }
        }
    }

    #[test]
    fn synthetic_upload_rust_accessors_return_the_chosen_values() {
        check_accessors(&adversarial(value_grid()));
    }

    negative_control!(
        synthetic_upload_rust_accessors_return_the_chosen_values,
        "a set whose descriptors are stored one bit off disagrees with the hand-chosen values",
        expected = "the Rust accessor does not return the hand-chosen",
        {
            let g = value_grid();
            let mut set = adversarial(g);
            for i in 0..g.sample_count() {
                set.sample(i).packed_a(adversarial_packed_a(i) >> 1);
            }
            check_accessors(&set)
        }
    );

    // ── accessors over the physical structs, never an unpacked copy ────────────────────────────────

    /// In `wgsl`, every entry point is a fragment entry: no compute pass.
    fn check_no_compute(wgsl: &str) {
        let m = parse(wgsl);
        for e in &m.entry_points {
            assert_eq!(
                e.stage,
                naga::ShaderStage::Fragment,
                "entry `{}` is not a fragment entry: a compute pass in the fragment module",
                e.name
            );
        }
    }

    /// In `wgsl`, no storage buffer is writable.
    fn check_read_only(wgsl: &str) {
        let m = parse(wgsl);
        for (_, g) in m.global_variables.iter() {
            if let naga::AddressSpace::Storage { access } = g.space {
                assert!(
                    !access.contains(naga::StorageAccess::STORE),
                    "storage buffer `{}` is writable: the fragment may write a payload copy",
                    g.name.clone().unwrap_or_default()
                );
            }
        }
    }

    /// In `wgsl`, no global holds the logical, unpacked structs (`SimState`, `RenderContext`, a lane): the buffers hold
    /// only the physical ones.
    fn check_no_logical_buffer(wgsl: &str) {
        let m = parse(wgsl);
        let logical = [
            "SimState",
            "RenderContext",
            "Lanes",
            "PayloadLane",
            "ValidityLane",
        ];
        for (_, g) in m.global_variables.iter() {
            let ty = type_name(&m, g.ty);
            assert!(
                !logical
                    .iter()
                    .any(|l| ty == *l || ty.starts_with(&format!("array<{l}>"))),
                "global `{}` holds the unpacked logical `{ty}`",
                g.name.clone().unwrap_or_default()
            );
        }
    }

    /// The harness module and an assembled stain over the harness's buffers.
    fn modules() -> Vec<String> {
        use render::assemble::{assemble, Kind, Node, Occupant, Stain, Tier};
        let node = |kind, occupant, inputs: &[Option<usize>]| Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        };
        let stain = Stain::new(vec![
        node(Kind::Source, Occupant::Field("d_min".into()), &[]),
        node(
            Kind::Map,
            Occupant::Custom(
                "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x, 0.0, 0.0); }"
                    .into(),
            ),
            &[Some(0)],
        ),
        node(Kind::Out, Occupant::None, &[Some(1)]),
    ])
        .unwrap_or_else(|e| panic!("{e}"));
        let fragment = assemble(&stain, Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        vec![harness_module(), bind::stain_module(&fragment.source)]
    }

    #[test]
    fn render_sample_no_compute_pass() {
        for m in modules() {
            check_no_compute(&m);
        }
    }

    negative_control!(
        render_sample_no_compute_pass,
        "a module with a compute entry point fails",
        expected = "is not a fragment entry",
        check_no_compute(&format!(
            "{}\n@compute @workgroup_size(1)\nfn unpack_pass() {{}}\n",
            harness_module()
        ))
    );

    #[test]
    fn render_sample_no_writable_buffer() {
        for m in modules() {
            check_read_only(&m);
        }
    }

    negative_control!(
        render_sample_no_writable_buffer,
        "a module binding a read_write buffer fails",
        expected = "is writable",
        check_read_only(&format!(
            "{}\n@group(3) @binding(0) var<storage, read_write> unpacked: array<u32>;\n",
            harness_module()
        ))
    );

    #[test]
    fn render_sample_no_buffer_of_the_logical_struct() {
        for m in modules() {
            check_no_logical_buffer(&m);
        }
    }

    negative_control!(
        render_sample_no_buffer_of_the_logical_struct,
        "a module binding a buffer of the logical SimState fails",
        expected = "holds the unpacked logical `array<SimState>`",
        check_no_logical_buffer(&format!(
            "{}\n@group(3) @binding(0) var<storage, read> unpacked: array<SimState>;\n",
            harness_module()
        ))
    );
}

// The free-fall plane against the latent shape chart at the sync boundaries. Pass criteria, written before the run (the
// t = 0 half is `kernel/tests/chart_latent.rs`): the 16 × 16 free-fall field over `[−1.5, 1.5]²` at equal masses, horizon
// 6; each pixel with `10⁻⁶ ≤ |ζ| ≤ 10⁶` is also decoded by the latent chart at `(z_α, z_β)` (the links of
// `ζ = tan α·e^{iβ}`, the latent chart's other controls 0: equal masses at rest) and marched. The two decodes differ
// only by the free-fall chart's masses being held at f32, so the narrowed starts are either bit-identical or a few f32
// ulps apart.
// - Identical class (the narrowed `Ic` and the degenerate flag equal): the two marches' outcomes and every boundary row are
//   bit-identical, no tolerance, whether or not the pixel is chaotic.
// - Ulp class (not identical): the degenerate flags are equal and every component of the two starts is within 2 f32 eps
//   of max(1, the largest component), else the pixel fails as a different start. The free-fall marcher marching the latent
//   chart's start must then give the latent march bit for bit (outcome and every boundary row), so the two marchers are
//   one march and the whole difference of the two pictures is the start gap, which is the decode's.
// No amplification bound is asserted: how far a chaotic march carries a one-ulp start gap is the integrator's, not the
// chart's, and nudge-based bounds on it (all positions moved by one eps, the held masses stepped by one ulp, the real gap
// split by component) each failed on some pixel at a ratio of 1.3 to 1.7, because the response is not linear in the
// direction of the gap. The class counts and the worst start gap in f32 eps are printed. Controls: `z_α` and `z_β`
// transposed in the latent chart (the start gap), and the latent march started one eps off its own start (the march
// equality).

struct Boundaries(Vec<[f32; 12]>);

impl engine::field::record::Tap for Boundaries {
    fn boundary(&mut self, state: &kernel::occupant::State<f32>, _index: u32, _quantum: f32) {
        let mut row = [0.0f32; 12];
        for k in 0..3 {
            row[2 * k] = state.r[k][0];
            row[2 * k + 1] = state.r[k][1];
            row[6 + 2 * k] = state.p[k][0];
            row[7 + 2 * k] = state.p[k][1];
        }
        self.0.push(row);
    }

    fn stop(&self) -> bool {
        false
    }
}

fn march_rows(
    marcher: &Marcher,
    ic: &Ic<f32>,
    degenerate: Option<Degenerate>,
) -> (engine::field::Outcome, Vec<[f32; 12]>) {
    let mut tap = Boundaries(Vec::new());
    let outcome = marcher.traced_ic(ic, degenerate, &mut tap);
    (outcome, tap.0)
}

fn check_free_fall_boundaries(transpose: bool, off_start: bool) {
    use engine::contract::sim_config::ChartId;
    let mut free = zero_view();
    free.horizon.t = 6.0;
    free.chart.id = ChartId::third_body([1.0 / 3.0; 3]).expect("masses");
    free.chart.window = Window {
        centre: [0.0; 2],
        half: [1.5; 2],
    };
    let grid = Marcher::new(&free, [16, 16], false).expect("the free-fall field");
    let scale = (4.0f64 / 3.0).sqrt();
    let (mut identical, mut ulp_class, mut start_gap) = (0usize, 0usize, 0.0f32);
    for i in 0..grid.len() {
        let [xi, eta] = grid.uv(i);
        let (zr, zi) = (scale * xi, scale * eta);
        let tan_alpha = zr.hypot(zi);
        if !(1e-6..=1e6).contains(&tan_alpha) {
            continue;
        }
        let alpha = tan_alpha.atan();
        let z_alpha = (alpha / (1.0 / tan_alpha).atan()).ln();
        let z_beta = zi.atan2(zr) - core::f64::consts::FRAC_PI_2;
        let (a, b) = if transpose {
            (z_beta, z_alpha)
        } else {
            (z_alpha, z_beta)
        };
        // The latent chart holds `z` at f32; the free-fall pixel is the point those f32 controls name, so the two decode
        // the same state and only the marches' own rounding is measured.
        let sigma = |z: f64| 1.0 / (1.0 + (-z).exp());
        let (a32, b32) = (f64::from(a as f32), f64::from(b as f32));
        let (alpha_n, beta_n) = if transpose {
            (
                core::f64::consts::FRAC_PI_2 * sigma(f64::from(z_alpha as f32)),
                f64::from(z_beta as f32) + core::f64::consts::FRAC_PI_2,
            )
        } else {
            (
                core::f64::consts::FRAC_PI_2 * sigma(a32),
                b32 + core::f64::consts::FRAC_PI_2,
            )
        };
        let w = [
            alpha_n.tan() * beta_n.cos() / scale,
            alpha_n.tan() * beta_n.sin() / scale,
        ];
        let mut at = free.clone();
        at.chart.window = Window {
            centre: w,
            half: [0.0; 2],
        };
        let tb = Marcher::new(&at, [1, 1], false).expect("the free-fall pixel");
        let mut sim = zero_view();
        sim.horizon.t = 6.0;
        sim.plane.z0[0] = a;
        sim.plane.z0[1] = b;
        sim.plane.q1 = [0.0; 8];
        sim.plane.q2 = [0.0; 8];
        let latent = Marcher::new(&sim, [1, 1], false).expect("the latent pixel");
        let d = tb.decoded(0).expect("decode");
        let ic = narrow(&d.ic);
        let (oa, ra) = march_rows(&tb, &ic, d.degenerate);
        let dl = latent.decoded(0).expect("decode");
        let il = narrow(&dl.ic);
        let mut latent_start = il;
        if off_start {
            latent_start.r[0][0] += f32::EPSILON;
        }
        let (ob, rb) = march_rows(&latent, &latent_start, dl.degenerate);
        let bits = |rows: &[[f32; 12]]| -> Vec<u32> {
            rows.iter().flatten().map(|v| v.to_bits()).collect()
        };
        if ic == il && d.degenerate == dl.degenerate {
            assert_eq!(
                oa, ob,
                "pixel {i}: the march differs from the latent chart: identical starts end {ob:?} and {oa:?}"
            );
            assert_eq!(
                bits(&ra),
                bits(&rb),
                "pixel {i}: the march differs from the latent chart: identical starts, different boundaries"
            );
            identical += 1;
            continue;
        }
        assert_eq!(
            d.degenerate, dl.degenerate,
            "pixel {i}: the march differs from the latent chart: different degenerate flags"
        );
        let flat = |x: &Ic<f32>| -> Vec<f32> {
            x.m.iter()
                .chain(x.r.iter().flatten())
                .chain(x.p.iter().flatten())
                .copied()
                .collect()
        };
        let (fa, fb) = (flat(&ic), flat(&il));
        let big = fa.iter().fold(1.0f32, |m, c| m.max(c.abs()));
        let gap = fa
            .iter()
            .zip(&fb)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max);
        start_gap = start_gap.max(gap / (f32::EPSILON * big));
        assert!(
            gap <= 2.0 * f32::EPSILON * big,
            "pixel {i}: the march differs from the latent chart: the decoded starts are {gap:e} apart"
        );
        let (oc, rc) = march_rows(&tb, &il, d.degenerate);
        assert!(
            oc == ob && bits(&rc) == bits(&rb),
            "pixel {i}: the march differs from the latent chart: the free-fall marcher on the latent start ends {oc:?}, the latent marcher {ob:?}"
        );
        ulp_class += 1;
    }
    eprintln!(
        "free_fall_boundaries: {identical} identical-start pixels (bit-identical marches), {ulp_class} ulp-class pixels, worst start gap {start_gap:.2} f32 eps (cap 2)"
    );
    assert!(
        identical + ulp_class > 50,
        "only {} compared pixels",
        identical + ulp_class
    );
}

#[test]
fn the_free_fall_plane_marches_as_the_latent_chart_does() {
    check_free_fall_boundaries(false, false);
}

negative_control!(
    the_free_fall_plane_marches_as_the_latent_chart_does,
    "the latent chart's z_alpha and z_beta transposed",
    expected = "the march differs from the latent chart",
    check_free_fall_boundaries(true, false)
);

#[test]
fn the_free_fall_marcher_and_the_latent_marcher_are_one_march() {
    check_free_fall_boundaries(false, false);
}

negative_control!(
    the_free_fall_marcher_and_the_latent_marcher_are_one_march,
    "the latent march started one eps off its own start",
    expected = "the march differs from the latent chart",
    check_free_fall_boundaries(false, true)
);
