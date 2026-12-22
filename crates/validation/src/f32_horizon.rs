//! The f32 predictability horizon `t_max(f32)`, measured, and the cross-check that reads it
//! (dd_predictability_horizon §4.1, §6; `cargo xtask gate f32-horizon`).
//!
//! **What is measured.** [`starts`] draws seeded pixels of five charts' home windows. Each is marched at f32 by the
//! survey's own lanes, with a twin nudged one ulp, and at f64 under the same sim key, to [`T`]
//! (`engine::inspector::gpu_trace`); the readings are the chords on the shape sphere at the landings and the two marks,
//! "faithful until" (10⁻³) and "parted at" (0.1).
//!
//! **The statistic** ([`reached`], [`Measured::horizon`]). A chart's horizon is the first landing at which more than a
//! tenth of its pairs are past the "faithful until" mark, among those past it or still being compared: the time up to
//! which nine pixels in ten are faithful. A pair whose run ends before it parts leaves the count there. Don't leave out
//! the parted pairs when their runs end: the count would then favour the pairs that stay together. A horizon not reached
//! is the measured time itself, a floor. `t_max(f32)` is the smallest over the charts. Don't pool them: on some home
//! windows nearly every pixel is a prompt escape, whose shape settles and never parts, and a pooled count reads the
//! share of such pixels, not the arithmetic. The plan is unclear here: it names no statistic; chose the worst chart's
//! tenth because the check must hold for most pixels of any chart, where a median would call half of them faithful after
//! they had parted.
//!
//! **The cross-check** ([`judge`]) compares f32 with f64 before that horizon alone. A chord within the mark agrees. One
//! past it is explained where the f32 run's own one-ulp twin has parted from it by [`TWIN_SHARE`] of the mark or more
//! by then: the pixel amplifies rounding that much on its own. Otherwise nothing explains it. A
//! twin can merge with its run: the step's own rounding erases a nudge of one ulp, and from there the two are the same bits.
//! Such a twin explains nothing, so its pixel reads as unexplained and the report says the twin merged ([`Compared::merged`]);
//! don't read it as a pixel that amplifies nothing. At and past the horizon
//! the check is not applicable, and on a backend with no row measured under the march's occupant it is not measured; neither is ever read as agreement.
//! These are reported, never gated on.
//!
//! **Rows** ([`Record`]). One a backend: the f32 arithmetic is the adapter's. `host` is the survey's lanes on the CPU,
//! which is no GPU; it lets the check run where there is none.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use engine::chart_authoring::jacobi_ac::JacobiAcPreset;
use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::{Quad, SliceChart};
use engine::inspector::gpu_trace::{
    chords, landings_f64, run_f32_each, Landing, Narrowed, OnDevice, OnHost, Pair, Rounds, Run,
    FAITHFUL, PARTED,
};
use engine::inspector::traces::growth;
use engine::precision::decode_only;
use kernel::chart::{Burrau, ChartDecode, InvariantLE, Latent};
use kernel::generated::links::Defaults;
use kernel::payload::{STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE};
use serde::{Deserialize, Serialize};

use crate::decode_f32_eps::SplitMix;
use crate::first_slice::Preset;
use crate::gate::{MeasurementConfig, MeasurementControl, MeasurementGate, Verdict as Judged};
use crate::gpu::GpuHarness;
use crate::harness::tier_n::{backend_id, BACKENDS};

