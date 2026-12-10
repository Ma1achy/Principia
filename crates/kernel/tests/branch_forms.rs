//! The written forms of the escape rule's two decisions (`kernel::detect::escape`; integrator contract Part 4), which
//! take no driver `/` or `√`.
//!
//! **Criteria, written before the first run.** The reference is the formula with its division and root, in f64, on the
//! inputs of the form under test (an f32 state is lifted exactly), `ρ = v²d/(2·(M_pair + m_b))` for `E_rel > 0 ⟺ ρ > 1`
//! and `chord/tau` for `|Δn̂| < tau ⟺ chord/tau < 1`. A decision is checked outside the rounding band of its margin:
//! - `E_rel`: band `|ρ − 1| < 1e-5` at f32 and `1e-12` at f64, about 30 times the form's own rounding (a dozen
//!   roundings in `|W|⁴|D|²`, half that in `ρ`). Outside it the form equals the reference on every fuzzed state: 0
//!   disagreements. Inside it, disagreements are counted and printed, not asserted.
//! - `|Δn̂|`: band `|chord/tau − 1| < 2e-3` at f32 and `1e-9` at f64, a few times the rounding of a shape point
//!   (`eps / tau` per operation, a dozen operations at f32).
//! - The farthest body agrees with the reference's where the two largest `d²` differ by more than the band's size.
//! - An exact tie of `E_rel` (`v²d = 2·(M_pair + m_b)` in numbers a float holds) is decided `E_rel > 0` false, and the
//!   state one ulp of `v` above it true, one below it false, at both widths and at several scales.
//! - The software root is within 4 ulp of the correctly rounded one over `10⁻³⁰ … 10³⁰`.
//! - No `/` and no `sqrt` between the state and the decision, read in the source.
//!
//! parity-tier: L (detector labels)

use kernel::canon::software_sqrt;
use kernel::detect::escape::{relative, settled, EscapeReal};
use kernel::shape::shape;
use validation::negative_control;

/// A deterministic generator in `[0, 1)`.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn span(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// The state's floats as f64, exactly.
trait Lift: Copy {
    fn lift(self) -> f64;
    fn lower(x: f64) -> Self;
    fn next_up(self) -> Self;
    fn next_down(self) -> Self;
}

impl Lift for f32 {
    fn lift(self) -> f64 {
        f64::from(self)
    }
    fn lower(x: f64) -> f32 {
        x as f32
    }
    fn next_up(self) -> f32 {
        f32::from_bits(self.to_bits() + 1)
    }
    fn next_down(self) -> f32 {
        f32::from_bits(self.to_bits() - 1)
    }
}

impl Lift for f64 {
    fn lift(self) -> f64 {
        self
    }
    fn lower(x: f64) -> f64 {
        x
    }
    fn next_up(self) -> f64 {
        f64::from_bits(self.to_bits() + 1)
    }
    fn next_down(self) -> f64 {
        f64::from_bits(self.to_bits() - 1)
    }
}

/// A state: masses, positions, momenta.
#[derive(Clone, Copy)]
struct St {
    m: [f64; 3],
    r: [[f64; 2]; 3],
    p: [[f64; 2]; 3],
}

impl St {
    /// The state at the float width `R`: every number rounded to it.
    fn at<R: Lift>(&self) -> ([R; 3], [[R; 2]; 3], [[R; 2]; 3]) {
        (
            self.m.map(R::lower),
            self.r.map(|v| v.map(R::lower)),
            self.p.map(|v| v.map(R::lower)),
        )
    }

    fn rounded<R: Lift>(&self) -> St {
        let (m, r, p) = self.at::<R>();
        St {
            m: m.map(Lift::lift),
            r: r.map(|v| v.map(Lift::lift)),
            p: p.map(|v| v.map(Lift::lift)),
        }
    }

    fn draw(g: &mut Lcg) -> St {
        let m = [0, 1, 2].map(|_| g.span(0.05, 1.0));
        let r = [0, 1, 2].map(|_| [g.span(-3.0, 3.0), g.span(-3.0, 3.0)]);
        let p = [0, 1, 2].map(|k| [m[k] * g.span(-1.5, 1.5), m[k] * g.span(-1.5, 1.5)]);
        St { m, r, p }
    }
}

