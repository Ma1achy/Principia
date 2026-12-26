//! The engine-side Inspector (`engine::inspector`; TASK-M3-19): a clicked IC integrated through the shared kernel at
//! f64 on the CPU, one `Inspector` type for the IC Inspector and the trajectory viewer, with the RK45 reference beside
//! it.
//!
//! Pass criteria, fixed before the first run:
//! - **The shared kernel at f64**: the Inspector's `SimState` is `computeIC`'s, bit for bit; its path has
//!   `t_end_step + 1` states, the IC first and, on these runs, which reach their horizon, the `SimState`'s `(r, p)`
//!   last, bit for bit.
//! - **A click is the post-flip UV**: a click at `(x, y)` on a `W × H` canvas inspects `(x/W, 1 − y/H)`, the same
//!   inspection as that UV given directly.
//! - **The reference beside it**: on the figure-eight over one period `T₈`, under RK4 at the horizon's `dt_macro`
//!   (`10⁻³`), the reference (`rtol = atol = 10⁻¹²`) reaches every boundary the path has, and the kernel's path is
//!   within `10⁻⁸` of it at every boundary. RK4's global error at that step is of order `10⁻¹¹` on this orbit and the
//!   reference's below it, so `10⁻⁸` holds both with room; a first-order march (Euler) misses it by decades.
//! - **Under an occupant that owns its time mapping** (Heggie × RK4, at the test values `kernel`'s `heggie_seam`
//!   takes): the Inspector's `SimState` is `computeIC`'s under the same occupant, bit for bit; the path has a state at
//!   every accepted step, its times never decreasing, every sync boundary `k·Δ_sync` among them exactly, to the horizon
//!   (`T = 1`, eight boundaries of `Δ_sync = 1/8`), and more than two states a boundary; and the reference reaches
//!   every one of them. The divergence is reported, not asserted.
//! - **A drift is never read off a NaN**: an IC with a NaN in a position has no `E₀`, so neither path reports an
//!   energy drift (`None`), never a drift of 0; and the reductions keep a NaN (`nan_max`).
//! - **Both views read one inspection**: the trajectory viewer's real-space paths are the path's positions, one per
//!   state.

use kernel::chart::Latent;
use kernel::generated::links::Defaults;
use kernel::occupant::rk4::Rk4;
use render::raster::Grid;

