//! The change-10 re-run: the Python cross-check's Aarseth–Zare cases against the patched NumPy reference, and the
//! divergence-vs-horizon table (`cargo xtask gate change10-rerun`; dd_validation_orbits §0.1 and §5,
//! dd_predictability_horizon §7).
//!
//! **The reference side.** Six AZ cases (`az_t0p5` … `az_t13`) from the cross-check's NumPy reference: the 3 × 3
//! near-field window of `tb.burrau_grid`, masses `(3, 4, 5)` at rest, η = 0.01, `dtau_mode = per-step-interval`,
//! `clamp_final = 1`, and `tb_az.integrate_az`'s secant landing on (the overshoot patch adopted). The dumps are frozen
//! under `fixtures/gates/change10-rerun/` (outside numbers; their `#` headers name the case, step control and masses)
//! and read here; nothing regenerates them.
//!
//! **The Rust side.** The kernel's Aarseth–Zare march (`kernel::regularisation::az::march`, RK4), driven as
//! prin-rs's `dump_ref.py` drives the NumPy one: one sync interval per call, interval `k` of length `(k+1)·T/n − k·T/n`, the
//! reference's own floats, from the Cartesian state the last interval returned. The initial positions are read from the
//! body plane's recorded fixture (its `xcheck_near_field` window: the reference's own linspace nodes), so both sides
//! start from bit-identical states. The step control is set to the reference's: η = 0.01, `TINY = 1e-300`, the
//! predictive limit off (`f = 0`; the reference has none), no step budget, the landing clamp on.
//!
//! **What still differs, by construction.** The landing: the reference's secant stops within `1e-14·dt_left` of the
//! boundary and sets the clock to it; the kernel's secant and bisection land with no tolerance (R-998). The state
//! carried between intervals: the reference carries velocities, the kernel momenta (`v = p/m` at registration). Both
//! inject an ulp-sized difference at every boundary, so the intercept is a few ulp per boundary, not one.
//!
//! **The criteria** (the archived kernel brief's, fixed before the run): the largest position or velocity difference
//! over the nine trajectories at most `1e-13` at `t ≤ 2`, where chaos has had no time to amplify, and at most `1e-10`
//! at `t = 13`; and the reference body chosen at every sync boundary the same on both sides. The control runs the
//! kernel without the landing fix (clamp, secant and bisection off: the overshoot the patch removed) against the same
//! patched reference, and must fail them.
//!
//! **The horizon figure.** From the table, `λ` is the least-squares slope of `ln max|Δ|` on `t` over `t ≥ 2`, and the
//! f64 horizon is the time the fitted divergence reaches the system's size, the Burrau hyperradius `R = √5`:
//! `t_f64 = (ln R − b)/λ`, `b` the fit's intercept. It is the method R-119 hands to the GPU measurement: the same fit
//! on a CPU-f64 against GPU-f32 table.

use std::fmt::Write as _;
use std::path::Path;

use kernel::occupant::rk4::Rk4;
use kernel::occupant::State;
use kernel::regularisation::az::{march, AzCount, AzParams, End, ExplicitTest};

use crate::az::Quiet;
use crate::bodyplane::Fixture as BodyFixture;
use crate::gate::report::Verdict;
use crate::gate::reregistration::BURRAU_M;
use crate::gate::{MeasurementConfig, MeasurementControl, MeasurementGate};

/// The gate's name.
pub const NAME: &str = "change10-rerun";

/// The cases, `(name, t_max)`, as prin-rs's `tools/xcheck/cases.py`'s `AZ_HORIZONS`.
pub const CASES: [(&str, f64); 6] = [
    ("az_t0p5", 0.5),
    ("az_t1", 1.0),
    ("az_t2", 2.0),
    ("az_t4", 4.0),
    ("az_t8", 8.0),
    ("az_t13", 13.0),
];

/// `cases.py`'s `SYNC_INTERVAL`, `13/32`.
pub const SYNC_INTERVAL: f64 = 13.0 / 32.0;

/// The step factor the cases run.
pub const ETA: f64 = 0.01;

/// The bound at `t ≤ 2` (the module's note).
pub const EARLY: f64 = 1e-13;

/// The bound at `t = 13` (the module's note).
pub const LATE: f64 = 1e-10;

