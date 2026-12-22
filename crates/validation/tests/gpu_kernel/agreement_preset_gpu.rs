//! The agreement preset `|E(fragment-decode) − E₀|` (REQ-COL-006; R-133, R-297, R-436) on the GPU: the fragment's
//! generated decode against the kernel decode stage's descriptor, as the payload stores it.
//!
//! In validation, not render, since it reads the built kernel (`target/spirv/kernel.wgsl`) and runs in CI's `gpu-kernel`
//! job (`.config/nextest.toml`), which tests validation, xtask and engine.
//!
//! - `agreement_preset_healthy`: on every M2 chart, an 8 × 8 lattice whose descriptors the kernel decode stage wrote,
//!   every sample compared and within the tolerance, and `E₀` the f32 sum of the stored `K₀ + V₀`, bit for bit. Control:
//!   a dispatch scramble, each descriptor written nine samples on, disagrees.
//! - `agreement_preset_twin`: the preset's colour against its CPU twin (`agreement::colour`) on a lattice with non-finite
//!   stored operands (`V₀ = ±∞`, `K₀ = NaN`, each by its bits), one stored `K₀` moved far off, and stored operands
//!   planted along both ramps. A view returning its own ratio and colour, so both from one pipeline, holds the ramp;
//!   the preset's own draw, another pipeline than the words view's, is held within what the two may round apart. Don't
//!   compare the two pipelines' colours more tightly: DX12 rounds `E` an ulp apart between them. Controls: a twin that
//!   compares the non-finite samples instead of hatching them, a slope 3 % low, the next sample's ratio in either.
//! - `agreement_preset_stage_into_places`: `Scene::stage_into` writes sample `q`'s descriptor at sample
//!   `(q + shift) mod count`. Control: the placement read with another shift.
//! - `agreement_preset_gate_runs`: the `decode-agreement` gate through its trait on 4 × 4 lattices: healthy passes,
//!   a poisoned `V₀` is hatched and the input passes, a scramble fails, an input without its fields is refused.
//!   Control: the scramble expected to pass.
//! - `agreement_preset_permitted_stores`: the f64 store unscrambled and the stage store scrambled each run on the GPU;
//!   an f64 store with a scramble is refused (`decode_agreement_f64_scramble`). Control: the f64 store given a shift.
//! - `agreement_preset_operands`: the operand view (`agreement::operands`, `Scene::agreement_operands`) reads the
//!   decode the preset draws, on every M2 chart's 8 × 8 lattice with a stored `V₀ = −∞` and `K₀ = NaN`: the preset's
//!   validity is `operands_finite` of the stored `K₀`, `V₀` and the view's `K`, `V`, `m`, `r`; its `E` is the view's
//!   `K + V`; its ratio is the view's `(m, r)`'s. A scene of tiles wider than a pixel is refused. Control: the operand
//!   words read one sample on.

use std::path::{Path, PathBuf};

use render::presets::{agreement, DecodeChart};
use validation::decode_agreement::DecodeAgreementGate;
use validation::decode_preset::Scene;
use validation::gate::report::Verdict;
use validation::gpu::GpuHarness;
use validation::negative_control;

fn wgsl() -> String {
    let root: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    validation::decode_f32_eps::kernel_wgsl(&root).unwrap_or_else(|e| panic!("{e}"))
}

/// Every chart's lattice, descriptors written `shift` samples on: each sample compared, within the tolerance.
fn check_healthy(shift: u32) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let wgsl = wgsl();
    for chart in DecodeChart::ALL {
        let mut scene = Scene::lattice(chart, [8, 8], 3).unwrap();
        scene
            .stage_into(gpu.device(), gpu.queue(), &wgsl, shift)
            .unwrap();
        let words = scene.agreement(gpu.device(), gpu.queue()).unwrap();
        for (i, w) in (0u32..).zip(&words) {
            assert_eq!(w[1], 1, "{chart:?} sample {i}: not compared");
            let ratio = f32::from_bits(w[0]);
            assert!(
                ratio <= 1.0,
                "{chart:?} sample {i}: the fragment decode disagrees with the stage's, ratio {ratio}"
            );
            let stored = *scene.set.ic(i);
            assert_eq!(
                w[3],
                (stored.K_0 + stored.V_0).to_bits(),
                "{chart:?} sample {i}: E₀ is not the stored K₀ + V₀"
            );
        }
    }
}

#[test]
fn agreement_preset_healthy() {
    check_healthy(0);
}

negative_control!(
    agreement_preset_healthy,
    "a dispatch scramble must show as disagreement",
    expected = "disagrees with the stage's",
    check_healthy(9)
);

/// The size of a planted sample's stored `K₀` and `−V₀`: large enough that the decode's own tolerance, under `10⁻³` in `E`,
/// is nothing beside the comparison's, `2·64·eps·2²⁴ = 256`.
const PLANTED_SIZE: f32 = 16_777_216.0;

/// The planted samples' `E₀`, taken in turn; each even, so `K₀ = 2²⁴ + E₀` is exact. Against a tolerance of 256 and a
/// fragment `E` between 0 and 77, the first four give ratios from 0.07 to 0.88, the rest over 1.2.
const PLANTED_E0: [f32; 7] = [96.0, 144.0, 192.0, 224.0, 384.0, 2048.0, 65536.0];

/// A comparison's own f32 arithmetic, from a ratio to its colour.
const COLOUR_EPS: f64 = 1e-5;

/// What a control breaks in [`check_twin`].
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The twin compares the non-finite samples instead of hatching them.
    Hatch,
    /// The shader's green ramp has a slope 3 % low.
    Slope,
    /// The twin of the view that returns its own ratio takes the next sample's.
    Neighbour,
    /// The twin of the preset's own draw takes the next sample's ratio.
    DrawnNeighbour,
}

/// The preset's WGSL with a view returning, from one `Agreement`, its ratio's bits (`INVALID` where not compared) and
/// its colour's: one pipeline, so the ramp is held at the ratio it was drawn from.
fn ratio_and_colour(fault: Fault) -> String {
    const RAMP: &str = "0.15 + 0.35 * a.ratio";
    let text = agreement::preset().view().to_owned();
    let mut prelude = text[..text.rfind("fn view(").expect("the preset has a view")].to_owned();
    assert!(prelude.contains(RAMP), "the preset's WGSL has no {RAMP}");
    if fault == Fault::Slope {
        prelude = prelude.replace(RAMP, "0.15 + 0.3395 * a.ratio");
    }
    format!(
        "{prelude}
fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{
    let a = agreement_at(rc, l);
    let c = agreement_colour(a, vec2<f32>(l.screen.pixel) + vec2<f32>(0.5));
    return vec4<u32>(select({INVALID}u, bitcast<u32>(a.ratio), a.valid), bitcast<vec3<u32>>(c));
}}
"
    )
}

/// The ratio word of a sample that is not compared: a NaN's bits.
const INVALID: u32 = 0x7fc0_0000;

