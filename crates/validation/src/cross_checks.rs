//! The seams the cross-check views show, checked on marched payloads: every landing of a kept march, read back, and
//! each accumulator followed from one landing to the next against a reference made from the stored states alone. A
//! view sees one record and can only hold it to itself; a march's landings also show what an accumulator should have
//! added. Any backend's march is checked alike ([`series`]).
//!
//! **Each landing a sample completes** ([`on_landing`]) is followed; the record a sample stops on between two landings
//! keeps the accumulators of the last one, bit for bit, and so does every record after it.
//!
//! - **Winding** ([`winding`]): `θ̃`'s step over a landing is the wrapped difference of the stored states' longitudes,
//!   at f64; held inside the pole disc, and on leaving it taken from the longitude it went in at. Within
//!   `4 ε·|θ̃| + 16 ε/ρ` for the smaller planar radius `ρ` of the two shape points, since a component's rounding of a
//!   few `ε` turns a longitude by that over `ρ`; the stored reference adds half of its own step, `π/65535`. A device
//!   takes each longitude by its own `atan2` (`kernel::Real::arctangent2`), so its largest error there comes in twice,
//!   once for each end of the step. It does not grow: `θ̃` is the difference of its end longitudes, and the errors
//!   between cancel. The turn count and the sense are those of the reference steps' sum.
//! - **The diffusion slope** ([`welford`]): the streamed slope against a least-squares line through the `y` of the stored
//!   states, at f64, in f32 `ε` of the steepest slope `n` landings can hold, `6/(n·h)`: every `y` is in `[0, 4]`, so
//!   the steepest line has the first half of them 0 and the rest 4.
//! - **Drift shape** ([`drift_shape`]): a largest drift is never below the drift beside it, past the rounding of both, and
//!   never falls.
//! - **The word** ([`word`]): its symbols, decoded and appended again, give the same word and last symbol
//!   ([`word_symbols`]). That can't show a length out by leading `a`s: `a` is code 0 and the same symbol again digit 0, so
//!   `a…` at length `L` and `aa…` at `L + 1` are one integer with one last symbol, and an empty word at length 1 is `a`.
//!   So every word is also held to be empty at landing 0, where no crossing can have happened: a length out from the
//!   start fails there, whatever its symbols. A length that goes wrong at a later append and leaves a word starting with
//!   `a` still passes; the kernel's tests hold the append itself to a reference reducer.

use engine::contract::sim_config::SimConfig;
use engine::field::{Cancel, FieldBackend, Record, Stored};
use kernel::driver::shape::r_pole;
use kernel::driver::welford::{chord2, y, Welford};
use kernel::generated::constants::THETA_REF_STEPS;
use kernel::payload::{
    fgw_length_raw, fgw_pack, fgw_reduced_length, fgw_symbol, fgw_truncated, landing_tick,
    sd_last_symbol, set_dE_max, SimState, FGW_CAPACITY,
};
use kernel::shape::{config_in_disc, longitude, shape, wrap};
use render::present::{drift_band_energy, drift_band_lz};

use crate::golden_scene::appended;

const EPS: f64 = f32::EPSILON as f64;

/// The largest relative rounding of a stored maximum: half of its 8-bit fraction's last place.
const HALF_CODE: f32 = 1.0 / 512.0;

/// One more on a word's length, in its last limb.
const LENGTH_ONE: u32 = 1 << 25;

/// Every landing of `sim`'s march on `field`, from 0 to its last, at `n × n` samples.
pub fn series(field: &dyn FieldBackend, sim: &SimConfig, n: usize) -> Result<Vec<Stored>, String> {
    let mut kept = field
        .kept(sim, [n, n], 0)
        .ok_or("the backend keeps no march")?
        .map_err(|e| e.to_string())?;
    (0..=kept.top())
        .map(|k| {
            kept.to(Some(k), &Cancel::new())
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "a march nothing cancelled".to_owned())
        })
        .collect()
}

/// Sample `i`'s record at landing `k`, unpacked.
fn read(series: &[Stored], k: usize, i: usize) -> SimState {
    series[k].records[i].read(&series[k].read)
}

