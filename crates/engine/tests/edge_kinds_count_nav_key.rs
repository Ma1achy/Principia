//! The edge kinds' count, navigation stop and sim key.
//!
//! **Criteria**:
//! - count: blank is the domain's end; a clamped pixel and a repeat are not counted; a saturated pixel is counted
//!   unless its edge declares its system shown inside the square; an unfold sheet inside its period is a counted
//!   system; layer 2 failing makes a counted pixel forbidden; inside `[0,1]²` over a 21×21 grid the count equals
//!   `kernel::chart::energy::count`'s for both validity values (0 differences);
//! - stop: over 4000 seeded edits of the warped invariant chart's centre, the accepted centre never resolves to a
//!   clamped, saturated or blank area; an edit whose requested centre is allowed is taken whole (λ = 1); a pan from
//!   `s = 0.5` to `1.2` at `t = 0.5` lands on sheet 2 with `validate` valid; a pan to `t = −1` stops at `t ≥ 0`
//!   with a check named; a centre in a saturated band is refused;
//! - key: switching a re-addressing kind (wrap, pole-crossing, the Euclid plane's clamp) to blank or another
//!   re-addressing kind leaves the key bytes alone and requests no new quad; switching to a kind that shows new
//!   systems (unfold, saturate, affine, an ordinary clamp) moves the bytes and requests quads; a kind an edge does
//!   not allow is ignored;
//! - blank: a pixel past a blank edge is `Count::Blank` and counts as the domain's end, never a system; the same
//!   edge under clamp is a drawn system (clamped) — the arm swap must fail;
//! - layer 2 past an edge: on the δm strip with the asymmetric target `(0.6, 0.3, 0.1)` the pixels `(u, v) = (1.3,
//!   ½)` (`θ > π/4`) and `(−0.3, ½)` (`θ < 0`, `ν > 1`) are counted systems under the drawn arm and forbidden under
//!   the lookup arm; applying the lookup's `in_fold` to the drawn pixel forbids it, which must fail;
//! - the debug view's per-pixel kind: `Own` inside, the kind and its sheet where one acted.

use engine::edge::area::{count, delta_m_valid, pixel_kind, Layer2, PixelKind};
use engine::edge::key::{
    in_force, requests_new_quads, sim_key_bytes, EdgeKinds, SHAPE_SPHERE_EXPONENTIAL,
};
use engine::edge::resolve::{Control, EdgeResolve};
use engine::edge::saturate::{resolve as saturate, Squash};
use engine::edge::stop::{centre_allowed, edge_view};
use engine::edge::unfold;
use engine::edge::{Count, Kind, Resolved, Sheet};
use kernel::chart::energy::{count as energy_count, Count as Area, ExtensionType, Sides};
use kernel::chart::invariant::Invariant;
use kernel::chart::nav::{nav_stop, Edit, View as NavView};
use kernel::chart::{BurrauThetaDeltaM, Chart, InvariantLE, Latent, ValidationResult};
use kernel::generated::links::LinkParams;

/// A chart whose `validate` accepts every point, so only the edge rule can stop an edit.
fn open_chart() -> Latent<f64> {
    let mut q1 = [0.0; 8];
    let mut q2 = [0.0; 8];
    q1[0] = 1.0;
    q2[1] = 1.0;
    Latent {
        z0: [0.0; 8],
        q1,
        q2,
    }
}

fn chart() -> InvariantLE<f64> {
    InvariantLE(Invariant {
        z_cfg: [0.3, 0.7],
        z_mass: [0.2, -0.4],
        k_max: 2.0,
        gamma_k: 1.5,
    })
}

/// The warped invariant chart's edges as resolved by the evaluator itself.
fn resolve_le(at: [f64; 2]) -> Resolved {
    chart().resolve_decode(at, &Control::default()).1
}