use engine::contract::sim_config::{
    Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use engine::first_slice::Quad;
use engine::inspector::{nan_max, Inspection, Inspector};
use engine::picking::Screen;
use engine::precision::rk45::{Rk45End, Rk45Params};
use engine::precision::{compute_ic, SimState64};
use engine::trajectory::{FigureEight, Provider};
use validation::negative_control;

fn latent() -> Latent<f32> {
    let eight = |k: f32| core::array::from_fn(|i| k * (i as f32 - 3.5) / 8.0);
    Latent {
        z0: eight(1.0),
        q1: eight(0.5),
        q2: eight(-0.25),
    }
}

const T: f64 = 1.0;

fn key(t: f64) -> SimConfig {
    let quad = Quad {
        chart: latent(),
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(t),
        ..quad.sim_key()
    }
}

fn reference() -> Rk45Params {
    Rk45Params {
        rtol: 1e-12,
        atol: 1e-12,
        max_steps: 1_000_000,
    }
}

fn inspector(t: f64) -> Inspector<Latent<f32>> {
    Inspector {
        chart: latent(),
        sim_key: key(t),
        reference: reference(),
    }
}

fn bits(s: &SimState64) -> String {
    format!("{s:?}")
}

const UV: [f64; 2] = [0.3, 0.6];

// ── The shared kernel at f64 ─────────────────────────────────────────────────────────────────────────────────────

fn check_shared_kernel(got: &Inspection, sim_state: &SimState64) {
    assert_eq!(
        bits(&got.sim_state),
        bits(sim_state),
        "the Inspector's SimState is not computeIC's, bit for bit"
    );
    let steps = got.t_end_step() as usize;
    assert_eq!(
        got.path.len(),
        steps + 1,
        "the path has {} states for {steps} macro-steps",
        got.path.len()
    );
    for (k, t) in got.times.iter().enumerate() {
        assert_eq!(
            *t,
            k as f64 * got.dt_macro,
            "the path's state {k} is not at macro-step {k}'s time"
        );
    }
    assert_eq!(
        format!("{:?}", got.path[0].r),
        format!("{:?}", got.ic.r),
        "the path does not start at the IC"
    );
    let last = got.path.last().unwrap();
    assert_eq!(
        format!("{:?}", (last.r, last.p)),
        format!("{:?}", (got.sim_state.r, got.sim_state.p)),
        "the path does not end at the SimState"
    );
}

#[test]
fn inspector_shared_kernel_compute_ic() {
    let got = inspector(T).inspect::<Defaults, Rk4>(UV).unwrap();
    let want = compute_ic::<Latent<f32>, Defaults, Rk4>(&latent(), UV, &key(T)).unwrap();
    println!(
        "inspected {UV:?}: t_end_step {}, {} path states, reference {:?}, largest divergence {:.3e}",
        got.t_end_step(),
        got.path.len(),
        got.reference.end,
        got.divergence().into_iter().fold(0.0, nan_max)
    );
    check_shared_kernel(&got, &want);
}

negative_control!(
    inspector_shared_kernel_compute_ic,
    "the f32 instantiation's march, widened, is not the f64 kernel's",
    expected = "is not computeIC's",
    {
        let got = inspector(T).inspect::<Defaults, Rk4>(UV).unwrap();
        let out = kernel::stage::decode::sample_with::<Latent<f32>, Defaults, f32>(
            &latent(),
            UV[0] as f32,
            UV[1] as f32,
            None,
        );
        let s =
            engine::first_slice::march::<Rk4>(&out.ic, &engine::first_slice::uniforms(T).unwrap());
        let w = |v: [[f32; 2]; 3]| v.map(|x| x.map(f64::from));
        let widened = SimState64 {
            r: w(s.r),
            p: w(s.p),
            ..got.sim_state
        };
        check_shared_kernel(&got, &widened)
    }
);

// ── A click is the post-flip UV ──────────────────────────────────────────────────────────────────────────────────

fn screen() -> Screen {
    Screen {
        canvas: [200.0, 100.0],
        grid: Grid::new([4, 2], 3, 0, 5).expect("the picking grid"),
        z: [0.0; 8],
    }
}

fn check_click(at: [f64; 2], want_uv: [f64; 2]) {
    let i = inspector(T);
    let clicked = i
        .click::<Defaults, Rk4>(&screen(), at)
        .unwrap()
        .expect("a click on the canvas");
    assert_eq!(
        clicked.uv,
        Some(want_uv),
        "the click at {at:?} does not inspect {want_uv:?}"
    );
    let direct = i.inspect::<Defaults, Rk4>(want_uv).unwrap();
    assert_eq!(
        bits(&clicked.sim_state),
        bits(&direct.sim_state),
        "the click's inspection is not the UV's"
    );
    assert!(
        i.click::<Defaults, Rk4>(&screen(), [-1.0, 0.0])
            .unwrap()
            .is_none(),
        "a click off the canvas inspects"
    );
}

#[test]
fn inspector_shared_kernel_click() {
    check_click([60.0, 40.0], [0.3, 0.6]);
}

negative_control!(
    inspector_shared_kernel_click,
    "the UV unflipped, Y-down, as the event gives it",
    expected = "does not inspect",
    check_click([60.0, 40.0], [0.3, 0.4])
);

// ── The reference beside it ──────────────────────────────────────────────────────────────────────────────────────

fn check_reference(got: &Inspection) {
    let reference = &got.reference;
    assert_eq!(
        reference.end,
        Rk45End::Reached,
        "the reference did not reach the path's end"
    );
    assert_eq!(
        reference.states.len(),
        got.path.len(),
        "the reference is not at every boundary of the path"
    );
    let divergence = got.divergence();
    let worst = divergence.iter().copied().fold(0.0, nan_max);
    let (kernel_drift, reference_drift) = got.energy_drift();
    println!(
        "figure-eight over T₈: {} boundaries, t_end {:.6}, largest divergence {worst:.3e}, |ΔE| kernel {kernel_drift:?}, \
         reference {:?}",
        divergence.len(),
        got.t_end(),
        reference_drift
    );
    assert!(
        worst <= 1e-8,
        "the kernel's path is {worst:.3e} from the reference"
    );
}

fn figure_eight() -> (Inspector<Latent<f32>>, kernel::decode::Ic<f64>) {
    let f = FigureEight::new();
    (inspector(f.quantum()), f.start())
}

#[test]
fn inspector_shared_kernel_reference() {
    let (i, ic) = figure_eight();
    let got = i.inspect_state::<Rk4>(&ic).unwrap();
    check_reference(&got);
}

negative_control!(
    inspector_shared_kernel_reference,
    "a first-order march is far from the reference",
    expected = "from the reference",
    {
        let (i, ic) = figure_eight();
        check_reference(
            &i.inspect_state::<kernel::occupant::euler::Euler>(&ic)
                .unwrap(),
        )
    }
);

// ── Both views read one inspection ───────────────────────────────────────────────────────────────────────────────

fn check_views(got: &Inspection, bodies: &[Vec<[f64; 2]>; 3]) {
    for (k, body) in bodies.iter().enumerate() {
        assert_eq!(
            body.len(),
            got.path.len(),
            "body {k}'s path has {} points for {} states",
            body.len(),
            got.path.len()
        );
        for (j, (point, state)) in body.iter().zip(&got.path).enumerate() {
            assert_eq!(
                *point, state.r[k],
                "body {k}'s point {j} is not the path's position"
            );
        }
    }
}

#[test]
fn inspector_shared_kernel_one_inspection() {
    let got = inspector(T).inspect::<Defaults, Rk4>(UV).unwrap();
    check_views(&got, &got.bodies());
}

negative_control!(
    inspector_shared_kernel_one_inspection,
    "the paths of another IC",
    expected = "is not the path's position",
    {
        let got = inspector(T).inspect::<Defaults, Rk4>(UV).unwrap();
        let other = inspector(T).inspect::<Defaults, Rk4>([0.31, 0.6]).unwrap();
        check_views(&got, &other.bodies())
    }
);

// ── Under an occupant that owns its time mapping ─────────────────────────────────────────────────────────────────

/// Heggie's step-control values as `kernel`'s `heggie_seam` test takes them: test inputs, not calibrations.
struct Values;

impl kernel::regularisation::heggie::HgConfig for Values {
    fn params<R: kernel::regularisation::az::AzReal>(
        delta_sync: R,
        eta: R,
    ) -> kernel::regularisation::heggie::HgParams<R> {
        kernel::regularisation::heggie::HgParams {
            eta,
            delta_sync,
            delta_ref: R::at_width(0.125, 0.125),
            tiny: R::at_width(1e-37, 1e-300),
            predictive_f: R::at_width(0.02, 0.02),
            step_budget_rate: R::at_width(1e7, 1e7),
            n_min: 1_000_000,
            clamp: true,
            secant_tries: 4,
            bisect_tries: 64,
            time: kernel::regularisation::heggie::DEFAULT_TIME,
        }
    }
}

type HeggieRk4 =
    kernel::regularisation::Composed<Rk4, kernel::regularisation::heggie::Heggie<Values>>;

/// The sync quantum of [`Values`].
const DELTA_SYNC: f64 = 0.125;

fn check_heggie(got: &Inspection, sim_state: &SimState64) {
    assert_eq!(
        bits(&got.sim_state),
        bits(sim_state),
        "the Inspector's SimState is not computeIC's under Heggie, bit for bit"
    );
    check_heggie_times(&got.times);
    assert_eq!(
        got.path.len(),
        got.times.len(),
        "the path has {} states for {} times",
        got.path.len(),
        got.times.len()
    );
    assert_eq!(
        got.reference.end,
        Rk45End::Reached,
        "the reference did not reach the path's end"
    );
    assert_eq!(
        got.reference.states.len(),
        got.path.len(),
        "the reference is not at every state of the path"
    );
}

/// A regularised path's times, one per accepted step: from 0, never decreasing, every sync boundary among them at
/// `k·Δ_sync` exactly, ending on the last, and steps between the boundaries.
fn check_heggie_times(times: &[f64]) {
    let boundaries = (T / DELTA_SYNC) as usize;
    assert_eq!(times.first(), Some(&0.0), "the path does not start at 0");
    // Not strictly: a landing's last bisected step can stop an ulp short of the boundary, and its time rounds onto it.
    if let Some(i) = times.windows(2).position(|w| w[0] > w[1]) {
        panic!(
            "the path's times decrease: {} then {} at state {i}",
            times[i],
            times[i + 1]
        );
    }
    for k in 0..=boundaries {
        let at = k as f64 * DELTA_SYNC;
        assert!(
            times.contains(&at),
            "the path has no state at sync boundary {k}"
        );
    }
    assert_eq!(
        times.last(),
        Some(&(boundaries as f64 * DELTA_SYNC)),
        "the path does not end on the last boundary"
    );
    assert!(
        times.len() > 2 * (boundaries + 1),
        "the path is not dense: {} states for {boundaries} sync boundaries",
        times.len()
    );
}

mod heggie_path_at_landings_only {
    use super::*;
    negative_control!(
        inspector_shared_kernel_heggie,
        "a path recorded at the sync boundaries alone",
        expected = "the path is not dense",
        check_heggie_times(
            &(0..=(T / DELTA_SYNC) as usize)
                .map(|k| k as f64 * DELTA_SYNC)
                .collect::<Vec<_>>()
        )
    );
}

#[test]
fn inspector_shared_kernel_heggie() {
    let got = inspector(T).inspect::<Defaults, HeggieRk4>(UV).unwrap();
    let want = compute_ic::<Latent<f32>, Defaults, HeggieRk4>(&latent(), UV, &key(T)).unwrap();
    println!(
        "Heggie × RK4 at {UV:?}: state {}, {} path states at {:?}, largest divergence from the reference {:.3e}",
        kernel::payload::sd_state(got.sim_state.packed_a),
        got.path.len(),
        got.times,
        got.divergence().into_iter().fold(0.0, nan_max)
    );
    check_heggie(&got, &want);
}

negative_control!(
    inspector_shared_kernel_heggie,
    "the stepper's computeIC is not Heggie's",
    expected = "is not computeIC's under Heggie",
    {
        let got = inspector(T).inspect::<Defaults, HeggieRk4>(UV).unwrap();
        let rk4 = compute_ic::<Latent<f32>, Defaults, Rk4>(&latent(), UV, &key(T)).unwrap();
        check_heggie(&got, &rk4)
    }
);

// ── A drift is never read off a NaN ──────────────────────────────────────────────────────────────────────────────

fn nan_ic() -> kernel::decode::Ic<f64> {
    let mut ic = FigureEight::new().start();
    ic.r[0][0] = f64::NAN;
    ic
}

fn check_no_drift(drift: (Option<f64>, Option<f64>)) {
    assert_eq!(
        drift.0, None,
        "a NaN IC's kernel path reports a drift of {:?}",
        drift.0
    );
    assert_eq!(
        drift.1, None,
        "a NaN IC's reference reports a drift of {:?}",
        drift.1
    );
}

#[test]
fn inspector_shared_kernel_nan_drift() {
    let got = inspector(T).inspect_state::<Rk4>(&nan_ic()).unwrap();
    println!(
        "NaN IC: {} path states, reference {:?} with {} states, drift {:?}",
        got.path.len(),
        got.reference.end,
        got.reference.states.len(),
        got.energy_drift()
    );
    assert!(nan_max(0.0, f64::NAN).is_nan(), "the reduction drops a NaN");
    check_no_drift(got.energy_drift());
}

negative_control!(
    inspector_shared_kernel_nan_drift,
    "the drift as the f64::max fold read it, which drops the NaN and reads 0",
    expected = "reports a drift of Some(0.0)",
    {
        let got = inspector(T).inspect_state::<Rk4>(&nan_ic()).unwrap();
        let e0 = engine::precision::rk45::energy(&got.path[0]);
        let old = |states: &[kernel::occupant::State<f64>]| {
            Some(
                states
                    .iter()
                    .map(|s| (engine::precision::rk45::energy(s) - e0).abs())
                    .fold(0.0, f64::max),
            )
        };
        check_no_drift((old(&got.path), old(&got.reference.states)))
    }
);

// ── Listen's analysis (`engine::inspector::sonify`; principia_listen.md §1 to §4, §6, §7, §9) ─────────────────────
//
// Pass criteria, fixed before the first run (each is the acceptance test's own number):
// - **listen_spectrum**: the figure-eight from its standard ICs over t ≤ 60 at the defaults gives its four strongest
//   lines in exact 2:1, 3:2 and 4:3 ratios (ascending: each step's ratio within ±5 cents of 2, 3/2, 4/3); a channel
//   with no line stays below 0.05 of the other on their shared scale.
// - **listen_winding_sign**: time-reversing the run swaps the sides: each line's level on one side forwards equals its
//   level on the other reversed to 1 %; forwards the strongest line's two sides differ by more than 1 %.
// - **listen_signal**: the winding θ's own spectrum has a line at 2× the winding rate above 1 % of its strongest, e^{iθ}'s
//   has none above 0.1 %; Listen's voiced lines are one; Lagrange rotating at the defaults over t ≤ 60 voices one line
//   with a level above the 15 % minimum; Angles only voices none at level 0.
// - **sonify_input_is_theta_phi**: under Angles only the spectrum of a run is unchanged to 10⁻⁶ of its peak by turning the run rigidly
//   at a steady rate (the angles θ, φ do not see the rotation; the resampler interpolates positions, a chord for an
//   arc, hence 10⁻⁶ and not rounding); the default signal's changes by more than 10⁻³ of its peak.
// - **sonify_pitch_ratio**: a system and its scaled copy name the same interval between their top two lines and
//   agree on their ratio to 0.01 ¢.
// - **listen_no_silent_run**: every moving run with t_end > 0 has at least one voiced line at the defaults.
// - **listen_scale_invariance**: the scaled copy's voiced lines agree in Hz to 0.1 Hz and its four effect inputs to
//   10⁻⁹ relative; Lagrange rotating at shift 0 voices 3√3/(2π)·220 Hz within ±5 ¢; a bound run at E = −10⁻⁴ is shifted
//   past −8 octaves with its strongest line in 110–880 Hz; t_c's branch is Bound below E = 0 and Unbound at and above.
// - **listen_follow**: past t_end follow voices nothing; the three windows' spans at the head times match §4's
//   formulas to 10⁻¹²; with no head the sound is the whole run's chord.
// - **listen_loudness**: by none × RK4, the pair RMS_FLOOR was measured by, the L₆₀ that the floor is 10 × of lies
//   within the range of L₆₀ over Lagrange rotating and its 24 starts with one coordinate or momentum one unit in the
//   last place off, and the floor is above every one of them and below the perturbed one (body 2's v_x × 1.01). By the
//   pair the app marches, Lagrange rotating under Angles only reads level 0 and the perturbed one sounds. The level is
//   √min(1, rms/0.1) clamped. The orbit is unstable, so L₆₀ is rounding grown over 60 time units: the ensemble's spread
//   is its tolerance. Don't hold it to a percentage of the record: most one-unit nudges leave a 1 % band.

use engine::exact;
use engine::inspector::sonify::{
    self, cents, effect_inputs, fft, fit_shift, hz, interval, series, start_at, Branch, Channels,
    Listen, Listening, Rms, Run, Settings, Signal, Spectrum, WindowKind,
};
use kernel::decode::Ic;

const FIG8_V: [f64; 2] = [-0.93240737, -0.86473146];

fn eight_ic(vx1: f64, vscale: f64) -> Ic<f64> {
    let s = 1.0 / 3f64.sqrt();
    let r1 = [-0.97000436, 0.24308753];
    let m = [1.0 / 3.0; 3];
    let v = |k: f64, i: usize| -FIG8_V[i] * s / 2.0 * k;
    let v0 = [v(vx1, 0) * vscale, v(1.0, 1) * vscale];
    let v1 = [v(1.0, 0) * vscale, v(1.0, 1) * vscale];
    let v2 = [FIG8_V[0] * s * vscale, FIG8_V[1] * s * vscale];
    Ic {
        m,
        r: [r1, [-r1[0], -r1[1]], [0.0, 0.0]],
        p: [v0, v1, v2].map(|v| [v[0] / 3.0, v[1] / 3.0]),
    }
}

fn burrau_ic() -> Ic<f64> {
    let m = [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0];
    let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
    let c = [
        (0..3).map(|i| m[i] * r[i][0]).sum::<f64>(),
        (0..3).map(|i| m[i] * r[i][1]).sum::<f64>(),
    ];
    Ic {
        m,
        r: r.map(|p| [p[0] - c[0], p[1] - c[1]]),
        p: [[0.0; 2]; 3],
    }
}

fn lagrange_ic(vx1: f64) -> Ic<f64> {
    let omega = (1.0 / (3.0 * 3f64.sqrt())).sqrt();
    let r: [[f64; 2]; 3] = core::array::from_fn(|i| {
        // Correctly rounded: a platform's cosine here is a unit off on some, and the unstable orbit shows it.
        let (sin, cos) = exact::sin_cos(2.0 * core::f64::consts::PI * i as f64 / 3.0);
        [cos, sin]
    });
    Ic {
        m: [1.0 / 3.0; 3],
        r,
        p: core::array::from_fn(|i| {
            // Body 1's v_x is 0 in this orientation, so ×1.01 there changes nothing: the perturbed body is body 2's.
            let k = if i == 1 { vx1 } else { 1.0 };
            [-omega * r[i][1] * k / 3.0, omega * r[i][0] / 3.0]
        }),
    }
}

/// The figure-eight's ICs with their velocities scaled to the energy `target`: `E = k²·KE + PE`.
fn eight_at_energy(target: f64) -> Ic<f64> {
    let one = eight_ic(1.0, 1.0);
    let sample = Run::of_states(
        &[0.0],
        &[kernel::occupant::State {
            m: one.m,
            r: one.r,
            p: one.p,
        }],
    );
    let (e, _) = sample.energy_and_inertia();
    let ke: f64 = (0..3)
        .map(|b| 0.5 * sample.m[b] * (sample.v[0][b][0].powi(2) + sample.v[0][b][1].powi(2)))
        .sum();
    let k = ((target - (e - ke)) / ke).sqrt();
    eight_ic(1.0, k)
}

fn run_of(ic: &Ic<f64>, t: f64) -> Run {
    Run::of_ic(ic, &key(t)).unwrap()
}

/// The run with every body turned about the origin by `rate·t`: the shape does not see it.
fn turned(run: &Run, rate: f64) -> Run {
    let spin = |p: [f64; 2], a: f64| {
        [
            p[0] * a.cos() - p[1] * a.sin(),
            p[0] * a.sin() + p[1] * a.cos(),
        ]
    };
    let mut out = run.clone();
    for (i, t) in run.t.iter().enumerate() {
        for b in 0..3 {
            out.r[i][b] = spin(run.r[i][b], rate * t);
        }
    }
    out
}

/// The run reversed in time.
fn reversed(run: &Run) -> Run {
    let end = run.t_end();
    let n = run.t.len();
    Run {
        m: run.m,
        t: (0..n).map(|i| end - run.t[n - 1 - i]).collect(),
        r: (0..n).map(|i| run.r[n - 1 - i]).collect(),
        v: (0..n)
            .map(|i| run.v[n - 1 - i].map(|v| [-v[0], -v[1]]))
            .collect(),
    }
}

/// The system scaled by `a`: positions × a, velocities × a^{−1/2}, times × a^{3/2}.
fn scaled(run: &Run, a: f64) -> Run {
    Run {
        m: run.m,
        t: run.t.iter().map(|t| t * a.powf(1.5)).collect(),
        r: run
            .r
            .iter()
            .map(|s| s.map(|p| [p[0] * a, p[1] * a]))
            .collect(),
        v: run
            .v
            .iter()
            .map(|s| s.map(|p| p.map(|x| x / a.sqrt())))
            .collect(),
    }
}

/// A run whose shape sphere path is `θ(t), φ(t)` and whose triangle turns by `ψ(t)`, made from the Jacobi vectors.
fn synthetic(t_end: f64, n: usize, angles: impl Fn(f64) -> (f64, f64, f64)) -> Run {
    let m = [1.0 / 3.0; 3];
    let (m01, mu_rho, mu_lambda): (f64, f64, f64) = (2.0 / 3.0, 1.0 / 6.0, 2.0 / 9.0);
    let mut run = Run {
        m,
        t: vec![],
        r: vec![],
        v: vec![],
    };
    for k in 0..n {
        let t = t_end * k as f64 / (n - 1) as f64;
        let (theta, phi, psi) = angles(t);
        let (n1, n2, n3) = (phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos());
        let (a2, b2) = ((1.0 + n1) / 2.0, (1.0 - n1) / 2.0);
        let rel = n3.atan2(n2);
        let rho = [
            a2.sqrt() / mu_rho.sqrt() * psi.cos(),
            a2.sqrt() / mu_rho.sqrt() * psi.sin(),
        ];
        let lam = [
            b2.sqrt() / mu_lambda.sqrt() * (psi + rel).cos(),
            b2.sqrt() / mu_lambda.sqrt() * (psi + rel).sin(),
        ];
        let r0 = [-m[1] / m01 * rho[0], -m[1] / m01 * rho[1]];
        let r1 = [r0[0] + rho[0], r0[1] + rho[1]];
        run.t.push(t);
        run.r.push([r0, r1, lam]);
        run.v.push([[0.0; 2]; 3]);
    }
    run
}

fn winding(rate: f64) -> Run {
    synthetic(60.0, 6001, |t| {
        (
            2.0 * core::f64::consts::PI * rate * t,
            core::f64::consts::FRAC_PI_2,
            0.3,
        )
    })
}

fn at_hz(run: &Run, s: &Settings) -> Vec<f64> {
    let l = Listening::of(run, s);
    let mut v: Vec<f64> = l.chord().lines.iter().map(|l| l.hz).collect();
    v.sort_by(f64::total_cmp);
    v
}

fn ratio_cents(r: f64) -> f64 {
    cents(r)
}

// listen_spectrum

fn check_ratios(lines: &[f64]) {
    assert!(lines.len() >= 4, "fewer than four lines: {lines:?}");
    let mut top: Vec<f64> = lines[..4].to_vec();
    top.sort_by(f64::total_cmp);
    for (i, want) in [2.0, 1.5, 4.0 / 3.0].into_iter().enumerate() {
        let got = top[i + 1] / top[i];
        let off = (ratio_cents(got) - ratio_cents(want)).abs();
        assert!(
            off <= 5.0,
            "line ratio {got} is {off:.2} cents off {want}: lines {top:?}"
        );
    }
}

/// The strongest mono lines in cycles per unit time, from a spectrum built here as `Spectrum::of` builds it (the
/// channel A, the rotation and φ summed as the default signal does), with the window and the refinement as given.
fn eight_lines(run: &Run, hann: bool, refine: bool) -> Vec<f64> {
    let (n, nf) = (4096, 8192);
    let s = series(run, 0.0, run.t_end(), n, Signal::AnglesRotation);
    let spectrum = |x: Vec<[f64; 2]>| {
        let mean = x.iter().fold([0.0; 2], |a, v| [a[0] + v[0], a[1] + v[1]]);
        let (mut re, mut im) = (vec![0.0; nf], vec![0.0; nf]);
        for (i, v) in x.iter().enumerate() {
            let w = if hann {
                0.5 - 0.5 * (2.0 * core::f64::consts::PI * i as f64 / (n - 1) as f64).cos()
            } else {
                1.0
            };
            re[i] = (v[0] - mean[0] / n as f64) * w;
            im[i] = (v[1] - mean[1] / n as f64) * w;
        }
        fft(&mut re, &mut im);
        let at = |j: usize| f64::hypot(re[j % nf], im[j % nf]);
        let pos: Vec<f64> = (0..nf / 2).map(at).collect();
        let neg: Vec<f64> = (0..nf / 2).map(|k| at(nf - k)).collect();
        (pos, neg)
    };
    let (pa, na) = spectrum(s.iter().map(|v| v.a).collect());
    let (pr, nr) = spectrum(s.iter().map(|v| v.rot).collect());
    let (pb, _) = spectrum(s.iter().map(|v| [v.b, 0.0]).collect());
    let m: Vec<f64> = (0..nf / 2)
        .map(|k| f64::hypot(f64::hypot(pa[k].hypot(pr[k]), na[k].hypot(nr[k])), pb[k]))
        .collect();
    let df = (n - 1) as f64 / (run.t_end() * nf as f64);
    let k0 = 4;
    let mx = m.iter().skip(k0).copied().fold(0.0, f64::max);
    let mut peaks: Vec<(f64, f64)> = Vec::new();
    for k in k0..m.len() - 1 {
        if m[k] > m[k - 1] && m[k] >= m[k + 1] && m[k] > 0.01 * mx {
            let d = if refine {
                0.5 * (m[k - 1] - m[k + 1]) / (m[k - 1] - 2.0 * m[k] + m[k + 1])
            } else {
                0.0
            };
            peaks.push((m[k], (k as f64 + d) * df));
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    peaks.into_iter().map(|p| p.1).collect()
}

#[test]
fn listen_spectrum() {
    let run = run_of(&eight_ic(1.0, 1.0), 60.0);
    let hzs = at_hz(&run, &Settings::default());
    println!("figure-eight lines at the defaults (Hz): {hzs:?}");
    let by_weight = {
        let l = Listening::of(&run, &Settings::default());
        l.whole.mono.iter().map(|(p, _)| p.f).collect::<Vec<_>>()
    };
    check_ratios(&by_weight);
    check_ratios(&eight_lines(&run, true, true));
    // A length whose lines fall between bins, where only the refinement finds them in tune.
    let off_grid = run_of(&eight_ic(1.0, 1.0), 57.3);
    check_ratios(&eight_lines(&off_grid, true, true));
    let one_sided = winding(-0.25);
    let l = Listening::of(&one_sided, &Settings::default());
    let loud = l.whole.right.iter().map(|p| p.weight).fold(0.0, f64::max);
    let quiet = l.whole.left.iter().map(|p| p.weight).fold(0.0, f64::max);
    println!("clockwise winding: right {loud}, left {quiet}");
    assert!(
        loud > 0.99 && quiet < 0.05,
        "the side with no line is not near silent: {quiet} against {loud}"
    );
}

mod control_listen_spectrum_window {
    use super::*;
    negative_control!(
        listen_spectrum,
        "a rectangular window in place of the Hann window",
        expected = "cents off",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 60.0);
            check_ratios(&eight_lines(&run, false, true))
        }
    );
}

mod control_listen_spectrum_refine {
    use super::*;
    negative_control!(
    listen_spectrum,
    "peaks at their bin, without the parabola through three bins, on a run whose lines fall between bins",
    expected = "cents off",
    {
        let run = run_of(&eight_ic(1.0, 1.0), 57.3);
        check_ratios(&eight_lines(&run, true, false))
    }
);
}

// listen_winding_sign

fn side_levels(run: &Run) -> (Vec<f64>, Vec<f64>, Vec<usize>) {
    let (sp, _) = Spectrum::of(run, 0.0, run.t_end(), 4096, 8192, Signal::AnglesRotation).unwrap();
    let bins: Vec<usize> = sp.peaks(&sp.mono, 4, None).iter().map(|p| p.bin).collect();
    (
        bins.iter().map(|&k| sp.pos[k]).collect(),
        bins.iter().map(|&k| sp.neg[k]).collect(),
        bins,
    )
}

fn check_winding(fwd: (&[f64], &[f64]), rev: (&[f64], &[f64])) {
    for i in 0..fwd.0.len() {
        let swap = |a: f64, b: f64| (a - b).abs() <= 0.01 * a.max(b);
        assert!(
            swap(fwd.0[i], rev.1[i]),
            "line {i}: left forwards {} is not right reversed {}",
            fwd.0[i],
            rev.1[i]
        );
        assert!(
            swap(fwd.1[i], rev.0[i]),
            "line {i}: right forwards {} is not left reversed {}",
            fwd.1[i],
            rev.0[i]
        );
    }
    let s = (0..fwd.0.len())
        .max_by(|&a, &b| (fwd.0[a] + fwd.1[a]).total_cmp(&(fwd.0[b] + fwd.1[b])))
        .unwrap();
    assert!(
        (fwd.0[s] - fwd.1[s]).abs() > 0.01 * fwd.0[s].max(fwd.1[s]),
        "the sides do not differ: left {} right {}",
        fwd.0[s],
        fwd.1[s]
    );
}

#[test]
fn listen_winding_sign() {
    let run = run_of(&eight_ic(1.0, 1.0), 60.0);
    let (fl, fr, bins) = side_levels(&run);
    let (rl, rr, _) = side_levels(&reversed(&run));
    println!("bins {bins:?}\nforwards left {fl:?}\nforwards right {fr:?}\nreversed left {rl:?}\nreversed right {rr:?}");
    check_winding((&fl, &fr), (&rl, &rr));
}

mod control_listen_winding_sign_real {
    use super::*;
    negative_control!(
        listen_winding_sign,
        "a real FFT: both sides read the folded magnitude",
        expected = "the sides do not differ",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 60.0);
            let (fl, fr, _) = side_levels(&run);
            let (rl, rr, _) = side_levels(&reversed(&run));
            let fold = |a: &[f64], b: &[f64]| -> Vec<f64> {
                a.iter().zip(b).map(|(x, y)| x.hypot(*y)).collect()
            };
            let (f, r) = (fold(&fl, &fr), fold(&rl, &rr));
            check_winding((&f, &f), (&r, &r))
        }
    );
}