fn masses(stored: &Stored, i: usize) -> [f32; 3] {
    let ic = &stored.records[i].ic;
    [ic.m0, ic.m1, ic.m2]
}

fn wide(r: [[f32; 2]; 3]) -> [[f64; 2]; 3] {
    r.map(|b| b.map(f64::from))
}

/// Whether the record at landing `k` stands on it: the sample completed it.
fn on_landing(series: &[Stored], k: usize, s: &SimState) -> bool {
    let p = &series[k].read;
    s.t_end_step == landing_tick(k as u32, p.delta_sync, p.dt_macro) && !s.is_failed
}

/// The landings sample `i` completed.
fn completed(series: &[Stored], i: usize) -> usize {
    (1..series.len())
        .take_while(|&k| on_landing(series, k, &read(series, k, i)))
        .count()
}

/// Whether the accumulators sample `i` left its last landing with stand at every landing after it.
fn latched(series: &[Stored], i: usize, last: usize) -> Result<(), String> {
    let bits = |k: usize| {
        let s = &series[k].records[i].sim;
        [s.theta, s.mean_y, s.C_ty].map(f32::to_bits)
    };
    let failed = |k: usize| read(series, k, i).is_failed;
    match (last + 1..series.len()).find(|&k| !failed(k) && bits(k) != bits(last)) {
        Some(k) => Err(format!(
            "sample {i} stopped after landing {last} and its accumulators move at {k}"
        )),
        None => Ok(()),
    }
}

/// What a check went over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Went {
    /// The records compared.
    pub records: usize,
    /// The samples that stopped before the last landing.
    pub stopped: usize,
    /// The records of the case the check would be empty without: a passage through the pole disc, a drift a tenth of its
    /// maximum or less, a word with a symbol.
    pub telling: usize,
    /// The worst difference, in the check's own unit.
    pub worst: f64,
}

/// `θ̃` and what is derived from it (the module's note); `worst` a share of the bound. `atan2_error` is the largest error,
/// in radians, of the `atan2` the march took its longitudes by, past rounding: 0 on the CPU.
pub fn winding(series: &[Stored], atan2_error: f64) -> Result<Went, String> {
    let mut went = Went::default();
    for i in 0..series[0].records.len() {
        let m = masses(&series[0], i);
        let last = completed(series, i);
        let point = |k: usize| {
            let r = series[k].records[i].sim.r;
            let n = shape(wide(r), m.map(f64::from));
            (n, config_in_disc(r, m, r_pole()))
        };
        let (mut n_prev, mut inside_prev) = point(0);
        // The longitude the disc was entered at, and the planar radius there; none for a start inside.
        let mut entered: Option<(f64, f64)> = None;
        let mut phase = 0.0f64;
        for k in 1..=last {
            let (n, inside) = point(k);
            let radius = |n: [f64; 3]| n[0].hypot(n[1]);
            let (step, bound) = match (inside_prev, inside) {
                (false, false) => (
                    longitude(n) - longitude(n_prev),
                    16.0 * EPS / radius(n).min(radius(n_prev)) + 2.0 * atan2_error,
                ),
                (false, true) => {
                    entered = Some((longitude(n_prev), radius(n_prev)));
                    (0.0, 0.0)
                }
                (true, true) => (0.0, 0.0),
                (true, false) => {
                    went.telling += 1;
                    entered.take().map_or((0.0, 0.0), |(from, at)| {
                        (
                            longitude(n) - from,
                            16.0 * EPS / radius(n).min(at)
                                + 2.0 * atan2_error
                                + core::f64::consts::PI / f64::from(THETA_REF_STEPS),
                        )
                    })
                }
            };
            let now = read(series, k, i);
            let theta = f64::from(now.theta);
            let before = f64::from(read(series, k - 1, i).theta);
            let bound = bound + 4.0 * EPS * theta.abs().max(before.abs());
            // Half a turn either way is one step to the rounding, so the difference is taken round the circle.
            let off = wrap(theta - before - wrap(step)).abs();
            if off > bound {
                return Err(format!(
                    "sample {i}: the phase steps by {} over landing {k}, not {}",
                    theta - before,
                    wrap(step)
                ));
            }
            phase += wrap(step);
            let turns = phase / core::f64::consts::TAU;
            let near = (turns - turns.round()).abs() < 1e-4;
            if !near && (now.orbit_count != turns.abs() as u32 || now.retrograde != (phase < 0.0)) {
                return Err(format!(
                    "sample {i} at landing {k}: {} turns, retrograde {}, of a phase {turns} turns on",
                    now.orbit_count, now.retrograde
                ));
            }
            went.records += 1;
            if bound > 0.0 {
                went.worst = went.worst.max(off / bound);
            }
            (n_prev, inside_prev) = (n, inside);
        }
        latched(series, i, last)?;
        went.stopped += usize::from(last + 1 < series.len());
    }
    Ok(went)
}

