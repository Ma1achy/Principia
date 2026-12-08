//! The trajectory interface and its exact fixtures (chart_composition § 18.7; R-918, R-919 F18; REQ-CHART-173;
//! TASK-M2-82), every test named `trajectory_interface_*`:
//! - `_row_reads_provider_bitwise`: a row reads the provider's state, bit for bit, on the Lagrange circular member;
//! - `_circular_rows_differ`: the circular member's rows read, every one within one period (`kΔ < 2π/ω`), differ
//!   pairwise, so a check that tells boundaries apart can fire on them; on the figure-eight it could not;
//! - `_figure_eight_row_at_k_period_is_row_zero`: the figure-eight's row at `kT₈` is its row at 0, bit for bit;
//! - `_lagrange_within_bound`: the Lagrange members' states within the bounds derived from the closed form's
//!   evaluation (each bound's derivation at its function);
//! - `_lagrange_starts`: each member's start is the configuration the closed form names, measured from the start:
//!   equilateral, at `I = 1`, its period or collapse time from its measured side, the circular one's speeds `ω·|rᵢ|`;
//! - `_figure_eight_period`: the figure-eight's quantum is `T₈` carried to the sim's units;
//! - `_terminal_index_and_kind`, `_terminal_held`: the homothetic collapse's terminal at its index and kind, and held;
//! - `_reads_order_free`: two reads in either order, and after other reads, give one bit pattern;
//! - `_grid`: the last boundary at the horizon, by products of indices, and the refusals;
//! - `_kepler_equation`: the eccentric anomaly solves Kepler's equation, the bracket's bisection included;
//! - `_kepler_not_finite`, `_lagrange_refuses_inputs`: non-finite input gives NaN, and the fixture refuses inputs that are
//!   not one;
//! - `_validation_reads_ledger_constants`: `validation`'s `figure_eight()` is the start built from `ledger::fixtures`.

use std::f64::consts::TAU;

use engine::trajectory::{
    eccentric_anomaly, same_bits, FigureEight, Lagrange, Member, Provider, Refused, Terminal,
    Trajectory,
};
use kernel::decode::Ic;
use ledger::display::{Detail, State};
use validation::negative_control;

/// The unit roundoff, `2⁻⁵³`.
const U: f64 = f64::EPSILON / 2.0;

fn fixture() -> ledger::fixtures::Lagrange {
    ledger::fixtures::lagrange()
}

fn circular() -> Lagrange {
    Lagrange::new(fixture().masses, Member::Circular, fixture().per_period)
}

fn elliptic() -> Lagrange {
    let f = fixture();
    Lagrange::new(
        f.masses,
        Member::Elliptic { e: f.eccentricity },
        f.per_period,
    )
}

fn homothetic(divisions: f64) -> Lagrange {
    Lagrange::new(fixture().masses, Member::Homothetic, divisions)
}

/// `provider` from its start to `last` boundaries' worth of horizon, `last·Δ`.
fn over<P: Provider>(provider: &P, start: Ic<f64>, last: u64) -> Trajectory<'_, P> {
    let t = Trajectory::new(provider, start, last as f64 * provider.quantum())
        .unwrap_or_else(|e| panic!("refused: {e:?}"));
    assert_eq!(
        t.last(),
        last,
        "the horizon `last·Δ` ends at boundary {last}"
    );
    t
}

fn row<P: Provider>(t: &Trajectory<'_, P>, k: u64) -> Ic<f64> {
    t.state(k)
        .unwrap_or_else(|e| panic!("row {k} refused: {e:?}"))
}

// ── A row reads the provider's state ───────────────────────────────────────────────────────────────────────────────

/// The row read at `read` is the provider's state at boundary `k`, bit for bit.
fn check_row(provider: &Lagrange, k: u64, read: u64) {
    let t = over(provider, provider.start(), 7);
    let want = provider.state(&provider.start(), k).unwrap();
    assert!(
        same_bits(&row(&t, read), &want),
        "row {read} is not the provider's state at boundary {k}"
    );
}

#[test]
fn trajectory_interface_row_reads_provider_bitwise() {
    let p = circular();
    for k in 0..=7 {
        check_row(&p, k, k);
    }
    let t = over(&p, p.start(), 7);
    assert!(same_bits(&row(&t, 0), &p.start()), "row 0 is the start");
    assert_eq!(t.time(3).to_bits(), (3.0 * p.quantum()).to_bits());
    assert_eq!(t.quantum().to_bits(), p.quantum().to_bits());
}

negative_control!(
    trajectory_interface_row_reads_provider_bitwise,
    "a row read one boundary off fails",
    expected = "is not the provider's state",
    check_row(&circular(), 3, 4)
);

/// Every two of `rows` differ.
fn check_distinct(rows: &[Ic<f64>]) {
    for (i, a) in rows.iter().enumerate() {
        for (j, b) in rows.iter().enumerate().skip(i + 1) {
            assert!(!same_bits(a, b), "rows {i} and {j} are the same state");
        }
    }
}

#[test]
fn trajectory_interface_circular_rows_differ() {
    let p = circular();
    let period = p.period().unwrap();
    assert!(
        7.0 * p.quantum() < period,
        "every row read lies within one period"
    );
    let t = over(&p, p.start(), 7);
    check_distinct(&(0..=7).map(|k| row(&t, k)).collect::<Vec<_>>());
}

negative_control!(
    trajectory_interface_circular_rows_differ,
    "the figure-eight's rows, all its start, fail the check that tells boundaries apart",
    expected = "are the same state",
    {
        let p = FigureEight::new();
        let t = over(&p, p.start(), 3);
        check_distinct(&(0..=3).map(|k| row(&t, k)).collect::<Vec<_>>())
    }
);

// ── The figure-eight ───────────────────────────────────────────────────────────────────────────────────────────────

/// Every row of `t` up to `last` is its row 0, bit for bit.
fn check_rows_are_row_zero<P: Provider>(t: &Trajectory<'_, P>) {
    let zero = row(t, 0);
    for k in 1..=t.last() {
        assert!(same_bits(&row(t, k), &zero), "row {k} differs from row 0");
    }
}

#[test]
fn trajectory_interface_figure_eight_row_at_k_period_is_row_zero() {
    let p = FigureEight::new();
    let horizon = ledger::constants::T_HORIZON_MAX.number();
    let t = Trajectory::new(&p, p.start(), horizon).unwrap();
    assert!(t.last() >= 10, "the horizon cap holds many periods");
    assert!(same_bits(&row(&t, 0), &p.start()));
    assert_eq!(t.terminal(), None);
    check_rows_are_row_zero(&t);
}

negative_control!(
    trajectory_interface_figure_eight_row_at_k_period_is_row_zero,
    "the circular member's rows, which move, fail",
    expected = "differs from row 0",
    {
        let p = circular();
        check_rows_are_row_zero(&over(&p, p.start(), 2))
    }
);

// ── The Lagrange states within the derived bounds ──────────────────────────────────────────────────────────────────

/// `|v_x| + |v_y|`.
fn l1(v: [f64; 2]) -> f64 {
    v[0].abs() + v[1].abs()
}

/// `v` turned by `θ`.
fn turn(v: [f64; 2], theta: f64) -> [f64; 2] {
    let (s, c) = (libm::sin(theta), libm::cos(theta));
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}

/// The circular member's bound: 51u per unit of the start's own vector's `|v_x| + |v_y|` (the unturned `rᵢ(0)` or
/// `pᵢ(0)`: every term below multiplies that vector's components, and a turned vector's `|v_x| + |v_y|` can be up to
/// `√2` smaller), for each component of `rᵢ` and `pᵢ` at boundary `k ≤ 7` against the start's vector turned by the
/// test's `θ = 2π·k/8`, `u = 2⁻⁵³`, libm's `sin` and `cos` under one ulp, so at most `2u` on values of magnitude at
/// most 1. The terms, each times the start's `|v_x| + |v_y|`:
/// - the provider's angle `ω̂·fl(k·fl(P/8))`, `P = fl(2π/ω̂)`, is `θ(1 + δ)⁴` (`2π`'s representation, the division,
///   the product by `k`, the product by `ω̂`; `/8` exact), so off by at most `4.01u·θ ≤ 22.1u` at `θ ≤ 7π/4`; the
///   test's `fl(fl(2π·k)/8)` by `3.01u·θ ≤ 16.6u`: the two angles within `38.7u`;
/// - `sin` and `cos` each `2u` on either side: the two `(cos, sin)` within `42.7u`;
/// - a position: the provider's complex product, two products and a sum, `2u`, and the test's turn, `2u`: `46.7u`;
/// - a momentum: the provider's `ż = ω̂·(−sin, cos)`, `u`, its complex product, `2u`, and the mass, `u`; the start's
///   momentum, `2u`, and the test's turn, `2u`: `50.7u`. Both within 51u.
fn circular_bound(v: [f64; 2]) -> f64 {
    51.0 * U * l1(v)
}

/// Each `rᵢ` and `pᵢ` of `got` within `bound` of `want`'s, the bound scaled by `scale`'s same vector.
fn check_within(
    got: &Ic<f64>,
    want: &Ic<f64>,
    scale: &Ic<f64>,
    bound: impl Fn([f64; 2]) -> f64,
    what: &str,
) {
    let wants = want.r.iter().chain(&want.p);
    let scales = scale.r.iter().chain(&scale.p);
    for ((g, w), v) in got.r.iter().chain(&got.p).zip(wants).zip(scales) {
        for d in 0..2 {
            let (err, b) = ((g[d] - w[d]).abs(), bound(*v));
            assert!(err <= b, "{what}: {err:e} exceeds the bound {b:e}");
        }
    }
}

/// The circular member's row `k` against the start turned by `2π·at/8`.
fn check_circular(k: u64, at: u64) {
    let p = circular();
    let start = p.start();
    let t = over(&p, start, 7);
    let theta = TAU * at as f64 / fixture().per_period;
    let want = Ic {
        m: start.m,
        r: start.r.map(|v| turn(v, theta)),
        p: start.p.map(|v| turn(v, theta)),
    };
    check_within(
        &row(&t, k),
        &want,
        &start,
        circular_bound,
        &format!("circular row {k}"),
    );
}

/// The 3-body angular momentum `Σ (xᵢp_yᵢ − yᵢp_xᵢ)`.
fn lz(s: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| s.r[i][0] * s.p[i][1] - s.r[i][1] * s.p[i][0])
        .sum()
}

