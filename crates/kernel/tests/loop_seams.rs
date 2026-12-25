//! The one loop's determinism, the `ADVANCE` seam and the per-substep callback (`kernel::driver::{march, advance,
//! cadence}`; integrator_contract Part 1, Part 2a, Part 3; dd_integrator §4, seam 3), over every occupant (Euler, KDK,
//! Yoshida-4, Yoshida-6, RK4) at f64 and f32, on ICs decoded from fuzzed latent controls:
//! - `same_spec_twice_every_field`: the same IC and sim key marched twice give bit-identical `SimState`s.
//! - `advance_equals_nsub_steps`: `ADVANCE(t, t + 1)` at `N_sub` is `N_sub` `STEP` calls at `dt_macro / N_sub`, bit for
//!   bit, `t_target = t + 2` is twice that, and a target not after `t` takes no step.
//! - `seam3_every_chart`: a sample of every chart of the registry, decoded at fuzzed `(u, v)`, marches through the
//!   one loop to the same bits as its `(m, r, p)` copied out of the decode as bare numbers; the run is labelled.
//! - `advance_seam_r19`: for every stepper with regularisation `none`, `owns_time_mapping` is false and the callback is
//!   called once per substep.
//!
//! The loop's chunking, counting and horizon are `engine/tests/field.rs`'s and `engine/tests/march_pins.rs`'s; its
//! budget `budget.rs`'s; its payload words `payload_purity.rs`'s.
//!
//! **Domain** (pitfalls §10): the loop at `r_coll = 0`, where its collision detector never fires
//! (`collision.rs` has the detector), over short horizons; what it shows is the loop's and the seam's, not a
//! trajectory's physics. The projection and the monitor the cadence runs are `monitor.rs`'s.

use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::march_detecting;
use kernel::driver::march::Pair;
#[cfg(feature = "controls")]
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::marker::PhantomData;

use kernel::chart::burrau::{Burrau, EuclidPlane};
use kernel::chart::invariant::{Invariant, WarpReal};
use kernel::chart::mixed::{Alpha, ZMu1};
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, InvariantLE, InvariantLK,
    JacobiAc, Latent, MassSimplex, Mixed, ShapeMap, ShapeSphere, SideRatio, SuvakovPlane,
    ThirdBody, REGISTRY,
};
use kernel::decode::{self, Ic};
#[cfg(feature = "controls")]
use kernel::driver::advance::AdvanceReal;
use kernel::driver::advance::{Advance, AdvanceParams, Advanced, Cadence};
use kernel::driver::march::{WrapperReal, WrapperUniforms};
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::driver::substep::NsubThresholds;
use kernel::generated::links::{Defaults, LinkReal};
use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
use kernel::occupant::euler::Euler;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{CapabilityProfile, Geom, State, Stepper};
use kernel::payload::{sd_state, SimStateBaseOf, STATE_BOUNDED};
use kernel::stage::decode::sample;
use proptest::prelude::*;
use spirv_std::glam::UVec4;
use validation::{negative_control, GAMMA_K, K_MAX, MASS_SIMPLEX_EPS_M};

// ── Precisions, occupants, sim keys and ICs ─────────────────────────────────────────────────────────────────────

/// A precision the loop runs at, with the decoder's bounds, and its bits.
trait P: WrapperReal + LinkReal + WarpReal + From<f32> + Into<f64> + Debug {
    const LABEL: &'static str;
    fn bits(self) -> u64;
    fn from_bits(bits: u64) -> Self;
}

impl P for f32 {
    const LABEL: &'static str = "f32";
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
    fn from_bits(bits: u64) -> Self {
        f32::from_bits(bits as u32)
    }
}

impl P for f64 {
    const LABEL: &'static str = "f64";
    fn bits(self) -> u64 {
        self.to_bits()
    }
    fn from_bits(bits: u64) -> Self {
        f64::from_bits(bits)
    }
}

/// The f32 `x` at `R`, exactly.
fn of<R: P>(x: f32) -> R {
    <R as From<f32>>::from(x)
}

/// Runs `$check::<Occupant, $r>(name, args…)` for every occupant, the debug Euler with the four production steppers.
macro_rules! every_occupant {
    ($check:ident, $r:ty $(, $arg:expr)*) => {{
        $check::<Euler, $r>("Euler" $(, $arg)*);
        $check::<Kdk, $r>("KDK" $(, $arg)*);
        $check::<Yoshida4, $r>("Yoshida-4" $(, $arg)*);
        $check::<Yoshida6, $r>("Yoshida-6" $(, $arg)*);
        $check::<Rk4, $r>("RK4" $(, $arg)*);
    }};
}