/// The Burrau hyperradius, `√5`: the system's size, where the horizon is read.
pub const SIZE: f64 = 2.236_067_977_499_79;

/// `cases.py`'s `n_sync_for`: `max(1, round(t/SYNC_INTERVAL))`, Python's round half to even.
pub fn n_sync(t_max: f64) -> u32 {
    let x = t_max / SYNC_INTERVAL;
    let r = x.round();
    let r = if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    };
    (r as u32).max(1)
}

/// Which landing the kernel runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// The landing fix: clamp, secant (4) and bisection (64), R-998.
    Fix,
    /// The control: no clamp, no secant, no bisection, the overshoot the patch removed.
    Off,
}

/// The step control at the reference's settings, with `landing`, on an interval of length `dt`.
pub fn params(dt: f64, landing: Landing) -> AzParams<f64> {
    let fix = landing == Landing::Fix;
    AzParams {
        eta: ETA,
        delta_sync: dt,
        tiny: 1e-300,
        predictive_f: 0.0,
        step_budget_rate: 0.0,
        n_min: u32::MAX,
        clamp: fix,
        secant_tries: if fix { 4 } else { 0 },
        bisect_tries: if fix { 64 } else { 0 },
    }
}

/// One trajectory's end: positions and velocities in the reference's column order, the reference body per sync, the
/// physical time.
#[derive(Clone, Debug, PartialEq)]
pub struct End12 {
    pub state: [f64; 12],
    pub refs: Vec<u32>,
    pub t: f64,
    pub ended: bool,
}

/// The positions then velocities of `s`, the reference's column order.
fn columns(s: &State<f64>) -> [f64; 12] {
    let v = |i: usize| [s.p[i][0] / s.m[i], s.p[i][1] / s.m[i]];
    [
        s.r[0][0],
        s.r[0][1],
        s.r[1][0],
        s.r[1][1],
        s.r[2][0],
        s.r[2][1],
        v(0)[0],
        v(0)[1],
        v(1)[0],
        v(1)[1],
        v(2)[0],
        v(2)[1],
    ]
}

/// The kernel's march of one trajectory from body 0 at `at` to `t_max` over `n` intervals, as prin-rs's `dump_ref.py`
/// steps it; `at_boundary` sees the state at the end of each interval that ran.
fn march_intervals(
    at: [f64; 2],
    t_max: f64,
    n: u32,
    landing: Landing,
    mut at_boundary: impl FnMut(&[f64; 12]),
) -> End12 {
    let mut r = crate::gate::reregistration::BURRAU_R;
    r[0] = at;
    let mut s = State {
        m: BURRAU_M,
        r,
        p: [[0.0; 2]; 3],
    };
    let mut count = AzCount::<f64>::new();
    let mut refs = Vec::new();
    let mut t_prev = 0.0;
    let mut t = 0.0;
    for k in 0..n {
        let t_target = f64::from(k + 1) * t_max / f64::from(n);
        let p = params(t_target - t_prev, landing);
        let out = march::<Rk4, f64, Quiet, ExplicitTest>(
            &s,
            0,
            1,
            count,
            &p,
            &mut Quiet,
            &mut ExplicitTest,
        );
        refs.push(out.count.reference);
        s = out.state;
        count = out.count;
        t = if out.boundary == 1 {
            t_target
        } else {
            t_prev + out.t
        };
        t_prev = t_target;
        if count.end != End::Marching {
            break;
        }
        at_boundary(&columns(&s));
    }
    End12 {
        state: columns(&s),
        refs,
        t,
        ended: count.end != End::Marching,
    }
}

/// The kernel's march of one trajectory from body 0 at `at` to `t_max` over `n` intervals.
pub fn run(at: [f64; 2], t_max: f64, n: u32, landing: Landing) -> End12 {
    march_intervals(at, t_max, n, landing, |_| {})
}

/// One recorded reference dump: its header and, per row, the state, the time and the reference bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct Dump {
    pub header: Vec<String>,
    pub rows: Vec<([f64; 12], f64, f64, Vec<u32>)>,
}

