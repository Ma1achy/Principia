//! Fields of the shape direction n̂ and the special configurations of three bodies as places on the shape sphere
//! (colour_composition §1.2, §2): the CPU twins, in f64, of `shaders/wgsl/lib/`'s `fields_nhat`, `noise`, `lattice`
//! and `physics_sites`, and of the nodes that call them, step for step. [`library`] gives the assembler the files a
//! stain's nodes need.

use std::f64::consts::{PI, TAU};

use crate::assemble::calls_by_name;

/// The files, each after those it calls, with the names of the functions it defines.
const FILES: [(&str, &[&str]); 4] = [
    (
        include_str!("../../shaders/wgsl/lib/fields_nhat.wgsl"),
        &[
            "nhat_finite",
            "nhat_height",
            "nhat_polar",
            "nhat_azimuth",
            "nhat_harmonic",
            "nhat_wave",
            "nhat_waves",
        ],
    ),
    (
        include_str!("../../shaders/wgsl/lib/noise.wgsl"),
        &["noise_hash", "noise_value", "noise_octaves"],
    ),
    (
        include_str!("../../shaders/wgsl/lib/lattice.wgsl"),
        &[
            "lattice_cell",
            "lattice_checkers",
            "lattice_latitude",
            "lattice_longitude",
            "lattice_truchet",
        ],
    ),
    (
        include_str!("../../shaders/wgsl/lib/physics_sites.wgsl"),
        &[
            "site_masses_ok",
            "landmark_collision",
            "landmark_lagrange",
            "landmark_euler_ratio",
            "site_on_line",
            "landmark_euler",
            "site_physics",
        ],
    ),
];

/// The library files the node texts `texts` call into, and those files call into, in order; empty where none does.
// Don't place them in every stain: a stain that calls none would compile them on every edit, and its code would move
// with them.
pub fn library<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    let texts: Vec<&str> = texts.collect();
    let mut placed: Vec<&str> = Vec::new();
    for (file, names) in FILES.iter().rev() {
        let called = |t: &&str| calls_by_name(t, names);
        if texts.iter().any(called) || placed.iter().any(called) {
            placed.insert(0, file);
        }
    }
    placed.iter().map(|f| format!("\n{f}")).collect()
}

/// A direction on the unit sphere.
pub type Direction = [f64; 3];

pub(crate) fn dot(a: Direction, b: Direction) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ── Fields of the direction ───────────────────────────────────────────────────────────────────────────────────────

/// n_z from the south pole, 0, to the north, 1.
pub fn height(n: Direction) -> f64 {
    (0.5 * (n[2] + 1.0)).clamp(0.0, 1.0)
}

/// The angle from the north pole over π.
pub fn polar(n: Direction) -> f64 {
    (libm::atan2(libm::hypot(n[0], n[1]), n[2]) / PI).clamp(0.0, 1.0)
}

/// The azimuth from +x in turns, in [0, 1); 0 at a pole.
pub fn azimuth(n: Direction) -> f64 {
    if n[0] == 0.0 && n[1] == 0.0 {
        return 0.0;
    }
    fract(libm::atan2(n[1], n[0]) / TAU)
}

/// WGSL's `fract`, `x − ⌊x⌋`: not negative for a negative `x`, as `f64::fract` is.
fn fract(x: f64) -> f64 {
    x - libm::floor(x)
}

/// How many harmonics [`harmonic`] counts: ℓ from 1 to 3.
pub const HARMONICS: u32 = 15;

/// The real spherical harmonic `k` over its largest magnitude, `k` counting (ℓ, m) from (1, −1) with m fastest.
pub fn harmonic(k: u32, [x, y, z]: Direction) -> f64 {
    let c2 = x * x - y * y;
    let s2 = 2.0 * x * y;
    let z2 = z * z;
    let two = 1.5 * libm::sqrt(3.0);
    let one = 3.0 * libm::sqrt(15.0) / 16.0;
    match k {
        0 => y,
        1 => z,
        2 => x,
        3 => s2,
        4 => 2.0 * y * z,
        5 => 1.5 * z2 - 0.5,
        6 => 2.0 * x * z,
        7 => c2,
        8 => y * (3.0 * x * x - y * y),
        9 => two * s2 * z,
        10 => one * y * (5.0 * z2 - 1.0),
        11 => z * (2.5 * z2 - 1.5),
        12 => one * x * (5.0 * z2 - 1.0),
        13 => two * c2 * z,
        _ => x * (x * x - 3.0 * y * y),
    }
}

