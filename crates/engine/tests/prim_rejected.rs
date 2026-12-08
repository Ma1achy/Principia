//! What the 6 Nov primitives refuse (design § 3.1, § 5.5 rows 17 to 22, § 12 `prim_rejected`), on the CPU.
//!
//! **Criteria, written before the first run.**
//! - Each row of "Rejected as axes" has no axis: the size-only rows `I`, `R`, `ℓ` are refused `SizeOnly`, the two
//!   trajectory functionals `Functional`, and a name with no row (total momentum, absolute direction, a `z`
//!   component, a discrete label) `UnknownPrimitive`.
//! - Pair table rows 19 and 20 are refused `SameQuantity` in both orders: `(signed area, elongation)`, `(h, K_dil)`,
//!   `(L_z, K_rot)`, `(v₂, K_λ)`, `(v₂, v₂/v_esc)`, `(K_λ, v₂/v_esc)`, `(ψ₂, γ_λ)`.
//! - Rows 17 and 18 are refused only under a hold, `SameQuantity`: `(K_ρ, K_λ)` and `(L_z, L²E)` under hold `E`;
//!   `(L_ρ, L_λ)`, `(E, L²E)`, `(L_ρ, L_ρ/L_z)` under hold `L_z`. With no hold, `(L_z, E)`, `(K_ρ, K_λ)`, `(L_ρ, L_z)`
//!   are accepted.
//! - The under-hold table is complete: for every pair of registered rows with an inverse, not fixed by the hold, the
//!   rank on the hold's level set is estimated as `pair_table_complete` does (sine of the angle between the gradients
//!   of the rows read on the held decode, central differences `h = 1e-6`, 16 decodes: rank 1 below `1e-6`, rank 2
//!   above `1e-3`, between is a failure), and a pair is rank 1 iff the unconditional table or the under-hold table
//!   refuses it.
//! - Row 21 and row 22's labels: `h` with `L_z` under hold `E` is labelled a feasible region, the two polar gaps
//!   `ray-degenerate`, and neither label appears on a chart that is not one.
//! - A pair read back: two accepted axes whose inverses do not disturb each other (`(K_ρ, K_λ)`, `(L_ρ, L_λ)`,
//!   `(v₀, ψ₀)`) applied in turn read back both targets within `64·eps`; the accepted pair `(L_ρ, L_z)`, whose
//!   inverses do disturb each other, does not (`> 1e-6`): such a pair needs the joint solve, and this records it.
//! - Controls: the validator with the under-hold table off; with `(h, K_dil)` removed; with `(L_z, E)` added to the table.

use engine::chart_authoring::lowering::{resolve_spec, Label};
use engine::chart_authoring::registry::{
    angular_momentum, energy, AxisSpec, ChartSpec, Constraints, Hold, Registry, Row,
};
use engine::chart_authoring::validate::{
    same_quantity, same_quantity_under, validate_spec, validate_spec_under, Refusal, Rules,
    SAME_UNDER_HOLD,
};
use kernel::decode::{decode, Ic, Latent as Controls};
use kernel::generated::links::Defaults;
use validation::negative_control;

fn decoded(z: [f64; 8]) -> Ic<f64> {
    decode::<Defaults, f64>(&Controls::new(z)).ic
}

fn draws(n: usize, seed: u64) -> Vec<[f64; 8]> {
    let mut s = seed;
    let mut next = || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((s >> 11) as f64 / (1u64 << 53) as f64) * 2.4 - 1.2
    };
    (0..n).map(|_| std::array::from_fn(|_| next())).collect()
}

fn spec(a: &str, b: &str, c: Constraints) -> ChartSpec {
    let mut s = ChartSpec::new(AxisSpec::pick(a), AxisSpec::pick(b), [0.0; 8]);
    s.constraints = c;
    s
}

const E_HELD: Constraints = Constraints {
    hold_e: Some(-1.0),
    hold_lz: None,
};
const LZ_HELD: Constraints = Constraints {
    hold_e: None,
    hold_lz: Some(0.1),
};

fn refusal(a: &str, b: &str, c: Constraints, rules: Rules) -> Option<Refusal> {
    validate_spec_under(&Registry::standard(), &spec(a, b, c), rules).err()
}

fn same(a: &str, b: &str) -> Option<Refusal> {
    Some(Refusal::SameQuantity {
        a: a.to_owned(),
        b: b.to_owned(),
    })
}

