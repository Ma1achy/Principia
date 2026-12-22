//! GPU against CPU, structurally (parity contract § "Three kinds of agreement", kind (a); one_march § "Guards", guard 1):
//! one grid marched by three arms, GPU f32, CPU f32 and CPU f64, from the same f32 records. The CPU pair differs in
//! arithmetic alone, so what it disagrees on is chaos. This module holds the grid,
//! the CPU arms, the faults a control puts in the GPU's place, and the judge; the GPU's arm is the tests'
//! (`tests/gpu_kernel/three_arm_gpu.rs`).
//!
//! **The regular mask** is the samples whose label and detail the CPU f32 and f64 arms agree on and whose march hit the
//! interval step cap in no arm; for a quantity, those of them where every arm has the f64 arm's label and the CPU f32
//! arm agrees with it on the quantity too.
//!
//! **The noise arm** is the CPU f32 march again, from starts moved one ulp down. It builds the mask no more than the GPU
//! does, so the two are counted alike, but its floor is low: it repeats much of the CPU f32 arm's rounding, which did
//! build the mask. A CPU f32 march with bodies 0 and 1 swapped ([`Fault::BodiesSwapped`]), whose rounding is its own, flips
//! about three times as many labels on the mask under `none` × KDK, so on a grid of 128² or more that pair can go red with
//! nothing wrong.
//!
//! **The criteria.** Each counts samples, and allows what [`allowance`] makes of a floor
//! `c`: `k·c + 3√(k·c) + 3`. On the mask, `c` is the noise arm's own count.
//! - `label`: the label or detail is not the f64 arm's.
//! - `t_end`: more than one landing off.
//! - `substeps`: `total_substeps` more than 1% off.
//! - `i_max`: the stored level of `I_max` more than one level off.
//! - `histogram`, over every sample: a class's count, `|GPU − f64|`; `c` is `|f32 − f64|` for `k·c`, and the samples that
//!   changed into or out of the class between the CPU arms for the root, since a net gap can be 0 by luck where hundreds
//!   moved.
//! - `capped`, over every sample: the step cap's bit is not the CPU f32 arm's, so an arm can't leave the mask unseen.
//! - `boundary`, over every sample: boundary texels of one arm with none of the f64 arm's within `d` texels, and the
//!   reverse; `c` is the CPU f32 arm's.
//!
//! **Why an allowance on the mask, not zero.** The plan is unclear here: it asks for agreement on the mask, and a chaotic
//! sample whose CPU arms agree by luck is on the mask. Chose the noise arm's count as the floor because it is flips on the
//! mask too. Don't take the CPU arms' disagreements off the mask as the floor: they are several times what a second f32
//! march gets wrong on it, and the check then passes half the mask. A check whose allowance passes half its samples can't
//! fail on anything and is refused as vacuous.
//!
//! **What the faults reach.** `I_max` is the one stored word the march's moment of inertia reaches, so `i_max` is compared
//! for that fault. The `atan2(y, −0)` flip has no fault here: the survey decodes nothing, and its one `atan2`, `θ̃`'s
//! longitude, is the kernel's own, held on signed zeros by `engine`'s `arctan_gpu`. Nor have the landing retakes alone:
//! with the clamp on, a step sized to the boundary ends so near it that keeping it moves no compared word further than one
//! ulp does, so [`Fault::LandingOff`] turns the clamp off too, and `heggie_seam` holds the retakes. A sign swapped in a
//! momentum, or in a whole axis, is no fault on this view: it starts from rest, and a reflection is the same system.
//!
//! **Domain** (pitfalls §10): one view, two horizons, two pairs, the escape label live, on one machine's backend.

use std::fmt;

