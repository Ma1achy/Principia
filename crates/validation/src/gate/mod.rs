//! The numerical-gate runner (TASK-M0-05): `cargo xtask gate <gate>` runs a gate from `fixtures/gates/<gate>/` against
//! the threshold its requirement gives, or, where the corpus gives none, its calibration requirement's proposed value
//! (R-71), and writes a [`GateReport`] per input, as markdown and JSON, under `target/gates/` (philosophy §4.6).
//!
//! `fixtures/gates/<gate>/gate.json` names the gate, its inputs, its threshold and its region minimum:
//!
//! ```text
//! {
//!   "gate": "convergence",
//!   "inputs": ["converging.json"],
//!   "threshold": { "value": 0.1, "requirement": "REQ-VAL-135", "status": "provisional", "ruling": "R-171" },
//!   "min_regions": { "value": null, "requirement": "REQ-VAL-168" }
//! }
//! ```
//!
//! A gate with a second, separately judged arm names that arm's bound too, `inspector-handles`'s Randomise arm
//! (REQ-VAL-193): `"randomise_bound": { "value": null, "requirement": "REQ-VAL-121", "population": "in_ball" }`, null
//! until its calibration requirement records it, like the region minimum ([`ArmBound`]).
//!
//! A threshold is refused unless it names a live requirement of `docs/history/requirements.yaml`; a provisional one, a region
//! minimum, or an arm's bound, unless that requirement is a calibration requirement. Each input carries `"expected"`: `"pass"`,
//! `"fail"` or `"refused"`; the run fails naming each input whose outcome is not the expected one.
//!
//! **A measurement gate** (R-649; TASK-M4-27): its `gate.json` carries `"measurement": { "requirement": …, "ruling": … }`
//! in place of `threshold` and `min_regions`, and a file with both is refused ([`GateSpec`]). No threshold enters it. Its
//! `inputs` are its control records alone, the only ones with `"expected"`, which `gate <name>` and `gate --all` run
//! with no GPU ([`MeasurementGate`]). What it measures runs under its flags, which assert nothing.

pub mod ablation;
pub mod burrau;
pub mod butterfly_periods;
pub mod chazy_burrau;
pub mod figure_eight;
pub mod lagrange;
pub mod order_scaling;
pub mod replication;
pub mod report;
pub mod reregistration;
pub mod symplectic;
pub mod tier_n;
pub mod word_calculus;

use std::path::{Path, PathBuf};

use serde::Deserialize;

pub use report::{GateReport, Minimum, RegionCount, Regions, Verdict};

use crate::az::{AzFinalStepGate, LcInverseGate, SeparationFloorGate};
use crate::convergence::ConvergenceGate;
use crate::cross_backend::CrossBackendGate;
use crate::decode_agreement::DecodeAgreementGate;
use crate::decode_f32_eps::DecodeF32EpsGate;
use crate::decode_sanity::DecodeSanityGate;
use crate::eps_phys::EpsPhysGate;
use crate::escape_checks::gate::{EscapeChecksGate, EscapeRebindGate};
use crate::heggie::{HamiltonianFdGate, RadialCollisionGate};
use crate::import::LiteratureImportGate;
use crate::inspector::{InspectorHandlesGate, InspectorRoundtripGate};
use crate::invariant_gradient::InvariantGradientGate;
use crate::measure::benettin::{BenettinCalibrationGate, ShadowFormGate};
use crate::measure::delta_dep::DeltaDepGate;
use crate::nsub_bucket::NsubBucketGate;
use crate::oklab::OklabRoundtripGate;
use crate::pair_table::PairTableGate;
use crate::projection_parity::ProjectionParityGate;
use crate::shape_roundtrip::ShapeRoundtripGate;

/// A numerical gate.
pub trait Gate: Sync {
    /// The gate's name: its directory under `fixtures/gates/`.
    fn name(&self) -> &'static str;

    /// Judges one input, `fixture` (its JSON, without `"expected"`), named `name`, against `config`; `Err` refuses it,
    /// giving the reason.
    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String>;