// ── count ────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_count(blank_as: Count) {
    let own = Resolved::own([0.5, 0.5]);
    assert_eq!(count(&own, false, true), Area::System, "count: own system");
    assert_eq!(count(&own, false, false), Area::Forbidden, "count: invalid");
    let at = [2.0, 0.5];
    let mk = |c| Resolved {
        count: c,
        ..Resolved::own(at)
    };
    assert_eq!(
        count(&mk(blank_as), false, true),
        Area::DomainEnd,
        "count: blank is the domain's end"
    );
    assert_eq!(
        count(&mk(Count::Clamped), false, true),
        Area::NotCounted,
        "count: clamped pixel not counted"
    );
    assert_eq!(
        count(&mk(Count::Repeat), false, true),
        Area::NotCounted,
        "count: repeat not counted"
    );
    assert_eq!(
        count(&mk(Count::Saturated), false, true),
        Area::System,
        "count: saturated pixel counted"
    );
    assert_eq!(
        count(&mk(Count::Saturated), true, true),
        Area::NotCounted,
        "count: saturated, shown inside"
    );
    let sheet2 = unfold::resolve([1.2, 0.5], 0, Kind::Unfold, [true, true]);
    assert_eq!(
        count(&sheet2, false, true),
        Area::System,
        "count: unfold sheet counted"
    );
}

#[test]
fn edge_kinds_count_nav_key_count() {
    check_count(Count::Blank);
}

validation::negative_control!(
    edge_kinds_count_nav_key_count,
    "a blank pixel marked as a system",
    expected = "count: blank",
    check_count(Count::System)
);

fn check_inside(skew: bool) {
    let types = [Sides::both(ExtensionType::Affine); 2];
    for i in 0..=20 {
        for j in 0..=20 {
            let at = [f64::from(i) / 20.0, f64::from(j) / 20.0];
            for valid in [true, false] {
                let got = count(&Resolved::own(at), false, valid);
                let want = energy_count(types, at, valid != skew);
                assert_eq!(got, want, "inside: ({}, {}) valid {valid}", at[0], at[1]);
            }
        }
    }
}

#[test]
fn edge_kinds_count_nav_key_inside_unchanged() {
    check_inside(false);
}

validation::negative_control!(
    edge_kinds_count_nav_key_inside_unchanged,
    "the reference count with validity flipped",
    expected = "inside:",
    check_inside(true)
);

// ── the navigation stop ──────────────────────────────────────────────────────────────────────────────────────────────

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn check_fuzz(gated: bool) {
    let p = LinkParams::DEFAULT;
    let view = |c: [f64; 2]| {
        if gated {
            edge_view(open_chart(), c, resolve_le)
        } else {
            Some(kernel::chart::nav::View {
                chart: open_chart(),
                centre: c,
            })
        }
    };
    let mut rng = Lcg(7);
    for _ in 0..4000 {
        let from = [rng.next() * 2.0, rng.next()];
        let to = [rng.next() * 6.0 - 3.0, rng.next() * 4.0 - 2.0];
        let stop = nav_stop(Edit::Path { from, to }, view, &p);
        let r = resolve_le(stop.value);
        assert!(
            centre_allowed(&r),
            "fuzz: accepted {:?} resolves to {:?}",
            stop.value,
            r.count
        );
        if centre_allowed(&resolve_le(to)) && stop.stopped.is_none() {
            assert_eq!(stop.lambda, 1.0, "fuzz: an allowed request is taken whole");
        }
    }
}

#[test]
fn edge_kinds_count_nav_key_stop_fuzz() {
    check_fuzz(true);
}

validation::negative_control!(
    edge_kinds_count_nav_key_stop_fuzz,
    "no edge check on the centre",
    expected = "fuzz: accepted",
    check_fuzz(false)
);

/// How the stop's view is built: by `edge_view`, with the unresolved centre, or without the edge check.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Build {
    Real,
    Unresolved,
    Unchecked,
}

/// The view of the real warped invariant chart at `x`. `InvariantLE`'s `validate` rejects `s = 1.2` itself, so only
/// the resolved (folded) centre passes it, which is what tells the unresolved build from the real one.
fn view(build: Build, x: [f64; 2]) -> Option<NavView<InvariantLE<f64>>> {
    match build {
        Build::Real => edge_view(chart(), x, resolve_le),
        Build::Unresolved => centre_allowed(&resolve_le(x)).then(|| NavView {
            chart: chart(),
            centre: x,
        }),
        Build::Unchecked => Some(NavView {
            chart: chart(),
            centre: resolve_le(x).at,
        }),
    }
}