use engine::contract::sim_config::{Horizon, Integrator, Regularisation, SimConfig, Stepper};
use engine::field::Marcher;
use engine::first_slice::{narrow, uniforms_for, MarchKey, Quad};
use engine::flat_grid::{survey_uniforms, Slots};
use kernel::chart::Latent;
use kernel::chazy::{ChazyReal, ImaxLatch};
use kernel::decode::Ic;
use kernel::detect::label::Fired;
use kernel::driver::advance::Cadence;
use kernel::driver::cadence::{monitored, WrapperCadence};
use kernel::driver::carried::Carried;
use kernel::driver::march::{interval_capped, march, march_detecting, Pair, WrapperReal};
use kernel::driver::substep::Quantise;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::{CapabilityProfile, Geom, State, StepReal, Stepper as KernelStepper};
use kernel::payload::{
    sd_I_max, sd_detail, sd_is_finished, sd_state, set_I_max, tm_t_end_step, PayloadReal,
    SimStateBaseOf, STATE_COLLISION, STATE_ESCAPE,
};
use kernel::physics::force::combine;
use kernel::regularisation::az::AzReal;
use kernel::regularisation::form::Form;
use kernel::regularisation::heggie::{Heggie, HgConfig, HgParams};
use kernel::regularisation::{Composed, NoRegularisation};
use kernel::stage::survey::{
    load_state, march_record, read_record, record_words, state_words, FieldValues, SurveyOccupant,
};

/// `k`: how many times the CPU's own count is allowed (the module's note says which arm's).
pub const K: f64 = 3.0;

/// `d`: how far a boundary texel may sit from the f64 arm's, in texels of the grid.
pub const D: usize = 1;

/// The relative difference of `total_substeps` allowed on the mask.
pub const SUBSTEPS: f64 = 0.01;

/// How far past its allowance a control's fault is expected, fixed before the controls ran.
pub const MARGIN: f64 = 2.0;

/// The kernel's default pair, and the unregularised leapfrog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Occupant {
    /// Heggie × RK4.
    Default,
    /// `none` × KDK.
    NoneKdk,
}

/// One grid: the app's zero view, `n × n` samples, at the horizon `t` under `occupant`.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    /// The pair.
    pub occupant: Occupant,
    /// The horizon.
    pub t: f64,
    /// The samples across and up; a power of two, at least 8, so `n²` is a flat grid's count.
    pub n: usize,
}

impl Case {
    /// The pair as the sim key names it.
    pub fn integrator(&self) -> Integrator {
        match self.occupant {
            Occupant::Default => Integrator::default(),
            Occupant::NoneKdk => Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Kdk,
            },
        }
    }

    /// [`zero_view`] at the case's horizon and pair.
    pub fn sim(&self) -> SimConfig {
        SimConfig {
            integrator: self.integrator(),
            ..zero_view(self.t)
        }
    }

    /// What every arm's march reads from the sim key.
    pub fn key(&self) -> MarchKey {
        uniforms_for(&self.sim()).expect("the zero view's march key")
    }

    /// The records every arm marches, row by row from the bottom left, decoded by the field's own decode.
    pub fn records(&self) -> Slots {
        records_of(&self.sim(), self.n)
    }
}

/// The zero view to the horizon `t`: the latent chart's `z_α × z_β` over its default window, every other coordinate 0.
pub fn zero_view(t: f64) -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window: engine::contract::sim_config::Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(t),
        ..quad.sim_key()
    }
}

/// The f32 records of `sim`'s window at `n × n` samples, row by row from the bottom left.
pub fn records_of(sim: &SimConfig, n: usize) -> Slots {
    let key = uniforms_for(sim).expect("the march key");
    let marcher = Marcher::new(sim, [n, n], false).expect("the marcher");
    let mut slots = Slots::with_capacity(n * n);
    for i in 0..n * n {
        let d = marcher.decoded(i).expect("the decode");
        slots.push(
            &narrow(&d.ic),
            d.degenerate,
            key.radius,
            key.loop_values.horizon_steps,
        );
    }
    slots
}

