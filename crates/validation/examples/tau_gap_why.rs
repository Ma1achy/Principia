//! Why the escape `tau` gap measured 1.08× where the claim was 383×: the window chord `|Δn̂|` of escapers and bound
//! runs, each statistic and each variable changed one at a time off the recorded measurement (a measurement; it
//! reports and gates nothing).
//!
//! `cargo run --release -p validation --example tau_gap_why -- SLICE[,N[,R_COLL]]...` where `SLICE` is `config_stability`,
//! `config_basin`, `deep_interior`, `latent_default` or `region_d`. The recorded measurement is
//! `config_stability,64 config_basin,64,0 deep_interior,64,0` (`fixtures/gates/tau-gap/revalidation_set.json`).
//!
//! **Criteria, written before the first run.**
//!
//! 1. *Reproduction.* The gate's own `tau_gap::measure` on the recorded populations gives the recorded pooled `L`
//!    1.2501e-2, `U` 1.3530e-2 and `U/L` 1.082, each to a relative 5e-4. Else the recording is not reproduced, and
//!    nothing below is read against it until the difference is found.
//! 2. *A variable explains the change* when changing it alone, off the recorded measurement, moves a separation ratio
//!    to at least 100 (a quarter of the claim, the least that would let a `tau` sit two orders inside it), on the
//!    populations the claim was made on (the config chart). A variable that moves it by under a factor 2 does not
//!    explain it. Between the two, it contributes and is reported as such. The variables, each alone:
//!    - the statistic: the gate's `U/L` (median escaper's least armed chord against the least wrong-firing chord of the
//!      population), the quoted claim's reading (median over `t = 25–30` of each trajectory's chord, medians of the
//!      two classes), the tail reading (bound 1st percentile over escaper 99th) and the extreme reading (bound
//!      minimum over escaper maximum);
//!    - the window in time, as multiples of the slice's horizon `H` (`0.5–0.6 H` is `t = 25–30` on the config chart);
//!    - the horizon the rule is judged at (`H`, `1.5 H`, `3 H`);
//!    - the ground truth (check 2's geometry; the old one, the farthest body unbound and receding at `0.6 H`; the
//!      same read at the harness horizon `3 H`);
//!    - the collision radius (`config_stability`'s own against 0, and the basin's own against 0);
//!    - the population (each slice alone, pooled, Region D and the latent default view).
//! 3. *A gap that separates exists* under a window and horizon where the two classes' chord distributions do not
//!    overlap: the escapers' maximum below the bound minimum, or, for a rule that may miss escapers (late rather than
//!    wrong), a `tau` with zero false positives and recall at least 0.5 by the judged time on every slice. A `tau` is
//!    proposed only where it holds on the recorded set and on Region D and the latent default view; where it holds
//!    on none, the report says no gap separates.
//! 4. *Robust* means the proposal's false-positive count stays zero and its recall stays within a factor 2 of its
//!    recorded-set value on Region D and on the latent default view.
//!
//! No threshold here is moved after a run: each table prints the criterion it is read against beside its numbers.

use validation::escape_checks::check2::{self, Truth};
use validation::escape_checks::gate::{marched, Marched};
use validation::escape_checks::march::{PostEscape, Stop};
use validation::escape_checks::replay::{self, Rule};
use validation::escape_checks::tau_gap::{self, Gap, RunGap};
use validation::escape_checks::{spread, Population};

/// The recorded pooled gap the first criterion reproduces.
const RECORDED: (f64, f64, f64) = (1.2501e-2, 1.3530e-2, 1.082);

/// A window in multiples of the slice's horizon, and its label.
const WINDOWS: [(&str, f64, f64); 4] = [
    ("0.5–0.6 H (t 25–30 on the config chart)", 0.5, 0.6),
    ("1.0–1.2 H", 1.0, 1.2),
    ("2.0–2.2 H", 2.0, 2.2),
    ("2.8–3.0 H (the end of the harness march)", 2.8, 3.0),
];

/// The judged times, as fractions of the harness horizon `T_h = 3 H`: `H`, `1.5 H`, `3 H`.
const JUDGED: [(&str, f64); 3] = [("H", 1.0 / 3.0), ("1.5 H", 0.5), ("3 H = T_h", 1.0)];