/// The reference's relation of body `b` to the other two (the formula with its divisions and root, f64): `(ρ, d²)`.
fn reference(s: &St, b: usize) -> (f64, f64) {
    let (i, j) = ((b + 1) % 3, (b + 2) % 3);
    let pair = s.m[i] + s.m[j];
    let dr = [0, 1].map(|k| s.r[b][k] - (s.m[i] * s.r[i][k] + s.m[j] * s.r[j][k]) / pair);
    let dv = [0, 1].map(|k| s.p[b][k] / s.m[b] - (s.p[i][k] + s.p[j][k]) / pair);
    let v2 = dv[0] * dv[0] + dv[1] * dv[1];
    let d2 = dr[0] * dr[0] + dr[1] * dr[1];
    (v2 * d2.sqrt() / (2.0 * (pair + s.m[b])), d2)
}

/// Every momentum scaled by `c`, which scales `ρ` by `c²` exactly.
fn scaled(s: &St, c: f64) -> St {
    St {
        p: s.p.map(|v| v.map(|x| x * c)),
        ..*s
    }
}

/// The result of one agreement run.
struct Tally {
    outside: usize,
    wrong: usize,
    inside: usize,
    inside_wrong: usize,
    up: usize,
    down: usize,
}

/// `E_rel > 0` of every body, written form against the reference taken at `mass_of`'s mass (the control reads the
/// pair's alone), over fuzzed states each scaled to a margin `1 ± 10^−k`, `k` up to `kmax`.
fn e_rel_run<R: EscapeReal + Lift>(band: f64, kmax: i32, pair_only: bool) -> Tally {
    let mut g = Lcg(7);
    let mut t = Tally {
        outside: 0,
        wrong: 0,
        inside: 0,
        inside_wrong: 0,
        up: 0,
        down: 0,
    };
    for n in 0..6000 {
        let base = St::draw(&mut g);
        let b = n % 3;
        let (rho0, _) = reference(&base, b);
        if !(1e-6..1e6).contains(&rho0) {
            continue;
        }
        let k = 1 + (n / 3) as i32 % kmax;
        let sign = if (n / 3) % 2 == 0 { 1.0 } else { -1.0 };
        let target = 1.0 + sign * 10f64.powi(-k);
        let s = scaled(&base, (target / rho0).sqrt()).rounded::<R>();
        let (m, r, p) = s.at::<R>();
        let got = relative(&m, &r, &p)[b].unbound();
        let (mut rho, _) = reference(&s, b);
        if pair_only {
            let pair = s.m[(b + 1) % 3] + s.m[(b + 2) % 3];
            rho *= (pair + s.m[b]) / pair;
        }
        let want = rho > 1.0;
        if (rho - 1.0).abs() < band {
            t.inside += 1;
            t.inside_wrong += usize::from(got != want);
        } else {
            t.outside += 1;
            t.wrong += usize::from(got != want);
            t.up += usize::from(want);
            t.down += usize::from(!want);
        }
    }
    println!(
        "E_rel at {}: outside the band {} (wrong {}), inside {} (differ {}); true {} false {}",
        core::any::type_name::<R>(),
        t.outside,
        t.wrong,
        t.inside,
        t.inside_wrong,
        t.up,
        t.down
    );
    t
}

fn check_e_rel<R: EscapeReal + Lift>(band: f64, kmax: i32, pair_only: bool) {
    let t = e_rel_run::<R>(band, kmax, pair_only);
    assert_eq!(
        t.wrong, 0,
        "the written E_rel disagrees with the exact comparison outside the band"
    );
    assert!(
        t.outside > 1000 && t.up > 300 && t.down > 300 && t.inside > 100,
        "the fuzz did not reach both sides and the band"
    );
}

#[test]
fn branch_forms_e_rel_agrees_f32() {
    check_e_rel::<f32>(1e-5, 7, false);
}

#[test]
fn branch_forms_e_rel_agrees_f64() {
    check_e_rel::<f64>(1e-12, 14, false);
}

negative_control!(
    branch_forms_e_rel_agrees_f32,
    "the exact comparison taken with the pair's mass alone, which the written form does not use",
    expected = "disagrees with the exact comparison",
    check_e_rel::<f32>(1e-5, 7, true)
);

negative_control!(
    branch_forms_e_rel_agrees_f64,
    "the exact comparison taken with the pair's mass alone, which the written form does not use",
    expected = "disagrees with the exact comparison",
    check_e_rel::<f64>(1e-12, 14, true)
);