/// The spacing of f32 above `x`.
fn ulp(x: f64) -> f64 {
    let x = (x as f32).abs();
    f64::from(x.next_up()) - f64::from(x)
}

/// The preset's tolerance on `|E − E₀|` for the stored `(K₀, V₀)`, with the decode `own`'s conditioning term.
fn tolerance(stored: [f32; 2], own: &kernel::stage::decode::DecodeOut<f32>) -> f64 {
    let [k, v] = stored.map(|x| f64::from(x).abs().max(1.0));
    f64::from(agreement::FACTOR)
        * f64::from(f32::EPSILON)
        * (k + v + agreement::conditioning(own.ic.m, own.ic.r))
}

/// How far two pipelines' ratios of one sample may lie apart. The words view and the preset's own are compiled apart,
/// and may round and order their sums differently. Each does three additions, `K + V`, `K₀ + V₀` and their difference;
/// with `K₀` and `V₀` of opposite signs, in any order no partial sum passes `P = max(|K₀|, |V₀|) + |K| + |V|`, so each
/// is within `½ulp(P)`, `3·ulp(P)` over both pipelines. Their decodes of `(K, V)` are each within the preset's tolerance at the decode's own scale.
///
/// A sample whose stored operands are its own decode's gets over 2 from the second term, no bound at all: only its
/// class, green, is checked across pipelines. The planted samples get 0.024, the moved one under 2 in 40 000.
fn pipelines_apart(stored: [f32; 2], own: &kernel::stage::decode::DecodeOut<f32>) -> f64 {
    let d = &own.descriptor;
    let [k, v, k_0, v_0] = [d.K_0, d.V_0, stored[0], stored[1]].map(|x| f64::from(x).abs());
    (3.0 * ulp(k_0.max(v_0) + k + v) + 2.0 * tolerance([d.K_0, d.V_0], own))
        / tolerance(stored, own)
}

/// How far the colour moves when the ratio `r` moves by `gap` on its side of 1: the green ramp's slope 0.35, the red's
/// `0.5/(16·ln 2·r)` at its steepest.
fn colour_apart(r: f64, gap: f64) -> f64 {
    if r <= 1.0 {
        0.35 * gap
    } else {
        0.5 / (16.0 * std::f64::consts::LN_2) * gap / (r - gap).max(1.0)
    }
}

