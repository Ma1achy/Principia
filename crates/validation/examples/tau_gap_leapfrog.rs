//! The claim's own measurement, rebuilt: prin-rs `reference/escape_criterion.py`'s integrator (fixed-step kick-drift-kick
//! leapfrog, no regularisation), its window chord (0.4, sampled every 0.01) and its ground truth (the farthest body
//! unbound and receding at `t = 30`), on `config stability`, with the step `dt` and the energy variant the variables
//! (a measurement; it reports and gates nothing).
//!
//! `cargo run --release -p validation --example tau_gap_leapfrog -- N DT T_MAX [pair|total [glsl]]`
//!
//! **Criteria, written before the first run.**
//!
//! 1. *The port reproduces the reference.* On the 16 × 16 grid at `dt = 0.002`, `T_MAX = 30`, the reference run of
//!    `ref_gap.py` (numpy, same grid, same decode) gives 204 escapers, 51 bound, 1 collided, escapers' chord median
//!    1.31e-3 and bound median 6.65e-2 over `t ∈ [25, 30]`. The port reproduces it where the class counts agree within 2
//!    and both medians within 10 %; else the port is not the reference and no number below is read as the claim's.
//! 2. *The claim is the integrator's* when, halving `dt` from 0.002 to 0.000125 on the same grid, (a) the escapers'
//!    chord median rises by at least a factor of 5 toward the bound's, (b) the median over the escapers whose total
//!    energy is conserved to 1e-3 is flat (within 25 %) across the same `dt`s, and (c) that flat value is within 25 %
//!    of the harness's chord median for the same pixels (`tau_gap_why`, 2.7e-2). All three, else the claim has another
//!    cause and the report says so.
//! 3. *The claim's reading.* The quoted pair `7.04e-05` against `2.70e-02` is read as a tail pair if some quantile of
//!    the escapers' chords near 7e-5 sits against the bound runs' first percentile near 2.7e-2, for 383× within 15 %.
//!    It is reported as consistent with such a reading, not as proof: nothing in the repository states the statistic.

use std::thread;

use kernel::shape::shape;
use validation::escape_checks::{config_stability, glsl_states};

const G: f64 = 1.0;
const R_COLL: f64 = 1e-3;
const WINDOW: f64 = 0.4;
const EVERY: f64 = 0.01;
const READ: [f64; 2] = [25.0, 30.0];

type V = [[f64; 2]; 3];

fn accel(r: &V, m: &[f64; 3]) -> V {
    let mut f = [[0.0; 2]; 3];
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let d = [r[j][0] - r[i][0], r[j][1] - r[i][1]];
        let dd = d[0].hypot(d[1]);
        if dd > 1e-10 {
            let k = G * m[i] * m[j] / (dd * dd * dd);
            for x in 0..2 {
                f[i][x] += k * d[x];
                f[j][x] -= k * d[x];
            }
        }
    }
    f
}

fn total_energy(r: &V, p: &V, m: &[f64; 3]) -> f64 {
    let mut e = 0.0;
    for i in 0..3 {
        e += (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]);
    }
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        e -= G * m[i] * m[j] / (r[j][0] - r[i][0]).hypot(r[j][1] - r[i][1]);
    }
    e
}

/// Body `b`'s distance from the other two's centre of mass and its `E_rel` about them: with the pair mass alone (the
/// reference's) or the total mass (the kernel's).
fn rel(r: &V, p: &V, m: &[f64; 3], b: usize, total: bool) -> (f64, f64) {
    let (i, j) = ((b + 1) % 3, (b + 2) % 3);
    let mp = m[i] + m[j];
    let c: Vec<f64> = (0..2)
        .map(|x| (m[i] * r[i][x] + m[j] * r[j][x]) / mp)
        .collect();
    let vc: Vec<f64> = (0..2).map(|x| (p[i][x] + p[j][x]) / mp).collect();
    let d = (r[b][0] - c[0]).hypot(r[b][1] - c[1]);
    let dv = [p[b][0] / m[b] - vc[0], p[b][1] / m[b] - vc[1]];
    let mass = if total { mp + m[b] } else { mp };
    (
        d,
        0.5 * (dv[0] * dv[0] + dv[1] * dv[1]) - G * mass / d.max(1e-12),
    )
}

struct Out {
    collided: bool,
    /// Median chord over the reading window.
    chord: f64,
    /// Truth at `t_read` under the pair-mass and the total-mass energy.
    escapes: [bool; 2],
    drift: f64,
}