fn check_fold(build: Build) {
    let p = LinkParams::DEFAULT;
    let r = resolve_le([1.2, 0.5]);
    assert_eq!(r.sheet, Sheet::Two, "fold: s = 1.2 is on sheet 2");
    let across = nav_stop(
        Edit::Path {
            from: [0.5, 0.5],
            to: [1.2, 0.5],
        },
        |x| view(build, x),
        &p,
    );
    assert_eq!(
        across.lambda, 1.0,
        "fold: the pan across the fold is taken whole"
    );
    assert_eq!(
        across.value,
        [1.2, 0.5],
        "fold: the field keeps the requested value"
    );
    let v = view(build, across.value).expect("fold: a view at the pan's end");
    assert_eq!(
        v.centre, r.at,
        "fold: the view's centre is the resolved point"
    );
    assert!(
        matches!(
            v.chart.validate_params(v.centre[0], v.centre[1], &p),
            ValidationResult::Valid
        ),
        "fold: validate passes at the centre"
    );
}

#[test]
fn edge_kinds_count_nav_key_stop_fold() {
    check_fold(Build::Real);
}

validation::negative_control!(
    edge_kinds_count_nav_key_stop_fold,
    "the view built with the unresolved centre, which validate rejects",
    expected = "fold: the pan across the fold",
    check_fold(Build::Unresolved)
);

fn check_clamped_stop(build: Build) {
    let p = LinkParams::DEFAULT;
    let down = nav_stop(
        Edit::Path {
            from: [0.5, 0.5],
            to: [0.5, -1.0],
        },
        |x| view(build, x),
        &p,
    );
    assert!(
        down.value[1] >= 0.0,
        "clamp stop: stops at t >= 0, got {}",
        down.value[1]
    );
    assert!(down.stopped.is_some(), "clamp stop: the stop names a check");
}

#[test]
fn edge_kinds_count_nav_key_stop_clamped() {
    check_clamped_stop(Build::Real);
}

validation::negative_control!(
    edge_kinds_count_nav_key_stop_clamped,
    "no edge check on the centre: the pan to t = -1 runs on",
    expected = "clamp stop: stops at t >= 0",
    check_clamped_stop(Build::Unchecked)
);

fn check_saturated_stop(checked: bool) {
    let sq = Squash {
        sigma: 1.0,
        p_s: 1.0,
        p0: 1.1,
    };
    let (sat, _) = saturate([0.5, 2.0], 1, &sq, Kind::Saturate, true);
    let made = if checked {
        edge_view(chart(), [0.5, 2.0], |_| sat)
    } else {
        Some(NavView {
            chart: chart(),
            centre: sat.at,
        })
    };
    assert!(
        made.is_none(),
        "saturated stop: a saturated centre has no view"
    );
}

#[test]
fn edge_kinds_count_nav_key_stop_saturated() {
    check_saturated_stop(true);
}

validation::negative_control!(
    edge_kinds_count_nav_key_stop_saturated,
    "a view builder that does not check the centre's count",
    expected = "saturated stop:",
    check_saturated_stop(false)
);

// ── the sim key ──────────────────────────────────────────────────────────────────────────────────────────────────────

fn with(a: usize, s: usize, k: Kind) -> EdgeKinds {
    let mut e = EdgeKinds::default();
    e.over[a][s] = Some(k);
    e
}

/// Switching the re-addressing kind on edge `[0][0]` of `name` to blank moves no key byte and asks no quad.
fn assert_off_key(name: &str) {
    let (none, blank) = (EdgeKinds::default(), with(0, 0, Kind::Blank));
    assert_eq!(
        sim_key_bytes(name, &none),
        sim_key_bytes(name, &blank),
        "key: {name}'s edge to blank moved the key"
    );
    assert!(
        !requests_new_quads(name, &none, &blank),
        "key: {name} to blank requests quads"
    );
}

fn check_key(name: &str) {
    assert_off_key(name);
}