/// The preset's colour against its CPU twin. The ramp is held at the ratio the same pipeline returns, within
/// [`COLOUR_EPS`]; the preset's own draw at the words view's ratio, within [`pipelines_apart`].
fn check_twin(fault: Fault) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let mut scene = Scene::lattice(DecodeChart::Latent, [8, 8], 3).unwrap();
    let outs = scene
        .stage_into(gpu.device(), gpu.queue(), &wgsl(), 0)
        .unwrap();
    let poisoned = [3u32, 20, 41];
    let moved = 50u32;
    // The odd samples but the poisoned ones: a backend whose fragment decode is the stage's bit for bit draws every
    // other compared sample at ratio 0, where no slope shows.
    let planted = |q: u32| {
        (q % 2 == 1 && !poisoned.contains(&q))
            .then(|| PLANTED_E0[(q / 2) as usize % PLANTED_E0.len()])
    };
    for q in 0..64 {
        if let Some(e_0) = planted(q) {
            let d = scene.set.ic(q);
            d.K_0 = PLANTED_SIZE + e_0;
            d.V_0 = -PLANTED_SIZE;
        }
    }
    scene.set.ic(3).V_0 = f32::NEG_INFINITY;
    scene.set.ic(20).V_0 = f32::INFINITY;
    scene.set.ic(41).K_0 = f32::NAN;
    scene.set.ic(moved).K_0 += 1.0;

    let words = scene.agreement(gpu.device(), gpu.queue()).unwrap();
    let paired = scene
        .draw_view(
            gpu.device(),
            gpu.queue(),
            &ratio_and_colour(fault),
            render::bind::ViewOutput::Words,
        )
        .unwrap();
    let drawn = scene
        .draw(gpu.device(), gpu.queue(), &agreement::preset())
        .unwrap();
    let grid = scene.context.grid;
    let (width, height) = scene.size();
    let pixels: Vec<(u32, u32, u32)> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| (x, y, grid.cell(x, y).quad))
        .collect();
    let mut paired_ratio = vec![None; pixels.len()];
    for &(x, y, q) in &pixels {
        let w = paired.words(x, y)[0];
        paired_ratio[q as usize] = (w != INVALID).then(|| f64::from(f32::from_bits(w)));
    }
    let word_ratio: Vec<Option<f64>> = words
        .iter()
        .map(|w| (w[1] != 0).then(|| f64::from(f32::from_bits(w[0]))))
        .collect();
    // The ratio the twin is given for sample `q`; the next sample's under the fault `neighbour`.
    let given = |ratios: &[Option<f64>], q: u32, neighbour: Fault| {
        let at = (q + u32::from(fault == neighbour)) as usize % ratios.len();
        match ratios[at] {
            None if fault == Fault::Hatch => Some(0.0),
            r => r,
        }
    };

    let mut wrong = Vec::new();
    let mut steps = Vec::new();
    for &(x, y, q) in &pixels {
        let w = words[q as usize];
        let stored = *scene.set.ic(q);
        let own = &outs[q as usize];
        // The twin's ratio from the same operands: the fragment's E (`K + V`, written whole) and the stored K₀, V₀,
        // with the decode stage's (m, r) at the sample's point for the fragment's own, which the words don't carry.
        let twin = agreement::ratio(
            0.0,
            f32::from_bits(w[2]),
            stored.K_0,
            stored.V_0,
            own.ic.m,
            own.ic.r,
        );
        for ratio in [word_ratio[q as usize], paired_ratio[q as usize]] {
            assert_eq!(
                ratio.is_none(),
                poisoned.contains(&q),
                "sample {q}: hatched where its operands are finite, or compared where one is not"
            );
            if let Some(r) = ratio {
                assert_eq!(
                    r > 1.0,
                    q == moved || planted(q).is_some_and(|e_0| e_0 > 256.0),
                    "sample {q}: the ratio {r} is on the wrong side of 1"
                );
            }
        }
        assert_eq!(
            twin.is_some(),
            word_ratio[q as usize].is_some(),
            "pixel ({x}, {y}): the twin and the GPU differ on whether the operands are finite"
        );
        if let (Some(t), Some(g)) = (twin, word_ratio[q as usize]) {
            // E₀ summed at f32 on the GPU and at f64 by the twin: at most half an ulp of E₀ apart, under one eps
            // of the scale, 1/FACTOR of the tolerance; the scale's conditioning term from the stage's (m, r), a few
            // ulps from the fragment's, within 10⁻⁵ of the ratio.
            assert!(
                (t - g).abs() <= 1.0 / f64::from(agreement::FACTOR) + 1e-5 * t,
                "sample {q}: the twin's ratio {t} is not the GPU's {g}"
            );
        }

        let centre = [f64::from(x) + 0.5, f64::from(y) + 0.5];
        let hatch = poisoned.contains(&q);
        let p = paired.words(x, y);
        let got = [p[1], p[2], p[3]].map(|b| f64::from(f32::from_bits(b)));
        let ratio = given(&paired_ratio, q, Fault::Neighbour);
        let want = agreement::colour(ratio, centre);
        let near = (0..3).all(|k| (got[k] - want[k]).abs() <= COLOUR_EPS);
        if !near {
            wrong.push(format!(
                "pixel ({x}, {y}) sample {q}: {got:?} at the view's own ratio {ratio:?}, the twin's {want:?}: {}",
                if hatch { "the hatch or the ramp differs" } else { "the ramp is not the twin's" }
            ));
        }

        let d = drawn.words(x, y);
        let got = [d[0], d[1], d[2]].map(|b| f64::from(f32::from_bits(b)));
        let ratio = given(&word_ratio, q, Fault::DrawnNeighbour);
        let want = agreement::colour(ratio, centre);
        let gap = pipelines_apart([stored.K_0, stored.V_0], own);
        // The channel the ratio moves; the others are 0 on both ramps, and the hatch does not depend on the ratio.
        let (moving, apart) = match ratio {
            None => (3, 0.0),
            Some(r) if r <= 1.0 => (1, colour_apart(r, gap)),
            Some(r) => (0, colour_apart(r, gap)),
        };
        let near = (0..3).all(|k| {
            (got[k] - want[k]).abs() <= COLOUR_EPS + if k == moving { apart } else { 0.0 }
        });
        let on_ramp = moving != 1 || (0.15 - 1e-6..=0.5 + 1e-6).contains(&got[1]);
        if !near || !on_ramp {
            wrong.push(format!(
                "pixel ({x}, {y}) sample {q}: the preset draws {got:?}, the twin's {want:?} at the words' ratio \
                 {ratio:?}, {apart:e} allowed: {}",
                if hatch { "the hatch or the ramp differs" } else { "the preset's own draw differs" }
            ));
        }
        if let (Some(r), None, 1) = (word_ratio[q as usize], planted(q), moving) {
            let step =
                ulp(f64::from(f32::from_bits(w[2]))) / tolerance([stored.K_0, stored.V_0], own);
            let moved_by = ((got[1] - 0.15) / 0.35 - r) / step;
            if moved_by.abs() > 0.01 {
                steps.push(format!("sample {q}: {moved_by:.3}"));
            }
        }
    }
    println!(
        "the preset's draw less the words view, in ulps of E, where not 0: [{}]",
        steps.join(", ")
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn agreement_preset_twin() {
    check_twin(Fault::None);
}

negative_control!(
    agreement_preset_twin,
    "a twin that compares non-finite operands instead of hatching them must differ",
    expected = "the hatch or the ramp differs",
    check_twin(Fault::Hatch)
);

#[cfg(feature = "controls")]
mod agreement_preset_twin_slope {
    use super::*;

    negative_control!(
        agreement_preset_twin,
        "a ramp with a slope 3 % low must differ from the twin's at the view's own ratio",
        expected = "the ramp is not the twin's",
        check_twin(Fault::Slope)
    );
}

#[cfg(feature = "controls")]
mod agreement_preset_twin_neighbour {
    use super::*;

    negative_control!(
        agreement_preset_twin,
        "the next sample's ratio must not give this sample's colour",
        expected = "the ramp is not the twin's",
        check_twin(Fault::Neighbour)
    );
}

#[cfg(feature = "controls")]
mod agreement_preset_twin_drawn_neighbour {
    use super::*;

    negative_control!(
        agreement_preset_twin,
        "the next sample's ratio must not give the colour the preset draws, in the bound between two pipelines",
        expected = "the preset's own draw differs",
        check_twin(Fault::DrawnNeighbour)
    );
}

/// The decode stage's descriptors land where `stage_into` says: sample `q`'s at `(q + shift) mod count`; `claimed` is
/// the shift the placement is checked against (the control gives another).
fn check_placement(shift: u32, claimed: u32) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let mut scene = Scene::lattice(DecodeChart::ShapeSphere, [3, 2], 2).unwrap();
    let outs = scene
        .stage_into(gpu.device(), gpu.queue(), &wgsl(), shift)
        .unwrap();
    assert_eq!(outs.len(), 6);
    for (q, o) in (0u32..).zip(&outs) {
        let at = (q + claimed) % 6;
        assert_eq!(
            *scene.set.ic(at),
            o.descriptor,
            "sample {q}'s descriptor is not at sample {at}"
        );
    }
}

#[test]
fn agreement_preset_stage_into_places() {
    check_placement(4, 4);
}

negative_control!(
    agreement_preset_stage_into_places,
    "a placement read with another shift must be found",
    expected = "descriptor is not at sample",
    check_placement(4, 2)
);

/// The gate through its trait on small inputs: a healthy lattice passes, a scramble fails, a poisoned sample is hatched;
/// `scrambled` is the verdict the scramble is expected to give (the control expects a pass).
fn check_gate(scrambled: Verdict) {
    use validation::gate::Gate;
    let root: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config = validation::gate::config(&root, "decode-agreement").unwrap();
    let gate = DecodeAgreementGate;
    assert_eq!(gate.name(), "decode-agreement");
    let run = |json: serde_json::Value| gate.run(&config, "t.json", &json).unwrap();
    let healthy = run(serde_json::json!({"description": "h", "side": [4, 4], "depth": 2}));
    assert_eq!(
        healthy.verdict,
        Verdict::Pass,
        "{:?}",
        healthy.negative_results
    );
    assert_eq!(healthy.gate, "decode-agreement");
    assert_eq!(healthy.negative_results.len(), DecodeChart::ALL.len());
    let poisoned =
        run(serde_json::json!({"description": "p", "side": [4, 4], "depth": 2, "poison": [5]}));
    assert_eq!(
        poisoned.verdict,
        Verdict::Pass,
        "{:?}",
        poisoned.negative_results
    );
    assert!(
        poisoned.negative_results[0].ends_with("0 with the hatch misplaced; 1 hatched"),
        "{:?}",
        poisoned.negative_results
    );
    assert!(poisoned
        .negative_results
        .iter()
        .any(|l| l.contains("samples [5]")));
    let scramble =
        run(serde_json::json!({"description": "s", "side": [4, 4], "depth": 2, "shift": 5}));
    assert_eq!(scramble.verdict, scrambled, "the scramble's verdict");
    assert!(scramble
        .negative_results
        .iter()
        .any(|l| l.contains("5 samples on")));
    let refused = gate.run(&config, "t.json", &serde_json::json!({"side": [4, 4]}));
    assert!(refused.unwrap_err().starts_with("refused: "));
}

#[test]
fn agreement_preset_gate_runs() {
    check_gate(Verdict::Fail);
}

