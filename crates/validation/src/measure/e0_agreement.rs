//! The energy agreement (`cargo xtask gate e0-agreement`): the stored `E_0` of a produced sample against the descriptor's
//! `K_0 + V_0`, on the synthetic fixtures and a decoded survey, at f32 and f64.
//!
//! **The bound, written before any run.** `|E_0 − (K_0 + V_0)| ≤ 24u·(K_0 + |V_0|)`, `u` the precision's unit
//! roundoff. `E_0` is the monitor's `H` of the march's IC and `K_0 + V_0` the descriptor's: the same sum of the same
//! three kinetic and three pair terms in the precision, each formed with at most about 11 roundings relative to
//! `K_0 + |V_0|` (each kinetic term 4, each pair term 6, the sums 5). Their difference is at most twice that, 22u, taken
//! as 24u. The bound is derived, not calibrated: `--propose` reports the worst measured error beside it.
//!
//! A sample whose `E_0`, `K_0` or `V_0` is non-finite on its bits, tested before any arithmetic, is excluded and
//! counted; so is a `decode_failed` one. The descriptor stores no `E_0`: that is `SimState`'s, the descriptor's energy
//! derived at read.
//!
//! **The control** is a stored `E_0` of a state other than the descriptor's: the IC's momenta scaled by `kick`, which
//! the gate must fail (`fixtures/gates/e0-agreement/kicked.json`).

use std::path::Path;

use serde::Deserialize;

use kernel::chart::invariant::WarpReal;
use kernel::decode::descriptor::{describe, energy};
use kernel::decode::{self, Ic};
use kernel::detect::collision::CollisionRadius;
use kernel::driver::benettin::BenettinParams;
use kernel::driver::producer::produce;
use kernel::driver::substep::Quantise;
use kernel::driver::wrapper::{WrapperReal, WrapperUniforms};
use kernel::generated::links::{Defaults, LinkReal};
use kernel::occupant::yoshida4::Yoshida4;
use kernel::payload::{sd_state, FreeGroupWord, ICDescriptorOf, STATE_DECODE_FAILED};
use kernel::real::IeeeBits;
use kernel::regularisation::az::AzReal;

use crate::drift::{self, ic_at, sim_key, AsR};
use crate::gate::{MeasurementConfig, MeasurementControl, MeasurementGate, Verdict};
use crate::measure::benettin as orbits;

const NAME: &str = "e0-agreement";

/// The agreement bound, in units of the precision's roundoff times `K_0 + |V_0|`.
pub const BOUND_U: f64 = 24.0;

/// A precision the agreement is measured at.
pub trait E0Real:
    WrapperReal + LinkReal + IeeeBits + AzReal + Quantise + WarpReal + Into<f64>
where
    f64: AsR<Self>,
{
}

impl<T> E0Real for T
where
    T: WrapperReal + LinkReal + IeeeBits + AzReal + Quantise + WarpReal + Into<f64>,
    f64: AsR<T>,
{
}

/// One IC of a population: the IC, its descriptor, and the decoder's degeneracy where it is a decode's.
pub type Sample<R> = (Ic<R>, ICDescriptorOf<R>, Option<decode::Degenerate>);

/// What one population gave at one precision.
#[derive(Clone, Debug, PartialEq)]
pub struct Agreement {
    /// `"synthetic"` or `"survey"`.
    pub set: &'static str,
    /// `"f32"` or `"f64"`.
    pub precision: &'static str,
    /// Samples compared.
    pub checked: usize,
    /// Samples with a non-finite `E_0`, `K_0` or `V_0`, left out.
    pub excluded: usize,
    /// Samples that were `decode_failed`, left out.
    pub failed: usize,
    /// The worst `|E_0 − (K_0 + V_0)| / (u·(K_0 + |V_0|))`.
    pub worst_u: f64,
    /// The sample that gave it: its `E_0` and `K_0 + V_0`.
    pub worst_at: String,
}

impl Agreement {
    /// Folds one sample's error `err`, in units of `u`, into the worst. A NaN error never compares greater than the
    /// worst, so it would pass unseen: it is the infinite error.
    fn record(&mut self, err: f64, at: String) {
        if !err.is_finite() {
            self.worst_u = f64::INFINITY;
            self.worst_at = format!("a non-finite error at {at}");
        } else if err > self.worst_u {
            self.worst_u = err;
            self.worst_at = at;
        }
    }

