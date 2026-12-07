//! The edge step through `Composed::decode_edged`, and each registry chart's declared edges.
//!
//! **Criteria**, written before the first run:
//! - every name of `kernel::chart::REGISTRY` declares all four edges, none defaults to blank, and each allows blank;
//!   control: a name with no row fails;
//! - inside `[0,1]²` the edged decode of the invariant chart and of the spherical shape sphere is bitwise
//!   `Composed::decode`, no kind acting, counted as a system; control: the same sweep over a grid reaching past the
//!   square fails (so the sweep can tell a moved pixel from an unmoved one);
//! - past the spin edge of the warped `(L_z, E)` chart, `s = 1 + δ` decodes bitwise to sheet 2 at `1 − δ`, counted;
//!   control: the edge overridden to blank gives a blank pixel and fails;
//! - `t < 0` decodes bitwise to the `t = 0` row at the same `s`, clamped, not counted; control: blank fails;
//! - on the spherical map `s + 1` decodes bitwise to `s` and is a repeat, not counted; control: blank fails;
//! - a chart not registered with edges, and a spec under a hold, give `None`.

use crate::path_support;

use engine::chart_authoring::composed::{Charts, Composed};
use engine::chart_authoring::registry::Registry;
use engine::chart_authoring::validate::validate_spec;
use engine::edge::resolve::Control;
use engine::edge::table::declared;
use engine::edge::{Count, Kind, Sheet};
use kernel::chart::invariant::{decode_on_sheet, Invariant};
use kernel::chart::{InvariantLE, ShapeMap, ShapeSphere, REGISTRY};
use kernel::decode::invariant::Sheet as KSheet;
use kernel::decode::Decoded;
use kernel::generated::links::Defaults;
use path_support::spec_of;
use validation::negative_control;

fn ic_bits(d: &Decoded<f64>) -> Vec<u64> {
    let mut v: Vec<u64> = d.ic.m.iter().map(|x| x.to_bits()).collect();
    v.extend(d.ic.r.iter().flatten().map(|x| x.to_bits()));
    v.extend(d.ic.p.iter().flatten().map(|x| x.to_bits()));
    v
}

fn invariant() -> InvariantLE<f64> {
    InvariantLE(Invariant {
        z_cfg: [0.3, 0.7],
        z_mass: [0.2, -0.4],
        k_max: 2.0,
        gamma_k: 1.5,
    })
}

fn sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.6, 0.8],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, -0.8, 0.6],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.3,
        z_mass: [0.2, -0.4],
        z_mom: [0.1, -0.2, 0.3, 0.4],
    }
}

