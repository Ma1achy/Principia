//! The live shape readout's map, `kernel::driver::shape::shape`, the one the wrapper derives each macro-step from the
//! positions and masses alone (dd_integrator §3.7, §5 test 9):
//! - `shape_identities`: `‖n‖ = 1` on random configurations under random masses; the equilateral triangle at equal
//!   masses is a pole, `n_w = +1` anticlockwise and `−1` clockwise, turned, scaled and moved; a collinear configuration
//!   is on the equator, `n_w = 0`; and `n` agrees with the IC Inspector's `shapePoint` on 5,000 random ICs
//!   (`fixtures/ic_inspector/shape_live.json`, from the inspector's own script) to f64 round-off, `shape_vec_js_tol`,
//!   after the mirror fold (the inspector canonicalises to `w ≥ 0`, so `w` is compared in magnitude). Each at f64, and
//!   the identities at f32 too.
//!
//! The tolerances of the identities are multiples of the precision's epsilon, as `shape_sphere.rs`'s; the inspector's
//! is the register's `shape_vec_js_tol`.

use std::path::Path;

use kernel::driver::shape::shape;
use kernel::real::IeeeBits;
use kernel::Real;
use spirv_std::num_traits::Float;
use validation::decode_f32_eps::SplitMix;
use validation::{negative_control, SHAPE_VEC_JS_TOL};

/// A uniform `[0, 1)` draw from the stream, its top 53 bits.
trait Unit {
    fn next_f64(&mut self) -> f64;
}

impl Unit for SplitMix {
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The register's `shape_vec_js_tol`, the inspector comparison's tolerance.
const JS_TOL: f64 = SHAPE_VEC_JS_TOL.number();

/// The map under test, at f64: the readout's, or a control's.
type Map = fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3];

/// `x` at `R`.
fn real<R: Real + Float>(x: f64) -> R {
    <R as spirv_std::num_traits::NumCast>::from(x).expect("a finite f64")
}

/// Random masses summing to 1, each at least 0.02.
fn masses(rng: &mut SplitMix) -> [f64; 3] {
    let w = [
        0.02 + rng.next_f64(),
        0.02 + rng.next_f64(),
        0.02 + rng.next_f64(),
    ];
    let s = w[0] + w[1] + w[2];
    [w[0] / s, w[1] / s, w[2] / s]
}

/// `r` turned by `a`, scaled by `k` and moved by `t`.
fn moved(r: [[f64; 2]; 3], a: f64, k: f64, t: [f64; 2]) -> [[f64; 2]; 3] {
    let (s, c) = a.sin_cos();
    r.map(|[x, y]| [k * (c * x - s * y) + t[0], k * (s * x + c * y) + t[1]])
}

/// `r` and `m` at `R`.
fn at<R: Real + Float>(r: [[f64; 2]; 3], m: [f64; 3]) -> ([[R; 2]; 3], [R; 3]) {
    (r.map(|v| v.map(real)), m.map(real))
}

/// `n` at `R`, widened.
fn shape_at<R: Real + Float + IeeeBits + Into<f64>>(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
    let (r, m) = at::<R>(r, m);
    shape(r, m).map(Into::into)
}

/// The identities at `R`, each within `k` of its precision's epsilon `eps`: `‖n‖ = 1`, the equilateral poles at equal
/// masses, the collinear equator. Returns the worst `|‖n‖ − 1|`, pole and equator errors, in units of `eps`.
fn check_identities(map: Map, eps: f64, k: f64) -> [f64; 3] {
    let mut rng = SplitMix::new(42);
    let mut worst = [0.0f64; 3];
    for _ in 0..2000 {
        let m = masses(&mut rng);
        let r = [0, 1, 2].map(|_| [2.0 * rng.next_f64() - 1.0, 2.0 * rng.next_f64() - 1.0]);
        let n = map(r, m);
        let norm = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!(
            (norm - 1.0).abs() <= k * eps,
            "‖n‖ = {norm} at {r:?}, masses {m:?}: off 1 by {:e}",
            (norm - 1.0).abs()
        );
        worst[0] = worst[0].max((norm - 1.0).abs() / eps);
    }
    let equal = [1.0 / 3.0; 3];
    for _ in 0..500 {
        let (a, scale, t) = (
            6.3 * rng.next_f64(),
            0.1 + 10.0 * rng.next_f64(),
            [rng.next_f64() - 0.5, rng.next_f64() - 0.5],
        );
        for sign in [1.0, -1.0] {
            let tri = [[0.0, 0.0], [1.0, 0.0], [0.5, sign * 3f64.sqrt() / 2.0]];
            let n = map(moved(tri, a, scale, t), equal);
            let err = (n[2] - sign).abs();
            assert!(
                err <= k * eps,
                "the equilateral triangle ({}) is n = {n:?}, not the pole n_w = {sign}",
                if sign > 0.0 {
                    "anticlockwise"
                } else {
                    "clockwise"
                }
            );
            worst[1] = worst[1].max(err / eps);
        }
        let m = masses(&mut rng);
        // The middle point anywhere between the ends, so the configuration is well-conditioned, not near a collision.
        let line = [[-1.0, 0.0], [1.6 * rng.next_f64() - 0.8, 0.0], [1.0, 0.0]];
        let n = map(moved(line, a, scale, t), m);
        assert!(
            n[2].abs() <= k * eps,
            "the collinear configuration {line:?} under masses {m:?} is n = {n:?}, off the equator"
        );
        worst[2] = worst[2].max(n[2].abs() / eps);
    }
    worst
}