/// The 3-body energy `Σ |pᵢ|²/2mᵢ − G·Σ mᵢmⱼ/rᵢⱼ`.
fn energy(s: &Ic<f64>) -> f64 {
    let g = ledger::constants::G.number();
    let kinetic: f64 = (0..3)
        .map(|i| (s.p[i][0].powi(2) + s.p[i][1].powi(2)) / (2.0 * s.m[i]))
        .sum();
    let potential: f64 = [(0, 1), (1, 2), (2, 0)]
        .iter()
        .map(|&(i, j)| {
            let d = [s.r[i][0] - s.r[j][0], s.r[i][1] - s.r[j][1]];
            s.m[i] * s.m[j] / (d[0] * d[0] + d[1] * d[1]).sqrt()
        })
        .sum();
    kinetic - g * potential
}

/// The elliptic member's `L_z` at each boundary within `123u·|L₀|` of the start's, at `e = 1/2`. `L_z` is conserved
/// at every eccentric anomaly, so the error of the anomaly drops out: at the float `E` the provider holds, the exact
/// `z × ż = A·b·n·(c² − e·c + s²)/(1 − e·c)` is `A·b·n` (`A = 1/(1 − e)`, `b = A·√(1 − e²)`). The terms, relative to
/// `|L₀|`: libm's `c`, `s` put `c² + s²` within `5u` of 1, `5u/(1 − e)` = `10u`; the components `A(c − e)`, `b·s`,
/// `A·n·s/d`, `b·n·c/d` within `2u`, `4u`, `10u`, `13u` relative (`fl(c − e)` rounds relative to its result; `n` to
/// `3.5u`, `b` to `3u`, `d = 1 − e·c` to `3u`), their cross product, two terms each at most `(1 + e)/(1 − e) = 3`
/// times the result, to `3·16u + u = 49u`; `n` and `b` against the start's `√(μ(1 + e))`, `9u`; each state's
/// assembly, `rᵢ = z·cᵢ` and `pᵢ = mᵢ·(ż·cᵢ)` with `|z||ż|/|z × ż| ≤ 1/√(1 − e²)` and `(|c_x| + |c_y|)² ≤ 2|c|²`,
/// `26u`, twice (the row and the start); and the sums, `3u`: `10 + 49 + 9 + 52 + 3 = 123u`.
fn elliptic_lz_bound(lz0: f64) -> f64 {
    123.0 * U * lz0.abs()
}

/// The elliptic member's closure at its Kepler period, boundary 8, `e = 1/2`, per unit of a vector's
/// `|v_x| + |v_y|`: positions within `(3A + 3)u + b·δE`, momenta within `(A/b)·δE + 26u`, `A = 2`, `b = √3`, with
/// `δE = 44u/(1 − e) + 8u = 96u` the anomaly's error at the period: the mean anomaly `n̂·fl(2π/n̂)` within `3.01u·2π
/// ≤ 20u` of `2π`, the bisection's stop within `24u` of residual (three ulps of `2π`), each divided by `1 − e·cos E =
/// 1 − e`, and one ulp of `2π`, `8u`. Then `z_x = A(cos E − e)` within `A·3u + u` of 1, `z_y = b·sin E` within
/// `b·δE`, `ż_x = −A·n·sin E/d` within `(A/b)·|ż₀|·δE`, `ż_y` within `20u` of `ż₀ = √(μ(1 + e))` (its two
/// evaluations' rounding), and each state's assembly `2u` for positions and `6u` for momenta (with the start's).
/// Positions `175u`, momenta `137u`: the bound reads `175u`.
fn elliptic_closure_bound(v: [f64; 2]) -> f64 {
    175.0 * U * l1(v)
}

/// The homothetic member's energy at a boundary where `|z| = z`, within `μ·u·(25(1/z − 1) + 12/z + 5/(4z²) + 16)` of
/// the start's, `E₀ = −μ` (`I = 1`). Energy is conserved at every eccentric anomaly: at the float `E`,
/// `ż²/2 − μ/z = (μ/A)(−1/2 + δ/(2(1 − c)²))`, `δ = s² + c² − 1`, `|δ| ≤ 5u` from libm, so `5u·μ/(1 − c)²` with
/// `1 − c = 2z`, `5μu/(4z²)`; the kinetic term `μ/z − μ` within `25u` relative (`ż` to `7.5u`, squared, and its
/// assembly and sum, `10u`); the potential `μ/z` within `12u` (positions, differences, the square root, the
/// division and the sum); the start's potential `μ`, `12u`, and `I`'s rounding at the start, `4u`.
fn homothetic_energy_bound(mu: f64, z: f64) -> f64 {
    mu * U * (25.0 * (1.0 / z - 1.0) + 12.0 / z + 5.0 / (4.0 * z * z) + 16.0)
}

/// The elliptic member's `L_z` at boundary `k` against the start's `lz0`.
fn check_lz(row: &Ic<f64>, lz0: f64, k: u64) {
    let (err, b) = ((lz(row) - lz0).abs(), elliptic_lz_bound(lz0));
    assert!(
        err <= b,
        "elliptic L_z at row {k}: {err:e} exceeds the bound {b:e}"
    );
}

#[test]
fn trajectory_interface_lagrange_within_bound() {
    for k in 0..=7 {
        check_circular(k, k);
    }
    let p = elliptic();
    let t = over(&p, p.start(), 8);
    assert_eq!(
        t.time(8).to_bits(),
        p.period().unwrap().to_bits(),
        "boundary 8 is the period"
    );
    let lz0 = lz(&p.start());
    for k in 1..=8 {
        check_lz(&row(&t, k), lz0, k);
    }
    check_within(
        &row(&t, 8),
        &p.start(),
        &p.start(),
        elliptic_closure_bound,
        "elliptic closure",
    );
    let h = homothetic(fixture().per_collapse);
    let t = over(&h, h.start(), 5);
    let e0 = energy(&h.start());
    let c0 = h.start().r[0];
    for k in 1..=5 {
        let s = row(&t, k);
        let z = l1(s.r[0]) / l1(c0);
        assert!(z < 1.0, "row {k} has collapsed inward");
        let radial = s.r[0][0] * s.p[0][0] + s.r[0][1] * s.p[0][1];
        assert!(radial < 0.0, "row {k} falls inward: r·p = {radial:e}");
        let (err, b) = ((energy(&s) - e0).abs(), homothetic_energy_bound(-e0, z));
        assert!(
            err <= b,
            "homothetic energy at row {k}: {err:e} exceeds the bound {b:e}"
        );
        check_homothetic_time(&h, &s, t.time(k), k);
    }
}

/// The homothetic row's own time, read back from its state through the radial Kepler equation, is the boundary's
/// time `t` within `17u·t_c`. From the state alone: `z = |r₀|/|c₀|`, `ż = z·(r₀·p₀)/(m₀|r₀|²)`, then `cos E = 1 − 2z`,
/// `sin E = 2ż(1 − cos E)/n` (`n = π/t_c`, the radial orbit's semi-major axis `1/2`), `E` by `atan2` in `(π, 2π)`, and
/// `t' = (E − sin E − π)/n`. The terms: `z` within `2u` and `ż` within `9u` relative (the provider's `7.5u` and the
/// read-back), so `cos E` within `4u` and `sin E` within `12u` of a point at most `14u` from the unit circle; `E` from
/// `atan2` within `14u`; `E − sin E` with derivative `1 − cos E ≤ 2`, `28u`, and its sums, three ulps of `2π`, `24u`;
/// `n` `1u`: `53u` in `n·t`, `53u/π < 17u` in units of `t_c`.
fn check_homothetic_time(h: &Lagrange, s: &Ic<f64>, t: f64, k: u64) {
    let t_c = h.collapse().unwrap();
    let n = std::f64::consts::PI / t_c;
    let c0 = h.start().r[0];
    let r2 = s.r[0][0].powi(2) + s.r[0][1].powi(2);
    let z = (r2 / (c0[0].powi(2) + c0[1].powi(2))).sqrt();
    let zdot = z * (s.r[0][0] * s.p[0][0] + s.r[0][1] * s.p[0][1]) / (s.m[0] * r2);
    let cos_e = 1.0 - 2.0 * z;
    let sin_e = 2.0 * zdot * (1.0 - cos_e) / n;
    let big_e = libm::atan2(sin_e, cos_e) + TAU;
    let back = (big_e - libm::sin(big_e) - std::f64::consts::PI) / n;
    let (err, b) = ((back - t).abs(), 17.0 * U * t_c);
    assert!(
        err <= b,
        "homothetic row {k}'s time read back: {err:e} exceeds the bound {b:e}"
    );
}

negative_control!(
    trajectory_interface_lagrange_within_bound,
    "a circular row against the next boundary's closed form fails",
    expected = "exceeds the bound",
    check_circular(3, 4)
);

// ── The terminal ───────────────────────────────────────────────────────────────────────────────────────────────────

/// The homothetic member at `divisions` to `last` boundaries has its terminal `want`.
fn check_terminal(divisions: f64, last: u64, want: Option<u64>) {
    let p = homothetic(divisions);
    let got = over(&p, p.start(), last).terminal();
    let want = want.map(|index| Terminal {
        index,
        state: State::Collision,
        detail: Detail::D3,
    });
    assert_eq!(
        got, want,
        "the terminal at {divisions} divisions, horizon {last}"
    );
}

#[test]
fn trajectory_interface_terminal_index_and_kind() {
    let f = fixture();
    check_terminal(f.per_collapse, 10, Some(6));
    check_terminal(f.per_collapse, 6, Some(6));
    check_terminal(f.per_collapse, 5, None);
    check_terminal(f.per_collapse_on_boundary, 10, Some(4));
    for p in [circular(), elliptic()] {
        assert_eq!(over(&p, p.start(), 8).terminal(), None);
        assert_eq!(p.collapse(), None);
        assert_eq!(p.terminal(&p.start()), Ok(None));
    }
    let h = homothetic(f.per_collapse);
    assert_eq!(h.period(), None);
    assert_eq!(
        h.quantum().to_bits(),
        (h.collapse().unwrap() / f.per_collapse).to_bits()
    );
}

negative_control!(
    trajectory_interface_terminal_index_and_kind,
    "a terminal expected one boundary early fails",
    expected = "the terminal at",
    check_terminal(fixture().per_collapse, 10, Some(5))
);

/// Every row of `t` from `index` on is row `index`.
fn check_held<P: Provider>(t: &Trajectory<'_, P>, index: u64) {
    let held = row(t, index);
    for k in index + 1..=t.last() {
        assert!(
            same_bits(&row(t, k), &held),
            "row {k} past the terminal at {index} is not held"
        );
    }
}

