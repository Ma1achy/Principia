//! The COM projection and the invariant monitor (`kernel::driver::{project, monitor, cadence}`; integrator_contract
//! Part 1, "COM projection and invariant monitoring"; dd_integrator §3.4, §3.5, §5 test 7), and the drift
//! suspect predicates read at read time (payload §5; the generated read side):
//! - `com_projection_*`: after one macro-step through the loop from a state with a CoM offset and a bulk momentum,
//!   `R_com` and `P_com` are zero to rounding, every occupant, f32 and f64; the projection weighs by the masses its
//!   cadence cached, not the state's, so `M` is formed once, and it moves only `r` and `p`.
//! - `invariant_monitor_*`: on a rest start (`E₀ ≠ 0`, `L_{z,0} = 0`) the floored relative forms are finite; a synthetic
//!   spike-then-recover trace latches `max|ΔE| ≫ |ΔE_final|`.
//! - `drift_suspect_read_time_*`: the payload stores no suspect bit; the predicates are the read side's, over the
//!   stored latches; Euler lights `SUSPECT_ENERGY` on every rest start of a grid and on dd tests 2 and 7.
//! - `close_encounter_drift_shape`: dd test 7's close-encounter IC (`validation::drift::close_encounter`) shows the
//!   stored `max|ΔE|` at least ten times the final drift read from the stored state.
//!
//! **Domain** (pitfalls §10): the plan is unclear on "`≫`"; chose at least ten times, one order of magnitude.
//! "Everywhere" is the bound, interacting states where Euler's secular drift has the horizon to act: the rest starts
//! of the grid below and dd tests 2 and 7. Euler's relative drift there is at least 2.9 at the default horizon, while
//! over latent cubes with momentum it can fall to 10⁻⁷ on a fast, unbound start that barely interacts, below any
//! threshold that leaves the symplectic occupants unlit on test 2.
//!
//! parity-tier: N (drift)

use kernel::decode::{self, Ic, Latent};
use kernel::detect::collision::CollisionRadius;
#[cfg(feature = "controls")]
use kernel::driver::advance::Cadence;
use kernel::driver::advance::Lent;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::march::march_with;
use kernel::driver::march::{WrapperReal, WrapperUniforms};
use kernel::driver::monitor::{larger, magnitude, relative, Monitor};
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::driver::project::ComProjection;
use kernel::generated::links::Defaults;
use kernel::occupant::euler::Euler;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::occupant::{Geom, State, Stepper};
use kernel::payload::{
    canonical_nan, drift_suspect, energy_drift, pb_dE_max, pb_dLz_max, sim_state_from_base,
    suspect_energy, suspect_lz, ReadParams, SimStateBase, SUSPECT_ENERGY_THRESHOLD,
    SUSPECT_LZ_THRESHOLD,
};
use kernel::physics::energy::{angular_momentum, energy};
use validation::drift::{
    close_encounter, figure_eight, ic_at, integrate_fixture, AsR, Fixture, EPS_DEFAULT, T_DEFAULT,
};
use validation::negative_control;

/// A precision the loop runs at.
trait P: WrapperReal + Into<f64> + std::fmt::Debug {
    const LABEL: &'static str;
    /// The unit roundoff `u`, half the spacing at 1.
    const U: f64;
}

impl P for f32 {
    const LABEL: &'static str = "f32";
    const U: f64 = f32::EPSILON as f64 / 2.0;
}

impl P for f64 {
    const LABEL: &'static str = "f64";
    const U: f64 = f64::EPSILON / 2.0;
}

/// A decoded IC at f64, from latent controls `z`.
fn decoded(z: [f64; 8]) -> Ic<f64> {
    decode::decode::<Defaults, f64>(&Latent::new(z)).ic
}

/// The default sim key's macro-step, one macro-step long.
fn one_step<R: P>() -> WrapperUniforms<R>
where
    f64: AsR<R>,
{
    let config = NsubConfig::DEFAULT;
    WrapperUniforms {
        dt_macro: 1e-3.to_r(),
        horizon_steps: 1,
        n_max: config.n_max,
        thresholds: thresholds(&config).expect("the default sim key generates"),
    }
}

// ── The COM projection ───────────────────────────────────────────────────────────────────────────────────────────

/// A cadence that does nothing: the march with no projection, the control's.
#[cfg(feature = "controls")]
struct Unprojected;

#[cfg(feature = "controls")]
impl<R> Cadence<R> for Unprojected {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
    fn done(&self) -> bool {
        false
    }
}

/// `x` widened to f64, exactly.
fn wide<R: P>(x: R) -> f64 {
    x.into()
}