    /// Runs the flags `args` on the workspace at `root`: a calibration's proposal, which asserts nothing (R-71), for a
    /// gate that has one (TASK-M3-68's `--propose`). None by default.
    fn flags(&self, _root: &Path, args: &[&str]) -> Result<(), String> {
        Err(format!(
            "gate `{}` takes no flags (`{}`): it is not a measurement gate and has none of its own",
            self.name(),
            args.join(" ")
        ))
    }
}

/// The registered gates, in the order `--all` runs them.
pub const REGISTRY: &[&dyn Gate] = &[
    &ConvergenceGate,
    &OklabRoundtripGate,
    &crate::embed_roundtrip::EmbedCapacityGate,
    &DecodeF32EpsGate,
    &ShapeRoundtripGate,
    &InvariantGradientGate,
    &EpsPhysGate,
    &InspectorHandlesGate,
    &InspectorRoundtripGate,
    &DecodeSanityGate,
    &NsubBucketGate,
    &DecodeAgreementGate,
    &LiteratureImportGate,
    &ProjectionParityGate,
    &LcInverseGate,
    &AzFinalStepGate,
    &BenettinCalibrationGate,
    &RadialCollisionGate,
    &HamiltonianFdGate,
    &EscapeChecksGate,
    &EscapeRebindGate,
    &crate::escape_checks::tau_gap::TauGapGate,
    &crate::escape_checks::revalidation::EscapeRevalidationGate,
    &crate::escape_checks::revalidation::EscapePrecisionGate,
    &crate::escape_checks::window_ladder::EscapeWindowLadderGate,
    &crate::escape_checks::rules_gate::EscapeRulesGate,
    &figure_eight::FigureEightClosureGate,
    &lagrange::ExactCasesGate,
    &order_scaling::OrderScalingGate,
    &symplectic::SymplecticDriftGate,
    &crate::reference::brutus_gate::ReferenceConvergenceGate,
    &crate::reversibility::ReversibilityXiGate,
    &burrau::BurrauSmokeGate,
    &chazy_burrau::ChazyBurrauGate,
];

/// A measurement gate (R-649): no threshold; its controls, and what it measures, under its flags.
pub trait MeasurementGate: Sync {
    /// The gate's name: its directory under `fixtures/gates/`.
    fn name(&self) -> &'static str;

    /// Judges one control input, `fixture` (its JSON, without `"expected"`), named `name`; `Err` refuses it.
    fn control(
        &self,
        config: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String>;

    /// Runs the flags `args` on the workspace at `root`.
    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String>;
}

/// A control's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasurementControl {
    /// What the input is.
    pub description: String,
    /// The verdict, which is the control's alone.
    pub verdict: Verdict,
    /// The report the control's comparison gives.
    pub markdown: String,
}

/// The registered measurement gates, in the order `--all` runs them, after [`REGISTRY`].
pub const MEASUREMENTS: &[&dyn MeasurementGate] = &[
    &CrossBackendGate,
    &crate::budget::StepBudgetGate,
    &crate::suspect::SuspectGate,
    &SeparationFloorGate,
    &ShadowFormGate,
    &DeltaDepGate,
    &PairTableGate,
    &ablation::StepLimitAblationGate,
    &reregistration::HeggieVsAzGate,
    &reregistration::ReregistrationDoublingGate,
    &reregistration::LogHFalsificationGate,
    &word_calculus::WordTruncationGate,
    &crate::change10::Change10Gate,
    &tier_n::TierNTolerancesGate,
    &tier_n::TierNGate,
    &tier_n::GpuVsF64Gate,
];

/// `gate.json`'s `measurement`: what it is measured under, in place of a threshold.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    /// The requirement.
    pub requirement: String,
    /// The ruling that makes it a measurement.
    pub ruling: String,
}

/// A measurement gate's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasurementConfig {
    /// The gate's name.
    pub gate: String,
    /// The control inputs, relative to the gate's directory, in the order they run.
    pub inputs: Vec<String>,
    /// What it is measured under.
    pub measurement: Measurement,
}

/// Whether a threshold is confirmed, or a calibration requirement's provisional value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Confirmed: given by the requirement, or confirmed by the human under a calibration requirement (R-71).
    Confirmed,
    /// Proposed, not yet confirmed; the requirement is a calibration requirement.
    Provisional,
}

impl Status {
    /// "confirmed" or "provisional".
    pub fn word(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Provisional => "provisional",
        }
    }
}

