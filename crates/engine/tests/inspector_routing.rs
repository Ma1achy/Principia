//! Degeneracy routing in the Inspector: which ingestion path integrates a built IC, and the check of one against the
//! other (ic_inspector_scratchpad § "Degeneracy routing").
//!
//! Pass criteria, each written before its run:
//! - **Calibration** (`degeneracy_routing_calibration`, a measurement that prints its table): over 2000 random ICs
//!   (latent points drawn in `[−3, 3]⁸`, decoded, then moved by a random gauge element: a translation, a boost, a turn
//!   and a scale of `2^[−4, 4)`), `κ_C` and the Part 4 distance `d` from `C(x)` to `D(E(C(x)))`; and two
//!   near-degenerate families from the first random IC, `|ρ|` and the size `R` each shrunk by `10⁻ʲ`, `j = 1 … 12`.
//!   Every member past the threshold `1/ε` must route to direct inject. The two paths differ by the encode's round trip
//!   of `C(x)`, whose error grows with the conditioning, so the tolerance is relative: `d ≤ k·max(κ_C, 1)·ε₆₄`. `k` is
//!   proposed as four times the worst `d / (max(κ_C, 1)·ε₆₄)` over the random ICs and the family members below the
//!   threshold, rounded up to one significant figure; the register's `k` must equal it. The test asserts the routing
//!   (every member past the threshold flipped) and that the register records the proposal. Control: the register's `k`
//!   read as two thirds of it, which must fail.
//! - **The tolerance tells a clamp from rounding** (`degeneracy_routing_clamp_past_tolerance`): every `ρ → 0` member
//!   past the threshold (where the encode clamps) has `d` above the largest tolerance the check applies, `k·(1/ε)·ε₆₄`
//!   at the threshold. Control: `k` read as 10⁴ times the register's, which must fail.
//! - **Random ICs agree** (`degeneracy_routing_random_ics_agree`): every one of the 2000 routes through chart-encode
//!   and its two paths agree within the tolerance. Control: the chart-encode state decoded at `z` moved by `10⁻⁶` in
//!   `z₀`, which must fail.
//! - **A near-degenerate IC flips** (`degeneracy_routing_near_degenerate_flips`): `|ρ|` shrunk by `10⁻⁹` routes to
//!   direct inject, flagged, at the site `ρ → 0`; `R` shrunk by `10⁻⁹` routes to direct inject at `R → 0`. Control: the
//!   threshold at `+∞`, which must fail.
//! - **Both paths run below the threshold** (`degeneracy_routing_inspect`): `inspect` on a random IC gives the
//!   chart-encode orbit, whose IC is the decode of its `z`, and a two-path check that agrees; on the `|ρ| · 10⁻⁹` IC it
//!   gives the direct orbit, whose IC is `C(x)` bit for bit, flagged, and no check. Control: `|ρ|` left as it is, which
//!   must not be flagged.

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::Quad;
use engine::inspector::gpu_trace::Start;
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::{as_built, phys_distance};
use engine::inspector::routing::{self, Path, Site, AGREEMENT};
use engine::precision::built_ic;
use kernel::chart::Latent;
use validation::inspector_routing::{random, shrink, squeeze};
use validation::negative_control;

const T: f64 = 1.0;

fn key() -> SimConfig {
    let quad = Quad {
        chart: Latent::<f32> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(T),
        ..quad.sim_key()
    }
}

/// The two-path distance of `ic`, the chart-encode state decoded at its `z` moved by `shift` in `z₀`.
fn distance(ic: &PlainIc, shift: f64) -> f64 {
    let sim = key();
    let direct = built_ic(&as_built(ic).expect("a state"));
    let mut z = ic.latent().expect("a latent point");
    z[0] += shift;
    let (decoded, _) = Start::Latent(z).decoded(&sim).expect("a decode");
    phys_distance(&direct, &decoded)
}

/// The calibration's table and proposal, the register's `k` read as `register`.
fn calibrate(register: f64) {
    let sim = key();
    let ics = random(2000, 1);
    let ratio = |ic: &PlainIc| {
        let r = routing::route(ic).expect("a route");
        let d = routing::distance(ic, &sim).unwrap_or(f64::NAN);
        let q = d / (r.kappa.max(1.0) * f64::EPSILON);
        assert!(q.is_finite(), "a member with no finite distance");
        (r, d, q)
    };
    let (mut worst_d, mut worst_k, mut worst_ratio) = (0.0f64, 0.0f64, 0.0f64);
    for ic in &ics {
        let (r, d, q) = ratio(ic);
        worst_k = worst_k.max(r.kappa);
        worst_d = worst_d.max(d);
        worst_ratio = worst_ratio.max(q);
    }
    println!("random ICs: 2000; worst κ_C {worst_k:.3e}; worst d {worst_d:.3e}; worst d/(κ·ε) {worst_ratio:.3}");
    println!("threshold 1/ε = {:.1e}", routing::threshold());
    println!(
        "{:>3} {:>10} {:>10} {:>9} {:>6} | {:>10} {:>10} {:>9} {:>6}",
        "j", "κ ρ→0", "d ρ→0", "d/(κε)", "path", "κ R→0", "d R→0", "d/(κε)", "path"
    );
    let base = ics[0];
    let mut clamped = Vec::new();
    for j in 1..=12 {
        let f = libm::pow(10.0, -f64::from(j));
        let (a, b) = (ratio(&squeeze(&base, f)), ratio(&shrink(&base, f)));
        for (r, _, q) in [a, b] {
            if r.kappa >= routing::threshold() {
                assert_eq!(
                    r.path,
                    Path::DirectInject,
                    "past the threshold and not flipped"
                );
            } else {
                worst_ratio = worst_ratio.max(q);
            }
        }
        if a.0.kappa >= routing::threshold() {
            clamped.push(a.1);
        }
        let tag = |p: Path| {
            if p == Path::ChartEncode {
                "encode"
            } else {
                "direct"
            }
        };
        println!(
            "{j:>3} {:>10.3e} {:>10.3e} {:>9.3} {:>6} | {:>10.3e} {:>10.3e} {:>9.3} {:>6}",
            a.0.kappa,
            a.1,
            a.2,
            tag(a.0.path),
            b.0.kappa,
            b.1,
            b.2,
            tag(b.0.path)
        );
    }
    let magnitude = libm::pow(10.0, libm::floor(libm::log10(4.0 * worst_ratio)));
    let proposal = libm::ceil(4.0 * worst_ratio / magnitude) * magnitude;
    let least_clamped = clamped.iter().copied().fold(f64::INFINITY, f64::min);
    println!(
        "worst d/(κ·ε) below the threshold {worst_ratio:.3}; proposal k = {proposal}; register k = {register}; \
         least d of a clamped ρ → 0 member {least_clamped:.3e}, tolerance at the threshold {:.3e}",
        register * routing::threshold() * f64::EPSILON
    );
    assert_eq!(register, proposal, "the register's k is not the proposal");
}