/// Every occupant's profile, by name.
fn profiles() -> [(&'static str, CapabilityProfile); 5] {
    [
        ("Euler", Euler::profile()),
        ("KDK", Kdk::profile()),
        ("Yoshida-4", Yoshida4::profile()),
        ("Yoshida-6", Yoshida6::profile()),
        ("RK4", Rk4::profile()),
    ]
}

/// Which `N_sub` table a sim key carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Table {
    /// The default sim key's (`r_sub = 0.05`, `γ_sub = 1.5`, `N_max = 64`).
    Default,
    /// Every threshold 0, so no `d²` is below one: `N_sub = 1` throughout.
    One,
    /// Every threshold the largest finite f32, so every finite `d²` is below them all: `N_sub = N_max` throughout.
    Cap(u32),
}

/// Every threshold `x`.
fn flat(x: f32) -> NsubThresholds {
    NsubThresholds {
        rows: [UVec4::splat(x.to_bits()); NSUB_TABLE_ROWS],
    }
}

/// A sim key: `dt_macro`, `horizon_steps` and the table.
fn uniforms<R: P>(dt_macro: f32, horizon_steps: u32, table: Table) -> WrapperUniforms<R> {
    let (thresholds, n_max) = match table {
        Table::Default => (
            thresholds(&NsubConfig::DEFAULT).expect("the default sim key generates"),
            NsubConfig::DEFAULT.n_max,
        ),
        Table::One => (flat(0.0), NsubConfig::DEFAULT.n_max),
        Table::Cap(n_max) => (flat(f32::MAX), n_max),
    };
    WrapperUniforms {
        dt_macro: of::<R>(dt_macro),
        horizon_steps,
        n_max,
        thresholds,
    }
}

/// The IC the default links decode from the latent controls `z`, at `R`.
fn ic<R: P>(z: [f32; 8]) -> Ic<R> {
    decode::decode::<Defaults, R>(&decode::Latent::new(z.map(of::<R>))).ic
}

/// The latent controls, each on `[−1.5, 1.5]`.
fn any_z() -> impl Strategy<Value = [f32; 8]> {
    proptest::array::uniform8(-1.5f32..1.5)
}

/// A sim key: `dt_macro` 1e-3 or 4e-3, a horizon of 1 to 24 macro-steps, and one of the tables.
fn any_key() -> impl Strategy<Value = (f32, u32, Table)> {
    (
        prop_oneof![Just(1e-3f32), Just(4e-3f32)],
        1u32..=24,
        prop_oneof![
            Just(Table::Default),
            Just(Table::One),
            (1u32..=6).prop_map(Table::Cap),
        ],
    )
}

/// The `SimState`'s bits, field by field.
fn bits<R: P>(s: &SimStateBaseOf<R>) -> Vec<u64> {
    let mut out: Vec<u64> =
        s.r.iter()
            .chain(s.p.iter())
            .flatten()
            .map(|x| x.bits())
            .collect();
    out.extend([s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min].map(P::bits));
    out.extend([s.packed_a, s.packed_b, s.times, s.total_substeps].map(u64::from));
    out.extend([s.closure_step, s._reserved].map(u64::from));
    out
}

/// A state's and its force evaluation's bits.
fn state_bits<R: P>(s: &State<R>, g: &Geom<R>) -> Vec<u64> {
    let mut out: Vec<u64> = s.m.iter().map(|x| x.bits()).collect();
    out.extend(
        s.r.iter()
            .chain(s.p.iter())
            .chain(g.accel.iter())
            .flatten()
            .map(|x| x.bits()),
    );
    out
}

// ── Test cadences and occupants ─────────────────────────────────────────────────────────────────────────────────

/// A cadence that counts its calls, changes nothing, and is done from its `stop`-th call on, if any.
#[derive(Clone, Copy, Debug, Default)]
struct Probe {
    calls: u32,
    stop: Option<u32>,
}

impl Probe {}

impl<R> Cadence<R> for Probe {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {
        self.calls += 1;
    }

    fn done(&self) -> bool {
        self.stop.is_some_and(|k| self.calls >= k)
    }
}

/// The occupant `S`, calling the cadence twice after each step.
#[cfg(feature = "controls")]
struct Twice<S>(PhantomData<S>);

#[cfg(feature = "controls")]
impl<S: Stepper> Advance for Twice<S> {
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        let mut inner = Doubled(cadence);
        <S as Advance>::advance(state, geom, t_now, t_target, params, &mut inner)
    }
}

/// A cadence that calls the cadence it wraps twice per call.
#[cfg(feature = "controls")]
struct Doubled<'a, C>(&'a mut C);

