//! The acute-angle Burrau charts' calibration evidence (REQ-CHART-045, REQ-CHART-046; R-71, R-133; chart_reference
//! §4.5): `θ_min` and `θ_max`, and `Φ_θ,L_z`'s `K` and `λ_L`, the constants register's proposed entries, measured
//! against what `Φ_θ,K` (the `θ × K` strip) and `Φ_θ,L_z` show at them.
//! - `burrau_acute_evidence`: the measurement, `fixtures/gates/burrau_acute/measurement.toml`, is this test's, within a
//!   relative 10⁻⁶, and the renders beside it are the PNGs it draws. Regenerate both with `PRIN_WRITE_BURRAU_ACUTE=1`.
//!   The bound share, a pixel count a platform's `sin`, `cos` or `powf` can move across `E = 0`, is checked within
//!   10⁻³ (a few pixels of 256²).
//!
//! **What it measures**, at the register's defaults (`Φ_θ,K` under the warp's `K_max` and `γ_K`, REQ-CHART-044),
//! through the decode stage's CPU dispatch, `engine::decode_dispatch::decode_only` (TASK-M2-06; R-133: decode-time
//! fields, no integrated field), and the same source at f32 for the f32 counts:
//! - `ν`, the lightest mass and `|U|` at `θ_min` and `θ_max` (`U` the configuration's potential, `I = 1`), and the
//!   row `t = (|U|/K_max)^{1/γ_K}` where `Φ_θ,K` reaches the escape energy `E = 0` at each: the strip's span in `E`;
//! - the share of the `θ × K` strip's 256² pixels that are bound, `E < 0`;
//! - on `Φ_θ,L_z`, the largest and least `E` (every system bound where the largest is negative), `2K/|U|` at both ends
//!   of the `θ` range, and the largest `|L_z(p)|/√(2K)` (the band reaching the feasible edge);
//! - the construction's infeasible pixels and the non-finite decodes on 257² grids with their edges, both charts, at
//!   f64 and f32: 0.
//!
//! **The renders** (8-bit grey PNGs, each panel 256 × 256, `u` across, `v` up): `theta_k_fields.png`, the `θ × K`
//! strip: bound (white), unbound (grey) or infeasible or non-finite (black); `E` from the strip's least to its largest,
//! black to white; the lightest mass, 0 to 1/3; `theta_lz_fields.png`, `Φ_θ,L_z`, the same first panel, `L_z(p)/√(2K)`
//! from −1 to 1, and `E` from its least to its largest; `theta_lz_coverage.png`, each `Φ_θ,L_z` pixel plotted at its
//! decode's `L_z(p)` across (`±1.1·√(2K)`) and its `θ` up, 256 × 256, with the feasible edges `L_z = ±√(2K)` in grey
//! one pixel outside them.

use std::path::{Path, PathBuf};

use engine::decode_dispatch::decode_only;
use kernel::chart::burrau_acute::{decode_theta_k, decode_theta_lz};
use kernel::chart::{BurrauThetaK, BurrauThetaLz, ChartDecode};
use kernel::decode::descriptor;
use kernel::decode::invariant::Outcome;
use kernel::generated::links::Defaults;
use kernel::stage::decode::DecodeOut;
use validation::decode_f32_eps::physics_key;
use validation::{
    negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
    BURRAU_THETA_MIN, GAMMA_K, K_MAX,
};

const DIR: &str = "fixtures/gates/burrau_acute";
const MEASUREMENT: &str = "measurement.toml";

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(DIR)
}

/// `Φ_θ,K` at the register's defaults.
fn theta_k() -> BurrauThetaK<f64> {
    BurrauThetaK {
        theta_range: [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()],
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    }
}

/// `Φ_θ,L_z` at the register's defaults.
fn theta_lz() -> BurrauThetaLz<f64> {
    BurrauThetaLz {
        theta_range: [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()],
        k: BURRAU_THETA_LZ_K.number(),
        lz_fraction: BURRAU_THETA_LZ_FRACTION.number(),
    }
}

/// The decode stage's CPU dispatch at `(u, v)` (`decode_only`, the physics kernel, the default links).
fn dispatch<C: ChartDecode>(chart: &C, u: f64, v: f64) -> DecodeOut<f64>
where
    f64: From<C::Param>,
{
    decode_only::<C, Defaults>(chart, [u, v], &physics_key()).expect("decode_only decodes")
}

/// `E = K₀ + V₀` of a decode.
fn energy(d: &DecodeOut<f64>) -> f64 {
    descriptor::energy(&d.descriptor)
}

/// `L_z(p) = Σ (rᵢ × pᵢ)_z` of a decode.
fn lz_of(d: &DecodeOut<f64>) -> f64 {
    (0..3)
        .map(|i| d.ic.r[i][0] * d.ic.p[i][1] - d.ic.r[i][1] * d.ic.p[i][0])
        .sum()
}

/// Whether every number of a decode's `(m, r, p)` is finite.
fn finite(d: &DecodeOut<f64>) -> bool {
    d.ic.m
        .iter()
        .chain(d.ic.r.iter().flatten())
        .chain(d.ic.p.iter().flatten())
        .all(|x| x.is_finite())
}

