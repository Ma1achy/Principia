//! Today's march, pinned: for every regulariser × stepper pair the kernel marches (`none`, Aarseth–Zare, Heggie under
//! Eq. 20 and Eq. 22, logH in its logH and TTL modes, each × KDK, Yoshida-4, Yoshida-6 and RK4), at f32 and f64 on the
//! CPU, from a small fixed set of starts to `T = 1` and `T = 10`: the state `(r, p)` at every sync boundary (every
//! `Δ_sync = 1/8`), and the final `SimState` words with the outcome. The pin is a file, one line per run
//! (`tests/data/march_pins.txt`); set `BLESS_MARCH_PINS=1` to write it, which a change to a pin must justify.
//!
//! **What is marched.** The one loop (`kernel::driver::march`), at the sim key's defaults
//! (`engine::first_slice::uniforms_for` at f32, `engine::precision::march_key` at f64): the survey's step-control values
//! (`FieldValues`, `FieldAz`, `FieldLogH`), with Eq. 20 and TTL as those values with only the time transformation
//! changed. Guard 3 holds it against the kernel wrapper, run beside it, field by field: what moves by design is listed
//! in `masked`. The interval cap test holds every interval to the cap and its forced landing.
//!
//! **The boundary states** are read where the march reports its sampling points (`Cadence::sample`): every sync
//! boundary under a regularised pair, and every macro-step under `none`, of which every `Δ_sync / dt_macro`-th is a
//! boundary. A line holds their count, a digest of each boundary's index and `(r, p)` bits, in order, and each
//! boundary's own digest folded to 32 bits, so a run that moves names the first boundary that differs.
//!
//! **The starts** are stored in the file with their bits, so a change to a fixture or to the decode cannot move a march
//! pin. Bless writes them from: the figure-eight (`validation::drift::figure_eight`), the same with `r₀ₓ` moved by 1e-2,
//! the Burrau (3, 4, 5) start (`kernel::burrau`), and three starts of the app's zero view at 16 × 16 (the latent chart
//! `z_α × z_β`), the closest approach among the samples that collide, that escape and that stay bounded, by the default
//! pair to `T = 10`.

use std::fmt::Write as _;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::Marcher;
use engine::first_slice::{narrow, uniforms_for, Quad};
use kernel::burrau::euclid;
use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::label::Fired;
use kernel::driver::advance::{Advance, Cadence};
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::carried::Carried;
use kernel::driver::march::{
    interval_capped, march as one_loop, march_detecting, LoopUniforms, Pair,
};
use kernel::driver::substep::Quantise;
use kernel::driver::wrapper::{
    integrate_detecting_to, integrate_owned_for, monitored, CoMarch, WrapperReal, WrapperUniforms,
};
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{Geom, State, Stepper};
use kernel::payload::{
    bb_budget_exhausted, sd_detail, sd_state, set_budget_exhausted, tm_t_end_step, PayloadReal,
    SimStateBaseOf, STATE_BOUNDED, STATE_COLLISION, STATE_ESCAPE, STATE_RUNNING,
};
use kernel::regularisation::az::{AarsethZare, AzReal};
use kernel::regularisation::heggie::{Heggie, HgConfig, HgParams};
use kernel::regularisation::interval::{skeleton, Chart, Interval, Regulariser, Rule, StepWatch};
use kernel::regularisation::logh::{LhConfig, LhParams, LogH};
use kernel::regularisation::pairs::{Choice, HeggieTime, LogHMode};
use kernel::regularisation::sync::delta_sync;
use kernel::regularisation::{Composed, NoRegularisation};
use kernel::stage::survey::{FieldAz, FieldLogH, FieldValues};
use validation::negative_control;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/march_pins.txt");

/// The horizons pinned.
const HORIZONS: [f64; 2] = [1.0, 10.0];

/// Heggie under Eq. 20 at the survey's values: [`FieldValues`] with only the time transformation changed.
#[derive(Clone, Copy, Debug)]
struct Eq20Values;

impl HgConfig for Eq20Values {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
        HgParams {
            eta,
            delta_sync,
            time: HeggieTime::Eq20,
            ..<FieldValues as HgConfig>::params::<R>(delta_sync, eta)
        }
    }
}

/// logH in its TTL mode at the survey's values: [`FieldLogH`] with only the mode changed.
#[derive(Clone, Copy, Debug)]
struct TtlValues;

impl LhConfig for TtlValues {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> LhParams<R> {
        LhParams {
            eta,
            delta_sync,
            mode: LogHMode::Ttl,
            ..<FieldLogH as LhConfig>::params::<R>(delta_sync, eta)
        }
    }
}

/// A float's bits as a pin writes them.
trait Bits: Copy {
    fn hex(self) -> String;
    fn bits(self) -> u64;
}

impl Bits for f32 {
    fn hex(self) -> String {
        format!("{:08x}", self.to_bits())
    }
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
}

impl Bits for f64 {
    fn hex(self) -> String {
        format!("{:016x}", self.to_bits())
    }
    fn bits(self) -> u64 {
        self.to_bits()
    }
}

/// The float types a pinned march runs at.
trait PinReal: WrapperReal + PayloadReal + Quantise + Bits + ToF64 {}
impl<R: WrapperReal + PayloadReal + Quantise + Bits + ToF64> PinReal for R {}

/// FNV-1a over 64-bit words.
#[derive(Clone, Copy)]
struct Digest(u64);

impl Digest {
    fn new() -> Self {
        Digest(0xcbf2_9ce4_8422_2325)
    }
    fn word(&mut self, w: u64) {
        for b in w.to_le_bytes() {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// The wrapper's own cadence with every sampling point it is told of recorded on the way through: each boundary's
/// index and `(r, p)`. Every method is forwarded, the defaulted ones too, so the march under it is the march under the
/// wrapper's cadence bit for bit (`capture_is_transparent`).
struct Capture<C> {
    inner: C,
    /// Record every `every`-th sampling point: 1 on the sync grid, `Δ_sync / dt_macro` on the macro-step grid.
    every: u32,
    /// Whether to pass `sample` on: off only in the transparency test's control.
    forward_sample: bool,
    boundaries: Digest,
    /// Each recorded boundary's own digest, folded to 32 bits.
    each: Vec<u32>,
    count: u32,
}

impl<R: Bits, C: Cadence<R>> Cadence<R> for Capture<C> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.inner.after_step(state, geom);
    }
    fn done(&self) -> bool {
        self.inner.done()
    }
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        if index.is_multiple_of(self.every) {
            let mut own = Digest::new();
            for w in std::iter::once(u64::from(index / self.every)).chain(
                state
                    .r
                    .iter()
                    .chain(state.p.iter())
                    .flatten()
                    .map(|v| v.bits()),
            ) {
                self.boundaries.word(w);
                own.word(w);
            }
            self.each.push((own.0 ^ (own.0 >> 32)) as u32);
            self.count += 1;
        }
        if self.forward_sample {
            self.inner.sample(state, index, quantum);
        }
    }
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }
    fn regularised_drift(&mut self, drift: R) {
        self.inner.regularised_drift(drift);
    }
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        self.inner.bucket_d2(r)
    }
    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }
    fn resume(&mut self, stored: &SimStateBaseOf<R>)
    where
        R: PayloadReal,
    {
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
    fn finish(&self, out: SimStateBaseOf<R>) -> SimStateBaseOf<R>
    where
        R: PayloadReal,
    {
        self.inner.finish(out)
    }
}

/// The loop values, collision threshold and stop option a march runs under.
#[derive(Clone, Copy)]
struct Key<R> {
    loop_values: WrapperUniforms<R>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    /// The one loop's run written as if its budget were not spent, then marked spent: a pending escape written over
    /// an exhausted march's `running`. The control of `capped_runs_never_leap`.
    escape_over_exhausted: bool,
}

/// The sim key of horizon `t`: the zero view's, every march value the default.
fn sim(t: f64) -> SimConfig {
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
        horizon: Horizon { t },
        ..quad.sim_key()
    }
}

fn key32(t: f64) -> Key<f32> {
    let k = uniforms_for(&sim(t)).expect("the f32 march key");
    Key {
        loop_values: k.loop_values,
        radius: k.radius,
        stop_on_escape: k.stop_on_escape,
        escape_over_exhausted: false,
    }
}

fn key64(t: f64) -> Key<f64> {
    let k = engine::precision::march_key(&sim(t)).expect("the f64 march key");
    Key {
        loop_values: k.loop_values,
        radius: k.radius,
        stop_on_escape: k.stop_on_escape,
        escape_over_exhausted: false,
    }
}

/// One pinned run: its final `SimState` and its boundaries.
struct Run<R: PayloadReal> {
    out: SimStateBaseOf<R>,
    boundaries: u64,
    each: Vec<u32>,
    count: u32,
}

