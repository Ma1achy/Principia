//! Tier N's measured tolerances (parity contract § "Tier N", § 4): the quantity classes, the tolerance file
//! `fixtures/gates/tier_n_tolerances.toml` that holds one row per backend, arm and class, the measurement that fills a
//! row, and the judge that checks a run against it.
//!
//! **The protocol.**
//! - *Arms.* The GPU is compared with the CPU at f32 (the same source at the same precision: what is left is the
//!   backend's own arithmetic) and with the CPU at f64 (the same plus the precision gap). A row is per arm.
//! - *Inputs.* Decodes: [`DECODES`] controls drawn as the harness's `ordinary_decodes`. Steps: [`STATES`] states of
//!   `synth::ordinary`. The measurement draws from [`MEASURE_SEEDS`], the largest of each class over them; the gates draw
//!   from [`GATE_SEED`], inputs no row was measured on. A row a gate exceeds is re-measured on more inputs, never edited.
//! - *Error.* Per sample and class, the largest component's difference over the group's largest component of the
//!   reference, floored at [`SCALE_FLOOR`] (a group of zeros is read in absolute terms). An energy or `L_z` is formed on
//!   the host in f64 from each arm's own state, over the sum of its terms' magnitudes, so a cancelled sum does not
//!   inflate the error. The plan is unclear here: it scales a one-step error "by force magnitude" and gives no scale for
//!   the rest; chose the group's largest component, which is the force's scale for the step's momentum change.
//! - *Excluded.* A sample on which the arms' decision words differ (`N_sub`, `d²`'s bits, the collision verdict, the
//!   decode's degenerate tag) is a branch decision, Tier L's, not a continuous error: it is counted and left out. A class
//!   with no sample left, or with more than [`EXCLUDED_MAX`] of its samples left out, fails: nothing was compared.
//! - *Statistic.* The spread of a class is the largest error over its samples. The median and 99th percentile are
//!   recorded beside it.
//! - *Tolerance.* [`tolerance_for`]: [`MARGIN`] times the spread, rounded up to one significant figure, and never
//!   below [`MIN_TOLERANCE`]. A row whose tolerance is below its spread is refused when the file is read.
//! - *Trajectory.* Short chains of [`STEPS`] plain KDK steps, each step taken from the state the arm itself reached,
//!   with the step size the GPU's own chain read. A pixel's pre-divergence
//!   window ends at the first step where the CPU's f32 chain and its f64 chain, which share every decision and differ
//!   in precision alone, are further apart than [`ONSET`]: the onset rule does not read the arm under test. Inside the
//!   window the bound is `E(n) = c · n²` after `n` steps. The row's spread is the largest `e(n) / n²` over the window.
//!
//! **A backend with no measured row is reported, never passed** ([`Line`], [`Verdict::NotMeasured`]).

use std::collections::BTreeMap;
use std::fmt;

use kernel::detect::collision::CollisionRadius;
use kernel::driver::nsub_table::NsubConfig;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::State;
use kernel::stage::parity::{self, DecodeIn, PlainIn};

use super::report::Sample;
use super::{cpu_decode_only, cpu_step_once, plain_inputs, Decode, Parity, Plain, PlainParams};
use crate::decode_f32_eps::SplitMix;
use crate::gpu::AdapterInfo;
use crate::synth::ordinary;

/// The measurement's seeds: eight sets of inputs, each class taking its largest over them. Don't shrink the set: one set
/// of 512 states under-shows the f64 step's tail.
pub const MEASURE_SEEDS: [u64; 8] = [4041, 4051, 4052, 4053, 4054, 4055, 4056, 4057];
/// The gates' seed: inputs the tolerances were not measured on.
pub const GATE_SEED: u64 = 4043;
/// The largest fraction of a class's samples that may be left out as branch decisions before the class fails.
pub const EXCLUDED_MAX: f64 = 0.01;
/// Decodes per run.
pub const DECODES: usize = 1024;
/// Step states per run.
pub const STATES: usize = 512;
/// Steps per trajectory.
pub const STEPS: usize = 32;
/// The separation of the CPU's f32 and f64 chains that ends a pixel's pre-divergence window.
pub const ONSET: f64 = 1e-3;
/// The tolerance is this many times the measured spread, before rounding up.
pub const MARGIN: f64 = 4.0;
/// A group scale is never below this.
pub const SCALE_FLOOR: f64 = 1e-6;
/// The least tolerance: one f32 spacing at 1, so a measured spread of zero does not give a tolerance of zero.
pub const MIN_TOLERANCE: f64 = 1.2e-7;