/// Reads `fixtures/gates/change10-rerun/ref_<case>.tsv` under `root`.
pub fn dump(root: &Path, case: &str) -> Result<Dump, String> {
    let path = root
        .join("fixtures/gates")
        .join(NAME)
        .join(format!("ref_{case}.tsv"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut header = Vec::new();
    let mut rows = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        if line.starts_with('#') {
            header.push(line.to_owned());
            continue;
        }
        let v: Vec<f64> = line
            .split('\t')
            .map(|c| {
                c.parse::<f64>()
                    .map_err(|e| format!("{}: `{c}`: {e}", path.display()))
            })
            .collect::<Result<_, _>>()?;
        if v.len() < 18 {
            return Err(format!("{}: a row of {} cells", path.display(), v.len()));
        }
        let mut st = [0.0; 12];
        st.copy_from_slice(&v[1..13]);
        let refs = v[17..].iter().map(|&x| x as u32).collect();
        rows.push((st, v[13], v[15], refs));
    }
    Ok(Dump { header, rows })
}

/// One row of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    pub case: &'static str,
    pub t_max: f64,
    pub n_sync: u32,
    /// The largest position or velocity difference.
    pub max_abs: f64,
    /// The largest relative difference.
    pub max_rel: f64,
    /// Whether every sync boundary's reference body agrees.
    pub refs_equal: bool,
    /// The largest relative energy drift on the reference side.
    pub drift: f64,
    /// Whether any kernel trajectory ended early.
    pub ended: bool,
}

/// The divergence-vs-horizon table under `landing`.
pub fn table(root: &Path, landing: Landing) -> Result<Vec<TableRow>, String> {
    let fx = BodyFixture::load(root)?;
    let k = fx
        .cases
        .iter()
        .position(|c| c.name == "xcheck_near_field")
        .ok_or("the body plane fixture has no xcheck_near_field window")?;
    let mut ics: Vec<(u32, u32, [f64; 2])> = fx
        .rows
        .iter()
        .filter(|r| r.case == k)
        .map(|r| (r.j, r.i, [r.x, r.y]))
        .collect();
    ics.sort_by_key(|&(j, i, _)| (j, i));
    let mut out = Vec::new();
    for (case, t_max) in CASES {
        let d = dump(root, case)?;
        let n = n_sync(t_max);
        let want = format!("n_sync={n} eta={ETA}");
        if !d
            .header
            .iter()
            .any(|h| h.contains(&want) && h.contains("clamp_final=1"))
        {
            return Err(format!(
                "ref_{case}.tsv was not recorded at {want} with clamp_final=1"
            ));
        }
        if d.rows.len() != ics.len() {
            return Err(format!(
                "ref_{case}.tsv has {} rows, not {}",
                d.rows.len(),
                ics.len()
            ));
        }
        let mut row = TableRow {
            case,
            t_max,
            n_sync: n,
            max_abs: 0.0,
            max_rel: 0.0,
            refs_equal: true,
            drift: 0.0,
            ended: false,
        };
        for ((_, _, at), (want, _t, drift, refs)) in ics.iter().zip(&d.rows) {
            let got = run(*at, t_max, n, landing);
            row.ended |= got.ended;
            row.refs_equal &= &got.refs == refs;
            row.drift = row.drift.max(*drift);
            for (a, b) in got.state.iter().zip(want) {
                let diff = (a - b).abs();
                let diff = if diff.is_nan() { f64::INFINITY } else { diff };
                row.max_abs = row.max_abs.max(diff);
                row.max_rel = row.max_rel.max(diff / a.abs().max(b.abs()).max(1e-300));
            }
        }
        out.push(row);
    }
    Ok(out)
}

/// The least-squares line `y = b + λx` through `pts`: `(λ, b)`; `None` for fewer than two points or no spread in `x`.
pub fn fit_line(pts: &[(f64, f64)]) -> Option<(f64, f64)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (mx, my) = (sx / n, sy / n);
    let sxy: f64 = pts.iter().map(|(x, y)| (x - mx) * (y - my)).sum();
    let sxx: f64 = pts.iter().map(|(x, _)| (x - mx) * (x - mx)).sum();
    if sxx == 0.0 {
        return None;
    }
    let lambda = sxy / sxx;
    Some((lambda, my - lambda * mx))
}