#[test]
fn edge_kinds_count_nav_key_sim_key() {
    check_key("ShapeSphere");
    check_key("EuclidPlane");
    let none = EdgeKinds::default();
    let clamp = with(0, 0, Kind::Clamp);
    assert_ne!(
        sim_key_bytes("InvariantLE", &none),
        sim_key_bytes("InvariantLE", &clamp),
        "new systems: unfold to clamp moves the key"
    );
    assert!(
        requests_new_quads("InvariantLE", &none, &clamp),
        "new systems: clamp asks quads"
    );
    assert!(
        requests_new_quads("BurrauThetaDeltaM", &with(0, 0, Kind::Blank), &none),
        "new systems: blank back to saturate asks quads"
    );
    // The exponential map's `r = π` edge: an override the spherical row would drop moves the key.
    for k in [Kind::Clamp, Kind::Affine] {
        assert_ne!(
            sim_key_bytes(SHAPE_SPHERE_EXPONENTIAL, &none),
            sim_key_bytes(SHAPE_SPHERE_EXPONENTIAL, &with(0, 0, k)),
            "new systems: the exponential map's {k:?} moves the key"
        );
    }
    assert_eq!(
        in_force("Latent", &with(0, 0, Kind::Saturate))[0][0],
        Kind::Affine,
        "override: a kind not allowed is ignored"
    );
}

validation::negative_control!(
    edge_kinds_count_nav_key_sim_key,
    "the re-addressing check run on an edge whose kind shows new systems",
    expected = "key: InvariantLE's edge",
    check_key("InvariantLE")
);

// ── blank ────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_blank(kind: Kind) {
    let r = unfold::resolve([1.5, 0.5], 0, kind, [true, true]);
    assert_eq!(
        r.count,
        Count::Blank,
        "blank: a pixel past a blank edge is blank"
    );
    assert_eq!(
        count(&r, false, true),
        Area::DomainEnd,
        "blank: the domain's end, not a system"
    );
}

#[test]
fn edge_kinds_count_nav_key_blank() {
    check_blank(Kind::Blank);
}

validation::negative_control!(
    edge_kinds_count_nav_key_blank,
    "the blank arm swapped for clamp: the pixel is drawn as a system",
    expected = "blank: a pixel past",
    check_blank(Kind::Clamp)
);

fn check_blank_count(plain: bool) {
    let r = Resolved::blank([2.0, 0.5]);
    let got = if plain {
        // The plain type count: an affine side counts any valid pixel a system.
        energy_count([Sides::both(ExtensionType::Affine); 2], r.at, true)
    } else {
        count(&r, false, true)
    };
    assert_eq!(
        got,
        Area::DomainEnd,
        "blank count: a blank pixel is not counted"
    );
}

#[test]
fn edge_kinds_count_nav_key_blank_count() {
    check_blank_count(false);
}

validation::negative_control!(
    edge_kinds_count_nav_key_blank_count,
    "a blank pixel counted by the plain type count",
    expected = "blank count:",
    check_blank_count(true)
);

// ── layer 2 past an edge ─────────────────────────────────────────────────────────────────────────────────────────────

fn strip() -> BurrauThetaDeltaM<f64> {
    BurrauThetaDeltaM {
        theta_range: [0.1, 0.7],
        m_target: [0.6, 0.3, 0.1],
    }
}

fn check_layer2(in_fold_on_drawn: bool) {
    let s = strip();
    // θ = 1.78 and −0.08: past π/2 and past 0.
    for &(u, v) in &[(2.8, 0.5), (-0.3, 0.5)] {
        let layer = if in_fold_on_drawn {
            Layer2::Lookup
        } else {
            Layer2::Drawn
        };
        let drawn = count(
            &Resolved::own([u, v]),
            false,
            delta_m_valid(&s, u, v, layer),
        );
        assert_eq!(
            drawn,
            Area::System,
            "layer 2: ({u}, {v}) drawn is a counted system"
        );
        assert!(
            !delta_m_valid(&s, u, v, Layer2::Lookup),
            "layer 2: ({u}, {v}) through lookup is refused"
        );
    }
    assert!(
        delta_m_valid(&s, 0.5, 0.5, Layer2::Lookup),
        "layer 2: an inside pixel passes lookup"
    );
}

#[test]
fn edge_kinds_count_nav_key_layer2() {
    check_layer2(false);
}

validation::negative_control!(
    edge_kinds_count_nav_key_layer2,
    "in_fold applied to the drawn pixel",
    expected = "layer 2:",
    check_layer2(true)
);

// ── the debug view's per-pixel kind ──────────────────────────────────────────────────────────────────────────────────