/// The farthest body by the reference, where it is farther than the second by more than `1e-5` of `d²`.
fn check_farthest<R: EscapeReal + Lift>(by_pair_mass: bool) {
    let mut g = Lcg(11);
    let mut checked = 0;
    for _ in 0..4000 {
        let s = St::draw(&mut g).rounded::<R>();
        let mut d2 = [0, 1, 2].map(|b| reference(&s, b).1);
        if by_pair_mass {
            d2 = [0, 1, 2].map(|b| d2[b] * s.m[b]);
        }
        let mut order = [0usize, 1, 2];
        order.sort_by(|&a, &b| d2[b].total_cmp(&d2[a]));
        if d2[order[0]] < d2[order[1]] * (1.0 + 1e-5) {
            continue;
        }
        let (m, r, p) = s.at::<R>();
        let got = kernel::detect::escape::escaper(&m, &r, &p).body as usize;
        checked += 1;
        assert_eq!(got, order[0], "the farthest body is not the reference's");
    }
    assert!(checked > 3000, "too few states checked: {checked}");
}

#[test]
fn branch_forms_farthest_body() {
    check_farthest::<f32>(false);
    check_farthest::<f64>(false);
}

negative_control!(
    branch_forms_farthest_body,
    "the reference's distance weighted by each body's mass, so it names another body",
    expected = "is not the reference's",
    check_farthest::<f64>(true)
);

/// A state whose body 2 sits at `(2s, 0)` against the pair at `(∓s, 0)`, masses `(¼, ¼, ½)`: `M_pair = ½`, `d = 2s`,
/// `M_pair + m_b = 1`, so `v²d = 2` at `v = 1/√s`; `s = 4^k` makes `v = 2^−k` exact. `v` is the body's speed, its
/// momentum `½v`.
fn tie_state<R: Lift>(k: i32, speed: impl Fn(R) -> R) -> ([R; 3], [[R; 2]; 3], [[R; 2]; 3]) {
    let s = 4f64.powi(k);
    let v = R::lower(0.5f64.powi(k));
    let pb = R::lower(0.5 * speed(v).lift());
    let z = R::lower(0.0);
    (
        [R::lower(0.25), R::lower(0.25), R::lower(0.5)],
        [[R::lower(-s), z], [R::lower(s), z], [R::lower(2.0 * s), z]],
        [[z, z], [z, z], [pb, z]],
    )
}

/// `x` moved `u` ulp in magnitude: what a driver's `/` or `√` may do to its result.
fn nd(x: f64, u: i64) -> f64 {
    f64::from_bits((x.to_bits() as i64 + u) as u64)
}

/// The nudges tried: no driver latitude, a division or a root one ulp off either way.
const NUDGES: [(i64, i64); 5] = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];

/// `E_rel > 0` of body 2 as the formula with its divisions and root writes it, `½v² − mass/√d²`, every division
/// rounded `div` ulp off and its root `sq` ulp off.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
fn division_form_unbound(s: &St, (div, sq): (i64, i64)) -> bool {
    let (m, r, p) = (&s.m, &s.r, &s.p);
    let pair = m[0] + m[1];
    let dr = [0, 1].map(|k| r[2][k] - nd((m[0] * r[0][k] + m[1] * r[1][k]) / pair, div));
    let dv = [0, 1].map(|k| nd(p[2][k] / m[2], div) - nd((p[0][k] + p[1][k]) / pair, div));
    let d = nd((dr[0] * dr[0] + dr[1] * dr[1]).sqrt(), sq);
    (dv[0] * dv[0] + dv[1] * dv[1]) / 2.0 - nd((pair + m[2]) / d, div) > 0.0
}

/// `|Δn̂| < tau` as `shape`'s divisions and root write it, each rounded off as above.
fn division_form_settled(s: &St, lag: [f64; 3], (div, sq): (i64, i64)) -> bool {
    let (m, r) = (&s.m, &s.r);
    let m01 = m[0] + m[1];
    let mu_rho = nd(m[0] * m[1] / m01, div);
    let mu_lambda = m[2] * m01;
    let rho = [0, 1].map(|k| r[1][k] - r[0][k]);
    let lambda = [0, 1].map(|k| r[2][k] - nd((m[0] * r[0][k] + m[1] * r[1][k]) / m01, div));
    let a = mu_rho * (rho[0] * rho[0] + rho[1] * rho[1]);
    let b = mu_lambda * (lambda[0] * lambda[0] + lambda[1] * lambda[1]);
    let root = nd((mu_rho * mu_lambda).sqrt(), sq);
    let p = root * (rho[0] * lambda[0] + rho[1] * lambda[1]);
    let q = root * (rho[0] * lambda[1] - rho[1] * lambda[0]);
    let i = a + b;
    let n = [
        nd((a - b) / i, div),
        nd(2.0 * p / i, div),
        nd(2.0 * q / i, div),
    ];
    let c2: f64 = (0..3).map(|k| (n[k] - lag[k]).powi(2)).sum();
    c2 < 1e-4
}

