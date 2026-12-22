//! `gate label-flip-report`: whole marches on one or two GPU backends, and where their labels are not the CPU's or each
//! other's. A measurement: it blocks nothing.
//!
//! `--run [<record>]` marches the batches on the session's adapter, prints the suite's reports beside the CPU's arms and
//! writes the device's ends; `--record <record>` writes the ends and prints the onsets; `--compare <record> <record>` reads two backends'
//! records of one commit against each other and the CPU.
//!
//! **The regular mask** is `three_arm`'s on a grid, the samples whose class the CPU f32 and f64 arms agree on with no arm
//! at the step cap; of the scenes it is their marks. A flip off it is EXPLAINED DIVERGENCE: the CPU's own precisions
//! disagree there, or its f64 end moves with the start. Every flip on it is listed, and is EXPLAINED DIVERGENCE only
//! where one of [`PROBES`] CPU f32 marches from starts within [`ULPS`] ulps ends in the very class the backend gave;
//! otherwise it is UNEXPLAINED. A march of some thousand steps rounds each coordinate as often, a random walk that ends
//! about that many ulps off. The probes also reach the class of many a small fault's flip, so beside every backend stands
//! a CPU f32 march with bodies 0 and 1 swapped, right but rounded its own way: a backend that flips far more often than it
//! has more than rounding in it.
//!
//! The fixtures under `fixtures/gates/label-flip-report/` are comparisons with their probes written in, and need no GPU.

use std::collections::BTreeMap;
use std::path::Path;

use engine::flat_grid::Slots;
use engine::inspector::gpu_trace::OnDevice;
use kernel::stage::survey::{read_record, record_words};
use serde::{Deserialize, Serialize};

use super::device::Device;
use super::scenes::{self, Mark, Scene};
use super::{onset, tier_s, Verdict};
use crate::cross_backend::{backend_of, commit};
use crate::decode_f32_eps::SplitMix;
use crate::gate::{self, MeasurementConfig, MeasurementControl, MeasurementGate};
use crate::three_arm::{
    self, cpu_f32, cpu_f64, faulty, landing_ticks, Case, Cpu, End, Fault, Occupant,
};

/// The gate's name, its directory under `fixtures/gates/`.
pub const NAME: &str = "label-flip-report";

/// The CPU f32 marches that look for a flip's class.
pub const PROBES: usize = 64;

/// The most flips a batch's report probes, spread over them all; one left unprobed has nothing to explain it.
pub const PROBED: usize = 128;

/// How far a probe's start is moved, in ulps of each coordinate.
pub const ULPS: i32 = 8;

/// The report's header.
pub const DOMAIN: &str = "**Domain.** Whole trajectories to T = 10 and T = 50: the zero view on small grids and the \
parity scenes, under the default pair and none × KDK, the escape label live. A label here is a function of the whole \
march, so it may differ between backends; these rates say nothing of one operation on fixed inputs, which the Tier L \
tests read, nor of any other view, horizon or pair. Reported, never judged.";

/// A class: the label and its detail.
type Class = (u32, u32);

/// One set of marches.
pub struct Batch {
    /// Its name in a record.
    pub name: String,
    /// Its key.
    pub case: Case,
    /// Its starts.
    pub slots: Slots,
    /// Its marks, where it is the scenes.
    marks: Option<Vec<Mark>>,
}

impl Batch {
    /// The zero view on an `n`² grid to `t`.
    pub fn zero_view(occupant: Occupant, t: f64, n: usize) -> Batch {
        let case = Case { occupant, t, n };
        Batch {
            name: format!("zero view {n}², T = {t}, {occupant:?}"),
            slots: case.records(),
            case,
            marks: None,
        }
    }

    /// The classes of the CPU f32 march with bodies 0 and 1 swapped.
    fn swapped(&self) -> Vec<Class> {
        faulty(&self.case, &self.slots, Fault::BodiesSwapped)
            .iter()
            .map(|e| e.class)
            .collect()
    }

    /// The CPU f32 and f64 arms' ends, a scene marched once for all its copies.
    fn cpu(&self) -> (Vec<End>, Vec<End>) {
        let Some(marks) = &self.marks else {
            return (
                cpu_f32(&self.case, &self.slots),
                cpu_f64(&self.case, &self.slots),
            );
        };
        let once = scenes::first(&self.slots, marks.len());
        let every = |ends: Vec<End>| {
            ends.iter()
                .copied()
                .cycle()
                .take(self.slots.len())
                .collect()
        };
        (
            every(cpu_f32(&self.case, &once)),
            every(cpu_f64(&self.case, &once)),
        )
    }
}