/// The record, under the workspace root.
pub const FILE: &str = "fixtures/gates/f32-horizon/record.json";
/// The horizon marched to, past the 23 crossing times the horizon doc derives.
pub const T: f64 = 30.0;
/// The pixels drawn on each of [`CHARTS`]. Most of the third body's end in a collision before `t = 10`, so few are left
/// where its tenth is read: don't cut that count, or the horizon is the time one pixel parts ([`ENOUGH`]).
pub const PIXELS: [usize; 5] = [16, 16, 48, 256, 16];
/// The fewest pairs past the mark where the smallest tenth is read; a row resting on fewer is refused.
pub const ENOUGH: usize = 5;
/// The measurement's seed.
pub const MEASURE_SEED: u64 = 4161;
/// The cross-check's seed: pixels the horizon was not measured on.
pub const CHECK_SEED: u64 = 4162;
/// The fraction of pairs past the mark that ends the horizon.
pub const TENTH: f64 = 0.1;
/// The share of the "faithful until" mark at which the f32 run's own twin explains a parting. A hundredth, not all of
/// it: the twin differs by one rounding at the start, and the f32 run from the f64 one by a rounding at every step.
pub const TWIN_SHARE: f64 = 0.01;
/// The host's row.
pub const HOST: &str = "host";
/// The charts drawn on, in order: two whose home windows mostly escape, then three that hold bound motion: Burrau's
/// triangles, the third body released at rest, and the Broucke–Hénon plane.
pub const CHARTS: [&str; 5] = [
    "latent",
    "L_z-E",
    "Burrau (nu, K)",
    "third body at rest",
    "Broucke-Henon",
];

/// The default sim key to `t`.
pub fn key(t: f64) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(t),
        ..Latent::<f32>::quad(crate::first_slice::GRIDS[0], [1, 1]).sim_key()
    }
}

/// One start: its chart, its pixel and its f64 decode.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    /// Its place in [`CHARTS`].
    pub chart: usize,
    /// The pixel, over the chart's home window.
    pub uv: [f64; 2],
    /// Its decode, as a run takes it.
    pub decoded: Narrowed,
}

fn draw<C: ChartDecode>(
    out: &mut Vec<Start>,
    chart: usize,
    c: &C,
    sim: &SimConfig,
    n: usize,
    rng: &mut SplitMix,
) -> Result<(), String>
where
    f64: From<C::Param>,
{
    for _ in 0..n {
        let uv = [0, 1].map(|_| <f64 as From<f32>>::from(rng.uniform(0.0, 1.0)));
        let d = decode_only::<C, Defaults>(c, uv, sim).map_err(|e| e.0)?;
        out.push(Start {
            chart,
            uv,
            decoded: (d.ic, d.degenerate, false),
        });
    }
    Ok(())
}

fn draw_preset<C: Preset + SliceChart + ChartDecode>(
    out: &mut Vec<Start>,
    chart: usize,
    n: usize,
    rng: &mut SplitMix,
) -> Result<(), String>
where
    f64: From<C::Param>,
{
    let quad: Quad<C> = C::quad(crate::first_slice::GRIDS[0], [1, 1]);
    assert_eq!(quad.window, Window::SQUARE);
    draw(out, chart, &quad.chart, &quad.sim_key(), n, rng)
}

/// Uniform pixels of each chart's home window from `seed`, `n[i]` of [`CHARTS`]`[i]`.
pub fn starts(seed: u64, n: [usize; 5]) -> Result<Vec<Start>, String> {
    let mut rng = SplitMix::new(seed);
    let mut out = Vec::with_capacity(n.iter().sum());
    draw_preset::<Latent<f32>>(&mut out, 0, n[0], &mut rng)?;
    draw_preset::<InvariantLE<f32>>(&mut out, 1, n[1], &mut rng)?;
    let burrau = Burrau::<f64> {
        nu_range: [0.25, 0.75],
        k_max: 1.0,
        gamma_k: 2.0,
    };
    draw(&mut out, 2, &burrau, &key(0.0), n[2], &mut rng)?;
    let third = RegionD::equal(Velocities::Rest).chart();
    draw(&mut out, 3, &third, &key(0.0), n[3], &mut rng)?;
    let broucke = JacobiAcPreset::home().chart();
    draw(&mut out, 4, &broucke, &key(0.0), n[4], &mut rng)?;
    Ok(out)
}

/// One pixel's comparison.
#[derive(Clone, Debug)]
pub struct Compared {
    /// The start.
    pub start: Start,
    /// f32 against f64.
    pub pair: Pair,
    /// `(k, chord)` of f32 against its nudged twin.
    pub twin: Vec<(u32, f64)>,
    /// The landings at which the twin's `r` and `p` are its run's bit for bit.
    pub merged: Vec<u32>,
    /// Whether the decode was refused, so that nothing was marched.
    pub refused: bool,
    /// The f32 run's `SimState` class at its end. An escape label is live: the run marched on past it.
    pub state: u32,
}