#[cfg(feature = "controls")]
impl<R, C: Cadence<R>> Cadence<R> for Doubled<'_, C> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.0.after_step(state, geom);
        self.0.after_step(state, geom);
    }

    fn done(&self) -> bool {
        self.0.done()
    }
}

// ── same_spec_twice_every_field ──────────────────────────────────────────────────────────────────────────────────────────────

/// `render`, run twice, gives the same bits.
fn check_twice<R: P>(label: &str, mut render: impl FnMut() -> SimStateBaseOf<R>) {
    let (a, b) = (bits(&render()), bits(&render()));
    assert_eq!(
        a, b,
        "{label}: the same spec rendered twice is not bit-identical"
    );
}

fn twice<A: Pair, R: P>(name: &str, z: [f32; 8], key: (f32, u32, Table)) {
    let ic = ic::<R>(z);
    let u = uniforms::<R>(key.0, key.1, key.2);
    check_twice(&format!("{name} at {}", R::LABEL), || {
        march_detecting::<A, R>(
            &ic,
            &crate::march_support::grid::<A, _>(&u),
            CollisionRadius::none(),
            false,
            u32::MAX,
        )
    });
}

#[test]
fn same_spec_twice_every_field() {
    validation::prop::run(&(any_z(), any_key()), |(z, key)| {
        every_occupant!(twice, f64, z, key);
        every_occupant!(twice, f32, z, key);
        Ok(())
    });
}

negative_control!(
    same_spec_twice_every_field,
    "a render whose horizon follows a counter read afresh on each render, as a wall clock would be",
    expected = "is not bit-identical",
    {
        let run = Cell::new(0u32);
        let ic = ic::<f64>([0.3; 8]);
        check_twice("clocked", || {
            run.set(run.get() + 1);
            march_detecting::<Kdk, f64>(
                &ic,
                &crate::march_support::grid::<Kdk, _>(&uniforms(
                    1e-3,
                    4 + run.get(),
                    Table::Default,
                )),
                CollisionRadius::none(),
                false,
                u32::MAX,
            )
        });
    }
);

// ── advance_equals_nsub_steps ────────────────────────────────────────────────────────────────────────────────────

/// `n` `STEP` calls of `S` at `dt` from `(s, g)`.
fn steps<S: Stepper, R: P>(s: &State<R>, g: &Geom<R>, dt: R, n: u32) -> (State<R>, Geom<R>) {
    (0..n).fold((*s, *g), |(s, g), _| S::step(&s, dt, &g))
}

/// `out` is `want` bit for bit, after `n` steps, with `calls` callbacks.
fn check_advance<R: P>(
    name: &str,
    out: &Advanced<R>,
    want: &(State<R>, Geom<R>),
    n: u32,
    calls: u32,
) {
    assert_eq!(
        state_bits(&out.state, &out.geom),
        state_bits(&want.0, &want.1),
        "{name}: ADVANCE is not {n} STEP calls bit for bit"
    );
    assert_eq!(
        out.substeps, n,
        "{name}: ADVANCE reports {} substeps, not {n}",
        out.substeps
    );
    assert_eq!(calls, n, "{name}: {calls} callbacks for {n} substeps");
}

/// `ADVANCE` of `S` from `t` to `target` at `N_sub = n`, and its callbacks.
fn advance_once<S: Stepper, R: P>(
    s: &State<R>,
    g: &Geom<R>,
    t: u32,
    target: u32,
    dt_macro: R,
    n: u32,
) -> (Advanced<R>, u32) {
    let mut probe = Probe::default();
    let params = AdvanceParams { dt_macro, n_sub: n };
    let out = <S as Advance>::advance(s, g, t, target, &params, &mut probe);
    (out, probe.calls)
}

fn nsub_steps<S: Stepper, R: P>(name: &str, z: [f32; 8], n: u32, t: u32, dt: f32) {
    let name = &format!("{name} at {}, N_sub {n}, t {t}", R::LABEL);
    let ic = ic::<R>(z);
    let s = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let g = Geom::new(&s.m, &s.r);
    let dt_macro = of::<R>(dt);
    let h = dt_macro / of::<R>(n as f32);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t + 1, dt_macro, n);
    check_advance(name, &out, &steps::<S, R>(&s, &g, h, n), n, calls);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t + 2, dt_macro, n);
    check_advance(name, &out, &steps::<S, R>(&s, &g, h, 2 * n), 2 * n, calls);
    let (out, calls) = advance_once::<S, R>(&s, &g, t, t, dt_macro, n);
    check_advance(name, &out, &(s, g), 0, calls);
    if t > 0 {
        let (out, calls) = advance_once::<S, R>(&s, &g, t, t - 1, dt_macro, n);
        check_advance(name, &out, &(s, g), 0, calls);
    }
}