#[test]
fn trajectory_interface_terminal_held() {
    let p = homothetic(fixture().per_collapse);
    let t = over(&p, p.start(), 10);
    check_held(&t, t.terminal().unwrap().index);
    for k in 0..=10 {
        assert!(
            row(&t, k).r.iter().flatten().all(|x| x.is_finite()),
            "row {k} is finite"
        );
    }
    check_distinct(&(0..=5).map(|k| row(&t, k)).collect::<Vec<_>>());
    let index = t.terminal().unwrap().index;
    for k in index..=10 {
        let own = p.state(&p.start(), k).unwrap();
        assert!(
            same_bits(&own, &row(&t, index)),
            "the provider holds its terminal at {k} too"
        );
    }
    let held = row(&t, index);
    let radial = held.r[0][0] * held.p[0][0] + held.r[0][1] * held.p[0][1];
    assert!(
        radial < 0.0,
        "the held state is before the collision, still falling: r·p = {radial:e}"
    );
}

negative_control!(
    trajectory_interface_terminal_held,
    "rows that move past a claimed terminal fail",
    expected = "is not held",
    {
        let p = circular();
        check_held(&over(&p, p.start(), 7), 3)
    }
);

// ── Purity ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Reads `a` then `b`, and on a second trajectory `b` then `a` after other reads: the same bits.
fn check_order_free<P: Provider>(p: &P, start: Ic<f64>, last: u64, a: u64, b: u64) {
    let first = over(p, start, last);
    let (fa, fb) = (row(&first, a), row(&first, b));
    let second = over(p, start, last);
    let _ = (row(&second, last), row(&second, 0));
    let (sb, sa) = (row(&second, b), row(&second, a));
    assert!(
        same_bits(&fa, &sa) && same_bits(&fb, &sb),
        "a read depends on an earlier read"
    );
}

#[test]
fn trajectory_interface_reads_order_free() {
    check_order_free(&circular(), circular().start(), 7, 2, 5);
    check_order_free(&elliptic(), elliptic().start(), 8, 8, 3);
    let h = homothetic(fixture().per_collapse);
    check_order_free(&h, h.start(), 10, 9, 4);
    let f = FigureEight::new();
    check_order_free(&f, f.start(), 4, 1, 3);
}

/// A provider whose state moves with each read: what purity forbids.
#[cfg(feature = "controls")]
struct Remembers {
    inner: Lagrange,
    reads: std::cell::Cell<u32>,
}

#[cfg(feature = "controls")]
impl Provider for Remembers {
    fn quantum(&self) -> f64 {
        self.inner.quantum()
    }
    fn terminal(&self, start: &Ic<f64>) -> Result<Option<Terminal>, Refused> {
        self.inner.terminal(start)
    }
    fn state(&self, start: &Ic<f64>, k: u64) -> Result<Ic<f64>, Refused> {
        self.reads.set(self.reads.get() + 1);
        let mut s = self.inner.state(start, k)?;
        s.r[0][0] += f64::from(self.reads.get()) * 1e-9;
        Ok(s)
    }
}

negative_control!(
    trajectory_interface_reads_order_free,
    "a provider whose reads depend on earlier reads fails",
    expected = "depends on an earlier read",
    {
        let p = Remembers {
            inner: circular(),
            reads: std::cell::Cell::new(0),
        };
        check_order_free(&p, circular().start(), 7, 2, 5)
    }
);

// ── The grid and the refusals ──────────────────────────────────────────────────────────────────────────────────────

/// A provider of any start at the quantum `dt`, every state its start.
struct Grid {
    dt: f64,
}

impl Provider for Grid {
    fn quantum(&self) -> f64 {
        self.dt
    }
    fn terminal(&self, _: &Ic<f64>) -> Result<Option<Terminal>, Refused> {
        Ok(None)
    }
    fn state(&self, start: &Ic<f64>, _: u64) -> Result<Ic<f64>, Refused> {
        Ok(*start)
    }
}

/// The last boundary at the quantum `dt` and the horizon `horizon`.
fn last(dt: f64, horizon: f64) -> Result<u64, Refused> {
    Trajectory::new(&Grid { dt }, circular().start(), horizon).map(|t| t.last())
}

/// At `T = fl(k·Δ)` the last boundary is `k`, and one float below it `k − 1`, for every `k` below 200 at the quantum
/// `dt`; returns how often the division's guess was low and high.
fn check_last(dt: f64, offset: u64) -> (u32, u32) {
    let (mut low, mut high) = (0, 0);
    for k in 1..200u64 {
        let at = k as f64 * dt;
        let below = f64::from_bits(at.to_bits() - 1);
        low += u32::from(((at / dt).floor() as u64) < k);
        high += u32::from(((below / dt).floor() as u64) >= k);
        assert_eq!(
            last(dt, at),
            Ok(k + offset),
            "the last boundary at T = {k}·Δ, Δ = {dt}"
        );
        assert_eq!(
            last(dt, below),
            Ok(k - 1),
            "the last boundary below {k}·Δ, Δ = {dt}"
        );
    }
    (low, high)
}

#[test]
fn trajectory_interface_grid() {
    let (mut low, mut high) = (0, 0);
    for dt in [
        0.1,
        0.7,
        1e-3,
        0.013,
        circular().quantum(),
        FigureEight::new().quantum(),
    ] {
        let (l, h) = check_last(dt, 0);
        (low, high) = (low + l, high + h);
    }
    assert!(
        low > 0 && high > 0,
        "the division's guess is corrected both ways: {low} low, {high} high"
    );
    let s = circular().start();
    assert_eq!(last(0.5, 0.0), Ok(0));
    for bad in [-1.0, -f64::from_bits(1), f64::NAN, f64::INFINITY] {
        assert_eq!(
            last(0.5, bad).err(),
            Some(Refused::Horizon),
            "horizon {bad}"
        );
    }
    for bad in [0.0, -0.5, f64::NAN, f64::INFINITY] {
        assert_eq!(last(bad, 1.0).err(), Some(Refused::Grid), "quantum {bad}");
    }
    assert_eq!(
        last(1.0, 4_503_599_627_370_495.0),
        Ok(4_503_599_627_370_495)
    );
    assert_eq!(
        last(1.0, 4_503_599_627_370_496.0).err(),
        Some(Refused::Grid)
    );
    let big = 134_217_728.0;
    assert_eq!(
        last(big, 5.0 * big),
        Ok(5),
        "a quantum of 2²⁷ holds index 5"
    );
    assert_eq!(
        last(0.0, 0.0).err(),
        Some(Refused::Grid),
        "quantum 0 at horizon 0"
    );
    let p = circular();
    let t = over(&p, s, 7);
    assert_eq!(
        t.state(8).err(),
        Some(Refused::PastHorizon { k: 8, last: 7 })
    );
    let f = FigureEight::new();
    assert_eq!(
        Trajectory::new(&p, f.start(), 1.0).err(),
        Some(Refused::Start)
    );
    assert_eq!(Trajectory::new(&f, s, 1.0).err(), Some(Refused::Start));
    assert_eq!(p.state(&f.start(), 1).err(), Some(Refused::Start));
    assert_eq!(f.state(&s, 1).err(), Some(Refused::Start));
    assert_eq!(
        FigureEight::default().quantum().to_bits(),
        f.quantum().to_bits()
    );
}

negative_control!(
    trajectory_interface_grid,
    "a last boundary one off at an exact multiple fails",
    expected = "the last boundary at",
    {
        check_last(0.1, 1);
    }
);

// ── Kepler's equation ──────────────────────────────────────────────────────────────────────────────────────────────

/// `E − e·sin E` within four ulps of `M`, the larger of the two, for `E` the solver's.
fn check_kepler(e: f64, mean: f64, shift: f64) {
    let x = eccentric_anomaly(e, mean) + shift;
    let residual = (x - e * libm::sin(x) - mean).abs();
    let ulp = |v: f64| f64::from_bits(v.abs().to_bits() + 1) - v.abs();
    let bound = 4.0 * ulp(x.abs().max(mean.abs()));
    assert!(
        residual <= bound,
        "Kepler's equation at e = {e}, M = {mean}: residual {residual:e} over {bound:e}"
    );
}

#[test]
fn trajectory_interface_kepler_equation() {
    for (e, mean) in [
        (0.5, 1.0),
        (0.5, 6.0),
        (0.9, 0.3),
        (1.0, 1e-3),
        (0.5, 0.0),
        (1.0, 4.0),
        (1.0, 6.2),
        (0.1, 3.0),
    ] {
        check_kepler(e, mean, 0.0);
    }
    assert_eq!(
        eccentric_anomaly(0.5, 0.0).to_bits(),
        0.0f64.to_bits(),
        "M = 0: the exact root 0"
    );
}

/// `eccentric_anomaly` at non-finite input is NaN, returned, never a loop.
fn check_kepler_not_finite(e: f64, mean: f64) {
    assert!(
        eccentric_anomaly(e, mean).is_nan(),
        "E at e = {e}, M = {mean} is not NaN"
    );
}

#[test]
fn trajectory_interface_kepler_not_finite() {
    for (e, mean) in [
        (f64::NAN, 1.0),
        (0.5, f64::NAN),
        (f64::INFINITY, 1.0),
        (0.5, f64::NEG_INFINITY),
    ] {
        check_kepler_not_finite(e, mean);
    }
}

negative_control!(
    trajectory_interface_kepler_not_finite,
    "a finite input, whose anomaly is a number, fails",
    expected = "is not NaN",
    check_kepler_not_finite(0.5, 1.0)
);

/// `Lagrange::try_new` refuses `(m, member, divisions)`.
fn check_refused(m: [f64; 3], member: Member, divisions: f64) {
    assert_eq!(
        Lagrange::try_new(m, member, divisions).err(),
        Some(Refused::Inputs),
        "the inputs {m:?}, {member:?}, {divisions} are not refused"
    );
}

#[test]
fn trajectory_interface_lagrange_refuses_inputs() {
    let m = fixture().masses;
    for e in [0.0, 1.0, -0.5, 1.5, f64::NAN, f64::INFINITY] {
        check_refused(m, Member::Elliptic { e }, 8.0);
    }
    for divisions in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        for member in [
            Member::Circular,
            Member::Homothetic,
            Member::Elliptic { e: 0.5 },
        ] {
            check_refused(m, member, divisions);
        }
    }
    for bad in [0.0, -0.25, f64::NAN, f64::INFINITY] {
        for i in 0..3 {
            let mut m = m;
            m[i] = bad;
            check_refused(m, Member::Circular, 8.0);
        }
    }
    for e in [f64::MIN_POSITIVE, 0.5, 1.0 - f64::EPSILON] {
        assert!(
            Lagrange::try_new(m, Member::Elliptic { e }, 8.0).is_ok(),
            "e = {e} is elliptic"
        );
    }
    assert!(Lagrange::try_new(m, Member::Homothetic, f64::MIN_POSITIVE).is_ok());
    let refused = std::panic::catch_unwind(|| Lagrange::new(m, Member::Circular, f64::NAN));
    assert!(
        refused.is_err(),
        "Lagrange::new panics where try_new refuses"
    );
}

