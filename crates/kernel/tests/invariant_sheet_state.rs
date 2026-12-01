//! A state's sheet and the second sheet's construction checks (`kernel::decode::invariant::Sheet`,
//! `sheet_of_dot`, `state_sheet`; chart_reference §2.2 (iv); lines § 8 "At the new edges"). Each test has a control
//! of its own name that must fail it; the pass criteria are written in each test's note before any run.
//!
//! - `invariant_second_sheet_baseline`: sheet 1 is the construction as it was, bit for bit, on both invariant charts
//!   and on the construction directly. Control: sheet 2 as the default sheet fails it.
//! - `invariant_second_sheet_checks`: on sheet 2, `Σpᵢ = 0`, `L_z(p) = L_z` and `K(p) = K*` within the tolerances the
//!   construction's own tests use (4, 4 and 8 units of `eps`), and the feasibility branch is the same on both sheets
//!   for the same `(L_z, K*)`, `K* = K_min` and the infeasible arm included, where the momenta are the same bits.
//!   Control: sheet 2 built as `p → −p` of sheet 1 fails `L_z(p)`; a sheet 2 that rejects `a = 0` fails the branch.
//! - `invariant_second_sheet_reversal`: sheet 2 at `L_z` decodes to the positions of sheet 1 at `−L_z`, bit for bit,
//!   and momenta equal, by `==`, to the negation of sheet 1's at `−L_z`, at f32 and f64. Control: sheet 2 built as
//!   sheet 1 mirrored in `s` fails it. (The GPU leg runs where the GPU kernel builds; not here.)
//! - `invariant_second_sheet_zero`: the definition at `p·w = 0`, `+0` and `−0`, and the decode's and the state's
//!   readers on the untilted `t = 0` row. Control: a reader of the sign bit fails it.
//! - Measurement M-C runs in `crates/engine/tests/invariant_second_sheet_mc.rs`, through the unfold the engine exposes.
//!
//! **Domain** (pitfalls §10): the construction and the decode alone, inputs held fixed; no trajectory.

mod decode_support;

use decode_support::*;
use kernel::chart::invariant::{decode_on_sheet, Invariant, WarpReal};
use kernel::chart::{InvariantLE, InvariantLK};
use kernel::decode::config::Config;
use kernel::decode::invariant::{
    construct_expansion, construct_expansion_on, sheet_of_dot, state_sheet, Construction, Outcome,
    Sheet,
};
use kernel::decode::mass::{self, Masses};
use kernel::decode::{config, Decoded};
use kernel::generated::links::*;
use spirv_std::num_traits::Float;
use validation::decode_f32_eps::SplitMix;
use validation::{negative_control, GAMMA_K, K_MAX};

/// `|Σpᵢ|` in units of `eps·Σ|pᵢ|`, at most (as `invariant_construction.rs`'s).
const TOL_P: f64 = 4.0;
/// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))`, at most.
const TOL_L: f64 = 4.0;
/// `|K(p) − K*|` in units of `eps·K*`, at most.
const TOL_K: f64 = 8.0;

trait Q: P + WarpReal {
    const LABEL: &'static str;
}
impl Q for f64 {
    const LABEL: &'static str = "f64";
}
impl Q for f32 {
    const LABEL: &'static str = "f32";
}

/// The frozen configurations `(z_α, z_β, z_μ₁, z_μ₂)`: the golden IC's, unequal masses, a hierarchical triple, a wide
/// inner pair, both signs of `z_α`.
const FROZEN: [[f64; 4]; 6] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.3, -0.5, 0.7, -0.4],
    [1.8, 0.4, -1.0, 1.2],
    [-1.5, 1.0, 0.2, 0.9],
    [-0.25, -1.75, 1.5, 1.5],
    [-1e-30, 0.6, -2.0, 0.1],
];

fn chart<R: Q>(z: [f64; 4]) -> InvariantLE<R> {
    InvariantLE(Invariant {
        z_cfg: [R::of(z[0]), R::of(z[1])],
        z_mass: [R::of(z[2]), R::of(z[3])],
        k_max: R::of(K_MAX.number()),
        gamma_k: R::of(GAMMA_K.number()),
    })
}