#[test]
fn advance_equals_nsub_steps() {
    let dt = prop_oneof![Just(1e-3f32), Just(4e-3f32), Just(1e-2f32), Just(0.05f32)];
    validation::prop::run(&(any_z(), 1u32..=64, 0u32..65535, dt), |(z, n, t, dt)| {
        every_occupant!(nsub_steps, f64, z, n, t, dt);
        every_occupant!(nsub_steps, f32, z, n, t, dt);
        Ok(())
    });
}

negative_control!(
    advance_equals_nsub_steps,
    "ADVANCE compared with one STEP too many",
    expected = "STEP calls bit for bit",
    {
        let ic = ic::<f64>([0.3; 8]);
        let s = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let g = Geom::new(&s.m, &s.r);
        let (out, calls) = advance_once::<Kdk, f64>(&s, &g, 5, 6, 1e-3, 4);
        check_advance(
            "KDK",
            &out,
            &steps::<Kdk, f64>(&s, &g, 1e-3 / 4.0, 5),
            4,
            calls,
        );
    }
);

// ── seam3_every_chart ────────────────────────────────────────────────────────────────────────────────────────────

/// A check run on a chart.
trait Visit {
    fn chart<C: ChartDecode + Chart<Param = f32>>(&mut self, chart: &C);
}

/// One chart of each kind the registry names, with parameters as the decode tests take them.
fn every_chart(v: &mut impl Visit) {
    use validation::{
        BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX, BURRAU_THETA_MIN,
        EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN,
    };
    let k_max = K_MAX.number() as f32;
    let gamma_k = GAMMA_K.number() as f32;
    let theta_range = [
        BURRAU_THETA_MIN.number() as f32,
        BURRAU_THETA_MAX.number() as f32,
    ];
    let invariant = Invariant {
        z_cfg: [0.4, -0.3],
        z_mass: [0.2, -0.5],
        k_max,
        gamma_k,
    };
    v.chart(&Latent {
        z0: [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1],
        q1: [0.5, 0.0, 0.2, 0.0, 0.0, 0.1, 0.0, 0.3],
        q2: [0.0, 0.5, 0.0, -0.2, 0.1, 0.0, 0.2, 0.0],
    });
    v.chart(&ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.2,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.2, -0.3],
        z_mom: [0.1, -0.2, 0.3, 0.0],
    });
    v.chart(&Burrau {
        nu_range: [0.05, 0.95],
        k_max,
        gamma_k,
    });
    v.chart(&EuclidPlane {
        m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
        nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
    });
    v.chart(&BurrauThetaK {
        theta_range,
        k_max,
        gamma_k,
    });
    v.chart(&BurrauThetaLz {
        theta_range,
        k: BURRAU_THETA_LZ_K.number() as f32,
        lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
    });
    v.chart(&BurrauThetaDeltaM {
        theta_range,
        m_target: [0.25, 0.375, 0.375],
    });
    v.chart(&InvariantLE(invariant));
    v.chart(&InvariantLK(invariant));
    v.chart(&MassSimplex {
        nu0: 0.5,
        eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
    });
    v.chart(&ThirdBody {
        m: [0.25, 0.375, 0.375],
        q: [0.3, -0.2, 0.1, 0.4],
        centre: [0.0, 0.0],
        half: [1.5, 1.5],
    });
    v.chart(&Mixed::<ZMu1, Alpha, f32>::new(
        [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1],
        [-2.0, 2.0],
        [0.1, 1.4],
    ));
    v.chart(&JacobiAc {
        l: 0.9,
        centre: [0.2, -2.0],
        half: [0.09, 0.9],
    });
    v.chart(&SuvakovPlane {
        m3: 1.0,
        centre: [0.5, 0.5],
        half: [0.5, 0.5],
    });
    v.chart(&SideRatio {
        m: [0.25, 0.375, 0.375],
        centre: [1.0, 1.0],
        half: [0.25, 0.25],
    });
}

/// What drives a decoded IC through the integrator: given the IC and the name of the chart that decoded it.
type Drive<R> = fn(&Ic<R>, &str) -> SimStateBaseOf<R>;

/// The sim key the seam-3 runs take.
fn seam3_key<R: P>() -> WrapperUniforms<R> {
    uniforms(4e-3, 4, Table::Default)
}

/// Each chart decoded at `uv` at `R`, driven by `drive`, and the same `(m, r, p)` as bare numbers driven by the
/// loop under `A`: the bits agree, and the run is labelled.
struct Seam3<A, R: P> {
    uv: [f32; 2],
    drive: Drive<R>,
    visited: BTreeSet<String>,
    occupant: PhantomData<A>,
}