/// The least-squares fit `ln max|Δ| = b + λt` over the rows at `t ≥ 2` with a nonzero difference: `(λ, b)`.
pub fn fit(rows: &[TableRow]) -> Option<(f64, f64)> {
    let pts: Vec<(f64, f64)> = rows
        .iter()
        .filter(|r| r.t_max >= 2.0 && r.max_abs > 0.0 && r.max_abs.is_finite())
        .map(|r| (r.t_max, r.max_abs.ln()))
        .collect();
    fit_line(&pts)
}

/// Whether the table meets the criteria, and each failure.
pub fn judge(rows: &[TableRow]) -> Vec<String> {
    let mut bad = Vec::new();
    for r in rows {
        if r.t_max <= 2.0 && (r.max_abs.is_nan() || r.max_abs > EARLY) {
            bad.push(format!(
                "{}: max|Δ| {:.3e} > {EARLY:e} at t ≤ 2",
                r.case, r.max_abs
            ));
        }
        if r.t_max == 13.0 && (r.max_abs.is_nan() || r.max_abs > LATE) {
            bad.push(format!(
                "{}: max|Δ| {:.3e} > {LATE:e} at t = 13",
                r.case, r.max_abs
            ));
        }
        if !r.refs_equal {
            bad.push(format!(
                "{}: the reference body differs at a sync boundary",
                r.case
            ));
        }
        if r.ended {
            bad.push(format!(
                "{}: a kernel trajectory ended before t_max",
                r.case
            ));
        }
    }
    bad
}

/// The table as text, with the growth between rows, the fit and the horizon.
pub fn text(rows: &[TableRow], landing: Landing) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "kernel AZ ({}) against the patched NumPy reference (dtau_mode=per-step-interval, clamp_final=1, land_iterate on)",
        match landing {
            Landing::Fix => "landing fix on",
            Landing::Off => "landing fix off: the control",
        }
    );
    let _ = writeln!(
        s,
        "| case | t_max | n_sync | max \\|Δ\\| | max rel | refs | drift (ref) | growth |\n|---|---|---|---|---|---|---|---|"
    );
    let mut prev: Option<&TableRow> = None;
    for r in rows {
        let growth = match prev {
            Some(p) if p.max_abs > 0.0 && r.max_abs > 0.0 => {
                format!(
                    "exp({:.2} t)",
                    (r.max_abs / p.max_abs).ln() / (r.t_max - p.t_max)
                )
            }
            _ => String::new(),
        };
        let _ = writeln!(
            s,
            "| {} | {} | {} | {:.3e} | {:.3e} | {} | {:.2e} | {} |",
            r.case,
            r.t_max,
            r.n_sync,
            r.max_abs,
            r.max_rel,
            if r.refs_equal { "same" } else { "DIFFER" },
            r.drift,
            growth
        );
        prev = Some(r);
    }
    match fit(rows) {
        Some((lambda, b)) => {
            let _ = writeln!(
                s,
                "\nfit over t ≥ 2: ln max|Δ| = {b:.3} + {lambda:.3}·t (intercept e^b = {:.2e}); the divergence reaches R = √5 at t_f64 = {:.1}",
                b.exp(),
                (SIZE.ln() - b) / lambda
            );
        }
        None => {
            let _ = writeln!(s, "\nfit over t ≥ 2: too few nonzero rows");
        }
    }
    let bad = judge(rows);
    let _ = writeln!(
        s,
        "criteria (≤ {EARLY:e} at t ≤ 2, ≤ {LATE:e} at t = 13, the same reference bodies): {}",
        if bad.is_empty() {
            "met".to_owned()
        } else {
            format!("NOT met: {}", bad.join("; "))
        }
    );
    s
}

/// A control input: which landing the kernel runs.
#[derive(serde::Deserialize)]
struct Control {
    description: String,
    landing: String,
}

/// The change-10 re-run, a measurement (outside numbers: reported, never blocking).
pub struct Change10Gate;