/// The quantity classes a row is kept for.
pub const CLASSES: [&str; 8] = [
    "decode_ic",
    "decode_descriptor",
    "e0_decode",
    "lz_decode",
    "e0_state",
    "one_step_kdk",
    "one_step_rk4",
    "trajectory",
];

/// The arms a row is kept for.
pub const ARMS: [&str; 2] = ["f32", "f64"];

/// The backends a row is kept for: the hosted Vulkan on lavapipe, Metal and DX12.
pub const BACKENDS: [&str; 3] = ["vulkan-lavapipe", "metal", "dx12"];

/// The backend row the adapter `info` is checked against: `vulkan-lavapipe` for Vulkan on llvmpipe, else the backend's
/// own name (`vulkan` on any other Vulkan device, which no row is kept for).
pub fn backend_id(info: &AdapterInfo) -> String {
    let name = format!("{:?}", info.backend).to_lowercase();
    if name == "vulkan" && info.name.to_lowercase().contains("llvmpipe") {
        "vulkan-lavapipe".to_owned()
    } else {
        name
    }
}

/// One row of the tolerance file.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The backend, as [`backend_id`] names it.
    pub backend: String,
    /// `f32` or `f64`.
    pub arm: String,
    /// One of [`CLASSES`].
    pub class: String,
    /// Whether the row was measured.
    pub measured: bool,
    /// The largest error measured.
    pub spread: f64,
    /// The 99th percentile and median of the measured errors.
    pub p99: f64,
    /// The median.
    pub median: f64,
    /// The tolerance, never below the spread.
    pub tolerance: f64,
    /// Samples compared and samples left out as branch decisions.
    pub samples: usize,
    /// The samples left out.
    pub excluded: usize,
    /// The adapter and driver the row was measured on.
    pub adapter: String,
}

impl Row {
    /// A row of a backend not yet measured.
    pub fn unmeasured(backend: &str, arm: &str, class: &str) -> Row {
        Row {
            backend: backend.to_owned(),
            arm: arm.to_owned(),
            class: class.to_owned(),
            measured: false,
            spread: 0.0,
            p99: 0.0,
            median: 0.0,
            tolerance: 0.0,
            samples: 0,
            excluded: 0,
            adapter: String::new(),
        }
    }
}

/// The tolerance file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// The rows, in the file's order.
    pub rows: Vec<Row>,
}

/// The tolerance for a measured `spread`: [`MARGIN`] times it, rounded up to one significant figure, at least
/// [`MIN_TOLERANCE`].
pub fn tolerance_for(spread: f64) -> f64 {
    let t = (MARGIN * spread).max(MIN_TOLERANCE);
    let scale = 10f64.powf(t.log10().floor());
    // Round up, with the division's own rounding kept from pushing an exact figure up a step.
    let digits = (t / scale * (1.0 - 1e-12)).ceil();
    digits * scale
}

fn field<'a>(map: &'a BTreeMap<String, String>, key: &str, line: usize) -> Result<&'a str, String> {
    map.get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("row ending at line {line}: no `{key}`"))
}

fn number(text: &str, key: &str, line: usize) -> Result<f64, String> {
    text.parse::<f64>()
        .map_err(|e| format!("row ending at line {line}: `{key} = {text}`: {e}"))
}

fn string(text: &str, key: &str, line: usize) -> Result<String, String> {
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or_else(|| format!("row ending at line {line}: `{key}` is not a quoted string"))
}