fn composed<C>(name: &'static str, chart: C) -> Composed
where
    C: engine::lookup::Fill + engine::edge::resolve::EdgeResolve + Clone + 'static,
    f64: From<C::Param>,
{
    let v = validate_spec(&Registry::standard(), &spec_of(name)).expect("validates");
    Composed::new(&v, Charts::new().with_edges(name, chart)).expect("composes")
}

#[cfg(feature = "controls")]
fn blank_everywhere() -> Control {
    Control {
        over: [[Some(Kind::Blank); 2]; 2],
        ..Control::default()
    }
}

fn declared_all(names: &[&str]) {
    for name in names {
        let rows = declared(name).unwrap_or_else(|| panic!("declared: {name} has no row"));
        for edge in rows.iter().flatten() {
            assert_ne!(
                edge.default,
                Kind::Blank,
                "declared: {name} defaults to blank"
            );
            assert!(
                edge.kind(Some(Kind::Blank)).is_ok(),
                "declared: {name} refuses blank"
            );
        }
    }
}

#[test]
fn edge_declared_every_registry_chart() {
    declared_all(&REGISTRY);
}

negative_control!(
    edge_declared_every_registry_chart,
    "a name with no row",
    expected = "declared:",
    declared_all(&["Latent", "NotAChart"])
);

fn inside_sweep(max: f64) {
    let inv = composed("InvariantLE", invariant());
    let sph = composed("ShapeSphere", sphere());
    let ctl = Control::default();
    for i in 0..=8 {
        for j in 0..=8 {
            let (u, v) = (max * f64::from(i) / 8.0, max * f64::from(j) / 8.0);
            for c in [&inv, &sph] {
                let (d, r) = c.decode_edged(u, v, &ctl).expect("edges registered");
                assert_eq!(
                    ic_bits(&d),
                    ic_bits(&c.decode(u, v)),
                    "inside: ({u}, {v}) differs from decode"
                );
                assert!(r.applied.is_none(), "inside: a kind acted at ({u}, {v})");
                assert_eq!(r.count, Count::System, "inside: ({u}, {v}) not a system");
            }
        }
    }
}

#[test]
fn edge_inside_square_unchanged() {
    inside_sweep(1.0);
}

negative_control!(
    edge_inside_square_unchanged,
    "the sweep reaching past the square",
    expected = "inside:",
    inside_sweep(1.5)
);

fn unfold_through_composed(over: Control) {
    let c = composed("InvariantLE", invariant());
    let chart = invariant();
    for &d in &[0.0625, 0.25] {
        let (shown, r) = c.decode_edged(1.0 + d, 0.5, &over).unwrap();
        assert_eq!(r.sheet, Sheet::Two, "unfold: sheet");
        assert_eq!(r.count, Count::System, "unfold: counted");
        let want = decode_on_sheet::<Defaults, f64, _>(&chart, 1.0 - d, 0.5, KSheet::Two).0;
        assert_eq!(ic_bits(&shown), ic_bits(&want), "unfold: decode at {d}");
    }
}

#[test]
fn edge_composed_unfold() {
    unfold_through_composed(Control::default());
}

negative_control!(
    edge_composed_unfold,
    "the spin edge overridden to blank",
    expected = "unfold:",
    unfold_through_composed(blank_everywhere())
);

fn clamp_below(over: Control) {
    let c = composed("InvariantLE", invariant());
    let (shown, r) = c.decode_edged(0.4, -0.3, &over).unwrap();
    assert_eq!(r.count, Count::Clamped, "clamp: count");
    assert_eq!(
        ic_bits(&shown),
        ic_bits(&c.decode(0.4, 0.0)),
        "clamp: the t = 0 row"
    );
}

#[test]
fn edge_composed_clamp() {
    clamp_below(Control::default());
}

negative_control!(
    edge_composed_clamp,
    "the t < 0 edge overridden to blank",
    expected = "clamp:",
    clamp_below(blank_everywhere())
);

fn wrap_through_composed(over: Control) {
    let c = composed("ShapeSphere", sphere());
    let (shown, r) = c.decode_edged(1.25, 0.5, &over).unwrap();
    assert_eq!(r.count, Count::Repeat, "wrap: count");
    assert_eq!(
        ic_bits(&shown),
        ic_bits(&c.decode(0.25, 0.5)),
        "wrap: s + 1 is s"
    );
}

#[test]
fn edge_composed_wrap() {
    wrap_through_composed(Control::default());
}

negative_control!(
    edge_composed_wrap,
    "θ's edge overridden to blank",
    expected = "wrap:",
    wrap_through_composed(blank_everywhere())
);

fn check_unregistered(edged: bool) {
    let v = validate_spec(&Registry::standard(), &spec_of("InvariantLE")).unwrap();
    let charts = if edged {
        Charts::new().with_edges("InvariantLE", invariant())
    } else {
        Charts::new().with("InvariantLE", invariant())
    };
    let c = Composed::new(&v, charts).unwrap();
    assert!(
        c.decode_edged(0.5, 0.5, &Control::default()).is_none(),
        "unregistered: a chart without edges has no edged decode"
    );
}

#[test]
fn edge_composed_unregistered_is_none() {
    check_unregistered(false);
}

negative_control!(
    edge_composed_unregistered_is_none,
    "the chart registered with its edges",
    expected = "unregistered:",
    check_unregistered(true)
);

/// The `t > 1` edge honours an allowed override: blank blanks, clamp lands on the `t = 1` row.
fn above_override(kind: Kind, want: Count) {
    let c = composed("InvariantLE", invariant());
    let over = Control {
        over: [[None; 2], [None, Some(kind)]],
        ..Control::default()
    };
    let (shown, r) = c.decode_edged(0.4, 1.25, &over).unwrap();
    assert_eq!(
        r.count, want,
        "above: t = 1.25 under {kind:?} counts as {want:?}"
    );
    if kind == Kind::Clamp {
        assert_eq!(
            ic_bits(&shown),
            ic_bits(&c.decode(0.4, 1.0)),
            "above: the t = 1 row"
        );
    }
}

#[test]
fn edge_composed_above_blank() {
    above_override(Kind::Blank, Count::Blank);
}

negative_control!(
    edge_composed_above_blank,
    "the t > 1 edge ignoring its override",
    expected = "above:",
    {
        let c = composed("InvariantLE", invariant());
        let (_, r) = c.decode_edged(0.4, 1.25, &Control::default()).unwrap();
        assert_eq!(
            r.count,
            Count::Blank,
            "above: t = 1.25 ignored its override"
        );
    }
);

#[test]
fn edge_composed_above_clamp() {
    above_override(Kind::Clamp, Count::Clamped);
}

negative_control!(
    edge_composed_above_clamp,
    "the t > 1 edge left affine",
    expected = "above:",
    {
        let c = composed("InvariantLE", invariant());
        let (_, r) = c.decode_edged(0.4, 1.25, &Control::default()).unwrap();
        assert_eq!(r.count, Count::Clamped, "above: t = 1.25 left affine");
    }
);