impl<A: Pair, R: P> Visit for Seam3<A, R> {
    fn chart<C: ChartDecode + Chart<Param = f32>>(&mut self, chart: &C) {
        let name = chart.name().to_owned();
        let decoded = sample::<C, Defaults, R>(chart, of::<R>(self.uv[0]), of::<R>(self.uv[1])).ic;
        let got = (self.drive)(&decoded, &name);
        let want = march_detecting::<A, R>(
            &bare(&decoded),
            &crate::march_support::grid::<A, _>(&seam3_key()),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        assert_eq!(
            bits(&got),
            bits(&want),
            "chart {name} at {:?}, {}: the integrator's output depends on more than (m, r, p)",
            self.uv,
            R::LABEL
        );
        assert_eq!(
            sd_state(got.packed_a),
            STATE_BOUNDED,
            "chart {name}: the run is not labelled bounded at its horizon"
        );
        self.visited.insert(name);
    }
}

/// `ic`'s fifteen numbers written out as bits and read back into a new IC: nothing of the decode but `(m, r, p)`.
fn bare<R: P>(ic: &Ic<R>) -> Ic<R> {
    let words: Vec<u64> =
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .map(|x| x.bits())
            .collect();
    let at = |k: usize| R::from_bits(words[k]);
    Ic {
        m: [at(0), at(1), at(2)],
        r: [[at(3), at(4)], [at(5), at(6)], [at(7), at(8)]],
        p: [[at(9), at(10)], [at(11), at(12)], [at(13), at(14)]],
    }
}

/// The loop under `A`, which reads the IC alone.
fn wrapper_drive<A: Pair, R: P>(ic: &Ic<R>, _chart: &str) -> SimStateBaseOf<R> {
    march_detecting::<A, R>(
        ic,
        &crate::march_support::grid::<A, _>(&seam3_key()),
        CollisionRadius::none(),
        false,
        u32::MAX,
    )
}

/// Every chart at `uv` under `A` at `R`, driven by `drive`; the charts visited are the registry.
fn seam3_with<A: Pair, R: P>(uv: [f32; 2], drive: Drive<R>) {
    let mut v = Seam3::<A, R> {
        uv,
        drive,
        visited: BTreeSet::new(),
        occupant: PhantomData,
    };
    every_chart(&mut v);
    let registry: BTreeSet<String> = REGISTRY.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        v.visited, registry,
        "the charts driven are not the registry"
    );
}

fn seam3<A: Pair, R: P>(_name: &str, uv: [f32; 2]) {
    seam3_with::<A, R>(uv, wrapper_drive::<A, R>);
}

#[test]
fn seam3_every_chart() {
    validation::prop::run(&(0f32..=1.0, 0f32..=1.0), |(u, v)| {
        every_occupant!(seam3, f64, [u, v]);
        every_occupant!(seam3, f32, [u, v]);
        Ok(())
    });
}

/// A drive that reads the chart's name: a longer horizon for the Burrau chart.
#[cfg(feature = "controls")]
fn chart_aware(ic: &Ic<f64>, chart: &str) -> SimStateBaseOf<f64> {
    let mut key = seam3_key::<f64>();
    key.horizon_steps += u32::from(chart == "Burrau");
    march_detecting::<Kdk, f64>(
        ic,
        &crate::march_support::grid::<Kdk, _>(&key),
        CollisionRadius::none(),
        false,
        u32::MAX,
    )
}

negative_control!(
    seam3_every_chart,
    "an integration that learns the chart's name",
    expected = "depends on more than (m, r, p)",
    seam3_with::<Kdk, f64>([0.4, 0.6], chart_aware)
);

// ── advance_seam_r19 ─────────────────────────────────────────────────────────────────────────────────────────────

/// For a stepper with regularisation `none`, `owns_time_mapping` is false; one `ADVANCE` at `N_sub = n` calls the
/// cadence `n` times, once after each of its `n` substeps.
fn check_r19<A: Advance>(name: &str, profile: CapabilityProfile, n: u32) {
    assert!(
        !profile.owns_time_mapping,
        "{name} with regularisation none reports owns_time_mapping"
    );
    let ic = ic::<f64>([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1]);
    let s = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let g = Geom::new(&s.m, &s.r);
    let mut probe = Probe::default();
    let params = AdvanceParams {
        dt_macro: 1e-3,
        n_sub: n,
    };
    let out = A::advance(&s, &g, 7, 8, &params, &mut probe);
    assert_eq!(
        (probe.calls, out.substeps),
        (n, n),
        "{name}: the cadence is not called once per substep"
    );
}