/// The one loop's march of `ic` by the pair `P` to the horizon (`kernel::driver::march`), at the default `Δ_sync` and
/// `η`, every landing captured; `forward_sample` off only in a control.
fn march<P: Pair, R: PinReal>(ic: &Ic<R>, key: &Key<R>, forward_sample: bool) -> Run<R> {
    let capture = Capture {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .stopping_on_escape(key.stop_on_escape),
        every: 1,
        forward_sample,
        boundaries: Digest::new(),
        each: Vec::new(),
        count: 0,
    };
    let mut carried = Carried::unregistered();
    let u = LoopUniforms::defaults(&key.loop_values);
    let (out, capture) = one_loop::<P::Reg, P::Step, R, _, ()>(
        ic,
        &u,
        capture,
        &mut (),
        &mut carried,
        u32::MAX,
        u32::MAX,
    );
    let out = if key.escape_over_exhausted && bb_budget_exhausted(out.budget_bits) {
        let unspent = SimStateBaseOf {
            budget_bits: set_budget_exhausted(out.budget_bits, false),
            ..out
        };
        let w = monitored(unspent, &capture.inner);
        SimStateBaseOf {
            budget_bits: set_budget_exhausted(w.budget_bits, true),
            ..w
        }
    } else {
        monitored(out, &capture.inner)
    };
    Run {
        out,
        boundaries: capture.boundaries.0,
        each: capture.each,
        count: capture.count,
    }
}

/// The wrapper's march of `ic` by `A` to the horizon, the boundaries captured: every sync boundary under a regularised
/// pair, every `Δ_sync / dt_macro`-th macro-step under `none`.
fn wrapper_march<A: Advance, R: PinReal>(ic: &Ic<R>, key: &Key<R>) -> Run<R> {
    let forward_sample = true;
    let every = if A::OWN_SAMPLING {
        1
    } else {
        // `dt_macro` is 0.001 rounded at its width, so the ratio is 125 only to that precision.
        let ratio = delta_sync::<f64>() / key.loop_values.dt_macro.to_f64();
        assert!(
            (ratio - ratio.round()).abs() < 1e-4,
            "Δ_sync is a whole number of macro-steps: {ratio}"
        );
        ratio.round() as u32
    };
    let capture = Capture {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .stopping_on_escape(key.stop_on_escape),
        every,
        forward_sample,
        boundaries: Digest::new(),
        each: Vec::new(),
        count: 0,
    };
    let mut carried = Carried::unregistered();
    let horizon = key.loop_values.horizon_steps;
    let (out, capture) =
        integrate_owned_for::<A, R, _>(ic, &key.loop_values, capture, &mut carried, horizon);
    Run {
        out: monitored(out, &capture.inner),
        boundaries: capture.boundaries.0,
        each: capture.each,
        count: capture.count,
    }
}

/// A float wider than either width, for the grid's ratio.
trait ToF64 {
    fn to_f64(self) -> f64;
}
impl ToF64 for f32 {
    fn to_f64(self) -> f64 {
        f64::from(self)
    }
}
impl ToF64 for f64 {
    fn to_f64(self) -> f64 {
        self
    }
}

/// `s`'s words as the pin writes them: every member in the ledger's order, a float at its width.
fn words<R: PinReal>(s: &SimStateBaseOf<R>) -> String {
    let mut w: Vec<String> = Vec::new();
    for v in s.r.iter().chain(s.p.iter()).flatten() {
        w.push(v.hex());
    }
    for v in [s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0] {
        w.push(v.hex());
    }
    for v in [
        s.packed_a,
        s.packed_b,
        s.times,
        s.total_substeps,
        s.budget_bits,
        s.dE_reg,
    ] {
        w.push(format!("{v:08x}"));
    }
    w.push(s.closure_min.hex());
    w.push(format!(
        "{:04x}{:04x}",
        u32::from(s._reserved),
        u32::from(s.closure_step)
    ));
    w.push(format!("{:08x}", s.coll_floor_bits));
    for v in [s._nhat_lag_0, s._nhat_lag_1, s._nhat_lag_2] {
        w.push(v.hex());
    }
    w.push(format!("{:08x}", s._dmin_d2));
    w.push(format!("{:08x}", s._march_bits));
    w.join(" ")
}

/// A pinned run's line, without its start's and pair's names.
fn body<R: PinReal>(r: &Run<R>) -> String {
    format!(
        "state={} detail={} t_end_step={} boundaries={} boundary_digest={:016x} each={} final={}",
        sd_state(r.out.packed_a),
        sd_detail(r.out.packed_a),
        tm_t_end_step(r.out.times),
        r.count,
        r.boundaries,
        r.each
            .iter()
            .map(|d| format!("{d:08x}"))
            .collect::<Vec<_>>()
            .join(","),
        words(&r.out)
    )
}

type Run32 = fn(&Ic<f32>, &Key<f32>) -> String;
type Run64 = fn(&Ic<f64>, &Key<f64>) -> String;

fn line<P: Pair, R: PinReal>(ic: &Ic<R>, key: &Key<R>) -> String {
    body(&march::<P, R>(ic, key, true))
}

/// Every pair: its name, its regularisation, the stepper it composes (its type's name), its runs at f32 and at f64,
/// the wrapper's and the one loop's runs for guard 3, and its swap probe.
struct PinPair {
    name: &'static str,
    choice: Choice,
    stepper: fn() -> &'static str,
    f32: Run32,
    f64: Run64,
    both32: Both<f32>,
    both64: Both<f64>,
    probe: fn(&Ic<f64>) -> Result<(), String>,
    widest32: fn(&Ic<f32>, &Key<f32>, u32) -> Widest,
    widest64: fn(&Ic<f64>, &Key<f64>, u32) -> Widest,
}

/// The wrapper's run and the one loop's of the same start, for a pair at one width.
type Both<R> = fn(&Ic<R>, &Key<R>) -> (Run<R>, Run<R>);

/// The wrapper's run and the one loop's of the same start.
fn both<P: Pair + Advance, R: PinReal>(ic: &Ic<R>, key: &Key<R>) -> (Run<R>, Run<R>) {
    (wrapper_march::<P, R>(ic, key), march::<P, R>(ic, key, true))
}

macro_rules! pairs {
    ($($name:literal, $choice:expr, $stepper:ty, $reg:ty;)*) => {
        &[$(PinPair {
            name: $name,
            choice: $choice,
            stepper: std::any::type_name::<$stepper>,
            f32: line::<Composed<$stepper, $reg>, f32>,
            f64: line::<Composed<$stepper, $reg>, f64>,
            both32: both::<Composed<$stepper, $reg>, f32>,
            both64: both::<Composed<$stepper, $reg>, f64>,
            probe: probe::<$reg, $stepper>,
            widest32: widest::<$reg, $stepper, f32>,
            widest64: widest::<$reg, $stepper, f64>,
        }),*]
    };
}

const PAIRS: &[PinPair] = pairs! {
    "none×kdk", Choice::None, Kdk, NoRegularisation;
    "none×yoshida4", Choice::None, Yoshida4, NoRegularisation;
    "none×yoshida6", Choice::None, Yoshida6, NoRegularisation;
    "none×rk4", Choice::None, Rk4, NoRegularisation;
    "az×kdk", Choice::AarsethZare, Kdk, AarsethZare<FieldAz>;
    "az×yoshida4", Choice::AarsethZare, Yoshida4, AarsethZare<FieldAz>;
    "az×yoshida6", Choice::AarsethZare, Yoshida6, AarsethZare<FieldAz>;
    "az×rk4", Choice::AarsethZare, Rk4, AarsethZare<FieldAz>;
    "heggie_eq20×kdk", Choice::Heggie(HeggieTime::Eq20), Kdk, Heggie<Eq20Values>;
    "heggie_eq20×yoshida4", Choice::Heggie(HeggieTime::Eq20), Yoshida4, Heggie<Eq20Values>;
    "heggie_eq20×yoshida6", Choice::Heggie(HeggieTime::Eq20), Yoshida6, Heggie<Eq20Values>;
    "heggie_eq20×rk4", Choice::Heggie(HeggieTime::Eq20), Rk4, Heggie<Eq20Values>;
    "heggie_eq22×kdk", Choice::Heggie(HeggieTime::Eq22), Kdk, Heggie<FieldValues>;
    "heggie_eq22×yoshida4", Choice::Heggie(HeggieTime::Eq22), Yoshida4, Heggie<FieldValues>;
    "heggie_eq22×yoshida6", Choice::Heggie(HeggieTime::Eq22), Yoshida6, Heggie<FieldValues>;
    "heggie_eq22×rk4", Choice::Heggie(HeggieTime::Eq22), Rk4, Heggie<FieldValues>;
    "logh×kdk", Choice::LogH(LogHMode::LogH), Kdk, LogH<FieldLogH>;
    "logh×yoshida4", Choice::LogH(LogHMode::LogH), Yoshida4, LogH<FieldLogH>;
    "logh×yoshida6", Choice::LogH(LogHMode::LogH), Yoshida6, LogH<FieldLogH>;
    "logh×rk4", Choice::LogH(LogHMode::LogH), Rk4, LogH<FieldLogH>;
    "logh_ttl×kdk", Choice::LogH(LogHMode::Ttl), Kdk, LogH<TtlValues>;
    "logh_ttl×yoshida4", Choice::LogH(LogHMode::Ttl), Yoshida4, LogH<TtlValues>;
    "logh_ttl×yoshida6", Choice::LogH(LogHMode::Ttl), Yoshida6, LogH<TtlValues>;
    "logh_ttl×rk4", Choice::LogH(LogHMode::Ttl), Rk4, LogH<TtlValues>;
};