/// The `tau` grid of the precision/recall curve.
const TAUS: [f64; 15] = [
    1e-4, 3e-4, 1e-3, 2e-3, 5e-3, 1e-2, 1.25e-2, 1.35e-2, 2e-2, 3e-2, 5e-2, 0.1, 0.2, 0.5, 1.0,
];

fn quantile(sorted: &[f64], f: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * f).round() as usize]
}

/// The order statistics of `xs`: count, then the quantiles `0, 1, 5, 25, 50, 75, 95, 99, 100 %`.
fn quantiles(xs: &[f64]) -> String {
    let mut v: Vec<f64> = xs.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return "none".into();
    }
    v.sort_by(f64::total_cmp);
    let q = [0.0, 0.01, 0.05, 0.25, 0.5, 0.75, 0.95, 0.99, 1.0]
        .map(|f| format!("{:.2e}", quantile(&v, f)));
    format!("n {:>5}: {}", v.len(), q.join(" "))
}

const QUANTILE_HEAD: &str = "min p1 p5 p25 p50 p75 p95 p99 max";

/// The squared sides `[a₀₁², a₀₂², a₁₂²]` of the triangle whose bodies of masses `m` stand at the distances `d` from
/// the centre of mass of the other two (Stewart's theorem, a 3×3 linear system); `None` where singular.
fn squared_sides(m: &[f64; 3], d: &[f64; 3]) -> Option<[f64; 3]> {
    // Unknowns in the order A01, A02, A12; row k is body k's relation.
    let col = |a: usize, b: usize| -> usize {
        match (a.min(b), a.max(b)) {
            (0, 1) => 0,
            (0, 2) => 1,
            _ => 2,
        }
    };
    let mut rows = [[0.0; 4]; 3];
    for (k, row) in rows.iter_mut().enumerate() {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let mp = m[i] + m[j];
        row[col(k, i)] = m[i] / mp;
        row[col(k, j)] = m[j] / mp;
        row[col(i, j)] = -m[i] * m[j] / (mp * mp);
        row[3] = d[k] * d[k];
    }
    let det = |c: [usize; 3]| -> f64 {
        let g = |r: usize, k: usize| rows[r][c[k]];
        g(0, 0) * (g(1, 1) * g(2, 2) - g(1, 2) * g(2, 1))
            - g(0, 1) * (g(1, 0) * g(2, 2) - g(1, 2) * g(2, 0))
            + g(0, 2) * (g(1, 0) * g(2, 1) - g(1, 1) * g(2, 0))
    };
    let d0 = det([0, 1, 2]);
    if d0.abs() < 1e-300 {
        return None;
    }
    let sub = |x: usize| -> f64 {
        let mut c = [0, 1, 2];
        c[x] = 3;
        det(c) / d0
    };
    Some([sub(0), sub(1), sub(2)])
}

/// The state a trajectory is in at time `t`, described: its farthest body `k`, `d_k`, the pair's separation `a`,
/// `d/a`, and `x = ½v²d/M_tot` of `k` about the others (`x > 1` unbound, `x = 1` parabolic).
fn at(m: &Marched, i: usize, t: f64) -> String {
    let run = &m.runs[i];
    let Some(p) = run.points.iter().find(|p| p.t >= t).or(run.points.last()) else {
        return "no points".into();
    };
    let k = (0..3)
        .max_by(|&a, &b| p.d[a].total_cmp(&p.d[b]))
        .expect("three bodies");
    let mtot: f64 = m.pop.ics[i].m.iter().sum();
    let a = squared_sides(&m.pop.ics[i].m, &p.d)
        .map(|s| s[(k + 1) % 3 + (k + 2) % 3 - 1].max(0.0).sqrt());
    let x = 1.0 + p.e_rel[k] * p.d[k] / mtot;
    format!(
        "t {:.1}: body {k} d {:.3} pair a {} d/a {} x {:.4}",
        p.t,
        p.d[k],
        a.map_or("?".into(), |a| format!("{a:.3}")),
        a.map_or("?".into(), |a| format!("{:.1}", p.d[k] / a)),
        x
    )
}