/// The grids `three_arm_gpu` marches in CI, then the scenes under each pair.
pub fn batches(scenes: &[Scene]) -> Vec<Batch> {
    let mut out = Vec::new();
    for occupant in [Occupant::Default, Occupant::NoneKdk] {
        for (t, n) in [(10.0, 32), (50.0, 16)] {
            out.push(Batch::zero_view(occupant, t, n));
        }
        let case = scenes::case(occupant);
        out.push(Batch {
            name: format!("scenes, {occupant:?}"),
            slots: scenes::slots(&case, scenes),
            case,
            marks: Some(scenes.iter().map(|s| s.mark(occupant)).collect()),
        });
    }
    out
}

/// One backend's ends.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// The commit marched.
    pub commit: String,
    /// The backend's name.
    pub backend: String,
    /// The adapter's line.
    pub adapter: String,
    /// Each batch's ends in slot order: the label, its detail, and whether the step cap was hit.
    pub batches: BTreeMap<String, Vec<(u32, u32, bool)>>,
}

impl Record {
    /// Adds the backend's `ends` of `batch`.
    pub fn insert(&mut self, batch: &Batch, ends: &[End]) {
        let ends = ends.iter().map(|e| (e.class.0, e.class.1, e.capped));
        self.batches.insert(batch.name.clone(), ends.collect());
    }
}

/// One batch of one or two backends beside the CPU's, all the table reads.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beside {
    /// The batch's name.
    pub name: String,
    /// The CPU f64 arm's classes.
    pub f64: Vec<Class>,
    /// Which samples are on the regular mask.
    pub mask: Vec<bool>,
    /// Each backend's classes.
    pub backends: BTreeMap<String, Vec<Class>>,
    /// The classes the probes of a sample ended in, for each sample on the mask where a backend's class is not the f64
    /// arm's.
    pub probes: BTreeMap<usize, Vec<Class>>,
    /// The classes of the CPU f32 march with bodies 0 and 1 swapped, where it was marched; no verdict reads them.
    #[serde(default)]
    pub swapped: Vec<Class>,
}

impl Beside {
    /// The samples on the mask where a backend's class is not the f64 arm's.
    pub fn flipped(&self) -> Vec<usize> {
        (0..self.f64.len())
            .filter(|&i| self.mask[i] && self.backends.values().any(|b| b[i] != self.f64[i]))
            .collect()
    }

    /// How the flip at sample `i` of the mask reads.
    pub fn verdict_at(&self, i: usize) -> Verdict {
        let seen = |c: &Class| self.probes.get(&i).is_some_and(|p| p.contains(c));
        let explained = self
            .backends
            .values()
            .all(|b| b[i] == self.f64[i] || seen(&b[i]));
        if explained {
            Verdict::Explained
        } else {
            Verdict::Unexplained
        }
    }

    /// The batch's verdict: the worst of its flips on the mask, then EXPLAINED DIVERGENCE for one off it.
    pub fn verdict(&self) -> Verdict {
        let flipped = self.flipped();
        if flipped
            .iter()
            .any(|&i| self.verdict_at(i) == Verdict::Unexplained)
        {
            Verdict::Unexplained
        } else if flipped.is_empty() && self.backends.values().all(|b| *b == self.f64) {
            Verdict::Pass
        } else {
            Verdict::Explained
        }
    }

    /// The batch's part of the report.
    pub fn markdown(&self) -> String {
        let rate = |a: &[Class], b: &[Class], on: bool| {
            let of = self.mask.iter().filter(|&&m| m == on).count();
            let n = (0..a.len())
                .filter(|&i| self.mask[i] == on && a[i] != b[i])
                .count();
            match of {
                0 => "none there".to_owned(),
                _ => format!("{n} of {of} ({:.4})", n as f64 / of as f64),
            }
        };
        let mut arms: Vec<(&str, &[Class])> = self
            .backends
            .iter()
            .map(|(k, v)| (k.as_str(), &v[..]))
            .collect();
        arms.push(("CPU f64", &self.f64));
        let mut out = format!(
            "### {}: {}\n\n| pair | flips on the regular mask | flips off it |\n|---|---|---|\n",
            self.name,
            self.verdict()
        );
        for (i, (a, x)) in arms.iter().enumerate() {
            for (b, y) in &arms[i + 1..] {
                out += &format!(
                    "| {a} against {b} | {} | {} |\n",
                    rate(x, y, true),
                    rate(x, y, false)
                );
            }
        }
        if !self.swapped.is_empty() {
            out += &format!(
                "| for scale, CPU f32 with bodies swapped against CPU f64 | {} | {} |\n",
                rate(&self.swapped, &self.f64, true),
                rate(&self.swapped, &self.f64, false)
            );
        }
        for i in self.flipped() {
            let classes: Vec<String> = arms
                .iter()
                .map(|(name, c)| format!("{name} {:?}", c[i]))
                .collect();
            let unprobed = if self.probes.contains_key(&i) {
                ""
            } else {
                ", not probed"
            };
            out += &format!(
                "\n- sample {i}: {}{unprobed}: {}",
                self.verdict_at(i),
                classes.join(", ")
            );
        }
        out + "\n"
    }
}