fn march(ic: &kernel::decode::Ic<f64>, dt: f64, t_max: f64) -> Out {
    let (m, mut r, mut p) = (ic.m, ic.r, ic.p);
    let steps = (t_max / dt).round() as usize;
    let every = (EVERY / dt).round().max(1.0) as usize;
    let nbuf = (WINDOW / (dt * every as f64)).round() as usize + 1;
    let e0 = total_energy(&r, &p, &m);
    let mut buf: Vec<[f64; 3]> = Vec::new();
    let mut chords = Vec::new();
    let mut collided = false;
    let mut prev_d = [f64::NAN; 3];
    let mut escapes = [false; 2];
    for s in 0..steps {
        let f = accel(&r, &m);
        for i in 0..3 {
            for x in 0..2 {
                p[i][x] += f[i][x] * dt * 0.5;
            }
        }
        for i in 0..3 {
            for x in 0..2 {
                r[i][x] += p[i][x] / m[i] * dt;
            }
        }
        let f = accel(&r, &m);
        for i in 0..3 {
            for x in 0..2 {
                p[i][x] += f[i][x] * dt * 0.5;
            }
        }
        let dmin = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| (r[j][0] - r[i][0]).hypot(r[j][1] - r[i][1]))
            .fold(f64::INFINITY, f64::min);
        if dmin < R_COLL {
            collided = true;
            break;
        }
        if (s + 1) % every != 0 {
            continue;
        }
        let t = (s + 1) as f64 * dt;
        buf.push(shape(r, m));
        if buf.len() > nbuf {
            buf.remove(0);
        }
        let dn: [f64; 3] = std::array::from_fn(|b| rel(&r, &p, &m, b, false).0);
        if buf.len() == nbuf {
            let (a, b) = (buf[0], buf[nbuf - 1]);
            let c = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            if (READ[0]..=READ[1]).contains(&t) {
                chords.push(c);
            }
            if (t - READ[1]).abs() < 0.5 * EVERY {
                let k = (0..3)
                    .max_by(|&i, &j| dn[i].total_cmp(&dn[j]))
                    .expect("three bodies");
                for (w, total) in [false, true].into_iter().enumerate() {
                    let (d, e) = rel(&r, &p, &m, k, total);
                    escapes[w] = e > 0.0 && d > prev_d[k];
                }
            }
        }
        prev_d = dn;
    }
    chords.sort_by(f64::total_cmp);
    Out {
        collided,
        chord: chords.get(chords.len() / 2).copied().unwrap_or(f64::NAN),
        escapes,
        drift: ((total_energy(&r, &p, &m) - e0) / e0).abs(),
    }
}

fn q(v: &[f64], f: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v[((v.len() - 1) as f64 * f).round() as usize]
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n: usize = a.first().map_or(16, |x| x.parse().expect("N"));
    let dt: f64 = a.get(1).map_or(0.002, |x| x.parse().expect("DT"));
    let t_max: f64 = a.get(2).map_or(30.0, |x| x.parse().expect("T_MAX"));
    let w = usize::from(a.get(3).is_some_and(|x| x == "total"));
    // `glsl`: the reference's own decode of the slice's slots (the physical states the claim was measured on);
    // otherwise the slice under Principia's default links.
    let ics: Vec<kernel::decode::Ic<f64>> = if a.get(4).is_some_and(|x| x == "glsl") {
        glsl_states(n)
    } else {
        config_stability(n, 50.0).ics
    };
    let cores = thread::available_parallelism().map_or(4, |c| c.get());
    let chunk = ics.len().div_ceil(cores);
    let outs: Vec<Out> = thread::scope(|s| {
        let hs: Vec<_> = ics
            .chunks(chunk)
            .map(|c| s.spawn(move || c.iter().map(|ic| march(ic, dt, t_max)).collect::<Vec<_>>()))
            .collect();
        hs.into_iter()
            .flat_map(|h| h.join().expect("thread"))
            .collect()
    });
    let live: Vec<&Out> = outs.iter().filter(|o| !o.collided).collect();
    let esc: Vec<&Out> = live.iter().copied().filter(|o| o.escapes[w]).collect();
    let bnd: Vec<&Out> = live.iter().copied().filter(|o| !o.escapes[w]).collect();
    let e = sorted(esc.iter().map(|o| o.chord).collect());
    let b = sorted(bnd.iter().map(|o| o.chord).collect());
    let cons = sorted(
        esc.iter()
            .filter(|o| o.drift < 1e-3)
            .map(|o| o.chord)
            .collect(),
    );
    let drift = sorted(esc.iter().map(|o| o.drift).collect());
    println!(
        "n {n} dt {dt} t_max {t_max} energy {}: escapers {} bound {} collided {}",
        if w == 1 { "total" } else { "pair" },
        e.len(),
        b.len(),
        outs.len() - live.len()
    );
    let f = |v: &[f64], qs: &[f64]| {
        qs.iter()
            .map(|&x| format!("{:.2e}", q(v, x)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!(
        "  escapers chord q[0 1 5 10 25 50 95 99 100]: {}",
        f(&e, &[0.0, 0.01, 0.05, 0.1, 0.25, 0.5, 0.95, 0.99, 1.0])
    );
    println!(
        "  bound    chord q[0 1 5 10 25 50 95 99 100]: {}",
        f(&b, &[0.0, 0.01, 0.05, 0.1, 0.25, 0.5, 0.95, 0.99, 1.0])
    );
    println!(
        "  medians {:.2e} against {:.2e}: {:.2}×; bound p1 / escaper p25 {:.0}×, / p10 {:.0}×; bound p1 / escaper p99 {:.3}×",
        q(&e, 0.5),
        q(&b, 0.5),
        q(&b, 0.5) / q(&e, 0.5),
        q(&b, 0.01) / q(&e, 0.25),
        q(&b, 0.01) / q(&e, 0.1),
        q(&b, 0.01) / q(&e, 0.99)
    );
    println!(
        "  escapers' total-energy drift |ΔE/E₀| q[10 50 90 100]: {}",
        f(&drift, &[0.1, 0.5, 0.9, 1.0])
    );
    println!(
        "  escapers with drift < 1e-3: {} of {}; their chord median {:.2e} (q[10 50 90]: {})",
        cons.len(),
        e.len(),
        q(&cons, 0.5),
        f(&cons, &[0.1, 0.5, 0.9])
    );
}