fn row_of(map: &BTreeMap<String, String>, line: usize) -> Result<Row, String> {
    let get = |k| field(map, k, line);
    let measured = match get("status")? {
        "\"measured\"" => true,
        "\"not-measured\"" => false,
        other => return Err(format!("row ending at line {line}: status {other}")),
    };
    let row = Row {
        backend: string(get("backend")?, "backend", line)?,
        arm: string(get("arm")?, "arm", line)?,
        class: string(get("class")?, "class", line)?,
        measured,
        spread: number(get("spread")?, "spread", line)?,
        p99: number(get("p99")?, "p99", line)?,
        median: number(get("median")?, "median", line)?,
        tolerance: number(get("tolerance")?, "tolerance", line)?,
        samples: number(get("samples")?, "samples", line)? as usize,
        excluded: number(get("excluded")?, "excluded", line)? as usize,
        adapter: string(get("adapter")?, "adapter", line)?,
    };
    if !ARMS.contains(&row.arm.as_str()) || !CLASSES.contains(&row.class.as_str()) {
        return Err(format!(
            "row ending at line {line}: `{}` / `{}` is not a known arm and class",
            row.arm, row.class
        ));
    }
    if row.measured && !(row.tolerance >= row.spread && row.spread.is_finite()) {
        return Err(format!(
            "row ending at line {line} ({} {} {}): tolerance {:e} is below its measured spread {:e}; a tolerance is never \
             set below the spread it covers",
            row.backend, row.arm, row.class, row.tolerance, row.spread
        ));
    }
    Ok(row)
}

impl Table {
    /// Reads the file's text: `[[row]]` tables of `key = value` lines, strings in double quotes without escapes, and
    /// `#` comments. A row of a measured status whose tolerance is below its spread is refused.
    pub fn parse(text: &str) -> Result<Table, String> {
        let mut rows = Vec::new();
        let mut open: Option<BTreeMap<String, String>> = None;
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[[row]]" {
                if let Some(map) = open.take() {
                    rows.push(row_of(&map, i)?);
                }
                open = Some(BTreeMap::new());
            } else if let Some((k, v)) = line.split_once('=') {
                let Some(map) = open.as_mut() else {
                    return Err(format!("line {}: a value outside a [[row]]", i + 1));
                };
                if map
                    .insert(k.trim().to_owned(), v.trim().to_owned())
                    .is_some()
                {
                    return Err(format!("line {}: `{}` twice in one row", i + 1, k.trim()));
                }
            } else {
                return Err(format!(
                    "line {}: `{line}` is not a row, key or comment",
                    i + 1
                ));
            }
        }
        if let Some(map) = open.take() {
            rows.push(row_of(&map, text.lines().count())?);
        }
        Ok(Table { rows })
    }

    /// The file's text for this table.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for r in &self.rows {
            out.push_str(&format!(
                "[[row]]\nbackend = \"{}\"\narm = \"{}\"\nclass = \"{}\"\nstatus = \"{}\"\nspread = {:e}\np99 = {:e}\n\
                 median = {:e}\ntolerance = {:e}\nsamples = {}\nexcluded = {}\nadapter = \"{}\"\n\n",
                r.backend,
                r.arm,
                r.class,
                if r.measured { "measured" } else { "not-measured" },
                r.spread,
                r.p99,
                r.median,
                r.tolerance,
                r.samples,
                r.excluded,
                r.adapter
            ));
        }
        out
    }

    /// The row for `backend`, `arm` and `class`.
    pub fn row(&self, backend: &str, arm: &str, class: &str) -> Option<&Row> {
        self.rows
            .iter()
            .find(|r| r.backend == backend && r.arm == arm && r.class == class)
    }

    /// The table with `backend`'s rows replaced by `measured` rows (the others untouched), and a row kept for every
    /// backend, arm and class: one not measured is written as not measured.
    pub fn with_measured(&self, backend: &str, adapter: &str, measured: &[Measured]) -> Table {
        let mut rows = Vec::new();
        for b in BACKENDS {
            for arm in ARMS {
                for class in CLASSES {
                    let fresh = (b == backend)
                        .then(|| measured.iter().find(|m| m.arm == arm && m.class == class))
                        .flatten();
                    rows.push(match fresh {
                        Some(m) => Row {
                            backend: b.to_owned(),
                            arm: arm.to_owned(),
                            class: class.to_owned(),
                            measured: true,
                            spread: m.max,
                            p99: m.p99,
                            median: m.median,
                            tolerance: tolerance_for(m.max),
                            samples: m.samples,
                            excluded: m.excluded,
                            adapter: adapter.to_owned(),
                        },
                        None => self
                            .row(b, arm, class)
                            .filter(|_| b != backend)
                            .cloned()
                            .unwrap_or_else(|| Row::unmeasured(b, arm, class)),
                    });
                }
            }
        }
        Table { rows }
    }
}

