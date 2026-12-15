//! The word's crossing-ambiguity band (parity contract § "Tier B"): which fixture trajectories a backend can be
//! expected to give the same integer fields and word as another, and how wide the band around a cut is where it cannot.
//!
//! A trajectory is run twice from one shared f32 IC, once at f32 and once at f64, by the kernel's own march with the
//! word's cadence (`kernel::driver::march::march_word`), and a recording cadence reads, after every internal step, the
//! signed cut distance `d` and the positions. From them:
//! - the **margin** of a trajectory is the least `|d| / S` over its steps at f64, `S` the squared longest side: the
//!   relative distance from the cut of its closest endpoint;
//! - the **crossing-distance spread** is the largest `|d₃₂ − d₆₄| / S` over the steps the two runs share: how far apart
//!   the two precisions put the distance the decision reads, the runs' own positions included;
//! - the **formation spread** is the largest `|d(r) at f32 − d(r) at f64| / S` at the f32 run's own positions: the
//!   rounding of the distance alone, which a decision "given identical inputs" meets;
//! - a trajectory is **pre-divergence** while the two runs' positions stay within [`ONSET`] of one another, so that a
//!   difference in its integer fields is not chaos (Tier S) but a decision;
//! - the **band** is a width `w` in units of `u·S`, `u = 2⁻²⁴`: a trajectory with margin below `w·u` is ambiguous.
//!
//! This is the CPU's two precisions, not a GPU: no GPU march exists on main. It measures the band the GPU's f32 is held
//! to; the GPU's own arm joins it when a march entry lands.

use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::label::Fired;
use kernel::driver::advance::Cadence;
use kernel::driver::advance::Lent;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::march::{march_word, LoopUniforms};
use kernel::driver::wrapper::{WrapperReal, WrapperUniforms};
use kernel::generated::links::LinkReal;
use kernel::occupant::State;
use kernel::payload::{
    sd_detail, sd_dmin_pair, sd_last_symbol, sd_saturated, sd_state, tm_t_dmin_step, tm_t_end_step,
    FreeGroupWord, SimStateBaseOf,
};
use kernel::real::IeeeBits;
use kernel::word::crossing::state_cuts;

pub use super::tier_n::ONSET;

/// The unit roundoff of f32.
pub const U32: f64 = 1.0 / 16_777_216.0;

/// The integer fields a run ends with, those Tier B names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    /// `state`.
    pub state: u32,
    /// `detail`.
    pub detail: u32,
    /// `saturated`.
    pub saturated: bool,
    /// `dmin_pair`.
    pub dmin_pair: u32,
    /// `last_symbol`.
    pub last_symbol: u32,
    /// `t_end_step`.
    pub t_end_step: u32,
    /// `t_dmin_step`.
    pub t_dmin_step: u32,
    /// `total_substeps`.
    pub total_substeps: u32,
    /// The word's four limbs.
    pub word: [u32; 4],
}

/// One run: its fields and, per internal step, the signed cut distance, its scale and the positions.
#[derive(Clone, Debug)]
pub struct Run {
    /// The fields.
    pub fields: Fields,
    /// `(d, S, d at f64 of the same positions)` after each step, and for the IC first.
    pub cuts: Vec<(f64, f64, f64)>,
    /// The positions after each step, and the IC's first.
    pub r: Vec<[[f64; 2]; 3]>,
}

struct Recording<'a, R, C> {
    inner: &'a mut C,
    run: &'a mut Run,
    _r: core::marker::PhantomData<R>,
}

fn side2(r: &[[f64; 2]; 3]) -> f64 {
    let d = |a: usize, b: usize| (r[a][0] - r[b][0]).powi(2) + (r[a][1] - r[b][1]).powi(2);
    d(0, 1).max(d(0, 2)).max(d(1, 2))
}

impl<R: WrapperReal + LinkReal + IeeeBits + Into<f64>, C: Cadence<R>> Recording<'_, R, C> {
    fn record(&mut self, r: &[[R; 2]; 3]) {
        let wide = r.map(|v| v.map(Into::into));
        let d: f64 = state_cuts(r).a.into();
        let same = state_cuts(&wide).a;
        self.run.cuts.push((d, side2(&wide), same));
        self.run.r.push(wide);
    }
}