/// The `(u, v)` grid with `n` points per side, its edges included, row by row from `v = 0`.
fn grid(n: usize) -> impl Iterator<Item = (f64, f64)> {
    let at = move |i: usize| i as f64 / (n - 1) as f64;
    (0..n).flat_map(move |j| (0..n).map(move |i| (at(i), at(j))))
}

/// The infeasible pixels and the non-finite decodes of both charts on the 257² grid, at f64 (through the dispatch) and
/// f32 (the same source): `[θK f64, θK f32, θL_z f64, θL_z f32, non-finite]`.
fn counts() -> [f64; 5] {
    let (k, lz) = (theta_k(), theta_lz());
    let k32 = BurrauThetaK {
        theta_range: k.theta_range.map(|x| x as f32),
        k_max: k.k_max as f32,
        gamma_k: k.gamma_k as f32,
    };
    let lz32 = BurrauThetaLz {
        theta_range: lz.theta_range.map(|x| x as f32),
        k: lz.k as f32,
        lz_fraction: lz.lz_fraction as f32,
    };
    let mut c = [0.0; 5];
    for (u, v) in grid(257) {
        let (u32_, v32) = (u as f32, v as f32);
        c[0] += f64::from(u8::from(decode_theta_k(&k, u, v).1 != Outcome::Feasible));
        c[1] += f64::from(u8::from(
            decode_theta_k(&k32, u32_, v32).1 != Outcome::Feasible,
        ));
        c[2] += f64::from(u8::from(decode_theta_lz(&lz, u, v).1 != Outcome::Feasible));
        c[3] += f64::from(u8::from(
            decode_theta_lz(&lz32, u32_, v32).1 != Outcome::Feasible,
        ));
        let fine = finite(&dispatch(&k, u, v)) && finite(&dispatch(&lz, u, v));
        c[4] += f64::from(u8::from(!fine));
    }
    c
}

/// The measurement: each key, its value and what it is.
fn measure() -> Vec<(&'static str, f64, &'static str)> {
    let (k, lz) = (theta_k(), theta_lz());
    let at = |u: f64| dispatch(&k, u, 0.0);
    let (lo, hi) = (at(0.0), at(1.0));
    let light = |d: &DecodeOut<f64>| d.ic.m.iter().copied().fold(f64::INFINITY, f64::min);
    let u_abs = |d: &DecodeOut<f64>| -d.descriptor.V_0;
    let t_escape = |d: &DecodeOut<f64>| (u_abs(d) / k.k_max).powf(1.0 / k.gamma_k);
    let classical = BurrauThetaK {
        theta_range: [0.75f64.atan(); 2],
        ..k
    };
    let n = 256;
    let bound = grid(n)
        .filter(|&(u, v)| energy(&dispatch(&k, u, v)) < 0.0)
        .count() as f64
        / (n * n) as f64;
    let (mut e_lo, mut e_hi, mut span) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
    let root = (2.0 * lz.k).sqrt();
    for (u, v) in grid(n) {
        let d = dispatch(&lz, u, v);
        let e = energy(&d);
        e_lo = e_lo.min(e);
        e_hi = e_hi.max(e);
        span = span.max(lz_of(&d).abs() / root);
    }
    let c = counts();
    vec![
        (
            "theta_min",
            k.theta_range[0],
            "the proposed θ_min, rad (constants register, provisional until M2)",
        ),
        (
            "theta_max",
            k.theta_range[1],
            "the proposed θ_max, rad (constants register, provisional until M2)",
        ),
        (
            "k",
            lz.k,
            "the proposed K of Φ_θ,L_z (constants register, provisional until M2)",
        ),
        (
            "lz_fraction",
            lz.lz_fraction,
            "the proposed λ_L of Φ_θ,L_z (constants register, provisional until M2)",
        ),
        ("nu_theta_min", k.nu(0.0), "ν at θ_min"),
        ("nu_theta_max", k.nu(1.0), "ν at θ_max"),
        (
            "m_light_theta_min",
            light(&lo),
            "the lightest mass at θ_min",
        ),
        (
            "m_light_theta_max",
            light(&hi),
            "the lightest mass at θ_max",
        ),
        ("u_theta_min", u_abs(&lo), "|U| at θ_min, I = 1"),
        ("u_theta_max", u_abs(&hi), "|U| at θ_max, I = 1"),
        (
            "u_classical",
            u_abs(&dispatch(&classical, 0.0, 0.0)),
            "|U| at the classical θ = arctan(3/4)",
        ),
        (
            "t_escape_theta_min",
            t_escape(&lo),
            "the row v where E = 0 on Φ_θ,K at θ_min",
        ),
        (
            "t_escape_theta_max",
            t_escape(&hi),
            "the row v where E = 0 on Φ_θ,K at θ_max",
        ),
        (
            "bound_share_theta_k",
            bound,
            "share of Φ_θ,K's 256² pixels with E < 0",
        ),
        (
            "e_max_theta_lz",
            e_hi,
            "the largest E over Φ_θ,L_z's 256² pixels",
        ),
        (
            "e_min_theta_lz",
            e_lo,
            "the least E over Φ_θ,L_z's 256² pixels",
        ),
        (
            "two_k_over_u_theta_min",
            2.0 * lz.k / u_abs(&lo),
            "2K/|U| on Φ_θ,L_z at θ_min",
        ),
        (
            "two_k_over_u_theta_max",
            2.0 * lz.k / u_abs(&hi),
            "2K/|U| on Φ_θ,L_z at θ_max",
        ),
        (
            "lz_span",
            span,
            "the largest |L_z(p)|/√(2K) over Φ_θ,L_z's 256² pixels",
        ),
        (
            "infeasible_theta_k_f64",
            c[0],
            "infeasible pixels of Φ_θ,K, 257² with edges, f64",
        ),
        ("infeasible_theta_k_f32", c[1], "the same, f32"),
        (
            "infeasible_theta_lz_f64",
            c[2],
            "infeasible pixels of Φ_θ,L_z, 257² with edges, f64",
        ),
        ("infeasible_theta_lz_f32", c[3], "the same, f32"),
        (
            "nonfinite_f64",
            c[4],
            "non-finite decodes, both charts, 257² with edges, f64",
        ),
    ]
}