fn r19<S: Stepper, R: P>(name: &str, n: u32) {
    check_r19::<S>(name, S::profile(), n);
}

#[test]
fn advance_seam_r19() {
    for n in [1, 2, 3, 17, 64] {
        every_occupant!(r19, f64, n);
    }
    for (name, profile) in profiles() {
        assert!(!profile.owns_time_mapping, "{name} owns its time mapping");
    }
}

negative_control!(
    advance_seam_r19,
    "an occupant calling the cadence twice per substep",
    expected = "is not called once per substep",
    check_r19::<Twice<Kdk>>("Twice", Kdk::profile(), 3)
);

pub(crate) mod march_support {
    //! The one loop's entries as the kernel's tests march it on a sim key's grid ([`grid`]): under `none` the key's own
    //! macro-steps, `Δ_sync`, `dt_step` and the tick all its `dt_macro` ([`LoopUniforms::macro_steps`]), a landing every
    //! macro-step to `horizon_steps`, so a count of landings is a count of macro-steps and `t_end_step` the landing reached;
    //! under a regulariser the loop's own `Δ_sync` ([`LoopUniforms::defaults`]), which its step control is set for.

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::advance::{Cadence, Lent};
    use kernel::driver::benettin::{
        march_ftle_with, Absolute, Benettin, BenettinParams, ShadowForm,
    };
    use kernel::driver::carried::Carried;
    use kernel::driver::march::{
        march_from, march_word, CoMarch, LoopUniforms, Mark, Pair, Start, WrapperReal,
        WrapperUniforms,
    };
    use kernel::driver::terminal::finished;
    use kernel::generated::links::LinkReal;
    use kernel::payload::{tm_t_end_step, SimStateBaseOf, SimStateFTLEOf};
    use kernel::real::IeeeBits;
    use kernel::word::binding::WordBuffer;
    #[cfg(feature = "controls")]
    use kernel::{
        driver::{substep::SubstepState, ticks::Ticks},
        occupant::{State, Stepper},
        regularisation::interval::{Interval, Regulariser, StepWatch},
    };

    /// The loop's values for `P` on `w` (the module's note).
    pub fn grid<P: Pair, R: WrapperReal>(w: &WrapperUniforms<R>) -> LoopUniforms<R> {
        validation::drift::grid::<P, R>(w)
    }

    /// [`grid`] with a regularised pair on the sync quantum `delta_sync`: a fixture whose occupant's configuration names
    /// its own `Δ_sync` marches on that grid, since the loop hands the regulariser the grid's `Δ_sync`, not the
    /// configuration's.
    pub fn grid_at<P: Pair, R: WrapperReal>(
        w: &WrapperUniforms<R>,
        delta_sync: R,
    ) -> LoopUniforms<R> {
        if std::any::type_name::<P::Reg>()
            == std::any::type_name::<kernel::regularisation::NoRegularisation>()
        {
            LoopUniforms::macro_steps(w)
        } else {
            LoopUniforms::new(w, delta_sync, kernel::regularisation::sync::eta::<R>())
        }
    }