/// The slope of the least-squares line through `ys` at `h, 2h, …`.
pub fn fitted(ys: &[f64], h: f64) -> f64 {
    let n = ys.len() as f64;
    let mean_y = ys.iter().sum::<f64>() / n;
    let mean_t = (n + 1.0) * h / 2.0;
    let (mut top, mut below) = (0.0, 0.0);
    for (k, y) in ys.iter().enumerate() {
        let t = (k + 1) as f64 * h - mean_t;
        top += t * (y - mean_y);
        below += t * t;
    }
    top / below
}

/// `slope` less `reference`, over the steepest slope `n` landings `h` apart can hold (the module's note).
pub fn slope_error(slope: f64, reference: f64, n: usize, h: f64) -> f64 {
    (slope - reference).abs() * n as f64 * h / 6.0
}

/// The diffusion slope at every landing from the second; `worst` in f32 `ε` of the steepest slope.
pub fn welford(series: &[Stored]) -> Result<Went, String> {
    let mut went = Went::default();
    let h = f64::from(series[0].read.delta_sync);
    for i in 0..series[0].records.len() {
        let m = masses(&series[0], i).map(f64::from);
        let n_0 = shape(wide(series[0].records[i].sim.r), m);
        let last = completed(series, i);
        let mut ys = Vec::with_capacity(last);
        for k in 1..=last {
            ys.push(chord2(shape(wide(series[k].records[i].sim.r), m), n_0));
            let s = read(series, k, i);
            if s.diffusion_slope_valid != (k >= 2) {
                return Err(format!("sample {i}: a slope's validity at landing {k}"));
            }
            if k >= 2 {
                let error = slope_error(f64::from(s.diffusion), fitted(&ys, h), k, h) / EPS;
                went.worst = went.worst.max(error);
                went.records += 1;
            }
        }
        latched(series, i, last)?;
        went.stopped += usize::from(last + 1 < series.len());
    }
    Ok(went)
}

/// The largest drifts against the drifts, energy's and angular momentum's; `worst` the largest drift over its maximum,
/// past the two roundings.
pub fn drift_shape(series: &[Stored]) -> Result<Went, String> {
    let mut went = Went::default();
    for i in 0..series[0].records.len() {
        let m = masses(&series[0], i);
        let mut before = [0.0f32; 2];
        for k in 1..series.len() {
            let s = read(series, k, i);
            if s.is_failed {
                break;
            }
            let bands = [drift_band_energy(s.r, s.p, m), drift_band_lz(s.r, s.p)];
            let drifts = [s.energy_drift, s.Lz_drift].map(f32::abs);
            let tops = [s.dE_max, s.dLz_max];
            for q in 0..2 {
                let top = tops[q] * (1.0 + HALF_CODE) + 2.0 * bands[q];
                if drifts[q] > top || tops[q] < before[q] {
                    return Err(format!(
                        "sample {i} at landing {k}: a largest {} drift of {} beside a drift of {}, after {}",
                        ["energy", "angular-momentum"][q],
                        tops[q],
                        drifts[q],
                        before[q]
                    ));
                }
                went.worst = went.worst.max(f64::from(drifts[q] / top));
            }
            before = tops;
            went.records += 1;
            went.telling += usize::from(10.0 * drifts[0] < tops[0] && tops[0] > 10.0 * bands[0]);
        }
    }
    Ok(went)
}