/// The CPU f32 classes of [`PROBES`] starts near each of the slots `at` of `batch`, marched together: a call a slot would
/// wait its turn at the shared pool each time.
fn probes(batch: &Batch, at: &[usize]) -> BTreeMap<usize, Vec<Class>> {
    let key = batch.case.key();
    let mut near = Slots::with_capacity(at.len() * PROBES);
    for &i in at {
        let (ic, k_stop) = read_record(&batch.slots.records, i * record_words());
        let mut rng = SplitMix::new(i as u64);
        for _ in 0..PROBES {
            let mut ic = ic;
            for x in ic.r.iter_mut().chain(ic.p.iter_mut()).flatten() {
                let ulps = (rng.next_u64() % (2 * ULPS as u64 + 1)) as i32 - ULPS;
                for _ in 0..ulps.abs() {
                    *x = if ulps > 0 { x.next_up() } else { x.next_down() };
                }
            }
            near.push(&ic, None, key.radius, k_stop);
        }
    }
    let ends = cpu_f32(&batch.case, &near);
    at.iter()
        .zip(ends.chunks(PROBES))
        .map(|(&i, ends)| {
            let mut classes: Vec<Class> = ends.iter().map(|e| e.class).collect();
            classes.sort_unstable();
            classes.dedup();
            (i, classes)
        })
        .collect()
}

/// `records` on `batch` beside the CPU's arms `f32s` and `f64s`, at most `probed` of its flips on the mask probed.
pub fn beside(
    batch: &Batch,
    records: &[Record],
    f32s: &[End],
    f64s: &[End],
    probed: usize,
) -> Result<Beside, String> {
    let mut backends = BTreeMap::new();
    let mut capped = vec![false; batch.slots.len()];
    for r in records {
        let ends = r
            .batches
            .get(&batch.name)
            .filter(|e| e.len() == batch.slots.len())
            .ok_or_else(|| format!("{}: no whole batch `{}`", r.backend, batch.name))?;
        for (c, e) in capped.iter_mut().zip(ends) {
            *c |= e.2;
        }
        let classes = ends.iter().map(|&(s, d, _)| (s, d)).collect();
        if backends.insert(r.backend.clone(), classes).is_some() {
            return Err(format!("two records of {}", r.backend));
        }
    }
    let mask = (0..batch.slots.len())
        .map(|i| {
            let open = !capped[i] && !f32s[i].capped && !f64s[i].capped;
            open && match &batch.marks {
                Some(m) => m[i % m.len()] == Mark::Regular,
                None => f32s[i].class == f64s[i].class,
            }
        })
        .collect();
    let mut out = Beside {
        name: batch.name.clone(),
        f64: f64s.iter().map(|e| e.class).collect(),
        mask,
        backends,
        probes: BTreeMap::new(),
        swapped: Vec::new(),
    };
    let flipped = out.flipped();
    let every = flipped.len().div_ceil(probed).max(1);
    let at: Vec<usize> = flipped.into_iter().step_by(every).collect();
    out.probes = probes(batch, &at);
    Ok(out)
}

fn header(records: &[Record]) -> String {
    let mut out = format!("# Label flips over whole trajectories\n\n{DOMAIN}\n\n");
    for r in records {
        out += &format!("- {}: {}, commit {}\n", r.backend, r.adapter, r.commit);
    }
    out
}

