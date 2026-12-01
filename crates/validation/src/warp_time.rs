//! V1's decode time (composition design § 13, V1): a warp's kind is a uniform word, not a baked variant, and a warped
//! axis's decode is timed against the linear arm on the GPU; past +2% the warp becomes baked.
//!
//! **The measurement.** The mixed chart `(z_μ1, α)`'s entry, the gallery's one with warp words, decodes one grid under
//! four arms: linear, linear again, `α` under power and `α` under log. Rounds interleave the arms, their order rotated
//! each round, so drift in the machine's load falls on all of them; an arm's time is the median of its rounds.
//!
//! **A dispatch's time is a slope.** Each round times an arm at [`REPEATS`] and at twice that many dispatches, and the
//! difference over [`REPEATS`] is one dispatch's time: the submission's and the wait's fixed cost, which would pull
//! every ratio toward 1 and read a real difference as none, cancels.
//!
//! **The noise floor** is the second linear arm: the same work as the first, so its ratio to the first is the rig's
//! own spread. Where that spread exceeds the 2% being judged, the verdict is [`Verdict::Unresolved`], never a ratio
//! read through the noise.

use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::DecodeStage;
use kernel::chart::mixed::{Alpha, ZMu1};
use kernel::chart::warp::AxisWarp;
use kernel::chart::Mixed;
use kernel::stage::decode::{
    flags, DecodeMode, DecodeUniforms, MixedMu1AlphaDefaults, UniformChart,
};

use crate::gpu::GpuHarness;

/// The ratio of a warped arm's time to the linear arm's past which the warp becomes baked: +2% (§ 13, V1).
pub const BAKE_RATIO: f64 = 1.02;

/// The grid's side: `SIDE²` samples a dispatch.
pub const SIDE: usize = 512;

/// The dispatches timed together in one submission.
pub const REPEATS: u32 = 4;

/// The rounds, each timing every arm once.
pub const ROUNDS: usize = 7;

/// `α`'s range, positive at both ends so the log warp fits it.
const ALPHA: [f32; 2] = [0.1, 1.4];

/// `z_μ1`'s range.
const Z_MU1: [f32; 2] = [-2.0, 2.0];

/// Power's exponent on `α`.
const GAMMA: f32 = 1.5;

/// One arm of the measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Both axes linear.
    Linear,
    /// Both axes linear: the noise floor.
    LinearAgain,
    /// `α` under power.
    Power,
    /// `α` under log.
    Log,
}

impl Arm {
    /// The arms in their first round's order.
    pub const ALL: [Arm; 4] = [Arm::Linear, Arm::Power, Arm::LinearAgain, Arm::Log];

    /// The arm's chart: frozen controls fixed, `z_μ1` linear, `α` under the arm's warp.
    pub fn chart(self) -> Mixed<ZMu1, Alpha, f32> {
        let frozen = [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.0, 0.1];
        let linear = Mixed::new(frozen, Z_MU1, ALPHA);
        let v = match self {
            Arm::Linear | Arm::LinearAgain => return linear,
            Arm::Power => AxisWarp::power(GAMMA).expect("γ > 0"),
            Arm::Log => AxisWarp::log(),
        };
        linear
            .with_warps(AxisWarp::linear(), v)
            .expect("the warp fits α's range")
    }

    /// The arm's uniform, under the full decode with `η_E` off.
    pub fn uniforms(self) -> DecodeUniforms {
        DecodeUniforms {
            chart: self.chart().uniform(),
            flags: [flags(DecodeMode::Full), 0, 0, 0].into(),
            energy: kernel::stage::decode::energy(None),
        }
    }
}

/// The `side × side` grid of cell centres on `[0, 1]²`.
pub fn grid(side: usize) -> Vec<[f32; 2]> {
    let at = |i: usize| ((i as f64 + 0.5) / side as f64) as f32;
    (0..side * side)
        .map(|k| [at(k % side), at(k / side)])
        .collect()
}