/// The production steppers: every column of the pair table but Euler, which is debug only.
const STEPPERS: usize = 4;

/// A start: its name, where it came from and its bits.
#[derive(Clone)]
struct Start {
    name: String,
    source: String,
    ic: Ic<f64>,
}

fn ic_line(s: &Start) -> String {
    let v: Vec<String> =
        s.ic.m
            .iter()
            .chain(s.ic.r.iter().flatten())
            .chain(s.ic.p.iter().flatten())
            .map(|x| x.hex())
            .collect();
    format!("ic {} {} {}", s.name, s.source, v.join(" "))
}

fn parse_ic(line: &str) -> Start {
    let mut it = line.split(' ');
    assert_eq!(it.next(), Some("ic"));
    let name = it.next().expect("the start's name").to_owned();
    let source = it.next().expect("the start's source").to_owned();
    let v: Vec<f64> = it
        .map(|h| f64::from_bits(u64::from_str_radix(h, 16).expect("a start's bits")))
        .collect();
    assert_eq!(v.len(), 15, "a start is m, r and p: {line}");
    Start {
        name,
        source,
        ic: Ic {
            m: [v[0], v[1], v[2]],
            r: [[v[3], v[4]], [v[5], v[6]], [v[7], v[8]]],
            p: [[v[9], v[10]], [v[11], v[12]], [v[13], v[14]]],
        },
    }
}

/// The starts bless writes (the module's note).
fn fresh_starts() -> Vec<Start> {
    let eight = validation::drift::figure_eight().ic;
    let mut moved = eight;
    moved.r[0][0] += 1e-2;
    let b = euclid(2, 1).expect("the (3, 4, 5) triple").burrau::<f64>();
    let burrau = Ic {
        m: b.m,
        r: b.r,
        p: [[0.0; 2]; 3],
    };
    let mut out = vec![
        Start {
            name: "eight".into(),
            source: "validation::drift::figure_eight".into(),
            ic: eight,
        },
        Start {
            name: "eight_moved".into(),
            source: "figure_eight,r0x+1e-2".into(),
            ic: moved,
        },
        Start {
            name: "burrau".into(),
            source: "kernel::burrau(3,4,5)".into(),
            ic: burrau,
        },
    ];
    out.extend(latent_starts());
    out
}

/// The zero view's closest approach among the samples that collide, that escape and that stay bounded, by the
/// default pair to `T = 10`, at 16 × 16.
fn latent_starts() -> Vec<Start> {
    const N: usize = 16;
    let marcher = Marcher::new(&sim(10.0), [N, N], false).expect("the zero view's marcher");
    let key = key32(10.0);
    let pool = engine::pool::shared().expect("the CPU pool");
    let ran = pool
        .map(N * N, |i| -> Result<Option<(u32, f32, Ic<f64>)>, ()> {
            let d = marcher.decoded(i).expect("a decode");
            if d.degenerate.is_some() {
                return Ok(None);
            }
            let s = integrate_detecting_to::<Composed<Rk4, Heggie<FieldValues>>, f32>(
                &narrow(&d.ic),
                &key.loop_values,
                key.radius,
                key.loop_values.horizon_steps,
                key.stop_on_escape,
            );
            Ok(Some((
                sd_state(s.packed_a),
                f32::from_bits(s._dmin_d2),
                d.ic,
            )))
        })
        .expect("the zero view's marches");
    let mut out = Vec::new();
    for (class, name) in [
        (STATE_COLLISION, "latent_collision"),
        (STATE_ESCAPE, "latent_escape"),
        (STATE_BOUNDED, "latent_bounded"),
    ] {
        let best = ran
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.as_ref().map(|r| (i, r)))
            .filter(|(_, r)| r.0 == class)
            .min_by(|a, b| a.1 .1.total_cmp(&b.1 .1));
        if let Some((i, r)) = best {
            out.push(Start {
                name: name.into(),
                source: format!("zero_view_16x16_sample_{i}"),
                ic: r.2,
            });
        }
    }
    out
}

/// One run's spec: a start, a pair, a width and a horizon.
#[derive(Clone, Copy)]
struct Spec {
    start: usize,
    pair: usize,
    f64: bool,
    horizon: f64,
}

fn specs(starts: usize) -> Vec<Spec> {
    let mut out = Vec::new();
    for start in 0..starts {
        for pair in 0..PAIRS.len() {
            for f64 in [false, true] {
                for horizon in HORIZONS {
                    out.push(Spec {
                        start,
                        pair,
                        f64,
                        horizon,
                    });
                }
            }
        }
    }
    out
}

fn head(starts: &[Start], s: &Spec) -> String {
    format!(
        "{} {} {} T{}",
        starts[s.start].name,
        PAIRS[s.pair].name,
        if s.f64 { "f64" } else { "f32" },
        s.horizon
    )
}

fn run_spec(starts: &[Start], s: &Spec) -> String {
    let ic = &starts[s.start].ic;
    let pair = &PAIRS[s.pair];
    let body = if s.f64 {
        (pair.f64)(ic, &key64(s.horizon))
    } else {
        (pair.f32)(&narrow(ic), &key32(s.horizon))
    };
    format!("{} {body}", head(starts, s))
}

/// Every run's line, computed on the CPU pool.
fn run_lines(starts: &[Start]) -> Vec<String> {
    let all = specs(starts.len());
    engine::pool::shared()
        .expect("the CPU pool")
        .map(all.len(), |i| -> Result<String, ()> {
            Ok(run_spec(starts, &all[i]))
        })
        .expect("the pinned marches")
}

fn stored() -> String {
    std::fs::read_to_string(FILE).expect("the pin file: run with BLESS_MARCH_PINS=1")
}

fn stored_starts(text: &str) -> Vec<Start> {
    text.lines()
        .filter(|l| l.starts_with("ic "))
        .map(parse_ic)
        .collect()
}

#[test]
fn every_pair_is_pinned() {
    check_every_pair(&all_pairs());
}

/// One pair per regularisation row of `Choice::ALL` and production stepper in `pairs`.
fn check_every_pair(pairs: &[&PinPair]) {
    assert_eq!(pairs.len(), Choice::ALL.len() * STEPPERS, "pairs pinned");
}

/// Every regularisation row of `Choice::ALL` composes each production stepper exactly once in `pairs`: with
/// [`check_every_pair`]'s count, no pair is pinned twice and none is missing.
fn check_each_stepper_once(pairs: &[&PinPair]) {
    for choice in Choice::ALL {
        let mut steppers: Vec<&str> = pairs
            .iter()
            .filter(|p| p.choice == choice)
            .map(|p| (p.stepper)())
            .collect();
        steppers.sort_unstable();
        steppers.dedup();
        assert_eq!(
            steppers.len(),
            STEPPERS,
            "{choice:?} composes {} distinct steppers: {steppers:?}",
            steppers.len()
        );
    }
}

fn all_pairs() -> Vec<&'static PinPair> {
    PAIRS.iter().collect()
}

negative_control!(
    every_pair_is_pinned,
    "a pin list missing one pair",
    expected = "pairs pinned",
    check_every_pair(&all_pairs()[1..])
);

#[test]
fn each_stepper_once_per_regularisation() {
    check_each_stepper_once(&all_pairs());
}

negative_control!(
    each_stepper_once_per_regularisation,
    "a pin list with one pair in place of another of its row",
    expected = "distinct steppers",
    {
        let mut pairs = all_pairs();
        pairs[1] = pairs[0];
        check_each_stepper_once(&pairs);
    }
);

#[test]
fn march_pins_hold() {
    if std::env::var_os("BLESS_MARCH_PINS").is_some() {
        let starts = fresh_starts();
        let mut text = String::from(
            "# Today's march, pinned (tests/march_pins.rs): the starts' f64 bits (m, r, p), then one line per start, \
             pair, width and horizon.\n",
        );
        for s in &starts {
            writeln!(text, "{}", ic_line(s)).expect("a line");
        }
        for l in run_lines(&starts) {
            writeln!(text, "{l}").expect("a line");
        }
        std::fs::write(FILE, text).expect("write the pins");
        return;
    }
    let text = stored();
    let starts = stored_starts(&text);
    assert!(
        starts.len() >= 4,
        "the pin file holds {} starts",
        starts.len()
    );
    let pinned: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("ic "))
        .collect();
    let now = run_lines(&starts);
    assert_eq!(pinned.len(), now.len(), "a run was added or lost");
    let now: Vec<&str> = now.iter().map(String::as_str).collect();
    check_held(&pinned, &now);
}