negative_control!(
    agreement_preset_gate_runs,
    "a scramble taken for a pass must be found",
    expected = "the scramble's verdict",
    check_gate(Verdict::Pass)
);

/// One conditioning case: the masses and positions, as f32.
type Case = ([f32; 3], [[f32; 2]; 3]);

/// The conditioning cases: ordinary configurations, a zero separation (the pole), a pair under the floor, positions all
/// at the origin, at `2⁻⁸` and at `2⁶⁰` (under colour_composition §6's `2⁶²`), a pair at `w < 1` between `eps·w` and
/// `eps` apart (where the floor is `eps·w`, not `eps`), positions under the floor's `δ`, a zero mass, and a non-finite
/// mass or position in each place.
fn conditioning_cases() -> Vec<(Case, bool)> {
    let third = 1.0f32 / 3.0;
    let tri = [[0.9f32, 0.1], [-0.4, 0.7], [-0.5, -0.8]];
    let mut out = vec![
        (([third; 3], tri), true),
        (
            ([0.5, 0.3, 0.2], [[1.0, 0.0], [-1.0, 0.25], [0.0, -0.75]]),
            true,
        ),
        (([third; 3], [[0.5, 0.5], [0.5, 0.5], [-1.0, -1.0]]), true),
        (
            ([third; 3], [[0.5, 0.5], [0.5 + 1e-9, 0.5], [-1.0, -1.0]]),
            true,
        ),
        (([third; 3], [[0.0, 0.0]; 3]), true),
        (
            (
                [third; 3],
                [
                    [0.003_906_25, 0.0],
                    [0.003_906_25, 1e-12],
                    [-0.007_812_5, 0.0],
                ],
            ),
            true,
        ),
        (
            (
                [0.5, 0.5, 0.0],
                [
                    [1.1529215e18, 0.0],
                    [1.1529215e18, 1.0],
                    [-1.1529215e18, 0.0],
                ],
            ),
            true,
        ),
        (
            ([0.5, 0.5, 0.0], [[0.7, 0.0], [-0.7, 0.0], [0.7, 0.0]]),
            true,
        ),
        (
            (
                [third; 3],
                [
                    [0.003_906_25, 0.0],
                    [0.003_906_25, 4e-9],
                    [-0.007_812_5, 0.0],
                ],
            ),
            true,
        ),
        (
            ([third; 3], [[1e-12, 0.0], [1e-12, 1e-13], [-2e-12, 0.0]]),
            true,
        ),
    ];
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        for k in 0..3 {
            let mut m = [third; 3];
            m[k] = bad;
            out.push(((m, tri), false));
        }
        for k in 0..6 {
            let mut r = tri;
            r[k / 2][k % 2] = bad;
            out.push((([third; 3], r), false));
        }
    }
    out
}

/// A view returning, per pixel (its column the case), `agreement_conditioning`'s bits, `agreement_finite_mr`, and
/// `agreement_of`'s valid word and ratio over a FragDecode of the case's `(m, r)` with `K = 0.25`, `V = −0.5` against
/// `K₀ = 0.25`, `V₀ = −0.5 + 2⁻²⁰`.
fn conditioning_view(cases: &[(Case, bool)]) -> String {
    let lit = |x: f32| format!("bitcast<f32>({}u)", x.to_bits());
    let mut arms = String::new();
    for (i, ((m, r), _)) in cases.iter().enumerate() {
        arms.push_str(&format!(
            "        case {i}u: {{ d.m = vec3<f32>({}, {}, {}); d.r[0] = vec2<f32>({}, {}); \
             d.r[1] = vec2<f32>({}, {}); d.r[2] = vec2<f32>({}, {}); }}\n",
            lit(m[0]),
            lit(m[1]),
            lit(m[2]),
            lit(r[0][0]),
            lit(r[0][1]),
            lit(r[1][0]),
            lit(r[1][1]),
            lit(r[2][0]),
            lit(r[2][1])
        ));
    }
    format!(
        "fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{\n    var d: FragDecode;\n    \
         switch (u32(l.screen.pixel.x)) {{\n{arms}        default: {{}}\n    }}\n    \
         d.d.K_0 = {k}u;\n    d.d.V_0 = {v}u;\n    \
         let a = agreement_of(d, {k}u, {v0}u);\n    \
         let ok = agreement_finite_mr(d.m, d.r);\n    \
         let c = select(0.0, agreement_conditioning(d.m, d.r), ok);\n    \
         return vec4<u32>(bitcast<u32>(c), select(0u, 1u, ok), select(0u, 1u, a.valid), bitcast<u32>(a.ratio));\n}}\n",
        k = 0.25f32.to_bits(),
        v = (-0.5f32).to_bits(),
        v0 = (-0.5f32 + 2f32.powi(-20)).to_bits(),
    )
}

/// The WGSL conditioning term and `agreement_of` against their CPU twins, case by case: the term within 10⁻⁵ of the
/// twin's and finite wherever `(m, r)` is, the validity `(m, r)`'s finiteness by its bits, and the ratio the twin's;
/// `twin` is the CPU twin the GPU is held to (the control gives one that drops the floor).
fn check_conditioning(twin: fn([f32; 3], [[f32; 2]; 3]) -> f64) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let cases = conditioning_cases();
    let n = cases.len() as u32;
    let scene = Scene::lattice(DecodeChart::Latent, [n, 1], 8).unwrap();
    let words = agreement::words();
    let text = words.view();
    let prelude = &text[..text.rfind("fn view(").expect("the words preset has a view")];
    let image = scene
        .draw_view(
            gpu.device(),
            gpu.queue(),
            &format!("{prelude}{}", conditioning_view(&cases)),
            render::bind::ViewOutput::Words,
        )
        .unwrap();
    for (i, ((m, r), finite)) in cases.iter().enumerate() {
        let w = image.words(i as u32, 0);
        assert_eq!(
            w[1] != 0,
            *finite,
            "case {i}: (m, r)'s finiteness read wrong"
        );
        assert_eq!(
            w[2] != 0,
            *finite,
            "case {i}: agreement_of's validity is not (m, r)'s"
        );
        if !finite {
            continue;
        }
        let got = f32::from_bits(w[0]);
        assert!(
            got.is_finite() && got >= 0.0,
            "case {i}: the term {got} is not finite"
        );
        let want = twin(*m, *r);
        // Relative to the twin's, or exactly 0 with it; a non-finite twin never matches (its quotient is NaN).
        let close = if want == 0.0 {
            got == 0.0
        } else {
            ((f64::from(got) - want) / want).abs() <= 1e-5
        };
        assert!(
            close,
            "case {i}: the WGSL term {got} is not the twin's {want}"
        );
        let ratio = agreement::ratio(0.25, -0.5, 0.25, -0.5 + 2f32.powi(-20), *m, *r).unwrap();
        let g = f64::from(f32::from_bits(w[3]));
        assert!(
            (g - ratio).abs() <= 1e-5 * ratio,
            "case {i}: agreement_of's ratio {g} is not the twin's {ratio}"
        );
    }
}