#[test]
fn degeneracy_routing_calibration() {
    calibrate(AGREEMENT);
}

negative_control!(
    degeneracy_routing_calibration,
    "the register's k read as two thirds of it",
    expected = "is not the proposal",
    calibrate(AGREEMENT * 2.0 / 3.0)
);

fn check_clamp_past_tolerance(k: f64) {
    let sim = key();
    let base = random(2000, 1)[0];
    let largest = k * routing::threshold() * f64::EPSILON;
    let mut seen = 0;
    for j in 1..=12 {
        let ic = squeeze(&base, libm::pow(10.0, -f64::from(j)));
        if routing::route(&ic).expect("a route").kappa < routing::threshold() {
            continue;
        }
        seen += 1;
        let d = routing::distance(&ic, &sim).expect("a distance");
        println!("ρ · 1e-{j}: d {d:.3e}, the tolerance at the threshold {largest:.3e}");
        assert!(d > largest, "a clamped member's d is within the tolerance");
    }
    assert!(seen > 0, "no member past the threshold");
}

#[test]
fn degeneracy_routing_clamp_past_tolerance() {
    check_clamp_past_tolerance(AGREEMENT);
}

negative_control!(
    degeneracy_routing_clamp_past_tolerance,
    "k read as 10⁴ times the register's",
    expected = "is within the tolerance",
    check_clamp_past_tolerance(AGREEMENT * 1e4)
);

fn check_random_agree(shift: f64) {
    for (i, ic) in random(2000, 1).iter().enumerate() {
        let r = routing::route(ic).expect("a route");
        assert_eq!(
            r.path,
            Path::ChartEncode,
            "random IC {i} flipped: κ_C {:.3e}",
            r.kappa
        );
        let d = distance(ic, shift);
        let bound = routing::tolerance(r.kappa);
        assert!(
            d <= bound,
            "the paths disagree on random IC {i}: {d:.3e} > {bound:.3e}"
        );
    }
}

#[test]
fn degeneracy_routing_random_ics_agree() {
    check_random_agree(0.0);
}

negative_control!(
    degeneracy_routing_random_ics_agree,
    "the chart-encode state decoded at z moved by 1e-6",
    expected = "the paths disagree",
    check_random_agree(1e-6)
);

fn check_flips(threshold: f64) {
    let base = random(1, 1)[0];
    let squeezed = routing::route_at(&squeeze(&base, 1e-9), threshold).expect("a route");
    assert_eq!(squeezed.path, Path::DirectInject, "|ρ|·1e-9 not flipped");
    assert!(squeezed.flagged());
    assert_eq!(squeezed.site, Some(Site::Rho));
    let shrunk = routing::route_at(&shrink(&base, 1e-9), threshold).expect("a route");
    assert_eq!(shrunk.path, Path::DirectInject, "R·1e-9 not flipped");
    assert_eq!(shrunk.site, Some(Site::Size));
}

#[test]
fn degeneracy_routing_near_degenerate_flips() {
    check_flips(routing::threshold());
}

negative_control!(
    degeneracy_routing_near_degenerate_flips,
    "the threshold at infinity",
    expected = "not flipped",
    check_flips(f64::INFINITY)
);

/// `inspect` on a random IC, then on it with `|ρ|` shrunk by `flat`.
fn check_inspect(flat: f64) {
    let sim = key();
    let ic = random(1, 2)[0];
    let routed = routing::inspect(&sim, &ic).expect("routed");
    assert_eq!(routed.route.path, Path::ChartEncode);
    let z = routed.z.expect("a latent point");
    let (decoded, _) = Start::Latent(z).decoded(&sim).expect("a decode");
    assert_eq!(
        routed.orbit.ic, decoded,
        "the orbit is not the chart-encode state's"
    );
    let check = routed.check.expect("both paths ran");
    assert!(check.agree(), "the paths disagree: {:.3e}", check.distance);
    let flat = squeeze(&ic, flat);
    let routed = routing::inspect(&sim, &flat).expect("routed");
    assert!(routed.route.flagged(), "the flat IC is not flagged");
    assert_eq!(
        routed.orbit.ic,
        built_ic(&as_built(&flat).expect("a state"))
    );
    assert!(routed.check.is_none());
}

#[test]
fn degeneracy_routing_inspect() {
    check_inspect(1e-9);
}

negative_control!(
    degeneracy_routing_inspect,
    "|ρ| left as it is",
    expected = "is not flagged",
    check_inspect(1.0)
);