/// The measurement file's text for `values`.
fn measurement_text(values: &[(&str, f64, &str)]) -> String {
    let mut s = String::from(
        "# The acute-angle Burrau charts' calibration evidence (REQ-CHART-045, REQ-CHART-046; R-71, R-133): θ_min,\n\
         # θ_max, and Φ_θ,L_z's K and λ_L, proposed in the constants register, provisional until the M2 gate.\n\
         # Measured by crates/validation/tests/burrau_acute.rs, burrau_acute_evidence, through the decode stage's CPU\n\
         # dispatch (decode_only) and the same source at f32; regenerate with PRIN_WRITE_BURRAU_ACUTE=1, which also\n\
         # redraws the renders beside it. Compared at a relative 1e-6, except the bound share, a pixel count, at an\n\
         # absolute 1e-3.\n",
    );
    for (k, v, what) in values {
        s.push_str(&format!("{k} = {v:e}  # {what}\n"));
    }
    s
}

/// The number `text` holds at `k`.
fn held(text: &str, k: &str) -> f64 {
    let line = text
        .lines()
        .find(|l| l.split('=').next().is_some_and(|key| key.trim() == k))
        .unwrap_or_else(|| panic!("{MEASUREMENT}: no `{k}`"));
    line.split('=')
        .nth(1)
        .and_then(|r| r.split('#').next())
        .map(str::trim)
        .and_then(|r| r.parse().ok())
        .unwrap_or_else(|| panic!("{MEASUREMENT}: `{k}` holds no number"))
}

/// Each key of `text` holds its measured value within a relative 10⁻⁶, the bound share within an absolute 10⁻³; and
/// the measurement shows what it is evidence of: every `Φ_θ,L_z` system bound, the band reaching `√(2K)` and no
/// further, `Φ_θ,K`'s `E = 0` row inside the strip at both ends, and no infeasible or non-finite pixel.
fn check_measurement(text: &str, values: &[(&str, f64, &str)]) {
    for (k, v, _) in values {
        let held = held(text, k);
        let tol = if *k == "bound_share_theta_k" {
            1e-3
        } else {
            1e-6 * v.abs()
        };
        assert!(
            (held - v).abs() <= tol,
            "{MEASUREMENT}: `{k}` holds {held:e}, measured {v:e}"
        );
    }
    let get = |k: &str| {
        values
            .iter()
            .find(|(key, _, _)| *key == k)
            .map(|(_, v, _)| *v)
            .unwrap_or_else(|| panic!("no measured `{k}`"))
    };
    assert!(get("e_max_theta_lz") < 0.0, "a Φ_θ,L_z system is unbound");
    let span = get("lz_span");
    assert!(
        (span - 1.0).abs() <= 1e-12,
        "the L_z band reaches {span} of √(2K)"
    );
    for k in ["t_escape_theta_min", "t_escape_theta_max"] {
        assert!(get(k) > 0.0 && get(k) < 1.0, "`{k}` is outside the strip");
    }
    for k in [
        "infeasible_theta_k_f64",
        "infeasible_theta_k_f32",
        "infeasible_theta_lz_f64",
        "infeasible_theta_lz_f32",
        "nonfinite_f64",
    ] {
        assert_eq!(get(k), 0.0, "`{k}`");
    }
}

// ── The renders ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A grey image, `w` × `h`, row 0 at the top.
struct Image {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Image {
    fn new(w: usize, h: usize, fill: u8) -> Self {
        Image {
            w,
            h,
            px: vec![fill; w * h],
        }
    }

    /// Sets the pixel at `(x, y)`, `y` up from the bottom, both in `[0, 1]`, if inside.
    fn plot(&mut self, x: f64, y: f64, v: u8) {
        if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) {
            let i = ((x * (self.w - 1) as f64).round()) as usize;
            let j = self.h - 1 - ((y * (self.h - 1) as f64).round()) as usize;
            self.px[j * self.w + i] = v;
        }
    }