impl<R: WrapperReal + LinkReal + IeeeBits + Into<f64>, C: Cadence<R>> Cadence<R>
    for Recording<'_, R, C>
{
    fn after_step(&mut self, state: &mut State<R>, geom: &mut kernel::occupant::Geom<R>) {
        self.inner.after_step(state, geom);
        let r = state.r;
        self.record(&r);
    }
    fn done(&self) -> bool {
        self.inner.done()
    }
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        self.inner.sample(state, index, quantum);
    }
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }
    fn regularised_drift(&mut self, drift: R) {
        self.inner.regularised_drift(drift);
    }
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32 {
        self.inner.bucket_d2(r)
    }
    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }
    fn resume(&mut self, stored: &SimStateBaseOf<R>) {
        self.inner.resume(stored);
    }
    fn escape_final(&self) -> bool {
        self.inner.escape_final()
    }
    fn latched(&mut self) {
        self.inner.latched();
    }
    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }
    fn failure(&self) -> Fired {
        self.inner.failure()
    }
    fn finish(&self, out: SimStateBaseOf<R>) -> SimStateBaseOf<R> {
        self.inner.finish(out)
    }
}

/// The march of `ic` under `uniforms` by the occupant `A`, at `r_coll`, with its word and its recorded distances.
pub fn run<A, R>(ic: &Ic<R>, uniforms: &WrapperUniforms<R>, r_coll: f64) -> Run
where
    A: kernel::driver::march::Pair,
    R: WrapperReal + LinkReal + IeeeBits + Into<f64> + From<f32>,
{
    let radius = CollisionRadius::from_r_coll(r_coll);
    let mut inner = WrapperCadence::<R>::with_radius(&ic.m, &ic.r, &ic.p, radius);
    let mut out = Run {
        fields: Fields {
            state: 0,
            detail: 0,
            saturated: false,
            dmin_pair: 0,
            last_symbol: 0,
            t_end_step: 0,
            t_dmin_step: 0,
            total_substeps: 0,
            word: [0; 4],
        },
        cuts: Vec::new(),
        r: Vec::new(),
    };
    let mut words = [FreeGroupWord::default()];
    let mut rec = Recording {
        inner: &mut inner,
        run: &mut out,
        _r: core::marker::PhantomData,
    };
    rec.record(&ic.r);
    let u = LoopUniforms::defaults(uniforms);
    let (end, _, _) = march_word::<A, R, _, _>(ic, &u, Lent(&mut rec), 0, Lent(&mut words[..]));
    out.fields = Fields {
        state: sd_state(end.packed_a),
        detail: sd_detail(end.packed_a),
        saturated: sd_saturated(end.packed_a),
        dmin_pair: sd_dmin_pair(end.packed_a),
        last_symbol: sd_last_symbol(end.packed_a),
        t_end_step: tm_t_end_step(end.times),
        t_dmin_step: tm_t_dmin_step(end.times),
        total_substeps: end.total_substeps,
        word: words[0].free_group_word,
    };
    out
}

/// What the two precisions' runs of one IC say about the band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    /// The least `|d| / S` of the f64 run.
    pub margin: f64,
    /// The largest `|d₃₂ − d₆₄| / S` over the steps both runs took.
    pub spread: f64,
    /// The largest `|d(r) at f32 − d(r) at f64| / S` at the f32 run's positions.
    pub formation: f64,
    /// Whether the two runs stayed within [`ONSET`] over the steps both took, and took as many.
    pub pre_divergence: bool,
    /// Whether every integer field but `t_dmin_step`, and the word, agree.
    pub agree: bool,
    /// Whether `t_dmin_step` agrees. Across precisions it is not held: the latch keeps the step whose float `d²` is
    /// least, and at a flat minimum two adjacent steps' `d²` lie within the precisions' spread of one another, each
    /// step on its own tick, so the two widths can stamp neighbouring ticks however far the run is from a cut.
    pub dmin_step_agrees: bool,
    /// The word's retained length at f64.
    pub word_length: u32,
}