    /// The march of `ic` by `P` on `w`'s grid to its horizon, `cadence` the caller's, `co` marched beside it.
    pub fn with_co<P: Pair, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        co: &mut M,
    ) -> SimStateBaseOf<R> {
        let mut carried = Carried::unregistered();
        let u = grid::<P, R>(w);
        march_from::<P::Reg, P::Step, R, _, M>(
            &u,
            Lent(cadence),
            co,
            &mut carried,
            Start::fresh(ic),
            u32::MAX,
            u32::MAX,
        )
        .0
    }

    /// The march of `ic` by `P` on `w`'s grid to landing `end`, from an unregistered `carried`, which holds the carried
    /// state where it stops; with the mark a later chunk resumes from.
    pub fn carrying_to<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        carried: &mut Carried<R>,
        end: u32,
    ) -> (SimStateBaseOf<R>, Mark<R>) {
        *carried = Carried::unregistered();
        let u = grid::<P, R>(w);
        let (out, _, mark) = march_from::<P::Reg, P::Step, R, _, ()>(
            &u,
            Lent(cadence),
            &mut (),
            carried,
            Start::fresh(ic),
            end,
            u32::MAX,
        );
        (out, mark)
    }

    /// [`carrying_to`] to the horizon.
    pub fn carrying<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        carried: &mut Carried<R>,
    ) -> SimStateBaseOf<R> {
        carrying_to::<P, R, C>(ic, w, cadence, carried, u32::MAX).0
    }

    /// The march of `ic` going on from `stored`, which a chunk on `w`'s grid stopped on with `mark` and left `carried`, for at
    /// most `steps` more landings: `cadence` handed `stored` first ([`Cadence::resume`]).
    pub fn resumed_carrying<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        stored: &SimStateBaseOf<R>,
        mark: &Mark<R>,
        carried: &mut Carried<R>,
        steps: u32,
    ) -> (SimStateBaseOf<R>, Mark<R>) {
        let u = grid::<P, R>(w);
        cadence.resume(stored);
        let (out, _, mark) = march_from::<P::Reg, P::Step, R, _, ()>(
            &u,
            Lent(cadence),
            &mut (),
            carried,
            Start::resumed(ic, stored, mark),
            mark.k.saturating_add(steps),
            u32::MAX,
        );
        (out, mark)
    }

    /// The mark of `stored`, a chunk of a `none` march on a sim key's grid that stopped on a landing: under `none` the
    /// cadence's last state is the stored state, so the mark is the stored state at its `t_end_step`.
    ///
    /// Don't use it under a regulariser: there the cadence saw the stored state's projection, which differs in its last bits;
    /// carry the mark [`carrying_to`] returns instead.
    pub fn none_mark<R: WrapperReal>(stored: &SimStateBaseOf<R>) -> Mark<R> {
        Mark {
            k: tm_t_end_step(stored.times),
            r: stored.r,
            p: stored.p,
        }
    }

    /// The march going on from `stored`, which a chunk on `w`'s grid stopped on with `mark` and left `carried`: a `stored`
    /// that is finished ([`finished`], the survey's gate, `kernel::stage::survey::slot_settled`) is handed back as it is,
    /// every word, with no step taken and the mark kept, its cadence told it is latched ([`Cadence::latched`]); otherwise
    /// [`resumed_carrying`] for at most `steps` more landings.
    #[allow(clippy::too_many_arguments)]
    pub fn resumed_from<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        stored: &SimStateBaseOf<R>,
        mark: &Mark<R>,
        carried: &mut Carried<R>,
        steps: u32,
    ) -> (SimStateBaseOf<R>, Mark<R>) {
        if finished(
            stored.packed_a,
            stored.times,
            stored.budget_bits,
            w.horizon_steps,
            cadence.escape_final(),
        ) {
            cadence.latched();
            return (*stored, *mark);
        }
        resumed_carrying::<P, R, C>(ic, w, cadence, stored, mark, carried, steps)
    }

    /// A later dispatch of `stored`: `stored` word for word where it is finished, `carried` and `cadence` untouched;
    /// otherwise [`resumed_carrying`] and the cadence's write ([`Cadence::finish`]). A cadence built from the IC and the sim
    /// key alone reloads what it keeps from `stored`, so the chunks are the uncut march's words.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        stored: &SimStateBaseOf<R>,
        mark: &Mark<R>,
        carried: &mut Carried<R>,
        steps: u32,
    ) -> (SimStateBaseOf<R>, Mark<R>) {
        if finished(
            stored.packed_a,
            stored.times,
            stored.budget_bits,
            w.horizon_steps,
            cadence.escape_final(),
        ) {
            return (*stored, *mark);
        }
        let (out, mark) = resumed_carrying::<P, R, C>(ic, w, cadence, stored, mark, carried, steps);
        (cadence.finish(out), mark)
    }

    /// [`resumed_from`] of a `none` march from `stored` alone ([`none_mark`]), its carried state unregistered.
    pub fn resumed_with<P: Pair, R: WrapperReal, C: Cadence<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        stored: &SimStateBaseOf<R>,
        steps: u32,
    ) -> SimStateBaseOf<R> {
        let mut carried = Carried::unregistered();
        resumed_from::<P, R, C>(
            ic,
            w,
            cadence,
            stored,
            &none_mark(stored),
            &mut carried,
            steps,
        )
        .0
    }

    /// [`with_co`] on the loop's own grid ([`LoopUniforms::defaults`]), where the FTLE read counts its renormalisations: a
    /// landing every `Δ_sync`, the horizon's whole intervals.
    pub fn with_co_loop<P: Pair, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        co: &mut M,
    ) -> SimStateBaseOf<R> {
        let mut carried = Carried::unregistered();
        let u = LoopUniforms::defaults(w);
        march_from::<P::Reg, P::Step, R, _, M>(
            &u,
            Lent(cadence),
            co,
            &mut carried,
            Start::fresh(ic),
            u32::MAX,
            u32::MAX,
        )
        .0
    }

    /// The FTLE march of `ic` by `P` on the loop's own grid for `w`, the shadow in the form `F` ([`march_ftle_with`]).
    pub fn ftle_with<P: Pair, R: WrapperReal, F: ShadowForm>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        radius: CollisionRadius,
        params: BenettinParams<R>,
        stop_on_escape: bool,
    ) -> (SimStateFTLEOf<R>, Benettin<R, F>) {
        march_ftle_with::<P, R, F>(
            ic,
            &LoopUniforms::defaults(w),
            radius,
            params,
            stop_on_escape,
            u32::MAX,
        )
    }

    /// [`ftle_with`] in the payload's form, [`Absolute`].
    pub fn ftle<P: Pair, R: WrapperReal>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        radius: CollisionRadius,
        params: BenettinParams<R>,
        stop_on_escape: bool,
    ) -> SimStateFTLEOf<R> {
        ftle_with::<P, R, Absolute>(ic, w, radius, params, stop_on_escape).0
    }

    /// The march of `ic` by `P` on `w`'s grid to its horizon with the word ([`march_word`]): `cadence` the caller's, the word
    /// at `index` of `words`.
    pub fn word<P: Pair, R, C: Cadence<R>, B: WordBuffer + ?Sized>(
        ic: &Ic<R>,
        w: &WrapperUniforms<R>,
        cadence: &mut C,
        index: usize,
        words: &mut B,
    ) -> SimStateBaseOf<R>
    where
        R: WrapperReal + LinkReal + IeeeBits,
    {
        march_word::<P, R, _, _>(ic, &grid::<P, R>(w), Lent(cadence), index, Lent(words)).0
    }

    /// The regulariser `G` through a loop that does not pass its buffer's count on: the re-registrations dropped after
    /// every interval (a control's).
    #[cfg(feature = "controls")]
    pub struct Uncounted<G>(core::marker::PhantomData<G>);

    #[cfg(feature = "controls")]
    impl<G: Regulariser> Regulariser for Uncounted<G> {
        fn advance_interval<
            S: Stepper,
            R: WrapperReal,
            C: Cadence<R>,
            W: StepWatch<R>,
            M: CoMarch<R>,
        >(
            carried: &mut Carried<R>,
            substep: &mut SubstepState,
            state: &State<R>,
            k: u32,
            u: &LoopUniforms<R>,
            ticks: &Ticks<R>,
            cadence: &mut C,
            watch: &mut W,
            co: &mut M,
        ) -> Interval<R> {
            let out = G::advance_interval::<S, R, C, W, M>(
                carried, substep, state, k, u, ticks, cadence, watch, co,
            );
            carried.re_registrations = 0;
            out
        }
    }

    /// The regulariser `G` handed its buffer unregistered at every interval, its counts kept: one that registers at every
    /// boundary (a control's).
    #[cfg(feature = "controls")]
    pub struct Registering<G>(core::marker::PhantomData<G>);

    #[cfg(feature = "controls")]
    impl<G: Regulariser> Regulariser for Registering<G> {
        fn advance_interval<
            S: Stepper,
            R: WrapperReal,
            C: Cadence<R>,
            W: StepWatch<R>,
            M: CoMarch<R>,
        >(
            carried: &mut Carried<R>,
            substep: &mut SubstepState,
            state: &State<R>,
            k: u32,
            u: &LoopUniforms<R>,
            ticks: &Ticks<R>,
            cadence: &mut C,
            watch: &mut W,
            co: &mut M,
        ) -> Interval<R> {
            carried.registered = 0;
            G::advance_interval::<S, R, C, W, M>(
                carried, substep, state, k, u, ticks, cadence, watch, co,
            )
        }
    }

    /// The loop on `w`'s macro-steps with the landings at the loop's own `Δ_sync`: `none`'s step `dt_step` and the tick
    /// `w.dt_macro`, `Δ_sync / dt_macro` blocks an interval (a whole number: the key's `dt_macro` divides `Δ_sync`), the
    /// horizon's whole intervals. Where a `none` measurement samples at `Δ_sync` (Welford's `h`) on a step of its own.
    pub fn sync_grid<R: WrapperReal>(w: &WrapperUniforms<R>) -> LoopUniforms<R> {
        let u = LoopUniforms::defaults(w);
        let ratio: f64 = spirv_std::num_traits::ToPrimitive::to_f64(&(u.delta_sync / w.dt_macro))
            .expect("a finite ratio");
        let blocks = ratio.round() as u32;
        assert!(
            (ratio - f64::from(blocks)).abs() < 1e-4,
            "Δ_sync is not a whole number of macro-steps: {ratio}"
        );
        LoopUniforms {
            dt_step: w.dt_macro,
            blocks,
            ..u
        }
    }
}