    fn write(&self, path: &Path) {
        let file = std::fs::File::create(path).expect("the render writes");
        let mut e = png::Encoder::new(std::io::BufWriter::new(file), self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("the PNG header");
        w.write_image_data(&self.px).expect("the PNG data");
    }
}

/// `x` mapped from `[lo, hi]` to a grey level.
fn grey(x: f64, lo: f64, hi: f64) -> u8 {
    ((x - lo) / (hi - lo) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The first panel's level: white for a bound decode, grey for an unbound one, black for an infeasible or non-finite.
fn state(d: &DecodeOut<f64>, feasible: bool) -> u8 {
    if !(feasible && finite(d)) {
        0
    } else if energy(d) < 0.0 {
        255
    } else {
        128
    }
}

/// A three-panel image: `n` × `n` panels side by side, 8 pixels apart; `levels(u, v)` gives a pixel's three levels.
fn panels(n: usize, levels: impl Fn(f64, f64) -> [u8; 3]) -> Image {
    let mut img = Image::new(3 * n + 16, n, 0);
    for (q, (u, v)) in grid(n).enumerate() {
        let (j, i) = (q / n, q % n);
        let row = n - 1 - j;
        for (panel, level) in levels(u, v).into_iter().enumerate() {
            img.px[row * img.w + panel * (n + 8) + i] = level;
        }
    }
    img
}

/// The three renders, from the f64 dispatch at the register's defaults, 256 × 256 per panel.
fn renders() -> [(&'static str, Image); 3] {
    let (k, lz) = (theta_k(), theta_lz());
    let n = 256;
    let range = |f: &dyn Fn(f64, f64) -> f64| {
        grid(n)
            .map(|(u, v)| f(u, v))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            })
    };
    let (ek_lo, ek_hi) = range(&|u, v| energy(&dispatch(&k, u, v)));
    let (el_lo, el_hi) = range(&|u, v| energy(&dispatch(&lz, u, v)));
    let third = 1.0 / 3.0;
    let k_fields = panels(n, |u, v| {
        let d = dispatch(&k, u, v);
        let feasible = decode_theta_k(&k, u, v).1 == Outcome::Feasible;
        let light = d.ic.m.iter().copied().fold(f64::INFINITY, f64::min);
        [
            state(&d, feasible),
            grey(energy(&d), ek_lo, ek_hi),
            grey(light, 0.0, third),
        ]
    });
    let root = (2.0 * lz.k).sqrt();
    let lz_fields = panels(n, |u, v| {
        let d = dispatch(&lz, u, v);
        let feasible = decode_theta_lz(&lz, u, v).1 == Outcome::Feasible;
        [
            state(&d, feasible),
            grey(lz_of(&d) / root, -1.0, 1.0),
            grey(energy(&d), el_lo, el_hi),
        ]
    });
    let mut coverage = Image::new(n, n, 0);
    let x = |l: f64| (l / (1.1 * root) + 1.0) / 2.0;
    for (u, v) in grid(n) {
        coverage.plot(x(lz_of(&dispatch(&lz, u, v))), u, 255);
    }
    for y in 0..n {
        for edge in [-1.0, 1.0] {
            coverage.plot(
                x(edge * root * (1.0 + 1.0 / n as f64)),
                y as f64 / (n - 1) as f64,
                128,
            );
        }
    }
    [
        ("theta_k_fields.png", k_fields),
        ("theta_lz_fields.png", lz_fields),
        ("theta_lz_coverage.png", coverage),
    ]
}

#[test]
fn burrau_acute_evidence() {
    let dir = dir();
    let values = measure();
    let images = renders();
    if std::env::var_os("PRIN_WRITE_BURRAU_ACUTE").is_some() {
        std::fs::create_dir_all(&dir).expect("the evidence directory");
        std::fs::write(dir.join(MEASUREMENT), measurement_text(&values))
            .expect("the measurement writes");
        for (name, image) in &images {
            image.write(&dir.join(name));
        }
    }
    let text = std::fs::read_to_string(dir.join(MEASUREMENT)).expect("the measurement reads");
    check_measurement(&text, &values);
    for (name, image) in &images {
        let file = std::fs::File::open(dir.join(name)).expect("the render reads");
        let info = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .expect("the render is a PNG")
            .info()
            .clone();
        assert_eq!(
            (info.width as usize, info.height as usize),
            (image.w, image.h),
            "{name}'s size"
        );
    }
    for (k, v, _) in &values {
        eprintln!("burrau_acute_evidence: {k} = {v:e}");
    }
}

negative_control!(
    burrau_acute_evidence,
    "a measurement file holding another θ_max must fail",
    expected = "`theta_max` holds 1e0, measured",
    check_measurement("theta_max = 1e0\n", &[("theta_max", 1.539052963256836, "")])
);

/// The calibration proposals are registered as proposals and the evidence supports them.
mod calibrations {
    use std::f64::consts::FRAC_PI_2;
    use std::path::PathBuf;

    use ledger::constants::{Citation, ConstantBuilder, Value};
    use validation::{
        negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
        BURRAU_THETA_MIN, EUCLID_NU_MAX, GAMMA_K, K_MAX,
    };

    const REL: f64 = 1e-6;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/gates/burrau_acute")
    }

    /// The measurement file's `key`, parsed from `key = value  # …`.
    fn held(text: &str, key: &str) -> f64 {
        text.lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .find_map(|l| {
                let (k, rest) = l.split_once('=')?;
                (k.trim() == key).then(|| {
                    rest.split('#')
                        .next()
                        .unwrap()
                        .trim()
                        .parse::<f64>()
                        .unwrap()
                })
            })
            .unwrap_or_else(|| panic!("the measurement holds no `{key}`"))
    }

    fn measurement() -> String {
        std::fs::read_to_string(dir().join("measurement.toml")).expect("the measurement reads")
    }

    fn close(got: f64, want: f64, what: &str) {
        assert!(
            (got - want).abs() <= REL * want.abs().max(1e-12),
            "{what}: {got} vs {want}"
        );
    }

    // ── calibration_register ─────────────────────────────────────────────────────────────────────────────────

    fn check_entry(k: &ConstantBuilder, requirement: &str) {
        assert_eq!(
            k.provisional,
            Some("M2"),
            "`{}` is not provisional until M2",
            k.name
        );
        assert_eq!(
            k.citation,
            Some(Citation::Calibration(match requirement {
                "REQ-CHART-045" => "REQ-CHART-045",
                _ => "REQ-CHART-046",
            })),
            "`{}` does not cite {requirement}",
            k.name
        );
        assert!(
            matches!(k.value, Some(Value::Exact(_))),
            "`{}` holds no proposed number",
            k.name
        );
    }

    fn check_register(entries: [(&ConstantBuilder, &str); 4], text: &str) {
        for (k, req) in entries {
            check_entry(k, req);
        }
        let (lo, hi) = (BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number());
        for (l, h, w) in [(lo, hi, "f64"), (lo as f32 as f64, hi as f32 as f64, "f32")] {
            assert!(
                l > 0.0 && l < h && h < FRAC_PI_2,
                "the θ range at {w} is not inside (0, π/2): [{l}, {h}]"
            );
        }
        let (k, f) = (
            BURRAU_THETA_LZ_K.number(),
            BURRAU_THETA_LZ_FRACTION.number(),
        );
        assert!(k > 0.0, "K = {k}");
        assert!(f > 0.0 && f <= 1.0, "λ_L = {f} is outside (0, 1]");
        close(held(text, "theta_min"), lo, "the measurement's θ_min");
        close(held(text, "theta_max"), hi, "the measurement's θ_max");
        close(held(text, "k"), k, "the measurement's K");
        close(held(text, "lz_fraction"), f, "the measurement's λ_L");
    }

    #[test]
    fn calibration_register() {
        check_register(
            [
                (&BURRAU_THETA_MIN, "REQ-CHART-045"),
                (&BURRAU_THETA_MAX, "REQ-CHART-045"),
                (&BURRAU_THETA_LZ_K, "REQ-CHART-046"),
                (&BURRAU_THETA_LZ_FRACTION, "REQ-CHART-046"),
            ],
            &measurement(),
        );
    }

    negative_control!(
        calibration_register,
        "the warp's K_max, which cites another requirement, is not the Lz bound's",
        expected = "does not cite REQ-CHART-046",
        check_register(
            [
                (&BURRAU_THETA_MIN, "REQ-CHART-045"),
                (&BURRAU_THETA_MAX, "REQ-CHART-045"),
                (&K_MAX, "REQ-CHART-046"),
                (&BURRAU_THETA_LZ_FRACTION, "REQ-CHART-046"),
            ],
            &measurement()
        )
    );

    // ── Physics, recomputed here ─────────────────────────────────────────────────────────────────────────────────────

    /// `ν(θ) = sec θ − tan θ`.
    fn nu(theta: f64) -> f64 {
        1.0 / theta.cos() - theta.tan()
    }

    /// §4.2's system at `ν`: masses `(c, b, a)/(a + b + c)` and the triangle `r₀ = 0`, `r₁ = (a, 0)`, `r₂ = (0, b)`.
    fn system(nu: f64) -> ([f64; 3], [[f64; 2]; 3]) {
        let (a, b, c) = (1.0 - nu * nu, 2.0 * nu, 1.0 + nu * nu);
        let p = a + b + c;
        ([c / p, b / p, a / p], [[0.0, 0.0], [a, 0.0], [0.0, b]])
    }

    /// `|U|` at `I = 1` (G = 1): `Σ mᵢmⱼ/rᵢⱼ` times `√I` of the raw triangle about its CoM (`U ∝ 1/ℓ`, `I ∝ ℓ²`).
    fn u_abs(theta: f64) -> f64 {
        let (m, r) = system(nu(theta));
        let com = [0, 1].map(|x| (0..3).map(|i| m[i] * r[i][x]).sum::<f64>());
        let inertia: f64 = (0..3)
            .map(|i| m[i] * ((r[i][0] - com[0]).powi(2) + (r[i][1] - com[1]).powi(2)))
            .sum();
        let mut u = 0.0;
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let d = ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
            u += m[i] * m[j] / d;
        }
        u * inertia.sqrt()
    }