negative_control!(
    trajectory_interface_lagrange_refuses_inputs,
    "admissible inputs are not refused",
    expected = "are not refused",
    check_refused(fixture().masses, Member::Elliptic { e: 0.5 }, 8.0)
);

negative_control!(
    trajectory_interface_kepler_equation,
    "an anomaly a millionth off fails",
    expected = "residual",
    check_kepler(0.5, 1.0, 1e-6)
);

// ── validation reads the lower crate's constants ──────────────────────────────────────────────────────────────────

/// `validation`'s figure-eight start is the one built from `constants`.
fn check_validation_reads(constants: &ledger::fixtures::FigureEight) {
    let ours = FigureEight::from_constants(constants).start();
    assert!(
        same_bits(&validation::drift::figure_eight().ic, &ours),
        "validation's figure_eight() is not the start built from these constants"
    );
}

#[test]
fn trajectory_interface_validation_reads_ledger_constants() {
    check_validation_reads(&ledger::fixtures::figure_eight());
    let constants = ledger::fixtures::figure_eight();
    assert_eq!(
        validation::drift::FIGURE_EIGHT_X1.map(f64::to_bits),
        constants.x1.map(f64::to_bits)
    );
    assert_eq!(
        validation::drift::FIGURE_EIGHT_V3.map(f64::to_bits),
        constants.v3.map(f64::to_bits)
    );
    let f = FigureEight::new();
    assert!(same_bits(&f.start(), &validation::drift::figure_eight().ic));
}

/// The figure-eight's quantum is `T₈` carried to the sim's units, `√3·T₈·λ^{3/2}`, `λ = I^{−1/2}` with `I` the moment
/// of inertia of the published state at the masses `1/3`, within 16u relative: `λ` to 4u (`I`'s products and sum
/// 3u, its inverse square root 1u, step 0's power-of-two step exact), `λ^{3/2}` 7u, `√3` and the products 3u; the
/// test's `I^{−3/4}`, 2u, and its products, 2u: 16u. `skew` scales the expected period, for the control.
fn check_figure_eight_period(f: &FigureEight, skew: f64) {
    let c = ledger::fixtures::figure_eight();
    let inertia = 2.0 / 3.0 * (c.x1[0] * c.x1[0] + c.x1[1] * c.x1[1]);
    let want = c.period * 3f64.sqrt() * inertia.powf(-0.75) * (1.0 + skew);
    let err = (f.quantum() - want).abs() / want;
    assert!(
        err <= 16.0 * U,
        "the figure-eight's quantum is {err:e} from √3·T₈·λ^(3/2)"
    );
}

/// `|a − b|`, as a distance.
fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The Lagrange members' starts are the configurations the closed form names, measured from the start alone, each
/// within 32u relative (each position within 3u·a of the exact: a vertex's product 1u, the centre of mass's products,
/// sum and division 2u; so a side measured within 7.5u, with its norm): the three sides equal; at masses summing to 1,
/// `I = Σmᵢ|rᵢ|² = 1` (the scale gauge); the period `2π·√(a³/(G·M))` circular, `2π·√(A³a³/(G·M))` elliptic
/// (`A = 1/(1 − e)`), and the collapse `(π/2)·√(a³/(2G·M))` homothetic, each with the side `a` measured, against the
/// provider's (its `a` 1.5u, `μ` 7.5u, the square root, `2π` and the division 6.3u; the test's side cubed 22.5u, the
/// rest 3u: 31.3u); the circular start's speeds `ω·|rᵢ|` and its momenta perpendicular to its positions (16u, as for
/// the periods, each momentum's rounding 3u). `scale` multiplies the masses, so `M` need not be 1.
fn check_starts(scale: f64, skew: f64) {
    let m = fixture().masses.map(|x| x * scale);
    let e = fixture().eccentricity;
    let g = ledger::constants::G.number();
    let total = m[0] + m[1] + m[2];
    let rel = |got: f64, want: f64, what: &str| {
        let err = (got - want).abs() / want.abs();
        assert!(err <= 32.0 * U, "{what}: {err:e} relative, over the bound");
    };
    for (member, a_power) in [
        (Member::Circular, 1.0),
        (Member::Elliptic { e }, 1.0 / (1.0 - e)),
    ] {
        let p = Lagrange::new(m, member, 8.0);
        let s = p.start();
        let a = dist(s.r[0], s.r[1]);
        rel(dist(s.r[1], s.r[2]), a, "side 1-2 against side 0-1");
        rel(dist(s.r[2], s.r[0]), a, "side 2-0 against side 0-1");
        if scale == 1.0 {
            let inertia: f64 = (0..3)
                .map(|i| m[i] * (s.r[i][0].powi(2) + s.r[i][1].powi(2)))
                .sum();
            rel(inertia, 1.0, "the start's I");
        }
        let big_a = a * a_power;
        let want = TAU * (big_a * big_a * big_a / (g * total)).sqrt() * (1.0 + skew);
        rel(
            p.period().unwrap(),
            want,
            "the period from the measured side",
        );
        if member == Member::Circular {
            let w = TAU / want;
            for ((r, q), mi) in s.r.iter().zip(&s.p).zip(m) {
                let (radius, momentum) = (dist(*r, [0.0, 0.0]), dist(*q, [0.0, 0.0]));
                rel(momentum / mi, w * radius, "a circular start's speed");
                let dot = r[0] * q[0] + r[1] * q[1];
                assert!(
                    dot.abs() <= 32.0 * U * radius * momentum,
                    "a circular start's momentum is not perpendicular"
                );
            }
        }
    }
    let h = Lagrange::new(m, Member::Homothetic, 4.0);
    let s = h.start();
    let a = dist(s.r[0], s.r[1]);
    let want = std::f64::consts::FRAC_PI_2 * (a * a * a / (2.0 * g * total)).sqrt() * (1.0 + skew);
    rel(
        h.collapse().unwrap(),
        want,
        "the collapse from the measured side",
    );
    assert!(
        s.p.iter().flatten().all(|&x| x == 0.0),
        "the homothetic start is at rest"
    );
}

#[test]
fn trajectory_interface_lagrange_starts() {
    check_starts(1.0, 0.0);
    check_starts(2.0, 0.0);
}

negative_control!(
    trajectory_interface_lagrange_starts,
    "a period a millionth off fails",
    expected = "over the bound",
    check_starts(1.0, 1e-6)
);

#[test]
fn trajectory_interface_figure_eight_period() {
    check_figure_eight_period(&FigureEight::new(), 0.0);
}

negative_control!(
    trajectory_interface_figure_eight_period,
    "a period a millionth off fails",
    expected = "from √3·T₈·λ^(3/2)",
    check_figure_eight_period(&FigureEight::new(), 1e-6)
);

negative_control!(
    trajectory_interface_validation_reads_ledger_constants,
    "constants with one digit changed fail",
    expected = "is not the start built from these constants",
    {
        let mut c = ledger::fixtures::figure_eight();
        c.x1[0] += 1e-8;
        check_validation_reads(&c)
    }
);

/// The trajectory interface on providers of its own and the Lagrange member.
/// - the interface on a provider of the test's own (§ 18.7: "a test of the interface itself"): a row is the provider's state
///   bitwise, the last boundary is the greatest `k` with `k·Δ ≤ T` by products, a read past the horizon is refused, a
///   terminal is held at every later boundary, reads are order-free;
/// - the Lagrange circular member against the test's own closed form (the start rotated by `ωt`, `ω² = G·M/a³` from the
///   start's measured side), with a bound derived below, every row read within one period, the rows pairwise apart,
///   and the rows solving Newton's equations for the three bodies (each body's force `−mᵢω²rᵢ`);
/// - the elliptic member: homographic (equilateral at every row, a central configuration), `E` and `L_z` conserved, the
///   apocentre at half the Kepler period at `(1 + e)/(1 − e)` times the side, back at the start after one period;
/// - the homothetic member: the collapse time `π/√(8μ)` from the measured side, the rows before it on the test's own radial
///   Kepler solution (`|z| = cos²β`, `β + sin β cos β = √(2μ)·t`), the terminal at the first boundary at or after
///   `t_c`, kind collision (triple), held, still falling (open: the held state's value is not asserted);
/// - the figure-eight: every boundary row its start bitwise, its quantum `T₈` carried to the sim's units, its start
///   `validation`'s, and the constants `ledger`'s with the corpus's digits;
/// - controls: a row one boundary off, a terminal not held, a read depending on an earlier read, a figure-eight
///   not read from `ledger`'s constants, a state not a rigid rotation, a terminal at the wrong index.
mod trajectory_checks {
    use std::f64::consts::{PI, TAU};

    use engine::trajectory::{
        same_bits, FigureEight, Lagrange, Member, Provider, Refused, Terminal, Trajectory,
    };
    use kernel::decode::Ic;
    use ledger::display::{Detail, State};
    use validation::negative_control;

    /// The unit roundoff `u = 2⁻⁵³`.
    const U: f64 = f64::EPSILON / 2.0;

    fn g() -> f64 {
        ledger::constants::G.number()
    }

    // ── Small vector helpers ───────────────────────────────────────────────────────────────────────────────────────────

    fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
        [a[0] - b[0], a[1] - b[1]]
    }

    fn norm(a: [f64; 2]) -> f64 {
        a[0].hypot(a[1])
    }

    fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
        a[0] * b[0] + a[1] * b[1]
    }

    fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
        a[0] * b[1] - a[1] * b[0]
    }

    fn rotate(v: [f64; 2], theta: f64) -> [f64; 2] {
        let (s, c) = theta.sin_cos();
        [c * v[0] - s * v[1], s * v[0] + c * v[1]]
    }

    /// The three side lengths `|r₀ − r₁|`, `|r₁ − r₂|`, `|r₂ − r₀|`.
    fn sides(s: &Ic<f64>) -> [f64; 3] {
        [
            norm(sub(s.r[0], s.r[1])),
            norm(sub(s.r[1], s.r[2])),
            norm(sub(s.r[2], s.r[0])),
        ]
    }

    fn mean_side(s: &Ic<f64>) -> f64 {
        sides(s).iter().sum::<f64>() / 3.0
    }

    fn total_mass(s: &Ic<f64>) -> f64 {
        s.m.iter().sum()
    }

    fn lz(s: &Ic<f64>) -> f64 {
        (0..3).map(|i| cross(s.r[i], s.p[i])).sum()
    }

    fn energy(s: &Ic<f64>) -> f64 {
        let kinetic: f64 = (0..3).map(|i| dot(s.p[i], s.p[i]) / (2.0 * s.m[i])).sum();
        let mut potential = 0.0;
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            potential -= g() * s.m[i] * s.m[j] / norm(sub(s.r[i], s.r[j]));
        }
        kinetic + potential
    }

    /// The Newtonian force on body `i`: `Σⱼ G·mᵢ·mⱼ·(rⱼ − rᵢ)/|rⱼ − rᵢ|³`.
    fn force(s: &Ic<f64>, i: usize) -> [f64; 2] {
        let mut f = [0.0, 0.0];
        for j in 0..3 {
            if j != i {
                let d = sub(s.r[j], s.r[i]);
                let r = norm(d);
                let k = g() * s.m[i] * s.m[j] / (r * r * r);
                f[0] += k * d[0];
                f[1] += k * d[1];
            }
        }
        f
    }

    /// `μ = G·M/a³` from the start's measured side `a`.
    fn mu_of(start: &Ic<f64>) -> f64 {
        let a = mean_side(start);
        g() * total_mass(start) / (a * a * a)
    }

    // ── The fixtures as the ledger's inputs name them ──────────────────────────────────────────────────────────────────

    fn inputs() -> ledger::fixtures::Lagrange {
        ledger::fixtures::lagrange()
    }

    fn circular() -> Lagrange {
        Lagrange::new(inputs().masses, Member::Circular, inputs().per_period)
    }

    fn elliptic() -> Lagrange {
        let f = inputs();
        Lagrange::new(
            f.masses,
            Member::Elliptic { e: f.eccentricity },
            f.per_period,
        )
    }

    fn homothetic(divisions: f64) -> Lagrange {
        Lagrange::new(inputs().masses, Member::Homothetic, divisions)
    }

    /// A trajectory of `p` from `start` whose last boundary is `last`: the horizon half a quantum past `last·Δ`, so the
    /// last boundary does not hang on the product's rounding.
    fn upto<P: Provider>(p: &P, start: Ic<f64>, last: u64) -> Trajectory<'_, P> {
        let t = Trajectory::new(p, start, (last as f64 + 0.5) * p.quantum())
            .unwrap_or_else(|e| panic!("the trajectory is refused: {e:?}"));
        assert_eq!(t.last(), last, "the horizon ends at boundary {last}");
        t
    }

    fn read<P: Provider>(t: &Trajectory<'_, P>, k: u64) -> Ic<f64> {
        t.state(k)
            .unwrap_or_else(|e| panic!("boundary {k} is refused: {e:?}"))
    }

    // ── A provider of the test's own: the interface itself (§ 18.7, "a test of the interface itself") ─────────────────────────

    /// A provider whose state at `k` carries `k` in body 0's `x`, its terminal, if any, at `term`; its own `state` does
    /// not hold the terminal, so the holding is the interface's.
    struct Steps {
        dt: f64,
        term: Option<u64>,
    }

    fn steps_start() -> Ic<f64> {
        Ic {
            m: [0.5, 0.25, 0.25],
            r: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            p: [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        }
    }

    impl Provider for Steps {
        fn quantum(&self) -> f64 {
            self.dt
        }

        fn terminal(&self, _start: &Ic<f64>) -> Result<Option<Terminal>, Refused> {
            Ok(self.term.map(|index| Terminal {
                index,
                state: State::Collision,
                detail: Detail::D3,
            }))
        }

        fn state(&self, start: &Ic<f64>, k: u64) -> Result<Ic<f64>, Refused> {
            let mut s = *start;
            s.r[0][0] += k as f64;
            Ok(s)
        }
    }

    /// A provider whose state depends on how many reads came before: impure, for the order control.
    #[cfg(feature = "controls")]
    struct Leaky {
        reads: std::cell::Cell<u64>,
    }

    #[cfg(feature = "controls")]
    impl Provider for Leaky {
        fn quantum(&self) -> f64 {
            0.25
        }

        fn terminal(&self, _start: &Ic<f64>) -> Result<Option<Terminal>, Refused> {
            Ok(None)
        }

        fn state(&self, start: &Ic<f64>, k: u64) -> Result<Ic<f64>, Refused> {
            self.reads.set(self.reads.get() + 1);
            let mut s = *start;
            s.r[0][0] += k as f64 + self.reads.get() as f64 * 1e-3;
            Ok(s)
        }
    }

    /// The greatest `k` with `fl(k·Δ) ≤ T`, by a scan of products from 0: the definition of § 18.2's boundary, no
    /// division anywhere.
    fn last_by_scan(dt: f64, horizon: f64) -> u64 {
        let mut k = 0u64;
        while ((k + 1) as f64) * dt <= horizon {
            k += 1;
        }
        k
    }

    /// Across quanta and horizons at, one ulp either side of, and half a quantum past each `j·Δ`, `last(Δ, T)` is the
    /// greatest `k` with `k·Δ ≤ T`, by products.
    fn check_last_by_products(last: impl Fn(f64, f64) -> u64) {
        let quanta = [0.1, 0.7, 1.0 / 3.0, PI / 8.0, 1e-3, 0.3, 2.5];
        for dt in quanta {
            for j in 0..60u64 {
                let at = j as f64 * dt;
                for horizon in [
                    at,
                    f64::from_bits(at.to_bits().saturating_sub(1)),
                    f64::from_bits(at.to_bits() + 1),
                    at + 0.5 * dt,
                ] {
                    if horizon < 0.0 {
                        continue;
                    }
                    assert_eq!(
                    last(dt, horizon),
                    last_by_scan(dt, horizon),
                    "Δ = {dt:e}, T = {horizon:e}: the last boundary is the greatest k with k·Δ ≤ T"
                );
                }
            }
        }
    }

    #[test]
    fn trajectory_interface_grid_by_products() {
        check_last_by_products(|dt, horizon| {
            Trajectory::new(&Steps { dt, term: None }, steps_start(), horizon)
                .unwrap()
                .last()
        });
        // The cases where a quotient and the products may disagree: 0.3/0.1 rounds below 3 and 3·0.1 above 0.3.
        let p = Steps {
            dt: 0.1,
            term: None,
        };
        assert_eq!(Trajectory::new(&p, steps_start(), 0.3).unwrap().last(), 2);
        assert_eq!(
            Trajectory::new(&p, steps_start(), 3.0 * 0.1)
                .unwrap()
                .last(),
            3
        );
        // T = 0: the start alone.
        let t = Trajectory::new(&p, steps_start(), 0.0).unwrap();
        assert_eq!(t.last(), 0);
        assert!(same_bits(&read(&t, 0), &steps_start()));
    }

    negative_control!(
        trajectory_interface_grid_by_products,
        "a last boundary by the quotient's floor, not by products, fails",
        expected = "the last boundary is the greatest k",
        check_last_by_products(|dt, horizon| (horizon / dt).floor() as u64)
    );

    /// `state` reads boundary `last` and refuses `last + 1` and `u64::MAX` as past the horizon.
    fn check_past_refused(state: impl Fn(u64) -> Result<Ic<f64>, Refused>, last: u64) {
        assert!(state(last).is_ok(), "boundary {last} is refused");
        assert_eq!(
            state(last + 1).err(),
            Some(Refused::PastHorizon { k: last + 1, last }),
            "boundary {} past the horizon is not refused",
            last + 1
        );
        assert!(state(u64::MAX).is_err(), "u64::MAX is not refused");
    }

    #[test]
    fn trajectory_interface_past_horizon_refused() {
        let p = Steps {
            dt: 0.25,
            term: None,
        };
        let t = upto(&p, steps_start(), 4);
        check_past_refused(|k| t.state(k), 4);
    }

    negative_control!(
        trajectory_interface_past_horizon_refused,
        "the provider read directly, with no horizon to refuse past, fails",
        expected = "past the horizon is not refused",
        {
            let p = Steps {
                dt: 0.25,
                term: None,
            };
            check_past_refused(|k| p.state(&steps_start(), k), 4)
        }
    );

    /// Every row `0..=last` read through `t` is the provider's state at that boundary, bit for bit.
    fn check_rows_are_providers<P: Provider>(
        p: &P,
        start: &Ic<f64>,
        last: u64,
        row: impl Fn(u64) -> Ic<f64>,
    ) {
        for k in 0..=last {
            let want = p.state(start, k).unwrap();
            assert!(
                same_bits(&row(k), &want),
                "row {k} is not the provider's state at boundary {k}"
            );
        }
    }

    #[test]
    fn trajectory_interface_row_is_providers_state() {
        let p = Steps {
            dt: 0.125,
            term: None,
        };
        let t = upto(&p, steps_start(), 9);
        check_rows_are_providers(&p, &steps_start(), 9, |k| read(&t, k));
        for k in 0..=9 {
            assert_eq!(t.time(k).to_bits(), (k as f64 * 0.125).to_bits());
        }
        // And on the Lagrange circular member, whose rows all differ (below).
        let c = circular();
        let t = upto(&c, c.start(), 7);
        check_rows_are_providers(&c, &c.start(), 7, |k| read(&t, k));
    }

    negative_control!(
        trajectory_interface_row_is_providers_state,
        "a row read one boundary off fails, on the Lagrange circular member",
        expected = "is not the provider's state",
        {
            let c = circular();
            let t = upto(&c, c.start(), 8);
            check_rows_are_providers(&c, &c.start(), 7, |k| read(&t, k + 1))
        }
    );

    /// Every row from `index` to `last` is row `index`, bit for bit: the terminal is held.
    fn check_held(index: u64, last: u64, row: impl Fn(u64) -> Ic<f64>) {
        let held = row(index);
        for k in index..=last {
            assert!(
                same_bits(&row(k), &held),
                "row {k}, past the terminal at {index}, is not held"
            );
        }
    }

    #[test]
    fn trajectory_interface_interface_holds_terminal() {
        let p = Steps {
            dt: 0.5,
            term: Some(3),
        };
        let t = upto(&p, steps_start(), 8);
        let term = t
            .terminal()
            .expect("the terminal at 3 is within the horizon");
        assert_eq!(term.index, 3);
        // Before the terminal, the provider's rows; from it on, the terminal's.
        check_rows_are_providers(&p, &steps_start(), 3, |k| read(&t, k));
        check_held(3, 8, |k| read(&t, k));
    }

    negative_control!(
        trajectory_interface_interface_holds_terminal,
        "a terminal not held fails: the provider's own unheld rows past it",
        expected = "is not held",
        {
            let p = Steps {
                dt: 0.5,
                term: Some(3),
            };
            check_held(3, 8, |k| p.state(&steps_start(), k).unwrap())
        }
    );

    /// Reads of `0..=last` through fresh trajectories in three orders, each read twice and between reads of another
    /// provider, give one bit pattern per boundary.
    fn check_order_free<P: Provider>(p: &P, start: Ic<f64>, last: u64) {
        let other = circular();
        let ot = upto(&other, other.start(), 3);
        let n = last + 1;
        let forward: Vec<Ic<f64>> = {
            let t = upto(p, start, last);
            (0..n).map(|k| read(&t, k)).collect()
        };
        let backward: Vec<Ic<f64>> = {
            let t = upto(p, start, last);
            let mut v: Vec<Ic<f64>> = (0..n).rev().map(|k| read(&t, k)).collect();
            v.reverse();
            v
        };
        let t = upto(p, start, last);
        // A stride coprime to n visits every boundary out of order.
        let stride = (1..n).rev().find(|s| gcd(*s, n) == 1).unwrap_or(1);
        let mut scattered = vec![None; n as usize];
        for i in 0..n {
            let k = (i * stride + 1) % n;
            let _ = read(&ot, i % 4);
            let a = read(&t, k);
            let b = read(&t, k);
            assert!(
                same_bits(&a, &b),
                "boundary {k} read twice: the reads depend on order"
            );
            scattered[k as usize] = Some(a);
        }
        for k in 0..n as usize {
            let s = scattered[k].unwrap();
            assert!(
                same_bits(&forward[k], &backward[k]) && same_bits(&forward[k], &s),
                "boundary {k}: the reads depend on order"
            );
        }
    }

    fn gcd(a: u64, b: u64) -> u64 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }

    #[test]
    fn trajectory_interface_reads_order_free_steps_and_rebuilt() {
        let c = circular();
        check_order_free(&c, c.start(), 7);
        let e = elliptic();
        check_order_free(&e, e.start(), 8);
        let h = homothetic(inputs().per_collapse);
        check_order_free(&h, h.start(), 9);
        let f = FigureEight::new();
        check_order_free(&f, f.start(), 4);
        let s = Steps {
            dt: 0.5,
            term: Some(3),
        };
        check_order_free(&s, steps_start(), 6);
        // A provider built again gives the same bits: purity in `(start, T, k)`, not in the object.
        let (c1, c2) = (circular(), circular());
        let (t1, t2) = (upto(&c1, c1.start(), 7), upto(&c2, c2.start(), 7));
        for k in (0..=7).rev() {
            assert!(same_bits(&read(&t1, k), &read(&t2, k)));
        }
    }

    negative_control!(
        trajectory_interface_reads_order_free_steps_and_rebuilt,
        "a read depending on an earlier read fails",
        expected = "the reads depend on order",
        {
            let p = Leaky {
                reads: std::cell::Cell::new(0),
            };
            check_order_free(&p, steps_start(), 5)
        }
    );

    // ── The Lagrange circular member ───────────────────────────────────────────────────────────────────────────────────

    /// The start's gauge (§ 18.7, "the scale gauge"): the masses `ledger`'s, the centre of mass at 0, `Σp = 0`, `I = 1`,
    /// equilateral. The bounds: each sum is a few roundings of terms below 1, so `16u`.
    fn check_lagrange_start(s: &Ic<f64>) {
        assert_eq!(s.m.map(f64::to_bits), inputs().masses.map(f64::to_bits));
        let tol = 16.0 * U;
        for d in 0..2 {
            let com: f64 = (0..3).map(|i| s.m[i] * s.r[i][d]).sum();
            let mom: f64 = (0..3).map(|i| s.p[i][d]).sum();
            assert!(com.abs() <= tol, "the centre of mass is at {com:e}");
            assert!(mom.abs() <= tol, "the total momentum is {mom:e}");
        }
        let inertia: f64 = (0..3).map(|i| s.m[i] * dot(s.r[i], s.r[i])).sum();
        assert!((inertia - 1.0).abs() <= tol, "I = {inertia}");
        let [a, b, c] = sides(s);
        assert!(
            (a - b).abs() <= tol * a && (b - c).abs() <= tol * a,
            "the start is not equilateral: {a} {b} {c}"
        );
    }

    /// Row `k` against the test's closed form: the start rotated by `θ = ω·k·Δ`, `ω = √(G·M/a³)` from the start's measured side.
    ///
    /// The bound, per component, `256u` times the body's `|r|` or `|p|`: `ω` from the measured side differs from the
    /// provider's by a few `u` relatively (the side, a hypot of differences, `≤ 4u`; `ω ∝ a^{−3/2}`, `≤ 8u` with the
    /// root and quotient), `θ ≤ 2π` within the period, so `|δθ| ≤ 2π·(8u + 4u) < 80u` with `Δ`'s and the product's
    /// roundings; `sin` and `cos` within an ulp on either side, `≤ 4u`; the complex products, `≤ 4u`; under `100u`, so
    /// `256u` leaves room and is still `10¹³` times below the `45°` between neighbouring rows.
    fn check_circular_row(start: &Ic<f64>, dt: f64, k: u64, got: &Ic<f64>) {
        let w = mu_of(start).sqrt();
        let theta = w * (k as f64 * dt);
        for i in 0..3 {
            for (got, was, what) in [(got.r[i], start.r[i], "r"), (got.p[i], start.p[i], "p")] {
                let want = rotate(was, theta);
                let bound = 256.0 * U * norm(was);
                for d in 0..2 {
                    assert!(
                    (got[d] - want[d]).abs() <= bound,
                    "row {k}: {what}{i}[{d}] = {} is not the closed form's rotation {} (bound {bound:e})",
                    got[d],
                    want[d]
                );
                }
            }
        }
    }

    #[test]
    fn trajectory_interface_circular_closed_form() {
        let c = circular();
        let s = c.start();
        check_lagrange_start(&s);
        let w = mu_of(&s).sqrt();
        // The circular velocity: pᵢ = mᵢ·ω·(−yᵢ, xᵢ).
        for i in 0..3 {
            let want = [-s.m[i] * w * s.r[i][1], s.m[i] * w * s.r[i][0]];
            assert!(
                norm(sub(s.p[i], want)) <= 32.0 * U * norm(s.p[i]),
                "body {i} is not at the circular velocity"
            );
        }
        // The period 2π/ω and the quantum: every row read (0 to 7) lies within one period, kΔ < 2π/ω.
        let period = TAU / w;
        assert!((c.period().unwrap() - period).abs() <= 64.0 * U * period);
        let t = upto(&c, s, 7);
        assert!(
            7.0 * t.quantum() < period,
            "a row read lies past one period"
        );
        for k in 0..=7 {
            check_circular_row(&s, t.quantum(), k, &read(&t, k));
        }
        assert!(same_bits(&read(&t, 0), &s), "row 0 is the start");
    }

    negative_control!(
        trajectory_interface_circular_closed_form,
        "a row one boundary off is not the closed form's",
        expected = "is not the closed form's rotation",
        {
            let c = circular();
            let t = upto(&c, c.start(), 8);
            check_circular_row(&c.start(), t.quantum(), 3, &read(&t, 4))
        }
    );

    /// Every two rows are apart by more than a tenth of the smallest body's distance from the centre: the rows within one
    /// period are rotations by distinct angles in `(0, 2π)`, at least `2π/8` apart.
    fn check_rows_apart(rows: &[Ic<f64>]) {
        let scale = (0..3)
            .map(|i| norm(rows[0].r[i]))
            .fold(f64::INFINITY, f64::min);
        for (i, a) in rows.iter().enumerate() {
            for (j, b) in rows.iter().enumerate().skip(i + 1) {
                let gap = (0..3)
                    .map(|n| norm(sub(a.r[n], b.r[n])))
                    .fold(0.0, f64::max);
                assert!(gap > 0.1 * scale, "rows {i} and {j} do not differ");
            }
        }
    }

    #[test]
    fn trajectory_interface_circular_rows_apart() {
        let c = circular();
        let t = upto(&c, c.start(), 7);
        check_rows_apart(&(0..=7).map(|k| read(&t, k)).collect::<Vec<_>>());
    }

    negative_control!(
        trajectory_interface_circular_rows_apart,
        "the figure-eight's rows, all its start, are not apart",
        expected = "do not differ",
        {
            let f = FigureEight::new();
            let t = upto(&f, f.start(), 3);
            check_rows_apart(&(0..=3).map(|k| read(&t, k)).collect::<Vec<_>>())
        }
    );

    /// `s` is a rigid rotation under gravity: each body's Newtonian force is `−mᵢ·ω²·rᵢ`, with `ω = |p₀|/(m₀·|r₀|)`
    /// measured from the state. Relative `10⁻¹²`: the forces are sums of three terms of a few roundings each, the measured
    /// `ω²` a few more, `~100u`, well inside.
    fn check_rigid_under_gravity(s: &Ic<f64>, k: u64) {
        let w = norm(s.p[0]) / (s.m[0] * norm(s.r[0]));
        for i in 0..3 {
            let f = force(s, i);
            let want = [-s.m[i] * w * w * s.r[i][0], -s.m[i] * w * w * s.r[i][1]];
            assert!(
            norm(sub(f, want)) <= 1e-12 * norm(f),
            "row {k}: body {i} is not a rigid rotation under gravity: F = {f:?}, −mω²r = {want:?}"
        );
        }
    }

    #[test]
    fn trajectory_interface_circular_solves_newton() {
        let c = circular();
        let t = upto(&c, c.start(), 7);
        let lz0 = lz(&c.start());
        let e0 = energy(&c.start());
        assert!(lz0 > 0.0, "the start turns counter-clockwise");
        for k in 0..=7 {
            let s = read(&t, k);
            check_rigid_under_gravity(&s, k);
            // The mirror never folded: L_z keeps its sign and value.
            assert!((lz(&s) - lz0).abs() <= 1e-13 * lz0.abs(), "row {k}: L_z");
            assert!((energy(&s) - e0).abs() <= 1e-13 * e0.abs(), "row {k}: E");
        }
    }

    negative_control!(
        trajectory_interface_circular_solves_newton,
        "a state spinning one per cent too fast is no rigid rotation under gravity",
        expected = "is not a rigid rotation under gravity",
        {
            let mut s = circular().start();
            for i in 0..3 {
                s.p[i] = s.p[i].map(|x| 1.01 * x);
            }
            check_rigid_under_gravity(&s, 0)
        }
    );

    // ── The Lagrange elliptic member ───────────────────────────────────────────────────────────────────────────────────

    /// `s` is a central configuration: equilateral, and each body's force pointing at the centre of mass with
    /// `|Fᵢ|/(mᵢ|rᵢ|)` the same for all three.
    fn check_central(s: &Ic<f64>, k: u64) {
        let [a, b, c] = sides(s);
        assert!(
            (a - b).abs() <= 64.0 * U * a && (b - c).abs() <= 64.0 * U * a,
            "row {k} is not equilateral: {a} {b} {c}"
        );
        let ratio = |i: usize| norm(force(s, i)) / (s.m[i] * norm(s.r[i]));
        for i in 0..3 {
            let f = force(s, i);
            assert!(
                cross(f, s.r[i]).abs() <= 1e-12 * norm(f) * norm(s.r[i]) && dot(f, s.r[i]) < 0.0,
                "row {k}: body {i}'s force does not point at the centre of mass"
            );
            assert!(
                (ratio(i) - ratio(0)).abs() <= 1e-12 * ratio(0),
                "row {k}: not central"
            );
        }
    }

    #[test]
    fn trajectory_interface_elliptic_homographic() {
        let p = elliptic();
        let s = p.start();
        check_lagrange_start(&s);
        let e = inputs().eccentricity;
        let mu = mu_of(&s);
        // From pericentre at the side a: the Kepler period 2π/n, n = √(μ/A³), A = 1/(1 − e).
        let big_a = 1.0 / (1.0 - e);
        let period = TAU / (mu / (big_a * big_a * big_a)).sqrt();
        assert!((p.period().unwrap() - period).abs() <= 64.0 * U * period);
        assert!((8.0 * p.quantum() - period).abs() <= 64.0 * U * period);
        let t = upto(&p, s, 8);
        let (lz0, e0, a0) = (lz(&s), energy(&s), mean_side(&s));
        let rows: Vec<Ic<f64>> = (0..=8).map(|k| read(&t, k)).collect();
        for (k, r) in rows.iter().enumerate() {
            let k = k as u64;
            check_central(r, k);
            assert!(
                (lz(r) - lz0).abs() <= 1e-12 * lz0.abs(),
                "row {k}: L_z not conserved"
            );
            assert!(
                (energy(r) - e0).abs() <= 1e-12 * e0.abs(),
                "row {k}: E not conserved"
            );
        }
        // Half a period: the apocentre, the side (1 + e)/(1 − e) times the start's, the velocity perpendicular to it.
        let apo = &rows[4];
        let ratio = mean_side(apo) / a0;
        assert!(
            (ratio - (1.0 + e) / (1.0 - e)).abs() <= 1e-12,
            "the apocentre's side is {ratio} times the pericentre's"
        );
        for i in 0..3 {
            assert!(dot(apo.r[i], apo.p[i]).abs() <= 1e-12 * norm(apo.r[i]) * norm(apo.p[i]));
        }
        // Between: the side grows to the apocentre and shrinks back.
        for k in 0..4 {
            assert!(mean_side(&rows[k + 1]) > mean_side(&rows[k]));
            assert!(mean_side(&rows[k + 5]) < mean_side(&rows[k + 4]));
        }
        // One period: back at the start.
        for i in 0..3 {
            assert!(
                norm(sub(rows[8].r[i], s.r[i])) <= 1e-12 * norm(s.r[i]),
                "row 8: r{i}"
            );
            assert!(
                norm(sub(rows[8].p[i], s.p[i])) <= 1e-12 * norm(s.p[i]),
                "row 8: p{i}"
            );
        }
        check_rows_apart(&rows[..8]);
    }

    negative_control!(
        trajectory_interface_elliptic_homographic,
        "a row whose third body is moved off the equilateral triangle fails",
        expected = "is not equilateral",
        {
            let p = elliptic();
            let t = upto(&p, p.start(), 8);
            let mut r = read(&t, 3);
            r.r[2][0] += 1e-6;
            check_central(&r, 3)
        }
    );

    // ── The Lagrange homothetic member ─────────────────────────────────────────────────────────────────────────────────

    /// the test's radial Kepler solution from rest at `|z| = 1` under `μ`: `|z| = cos²β`, `t = (β + sin β cos β)/√(2μ)`, `β` by
    /// bisection on `[0, π/2]`, where the right side is monotone; the speed `|ż| = √(2μ(1/|z| − 1))` from the energy.
    fn radial(mu: f64, t: f64) -> (f64, f64) {
        let target = (2.0 * mu).sqrt() * t;
        let (mut lo, mut hi) = (0.0f64, PI / 2.0);
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if mid + mid.sin() * mid.cos() < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let beta = 0.5 * (lo + hi);
        let z = beta.cos() * beta.cos();
        (z, (2.0 * mu * (1.0 / z - 1.0)).max(0.0).sqrt())
    }

    /// The terminal is a triple collision at the first boundary at or after `t_c`.
    fn check_terminal(term: Option<Terminal>, dt: f64, tc: f64) {
        let term = term.expect("the collapse has a terminal within the horizon");
        let k = term.index;
        assert!(
            k as f64 * dt >= tc * (1.0 - 1e-12) && (k as f64 - 1.0) * dt < tc * (1.0 - 1e-12),
            "the terminal at {k} is not the first boundary at or after t_c"
        );
        assert_eq!(term.state, State::Collision, "the collapse is a collision");
        assert_eq!(
            term.detail,
            Detail::D3,
            "the collapse is a triple collision"
        );
    }

    #[test]
    fn trajectory_interface_homothetic_collapse() {
        let f = inputs();
        for (divisions, index) in [(f.per_collapse, 6u64), (f.per_collapse_on_boundary, 4u64)] {
            let h = homothetic(divisions);
            let s = h.start();
            check_lagrange_start(&s);
            assert!(
                s.p.iter().all(|p| *p == [0.0, 0.0]),
                "the collapse starts from rest"
            );
            let mu = mu_of(&s);
            let tc = PI / (8.0 * mu).sqrt();
            assert!(h.period().is_none(), "the homothetic member has no period");
            assert!(
                (h.collapse().unwrap() - tc).abs() <= 64.0 * U * tc,
                "t_c = π/√(8μ)"
            );
            assert!((divisions * h.quantum() - tc).abs() <= 64.0 * U * tc);
            let last = index + 4;
            let t = upto(&h, s, last);
            check_terminal(t.terminal(), t.quantum(), tc);
            assert_eq!(t.terminal().unwrap().index, index);
            let a0 = mean_side(&s);
            let mut previous = f64::INFINITY;
            for k in 0..index {
                let r = read(&t, k);
                let (z, zdot) = radial(mu, k as f64 * t.quantum());
                let got = mean_side(&r) / a0;
                assert!(
                    (got - z).abs() <= 1e-12,
                    "row {k}: |z| = {got}, the radial solution's {z}"
                );
                for i in 0..3 {
                    let speed = norm(r.p[i]) / (r.m[i] * norm(s.r[i]));
                    assert!(
                        (speed - zdot).abs() <= 1e-10 * zdot.max(1.0),
                        "row {k}: body {i}'s speed {speed}, the radial solution's {zdot}"
                    );
                }
                assert!(got < previous, "row {k}: the collapse shrinks");
                previous = got;
                assert!((energy(&r) - energy(&s)).abs() <= 1e-12 * energy(&s).abs());
            }
            // Held from the terminal on, still falling: apart, finite, every body moving towards the centre of mass.
            check_held(index, last, |k| read(&t, k));
            let held = read(&t, index);
            for i in 0..3 {
                assert!(norm(held.r[i]) > 0.0 && norm(held.r[i]).is_finite());
                assert!(norm(held.p[i]).is_finite());
                assert!(
                    dot(held.r[i], held.p[i]) < 0.0,
                    "the held state's body {i} is not falling"
                );
            }
            // A horizon ending before the collapse: no terminal, nothing held.
            let before = upto(&h, s, index - 1);
            assert!(
                before.terminal().is_none(),
                "no terminal within a horizon before t_c"
            );
            // The collapse's rows are not rigid rotations, so not the circular member's gap check: each is its own bits.
            let rows: Vec<Ic<f64>> = (0..index).map(|k| read(&before, k)).collect();
            for (i, a) in rows.iter().enumerate() {
                for (j, b) in rows.iter().enumerate().skip(i + 1) {
                    assert!(!same_bits(a, b), "rows {i} and {j} before t_c are held");
                }
            }
        }
    }

    negative_control!(
        trajectory_interface_homothetic_collapse,
        "a terminal a boundary early, before t_c, fails",
        expected = "is not the first boundary at or after t_c",
        {
            let h = homothetic(inputs().per_collapse);
            let tc = PI / (8.0 * mu_of(&h.start())).sqrt();
            let p = Steps {
                dt: h.quantum(),
                term: Some(5),
            };
            let t = upto(&p, steps_start(), 9);
            check_terminal(t.terminal(), t.quantum(), tc)
        }
    );

    // ── The figure-eight ───────────────────────────────────────────────────────────────────────────────────────────────

    /// Every row `0..=last` is row 0, bit for bit.
    fn check_rows_are_zero(last: u64, row: impl Fn(u64) -> Ic<f64>) {
        let zero = row(0);
        for k in 0..=last {
            assert!(same_bits(&row(k), &zero), "row {k}·T₈ is not row 0");
        }
    }

    #[test]
    fn trajectory_interface_figure_eight_rows_are_start() {
        let f = FigureEight::new();
        let t = upto(&f, f.start(), 6);
        assert!(same_bits(&read(&t, 0), &f.start()));
        check_rows_are_zero(6, |k| read(&t, k));
        assert_eq!(t.time(5).to_bits(), (5.0 * f.quantum()).to_bits());
    }

    negative_control!(
        trajectory_interface_figure_eight_rows_are_start,
        "rows that move, the Lagrange circular member's within one period, fail",
        expected = "is not row 0",
        {
            let c = circular();
            let t = upto(&c, c.start(), 6);
            check_rows_are_zero(6, |k| read(&t, k))
        }
    );

    /// The quantum `got` is `want` within `64u`.
    fn check_quantum_is(got: f64, want: f64) {
        assert!(
            (got - want).abs() <= 64.0 * U * want,
            "the quantum {got} is not T₈ in the sim's units {want}"
        );
    }

    #[test]
    fn trajectory_interface_figure_eight_period_in_sim_units() {
        // The published period, masses 1/3 at G = 1 (√3 longer, the accelerations a third), then the canonical scale
        // λ = I^{−1/2} on the positions (λ^{3/2} longer): the test's own carrying of T₈.
        let c = ledger::fixtures::figure_eight();
        let inertia = (1.0 / 3.0) * 2.0 * dot(c.x1, c.x1);
        let lambda = 1.0 / inertia.sqrt();
        let want = c.period * 3f64.sqrt() * lambda.powf(1.5);
        let f = FigureEight::new();
        check_quantum_is(f.quantum(), want);
        // Its start: equal masses, I = 1, Σp = 0, L_z = 0 (dd_validation_orbits § 1.2).
        let s = f.start();
        assert!(s.m.iter().all(|m| (m - 1.0 / 3.0).abs() <= U));
        let inertia: f64 = (0..3).map(|i| s.m[i] * dot(s.r[i], s.r[i])).sum();
        assert!((inertia - 1.0).abs() <= 16.0 * U);
        assert!(lz(&s).abs() <= 1e-14, "L_z = {}", lz(&s));
    }

    negative_control!(
        trajectory_interface_figure_eight_period_in_sim_units,
        "the published period, not carried to the sim's masses and scale, fails",
        expected = "is not T₈ in the sim's units",
        {
            let c = ledger::fixtures::figure_eight();
            let inertia = (1.0 / 3.0) * 2.0 * dot(c.x1, c.x1);
            let want = c.period * 3f64.sqrt() * (1.0 / inertia.sqrt()).powf(1.5);
            check_quantum_is(c.period, want)
        }
    );

    /// `f`'s start is `validation`'s `figure_eight`'s, bit for bit.
    fn check_reads_validation(f: &FigureEight) {
        let v = validation::drift::figure_eight().ic;
        assert!(
        same_bits(&f.start(), &v),
        "the fixture's start is not validation's figure_eight(): it does not read ledger's constants"
    );
    }

    #[test]
    fn trajectory_interface_figure_eight_constants_in_ledger() {
        let c = ledger::fixtures::figure_eight();
        // The corpus's digits (dd_integrator § 5, test 2; dd_validation_orbits § 0).
        assert_eq!(c.x1, [0.970_004_36, -0.243_087_53]);
        assert_eq!(c.v3, [-0.932_407_37, -0.864_731_46]);
        assert_eq!(c.period, 6.325_913_98);
        // validation reads them from ledger.
        assert_eq!(validation::drift::FIGURE_EIGHT_X1, c.x1);
        assert_eq!(validation::drift::FIGURE_EIGHT_V3, c.v3);
        check_reads_validation(&FigureEight::new());
        check_reads_validation(&FigureEight::from_constants(&c));
    }

    negative_control!(
        trajectory_interface_figure_eight_constants_in_ledger,
        "a figure-eight built from other constants is not validation's",
        expected = "does not read ledger's constants",
        {
            let mut c = ledger::fixtures::figure_eight();
            c.x1[0] += 1e-8;
            check_reads_validation(&FigureEight::from_constants(&c))
        }
    );
}