mod control_listen_winding_sign_dropped {
    use super::*;
    negative_control!(
        listen_winding_sign,
        "the sign dropped: the reversed run's sides are the forwards run's, unswapped",
        expected = "is not right reversed",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 60.0);
            let (fl, fr, _) = side_levels(&run);
            check_winding((&fl, &fr), (&fl, &fr))
        }
    );
}

// listen_signal

fn harmonic_ratio(spec: &[f64], df: f64, f0: f64) -> f64 {
    let at = |f: f64| {
        let k = (f / df).round() as usize;
        (k.saturating_sub(2)..=k + 2)
            .map(|i| spec[i])
            .fold(0.0, f64::max)
    };
    at(2.0 * f0) / at(f0)
}

fn theta_spectrum(run: &Run, wrapped: bool) -> (Vec<f64>, f64) {
    let (n, nf) = (4096, 8192);
    let s = series(run, 0.0, run.t_end(), n, Signal::AnglesOnly);
    let x: Vec<[f64; 2]> = s
        .iter()
        .map(|v| if wrapped { [v.theta, 0.0] } else { v.a })
        .collect();
    let mean = x.iter().fold([0.0; 2], |a, v| [a[0] + v[0], a[1] + v[1]]);
    let (mut re, mut im) = (vec![0.0; nf], vec![0.0; nf]);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * core::f64::consts::PI * i as f64 / (n - 1) as f64).cos();
        re[i] = (v[0] - mean[0] / n as f64) * w;
        im[i] = (v[1] - mean[1] / n as f64) * w;
    }
    fft(&mut re, &mut im);
    let m = (0..nf / 2)
        .map(|k| f64::hypot(re[k], im[k]).hypot(f64::hypot(re[(nf - k) % nf], im[(nf - k) % nf])))
        .collect();
    (m, (n - 1) as f64 / (run.t_end() * nf as f64))
}

fn check_wrap(theta_h: f64, exp_h: f64, listen_h: f64) {
    assert!(
        theta_h > 0.01,
        "θ's spectrum has no line at twice the winding rate: {theta_h}"
    );
    assert!(
        exp_h < 0.001,
        "e^{{iθ}}'s spectrum has a line at twice the winding rate: {exp_h}"
    );
    assert!(
        listen_h < 0.001,
        "Listen's has a line at twice the winding rate: {listen_h}"
    );
}

#[test]
fn listen_signal() {
    let f_w = 0.25;
    let run = winding(f_w);
    let (th, df) = theta_spectrum(&run, true);
    let (ex, _) = theta_spectrum(&run, false);
    let (listen, _) = Spectrum::of(&run, 0.0, 60.0, 4096, 8192, Signal::AnglesRotation).unwrap();
    let (h_theta, h_exp) = (harmonic_ratio(&th, df, f_w), harmonic_ratio(&ex, df, f_w));
    let h_listen = harmonic_ratio(&listen.mono, listen.df, f_w);
    println!("2×winding line: θ {h_theta}, e^iθ {h_exp}, Listen {h_listen}");
    check_wrap(h_theta, h_exp, h_listen);

    let lag = run_of(&lagrange_ic(1.0), 60.0);
    let l = Listening::of(
        &lag,
        &Settings {
            fit: false,
            ..Settings::default()
        },
    );
    let sound = l.chord();
    println!(
        "Lagrange rotating: lines {:?} level {}",
        sound.lines, sound.level
    );
    check_lagrange(&sound);
}

fn check_lagrange(sound: &sonify::Sound) {
    assert!(
        sound.lines.len() == 1 && sound.level > Settings::default().min_level,
        "Lagrange voices {} lines at level {}",
        sound.lines.len(),
        sound.level
    );
}

mod control_listen_signal_theta {
    use super::*;
    negative_control!(
        listen_signal,
        "θ used in place of e^{iθ}: the wrapped angle's harmonics reach the spectrum",
        expected = "has a line at twice the winding rate",
        {
            let run = winding(0.25);
            let (th, df) = theta_spectrum(&run, true);
            check_wrap(
                harmonic_ratio(&th, df, 0.25),
                harmonic_ratio(&th, df, 0.25),
                harmonic_ratio(&th, df, 0.25),
            )
        }
    );
}

mod control_listen_signal_rotation {
    use super::*;
    negative_control!(
        listen_signal,
        "the rotation channel dropped: Lagrange rotating, a still shape, has no level",
        expected = "at level 0",
        {
            let lag = run_of(&lagrange_ic(1.0), 60.0);
            let l = Listening::of(
                &lag,
                &Settings {
                    signal: Signal::AnglesOnly,
                    fit: false,
                    ..Settings::default()
                },
            );
            check_lagrange(&l.chord())
        }
    );
}

// sonify_input_is_theta_phi

fn check_unmoved(a: &Spectrum, b: &Spectrum) {
    let peak = a.pos.iter().chain(&a.b).copied().fold(0.0, f64::max);
    let worst = a
        .pos
        .iter()
        .zip(&b.pos)
        .chain(a.b.iter().zip(&b.b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max);
    assert!(
        worst < 1e-6 * peak,
        "the spectrum moved by {worst} under a turn the angles do not see"
    );
}

#[test]
fn sonify_input_is_theta_phi() {
    let run = run_of(&eight_ic(1.0, 1.0), 20.0);
    let spin = turned(&run, 0.7);
    let of = |r: &Run, s: Signal| Spectrum::of(r, 0.0, r.t_end(), 1024, 2048, s).unwrap().0;
    check_unmoved(
        &of(&run, Signal::AnglesOnly),
        &of(&spin, Signal::AnglesOnly),
    );
    let a = of(&run, Signal::AnglesRotation);
    let b = of(&spin, Signal::AnglesRotation);
    let moved = a
        .pos
        .iter()
        .zip(&b.pos)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max);
    assert!(
        moved > 1e-3 * a.pos.iter().copied().fold(0.0, f64::max),
        "the default signal does not see the rotation: {moved}"
    );
    let s = series(&run, 0.0, 20.0, 64, Signal::AnglesOnly);
    for v in &s {
        let w = (v.phi.sin() / 0.1).min(1.0);
        assert!(
            (v.a[0] - w * v.theta.cos()).abs() < 1e-15
                && (v.a[1] - w * v.theta.sin()).abs() < 1e-15
                && v.b == v.phi
        );
    }
}

mod control_sonify_input_is_theta_phi_leak {
    use super::*;
    negative_control!(
        sonify_input_is_theta_phi,
        "a ψ series leaking into Angles only: the default signal read in its place",
        expected = "the spectrum moved by",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 20.0);
            let spin = turned(&run, 0.7);
            let of = |r: &Run| {
                Spectrum::of(r, 0.0, r.t_end(), 1024, 2048, Signal::AnglesRotation)
                    .unwrap()
                    .0
            };
            check_unmoved(&of(&run), &of(&spin))
        }
    );
}

// sonify_pitch_ratio

fn top_two(run: &Run) -> (f64, f64, Option<&'static str>) {
    let l = Listening::of(run, &Settings::default());
    let c = l.chord();
    let mut by: Vec<_> = c.lines.clone();
    by.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    (by[0].hz, by[1].hz, interval(by[0].hz, by[1].hz))
}

fn check_interval(a: (f64, f64, Option<&'static str>), b: (f64, f64, Option<&'static str>)) {
    assert_eq!(a.2, b.2, "the two systems name different intervals");
    let ca = cents(a.0.max(a.1) / a.0.min(a.1));
    let cb = cents(b.0.max(b.1) / b.0.min(b.1));
    assert!(
        (ca - cb).abs() < 0.01,
        "the intervals differ by {} cents",
        (ca - cb).abs()
    );
}

#[test]
fn sonify_pitch_ratio() {
    let run = run_of(&eight_ic(1.0, 1.0), 60.0);
    let (a, b) = (top_two(&run), top_two(&scaled(&run, 2.5)));
    println!("figure-eight top two {a:?}, scaled ×2.5 {b:?}");
    check_interval(a, b);
}

mod control_sonify_pitch_ratio_other {
    use super::*;
    negative_control!(
        sonify_pitch_ratio,
        "a system with another frequency ratio: the 1 %-perturbed figure-eight against Burrau",
        expected = "differ",
        {
            let a = top_two(&run_of(&eight_ic(1.0, 1.0), 60.0));
            let b = top_two(&run_of(&burrau_ic(), 50.0));
            println!("figure-eight {a:?} against Burrau {b:?}");
            check_interval(a, b)
        }
    );
}

