//! The `invariant-gradient` gate on the GPU (`validation::invariant_gradient`; TASK-M2-12, REQ-VAL-015), its kernel the
//! WGSL `cargo xtask build-kernel` writes; CI runs this file in the `gpu-kernel` job:
//! - `invariant_gradient_verdict`: the decode stage's `E₀` on both charts passes at a threshold just above its worst
//!   measure and fails just below it; the report gives the three measures, the tags compared and the
//!   infeasible count, 0.
//! - `invariant_gradient_fixtures`: the runner on `fixtures/gates/invariant-gradient/` gives every input its expected
//!   outcome: both charts pass at 256 eps, the perturbed construction fails (pitfalls §3).

use std::path::{Path, PathBuf};

use validation::decode_f32_eps::kernel_wgsl;
use validation::gate::{self, GateConfig, GateReport, Verdict};
use validation::invariant_gradient::{Frozen, Input, InvariantGradientGate, Which, NAME};
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The gate's configuration, its threshold set to `value`.
fn config(value: f64) -> GateConfig {
    let mut config = gate::config(&root(), NAME).expect("gate.json");
    config.threshold.value = value;
    config
}

fn input(chart: Which) -> Input {
    Input {
        description: "a test input".to_owned(),
        chart,
        frozen: vec![
            Frozen {
                z_cfg: [0.0, 0.0],
                z_mass: [0.0, 0.0],
            },
            Frozen {
                z_cfg: [0.3, -0.5],
                z_mass: [0.7, -0.4],
            },
        ],
        grid: 16,
        perturb: None,
    }
}

/// The report's worst measure, read back from its line.
fn worst(report: &GateReport) -> f64 {
    let line = report
        .scatter
        .iter()
        .find(|l| l.starts_with("E₀ against U + K(t)"))
        .expect("the measures' line");
    line.split(" eps")
        .filter_map(|part| part.rsplit(' ').next()?.parse::<f64>().ok())
        .fold(0.0, f64::max)
}

type Judge = fn(&GateConfig, &str, &Input, &str) -> Result<GateReport, String>;

fn check_verdict(judge: Judge) {
    let wgsl = kernel_wgsl(&root()).expect("the kernel's WGSL");
    for chart in [Which::LzE, Which::LzK] {
        let first = judge(&config(256.0), "x.json", &input(chart), &wgsl).expect("the judge");
        assert_eq!(first.verdict, Verdict::Pass, "{chart:?} fails at 256 eps");
        let max = worst(&first);
        assert!(
            max > 0.0,
            "{chart:?}: the worst measure is 0; the measure reads nothing"
        );
        // The report prints two decimals, so the bounds sit 1 % either side of the worst it prints.
        let at = judge(&config(max * 1.01), "x.json", &input(chart), &wgsl).expect("the judge");
        assert_eq!(
            at.verdict,
            Verdict::Pass,
            "{chart:?} fails just above its own worst"
        );
        let below = judge(&config(max * 0.99), "x.json", &input(chart), &wgsl).expect("the judge");
        assert_eq!(
            below.verdict,
            Verdict::Fail,
            "{chart:?} passes below its worst, {max}"
        );
        let text = first.negative_results.join("\n");
        for want in [
            "0 DEGENERATE tags differ",
            "infeasible pixels on the grids: 0 at f64, 0 natively at f32",
        ] {
            assert!(
                text.contains(want),
                "{chart:?}: the report lacks `{want}`: {text}"
            );
        }
    }
}

#[test]
fn invariant_gradient_verdict() {
    check_verdict(InvariantGradientGate::judge);
}

/// A judge that passes every input.
#[cfg(feature = "controls")]
fn always_pass(c: &GateConfig, n: &str, i: &Input, w: &str) -> Result<GateReport, String> {
    let mut r = InvariantGradientGate::judge(c, n, i, w)?;
    r.verdict = Verdict::Pass;
    Ok(r)
}

negative_control!(
    invariant_gradient_verdict,
    "a judge passing every input passes below the worst",
    expected = "passes below its worst",
    check_verdict(always_pass)
);

/// The runner on `root`'s `fixtures/gates/invariant-gradient/` gives every input its expected outcome.
fn check_fixtures(root: &Path) {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("invariant_gradient_gate");
    let result = gate::run(root, NAME, &out);
    assert!(
        result.is_ok(),
        "the gate's fixtures do not give their expected outcomes: {result:?}"
    );
}

