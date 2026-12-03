//! What the two `one_projection_agreement` binaries share: the seeded states, the charts the projection reads, the f64
//! reference (`place`'s encode route on the same f32 chart and the same widened state), the f32 native source, and the
//! comparison.
#![allow(dead_code)]

use kernel::chart::{InvariantLE, InvariantLK, Latent, MassSimplex, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{place, Place, Reading, Settings, Status};
use kernel::encode::project::Leaving;
use kernel::generated::constants::ChartConstants;
use kernel::generated::fragment_words::PROJECT_WORDS;
use kernel::generated::links::{Defaults, LinkParams};
use kernel::stage::decode::DecodeUniforms;
use kernel::stage::fragment::{project_at, FragmentChart};
use render::presets::DecodeChart;
use validation::decode_preset as dp;

/// The charts the projection reads: those with an inverse.
pub const CHARTS: [DecodeChart; 5] = [
    DecodeChart::Latent,
    DecodeChart::ShapeSphere,
    DecodeChart::InvariantLE,
    DecodeChart::InvariantLK,
    DecodeChart::MassSimplex,
];

/// The most the near-clamp states may differ, in f32 eps: twice the worst the native arm measured (39 052). It makes a
/// regression there fail; it is not a calibration of the projection.
pub const NEAR_CLAMP_BOUND: f64 = 80_000.0;

/// The point factor, in f32 eps: `decode-f32-eps`'s threshold. The projection has no calibration of its own yet.
pub fn factor() -> f64 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    validation::gate::config(&root, "decode-f32-eps")
        .expect("decode-f32-eps's gate.json")
        .threshold
        .value
}

pub const EPS: f64 = f32::EPSILON as f64;

/// A state moved this many f32 ulps on each of its words decides whether its status is in the margin band.
pub const BAND_ULPS: u32 = 16;

/// A small deterministic generator: xorshift64*.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// A canonical state from its masses and Jacobi data: `ρ̃ = (a, 0)`, `λ̃ = (b, c)` with `a² + b² + c² = 1`, the Jacobi
/// momenta `p_ρ`, `p_λ`.
pub fn canonical(m: [f64; 3], [a, b, c]: [f64; 3], p_rho: [f64; 2], p_lambda: [f64; 2]) -> Ic<f64> {
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [a / mu_rho.sqrt(), 0.0];
    let lambda = [b / mu_lambda.sqrt(), c / mu_lambda.sqrt()];
    let w1 = m[1] / m01;
    let r0 = [
        -w1 * rho[0] - m[2] * lambda[0],
        -w1 * rho[1] - m[2] * lambda[1],
    ];
    let r1 = [r0[0] + rho[0], r0[1] + rho[1]];
    let r2 = [m01 * lambda[0], m01 * lambda[1]];
    let p2 = p_lambda;
    let p1 = [p_rho[0] - w1 * p2[0], p_rho[1] - w1 * p2[1]];
    let p0 = [-p1[0] - p2[0], -p1[1] - p2[1]];
    Ic {
        m,
        r: [r0, r1, r2],
        p: [p0, p1, p2],
    }
}

fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