/// A line's per-boundary digests, in order.
fn each(line: &str) -> Vec<&str> {
    line.split(' ')
        .find_map(|w| w.strip_prefix("each="))
        .map_or_else(Vec::new, |l| {
            l.split(',').filter(|d| !d.is_empty()).collect()
        })
}

/// Every run's line against its pin; a run that moved is reported with the first boundary that differs (1-based, in
/// the order the march reached them), or `none` where every boundary holds and only the final words moved.
fn check_held(pinned: &[&str], now: &[&str]) {
    let moved: Vec<String> = pinned
        .iter()
        .zip(now)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| {
            let (was, is) = (each(a), each(b));
            let first = (0..was.len().max(is.len()))
                .find(|&i| was.get(i) != is.get(i))
                .map_or("none".to_owned(), |i| format!("{} of {}", i + 1, is.len()));
            let short = |l: &str| {
                l.split(' ')
                    .filter(|w| !w.starts_with("each="))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            format!(
                "first boundary that differs: {first}\npinned: {}\n   now: {}",
                short(a),
                short(b)
            )
        })
        .collect();
    assert!(
        moved.is_empty(),
        "the march moved on {} of {} runs; the first:\n{}",
        moved.len(),
        now.len(),
        moved.first().map_or("", String::as_str)
    );
}

negative_control!(
    march_pins_hold,
    "the figure-eight with one ULP of one starting coordinate changed no longer matches its pin",
    expected = "first boundary that differs: 1 of",
    {
        let text = stored();
        let mut starts = stored_starts(&text);
        let eight = starts
            .iter_mut()
            .find(|s| s.name == "eight")
            .expect("the figure-eight's start");
        // One ULP of a nonzero coordinate at f64; the f32 run narrows, so the f64 run is the one held here.
        eight.ic.p[2][0] = f64::from_bits(eight.ic.p[2][0].to_bits() + 1);
        let spec = Spec {
            start: starts
                .iter()
                .position(|s| s.name == "eight")
                .expect("eight"),
            pair: PAIRS
                .iter()
                .position(|p| p.name == "heggie_eq22×rk4")
                .expect("the default pair"),
            f64: true,
            horizon: 1.0,
        };
        let now = run_spec(&starts, &spec);
        let h = head(&starts, &spec);
        let pinned = text
            .lines()
            .find(|l| l.starts_with(&format!("{h} ")))
            .expect("the run's pin");
        check_held(&[pinned], &[now.as_str()]);
    }
);

/// The capture is the wrapper's cadence and nothing else: every pair's final words under it are the one loop's with
/// the wrapper's own cadence (`march_detecting`), bit for bit, at both widths.
fn transparent(forward_sample: bool) {
    let eight = validation::drift::figure_eight().ic;
    macro_rules! check {
        ($($occupant:ty),*) => {$({
            let k = key32(1.0);
            let ic = narrow(&eight);
            let ours = march::<$occupant, f32>(&ic, &k, forward_sample).out;
            let theirs = march_detecting::<$occupant, f32>(
                &ic, &LoopUniforms::defaults(&k.loop_values), k.radius, k.stop_on_escape, u32::MAX,
            );
            assert_eq!(words(&ours), words(&theirs), "the capture changed the march");
            let k = key64(1.0);
            let ours = march::<$occupant, f64>(&eight, &k, forward_sample).out;
            let theirs = march_detecting::<$occupant, f64>(
                &eight, &LoopUniforms::defaults(&k.loop_values), k.radius, k.stop_on_escape, u32::MAX,
            );
            assert_eq!(words(&ours), words(&theirs), "the capture changed the march");
        })*};
    }
    check!(
        Composed<Rk4, NoRegularisation>,
        Composed<Rk4, AarsethZare<FieldAz>>,
        Composed<Rk4, Heggie<FieldValues>>,
        Composed<Kdk, LogH<FieldLogH>>
    );
}

#[test]
fn capture_is_transparent() {
    transparent(true);
}

negative_control!(
    capture_is_transparent,
    "a capture that swallows the sampling points changes the escape register's words",
    expected = "the capture changed the march",
    transparent(false)
);

/// The boundaries a regulariser's direct march (`heggie::march`, `logh::march`, `az::march`), as `run` calls it,
/// reports under the wrapper's cadence: their count and digest.
fn direct<R: PinReal>(
    ic: &Ic<R>,
    key: &Key<R>,
    run: impl FnOnce(&State<R>, &mut Capture<WrapperCadence<R>>),
) -> (u32, u64, Vec<u32>) {
    let mut capture = Capture {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .stopping_on_escape(key.stop_on_escape),
        every: 1,
        forward_sample: true,
        boundaries: Digest::new(),
        each: Vec::new(),
        count: 0,
    };
    let state = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    run(&state, &mut capture);
    (capture.count, capture.boundaries.0, capture.each)
}

/// The regularisation families with a direct march.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Heggie,
    LogH,
    Az,
}

/// Each of `family`'s direct marches lands on the boundaries the one loop reports, bit for bit, under every
/// production stepper at both widths, from the figure-eight and the zero view's colliding start to `T = 10`, so the
/// pins hold for the CPU field's route (`Direct`) as for the loop's; where the loop's interval hit the step cap, up
/// to that interval. `nudge` runs the direct march with `η` one ULP off, a control.
fn direct_matches(family: Family, nudge: bool) {
    use kernel::regularisation::{az, heggie, logh};
    let text = stored();
    let starts = stored_starts(&text);
    macro_rules! both {
        ($r:ty, $s:ty, $sn:literal, $ic:expr, $key:expr) => {{
            let ic: Ic<$r> = $ic;
            let key: Key<$r> = $key;
            let k = (key.loop_values.horizon_steps as f64 * key.loop_values.dt_macro.to_f64()
                / delta_sync::<f64>())
            .round() as u32;
            let nudged = |eta: $r| {
                if nudge {
                    <$r>::from_bits(eta.to_bits() + 1)
                } else {
                    eta
                }
            };
            // A run whose interval hit the step cap was landed there at once, where the direct march, which has no cap,
            // went on until its budget ran out: the direct march's boundaries are then the first of the loop's.
            let check = |name: &str, d: (u32, u64, Vec<u32>), one: Run<$r>| {
                if interval_capped(one.out.budget_bits) {
                    assert!(
                        one.each.starts_with(&d.2),
                        "{name}×{}: the direct march lands elsewhere",
                        $sn
                    );
                } else {
                    assert_eq!(
                        (d.0, d.1),
                        (one.count, one.boundaries),
                        "{name}×{}: the direct march lands elsewhere",
                        $sn
                    );
                }
            };
            match family {
                Family::Heggie => {
                    let mut hg = <FieldValues as HgConfig>::seam::<$r>();
                    hg.eta = nudged(hg.eta);
                    let eq20 = HgParams {
                        time: HeggieTime::Eq20,
                        ..hg
                    };
                    let d = direct(&ic, &key, |s, c| {
                        heggie::march::<$s, $r, _, _>(s, k, &hg, c, &mut az::ExplicitTest);
                    });
                    check(
                        "heggie_eq22",
                        d,
                        march::<Composed<$s, Heggie<FieldValues>>, $r>(&ic, &key, true),
                    );
                    let d = direct(&ic, &key, |s, c| {
                        heggie::march::<$s, $r, _, _>(s, k, &eq20, c, &mut az::ExplicitTest);
                    });
                    check(
                        "heggie_eq20",
                        d,
                        march::<Composed<$s, Heggie<Eq20Values>>, $r>(&ic, &key, true),
                    );
                }
                Family::LogH => {
                    let mut lh = <FieldLogH as LhConfig>::seam::<$r>();
                    lh.eta = nudged(lh.eta);
                    let mut ttl = <TtlValues as LhConfig>::seam::<$r>();
                    ttl.eta = nudged(ttl.eta);
                    let d = direct(&ic, &key, |s, c| {
                        logh::march::<$s, $r, _, _>(s, k, &lh, c, &mut az::ExplicitTest);
                    });
                    check(
                        "logh",
                        d,
                        march::<Composed<$s, LogH<FieldLogH>>, $r>(&ic, &key, true),
                    );
                    let d = direct(&ic, &key, |s, c| {
                        logh::march::<$s, $r, _, _>(s, k, &ttl, c, &mut az::ExplicitTest);
                    });
                    check(
                        "logh_ttl",
                        d,
                        march::<Composed<$s, LogH<TtlValues>>, $r>(&ic, &key, true),
                    );
                }
                Family::Az => {
                    let mut params =
                        <FieldAz as kernel::regularisation::az::AzConfig>::seam::<$r>();
                    params.eta = nudged(params.eta);
                    let d = direct(&ic, &key, |s, c| {
                        az::march::<$s, $r, _, _>(
                            s,
                            0,
                            k,
                            az::AzCount::new(),
                            &params,
                            c,
                            &mut az::ExplicitTest,
                        );
                    });
                    check(
                        "az",
                        d,
                        march::<Composed<$s, AarsethZare<FieldAz>>, $r>(&ic, &key, true),
                    );
                }
            }
        }};
    }
    macro_rules! steppers {
        ($r:ty, $ic:expr, $key:expr) => {{
            both!($r, Kdk, "kdk", $ic, $key);
            both!($r, Yoshida4, "yoshida4", $ic, $key);
            both!($r, Yoshida6, "yoshida6", $ic, $key);
            both!($r, Rk4, "rk4", $ic, $key);
        }};
    }
    for s in starts
        .iter()
        .filter(|s| s.name == "eight" || s.name == "latent_collision")
    {
        steppers!(f32, narrow(&s.ic), key32(10.0));
        steppers!(f64, s.ic, key64(10.0));
    }
}