/// `R_com = Σ mᵢrᵢ / M` and `P_com = Σ pᵢ`, each component formed in f64 from the exact values of the masses `m`,
/// positions `r` and momenta `p`.
fn com<R: P>(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> ([f64; 2], [f64; 2]) {
    let total: f64 = m.iter().map(|&x| wide(x)).sum();
    let c = [0, 1].map(|k| (0..3).map(|i| wide(m[i]) * wide(r[i][k])).sum::<f64>() / total);
    let q = [0, 1].map(|k| (0..3).map(|i| wide(p[i][k])).sum::<f64>());
    (c, q)
}

/// The largest position magnitude of `r` and the summed momentum magnitude of `p`: the scales the projection rounds
/// at.
fn scales<R: P>(r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> (f64, f64) {
    (
        r.iter()
            .flatten()
            .map(|&x| wide(x).abs())
            .fold(0.0, f64::max),
        p.iter().flatten().map(|&x| wide(x).abs()).sum(),
    )
}

/// Asserts that `R_com` and `P_com` of `(r, p)` under the masses `m` are zero to rounding: within `16u` of the
/// position and momentum scales `(r_scale, p_scale)` of the state the projection took (the larger of the start's and
/// the end's, [`scales`]), `u` the precision's unit roundoff; the projection's own rounding is a few `u` of each, the
/// subtracted `R_com` and `P_com` included.
fn check_com_zero<R: P>(
    what: &str,
    m: &[R; 3],
    r: &[[R; 2]; 3],
    p: &[[R; 2]; 3],
    (r_scale, p_scale): (f64, f64),
) {
    let (c, q) = com(m, r, p);
    let (r_tol, p_tol) = (16.0 * R::U * r_scale, 16.0 * R::U * p_scale);
    assert!(
        c.iter().all(|x| x.abs() <= r_tol),
        "{what} at {}: R_com = {c:?} is not zero to rounding (within {r_tol:e})",
        R::LABEL
    );
    assert!(
        q.iter().all(|x| x.abs() <= p_tol),
        "{what} at {}: P_com = {q:?} is not zero to rounding (within {p_tol:e})",
        R::LABEL
    );
}

/// The larger of two [`scales`].
fn wider(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0.max(b.0), a.1.max(b.1))
}

/// The IC `z` decodes to, moved off its centre of mass by `(0.37, −0.21)` and given the bulk velocity `(0.13, 0.29)`,
/// `pᵢ += mᵢ·V`, at `R`.
fn off_com<R: P>(z: [f64; 8]) -> Ic<R>
where
    f64: AsR<R>,
{
    let ic = decoded(z);
    let (c, v) = ([0.37, -0.21], [0.13, 0.29]);
    ic_at::<R>(&Ic {
        m: ic.m,
        r: ic.r.map(|[x, y]| [x + c[0], y + c[1]]),
        p: [0, 1, 2].map(|i| [ic.p[i][0] + ic.m[i] * v[0], ic.p[i][1] + ic.m[i] * v[1]]),
    })
}

/// The latent controls of the projection's ICs: a generic start, a near-collinear one and a rest start.
const Z: [[f64; 8]; 3] = [
    [0.3, -0.4, 0.2, -0.1, 0.25, 0.05, 0.1, -0.2],
    [-1.1, 0.9, -0.3, 0.4, 0.0, 0.2, -0.5, 0.6],
    [0.6, 0.2, 0.0, 0.0, 0.0, 0.0, 0.3, 0.1],
];

/// One macro-step of `A` at `R` from each off-CoM IC, with the wrapper's cadence: its `R_com` and `P_com` are zero.
fn one_step_projected<A: Stepper, R: P>(name: &str)
where
    f64: AsR<R>,
{
    for z in Z {
        let ic = off_com::<R>(z);
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        let out = march_with::<A, R, _>(
            &ic,
            &crate::march_support::grid::<A, _>(&one_step::<R>()),
            Lent(&mut cadence),
        )
        .0;
        let scale = wider(scales(&ic.r, &ic.p), scales(&out.r, &out.p));
        check_com_zero(&format!("{name} from {z:?}"), &ic.m, &out.r, &out.p, scale);
    }
}

// parity-tier: N (one-step)
#[test]
fn com_projection_after_one_step() {
    for_each_occupant::<f64>();
    for_each_occupant::<f32>();
}

/// [`one_step_projected`] for every occupant at `R`.
fn for_each_occupant<R: P>()
where
    f64: AsR<R>,
{
    one_step_projected::<Euler, R>("Euler");
    one_step_projected::<Kdk, R>("KDK");
    one_step_projected::<Yoshida4, R>("Yoshida-4");
    one_step_projected::<Yoshida6, R>("Yoshida-6");
    one_step_projected::<Rk4, R>("RK4");
}

negative_control!(
    com_projection_after_one_step,
    "the march with no projection keeps the CoM offset",
    expected = "is not zero to rounding",
    {
        let ic = off_com::<f64>(Z[0]);
        let out = march_with::<Kdk, f64, _>(
            &ic,
            &crate::march_support::grid::<Kdk, _>(&one_step::<f64>()),
            Lent(&mut Unprojected),
        )
        .0;
        let scale = wider(scales(&ic.r, &ic.p), scales(&out.r, &out.p));
        check_com_zero("KDK, unprojected", &ic.m, &out.r, &out.p, scale);
    }
);

/// The masses `m` with `m₀` and `m₂` exchanged and `m₁` halved: another state's masses.
fn altered<R: P>(m: [R; 3]) -> [R; 3]
where
    f64: AsR<R>,
{
    [m[2], (wide(m[1]) * 0.5).to_r(), m[0]]
}

/// Projects the off-CoM state of `z` whose masses are another state's ([`altered`]) with `cadence`, built from the
/// IC's own masses `m`, and asserts that the projection weighed by the masses the cadence cached: the projected
/// state's `R_com` and `P_com` under `m` are zero, `M` is `(m₀ + m₁) + m₂` bit for bit, the state's masses are
/// untouched, and the force evaluation is re-formed at the projected positions.
fn check_cached<R: P>(cadence: &WrapperCadence<R>, m: [R; 3], z: [f64; 8])
where
    f64: AsR<R>,
{
    let ic = off_com::<R>(z);
    let mut state = State {
        m: altered(m),
        r: ic.r,
        p: ic.p,
    };
    let mut geom = Geom::new(&state.m, &state.r);
    cadence.project(&mut state, &mut geom);
    let (c, q) = com(&m, &state.r, &state.p);
    let (r_scale, p_scale) = scales(&ic.r, &ic.p);
    assert!(
        c.iter().all(|x| x.abs() <= 16.0 * R::U * r_scale)
            && q.iter().all(|x| x.abs() <= 16.0 * R::U * p_scale),
        "at {}: the projection did not use the cached masses: R_com {c:?}, P_com {q:?} under the IC's masses",
        R::LABEL
    );
    let total = (m[0] + m[1]) + m[2];
    assert_eq!(
        wide(cadence.projection().total_mass()).to_bits(),
        wide(total).to_bits(),
        "at {}: M is not the cached (m0 + m1) + m2",
        R::LABEL
    );
    assert_eq!(
        cadence.projection().masses().map(wide::<R>),
        m.map(wide::<R>),
        "at {}: the projection's masses are not the IC's",
        R::LABEL
    );
    assert_eq!(
        state.m.map(wide::<R>),
        altered(m).map(wide::<R>),
        "at {}: the projection changed the masses",
        R::LABEL
    );
    assert_eq!(
        geom,
        Geom::new(&state.m, &state.r),
        "at {}: the force evaluation is not re-formed at the projected positions",
        R::LABEL
    );
}

/// The cadence of the IC of `z` at `R`, its projection formed from the IC's masses.
fn cadence_of<R: P>(z: [f64; 8]) -> (WrapperCadence<R>, [R; 3])
where
    f64: AsR<R>,
{
    let ic = ic_at::<R>(&decoded(z));
    (WrapperCadence::new(&ic.m, &ic.r, &ic.p), ic.m)
}

// parity-tier: N (one-step)
#[test]
fn com_projection_m_cached() {
    for z in Z {
        let (c, m) = cadence_of::<f64>(z);
        check_cached(&c, m, z);
        let (c, m) = cadence_of::<f32>(z);
        check_cached(&c, m, z);
    }
    // After a whole run the cadence's projection is still the one formed from the IC's masses.
    let ic = ic_at::<f64>(&decoded(Z[0]));
    let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    let mut key = one_step::<f64>();
    key.horizon_steps = 200;
    march_with::<Yoshida4, f64, _>(
        &ic,
        &crate::march_support::grid::<Yoshida4, _>(&key),
        Lent(&mut cadence),
    );
    assert_eq!(
        *cadence.projection(),
        ComProjection::new(&ic.m),
        "the projection changed during the run"
    );
}

negative_control!(
    com_projection_m_cached,
    "a projection formed from the state's masses, recomputed, weighs by the wrong masses",
    expected = "the projection did not use the cached masses",
    {
        let ic = ic_at::<f64>(&decoded(Z[0]));
        let other = altered(ic.m);
        let recomputed = WrapperCadence::new(&other, &ic.r, &ic.p);
        check_cached(&recomputed, ic.m, Z[0]);
    }
);

// ── The invariant monitor ────────────────────────────────────────────────────────────────────────────────────────

/// The rest start of the IC `z` decodes to: its masses and positions, every momentum 0.
fn rest_start(z: [f64; 8]) -> Ic<f64> {
    let ic = decoded(z);
    Ic {
        m: ic.m,
        r: ic.r,
        p: [[0.0; 2]; 3],
    }
}

/// Asserts that the run `cadence` followed from a rest start stored `E₀ ≠ 0` and `L_{z,0} = 0`, and that the floored
/// relative forms of its final and max drifts are finite at the floors `eps_e`, `eps_l`.
fn check_rest_start<R: P>(what: &str, cadence: &WrapperCadence<R>, eps_e: R, eps_l: R) {
    let m = cadence.monitor_state();
    assert!(
        wide(m.e_0()) != 0.0 && wide(m.lz_0()) == 0.0,
        "{what}: not a rest start: E_0 {:?}, L_z0 {:?}",
        m.e_0(),
        m.lz_0()
    );
    let forms = [
        ("δ_E final", m.delta_e_final(eps_e)),
        ("δ_E max", m.delta_e_max(eps_e)),
        ("δ_L final", m.delta_l_final(eps_l)),
        ("δ_L max", m.delta_l_max(eps_l)),
    ];
    for (name, x) in forms {
        assert!(
            wide(x).is_finite(),
            "{what}: {name} = {x:?} is not finite at L_z0 = 0"
        );
    }
}

/// A short run of `A` at `R` from the rest start of `z`: two time units, 2000 macro-steps.
fn rest_run<A: Stepper, R: P>(z: [f64; 8]) -> WrapperCadence<R>
where
    f64: AsR<R>,
{
    integrate_fixture::<A, R>(&Fixture {
        name: "a rest start",
        ic: rest_start(z),
        horizon: 2.0,
    })
    .1
}

#[test]
fn invariant_monitor_rest_start() {
    let eps = EPS_DEFAULT;
    for z in [Z[0], Z[2]] {
        check_rest_start("Euler f64", &rest_run::<Euler, f64>(z), eps, eps);
        check_rest_start("KDK f64", &rest_run::<Kdk, f64>(z), eps, eps);
        let e = eps as f32;
        check_rest_start("Euler f32", &rest_run::<Euler, f32>(z), e, e);
        check_rest_start("KDK f32", &rest_run::<Kdk, f32>(z), e, e);
    }
}

negative_control!(
    invariant_monitor_rest_start,
    "with no floor, δ_L of a rest start divides by L_z0 = 0",
    expected = "is not finite at L_z0 = 0",
    check_rest_start(
        "Euler f64, no floor",
        &rest_run::<Euler, f64>(Z[0]),
        EPS_DEFAULT,
        0.0
    )
);

/// The state `(m, r, s·p)`: the IC's with its momenta scaled by `s`.
fn scaled(ic: &Ic<f64>, s: f64) -> State<f64> {
    State {
        m: ic.m,
        r: ic.r,
        p: ic.p.map(|v| v.map(|x| x * s)),
    }
}

/// Feeds the monitor of `ic` the states of `trace`, each `ic`'s with its momenta scaled by the trace's factor, and
/// asserts that it latched the worst drifts and the last ones, and that the shape is a spike that recovered:
/// `max|ΔE| ≥ 10·|ΔE_final|` and `max|ΔL_z| ≥ 10·|ΔL_z final|`.
fn check_spike(ic: &Ic<f64>, trace: &[f64]) {
    let geom = Geom::new(&ic.m, &ic.r);
    let mut m = Monitor::new(&ic.m, &ic.r, &ic.p, &geom);
    let (mut de_max, mut dlz_max) = (0.0_f64, 0.0_f64);
    let (mut de, mut dlz) = (0.0, 0.0);
    for &s in trace {
        let st = scaled(ic, s);
        m.update(&st.m, &st.r, &st.p, &geom);
        de = energy(&st.m, &st.p, &geom.pair) - m.e_0();
        dlz = angular_momentum(&st.r, &st.p) - m.lz_0();
        de_max = de_max.max(de.abs());
        dlz_max = dlz_max.max(dlz.abs());
    }
    assert_eq!(
        [m.de_final(), m.de_max(), m.dlz_final(), m.dlz_max()].map(f64::to_bits),
        [de, de_max, dlz, dlz_max].map(f64::to_bits),
        "the monitor's latches are not the trace's final and worst drifts"
    );
    assert!(
        m.de_max() >= 10.0 * m.de_final().abs() && m.dlz_max() >= 10.0 * m.dlz_final().abs(),
        "max|ΔE| = {:e} is not ≫ |ΔE_final| = {:e}, or max|ΔL_z| = {:e} not ≫ |ΔL_z final| = {:e}",
        m.de_max(),
        m.de_final().abs(),
        m.dlz_max(),
        m.dlz_final().abs()
    );
}

/// A trace that spikes and recovers: small, a spike of half again the momenta at the third step, then back to
/// within 10⁻⁶.
const SPIKE: [f64; 6] = [1.000_001, 1.000_002, 1.5, 1.2, 1.000_003, 1.000_001];

#[test]
fn invariant_monitor_spike_then_recover() {
    check_spike(&decoded(Z[0]), &SPIKE);
    check_spike(&decoded(Z[1]), &SPIKE);
}

negative_control!(
    invariant_monitor_spike_then_recover,
    "a trace that ends at its spike, a secular drift, has max ≈ final",
    expected = "is not ≫ |ΔE_final|",
    check_spike(&decoded(Z[0]), &[1.000_001, 1.2, 1.5])
);

/// Asserts the monitor's helpers at their boundaries: `mag`, the magnitude, either side of 0 and at it; `max`, the
/// floor's larger, above, below, equal, and past a NaN, which it never takes; and the floor of `relative` below the
/// initial value's magnitude, at it and above it.
fn check_helpers(mag: fn(f64) -> f64, max: fn(f64, f64) -> f64) {
    assert_eq!(
        [mag(-2.5), mag(2.5), mag(0.0)],
        [2.5, 2.5, 0.0],
        "the magnitude is wrong"
    );
    assert_eq!(
        mag(-0.0).to_bits(),
        (-0.0_f64).to_bits(),
        "the magnitude of −0 is not itself"
    );
    assert_eq!(
        [max(1.0, 2.0), max(2.0, 1.0), max(1.0, f64::NAN)],
        [2.0, 2.0, 1.0],
        "the floor's larger is wrong"
    );
    assert_eq!(
        max(0.0, -0.0).to_bits(),
        0.0_f64.to_bits(),
        "the floor's larger replaces an equal value"
    );
    assert_eq!(
        [
            relative(1.0_f64, 0.5e-6, 1e-6),
            relative(1.0_f64, -1e-6, 1e-6),
            relative(1.0_f64, -2.0, 1e-6)
        ],
        [1e6, 1e6, 0.5],
        "the relative form's floor is wrong"
    );
}

#[test]
fn invariant_monitor_helpers() {
    check_helpers(magnitude, larger);
}

negative_control!(
    invariant_monitor_helpers,
    "a magnitude that keeps the sign is no magnitude",
    expected = "the magnitude is wrong",
    check_helpers(|x| x, larger)
);

// ── The drift suspect predicates, read at read time ──────────────────────────────────────────────────────────────

/// Asserts that none of `names`, the payload's stored struct members, packed words and stored entries, is a suspect
/// bit: none names `suspect`.
fn check_no_suspect_bits(names: &[String]) {
    if let Some(n) = names.iter().find(|n| n.to_lowercase().contains("suspect")) {
        panic!("the payload stores a suspect bit, `{n}`");
    }
}

/// The payload's stored names, by the read side's own generated writers and packed-word accessors: the base struct's
/// members as its `Debug` prints them, and `set_` writers of `crates/kernel/src/payload/generated.rs`, whose every stored
/// sub-field has one. `kernel` never reads the ledger itself (it is a build-dependency only), so the source generated
/// from it stands in; `crates/validation/tests/drift_proposals.rs`'s `drift_suspect_no_stored_bit_in_the_ledger`
/// reads the ledger.
fn stored_names() -> Vec<String> {
    let base = format!("{:?}", SimStateBase::default());
    let mut names: Vec<String> = base
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.chars().next().is_some_and(|c| c.is_alphabetic()))
        .map(str::to_owned)
        .collect();
    let source = include_str!("../src/payload/generated.rs");
    names.extend(
        source
            .split("pub fn set_")
            .skip(1)
            .filter_map(|rest| rest.split('(').next().map(str::to_owned)),
    );
    names
}