fn write(root: &Path, file: &str, record: &Record) -> Result<(), String> {
    let path = root.join(file);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string(record).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every batch marched on `device`, and the record of them.
fn march(
    root: &Path,
    device: &Device,
    batches: &[Batch],
) -> Result<(Record, Vec<Vec<End>>), String> {
    let info = device.gpu.adapter_info();
    let mut record = Record {
        commit: commit(root)?,
        backend: backend_of(info),
        adapter: info.to_string(),
        batches: BTreeMap::new(),
    };
    println!("{}", record.adapter);
    let mut every = Vec::new();
    for b in batches {
        let ends = device.march(&b.case, &b.slots)?;
        record.insert(b, &ends);
        every.push(ends);
    }
    Ok((record, every))
}

/// Every scene's onset on `device`, printed.
fn onsets(root: &Path, device: &Device, scenes: &[Scene]) -> Result<(), String> {
    let rounds = OnDevice::open(
        device.gpu.device(),
        device.gpu.queue(),
        &root.join("target/spirv"),
    )?;
    for s in scenes {
        println!("{}", onset::measure(&rounds, s, &s.ic())?);
    }
    Ok(())
}

/// `--run`: the whole suite's reports on the session's adapter, and its record.
fn run(root: &Path, file: Option<&str>) -> Result<(), String> {
    let scenes = scenes::load(root)?;
    let device = Device::open(root)?;
    let batches = batches(&scenes);
    let (record, every) = march(root, &device, &batches)?;
    if let Some(file) = file {
        write(root, file, &record)?;
    }
    let one = std::slice::from_ref(&record);
    let mut tables = Vec::new();
    for (b, gpu) in batches.iter().zip(&every) {
        let landing = landing_ticks(&b.case.key());
        let (f32s, f64s) = if b.marks.is_some() {
            let (f32s, f64s) = b.cpu();
            let r = tier_s::judge(&scenes, b.case.occupant, landing, gpu, &f32s, &f64s);
            println!("{r}");
            (f32s, f64s)
        } else {
            let cpu = Cpu::march(&b.case, &b.slots);
            let r = three_arm::judge(gpu, &cpu, b.case.n, landing);
            println!("the three arms, {}: {r}", b.name);
            (cpu.f32s, cpu.f64s)
        };
        tables.push(Beside {
            swapped: b.swapped(),
            ..beside(b, one, &f32s, &f64s, PROBED)?
        });
    }
    onsets(root, &device, &scenes)?;
    print!("\n{}", header(one));
    for t in &tables {
        print!("\n{}", t.markdown());
    }
    Ok(())
}

/// `--compare`: two backends' records against each other and the CPU.
fn compare(root: &Path, files: &[&str]) -> Result<String, String> {
    let records = files
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(root.join(f)).map_err(|e| format!("{f}: {e}"))?;
            serde_json::from_str(&text).map_err(|e| format!("{f}: {e}"))
        })
        .collect::<Result<Vec<Record>, String>>()?;
    if let Some(r) = records.iter().find(|r| r.commit != records[0].commit) {
        return Err(format!(
            "{} marched commit {}, {} marched {}: not one kernel, not compared",
            records[0].backend, records[0].commit, r.backend, r.commit
        ));
    }
    let mut out = header(&records);
    for b in batches(&scenes::load(root)?) {
        let (f32s, f64s) = b.cpu();
        let table = Beside {
            swapped: b.swapped(),
            ..beside(&b, &records, &f32s, &f64s, PROBED)?
        };
        out += &format!("\n{}", table.markdown());
    }
    Ok(out)
}

/// A control input: a comparison and what its report must hold.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    description: String,
    beside: Beside,
    reads: Vec<String>,
}

/// `label-flip-report`.
pub struct LabelFlipGate;

impl MeasurementGate for LabelFlipGate {
    fn name(&self) -> &'static str {
        NAME
    }

    fn control(
        &self,
        _: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let c = Control::deserialize(fixture).map_err(|e| format!("{name}: {e}"))?;
        let text = c.beside.markdown();
        if let Some(missing) = c.reads.iter().find(|r| !text.contains(r.as_str())) {
            return Err(format!(
                "{name}: the report does not read `{missing}`\n{text}"
            ));
        }
        Ok(MeasurementControl {
            description: c.description,
            verdict: match c.beside.verdict() {
                Verdict::Unexplained => gate::Verdict::Fail,
                _ => gate::Verdict::Pass,
            },
            markdown: text,
        })
    }

    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--run"] => run(root, None),
            ["--run", file] => run(root, Some(file)),
            ["--record", file] => {
                let scenes = scenes::load(root)?;
                let device = Device::open(root)?;
                write(root, file, &march(root, &device, &batches(&scenes))?.0)?;
                onsets(root, &device, &scenes)
            }
            ["--compare", a, b] => {
                print!("{}", compare(root, &[a, b])?);
                Ok(())
            }
            _ => Err(format!(
                "usage: gate {NAME} --run [<record>] | --record <record> | --compare <record> <record>, \
                 paths from the workspace root"
            )),
        }
    }
}