impl Compared {
    fn of(start: Start, f32: &Run, twin: &Run, f64: &[Landing]) -> Self {
        Self {
            start,
            pair: Pair::of_landings(&f32.landings, f64, FAITHFUL, PARTED),
            twin: chords(&f32.landings, &twin.landings),
            merged: f32
                .landings
                .iter()
                .zip(&twin.landings)
                .filter(|(a, b)| (a.k, a.r, a.p) == (b.k, b.r, b.p))
                .map(|(a, _)| a.k)
                .collect(),
            refused: f32.state == STATE_DECODE_FAILED,
            state: f32.state,
        }
    }

    /// Whether the twin is its run bit for bit, `r` and `p`, at landing `k`, its nudge rounded away.
    pub fn merged(&self, k: u32) -> bool {
        self.merged.contains(&k)
    }

    /// The last landing compared.
    pub fn last(&self) -> u32 {
        self.pair.chords.last().map_or(0, |c| c.0)
    }
}

/// `f` over `items`, eight at a time, by the machine's threads, in order. Don't give each thread one long share: the
/// starts lie chart by chart, and one chart's runs take many times another's.
fn spread<A: Sync, B: Send>(
    items: &[A],
    f: impl Fn(&[A]) -> Result<Vec<B>, String> + Sync,
) -> Result<Vec<B>, String> {
    let shares: Vec<&[A]> = items.chunks(8).collect();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(shares.len()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            s.spawn(|| {
                while let Some((i, share)) = {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    shares.get(i).map(|s| (i, s))
                } {
                    let out = f(share);
                    done.lock().expect("a run panicked").push((i, out));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("a run panicked");
    done.sort_by_key(|d| d.0);
    let mut out = Vec::with_capacity(items.len());
    for (_, part) in done {
        out.extend(part?);
    }
    Ok(out)
}

/// Every start marched under `sim` at f32 by `rounds`, with its nudged twin, and at f64, and compared.
pub fn compare(
    rounds: &dyn Rounds,
    sim: &SimConfig,
    starts: &[Start],
) -> Result<Vec<Compared>, String> {
    compare_against(rounds, sim, starts, starts)
}

/// [`compare`] with the f64 runs from `doubles`, one a start: a control's, where they are not the same pixels.
pub fn compare_against(
    rounds: &dyn Rounds,
    sim: &SimConfig,
    starts: &[Start],
    doubles: &[Start],
) -> Result<Vec<Compared>, String> {
    let slots: Vec<Narrowed> = starts
        .iter()
        .flat_map(|s| [s.decoded, (s.decoded.0, s.decoded.1, true)])
        .collect();
    let march = |slots: &[Narrowed]| {
        run_f32_each(rounds, sim, slots, &|| false)?
            .ok_or_else(|| "the f32 runs stopped".to_owned())
    };
    // A device marches every slot at once; the host's lanes are split among threads.
    let singles = if rounds.on_gpu() {
        march(&slots)?
    } else {
        spread(&slots, march)?
    };
    let doubles = spread(doubles, |part| {
        part.iter()
            .map(|s| landings_f64(sim, &s.decoded.0, s.decoded.1, &|| false))
            .collect()
    })?;
    Ok(starts
        .iter()
        .zip(singles.chunks(2))
        .zip(&doubles)
        .map(|((s, f32s), f64)| Compared::of(*s, &f32s[0], &f32s[1], f64))
        .collect())
}

/// A pair's `(landing past the mark, last landing compared)`.
pub type Passed = (Option<u32>, u32);

/// At landing `k`, how many of `pairs` are past the mark, and how many are still being compared and are not.
pub fn counts(pairs: &[Passed], k: u32) -> [usize; 2] {
    let past = pairs.iter().filter(|p| p.0.is_some_and(|m| m <= k)).count();
    let comparing = pairs
        .iter()
        .filter(|p| p.0.is_none_or(|m| m > k) && p.1 >= k)
        .count();
    [past, comparing]
}

/// The first landing at which more than `fraction` of the pairs are past the mark, among those past it or still being
/// compared ([`counts`]).
pub fn reached(pairs: &[Passed], fraction: f64) -> Option<u32> {
    let last = pairs.iter().map(|p| p.1).max()?;
    (0..=last).find(|&k| {
        let [past, comparing] = counts(pairs, k);
        past as f64 > fraction * (past + comparing) as f64
    })
}

/// One chart's part of a measurement. A time is `None` where it was not reached.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartRow {
    /// The chart, of [`CHARTS`].
    pub chart: String,
    /// The pairs compared.
    pub pairs: usize,
    /// Those whose f32 run ends labelled escaped.
    pub escaped: usize,
    /// Those whose f32 run ends in a collision.
    pub collided: usize,
    /// How many passed "faithful until", and "parted at".
    pub past: [usize; 2],
    /// When a tenth were past "faithful until", and "parted at".
    pub tenth: [Option<f64>; 2],
    /// The [`counts`] behind each: past the mark then, and still compared. Few of either is a coarse tenth.
    pub counts: [Option<[usize; 2]>; 2],
    /// The tenth, the half and nine tenths of the pairs' largest chords.
    pub largest_chord: [f64; 3],
}

/// The occupant `sim` marches, as a row names it.
fn occupant(sim: &SimConfig) -> String {
    format!(
        "{:?} × {:?}",
        sim.integrator.regularisation, sim.integrator.stepper
    )
}

/// A row's measurement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    /// The adapter's report.
    pub adapter: String,
    /// The occupant marched.
    pub occupant: String,
    /// The time marched to.
    pub t: f64,
    /// The pixels' seed.
    pub seed: u64,
    /// The charts, in the order of [`CHARTS`].
    pub charts: Vec<ChartRow>,
    /// The median growth rate between the marks (`engine::inspector::traces::growth`) over the pairs that parted, which
    /// leaves out every pair that grew too slowly to.
    pub growth: Option<f64>,
}

impl Measured {
    /// The measurement of `compared` under `sim`.
    pub fn of(adapter: String, seed: u64, sim: &SimConfig, compared: &[Compared]) -> Self {
        let q = sim.horizon.delta_sync;
        let kept: Vec<&Compared> = compared.iter().filter(|c| !c.refused).collect();
        let charts = (0..)
            .zip(CHARTS)
            .map(|(i, name)| {
                let of: Vec<&Compared> = kept
                    .iter()
                    .copied()
                    .filter(|c| c.start.chart == i)
                    .collect();
                let marks: [fn(&Pair) -> Option<u32>; 2] = [|p| p.faithful_until, |p| p.parted_at];
                let pairs: [Vec<Passed>; 2] =
                    marks.map(|m| of.iter().map(|c| (m(&c.pair), c.last())).collect());
                let at = [0, 1].map(|i| reached(&pairs[i], TENTH));
                let mut largest: Vec<f64> = of
                    .iter()
                    .map(|c| c.pair.chords.iter().fold(0.0, |a, x| x.1.max(a)))
                    .collect();
                ChartRow {
                    chart: name.to_owned(),
                    pairs: of.len(),
                    escaped: of.iter().filter(|c| c.state == STATE_ESCAPE).count(),
                    collided: of.iter().filter(|c| c.state == STATE_COLLISION).count(),
                    past: marks.map(|m| of.iter().filter(|c| m(&c.pair).is_some()).count()),
                    tenth: at.map(|k| k.map(|k| f64::from(k) * q)),
                    counts: [0, 1].map(|i| at[i].map(|k| counts(&pairs[i], k))),
                    largest_chord: [0.1, 0.5, 0.9]
                        .map(|f| quantile(&mut largest, f).unwrap_or(0.0)),
                }
            })
            .collect();
        let mut rates: Vec<f64> = kept.iter().filter_map(|c| growth(&c.pair, q)).collect();
        Self {
            adapter,
            occupant: occupant(sim),
            t: sim.horizon.t,
            seed,
            charts,
            growth: quantile(&mut rates, 0.5),
        }
    }

    /// The pairs past the mark where the smallest tenth is read; `None` where no chart reached one.
    pub fn behind(&self) -> Option<usize> {
        self.charts
            .iter()
            .filter_map(|c| Some((c.tenth[0]?, c.counts[0]?[0])))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|c| c.1)
    }

    /// `t_max(f32)`: the earliest any chart had a tenth past "faithful until", or the time marched to where none had.
    pub fn horizon(&self) -> f64 {
        self.charts
            .iter()
            .filter_map(|c| c.tenth[0])
            .fold(self.t, f64::min)
    }
}

/// The value a fraction `f` of `of` are below; `of` is left sorted.
fn quantile(of: &mut [f64], f: f64) -> Option<f64> {
    of.sort_by(f64::total_cmp);
    of.get((f * of.len() as f64) as usize).copied()
}

/// One backend's row: its measurement, or `None` where none was made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The backend: [`HOST`], or a Tier N backend.
    pub backend: String,
    /// The measurement.
    pub measured: Option<Measured>,
}