/// The Lagrange fixture's accepted inputs and refusals.
/// - `_inputs_give_a_grid`: the Lagrange fixture's inputs are accepted exactly where the test's own reading of the member
///   makes them one (masses finite and positive, an elliptic `e` in `(0, 1)`, the divisions finite and positive), and
///   every accepted fixture gives the requirement's interface: a finite, positive quantum, a trajectory over a horizon
///   of a few quanta, and finite rows, the same bits for the same inputs from a second construction;
/// - `_homothetic_holds_last_finite_row`: the option (a), the collapse's terminal holds the state at the last
///   boundary before `t_c`, so every row from the terminal's index on is that row's bits;
/// - controls: an inadmissible input taken for admissible, a row not finite, and the held state compared with a
///   row two boundaries before the terminal.
mod trajectory_refusals {
    use engine::trajectory::{same_bits, Lagrange, Member, Provider, Refused, Trajectory};
    use kernel::decode::Ic;
    use validation::negative_control;

    fn inputs() -> ledger::fixtures::Lagrange {
        ledger::fixtures::lagrange()
    }

    /// the test's reading of a Lagrange member's inputs: the masses finite and positive, the divisions of its span finite and
    /// positive, and an elliptic member's `e` strictly between the circle (0) and the radial orbit (1).
    fn admissible(m: [f64; 3], member: Member, divisions: f64) -> bool {
        let positive = |x: f64| x.is_finite() && x > 0.0;
        let e_ok = match member {
            Member::Elliptic { e } => e.is_finite() && e > 0.0 && e < 1.0,
            Member::Circular | Member::Homothetic => true,
        };
        m.iter().all(|&x| positive(x)) && positive(divisions) && e_ok
    }