/// The state of the exact tie, as f64.
fn tie_as_f64() -> St {
    let (m, r, p) = tie_state::<f64>(1, |v| v);
    St { m, r, p }
}

/// A fuzzed state and a lagged point at a chord `tau(1 ± 10^−k)` (the least `k` from 8 found) at which the division
/// form's decision changes with the nudge.
fn near_tie_chord() -> (St, [f64; 3]) {
    let mut g = Lcg(31);
    for _ in 0..200 {
        let s = St::draw(&mut g);
        let n0 = shape(s.r, s.m);
        let a = [g.span(-1.0, 1.0), g.span(-1.0, 1.0), g.span(-1.0, 1.0)];
        for k in 8..16 {
            for sign in [1.0, -1.0] {
                let lag = lagged(n0, a, 1e-2 * (1.0 + sign * 10f64.powi(-k)));
                let d = NUDGES.map(|u| division_form_settled(&s, lag, u));
                if d.iter().any(|&x| x != d[0]) {
                    return (s, lag);
                }
            }
        }
    }
    panic!("no near-tie chord found");
}

/// A driver's `/` or `√` one ulp off changes no decision: the exact `E_rel` tie and a chord at `tau` to within rounding,
/// each decided under every nudge.
fn check_latitude(
    e_rel: impl Fn(&St, (i64, i64)) -> bool,
    chord: impl Fn(&St, [f64; 3], (i64, i64)) -> bool,
) {
    let tie = tie_as_f64();
    let d = NUDGES.map(|u| e_rel(&tie, u));
    assert!(
        d.iter().all(|&x| x == d[0]),
        "driver latitude flips the E_rel decision at the exact tie: {d:?}"
    );
    let (s, lag) = near_tie_chord();
    let d = NUDGES.map(|u| chord(&s, lag, u));
    assert!(
        d.iter().all(|&x| x == d[0]),
        "driver latitude flips the |Δn̂| decision at a chord of tau: {d:?}"
    );
}

fn written_unbound(s: &St) -> bool {
    let (m, r, p) = s.at::<f64>();
    relative(&m, &r, &p)[2].unbound()
}

fn written_settled(s: &St, lag: [f64; 3]) -> bool {
    let (m, r, _) = s.at::<f64>();
    settled(&m, &r, lag)
}

fn check_tie<R: EscapeReal + Lift>() {
    for k in [-3, -1, 0, 1, 2, 5] {
        let unbound = |speed: &dyn Fn(R) -> R| {
            let (m, r, p) = tie_state::<R>(k, speed);
            relative(&m, &r, &p)[2].unbound()
        };
        assert!(
            !unbound(&|v| v),
            "k = {k}: the exact tie is decided unbound"
        );
        assert!(unbound(&|v| v.next_up()), "k = {k}: one ulp above the tie");
        assert!(
            !unbound(&|v| v.next_down()),
            "k = {k}: one ulp below the tie"
        );
    }
}

#[test]
fn branch_forms_e_rel_exact_tie() {
    check_tie::<f32>();
    check_tie::<f64>();
}

negative_control!(
    branch_forms_e_rel_exact_tie,
    "the formula with its division and root, one ulp off, at the exact tie",
    expected = "the exact tie is decided unbound",
    {
        let tie = tie_as_f64();
        for u in NUDGES {
            assert!(
                !division_form_unbound(&tie, u),
                "the exact tie is decided unbound at nudge {u:?}"
            );
        }
    }
);

/// A unit-tangent step from `n` of length `chord`, in the direction given by `a`.
fn lagged(n: [f64; 3], a: [f64; 3], chord: f64) -> [f64; 3] {
    let dot = a[0] * n[0] + a[1] * n[1] + a[2] * n[2];
    let t = [0, 1, 2].map(|k| a[k] - dot * n[k]);
    let len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    [0, 1, 2].map(|k| n[k] - chord * t[k] / len)
}