/// One fixture IC: its raw positions, the inspector's normalised masses and its `n`.
struct Fixture {
    r: [[f64; 2]; 3],
    m: [f64; 3],
    n: [f64; 3],
}

fn bits(v: &serde_json::Value) -> f64 {
    let s = v.as_str().expect("a fixture number is a hex string");
    f64::from_bits(u64::from_str_radix(s, 16).expect("16 hex digits"))
}

fn three(v: &serde_json::Value) -> [f64; 3] {
    [bits(&v[0]), bits(&v[1]), bits(&v[2])]
}

/// `fixtures/ic_inspector/shape_live.json`, generated by its `gen_shape_live.mjs` from the inspector's own script.
fn fixture() -> Vec<Fixture> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ic_inspector/shape_live.json");
    let text = std::fs::read_to_string(&path).expect("read the inspector fixture");
    let json: serde_json::Value = serde_json::from_str(&text).expect("parse the inspector fixture");
    json["raw"]
        .as_array()
        .expect("raw")
        .iter()
        .map(|c| Fixture {
            r: [0, 1, 2].map(|i| [bits(&c["r"][i][0]), bits(&c["r"][i][1])]),
            m: three(&c["m"]),
            n: three(&c["n"]),
        })
        .collect()
}

/// `map`'s `n` against the inspector's on the fixture's 5,000 ICs, `w` in magnitude (the mirror fold), within
/// `JS_TOL` in every component. Returns the worst difference.
fn check_inspector(map: Map) -> f64 {
    let ics = fixture();
    assert_eq!(ics.len(), 5000, "the fixture's size");
    let mut worst = 0.0f64;
    for (k, c) in ics.iter().enumerate() {
        let n = map(c.r, c.m);
        let d = [n[0] - c.n[0], n[1] - c.n[1], n[2].abs() - c.n[2].abs()]
            .iter()
            .fold(0.0f64, |w, x| w.max(x.abs()));
        assert!(
            d <= JS_TOL,
            "IC {k}: n {n:?} differs from the IC Inspector's {:?} by {d:e}",
            c.n
        );
        worst = worst.max(d);
    }
    worst
}

#[test]
fn shape_identities() {
    let f64s = check_identities(shape_at::<f64>, f64::EPSILON, 16.0);
    let f32s = check_identities(shape_at::<f32>, <f64 as From<_>>::from(f32::EPSILON), 16.0);
    let js = check_inspector(shape_at::<f64>);
    eprintln!(
        "shape_identities: worst |‖n‖ − 1|, pole and equator errors in ε: f64 {f64s:.2?}, f32 {f32s:.2?}; worst |Δn| \
         against the IC Inspector on 5,000 ICs {js:.3e} (tolerance {JS_TOL:.3e}, shape_vec_js_tol)"
    );
}

negative_control!(
    shape_identities,
    "a map with u and v swapped disagrees with the inspector's n, so the cross-check must fail",
    expected = "differs from the IC Inspector's",
    {
        check_inspector(|r, m| {
            let n = shape_at::<f64>(r, m);
            [n[1], n[0], n[2]]
        });
    }
);

// ---- exact arithmetic: the shape map's f32 products and root are the CPU's plain operations, on any driver ----
//
// **Criteria, fixed before any run.** Every comparison is bitwise; each count below is of mismatches and must be 0.
// - `exact_arithmetic_is_ieee`: `kernel::exact::product` and `root` against `a * b` and `sqrt(x)`, over 2,000,000
//   random bit patterns each (every exponent, both signs, subnormals and non-finites included for the product) and an
//   edge table: powers of two, the float either side of each, the least normal, the greatest finite.
// - `exact_root_corrects_a_driver_root`: from a start `d` floats off the correct root, `d` in
//   `-EXACT_ROOT_START_FLOATS..=EXACT_ROOT_START_FLOATS`, the
//   corrected root is `sqrt(x)`, over 200,000 random positive normals and the edge table at every `d`. The driver the
//   Windows runner measured gives a root one float low.
// - `shape_f32_is_the_plain_formula`: `shape` at f32 against the plain-operation formula, every word, over 100,000
//   random configurations: the change made no CPU value move. And the same formula with its sums fused differs on
//   some configuration, so the comparison can tell a fused evaluation from a plain one.