/// A gate's threshold and its source.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    /// The value.
    pub value: f64,
    /// The requirement, or calibration requirement, that gives it.
    #[serde(default)]
    pub requirement: String,
    /// Confirmed or provisional.
    pub status: Status,
    /// The ruling that set it, if any.
    #[serde(default)]
    pub ruling: Option<String>,
}

impl Threshold {
    /// "0.1, provisional (REQ-VAL-135, R-171)", or "0.1 (REQ-…)" when confirmed.
    pub fn describe(&self) -> String {
        let source = match &self.ruling {
            Some(ruling) => format!("{}, {ruling}", self.requirement),
            None => self.requirement.clone(),
        };
        match self.status {
            Status::Provisional => format!("{}, provisional ({source})", self.value),
            Status::Confirmed => format!("{} ({source})", self.value),
        }
    }
}

/// `gate.json`'s region minimum.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MinRegionsField {
    value: Option<u32>,
    #[serde(default)]
    requirement: String,
}

/// The draws a second arm's bound is judged over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Population {
    /// The in-ball subset, the draws whose `‖E(x)‖` is inside the gate's ball (RQ-624 (3): the inverse-encode
    /// contract's Part 4 makes the chart near saturation no test criterion).
    InBall,
}

/// A second arm's bound, `gate.json`'s `randomise_bound`: `None` until its calibration requirement records it (R-71),
/// the arm then reported only; once recorded, the arm fails above it, over `population`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmBound {
    /// The recorded bound, or `None` (JSON null) until it is recorded.
    pub value: Option<f64>,
    /// The calibration requirement that records it.
    #[serde(default)]
    pub requirement: String,
    /// The draws it is judged over.
    pub population: Population,
}

/// `gate.json` as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GateFile {
    gate: String,
    inputs: Vec<String>,
    #[serde(default)]
    threshold: Option<Threshold>,
    #[serde(default)]
    min_regions: Option<MinRegionsField>,
    #[serde(default)]
    randomise_bound: Option<ArmBound>,
    #[serde(default)]
    measurement: Option<Measurement>,
}

/// A `gate.json`: a gate with a threshold, or a measurement gate, which has none.
#[derive(Debug, Clone)]
pub enum GateSpec {
    /// A numerical gate.
    Threshold(GateConfig),
    /// A measurement gate.
    Measurement(MeasurementConfig),
}

/// A gate's configuration, read from `fixtures/gates/<gate>/gate.json` and checked against the requirements.
#[derive(Debug, Clone)]
pub struct GateConfig {
    /// The gate's name.
    pub gate: String,
    /// The input files, relative to the gate's directory, in the order they run.
    pub inputs: Vec<String>,
    /// The threshold.
    pub threshold: Threshold,
    /// The region minimum.
    pub min_regions: Minimum,
    /// The Randomise arm's bound, if `gate.json` names one (REQ-VAL-193).
    pub randomise_bound: Option<ArmBound>,
}

/// A requirement's kind in `docs/history/requirements.yaml`: `None` for a plain requirement, else its `kind:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    /// `calibration`, `definition`, or `None`.
    pub kind: Option<String>,
    /// Whether it is retired.
    pub retired: bool,
}

/// Looks `id` up in `requirements` (the text of `docs/history/requirements.yaml`).
pub fn find_requirement(requirements: &str, id: &str) -> Option<Requirement> {
    let mut lines = requirements.lines();
    lines.find(|line| line.strip_prefix("- id: ").map(str::trim) == Some(id))?;
    let mut found = Requirement {
        kind: None,
        retired: false,
    };
    for line in lines.take_while(|line| !line.starts_with("- ")) {
        if let Some(kind) = line.strip_prefix("  kind: ") {
            found.kind = Some(kind.trim().to_owned());
        }
        if line.starts_with("  retired:") {
            found.retired = true;
        }
    }
    Some(found)
}

/// Refuses `id` unless it is a live requirement, and, when `calibration`, a calibration requirement.
fn check_requirement(
    requirements: &str,
    what: &str,
    id: &str,
    calibration: bool,
) -> Result<(), String> {
    if id.trim().is_empty() {
        return Err(format!(
            "{what} names no requirement or calibration requirement; a numeric value needs one (R-71)"
        ));
    }
    let found = find_requirement(requirements, id).ok_or_else(|| {
        format!("{what} names {id}, which is not in docs/history/requirements.yaml")
    })?;
    if found.retired {
        return Err(format!(
            "{what} names {id}, which is retired and in no gate"
        ));
    }
    if calibration && found.kind.as_deref() != Some("calibration") {
        return Err(format!(
            "{what} names {id}, which is not a calibration requirement (R-71)"
        ));
    }
    Ok(())
}