/// The words' bookkeeping: every word empty at landing 0, then [`word_symbols`].
pub fn word(series: &[Stored]) -> Result<Went, String> {
    for (i, record) in series[0].records.iter().enumerate() {
        if record.word != fgw_pack([0; 4], 0) {
            return Err(format!(
                "sample {i}: a word of length {} at landing 0, before any crossing",
                fgw_length_raw(record.word)
            ));
        }
    }
    word_symbols(series)
}

/// Each word against its own symbols, blind to a length out by leading `a`s (the module's note).
pub fn word_symbols(series: &[Stored]) -> Result<Went, String> {
    let mut went = Went::default();
    for (k, stored) in series.iter().enumerate() {
        for (i, record) in stored.records.iter().enumerate() {
            let w = record.word;
            if fgw_truncated(w) {
                continue;
            }
            let length = fgw_reduced_length(w);
            let symbols: Vec<u32> = (0..length).map(|j| fgw_symbol(w, j)).collect();
            let (again, last) = appended(&symbols);
            let stored_last = record.read(&stored.read).last_symbol;
            if again != w || last.is_some_and(|l| l != stored_last) {
                return Err(format!(
                    "sample {i} at landing {k}: a word of {length} symbols is not the word its symbols make"
                ));
            }
            went.records += 1;
            went.telling += usize::from(length > 0);
        }
    }
    Ok(went)
}

/// An accumulator broken as a march might break it, for the controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broken {
    /// The phase of a sample that has stopped goes on turning.
    PhaseRunsOn,
    /// Every step of the phase is a hundredth too large.
    PhaseScaled,
    /// The co-moment's time deviation is taken from the mean with the new landing in it.
    TimeFromTheNewMean,
    /// The largest energy drift is the last one.
    MaximumFollows,
    /// The length of every word with a symbol is one too long.
    LengthOneLong,
    /// Every length is one too long, from landing 0, of the words whose own symbols can't show it: the empty ones, and
    /// those that start with `a`.
    HiddenLengthOneLong,
}

/// Whether one more on `record`'s length only puts an `a` before its symbols: it starts with `a`, or is empty with
/// `last_symbol` reading `a`, as where no crossing has happened.
fn hides_one_long(record: &Record) -> bool {
    let w = record.word;
    if fgw_truncated(w) || fgw_reduced_length(w) == FGW_CAPACITY {
        return false;
    }
    let first = if fgw_reduced_length(w) == 0 {
        sd_last_symbol(record.sim.packed_a)
    } else {
        fgw_symbol(w, 0)
    };
    first == 0
}

impl Broken {
    /// `series` as a march with this accumulator broken leaves it.
    pub fn apply(self, series: &mut [Stored]) {
        if self == Self::HiddenLengthOneLong {
            for record in series.iter_mut().flat_map(|s| &mut s.records) {
                if hides_one_long(record) {
                    record.word[3] += LENGTH_ONE;
                }
            }
            return;
        }
        for i in 0..series[0].records.len() {
            let last = completed(series, i);
            let m = masses(&series[0], i);
            let n_0 = shape(series[0].records[i].sim.r, m);
            let h = series[0].read.delta_sync;
            let (mut fit, mut c_ty) = (Welford::<f32>::default(), 0.0f32);
            for k in 1..series.len() {
                let s = read(series, k, i);
                let record = &mut series[k].records[i];
                match self {
                    Self::PhaseRunsOn => record.sim.theta += 0.01 * k.saturating_sub(last) as f32,
                    Self::PhaseScaled => record.sim.theta *= 1.01,
                    Self::TimeFromTheNewMean => {
                        if k <= last {
                            let at = y(record.sim.r, m, n_0);
                            fit = fit.update(at, k as u32, h);
                            c_ty += 0.5 * (k - 1) as f32 * h * (at - fit.mean_y);
                        }
                        record.sim.C_ty = c_ty;
                    }
                    Self::MaximumFollows => {
                        record.sim.packed_b = set_dE_max(record.sim.packed_b, s.energy_drift.abs());
                    }
                    Self::LengthOneLong => {
                        if !fgw_truncated(record.word) && fgw_reduced_length(record.word) > 0 {
                            record.word[3] += LENGTH_ONE;
                        }
                    }
                    Self::HiddenLengthOneLong => unreachable!("applied above, from landing 0"),
                }
            }
        }
    }
}