const EXACT_DRAWS: usize = 2_000_000;

/// The floats around every power of two, the least normal and the greatest finite, positive.
fn edge_floats() -> Vec<f32> {
    let mut v = vec![f32::MIN_POSITIVE, f32::MAX, 1.0, 3.0, 0.1, 2.0 / 3.0];
    for e in 1..=254u32 {
        let b = e << 23;
        v.extend([b - 1, b, b + 1, b | 0x007F_FFFF, b | 0x0040_0000].map(f32::from_bits));
    }
    v.retain(|x| x.is_finite() && *x > 0.0);
    v
}

fn check_exact_arithmetic(product: fn(f32, f32) -> f32, root: fn(f32) -> f32) {
    let mut rng = SplitMix::new(0x5eed_0001);
    let mut bad_product = 0usize;
    let mut bad_root = 0usize;
    let mut first = None;
    let mut note = |what: &str, a: f32, b: f32, got: f32, want: f32| {
        first.get_or_insert_with(|| {
            format!(
                "{what}({a:e}, {b:e}) = {:#010x}, plain {:#010x}",
                got.to_bits(),
                want.to_bits()
            )
        });
    };
    let edges = edge_floats();
    let draws = (0..EXACT_DRAWS).map(|_| {
        let w = rng.next_u64();
        (f32::from_bits(w as u32), f32::from_bits((w >> 32) as u32))
    });
    let from_edges = edges.iter().flat_map(|&a| {
        edges
            .iter()
            .step_by(7)
            .flat_map(move |&b| [(a, b), (a, -b)])
    });
    for (a, b) in draws.chain(from_edges) {
        let (got, want) = (product(a, b), a * b);
        if got.to_bits() != want.to_bits() && !(got.is_nan() && want.is_nan()) {
            bad_product += 1;
            note("product", a, b, got, want);
        }
        let x = f32::from_bits(a.to_bits() & 0x7FFF_FFFF);
        let (got, want) = (root(x), x.sqrt());
        if got.to_bits() != want.to_bits() && !(got.is_nan() && want.is_nan()) {
            bad_root += 1;
            note("root", x, 0.0, got, want);
        }
    }
    for &x in &edges {
        let (got, want) = (root(x), x.sqrt());
        if got.to_bits() != want.to_bits() {
            bad_root += 1;
            note("root", x, 0.0, got, want);
        }
    }
    assert!(
        bad_product == 0 && bad_root == 0,
        "exact arithmetic is not IEEE's: {bad_product} products and {bad_root} roots differ from the plain \
         operations; the first {}",
        first.unwrap_or_default()
    );
}

#[test]
fn exact_arithmetic_is_ieee() {
    check_exact_arithmetic(kernel::exact::product, kernel::exact::root);
}

negative_control!(
    exact_arithmetic_is_ieee,
    "the existing split product, within an ulp of the product, and a root one float low are not IEEE's",
    expected = "exact arithmetic is not IEEE's",
    check_exact_arithmetic(IeeeBits::product, |x| {
        f32::from_bits(x.sqrt().to_bits() - 1)
    })
);

/// `sqrt(x)` corrected from a start `d` floats from it, for `d` in `-STEPS..=STEPS` over the draws and the edge table;
/// `correct` is the function under test, given the start.
fn check_driver_root(correct: fn(f32, f32) -> f32, steps: i32) {
    let mut rng = SplitMix::new(0x5eed_0002);
    let mut wrong = 0usize;
    let mut first = None;
    let mut xs = edge_floats();
    xs.extend(
        (0..200_000).map(|_| f32::from_bits((rng.next_u64() as u32 & 0x7FFF_FFFF) | 0x0080_0000)),
    );
    xs.retain(|x| x.is_finite() && *x >= f32::MIN_POSITIVE);
    for x in xs {
        let want = x.sqrt();
        for d in -steps..=steps {
            let start = f32::from_bits((want.to_bits() as i32 + d) as u32);
            let got = correct(x, start);
            if got.to_bits() != want.to_bits() {
                wrong += 1;
                first.get_or_insert_with(|| {
                    format!("x {x:e}, start {d:+} floats: {got:e}, root {want:e}")
                });
            }
        }
    }
    assert!(
        wrong == 0,
        "driver root: {wrong} starts not corrected to the root; the first {}",
        first.unwrap_or_default()
    );
}