/// The mean of three plane waves 60° apart in the equator's plane, onto [0, 1].
pub fn waves(n: Direction, f: f64) -> f64 {
    let g = 0.6 * f;
    let wave = |x: f64| libm::sin(TAU * g * x);
    let h = libm::sqrt(3.0) / 2.0;
    let sum = wave(n[0]) + wave(0.5 * n[0] + h * n[1]) + wave(0.5 * n[0] - h * n[1]);
    (sum / 6.0 + 0.5).clamp(0.0, 1.0)
}

// ── Noise ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A lattice point's value in [0, 1).
fn hash(p: [i32; 3]) -> f64 {
    let [x, y, z] = p.map(|v| v as u32);
    let mut h =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ z.wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    f64::from((h ^ (h >> 15)) >> 8) / 16_777_216.0
}

fn value_noise(p: [f64; 3]) -> f64 {
    let i = p.map(|v| libm::floor(v) as i32);
    let s = p.map(|v| {
        let f = fract(v);
        f * f * (3.0 - 2.0 * f)
    });
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x = |y: i32, z: i32| {
        let at = |x: i32| hash([i[0] + x, i[1] + y, i[2] + z]);
        mix(at(0), at(1), s[0])
    };
    mix(
        mix(x(0, 0), x(1, 0), s[1]),
        mix(x(0, 1), x(1, 1), s[1]),
        s[2],
    )
}

/// Four octaves of value noise, each twice as fine and half as strong, over their total weight.
pub fn noise(n: Direction, f: f64) -> f64 {
    let octaves = [1.0, 2.0, 4.0, 8.0];
    let sum: f64 = octaves
        .iter()
        .map(|o| value_noise(n.map(|v| 1.6 * f * o * v)) / o)
        .sum();
    sum / 1.875
}

// ── Lattices ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The cell of the direction, `f` from pole to pole and an even number around from −x, and the place in it.
fn cell(n: Direction, f: u32) -> ([i32; 2], [f64; 2]) {
    let count = [f64::from(f), f64::from(f + f % 2)];
    let g = [polar(n) * count[0], fract(azimuth(n) + 0.5) * count[1]];
    let c = [0, 1].map(|k| libm::floor(g[k]).min(count[k] - 1.0));
    (c.map(|c| c as i32), [g[0] - c[0], g[1] - c[1]])
}

/// Alternate cells of `f` from pole to pole and as many around, or one more where `f` is odd.
pub fn checkers(n: Direction, f: u32) -> f64 {
    let (c, _) = cell(n, f);
    f64::from((c[0] + c[1]) & 1)
}

/// 1 where cos(fθ) > 0.
pub fn latitude_stripes(n: Direction, f: u32) -> f64 {
    let k = libm::floor(polar(n) * f64::from(f) + 0.5) as i32;
    f64::from((k + 1) & 1)
}

/// 1 where sin(fφ) > 0.
pub fn longitude_stripes(n: Direction, f: u32) -> f64 {
    f64::from(u8::from(fract(azimuth(n) * f64::from(f)) < 0.5))
}

/// Each cell split along one of its diagonals, which one by the cell's hash.
pub fn truchet(n: Direction, f: u32) -> f64 {
    let (c, [x, y]) = cell(n, f);
    let first = if hash([c[0], c[1], 0]) > 0.5 {
        x + y < 1.0
    } else {
        x < y
    };
    f64::from(u8::from(!first))
}

// ── The special configurations ────────────────────────────────────────────────────────────────────────────────────

/// The collision of pair `k`, the two bodies that are not body `k`.
pub fn collision(m: [f64; 3], k: usize) -> Direction {
    if k == 2 {
        return [-1.0, 0.0, 0.0];
    }
    let total = m[0] + m[1] + m[2];
    let v = 2.0 * libm::sqrt(m[0] * m[1] * m[2] * total);
    let (u, v, d) = if k == 0 {
        (m[1] * total - m[0] * m[2], v, (m[0] + m[1]) * (m[1] + m[2]))
    } else {
        (
            m[0] * total - m[1] * m[2],
            -v,
            (m[0] + m[1]) * (m[0] + m[2]),
        )
    };
    [u / d, v / d, 0.0]
}

/// The equilateral triangle, bodies 0 → 1 → 2 anticlockwise or clockwise.
pub fn lagrange(m: [f64; 3], anticlockwise: bool) -> Direction {
    let total = m[0] + m[1] + m[2];
    let pairs = m[0] * m[1] + m[1] * m[2] + m[2] * m[0];
    let inner = m[0] + m[1];
    let root = libm::sqrt(m[0] * m[1] * m[2] * total);
    let u = m[0] * m[1] * total - m[2] * (m[0] * m[0] + m[0] * m[1] + m[1] * m[1]);
    let side = if anticlockwise { 1.0 } else { -1.0 };
    [
        u / inner / pairs,
        root * (m[0] - m[1]) / inner / pairs,
        side * libm::sqrt(3.0) * root / pairs,
    ]
}