    /// Whether the worst error is within [`BOUND_U`].
    pub fn holds(&self) -> bool {
        self.worst_u <= BOUND_U
    }

    /// One line: the population, precision, counts and worst error against the bound.
    pub fn line(&self) -> String {
        format!(
            "{} at {}: {} checked, worst {:.2}u of {BOUND_U}u; {} non-finite excluded, {} decode_failed",
            self.set, self.precision, self.checked, self.worst_u, self.excluded, self.failed
        )
    }
}

/// The survey's latent slice: `z = z₀ + u·q₁ + v·q₂` over a 24 × 24 grid of `(u, v)` in `[−1, 1]²`.
pub fn survey<R: E0Real>() -> Vec<Sample<R>>
where
    f64: AsR<R>,
{
    let z0 = [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.1];
    let q1 = [0.5, 0.0, 0.2, 0.0, 0.0, 0.1, 0.0, 0.3];
    let q2 = [0.0, 0.5, 0.0, -0.2, 0.1, 0.0, 0.2, 0.0];
    let n = 24;
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let (u, v) = (
                -1.0 + 2.0 * i as f64 / (n - 1) as f64,
                -1.0 + 2.0 * j as f64 / (n - 1) as f64,
            );
            let z: [R; 8] = core::array::from_fn(|k| (z0[k] + u * q1[k] + v * q2[k]).to_r());
            let d = decode::decode::<Defaults, R>(&decode::Latent::new(z));
            out.push((d.ic, d.descriptor, d.degenerate));
        }
    }
    out
}

/// Hand-built ICs with the descriptor `describe` gives them: Burrau's problem and the figure-eight. The producer test
/// in `engine/tests/producer.rs` runs the same check over its nine fixtures; the gate keeps these two so it needs no
/// engine test input.
pub fn synthetic<R: E0Real>() -> Vec<Sample<R>>
where
    f64: AsR<R>,
{
    [orbits::burrau().ic, drift::figure_eight().ic]
        .iter()
        .map(|ic| {
            let ic = ic_at::<R>(ic);
            (ic, describe(&ic), None)
        })
        .collect()
}

/// The stored `E_0` of `ic` at `R`: the producer at a one-step horizon (`E_0` is written before the loop).
fn stored_e0<R: E0Real>(ic: &Ic<R>, degenerate: Option<decode::Degenerate>) -> (u32, R)
where
    f64: AsR<R>,
{
    let key: WrapperUniforms<R> = WrapperUniforms {
        horizon_steps: 1,
        ..sim_key::<R>(1.0)
    };
    let mut words = [FreeGroupWord::default()];
    let s = produce::<Yoshida4, R, [FreeGroupWord]>(
        ic,
        degenerate,
        &key,
        CollisionRadius::none(),
        BenettinParams {
            delta_0: AsR::<R>::to_r(1e-5),
            n_renorm: 10,
        },
        0,
        &mut words[..],
        false,
    );
    (sd_state(s.packed_a), s.E_0)
}

/// The agreement of `samples` at `R`, whose unit roundoff is `u`, with the stored `E_0` taken from each IC's momenta
/// scaled by `kick` (1 for the real thing).
pub fn measure<R: E0Real>(
    set: &'static str,
    precision: &'static str,
    u: f64,
    samples: Vec<Sample<R>>,
    kick: f64,
) -> Agreement
where
    f64: AsR<R>,
{
    let mut a = Agreement {
        set,
        precision,
        checked: 0,
        excluded: 0,
        failed: 0,
        worst_u: 0.0,
        worst_at: String::new(),
    };
    for (ic, d, degenerate) in samples {
        let kicked = Ic {
            p: ic.p.map(|v| v.map(|x| x * kick.to_r())),
            ..ic
        };
        let (state, e_0) = stored_e0(&kicked, degenerate);
        if state == STATE_DECODE_FAILED {
            a.failed += 1;
            continue;
        }
        if e_0.non_finite_bits() || d.K_0.non_finite_bits() || d.V_0.non_finite_bits() {
            a.excluded += 1;
            continue;
        }
        let (e_0, k_0, v_0): (f64, f64, f64) = (e_0.into(), d.K_0.into(), d.V_0.into());
        let sum: f64 = energy(&d).into();
        let err = (e_0 - sum).abs() / ((k_0 + v_0.abs()) * u);
        a.checked += 1;
        a.record(err, format!("E_0 {e_0:e}, K_0 + V_0 {sum:e}"));
    }
    a
}