/// What is compared of one sample's march.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    /// The label and its detail.
    pub class: (u32, u32),
    /// The end time in ticks.
    pub t_end: u32,
    /// The accepted steps.
    pub substeps: u32,
    /// The stored level of `I_max`.
    pub i_max: u32,
    /// Whether an interval hit the step cap.
    pub capped: bool,
}

impl End {
    fn of<R: PayloadReal>(s: &SimStateBaseOf<R>) -> End {
        End {
            class: (sd_state(s.packed_a), sd_detail(s.packed_a)),
            t_end: tm_t_end_step(s.times),
            substeps: s.total_substeps,
            i_max: sd_I_max(s.packed_a),
            capped: interval_capped(s.budget_bits),
        }
    }
}

/// The ends in a survey's `SimState` words.
pub fn ends(states: &[u32]) -> Vec<End> {
    (0..states.len() / state_words())
        .map(|i| End::of(&load_state(states, i * state_words())))
        .collect()
}

/// What a CPU f32 march standing in the GPU's place gets wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Nothing: every start coordinate moved one ulp up, the noise the test must stay green under.
    OneUlp,
    /// Nothing: bodies 0 and 1 swapped in the start and swapped back in the label, the same system rounded its own way.
    BodiesSwapped,
    /// Nothing: [`Fault::OnePairForce`]'s step with all three pairs in its force (`none` × KDK).
    AllPairsForce,
    /// The step cap's bit set on seven samples of every eight, everything else right.
    CapBit,
    /// The force summed over bodies 1 and 2 alone (`none` × KDK).
    OnePairForce,
    /// The moment of inertia, its mass and centre too, without body 2.
    InertiaWithoutThird,
    /// The landing's clamp and its retakes off: a sync interval's last step kept where it ends (Heggie × RK4).
    LandingOff,
    /// Body 2's `y` of the wrong sign in the start.
    DecodeSign,
}

/// KDK with [`Fault::OnePairForce`], or with `ALL` its fault-free twin. It forms its own forces: the cadence's projection re-forms the ones it is handed.
#[derive(Clone, Copy, Debug)]
struct OwnForceKdk<const ALL: bool>;

fn own_force<R: StepReal, const ALL: bool>(m: &[R; 3], r: &[[R; 2]; 3]) -> Geom<R> {
    let g = Geom::new(m, r);
    let (sep, cube) = (g.pair.sep(), g.pair.cube());
    let u = core::array::from_fn(|k| {
        if ALL || k == 0 {
            [sep[k][0] / cube[k], sep[k][1] / cube[k]]
        } else {
            [R::default(); 2]
        }
    });
    Geom {
        accel: combine(m, &u),
        ..g
    }
}

impl<const ALL: bool> KernelStepper for OwnForceKdk<ALL> {
    const FORM: Form = Form::Kdk;

    fn profile() -> CapabilityProfile {
        Kdk::profile()
    }

    fn step<R: StepReal>(s: &State<R>, dt: R, _geom: &Geom<R>) -> (State<R>, Geom<R>) {
        let half = dt / (R::one() + R::one());
        let p =
            kernel::occupant::kdk::kick(&s.p, &s.m, half, &own_force::<R, ALL>(&s.m, &s.r).accel);
        let r = kernel::occupant::kdk::drift(&s.r, &s.m, dt, &p);
        let g = own_force::<R, ALL>(&s.m, &r);
        let p = kernel::occupant::kdk::kick(&p, &s.m, half, &g.accel);
        (State { m: s.m, r, p }, g)
    }

    fn joint_step<R: StepReal, F: kernel::physics::difference::ForceDifference>(
        s: &State<R>,
        delta: &State<R>,
        dt: R,
        geom: &Geom<R>,
    ) -> (State<R>, Geom<R>, State<R>) {
        Kdk::joint_step::<R, F>(s, delta, dt, geom)
    }
}

/// The survey's Heggie values with [`Fault::LandingOff`].
#[derive(Clone, Copy, Debug)]
struct NoLanding;