#[test]
fn prim_rejected() {
    check_rejected(Rules::BUILT);
}

fn check_rejected(rules: Rules) {
    let none = Constraints::default();
    for name in ["I", "R", "ℓ"] {
        assert!(
            matches!(
                refusal(name, "α", none, rules),
                Some(Refusal::SizeOnly { .. })
            ),
            "{name} is refused SizeOnly"
        );
    }
    for name in ["minimum separation over the run", "escape time t_end"] {
        assert!(
            matches!(
                refusal(name, "α", none, rules),
                Some(Refusal::Functional { .. })
            ),
            "{name} is refused Functional"
        );
    }
    for name in [
        "total momentum",
        "absolute direction",
        "z component",
        "discrete label",
    ] {
        assert!(
            matches!(
                refusal(name, "α", none, rules),
                Some(Refusal::UnknownPrimitive { .. })
            ),
            "{name} has no row"
        );
    }
    // Rows 19 and 20, refused in either order.
    for (a, b) in [
        ("signed area", "elongation"),
        ("h", "K_dil"),
        ("L_z", "K_rot"),
        ("v₂", "K_λ"),
        ("v₂", "v₂/v_esc"),
        ("K_λ", "v₂/v_esc"),
        ("ψ₂", "γ_λ"),
    ] {
        for (x, y) in [(a, b), (b, a)] {
            assert_eq!(
                refusal(x, y, none, rules),
                same(x, y),
                "({x}, {y}) is refused: refused by the table"
            );
        }
    }
    // Rows 17 and 18 under their holds.
    for (a, b, h, _) in SAME_UNDER_HOLD {
        let c = if h == Hold::E { E_HELD } else { LZ_HELD };
        for (x, y) in [(a, b), (b, a)] {
            assert_eq!(
                refusal(x, y, c, rules),
                same(x, y),
                "({x}, {y}) under hold {} is refused: refused under the hold",
                h.name()
            );
            // The same pair with no hold is accepted.
            assert_eq!(
                refusal(x, y, none, rules),
                None,
                "({x}, {y}) with no hold is accepted"
            );
        }
    }
    // Accepted pairs.
    for (a, b) in [
        ("L_z", "E"),
        ("K_ρ", "K_λ"),
        ("L_ρ", "L_z"),
        ("L_ρ", "L_λ"),
        ("K_dil", "K_rot"),
        ("L_z", "L²E"),
        ("h", "L_z"),
    ] {
        assert_eq!(
            refusal(a, b, none, rules),
            None,
            "({a}, {b}) is accepted: refused by the table"
        );
    }
}

#[cfg(feature = "controls")]
fn no_hold_table(_: &str, _: &str, _: &Constraints) -> bool {
    false
}

#[cfg(feature = "controls")]
fn without_h_k_dil(a: &str, b: &str) -> bool {
    same_quantity(a, b) && !matches!((a, b), ("h", "K_dil") | ("K_dil", "h"))
}

#[cfg(feature = "controls")]
fn with_l_z_e(a: &str, b: &str) -> bool {
    same_quantity(a, b) || matches!((a, b), ("L_z", "E") | ("E", "L_z"))
}

negative_control!(
    prim_rejected,
    "the under-hold table off: (K_ρ, K_λ) under hold E is accepted",
    expected = "refused under the hold",
    check_rejected(Rules {
        under_hold: no_hold_table,
        ..Rules::BUILT
    })
);
#[cfg(feature = "controls")]
mod prim_rejected_alias {
    use super::*;

    negative_control!(
        prim_rejected,
        "(h, K_dil) removed from the table",
        expected = "refused by the table",
        check_rejected(Rules {
            table: without_h_k_dil,
            ..Rules::BUILT
        })
    );
}
#[cfg(feature = "controls")]
mod prim_rejected_gallery_pair {
    use super::*;

    negative_control!(
        prim_rejected,
        "(L_z, E) added to the table: the gallery's own chart is refused",
        expected = "refused by the table",
        check_rejected(Rules {
            table: with_l_z_e,
            ..Rules::BUILT
        })
    );
}

// ── The under-hold table is complete ──────────────────────────────────────────────────────────────────────────────

fn coordinates(row: &Row) -> Vec<usize> {
    let mut out = Vec::new();
    if row.writes.config {
        out.extend([0, 1]);
    }
    if row.writes.momentum {
        out.extend([2, 3, 4, 5]);
    }
    if row.writes.mass {
        out.extend([6, 7]);
    }
    out
}