#[test]
fn direct_marches_land_where_the_wrapper_does() {
    direct_matches(Family::Heggie, false);
}

negative_control!(
    direct_marches_land_where_the_wrapper_does,
    "Heggie's direct march with `η` one ULP off lands elsewhere",
    expected = "heggie_eq22×kdk: the direct march lands elsewhere",
    direct_matches(Family::Heggie, true)
);

#[test]
fn direct_logh_lands_where_the_wrapper_does() {
    direct_matches(Family::LogH, false);
}

negative_control!(
    direct_logh_lands_where_the_wrapper_does,
    "logH's direct march with `η` one ULP off lands elsewhere",
    expected = "logh×kdk: the direct march lands elsewhere",
    direct_matches(Family::LogH, true)
);

#[test]
fn direct_az_lands_where_the_wrapper_does() {
    direct_matches(Family::Az, false);
}

negative_control!(
    direct_az_lands_where_the_wrapper_does,
    "Aarseth–Zare's direct march with `η` one ULP off lands elsewhere",
    expected = "az×kdk: the direct march lands elsewhere",
    direct_matches(Family::Az, true)
);

// ── Guard 3: the one loop against the wrapper ─────────────────────────────────────────────────────────────────────

/// How one run's two marches compare.
#[derive(Debug, PartialEq)]
enum Compared {
    /// Every boundary and every word the design does not move are the wrapper's.
    Held,
    /// An interval hit the step cap (`budget_bits` bit 31); the wrapper's boundaries are the first of the loop's where
    /// the wrapper's march ran its budget out.
    Capped,
}

/// `s`'s words with the fields guard 3 lets move masked (docs/design/principia_one_march.md, "Guards", 3): under every
/// pair the Welford co-moments and the event ticks' readers; under `none` `θ̃` and its hold and the escape registers and
/// label, which move to landings; under a regulariser the ticks, the closure registers and the departed bit (read per
/// step), `saturated` (the substep law is `none`'s alone) and bit 31.
fn masked<R: PinReal>(s: &SimStateBaseOf<R>, none: bool) -> String {
    use kernel::payload::{
        set_departed, set_detail, set_interval_capped, set_saturated, set_state,
    };
    let zero = R::default();
    let m = if none {
        SimStateBaseOf {
            mean_y: zero,
            C_ty: zero,
            theta: zero,
            _reserved: 0,
            _nhat_lag_0: zero,
            _nhat_lag_1: zero,
            _nhat_lag_2: zero,
            packed_a: set_detail(set_state(s.packed_a, 0), 0),
            ..*s
        }
    } else {
        SimStateBaseOf {
            mean_y: zero,
            C_ty: zero,
            times: 0,
            closure_min: zero,
            closure_step: 0,
            packed_a: set_saturated(set_departed(s.packed_a, false), false),
            budget_bits: set_interval_capped(s.budget_bits, false),
            ..*s
        }
    };
    words(&m)
}

/// The words that differ between `a` and `b`, by position in [`words`]' order.
fn differing(a: &str, b: &str) -> Vec<usize> {
    a.split(' ')
        .zip(b.split(' '))
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect()
}

/// Guard 3 on one run: the wrapper's march `w` and the one loop's `one`. A capped run may move from its capped
/// interval on; every pinned cap hit is in the run's last interval, so the wrapper's boundaries begin the loop's.
fn compare<R: PinReal>(none: bool, w: &Run<R>, one: &Run<R>) -> Result<Compared, String> {
    if interval_capped(one.out.budget_bits) {
        if !one.each.starts_with(&w.each) {
            return Err(format!(
                "a capped run moved before the cap: the wrapper's {} boundaries are not the loop's first",
                w.count
            ));
        }
        return Ok(Compared::Capped);
    }
    if (w.count, w.boundaries) != (one.count, one.boundaries) {
        let first = (0..w.each.len().max(one.each.len()))
            .find(|&i| w.each.get(i) != one.each.get(i))
            .map_or(0, |i| i + 1);
        return Err(format!(
            "the boundaries moved: {} against {}, the first that differs {first}",
            w.count, one.count
        ));
    }
    let (a, b) = (masked(&w.out, none), masked(&one.out, none));
    if a != b {
        return Err(format!(
            "a word off guard 3's list moved, at {:?}:\nwrapper: {a}\n   loop: {b}",
            differing(&a, &b)
        ));
    }
    Ok(Compared::Held)
}

/// Every pinned run's two marches under guard 3; `nudge` moves the loop's start one ULP, a control.
fn guard_three(nudge: bool) {
    let text = stored();
    let starts = stored_starts(&text);
    let all = specs(starts.len());
    let pool = engine::pool::shared().expect("the CPU pool");
    let results = pool
        .map(
            all.len(),
            |i| -> Result<(String, Result<Compared, String>), ()> {
                let spec = &all[i];
                let pair = &PAIRS[spec.pair];
                let none = pair.choice == Choice::None;
                let mut ic = starts[spec.start].ic;
                let result = if spec.f64 {
                    let (w, mut one) = (pair.both64)(&ic, &key64(spec.horizon));
                    if nudge {
                        ic.p[2][0] = f64::from_bits(ic.p[2][0].to_bits() + 1);
                        one = (pair.both64)(&ic, &key64(spec.horizon)).1;
                    }
                    compare(none, &w, &one)
                } else {
                    let ic32 = narrow(&ic);
                    let (w, mut one) = (pair.both32)(&ic32, &key32(spec.horizon));
                    if nudge {
                        let mut moved = ic32;
                        moved.p[2][0] = f32::from_bits(moved.p[2][0].to_bits() + 1);
                        one = (pair.both32)(&moved, &key32(spec.horizon)).1;
                    }
                    compare(none, &w, &one)
                };
                Ok((head(&starts, spec), result))
            },
        )
        .expect("the marches");
    let capped: Vec<&str> = results
        .iter()
        .filter(|(_, r)| r == &Ok(Compared::Capped))
        .map(|(h, _)| h.as_str())
        .collect();
    eprintln!(
        "guard 3: {} of {} runs hit the interval cap: {capped:?}",
        capped.len(),
        results.len()
    );
    let failed: Vec<String> = results
        .iter()
        .filter_map(|(h, r)| r.as_ref().err().map(|e| format!("{h}: {e}")))
        .collect();
    assert!(
        failed.is_empty(),
        "guard 3 fails on {} runs; the first:\n{}",
        failed.len(),
        failed.first().map_or("", String::as_str)
    );
}

#[test]
fn guard_three_holds_against_the_wrapper() {
    guard_three(false);
}

negative_control!(
    guard_three_holds_against_the_wrapper,
    "the loop's start one ULP off moves a boundary",
    expected = "guard 3 fails on",
    guard_three(true)
);

// ── Guard 4: the swap ─────────────────────────────────────────────────────────────────────────────────────────────

/// The wrapper's cadence with the one loop's per-step shape checked on the way through: every step the cadence follows
/// is told its tick ([`Cadence::clock`]) before the next, and the landings are sampled in order, `1, 2, …`. A march
/// that runs a pair down a path of its own calls the cadence without the loop's ticks.
struct Probe<C> {
    inner: C,
    /// A step followed with no tick after it yet.
    open: bool,
    landings: u32,
    error: Option<String>,
}