impl HgConfig for NoLanding {
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R> {
        HgParams {
            clamp: false,
            secant_tries: 0,
            bisect_tries: 0,
            ..<FieldValues as HgConfig>::params(delta_sync, eta)
        }
    }
}

/// The wrapper's cadence beside an `I_max` latch of the inertia without body 2 ([`Fault::InertiaWithoutThird`]).
struct TwoBodyInertia {
    inner: WrapperCadence<f32>,
    latch: ImaxLatch<f32>,
}

fn inertia_of_two<R: ChazyReal>(m: &[R; 3], r: &[[R; 2]; 3]) -> R {
    kernel::chazy::inertia(&[m[0], m[1], R::default()], r)
}

impl Cadence<f32> for TwoBodyInertia {
    fn after_step(&mut self, state: &mut State<f32>, geom: &mut Geom<f32>) {
        self.inner.after_step(state, geom);
        self.latch.observe(inertia_of_two(&state.m, &state.r));
    }
    fn done(&self) -> bool {
        self.inner.done()
    }
    fn sample(&mut self, state: &State<f32>, index: u32, quantum: f32) {
        self.inner.sample(state, index, quantum);
    }
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }
    fn regularised_drift(&mut self, drift: f32) {
        self.inner.regularised_drift(drift);
    }
    fn bucket_d2(&self, r: &[[f32; 2]; 3]) -> f32
    where
        f32: Quantise,
    {
        self.inner.bucket_d2(r)
    }
    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }
    fn escape_final(&self) -> bool {
        self.inner.escape_final()
    }
    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }
    fn failure(&self) -> Fired {
        self.inner.failure()
    }
    fn finish(&self, out: SimStateBaseOf<f32>) -> SimStateBaseOf<f32>
    where
        f32: PayloadReal,
    {
        self.inner.finish(out)
    }
}

fn two_body_inertia<P: Pair>(ic: &Ic<f32>, key: &MarchKey) -> End {
    let u = key.loop_uniforms();
    let cadence = TwoBodyInertia {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .stopping_on_escape(key.stop_on_escape),
        latch: ImaxLatch::new(inertia_of_two(&ic.m, &ic.r)),
    };
    let (out, cadence) = march::<P::Reg, P::Step, f32, _, ()>(
        ic,
        &u,
        cadence,
        &mut (),
        &mut Carried::unregistered(),
        u.landings,
        u32::MAX,
    );
    let mut out = monitored(out, &cadence.inner);
    out.packed_a = set_I_max(out.packed_a, cadence.latch.code());
    End::of(&out)
}

/// `f` of every record on every core, a slot its decode finished kept as written.
fn each(slots: &Slots, f: impl Fn(&Ic<f32>, u32) -> End + Sync) -> Vec<End> {
    engine::pool::shared()
        .expect("the CPU pool")
        .map(slots.len(), |i| -> Result<End, ()> {
            let stored = load_state(&slots.states, i * state_words());
            if sd_is_finished(stored.packed_a) {
                return Ok(End::of(&stored));
            }
            let (ic, k_stop) = read_record(&slots.records, i * record_words());
            Ok(f(&ic, k_stop))
        })
        .expect("the CPU march")
}

/// The CPU f32 arm: the kernel function the GPU's lane calls, on the records the GPU reads.
pub fn cpu_f32(case: &Case, slots: &Slots) -> Vec<End> {
    let key = case.key();
    let u = survey_uniforms(&key, slots.len() as u32).expect("the survey's uniform");
    let thresholds = key.loop_values.thresholds;
    each(slots, |ic, k| {
        End::of(&match case.occupant {
            Occupant::Default => march_record::<SurveyOccupant>(ic, k, &u, &thresholds),
            Occupant::NoneKdk => march_record::<Kdk>(ic, k, &u, &thresholds),
        })
    })
}

/// The CPU f64 arm: the same march from the same f32 records, widened.
pub fn cpu_f64(case: &Case, slots: &Slots) -> Vec<End> {
    march_f64(case.occupant, &case.sim(), slots)
}