/// The recorded horizons.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// One row a backend.
    pub rows: Vec<Row>,
}

impl Record {
    /// The record under `root`. A row with a chart left out, one resting on fewer than [`ENOUGH`] pairs, or with a horizon that is not a time after the start, is refused.
    pub fn read(root: &Path) -> Result<Self, String> {
        let path = root.join(FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The record written as `text`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let record: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for row in &record.rows {
            if let Some(m) = &row.measured {
                let empty = m.charts.len() != CHARTS.len() || m.charts.iter().any(|c| c.pairs == 0);
                if empty || !(m.horizon() > 0.0 && m.horizon() <= m.t) {
                    return Err(format!("the row of {} measures nothing", row.backend));
                }
                if let Some(n) = m.behind().filter(|n| *n < ENOUGH) {
                    return Err(format!(
                        "the horizon of {} rests on {n} pairs, fewer than {ENOUGH}",
                        row.backend
                    ));
                }
            }
        }
        Ok(record)
    }

    /// The measurement of `backend`.
    pub fn measured(&self, backend: &str) -> Option<&Measured> {
        self.rows
            .iter()
            .find(|r| r.backend == backend)?
            .measured
            .as_ref()
    }

    /// `t_max(f32)` on `backend` for a march under `sim`: `None` where it was not measured, or was under another occupant,
    /// whose rounding grows at its own rate.
    pub fn horizon(&self, backend: &str, sim: &SimConfig) -> Option<f64> {
        self.measured(backend)
            .filter(|m| m.occupant == occupant(sim))
            .map(Measured::horizon)
    }

    /// This record with `backend`'s row set to `measured`, and a row for every backend.
    pub fn with(&self, backend: &str, measured: Measured) -> Self {
        let rows = std::iter::once(HOST)
            .chain(BACKENDS)
            .map(|b| Row {
                backend: b.to_owned(),
                measured: if b == backend {
                    Some(measured.clone())
                } else {
                    self.measured(b).cloned()
                },
            })
            .collect();
        Self { rows }
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a record is JSON");
        text.push('\n');
        text
    }
}

/// What the cross-check says of f32 against f64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Within the "faithful until" mark.
    Pass,
    /// Past it, and the f32 run's own nudged twin accounts for it.
    Explained,
    /// Past it, and nothing accounts for it.
    Unexplained,
    /// At or past the horizon: no comparison.
    NotApplicable,
    /// The backend has no measured horizon: no comparison.
    NotMeasured,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pass => "PASS",
            Self::Explained => "EXPLAINED DIVERGENCE",
            Self::Unexplained => "UNEXPLAINED",
            Self::NotApplicable => "not applicable",
            Self::NotMeasured => "not measured",
        })
    }
}