/// The old ground truth read at time `t`: the farthest body unbound (`E_rel > 0`) and receding there, from the
/// march's points; a march a collision or failure ended is censored, as check 2 has it.
fn energy_truth(run: &PostEscape, t: f64) -> Truth {
    if run.stop != Stop::Horizon {
        return Truth::Censored;
    }
    let j = run
        .points
        .iter()
        .position(|p| p.t >= t)
        .unwrap_or(run.points.len().saturating_sub(1));
    if j == 0 {
        return Truth::Censored;
    }
    let (p, q) = (&run.points[j], &run.points[j - 1]);
    let k = (0..3)
        .max_by(|&a, &b| p.d[a].total_cmp(&p.d[b]))
        .expect("three bodies");
    if p.e_rel[k] > 0.0 && p.d[k] > q.d[k] {
        Truth::Escapes(k as u32)
    } else {
        Truth::Bound
    }
}

/// Each trajectory's median chord over the marks in `[lo, hi]`, at the register's window.
fn window_median(m: &Marched, i: usize, lo: f64, hi: f64) -> Option<f64> {
    let mut v: Vec<f64> = replay::chords(&m.runs[i], &m.pop.ics[i], Rule::register().window)
        .iter()
        .filter(|c| (lo..=hi).contains(&c.t) && c.chord.is_finite())
        .map(|c| c.chord)
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

/// A class of statistics split by truth.
struct Split {
    esc: Vec<f64>,
    bound: Vec<f64>,
}

fn split(truths: &[Truth], stat: &[Option<f64>]) -> Split {
    let mut s = Split {
        esc: vec![],
        bound: vec![],
    };
    for (t, x) in truths.iter().zip(stat) {
        match (t, x) {
            (Truth::Escapes(_), Some(x)) => s.esc.push(*x),
            (Truth::Bound, Some(x)) => s.bound.push(*x),
            _ => {}
        }
    }
    s.esc.sort_by(f64::total_cmp);
    s.bound.sort_by(f64::total_cmp);
    s
}

/// The separation ratios of a split (bound over escapers: how many times larger the bound runs' chords are) and its
/// overlap: bound runs whose statistic is under the escapers' median, escapers' over the bound median, and the
/// fewest misclassified under one threshold (fire where the statistic is under `tau`).
fn separation(s: &Split) -> String {
    if s.esc.is_empty() || s.bound.is_empty() {
        return format!(
            "a class is empty (escapers {}, bound {})",
            s.esc.len(),
            s.bound.len()
        );
    }
    let (me, mb) = (quantile(&s.esc, 0.5), quantile(&s.bound, 0.5));
    let under = s.bound.iter().filter(|&&x| x < me).count();
    let over = s.esc.iter().filter(|&&x| x > mb).count();
    // The best single threshold: sweep the sorted union.
    let mut best = (usize::MAX, f64::NAN);
    let mut cuts: Vec<f64> = s.esc.iter().chain(&s.bound).copied().collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    for w in cuts.windows(2) {
        let tau = (w[0] * w[1]).sqrt();
        let errs = s.bound.iter().filter(|&&x| x < tau).count()
            + s.esc.iter().filter(|&&x| x >= tau).count();
        if errs < best.0 {
            best = (errs, tau);
        }
    }
    format!(
        "median ratio {:.2}× | p1(bound)/p99(esc) {:.2}× | min(bound)/max(esc) {:.2e}× | bound under the escapers' median {under}/{} | \
         escapers over the bound median {over}/{} | best single threshold {:.3e}: {} of {} misclassified",
        mb / me,
        quantile(&s.bound, 0.01) / quantile(&s.esc, 0.99),
        s.bound[0] / s.esc[s.esc.len() - 1],
        s.bound.len(),
        s.esc.len(),
        best.1,
        best.0,
        s.esc.len() + s.bound.len()
    )
}

fn truths_of(m: &Marched, f: &dyn Fn(usize, &PostEscape) -> Truth) -> Vec<Truth> {
    m.runs.iter().enumerate().map(|(i, r)| f(i, r)).collect()
}

fn parse(arg: &str) -> (String, usize, Option<f64>) {
    let mut it = arg.split(',');
    let name = it.next().unwrap_or_default().to_owned();
    let n = it.next().map_or(64, |x| x.parse().expect("n"));
    let r = it.next().map(|x| x.parse().expect("r_coll"));
    (name, n, r)
}

fn describe_ic(pop: &Population, i: usize) -> String {
    let ic = &pop.ics[i];
    let f = |a: &[f64]| {
        a.iter()
            .map(|x| format!("{x:.3}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    format!(
        "m ({}) r ({}) p ({})",
        f(&ic.m),
        f(&ic.r.iter().flatten().copied().collect::<Vec<_>>()),
        f(&ic.p.iter().flatten().copied().collect::<Vec<_>>())
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert!(!args.is_empty(), "name the populations: SLICE[,N[,R_COLL]]");
    let window = Rule::register().window;
    let mut pops = Vec::new();
    for a in &args {
        let (name, n, r) = parse(a);
        let m = marched(&name, n, r).unwrap_or_else(|e| panic!("{a}: {e}"));
        pops.push((a.clone(), m));
    }

    println!("== 1. reproduction of the recorded gap (criterion 1)");
    let mut gaps = Vec::new();
    for (label, m) in &pops {
        let rg = tau_gap::runs(m, window);
        let g = Gap::of(&rg);
        let t = |s: Truth| rg.iter().filter(|r| r.truth == s).count();
        println!(
            "{label}: {} pixels ({} skipped), escapers {}, bound {}, censored {}: L {:.4e} U {:.4e} U/L {:.4}",
            m.pop.ics.len(),
            m.pop.skipped.len(),
            rg.iter().filter(|r| matches!(r.truth, Truth::Escapes(_))).count(),
            t(Truth::Bound),
            t(Truth::Censored),
            g.l,
            g.u,
            g.ratio()
        );
        gaps.push(g);
    }
    let pooled = Gap::over(&gaps);
    println!(
        "pooled: L {:.4e} U {:.4e} U/L {:.4}   (recorded L {:.4e} U {:.4e} U/L {:.3})",
        pooled.l,
        pooled.u,
        pooled.ratio(),
        RECORDED.0,
        RECORDED.1,
        RECORDED.2
    );
    let rel = |a: f64, b: f64| ((a - b) / b).abs();
    let ok = rel(pooled.l, RECORDED.0) < 5e-4
        && rel(pooled.u, RECORDED.1) < 5e-4
        && rel(pooled.ratio(), RECORDED.2) < 5e-4;
    println!("criterion 1 on the recorded set only applies where the populations are the recorded three: reproduced = {ok}");

    println!("\n== 2. the statistic and the window (one variable each; truth check 2, register window 0.4)");
    println!("quantile columns: {QUANTILE_HEAD}");
    for (label, m) in &pops {
        let truth = truths_of(m, &|_, r| check2::truth(r));
        println!("-- {label}");
        let h = m.pop.horizon(0);
        println!(
            "production horizon H {h:.3}, harness T_h {:.3}",
            m.pop.harness_horizon(0)
        );
        for (wl, lo, hi) in WINDOWS {
            let stat: Vec<Option<f64>> = (0..m.runs.len())
                .map(|i| {
                    let hh = m.pop.horizon(i);
                    window_median(m, i, lo * hh, hi * hh)
                })
                .collect();
            let s = split(&truth, &stat);
            println!("window {wl}: median chord per trajectory");
            println!("  escapers {}", quantiles(&s.esc));
            println!("  bound    {}", quantiles(&s.bound));
            println!("  {}", separation(&s));
        }
        // The gate's own per-trajectory statistic: the least armed chord by the judged time.
        for (jl, f) in JUDGED {
            let rg = tau_gap::runs_with(
                m,
                window,
                |i| f * m.pop.harness_horizon(i),
                |_, r| check2::truth(r),
            );
            let stat: Vec<Option<f64>> = rg
                .iter()
                .map(|r| r.fires_above.is_finite().then_some(r.fires_above))
                .collect();
            let s = split(&truth, &stat);
            let wrong: Vec<f64> = rg.iter().map(|r| r.wrong_above).collect();
            println!("least armed chord by {jl}, the gate's statistic (never-armed left out)");
            println!("  escapers {}", quantiles(&s.esc));
            println!("  bound    {}", quantiles(&s.bound));
            println!("  wrong-firing edges {}", quantiles(&wrong));
            println!("  {}", separation(&s));
            let escapers = rg
                .iter()
                .filter(|r| matches!(r.truth, Truth::Escapes(_)))
                .count();
            let never = rg
                .iter()
                .filter(|r| matches!(r.truth, Truth::Escapes(_)) && !r.fires_above.is_finite())
                .count();
            println!("  escapers never armed by {jl}: {never} of {escapers}");
        }
    }

    println!("\n== 3. the horizon and the ground truth (gate L, U; one variable each off check 2 at 1.5 H)");
    type Truther<'a> = (&'a str, Box<dyn Fn(usize, &PostEscape, &Marched) -> Truth>);
    let truths: Vec<Truther> = vec![
        ("check 2 geometry", Box::new(|_, r, _| check2::truth(r))),
        (
            "energy truth at 0.6 H (old: unbound and receding)",
            Box::new(|i, r, m| energy_truth(r, 0.6 * m.pop.horizon(i))),
        ),
        (
            "energy truth at T_h",
            Box::new(|_, r, _| energy_truth(r, f64::INFINITY)),
        ),
        (
            "check 2 with the runs it calls bound but the energy at T_h calls escapes left out (undecided)",
            Box::new(|_, r, _| {
                let c = check2::truth(r);
                if c == Truth::Bound && matches!(energy_truth(r, f64::INFINITY), Truth::Escapes(_)) {
                    Truth::Censored
                } else {
                    c
                }
            }),
        ),
    ];
    for (tl, tf) in &truths {
        for (jl, f) in JUDGED {
            let mut each = Vec::new();
            let mut line = Vec::new();
            for (label, m) in &pops {
                let rg = tau_gap::runs_with(
                    m,
                    window,
                    |i| f * m.pop.harness_horizon(i),
                    |i, r| tf(i, r, m),
                );
                let g = Gap::of(&rg);
                line.push(format!(
                    "{label}: L {:.3e} U {:.3e} U/L {:.3}",
                    g.l,
                    g.u,
                    g.ratio()
                ));
                each.push(g);
            }
            let p = Gap::over(&each);
            println!(
                "truth {tl}; judged {jl}: {} | pooled L {:.3e} U {:.3e} U/L {:.3}",
                line.join(" | "),
                p.l,
                p.u,
                p.ratio()
            );
        }
    }

    println!("\n== 4. the pixels that set U and L (check 2, judged 1.5 H)");
    for (label, m) in &pops {
        let rg = tau_gap::runs(m, window);
        println!("-- {label}");
        let mut by_u: Vec<(usize, &RunGap)> = rg
            .iter()
            .enumerate()
            .filter(|(_, r)| r.wrong_above.is_finite())
            .collect();
        by_u.sort_by(|a, b| a.1.wrong_above.total_cmp(&b.1.wrong_above));
        println!(
            "wrong-firing runs: {} (a bound run, or an escaper whose firing names another body)",
            by_u.len()
        );
        for (i, r) in by_u.iter().take(6) {
            let g = check2::growth(&m.runs[*i]);
            let e0 = energy_truth(&m.runs[*i], 0.6 * m.pop.horizon(*i));
            let e1 = energy_truth(&m.runs[*i], f64::INFINITY);
            println!(
                "  U-setter pixel {i}: truth {:?}, energy truth 0.6H {:?} T_h {:?}, wrong mark t {:.2} chord {:.4e}; growth {}",
                r.truth,
                e0,
                e1,
                r.wrong_t,
                r.wrong_above,
                g.map_or("none".into(), |g| format!(
                    "farthest {} increasing {} ratio {:.3} (ρ {:.3})",
                    g.farthest, g.increasing, g.ratio, check2::RHO
                ))
            );
            println!("    {}", describe_ic(&m.pop, *i));
            for t in [
                r.wrong_t,
                m.pop.harness_horizon(*i) / 2.0,
                m.pop.harness_horizon(*i),
            ] {
                println!("    {}", at(m, *i, t));
            }
        }
        let mut esc: Vec<(usize, &RunGap)> = rg
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r.truth, Truth::Escapes(_)))
            .collect();
        esc.sort_by(|a, b| a.1.fires_above.total_cmp(&b.1.fires_above));
        if !esc.is_empty() {
            println!(
                "escapers by least armed chord (the tau each fires above), {} of them:",
                esc.len()
            );
            for (name, f) in [
                ("fastest-settled", 0.0),
                ("p25", 0.25),
                ("median (sets L)", 0.5),
                ("p75", 0.75),
                ("p90", 0.9),
                ("slowest", 1.0),
            ] {
                let (i, r) = esc[((esc.len() - 1) as f64 * f).round() as usize];
                println!("  {name}: pixel {i}, fires above {:.4e}", r.fires_above);
                println!("    {}", describe_ic(&m.pop, i));
                for t in [
                    m.pop.horizon(i),
                    m.pop.harness_horizon(i) / 2.0,
                    m.pop.harness_horizon(i),
                ] {
                    println!("    {}", at(m, i, t));
                }
            }
            // The chord against the hierarchy: the escaper's settling chord should scale as a/d.
            let mut ratio = Vec::new();
            for (i, r) in &esc {
                let t = m.pop.harness_horizon(*i) / 2.0;
                if let Some(p) = m.runs[*i].points.iter().find(|p| p.t >= t) {
                    let k = (0..3)
                        .max_by(|&a, &b| p.d[a].total_cmp(&p.d[b]))
                        .expect("three");
                    if let Some(s) = squared_sides(&m.pop.ics[*i].m, &p.d) {
                        let a = s[(k + 1) % 3 + (k + 2) % 3 - 1].max(0.0).sqrt();
                        if a > 0.0 && r.fires_above.is_finite() {
                            ratio.push(r.fires_above / (a / p.d[k]));
                        }
                    }
                }
            }
            println!(
                "escapers' least armed chord over (a/d) at 1.5 H: {}",
                quantiles(&ratio)
            );
        }
    }

    println!("\n== 4b. U against the number of pixels (the same marches, subsampled by grid stride; check 2, judged 1.5 H)");
    println!("criterion: if U keeps falling as pixels are added there is no gap in the limit, and a tau can only be set by a tolerated false-positive rate");
    for (label, m) in &pops {
        let n = (m.runs.len() as f64).sqrt().round() as usize;
        if n * n != m.runs.len() {
            println!(
                "-- {label}: {} pixels are not a square grid ({} skipped); not subsampled",
                m.runs.len(),
                m.pop.skipped.len()
            );
            continue;
        }
        let rg = tau_gap::runs(m, window);
        for stride in [8usize, 4, 2, 1] {
            let sel: Vec<RunGap> = rg
                .iter()
                .enumerate()
                .filter(|(i, _)| (i % n).is_multiple_of(stride) && (i / n).is_multiple_of(stride))
                .map(|(_, r)| *r)
                .collect();
            let g = Gap::of(&sel);
            println!(
                "-- {label}: stride {stride} ({} pixels): L {:.4e} U {:.4e} U/L {:.3}; wrong-firing runs {}",
                sel.len(),
                g.l,
                g.u,
                g.ratio(),
                sel.iter().filter(|r| r.wrong_above.is_finite()).count()
            );
        }
        let mut w: Vec<f64> = rg
            .iter()
            .map(|r| r.wrong_above)
            .filter(|x| x.is_finite())
            .collect();
        w.sort_by(f64::total_cmp);
        println!(
            "   the {} smallest wrong-firing edges: {:?}",
            w.len().min(8),
            &w[..w.len().min(8)]
        );
    }

    println!("\n== 4c. what sets U: the arm restricted to a hierarchy (d/a at least k), judged 1.5 H, check 2");
    println!("criterion: if the false positives that set U fire where the farthest body is not yet far from the pair (d/a small), requiring d/a >= k moves U up by at least a factor 3 for some k <= 10 while recall at tau 1e-2 falls by under 0.1; else the hierarchy is not what sets U");
    for (label, m) in &pops {
        // Per run: the marks with their chord, arm, naming and d/a.
        type Mark = (f64, f64, bool, u32, u32, f64);
        let marks: Vec<Vec<Mark>> = (0..m.runs.len())
            .map(|i| {
                let run = &m.runs[i];
                replay::chords(run, &m.pop.ics[i], window)
                    .into_iter()
                    .map(|c| {
                        let p = &run.points[c.point];
                        let k = (0..3)
                            .max_by(|&a, &b| p.d[a].total_cmp(&p.d[b]))
                            .expect("three");
                        let da = squared_sides(&m.pop.ics[i].m, &p.d).map_or(f64::NAN, |s| {
                            p.d[k] / s[(k + 1) % 3 + (k + 2) % 3 - 1].max(1e-300).sqrt()
                        });
                        (c.t, c.chord, c.armed, c.body, c.detail, da)
                    })
                    .collect()
            })
            .collect();
        let truth: Vec<Truth> = m.runs.iter().map(check2::truth).collect();
        let bad = |t: Truth, body: u32, detail: u32| match t {
            Truth::Bound => true,
            Truth::Escapes(e) => !(detail == 3 || body == e),
            Truth::Censored => false,
        };
        println!("-- {label}");
        for k in [0.0, 3.0, 5.0, 10.0, 20.0] {
            // U: the least chord at which a wrong mark leads; L: the median escaper's least armed chord.
            let (mut u, mut fires) = (f64::INFINITY, Vec::new());
            for (i, ms) in marks.iter().enumerate() {
                let judged = m.pop.judged(i);
                let (mut least, mut wrong_edge) = (f64::INFINITY, f64::INFINITY);
                for &(t, ch, armed, body, detail, da) in ms {
                    if t <= judged && armed && ch.is_finite() && da >= k && ch < least {
                        if bad(truth[i], body, detail) && ch < wrong_edge {
                            wrong_edge = ch;
                        }
                        least = ch;
                    }
                }
                u = u.min(wrong_edge);
                if matches!(truth[i], Truth::Escapes(_)) {
                    fires.push(least);
                }
            }
            fires.sort_by(f64::total_cmp);
            let l = fires.get(fires.len() / 2).copied().unwrap_or(f64::INFINITY);
            let at = |tau: f64| -> (usize, usize, usize) {
                let (mut tp, mut fp, mut esc) = (0, 0, 0);
                for (i, ms) in marks.iter().enumerate() {
                    let judged = m.pop.judged(i);
                    let first = ms.iter().find(|&&(t, ch, armed, _, _, da)| {
                        t <= judged && armed && ch < tau && da >= k
                    });
                    esc += usize::from(matches!(truth[i], Truth::Escapes(_)));
                    if let Some(&(_, _, _, body, detail, _)) = first {
                        if matches!(truth[i], Truth::Censored) {
                        } else if bad(truth[i], body, detail) {
                            fp += 1;
                        } else {
                            tp += 1;
                        }
                    }
                }
                (tp, fp, esc)
            };
            let cell = |tau: f64| {
                let (tp, fp, esc) = at(tau);
                format!(
                    "tau {tau:.0e}: recall {:.3} FP {fp}",
                    tp as f64 / esc.max(1) as f64
                )
            };
            println!(
                "  d/a >= {k:>4}: L {l:.3e} U {u:.3e} U/L {:.2} | {} | {} | {}",
                u / l,
                cell(1e-3),
                cell(1e-2),
                cell(5e-2)
            );
        }
    }

    println!("\n== 5. precision and recall against tau (check 2; judged 1.5 H; register window)");
    println!("criterion: a tau is read only where false positives are 0 on the slice; recall is the escapers fired by 1.5 H");
    for (label, m) in &pops {
        println!("-- {label}");
        let mut best: Option<(f64, f64)> = None;
        for tau in TAUS {
            let runs = replay::all_under(&m.runs, &m.pop.ics, Rule { tau, window });
            let t = check2::tally(&check2::score(&m.pop, &runs), false);
            let en = |at_t: f64| -> usize {
                runs.iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        r.firing.is_some_and(|f| f.t <= m.pop.judged(*i))
                            && energy_truth(&m.runs[*i], at_t * m.pop.horizon(*i)) == Truth::Bound
                    })
                    .count()
            };
            println!(
                "  tau {tau:>8.2e}: TP {:>5} FP {:>4} FN {:>5} precision {} recall {} | FP by energy truth at 0.6 H {} | by the production horizon: FP {}",
                t.tp,
                t.fp,
                t.fn_,
                t.precision().map_or("  none ".into(), |p| format!("{p:.5}")),
                t.recall().map_or("none".into(), |r| format!("{r:.4}")),
                en(0.6),
                check2::tally(&check2::score(&m.pop, &runs), true).fp,
            );
            if t.fp == 0 {
                best = Some((tau, t.recall().unwrap_or(0.0)));
            }
        }
        match best {
            Some((tau, r)) => {
                println!("  largest grid tau with zero false positives: {tau:.2e}, recall {r:.4}")
            }
            None => println!("  no grid tau has zero false positives"),
        }
        let total = spread(
            &m.runs
                .iter()
                .map(|r| r.points.len() as f64)
                .collect::<Vec<_>>(),
        );
        println!("  sampling points per march: {total}");
    }
}