    /// The `θ × K` strip's `E = 0` row at `θ`: `K_max·v^γ_K = |U|`.
    fn v_escape(theta: f64) -> f64 {
        (u_abs(theta) / K_MAX.number()).powf(1.0 / GAMMA_K.number())
    }

    fn check_physics(text: &str, u_of: fn(f64) -> f64) {
        let (lo, hi) = (BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number());
        close(held(text, "nu_theta_min"), nu(lo), "ν(θ_min)");
        close(held(text, "nu_theta_max"), nu(hi), "ν(θ_max)");
        let light = |t: f64| system(nu(t)).0.into_iter().fold(f64::INFINITY, f64::min);
        close(
            held(text, "m_light_theta_min"),
            light(lo),
            "the lightest mass at θ_min",
        );
        close(
            held(text, "m_light_theta_max"),
            light(hi),
            "the lightest mass at θ_max",
        );
        close(held(text, "u_theta_min"), u_of(lo), "|U| at θ_min");
        close(held(text, "u_theta_max"), u_of(hi), "|U| at θ_max");
        close(
            held(text, "u_classical"),
            u_of(0.75f64.atan()),
            "|U| at arctan(3/4)",
        );
        close(
            held(text, "t_escape_theta_min"),
            v_escape(lo),
            "the E = 0 row at θ_min",
        );
        close(
            held(text, "t_escape_theta_max"),
            v_escape(hi),
            "the E = 0 row at θ_max",
        );
        // The stated rationale: θ_min is the Euclid plane's ν_max's acute angle (to f32), θ_max its leg swap π/2 − θ_min
        // (to f32), so the range is symmetric about π/4 and holds both labellings of every triangle in it.
        let nu_max = EUCLID_NU_MAX.number();
        let theta_euclid = ((1.0 - nu_max * nu_max) / (2.0 * nu_max)).atan();
        assert!(
            (lo - theta_euclid).abs() <= f32::EPSILON as f64 * theta_euclid,
            "θ_min {lo} is not the acute angle of ν_max = {nu_max}, {theta_euclid}"
        );
        assert!(
            (lo + hi - FRAC_PI_2).abs() <= f32::EPSILON as f64 * hi,
            "θ_max {hi} is not π/2 − θ_min"
        );
        // The leg swap's ends are one triangle: the same lightest mass and the same |U|.
        close(
            light(hi),
            light(lo),
            "the lightest mass at θ_max against θ_min",
        );
        close(u_of(hi), u_of(lo), "|U| at θ_max against θ_min");
        // K below |U| at every θ of the range: every Φ_θ,L_z system bound; E extremes K − |U|.
        let k = BURRAU_THETA_LZ_K.number();
        let umin = (0..=4096)
            .map(|i| u_of(lo + (hi - lo) * i as f64 / 4096.0))
            .fold(f64::INFINITY, f64::min);
        assert!(
            k < umin,
            "K = {k} is not below |U| = {umin} somewhere on the range"
        );
        // The measured extremes are over the 256 columns `u = i/255`: |U|'s least, at π/4, falls between two of them,
        // so they are recomputed there, not on the fine sweep.
        let (cmin, cmax) = (0..256)
            .map(|i| u_of(lo + (hi - lo) * i as f64 / 255.0))
            .fold((f64::INFINITY, 0.0f64), |(a, b), x| (a.min(x), b.max(x)));
        close(
            held(text, "e_max_theta_lz"),
            k - cmin,
            "Φ_θ,L_z's largest E",
        );
        close(held(text, "e_min_theta_lz"), k - cmax, "Φ_θ,L_z's least E");
        close(
            held(text, "two_k_over_u_theta_min"),
            2.0 * k / u_of(lo),
            "2K/|U| at θ_min",
        );
        close(
            held(text, "two_k_over_u_theta_max"),
            2.0 * k / u_of(hi),
            "2K/|U| at θ_max",
        );
        // The bound share, a 256² pixel count, against its converged value (pitfalls §3: a quantity quoted from one
        // sampling must agree with the refined one): the area under `min(v*(θ(u)), 1)`, by a 65536-point midpoint rule.
        // A column's count is within one pixel of `v*`, so the two agree within `1/256`.
        let fine = 65536;
        let area: f64 = (0..fine)
            .map(|i| v_escape(lo + (hi - lo) * (i as f64 + 0.5) / fine as f64).min(1.0))
            .sum::<f64>()
            / fine as f64;
        let share = held(text, "bound_share_theta_k");
        assert!(
            (share - area).abs() <= 1.0 / 256.0,
            "the bound share {share} does not converge to the strip's bound area {area}"
        );
        for key in [
            "infeasible_theta_k_f64",
            "infeasible_theta_k_f32",
            "infeasible_theta_lz_f64",
            "infeasible_theta_lz_f32",
            "nonfinite_f64",
        ] {
            assert_eq!(held(text, key), 0.0, "`{key}` is not 0");
        }
    }