/// The decode of `z` held on `hold`'s level set `value`: the momenta moved by the hold's own inverse.
fn held_decode(registry: &Registry, hold: Hold, value: f64, z: [f64; 8]) -> Option<Ic<f64>> {
    let name = if hold == Hold::E { "E" } else { "L_z" };
    (registry.row(name)?.invert?)(&decoded(z), value)
}

fn max_sine_under(
    registry: &Registry,
    hold: Hold,
    a: &Row,
    b: &Row,
    zs: &[[f64; 8]],
) -> Option<f64> {
    let mut ks = coordinates(a);
    ks.extend(coordinates(b));
    ks.sort_unstable();
    ks.dedup();
    let h = 1e-6;
    let value = |ic: &Ic<f64>| {
        if hold == Hold::E {
            energy(ic)
        } else {
            angular_momentum(ic)
        }
    };
    let mut worst = 0.0f64;
    let mut used = 0;
    for z in zs {
        let target = value(&decoded(*z));
        let grad = |f: engine::chart_authoring::registry::Forward| -> Option<Vec<f64>> {
            ks.iter()
                .map(|&k| {
                    let (mut up, mut down) = (*z, *z);
                    up[k] += h;
                    down[k] -= h;
                    let (u, d) = (
                        held_decode(registry, hold, target, up)?,
                        held_decode(registry, hold, target, down)?,
                    );
                    Some((f(&u) - f(&d)) / (2.0 * h))
                })
                .collect()
        };
        let (Some(ga), Some(gb)) = (grad(a.forward?), grad(b.forward?)) else {
            continue;
        };
        let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f64>();
        let (aa, bb, ab) = (dot(&ga, &ga), dot(&gb, &gb), dot(&ga, &gb));
        if !(aa > 0.0 && bb > 0.0) {
            continue;
        }
        used += 1;
        worst = worst.max(((aa * bb - ab * ab).max(0.0) / (aa * bb)).sqrt());
    }
    (used >= 8).then_some(worst)
}

fn check_hold_table(under: fn(&str, &str, &Constraints) -> bool) {
    use engine::chart_authoring::AxisKind;
    let registry = Registry::standard();
    let rows: Vec<Row> = registry
        .rows()
        .iter()
        .filter(|r| {
            r.forward.is_some()
                && r.inverse.exists()
                && r.kind.is_some_and(|k| k != AxisKind::CoupledCurve)
        })
        .copied()
        .collect();
    // 16 decodes of `E < 0` with `L_z` away from zero: the hold's level set is then a surface.
    let zs: Vec<[f64; 8]> = draws(16, 11);
    let mut wrong = Vec::new();
    let mut found_under_hold = 0;
    for hold in [Hold::E, Hold::Lz] {
        let c = if hold == Hold::E { E_HELD } else { LZ_HELD };
        let free: Vec<&Row> = rows
            .iter()
            .filter(|r| r.fixed_by != Some(hold) && r.also_fixed_by != Some(hold))
            .collect();
        for (i, a) in free.iter().enumerate() {
            for b in &free[i + 1..] {
                let Some(s) = max_sine_under(&registry, hold, a, b, &zs) else {
                    wrong.push(format!(
                        "({}, {}) under {}: too few usable decodes",
                        a.name,
                        b.name,
                        hold.name()
                    ));
                    continue;
                };
                let rank1 = if s < 1e-6 {
                    true
                } else if s > 1e-3 {
                    false
                } else {
                    wrong.push(format!(
                        "({}, {}) under {}: unresolved, max sine {s:.3e}",
                        a.name,
                        b.name,
                        hold.name()
                    ));
                    continue;
                };
                let refused = same_quantity(a.name, b.name) || under(a.name, b.name, &c);
                if rank1 && !same_quantity(a.name, b.name) {
                    found_under_hold += 1;
                    println!(
                        "prim_rejected: ({}, {}) under hold {}: rank 1, max sine {s:.3e}",
                        a.name,
                        b.name,
                        hold.name()
                    );
                }
                if rank1 != refused {
                    wrong.push(format!(
                        "({}, {}) under {}: rank 1 is {rank1}, the tables refuse it is {refused}, max sine {s:.3e}",
                        a.name, b.name, hold.name()
                    ));
                }
            }
        }
    }
    println!("prim_rejected: {found_under_hold} pairs rank 1 only under a hold");
    assert!(
        wrong.is_empty(),
        "the pair tables disagree with the rank under the hold: {wrong:#?}"
    );
}