    /// Every component of `s` is finite.
    fn check_finite(s: &Ic<f64>, what: &str) {
        let finite = s.m.iter().all(|x| x.is_finite())
            && s.r
                .iter()
                .chain(&s.p)
                .all(|v| v[0].is_finite() && v[1].is_finite());
        assert!(finite, "{what} is not finite: {s:?}");
    }

    /// `try_new` accepts `(m, member, divisions)` exactly where they are admissible, refuses with `Refused::Inputs`
    /// otherwise, and an accepted fixture gives a grid of finite rows, the same bits from a second construction.
    fn check_inputs(m: [f64; 3], member: Member, divisions: f64) {
        let what = format!("{m:?}, {member:?}, {divisions}");
        match (
            admissible(m, member, divisions),
            Lagrange::try_new(m, member, divisions),
        ) {
            (false, Err(e)) => assert_eq!(e, Refused::Inputs, "{what}: refused as {e:?}"),
            (false, Ok(_)) => panic!("{what}: inadmissible inputs are accepted"),
            (true, Err(e)) => panic!("{what}: admissible inputs is refused as {e:?}"),
            (true, Ok(p)) => {
                let q = p.quantum();
                assert!(
                    q.is_finite() && q > 0.0,
                    "{what}: the quantum {q} is not finite and positive"
                );
                let start = p.start();
                check_finite(&start, &format!("{what}: the start"));
                let t = Trajectory::new(&p, start, 4.5 * q)
                    .unwrap_or_else(|e| panic!("{what}: the trajectory is refused: {e:?}"));
                assert_eq!(t.last(), 4, "{what}: the horizon 4.5Δ ends at boundary 4");
                let again =
                    Lagrange::try_new(m, member, divisions).expect("accepted once, accepted again");
                let u = Trajectory::new(&again, again.start(), 4.5 * again.quantum())
                    .expect("the same trajectory");
                for k in 0..=4 {
                    let row = t
                        .state(k)
                        .unwrap_or_else(|e| panic!("{what}: boundary {k} refused: {e:?}"));
                    check_finite(&row, &format!("{what}: row {k}"));
                    assert!(
                        same_bits(&row, &u.state(k).expect("the same boundary")),
                        "{what}: row {k} differs between two constructions from the same inputs"
                    );
                }
            }
        }
    }