/// One class's errors on one arm over a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// `f32` or `f64`.
    pub arm: &'static str,
    /// One of [`CLASSES`].
    pub class: &'static str,
    /// Samples compared.
    pub samples: usize,
    /// Samples left out as branch decisions or non-finite on one arm only.
    pub excluded: usize,
    /// The median error.
    pub median: f64,
    /// The 99th percentile.
    pub p99: f64,
    /// The largest error: the spread.
    pub max: f64,
}

impl Measured {
    /// The statistics of `errors`, `excluded` samples having been left out.
    pub fn of(
        arm: &'static str,
        class: &'static str,
        mut errors: Vec<f64>,
        excluded: usize,
    ) -> Self {
        errors.sort_by(f64::total_cmp);
        let n = errors.len();
        let at = |q: f64| {
            errors
                .get(((n as f64 - 1.0) * q) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        Measured {
            arm,
            class,
            samples: n,
            excluded,
            median: at(0.5),
            p99: at(0.99),
            max: errors.last().copied().unwrap_or(0.0),
        }
    }
}

/// What a check of one class found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Within the row's tolerance.
    Pass,
    /// Beyond it.
    Fail,
    /// The backend has no measured row: nothing was checked, and nothing is passed.
    NotMeasured,
}

/// One check, stated with the backend and the row it was made against.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The backend checked.
    pub backend: String,
    /// The adapter it ran on.
    pub adapter: String,
    /// The arm and class.
    pub arm: &'static str,
    /// The class.
    pub class: &'static str,
    /// The largest error of the run.
    pub value: f64,
    /// The row's tolerance, if the row is measured.
    pub tolerance: Option<f64>,
    /// The verdict.
    pub verdict: Verdict,
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self.verdict {
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::NotMeasured => "NOT MEASURED",
        };
        match self.tolerance {
            Some(t) => write!(
                f,
                "{word}: {} on {}, row ({}, {}, {}): largest error {:.3e} against tolerance {:.1e}",
                self.backend, self.adapter, self.backend, self.arm, self.class, self.value, t
            ),
            None => write!(
                f,
                "{word}: {} on {} has no measured row ({}, {}, {}); largest error {:.3e} reported, nothing checked",
                self.backend, self.adapter, self.backend, self.arm, self.class, self.value
            ),
        }
    }
}

/// `m` against the file's row for `backend`. A missing or unmeasured row is [`Verdict::NotMeasured`]; a class with no
/// sample compared, or too many left out ([`EXCLUDED_MAX`]), or a value that is not finite, fails.
pub fn judge(table: &Table, backend: &str, adapter: &str, m: &Measured) -> Line {
    let row = table.row(backend, m.arm, m.class).filter(|r| r.measured);
    let total = m.samples + m.excluded;
    let empty = m.samples == 0 || m.excluded as f64 > EXCLUDED_MAX * total as f64;
    let verdict = match row {
        None => Verdict::NotMeasured,
        Some(_) if empty => Verdict::Fail,
        Some(r) if m.max <= r.tolerance => Verdict::Pass,
        Some(_) => Verdict::Fail,
    };
    Line {
        backend: backend.to_owned(),
        adapter: adapter.to_owned(),
        arm: m.arm,
        class: m.class,
        value: m.max,
        tolerance: row.map(|r| r.tolerance),
        verdict,
    }
}