#[test]
fn agreement_preset_conditioning() {
    check_conditioning(agreement::conditioning);
}

/// The conditioning term without its floor, `Σ mᵢmⱼ·wᵢⱼ/‖rᵢ − rⱼ‖∞²`: infinite at the pole.
#[cfg(feature = "controls")]
fn unfloored(m: [f32; 3], r: [[f32; 2]; 3]) -> f64 {
    let n = |v: [f64; 2]| v[0].abs().max(v[1].abs());
    let r = r.map(|p| p.map(f64::from));
    let pair = |i: usize, j: usize| {
        let w = n(r[i]) + n(r[j]);
        let s = n([r[i][0] - r[j][0], r[i][1] - r[j][1]]);
        f64::from(m[i]) * f64::from(m[j]) * w / (s * s)
    };
    pair(0, 1) + pair(0, 2) + pair(1, 2)
}

negative_control!(
    agreement_preset_conditioning,
    "a twin without the separation's floor must differ at the pole",
    expected = "is not the twin's",
    check_conditioning(unfloored)
);

/// The gate through its trait on a collision window against the exact value (`"stored": "f64"`): `shape_sphere`'s
/// binary collision at `u = 0.844518` on its equator, 4 × 4 cells at depths 13 and 19, passes by the conditioned scale
/// and fails by the per-operand one, on every backend; `form` is the form expected to fail (the control expects the
/// conditioned one to).
fn check_window_gate(form: &str) {
    use validation::gate::Gate;
    let root: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config = validation::gate::config(&root, "decode-agreement").unwrap();
    let window = serde_json::json!([{"chart": "shape_sphere", "centre": [0.844518, 0.5], "depths": [13, 19]}]);
    let verdict = |f: &str| {
        let input = serde_json::json!({"description": "w", "side": [4, 4], "stored": "f64", "windows": window, "form": f});
        DecodeAgreementGate.run(&config, "w.json", &input).unwrap()
    };
    let failing = verdict(form);
    assert_eq!(
        failing.verdict,
        Verdict::Fail,
        "the {form} form passes beside the collision: {:?}",
        failing.scatter
    );
    let other = if form == "per_operand" {
        "conditioned"
    } else {
        "per_operand"
    };
    let passing = verdict(other);
    assert_eq!(
        passing.verdict,
        Verdict::Pass,
        "{:?}",
        passing.negative_results
    );
    assert!(
        passing.scatter.iter().any(
            |l| l.starts_with("window 0, shape_sphere at (0.844518, 0.5)")
                && l.contains("by depth: 13: ")
        ),
        "{:?}",
        passing.scatter
    );
}

#[test]
fn agreement_preset_window_gate() {
    check_window_gate("per_operand");
}

negative_control!(
    agreement_preset_window_gate,
    "the conditioned form failing beside the collision must be found",
    expected = "form passes beside the collision",
    check_window_gate("conditioned")
);

/// `measure` reads the store the input names: each sample's per-operand scale is formed from the decode stage's `K₀`
/// and `V₀` under `"stored": "stage"` and from the f64 decode's under `"f64"`, and the two differ beside the collision;
/// `swap` names the stores the other way round (the control).
fn check_measure_store(swap: bool) {
    use validation::decode_agreement::{measure, runs, store_exact, Input};
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let wgsl = wgsl();
    let parse = |stored: &str| -> Input {
        serde_json::from_value(serde_json::json!({
            "description": "m", "side": [4, 4], "stored": stored,
            "windows": [{"chart": "shape_sphere", "centre": [0.844518, 0.5], "depths": [19]}]
        }))
        .unwrap()
    };
    let run = runs(&parse("stage")).unwrap().remove(0);
    let scale = |k: f32, v: f32| {
        f64::from(f32::EPSILON) * (f64::from(k).abs().max(1.0) + f64::from(v).abs().max(1.0))
    };
    let mut staged = run.scene([4, 4]).unwrap();
    staged
        .stage_into(gpu.device(), gpu.queue(), &wgsl, 0)
        .unwrap();
    let mut exact = run.scene([4, 4]).unwrap();
    store_exact(&mut exact).unwrap();
    let (stage_name, f64_name) = if swap {
        ("f64", "stage")
    } else {
        ("stage", "f64")
    };
    let scales = |scene: &mut Scene| -> Vec<f64> {
        (0..16u32)
            .map(|q| {
                let d = *scene.set.ic(q);
                scale(d.K_0, d.V_0)
            })
            .collect()
    };
    let (want_stage, want_f64) = (scales(&mut staged), scales(&mut exact));
    for (name, want) in [(stage_name, &want_stage), (f64_name, &want_f64)] {
        let samples = measure(&gpu, &wgsl, &run, &parse(name)).unwrap();
        assert_eq!(
            samples.len(),
            16,
            "the {name} input's run is not 16 samples"
        );
        for (q, s) in samples.iter().enumerate() {
            assert_eq!(
                s.scale, want[q],
                "sample {q}: the {name} input's scale is not formed from its store"
            );
        }
    }
    let differ = want_stage
        .iter()
        .zip(&want_f64)
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        differ > 0,
        "the two stores agree everywhere: the test cannot tell them apart"
    );
}

#[test]
fn agreement_preset_measure_store() {
    check_measure_store(false);
}

negative_control!(
    agreement_preset_measure_store,
    "the stores read the other way round must be found",
    expected = "is not formed from its store",
    check_measure_store(true)
);

/// The combinations of the store and the scramble the gate permits still draw: the f64 store unscrambled and the stage
/// store scrambled each give a report on the GPU, the second its scramble's failure. `shift` is the f64 input's (the
/// control gives one, which the gate refuses).
fn check_permitted_stores(shift: u32) {
    use validation::gate::Gate;
    let root: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config = validation::gate::config(&root, "decode-agreement").unwrap();
    let run = |stored: &str, shift: u32| {
        DecodeAgreementGate.run(
            &config,
            "t.json",
            &serde_json::json!({
                "description": "s", "side": [4, 4], "depth": 2, "stored": stored, "shift": shift
            }),
        )
    };
    let exact = run("f64", shift).expect("the permitted f64 store did not run");
    assert_eq!(exact.verdict, Verdict::Pass, "{:?}", exact.negative_results);
    assert!(exact
        .negative_results
        .iter()
        .any(|l| l.contains("the f64 decodeOnly()'s at each sample's point")));
    let scrambled = run("stage", 5).expect("the permitted scramble did not run");
    assert_eq!(scrambled.verdict, Verdict::Fail);
}

#[test]
fn agreement_preset_permitted_stores() {
    check_permitted_stores(0);
}

negative_control!(
    agreement_preset_permitted_stores,
    "a scrambled f64 store must not run",
    expected = "the permitted f64 store did not run",
    check_permitted_stores(1)
);