// listen_no_silent_run

fn check_voiced(name: &str, run: &Run) {
    let l = Listening::of(run, &Settings::default());
    let n = l.chord().lines.len();
    assert!(n >= 1, "{name} voices no line");
}

fn short_cases() -> Vec<(String, Run)> {
    let fig = eight_ic(1.0, 1.0);
    let mut v: Vec<(String, Run)> = vec![
        ("figure-eight".into(), run_of(&fig, 60.0)),
        (
            "perturbed figure-eight".into(),
            run_of(&eight_ic(1.01, 1.0), 60.0),
        ),
        ("Burrau".into(), run_of(&burrau_ic(), 50.0)),
        ("Lagrange".into(), run_of(&lagrange_ic(1.0), 60.0)),
    ];
    for t in [0.5, 1.0, 2.0] {
        v.push((format!("figure-eight to {t}"), run_of(&fig, t)));
        v.push((format!("Lagrange to {t}"), run_of(&lagrange_ic(1.0), t)));
    }
    for e in [-3e-4, -1e-4] {
        v.push((
            format!("figure-eight at E = {e}"),
            run_of(&eight_at_energy(e), 60.0),
        ));
    }
    let moving = |t_end: f64, n: usize| synthetic(t_end, n, |t| (t / t_end, 1.2, 0.1 + t / t_end));
    v.push(("two samples".into(), moving(1.0, 2)));
    v.push(("t_end = 1e-7".into(), moving(1e-7, 3)));
    v
}

#[test]
fn listen_no_silent_run() {
    for (name, run) in short_cases() {
        check_voiced(&name, &run);
    }
}

mod control_listen_no_silent_run_fallback {
    use super::*;
    negative_control!(
        listen_no_silent_run,
        "the mean-rate fallback removed",
        expected = "voices no line",
        {
            for (name, run) in short_cases() {
                let mut l = Listening::of(&run, &Settings::default());
                l.whole.rates.clear();
                assert!(!l.chord().lines.is_empty(), "{name} voices no line");
            }
        }
    );
}

mod control_listen_no_silent_run_cap {
    use super::*;
    negative_control!(
        listen_no_silent_run,
        "Fit to hearing capped at ±8 octaves",
        expected = "voices no line",
        {
            for (name, run) in short_cases() {
                let mut l = Listening::of(&run, &Settings::default());
                l.pitch.shift = l.pitch.shift.clamp(-8, 8);
                assert!(!l.chord().lines.is_empty(), "{name} voices no line");
            }
        }
    );
}

// listen_scale_invariance

fn known_hz(run: &Run, t_c: f64) -> f64 {
    let l = Listening::of(
        run,
        &Settings {
            fit: false,
            ..Settings::default()
        },
    );
    hz(l.whole.strongest().unwrap(), t_c, 220.0, 0)
}

fn check_known(got: f64) {
    let want = 3.0 * 3f64.sqrt() / (2.0 * core::f64::consts::PI) * 220.0;
    let off = cents(got / want).abs();
    assert!(
        off <= 5.0,
        "Lagrange's line is {got} Hz, {off} cents off {want}"
    );
}

fn check_inputs(a: sonify::EffectInputs, b: sonify::EffectInputs) {
    for (x, y, name) in [
        (a.spread, b.spread, "spread"),
        (a.doppler, b.doppler, "doppler"),
        (a.width, b.width, "width"),
    ] {
        assert!(
            (x - y).abs() <= 1e-9 * x.abs().max(1.0),
            "the {name} input is not scale-free: {x} against {y}"
        );
    }
}

fn inputs_of(run: &Run) -> sonify::EffectInputs {
    let l = Listening::of(run, &Settings::default());
    effect_inputs(run, l.pitch.t_c, l.whole.entropy, Some(0.4 * run.t_end()))
}

#[test]
fn listen_scale_invariance() {
    let run = run_of(&eight_ic(1.0, 1.0), 60.0);
    let copy = scaled(&run, 3.0);
    let (a, b) = (
        at_hz(&run, &Settings::default()),
        at_hz(&copy, &Settings::default()),
    );
    println!("peaks in Hz: {a:?} against the ×3 copy {b:?}");
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert!(
            (x - y).abs() <= 0.1,
            "a voiced line moved from {x} to {y} Hz under scaling"
        );
    }
    check_inputs(inputs_of(&run), inputs_of(&copy));

    let lag = run_of(&lagrange_ic(1.0), 60.0);
    let (t_c, branch) = sonify::crossing_time(&lag);
    assert_eq!(branch, Branch::Bound);
    let got = known_hz(&lag, t_c);
    println!("Lagrange rotating: {got} Hz at shift 0");
    check_known(got);

    let bound = run_of(&eight_at_energy(-1e-4), 60.0);
    let (e, _) = bound.energy_and_inertia();
    println!("figure-eight scaled to E = {e}");
    let l = Listening::of(&bound, &Settings::default());
    let top = l
        .chord()
        .lines
        .iter()
        .cloned()
        .fold(None, |m: Option<sonify::Line>, x| match m {
            Some(y) if y.weight >= x.weight => Some(y),
            _ => Some(x),
        });
    println!("shift {} strongest {top:?}", l.pitch.shift);
    assert!(
        l.pitch.shift < -8,
        "the shift {} is not past -8 octaves",
        l.pitch.shift
    );
    assert!(top.is_some_and(|t| (110.0..=880.0).contains(&t.hz)));
    let unbound = run_of(&eight_ic(1.0, 3.0), 5.0);
    assert!(unbound.energy_and_inertia().0 > 0.0);
    assert_eq!(sonify::crossing_time(&unbound).1, Branch::Unbound);
}

mod control_listen_scale_invariance_tc {
    use super::*;
    negative_control!(
        listen_scale_invariance,
        "a t_c slip: |E|^{-3/2} for (2|E|)^{-3/2}",
        expected = "cents off",
        {
            let lag = run_of(&lagrange_ic(1.0), 60.0);
            let (e, _) = lag.energy_and_inertia();
            check_known(known_hz(&lag, e.abs().powf(-1.5)))
        }
    );
}

mod control_listen_scale_invariance_input {
    use super::*;
    negative_control!(
        listen_scale_invariance,
        "an effect input that is not scale-free: R itself in place of R/R0",
        expected = "is not scale-free",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 60.0);
            let copy = scaled(&run, 3.0);
            let raw = |r: &Run| {
                let mut x = inputs_of(r);
                x.spread *= r.r[0][0][0].hypot(r.r[0][0][1]);
                x
            };
            check_inputs(raw(&run), raw(&copy))
        }
    );
}

mod control_listen_scale_invariance_cap {
    use super::*;
    negative_control!(
        listen_scale_invariance,
        "the fit capped at ±8 octaves",
        expected = "is not past -8",
        {
            let bound = run_of(&eight_at_energy(-1e-4), 60.0);
            let mut l = Listening::of(&bound, &Settings::default());
            l.pitch.shift = l.pitch.shift.clamp(-8, 8);
            assert!(
                l.pitch.shift < -8,
                "the shift {} is not past -8 octaves",
                l.pitch.shift
            );
        }
    );
}

// listen_follow

fn check_silent_past_end(l: &Listening, held: Option<&dyn Fn(f64) -> usize>) {
    let past = l.t_end + 1.0;
    let n = held.map_or(l.sound(Some(past)).lines.len(), |f| f(past));
    assert_eq!(n, 0, "follow past the end voices {n} lines");
}

#[test]
fn listen_follow() {
    let run = run_of(&eight_ic(1.0, 1.0), 60.0);
    let s = Settings::default();
    let l = Listening::of(&run, &s);
    check_silent_past_end(&l, None);
    assert!(!l.sound(Some(10.0)).lines.is_empty());
    assert_eq!(
        l.sound(None),
        l.chord(),
        "the whole run does not play as one chord"
    );
    let (te, tc) = (60.0, l.pitch.t_c);
    let w = (s.fixed * tc).min(te);
    for t in [0.0, 5.0, 30.0, 59.0, 60.0] {
        let fixed = Listening::window(te, tc, t, &s);
        let t0 = (te - w).min(t - w / 2.0).max(0.0);
        assert!(
            (fixed[0] - t0).abs() < 1e-12 && (fixed[1] - (t0 + w)).abs() < 1e-12,
            "fixed window at {t}: {fixed:?}"
        );
        let t1 = te.min(t.max(te.min(0.5 * tc)));
        let grows = Listening::window(
            te,
            tc,
            t,
            &Settings {
                window: WindowKind::Grows,
                ..s
            },
        );
        assert!(
            grows[0] == 0.0 && (grows[1] - t1).abs() < 1e-12,
            "grows at {t}: {grows:?}"
        );
        let wp = t1.min(0.5 * tc).max(t1 / 2.0);
        let half = Listening::window(
            te,
            tc,
            t,
            &Settings {
                window: WindowKind::GrowsLastHalf,
                ..s
            },
        );
        assert!(
            (half[0] - (t1 - wp)).abs() < 1e-12 && (half[1] - t1).abs() < 1e-12,
            "last half at {t}: {half:?}"
        );
    }
    let whole = Listening::of(
        &run,
        &Settings {
            listen: Listen::WholeRun,
            ..s
        },
    );
    assert_eq!(whole.sound(Some(10.0)), whole.chord());
}

mod control_listen_follow_held {
    use super::*;
    negative_control!(
        listen_follow,
        "a chord held past the end",
        expected = "follow past the end voices",
        {
            let run = run_of(&eight_ic(1.0, 1.0), 20.0);
            let l = Listening::of(&run, &Settings::default());
            let held = |t: f64| {
                if t > l.t_end {
                    l.chord().lines.len()
                } else {
                    l.head(t).lines.len()
                }
            };
            check_silent_past_end(&l, Some(&held))
        }
    );
}

// listen_loudness

/// The largest shape rms of `ic`'s run by `sim` under *Angles only*.
fn max_rms_by(ic: &Ic<f64>, sim: &SimConfig) -> f64 {
    Listening::of(
        &Run::of_ic(ic, sim).unwrap(),
        &Settings {
            signal: Signal::AnglesOnly,
            ..Settings::default()
        },
    )
    .max_rms
}

/// The largest shape rms of `ic`'s run over `t ≤ 60` by `none × RK4`, the pair the floor was measured by.
fn max_rms(ic: &Ic<f64>) -> f64 {
    let sim = SimConfig {
        integrator: Integrator {
            regularisation: Regularisation::None,
            stepper: Stepper::Rk4,
        },
        ..key(60.0)
    };
    max_rms_by(ic, &sim)
}

fn lagrange_max_rms(vx1: f64) -> f64 {
    max_rms(&lagrange_ic(vx1))
}

/// Lagrange rotating's L₆₀, then its value from each start with one coordinate or momentum one unit in the last place
/// up or down.
fn nudged_l60() -> Vec<f64> {
    let base = lagrange_ic(1.0);
    let mut all = vec![max_rms(&base)];
    for body in 0..3 {
        for axis in 0..2 {
            for nudge in [f64::next_up, f64::next_down] {
                let mut ic = base;
                ic.r[body][axis] = nudge(ic.r[body][axis]);
                all.push(max_rms(&ic));
                let mut ic = base;
                ic.p[body][axis] = nudge(ic.p[body][axis]);
                all.push(max_rms(&ic));
            }
        }
    }
    all
}

/// The smallest and the largest of `l60`.
fn range(l60: &[f64]) -> (f64, f64) {
    assert!(l60.iter().all(|x| x.is_finite()), "an L60 is not a number");
    l60.iter()
        .fold((f64::MAX, 0.0), |(lo, hi), &x| (lo.min(x), hi.max(x)))
}

/// `floor` is 10 × an L₆₀ the ensemble `l60` could have given.
fn check_record(l60: &[f64], floor: f64) {
    let (lo, hi) = range(l60);
    let record = floor / 10.0;
    assert!(
        lo.max(4.9e-8) <= record && record <= hi.max(4.9e-8),
        "the L60 of RMS_FLOOR, {record:e}, is outside the nudged starts' {lo:e} to {hi:e}"
    );
}

/// `floor` lies above every one of the ensemble `l60` and below `perturbed`.
fn check_floor_between(l60: &[f64], perturbed: f64, floor: f64) {
    let (_, hi) = range(l60);
    assert!(
        hi < floor,
        "the floor {floor:e} is not above every nudged start, {hi:e} the largest"
    );
    assert!(
        floor < perturbed,
        "the floor {floor:e} is not below the perturbed orbit's {perturbed:e}"
    );
}

fn check_sounds(floor: f64, vx1: f64, sounds: bool) {
    let s = Settings {
        signal: Signal::AnglesOnly,
        ..Settings::default()
    };
    let rms = Rms {
        shape: max_rms_by(&lagrange_ic(vx1), &key(60.0)),
    };
    let level = rms.level_with(floor, &s);
    assert_eq!(
        level > 0.0,
        sounds,
        "Lagrange (v_x × {vx1}) at level {level} with rms {} against floor {floor}",
        rms.shape
    );
}

#[test]
fn listen_loudness() {
    let l60 = nudged_l60();
    let perturbed = lagrange_max_rms(1.01);
    let floor = sonify::rms_floor();
    println!(
        "L60 = {:e}, nudged {:?}, perturbed rms = {perturbed:e}, floor = {floor:e}",
        l60[0],
        range(&l60)
    );
    check_record(&l60, floor);
    check_floor_between(&l60, perturbed, floor);
    check_sounds(sonify::rms_floor(), 1.0, false);
    check_sounds(sonify::rms_floor(), 1.01, true);
    let s = Settings::default();
    for rms in [0.01, 0.1, 0.5, 0.0004, 2.0] {
        let want = (rms / 0.1f64)
            .min(1.0)
            .sqrt()
            .clamp(s.min_level, s.max_level);
        let got = Rms { shape: rms }.level(&s);
        assert!(
            (got - want).abs() < 1e-12,
            "level at rms {rms}: {got} against {want}"
        );
    }
    assert_eq!(
        Rms { shape: 0.5 }.level(&Settings {
            loudness: sonify::Loudness::Normalised,
            ..s
        }),
        1.0
    );
}