/// The positive root of Euler's quintic: for bodies `a`, `b`, `c` in that order on a line, the distance from `b` to `c`
/// over that from `a` to `b` at which they turn as one.
pub fn euler_ratio(a: f64, b: f64, c: f64) -> f64 {
    let mut x = 1.0;
    for _ in 0..4 {
        let l = [3.0 * a + b, (3.0 * a + 2.0 * b) * x, (a + b) * x * x];
        let r = [b + c, (2.0 * b + 3.0 * c) * x, (b + 3.0 * c) * x * x];
        let left = l[0] + l[1] + l[2];
        let right = r[0] + r[1] + r[2];
        let slope = 3.0 + (l[1] + 2.0 * l[2]) / left - (r[1] + 2.0 * r[2]) / right;
        x *= libm::exp(libm::log(right / (left * x * x * x)) / slope);
    }
    x
}

/// Euler's collinear configuration with body `j` between the other two.
pub fn euler(m: [f64; 3], j: usize) -> Direction {
    let x = match j {
        0 => [1.0, 0.0, 1.0 + euler_ratio(m[1], m[0], m[2])],
        1 => [0.0, 1.0, 1.0 + euler_ratio(m[0], m[1], m[2])],
        _ => [0.0, 1.0 + euler_ratio(m[0], m[2], m[1]), 1.0],
    };
    let far = (m[0] + m[1]) * x[2] - m[0] * x[0] - m[1] * x[1];
    let t = far / (x[1] - x[0]) * libm::sqrt(m[2] / (m[0] * m[1] * (m[0] + m[1] + m[2])));
    let i = 1.0 + t * t;
    [(1.0 - t * t) / i, 2.0 * t / i, 0.0]
}

/// All eight: the collisions of pairs 0 to 2, Euler's with body 0 to 2 between, Lagrange's anticlockwise and clockwise.
pub fn physics(m: [f64; 3]) -> [Direction; 8] {
    [
        collision(m, 0),
        collision(m, 1),
        collision(m, 2),
        euler(m, 0),
        euler(m, 1),
        euler(m, 2),
        lagrange(m, true),
        lagrange(m, false),
    ]
}

// ── The nodes on them ─────────────────────────────────────────────────────────────────────────────────────────────

/// 0 at the nearest binary collision of masses `m`, ½ at most, at the poles: ½(1 − max n̂·b̂).
pub fn stability(n: Direction, m: [f64; 3]) -> f64 {
    let most = (0..3).map(|k| dot(n, collision(m, k))).fold(-1.0, f64::max);
    (0.5 * (1.0 - most)).clamp(0.0, 1.0)
}

/// 1 at the place `p`, 0 opposite it: ½(1 + n̂·p̂).
pub fn nearness(n: Direction, p: Direction) -> f64 {
    (0.5 * (1.0 + dot(n, p))).clamp(0.0, 1.0)
}

/// How much nearer the direction is to the nearest of `sites` than to the next, d₁ − d₂ of d = n̂·p̂, in [0, 1].
pub fn site_margin(n: Direction, sites: &[Direction]) -> f64 {
    let (mut first, mut second) = (-1.0, -1.0);
    for d in sites.iter().map(|&p| dot(n, p)) {
        if d > first {
            (first, second) = (d, first);
        } else if d > second {
            second = d;
        }
    }
    (first - second).clamp(0.0, 1.0)
}

/// Two unit directions at right angles to `n` and to each other.
pub fn tangents(n: Direction) -> [Direction; 2] {
    let cross = |a: Direction, b: Direction| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let axis = if n[2].abs() < 0.7 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = cross(axis, n);
    let r = libm::sqrt(dot(u, u));
    let u = u.map(|v| v / r);
    [u, cross(n, u)]
}

/// The length of the gradient of the colour `of` over the sphere at `n`, per radian, from steps of `step` radians along
/// [`tangents`], over √3 so that a grey's is its value's; 1 at `full` and past it.
pub fn gradient(of: &dyn Fn(Direction) -> [f64; 3], n: Direction, step: f64, full: f64) -> f64 {
    let here = of(n);
    let (s, c) = (libm::sin(step), libm::cos(step));
    let sum: f64 = tangents(n)
        .iter()
        .map(|t| {
            let there = of([0, 1, 2].map(|k| c * n[k] + s * t[k]));
            let d = [0, 1, 2].map(|k| there[k] - here[k]);
            dot(d, d)
        })
        .sum();
    (libm::sqrt(sum / 3.0) / (step * full)).min(1.0)
}