#[test]
fn invariant_gradient_fixtures() {
    check_fixtures(&root());
}

negative_control!(
    invariant_gradient_fixtures,
    "the perturbed fixture expected to pass must fail the run",
    expected = "do not give their expected outcomes",
    {
        let copy = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("invariant_gradient_copy");
        let dir = copy.join("fixtures/gates").join(NAME);
        std::fs::create_dir_all(&dir).unwrap();
        for entry in std::fs::read_dir(root().join("fixtures/gates").join(NAME)).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
        }
        let perturbed = dir.join("perturbed.json");
        let text = std::fs::read_to_string(&perturbed)
            .unwrap()
            .replace(r#""expected": "fail""#, r#""expected": "pass""#);
        std::fs::write(&perturbed, text).unwrap();
        check_fixtures(&copy)
    }
);

/// The invariant chart's gradient view is a perfect axis-aligned gradient.
mod gradient_view {
    use std::path::PathBuf;

    use kernel::chart::invariant::Invariant;
    use kernel::chart::{InvariantLE, InvariantLK};
    use kernel::decode::descriptor;
    use kernel::generated::links::Defaults;
    use kernel::stage::decode::sample;
    use validation::negative_control;

    /// The gate's threshold in f32 `eps`, as the gate's own configuration states it.
    fn threshold() -> f64 {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/gates/invariant-gradient/gate.json");
        let text = std::fs::read_to_string(&root).expect("the gate's gate.json");
        let v: serde_json::Value = serde_json::from_str(&text).expect("gate.json is JSON");
        v["threshold"]["value"]
            .as_f64()
            .expect("a numeric threshold")
    }

    /// An f32 decode's `E₀` at `(s, t)` on the chart.
    type View = fn(&Invariant<f32>, f32, f32) -> f32;

    fn view_le(c: &Invariant<f32>, s: f32, t: f32) -> f32 {
        descriptor::energy(&sample::<_, Defaults, f32>(&InvariantLE(*c), s, t).descriptor)
    }

    fn view_lk(c: &Invariant<f32>, s: f32, t: f32) -> f32 {
        descriptor::energy(&sample::<_, Defaults, f32>(&InvariantLK(*c), s, t).descriptor)
    }

    /// The frozen configuration's `U` at f64, from the chart's own f32 parameters widened.
    fn u_pot(c: &Invariant<f32>) -> f64 {
        let wide = Invariant {
            z_cfg: c.z_cfg.map(f64::from),
            z_mass: c.z_mass.map(f64::from),
            k_max: f64::from(c.k_max),
            gamma_k: f64::from(c.gamma_k),
        };
        sample::<_, Defaults, f64>(&InvariantLE(wide), 0.5, 0.5)
            .descriptor
            .V_0
    }

    fn frozen() -> Vec<Invariant<f32>> {
        let k_max = validation::K_MAX.number() as f32;
        let gamma_k = validation::GAMMA_K.number() as f32;
        [
            ([0.0, 0.0], [0.0, 0.0]),
            ([0.9, -1.2], [0.4, 0.4]),
            ([-0.7, 0.2], [-1.3, 0.6]),
            ([2.2, 1.6], [1.0, -1.8]),
            ([-1.9, -0.6], [2.0, 2.0]),
        ]
        .into_iter()
        .map(|(z_cfg, z_mass)| Invariant {
            z_cfg,
            z_mass,
            k_max,
            gamma_k,
        })
        .collect()
    }

    const N: usize = 41;

    fn check_gradient(view: View, label: &str) {
        let limit = threshold();
        let eps = f64::from(f32::EPSILON);
        for c in frozen() {
            let u = u_pot(&c);
            let ctx = format!(
                "{label}: z_cfg = {:?}, z_mass = {:?}, U = {u}",
                c.z_cfg, c.z_mass
            );
            let mut previous_hi = f64::NEG_INFINITY;
            for j in 0..N {
                let t = j as f32 / (N - 1) as f32;
                let k = f64::from(c.k_max) * f64::from(t).powf(f64::from(c.gamma_k));
                let target = u + k;
                let scale = eps * target.abs().max(1.0);
                let row: Vec<f64> = (0..N)
                    .map(|i| f64::from(view(&c, i as f32 / (N - 1) as f32, t)))
                    .collect();
                let lo = row.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = row.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                for (i, e) in row.iter().enumerate() {
                    assert!(
                    (e - target).abs() <= limit * scale,
                    "E₀ is not U + K(t): {e} against {target} ({:.1} eps) at (i, j) = ({i}, {j}); {ctx}",
                    (e - target).abs() / scale
                );
                }
                assert!(
                    hi - lo <= limit * scale,
                    "E₀ is not constant along L_z: row {j} spreads {:.1} eps; {ctx}",
                    (hi - lo) / scale
                );
                assert!(
                previous_hi - lo <= limit * scale,
                "E₀ is not monotone along E: row {j}'s smallest is {:.1} eps below the row before's largest; {ctx}",
                (previous_hi - lo) / scale
            );
                previous_hi = hi;
            }
        }
    }