mod control_listen_loudness_floor_removed {
    use super::*;
    negative_control!(
        listen_loudness,
        "the floor removed: Lagrange, which does not move, sounds",
        expected = "Lagrange (v_x × 1)",
        check_sounds(0.0, 1.0, false)
    );
}

mod control_listen_loudness_floor_high {
    use super::*;
    negative_control!(
        listen_loudness,
        "the floor set so high that the perturbed Lagrange is silent",
        expected = "Lagrange (v_x × 1.01)",
        check_sounds(1.0, 1.01, true)
    );
}

mod control_listen_loudness_record_low {
    use super::*;
    negative_control!(
        listen_loudness,
        "a floor recorded from an L60 below every nudged start's",
        expected = "is outside the nudged starts'",
        {
            let l60 = nudged_l60();
            check_record(&l60, 10.0 * 0.99 * range(&l60).0)
        }
    );
}

mod control_listen_loudness_record_high {
    use super::*;
    negative_control!(
        listen_loudness,
        "a floor recorded from an L60 above every nudged start's",
        expected = "is outside the nudged starts'",
        {
            let l60 = nudged_l60();
            check_record(&l60, 10.0 * 1.01 * range(&l60).1)
        }
    );
}

mod control_listen_loudness_floor_within {
    use super::*;
    negative_control!(
        listen_loudness,
        "a floor at the unnudged start's L60, which some nudged starts pass",
        expected = "is not above every nudged start",
        {
            let l60 = nudged_l60();
            check_floor_between(&l60, lagrange_max_rms(1.01), l60[0])
        }
    );
}

mod control_listen_loudness_floor_over_perturbed {
    use super::*;
    negative_control!(
        listen_loudness,
        "a floor above the perturbed orbit",
        expected = "is not below the perturbed orbit's",
        check_floor_between(&nudged_l60(), lagrange_max_rms(1.01), 1.0)
    );
}

#[test]
fn listen_fit_and_hover_run() {
    assert_eq!(fit_shift(300.0), 0);
    assert_eq!(fit_shift(1760.0), -1);
    assert_eq!(fit_shift(55.0), 1);
    let sim = key(2.0);
    let run = Run::of_ic(&start_at(&sim, [0.3, 0.6]).unwrap().ic(), &sim).unwrap();
    assert!(run.t.len() > 100 && run.r[0].iter().all(|p| p.iter().all(|x| x.is_finite())));
    assert_eq!(run.t_end(), *run.t.last().unwrap());
    let _ = (Channels::Mono, WindowKind::Grows);
}

mod control_listen_fit_and_hover_run_cap {
    use super::*;
    negative_control!(
        listen_fit_and_hover_run,
        "a fit that stops at one octave",
        expected = "assertion",
        {
            let capped = |h: f64| fit_shift(h).clamp(-1, 1);
            assert_eq!(capped(1.0e6), fit_shift(1.0e6));
        }
    );
}

// listen_curve: the drawn spectrum keeps a narrow line, at its frequency, on its channel.
//
// Criterion, fixed before the run: a pure anticlockwise winding at 0.25 per unit time has its largest left bin within
// a bin of 0.25, and the right channel's largest is under a tenth of the left's.

fn check_curve(left: &[f32], right: &[f32], f_of: impl Fn(usize) -> f64) {
    let top = |v: &[f32]| {
        v.iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, m)| (i, *m))
            .unwrap()
    };
    let (i, m_left) = top(left);
    let (_, m_right) = top(right);
    let s = Settings::default();
    let df = (s.n - 1) as f64 / (60.0 * s.nf as f64);
    assert!(
        (f_of(i) - 0.25).abs() <= df,
        "winding line at {} not 0.25",
        f_of(i)
    );
    assert!(
        m_right < 0.1 * m_left,
        "the winding line shows on the wrong channel: right {m_right} against left {m_left}"
    );
}

#[test]
fn listen_curve() {
    let run = winding(0.25);
    let l = Listening::of(&run, &Settings::default());
    let c = &l.whole.magnitudes;
    println!("spectrum: {} bins of {}", c.left.len(), c.df);
    assert!(c.left.len() > 100 && c.left.len() == c.right.len() && c.left.len() == c.mono.len());
    check_curve(&c.left, &c.right, |i| i as f64 * c.df);
}

mod control_listen_curve {
    use super::*;
    negative_control!(
        listen_curve,
        "the two channels swapped: the line is drawn on the wrong side, and the strong side is the quiet one",
        expected = "winding line at",
        {
            let run = winding(0.25);
            let l = Listening::of(&run, &Settings::default());
            let c = &l.whole.magnitudes;
            check_curve(&c.right, &c.left, |i| i as f64 * c.df)
        }
    );
}

mod control_listen_curve_both_sides {
    use super::*;
    negative_control!(
        listen_curve,
        "the line drawn on both channels",
        expected = "shows on the wrong channel",
        {
            let run = winding(0.25);
            let l = Listening::of(&run, &Settings::default());
            let c = &l.whole.magnitudes;
            check_curve(&c.left, &c.left, |i| i as f64 * c.df)
        }
    );
}

// ── The editable IC (`engine::inspector::ic_edit`) ───────────────────────────────────────────────────────────────
//
// Pass criteria, fixed before the first run:
// - **The centre-of-mass frame reaches encode** (`com_frame_encode`): an IC with `P ≠ 0` (masses 5 : 3 : 2, every
//   velocity carrying a common boost of ≈ 0.4) shows `v_com` equal to `Σ mᵢvᵢ / Σ mᵢ` written out here, nonzero by at
//   least 0.1; the state encode is given has `Σp` below `1e-15` per component, and its `z` is the `z` of the same
//   state built by the test by hand with the boost taken off every velocity first, within `1e-12`. Control, `Σp`: the
//   boost taken as the unweighted mean of the velocities, which leaves `Σp` above `1e-3`. Control, `z`: the `z` of the
//   same state with one velocity moved, which differs by more than `1e-3`.
// - **The latent round trip** (`plain_ic_round_trip`): `z → PlainIc → z` returns `z` within `1e-9` for a `z` in the
//   latent ball. Control: the round trip of a `z` with one control moved, compared against the original.
// - **The popover's shares add up** (`plain_ic_shares`): the shares of `P`, of `L` and of `E` each sum to 1 within
//   `1e-12` for an IC with `P ≠ 0`, and the energy is the engine's own `rk45::energy` of the centre-of-mass-frame state
//   within `1e-12` relative. Control: the shares of `E` without the pair potentials, which do not sum to 1.

use engine::inspector::ic_edit::PlainIc;

fn boosted() -> PlainIc {
    let boost = [0.35, -0.2];
    PlainIc {
        m: [5.0, 3.0, 2.0],
        r: [[-0.7, 0.1], [0.9, -0.3], [0.2, 0.8]],
        v: [[0.1, 0.5], [-0.4, 0.2], [0.3, -0.6]]
            .map(|v: [f64; 2]| [v[0] + boost[0], v[1] + boost[1]]),
    }
}

fn written_out_v_com(p: &PlainIc) -> [f64; 2] {
    let (mut num, mut den) = ([0.0; 2], 0.0);
    for k in 0..3 {
        num[0] += p.m[k] * p.v[k][0];
        num[1] += p.m[k] * p.v[k][1];
        den += p.m[k];
    }
    [num[0] / den, num[1] / den]
}

/// The state encode takes, by hand: masses to `Σ = 1`, the boost off every velocity first, then `p = m v`.
fn by_hand(p: &PlainIc) -> Ic<f64> {
    let big: f64 = p.m.iter().sum();
    let c = written_out_v_com(p);
    let m = p.m.map(|m| m / big);
    Ic {
        m,
        r: p.r,
        p: std::array::from_fn(|k| [m[k] * (p.v[k][0] - c[0]), m[k] * (p.v[k][1] - c[1])]),
    }
}