/// `slots` marched at f64 under `occupant` and what `sim` says of the march.
pub fn march_f64(occupant: Occupant, sim: &SimConfig, slots: &Slots) -> Vec<End> {
    let march = marcher_f64(occupant, sim);
    each(slots, |ic, _| {
        march(&Ic {
            m: ic.m.map(f64::from),
            r: ic.r.map(|v| v.map(f64::from)),
            p: ic.p.map(|v| v.map(f64::from)),
        })
    })
}

/// The CPU f64 arm's march of starts that need not be f32 records.
pub fn cpu_f64_of(case: &Case, starts: &[Ic<f64>]) -> Vec<End> {
    let march = marcher_f64(case.occupant, &case.sim());
    engine::pool::shared()
        .expect("the CPU pool")
        .map(starts.len(), |i| Ok::<End, ()>(march(&starts[i])))
        .expect("the CPU march")
}

/// The f64 march of one start.
fn marcher_f64(occupant: Occupant, sim: &SimConfig) -> impl Fn(&Ic<f64>) -> End + Sync {
    let key = engine::precision::march_key(sim).expect("the f64 march key");
    fn run<P: Pair, R: WrapperReal>(
        ic: &Ic<R>,
        u: &kernel::driver::march::LoopUniforms<R>,
        key: &engine::precision::MarchKey64,
    ) -> End {
        End::of(&march_detecting::<P, R>(
            ic,
            u,
            key.radius,
            key.stop_on_escape,
            u.landings,
        ))
    }
    move |ic| {
        let u = key.loop_uniforms();
        match occupant {
            Occupant::Default => run::<SurveyOccupant, f64>(ic, &u, &key),
            Occupant::NoneKdk => run::<Kdk, f64>(ic, &u, &key),
        }
    }
}

/// `slots` with every start changed by `f`.
fn moved(slots: &Slots, f: impl Fn(&mut Ic<f32>)) -> Slots {
    let mut out = Slots {
        records: slots.records.clone(),
        states: slots.states.clone(),
    };
    for i in 0..slots.len() {
        let (mut ic, _) = read_record(&slots.records, i * record_words());
        f(&mut ic);
        kernel::stage::decode::write_ic_at(&mut out.records, i * record_words(), &ic);
    }
    out
}

fn each_coordinate(ic: &mut Ic<f32>, f: impl Fn(f32) -> f32) {
    for x in ic.r.iter_mut().chain(ic.p.iter_mut()).flatten() {
        *x = f(*x);
    }
}

/// The CPU's arms on one case.
#[derive(Clone, Debug)]
pub struct Cpu {
    /// [`cpu_f32`]'s.
    pub f32s: Vec<End>,
    /// [`cpu_f64`]'s.
    pub f64s: Vec<End>,
    /// The noise arm's (the module's note).
    pub noise: Vec<End>,
}

impl Cpu {
    /// Marches them.
    pub fn march(case: &Case, slots: &Slots) -> Cpu {
        let down = moved(slots, |ic| each_coordinate(ic, f32::next_down));
        Cpu {
            f32s: cpu_f32(case, slots),
            f64s: cpu_f64(case, slots),
            noise: cpu_f32(case, &down),
        }
    }
}

/// The records of `slots` with the start each of [`Fault::OneUlp`] and [`Fault::DecodeSign`] would hand the march.
pub fn faulty_starts(slots: &Slots, fault: Fault) -> Slots {
    moved(slots, |ic| match fault {
        Fault::OneUlp => each_coordinate(ic, f32::next_up),
        Fault::DecodeSign => ic.r[2][1] = -ic.r[2][1],
        _ => {}
    })
}