/// The operand view against the preset's own draw: on every chart's lattice, with sample 5's stored `V₀` `−∞` and
/// sample 9's `K₀` NaN, sample `q`'s validity is the finiteness of its stored operands and the operand words of sample
/// `(q + shift) mod n`, its `E` their `K + V`, and its ratio the one their `(m, r)` give; `shift` is 0 but in the control.
fn check_operands(shift: usize) {
    use validation::decode_agreement::operands_finite;
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let wgsl = wgsl();
    let eps = f64::from(f32::EPSILON);
    for chart in DecodeChart::ALL {
        let mut scene = Scene::lattice(chart, [8, 8], 3).unwrap();
        scene
            .stage_into(gpu.device(), gpu.queue(), &wgsl, 0)
            .unwrap();
        scene.set.ic(5).V_0 = f32::NEG_INFINITY;
        scene.set.ic(9).K_0 = f32::NAN;
        let words = scene.agreement(gpu.device(), gpu.queue()).unwrap();
        let ops = scene.agreement_operands(gpu.device(), gpu.queue()).unwrap();
        let n = words.len();
        assert_eq!(ops.len(), n);
        let mut compared = 0;
        for (q, w) in words.iter().enumerate() {
            let own = &ops[(q + shift) % n];
            let d = *scene.set.ic(q as u32);
            let stored = [d.K_0, d.V_0];
            assert_eq!(
                w[1] != 0,
                operands_finite(stored, own),
                "{chart:?} sample {q}: the preset's validity is not its operands' finiteness"
            );
            if w[1] == 0 {
                continue;
            }
            compared += 1;
            let f = |k: usize| f32::from_bits(own[k]);
            let (k, v) = (f64::from(f(0)), f64::from(f(1)));
            let e = f64::from(f32::from_bits(w[2]));
            assert!(
                (e - (k + v)).abs() <= 4.0 * eps * (k.abs() + v.abs()),
                "{chart:?} sample {q}: E {e} is not the operand view's K + V, {}",
                k + v
            );
            let m = [f(2), f(3), f(4)];
            let r = [[f(5), f(6)], [f(7), f(8)], [f(9), f(10)]];
            let scale = f64::from(d.K_0).abs().max(1.0)
                + f64::from(d.V_0).abs().max(1.0)
                + agreement::conditioning(m, r);
            let e_0 = f64::from(f32::from_bits(w[3]));
            let want = (e - e_0).abs() / (f64::from(agreement::FACTOR) * eps * scale);
            let got = f64::from(f32::from_bits(w[0]));
            assert!(
                (got - want).abs() <= 1e-5 * want,
                "{chart:?} sample {q}: the ratio {got} is not the operand view's (m, r)'s, {want}"
            );
        }
        assert!(
            compared >= n - 2,
            "{chart:?}: only {compared} of {n} samples compared"
        );
        assert_eq!(
            (words[5][1], words[9][1]),
            (0, 0),
            "{chart:?}: a non-finite stored operand is compared"
        );
    }
    let wide = Scene::new(DecodeChart::Latent, [1, 1], 2, 3, &[[0, 0]]).unwrap();
    assert!(
        wide.agreement_operands(gpu.device(), gpu.queue()).is_err(),
        "a scene of two-pixel tiles is read as one pixel per sample"
    );
}

#[test]
fn agreement_preset_operands() {
    check_operands(0);
}

negative_control!(
    agreement_preset_operands,
    "operand words read one sample on must be found",
    expected = "is not the operand view's",
    check_operands(1)
);

/// The agreement preset against the kernel decode stage's own descriptors.
mod kernel_descriptors {
    use std::path::{Path, PathBuf};

    use render::presets::{agreement, DecodeChart};
    use validation::decode_preset::Scene;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn kernel_wgsl() -> String {
        validation::decode_f32_eps::kernel_wgsl(&root()).unwrap_or_else(|e| panic!("{e}"))
    }

    fn colour_at(image: &render::headless::Image, x: u32, y: u32) -> [f64; 3] {
        let w = image.words(x, y);
        [0, 1, 2].map(|k| f64::from(f32::from_bits(w[k])))
    }

    // ── A scramble is spatial ──────────────────────────────────────────────────────────────────────────────

    /// Is the agreement colour `c` the preset's disagreement (red, no green) or its agreement (green, no red)?
    fn red(c: [f64; 3]) -> bool {
        c[0] >= 0.5 - 1e-6 && c[1] == 0.0 && c[2] == 0.0
    }
    fn green(c: [f64; 3]) -> bool {
        c[0] == 0.0 && c[1] >= 0.15 - 1e-6 && c[1] <= 0.5 + 1e-6 && c[2] == 0.0
    }

    fn check_swap(swap: bool) {
        let gpu = gpu();
        let wgsl = kernel_wgsl();
        for chart in DecodeChart::ALL {
            let mut scene = Scene::lattice(chart, [8, 8], 6).unwrap();
            scene
                .stage_into(gpu.device(), gpu.queue(), &wgsl, 0)
                .unwrap();
            let grid = scene.context.grid;
            let e0 = |s: &mut Scene, q: u32| {
                let d = *s.set.ic(grid.sample_index(q, 0, 0));
                f64::from(d.K_0) + f64::from(d.V_0)
            };
            // Sample 9 and the sample whose E₀ differs from it most: far beyond the tolerance, so the swap must show.
            let a = 9u32;
            let ea = e0(&mut scene, a);
            let b = (0..grid.quad_count())
                .max_by(|&p, &q| {
                    let (dp_, dq) = (
                        (e0(&mut scene, p) - ea).abs(),
                        (e0(&mut scene, q) - ea).abs(),
                    );
                    dp_.total_cmp(&dq)
                })
                .unwrap();
            let eb = e0(&mut scene, b);
            assert!(
                (ea - eb).abs() > 1e-3 * ea.abs().max(1.0),
                "{chart:?}: no two samples' E₀ differ ({ea}, {eb})"
            );
            if swap {
                let (ia, ib) = (grid.sample_index(a, 0, 0), grid.sample_index(b, 0, 0));
                let da = *scene.set.ic(ia);
                let db = *scene.set.ic(ib);
                *scene.set.ic(ia) = db;
                *scene.set.ic(ib) = da;
            }
            let image = scene
                .draw(gpu.device(), gpu.queue(), &agreement::preset())
                .unwrap();
            let (width, height) = scene.size();
            let mut disagreeing = Vec::new();
            for y in 0..height {
                for x in 0..width {
                    let q = grid.cell(x, y).quad;
                    let c = colour_at(&image, x, y);
                    if red(c) {
                        disagreeing.push(q);
                    } else {
                        assert!(
                            green(c),
                            "{chart:?} sample {q}: {c:?} is neither agreement nor disagreement"
                        );
                    }
                }
            }
            disagreeing.sort_unstable();
            let mut want = vec![a, b];
            want.sort_unstable();
            assert_eq!(
                disagreeing, want,
                "{chart:?}: the disagreement is not where the descriptors were exchanged"
            );
        }
    }