fn sum_p(ic: &Ic<f64>) -> f64 {
    let s =
        ic.p.iter()
            .fold([0.0; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
    s[0].abs().max(s[1].abs())
}

fn z_of(ic: &Ic<f64>) -> [f64; 8] {
    kernel::encode::encode::<Defaults, f64>(ic).z.z
}

fn check_com_frame_encode(reduce: impl Fn(&PlainIc) -> Ic<f64>, z_against: &PlainIc) {
    let p = boosted();
    let v_com = p.v_com();
    let expected = written_out_v_com(&p);
    assert!(
        expected[0].hypot(expected[1]) >= 0.1,
        "the fixture has no net momentum: v_com {expected:?}"
    );
    assert!(
        (v_com[0] - expected[0]).abs() < 1e-15 && (v_com[1] - expected[1]).abs() < 1e-15,
        "v_com {v_com:?} is not Σmv/Σm {expected:?}"
    );
    let ic = reduce(&p);
    assert!(sum_p(&ic) < 1e-15, "Σp is {:e}, not 0", sum_p(&ic));
    let (got, want) = (z_of(&ic), z_of(&by_hand(z_against)));
    let worst = got
        .iter()
        .zip(&want)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(
        worst < 1e-12,
        "z differs from the boost-removed IC's by {worst:e}"
    );
}

#[test]
fn com_frame_encode() {
    check_com_frame_encode(|p| p.com_frame().unwrap(), &boosted());
}

mod control_com_frame_sum_p {
    use super::*;
    negative_control!(
        com_frame_encode,
        "the boost taken as the unweighted mean of the velocities",
        expected = "Σp is",
        check_com_frame_encode(
            |p| {
                let mean = [0, 1].map(|c| p.v.iter().map(|v| v[c]).sum::<f64>() / 3.0);
                let big: f64 = p.m.iter().sum();
                let m = p.m.map(|m| m / big);
                Ic {
                    m,
                    r: p.r,
                    p: std::array::from_fn(|k| [0, 1].map(|c| m[k] * (p.v[k][c] - mean[c]))),
                }
            },
            &boosted(),
        )
    );
}

mod control_com_frame_z {
    use super::*;
    negative_control!(
        com_frame_encode,
        "the z of the same state with one velocity moved",
        expected = "differs from the boost-removed IC's",
        check_com_frame_encode(
            |p| p.com_frame().unwrap(),
            &PlainIc {
                v: {
                    let mut v = boosted().v;
                    v[1][0] += 0.3;
                    v
                },
                ..boosted()
            },
        )
    );
}

fn ball_z() -> [f64; 8] {
    [0.3, -0.5, 0.4, -0.2, 0.6, 0.1, 0.25, -0.35]
}

fn check_round_trip(z: [f64; 8], against: [f64; 8]) {
    let back = PlainIc::of_latent(&z).latent().expect("a latent point");
    let worst = back
        .iter()
        .zip(&against)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "the round trip moved z by {worst:e}");
}

#[test]
fn plain_ic_round_trip() {
    check_round_trip(ball_z(), ball_z());
}

mod control_round_trip {
    use super::*;
    negative_control!(
        plain_ic_round_trip,
        "z compared against a z with one control moved",
        expected = "the round trip moved z by",
        {
            let mut other = ball_z();
            other[2] += 0.05;
            check_round_trip(ball_z(), other)
        }
    );
}

fn check_shares(energy_share: impl Fn(&PlainIc, usize) -> f64) {
    let p = boosted();
    let sum = |f: &dyn Fn(usize) -> f64| (0..3).map(f).sum::<f64>();
    assert!(
        (sum(&|k| p.share_p(k)) - 1.0).abs() < 1e-12,
        "the shares of P do not sum to 1"
    );
    assert!(
        (sum(&|k| p.share_l(k)) - 1.0).abs() < 1e-12,
        "the shares of L do not sum to 1"
    );
    assert!(
        (sum(&|k| energy_share(&p, k)) - 1.0).abs() < 1e-12,
        "the shares of E do not sum to 1"
    );
    // The total against the engine's own energy of the centre-of-mass-frame state, which has Σm = 1: the popover's
    // energy is in the masses' own unit, so compare on the normalised masses.
    let ic = p.com_frame().unwrap();
    let state = kernel::occupant::State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let reference = engine::precision::rk45::energy(&state);
    let normalised = PlainIc { m: ic.m, ..p };
    assert!(
        (normalised.energy() - reference).abs() <= 1e-12 * reference.abs(),
        "the energy {} is not the engine's {reference}",
        normalised.energy()
    );
}

#[test]
fn plain_ic_shares() {
    check_shares(|p, k| p.share_e(k));
}

mod control_shares {
    use super::*;
    negative_control!(
        plain_ic_shares,
        "the shares of E without the pair potentials",
        expected = "the shares of E do not sum to 1",
        check_shares(|p, k| {
            let q = p.momentum(k);
            0.5 * (q[0] * q[0] + q[1] * q[1]) / p.m[k] / p.energy()
        })
    );
}

// ── Pane 2: the canonical representative, the gauge and the round-trip ghost ─────────────────────────────────────
//
// Pass criteria, fixed before the first run:
// - **`canonical_rep`**: over 200 random ICs, each after a random run of edits (a mass, a position, a velocity, a
//   handle), the representative has `|Σ mᵢrᵢ| ≤ 1e-14`, `|Σ pᵢ| ≤ 1e-14`, `|ρ̃_y| ≤ 1e-14` with `ρ̃_x > 0`, and
//   `|I − 1| ≤ 1e-14` (`τ_I` is 3.6e-15 and the scale step is two roundings more); and the gauge's fourth stage is
//   that representative, positions and velocities within 1e-12. Control: the state one stage short of each fixing
//   (not translated, not boosted, not turned, not scaled) fails the check named for it.
// - **`gauge_invariance`**: over proptest cases (`validation::prop`), Rotate, Scale, Boost and translate each leave the
//   representative within 1e-9 (positions and velocities, absolute, the size being 1) and `z` within 1e-9
//   (`z_gap`, `z_β` on its circle). Control: a shear (not a similarity) moves the representative.
// - **`roundtrip_ghost`**: over 200 random ICs, both hemispheres present, the ghost is within 1e-9 of the dragged
//   state (offset over its size `ℓ`); a decode that returns the bodies turned by 0.05 rad (an offset of 0.05·|r|, the
//   order of a visible one) fails the same check at 1e-3.

mod pane2 {
    use super::*;
    use engine::inspector::canonical::{canonical, ghost, hopf, round_trip_ghost, Gauge};
    use engine::inspector::ic_edit::{PlainIc, SplitMix};
    use proptest::prelude::*;
    use validation::inspector::z_gap;
    use validation::prop::run;

    /// A random IC after a random run of edits: masses, positions and velocities redrawn one at a time, then the
    /// four handles at random.
    fn edited(rng: &mut SplitMix) -> PlainIc {
        let mut ic = PlainIc::random(rng);
        for _ in 0..(rng.next_u64() % 6) {
            let k = (rng.next_u64() % 3) as usize;
            match rng.next_u64() % 3 {
                0 => ic.m[k] = rng.range(0.3, 2.5),
                1 => ic.r[k] = [rng.range(-1.5, 1.5), rng.range(-1.5, 1.5)],
                _ => ic.v[k] = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)],
            }
        }
        ic.translate([rng.range(-5.0, 5.0), rng.range(-5.0, 5.0)]);
        ic.boost([rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)]);
        ic.rotate(rng.range(-3.0, 3.0), [0.0, 0.0]);
        ic.scale(rng.range(0.1, 10.0), [0.0, 0.0]);
        ic
    }

    fn check_rep(rep: &PlainIc) {
        let c = rep.centre();
        assert!(
            c[0].abs() <= 1e-14 && c[1].abs() <= 1e-14,
            "the centre of mass is not at the origin: {c:?}"
        );
        // The raw `Σ mv`, not `momentum(k)`, which has the boost taken out and so sums to 0 by construction.
        let p = (0..3).fold([0.0; 2], |s, k| {
            [s[0] + rep.m[k] * rep.v[k][0], s[1] + rep.m[k] * rep.v[k][1]]
        });
        assert!(
            p[0].abs() <= 1e-14 && p[1].abs() <= 1e-14,
            "the net momentum is not 0: {p:?}"
        );
        let m = rep.m;
        let (rho, _) = kernel::shape::weighted_jacobi(rep.r, m);
        assert!(
            rho[1].abs() <= 1e-14 && rho[0] > 0.0,
            "rho is not on +x: {rho:?}"
        );
        let i = rep.inertia();
        assert!((i - 1.0).abs() <= 1e-14, "I is not 1: {i}");
    }

    #[test]
    fn canonical_rep() {
        let mut rng = SplitMix(1);
        for _ in 0..200 {
            let ic = edited(&mut rng);
            let c = canonical(&ic).expect("a representative");
            check_rep(&c.ic);
            let stage = Gauge::of(&ic).expect("a gauge").stage(4);
            for k in 0..3 {
                for a in 0..2 {
                    assert!(
                        (stage.r[k][a] - c.ic.r[k][a]).abs() <= 1e-12
                            && (stage.v[k][a] - c.ic.v[k][a]).abs() <= 1e-12,
                        "the fourth stage is not the representative: {stage:?} against {:?}",
                        c.ic
                    );
                }
            }
        }
    }

    negative_control!(
        canonical_rep,
        "the state one stage short of the scale step is not at I = 1",
        expected = "I is not 1",
        check_rep(&Gauge::of(&edited(&mut SplitMix(1))).unwrap().stage(3))
    );

    /// Each gauge fixing is checked on its own: the state one stage short of it fails the check, and on the assertion
    /// named for it (`named` pairs a stage with the words of that assertion's message).
    fn check_each_fixing(named: [(usize, &str); 4]) {
        let mut rng = SplitMix(2);
        let ic = edited(&mut rng);
        let g = Gauge::of(&ic).unwrap();
        for (stage, what) in named {
            let short = g.stage(stage);
            let r = std::panic::catch_unwind(|| check_rep(&short));
            let msg = match r {
                Err(e) => e.downcast_ref::<String>().cloned().unwrap_or_default(),
                Ok(()) => panic!("stage {stage} passed the representative's check"),
            };
            assert!(
                msg.contains(what),
                "stage {stage} failed on `{msg}`, not on `{what}`"
            );
        }
        check_rep(&g.stage(4));
    }

    const FIXINGS: [(usize, &str); 4] = [
        (0, "centre of mass"),
        (1, "net momentum"),
        (2, "rho is not on"),
        (3, "I is not 1"),
    ];

    #[test]
    fn canonical_rep_each_fixing() {
        check_each_fixing(FIXINGS);
    }

    negative_control!(
        canonical_rep_each_fixing,
        "the fixings paired with each other's assertions: the state short of one fails another's check",
        expected = "failed on",
        check_each_fixing([
            (0, "net momentum"),
            (1, "centre of mass"),
            (2, "I is not 1"),
            (3, "rho is not on"),
        ])
    );

    /// A random IC and a handle's size, for `gauge_invariance`.
    fn strategy() -> impl Strategy<Value = (u64, f64, f64, f64, f64)> {
        (
            any::<u64>(),
            -5.0..5.0f64,
            -1.0..1.0f64,
            -3.0..3.0f64,
            0.1..10.0f64,
        )
    }

    /// The four handles on `ic`, then the representative and `z` compared with `ic`'s own.
    fn check_invariant(ic: &PlainIc, moved: &PlainIc, tol: f64) {
        let (a, b) = (canonical(ic).unwrap(), canonical(moved).unwrap());
        for k in 0..3 {
            for c in 0..2 {
                assert!(
                    (a.ic.r[k][c] - b.ic.r[k][c]).abs() <= tol
                        && (a.ic.v[k][c] - b.ic.v[k][c]).abs() <= tol,
                    "the representative moved: {:?} to {:?}",
                    a.ic,
                    b.ic
                );
            }
        }
        let gap = z_gap(a.z.unwrap(), b.z.unwrap());
        assert!(gap <= tol, "z moved by {gap}");
    }

    #[test]
    fn gauge_invariance() {
        run(&strategy(), |(seed, shift, boost, turn, scale)| {
            let ic = PlainIc::random(&mut SplitMix(seed));
            let c = ic.centre();
            for handle in 0..4 {
                let mut moved = ic;
                match handle {
                    0 => moved.translate([shift, -0.5 * shift]),
                    1 => moved.boost([boost, 0.5 * boost]),
                    2 => moved.rotate(turn, c),
                    _ => moved.scale(scale, c),
                }
                check_invariant(&ic, &moved, 1e-9);
            }
            Ok(())
        });
    }

    negative_control!(
        gauge_invariance,
        "a shear of the positions is not a similarity: the representative moves",
        expected = "the representative moved",
        {
            let ic = PlainIc::random(&mut SplitMix(7));
            let mut moved = ic;
            for r in &mut moved.r {
                r[0] += 0.2 * r[1];
            }
            check_invariant(&ic, &moved, 1e-9);
        }
    );

    /// The check of `roundtrip_ghost`: the ghost of `ic` under `decode` is within `bound`.
    fn check_ghost(ic: &PlainIc, decode: impl Fn(&[f64; 8]) -> PlainIc, bound: f64) {
        let g = round_trip_ghost(ic, decode).expect("a ghost");
        assert!(
            g.error <= bound,
            "the ghost is {} from the dragged state, over {bound}",
            g.error
        );
    }

    #[test]
    fn roundtrip_ghost() {
        let mut rng = SplitMix(3);
        let (mut upper, mut lower, mut kept, mut worst) = (0, 0, 0, 0.0f64);
        for _ in 0..200 {
            let ic = edited(&mut rng);
            if hopf(ic.m, ic.r).unwrap().n[2] < 0.0 {
                lower += 1;
            } else {
                upper += 1;
            }
            check_ghost(&ic, PlainIc::of_latent, 1e-9);
            let d = PlainIc::of_latent(&ic.latent().unwrap());
            kept += usize::from(
                (hopf(d.m, d.r).unwrap().n[2] < 0.0) == (hopf(ic.m, ic.r).unwrap().n[2] < 0.0),
            );
            worst = worst.max(ghost(&ic).unwrap().error);
        }
        let off = round_trip_ghost(&edited(&mut SplitMix(3)), broken)
            .unwrap()
            .error;
        assert!(
            off > 1e-3,
            "a deliberately broken decode shows no offset: {off}"
        );
        eprintln!("roundtrip_ghost: upper {upper}, lower {lower}, decode kept the hemisphere {kept}, worst error {worst:e}");
        assert!(
            upper >= 40 && lower >= 40,
            "the sample covers one hemisphere: {upper} upper, {lower} lower"
        );
    }

    /// A decode that turns the bodies by 0.05 rad about the origin.
    fn broken(z: &[f64; 8]) -> PlainIc {
        let mut ic = PlainIc::of_latent(z);
        ic.rotate(0.05, [0.0, 0.0]);
        ic
    }

    negative_control!(
        roundtrip_ghost,
        "a decode turned by 0.05 rad leaves the ghost off the dragged state",
        expected = "from the dragged state",
        check_ghost(&edited(&mut SplitMix(3)), broken, 1e-3)
    );
}

// ── The readouts ─────────────────────────────────────────────────────────────────────────────────────────────────

mod readouts {
    // The Inspector's readouts (`engine::inspector::readouts`): the canonicalisation's conditioning number, the readouts'
    // invariance under the four handles, and the orbit's march through `computeIC` and `computeICState`.
    //
    // Criteria, written before the runs:
    //
    // - `conditioning_rises_at_both_sites`: with the third body held, `κ_C` rises strictly as `|ρ| = 10⁻ᵏ`, `k = 1 … 8`,
    //   and `κ_C(10⁻⁸) / κ_C(10⁻²) ≥ 10⁵` (`1/|ρ|` scaling gives 10⁶); the same for the whole IC scaled by `10⁻ᵏ`.
    // - `conditioning_blowup`: over 500 random interior ICs `κ_C` is finite and under the flag. At the exact pole `λ̃ = 0`, `κ_C` is finite and under the flag;
    //   at `ρ = 0` it is `+∞` and flagged. At both poles encode's `z` is finite and `lookup_clamped` is set.
    // - `readout_invariance`: on random interior ICs, translate-, boost-, rotate- and scale-all leave every class readout
    //   within `10⁻⁹·max(1, |value|)`, and translate-, boost- and rotate-all leave `κ_C` within `10⁻⁹` relative; the gauge
    //   error is at most `10⁻¹²`.
    // - `d_min_names_the_closest_pair`: over random ICs, where one pair's least separation along the path is 20 % below
    //   the next, the scalar readout's `d_min` pair is that pair, and `d_min` is at most that separation (+10⁻³).
    // - `orbit_is_compute_ic`: the orbit's `SimState` is `precision::compute_ic`'s (latent chart centred on `z`, at its
    //   centre) and `precision::compute_built`'s, bit for bit, and its path starts at the IC.
    // - `closest_keeps_a_nan`: with one separation a NaN, the cursor's least separation past it is a NaN, and before it
    //   finite.

    use kernel::chart::Latent as LatentChart;
    use kernel::generated::links::Defaults;
    use kernel::occupant::rk4::Rk4;
    use kernel::regularisation::{Composed, NoRegularisation};
    use proptest::prelude::*;

    use engine::contract::sim_config::{
        Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
    };
    use engine::first_slice::Quad;
    use engine::inspector::ic_edit::{PlainIc, SplitMix};
    use engine::inspector::readouts::{
        as_built, class, compute_ic, compute_ic_state, conditioning, conditioning_flag, gauge,
        gauge_error, Class, Gauge,
    };
    use engine::precision::{compute_built, compute_ic as precision_compute_ic};
    use validation::negative_control;

    /// A generic IC: unequal masses, a scalene triangle, some motion and a net momentum.
    fn generic() -> PlainIc {
        PlainIc {
            m: [1.0, 1.3, 0.8],
            r: [[-0.5, 0.1], [0.5, -0.05], [0.1, 0.7]],
            v: [[0.1, 0.3], [-0.2, 0.05], [0.15, -0.25]],
        }
    }

    /// `generic` with body 2 at `|ρ| = d` from body 1, along a fixed direction.
    fn with_rho(d: f64) -> PlainIc {
        let mut ic = generic();
        ic.r[1] = [ic.r[0][0] + 0.6 * d, ic.r[0][1] + 0.8 * d];
        ic
    }

    /// `generic` scaled by `s` about its centre of mass.
    fn scaled(s: f64) -> PlainIc {
        let mut ic = generic();
        let c = ic.centre();
        ic.scale(s, c);
        ic
    }

    /// Encode's `z` and `lookup_clamped` at `ic`.
    fn encoded(ic: &PlainIc) -> ([f64; 8], bool) {
        let x = ic.com_frame().unwrap();
        let e = kernel::encode::encode::<Defaults, f64>(&x);
        (e.z.z, e.blocks.clamped != 0 || e.canonical.clamped)
    }

    fn check_rises(name: &str, kappa: &dyn Fn(&PlainIc) -> f64, ics: impl Fn(f64) -> PlainIc) {
        let values: Vec<f64> = (1..=8).map(|k| kappa(&ics(10f64.powi(-k)))).collect();
        eprintln!("{name}: κ_C at 10⁻¹ … 10⁻⁸: {values:?}");
        for w in values.windows(2) {
            assert!(w[1] > w[0], "{name}: κ_C does not rise: {values:?}");
        }
        let ratio = values[7] / values[1];
        assert!(
            ratio >= 1e5,
            "{name}: κ_C rises only by {ratio:.3e} from 10⁻² to 10⁻⁸"
        );
    }