/// The class of a system whose bodies 0 and 1 are swapped: a collision's and an escape's detail names a body or the pair
/// opposite it.
pub fn swapped_back((state, detail): (u32, u32)) -> (u32, u32) {
    let detail = match (state, detail) {
        (STATE_COLLISION | STATE_ESCAPE, 0) => 1,
        (STATE_COLLISION | STATE_ESCAPE, 1) => 0,
        _ => detail,
    };
    (state, detail)
}

/// A CPU f32 march with `fault`, to stand in the GPU's place. Panics where the fault has no place in the case's pair.
pub fn faulty(case: &Case, slots: &Slots, fault: Fault) -> Vec<End> {
    let key = case.key();
    let u = survey_uniforms(&key, slots.len() as u32).expect("the survey's uniform");
    let thresholds = key.loop_values.thresholds;
    match (fault, case.occupant) {
        (Fault::OneUlp | Fault::DecodeSign, _) => cpu_f32(case, &faulty_starts(slots, fault)),
        (Fault::OnePairForce, Occupant::NoneKdk) => each(slots, |ic, k| {
            End::of(&march_record::<
                Composed<OwnForceKdk<false>, NoRegularisation>,
            >(ic, k, &u, &thresholds))
        }),
        (Fault::AllPairsForce, Occupant::NoneKdk) => each(slots, |ic, k| {
            End::of(
                &march_record::<Composed<OwnForceKdk<true>, NoRegularisation>>(
                    ic,
                    k,
                    &u,
                    &thresholds,
                ),
            )
        }),
        (Fault::BodiesSwapped, _) => {
            let swapped = moved(slots, |ic| {
                ic.m.swap(0, 1);
                ic.r.swap(0, 1);
                ic.p.swap(0, 1);
            });
            let mut out = cpu_f32(case, &swapped);
            for e in &mut out {
                e.class = swapped_back(e.class);
            }
            out
        }
        (Fault::CapBit, _) => {
            let mut out = cpu_f32(case, slots);
            for (i, e) in out.iter_mut().enumerate() {
                e.capped |= i % 8 != 0;
            }
            out
        }
        (Fault::LandingOff, Occupant::Default) => each(slots, |ic, k| {
            End::of(&march_record::<
                Composed<kernel::occupant::rk4::Rk4, Heggie<NoLanding>>,
            >(ic, k, &u, &thresholds))
        }),
        (Fault::InertiaWithoutThird, Occupant::Default) => {
            each(slots, |ic, _| two_body_inertia::<SurveyOccupant>(ic, &key))
        }
        (Fault::InertiaWithoutThird, Occupant::NoneKdk) => {
            each(slots, |ic, _| two_body_inertia::<Kdk>(ic, &key))
        }
        (fault, occupant) => panic!("{fault:?} has no place under {occupant:?}"),
    }
}

/// How many samples a check allows over a floor of `count`: `k` times it, three deviations of a
/// count that size, and 3, the 95% bound on a rate whose count came out 0.
pub fn allowance(count: usize) -> f64 {
    allowance_of(count, count)
}

fn allowance_of(gap: usize, moved: usize) -> f64 {
    K * gap as f64 + 3.0 * (K * moved as f64).sqrt() + 3.0
}

/// One criterion's count against its allowance.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The criterion's name (the module's note).
    pub name: String,
    /// The GPU's count.
    pub count: usize,
    /// The CPU's own (the module's note).
    pub floor: usize,
    /// The most the GPU's may be.
    pub allowed: f64,
    /// The samples it counts among.
    pub of: usize,
}

impl Check {
    fn new(name: &str, count: usize, floor: usize, of: usize) -> Check {
        Check {
            name: name.to_owned(),
            count,
            floor,
            allowed: allowance(floor),
            of,
        }
    }

    /// Whether the count is within its allowance.
    pub fn passes(&self) -> bool {
        self.count as f64 <= self.allowed
    }