/// `D ∘ Φ` of the `(L_z, E)` chart at `(u, v)` on `sheet`.
fn decode_sheet<R: Q>(c: &InvariantLE<R>, u: R, v: R, sheet: Sheet) -> (Decoded<R>, Outcome) {
    decode_on_sheet::<Defaults, R, _>(c, u, v, sheet)
}

fn blocks<R: Q>(c: &InvariantLE<R>) -> (Masses<R>, Config<R>) {
    let m = mass::decode::<Defaults, R>(c.0.z_mass);
    let cfg = config::decode::<Defaults, R>(c.0.z_cfg, &m);
    (m, cfg)
}

/// A sheet-2 builder under check: the construction at `(L_z, K*)`.
type Builder<R> = fn(&Masses<R>, &Config<R>, R, R) -> Construction<R>;

fn sheet_two<R: Q>(m: &Masses<R>, c: &Config<R>, lz: R, k: R) -> Construction<R> {
    construct_expansion_on(m, c, lz, k, Sheet::Two)
}

/// `(s, t)` samples: interior, edges, and near the fold.
fn samples<R: Q>() -> Vec<(R, R)> {
    let mut g = SplitMix::new(11);
    let mut v: Vec<(R, R)> = (0..200)
        .map(|_| {
            let u = (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            let w = (g.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            (R::of(u), R::of(w))
        })
        .collect();
    for s in [0.0, 1.0, 0.5, 1e-9, 1.0 - 1e-9] {
        for t in [0.0, 1e-6, 0.3, 1.0] {
            v.push((R::of(s), R::of(t)));
        }
    }
    v
}

#[cfg(feature = "controls")]
fn neg<R: Q>(p: [[R; 2]; 3]) -> [[R; 2]; 3] {
    p.map(|v| v.map(|x| -x))
}

// ── invariant_second_sheet_baseline ──────────────────────────────────────────────────────────────────────────────

/// Pass: with `default` as the sheet asked for when none is given, each pixel's `p` is, bit for bit (`+0` against `−0`
/// included, so compared on bits), the baseline's `pᵢ = mᵢ(L_z·J rᵢ + a·wᵢ)` with `a = √max(mul_add(−L_z, L_z, 2K*), 0)`,
/// transcribed here from the construction as it was, on both charts and at both precisions.
fn check_baseline<R: Q>(default: Sheet) {
    let bits = |p: [[R; 2]; 3]| p.map(|v| v.map(|x| x.bits()));
    for z in FROZEN {
        let c = chart::<R>(z);
        let (m, cfg) = blocks(&c);
        for (s, t) in samples::<R>() {
            let (d, _) = decode_sheet(&c, s, t, default);
            let tg = c.0.targets(s, t);
            let w = construct_expansion(&m, &cfg, tg.lz, tg.k).w;
            let a = Float::mul_add(-tg.lz, tg.lz, tg.k + tg.k)
                .max(R::zero())
                .sqrt();
            let want: [[R; 2]; 3] = std::array::from_fn(|i| {
                let jr = [-cfg.r[i][1], cfg.r[i][0]];
                [
                    m.m[i] * (tg.lz * jr[0] + a * w[i][0]),
                    m.m[i] * (tg.lz * jr[1] + a * w[i][1]),
                ]
            });
            let lk = InvariantLK(c.0);
            let (dk, _) = decode_on_sheet::<Defaults, R, _>(&lk, s, t, default);
            for (name, got) in [("(L_z, E)", d.ic.p), ("(L_z, K)", dk.ic.p)] {
                assert_eq!(
                    bits(got),
                    bits(want),
                    "{name}'s momenta are not the baseline's at (s, t) = ({:e}, {:e}), z = {z:?} ({})",
                    s.f(),
                    t.f(),
                    R::LABEL
                );
            }
        }
    }
}

#[test]
fn invariant_second_sheet_baseline() {
    check_baseline::<f64>(Sheet::One);
    check_baseline::<f32>(Sheet::One);
}

negative_control!(
    invariant_second_sheet_baseline,
    "sheet 2 as the default sheet is not the baseline",
    expected = "momenta are not the baseline's",
    check_baseline::<f64>(Sheet::Two)
);

// ── invariant_second_sheet_checks ────────────────────────────────────────────────────────────────────────────────

/// The residuals of momenta `p` at positions `r` against `(L_z, K*)`: `(Σp, L_z, K)`, each in its unit (eps times its
/// scale), formed in f64.
fn residuals<R: Q>(m: [R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3], lz: R, k: R) -> [f64; 3] {
    let m = m.map(|x| x.f());
    let r = r.map(|v| v.map(|x| x.f()));
    let p = p.map(|v| v.map(|x| x.f()));
    let (lz, k) = (lz.f(), k.f());
    let sum = [p[0][0] + p[1][0] + p[2][0], p[0][1] + p[1][1] + p[2][1]];
    let size: f64 = p.iter().map(|v| v[0].abs() + v[1].abs()).sum();
    let l: f64 = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
    let kin: f64 = (0..3)
        .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
        .sum();
    let over = |d: f64, scale: f64| {
        if d == 0.0 {
            0.0
        } else {
            d / (R::eps() * scale)
        }
    };
    [
        over(sum[0].abs() + sum[1].abs(), size),
        over((l - lz).abs(), lz.abs() + (2.0 * k).sqrt()),
        over((kin - k).abs(), k),
    ]
}

/// Pass, on the grid and edge samples at each frozen configuration: the builder's momenta meet the three residual
/// bounds `TOL_P`, `TOL_L`, `TOL_K`.
fn check_three<R: Q>(build: Builder<R>) {
    for z in FROZEN {
        let c = chart::<R>(z);
        let (m, cfg) = blocks(&c);
        for (s, t) in samples::<R>() {
            let tg = c.0.targets(s, t);
            let got = build(&m, &cfg, tg.lz, tg.k);
            let [sp, l, k] = residuals(m.m, &cfg.r, &got.p, tg.lz, tg.k);
            let ctx = format!(
                "at (s, t) = ({:e}, {:e}), z = {z:?} ({})",
                s.f(),
                t.f(),
                R::LABEL
            );
            assert!(sp <= TOL_P, "Σp is {sp} eps past its bound {TOL_P} {ctx}");
            assert!(
                l <= TOL_L,
                "L_z(p) is {l} eps off, past its bound {TOL_L} {ctx}"
            );
            assert!(
                k <= TOL_K,
                "K(p) is {k} eps off, past its bound {TOL_K} {ctx}"
            );
        }
    }
}

/// `(L_z, K*)` pairs on and about the feasibility boundary `K* = L_z²/2`, the infeasible side, `L_z = 0` and `K* = 0`.
fn boundary_pairs<R: Q>() -> Vec<(R, R)> {
    let mut v = Vec::new();
    for lz in [0.0, 1e-3, 0.5, -0.5, 2.0, -3.0] {
        let k = lz * lz / 2.0;
        for k in [
            k,
            k * (1.0 + 1e-9),
            k * (1.0 - 1e-9),
            2.0 * k + 1.0,
            -1.0,
            0.0,
        ] {
            v.push((R::of(lz), R::of(k)));
        }
    }
    v
}

/// Pass: at every `(L_z, K*)` of [`boundary_pairs`], both sheets take the same outcome (`Feasible`, `Infeasible`,
/// `Degenerate`), and where `a = 0` is selected (infeasible, or `K*` at `K_min`) the momenta are the same bits.
fn check_branch<R: Q>(build: Builder<R>) {
    let bits = |p: [[R; 2]; 3]| p.map(|v| v.map(|x| x.bits()));
    for z in FROZEN {
        let c = chart::<R>(z);
        let (m, cfg) = blocks(&c);
        for (lz, k) in boundary_pairs::<R>() {
            let one = construct_expansion(&m, &cfg, lz, k);
            let two = build(&m, &cfg, lz, k);
            let ctx = format!(
                "at (L_z, K*) = ({:e}, {:e}), z = {z:?} ({})",
                lz.f(),
                k.f(),
                R::LABEL
            );
            assert_eq!(
                one.outcome, two.outcome,
                "the feasibility branch differs by sheet {ctx}"
            );
            if one.a == R::zero() {
                assert_eq!(
                    bits(one.p),
                    bits(two.p),
                    "the momenta where a = 0 differ by sheet {ctx}"
                );
            }
        }
    }
}

#[test]
fn invariant_second_sheet_checks() {
    check_three::<f64>(sheet_two::<f64>);
    check_three::<f32>(sheet_two::<f32>);
}

#[test]
fn invariant_second_sheet_branch() {
    check_branch::<f64>(sheet_two::<f64>);
    check_branch::<f32>(sheet_two::<f32>);
}

/// Sheet 2 built as `p → −p` of sheet 1: the spin flips with `a`, so `L_z(p)` is `−L_z`.
#[cfg(feature = "controls")]
fn negated<R: Q>(m: &Masses<R>, c: &Config<R>, lz: R, k: R) -> Construction<R> {
    let mut x = construct_expansion(m, c, lz, k);
    x.p = neg(x.p);
    x
}

/// A sheet 2 that rejects `a = 0` as infeasible.
#[cfg(feature = "controls")]
fn rejecting<R: Q>(m: &Masses<R>, c: &Config<R>, lz: R, k: R) -> Construction<R> {
    let mut x = sheet_two(m, c, lz, k);
    if x.a == R::zero() && x.outcome == Outcome::Feasible {
        x.outcome = Outcome::Infeasible;
    }
    x
}

negative_control!(
    invariant_second_sheet_checks,
    "a sheet 2 that is sheet 1 with every momentum negated fails L_z(p)",
    expected = "L_z(p) is",
    check_three::<f64>(negated::<f64>)
);

mod branch_control {
    use super::*;
    negative_control!(
        invariant_second_sheet_branch,
        "a sheet 2 that rejects a = 0 takes another feasibility branch",
        expected = "the feasibility branch differs by sheet",
        check_branch::<f64>(rejecting::<f64>)
    );
}

// ── invariant_second_sheet_reversal ──────────────────────────────────────────────────────────────────────────────

/// Pass, at each `(L_z, K*)` of the warp's samples and [`boundary_pairs`] (feasible ones), each frozen configuration
/// and precision: the builder's momenta at `L_z` are, by `==` on every component (`+0` equal to `−0`), the negation
/// of sheet 1's at `−L_z`; and the chart's decode on sheet 2 has the positions and masses of sheet 1's, bit for bit.
fn check_reversal<R: Q>(build: Builder<R>) {
    for z in FROZEN {
        let c = chart::<R>(z);
        let (m, cfg) = blocks(&c);
        let mut pairs = boundary_pairs::<R>();
        for (s, t) in samples::<R>() {
            let tg = c.0.targets(s, t);
            pairs.push((tg.lz, tg.k));
            let (d1, _) = decode_sheet(&c, s, t, Sheet::One);
            let (d2, _) = decode_sheet(&c, s, t, Sheet::Two);
            let rb = |d: &Decoded<R>| d.ic.r.map(|v| v.map(|x| x.bits()));
            assert_eq!(rb(&d1), rb(&d2), "positions differ by sheet ({})", R::LABEL);
            assert_eq!(d1.ic.m, d2.ic.m, "masses differ by sheet ({})", R::LABEL);
        }
        for (lz, k) in pairs {
            let ctx = format!(
                "at (L_z, K*) = ({:e}, {:e}), z = {z:?} ({})",
                lz.f(),
                k.f(),
                R::LABEL
            );
            let two = build(&m, &cfg, lz, k);
            let one = construct_expansion(&m, &cfg, -lz, k);
            for i in 0..3 {
                for x in 0..2 {
                    assert!(
                        two.p[i][x] == -one.p[i][x],
                        "the time reversal fails: {:e} is not −({:e}) {ctx}",
                        two.p[i][x].f(),
                        one.p[i][x].f()
                    );
                }
            }
        }
    }
}

#[test]
fn invariant_second_sheet_reversal() {
    check_reversal::<f64>(sheet_two::<f64>);
    check_reversal::<f32>(sheet_two::<f32>);
}

/// Sheet 2 built as sheet 1 mirrored in `s`: the repeat, `L_z → −L_z`, momenta not negated.
#[cfg(feature = "controls")]
fn mirrored<R: Q>(m: &Masses<R>, c: &Config<R>, lz: R, k: R) -> Construction<R> {
    construct_expansion(m, c, -lz, k)
}

negative_control!(
    invariant_second_sheet_reversal,
    "a sheet 2 that is sheet 1 mirrored in s is a repeat, not the time reversal",
    expected = "the time reversal fails",
    check_reversal::<f64>(mirrored::<f64>)
);

// ── invariant_second_sheet_zero ──────────────────────────────────────────────────────────────────────────────────

/// A reader of a state's sheet from its momentum along the seed, `dot`.
type Reader<R> = fn(R) -> Sheet;

/// Pass: sheet 2 for every `dot < 0` (a subnormal at f32 and `−∞` included), sheet 1 for every `dot > 0` and, by the
/// definition, at `+0`, `−0` and NaN; the decode's reader and the state's agree on every cell of the untilted `t = 0`
/// row (`s = i/255`, `i = 0 … 255`) on both sheets, all sheet 1 (each is the rest start, `p = 0`, on the fold);
/// and on interior pixels (`t ≥ 0.05`, `s ∈ [0.02, 0.98]`) the state read back from the decode of sheet X is on X.
fn check_zero<R: Q>(read: Reader<R>) {
    for (dot, want) in [
        (R::of(-1.0), Sheet::Two),
        (R::of(-1e-40), Sheet::Two),
        (R::of(f64::NEG_INFINITY), Sheet::Two),
        (R::of(1.0), Sheet::One),
        (R::of(1e-40), Sheet::One),
        (R::of(0.0), Sheet::One),
        (R::of(-0.0), Sheet::One),
        (R::of(f64::NAN), Sheet::One),
    ] {
        assert_eq!(
            read(dot),
            want,
            "the sheet at p·w = {:e} (bits {:#x}) is wrong ({})",
            dot.f(),
            dot.bits(),
            R::LABEL
        );
    }
    let c = chart::<R>(FROZEN[1]);
    let (m, cfg) = blocks(&c);
    for i in 0..256 {
        let s = R::of(i as f64 / 255.0);
        for sheet in [Sheet::One, Sheet::Two] {
            let (d, _) = decode_sheet(&c, s, R::zero(), sheet);
            assert!(
                d.ic.p.iter().flatten().all(|&x| x == R::zero()),
                "the t = 0 row cell {i} is not the rest start ({})",
                R::LABEL
            );
            let place = state_sheet(m.m, &cfg.r, &d.ic.p);
            let construction =
                construct_expansion_on(&m, &cfg, c.0.targets(s, R::zero()).lz, R::zero(), sheet);
            let dot = (0..3).fold(R::zero(), |acc, k| {
                acc + d.ic.p[k][0] * construction.w[k][0] + d.ic.p[k][1] * construction.w[k][1]
            });
            assert_eq!(
                place,
                Sheet::One,
                "t = 0 row cell {i}: place reads {place:?} ({})",
                R::LABEL
            );
            assert_eq!(
                read(dot),
                place,
                "t = 0 row cell {i}: decode and place read different sheets ({})",
                R::LABEL
            );
        }
    }
    for z in FROZEN {
        let c = chart::<R>(z);
        let (m, cfg) = blocks(&c);
        for i in 0..40 {
            for j in 0..40 {
                let (s, t) = (
                    R::of(0.02 + 0.96 * i as f64 / 39.0),
                    R::of(0.05 + 0.95 * j as f64 / 39.0),
                );
                for sheet in [Sheet::One, Sheet::Two] {
                    let (d, _) = decode_sheet(&c, s, t, sheet);
                    assert_eq!(
                        state_sheet(m.m, &cfg.r, &d.ic.p),
                        sheet,
                        "the decoded state is not on its sheet at ({:e}, {:e}), z = {z:?}, asked {sheet:?} ({})",
                        s.f(),
                        t.f(),
                        R::LABEL
                    );
                }
            }
        }
    }
}

#[test]
fn invariant_second_sheet_zero() {
    check_zero::<f64>(sheet_of_dot::<f64>);
    check_zero::<f32>(sheet_of_dot::<f32>);
}

/// Reads the sign bit: `−0` is sheet 2.
#[cfg(feature = "controls")]
fn sign_bit<R: Q>(dot: R) -> Sheet {
    if dot.f().is_sign_negative() {
        Sheet::Two
    } else {
        Sheet::One
    }
}

negative_control!(
    invariant_second_sheet_zero,
    "a reader of the sign bit puts −0 on sheet 2",
    expected = "the sheet at p·w",
    check_zero::<f64>(sign_bit::<f64>)
);