    fn check_blowup(kappa: &dyn Fn(&PlainIc) -> f64) {
        let mut rng = SplitMix(7);
        let worst = (0..500)
            .map(|_| kappa(&PlainIc::random(&mut rng)))
            .fold(0.0, f64::max);
        eprintln!("500 random ICs: largest κ_C {worst:.3e}");
        assert!(
            worst.is_finite() && worst < conditioning_flag(),
            "κ_C is not finite and under the flag elsewhere: {worst:e}"
        );
        // λ̃ = 0: body 3 at the centre of mass of bodies 1 and 2.
        let mut lambda_pole = generic();
        let m01 = lambda_pole.m[0] + lambda_pole.m[1];
        lambda_pole.r[2] = [0, 1].map(|c| {
            (lambda_pole.m[0] * lambda_pole.r[0][c] + lambda_pole.m[1] * lambda_pole.r[1][c]) / m01
        });
        let k = kappa(&lambda_pole);
        eprintln!("λ̃ = 0: κ_C {k:.3e}");
        assert!(
            k.is_finite() && k < conditioning_flag(),
            "κ_C is not finite at the pole λ̃ = 0: {k:e}"
        );
        // ρ = 0: bodies 1 and 2 on one point.
        let rho_pole = with_rho(0.0);
        let k = kappa(&rho_pole);
        eprintln!("ρ = 0: κ_C {k:e}");
        assert!(
            k.is_nan() || k >= conditioning_flag(),
            "κ_C is not flagged at ρ = 0: {k:e}"
        );
        for (name, ic) in [("λ̃ = 0", lambda_pole), ("ρ = 0", rho_pole)] {
            let (z, clamped) = encoded(&ic);
            eprintln!("{name}: z {z:.3?}, clamped {clamped}");
            assert!(
                z.iter().all(|x| x.is_finite()) && clamped,
                "{name}: z is not finite and SAT-flagged"
            );
        }
    }

    #[test]
    fn conditioning_blowup() {
        check_blowup(&conditioning);
    }

    /// `κ` rises at both sites, `ρ → 0` and `R → 0`.
    fn check_both_rise(kappa: &dyn Fn(&PlainIc) -> f64) {
        check_rises("ρ → 0", kappa, with_rho);
        check_rises("R → 0", kappa, scaled);
    }

    #[test]
    fn conditioning_rises_at_both_sites() {
        check_both_rise(&conditioning);
    }

    negative_control!(
    conditioning_blowup,
    "encode's κ (inverse_encode_contract Part 4) in κ_C's place: a difference at a fixed step, finite and unflagged at ρ = 0",
    expected = "κ_C is not flagged at ρ = 0",
    check_blowup(&|ic: &PlainIc| kernel::encode::ingest::kappa::<Defaults, f64>(
        &ic.com_frame().unwrap()
    ))
);

    negative_control!(
        conditioning_rises_at_both_sites,
        "a finite κ_C capped at 10³: it stops rising",
        expected = "κ_C does not rise",
        check_both_rise(&|ic: &PlainIc| {
            let k = conditioning(ic);
            if k.is_finite() {
                k.min(1e3)
            } else {
                k
            }
        })
    );

    // ── The four handles ─────────────────────────────────────────────────────────────────────────────────────────────

    /// A random interior IC, as `PlainIc::random` draws one.
    fn interior() -> impl Strategy<Value = PlainIc> {
        let pair = || (-0.9f64..0.9, -0.9f64..0.9).prop_map(|(x, y)| [x, y]);
        let vel = || (-0.6f64..0.6, -0.6f64..0.6).prop_map(|(x, y)| [x, y]);
        (
            [0.4f64..1.8, 0.4f64..1.8, 0.4f64..1.8],
            [pair(), pair(), pair()],
            [vel(), vel(), vel()],
        )
            .prop_map(|(m, r, v)| PlainIc { m, r, v })
            .prop_filter("two bodies within 0.05", |ic| {
                (0..3).all(|j| (j + 1..3).all(|k| ic.distance(j, k) > 0.05))
            })
    }

    /// The handles: translate by `t`, boost by `b`, turn by `a` and scale by `s`, each about the centre of mass.
    #[derive(Clone, Copy, Debug)]
    struct Handles {
        t: [f64; 2],
        b: [f64; 2],
        a: f64,
        s: f64,
    }

    fn handles() -> impl Strategy<Value = Handles> {
        (
            (-3.0f64..3.0, -3.0f64..3.0),
            (-2.0f64..2.0, -2.0f64..2.0),
            -3.1f64..3.1,
            -3.0f64..3.0,
        )
            .prop_map(|(t, b, a, s)| Handles {
                t: [t.0, t.1],
                b: [b.0, b.1],
                a,
                s: 10f64.powf(s),
            })
    }

    /// Every number of a class readout, named.
    fn numbers(c: &Class) -> Vec<(&'static str, f64)> {
        let mut out: Vec<(&'static str, f64)> = c.z.iter().map(|z| ("z", *z)).collect();
        out.extend([
            ("α", c.alpha),
            ("β", c.beta),
            ("E", c.energy),
            ("L_z", c.l_z),
        ]);
        out.extend([("I", c.inertia)]);
        for k in 0..3 {
            out.extend([
                ("mass", c.masses[k]),
                ("separation", c.separations[k]),
                ("distance from CoM", c.com_distance[k]),
                ("angle", c.angles[k]),
                ("|p|", c.momenta[k]),
            ]);
        }
        for j in c.jacobi {
            out.extend([("Jacobi momentum", j[0]), ("Jacobi momentum", j[1])]);
        }
        out
    }

    fn close(a: f64, b: f64, rel: f64) -> bool {
        (a - b).abs() <= rel * a.abs().max(1.0)
    }

    fn check_invariance(
        ic: PlainIc,
        h: Handles,
        readouts: &dyn Fn(&PlainIc) -> Option<Class>,
    ) -> Result<(), TestCaseError> {
        let base = readouts(&ic).unwrap();
        let c = ic.centre();
        let moves: [(&str, PlainIc); 4] = [
            ("translate", {
                let mut x = ic;
                x.translate(h.t);
                x
            }),
            ("boost", {
                let mut x = ic;
                x.boost(h.b);
                x
            }),
            ("rotate", {
                let mut x = ic;
                x.rotate(h.a, c);
                x
            }),
            ("scale", {
                let mut x = ic;
                x.scale(h.s, c);
                x
            }),
        ];
        for (name, moved) in moves {
            let got = readouts(&moved).unwrap();
            for ((what, a), (_, b)) in numbers(&base).into_iter().zip(numbers(&got)) {
                prop_assert!(
                    close(a, b, 1e-9),
                    "{name}-all moves the readout {what}: {a:e} → {b:e}"
                );
            }
        }
        let err = gauge_error(&ic).unwrap();
        prop_assert!(err <= 1e-12, "the gauge error is {err:e}");
        Ok(())
    }

    #[test]
    fn readout_invariance() {
        validation::prop::run(&(interior(), handles()), |(ic, h)| {
            check_invariance(ic, h, &class)
        });
    }

    /// The class readouts read off the IC as built, not its representative: scale-all moves `E` there.
    #[cfg(feature = "controls")]
    fn as_built_readouts(ic: &PlainIc) -> Option<Class> {
        let mut c = class(ic)?;
        c.energy = ic.energy() / ic.total_mass().powi(2);
        Some(c)
    }

    negative_control!(
        readout_invariance,
        "E read off the IC as built: scale-all moves it",
        expected = "scale-all moves the readout E",
        validation::prop::run(&(interior(), handles()), |(ic, h)| {
            check_invariance(ic, h, &as_built_readouts)
        })
    );

    /// `κ_C` holds under translate-all, boost-all and rotate-all. Scale-all can move it: Part 4's extents are
    /// floored at 1.
    fn check_kappa_invariance(
        ic: PlainIc,
        h: Handles,
        kappa_of: &dyn Fn(&PlainIc) -> f64,
    ) -> Result<(), TestCaseError> {
        let kappa = kappa_of(&ic);
        let c = ic.centre();
        let (mut t, mut b, mut r) = (ic, ic, ic);
        t.translate(h.t);
        b.boost(h.b);
        r.rotate(h.a, c);
        for (name, moved) in [("translate", t), ("boost", b), ("rotate", r)] {
            let k = kappa_of(&moved);
            prop_assert!(
                (k - kappa).abs() <= 1e-9 * kappa,
                "{name}-all moves κ_C: {kappa:e} → {k:e}"
            );
        }
        Ok(())
    }

    #[test]
    fn conditioning_invariance() {
        validation::prop::run(&(interior(), handles()), |(ic, h)| {
            check_kappa_invariance(ic, h, &conditioning)
        });
    }

    negative_control!(
        conditioning_invariance,
        "κ_C with the mass columns, which carry the absolute positions and the total momentum",
        expected = "moves κ_C",
        validation::prop::run(&(interior(), handles()), |(ic, h)| {
            check_kappa_invariance(ic, h, &|ic: &PlainIc| {
                as_built(ic).map_or(f64::INFINITY, |x| {
                    engine::inspector::readouts::conditioning_with_masses(&x)
                })
            })
        })
    );

    fn check_gauge_moves(gauge_of: &dyn Fn(&PlainIc) -> Option<Gauge>) {
        let ic = generic();
        let g = gauge_of(&ic).unwrap();
        let mut boosted = ic;
        boosted.boost([0.3, 0.0]);
        let mut big = ic;
        big.scale(4.0, ic.centre());
        let (gb, gs) = (gauge_of(&boosted).unwrap(), gauge_of(&big).unwrap());
        assert!(
            (gb.v_com[0] - g.v_com[0] - 0.3).abs() < 1e-12,
            "v_com does not move with boost-all"
        );
        assert!(
            (gs.size / g.size - 4.0).abs() < 1e-12,
            "the size does not move with scale-all"
        );
        assert!(!g.flagged(), "a generic IC is flagged: κ_C {:e}", g.kappa);
    }

    #[test]
    fn gauge_readouts_move_with_their_handle() {
        check_gauge_moves(&gauge);
    }

    negative_control!(
        gauge_readouts_move_with_their_handle,
        "the gauge readouts read off the representative, where the gauge is already removed",
        expected = "v_com does not move with boost-all",
        check_gauge_moves(&|ic: &PlainIc| {
            let rep = engine::inspector::canonical::canonical(ic)?.ic;
            gauge(&rep)
        })
    );

    // ── The march ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A sim key at a short horizon under RK4 with no regulariser, the pair the bit-for-bit checks name by type.
    fn key() -> SimConfig {
        let quad = Quad {
            chart: LatentChart::<f32> {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            window: Window::SQUARE,
            size: [1, 1],
        };
        SimConfig {
            horizon: Horizon::at(2.0),
            integrator: Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Rk4,
            },
            ..quad.sim_key()
        }
    }

    type A = Composed<Rk4, NoRegularisation>;

    fn check_orbit(z: [f64; 8], ic: &PlainIc, key_of_reference: &SimConfig) {
        let k = key();
        let orbit = compute_ic(&k, &z).unwrap();
        let chart = LatentChart::<f64> {
            z0: z,
            q1: [0.0; 8],
            q2: [0.0; 8],
        };
        let direct =
            precision_compute_ic::<_, Defaults, A>(&chart, [0.5, 0.5], key_of_reference).unwrap();
        assert_eq!(
            format!("{:?}", orbit.sim_state),
            format!("{direct:?}"),
            "the orbit's SimState is not computeIC's"
        );
        assert_eq!(
            orbit.bodies[0][0], orbit.ic.r[0],
            "the path does not start at the IC"
        );
        let x = as_built(ic).unwrap();
        let built = compute_ic_state(&k, &x).unwrap();
        let direct = compute_built::<A>(&x, key_of_reference).unwrap();
        assert_eq!(
            format!("{:?}", built.sim_state),
            format!("{direct:?}"),
            "the orbit's SimState is not computeICState's"
        );
        let span = built.span();
        let at = built.at(span);
        assert!(at.ended, "the cursor at the span is before the end");
        assert_eq!(at.index, built.times.len() - 1, "the cursor at the span");
        for (i, t) in built.times.iter().enumerate().skip(1).take(20) {
            assert_eq!(built.index_at(*t), i, "the cursor at the time of state {i}");
        }
    }

    #[test]
    fn orbit_is_compute_ic() {
        let ic = generic();
        check_orbit(ic.latent().unwrap(), &ic, &key());
    }

    negative_control!(
        orbit_is_compute_ic,
        "the reference marched to another horizon",
        expected = "is not computeIC's",
        {
            let ic = generic();
            let other = SimConfig {
                horizon: Horizon::at(1.0),
                ..key()
            };
            check_orbit(ic.latent().unwrap(), &ic, &other)
        }
    );

    // ── The scalar readout's d_min ───────────────────────────────────────────────────────────────────────────────────────

    /// Checks, over random ICs marched under [`key`], that the pair `pair_of` reads for `d_min` is the pair whose
    /// separation along the recorded path is the least, where that pair is clear of the next by 20 %, and that `d_min` is
    /// no more than the path's least separation (the march samples more finely than the path keeps).
    fn check_d_min_pair(
        pair_of: &dyn Fn(&engine::inspector::readouts::Orbit) -> Option<&'static str>,
    ) {
        let mut rng = SplitMix(11);
        let mut checked = 0;
        for _ in 0..60 {
            let ic = PlainIc::random(&mut rng);
            let Some(z) = ic.latent() else { continue };
            let Ok(orbit) = compute_ic(&key(), &z) else {
                continue;
            };
            let Some((d_min, _)) = orbit.d_min() else {
                continue;
            };
            let least: [f64; 3] = std::array::from_fn(|k| {
                orbit
                    .separations
                    .iter()
                    .map(|s| s[k])
                    .fold(f64::INFINITY, f64::min)
            });
            let mut order = [0, 1, 2];
            order.sort_by(|&a, &b| least[a].total_cmp(&least[b]));
            if least[order[1]] < 1.2 * least[order[0]] {
                continue;
            }
            checked += 1;
            let want = engine::contract::display::pair_name(order[0] as u32);
            assert_eq!(
                pair_of(&orbit),
                want,
                "d_min's pair is not the closest pair: least separations {least:?}"
            );
            assert!(
                d_min <= least[order[0]] * (1.0 + 1e-3),
                "d_min {d_min} is above the path's least separation {}",
                least[order[0]]
            );
        }
        eprintln!("d_min pair checked on {checked} orbits");
        assert!(checked >= 10, "only {checked} orbits checked");
    }

    #[test]
    fn d_min_names_the_closest_pair() {
        check_d_min_pair(&|o| o.d_min().and_then(|(_, pair)| pair));
    }

    negative_control!(
        d_min_names_the_closest_pair,
        "the pair read from packed_b's bits, where packed_a holds it",
        expected = "d_min's pair is not the closest pair",
        check_d_min_pair(
            &|o| engine::contract::display::pair_name(kernel::payload::sd_dmin_pair(
                o.sim_state.packed_b
            ))
        )
    );

    /// Checks that `closest` (the least separation up to the cursor) of an orbit with one NaN separation is a NaN,
    /// never a good-looking number.
    fn check_closest_keeps_nan(closest: &dyn Fn(&engine::inspector::readouts::Orbit, f64) -> f64) {
        let ic = generic();
        let mut orbit = compute_ic(&key(), &ic.latent().unwrap()).unwrap();
        orbit.separations[1][0] = f64::NAN;
        let t = orbit.t_end();
        let got = closest(&orbit, t);
        assert!(got.is_nan(), "closest reads {got} past a NaN separation");
        let before = closest(&orbit, 0.0);
        assert!(before.is_finite(), "closest before the NaN reads {before}");
    }

    #[test]
    fn closest_keeps_a_nan() {
        check_closest_keeps_nan(&|o, t| o.at(t).closest);
    }

    negative_control!(
        closest_keeps_a_nan,
        "the least separation folded by f64::min, which drops a NaN",
        expected = "past a NaN separation",
        check_closest_keeps_nan(&|o, t| {
            o.separations[..=o.index_at(t)]
                .iter()
                .flatten()
                .copied()
                .fold(f64::INFINITY, f64::min)
        })
    );
}

// listen_chord: each ear of the whole run's chord is a set of its own.
//
// Criterion, fixed before the run: on the figure-eight, whose left ear has six lines and its right two, the levels at pan −0.9 sum to 0.286
// (0.22 × 1.3) within 1e-12, those at +0.9 too, and there is no other pan. In mono they sum to 0.22 at pan 0.

fn check_ears(lines: &[sonify::Line], ears: &[f64], each: f64) {
    for ear in ears {
        let of = lines.iter().filter(|l| l.pan == *ear);
        let sum: f64 = of.map(|l| l.weight).sum();
        assert!(
            (sum - each).abs() < 1e-12,
            "the ear at {ear} is weighed {sum}, not {each}"
        );
    }
    let stray = lines.iter().find(|l| !ears.contains(&l.pan));
    assert!(stray.is_none(), "a line at no ear: {stray:?}");
}

fn chord_of(channels: Channels) -> Vec<sonify::Line> {
    let s = Settings {
        channels,
        ..Settings::default()
    };
    let run = run_of(&eight_ic(1.0, 1.0), 20.0);
    Listening::of(&run, &s).chord().lines
}

#[test]
fn listen_chord() {
    let stereo = chord_of(Channels::Winding);
    println!("{stereo:?}");
    check_ears(&stereo, &[-0.9, 0.9], 0.22 * 1.3);
    check_ears(&chord_of(Channels::Mono), &[0.0], 0.22);
}

mod control_listen_chord {
    use super::*;
    negative_control!(
        listen_chord,
        "the two ears weighed as one set, so the fuller one is the louder",
        expected = "is weighed",
        {
            let mut lines = chord_of(Channels::Winding);
            for l in &mut lines {
                l.weight *= if l.pan < 0.0 { 0.8 } else { 1.2 };
            }
            check_ears(&lines, &[-0.9, 0.9], 0.22 * 1.3)
        }
    );
}

// listen_fallback_pan: a frame with no spectral line is heard by its mean rates, each no farther aside than a line.
//
// Criterion, fixed before the run: rates wholly to either side sound at pan ∓0.9 exactly, in mono at 0.

/// The pans of the head's lines where its frame has mean rates and no peaks.
fn fallback_pans(channels: Channels) -> Vec<f64> {
    let s = Settings {
        channels,
        ..Settings::default()
    };
    let mut l = Listening::of(&run_of(&eight_ic(1.0, 1.0), 20.0), &s);
    for (_, frame) in &mut l.frames {
        frame.mono.clear();
        frame.rates = [-1.0, 1.0]
            .map(|pan| sonify::Rate {
                f: pan * 0.5,
                weight: 1.0,
                pan,
            })
            .to_vec();
    }
    l.head(10.0).lines.iter().map(|l| l.pan).collect()
}

fn check_pans(pans: &[f64], want: [f64; 2]) {
    assert_eq!(pans, want, "a rate is heard too far aside");
}

#[test]
fn listen_fallback_pan() {
    check_pans(&fallback_pans(Channels::Winding), [-0.9, 0.9]);
    check_pans(&fallback_pans(Channels::Mono), [0.0, 0.0]);
}

mod control_listen_fallback_pan {
    use super::*;
    negative_control!(
        listen_fallback_pan,
        "a rate's pan taken whole",
        expected = "too far aside",
        check_pans(
            &fallback_pans(Channels::Winding)
                .iter()
                .map(|p| p / 0.9)
                .collect::<Vec<_>>(),
            [-0.9, 0.9]
        )
    );
}

// listen_ending: a run's ending names the bodies that met or left.
//
// Criterion, fixed before the run: of the starts below, six end in a collision, over all three pairs, and four in an
// escape, one of each body and one of all three. The pair named at each collision is the pair that comes within the
// collision radius first as the motion is followed on from the last sample by another integrator. The body named at
// each escape is the farthest from the centre of mass at the end, and all three are named only where, at the ending,
// the energy is positive and every pair is unbound and parting. The ending is no later than the last sample, and an
// escape's is where a march that stops on escapes ends, to a step (1e-3).
/// The sim key of the plane of `z_α` and `z_β` through the zero latent.
fn axes(t: f64) -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| f32::from(u8::from(i == k)));
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(t),
        ..quad.sim_key()
    }
}