/// The verdict at time `t` under the recorded `horizon`: `chord` between f32 and f64, `twin` the largest chord between
/// the f32 run and its nudged twin up to `t`.
pub fn judge(horizon: Option<f64>, t: f64, chord: f64, twin: f64) -> Verdict {
    match horizon {
        None => Verdict::NotMeasured,
        Some(h) if t >= h => Verdict::NotApplicable,
        Some(_) if chord <= FAITHFUL => Verdict::Pass,
        Some(_) if twin >= TWIN_SHARE * FAITHFUL => Verdict::Explained,
        Some(_) => Verdict::Unexplained,
    }
}

/// One pixel's cross-check: [`judge`] at every landing, as `(t, chord, twin, verdict)`.
pub fn crosscheck(
    horizon: Option<f64>,
    quantum: f64,
    c: &Compared,
) -> Vec<(f64, f64, f64, Verdict)> {
    let mut largest = 0.0f64;
    let mut twin = c.twin.iter().peekable();
    c.pair
        .chords
        .iter()
        .map(|&(k, chord)| {
            while let Some(t) = twin.next_if(|t| t.0 <= k) {
                largest = largest.max(t.1);
            }
            let t = f64::from(k) * quantum;
            (t, chord, largest, judge(horizon, t, chord, largest))
        })
        .collect()
}