// ── The errors ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The group `name` of `s`.
fn group<'a>(s: &'a Sample, name: &str) -> &'a [f64] {
    s.reals
        .iter()
        .find(|g| g.0 == name)
        .map_or(&[], |g| g.1.as_slice())
}

/// Group `name`'s error between two samples; `None` where either lacks it or their lengths differ, so that a renamed or
/// dropped group is a sample left out and never a perfect match.
fn pair_error(got: &Sample, want: &Sample, name: &str) -> Option<f64> {
    let (g, w) = (find(got, name)?, find(want, name)?);
    (g.len() == w.len() && !g.is_empty()).then(|| relative(g, w))
}

fn find<'a>(s: &'a Sample, name: &str) -> Option<&'a [f64]> {
    s.reals.iter().find(|g| g.0 == name).map(|g| g.1.as_slice())
}

/// The error of `got` against `want`, relative to `want`'s largest component floored at [`SCALE_FLOOR`]; infinite where
/// one is finite and the other is not, zero where both are alike non-finite.
pub fn relative(got: &[f64], want: &[f64]) -> f64 {
    let scale = want
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |m, v| m.max(v.abs()))
        .max(SCALE_FLOOR);
    got.iter().zip(want).fold(0.0f64, |m, (&g, &w)| {
        let d = if g.is_finite() && w.is_finite() {
            (g - w).abs() / scale
        } else if g == w || (g.is_nan() && w.is_nan()) {
            0.0
        } else {
            f64::INFINITY
        };
        m.max(d)
    })
}

type Mrp = ([f64; 3], [[f64; 2]; 3], [[f64; 2]; 3]);

fn mrp(s: &Sample) -> Option<Mrp> {
    let (m, r, p) = (group(s, "m"), group(s, "r"), group(s, "p"));
    if m.len() != 3 || r.len() != 6 || p.len() != 6 {
        return None;
    }
    Some((
        [m[0], m[1], m[2]],
        [[r[0], r[1]], [r[2], r[3]], [r[4], r[5]]],
        [[p[0], p[1]], [p[2], p[3]], [p[4], p[5]]],
    ))
}

/// `H = Σ p²/2m − Σ m·m/|Δr|` in f64 and the sum of its terms' magnitudes.
pub fn energy64(m: &[f64; 3], r: &[[f64; 2]; 3], p: &[[f64; 2]; 3]) -> (f64, f64) {
    let (mut h, mut scale) = (0.0, 0.0);
    for i in 0..3 {
        let t = (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]);
        h += t;
        scale += t;
    }
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let d = ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
        h -= m[i] * m[j] / d;
        scale += m[i] * m[j] / d;
    }
    (h, scale)
}

/// `L_z = Σ (x p_y − y p_x)` in f64 and the sum of its terms' magnitudes.
pub fn lz64(r: &[[f64; 2]; 3], p: &[[f64; 2]; 3]) -> (f64, f64) {
    let (mut l, mut scale) = (0.0, 0.0);
    for i in 0..3 {
        l += r[i][0] * p[i][1] - r[i][1] * p[i][0];
        scale += r[i][0].hypot(r[i][1]) * p[i][0].hypot(p[i][1]);
    }
    (l, scale)
}

fn scaled(got: f64, want: f64, scale: f64) -> f64 {
    if got.is_finite() && want.is_finite() {
        (got - want).abs() / scale.max(SCALE_FLOOR)
    } else if got == want || (got.is_nan() && want.is_nan()) {
        0.0
    } else {
        f64::INFINITY
    }
}