#[test]
fn drift_suspect_read_time_no_stored_bits() {
    let names = stored_names();
    assert!(
        names.iter().any(|n| n == "packed_b"),
        "the ledger's stored names hold no `packed_b`, the drift latches' word"
    );
    check_no_suspect_bits(&names);
}

negative_control!(
    drift_suspect_read_time_no_stored_bits,
    "a stored suspect flag is a suspect bit",
    expected = "the payload stores a suspect bit",
    {
        let mut names = stored_names();
        names.push("suspect_energy".to_owned());
        check_no_suspect_bits(&names);
    }
);

/// The read side's view of the stored `out`, with its masses `m`.
fn read(out: &SimStateBase, m: [f32; 3]) -> kernel::payload::SimState {
    let params = ReadParams {
        dt_macro: 1e-3,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 50_000,
        delta_sync: 0.125,
    };
    sim_state_from_base(out, [0; 4], false, canonical_nan(), false, m, &params)
}

/// Asserts that the run of `name`, whose occupant's profile has `symplectic`, stored as `out` with masses `m`, lights
/// `SUSPECT_ENERGY` when read, and that the predicates are the read side's over the stored latches: the relative drift
/// `dE_max / max(ε_E, |E_0|)` against `τ_E` and `dLz_max` against `τ_L`, with the occupant's flag carried beside them.
fn check_lit(name: &str, out: &SimStateBase, m: [f32; 3], symplectic: bool) {
    let eps = EPS_DEFAULT as f32;
    let s = read(out, m);
    let (de_max, dlz_max) = (pb_dE_max(out.packed_b), pb_dLz_max(out.packed_b));
    assert_eq!(
        (s.dE_max.to_bits(), s.dLz_max.to_bits(), s.E_0.to_bits()),
        (de_max.to_bits(), dlz_max.to_bits(), out.E_0.to_bits()),
        "{name}: the read side's latches are not the stored ones"
    );
    let suspect = drift_suspect(&s, eps, symplectic);
    assert_eq!(
        (suspect.energy, suspect.lz, suspect.reads_dynamics),
        (
            de_max / eps.max(out.E_0.abs()) > SUSPECT_ENERGY_THRESHOLD,
            dlz_max > SUSPECT_LZ_THRESHOLD,
            symplectic
        ),
        "{name}: the predicates are not the read of the stored latches"
    );
    assert_eq!(
        (suspect.energy, suspect.lz),
        (suspect_energy(s.dE_max, s.E_0, eps), suspect_lz(s.dLz_max)),
        "{name}: drift_suspect is not the two predicates"
    );
    assert!(
        suspect.energy,
        "{name}: Euler does not light SUSPECT_ENERGY: dE_max {de_max:e} over |E_0| {:e}",
        out.E_0.abs()
    );
}