impl MeasurementGate for Change10Gate {
    fn name(&self) -> &'static str {
        NAME
    }

    fn control(
        &self,
        _config: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let c: Control =
            serde::Deserialize::deserialize(fixture).map_err(|e| format!("{name}: {e}"))?;
        let landing = match c.landing.as_str() {
            "fix" => Landing::Fix,
            "off" => Landing::Off,
            other => return Err(format!("{name}: no landing `{other}` (fix or off)")),
        };
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let rows = table(&root, landing)?;
        let t = text(&rows, landing);
        println!("{t}");
        Ok(MeasurementControl {
            description: c.description.clone(),
            verdict: if judge(&rows).is_empty() {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            markdown: format!("# {NAME}: {name}\n\n{}\n\n{t}", c.description),
        })
    }

    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--shadow"] => {
                println!("{}", shadow_text(&shadow(SHADOW_SEED)));
                Ok(())
            }
            ["--shadow", seed] => {
                let seed: f64 = seed
                    .parse()
                    .map_err(|e| format!("{NAME}: seed `{seed}`: {e}"))?;
                println!("{}", shadow_text(&shadow(seed)));
                Ok(())
            }
            ["--table"] => {
                for landing in [Landing::Fix, Landing::Off] {
                    println!("{}", text(&table(root, landing)?, landing));
                }
                Ok(())
            }
            _ => Err(format!(
                "{NAME}: unrecognised flags `{}`; --table, --shadow or --shadow <seed>",
                args.join(" ")
            )),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The ensemble shadow run: the f64 horizon figure.
// ---------------------------------------------------------------------------------------------------------------

/// The ensemble's grid: `ENSEMBLE_N × ENSEMBLE_N` positions of body 0 over the square of half-width [`ENSEMBLE_HALF`]
/// about `(1, 3)`, the near-field window of the cross-check widened from 3 × 3 to 16 × 16 nodes.
pub const ENSEMBLE_N: u32 = 16;

/// The ensemble window's half-width.
pub const ENSEMBLE_HALF: f64 = 0.05;

/// The ensemble's length in sync intervals of [`SYNC_INTERVAL`]: `t = 96 · 13/32 = 39`.
pub const ENSEMBLE_SYNCS: u32 = 96;

/// The shadow's seed: the moved body's `x` shifted by `1e-12`. Neither smaller nor larger by accident. A one-ulp shift
/// is erased at the first registration (the reference body is 2, so `R₁ = (2.2e-16, 4)`, and the Levi-Civita inverse's
/// `(|R| + x)/2` rounds it away): both copies stay bitwise equal. At `1e-14` the landing's own few-`1e-14` round-off
/// noise adds to the seed, and the difference is not proportional to it (measured: the median at `t = 13` is 11× the
/// seed at `1e-14`, 1.9× at `1e-12` and `1e-11`); from `1e-12` up the response is linear, which is what [`Horizon::at_seed`]
/// rescales.
pub const SHADOW_SEED: f64 = 1e-12;

/// The fit starts here: before it the difference is still the landing's few-ulp noise, not chaotic growth.
pub const FIT_FROM: f64 = 4.0;

/// The fit stops before the first boundary where the ensemble's 90th-percentile difference reaches this: growth is no
/// longer exponential once most pairs approach the system's size.
pub const FIT_CEILING: f64 = 1e-2;

/// The bound-phase rate the fit is compared with (reported, never asserted): `λ ∈ [0.6, 0.8]`,
/// dd_predictability_horizon §7.2.
pub const LAMBDA_72: [f64; 2] = [0.6, 0.8];

/// The figure the fit is compared with (reported, never asserted): §7.2's `t_f64 ≈ 52`.
pub const HORIZON_72: f64 = 52.0;

/// The ensemble's statistic at one sync boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    pub t: f64,
    /// Pairs still marching, of the ensemble.
    pub alive: usize,
    /// The 10th, 50th and 90th percentile, over the pairs alive, of the largest position or velocity difference.
    pub q: [f64; 3],
}

/// The fitted growth: the line `ln quantile|Δ| = b + λ·t` over the window, and the horizon it gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Horizon {
    pub lambda: f64,
    pub b: f64,
    /// The fit's first and last boundary times.
    pub window: [f64; 2],
    pub points: usize,
}

impl Horizon {
    /// The time the fitted difference reaches the system's size [`SIZE`], from the seed the run used.
    pub fn at_run_seed(&self, run_seed: f64) -> f64 {
        self.at_seed(run_seed, run_seed)
    }