    #[test]
    fn calibration_physics() {
        check_physics(&measurement(), u_abs);
    }

    negative_control!(
        calibration_physics,
        "a potential without the I = 1 scale gauge is not the measurement's |U|",
        expected = "|U| at θ_min",
        check_physics(&measurement(), |t| u_abs(t) / 2.0)
    );

    // ── calibration_renders ──────────────────────────────────────────────────────────────────────────────────

    struct Gray {
        w: usize,
        h: usize,
        px: Vec<u8>,
    }

    fn read_png(name: &str) -> Gray {
        let file = std::fs::File::open(dir().join(name)).expect("the render reads");
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .expect("a PNG");
        let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut buf).expect("a frame");
        assert_eq!(info.color_type, png::ColorType::Grayscale, "{name} is grey");
        assert_eq!(info.bit_depth, png::BitDepth::Eight, "{name} is 8-bit");
        buf.truncate(info.buffer_size());
        Gray {
            w: info.width as usize,
            h: info.height as usize,
            px: buf,
        }
    }

    const N: usize = 256;

    /// The level of panel `panel`'s pixel `(i, j)`, `i` across (`u`), `j` up (`v`).
    fn level(img: &Gray, panel: usize, i: usize, j: usize) -> u8 {
        img.px[(img.h - 1 - j) * img.w + panel * (N + 8) + i]
    }

    fn at(i: usize) -> f64 {
        i as f64 / (N - 1) as f64
    }

    /// The `θ × K` render's first panel against `v*(θ(u))`: white below, grey above, never black.
    fn check_theta_k_render(img: &Gray, theta_range: [f64; 2]) {
        assert_eq!((img.w, img.h), (3 * N + 16, N), "theta_k_fields.png's size");
        let [lo, hi] = theta_range;
        for i in 0..N {
            let v_star = v_escape(lo + (hi - lo) * at(i));
            for j in 0..N {
                let l = level(img, 0, i, j);
                assert_ne!(
                    l, 0,
                    "the θ × K strip shows an infeasible pixel at ({i}, {j})"
                );
                if (at(j) - v_star).abs() <= 2.0 / (N - 1) as f64 {
                    continue;
                }
                let want = if at(j) < v_star { 255 } else { 128 };
                assert_eq!(
                    l, want,
                    "the θ × K strip's bound/unbound state at column {i}, row {j} (v* = {v_star})"
                );
            }
        }
    }

    #[test]
    fn calibration_renders() {
        let range = [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()];
        check_theta_k_render(&read_png("theta_k_fields.png"), range);

        let lz = read_png("theta_lz_fields.png");
        assert_eq!((lz.w, lz.h), (3 * N + 16, N), "theta_lz_fields.png's size");
        let f = BURRAU_THETA_LZ_FRACTION.number();
        for i in 0..N {
            for j in 0..N {
                assert_eq!(
                    level(&lz, 0, i, j),
                    255,
                    "Φ_θ,L_z is not feasible and bound at ({i}, {j})"
                );
                let want = ((2.0 * at(j) - 1.0) * f + 1.0) / 2.0 * 255.0;
                assert!(
                    (level(&lz, 1, i, j) as f64 - want).abs() <= 2.0,
                    "Φ_θ,L_z's L_z panel at ({i}, {j}) is not (2v − 1)·λ_L"
                );
            }
        }

        // The coverage plot: L_z(p) across at ±1.1·√(2K); every plotted (white) pixel inside |L_z| ≤ √(2IK).
        let cov = read_png("theta_lz_coverage.png");
        assert_eq!((cov.w, cov.h), (N, N), "theta_lz_coverage.png's size");
        let x = |l: f64| (l / 1.1 + 1.0) / 2.0 * (N - 1) as f64;
        let (left, right) = (x(-1.0).floor() as usize, x(1.0).ceil() as usize);
        let mut white = 0;
        for row in 0..N {
            for col in 0..N {
                if cov.px[row * N + col] == 255 {
                    white += 1;
                    assert!(
                    (left..=right).contains(&col),
                    "a coverage pixel at column {col} lies outside |L_z| ≤ √(2IK) ({left}..={right})"
                );
                }
            }
        }
        // λ_L = 1: the band reaches both feasible edges on every θ row.
        for row in 0..N {
            let line = &cov.px[row * N..(row + 1) * N];
            assert!(
                line[left..=left + 1].contains(&255) && line[right - 1..=right].contains(&255),
                "row {row} of the coverage does not reach both edges"
            );
        }
        assert!(white > 0);
    }

    negative_control!(
    calibration_renders,
    "the θ × K render read against another θ range (θ_max = π/8) is not the render at the proposed defaults",
    expected = "bound/unbound state",
    check_theta_k_render(
        &read_png("theta_k_fields.png"),
        [BURRAU_THETA_MIN.number(), std::f64::consts::FRAC_PI_8]
    )
);
}