impl GateSpec {
    /// Parses `text` (a `gate.json`), a measurement refused beside a threshold, and checks it against `requirements` (the
    /// text of `docs/history/requirements.yaml`).
    pub fn parse(text: &str, requirements: &str) -> Result<Self, String> {
        let mut file: GateFile =
            serde_json::from_str(text).map_err(|e| format!("gate.json: {e}"))?;
        let Some(measurement) = file.measurement.take() else {
            return GateConfig::from_file(file, requirements).map(GateSpec::Threshold);
        };
        if file.threshold.is_some() || file.min_regions.is_some() || file.randomise_bound.is_some()
        {
            return Err(
                "gate.json: a measurement names no threshold, region minimum or bound (R-649)"
                    .to_owned(),
            );
        }
        check_requirement(
            requirements,
            "gate.json: the measurement",
            &measurement.requirement,
            false,
        )?;
        if file.inputs.is_empty() {
            return Err("gate.json: no inputs".to_owned());
        }
        Ok(GateSpec::Measurement(MeasurementConfig {
            gate: file.gate,
            inputs: file.inputs,
            measurement,
        }))
    }
}

impl GateConfig {
    /// Parses `text` (a `gate.json`) and checks its threshold and region minimum against `requirements` (the text of
    /// `docs/history/requirements.yaml`). A measurement has neither, and is refused here.
    pub fn parse(text: &str, requirements: &str) -> Result<Self, String> {
        match GateSpec::parse(text, requirements)? {
            GateSpec::Threshold(config) => Ok(config),
            GateSpec::Measurement(m) => Err(format!(
                "gate.json: {} is a measurement and has no threshold (R-649)",
                m.gate
            )),
        }
    }

    /// `file` checked against `requirements`.
    fn from_file(file: GateFile, requirements: &str) -> Result<Self, String> {
        let threshold = file
            .threshold
            .ok_or("gate.json: missing field `threshold`")?;
        let m = file
            .min_regions
            .ok_or("gate.json: missing field `min_regions`")?;
        let t = &threshold;
        if !t.value.is_finite() {
            return Err(format!(
                "gate.json: the threshold {} is not finite",
                t.value
            ));
        }
        check_requirement(
            requirements,
            "gate.json: the threshold",
            &t.requirement,
            t.status == Status::Provisional,
        )?;
        if t.status == Status::Provisional && t.ruling.is_none() {
            return Err(format!(
                "gate.json: the provisional threshold names no ruling setting it, beside {}",
                t.requirement
            ));
        }
        check_requirement(
            requirements,
            "gate.json: the region minimum",
            &m.requirement,
            true,
        )?;
        let min_regions = match m.value {
            Some(value) => Minimum::Declared {
                value,
                requirement: m.requirement,
            },
            None => Minimum::NotCalibrated {
                requirement: m.requirement,
            },
        };
        if let Some(b) = &file.randomise_bound {
            // serde_json refuses a number out of f64's range, so a parsed value is finite.
            check_requirement(
                requirements,
                "gate.json: the Randomise arm's bound",
                &b.requirement,
                true,
            )?;
        }
        if file.inputs.is_empty() {
            return Err("gate.json: no inputs".to_owned());
        }
        Ok(Self {
            gate: file.gate,
            inputs: file.inputs,
            threshold,
            min_regions,
            randomise_bound: file.randomise_bound,
        })
    }
}

/// What an input is expected to give.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expected {
    /// A passing report.
    Pass,
    /// A failing report.
    Fail,
    /// A refusal.
    Refused,
}

/// Where a run's reports go: `$CARGO_TARGET_DIR/gates`, or `<root>/target/gates`.
pub fn out_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => std::env::current_dir()
            .unwrap_or_default()
            .join(dir)
            .join("gates"),
        None => root.join("target/gates"),
    }
}