fn check_kind(blind: bool) {
    let inside = unfold::resolve([0.5, 0.5], 0, Kind::Unfold, [true, true]);
    assert_eq!(
        pixel_kind(&inside),
        PixelKind::Own,
        "kind: inside is its own"
    );
    let r = unfold::resolve([1.2, 0.5], 0, Kind::Unfold, [true, true]);
    let want = if blind {
        PixelKind::Own
    } else {
        PixelKind::Acted(Kind::Unfold, Sheet::Two)
    };
    assert_eq!(pixel_kind(&r), want, "kind: sheet 2 reports unfold");
    let k = unfold::resolve([1.2, 0.5], 0, Kind::Clamp, [true, true]);
    assert_eq!(
        pixel_kind(&k),
        PixelKind::Acted(Kind::Clamp, Sheet::One),
        "kind: clamp reports clamp"
    );
}

#[test]
fn edge_kinds_count_nav_key_pixel_kind() {
    check_kind(false);
}

validation::negative_control!(
    edge_kinds_count_nav_key_pixel_kind,
    "a debug view that reports every pixel as its own",
    expected = "kind: sheet 2",
    check_kind(true)
);

/// The kernel's four-type declaration against the evaluator's edge table (`engine::edge::table::declared`): where an
/// edge's kind is affine, wrap or pole-crossing the chart's type is that, and the differences are exactly the ones
/// listed, each an edge whose kind (unfold, clamp, saturate) has no four-type equivalent, so the types give blank
/// there. Criterion: every edge of the registry charts compared obeys this, and the listed differences are the only ones.
fn check_declarations_agree(sphere_types: Option<[Sides; 2]>) {
    use engine::edge::table::declared;
    use kernel::chart::{MassSimplex, ShapeMap, ShapeSphere};
    let sphere = ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0; 2],
        z_mom: [0.0; 4],
    };
    let simplex = MassSimplex {
        nu0: 0.5,
        eps_m: 1e-3,
    };
    let charts: [(&str, [Sides; 2]); 4] = [
        ("Latent", open_chart().axis_extension()),
        (
            "ShapeSphere",
            sphere_types.unwrap_or_else(|| sphere.axis_extension()),
        ),
        ("MassSimplex", simplex.axis_extension()),
        ("InvariantLE", chart().axis_extension()),
    ];
    let mut differ = Vec::new();
    for (name, types) in charts {
        let table = declared(name).expect("a registry chart");
        for axis in 0..2 {
            for (side, (kind, ty)) in [
                (table[axis][0].default, types[axis].below),
                (table[axis][1].default, types[axis].above),
            ]
            .into_iter()
            .enumerate()
            {
                let equal = match kind {
                    Kind::Affine => Some(ExtensionType::Affine),
                    // The latent chart's formula continues past the unit square on every axis whatever the plane; where
                    // the plane's own mapping repeats (a period of `z_β`), the repeat is the decoded system's, read
                    // from the plane's repetition and reduced before decoding, so the chart's type stays affine.
                    Kind::Wrap if name == "Latent" => Some(ExtensionType::Affine),
                    Kind::Wrap => Some(ExtensionType::Periodic),
                    Kind::PoleCrossing => Some(ExtensionType::PoleCrossing),
                    _ => None,
                };
                match equal {
                    Some(want) => assert_eq!(ty, want, "{name} axis {axis} side {side}: the types disagree with the table's {kind:?}"),
                    None => differ.push((name, axis, side)),
                }
            }
        }
    }
    let listed = [
        ("MassSimplex", 0, 0),
        ("MassSimplex", 0, 1),
        ("MassSimplex", 1, 0),
        ("MassSimplex", 1, 1),
        ("InvariantLE", 0, 0),
        ("InvariantLE", 0, 1),
        ("InvariantLE", 1, 0),
    ];
    assert_eq!(
        differ, listed,
        "the declarations differ in more places than listed"
    );
}

#[test]
fn edge_declarations_agree_with_the_types() {
    check_declarations_agree(None);
}

validation::negative_control!(
    edge_declarations_agree_with_the_types,
    "a sphere declared affine disagrees with the table's wrap and pole-crossing, so it must fail",
    expected = "the types disagree with the table",
    check_declarations_agree(Some([Sides::both(ExtensionType::Affine); 2]))
);