pub fn widen(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

/// The seeded states: random interior ones, and ones either side of each link's margin at three distances, in f32.
/// Every state is one f32 state: the references and the sources read the same bits.
pub fn seeded() -> Vec<Ic<f32>> {
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let params = LinkParams::<f64>::DEFAULT;
    let (q_max, mu_max) = (params.q_max, params.mu_max);
    let eps_q = <f64 as ChartConstants>::EPS_Q;
    let eps_mu = <f64 as ChartConstants>::EPS_MU;
    let eps_z = <f64 as ChartConstants>::EPS_Z;
    let sphere = |rng: &mut Rng| {
        let (a, b, c) = (
            rng.range(0.1, 1.0),
            rng.range(-1.0, 1.0),
            rng.range(-1.0, 1.0),
        );
        let n = (a * a + b * b + c * c).sqrt();
        [a / n, b / n, c / n]
    };
    let masses = |rng: &mut Rng| {
        let w = [
            rng.range(0.2, 1.0),
            rng.range(0.2, 1.0),
            rng.range(0.2, 1.0),
        ];
        let t: f64 = w.iter().sum();
        w.map(|x| x / t)
    };
    let mut out = Vec::new();
    for _ in 0..48 {
        let m = masses(&mut rng);
        let s = sphere(&mut rng);
        let p = |rng: &mut Rng| [rng.range(-0.6, 0.6) * q_max, rng.range(-0.6, 0.6) * q_max];
        let (pr, pl) = (p(&mut rng), p(&mut rng));
        out.push(narrow(&canonical(m, s, pr, pl)));
    }
    // Either side of the momentum margin (sigmoid_q's `1 − 2ε_q`, the default link), of the mass margin and of the α
    // margin, each at 2·10⁻⁷, 2·10⁻⁶ and 2·10⁻⁵ of the control's range.
    for delta in [2e-7, 2e-6, 2e-5] {
        for sign in [-1.0, 1.0] {
            let q = (1.0 - 2.0 * eps_q + sign * delta) * q_max;
            out.push(narrow(&canonical(
                [1.0 / 3.0; 3],
                [0.8, 0.36, 0.48],
                [q, 0.1],
                [0.05, -0.04],
            )));
            let mu1 = (1.0 - eps_mu + sign * delta) * mu_max;
            let w = [1.0, mu1.exp(), 0.1f64.exp()];
            let t: f64 = w.iter().sum();
            out.push(narrow(&canonical(
                w.map(|x| x / t),
                [0.8, 0.36, 0.48],
                [0.05, 0.1],
                [0.05, -0.04],
            )));
            let alpha = eps_z * core::f64::consts::FRAC_PI_2 * (1.0 - sign * delta / eps_z);
            let (a, bc) = (alpha.cos(), alpha.sin());
            out.push(narrow(&canonical(
                [1.0 / 3.0; 3],
                [a, bc * 0.6, bc * 0.8],
                [0.05, 0.1],
                [0.05, -0.04],
            )));
        }
    }
    out
}

/// One source's answer: the point, and whether the state leaves.
#[derive(Clone, Copy, Debug)]
pub struct Answer {
    pub point: [f64; 2],
    pub leaves: bool,
}

fn settings() -> Settings {
    use kernel::chart::lock_solve::{Damping, Spec};
    Settings {
        solve: Spec::new(
            200,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: 128.0 * f64::EPSILON,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

fn reference_of<C>(u: &DecodeUniforms, ic: &Ic<f32>) -> Answer
where
    C: FragmentChart + Leaving + Place,
{
    let chart = C::from_uniform(&u.chart);
    let p = place::<Defaults, C, 1>(&chart, &widen(ic), &[[0.5, 0.5]], &settings());
    Answer {
        point: p.point,
        leaves: p.status == Status::Left,
    }
}

/// The f64 `place`'s encode route, on the same chart and the same state.
pub fn reference(chart: DecodeChart, u: &DecodeUniforms, ic: &Ic<f32>) -> Answer {
    match chart {
        DecodeChart::Latent => reference_of::<Latent<f32>>(u, ic),
        DecodeChart::ShapeSphere => reference_of::<ShapeSphere<f32>>(u, ic),
        DecodeChart::InvariantLE => reference_of::<InvariantLE<f32>>(u, ic),
        DecodeChart::InvariantLK => reference_of::<InvariantLK<f32>>(u, ic),
        DecodeChart::MassSimplex => reference_of::<MassSimplex<f32>>(u, ic),
        other => panic!("{other:?} has no inverse: the projection does not read it"),
    }
}

fn native_of<C>(u: &DecodeUniforms, ic: &Ic<f32>) -> Answer
where
    C: FragmentChart + Leaving,
{
    let mut words = [0u32; PROJECT_WORDS];
    let flat: [f32; 15] = [
        ic.m[0], ic.m[1], ic.m[2], ic.r[0][0], ic.r[0][1], ic.r[1][0], ic.r[1][1], ic.r[2][0],
        ic.r[2][1], ic.p[0][0], ic.p[0][1], ic.p[1][0], ic.p[1][1], ic.p[2][0], ic.p[2][1],
    ];
    for (w, x) in words.iter_mut().zip(flat) {
        *w = x.to_bits();
    }
    project_at::<C, Defaults>(u, &mut words);
    let at = kernel::generated::fragment_words::PROJECT_POINT;
    Answer {
        point: [
            f64::from(f32::from_bits(words[at])),
            f64::from(f32::from_bits(words[at + 1])),
        ],
        leaves: words[kernel::generated::fragment_words::PROJECT_LEAVES] != 0,
    }
}

/// The f32 native source: the fragment entry's body, called as the translation's source.
pub fn native(chart: DecodeChart, u: &DecodeUniforms, ic: &Ic<f32>) -> Answer {
    match chart {
        DecodeChart::Latent => native_of::<Latent<f32>>(u, ic),
        DecodeChart::ShapeSphere => native_of::<ShapeSphere<f32>>(u, ic),
        DecodeChart::InvariantLE => native_of::<InvariantLE<f32>>(u, ic),
        DecodeChart::InvariantLK => native_of::<InvariantLK<f32>>(u, ic),
        DecodeChart::MassSimplex => native_of::<MassSimplex<f32>>(u, ic),
        other => panic!("{other:?} has no inverse: the projection does not read it"),
    }
}

fn nudged(ic: &Ic<f32>, k: usize, ulps: i64) -> Ic<f32> {
    let mut flat = [
        ic.m[0], ic.m[1], ic.m[2], ic.r[0][0], ic.r[0][1], ic.r[1][0], ic.r[1][1], ic.r[2][0],
        ic.r[2][1], ic.p[0][0], ic.p[0][1], ic.p[1][0], ic.p[1][1], ic.p[2][0], ic.p[2][1],
    ];
    flat[k] = f32::from_bits((i64::from(flat[k].to_bits()) + ulps) as u32);
    Ic {
        m: [flat[0], flat[1], flat[2]],
        r: [[flat[3], flat[4]], [flat[5], flat[6]], [flat[7], flat[8]]],
        p: [
            [flat[9], flat[10]],
            [flat[11], flat[12]],
            [flat[13], flat[14]],
        ],
    }
}

/// Whether the f64 status of the state is not stable under [`BAND_ULPS`] f32 ulps on any word: the state lies in the
/// margin band, where a backend's rounding can change the status.
pub fn in_band(chart: DecodeChart, u: &DecodeUniforms, ic: &Ic<f32>) -> bool {
    let at = reference(chart, u, ic).leaves;
    (0..15).any(|k| {
        [-1i64, 1]
            .into_iter()
            .any(|s| reference(chart, u, &nudged(ic, k, s * i64::from(BAND_ULPS))).leaves != at)
    })
}

fn decoded_of<C>(u: &DecodeUniforms, point: [f64; 2]) -> Option<[f64; 9]>
where
    C: FragmentChart + Leaving,
{
    if point.iter().any(|x| !x.is_finite()) {
        return None;
    }
    let chart = C::from_uniform(&u.chart);
    let ic = chart
        .decode_at_params::<Defaults, f64>(point[0], point[1], &LinkParams::DEFAULT)
        .ic;
    Some(kernel::encode::place::blocks(&ic))
}

/// Whether a latent control of the f64 encode of `ic` is so near its link's clamp that f32 cannot resolve it to the
/// factor `f`: the link maps `s` to `z` with slope `cosh²(z)` (`1/(1 − tanh²z)`; the logit's is of the same size), so an
/// f32 error of one eps in `s` is `cosh²(z)` eps in `z`. The clamp's own value is also off: `logit(1 − ε)` is 7.219 in
/// f32 and 7.254 in f64, and a momentum link's 13.745 and 13.724, because `1 − ε` is not one f32 number.
pub fn near_clamp(ic: &Ic<f32>, f: f64) -> bool {
    kernel::encode::encode::<Defaults, f64>(&widen(ic))
        .z
        .z
        .iter()
        .any(|z| z.cosh().powi(2) > f)
}

/// The nine block coordinates of the chart's f64 decode at `point`: a point is compared as the state it shows, never as
/// a coordinate (a link's inverse near its clamp moves a coordinate 0.1 for one f32 ulp of the input).
pub fn decoded(chart: DecodeChart, u: &DecodeUniforms, point: [f64; 2]) -> Option<[f64; 9]> {
    match chart {
        DecodeChart::Latent => decoded_of::<Latent<f32>>(u, point),
        DecodeChart::ShapeSphere => decoded_of::<ShapeSphere<f32>>(u, point),
        DecodeChart::InvariantLE => decoded_of::<InvariantLE<f32>>(u, point),
        DecodeChart::InvariantLK => decoded_of::<InvariantLK<f32>>(u, point),
        DecodeChart::MassSimplex => decoded_of::<MassSimplex<f32>>(u, point),
        other => panic!("{other:?} has no inverse: the projection does not read it"),
    }
}

/// A source of answers: the chart, its uniform, the state's index and the state.
pub type Source<'a> = dyn Fn(DecodeChart, &DecodeUniforms, usize, &Ic<f32>) -> Answer + 'a;

/// The comparison of a source's answers with the reference's over the seeded states on every chart.
#[derive(Debug, Default)]
pub struct Report {
    pub states: usize,
    pub band: usize,
    pub left_outside_band: usize,
    pub placed_outside_band: usize,
    /// The largest point difference in f32 eps over `max(|x|, 1)`, and where.
    pub worst: f64,
    pub worst_at: String,
    /// The states near a clamp, whose point is reported and not held (criterion 1's scope), and the worst decoded-state
    /// difference among them in f32 eps.
    pub near_clamp: usize,
    pub near_clamp_worst: f64,
    /// The first status mismatch outside the band, or point beyond the factor.
    pub failures: Vec<String>,
}

/// Compares `answers[chart][i]` with the reference over `states`, `factor` the point criterion in eps.
pub fn compare(states: &[Ic<f32>], answers: &Source<'_>, factor: f64) -> Report {
    let mut rep = Report::default();
    for chart in CHARTS {
        let u = dp::uniforms(chart);
        for (i, ic) in states.iter().enumerate() {
            let want = reference(chart, &u, ic);
            let got = answers(chart, &u, i, ic);
            rep.states += 1;
            let band = in_band(chart, &u, ic);
            if band {
                rep.band += 1;
            } else if want.leaves {
                rep.left_outside_band += 1;
            } else {
                rep.placed_outside_band += 1;
            }
            if !band && want.leaves != got.leaves {
                rep.failures.push(format!(
                    "{chart:?} state {i}: leaves {} against the reference's {}, outside the band",
                    got.leaves, want.leaves
                ));
            }
            // Only the charts that read a latent control (`Leaving::shown() != 0`) see a clamp; the others are held on every state.
            let near = matches!(chart, DecodeChart::Latent | DecodeChart::MassSimplex)
                && near_clamp(ic, factor);
            if near {
                rep.near_clamp += 1;
            }
            let (a, b) = (
                decoded(chart, &u, got.point),
                decoded(chart, &u, want.point),
            );
            match (a, b) {
                (None, None) => {}
                (Some(a), Some(b)) => {
                    for k in 0..9 {
                        let e = (a[k] - b[k]).abs() / (EPS * b[k].abs().max(1.0));
                        if near {
                            rep.near_clamp_worst = rep.near_clamp_worst.max(e);
                            continue;
                        }
                        if e > rep.worst {
                            rep.worst = e;
                            rep.worst_at = format!(
                                "{chart:?} state {i} block {k}: {} against {} (points {:?}, {:?})",
                                a[k], b[k], got.point, want.point
                            );
                        }
                        if e > factor {
                            rep.failures.push(format!(
                                "{chart:?} state {i} block {k}: {} against {} is {e} eps, over {factor}",
                                a[k], b[k]
                            ));
                        }
                    }
                }
                _ if near => {}
                _ => rep.failures.push(format!(
                    "{chart:?} state {i}: the point {:?} against the reference's {:?}: one places nothing",
                    got.point, want.point
                )),
            }
        }
    }
    rep
}
