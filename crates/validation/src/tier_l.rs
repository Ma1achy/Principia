//! Tier L's machinery (parity contract § "Tier L"; `kernel::branch_inputs`): the production `d²` form under every
//! fusion and flush-to-zero a backend may apply, the superseded forms as controls, the runtime-`pow` substep control, the
//! descriptor audit and the `E_0` sign report.
//!
//! **Domain** (pitfalls §10): fixed inputs, per step. A result here says that, given identical inputs, an operation does
//! not disagree; it says nothing about a label along a trajectory, where the inputs differ.
//!
//! **A fork** is a differing decision at identical operand bits. Operands that differ upstream are precision, counted
//! apart and never read as a fork.
//!
//! **The emulation.** A backend may contract `a·b + c` into one `fma`, and may flush a subnormal operand or result to
//! zero. [`Arith`] evaluates a form under each choice, which the CPU does not make by itself (Rust never contracts).
//! A form that rounds alike under every [`ARITHS`] choice does so on a backend that makes any of them.

use engine::contract::sim_uniforms::SimUniforms;
use kernel::branch_inputs::BranchInput;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::escape::{escaper, relative, settled};
use kernel::driver::nsub_table::NsubConfig;
use kernel::occupant::State;
use kernel::payload::roundtrip::PackedA;
use kernel::payload::{DminCounters, STATE_COLLISION, STATE_RUNNING};
use kernel::real::IeeeBits;

use crate::decode_f32_eps::SplitMix;
use crate::harness::report::Sample;
use crate::harness::PlainParams;

/// How a backend may evaluate `a·b + c`: whether each of the three adds in [`IeeeBits::product`]'s split form fuses
/// its product, and whether subnormal operands and results flush to zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arith {
    /// The inner add `ah·bl + al·bh`, the add of `al·bl`, and the final add of `ah·bh`: fused where set.
    pub fuse: [bool; 3],
    /// Subnormal operands and results read as zero.
    pub ftz: bool,
}

/// Every choice: the eight fusions, each with and without flushing.
pub const ARITHS: [Arith; 16] = {
    let mut all = [Arith {
        fuse: [false; 3],
        ftz: false,
    }; 16];
    let mut i = 0;
    while i < 16 {
        all[i] = Arith {
            fuse: [i & 1 != 0, i & 2 != 0, i & 4 != 0],
            ftz: i & 8 != 0,
        };
        i += 1;
    }
    all
};

fn flush(x: f32, on: bool) -> f32 {
    if on && x != 0.0 && x.abs() < f32::MIN_POSITIVE {
        0.0f32.copysign(x)
    } else {
        x
    }
}

/// `a·b + c` as `arith` evaluates it: fused, one rounding, or the product rounded first.
fn mac(a: f32, b: f32, c: f32, fused: bool, ftz: bool) -> f32 {
    let (a, b, c) = (flush(a, ftz), flush(b, ftz), flush(c, ftz));
    flush(
        if fused {
            a.mul_add(b, c)
        } else {
            flush(a * b, ftz) + c
        },
        ftz,
    )
}

/// `IeeeBits::product`'s split form, written out under `arith`.
pub fn product_as(a: f32, b: f32, arith: Arith) -> f32 {
    let split = |x: f32| {
        let h = f32::from_bits(x.to_bits() & 0xFFFF_F000);
        (h, flush(x - h, arith.ftz))
    };
    let ((ah, al), (bh, bl)) = (split(a), split(b));
    let inner = mac(ah, bl, flush(al * bh, arith.ftz), arith.fuse[0], arith.ftz);
    let rest = mac(al, bl, inner, arith.fuse[1], arith.ftz);
    mac(ah, bh, rest, arith.fuse[2], arith.ftz)
}

/// The kernel's `square` under `arith`: 0 below `2⁻⁴⁰`, else the split product.
pub fn square_as(x: f32, arith: Arith) -> f32 {
    if x.exponent() < -40 {
        0.0
    } else {
        product_as(x, x, arith)
    }
}

/// The production `d²` of the pair `a`, `b` under `arith`: one subtraction per axis, each square by [`square_as`], one
/// addition.
pub fn d2_as(a: [f32; 2], b: [f32; 2], arith: Arith) -> f32 {
    let sub = |p: f32, q: f32| flush(flush(p, arith.ftz) - flush(q, arith.ftz), arith.ftz);
    flush(
        square_as(sub(b[0], a[0]), arith) + square_as(sub(b[1], a[1]), arith),
        arith.ftz,
    )
}