impl<R, C: Cadence<R>> Cadence<R> for Probe<C> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        if self.open && self.error.is_none() {
            self.error = Some("a step the cadence followed was given no tick".into());
        }
        self.open = true;
        self.inner.after_step(state, geom);
    }
    fn clock(&mut self, completed: u32) {
        self.open = false;
        self.inner.clock(completed);
    }
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        self.landings += 1;
        if index != self.landings && self.error.is_none() {
            self.error = Some(format!("landing {} was sampled as {index}", self.landings));
        }
        self.inner.sample(state, index, quantum);
    }
    fn done(&self) -> bool {
        self.inner.done()
    }
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }
    fn regularised_drift(&mut self, drift: R) {
        self.inner.regularised_drift(drift);
    }
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        self.inner.bucket_d2(r)
    }
    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }
    fn failure(&self) -> Fired {
        self.inner.failure()
    }
}

/// The pair `G × S` marched by the one loop from `ic` to `T = 1` under the probe: its first breach, if any.
fn probe<G: Regulariser, S: Stepper>(ic: &Ic<f64>) -> Result<(), String> {
    let key = key64(1.0);
    let cadence = Probe {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius),
        open: false,
        landings: 0,
        error: None,
    };
    let u = LoopUniforms::defaults(&key.loop_values);
    let (_, probe) = one_loop::<G, S, f64, _, ()>(
        ic,
        &u,
        cadence,
        &mut (),
        &mut Carried::unregistered(),
        u32::MAX,
        u32::MAX,
    );
    match probe.error {
        Some(e) => Err(e),
        None if probe.landings == 0 => Err("no landing was sampled".into()),
        None => Ok(()),
    }
}

/// Heggie at the survey's values run down a path of its own: its seam `ADVANCE` over the interval's macro-steps, not
/// the regulariser box's skeleton. The swap test's control.
struct OwnPath;

impl Regulariser for OwnPath {
    fn advance_interval<
        S: Stepper,
        R: WrapperReal,
        C: Cadence<R>,
        W: StepWatch<R>,
        M: CoMarch<R>,
    >(
        carried: &mut Carried<R>,
        _substep: &mut kernel::driver::substep::SubstepState,
        state: &State<R>,
        k: u32,
        u: &LoopUniforms<R>,
        _ticks: &kernel::driver::ticks::Ticks<R>,
        cadence: &mut C,
        _watch: &mut W,
        _co: &mut M,
    ) -> Interval<R> {
        use kernel::driver::advance::{AdvanceParams, Reached};
        use kernel::regularisation::Regularisation;
        let params = AdvanceParams {
            dt_macro: u.tick,
            n_sub: 1,
        };
        let (out, reached) = <Heggie<FieldValues> as Regularisation>::advance_carrying::<S, R, C>(
            state,
            &Geom::new(&state.m, &state.r),
            k * u.blocks,
            (k + 1) * u.blocks,
            &params,
            cadence,
            carried,
        );
        Interval {
            image: out.state,
            seen: out.state,
            landed: reached == Reached::Target,
            end: reached != Reached::Target,
            failed: reached == Reached::NonFinite,
            exhausted: reached == Reached::Exhausted,
            capped: false,
            steps: out.substeps,
            accepted: out.substeps,
            stop: 0,
        }
    }
}

/// Every pair runs through the one loop: each pair's march, from the figure-eight, keeps the loop's per-step tick and
/// its landings in order. `own` adds a pair with a path of its own, the control.
fn swap(own: bool) {
    let eight = validation::drift::figure_eight().ic;
    let mut failed: Vec<String> = PAIRS
        .iter()
        .filter_map(|p| (p.probe)(&eight).err().map(|e| format!("{}: {e}", p.name)))
        .collect();
    if own {
        if let Err(e) = probe::<OwnPath, Rk4>(&eight) {
            failed.push(format!("own path: {e}"));
        }
    }
    assert!(
        failed.is_empty(),
        "a pair does not run through the one loop: {failed:?}"
    );
}

#[test]
fn every_pair_runs_through_the_one_loop() {
    swap(false);
}

negative_control!(
    every_pair_runs_through_the_one_loop,
    "a pair marched down its own path, Heggie's seam ADVANCE, gives its steps no tick",
    expected = "a pair does not run through the one loop",
    swap(true)
);

// ── The interval cap ──────────────────────────────────────────────────────────────────────────────────────────────

/// Every interval of a march: the most steps one took, and the capped intervals that neither landed nor ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Widest {
    steps: u32,
    unlanded: u32,
}

thread_local! {
    static WIDEST: std::cell::Cell<Widest> = const { std::cell::Cell::new(Widest { steps: 0, unlanded: 0 }) };
}

/// `G`'s interval, its steps and landing recorded in [`WIDEST`].
struct Watched<G>(std::marker::PhantomData<G>);

impl<G: Regulariser> Regulariser for Watched<G> {
    fn advance_interval<
        S: Stepper,
        R: WrapperReal,
        C: Cadence<R>,
        W: StepWatch<R>,
        M: CoMarch<R>,
    >(
        carried: &mut Carried<R>,
        substep: &mut kernel::driver::substep::SubstepState,
        state: &State<R>,
        k: u32,
        u: &LoopUniforms<R>,
        ticks: &kernel::driver::ticks::Ticks<R>,
        cadence: &mut C,
        watch: &mut W,
        co: &mut M,
    ) -> Interval<R> {
        let out = G::advance_interval::<S, R, C, W, M>(
            carried, substep, state, k, u, ticks, cadence, watch, co,
        );
        WIDEST.with(|w| {
            let mut v = w.get();
            v.steps = v.steps.max(out.steps);
            v.unlanded += u32::from(out.capped && !out.landed && !out.end);
            w.set(v);
        });
        out
    }
}

/// `G × S` marched by the one loop from `ic` under `key`, the interval cap at `cap`: its widest interval.
fn widest<G: Regulariser, S: Stepper, R: PinReal>(ic: &Ic<R>, key: &Key<R>, cap: u32) -> Widest {
    let mut u = LoopUniforms::defaults(&key.loop_values);
    u.interval_cap = cap;
    let cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
        .stopping_on_escape(key.stop_on_escape);
    WIDEST.with(|w| w.set(Widest::default()));
    let _ = one_loop::<Watched<G>, S, R, _, ()>(
        ic,
        &u,
        cadence,
        &mut (),
        &mut Carried::unregistered(),
        u32::MAX,
        u32::MAX,
    );
    WIDEST.with(std::cell::Cell::get)
}

/// The overshooting chart's caps: each falls inside an interval's retakes, which start at step one.
const RETAKE_CAPS: [u32; 3] = [1, 2, 3];

/// Every pinned run's intervals at each `(cap, limit)` of `caps`: none takes more than `limit` steps, and every capped
/// interval lands or ends the march. With `over`, only the `heggie_eq20×kdk` runs, through [`Overshoot`], the cap
/// cutting its retakes short as `over` says.
fn capped_intervals_land(caps: &[(u32, u32)], over: Option<bool>) {
    let text = stored();
    let starts = stored_starts(&text);
    let eq20 = PAIRS
        .iter()
        .position(|p| p.name == "heggie_eq20×kdk")
        .expect("the pair");
    let all: Vec<(Spec, u32, u32)> = specs(starts.len())
        .into_iter()
        .filter(|s| over.is_none() || s.pair == eq20)
        .flat_map(|s| caps.iter().map(move |&(c, l)| (s, c, l)))
        .collect();
    let pool = engine::pool::shared().expect("the CPU pool");
    let results = pool
        .map(all.len(), |i| -> Result<(String, u32, u32, Widest), ()> {
            let (spec, cap, limit) = all[i];
            let pair = &PAIRS[spec.pair];
            let ic = starts[spec.start].ic;
            let (k64, k32) = (key64(spec.horizon), key32(spec.horizon));
            let ic32 = narrow(&ic);
            let w = match (spec.f64, over) {
                (true, None) => (pair.widest64)(&ic, &k64, cap),
                (false, None) => (pair.widest32)(&ic32, &k32, cap),
                (true, Some(true)) => widest::<Overshoot<true>, Kdk, f64>(&ic, &k64, cap),
                (false, Some(true)) => widest::<Overshoot<true>, Kdk, f32>(&ic32, &k32, cap),
                (true, Some(false)) => widest::<Overshoot<false>, Kdk, f64>(&ic, &k64, cap),
                (false, Some(false)) => widest::<Overshoot<false>, Kdk, f32>(&ic32, &k32, cap),
            };
            Ok((head(&starts, &spec), cap, limit, w))
        })
        .expect("the marches");
    let at_limit = results.iter().filter(|(_, _, l, w)| w.steps == *l).count();
    eprintln!(
        "{} marches over {} caps: {at_limit} with an interval at its limit",
        results.len(),
        caps.len()
    );
    let failed: Vec<String> = results
        .iter()
        .filter(|(_, _, limit, w)| w.steps > *limit || w.unlanded > 0)
        .map(|(h, cap, _, w)| format!("{h} at cap {cap}: {w:?}"))
        .collect();
    assert!(
        failed.is_empty(),
        "an interval ran past the cap on {} marches: {:?}",
        failed.len(),
        &failed[..failed.len().min(8)]
    );
}