/// The rest starts of the grid: `z_α`, `z_β` on 8 × 8 points of `[−1.4, 1.4]²`, the momentum controls 0.
fn rest_grid() -> Vec<[f64; 8]> {
    let at = |k: usize| -1.4 + 2.8 * (k as f64 + 0.5) / 8.0;
    (0..64)
        .map(|k| [at(k / 8), at(k % 8), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        .collect()
}

/// [`check_lit`] on the run of `A` at f32 from `fixture`.
fn lit<A: Stepper>(name: &str, fixture: &Fixture) {
    let (out, _) = integrate_fixture::<A, f32>(fixture);
    let m = ic_at::<f32>(&fixture.ic).m;
    check_lit(name, &out, m, A::profile().symplectic);
}

/// Euler lights `SUSPECT_ENERGY` everywhere, read as its bound, interacting states, where its secular drift has the
/// horizon to act: the 8 × 8 rest starts of [`rest_grid`] and dd tests 2 and 7. Over the whole latent cube it does not
/// (a sample that separates early stays under the threshold), so "everywhere" means those states, not the cube.
#[test]
fn drift_suspect_read_time_euler_everywhere() {
    for z in rest_grid() {
        let fixture = Fixture {
            name: "a rest start",
            ic: decoded(z),
            horizon: T_DEFAULT,
        };
        lit::<Euler>(&format!("Euler from the rest start {z:?}"), &fixture);
    }
    lit::<Euler>("Euler on test 2", &figure_eight());
    lit::<Euler>("Euler on test 7", &close_encounter());
}

negative_control!(
    drift_suspect_read_time_euler_everywhere,
    "KDK on test 2's orbit, its energy error at its oscillation, lights nothing",
    expected = "does not light SUSPECT_ENERGY",
    lit::<Kdk>("KDK on test 2", &figure_eight())
);

// ── dd test 7: the drift shape ───────────────────────────────────────────────────────────────────────────────────

/// The run of `A` at `R` from `fixture`: the stored `max|ΔE|`, the f16 latch, and the final drift read from the
/// stored state at f32, `H(r, p) − E_0` by the read side's `energy_drift`, with the live latches beside them.
fn shape<A: Stepper, R: P>(fixture: &Fixture) -> [f64; 4]
where
    f64: AsR<R>,
{
    let (out, cadence) = integrate_fixture::<A, R>(fixture);
    let narrow = |x: R| wide(x) as f32;
    let m = ic_at::<f32>(&fixture.ic).m;
    let final_read = energy_drift(
        out.r.map(|v| v.map(narrow)),
        out.p.map(|v| v.map(narrow)),
        m,
        narrow(out.E_0),
    );
    let live = cadence.monitor_state();
    [
        f64::from(pb_dE_max(out.packed_b)),
        f64::from(final_read).abs(),
        wide(live.de_max()),
        wide(live.de_final()).abs(),
    ]
}

/// Asserts that the run `name`'s maximum is at least ten times its final drift, the spike recovered.
fn check_shape(name: &str, max: f64, last: f64) {
    assert!(
        max >= 10.0 * last,
        "{name}: max|ΔE| = {max:e} is not ≫ |ΔE_final| = {last:e}"
    );
}

#[test]
fn close_encounter_drift_shape() {
    let fixture = close_encounter();
    // The stored latch against the final drift read from the stored state: KDK at both precisions and Yoshida-4 at
    // f64. Yoshida-4 and Yoshida-6 at f32 read 1.1× and 2×: their spikes sit at or below f32's round-off, so their
    // final drift is round-off too (dd_integrator §5 test 7), and Yoshida-6 at f64 falls under the f16 latch's floor.
    let stored = [
        ("KDK f32", shape::<Kdk, f32>(&fixture)),
        ("KDK f64", shape::<Kdk, f64>(&fixture)),
        ("Yoshida-4 f64", shape::<Yoshida4, f64>(&fixture)),
    ];
    for (name, [max, last, ..]) in stored {
        println!("{name}: stored max|ΔE| {max:e}, final read {last:e}");
        check_shape(&format!("{name}, stored"), max, last);
    }
    // Every symplectic occupant at f64 on its live latches: Yoshida-6's spike, 4.7e-9, is below the f16 latch's least
    // subnormal, so it is checked live.
    for (name, [.., max, last]) in [
        ("KDK f64", stored[1].1),
        ("Yoshida-4 f64", stored[2].1),
        ("Yoshida-6 f64", shape::<Yoshida6, f64>(&fixture)),
    ] {
        println!("{name}: live max|ΔE| {max:e}, final {last:e}");
        check_shape(&format!("{name}, live"), max, last);
    }
}

negative_control!(
    close_encounter_drift_shape,
    "test 2's orbit has no close encounter: KDK's max is a few times its final drift",
    expected = "is not ≫ |ΔE_final|",
    {
        let [max, last, ..] = shape::<Kdk, f64>(&figure_eight());
        check_shape("KDK f64 on test 2", max, last);
    }
);

/// A state with `M ≠ 1`, nonzero `E₀` and `L_{z,0}`, no value masked.
fn plain_state() -> State<f64> {
    State {
        m: [0.75, 1.5, 3.25],
        r: [[0.5, -1.5], [2.5, 0.25], [-3.0, 1.75]],
        p: [[1.25, -0.5], [-2.0, 3.0], [0.75, 1.5]],
    }
}

/// Checks `Monitor`'s four relative forms after one update from `plain_state`, at a floor under both invariants.
fn check_relative_forms(read: fn(&Monitor<f64>, f64) -> [f64; 4]) {
    let s = plain_state();
    let mut monitor = Monitor::new(&s.m, &s.r, &s.p, &Geom::new(&s.m, &s.r));
    let mut r = s.r;
    r[0][0] += 0.25;
    let mut p = s.p;
    p[1][1] -= 0.125;
    monitor.update(&s.m, &r, &p, &Geom::new(&s.m, &r));
    let eps = 1e-6;
    let want = [
        relative(monitor.de_final(), monitor.e_0(), eps),
        relative(monitor.de_max(), monitor.e_0(), eps),
        relative(monitor.dlz_final(), monitor.lz_0(), eps),
        relative(monitor.dlz_max(), monitor.lz_0(), eps),
    ];
    assert!(want.iter().all(|x| *x != 0.0), "each drift is nonzero");
    assert_eq!(read(&monitor, eps), want, "the relative forms");
}

fn relative_forms(m: &Monitor<f64>, eps: f64) -> [f64; 4] {
    [
        m.delta_e_final(eps),
        m.delta_e_max(eps),
        m.delta_l_final(eps),
        m.delta_l_max(eps),
    ]
}

#[test]
fn invariant_monitor_relative_forms() {
    check_relative_forms(relative_forms);
}

negative_control!(
    invariant_monitor_relative_forms,
    "forms that read zero",
    expected = "the relative forms",
    check_relative_forms(|_, _| [0.0; 4])
);

/// A velocity form of a projection.
type VelocityForm = fn(&ComProjection<f64>, &[[f64; 2]; 3]) -> [[f64; 2]; 3];

/// Checks the projection at `M ≠ 1`: `R_com` and `V_com` zero after it, each body's relative place kept.
fn check_velocity_form(project: VelocityForm) {
    let s = plain_state();
    let c = ComProjection::new(&s.m);
    let total: f64 = s.m.iter().sum();
    let got = project(&c, &s.r);
    let mean = [0, 1].map(|k| (0..3).map(|i| s.m[i] * s.r[i][k]).sum::<f64>() / total);
    let weighted = c.weighted_mean(&s.r);
    for k in 0..2 {
        assert!((weighted[k] - mean[k]).abs() < 1e-14, "the weighted mean");
    }
    for (i, body) in got.iter().enumerate() {
        for (k, v) in body.iter().enumerate() {
            assert!(
                (v - (s.r[i][k] - mean[k])).abs() < 1e-14,
                "the velocity form at [{i}][{k}]"
            );
        }
    }
}

// parity-tier: N (one-step)
#[test]
fn com_projection_velocity_form() {
    check_velocity_form(ComProjection::project_velocities);
}

negative_control!(
    com_projection_velocity_form,
    "a velocity form that does nothing",
    expected = "the velocity form",
    check_velocity_form(|_, v| *v)
);

/// Checks that the monitored fields come from the cadence, whatever the march's state held.
fn check_monitored(lz_0: fn(f32, f32) -> f32) {
    let fixture = figure_eight();
    let (out, cadence) = integrate_fixture::<Euler, f32>(&Fixture {
        horizon: 0.01,
        ..fixture
    });
    let mut stale = out;
    stale.Lz_0 = 99.0;
    let got = kernel::driver::cadence::monitored(stale, &cadence);
    assert_eq!(
        lz_0(got.Lz_0, cadence.monitor_state().lz_0()),
        cadence.monitor_state().lz_0(),
        "the stored L_z0"
    );
}

#[test]
fn invariant_monitor_stores_the_monitors_lz_0() {
    check_monitored(|got, _| got);
}

negative_control!(
    invariant_monitor_stores_the_monitors_lz_0,
    "the march's stale L_z0 kept",
    expected = "the stored L_z0",
    check_monitored(|_, _| 99.0)
);

/// Checks that a run with its word stores what `march` stores of the monitored fields.
fn check_word_run_monitored(
    march: fn(&Ic<f64>, &WrapperUniforms<f64>) -> kernel::payload::SimStateBaseOf<f64>,
) {
    let fixture = figure_eight();
    let u = validation::drift::sim_key::<f64>(0.25);
    let plain = kernel::driver::march::march_detecting::<Euler, f64>(
        &fixture.ic,
        &crate::march_support::grid::<Euler, _>(&u),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let got = march(&fixture.ic, &u);
    assert_ne!(plain.packed_b, 0, "the plain run latched a drift");
    assert_eq!(got.packed_b, plain.packed_b, "the word run's latches");
    assert_eq!(got.E_0, plain.E_0, "the word run's E_0");
    assert_eq!(got.Lz_0, plain.Lz_0, "the word run's L_z0");
}

fn word_run(ic: &Ic<f64>, u: &WrapperUniforms<f64>) -> kernel::payload::SimStateBaseOf<f64> {
    let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    let mut words = [kernel::payload::FreeGroupWord::default()];
    crate::march_support::word::<Euler, f64, _, _>(ic, u, &mut cadence, 0, &mut words[..])
}

#[test]
fn invariant_monitor_word_run_stores_its_latches() {
    check_word_run_monitored(word_run);
}

negative_control!(
    invariant_monitor_word_run_stores_its_latches,
    "a run whose latches were not written",
    expected = "the word run's latches",
    check_word_run_monitored(|ic, u| {
        let mut out = word_run(ic, u);
        out.packed_b = 0;
        out
    })
);

/// A cadence that keeps nothing.
struct Keeps;

impl<R> kernel::driver::advance::Cadence<R> for Keeps {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}
    fn done(&self) -> bool {
        false
    }
}

/// Checks that `finish` of a cadence that keeps nothing leaves the finished run's state as it was.
fn check_finish_leaves(
    finish: fn(kernel::payload::SimStateBaseOf<f64>) -> kernel::payload::SimStateBaseOf<f64>,
) {
    let fixture = figure_eight();
    let u = validation::drift::sim_key::<f64>(0.01);
    let out = march_with::<Euler, f64, _>(
        &fixture.ic,
        &crate::march_support::grid::<Euler, _>(&u),
        Lent(&mut Keeps),
    )
    .0;
    assert_ne!(out.r, [[0.0; 2]; 3], "the run has a state");
    assert!(finish(out) == out, "finish changed the state");
}

#[test]
fn invariant_monitor_finish_of_a_quiet_cadence() {
    use kernel::driver::advance::Cadence;
    check_finish_leaves(|out| Cadence::<f64>::finish(&Keeps, out));
}

negative_control!(
    invariant_monitor_finish_of_a_quiet_cadence,
    "a finish that clears the positions",
    expected = "finish changed the state",
    check_finish_leaves(|mut out| {
        out.r = [[0.0; 2]; 3];
        out
    })
);

// ── A non-finite measurement is kept (philosophy §4.3; payload §1, §2) ───────────────────────────────────────────────

/// Asserts the maximum's latch at its arms: raised, kept, a NaN or `∞` taking a finite maximum and staying past every
/// later value.
fn check_latched(latch: fn(f64, f64) -> f64) {
    assert_eq!(
        [latch(1.0, 2.0), latch(2.0, 1.0)],
        [2.0, 2.0],
        "the plain max"
    );
    assert!(latch(1.0, f64::NAN).is_nan(), "a NaN did not latch");
    assert!(
        latch(f64::NAN, 1.0).is_nan(),
        "a later value replaced a latched NaN"
    );
    assert!(
        latch(f64::NAN, f64::INFINITY).is_nan(),
        "an `∞` replaced a latched NaN"
    );
    assert_eq!(
        latch(1.0, f64::INFINITY),
        f64::INFINITY,
        "an `∞` did not latch"
    );
    assert_eq!(
        latch(f64::INFINITY, 1.0),
        f64::INFINITY,
        "a later value replaced an `∞`"
    );
    assert!(
        !latch(f64::INFINITY, f64::NAN).is_finite(),
        "a NaN took a latched `∞` finite"
    );
}

#[test]
fn invariant_monitor_latches_a_non_finite_value() {
    check_latched(kernel::driver::monitor::latched);
}

negative_control!(
    invariant_monitor_latches_a_non_finite_value,
    "the plain larger, which keeps its old value past a NaN",
    expected = "a NaN did not latch",
    check_latched(kernel::driver::monitor::larger)
);

/// A finite IC whose energy is non-finite on a finite state at f32: momenta whose squares overflow, so `E₀ = E(t) = +∞`
/// and each `ΔE` is NaN.
fn overflowing() -> Fixture {
    Fixture {
        name: "momenta whose squares overflow at f32",
        ic: Ic {
            m: [0.25, 0.25, 0.5],
            r: [[-0.5, -0.25], [0.5, -0.25], [0.0, 0.25]],
            p: [[3e19, 0.0], [-3e19, 0.0], [0.0, 0.0]],
        },
        horizon: 0.002,
    }
}

/// Two coincident bodies from rest: a zero separation, so `E₀` is `−∞` on a finite state.
fn coincident() -> Fixture {
    Fixture {
        name: "coincident bodies",
        ic: Ic {
            m: [0.25, 0.25, 0.5],
            r: [[0.0, 0.0], [0.0, 0.0], [0.0, 0.5]],
            p: [[0.0; 2]; 3],
        },
        horizon: 0.002,
    }
}

/// `out` is marked as a failed run, `detail` its code, its latches the defined 0.0 and nothing NaN in `packed_b`.
fn check_failed(name: &str, out: &SimStateBase, detail: u32) {
    use kernel::payload::{sd_detail, sd_state, STATE_SIM_FAILED};
    assert_eq!(
        sd_state(out.packed_a),
        STATE_SIM_FAILED,
        "{name}: not marked failed"
    );
    assert_eq!(sd_detail(out.packed_a), detail, "{name}: the detail");
    assert_eq!(
        (
            pb_dE_max(out.packed_b).to_bits(),
            pb_dLz_max(out.packed_b).to_bits()
        ),
        (0, 0),
        "{name}: the failed-state latches"
    );
}

/// A run whose `E₀` is not finite fails before its first step (`kernel::driver::failure`): the cadence records the
/// failure at step ordinal 0 with detail 2, a non-finite derived quantity on a finite state, no step is taken, and the
/// stored `E_0` is its failed-state value 0.0, never the `±∞` that failed it. Before the failure path ended the march
/// at its first failure, the march ran on, so coincident bodies read 0 on the NaN state it ended in.
fn check_failed_at_ic(name: &str, fixture: &Fixture) {
    use kernel::detect::label::Fired;
    use kernel::payload::tm_t_end_step;
    let (out, cadence) = integrate_fixture::<Kdk, f32>(fixture);
    assert!(
        !cadence.monitor_state().e_0().is_finite(),
        "{name}: the fixture's E₀ is finite"
    );
    assert_eq!(
        kernel::driver::advance::Cadence::failure(&cadence),
        Fired::at(0, 2),
        "{name}: the cadence's record"
    );
    assert_eq!(
        (tm_t_end_step(out.times), out.total_substeps),
        (0, 0),
        "{name}: a step was taken"
    );
    assert!(
        out.r.iter().chain(&out.p).flatten().all(|x| x.is_finite()),
        "{name}: the stored state"
    );
    assert_eq!(out.E_0.to_bits(), 0, "{name}: the stored E_0");
    check_failed(name, &out, 2);
}

#[test]
fn invariant_monitor_marks_a_non_finite_run_failed() {
    check_failed_at_ic("a non-finite energy on a finite state", &overflowing());
    check_failed_at_ic("coincident bodies", &coincident());
    // A healthy run keeps its measured latches and its label.
    let (out, cadence) = integrate_fixture::<Kdk, f32>(&figure_eight());
    assert!(!cadence.monitor_state().non_finite());
    assert_eq!(
        kernel::payload::sd_state(out.packed_a),
        kernel::payload::STATE_BOUNDED
    );
    assert!(
        pb_dE_max(out.packed_b) > 0.0,
        "a healthy run's latch was zeroed"
    );
}

/// The cause the cadence's per-step detection reads on a state (`kernel::driver::failure::Detector::state`), at each
/// of `r`'s and `p`'s components taken non-finite in turn: 0 for a NaN, either sign, even beside a `±∞`; 1 for a `±∞`;
/// and on a finite state none, which a failure of a quantity derived from it makes 2 (payload §2).
fn cadence_cause(o: &SimStateBase) -> u32 {
    let mut d = kernel::driver::failure::Detector::new();
    if d.state(1, &o.r, &o.p) {
        d.failure().detail
    } else {
        2
    }
}

fn check_detail(read: fn(&SimStateBase) -> u32) {
    let (out, _) = integrate_fixture::<Kdk, f32>(&overflowing());
    let detail = |o: SimStateBase| read(&o);
    assert_eq!(detail(out), 2, "a finite state");
    let neg_nan = f32::from_bits(0xFFC0_0000);
    for (i, j) in [(0, 0), (2, 1)] {
        for (name, v, want) in [
            ("+inf", f32::INFINITY, 1),
            ("-inf", f32::NEG_INFINITY, 1),
            ("NaN", f32::NAN, 0),
            ("signed NaN", neg_nan, 0),
        ] {
            let mut in_r = out;
            in_r.r[i][j] = v;
            assert_eq!(detail(in_r), want, "{name} in r[{i}][{j}]");
            let mut in_p = out;
            in_p.p[i][j] = v;
            assert_eq!(detail(in_p), want, "{name} in p[{i}][{j}]");
        }
    }
    let mut both = out;
    both.r[0][0] = f32::INFINITY;
    both.p[2][1] = f32::NAN;
    assert_eq!(detail(both), 0, "a NaN beside an `∞`");
}

#[test]
fn invariant_monitor_failed_detail_reads_nan_and_inf() {
    check_detail(cadence_cause);
}

negative_control!(
    invariant_monitor_failed_detail_reads_nan_and_inf,
    "a run marked with no detail of its own",
    expected = "+inf in r[0][0]",
    check_detail(|o| {
        let mut blank = *o;
        blank.r = [[0.0; 2]; 3];
        blank.p = [[0.0; 2]; 3];
        cadence_cause(&blank)
    })
);

negative_control!(
    invariant_monitor_marks_a_non_finite_run_failed,
    "a healthy run read as failed",
    expected = "not marked failed",
    {
        let (out, _) = integrate_fixture::<Kdk, f32>(&figure_eight());
        check_failed("a healthy run", &out, 2);
    }
);

/// The CoM projection and the invariant monitor, from integrator_contract Part 1, dd_integrator §3.4,
/// §3.5, §5, not from the implementation. Every energy and `L_z` here is written out in this file from dd §3.5's
/// formula; the kernel's `physics::energy` is never the reference.
/// - A worked projection in exact dyadics, and `R_com`, `P_com` zero to rounding after every `STEP` of a
///   whole run, each occupant at f32 and f64 (`com_projection_*`).
/// - The projection changes `E` by exactly `−|P|²/2M` and `L_z` by exactly `−R × P`, the removed modes'
///   own terms, on states carrying a large drift, so nothing restores either (`projection_restores_nothing`).
/// - `E₀`, `L_{z,0}` by hand before the loop; the accumulation is post-projection, at every substep,
///   signed final, unsigned max; the relative forms' floors (`invariant_monitor_*`).
/// - The predicates' relative energy and absolute `L_z`, read from the latches alone, and the `symplectic`
///   flag carried (`drift_suspect_read_time_*`); Euler lighting on bound states with momentum, the domain
///   "bound, interacting states" (`drift_suspect_euler_on_bound_states`).
///
/// **Domain** (pitfalls §10): `com_projection_every_step` holds over the first steps of dd test 7's fixture; the
/// rounding bounds are multiples of the unit roundoff at the state's own scale.
///
/// parity-tier: N (drift)
mod com_and_invariant_monitor {
    use kernel::driver::advance::Lent;

    use kernel::decode::{self, Ic, Latent};
    use kernel::driver::advance::Cadence;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::march_with;
    use kernel::driver::march::{WrapperReal, WrapperUniforms};
    use kernel::driver::monitor::{relative, Monitor};
    use kernel::driver::nsub_table::{thresholds, NsubConfig};
    use kernel::driver::project::ComProjection;
    use kernel::generated::links::Defaults;
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{Geom, State, Stepper};
    use kernel::payload::{
        suspect_energy, suspect_lz, DriftSuspect, SimState, SUSPECT_ENERGY_THRESHOLD,
        SUSPECT_LZ_THRESHOLD,
    };
    use validation::decode_f32_eps::SplitMix;
    use validation::drift::{
        close_encounter, figure_eight, ic_at, integrate_fixture, AsR, Fixture,
    };
    use validation::negative_control;

    trait P: WrapperReal + Into<f64> + std::fmt::Debug {
        const U: f64;
    }
    impl P for f32 {
        const U: f64 = f32::EPSILON as f64 / 2.0;
    }
    impl P for f64 {
        const U: f64 = f64::EPSILON / 2.0;
    }

    type V = [[f64; 2]; 3];

    /// dd §3.5's `E = Σ ‖pᵢ‖²/2mᵢ − Σ_{i<j} mᵢmⱼ/rᵢⱼ`, written out.
    fn hand_energy(m: &[f64; 3], r: &V, p: &V) -> f64 {
        let kin: f64 = (0..3)
            .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
            .sum();
        let pot: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| {
                let (dx, dy) = (r[i][0] - r[j][0], r[i][1] - r[j][1]);
                m[i] * m[j] / (dx * dx + dy * dy).sqrt()
            })
            .sum();
        kin - pot
    }

    /// dd §3.5's `L_z = Σ (xᵢ p_{y,i} − yᵢ p_{x,i})`, written out.
    fn hand_lz(r: &V, p: &V) -> f64 {
        (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum()
    }

    /// `(R_com, P_com)`, written out from the spec's statement.
    fn hand_com(m: &[f64; 3], r: &V, p: &V) -> ([f64; 2], [f64; 2]) {
        let total: f64 = m.iter().sum();
        let mean = |k: usize| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>() / total;
        let sum = |k: usize| (0..3).map(|i| p[i][k]).sum::<f64>();
        ([mean(0), mean(1)], [sum(0), sum(1)])
    }

    fn wide<R: P>(v: &[[R; 2]; 3]) -> V {
        v.map(|a| a.map(Into::into))
    }

    fn wide_m<R: P>(m: &[R; 3]) -> [f64; 3] {
        m.map(Into::into)
    }

    /// Worked in exact dyadics: `m = (1, 2, 5)`, `M = 8`.
    const M: [f64; 3] = [1.0, 2.0, 5.0];
    const R0: V = [[1.0, 0.0], [0.0, 1.0], [3.0, -1.0]];
    const P0: V = [[1.0, 2.0], [3.0, -4.0], [4.0, 2.0]];

    /// `S = (16, −3)`, so `R_com = (2, −3/8)`; `P_com = (8, 0)`, so `pᵢ − (mᵢ/8)·(8, 0) = pᵢ − (mᵢ, 0)`.
    const R1: V = [[-1.0, 0.375], [-2.0, 1.375], [1.0, -0.625]];
    const P1: V = [[0.0, 2.0], [1.0, -4.0], [-1.0, 2.0]];

    fn check_worked(project: fn(&[f64; 3], &V, &V) -> (V, V)) {
        let (r, p) = project(&M, &R0, &P0);
        assert_eq!((r, p), (R1, P1), "the projection is not the worked one");
    }

    fn the_projection(m: &[f64; 3], r: &V, p: &V) -> (V, V) {
        ComProjection::new(m).project(r, p)
    }

    // parity-tier: N (one-step)
    #[test]
    fn com_projection_worked() {
        check_worked(the_projection);
        let f32_case = ComProjection::new(&M.map(|x| x as f32));
        let (r, p) = f32_case.project(
            &R0.map(|v| v.map(|x| x as f32)),
            &P0.map(|v| v.map(|x| x as f32)),
        );
        assert_eq!(
            (wide(&r), wide(&p)),
            (R1, P1),
            "f32: the projection is not the worked one"
        );
        assert_eq!(ComProjection::new(&M).total_mass(), 8.0);
    }

    negative_control!(
        com_projection_worked,
        "a momentum projection that subtracts P/3, equal weights, not mᵢ/M",
        expected = "not the worked one",
        check_worked(|m, r, p| {
            let (rr, _) = the_projection(m, r, p);
            let q = hand_com(m, r, p).1;
            (
                rr,
                [0, 1, 2].map(|i| [p[i][0] - q[0] / 3.0, p[i][1] - q[1] / 3.0]),
            )
        })
    );

    /// The velocity form, worked: `V_com = Σ mᵢvᵢ/M`, the masses `(1, 2, 5)`, the velocities `R0`.
    fn check_velocity(project: fn(&V) -> V) {
        assert_eq!(project(&R0), R1, "vᵢ − V_com is not the worked one");
    }

    // parity-tier: N (one-step)
    #[test]
    fn com_projection_velocity_worked() {
        check_velocity(|v| ComProjection::new(&M).project_velocities(v));
    }

    negative_control!(
        com_projection_velocity_worked,
        "an unweighted mean is not V_com",
        expected = "is not the worked one",
        check_velocity(|v| ComProjection::new(&[1.0, 1.0, 1.0]).project_velocities(v))
    );

    /// A cadence around the loop's own, checking after every internal step: `R_com`, `P_com` zero to rounding, and the
    /// monitor's drifts equal to the ones written out here on the state the step leaves, with its own latches.
    struct Audited<R> {
        inner: WrapperCadence<R>,
        e_0: f64,
        lz_0: f64,
        de_max: f64,
        dlz_max: f64,
        steps: u32,
    }

    impl<R: P> Audited<R> {
        fn new(ic: &Ic<R>) -> Self {
            let (m, r, p) = (wide_m(&ic.m), wide(&ic.r), wide(&ic.p));
            Audited {
                inner: WrapperCadence::new(&ic.m, &ic.r, &ic.p),
                e_0: hand_energy(&m, &r, &p),
                lz_0: hand_lz(&r, &p),
                de_max: 0.0,
                dlz_max: 0.0,
                steps: 0,
            }
        }
    }

    impl<R: P> Cadence<R> for Audited<R> {
        fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
            self.inner.after_step(state, geom);
            self.steps += 1;
            let (m, r, p) = (wide_m(&state.m), wide(&state.r), wide(&state.p));
            let (c, q) = hand_com(&m, &r, &p);
            let reach = |v: &V| v.iter().flatten().fold(0f64, |a, x| a.max(x.abs()));
            let (rs, ps) = (reach(&r), reach(&p));
            // The sums' rounding: a few units at each term's scale; the projected state is formed at `R`.
            let bound = 16.0 * R::U;
            assert!(
                c[0].abs().max(c[1].abs()) <= bound * rs,
                "step {}: R_com {c:?} is not zero to rounding at scale {rs:e}",
                self.steps
            );
            assert!(
                q[0].abs().max(q[1].abs()) <= bound * ps,
                "step {}: P_com {q:?} is not zero to rounding at scale {ps:e}",
                self.steps
            );
            let (de, dlz) = (
                hand_energy(&m, &r, &p) - self.e_0,
                hand_lz(&r, &p) - self.lz_0,
            );
            self.de_max = self.de_max.max(de.abs());
            self.dlz_max = self.dlz_max.max(dlz.abs());
        }
        fn done(&self) -> bool {
            false
        }
    }

    fn key<R: P>(dt: f64, steps: u32) -> WrapperUniforms<R>
    where
        f64: AsR<R>,
    {
        let config = NsubConfig::DEFAULT;
        WrapperUniforms {
            dt_macro: dt.to_r(),
            horizon_steps: steps,
            n_max: config.n_max,
            thresholds: thresholds(&config).expect("the default sim key generates"),
        }
    }

    /// `ic` with a bulk offset and momentum, so the first projection has something to remove.
    fn off_com<R: P>(fixture: &Fixture) -> Ic<R>
    where
        f64: AsR<R>,
    {
        let mut ic = fixture.ic;
        for i in 0..3 {
            ic.r[i] = [ic.r[i][0] + 0.75, ic.r[i][1] - 0.5];
            ic.p[i] = [ic.p[i][0] + ic.m[i] * 0.25, ic.p[i][1] - ic.m[i] * 0.125];
        }
        ic_at::<R>(&ic)
    }

    fn audit<A: Stepper, R: P>(steps: u32)
    where
        f64: AsR<R>,
    {
        let ic = off_com::<R>(&close_encounter());
        let mut cadence = Audited::new(&ic);
        march_with::<A, R, _>(
            &ic,
            &crate::march_support::grid::<A, _>(&key::<R>(1e-3, steps)),
            Lent(&mut cadence),
        );
        assert!(
            cadence.steps >= steps,
            "the cadence ran {} steps",
            cadence.steps
        );
        // The monitor latched what the state after each projected step gave: to the arithmetic's difference, the rounding
        // of `E` and `L_z` at `R` against the same sums at f64.
        let live = cadence.inner.monitor_state();
        let scale = 1.0 + cadence.e_0.abs();
        let tol = 64.0 * R::U * scale;
        let (de, dlz): (f64, f64) = (live.de_max().into(), live.dlz_max().into());
        assert!(
            (de - cadence.de_max).abs() <= tol,
            "max|ΔE|: the monitor's {de:e}, the state's after each projected step {:e}",
            cadence.de_max
        );
        assert!(
            (dlz - cadence.dlz_max).abs() <= tol,
            "max|ΔL_z|: the monitor's {dlz:e}, the state's after each projected step {:e}",
            cadence.dlz_max
        );
    }

    // parity-tier: N (one-step)
    #[test]
    fn com_projection_every_step() {
        audit::<Euler, f64>(2000);
        audit::<Kdk, f64>(2000);
        audit::<Yoshida4, f64>(2000);
        audit::<Yoshida6, f64>(2000);
        audit::<Rk4, f64>(2000);
        audit::<Euler, f32>(2000);
        audit::<Kdk, f32>(2000);
        audit::<Yoshida4, f32>(2000);
        audit::<Yoshida6, f32>(2000);
        audit::<Rk4, f32>(2000);
    }

    /// A march that doesn't project: its `R_com` stays at the offset the audit must catch.
    #[cfg(feature = "controls")]
    struct Unprojected<R> {
        audit: Audited<R>,
    }

    #[cfg(feature = "controls")]
    impl<R: P> Cadence<R> for Unprojected<R> {
        fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
            // The audit's cadence projects a copy, so the audit's check reads this one's state unprojected.
            let (m, r, p) = (wide_m(&state.m), wide(&state.r), wide(&state.p));
            let (c, _) = hand_com(&m, &r, &p);
            let _ = geom;
            assert!(
                c[0].abs() <= 16.0 * R::U,
                "R_com {c:?} is not zero to rounding"
            );
            self.audit.steps += 1;
        }
        fn done(&self) -> bool {
            false
        }
    }

    negative_control!(
        com_projection_every_step,
        "a march with the projection left out keeps its offset",
        expected = "is not zero to rounding",
        {
            let ic = off_com::<f64>(&close_encounter());
            let mut cadence = Unprojected {
                audit: Audited::new(&ic),
            };
            march_with::<Kdk, f64, _>(
                &ic,
                &crate::march_support::grid::<Kdk, _>(&key::<f64>(1e-3, 2)),
                Lent(&mut cadence),
            );
        }
    );

    /// A state drawn from `rng`, with a bulk offset and momentum.
    fn drawn(rng: &mut SplitMix) -> (State<f64>, f64) {
        let mut d = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
        let m = [d(0.1, 2.0), d(0.1, 2.0), d(0.1, 2.0)];
        let r = [
            [d(-3.0, 3.0), d(-3.0, 3.0)],
            [d(-3.0, 3.0), d(-3.0, 3.0)],
            [d(-3.0, 3.0), d(-3.0, 3.0)],
        ];
        let p = [
            [d(-3.0, 3.0), d(-3.0, 3.0)],
            [d(-3.0, 3.0), d(-3.0, 3.0)],
            [d(-3.0, 3.0), d(-3.0, 3.0)],
        ];
        let total = m.iter().sum();
        (State { m, r, p }, total)
    }

    /// Removing the bulk modes changes `E` by `−|P|²/2M` and `L_z` by `−R × P`, nothing more (Σwᵢ = 1, Σpᵢ = P): the
    /// projection neither restores nor rescales either.
    fn check_restores_nothing(project: fn(&State<f64>) -> State<f64>) {
        let mut rng = SplitMix::new(0x5305);
        for _ in 0..512 {
            let (s, total) = drawn(&mut rng);
            let out = project(&s);
            let (c, q) = hand_com(&s.m, &s.r, &s.p);
            let (e0, e1) = (
                hand_energy(&s.m, &s.r, &s.p),
                hand_energy(&out.m, &out.r, &out.p),
            );
            let (l0, l1) = (hand_lz(&s.r, &s.p), hand_lz(&out.r, &out.p));
            let want_e = e0 - (q[0] * q[0] + q[1] * q[1]) / (2.0 * total);
            let want_l = l0 - (c[0] * q[1] - c[1] * q[0]);
            // Each sum has a dozen terms of up to the scale below, so a few hundred units of its largest.
            let scale =
                1.0 + e0.abs() + l0.abs() + q[0].abs() * q[0].abs() + q[1].abs() * q[1].abs();
            let tol = 512.0 * f64::EPSILON * scale * (1.0 + 1.0 / s.m[0].min(s.m[1]).min(s.m[2]));
            assert!(
                (e1 - want_e).abs() <= tol,
                "E after the projection is {e1}, not E − |P|²/2M = {want_e}"
            );
            assert!(
                (l1 - want_l).abs() <= tol,
                "L_z after the projection is {l1}, not L_z − R × P = {want_l}"
            );
        }
    }

    fn through_the_cadence(s: &State<f64>) -> State<f64> {
        let mut out = *s;
        let mut geom = Geom::new(&s.m, &s.r);
        WrapperCadence::new(&s.m, &s.r, &s.p).project(&mut out, &mut geom);
        out
    }

    // parity-tier: N (one-step)
    #[test]
    fn projection_restores_nothing() {
        check_restores_nothing(through_the_cadence);
    }

    negative_control!(
        projection_restores_nothing,
        "a projection that then rescales the momenta to put the kinetic energy back",
        expected = "E after the projection",
        check_restores_nothing(|s| {
            let mut out = through_the_cadence(s);
            let kin = |p: &V| -> f64 {
                (0..3)
                    .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * s.m[i]))
                    .sum()
            };
            let k = (kin(&s.p) / kin(&out.p).max(1e-300)).sqrt();
            out.p = out.p.map(|v| v.map(|x| k * x));
            out
        })
    );

    /// Stored before the loop, on the IC as given (with its bulk momentum, which the first projection removes), by hand.
    fn check_references(r: &V, p: &V) {
        let cadence = WrapperCadence::new(&M, r, p);
        let m = cadence.monitor_state();
        // `E = 5/2 + 25/4 + 20/10 − (2/√2 + 5/√5 + 10/√13)`, `L_z = 2 − 3 + 10`, each term by hand.
        let e = 2.5 + 6.25 + 2.0 - (2.0 / 2f64.sqrt() + 5.0 / 5f64.sqrt() + 10.0 / 13f64.sqrt());
        assert!(
            (m.e_0() - e).abs() <= 16.0 * f64::EPSILON * e.abs(),
            "E₀ {} ≠ {e}",
            m.e_0()
        );
        assert_eq!(m.lz_0(), 9.0, "L_{{z,0}}");
        assert_eq!(
            (m.de_final(), m.de_max(), m.dlz_final(), m.dlz_max()),
            (0.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn invariant_monitor_references_by_hand() {
        check_references(&R0, &P0);
    }

    negative_control!(
        invariant_monitor_references_by_hand,
        "references taken after the projection lose the bulk term",
        expected = "≠",
        check_references(&R1, &P1)
    );

    /// Post-projection: from a state with a bulk momentum, the first step's `ΔE` holds `−|P|²/2M`; a monitor reading
    /// before the projection would show about 0 there. `dt` is small enough that the step itself adds far less.
    fn check_post_projection(read_before_projection: bool) {
        let dt = 1e-9;
        let (m, r, p) = (M, R0, P0);
        let geom = Geom::new(&m, &r);
        let mut cadence = WrapperCadence::new(&m, &r, &p);
        let (mut state, mut g) = Kdk::step(&State { m, r, p }, dt, &geom);
        let before = hand_energy(&m, &state.r, &state.p) - hand_energy(&m, &r, &p);
        cadence.after_step(&mut state, &mut g);
        let got = if read_before_projection {
            before
        } else {
            cadence.monitor_state().de_final()
        };
        let (_, q) = hand_com(&m, &r, &p);
        let want = -(q[0] * q[0] + q[1] * q[1]) / (2.0 * 8.0);
        assert!(
            (got - want).abs() <= 1e-6,
            "ΔE after the first step is {got}, not the post-projection {want}"
        );
        assert_eq!(cadence.invocations(), 1);
    }

    #[test]
    fn invariant_monitor_is_post_projection() {
        check_post_projection(false);
    }

    negative_control!(
        invariant_monitor_is_post_projection,
        "the drift read before the projection misses the removed bulk term",
        expected = "not the post-projection",
        check_post_projection(true)
    );

    /// A trace of momentum scales from a state with no bulk momentum: `ΔE` and `ΔL_z` are signed, the maxima unsigned, whichever
    /// way the excursion went, and each final the last one.
    fn check_signed(read_final: fn(&Monitor<f64>) -> f64) {
        // `Σp = 0`, so the projection leaves `E` and `L_z` but for rounding.
        let m = [1.0, 1.0, 1.0];
        let r: V = [[-1.0, 0.0], [1.0, 0.0], [0.0, 2.0]];
        let p: V = [[0.25, 0.5], [0.25, -1.0], [-0.5, 0.5]];
        let mut cadence = WrapperCadence::new(&m, &r, &p);
        let (e0, l0) = (hand_energy(&m, &r, &p), hand_lz(&r, &p));
        let mut worst = (0f64, 0f64);
        let mut last = (0f64, 0f64);
        // Scales below 1 lower E and move L_z toward 0, so ΔE < 0 and ΔL_z has L₀'s opposite sign.
        for s in [0.5, 0.25, 0.75, 0.875] {
            let q = p.map(|v| v.map(|x| s * x));
            let mut state = State { m, r, p: q };
            let mut g = Geom::new(&m, &r);
            cadence.after_step(&mut state, &mut g);
            last = (hand_energy(&m, &r, &q) - e0, hand_lz(&r, &q) - l0);
            worst = (worst.0.max(last.0.abs()), worst.1.max(last.1.abs()));
        }
        let live = cadence.monitor_state();
        let close = |a: f64, b: f64| (a - b).abs() <= 64.0 * f64::EPSILON * (1.0 + b.abs());
        assert!(
            last.0 < 0.0,
            "the fixture's final ΔE must be negative: {}",
            last.0
        );
        assert!(
            close(read_final(live), last.0),
            "ΔE_final {} ≠ {}",
            read_final(live),
            last.0
        );
        assert!(
            close(live.dlz_final(), last.1),
            "ΔL_z final {} ≠ {}",
            live.dlz_final(),
            last.1
        );
        assert!(
            close(live.de_max(), worst.0),
            "max|ΔE| {} ≠ {}",
            live.de_max(),
            worst.0
        );
        assert!(
            close(live.dlz_max(), worst.1),
            "max|ΔL_z| {} ≠ {}",
            live.dlz_max(),
            worst.1
        );
        assert!(live.de_max() > live.de_final().abs());
    }

    #[test]
    fn invariant_monitor_signed_final_unsigned_max() {
        check_signed(|m| m.de_final());
    }

    negative_control!(
        invariant_monitor_signed_final_unsigned_max,
        "an unsigned final is not ΔE_final",
        expected = "ΔE_final",
        check_signed(|m| m.de_final().abs())
    );

    /// `δ = Δ / max(ε, |X₀|)`: the sign of `Δ` kept, `|X₀|` for a negative reference, the floor where `|X₀| < ε`.
    fn check_floors(relative: fn(f64, f64, f64) -> f64) {
        let eps = 1e-6f64;
        assert_eq!(relative(-3.0, -2.0, eps), -1.5, "|E₀| over the floor");
        assert_eq!(relative(3.0, 2.0, eps), 1.5);
        assert_eq!(
            relative(1e-6, 0.0, eps),
            1.0,
            "a rest start's L_z,0 = 0 reads the floor"
        );
        assert_eq!(
            relative(1e-6, -1e-9, eps),
            1.0,
            "|X₀| under the floor reads the floor"
        );
        assert_eq!(relative(-1e-6, 1e-9, eps), -1.0);
        assert!(relative(1.0, 0.0, eps).is_finite());
    }

    #[test]
    fn invariant_monitor_relative_floors() {
        check_floors(relative);
    }

    negative_control!(
        invariant_monitor_relative_floors,
        "no floor: a rest start divides by zero",
        expected = "reads the floor",
        check_floors(|d, i, _| d / i.abs())
    );

    // ── The predicates ──────────────────────────────────────────────────────────────────────────────────────────────

    fn tau_e() -> f32 {
        SUSPECT_ENERGY_THRESHOLD
    }

    fn tau_l() -> f32 {
        SUSPECT_LZ_THRESHOLD
    }

    /// Energy-suspect on the **relative** drift: one latch lights a small `|E₀|` and not a large one, either sign, and a
    /// rest-start `E₀ = 0` reads the floor.
    fn check_energy_relative(predicate: fn(f32, f32, f32) -> bool) {
        let (t, eps) = (tau_e(), 1e-6f32);
        let de = 8.0 * t;
        assert!(predicate(de, 1.0, eps), "δE = 8τ at E₀ = 1 is not lit");
        assert!(predicate(de, -1.0, eps), "δE = 8τ at E₀ = −1 is not lit");
        assert!(!predicate(de, 64.0, eps), "δE = τ/8 at E₀ = 64 is lit");
        assert!(!predicate(de, -64.0, eps), "δE = τ/8 at E₀ = −64 is lit");
        assert!(
            predicate(8.0 * t * eps, 0.0, eps),
            "δE = 8τ at the floor is not lit"
        );
        assert!(
            !predicate(t * eps / 8.0, 0.0, eps),
            "δE = τ/8 at the floor is lit"
        );
        assert!(!predicate(t, 0.0, 1024.0), "a raised ε_E must lower δE");
        assert!(!predicate(f32::NAN, 1.0, eps), "a NaN latch reads lit");
    }

    #[test]
    fn drift_suspect_read_time_energy_is_relative() {
        check_energy_relative(suspect_energy);
    }

    negative_control!(
        drift_suspect_read_time_energy_is_relative,
        "an energy predicate on the absolute drift",
        expected = "is lit",
        check_energy_relative(|de, _, _| de > tau_e())
    );

    /// `L_z`-suspect on the **absolute** drift: the latch alone decides, in the read side's predicate.
    fn check_lz_absolute(predicate: fn(f32) -> bool) {
        let t = tau_l();
        assert!(predicate(2.0 * t), "2τ is not lit");
        assert!(!predicate(t / 2.0), "τ/2 is lit");
        assert!(!predicate(f32::NAN), "a NaN latch is lit");
    }

    #[test]
    fn drift_suspect_read_time_lz_is_absolute() {
        check_lz_absolute(suspect_lz);
    }

    negative_control!(
        drift_suspect_read_time_lz_is_absolute,
        "a threshold 8 times higher leaves 2τ unlit",
        expected = "is not lit",
        check_lz_absolute(|d| d > 8.0 * tau_l())
    );

    /// The read side's whole predicate, from the stored state: it reads `dE_reg_max` (the regularised drift's latch),
    /// `E_0`, `dLz_max`, not `r`, `p`, `Lz_0` or the Cartesian `dE_max`, so moving those moves
    /// nothing; and the flag it carries is the one it is given, the occupant's.
    fn check_latches(read: fn(&SimState, f32, bool) -> DriftSuspect) {
        let t = tau_e();
        let eps = 1e-6f32;
        let mut s = read_state();
        s.E_0 = 1.0;
        s.Lz_0 = 1.0;
        s.dE_reg_max = 8.0 * t;
        s.dLz_max = tau_l() / 2.0;
        let want = read(&s, eps, true);
        assert_eq!(
            (want.energy, want.lz, want.reads_dynamics),
            (true, false, true)
        );
        let mut moved = s;
        moved.r = [[9.0, 9.0]; 3];
        moved.p = [[-7.0, 7.0]; 3];
        moved.Lz_0 = 1e6;
        moved.dE_max = 0.0;
        assert_eq!(
            read(&moved, eps, true),
            want,
            "the predicate moved with r, p or Lz_0"
        );
        let lit = kernel::payload::SimState {
            dLz_max: 2.0 * tau_l(),
            ..s
        };
        assert!(read(&lit, eps, true).lz);
        assert!(!read(&s, eps, false).reads_dynamics);
        // integrator contract Part 2: the flag the consumer reads is the profile's.
        let flags = [
            Euler::profile().symplectic,
            Rk4::profile().symplectic,
            Kdk::profile().symplectic,
            Yoshida4::profile().symplectic,
            Yoshida6::profile().symplectic,
        ];
        assert_eq!(flags, [false, false, true, true, true]);
    }

    #[test]
    fn drift_suspect_read_time_reads_only_the_latches() {
        check_latches(kernel::payload::drift_suspect);
    }

    negative_control!(
        drift_suspect_read_time_reads_only_the_latches,
        "an L_z predicate that reads Lz_0 moves with it",
        expected = "moved with r, p or Lz_0",
        check_latches(|s, eps, symplectic| DriftSuspect {
            lz: s.dLz_max * s.Lz_0.abs() > tau_l(),
            ..kernel::payload::drift_suspect(s, eps, symplectic)
        })
    );

    fn read_state() -> kernel::payload::SimState {
        let fixture = figure_eight();
        let short = Fixture {
            horizon: 1.0,
            ..fixture
        };
        let (out, _) = integrate_fixture::<Kdk, f32>(&short);
        let params = kernel::payload::ReadParams {
            dt_macro: 1e-3,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            delta_sync: 0.125,
        };
        kernel::payload::sim_state_from_base(
            &out,
            [0; 4],
            false,
            kernel::payload::canonical_nan(),
            false,
            ic_at::<f32>(&short.ic).m,
            &params,
        )
    }

    /// The domain is "bound, interacting states". Draws from the latent cube near rest, keeping those with
    /// `E₀ < 0` whose bodies are all still within `SEPARATION` of each other at the end of the run: Euler at f32 lights
    /// `SUSPECT_ENERGY` on each.
    fn check_lights_bound_states<A: Stepper>() {
        const SEPARATION: f64 = 8.0;
        let mut rng = SplitMix::new(0x0626);
        let (mut kept, mut lit, mut least) = (0u32, 0u32, f64::MAX);
        for k in 0..1024 {
            // The momentum controls within a band about rest: a full-range draw is almost never bound.
            let band = [0.05, 0.1, 0.2, 0.4][k % 4];
            let z: [f64; 8] = core::array::from_fn(|i| {
                let reach = if i < 2 { 1.5 } else { band };
                f64::from(rng.uniform(-reach, reach))
            });
            let ic = decode::decode::<Defaults, f64>(&Latent::new(z)).ic;
            if hand_energy(&ic.m, &ic.r, &ic.p) >= 0.0 {
                continue;
            }
            let fixture = Fixture {
                name: "a bound draw",
                ic,
                horizon: 50.0,
            };
            let (out, _) = integrate_fixture::<A, f32>(&fixture);
            let r = wide(&out.r);
            let far = [(0, 1), (0, 2), (1, 2)].iter().fold(0f64, |a, &(i, j)| {
                let (dx, dy) = (r[i][0] - r[j][0], r[i][1] - r[j][1]);
                a.max((dx * dx + dy * dy).sqrt())
            });
            if far > SEPARATION {
                continue;
            }
            kept += 1;
            let de = kernel::payload::pb_dE_max(out.packed_b);
            let rel = f64::from(de) / 1e-6f64.max(f64::from(out.E_0.abs()));
            least = least.min(rel);
            lit += u32::from(suspect_energy(de, out.E_0, 1e-6));
        }
        println!("bound draws kept {kept}, lit {lit}, least relative stored dE_max {least:e}");
        assert!(kept >= 16, "too few bound draws to say anything: {kept}");
        assert_eq!(
            lit, kept,
            "the occupant left some bound draws unlit, least δE {least:e}"
        );
    }

    #[test]
    fn drift_suspect_euler_on_bound_states() {
        check_lights_bound_states::<Euler>();
    }

    negative_control!(
        drift_suspect_euler_on_bound_states,
        "KDK's energy error stays under the threshold on most of them",
        expected = "left some bound draws unlit",
        check_lights_bound_states::<Kdk>()
    );
}