/// `|Δn̂| < tau` of fuzzed states with a window chord of `tau(1 ± 10^−k)`, written form against the reference
/// `chord < tau_ref` (the control moves `tau_ref`).
fn check_settled<R: EscapeReal + Lift>(band: f64, kmax: i32, tau_ref: f64) {
    let mut g = Lcg(23);
    let (mut outside, mut wrong, mut inside, mut inside_wrong) = (0, 0, 0, 0);
    let (mut yes, mut no) = (0, 0);
    for n in 0..6000 {
        let s = St::draw(&mut g).rounded::<R>();
        let (m, r, _) = s.at::<R>();
        let n0 = shape(s.r, s.m);
        let k = 1 + (n / 2) % kmax;
        let sign = if (n / 2) % 2 == 0 { 1.0 } else { -1.0 };
        let a = [g.span(-1.0, 1.0), g.span(-1.0, 1.0), g.span(-1.0, 1.0)];
        let lag = lagged(n0, a, 1e-2 * (1.0 + sign * 10f64.powi(-k)));
        let lag_r = lag.map(R::lower);
        let chord2: f64 = (0..3).map(|i| (n0[i] - lag_r[i].lift()).powi(2)).sum();
        let margin = chord2.sqrt() / tau_ref - 1.0;
        let got = settled(&m, &r, lag_r);
        let want = margin < 0.0;
        if margin.abs() < band {
            inside += 1;
            inside_wrong += usize::from(got != want);
        } else {
            outside += 1;
            wrong += usize::from(got != want);
            yes += usize::from(want);
            no += usize::from(!want);
        }
    }
    println!(
        "|Δn̂| at {}: outside the band {outside} (wrong {wrong}), inside {inside} (differ {inside_wrong}); \
         settled {yes} not {no}",
        core::any::type_name::<R>()
    );
    assert_eq!(
        wrong, 0,
        "the written |Δn̂| disagrees with the exact comparison outside the band"
    );
    assert!(
        outside > 1000 && yes > 300 && no > 300 && inside > 100,
        "the fuzz did not reach both sides and the band"
    );
}

#[test]
fn branch_forms_settled_agrees_f32() {
    check_settled::<f32>(2e-3, 6, 1e-2);
}

#[test]
fn branch_forms_settled_agrees_f64() {
    check_settled::<f64>(1e-9, 12, 1e-2);
}

negative_control!(
    branch_forms_settled_agrees_f32,
    "the exact comparison against a tau one per cent high",
    expected = "disagrees with the exact comparison",
    check_settled::<f32>(2e-3, 6, 1.01e-2)
);

negative_control!(
    branch_forms_settled_agrees_f64,
    "the exact comparison against a tau one per cent high",
    expected = "disagrees with the exact comparison",
    check_settled::<f64>(1e-9, 12, 1.01e-2)
);

/// The software root within `ulps` ulp of the correctly rounded one, over `10⁻³⁰ … 10³⁰`; `bias` scales the reference.
fn check_sqrt<R: EscapeReal + Lift>(ulps: f64, bias: f64) {
    let mut g = Lcg(5);
    let mut worst = 0.0f64;
    for _ in 0..20000 {
        let x = R::lower(10f64.powf(g.span(-30.0, 30.0)));
        let want = x.lift().sqrt() * bias;
        let got = software_sqrt(x).lift();
        let ulp = (R::lower(want).next_up().lift() - R::lower(want).lift()).abs();
        worst = worst.max((got - want).abs() / ulp);
    }
    println!(
        "software root at {}: worst {worst} ulp",
        core::any::type_name::<R>()
    );
    assert!(worst <= ulps, "the software root is {worst} ulp off");
}

#[test]
fn branch_forms_software_root() {
    check_sqrt::<f32>(4.0, 1.0);
    check_sqrt::<f64>(4.0, 1.0);
}

negative_control!(
    branch_forms_software_root,
    "a reference root one part in 10⁸ off",
    expected = "ulp off",
    check_sqrt::<f64>(4.0, 1.0 + 1e-8)
);