    /// The same, rescaled to a seed of `seed` instead of the run's `run_seed`: the line moves by `ln(seed/run_seed)`
    /// and the rate does not. Valid only for seeds of 1e-12 and above, where the response is linear; below that the landing's
    /// round-off dominates and the rescale is wrong.
    pub fn at_seed(&self, run_seed: f64, seed: f64) -> f64 {
        (SIZE.ln() - self.b - (seed / run_seed).ln()) / self.lambda
    }
}

/// The value at fraction `f` of the sorted `v` (nearest rank).
fn quantile(v: &[f64], f: f64) -> f64 {
    let i = ((v.len() as f64 - 1.0) * f).round() as usize;
    v[i.min(v.len() - 1)]
}

/// The ensemble's start positions: the grid's nodes row by row, linspace nodes as `tb.burrau_grid`'s.
pub fn ensemble_ics() -> Vec<[f64; 2]> {
    ensemble_grid(ENSEMBLE_N)
}

/// The same window at `n × n` nodes.
pub fn ensemble_grid(n: u32) -> Vec<[f64; 2]> {
    let node =
        |c: f64, i: u32| c - ENSEMBLE_HALF + 2.0 * ENSEMBLE_HALF * f64::from(i) / f64::from(n - 1);
    let mut v = Vec::new();
    for j in 0..n {
        for i in 0..n {
            v.push([node(1.0, i), node(3.0, j)]);
        }
    }
    v
}

/// Every pair's state-difference history: each start position marched on the production grid and again with its `x`
/// shifted by `seed`; element `k` of a history is the largest position or velocity difference at boundary `k + 1`. A
/// history is as long as the shorter of the two marches (one that ended stops it); a NaN difference is infinite.
pub fn shadow_histories(ics: &[[f64; 2]], seed: f64, syncs: u32) -> Vec<Vec<f64>> {
    let t_max = f64::from(syncs) * SYNC_INTERVAL;
    ics.iter()
        .map(|at| {
            let mut a = Vec::new();
            march_intervals(*at, t_max, syncs, Landing::Fix, |s| a.push(*s));
            let mut d = Vec::new();
            let mut k = 0;
            march_intervals([at[0] + seed, at[1]], t_max, syncs, Landing::Fix, |s| {
                if let Some(x) = a.get(k) {
                    let m = x.iter().zip(s).fold(0.0_f64, |m, (p, q)| {
                        let e = (p - q).abs();
                        m.max(if e.is_nan() { f64::INFINITY } else { e })
                    });
                    d.push(m);
                }
                k += 1;
            });
            d
        })
        .collect()
}

/// The ensemble's spread at each boundary, from the pairs' histories.
pub fn spreads(hist: &[Vec<f64>]) -> Vec<Spread> {
    let longest = hist.iter().map(Vec::len).max().unwrap_or(0);
    (0..longest)
        .map(|k| {
            let mut v: Vec<f64> = hist.iter().filter_map(|h| h.get(k).copied()).collect();
            v.sort_by(f64::total_cmp);
            Spread {
                t: f64::from(k as u32 + 1) * SYNC_INTERVAL,
                alive: v.len(),
                q: [quantile(&v, 0.1), quantile(&v, 0.5), quantile(&v, 0.9)],
            }
        })
        .collect()
}

/// Which quantile of the spread a fit follows: the typical pair or the worst tenth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Median,
    P90,
}

/// The growth fit over the ensemble's spreads: `ln` of the chosen quantile against `t` from [`FIT_FROM`] to the last
/// boundary before the 90th percentile reaches [`FIT_CEILING`] or past `last`, skipping boundaries where fewer than half the ensemble
/// is alive or the quantile is zero. A quantile, not the maximum: the maximum over a handful of trajectories jumps from
/// one to another as they pass through hierarchical, non-chaotic phases and is not monotone.
pub fn fit_spreads(sp: &[Spread], total: usize, which: Which, last: f64) -> Option<Horizon> {
    let mut pts = Vec::new();
    for s in sp.iter().filter(|s| s.t >= FIT_FROM && s.t <= last) {
        if s.q[2] >= FIT_CEILING {
            break;
        }
        let q = if which == Which::Median {
            s.q[1]
        } else {
            s.q[2]
        };
        if s.alive * 2 >= total && q > 0.0 {
            pts.push((s.t, q.ln()));
        }
    }
    let (lambda, b) = fit_line(&pts)?;
    Some(Horizon {
        lambda,
        b,
        window: [pts.first()?.0, pts.last()?.0],
        points: pts.len(),
    })
}