/// Both populations at both precisions, with the momenta of each IC scaled by `kick` for the stored `E_0` only.
pub fn measure_all(kick: f64) -> Vec<Agreement> {
    vec![
        measure::<f32>(
            "synthetic",
            "f32",
            f32::EPSILON as f64 / 2.0,
            synthetic(),
            kick,
        ),
        measure::<f32>("survey", "f32", f32::EPSILON as f64 / 2.0, survey(), kick),
        measure::<f64>("synthetic", "f64", f64::EPSILON / 2.0, synthetic(), kick),
        measure::<f64>("survey", "f64", f64::EPSILON / 2.0, survey(), kick),
    ]
}

/// The gate's control: the momenta's scale for the stored `E_0`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    description: String,
    kick: f64,
}

/// The `e0-agreement` measurement gate.
pub struct E0AgreementGate;

impl MeasurementGate for E0AgreementGate {
    fn name(&self) -> &'static str {
        NAME
    }

    fn control(
        &self,
        _config: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let control = Control::deserialize(fixture).map_err(|e| format!("{name}: {e}"))?;
        let rows = measure_all(control.kick);
        // A population nobody could compare proves nothing: the gate refuses it rather than passing it.
        if rows.iter().any(|a| a.checked == 0) {
            return Err(format!("{name}: a population has no sample to compare"));
        }
        let lines: Vec<String> = rows
            .iter()
            .map(|a| {
                format!(
                    "- {}: {}",
                    if a.holds() { "holds" } else { "fails" },
                    a.line()
                )
            })
            .collect();
        let verdict = if rows.iter().all(Agreement::holds) {
            Verdict::Pass
        } else {
            Verdict::Fail
        };
        Ok(MeasurementControl {
            markdown: format!(
                "# {NAME}: {name}\n\n{}\n\n{}\n",
                control.description,
                lines.join("\n")
            ),
            description: control.description,
            verdict,
        })
    }

    fn flags(&self, _root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--propose"] => {
                println!(
                    "{NAME}: |E_0 − (K_0 + V_0)| against the derived bound {BOUND_U}u·(K_0 + |V_0|); the bound is \
                     derived, not calibrated, so this reports the margin"
                );
                for a in measure_all(1.0) {
                    println!("{}", a.line());
                }
                Ok(())
            }
            _ => Err(format!(
                "gate {NAME}: unrecognised flags `{}`; usage: --propose",
                args.join(" ")
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::negative_control;

    /// Pass criterion, written before the run: every population at both precisions has at least one comparable sample,
    /// and its worst error is within [`BOUND_U`]; the bound is the derivation's 24u, not fitted to this run.
    fn check(kick: f64) {
        for a in measure_all(kick) {
            assert!(a.checked > 0, "{}: nothing compared", a.line());
            assert!(a.holds(), "{}: above {BOUND_U}u", a.line());
        }
    }

    /// Pass criterion, written before the run: a NaN error folded into the worst makes the agreement fail.
    fn check_nan(record: fn(&mut Agreement, f64, String)) {
        let mut a = Agreement {
            set: "synthetic",
            precision: "f64",
            checked: 1,
            excluded: 0,
            failed: 0,
            worst_u: 1.0,
            worst_at: String::new(),
        };
        record(&mut a, f64::NAN, "a sample".to_owned());
        assert!(!a.holds(), "a NaN error held: {}", a.line());
    }

    #[test]
    fn e0_gate_nan_error_fails() {
        check_nan(Agreement::record);
    }

    negative_control!(
        e0_gate_nan_error_fails,
        "a fold that skips a NaN error, as a plain greater-than does",
        expected = "a NaN error held",
        check_nan(|a, err, at| {
            if err > a.worst_u {
                a.worst_u = err;
                a.worst_at = at;
            }
        })
    );

    #[test]
    fn e0_gate_agreement() {
        check(1.0);
    }

    negative_control!(
        e0_gate_agreement,
        "an E_0 of the IC with its momenta scaled by 1.001",
        expected = "above 24u",
        check(1.001)
    );
}