    /// Whether the allowance passes half the samples, so the check says nothing.
    pub fn vacuous(&self) -> bool {
        self.allowed > self.of as f64 / 2.0
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = if self.vacuous() {
            "VACUOUS"
        } else if self.passes() {
            "PASS"
        } else if self.count as f64 >= MARGIN * self.allowed {
            "UNEXPLAINED, past twice its allowance"
        } else {
            "UNEXPLAINED"
        };
        write!(
            f,
            "{} {verdict}: {} of {}, allowed {:.1} (the CPU's own {})",
            self.name, self.count, self.of, self.allowed, self.floor
        )
    }
}

/// The three arms compared.
#[derive(Clone, Debug)]
pub struct Report {
    /// The samples.
    pub samples: usize,
    /// The regular mask's.
    pub mask: usize,
    /// Those left out of the mask because an arm hit the interval step cap.
    pub capped: usize,
    /// Those that hit it in the GPU, the CPU f32 and the CPU f64 arm.
    pub capped_by: [usize; 3],
    /// The samples off the mask where the CPU arms disagree, no arm capped.
    pub chaotic: usize,
    /// Those of them where the GPU's class is not the f64 arm's.
    pub chaotic_flips: usize,
    /// The mask's label flips with the GPU's class among the f64 arm's eight neighbours: on a basin's edge.
    pub flips_on_an_edge: usize,
    /// The criteria.
    pub checks: Vec<Check>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{} samples: {} on the regular mask, {} left out at the step cap (GPU, CPU f32, CPU f64: {:?})",
            self.samples, self.mask, self.capped, self.capped_by
        )?;
        for c in &self.checks {
            writeln!(f, "  {c}")?;
        }
        let rate = self.chaotic_flips as f64 / self.chaotic.max(1) as f64;
        writeln!(
            f,
            "  flips on the mask at a basin's edge: {} of {}",
            self.flips_on_an_edge, self.checks[0].count
        )?;
        write!(
            f,
            "  flips in the chaotic mask EXPLAINED DIVERGENCE (the CPU's own f32 and f64 disagree on every one of its \
             samples): {} of {}, rate {rate:.3}",
            self.chaotic_flips, self.chaotic
        )
    }
}

impl Report {
    /// Panics, with the report, unless every criterion can fail and passes.
    pub fn check(&self) {
        assert!(
            self.checks.iter().all(|c| c.passes() && !c.vacuous()),
            "the three arms do not agree\n{self}"
        );
    }
}

/// Whether each texel of an `n × n` field has a side neighbour of another class, `class(i)` being texel `i`'s.
pub fn edges<C: PartialEq>(n: usize, class: impl Fn(usize) -> C) -> Vec<bool> {
    (0..n * n)
        .map(|i| {
            let (x, y) = (i % n, i / n);
            let c = class(i);
            (x > 0 && class(i - 1) != c)
                || (x + 1 < n && class(i + 1) != c)
                || (y > 0 && class(i - n) != c)
                || (y + 1 < n && class(i + n) != c)
        })
        .collect()
}

/// The texels within `d` of texel `i`, itself among them.
fn near(i: usize, n: usize, d: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % n, i / n);
    (y.saturating_sub(d)..=(y + d).min(n - 1))
        .flat_map(move |v| (x.saturating_sub(d)..=(x + d).min(n - 1)).map(move |u| v * n + u))
}

/// The boundary texels of either field with none of the other's within `d`.
pub fn misplaced(a: &[bool], b: &[bool], n: usize, d: usize) -> usize {
    let lone = |from: &[bool], to: &[bool]| {
        (0..n * n)
            .filter(|&i| from[i] && !near(i, n, d).any(|j| to[j]))
            .count()
    };
    lone(a, b) + lone(b, a)
}