/// The body of `name` in `source`, from its signature to the next top-level item, comment lines dropped.
fn body(source: &str, name: &str, from: &str) -> String {
    let at = source.find(name).expect("the function");
    let rest = &source[at..];
    let end = rest.find("\n}\n").expect("its end");
    let text = &rest[..end];
    let text = &text[text.find(from).expect("its start marker")..];
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// No `/` and no `sqrt` in the decisions' code: `settled`, the decision half of `relative_of` and `farther_than`, and
/// the software root.
fn check_no_driver_ops(escape: &str, canon: &str) {
    let parts = [
        body(escape, "pub fn settled", "if !all"),
        body(escape, "fn relative_of", "let ok"),
        body(escape, "fn farther_than", "wide_greater"),
        body(canon, "pub(crate) fn wide_sqrt", "let odd"),
    ];
    for part in parts {
        let part = part.replace("wide_sqrt(", "");
        assert!(
            !part.contains(" / ") && !part.contains("sqrt(") && !part.contains("powf"),
            "a driver `/` or `√` between the state and the decision:\n{part}"
        );
    }
}

#[test]
fn branch_forms_no_driver_division_or_root() {
    check_no_driver_ops(
        include_str!("../src/detect/escape.rs"),
        include_str!("../src/canon.rs"),
    );
}

negative_control!(
    branch_forms_no_driver_division_or_root,
    "the decision's code with the formula's division and root put back",
    expected = "a driver `/` or `√`",
    {
        let escape = include_str!("../src/detect/escape.rs");
        let old = escape.replace(
            "    let (m0, m1, m2) = (wide(m[0])",
            "    let a = m[0] / m[1] + Float::sqrt(m[2]);\n    let (m0, m1, m2) = (wide(m[0])",
        );
        check_no_driver_ops(&old, include_str!("../src/canon.rs"))
    }
);

/// The written decisions have no `/` or `√` to nudge (the source scan guards that), so a driver's latitude reaches
/// neither; the formulas with their divisions and roots do change.
#[test]
fn branch_forms_driver_latitude() {
    check_latitude(
        |s, _| written_unbound(s),
        |s, lag, _| written_settled(s, lag),
    );
    assert!(!written_unbound(&tie_as_f64()));
}

negative_control!(
    branch_forms_driver_latitude,
    "the formulas with a division or a root rounded one ulp off",
    expected = "driver latitude flips",
    check_latitude(division_form_unbound, division_form_settled)
);

/// Every position scaled by `2^a`, every mass by `2^b`, every momentum by `2^c`, which leaves `ρ` and `n̂` unchanged when
/// `2(c − b) + a − b = 0`.
fn rescaled(s: &St, a: i32, b: i32, c: i32) -> St {
    let (fa, fb, fc) = (2f64.powi(a), 2f64.powi(b), 2f64.powi(c));
    St {
        m: s.m.map(|x| x * fb),
        r: s.r.map(|v| v.map(|x| x * fa)),
        p: s.p.map(|v| v.map(|x| x * fc)),
    }
}

/// The decisions at f32 of states with margin `1 ± 10^−3` do not move when the state is rescaled by `2^±100` in position
/// (`2^∓50` in momentum), far past where `v⁴d²` and `J²` leave the float's range; `float_form` decides the same states
/// from the float quantities.
fn check_scale(float_form: bool) {
    let mut g = Lcg(41);
    let mut moved = 0;
    let mut checked = 0;
    for n in 0..300 {
        let base = St::draw(&mut g);
        let (rho0, _) = reference(&base, 2);
        if !(1e-6..1e6).contains(&rho0) {
            continue;
        }
        let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
        let s = scaled(&base, ((1.0 + sign * 1e-3) / rho0).sqrt()).rounded::<f32>();
        let unbound = |t: &St| {
            let (m, r, p) = t.at::<f32>();
            let rel = relative(&m, &r, &p)[2];
            if float_form {
                rel.v2 * rel.v2 * rel.d2 > 4.0 * rel.mass * rel.mass
            } else {
                rel.unbound()
            }
        };
        let lag = lagged(
            shape(s.r, s.m),
            [0.3, -0.5, 0.8],
            1e-2 * (1.0 + sign * 1e-2),
        );
        let lag32 = lag.map(|x| x as f32);
        let settled_at = |t: &St| {
            let (m, r, _) = t.at::<f32>();
            if float_form {
                let nn = shape(r, m);
                (0..3).map(|k| (nn[k] - lag32[k]).powi(2)).sum::<f32>() < 1e-4
            } else {
                settled(&m, &r, lag32)
            }
        };
        for a in [-100, 100] {
            let t = rescaled(&s, a, 0, -a / 2);
            moved += usize::from(unbound(&t) != unbound(&s));
            let t = rescaled(&s, a, 0, 0);
            moved += usize::from(settled_at(&t) != settled_at(&s));
            checked += 1;
        }
    }
    assert!(checked > 200, "too few states checked: {checked}");
    assert_eq!(moved, 0, "decisions moved with the scale: {moved}");
}

#[test]
fn branch_forms_scale_range() {
    check_scale(false);
}

negative_control!(
    branch_forms_scale_range,
    "the decisions taken from the float quantities, which overflow and underflow at 2^±100",
    expected = "decisions moved with the scale",
    check_scale(true)
);