/// The overshooting chart's caps, each with its bound: the cap and the one forced step.
fn retake_caps() -> Vec<(u32, u32)> {
    RETAKE_CAPS.iter().map(|&c| (c, c + 1)).collect()
}

#[test]
fn capped_intervals_land_at_the_cap() {
    let cap = kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS;
    capped_intervals_land(&[(cap, cap + 1)], None);
    capped_intervals_land(&retake_caps(), Some(true));
}

negative_control!(
    capped_intervals_land_at_the_cap,
    "with no cap, a march that cannot land runs one interval until its budget ends it",
    expected = "an interval ran past the cap",
    capped_intervals_land(
        &[(
            u32::MAX,
            kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS + 1
        )],
        None
    )
);

mod capped_intervals_retakes {
    use super::*;

    negative_control!(
        capped_intervals_land_at_the_cap,
        "the cap checked only between steps, a landing's retakes run past it",
        expected = "an interval ran past the cap",
        capped_intervals_land(&retake_caps(), Some(false))
    );
}

// ── A stalled landing lands ───────────────────────────────────────────────────────────────────────────────────────

/// Heggie Eq. 20's chart at the survey's values, the stalled landing on or off.
type StallLanding<const LANDS: bool> = Eq20As<false, false, true, LANDS>;

/// Every pinned start marched by Yoshida-4 under Heggie's Eq. 20 to each horizon, at f32 and f64, through
/// [`StallLanding`]: the runs some interval of which hit the cap.
fn yoshida4_capped<const LANDS: bool>() -> Vec<String> {
    let starts = stored_starts(&stored());
    let mut capped = Vec::new();
    for s in &starts {
        for t in HORIZONS {
            let wide =
                march::<Composed<Yoshida4, StallLanding<LANDS>>, f64>(&s.ic, &key64(t), true);
            let single = march::<Composed<Yoshida4, StallLanding<LANDS>>, f32>(
                &narrow(&s.ic),
                &key32(t),
                true,
            );
            for (bits, width) in [
                (wide.out.budget_bits, "f64"),
                (single.out.budget_bits, "f32"),
            ] {
                if interval_capped(bits) {
                    capped.push(format!("{} T{t} {width}", s.name));
                }
            }
        }
    }
    capped
}

/// Panics unless no run of [`yoshida4_capped`] hit the cap.
fn check_no_stall<const LANDS: bool>() {
    let capped = yoshida4_capped::<LANDS>();
    assert!(
        capped.is_empty(),
        "Yoshida-4 under Heggie spun an interval to the cap on {} runs: {capped:?}",
        capped.len()
    );
}

/// Yoshida-4's sub-steps each add to the clock, so a step sized to the clock's last ulp can round back to where it began.
/// Such a step lands (`kernel::regularisation::az::stalled`) rather than being taken again until the cap forces it.
/// Criterion, fixed before the run: no Yoshida-4 run under Heggie Eq. 20 from the pinned starts, at either horizon and
/// either width, hits the interval cap.
#[test]
fn stalled_landings_land() {
    check_no_stall::<true>();
}

negative_control!(
    stalled_landings_land,
    "a stalled landing left to spin until the cap forces it",
    expected = "spun an interval to the cap",
    check_no_stall::<false>()
);

// ── A dispatch's work counts every call ───────────────────────────────────────────────────────────────────────────

/// The most work one survey thread may do in one dispatch, its last interval too: half a second at the costliest unit
/// estimated (about 6.6 µs, Heggie on an RTX 2080 SUPER), a quarter of the 2 s a Windows driver allows.
const ONE_SHOT_WORK: u64 = 75_000;

/// The pair tests' dispatches of every pinned start at f32 to `T = 1` by the survey's lane of Yoshida-4 under
/// [`StallLanding`]: per start, its name and the most work one dispatch did, each call, retakes too, at Heggie ×
/// Yoshida-4's cost. With `OLD` false the dispatches are rounds of the register's chunk
/// (`engine::flat_grid::Chunk::MARCH`, what `Survey::march` dispatches); with `OLD` true they are the one dispatch an
/// older count chose: the march to the deepest landing at which its accepted steps, spread evenly over the landings
/// it completed, came to at most 16384, the whole march where they all did. That count is checked to have let the
/// dispatch through.
fn dispatch_work<const LANDS: bool, const OLD: bool>() -> Vec<(String, u64)> {
    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::flat_grid::{cpu_rounds, survey_uniforms, Chunk, CpuSurvey, Slots};
    use kernel::stage::survey::{load_mark, load_state, mark_words, pair_lane, state_words};
    let pair = Integrator {
        regularisation: Regularisation::Heggie,
        stepper: Stepper::Yoshida4,
    };
    let unit = u64::from(engine::field::call_work(pair));
    let lane = pair_lane::<Composed<Yoshida4, StallLanding<LANDS>>>;
    let starts = stored_starts(&stored());
    let calls = |b: &CpuSurvey, s: usize| {
        let carried = load_mark(&b.marks, s * mark_words()).carried.steps;
        u64::from(carried.max(load_state(&b.states, s * state_words()).total_substeps))
    };
    let key = uniforms_for(&sim(1.0)).expect("the f32 march key");
    let th = &key.loop_values.thresholds;
    let mut slots = Slots::with_capacity(starts.len());
    for s in &starts {
        slots.push(
            &narrow(&s.ic),
            None,
            key.radius,
            key.loop_values.horizon_steps,
        );
    }
    let u = survey_uniforms(&key, slots.len() as u32).expect("the uniform");
    let mut most = vec![0u64; starts.len()];
    if OLD {
        let budget = u64::from(kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS);
        let (whole, _) = cpu_rounds(lane, &u, th, &slots, |_, _| true);
        let ticks =
            kernel::driver::ticks::Ticks::new(delta_sync::<f32>(), key.loop_values.dt_macro);
        for (s, w) in most.iter_mut().enumerate() {
            let st = load_state(&whole.states, s * state_words());
            let done = u64::from(ticks.landings(kernel::payload::tm_t_end_step(st.times)));
            let accepted = u64::from(st.total_substeps);
            let projected = |k: u64| (accepted * k).div_ceil(done.max(1));
            let stop = if accepted <= budget {
                u32::MAX
            } else {
                (1..done)
                    .rev()
                    .find(|&k| projected(k) <= budget)
                    .unwrap_or(1) as u32
            };
            assert!(
                stop == u32::MAX || projected(u64::from(stop)) <= budget,
                "{}: the older count refused its own dispatch",
                starts[s].name
            );
            let (b, _) = cpu_rounds(lane, &u.chunked(stop, u32::MAX), th, &slots, |_, _| false);
            *w = calls(&b, s) * unit;
        }
    } else {
        let mut last = vec![0u64; starts.len()];
        let mut note = |b: &CpuSurvey| {
            for s in 0..starts.len() {
                let now = calls(b, s);
                most[s] = most[s].max((now - last[s]) * unit);
                last[s] = now;
            }
        };
        let (b, _) = cpu_rounds(
            lane,
            &Chunk::MARCH.applied_to(u, pair),
            th,
            &slots,
            |_, b| {
                note(b);
                true
            },
        );
        note(&b);
    }
    starts.iter().map(|s| s.name.clone()).zip(most).collect()
}

/// Panics unless every dispatch of [`dispatch_work`] does at most [`ONE_SHOT_WORK`].
fn check_dispatch_work<const LANDS: bool, const OLD: bool>() {
    let runs = dispatch_work::<LANDS, OLD>();
    eprintln!("the most work of one dispatch per start: {runs:?}");
    let over: Vec<_> = runs.iter().filter(|r| r.1 > ONE_SHOT_WORK).collect();
    assert!(
        over.is_empty(),
        "Yoshida-4 under Heggie: a dispatch over the one-shot work of {ONE_SHOT_WORK} on {} starts: {over:?}",
        over.len()
    );
}

/// The pair tests' dispatches of Yoshida-4 under Heggie (`flat_grid_gpu`'s, to `T = 1`), in the register's chunk, each
/// do at most [`ONE_SHOT_WORK`] units of work, every call and retake counted at the pair's cost. Criterion, fixed
/// before the run: every pinned start at f32. The control is the march and the count as they were: the stalled landing
/// left to spin, and the one dispatch an older count of accepted steps chose and let through. Both are needed: with the
/// landing fixed, the older count's dispatch here does 65 231 units, under the budget, so the count alone is guarded by
/// `field::dispatch_bound` and `flat_grid_gpu`'s budget tests, whose controls count the chunk in calls.
#[test]
fn dispatch_work_counts_every_call() {
    check_dispatch_work::<true, false>();
}