/// The cross-check of `compared` as text, and how many pixels read each verdict: a pixel reads its first landing past the
/// mark inside the horizon, else that it passed there, else why it was not compared.
pub fn report(
    horizon: Option<f64>,
    quantum: f64,
    compared: &[Compared],
) -> (String, Vec<(Verdict, usize)>) {
    use Verdict::{Explained, NotApplicable, NotMeasured, Pass, Unexplained};
    let mut text = String::new();
    let mut counts = [Pass, Explained, Unexplained, NotApplicable, NotMeasured].map(|v| (v, 0));
    let (mut beyond, mut loose, mut merged) = (0, 0, 0);
    for c in compared.iter().filter(|c| !c.refused) {
        let lines = crosscheck(horizon, quantum, c);
        beyond += lines.iter().filter(|l| l.3 == NotApplicable).count();
        let Some(&(t, chord, twin, verdict)) = lines
            .iter()
            .find(|l| matches!(l.3, Explained | Unexplained))
            .or(lines.first())
        else {
            continue;
        };
        if matches!(verdict, Explained | Unexplained) {
            let _ = writeln!(
                text,
                "{} {:?}: {verdict} at t = {t}: chord {chord:.3e}, the f32 twin's {twin:.3e}{}",
                CHARTS[c.start.chart],
                c.start.uv,
                if c.merged((t / quantum) as u32) {
                    ", merged with its run"
                } else {
                    ""
                }
            );
        }
        let inside = lines.iter().filter(|l| l.3 != NotApplicable);
        let end = inside.clone().count().saturating_sub(1);
        merged += usize::from(c.merged(end as u32));
        let twin = inside.map(|l| l.2).fold(0.0, f64::max);
        loose += usize::from(verdict == Pass && twin >= TWIN_SHARE * FAITHFUL);
        for n in counts.iter_mut().filter(|n| n.0 == verdict) {
            n.1 += 1;
        }
    }
    for (v, n) in &counts {
        let _ = writeln!(text, "{v}: {n} pixels");
    }
    let _ = writeln!(
        text,
        "{loose} of the passes have a twin that would have explained a parting; {merged} twins of all had merged with \
         their run by the last landing checked"
    );
    let _ = writeln!(
        text,
        "{beyond} landings at or past the horizon: not applicable"
    );
    (text, counts.to_vec())
}

/// What the f32 runs march on: a device, or the host's lanes.
pub struct Backend {
    /// The rounds.
    pub rounds: Box<dyn Rounds>,
    /// The row it is recorded under.
    pub name: String,
    /// The adapter's report.
    pub adapter: String,
}

impl Backend {
    /// The survey's lanes on this machine's CPU.
    pub fn host() -> Self {
        Self {
            rounds: Box::new(OnHost),
            name: HOST.to_owned(),
            adapter: "the survey's lanes on the CPU, no GPU".to_owned(),
        }
    }

    /// The session's adapter and the kernel `cargo xtask build-kernel` built.
    pub fn device() -> Result<Self, String> {
        let gpu = GpuHarness::new().map_err(|e| e.to_string())?;
        let dir = engine::quadtree::gpu::module_dir();
        Ok(Self {
            rounds: Box::new(OnDevice::open(gpu.device(), gpu.queue(), &dir)?),
            name: backend_id(gpu.adapter_info()),
            adapter: gpu.adapter_info().to_string(),
        })
    }
}