/// The registered gate named `name`.
pub fn gate(name: &str) -> Result<&'static dyn Gate, String> {
    REGISTRY
        .iter()
        .copied()
        .find(|g| g.name() == name)
        .ok_or_else(|| {
            let names: Vec<&str> = REGISTRY.iter().map(|g| g.name()).collect();
            format!(
                "no gate `{name}`; the registered gates: {}",
                names.join(", ")
            )
        })
}

/// The registered measurement gate named `name`, if `name` is one.
fn measurement(name: &str) -> Option<&'static dyn MeasurementGate> {
    MEASUREMENTS.iter().copied().find(|g| g.name() == name)
}

/// Reads and checks `fixtures/gates/<gate>/gate.json` under `root`, a gate with a threshold.
pub fn config(root: &Path, gate: &str) -> Result<GateConfig, String> {
    match spec(root, gate)? {
        GateSpec::Threshold(config) => Ok(config),
        GateSpec::Measurement(_) => Err(format!(
            "{gate} is a measurement and has no threshold (R-649)"
        )),
    }
}

/// Reads and checks `fixtures/gates/<gate>/gate.json` under `root`.
pub fn spec(root: &Path, gate: &str) -> Result<GateSpec, String> {
    let path = root.join("fixtures/gates").join(gate).join("gate.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let requirements_path = root.join("docs/history/requirements.yaml");
    let requirements = std::fs::read_to_string(&requirements_path)
        .map_err(|e| format!("cannot read {}: {e}", requirements_path.display()))?;
    let spec =
        GateSpec::parse(&text, &requirements).map_err(|e| format!("{}: {e}", path.display()))?;
    let named = match &spec {
        GateSpec::Threshold(config) => &config.gate,
        GateSpec::Measurement(config) => &config.gate,
    };
    if named != gate {
        return Err(format!(
            "{} names gate `{named}`, not `{gate}`",
            path.display()
        ));
    }
    Ok(spec)
}

/// Reads an input file: its JSON, without `"expected"`, and that.
fn read_input(path: &Path) -> Result<(serde_json::Value, Expected), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let expected = value
        .as_object_mut()
        .and_then(|o| o.remove("expected"))
        .ok_or_else(|| {
            format!(
                "{}: no \"expected\" (pass, fail or refused)",
                path.display()
            )
        })?;
    let expected: Expected = serde_json::from_value(expected)
        .map_err(|e| format!("{}: \"expected\": {e}", path.display()))?;
    Ok((value, expected))
}

/// Runs the flags `args` of the gate `name` on the workspace at `root`: the replication scoring command's
/// ([`replication::command`]), a measurement gate's, or a gate's own ([`Gate::flags`]).
pub fn run_flags(root: &Path, name: &str, args: &[&str]) -> Result<(), String> {
    if name == replication::NAME {
        let text = replication::command(replication::TARGETS, root, &out_dir(root), args)?;
        println!("{text}");
        return Ok(());
    }
    if let Some(g) = measurement(name) {
        return g.flags(root, args);
    }
    REGISTRY
        .iter()
        .find(|g| g.name() == name)
        .ok_or_else(|| format!("gate `{name}` takes no flags: it is not a measurement gate"))?
        .flags(root, args)
}

/// Runs the measurement gate `g`'s control inputs under `root`: no GPU, and each report under `out`.
fn run_measurement(root: &Path, g: &dyn MeasurementGate, out: &Path) -> Result<(), String> {
    let name = g.name();
    let GateSpec::Measurement(config) = spec(root, name)? else {
        return Err(format!("{name}: its gate.json names no measurement"));
    };
    let dir = root.join("fixtures/gates").join(name);
    println!(
        "gate {name}: a measurement ({}, {}); its controls alone assert",
        config.measurement.requirement, config.measurement.ruling
    );
    let report_dir = out.join(name);
    std::fs::create_dir_all(&report_dir).map_err(|e| format!("{}: {e}", report_dir.display()))?;
    let mut wrong = Vec::new();
    for input in &config.inputs {
        let (value, expected) = read_input(&dir.join(input))?;
        let outcome = match g.control(&config, input, &value) {
            Ok(control) => {
                println!(
                    "gate {name}: {input}: {} (expected {}): {}",
                    control.verdict.word().to_uppercase(),
                    word(expected),
                    control.description
                );
                let path = report_dir.join(format!("{input}.md"));
                std::fs::write(&path, &control.markdown)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                match control.verdict {
                    Verdict::Pass => Expected::Pass,
                    Verdict::Fail => Expected::Fail,
                }
            }
            Err(reason) => {
                println!(
                    "gate {name}: {input}: REFUSED (expected {}): {reason}",
                    word(expected)
                );
                Expected::Refused
            }
        };
        if outcome != expected {
            wrong.push(format!(
                "{input} gave {}, expected {}",
                word(outcome),
                word(expected)
            ));
        }
    }
    if wrong.is_empty() {
        println!("gate {name}: every control gave its expected outcome");
        Ok(())
    } else {
        Err(format!("gate {name}: {}", wrong.join("; ")))
    }
}