#[test]
fn prim_rejected_hold_table_complete() {
    check_hold_table(same_quantity_under);
}

negative_control!(
    prim_rejected_hold_table_complete,
    "the under-hold table off: the rank-1 pairs under a hold are not refused",
    expected = "the pair tables disagree with the rank under the hold",
    check_hold_table(no_hold_table)
);

// ── Labels ────────────────────────────────────────────────────────────────────────────────────────────────────────

fn labels(a: &str, b: &str, c: Constraints, drop: bool) -> Vec<Label> {
    let v = validate_spec(&Registry::standard(), &spec(a, b, c)).expect("accepted");
    let mut l = resolve_spec(&v).labels;
    if drop {
        l.retain(|x| !matches!(x, Label::FeasibleRegion | Label::RayDegenerate));
    }
    l
}

fn check_labels(drop: bool) {
    let none = Constraints::default();
    assert!(
        labels("h", "L_z", E_HELD, drop).contains(&Label::FeasibleRegion),
        "the feasible-region label is missing"
    );
    assert!(!labels("h", "L_z", none, drop).contains(&Label::FeasibleRegion));
    assert!(!labels("h", "K_rot", E_HELD, drop).contains(&Label::FeasibleRegion));
    assert!(
        labels("φ₁ − φ₀", "φ₂ − φ₀", none, drop).contains(&Label::RayDegenerate),
        "the ray-degenerate label is missing"
    );
    assert!(!labels("φ₁ − φ₀", "α", none, drop).contains(&Label::RayDegenerate));
}

#[test]
fn prim_rejected_labels() {
    check_labels(false);
}

negative_control!(
    prim_rejected_labels,
    "the labels dropped from the lowering",
    expected = "label is missing",
    check_labels(true)
);

// ── A pair read back ──────────────────────────────────────────────────────────────────────────────────────────────

/// The worst miss of the two targets after the first axis's inverse and then the second's, over 12 decodes.
fn pair_miss(a: &str, b: &str) -> f64 {
    let registry = Registry::standard();
    let (ra, rb) = (*registry.row(a).unwrap(), *registry.row(b).unwrap());
    let mut worst = 0.0f64;
    for z in draws(12, 23) {
        let ic = decoded(z);
        let (fa, fb) = (ra.forward.unwrap(), rb.forward.unwrap());
        let (xa, xb) = (
            fa(&ic) + 0.02 * fa(&ic).abs().max(0.05),
            fb(&ic) - 0.01 * fb(&ic).abs().max(0.05),
        );
        let Some(first) = (ra.invert.unwrap())(&ic, xa) else {
            continue;
        };
        let Some(second) = (rb.invert.unwrap())(&first, xb) else {
            continue;
        };
        worst = worst
            .max((fa(&second) - xa).abs() / xa.abs().max(1.0))
            .max((fb(&second) - xb).abs() / xb.abs().max(1.0));
    }
    worst
}

#[test]
fn prim_pair_read_back() {
    for (a, b) in [("K_ρ", "K_λ"), ("L_ρ", "L_λ"), ("v₀", "ψ₀")] {
        let miss = pair_miss(a, b);
        println!(
            "prim_pair_read_back: ({a}, {b}): worst miss {:.2} eps",
            miss / f64::EPSILON
        );
        assert!(
            miss <= 64.0 * f64::EPSILON,
            "({a}, {b}) does not read back: {miss:e}"
        );
    }
    // The accepted pair whose inverses disturb each other: applied in turn, the first target is lost.
    let entangled = pair_miss("L_ρ", "L_z");
    println!("prim_pair_read_back: (L_ρ, L_z) in turn: worst miss {entangled:e}");
    assert!(
        entangled > 1e-6,
        "(L_ρ, L_z) reads back in turn after all: {entangled:e}"
    );
}

negative_control!(
    prim_pair_read_back,
    "(L_ρ, L_z) read back in turn is expected to hold",
    expected = "does not read back",
    {
        let miss = pair_miss("L_ρ", "L_z");
        assert!(
            miss <= 64.0 * f64::EPSILON,
            "(L_ρ, L_z) does not read back: {miss:e}"
        );
    }
);