/// Each arm's time for one dispatch per round, in seconds, and the share of the linear arm's [`REPEATS`]-dispatch time
/// that was fixed cost.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    pub linear: Vec<f64>,
    pub linear_again: Vec<f64>,
    pub power: Vec<f64>,
    pub log: Vec<f64>,
    pub overhead: Vec<f64>,
}

impl Times {
    fn arm(&mut self, arm: Arm) -> &mut Vec<f64> {
        match arm {
            Arm::Linear => &mut self.linear,
            Arm::LinearAgain => &mut self.linear_again,
            Arm::Power => &mut self.power,
            Arm::Log => &mut self.log,
        }
    }
}

/// The medians, read as ratios to the linear arm's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The linear arm's median dispatch, in seconds.
    pub linear: f64,
    /// The second linear arm over the first: the noise floor.
    pub noise: f64,
    /// Power over linear.
    pub power: f64,
    /// Log over linear.
    pub log: f64,
}

/// What the reading says of the warp word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every warped arm within +2% of linear: the warp stays a uniform word.
    Uniform,
    /// A warped arm past +2%: the warp becomes baked.
    Bake,
    /// The noise floor itself past 2%, or a time or ratio not finite and positive: this rig can't resolve the question.
    Unresolved,
}

fn median(xs: &[f64]) -> f64 {
    let mut v = xs.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// The medians of `times` as ratios to the linear arm's.
pub fn read(times: &Times) -> Reading {
    let linear = median(&times.linear);
    Reading {
        linear,
        noise: median(&times.linear_again) / linear,
        power: median(&times.power) / linear,
        log: median(&times.log) / linear,
    }
}

/// V1's verdict on `r`: unresolved when the linear dispatch's time or a warped arm's ratio is not finite and positive, or
/// the two linear arms differ by more than the 2% judged; else baked when either warped arm is past it.
pub fn verdict(r: &Reading) -> Verdict {
    let margin = BAKE_RATIO - 1.0;
    let positive = |x: f64| x.is_finite() && x > 0.0;
    let resolved = positive(r.linear)
        && (r.noise - 1.0).abs() <= margin
        && positive(r.power)
        && positive(r.log);
    if !resolved {
        Verdict::Unresolved
    } else if r.power > BAKE_RATIO || r.log > BAKE_RATIO {
        Verdict::Bake
    } else {
        Verdict::Uniform
    }
}

/// Times every arm on `h` from `wgsl` over a [`SIDE`]-square grid, [`ROUNDS`] rounds, each arm at [`REPEATS`] and twice
/// that many dispatches, the arms' order rotated each round.
pub fn measure(h: &GpuHarness, wgsl: &str) -> Result<Times, String> {
    let stage = DecodeStage::<MixedMu1AlphaDefaults>::new(h.device(), wgsl, FastMath::default())
        .map_err(|e| e.to_string())?;
    let uv = grid(SIDE);
    let time = |arm: Arm, repeats: u32| {
        stage
            .time_uniforms(h.device(), h.queue(), &arm.uniforms(), &uv, repeats)
            .map(|t| t.as_secs_f64())
            .map_err(|e| e.to_string())
    };
    let mut times = Times::default();
    for round in 0..ROUNDS {
        for k in 0..Arm::ALL.len() {
            let arm = Arm::ALL[(k + round) % Arm::ALL.len()];
            let once = time(arm, REPEATS)?;
            let twice = time(arm, 2 * REPEATS)?;
            let slope = (twice - once) / f64::from(REPEATS);
            times.arm(arm).push(slope);
            if arm == Arm::Linear {
                times
                    .overhead
                    .push((once - f64::from(REPEATS) * slope) / once);
            }
        }
    }
    Ok(times)
}

/// The median share of the linear arm's [`REPEATS`]-dispatch time that was fixed cost.
pub fn overhead(times: &Times) -> f64 {
    median(&times.overhead)
}