/// The superseded `d²`, a lone multiply and `fma(dy, dy, dx·dx)`, where `fused` is whether the backend fuses the `fma`
/// and `ftz` whether it flushes: the control that must fork.
pub fn d2_superseded(a: [f32; 2], b: [f32; 2], fused: bool, ftz: bool) -> f32 {
    let (dx, dy) = (flush(b[0] - a[0], ftz), flush(b[1] - a[1], ftz));
    let lone = flush(dx * dx, ftz);
    mac(dy, dy, lone, fused, ftz)
}

/// Position pairs: bases and separations over the exponents `2⁻⁹⁰ … 2⁴`, so that separations whose squares fall below
/// f32's least normal, at the floor `2⁻⁴⁰` and above it, are all drawn.
pub fn fuzz_pairs(n: usize, seed: u64) -> Vec<([f32; 2], [f32; 2])> {
    let mut rng = SplitMix::new(seed);
    let mut draw = |lo: i32, hi: i32| {
        let e = lo + (rng.next_u64() % (hi - lo + 1) as u64) as i32;
        let m = f32::from_bits((rng.next_u64() >> 41) as u32 | 0x3F80_0000);
        let s = if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
        s * m * f32::pow2(e.max(-126))
    };
    (0..n)
        .map(|_| {
            let base = [draw(-126, 1), draw(-126, 1)];
            let step = [draw(-126, 1), draw(-126, 1)];
            (base, [base[0] + step[0], base[1] + step[1]])
        })
        .collect()
}

/// Pairs whose superseded `d²` lies within a few ulps of `r2`, at random angles: the boundary of a collision decision.
pub fn pairs_near(r2: f32, n: usize, seed: u64) -> Vec<([f32; 2], [f32; 2])> {
    let mut rng = SplitMix::new(seed);
    (0..n)
        .map(|_| {
            let turn = f64::from(rng.uniform(0.0, 1.0)) * std::f64::consts::TAU;
            let scale = 1.0
                + f64::from(rng.uniform(-1.0, 1.0)) * f64::from(1u32 << 3) / f64::from(1u32 << 24);
            let r = f64::from(r2).sqrt() * scale;
            let base = [rng.uniform(-1.0, 1.0), rng.uniform(-1.0, 1.0)];
            let v = [(r * turn.cos()) as f32, (r * turn.sin()) as f32];
            (base, [base[0] + v[0], base[1] + v[1]])
        })
        .collect()
}

/// The substep count by the spike's control, `clamp(⌈(r_sub / √d²)^γ⌉, 1, N_max)`, at f32 through the pinned libm: the
/// runtime `pow`, `sqrt` and `/` that must not feed a decision.
pub fn runtime_n_sub_f32(d2: f32, r_sub: f32, gamma: f32, n_max: u32) -> u32 {
    let n = libm::ceilf(libm::powf(r_sub / libm::sqrtf(d2), gamma));
    clamp_count(f64::from(n), n_max)
}

/// [`runtime_n_sub_f32`] at f64.
pub fn runtime_n_sub_f64(d2: f32, r_sub: f64, gamma: f64, n_max: u32) -> u32 {
    let n = libm::ceil(libm::pow(r_sub / libm::sqrt(f64::from(d2)), gamma));
    clamp_count(n, n_max)
}

fn clamp_count(n: f64, n_max: u32) -> u32 {
    if n.is_nan() || n < 1.0 {
        1
    } else if n > f64::from(n_max) {
        n_max
    } else {
        n as u32
    }
}

/// `packed_a` as the wrapper packs it for a sample that took `n_sub` substeps against the cap `n_max` and met the
/// collision verdict `fired`: the fields downstream of `N_sub` and of the collision test. The same shift-and-mask
/// whatever feeds it (pitfalls §9).
pub fn pack_decisions(n_sub: u32, n_max: u32, fired: bool, detail: u32) -> u32 {
    PackedA {
        state: if fired {
            STATE_COLLISION
        } else {
            STATE_RUNNING
        },
        detail: if fired { detail } else { 0 },
        saturated: n_sub == n_max,
        dmin_pair: 3,
        last_symbol: 0,
        i_max: 0,
        departed: false,
        d_min: f32::INFINITY,
    }
    .pack(&DminCounters::new())
}

/// The inputs of `field`'s branch inputs, from the list.
pub fn inputs_of(field: &str) -> Vec<&'static BranchInput> {
    kernel::branch_inputs::feeding(field).collect()
}