    #[test]
    fn two_swapped_descriptors_show_where_they_are() {
        check_swap(true);
    }

    negative_control!(
        two_swapped_descriptors_show_where_they_are,
        "with nothing exchanged no pixel disagrees, so the expected two are missing",
        expected = "the disagreement is not where the descriptors were exchanged",
        check_swap(false)
    );

    // ── The kernel decode stage's rho_angle at the λ̃ = 0 pole ─────────────────────────────────────────

    /// The decode factor, in f32 eps.
    fn factor() -> f64 {
        validation::gate::config(&root(), "decode-f32-eps")
            .expect("decode-f32-eps's gate.json")
            .threshold
            .value
    }

    /// The shape sphere on its exponential map about `n0`, frame `e₁ = y`, `e₂ = z`, extent `SCALE`, phase `phase`, else the
    /// held parameters: at `(u, v)` its point is `n₀` moved by `ε ≈ (2u − 1)·SCALE` along `y` and `(2v − 1)·SCALE` along
    /// `z`, and exactly `n₀` at `(½, ½)`, where the offset is 0.
    fn sphere(n0: [f32; 3], phase: f32) -> kernel::chart::ShapeSphere<f32> {
        use kernel::stage::decode::UniformChart;
        let held = kernel::chart::ShapeSphere::<f32>::from_uniform(
            &validation::decode_preset::uniforms(DecodeChart::ShapeSphere).chart,
        );
        kernel::chart::ShapeSphere {
            map: kernel::chart::ShapeMap::Exponential,
            n0,
            e1: [0.0, 1.0, 0.0],
            e2: [0.0, 0.0, 1.0],
            scale: SCALE,
            phase,
            ..held
        }
    }

    /// The exponential map's extent: `|ε|` runs from `SCALE` down to `SCALE·6·10⁻⁸`, f32's closest `u` to ½.
    const SCALE: f32 = 1e-4;

    /// The points: `(½, ½)`, the pole, first; then `(½ ± δ, ½)` and `(½, ½ ± δ)`, `2δ` from 1 down to f32's step below ½.
    fn points() -> Vec<[f32; 2]> {
        let mut out = vec![[0.5f32, 0.5]];
        let mut steps: Vec<f32> = (0..8).map(|k| 0.5 * 10f32.powi(-k)).collect();
        steps.push(0.5f32 - 0.5f32.next_down().max(0.0));
        for d in steps {
            for u in [0.5 + d, 0.5 - d] {
                out.push([u, 0.5]);
                out.push([0.5, u]);
            }
        }
        out
    }

    /// dd_decoder §3.6's `rho_angle` of `ρ̃ = r`, `λ̃ = l` at f64, case by case (`π̂ = π` at f64).
    fn case_angle64(r: [f64; 2], l: [f64; 2]) -> f64 {
        let pi = std::f64::consts::PI;
        let cross = r[0] * l[1] - r[1] * l[0];
        let dot = r[0] * l[0] + r[1] * l[1];
        if cross == 0.0 {
            return if dot < 0.0 { pi } else { 0.0 };
        }
        let a = cross.atan2(dot);
        if a > pi || a <= -pi {
            pi
        } else {
            a
        }
    }