/// The ensemble shadow run (kernel only, no Python): [`ENSEMBLE_N`]² start positions each against a copy shifted by
/// [`SHADOW_SEED`], `ENSEMBLE_SYNCS` intervals of `13/32`, η = 0.01, the landing fix on.
///
/// Criteria, fixed before the run. Asserted by the tests: an unshifted copy differs nowhere (the seed is the only
/// source of difference); the fit recovers a known rate from known points; the fit exists (a positive rate over at least
/// four boundaries). Reported, never asserted (outside numbers): `λ` in [`LAMBDA_72`]; the horizon against
/// [`HORIZON_72`] and the cross-implementation table's.
pub fn shadow(seed: f64) -> Shadow {
    let ics = ensemble_ics();
    let hist = shadow_histories(&ics, seed, ENSEMBLE_SYNCS);
    let spread = spreads(&hist);
    Shadow {
        median: fit_spreads(&spread, ics.len(), Which::Median, f64::INFINITY),
        p90: fit_spreads(&spread, ics.len(), Which::P90, f64::INFINITY),
        total: ics.len(),
        seed,
        spread,
    }
}

/// The ensemble run's product.
pub struct Shadow {
    pub spread: Vec<Spread>,
    /// The fit to the typical pair's difference and to the worst tenth's.
    pub median: Option<Horizon>,
    pub p90: Option<Horizon>,
    pub total: usize,
    pub seed: f64,
}

/// One fit as a line of text.
fn fit_line_text(name: &str, h: Option<&Horizon>, seed: f64) -> String {
    let Some(h) = h else {
        return format!("{name}: no fit (too few boundaries with a nonzero value)\n");
    };
    format!(
        "{name}: ln|Δ| = {:.3} + {:.3}·t over t in [{:.2}, {:.2}] ({} boundaries), λ in §7.2's [{}, {}]: {}; reaches R = √5 at \
         t = {:.0} for seed {seed:.0e}; §7.2's t_f64 ≈ {HORIZON_72}. \
         An extrapolation past the run's t = {:.0} and window-dependent, not a prediction.\n",
        h.b,
        h.lambda,
        h.window[0],
        h.window[1],
        h.points,
        LAMBDA_72[0],
        LAMBDA_72[1],
        if (LAMBDA_72[0]..=LAMBDA_72[1]).contains(&h.lambda) { "yes" } else { "NO" },
        h.at_run_seed(seed),
        f64::from(ENSEMBLE_SYNCS) * SYNC_INTERVAL
    )
}

/// The ensemble run as text: the spread table every eighth boundary, then the two fits.
pub fn shadow_text(r: &Shadow) -> String {
    let mut s = format!(
        "{} start positions ({ENSEMBLE_N}², half-width {ENSEMBLE_HALF} about (1, 3)), seed {:.0e}\n\n\
         | t | alive | p10 |Δ| | median |Δ| | p90 |Δ| |\n|---|---|---|---|---|\n",
        r.total, r.seed
    );
    let n = r.spread.len();
    for (k, x) in r.spread.iter().enumerate() {
        if k % 8 == 7 || k + 1 == n {
            let _ = writeln!(
                s,
                "| {:.2} | {} | {:.2e} | {:.2e} | {:.2e} |",
                x.t, x.alive, x.q[0], x.q[1], x.q[2]
            );
        }
    }
    s.push('\n');
    s.push_str(&fit_line_text(
        "typical pair (median)",
        r.median.as_ref(),
        r.seed,
    ));
    s.push_str(&fit_line_text(
        "worst tenth (90th percentile)",
        r.p90.as_ref(),
        r.seed,
    ));
    s.push_str("\nwindow sensitivity (λ of the fit ending at t):\n");
    for last in [32.0, 36.0, f64::INFINITY] {
        let f = |w| fit_spreads(&r.spread, r.total, w, last).map_or(f64::NAN, |h| h.lambda);
        let _ = writeln!(
            s,
            "- end {last}: median λ = {:.3}, 90th percentile λ = {:.3}",
            f(Which::Median),
            f(Which::P90)
        );
    }
    s
}