negative_control!(
    dispatch_work_counts_every_call,
    "a stalled landing left to spin, dispatched as the older count of accepted steps chose",
    expected = "a dispatch over the one-shot work",
    check_dispatch_work::<false, true>()
);

// ── The forced landing never leaps ────────────────────────────────────────────────────────────────────────────────

/// Heggie Eq. 20's chart, with `LEAP` its reach check broken (the rule's own step always reports the boundary within
/// reach, so a capped interval steps to the boundary in one, however far it is), with `OVER` every unforced step a
/// thousand times the rule's (so an interval's first step overshoots its boundary and the secant starts at once), with
/// `STOPS` false the cap left out of a landing's retakes, and with `LANDS` false a stalled landing left to spin.
struct Eq20As<const LEAP: bool, const OVER: bool, const STOPS: bool, const LANDS: bool = true>;

/// The leaping chart, the control of `capped_runs_never_leap`.
type Leap = Eq20As<true, false, true>;

/// The chart whose every interval starts its retakes at step one, so a cap of 1 falls inside them.
type Overshoot<const STOPS: bool> = Eq20As<false, true, STOPS>;

type Eq20 = Heggie<Eq20Values>;

impl<R: AzReal, const LEAP: bool, const OVER: bool, const STOPS: bool, const LANDS: bool> Chart<R>
    for Eq20As<LEAP, OVER, STOPS, LANDS>
{
    type System = <Eq20 as Chart<R>>::System;
    type Q = <Eq20 as Chart<R>>::Q;
    type P = <Eq20 as Chart<R>>::P;
    type Params = <Eq20 as Chart<R>>::Params;
    const CAP_STOPS_RETAKES: bool = STOPS;
    const LANDS_STALLED: bool = LANDS;

    fn params(delta_sync: R, eta: R) -> Self::Params {
        <Eq20 as Chart<R>>::params(delta_sync, eta)
    }
    fn rule(p: &Self::Params) -> Rule<R> {
        <Eq20 as Chart<R>>::rule(p)
    }
    fn enter(
        carried: &mut Carried<R>,
        state: &State<R>,
        k: u32,
        p: &Self::Params,
    ) -> (Self::System, Self::Q, Self::P) {
        <Eq20 as Chart<R>>::enter(carried, state, k, p)
    }
    fn entry(sys: &Self::System, q: &Self::Q, p: &Self::P, params: &Self::Params) -> (R, bool) {
        <Eq20 as Chart<R>>::entry(sys, q, p, params)
    }
    fn size(
        sys: &Self::System,
        q: &Self::Q,
        p: &Self::P,
        entry: R,
        params: &Self::Params,
        forced: bool,
    ) -> (R, bool, bool, bool) {
        let (h, floored, cap_hit, reaches) =
            <Eq20 as Chart<R>>::size(sys, q, p, entry, params, forced);
        let h = if OVER && !forced {
            h * R::count(1000)
        } else {
            h
        };
        (h, floored, cap_hit, LEAP || reaches)
    }
    fn step<S: Stepper>(sys: &Self::System, q: &Self::Q, p: &Self::P, h: R) -> (Self::Q, Self::P) {
        <Eq20 as Chart<R>>::step::<S>(sys, q, p, h)
    }
    fn clock(q: &Self::Q) -> R {
        <Eq20 as Chart<R>>::clock(q)
    }
    fn finite(q: &Self::Q, p: &Self::P) -> bool {
        <Eq20 as Chart<R>>::finite(q, p)
    }
    fn has_nan(q: &Self::Q, p: &Self::P) -> bool {
        <Eq20 as Chart<R>>::has_nan(q, p)
    }
    fn drift(sys: &Self::System, q: &Self::Q, p: &Self::P, carried: &Carried<R>) -> R {
        <Eq20 as Chart<R>>::drift(sys, q, p, carried)
    }
    fn image(sys: &Self::System, q: &Self::Q, p: &Self::P) -> State<R> {
        <Eq20 as Chart<R>>::image(sys, q, p)
    }
    fn leave(carried: &mut Carried<R>, sys: &Self::System, q: &Self::Q, p: &Self::P, steps: u32) {
        <Eq20 as Chart<R>>::leave(carried, sys, q, p, steps);
    }
}

impl<const LEAP: bool, const OVER: bool, const STOPS: bool, const LANDS: bool> Regulariser
    for Eq20As<LEAP, OVER, STOPS, LANDS>
{
    fn advance_interval<
        S: Stepper,
        R: WrapperReal,
        C: Cadence<R>,
        W: StepWatch<R>,
        M: CoMarch<R>,
    >(
        carried: &mut Carried<R>,
        _substep: &mut kernel::driver::substep::SubstepState,
        state: &State<R>,
        k: u32,
        u: &LoopUniforms<R>,
        ticks: &kernel::driver::ticks::Ticks<R>,
        cadence: &mut C,
        watch: &mut W,
        _co: &mut M,
    ) -> Interval<R> {
        skeleton::<Self, S, R, C, W>(carried, state, k, u, ticks, cadence, watch)
    }
}

/// How a run ended: its label, detail, `t_end_step` and budget bits.
fn ending<R: PayloadReal>(s: &SimStateBaseOf<R>) -> (u32, u32, u32, bool, bool) {
    (
        sd_state(s.packed_a),
        sd_detail(s.packed_a),
        tm_t_end_step(s.times),
        bb_budget_exhausted(s.budget_bits),
        interval_capped(s.budget_bits),
    )
}

/// Every pinned run that hits the interval cap where the wrapper's march did not end by its budget: the loop ends with
/// the wrapper's label and detail, or exhausted at the cap and `running` (exhaustion is undetermined), never in an
/// outcome the wrapper does not reach. With `leap`, `heggie_eq20×kdk` runs through [`Leap`]; with
/// `escape_over_exhausted`, the loop's runs are written as [`Key::escape_over_exhausted`] says.
fn capped_runs_never_leap(leap: bool, escape_over_exhausted: bool) {
    let text = stored();
    let starts = stored_starts(&text);
    let all = specs(starts.len());
    let leaping = PAIRS
        .iter()
        .position(|p| p.name == "heggie_eq20×kdk")
        .expect("the leaping pair");
    let pool = engine::pool::shared().expect("the CPU pool");
    type Ending = (u32, u32, u32, bool, bool);
    let results = pool
        .map(all.len(), |i| -> Result<(String, Ending, Ending), ()> {
            let spec = &all[i];
            let pair = &PAIRS[spec.pair];
            let ic = starts[spec.start].ic;
            let swap = leap && spec.pair == leaping;
            let (w, one) = if spec.f64 {
                let key = Key {
                    escape_over_exhausted,
                    ..key64(spec.horizon)
                };
                let (w, one) = (pair.both64)(&ic, &key);
                let one = if swap {
                    march::<Composed<Kdk, Leap>, f64>(&ic, &key, true)
                } else {
                    one
                };
                (ending(&w.out), ending(&one.out))
            } else {
                let ic = narrow(&ic);
                let key = Key {
                    escape_over_exhausted,
                    ..key32(spec.horizon)
                };
                let (w, one) = (pair.both32)(&ic, &key);
                let one = if swap {
                    march::<Composed<Kdk, Leap>, f32>(&ic, &key, true)
                } else {
                    one
                };
                (ending(&w.out), ending(&one.out))
            };
            Ok((head(&starts, spec), w, one))
        })
        .expect("the marches");
    let mut checked = 0;
    let mut failed = Vec::new();
    for (h, w, one) in &results {
        if !one.4 || w.3 {
            continue;
        }
        checked += 1;
        eprintln!("capped, the wrapper not exhausted: {h}: wrapper {w:?}, loop {one:?}");
        let same = (one.0, one.1) == (w.0, w.1);
        if !(same || (one.3 && one.0 == STATE_RUNNING)) {
            failed.push(format!(
                "{h}: the wrapper ends {}/{} at tick {}, the loop {}/{} at tick {}",
                w.0, w.1, w.2, one.0, one.1, one.2
            ));
        }
    }
    assert!(checked > 0, "no capped run the wrapper did not exhaust");
    assert!(
        failed.is_empty(),
        "a capped run ends in an outcome the wrapper does not reach: {failed:?}"
    );
}

#[test]
fn capped_runs_never_leap_to_the_boundary() {
    capped_runs_never_leap(false, false);
}

negative_control!(
    capped_runs_never_leap_to_the_boundary,
    "a capped interval that steps to the boundary in one, however far",
    expected = "an outcome the wrapper does not reach",
    capped_runs_never_leap(true, false)
);

mod capped_runs_stay_running {
    use super::*;

    negative_control!(
        capped_runs_never_leap_to_the_boundary,
        "a pending escape written over an exhausted march's running",
        expected = "an outcome the wrapper does not reach",
        capped_runs_never_leap(false, true)
    );
}