    /// The kernel decode stage's `rho_angle` at each of `c`'s [`points`], in one dispatch; with `positional`, the angle of
    /// its stored positions' Jacobi vectors instead (the control).
    fn kernel_angles(
        gpu: &GpuHarness,
        wgsl: &str,
        c: &kernel::chart::ShapeSphere<f32>,
        positional: bool,
    ) -> Vec<f32> {
        use kernel::stage::decode::{DecodeUniforms, UniformChart};
        let u = DecodeUniforms {
            chart: c.uniform(),
            ..validation::decode_preset::uniforms(DecodeChart::ShapeSphere)
        };
        let outs = validation::decode_preset::stage(
            gpu.device(),
            gpu.queue(),
            wgsl,
            DecodeChart::ShapeSphere,
            &u,
            &points(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        outs.iter()
            .map(|o| {
                if positional {
                    kernel::decode::descriptor::describe(&o.ic).rho_angle
                } else {
                    o.descriptor.rho_angle
                }
            })
            .collect()
    }

    /// The cases, one dispatch each: every sign of the pole's two zeros at `φ_f = 0`, and the `+0` pole at `φ_f = 0.3`
    /// and `2`.
    fn cases() -> Vec<kernel::chart::ShapeSphere<f32>> {
        let mut out: Vec<_> = [[0.0f32, 0.0], [0.0, -0.0], [-0.0, 0.0], [-0.0, -0.0]]
            .into_iter()
            .map(|z| sphere([1.0, z[0], z[1]], 0.0))
            .collect();
        out.push(sphere([1.0, 0.0, 0.0], 0.3));
        out.push(sphere([1.0, 0.0, 0.0], 2.0));
        out
    }

    fn check_kernel_pole(positional: bool) {
        use kernel::chart::ChartDecode;
        let gpu = gpu();
        let wgsl = kernel_wgsl();
        let f = factor();
        let tau = std::f64::consts::TAU;
        for c in cases() {
            let got = kernel_angles(&gpu, &wgsl, &c, positional);
            assert_eq!(
            got[0].to_bits(),
            0,
            "n₀ = {:?}, φ_f = {}: the kernel decode stage's rho_angle {:e} at the λ̃ = 0 pole is not the constant +0",
            c.n0,
            c.phase,
            got[0]
        );
            for (uv, g) in points().into_iter().zip(got).skip(1) {
                let k64 = c
                    .decode_at::<kernel::generated::links::Defaults, f64>(
                        f64::from(uv[0]),
                        f64::from(uv[1]),
                    )
                    .config;
                let truth = case_angle64(k64.rho_t, k64.lambda_t);
                let diff = (f64::from(g) - truth).rem_euclid(tau);
                let diff = diff.min(tau - diff);
                let err = diff / (f64::from(f32::EPSILON) * truth.abs().max(1.0));
                assert!(
                err <= f,
                "n₀ = {:?}, φ_f = {} at {uv:?}: the kernel decode stage's rho_angle {g:e} is {err} eps from Φ's f64 \
                 angle {truth:e}, over the decode factor {f}",
                c.n0,
                c.phase
            );
            }
        }
    }

    #[test]
    fn kernel_rho_angle_at_the_lambda_pole() {
        check_kernel_pole(false);
    }

    negative_control!(
    kernel_rho_angle_at_the_lambda_pole,
    "the angle of the stage's stored positions, the form the pole fix replaced, must be found at or near the pole",
    expected = "the kernel decode stage's rho_angle",
    check_kernel_pole(true)
);

    // ── The same fixture with the backend's `sin` emulated as 0 near 0 ───────────────────────────────

    /// The kernel's WGSL with its sine emulated as a card read: 0 up to WGSL's absolute `2⁻¹¹`. The kernel's f32
    /// sine is its own (`kernel::trig::sin_cos_f32`), one out-of-line function the `stage_decode_sine_cosine` entry calls;
    /// it is renamed, and a function of its name returns its result with the sine flattened. Any builtin `sin` left is
    /// flattened too.
    fn flat_sin(wgsl: &str) -> String {
        let (name, ty, sine) = sine_cosine_helper(wgsl);
        let def = format!("fn {name}(");
        assert_eq!(
            wgsl.matches(&def).count(),
            1,
            "the kernel's sine `{name}` is not defined once"
        );
        let mut out = wgsl.replacen(&def, &format!("fn qa_exact_{name}("), 1);
        let mut builtin = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(at) = rest.find("sin(") {
            let (before, after) = rest.split_at(at);
            builtin.push_str(before);
            let named = before
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            if !named {
                builtin.push_str("qa_flat_");
            }
            builtin.push_str("sin(");
            rest = &after[4..];
        }
        builtin.push_str(rest);
        out = builtin;
        out.push_str(&format!(
        "\nfn qa_flat_sin(x: f32) -> f32 {{ return select(sin(x), 0f, abs(x) <= 0.00048828125f); }}\n\
         fn {name}(x: f32) -> {ty} {{\n    var r = qa_exact_{name}(x);\n    \
         if (abs(x) <= 0.00048828125f) {{ r.{sine} = 0f; }}\n    return r;\n}}\n"
    ));
        out
    }

    /// The kernel's sine in `wgsl`: the function of one f32 that `stage_decode_sine_cosine` calls, through its body, with
    /// its result struct's name and the member that holds the sine (the first).
    fn sine_cosine_helper(wgsl: &str) -> (String, String, String) {
        let m =
            naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("the kernel's WGSL: {e}"));
        let entry = m
            .entry_points
            .iter()
            .find(|e| e.name.replace("::", "_") == "stage_decode_sine_cosine")
            .expect("the kernel's WGSL has the stage_decode_sine_cosine entry");
        let mut todo: Vec<&naga::Function> = vec![&entry.function];
        let mut seen = std::collections::HashSet::new();
        while let Some(f) = todo.pop() {
            let mut calls = Vec::new();
            visit(&f.body, &mut calls);
            for h in calls {
                if !seen.insert(h) {
                    continue;
                }
                let g = &m.functions[h];
                let f32_ty = |t: naga::Handle<naga::Type>| {
                    matches!(
                        m.types[t].inner,
                        naga::TypeInner::Scalar(naga::Scalar {
                            kind: naga::ScalarKind::Float,
                            width: 4
                        })
                    )
                };
                if let ([arg], Some(result)) = (g.arguments.as_slice(), g.result.as_ref()) {
                    if let naga::TypeInner::Struct { members, .. } = &m.types[result.ty].inner {
                        if f32_ty(arg.ty)
                            && members.len() == 2
                            && members.iter().all(|x| f32_ty(x.ty))
                        {
                            let name = g.name.clone().expect("the sine's name");
                            let ty = m.types[result.ty]
                                .name
                                .clone()
                                .expect("the sine's result type's name");
                            let sine = members[0].name.clone().expect("the sine's member name");
                            return (name, ty, sine);
                        }
                    }
                }
                todo.push(g);
            }
        }
        panic!(
            "the kernel's WGSL calls no out-of-line sine and cosine from stage_decode_sine_cosine"
        );
    }

    /// The functions `block` calls, nested blocks included.
    fn visit(block: &naga::Block, out: &mut Vec<naga::Handle<naga::Function>>) {
        for s in block.iter() {
            match s {
                naga::Statement::Call { function, .. } => out.push(*function),
                naga::Statement::Block(b) => visit(b, out),
                naga::Statement::If { accept, reject, .. } => {
                    visit(accept, out);
                    visit(reject, out);
                }
                naga::Statement::Loop {
                    body, continuing, ..
                } => {
                    visit(body, out);
                    visit(continuing, out);
                }
                naga::Statement::Switch { cases, .. } => {
                    for c in cases {
                        visit(&c.body, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// `wgsl` with each f32 sinc back to the line before the sinc fix: its inner select, on the series, dropped for its
    /// quotient `sin(r)/r`. The sinc is the select whose condition is the cut, `… < 0.0625f`, and whose accepted value is
    /// the series' `fma`: its first operand, the quotient, is kept.
    #[cfg(feature = "controls")]
    fn old_sinc(wgsl: &str) -> String {
        const CUT: &str = "< 0.0625f))";
        let mut out = String::with_capacity(wgsl.len());
        let mut rest = wgsl;
        let mut count = 0;
        while let Some(shut) = rest.find(CUT) {
            let open = rest[..shut].rfind("select((").expect("the sinc's select");
            let form = &rest[open..shut];
            let quotient = form.find(", fma(").expect("the sinc's series");
            out.push_str(&rest[..open]);
            out.push_str(&form["select(".len()..quotient]);
            rest = &rest[shut + CUT.len()..];
            count += 1;
        }
        out.push_str(rest);
        assert!(count > 0, "the kernel's WGSL holds no f32 sinc");
        out
    }

    /// `check_kernel_pole`'s checks on `wgsl`, its own message for the near points so that a control names this test.
    fn check_flat_pole(wgsl: &str) {
        use kernel::chart::ChartDecode;
        let gpu = gpu();
        let f = factor();
        let tau = std::f64::consts::TAU;
        for c in cases() {
            let got = kernel_angles(&gpu, wgsl, &c, false);
            assert_eq!(
                got[0].to_bits(),
                0,
                "the pole's rho_angle under the flat sin"
            );
            for (uv, g) in points().into_iter().zip(got).skip(1) {
                let k64 = c
                    .decode_at::<kernel::generated::links::Defaults, f64>(
                        f64::from(uv[0]),
                        f64::from(uv[1]),
                    )
                    .config;
                let truth = case_angle64(k64.rho_t, k64.lambda_t);
                let diff = (f64::from(g) - truth).rem_euclid(tau);
                let diff = diff.min(tau - diff);
                let err = diff / (f64::from(f32::EPSILON) * truth.abs().max(1.0));
                assert!(
                err <= f,
                "under the flat sin, n₀ = {:?}, φ_f = {} at {uv:?}: rho_angle {g:e} is {err} eps from Φ's f64 angle \
                 {truth:e}, over the decode factor {f}",
                c.n0,
                c.phase
            );
            }
        }
    }

    #[test]
    fn flat_sin_keeps_rho_angle_near_the_lambda_pole() {
        check_flat_pole(&flat_sin(&kernel_wgsl()));
    }

    negative_control!(
        flat_sin_keeps_rho_angle_near_the_lambda_pole,
        "the line before the sinc fix, on the flat sin, must move rho_angle at the near points",
        expected = "under the flat sin",
        check_flat_pole(&flat_sin(&old_sinc(&kernel_wgsl())))
    );
}