    #[test]
    fn trajectory_interface_inputs_give_a_grid() {
        let good = inputs().masses;
        let masses_sets: Vec<[f64; 3]> = {
            let mut v = vec![good, [1.0 / 3.0; 3], [0.98, 0.01, 0.01]];
            for bad in [0.0, -0.0, -0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                for i in 0..3 {
                    let mut m = good;
                    m[i] = bad;
                    v.push(m);
                }
            }
            v
        };
        let members = [
            Member::Circular,
            Member::Homothetic,
            Member::Elliptic {
                e: inputs().eccentricity,
            },
            Member::Elliptic { e: 1e-300 },
            Member::Elliptic { e: 0.999 },
            Member::Elliptic { e: 0.0 },
            Member::Elliptic { e: -0.0 },
            Member::Elliptic { e: 1.0 },
            Member::Elliptic { e: -0.25 },
            Member::Elliptic { e: 2.0 },
            Member::Elliptic { e: f64::NAN },
            Member::Elliptic { e: f64::INFINITY },
        ];
        let divisions = [
            8.0,
            inputs().per_collapse,
            0.5,
            1e6,
            0.0,
            -0.0,
            -8.0,
            f64::NAN,
            f64::INFINITY,
        ];
        for m in &masses_sets {
            for member in members {
                for d in divisions {
                    check_inputs(*m, member, d);
                }
            }
        }
    }

    negative_control!(
        trajectory_interface_inputs_give_a_grid,
        "a radial e = 1, inadmissible for an elliptic member, taken as admissible fails",
        expected = "is refused as",
        {
            let what = "e = 1 taken as admissible";
            match Lagrange::try_new(inputs().masses, Member::Elliptic { e: 1.0 }, 8.0) {
                Ok(_) => {}
                Err(e) => panic!("{what}: admissible inputs is refused as {e:?}"),
            }
        }
    );

    mod finite_control {
        use super::*;
        negative_control!(
            trajectory_interface_inputs_give_a_grid,
            "a row with a NaN component fails the finiteness check",
            expected = "is not finite",
            {
                let mut s = Lagrange::new(inputs().masses, Member::Circular, 8.0).start();
                s.p[1][0] = f64::NAN;
                check_finite(&s, "a poisoned row")
            }
        );
    }

    /// Every row from `index` to `last` is row `index − 1`'s bits: the terminal holds the last finite row before `t_c`.
    fn check_holds_row_before(index: u64, last: u64, row: impl Fn(u64) -> Ic<f64>, before: u64) {
        let held = row(before);
        for k in index..=last {
            assert!(
                same_bits(&row(k), &held),
                "row {k} is not the row before the terminal, {before}"
            );
        }
    }

    #[test]
    fn trajectory_interface_homothetic_holds_last_finite_row() {
        let f = inputs();
        for divisions in [f.per_collapse, f.per_collapse_on_boundary, 1.5, 0.75] {
            let h = Lagrange::new(f.masses, Member::Homothetic, divisions);
            let s = h.start();
            let tc = h.collapse().expect("the homothetic member collapses");
            let dt = h.quantum();
            // the test's own first boundary at or after t_c, within a relative margin for the quantum's rounding.
            let mut c = 0u64;
            while (c as f64) * dt < tc * (1.0 - 1e-12) {
                c += 1;
            }
            let t = Trajectory::new(&h, s, (c as f64 + 3.5) * dt).expect("the trajectory");
            let term = t
                .terminal()
                .expect("the collapse is a terminal within the horizon");
            assert_eq!(
                term.index, c,
                "the terminal at the first boundary at or after t_c"
            );
            assert!(c >= 1, "t_c lies past the start");
            let row = |k: u64| t.state(k).expect("a boundary within the horizon");
            check_holds_row_before(c, t.last(), row, c - 1);
            check_finite(&row(c), "the held state");
            if c >= 2 {
                assert!(
                    !same_bits(&row(c - 1), &row(c - 2)),
                    "the rows before the terminal still move"
                );
            }
        }
    }

    negative_control!(
        trajectory_interface_homothetic_holds_last_finite_row,
        "the held state compared with the row two before the terminal fails",
        expected = "is not the row before the terminal",
        {
            let f = inputs();
            let h = Lagrange::new(f.masses, Member::Homothetic, f.per_collapse);
            let t = Trajectory::new(&h, h.start(), 9.5 * h.quantum()).expect("the trajectory");
            let c = t.terminal().expect("a terminal").index;
            check_holds_row_before(c, t.last(), |k| t.state(k).unwrap(), c - 2)
        }
    );
}