/// The sample's class errors, `None` for a class the sample has no groups for.
fn decode_errors(class: &str, got: &Sample, want: &Sample) -> Option<f64> {
    match class {
        "decode_ic" => ["m", "r", "p"]
            .iter()
            .try_fold(0.0f64, |m, g| Some(m.max(pair_error(got, want, g)?))),
        // The angle's wrap is a branch (Tier L), not a continuous error.
        "decode_descriptor" => {
            let names: Vec<&str> = want
                .reals
                .iter()
                .map(|g| g.0)
                .filter(|n| n.starts_with("descriptor") && *n != "descriptor rho_angle")
                .collect();
            if names.is_empty() {
                return None;
            }
            names
                .iter()
                .try_fold(0.0f64, |m, g| Some(m.max(pair_error(got, want, g)?)))
        }
        "e0_decode" => {
            let (a, b) = (mrp(got)?, mrp(want)?);
            let (h, _) = energy64(&a.0, &a.1, &a.2);
            let (w, s) = energy64(&b.0, &b.1, &b.2);
            Some(scaled(h, w, s))
        }
        "lz_decode" => {
            let (a, b) = (mrp(got)?, mrp(want)?);
            let (l, _) = lz64(&a.1, &a.2);
            let (w, s) = lz64(&b.1, &b.2);
            Some(scaled(l, w, s))
        }
        _ => None,
    }
}

fn words_alike(a: &Sample, b: &Sample) -> bool {
    a.words == b.words
}

/// The decode classes' measurements of `got` against `want`.
pub fn decode_measures(arm: &'static str, got: &[Sample], want: &[Sample]) -> Vec<Measured> {
    ["decode_ic", "decode_descriptor", "e0_decode", "lz_decode"]
        .into_iter()
        .map(|class| {
            let (mut errors, mut excluded) = (Vec::new(), 0);
            for (g, w) in got.iter().zip(want) {
                match decode_errors(class, g, w) {
                    Some(e) if words_alike(g, w) => errors.push(e),
                    _ => excluded += 1,
                }
            }
            Measured::of(arm, class, errors, excluded)
        })
        .collect()
}

/// One step class's measurement: `class` is `one_step_kdk` or `one_step_rk4`, whose error is the next state's, and
/// `e0_state` takes the energy of the shared state against the sum of its own terms.
pub fn step_measures(
    arm: &'static str,
    class: &'static str,
    states: &[State<f32>],
    got: &[Sample],
    want: &[Sample],
) -> Measured {
    let (mut errors, mut excluded) = (Vec::new(), 0);
    for ((s, g), w) in states.iter().zip(got).zip(want) {
        if !words_alike(g, w) {
            excluded += 1;
            continue;
        }
        errors.push(if class == "e0_state" {
            let m = s.m.map(f64::from);
            let r = s.r.map(|v| v.map(f64::from));
            let p = s.p.map(|v| v.map(f64::from));
            let (_, scale) = energy64(&m, &r, &p);
            scaled(
                group(g, "H of the shared state")[0],
                group(w, "H of the shared state")[0],
                scale,
            )
        } else {
            relative(group(g, "r"), group(w, "r")).max(relative(group(g, "p"), group(w, "p")))
        });
    }
    Measured::of(arm, class, errors, excluded)
}

// ── The trajectories ───────────────────────────────────────────────────────────────────────────────────────────

/// The chains of one run: every arm's states after each step, `[step][pixel]`, step 0 the shared start.
pub struct Chains {
    /// The GPU's, at f32.
    pub gpu: Vec<Vec<State<f32>>>,
    /// The CPU's at f32.
    pub f32s: Vec<Vec<State<f32>>>,
    /// The CPU's at f64.
    pub f64s: Vec<Vec<State<f64>>>,
}

fn state_of(m: [f32; 3], s: &Sample) -> Option<State<f32>> {
    let (r, p) = (group(s, "r"), group(s, "p"));
    if r.len() != 6 || p.len() != 6 {
        return None;
    }
    let pair = |v: &[f64], i: usize| [v[i] as f32, v[i + 1] as f32];
    Some(State {
        m,
        r: [pair(r, 0), pair(r, 2), pair(r, 4)],
        p: [pair(p, 0), pair(p, 2), pair(p, 4)],
    })
}

fn wide(s: &State<f32>) -> State<f64> {
    State {
        m: s.m.map(f64::from),
        r: s.r.map(|v| v.map(f64::from)),
        p: s.p.map(|v| v.map(f64::from)),
    }
}