/// `backend`'s horizon measured on `seed`'s pixels, [`PIXELS`] of them, marched to [`T`].
pub fn measure(backend: &Backend, seed: u64) -> Result<Measured, String> {
    let sim = key(T);
    let compared = compare(&*backend.rounds, &sim, &starts(seed, PIXELS)?)?;
    Ok(Measured::of(backend.adapter.clone(), seed, &sim, &compared))
}

// ── The gate ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A control input: a cross-check reading and what it must say, or a set of pairs and the landing a tenth reach.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, untagged)]
enum Control {
    Reading {
        horizon: Option<f64>,
        t: f64,
        chord: f64,
        twin: f64,
        says: String,
    },
    Pairs {
        pairs: Vec<(Option<u32>, u32)>,
        tenth: Option<u32>,
    },
}

/// `f32-horizon`.
pub struct F32HorizonGate;

impl MeasurementGate for F32HorizonGate {
    fn name(&self) -> &'static str {
        "f32-horizon"
    }

    fn control(
        &self,
        _: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let control: Control =
            serde_json::from_value(fixture.clone()).map_err(|e| format!("{name}: {e}"))?;
        let (holds, description) = match control {
            Control::Reading {
                horizon,
                t,
                chord,
                twin,
                says,
            } => {
                let found = judge(horizon, t, chord, twin).to_string();
                (
                    found == says,
                    format!("reads \"{found}\", \"{says}\" claimed"),
                )
            }
            Control::Pairs { pairs, tenth } => {
                let found = reached(&pairs, TENTH);
                (
                    found == tenth,
                    format!("a tenth are past the mark at {found:?}, {tenth:?} claimed"),
                )
            }
        };
        Ok(MeasurementControl {
            markdown: format!("# {name}\n\n{description}\n"),
            description,
            verdict: if holds { Judged::Pass } else { Judged::Fail },
        })
    }

    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        let host = args.contains(&"--host");
        let write = args.contains(&"--write");
        let rest: Vec<&str> = args
            .iter()
            .copied()
            .filter(|a| !["--host", "--write"].contains(a))
            .collect();
        let open = || {
            if host {
                Ok(Backend::host())
            } else {
                Backend::device()
            }
        };
        match rest[..] {
            ["--measure"] | ["--measure", "--seed", _] => {
                let seed = match rest.get(2) {
                    Some(_) if write => return Err("a row is written from its own seed".to_owned()),
                    Some(s) => s.parse().map_err(|e| format!("--seed {s}: {e}"))?,
                    None => MEASURE_SEED,
                };
                let backend = open()?;
                let measured = measure(&backend, seed)?;
                println!(
                    "{}: t_max(f32) = {}, {:?} pairs behind it\n{measured:#?}",
                    backend.name,
                    measured.horizon(),
                    measured.behind()
                );
                if write {
                    if backend.name != HOST && !BACKENDS.contains(&backend.name.as_str()) {
                        return Err(format!("no row is kept for {}", backend.name));
                    }
                    let path: PathBuf = root.join(FILE);
                    let record = if path.exists() {
                        Record::read(root)?
                    } else {
                        Record::default()
                    };
                    std::fs::write(&path, record.with(&backend.name, measured).render())
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    println!("wrote {}", path.display());
                }
                Ok(())
            }
            ["--crosscheck"] if !write => {
                let backend = open()?;
                let horizon = Record::read(root)?.horizon(&backend.name, &key(T));
                println!("{}, t_max(f32) = {horizon:?}", backend.name);
                // A little past the horizon, so that the report shows the check stopping there.
                let sim = key((horizon.unwrap_or(T) + 1.0).min(T));
                let compared = compare(&*backend.rounds, &sim, &starts(CHECK_SEED, PIXELS)?)?;
                println!("{}", report(horizon, sim.horizon.delta_sync, &compared).0);
                Ok(())
            }
            _ => Err(
                "usage: gate f32-horizon --measure [--host] [--write | --seed N] | --crosscheck [--host]"
                    .to_owned(),
            ),
        }
    }
}