/// Runs the gate `name` on each of its inputs under `root`, writing reports under `out`, and printing each outcome.
/// Fails naming each input whose outcome is not its expected one.
pub fn run(root: &Path, name: &str, out: &Path) -> Result<(), String> {
    if name == replication::NAME {
        return replication::command(replication::TARGETS, root, out, &[]).map(|_| ());
    }
    if let Some(g) = measurement(name) {
        return run_measurement(root, g, out);
    }
    let gate = gate(name)?;
    let config = config(root, name)?;
    let dir = root.join("fixtures/gates").join(name);
    println!("gate {name}: threshold {}", config.threshold.describe());
    let mut wrong = Vec::new();
    for input in &config.inputs {
        let (value, expected) = read_input(&dir.join(input))?;
        let outcome = match gate.run(&config, input, &value) {
            Ok(report) => {
                let (md, js) = report.write(out)?;
                println!(
                    "gate {name}: {input}: {} (expected {})",
                    report.verdict.word().to_uppercase(),
                    word(expected)
                );
                for line in report.negative_results.iter().chain(&report.scatter) {
                    println!("  {line}");
                }
                if let Some(regions) = &report.regions {
                    for line in regions.lines() {
                        println!("  {line}");
                    }
                    for flag in regions.flags() {
                        println!("  flagged: {flag}");
                    }
                }
                println!("  report: {} and {}", md.display(), js.display());
                match report.verdict {
                    Verdict::Pass => Expected::Pass,
                    Verdict::Fail => Expected::Fail,
                }
            }
            Err(reason) => {
                println!(
                    "gate {name}: {input}: REFUSED (expected {}): {reason}",
                    word(expected)
                );
                Expected::Refused
            }
        };
        if outcome != expected {
            wrong.push(format!(
                "{input} gave {}, expected {}",
                word(outcome),
                word(expected)
            ));
        }
    }
    if wrong.is_empty() {
        println!("gate {name}: every input gave its expected outcome");
        Ok(())
    } else {
        Err(format!("gate {name}: {}", wrong.join("; ")))
    }
}

fn word(expected: Expected) -> &'static str {
    match expected {
        Expected::Pass => "pass",
        Expected::Fail => "fail",
        Expected::Refused => "refused",
    }
}

/// Runs every registered gate, in order; fails naming each gate that failed.
pub fn run_all(root: &Path, out: &Path) -> Result<(), String> {
    let names = REGISTRY
        .iter()
        .map(|g| g.name())
        .chain(MEASUREMENTS.iter().map(|g| g.name()));
    let failed: Vec<String> = names.filter_map(|g| run(root, g, out).err()).collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Lists every registered gate with its threshold and inputs, running none; fails on a gate whose `gate.json` is
/// refused.
pub fn list(root: &Path) -> Result<(), String> {
    for g in REGISTRY {
        let config = config(root, g.name())?;
        println!(
            "gate {}: threshold {}; inputs: {}",
            g.name(),
            config.threshold.describe(),
            config.inputs.join(", ")
        );
    }
    for g in MEASUREMENTS {
        let GateSpec::Measurement(config) = spec(root, g.name())? else {
            return Err(format!("{}: its gate.json names no measurement", g.name()));
        };
        println!(
            "gate {}: measurement ({}, {}), no threshold; controls: {}",
            g.name(),
            config.measurement.requirement,
            config.measurement.ruling,
            config.inputs.join(", ")
        );
    }
    Ok(())
}
