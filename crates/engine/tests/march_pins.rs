//! Today's march, pinned: for every regulariser × stepper pair the kernel marches (`none`, Aarseth–Zare, Heggie under
//! Eq. 20 and Eq. 22, logH in its logH and TTL modes, each × KDK, Yoshida-4, Yoshida-6 and RK4), at f32 and f64 on the
//! CPU, from a small fixed set of starts to `T = 1` and `T = 10`: the state `(r, p)` at every sync boundary (every
//! `Δ_sync = 1/8`), and the final `SimState` words with the outcome. The pin is a file, one line per run
//! (`tests/data/march_pins.txt`); set `BLESS_MARCH_PINS=1` to write it, which a change to a pin must justify.
//!
//! **What is marched.** The kernel wrapper (`kernel::driver::wrapper`), the march the GPU survey and its variants run,
//! at the sim key's defaults (`engine::first_slice::uniforms_for` at f32, `engine::precision::march_key` at f64): the
//! survey's step-control values (`FieldValues`, `FieldAz`, `FieldLogH`), with Eq. 20 and TTL as those values with only
//! the time transformation changed. The redesigned march (docs/design/principia_one_march.md) is held to these words at
//! the defaults; the functions that wrote them are not kept, so the file is the reference.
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
use kernel::driver::substep::Quantise;
use kernel::driver::wrapper::{
    integrate_detecting_to, integrate_owned_for, monitored, WrapperReal, WrapperUniforms,
};
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    sd_detail, sd_state, tm_t_end_step, PayloadReal, SimStateBaseOf, STATE_BOUNDED,
    STATE_COLLISION, STATE_ESCAPE,
};
use kernel::regularisation::az::{AarsethZare, AzReal};
use kernel::regularisation::heggie::{Heggie, HgConfig, HgParams};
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
    }
}

fn key64(t: f64) -> Key<f64> {
    let k = engine::precision::march_key(&sim(t)).expect("the f64 march key");
    Key {
        loop_values: k.loop_values,
        radius: k.radius,
        stop_on_escape: k.stop_on_escape,
    }
}

/// One pinned run: its final `SimState` and its boundaries.
struct Run<R: PayloadReal> {
    out: SimStateBaseOf<R>,
    boundaries: u64,
    each: Vec<u32>,
    count: u32,
}

/// The march of `ic` by `A` to the horizon, the boundaries captured; `forward_sample` off only in a control.
fn march<A: Advance, R: PinReal>(ic: &Ic<R>, key: &Key<R>, forward_sample: bool) -> Run<R> {
    let every = if A::OWN_SAMPLING {
        1
    } else {
        // `dt_macro` is the f32 0.001 at either width, so the ratio is 125 only to f32's precision.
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

fn line<A: Advance, R: PinReal>(ic: &Ic<R>, key: &Key<R>) -> String {
    body(&march::<A, R>(ic, key, true))
}

/// Every pair: its name, its regularisation, the stepper it composes (its type's name) and its runs at f32 and at f64.
struct Pair {
    name: &'static str,
    choice: Choice,
    stepper: fn() -> &'static str,
    f32: Run32,
    f64: Run64,
}

macro_rules! pairs {
    ($($name:literal, $choice:expr, $stepper:ty, $reg:ty;)*) => {
        &[$(Pair {
            name: $name,
            choice: $choice,
            stepper: std::any::type_name::<$stepper>,
            f32: line::<Composed<$stepper, $reg>, f32>,
            f64: line::<Composed<$stepper, $reg>, f64>,
        }),*]
    };
}

const PAIRS: &[Pair] = pairs! {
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
fn check_every_pair(pairs: &[&Pair]) {
    assert_eq!(pairs.len(), Choice::ALL.len() * STEPPERS, "pairs pinned");
}

/// Every regularisation row of `Choice::ALL` composes each production stepper exactly once in `pairs`: with
/// [`check_every_pair`]'s count, no pair is pinned twice and none is missing.
fn check_each_stepper_once(pairs: &[&Pair]) {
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

fn all_pairs() -> Vec<&'static Pair> {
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

/// The capture is the wrapper's cadence and nothing else: every pair's final words under it are the survey march's
/// (`integrate_detecting_to` with the wrapper's own cadence), bit for bit, at both widths.
fn transparent(forward_sample: bool) {
    let eight = validation::drift::figure_eight().ic;
    macro_rules! check {
        ($($occupant:ty),*) => {$({
            let k = key32(1.0);
            let ic = narrow(&eight);
            let ours = march::<$occupant, f32>(&ic, &k, forward_sample).out;
            let theirs = integrate_detecting_to::<$occupant, f32>(
                &ic, &k.loop_values, k.radius, k.loop_values.horizon_steps, k.stop_on_escape,
            );
            assert_eq!(words(&ours), words(&theirs), "the capture changed the march");
            let k = key64(1.0);
            let ours = march::<$occupant, f64>(&eight, &k, forward_sample).out;
            let theirs = integrate_detecting_to::<$occupant, f64>(
                &eight, &k.loop_values, k.radius, k.loop_values.horizon_steps, k.stop_on_escape,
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
) -> (u32, u64) {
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
    (capture.count, capture.boundaries.0)
}

/// The regularisation families with a direct march.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Heggie,
    LogH,
    Az,
}

/// Each of `family`'s direct marches lands on the boundaries the wrapper's march reports, bit for bit, under every
/// production stepper at both widths, from the figure-eight and the zero view's colliding start to `T = 10`: the
/// wrapper's idle macro-steps between boundaries leave the regularised march untouched, so the pins hold for the CPU
/// field's route (`Direct`) as for the GPU's. `nudge` runs the direct march with `η` one ULP off, a control.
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
            let check = |name: &str, d: (u32, u64), wrapper: Run<$r>| {
                assert_eq!(
                    d,
                    (wrapper.count, wrapper.boundaries),
                    "{name}×{}: the direct march lands elsewhere",
                    $sn
                );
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