/// `STEPS` plain KDK steps from `states`, each arm from the state it reached itself. The step size at each step is
/// the one [`plain_inputs`] reads from the GPU's own state, so the arms take the same decisions at the same step.
pub fn chains(
    parity: &Parity<'_>,
    states: &[State<f32>],
    dt_macro: f32,
    params: &PlainParams,
) -> Result<Chains, String> {
    let mut gpu = vec![states.to_vec()];
    let mut f32s = vec![states.to_vec()];
    let mut f64s = vec![states.iter().map(wide).collect::<Vec<_>>()];
    for _ in 0..STEPS {
        let inputs = plain_inputs(&gpu[gpu.len() - 1], dt_macro, params);
        let out = parity.gpu_step_once(Plain::Kdk, &inputs, params)?;
        let next = |cur: &[State<f32>]| -> Result<Vec<State<f32>>, String> {
            cur.iter()
                .zip(&out)
                .map(|(s, o)| {
                    state_of(s.m, o).ok_or_else(|| "a step's output has no state".to_owned())
                })
                .collect()
        };
        let next_gpu = next(&gpu[gpu.len() - 1])?;
        let (table, n_max, radius) = (&params.table, params.n_max, &params.radius);
        let cpu32: Vec<State<f32>> = f32s[f32s.len() - 1]
            .iter()
            .zip(&inputs)
            .map(|(s, i)| {
                let a = PlainIn {
                    state: *s,
                    dt: i.dt,
                };
                parity::step_plain::<Kdk, f32>(&a, table, n_max, radius).next
            })
            .collect();
        let cpu64: Vec<State<f64>> = f64s[f64s.len() - 1]
            .iter()
            .zip(&inputs)
            .map(|(s, i)| {
                let a = PlainIn {
                    state: *s,
                    dt: f64::from(i.dt),
                };
                parity::step_plain::<Kdk, f64>(&a, table, n_max, radius).next
            })
            .collect();
        gpu.push(next_gpu);
        f32s.push(cpu32);
        f64s.push(cpu64);
    }
    Ok(Chains { gpu, f32s, f64s })
}

fn flat<R: Copy + Into<f64>>(v: &[[R; 2]; 3]) -> Vec<f64> {
    v.iter().flatten().map(|&x| x.into()).collect()
}

/// The state error of `got` against `want`: the larger of the positions' and the momenta'.
fn state_error<A: Copy + Into<f64>, B: Copy + Into<f64>>(got: &State<A>, want: &State<B>) -> f64 {
    relative(&flat(&got.r), &flat(&want.r)).max(relative(&flat(&got.p), &flat(&want.p)))
}

/// The trajectory class on both arms: per pixel, the largest `e(n) / n²` over its pre-divergence window. A pixel whose
/// window is empty (the CPU's chains part at step 1) is counted as excluded; a GPU chain that is not finite gives an
/// infinite error, which fails the row.
pub fn trajectory_measures(c: &Chains) -> [Measured; 2] {
    let pixels = c.gpu[0].len();
    let (mut e32, mut e64) = (Vec::new(), Vec::new());
    let mut excluded = 0;
    for i in 0..pixels {
        let onset = (1..=STEPS)
            .find(|&n| state_error(&c.f32s[n][i], &c.f64s[n][i]) > ONSET)
            .unwrap_or(STEPS + 1);
        if onset == 1 {
            excluded += 1;
            continue;
        }
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for n in 1..onset {
            let q = (n * n) as f64;
            a = a.max(state_error(&c.gpu[n][i], &c.f32s[n][i]) / q);
            b = b.max(state_error(&c.gpu[n][i], &c.f64s[n][i]) / q);
        }
        e32.push(a);
        e64.push(b);
    }
    [
        Measured::of("f32", "trajectory", e32, excluded),
        Measured::of("f64", "trajectory", e64, excluded),
    ]
}

// ── The run ────────────────────────────────────────────────────────────────────────────────────────────────────