/// Every `x` outside the root's domain (zeros, negatives, subnormals, infinities, NaNs) gives the start back and does not
/// panic: the correction is formed for every `x` and selected away, so a debug build must not overflow on the garbage.
fn check_root_outside_domain(correct: fn(f32, f32) -> f32) {
    let mut rng = SplitMix::new(0x5eed_0003);
    let mut xs = vec![
        0.0,
        -0.0,
        -1.0,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NAN,
        -f32::NAN,
        -f32::MAX,
    ];
    xs.extend((0..100_000).map(|_| {
        let bits = rng.next_u64() as u32;
        // Sign set, or the exponent field zero (subnormal), or all ones (infinity, NaN).
        f32::from_bits(match bits >> 30 {
            0 => bits | 0x8000_0000,
            1 => bits & 0x807F_FFFF,
            _ => bits | 0x7F80_0000,
        })
    }));
    let mut wrong = 0usize;
    for x in xs {
        let start = x.sqrt();
        let got = correct(x, start);
        if got.to_bits() != start.to_bits() && !(got.is_nan() && start.is_nan()) {
            wrong += 1;
        }
    }
    assert!(
        wrong == 0,
        "root outside its domain: {wrong} inputs did not return the start"
    );
}

#[test]
fn exact_root_outside_its_domain_is_the_start() {
    check_root_outside_domain(kernel::exact::root_from);
}

negative_control!(
    exact_root_outside_its_domain_is_the_start,
    "a root that corrects its start outside the domain too does not give the start back",
    expected = "root outside its domain:",
    check_root_outside_domain(|x, start| kernel::exact::root_from(x, start) + 1.0)
);

#[test]
fn exact_root_corrects_a_driver_root() {
    check_driver_root(
        kernel::exact::root_from,
        kernel::generated::constants::EXACT_ROOT_START_FLOATS as i32,
    );
}

negative_control!(
    exact_root_corrects_a_driver_root,
    "a start more than twice the stated floats off is past the corrections' reach",
    expected = "driver root:",
    check_driver_root(kernel::exact::root_from, 2 * kernel::exact::steps() as i32)
);

/// `shape` in the plain operations, in its own order: the formula the map had before its products were exact. `fused`
/// evaluates each sum of two products as a backend that contracts it might, the first product fused.
fn plain_shape(r: [[f32; 2]; 3], m: [f32; 3], fused: bool) -> [f32; 3] {
    let sum = |x: f32, y: f32, z: f32, w: f32| {
        if fused {
            x.mul_add(y, z * w)
        } else {
            x * y + z * w
        }
    };
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let r01 = [
        sum(m[0], r[0][0], m[1], r[1][0]) / m01,
        sum(m[0], r[0][1], m[1], r[1][1]) / m01,
    ];
    let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
    let a = mu_rho * sum(rho[0], rho[0], rho[1], rho[1]);
    let b = mu_lambda * sum(lambda[0], lambda[0], lambda[1], lambda[1]);
    let s = (mu_rho * mu_lambda).sqrt();
    let p = s * sum(rho[0], lambda[0], rho[1], lambda[1]);
    let q = s * if fused {
        rho[0].mul_add(lambda[1], -(rho[1] * lambda[0]))
    } else {
        rho[0] * lambda[1] - rho[1] * lambda[0]
    };
    let i = a + b;
    [(a - b) / i, 2.0 * p / i, 2.0 * q / i]
}

fn check_plain_shape(fused: bool) {
    let mut rng = SplitMix::new(0x5eed_0003);
    let mut differing = 0usize;
    let mut first = None;
    for k in 0..100_000 {
        let mut mass = || rng.uniform(0.05, 1.0);
        let m = [mass(), mass(), mass()];
        let total: f32 = m.iter().sum();
        let m = m.map(|x| x / total);
        let mut pos = || rng.uniform(-2.0, 2.0);
        let r = [[pos(), pos()], [pos(), pos()], [pos(), pos()]];
        let (got, want) = (shape(r, m), plain_shape(r, m, fused));
        if got.map(f32::to_bits) != want.map(f32::to_bits) {
            differing += 1;
            first.get_or_insert_with(|| format!("configuration {k}: {got:?} against {want:?}"));
        }
    }
    assert!(
        differing == 0,
        "shape at f32 is not the plain formula: {differing} of 100000 configurations differ; the first {}",
        first.unwrap_or_default()
    );
}

#[test]
fn shape_f32_is_the_plain_formula() {
    check_plain_shape(false);
}

negative_control!(
    shape_f32_is_the_plain_formula,
    "the same formula with its sums fused is a different evaluation, and the comparison sees it",
    expected = "shape at f32 is not the plain formula",
    check_plain_shape(true)
);