    #[test]
    fn qa_m212_gradient_view() {
        check_gradient(view_le, "(L_z, E)");
        check_gradient(view_lk, "(L_z, K)");
    }

    /// The construction asked for `K* + 10⁻³·L_z²/2` (the module's note).
    #[cfg(feature = "controls")]
    fn leaning(c: &Invariant<f32>, s: f32, t: f32) -> f32 {
        let w = c.targets(s, t);
        let mut blocks = kernel::chart::invariant::InvariantBlocks::<Defaults, f32>::new(
            w.lz,
            w.k + 1e-3 * w.lz * w.lz / 2.0,
        );
        let d = kernel::decode::decode_with(
            &mut blocks,
            &kernel::chart::Chart::map(&InvariantLE(*c), s, t).z,
        );
        descriptor::energy(&d.descriptor)
    }

    negative_control!(
        qa_m212_gradient_view,
        "A construction whose E₀ leans along L_z by 10⁻³·L_z²/2 fails the gradient view",
        expected = "E₀ is not",
        check_gradient(leaning, "leaning")
    );

    fn check_fixed(view: fn(&Invariant<f32>, f32, f32) -> (f32, f32)) {
        for c in frozen() {
            let (v_centre, _) = view(&c, 0.5, 0.5);
            for j in 0..N {
                for i in 0..N {
                    let (s, t) = (i as f32 / (N - 1) as f32, j as f32 / (N - 1) as f32);
                    let (v0, _) = view(&c, s, t);
                    assert!(
                    v0.to_bits() == v_centre.to_bits(),
                    "V₀ moves with the pixel: {v0} at ({s}, {t}) against {v_centre} at the centre; z = {:?}, {:?}",
                    c.z_cfg,
                    c.z_mass
                );
                }
            }
            let u = u_pot(&c);
            let (_, k0) = view(&c, 0.5, 0.0);
            let (_, k1) = view(&c, 0.5, 1.0);
            let k_max = f64::from(c.k_max);
            assert!(
                f64::from(k0) == 0.0,
                "the bottom row is not the rest start: K₀ = {k0}; U = {u}"
            );
            assert!(
                (f64::from(k1) - k_max).abs()
                    <= threshold() * f64::from(f32::EPSILON) * k_max.max(1.0),
                "the top row is not K_max: K₀ = {k1} against {k_max}; U = {u}"
            );
        }
    }

    fn v_k_le(c: &Invariant<f32>, s: f32, t: f32) -> (f32, f32) {
        let d = sample::<_, Defaults, f32>(&InvariantLE(*c), s, t).descriptor;
        (d.V_0, d.K_0)
    }

    fn v_k_lk(c: &Invariant<f32>, s: f32, t: f32) -> (f32, f32) {
        let d = sample::<_, Defaults, f32>(&InvariantLK(*c), s, t).descriptor;
        (d.V_0, d.K_0)
    }

    #[test]
    fn qa_m212_view_fixes_geometry_and_spans() {
        check_fixed(v_k_le);
        check_fixed(v_k_lk);
    }

    /// A chart whose configuration moves with `s`.
    #[cfg(feature = "controls")]
    fn moving(c: &Invariant<f32>, s: f32, t: f32) -> (f32, f32) {
        let moved = Invariant {
            z_cfg: [c.z_cfg[0] + s, c.z_cfg[1]],
            ..*c
        };
        v_k_le(&moved, s, t)
    }

    negative_control!(
        qa_m212_view_fixes_geometry_and_spans,
        "A chart whose configuration moves with the pixel does not fix geometry",
        expected = "V₀ moves with the pixel",
        check_fixed(moving)
    );
}