/// The app's sim key's step values.
pub fn key() -> (f32, PlainParams) {
    let key = engine::contract::sim_uniforms::SimUniforms::default();
    let law = NsubConfig {
        r_sub: key.r_sub,
        gamma_sub: key.gamma_sub,
        n_max: key.n_max,
    };
    let radius = CollisionRadius::from_r_coll(key.r_coll);
    let params = PlainParams::new(&law, radius).expect("the app's law");
    (key.dt_macro as f32, params)
}

/// `n` free-decode controls: the eight latent controls from `[−0.8, 0.8]`, `L_z` from `[−0.5, 0.5]`, `K*` from
/// `[0.2, 2]`, feasible throughout.
pub fn decodes(n: usize, seed: u64) -> Vec<DecodeIn<f32>> {
    let mut rng = SplitMix::new(seed);
    (0..n)
        .map(|_| DecodeIn {
            z: core::array::from_fn(|_| rng.uniform(-0.8, 0.8)),
            lz: rng.uniform(-0.5, 0.5),
            k_star: rng.uniform(0.2, 2.0),
        })
        .collect()
}

/// [`measure`] over every seed of `seeds`: each class's samples and exclusions summed, its median, 99th percentile and
/// spread the largest over the seeds, which only over-states the tail.
pub fn measure_seeds(parity: &Parity<'_>, seeds: &[u64]) -> Result<Vec<Measured>, String> {
    let mut all: Vec<Measured> = Vec::new();
    for &seed in seeds {
        for m in measure(parity, seed)? {
            match all
                .iter_mut()
                .find(|a| a.arm == m.arm && a.class == m.class)
            {
                Some(a) => {
                    a.samples += m.samples;
                    a.excluded += m.excluded;
                    a.median = a.median.max(m.median);
                    a.p99 = a.p99.max(m.p99);
                    a.max = a.max.max(m.max);
                }
                None => all.push(m),
            }
        }
    }
    Ok(all)
}

/// Every class on both arms, on the inputs of `seed`.
pub fn measure(parity: &Parity<'_>, seed: u64) -> Result<Vec<Measured>, String> {
    let mut all = Vec::new();
    let inputs = decodes(DECODES, seed);
    let gpu = parity.gpu_decode_only(Decode::Free, &inputs)?;
    all.extend(decode_measures(
        "f32",
        &gpu,
        &cpu_decode_only::<f32>(Decode::Free, &inputs),
    ));
    all.extend(decode_measures(
        "f64",
        &gpu,
        &cpu_decode_only::<f64>(Decode::Free, &inputs),
    ));
    let (dt_macro, params) = key();
    let states = ordinary(STATES, seed);
    let steps = plain_inputs(&states, dt_macro, &params);
    for (which, class) in [(Plain::Kdk, "one_step_kdk"), (Plain::Rk4, "one_step_rk4")] {
        let gpu = parity.gpu_step_once(which, &steps, &params)?;
        all.push(step_measures(
            "f32",
            class,
            &states,
            &gpu,
            &cpu_step_once::<f32>(which, &steps, &params),
        ));
        all.push(step_measures(
            "f64",
            class,
            &states,
            &gpu,
            &cpu_step_once::<f64>(which, &steps, &params),
        ));
        if class == "one_step_kdk" {
            all.push(step_measures(
                "f32",
                "e0_state",
                &states,
                &gpu,
                &cpu_step_once::<f32>(which, &steps, &params),
            ));
            all.push(step_measures(
                "f64",
                "e0_state",
                &states,
                &gpu,
                &cpu_step_once::<f64>(which, &steps, &params),
            ));
        }
    }
    let chain = chains(parity, &states, dt_macro, &params)?;
    all.extend(trajectory_measures(&chain));
    Ok(all)
}

/// The checks of `measured`'s arm `arm` against `table` for `backend`.
pub fn check(
    table: &Table,
    backend: &str,
    adapter: &str,
    arm: &str,
    measured: &[Measured],
) -> Vec<Line> {
    measured
        .iter()
        .filter(|m| m.arm == arm)
        .map(|m| judge(table, backend, adapter, m))
        .collect()
}