/// The decision words of a plain step's samples: `N_sub`, `d²`'s bits and the collision verdict, by state.
pub fn decisions(samples: &[Sample]) -> Vec<[u32; 3]> {
    let word = |s: &Sample, name: &str| {
        s.words
            .iter()
            .find(|w| w.0 == name)
            .map(|w| w.1)
            .unwrap_or_else(|| panic!("a sample has no word {name}"))
    };
    samples
        .iter()
        .map(|s| {
            [
                word(s, "N_sub"),
                word(s, "d2 bits"),
                word(s, "collision verdict"),
            ]
        })
        .collect()
}

/// The indices at which two arms' decisions differ, where the operands were identical: the forks.
pub fn forks(a: &[[u32; 3]], b: &[[u32; 3]]) -> Vec<usize> {
    assert_eq!(a.len(), b.len(), "the arms differ in length");
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

/// FNV-1a over the words of states: the fixture's pin.
pub fn fnv(words: impl IntoIterator<Item = u32>) -> u64 {
    words.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, w| {
        (h ^ u64::from(w)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

// ── The ionisation gate's E_0 sign ───────────────────────────────────────────────────────────────────────────────

/// One state's `E_0` decisions.
#[derive(Clone, Debug, PartialEq)]
pub struct E0Row {
    /// The state's index.
    pub state: usize,
    /// Each backend's `E_0 > 0`, in the report's order.
    pub signs: Vec<bool>,
    /// `|K_0 + V_0|` in f32 ulps of the larger of `|K_0|` and `|V_0|`, at f64.
    pub distance_ulps: f64,
}

/// The `E_0` sign across backends, reported and never reconciled.
#[derive(Clone, Debug, PartialEq)]
pub struct E0Report {
    /// The backends' names.
    pub backends: Vec<String>,
    /// Every state's row.
    pub rows: Vec<E0Row>,
    /// The width a differing sign is read against, in the same ulps.
    pub width: f64,
}

impl E0Report {
    /// The rows where the backends' signs differ.
    pub fn forks(&self) -> Vec<&E0Row> {
        self.rows
            .iter()
            .filter(|r| r.signs.iter().any(|&s| s != r.signs[0]))
            .collect()
    }

    /// The forks whose distance from 0 is beyond the width.
    pub fn past_width(&self) -> Vec<&E0Row> {
        self.forks()
            .into_iter()
            .filter(|r| r.distance_ulps > self.width)
            .collect()
    }

    /// The largest distance of a fork, the proposal's evidence; 0 where none.
    pub fn widest(&self) -> f64 {
        self.forks()
            .iter()
            .map(|r| r.distance_ulps)
            .fold(0.0, f64::max)
    }
}

/// `K_0` and `V_0` of a state at f64, from its f32 words.
pub fn kinetic_potential(s: &kernel::occupant::State<f32>) -> (f64, f64) {
    let (m, r, p) = (
        s.m.map(f64::from),
        s.r.map(|v| v.map(f64::from)),
        s.p.map(|v| v.map(f64::from)),
    );
    let k: f64 = (0..3)
        .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
        .sum();
    let v: f64 = [(1, 2), (2, 0), (0, 1)]
        .iter()
        .map(|&(i, j)| {
            let d = ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
            -m[i] * m[j] / d
        })
        .sum();
    (k, v)
}

fn ulp_of(x: f64) -> f64 {
    let a = (x.abs() as f32).max(f32::MIN_POSITIVE);
    f64::from(f32::from_bits(a.to_bits() + 1) - a)
}

/// The report of `energies`, each backend's `E_0` of every state in `states`, against the width `width`.
pub fn e0_report(
    backends: &[&str],
    energies: &[Vec<f64>],
    states: &[kernel::occupant::State<f32>],
    width: f64,
) -> Result<E0Report, String> {
    if backends.len() != energies.len() || energies.iter().any(|e| e.len() != states.len()) {
        return Err("a backend's energies do not cover every state".into());
    }
    let rows = states
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (k, v) = kinetic_potential(s);
            E0Row {
                state: i,
                signs: energies.iter().map(|e| e[i] > 0.0).collect(),
                distance_ulps: (k + v).abs() / ulp_of(k.abs().max(v.abs())),
            }
        })
        .collect();
    Ok(E0Report {
        backends: backends.iter().map(|b| (*b).to_owned()).collect(),
        rows,
        width,
    })
}

/// States either side of `E_0 = 0`: `n` shapes, the momenta scaled so that `K_0 = −V_0·(1 + δ)` for δ from `−64` to `64`
/// units of `2⁻²⁴`, each rounded to f32 afterwards.
pub fn e0_states(n: usize, seed: u64) -> Vec<kernel::occupant::State<f32>> {
    let shapes = crate::synth::ordinary(n, seed);
    let mut out = Vec::new();
    for (j, s) in shapes.into_iter().enumerate() {
        for delta in [-64.0, -16.0, -4.0, -1.0, 0.0, 1.0, 4.0, 16.0, 64.0] {
            let mut t = s;
            t.p = [[0.0; 2]; 3];
            for (i, p) in t.p.iter_mut().enumerate() {
                let a = 1.0 + 0.37 * (i + j) as f32;
                *p = [a, -0.5 * a];
            }
            let (k, v) = kinetic_potential(&t);
            let scale = ((-v * (1.0 + delta / f64::from(1u32 << 24))) / k).sqrt();
            t.p = t.p.map(|p| p.map(|c| (f64::from(c) * scale) as f32));
            out.push(t);
        }
    }
    out
}

// ── The shared inputs ────────────────────────────────────────────────────────────────────────────────────────────

/// The seed of every fuzzed and synthetic set here.
pub const SEED: u64 = 402;

/// The app's sim key, the plain step's parameters for it and its substep law.
pub fn app_key() -> (SimUniforms, PlainParams, NsubConfig) {
    let key = SimUniforms::default();
    let law = NsubConfig {
        r_sub: key.r_sub,
        gamma_sub: key.gamma_sub,
        n_max: key.n_max,
    };
    let radius = CollisionRadius::from_r_coll(key.r_coll);
    let params = PlainParams::new(&law, radius).expect("the app's law");
    (key, params, law)
}

/// The boundary states: near collision, across every substep threshold up to the cap, and `n` in no regime, each regime
/// shown to lie in it. The fixture `fixtures/gates/tier_l_boundary_states` pins their words.
pub fn boundary_states(n: usize) -> Vec<State<f32>> {
    let (_, params, law) = app_key();
    let near = crate::synth::near_collision(&params.radius, SEED).expect("r_coll is positive");
    crate::synth::in_near_collision(&near, &params.radius).unwrap_or_else(|e| panic!("{e}"));
    let high = crate::synth::high_substep(&law, SEED).expect("the app's law");
    crate::synth::in_high_substep(&high, &law).unwrap_or_else(|e| panic!("{e}"));
    [near, high, crate::synth::ordinary(n, SEED)].concat()
}

/// The words of `states`, masses, positions and momenta in order.
pub fn state_words(states: &[State<f32>]) -> impl Iterator<Item = u32> + '_ {
    states.iter().flat_map(|s| {
        s.m.iter()
            .copied()
            .chain(s.r.iter().flatten().copied())
            .chain(s.p.iter().flatten().copied())
            .map(f32::to_bits)
    })
}

// ── The escape decisions ─────────────────────────────────────────────────────────────────────────────────────────

/// The escape decisions of one state at one width.
#[derive(Debug, PartialEq, Eq)]
pub struct Escape {
    pub unbound: [bool; 3],
    pub escaper: (bool, u32),
    pub settled: bool,
}

/// The decisions of `s` at the width `R`, the stored bits widened exactly: each body's `E_rel > 0`, the escaper, and
/// whether the shape point has settled against the stored lagged point `n_lag`.
pub fn escape_at<R: kernel::detect::escape::EscapeReal + From<f32>>(
    s: &State<f32>,
    n_lag: [f32; 3],
) -> Escape {
    let (m, r, p) = (
        s.m.map(<R as From<f32>>::from),
        s.r.map(|v| v.map(<R as From<f32>>::from)),
        s.p.map(|v| v.map(<R as From<f32>>::from)),
    );
    let rel = relative(&m, &r, &p);
    let e = escaper(&m, &r, &p);
    Escape {
        unbound: [rel[0].unbound(), rel[1].unbound(), rel[2].unbound()],
        escaper: (e.found, e.body),
        settled: settled(&m, &r, n_lag.map(<R as From<f32>>::from)),
    }
}

/// The stored lagged shape point: the state's shape with body 2 moved by `tau` times `chord`.
pub fn lagged(s: &State<f32>, chord: f32) -> [f32; 3] {
    let mut r = s.r;
    r[2][0] += kernel::detect::escape::TAU_PROVISIONAL as f32 * chord;
    kernel::shape::shape::<f32>(r, s.m)
}