/// The mass floors and the pair-weight bound the conditioning term rests on.
mod mass_floors {
    use kernel::chart::burrau::{acute_angle, embed};
    use render::presets::agreement;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2};
    use validation::negative_control;

    /// §6's least mass at the Euclid plane's default range and the acute-angle axis's proposed `θ_min`.
    const FLOOR_1_64: f64 = 1.0 / 64.0;

    /// `ν(θ)`, chart_reference §4.3's inverse of the acute angle.
    fn nu_of_theta(theta: f64) -> f64 {
        theta.cos() / (1.0 + theta.sin())
    }

    /// §6's masses at `ν`, against the embed's, and their least.
    fn checked_least(nu: f64) -> f64 {
        let m = embed(nu).m;
        let want = [
            (1.0 + nu * nu) / (2.0 + 2.0 * nu),
            nu / (1.0 + nu),
            (1.0 - nu) / 2.0,
        ];
        for i in 0..3 {
            assert!(
                (m[i] - want[i]).abs() <= 1e-15,
                "ν = {nu}: m[{i}] = {} against §6's {}",
                m[i],
                want[i]
            );
        }
        assert!(
            want[0] >= SQRT_2 - 1.0 - 1e-15,
            "ν = {nu}: the first mass {} is under √2 − 1",
            want[0]
        );
        m[0].min(m[1]).min(m[2])
    }

    fn check_floors(claimed: f64) {
        const N: usize = 4096;
        let (lo, hi) = (1.0f64 / 32.0, 31.0f64 / 32.0);
        let closed = (lo / (1.0 + lo)).min((1.0 - hi) / 2.0);
        assert!(
            (closed - FLOOR_1_64).abs() <= 1e-15,
            "the closed form {closed} is not 1/64"
        );

        let mut least = f64::INFINITY;
        for i in 0..=N {
            least = least.min(checked_least(lo + (hi - lo) * i as f64 / N as f64));
        }
        assert!(
            (least - closed).abs() <= 1e-12,
            "Euclid plane: the least mass {least} is not {closed}"
        );
        assert!(
            least >= claimed - 1e-12,
            "Euclid plane: the least mass {least} is under the floor {claimed}"
        );

        let theta_min = acute_angle(hi);
        assert!(
            (nu_of_theta(theta_min) - hi).abs() <= 1e-14,
            "ν(θ) does not invert the acute angle"
        );
        assert!(
            (nu_of_theta(FRAC_PI_4) - (SQRT_2 - 1.0)).abs() <= 1e-15,
            "ν(π/4) is not √2 − 1"
        );
        let (mut least, mut last) = (f64::INFINITY, f64::INFINITY);
        let theta_max = FRAC_PI_2 - theta_min;
        for i in 0..=N {
            let nu = nu_of_theta(theta_min + (theta_max - theta_min) * i as f64 / N as f64);
            assert!(
                nu < last && nu > 0.0 && nu < 1.0,
                "ν(θ) = {nu}, after {last}"
            );
            last = nu;
            least = least.min(checked_least(nu));
        }
        let closed = (1.0 - nu_of_theta(theta_min)) / 2.0;
        assert!(
            (least - closed).abs() <= 1e-12,
            "acute angle: the least mass {least} is not {closed}"
        );
        assert!(
            least >= claimed - 1e-12,
            "acute angle: the least mass {least} is under the floor {claimed}"
        );
    }

    #[test]
    fn burrau_floors() {
        check_floors(FLOOR_1_64);
    }

    negative_control!(
        burrau_floors,
        "a claimed floor of 1/32 is above the ranges' least mass",
        expected = "is under the floor",
        check_floors(1.0 / 32.0)
    );

    /// A system moved to the centre of mass and scaled to `I = 1`.
    fn normalised(m: [f64; 3], mut r: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
        for axis in 0..2 {
            let c: f64 = (0..3).map(|i| m[i] * r[i][axis]).sum();
            for p in &mut r {
                p[axis] -= c;
            }
        }
        let inertia: f64 = (0..3)
            .map(|i| m[i] * (r[i][0].powi(2) + r[i][1].powi(2)))
            .sum();
        r.map(|p| p.map(|x| x / inertia.sqrt()))
    }

    fn norm_inf(p: [f64; 2]) -> f64 {
        p[0].abs().max(p[1].abs())
    }

    fn check_system(m: [f64; 3], r: [[f64; 2]; 3], coefficient: f64) {
        for k in 0..3 {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let w = norm_inf(r[i]) + norm_inf(r[j]);
            let bound = coefficient * m[k].sqrt();
            // The one rounding allowance: the systems are f64, at relative eps.
            assert!(
                w >= bound * (1.0 - 1e-12),
                "m = {m:?}, r = {r:?}: w = {w} under the bound {bound} at k = {k}"
            );
            let euclid = (r[k][0].powi(2) + r[k][1].powi(2)).sqrt();
            assert!(
                euclid <= (1.0 + 1e-12) / m[k].sqrt(),
                "m = {m:?}: ‖r[{k}]‖ = {euclid} over 1/√m"
            );
        }
    }

    /// The bound's tight case: body 0 holds nearly all the mass, body 1 lies at the origin, and bodies 0 and 2 on the 45°
    /// line, so `w₀₁ = ‖r₀‖∞` is close to `√(m₂/2)`.
    fn tight(e: f64) -> ([f64; 3], [[f64; 2]; 3]) {
        let m = [1.0 - 2.0 * e, e, e];
        let along = -m[0] / m[2];
        let scale = 1.0 / (m[0] + m[2] * along * along).sqrt() / SQRT_2;
        (
            m,
            [[scale, scale], [0.0, 0.0], [along * scale, along * scale]],
        )
    }

    fn check_bound(coefficient: f64) {
        for e in [2f64.powi(-62), 2.5e-13, 2e-9, 1e-4, 1.0 / 64.0] {
            let (m, r) = tight(e);
            check_system(m, r, coefficient);
        }
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut unit = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..20_000 {
            // Log-uniform masses from 2⁻⁶² up, summing to 1.
            let a = 2f64.powf(-62.0 * unit());
            let b = 2f64.powf(-62.0 * unit());
            let total = 1.0 + a + b;
            let m = [1.0 / total, a / total, b / total];
            let mut c = || 2.0 * unit() - 1.0;
            let r = [[c(), c()], [c(), c()], [c(), c()]];
            // Every labelling, so the small masses fall on each body in turn.
            check_system(m, normalised(m, r), coefficient);
            let m = [m[1], m[2], m[0]];
            check_system(m, normalised(m, r), coefficient);
        }
    }

    #[test]
    fn separation_scale_bound() {
        check_bound(0.5);
        // At the least mass §6 names, √m_k/2 is δ: no such system's floor reaches δ.
        assert_eq!(
            2f64.powi(-62).sqrt() / 2.0,
            f64::from(agreement::FLOOR),
            "√(2⁻⁶²)/2 is not agreement::FLOOR"
        );
    }

    negative_control!(
        separation_scale_bound,
        "the coefficient 3/4 is over the tight case's 1/√2",
        expected = "under the bound",
        check_bound(0.75)
    );
}