/// Judges the arm `gpu` against the CPU's on an `n × n` grid whose landings are `landing` ticks apart (the module's
/// note).
pub fn judge(gpu: &[End], cpu: &Cpu, n: usize, landing: u32) -> Report {
    let samples = n * n;
    let (f32s, f64s, noise) = (&cpu.f32s[..], &cpu.f64s[..], &cpu.noise[..]);
    assert!(
        [gpu, f32s, f64s, noise].iter().all(|a| a.len() == samples),
        "an arm is not the grid's {samples} samples"
    );
    let capped: Vec<bool> = (0..samples)
        .map(|i| gpu[i].capped || f32s[i].capped || f64s[i].capped)
        .collect();
    let open = || (0..samples).filter(|&i| !capped[i]);
    let mask: Vec<usize> = open().filter(|&i| f32s[i].class == f64s[i].class).collect();
    let chaotic: Vec<usize> = open().filter(|&i| f32s[i].class != f64s[i].class).collect();
    let off_label = |a: &[End], i: usize| a[i].class != f64s[i].class;
    let flips: Vec<usize> = mask
        .iter()
        .copied()
        .filter(|&i| off_label(gpu, i))
        .collect();
    let floor = mask.iter().filter(|&&i| off_label(noise, i)).count();
    let mut checks = vec![Check::new("label", flips.len(), floor, mask.len())];
    let mut compare = |name: &str, off: &dyn Fn(&End, &End) -> bool| {
        let mask: Vec<usize> = mask
            .iter()
            .copied()
            .filter(|&i| !off_label(gpu, i) && !off_label(noise, i) && !off(&f32s[i], &f64s[i]))
            .collect();
        let count = |a: &[End]| mask.iter().filter(|&&i| off(&a[i], &f64s[i])).count();
        checks.push(Check::new(name, count(gpu), count(noise), mask.len()));
    };
    compare("t_end", &|a, b| a.t_end.abs_diff(b.t_end) > landing);
    compare("substeps", &|a, b| {
        f64::from(a.substeps.abs_diff(b.substeps)) > SUBSTEPS * f64::from(b.substeps)
    });
    compare("i_max", &|a, b| a.i_max.abs_diff(b.i_max) > 1);
    let mut classes: Vec<(u32, u32)> = [gpu, f32s, f64s]
        .iter()
        .flat_map(|a| a.iter().map(|e| e.class))
        .collect();
    classes.sort_unstable();
    classes.dedup();
    let count = |a: &[End], c| a.iter().filter(|e| e.class == c).count();
    for c in classes {
        let (g, a, b) = (count(gpu, c), count(f32s, c), count(f64s, c));
        let moved = (0..samples)
            .filter(|&i| (f32s[i].class == c) != (f64s[i].class == c))
            .count();
        checks.push(Check {
            allowed: allowance_of(a.abs_diff(b), moved),
            ..Check::new(
                &format!("histogram of {c:?}"),
                g.abs_diff(b),
                a.abs_diff(b),
                samples,
            )
        });
    }
    let cap = |a: &[End]| {
        (0..samples)
            .filter(|&i| a[i].capped != f32s[i].capped)
            .count()
    };
    checks.push(Check::new("capped", cap(gpu), cap(noise), samples));
    let [eg, ea, eb] = [gpu, f32s, f64s].map(|a| edges(n, |i| a[i].class));
    checks.push(Check::new(
        "boundary",
        misplaced(&eg, &eb, n, D),
        misplaced(&ea, &eb, n, D),
        samples,
    ));
    Report {
        samples,
        mask: mask.len(),
        capped: capped.iter().filter(|&&c| c).count(),
        capped_by: [gpu, f32s, f64s].map(|a| a.iter().filter(|e| e.capped).count()),
        chaotic: chaotic.len(),
        chaotic_flips: chaotic
            .iter()
            .filter(|&&i| gpu[i].class != f64s[i].class)
            .count(),
        flips_on_an_edge: flips
            .iter()
            .filter(|&&i| near(i, n, 1).any(|j| f64s[j].class == gpu[i].class))
            .count(),
        checks,
    }
}

/// A landing's ticks under `key`, rounded up.
pub fn landing_ticks(key: &MarchKey) -> u32 {
    (key.delta_sync / key.loop_values.dt_macro).ceil() as u32
}