/// The motion followed on from the run's last sample until a pair is within `r_coll`: that pair, by the body not in
/// it, and how long it took.
fn met(run: &Run, r_coll: f64) -> Option<(u32, f64)> {
    type S = [[f64; 2]; 3];
    let pairs = [(1usize, 2usize), (0, 2), (0, 1)];
    let gap = |r: &S, (a, b): (usize, usize)| [r[b][0] - r[a][0], r[b][1] - r[a][1]];
    let pull = |r: &S| {
        let mut f = [[0.0; 2]; 3];
        for (a, b) in pairs {
            let d = gap(r, (a, b));
            let cube = libm::pow(libm::hypot(d[0], d[1]), 3.0);
            for k in 0..2 {
                f[a][k] += run.m[b] * d[k] / cube;
                f[b][k] -= run.m[a] * d[k] / cube;
            }
        }
        f
    };
    let plus = |x: &S, dx: &S, h: f64| -> S {
        core::array::from_fn(|b| core::array::from_fn(|k| x[b][k] + h * dx[b][k]))
    };
    let (mut r, mut v) = (*run.r.last().unwrap(), *run.v.last().unwrap());
    let h = 1e-7;
    for n in 0..20_000 {
        if let Some(k) = (0..3).find(|k| {
            let d = gap(&r, pairs[*k]);
            libm::hypot(d[0], d[1]) < r_coll
        }) {
            return Some((k as u32, f64::from(n) * h));
        }
        let a1 = pull(&r);
        let (r2, v2) = (plus(&r, &v, h / 2.0), plus(&v, &a1, h / 2.0));
        let a2 = pull(&r2);
        let (r3, v3) = (plus(&r, &v2, h / 2.0), plus(&v, &a2, h / 2.0));
        let a3 = pull(&r3);
        let (r4, v4) = (plus(&r, &v3, h), plus(&v, &a3, h));
        let a4 = pull(&r4);
        for b in 0..3 {
            for k in 0..2 {
                r[b][k] += h / 6.0 * (v[b][k] + 2.0 * (v2[b][k] + v3[b][k]) + v4[b][k]);
                v[b][k] += h / 6.0 * (a1[b][k] + 2.0 * (a2[b][k] + a3[b][k]) + a4[b][k]);
            }
        }
    }
    None
}

/// The body farthest from the centre of mass at the last sample.
fn farthest(run: &Run) -> u8 {
    let r = run.r.last().unwrap();
    let com: [f64; 2] = core::array::from_fn(|k| (0..3).map(|i| run.m[i] * r[i][k]).sum());
    let from = |i: u8| libm::hypot(r[usize::from(i)][0] - com[0], r[usize::from(i)][1] - com[1]);
    (0..3u8)
        .max_by(|a, b| from(*a).total_cmp(&from(*b)))
        .unwrap()
}

/// Whether, at the first sample from `t`, the energy is positive and each pair is unbound and parting.
fn all_part(run: &Run, t: f64) -> bool {
    let k = run.t.partition_point(|x| *x < t).min(run.t.len() - 1);
    let (m, r, v) = (run.m, run.r[k], run.v[k]);
    let mut energy: f64 = (0..3)
        .map(|i| 0.5 * m[i] * (v[i][0] * v[i][0] + v[i][1] * v[i][1]))
        .sum();
    let mut part = true;
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        let d = [r[b][0] - r[a][0], r[b][1] - r[a][1]];
        let w = [v[b][0] - v[a][0], v[b][1] - v[a][1]];
        let bind = m[a] * m[b] / libm::hypot(d[0], d[1]);
        energy -= bind;
        let reduced = m[a] * m[b] / (m[a] + m[b]);
        part &= 0.5 * reduced * (w[0] * w[0] + w[1] * w[1]) > bind;
        part &= d[0] * w[0] + d[1] * w[1] > 0.0;
    }
    part && energy > 0.0
}

fn check_ending(run: &Run, ending: &sonify::Ending) {
    match ending.what() {
        Some(sonify::Ended::Collision(Some(pair))) => {
            let first = met(run, axes(1.0).collision.r_coll).map(|m| m.0);
            let named = 3 - u32::from(pair[0]) - u32::from(pair[1]);
            assert_eq!(
                Some(named),
                first,
                "the pair that met is not the pair named"
            );
        }
        Some(sonify::Ended::Escape(body)) => {
            assert_eq!(body.is_none(), all_part(run, ending.t), "all three left");
            let far = farthest(run);
            assert_eq!(body.unwrap_or(far), far, "that body did not leave");
        }
        what => panic!("neither a pair nor a body named: {what:?}"),
    }
    assert!(ending.t <= run.t_end() + 1e-9, "an ending after the end");
}

/// The run and its ending as Listen makes them.
fn ended_at(sim: &SimConfig, at: [f64; 2]) -> (Run, sonify::Ending) {
    ended_in(sim, at, u32::MAX)
}

/// The same, marched in slices of `by` steps.
fn ended_in(sim: &SimConfig, at: [f64; 2], by: u32) -> (Run, sonify::Ending) {
    let start = start_at(sim, at).unwrap();
    let mut march = engine::hover::stepped::SteppedRun::new(&start, sim, None, 0.0).unwrap();
    while !march.advance(by) {}
    let marched = march.finish();
    (marched.run, marched.ending.unwrap())
}

fn endings() -> Vec<(Run, sonify::Ending)> {
    let on = |n: f64, i: usize| [i as f64 % n, libm::floor(i as f64 / n)].map(|x| (x + 0.5) / n);
    // At 21, 27 and 30 a body meets one of a tight pair, which is still the nearer pair at the last sample.
    let two = [0, 20, 58, 21, 27, 30, 26, 45, 76].map(|i| (axes(40.0), on(10.0, i)));
    two.into_iter()
        .chain([(key(20.0), on(6.0, 5))])
        .map(|(mut sim, at)| {
            // The starts were picked by how this pair ends them; near a collision another pair's run ends otherwise.
            sim.integrator = Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Rk4,
            };
            ended_at(&sim, at)
        })
        .collect()
}

#[test]
fn listen_ending() {
    let endings = endings();
    let mut named = Vec::new();
    for (run, ending) in &endings {
        println!("{:?} at {}", ending.what(), ending.t);
        check_ending(run, ending);
        named.push(format!("{:?}", ending.what().unwrap()));
    }
    let met = named.iter().filter(|n| n.starts_with("Collision")).count();
    assert_eq!((endings.len(), met), (10, 6));
    named.sort_unstable();
    named.dedup();
    assert_eq!(named.len(), 7, "not every ending is here: {named:?}");
    check_escape_time(|ending, _| ending.t);
}

fn check_escape_time(at: impl Fn(&sonify::Ending, &Run) -> f64) {
    let mut left = 0;
    for i in 0..36 {
        let start = [i % 6, i / 6].map(|x| (f64::from(x) + 0.5) / 6.0);
        let mut sim = key(100.0);
        let (run, ending) = ended_in(&sim, start, [u32::MAX, 97, 1000][i as usize % 3]);
        if !matches!(ending.what(), Some(sonify::Ended::Escape(_))) {
            continue;
        }
        sim.escape.stop_on_escape = true;
        let (stopped, _) = ended_at(&sim, start);
        if stopped.t_end() > run.t_end() - 1.0 {
            continue;
        }
        let off = (at(&ending, &run) - stopped.t_end()).abs();
        println!("start {i}: escape at {}, off by {off}", ending.t);
        assert!(
            off < 1e-3,
            "the escape is {off} from where the march stops on it"
        );
        left += 1;
    }
    assert!(left >= 3, "only {left} starts leave before the end");
}

mod control_listen_ending_time {
    use super::*;
    negative_control!(
        listen_ending,
        "an escape timed at the run's end, which the playhead may never reach",
        expected = "from where the march stops on it",
        check_escape_time(|_, run| run.t_end())
    );
}

mod control_listen_ending {
    use super::*;
    negative_control!(
        listen_ending,
        "a collision's detail read as the pair's place in 1–2, 1–3, 2–3",
        expected = "is not the pair named",
        {
            for (run, mut ending) in endings() {
                if matches!(ending.what(), Some(sonify::Ended::Collision(Some(_)))) {
                    ending.detail = 2 - ending.detail;
                    check_ending(&run, &ending);
                }
            }
        }
    );
}
