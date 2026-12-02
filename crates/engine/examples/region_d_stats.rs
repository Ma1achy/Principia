//! Measurements on `region_d_map`'s `.raw` files (a measurement; it reports, and gates nothing).
//!
//! `region_d_stats symmetry LENS.raw` mirror symmetry of a full-lens render and the two band checks.
//! `region_d_stats agree ANOSOVA.raw RULE.raw...` per-rule counts, bound fraction and agreement with the first file.

struct Raw {
    w: usize,
    h: usize,
    class: Vec<u8>,
    t: Vec<f64>,
}

const NAMES: [&str; 5] = ["outside", "escape", "bound", "collision", "failure"];

fn load(path: &str) -> Raw {
    let b = std::fs::read(path).expect("raw file");
    let w = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let (mut class, mut t) = (Vec::new(), Vec::new());
    for i in 0..w * h {
        let o = 8 + i * 18;
        class.push(b[o]);
        t.push(f64::from_le_bytes(b[o + 1..o + 9].try_into().unwrap()));
    }
    Raw { w, h, class, t }
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((q * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1]
}

impl Raw {
    fn clean(&self, x: usize, y: usize) -> bool {
        let i = y * self.w + x;
        if self.class[i] == 0 || x == 0 || y == 0 || x + 1 == self.w || y + 1 == self.h {
            return false;
        }
        (-1i64..=1).all(|dy| {
            (-1i64..=1).all(|dx| {
                let j = ((y as i64 + dy) as usize) * self.w + (x as i64 + dx) as usize;
                self.class[j] == self.class[i] && (self.t[j] - self.t[i]).abs() <= 0.05 * self.t[i]
            })
        })
    }

    fn counts(&self) -> [usize; 5] {
        let mut c = [0; 5];
        self.class.iter().for_each(|&k| c[k as usize] += 1);
        c
    }

    /// Book coordinates of pixel `(x, y)` on the full-lens window.
    fn book(&self, x: usize, y: usize) -> [f64; 2] {
        [
            -1.0 + 2.0 * (x as f64 + 0.5) / self.w as f64,
            -1.75 + 3.5 * (y as f64 + 0.5) / self.h as f64,
        ]
    }
}

fn symmetry(r: &Raw) {
    println!("| mirror | pairs | clean pairs | class match (clean) | class match (rest) | lifetime 1e-9 (clean) | lifetime 1e-9 (rest) |");
    println!("|---|---|---|---|---|---|---|");
    for (name, about_x) in [("about x = 0", true), ("about y = 0", false)] {
        let (mut n, mut nc) = ([0usize; 2], [0usize; 2]);
        let (mut cm, mut tm) = ([0usize; 2], [0usize; 2]);
        for y in 0..r.h {
            for x in 0..r.w {
                let (xm, ym) = if about_x {
                    (r.w - 1 - x, y)
                } else {
                    (x, r.h - 1 - y)
                };
                if (y * r.w + x) >= (ym * r.w + xm) || r.class[y * r.w + x] == 0 {
                    continue;
                }
                let (i, j) = (y * r.w + x, ym * r.w + xm);
                let k = usize::from(!(r.clean(x, y) && r.clean(xm, ym)));
                n[k] += 1;
                let same = r.class[i] == r.class[j];
                cm[k] += usize::from(same);
                tm[k] += usize::from(same && (r.t[i] - r.t[j]).abs() <= 1e-9 * r.t[i].max(r.t[j]));
                nc[k] += 0;
            }
        }
        let f = |a: usize, b: usize| format!("{:.4} ({a}/{b})", a as f64 / b.max(1) as f64);
        println!(
            "| {name} | {} | {} | {} | {} | {} | {} |",
            n[0] + n[1],
            n[0],
            f(cm[0], n[0]),
            f(cm[1], n[1]),
            f(tm[0], n[0]),
            f(tm[1], n[1])
        );
    }
    let mut esc: Vec<f64> = (0..r.w * r.h)
        .filter(|&i| r.class[i] == 1)
        .map(|i| r.t[i])
        .collect();
    let med = quantile(&mut esc, 0.5);
    println!("\nmedian escape lifetime over the lens: {med:.3}");
    let band = |name: &str, f: &dyn Fn([f64; 2]) -> bool| {
        let (mut e, mut s, mut tot) = (0, 0, 0);
        for y in 0..r.h {
            for x in 0..r.w {
                let i = y * r.w + x;
                if r.class[i] != 0 && f(r.book(x, y)) {
                    tot += 1;
                    if r.class[i] == 1 {
                        e += 1;
                        s += usize::from(r.t[i] < med);
                    }
                }
            }
        }
        println!(
            "{name}: {tot} pixels, {e} escapes, {s} of them below the median ({:.3})",
            s as f64 / e.max(1) as f64
        );
    };
    let all: Vec<f64> = (0..r.w * r.h)
        .filter(|&i| r.class[i] == 1)
        .map(|i| f64::from(r.t[i] < med))
        .collect();
    println!(
        "lens-wide fraction of escapes below the median: {:.3}",
        all.iter().sum::<f64>() / all.len() as f64
    );
    band("spike strip |x| <= 0.03, |y| >= 1.4", &|p| {
        p[0].abs() <= 0.03 && p[1].abs() >= 1.4
    });
    band("edge strip |y| <= 0.1, |x| >= 0.85", &|p| {
        p[1].abs() <= 0.1 && p[0].abs() >= 0.85
    });
}

fn agree(a: &Raw, name: &str, r: &Raw) {
    let c = r.counts();
    let inside: usize = c[1..].iter().sum();
    let (mut same, mut n, mut early, mut d) = (0usize, 0usize, 0usize, Vec::new());
    for i in 0..a.w * a.h {
        if a.class[i] == 0 {
            continue;
        }
        n += 1;
        same += usize::from(a.class[i] == r.class[i]);
        if a.class[i] == 1 && r.class[i] == 1 {
            d.push((r.t[i] / a.t[i]).ln().abs());
            early += usize::from(r.t[i] < a.t[i]);
        }
    }
    let (med, p90, p99) = if d.is_empty() {
        (f64::NAN, f64::NAN, f64::NAN)
    } else {
        (
            quantile(&mut d.clone(), 0.5),
            quantile(&mut d.clone(), 0.9),
            quantile(&mut d, 0.99),
        )
    };
    println!(
        "| {name} | {} | {} | {} | {} | {:.2} % | {:.4} | {} | {med:.3} | {p90:.3} | {p99:.3} | {:.3} |",
        c[1],
        c[2],
        c[3],
        c[4],
        100.0 * c[2] as f64 / inside as f64,
        same as f64 / n as f64,
        d.len(),
        early as f64 / d.len().max(1) as f64
    );
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "symmetry" => symmetry(&load(&a[2])),
        "agree" => {
            println!("| rule | escape | bound at horizon | collision | failure | bound fraction | class match with Anosova | both escape | median abs ln ratio | p90 | p99 | rule earlier |");
            println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
            let base = load(&a[2]);
            for p in &a[2..] {
                agree(&base, p.rsplit('/').next().unwrap(), &load(p));
            }
            let _ = NAMES;
        }
        _ => panic!("symmetry | agree"),
    }
}