/// The two runs of one IC compared.
pub fn pair(f32s: &Run, f64s: &Run) -> Pair {
    let shared = f32s.cuts.len().min(f64s.cuts.len());
    let margin = f64s
        .cuts
        .iter()
        .map(|(d, s, _)| d.abs() / s.max(f64::MIN_POSITIVE))
        .fold(f64::INFINITY, f64::min);
    let spread = (0..shared).fold(0.0f64, |m, k| {
        let s = f64s.cuts[k].1.max(f64::MIN_POSITIVE);
        m.max((f32s.cuts[k].0 - f64s.cuts[k].0).abs() / s)
    });
    let formation = f32s.cuts.iter().fold(0.0f64, |m, (d, s, same)| {
        m.max((d - same).abs() / s.max(f64::MIN_POSITIVE))
    });
    let apart = (0..shared).fold(0.0f64, |m, k| {
        let scale = side2(&f64s.r[k]).sqrt().max(f64::MIN_POSITIVE);
        let d = (0..3).fold(0.0f64, |a, i| {
            a.max((f32s.r[k][i][0] - f64s.r[k][i][0]).abs())
                .max((f32s.r[k][i][1] - f64s.r[k][i][1]).abs())
        });
        m.max(d / scale)
    });
    Pair {
        margin,
        spread,
        formation,
        pre_divergence: f32s.cuts.len() == f64s.cuts.len() && apart <= ONSET,
        agree: Fields {
            t_dmin_step: 0,
            ..f32s.fields
        } == Fields {
            t_dmin_step: 0,
            ..f64s.fields
        },
        dmin_step_agrees: f32s.fields.t_dmin_step == f64s.fields.t_dmin_step,
        word_length: kernel::payload::fgw_length_raw(f64s.fields.word),
    }
}

/// The horizon of a fixture run, in the sim key's time units: the step is `2⁻¹⁰`, exact at both precisions, so the two
/// runs take the same step and differ in precision alone.
pub const HORIZON_STEPS: u32 = 10_240;

/// The sim key both precisions march under: `dt = 2⁻¹⁰`, the default substep law.
pub fn key<R: WrapperReal + From<f32>>() -> WrapperUniforms<R> {
    let config = kernel::driver::nsub_table::NsubConfig::DEFAULT;
    WrapperUniforms {
        dt_macro: <R as From<f32>>::from(1.0 / 1024.0),
        horizon_steps: HORIZON_STEPS,
        n_max: config.n_max,
        thresholds: kernel::driver::nsub_table::thresholds(&config)
            .expect("the default sim key generates"),
    }
}

/// `n` fixture ICs of seed `seed`: the free decode of controls drawn from `[−0.8, 0.8]`, narrowed once to f32, so that
/// both precisions start from the same bits. A degenerate decode is left out.
pub fn fixtures(n: usize, seed: u64) -> Vec<Ic<f32>> {
    use kernel::decode::{self, Latent};
    use kernel::generated::links::Defaults;
    let mut rng = crate::decode_f32_eps::SplitMix::new(seed);
    let mut out = Vec::new();
    while out.len() < n {
        let z: [f64; 8] = core::array::from_fn(|_| f64::from(rng.uniform(-0.8, 0.8)));
        let d = decode::decode::<Defaults, f64>(&Latent::new(z));
        if d.degenerate.is_some() {
            continue;
        }
        out.push(Ic {
            m: d.ic.m.map(|v| v as f32),
            r: d.ic.r.map(|v| v.map(|w| w as f32)),
            p: d.ic.p.map(|v| v.map(|w| w as f32)),
        });
    }
    out
}

/// The runs of `ic` at f32 and at f64 (the f32 values widened), under the default occupant at the app's `r_coll`.
pub fn both(ic: &Ic<f32>) -> (Run, Run) {
    type Occupant = engine::first_slice::HeggieRk4;
    let r_coll = engine::contract::sim_uniforms::SimUniforms::default().r_coll;
    let wide = Ic::<f64> {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    };
    (
        run::<Occupant, f32>(ic, &key::<f32>(), r_coll),
        run::<Occupant, f64>(&wide, &key::<f64>(), r_coll),
    )
}
