//! Save view as chart on curved views, the pivot record at a centred pin, and tilts into the held `ν₀`, `L_z` and `K`
//! (TASK-M2-63), through the chart-path object.
//!
//! **The criteria**, written before the first run:
//! - `saved_curved_view`: a shape-sphere view through a zoomed, off-centre window, tilted into a mass logit by
//!   [`Segment::curved_tilt`], saved by [`Segment::save_view_curved`], its definition through its words, and reopened at
//!   zero tilt ([`View::reopened`]): the sim key equal, and every pixel of a 17 × 17 grid of the window's addresses decodes
//!   bit for bit as the tilted view does; the same for the untilted view, which holds no tilt of its own. Then a 20° tilt into the saved target: at every pixel the kernel's placement
//!   `(a, b, d_X)` is the test's own `R·(R′·(ũ, ṽ, 0))`, `R` and `R′` read only from `TiltSpec::columns` and
//!   `TiltSpec::inputs`, each component within one ulp of the largest magnitude summed into it. The deviation from `R·R′`
//!   formed as a matrix first, then applied, is printed in ulps, a measurement. Controls: a save that drops the slice
//!   centre (the square's centre stored in place of the view's) does not reopen bitwise; a tilt into the saved target
//!   placed with the offsets added (`R′`'s offset on the target beside `R`'s, not through `R`) is not `R·R′`.
//! - `curved_pivot`: an `(L_z, E)` view tilted into a mass logit and zoomed, then locked at its centre: the record holds
//!   the pin's screen position `(½, ½)`, not assumed, and the pinned state, its chart point and hidden offsets, which
//!   decode the clicked state bit for bit, `d0` zero by value; after each of a chain of tilts and zooms about the pin the
//!   pinned pixel, through the view's own placement, decodes the pinned state bit for bit. Control: the pivot stored as
//!   chart coordinates (the pin's chart point in the record's screen-position slot) moves the pinned pixel.
//!   `curved_pivot_never_pinned`: a never-pinned tilted view's placement is the kernel's tilt about the window's centre, bit
//!   for bit, at every grid pixel, and a view with neither tilt nor record writes stage 1's bytes; control: a record
//!   placed on a never-pinned view moves it.
//! - `held_span_tilt` (R-920's predicates, chart_reference §4.5): at a single 90° tilt in the zoom-1 window, at every
//!   probe pixel, the decoded hidden value equals the sibling axis's at the same `u`: `ν₀` the Euclid plane's
//!   `ν(u) = ν_min + (ν_max − ν_min)·u`, read off the decoded triangle; the held `L_z` `√(2K_max)·(2u − 1)`, the decoded
//!   `L_z`; the held `K` `K_max·(t₀ + u − ½)^γ_K`, the decoded `K`; each within `1e-12·(1 + |value|)`. Controls: a span
//!   of 2, and a span read at the view's centre (the held `L_z`'s `2√(2K)` at the centre row's `K`), fail. A pan at fixed
//!   `τ` leaves each span bitwise unchanged; control: the centre-read span moves. A saved tilted chart reopens bitwise
//!   with its stored span at every probe pixel; control: reopened at the latent span 2 it does not.
//! - `held_k_calibration` (R-833, REQ-CHART-141), the proposal set by measurement: `K_max = K₀`, the chart's calibrated
//!   `K` (R-833), so `t₀ = 1` exactly; and `γ_K` the largest of the candidates `{1, 1.5, 2, 3}` under which every pixel of
//!   the default view tilted 90° into the held `K` (the zoom-1 square, the rail's whole extent `t₀ ± ½`, the chart's whole
//!   `θ` range) is a bound system, `E = K + U < 0`, as the chart's own `K₀` was chosen to make every one of its systems
//!   bound (the register's `burrau_theta_lz_k`); the largest because it is nearest the `γ_K = 2` every other warped `K`
//!   axis uses. Under the proposal no pixel of the default view tilted 15°, 30°, 45°, 60° or 90° is held at the floor or
//!   refused. Printed, measurements: each candidate's bound share at 90°, and the share of the default 30° view's
//!   pixels each other value moves (its decoded `K` off the proposal's by more than 1 %). Control: the invariant
//!   charts' `γ_K = 2` put in its place.
//!   `held_span_tilt_spans`: R-920's table, value by value, a mixed chart's frozen control's 2 among them; control:
//!   every span read as a latent slider's 2.
//! - `curved_pivot_off_centre`: an `(L_z, E)`-family invariant view tilted 25° into a mass logit and zoomed, locked at the
//!   off-centre pixel `(0.3, 0.7)` through [`Segment::lock_on_tilted`]. Criteria, written before the first run, all bitwise:
//!   (1) the clicked state equals the state the view drew there before the lock, the chart decoded at the placed point
//!   with the placed offsets, and the record's `d0` is not zero (the tilt moves this pixel); [`Segment::lock_on_chart`]
//!   refuses the same lock. (2) After each of a chain of five tilts and zooms about the pin the pinned pixel decodes the
//!   clicked state. (3) The untilt of that view ([`Segment::untilt`]): the tilt is zero, the record's `d0` is `[−0, −0]`
//!   (both words), its address and the pin's address are the lock's, the pinned pixel decodes the clicked state through the
//!   folded chart, and the slice centre's `U₀` differs from before by the fold; a second untilt returns the same window and
//!   the same `U₀`. (4) After unlock the record is kept; a centred lock on that released view records `d0` equal to the
//!   offsets the view places the centre pixel at, which are not zero, and its untilt keeps the centre pixel on its state.
//!   (5) A tilt about the folded view's pivot decodes the pinned pixel on the clicked state. Controls: a tilt about the
//!   window's centre with the off-centre pin (the record dropped) fails (2); an untilt that only sets the angles to zero
//!   (the offsets left in the record) fails (3)'s `d0`; an untilt that folds the slice and leaves the window moves the
//!   pinned pixel (3); a record cleared by unlock gives the centred lock no offset (4); a later pinned tilt that starts
//!   from the old `d0`, after it was folded, moves the pinned pixel (5).
//! - `saved_chart_wide_*` (a chain of tilts, `R·R′·R″`), criteria written before the first run, none moved after:
//!   (1) *Four hidden coordinates*: two Lean each axis levels with two targets each, on distinct coordinates, about
//!   off-centre pivots, place every pixel of a 9 × 9 grid where the test's own trig composes them
//!   (`sin`/`cos` of the stored angles, nothing from `TiltSpec`), the chart point and each offset within `1e-14`.
//!   Control: the levels composed in the other order. (2) *A shared target*: two single tilts into one coordinate about
//!   one pivot place every pixel as the one tilt by the sum of the angles does (`Pivoted`), within `1e-14`: the later
//!   offset goes through the earlier tilt. Control: the later offset added beside the earlier one's. (3) *Area weight and
//!   flag*: one level is `TiltSpec`'s own, bit for bit, in weight, `normal_zero`, strip and image; two orthonormal levels
//!   on distinct targets weigh 1 within `1e-14`; a chain whose levels share a target, one of them Lean with one
//!   target, weighs what the placement's own columns give (`|m_u × m_v|` from placed differences) within `1e-12`;
//!   a chain whose last level is at Lean's corner weighs exactly 0 and is `ray-degenerate`; a near-corner chain
//!   (`90°` and `89.9°`) is neither. Refused in words: a fifth hidden coordinate; two spans on one coordinate; a later
//!   tilt into the target of a corner level or of a skewed Lean level. Control: the near-corner chain claimed degenerate.
//!   (4) *Repeats*: a chain that turns `a` into a hidden coordinate and leaves `b` in the plane has `normal_zero` `[false,
//!   true]`, its strip along `t`; over the spherical map the counted total of a 10 × 10 window is the number of pixels
//!   the test's own placement keeps inside `[0,1]²` (40), the rest repeats; an untilted chain's exponential-map total is
//!   the chart's own. Control: every pixel counted. (5) *Saved again*: a sphere view tilted, saved, tilted again and saved
//!   again reads back from its words equal, and reopened at zero tilt places every grid pixel bit for bit as the tilted
//!   saved view does; a third save works and a fourth is refused. Control: a save that drops the later level.
//!   (6) *Edits*: a saved curved chart pans and zooms, its definition's words unchanged; a saved oblique chart's pan is
//!   refused in words. Control: a pan that moves the saved centre changes the words.
//! - `curved_tilt_frames`: the curved tilt family's interior frames, its record round trip, and a non-finite angle
//!   refused (its criterion beside it).

use crate::path_shim;
use crate::path_support;

use engine::contract::sim_config::Window;
use engine::path::chain::{Chain, Link, Pixel};
use engine::path::saved::Level;
use engine::path::saved::Saved;
use engine::path::{
    held_k, CurvedTilt, Map, PathError, Pivoted, Segment, SliderSpan, View, LATENT_SPAN, NU0_SPAN,
};
use engine::path::{TiltMap, TiltSpec};
use kernel::chart::construction::{HELD_K, HELD_LZ, NU0};
use kernel::chart::hidden::{Shift, Tiltable};
use kernel::chart::parent::ParentParams;
use kernel::chart::{
    Burrau, BurrauThetaLz, ChartDecode, HeldLz, MassSimplex, RestStart, ShapeSphere,
};
use kernel::decode::{Decoded, Ic};
use kernel::generated::links::{Defaults, LinkParams};
use ledger::constants::{
    BURRAU_THETA_LZ_K, BURRAU_THETA_MAX, BURRAU_THETA_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K,
    K_MAX, MASS_SIMPLEX_EPS_M,
};
use path_support::shown::Shown;
use path_support::{invariant_le, key, shown, sim, sphere, window};
use validation::negative_control;

/// The off-centre, zoomed window of the save and pivot checks.
const W: [f64; 2] = [0.4, 0.55];

/// A 17 × 17 grid of the window's addresses, its edges and centre among them.
fn grid() -> Vec<[f64; 2]> {
    let at = |k: u32| f64::from(k) / 16.0;
    (0..=16)
        .flat_map(|j| (0..=16).map(move |i| [at(i), at(j)]))
        .collect()
}

/// A decode's every word, `−0` and NaN told apart.
fn bits(d: &Decoded<f64>) -> String {
    format!("{d:?}")
}

/// A free view of `chart` through `window`.
fn free<C: kernel::chart::Chart>(chart: &C, w: Window) -> View {
    let mut s = sim(engine::contract::sim_config::Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    });
    s.chart.window = w;
    View::kernel(chart, s).expect("a registry chart")
}

/// `a` tilted by `spec`, through the object.
fn tilt<C: SliderSpan>(a: &View, chart: &C, spec: TiltSpec) -> View {
    Segment::curved_tilt(a, chart, &spec)
        .expect("a curved tilt")
        .b()
        .clone()
}

fn sheet(tau1: f64, tau2: f64, x: u32) -> TiltSpec {
    TiltSpec {
        tau1,
        tau2,
        map: TiltMap::Sheet,
        x,
        y: x,
    }
}

// ── saved_curved_view ─────────────────────────────────────────────────────────────────────────────────────────────

/// How the view is saved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Save {
    /// The object's Save view as chart.
    Object,
    /// The slice centre dropped: the square's centre stored in place of the view's.
    #[cfg(feature = "controls")]
    DropCentre,
}

/// The saved target: the shape sphere's first mass logit.
const MASS: u32 = 6;

/// The sphere view tilted by `spec`, saved through `save` and read back from its words; at zero angles the view is
/// untilted and holds no tilt of its own.
fn saved_sphere_at(save: Save, spec: TiltSpec) -> (View, View) {
    let free_view = free(&sphere(), window(W, 0.25));
    let a = match spec.untilted() {
        true => free_view,
        false => tilt(&free_view, &sphere(), spec),
    };
    let seg = match save {
        Save::Object => Segment::save_view_curved(&a, &sphere()),
        #[cfg(feature = "controls")]
        Save::DropCentre => match a.tilt {
            Some(t) => Segment::save_curved(&a, &sphere(), t.spec(), [0.5, 0.5], t.span),
            None => Segment::save_view_curved(&a, &sphere()),
        },
    }
    .expect("Save view as chart");
    let Map::Saved(saved) = &seg.b().map else {
        panic!("Save view as chart gives no saved chart");
    };
    let read = Saved::from_words(&saved.to_words()).expect("the words read back");
    let b = View {
        map: Map::Saved(Box::new(read)),
        ..seg.b().clone()
    };
    (a, b)
}

/// The saved view reopened at zero tilt, against the view it was saved from: tilted, then untilted.
fn check_reopens(save: Save) {
    check_reopens_at(save, sheet(25.0, -40.0, MASS));
    check_reopens_at(save, sheet(0.0, 0.0, MASS));
}

fn check_reopens_at(save: Save, spec: TiltSpec) {
    let (a, b) = saved_sphere_at(save, spec);
    assert_eq!(key(&a.sim), key(&b.sim), "the sim key moved");
    let Map::Saved(saved) = &b.map else {
        panic!("a saved chart")
    };
    let Saved::Curved(curved) = **saved else {
        panic!("a saved curved chart")
    };
    let reopened = shown::opened::<ShapeSphere<f64>>(&curved).expect("the saved view reopened");
    let w = a.sim.chart.window;
    for [s, t] in grid() {
        let [u, v] = w.at(s, t);
        assert_eq!(
            bits(&reopened(u, v)),
            bits(&shown::decode(&a, &sphere(), u, v)),
            "the saved view does not reopen bitwise at ({s}, {t})"
        );
    }
}

#[test]
fn saved_curved_view_reopens_bitwise() {
    check_reopens(Save::Object);
}

negative_control!(
    saved_curved_view_reopens_bitwise,
    "a saved curved chart that drops the slice centre",
    expected = "does not reopen bitwise",
    check_reopens(Save::DropCentre)
);

// ── curved_pivot ──────────────────────────────────────────────────────────────────────────────────────────────────

/// How the pivot is recorded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Record {
    /// The object's record.
    Object,
    /// The pin's chart point stored in the record's screen-position slot.
    #[cfg(feature = "controls")]
    ChartCoordinates,
}

fn ic_bits(ic: &Ic<f64>) -> Vec<u64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .map(|x| x.to_bits())
        .collect()
}

fn check_pivot(record: Record) {
    let chart = invariant_le();
    let tol = engine::lookup::Tolerances::register(128.0 * f64::EPSILON);
    let a = free(&chart, window([0.45, 0.55], 0.25));
    let a = tilt(&a, &chart, sheet(25.0, 0.0, MASS));
    let a = Segment::zoom(&a, 0.5).expect("a zoom").b().clone();
    let (seg, found) = Segment::lock_on_chart(&a, &path_shim::lockable(&chart), (0.5, 0.5), &tol)
        .expect("a lock at the centre");
    let mut view = seg.b().clone();
    let pivot = view.pivot.expect("a pivot record");
    let state = chart
        .decode_shifted::<Defaults, f64>(
            pivot.point[0],
            pivot.point[1],
            &Shift::pair(MASS, pivot.d0[0], MASS, pivot.d0[1], false),
            &LinkParams::DEFAULT,
        )
        .ic;
    assert_eq!(
        ic_bits(&state),
        ic_bits(&found.ic),
        "the record's pinned state is not the clicked state"
    );
    assert_eq!(pivot.d0.map(|d| d == 0.0), [true, true], "d0 is not zero");
    let _ = record;
    #[cfg(feature = "controls")]
    if record == Record::ChartCoordinates {
        let w = view.sim.chart.window;
        view.pivot = Some(engine::path::Pivot {
            address: w.at(0.5, 0.5),
            ..pivot
        });
    }
    let pinned = |v: &View| {
        let [u, w] = v.sim.chart.window.at(0.5, 0.5);
        shown::decode(v, &chart, u, w).ic
    };
    type Step<'a> = &'a dyn Fn(&View) -> View;
    let steps: [Step; 5] = [
        &|v| tilt(v, &chart, sheet(-30.0, 15.0, MASS)),
        &|v| Segment::zoom(v, 1.25).expect("a zoom").b().clone(),
        &|v| {
            tilt(
                v,
                &chart,
                TiltSpec {
                    tau1: 10.0,
                    tau2: -20.0,
                    map: TiltMap::Lean,
                    x: MASS,
                    y: 0,
                },
            )
        },
        &|v| Segment::zoom(v, -0.6).expect("a zoom").b().clone(),
        &|v| tilt(v, &chart, sheet(60.0, 0.0, MASS)),
    ];
    for (i, step) in steps.iter().enumerate() {
        view = step(&view);
        assert_eq!(
            ic_bits(&pinned(&view)),
            ic_bits(&state),
            "the pinned pixel moved after step {i}"
        );
    }
    let kept = view.pivot.expect("the record is kept");
    assert_eq!(
        (kept.address.map(f64::to_bits), kept.assumed),
        ([0.5f64.to_bits(); 2], false),
        "the record's screen position is not the pin's"
    );
    assert_eq!(kept, pivot, "the record moved");
}

#[test]
fn curved_pivot() {
    check_pivot(Record::Object);
}

negative_control!(
    curved_pivot,
    "the pivot stored as chart coordinates",
    expected = "the pinned pixel moved",
    check_pivot(Record::ChartCoordinates)
);

/// Whether a never-pinned view is given a record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NeverPinned {
    Object,
    #[cfg(feature = "controls")]
    Recorded,
}

fn check_never_pinned(variant: NeverPinned) {
    let chart = sphere();
    let bare = free(&chart, window(W, 0.25));
    let text = String::from_utf8(bare.bytes()).expect("utf-8");
    assert!(
        !text.contains("\"tilt\"") && !text.contains("\"pivot\""),
        "an untilted, never-pinned view's bytes are not stage 1's: {text}"
    );
    for spec in [
        sheet(25.0, -40.0, MASS),
        TiltSpec {
            tau1: -15.0,
            tau2: 35.0,
            map: TiltMap::Lean,
            x: MASS,
            y: 3,
        },
    ] {
        let v = tilt(&bare, &chart, spec);
        let v = Segment::zoom(&v, 0.75).expect("a zoom").b().clone();
        #[allow(unused_mut)]
        let mut v = v;
        #[cfg(feature = "controls")]
        if variant == NeverPinned::Recorded {
            v.pivot = Some(engine::path::Pivot {
                address: [0.5, 0.5],
                assumed: true,
                point: [0.5, 0.5],
                d0: [0.0, 0.0],
            });
        }
        let _ = variant;
        let t = v.tilt.expect("a tilt");
        let w = v.sim.chart.window;
        let today = engine::path::Pivoted::new(&spec, w.centre, w.centre, [-0.0, -0.0], t.span);
        let object = v.placement().expect("a placement");
        assert_eq!(
            format!("{object:?}"),
            format!("{today:?}"),
            "a never-pinned view is not today's tilt about its centre"
        );
    }
}

#[test]
fn curved_pivot_never_pinned() {
    check_never_pinned(NeverPinned::Object);
}

negative_control!(
    curved_pivot_never_pinned,
    "a record placed on a never-pinned view",
    expected = "is not today's tilt",
    check_never_pinned(NeverPinned::Recorded)
);

// ── held_span_tilt ────────────────────────────────────────────────────────────────────────────────────────────────

/// Which span the tilt carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Span {
    /// R-920's, through the object.
    Object,
    /// A latent slider's span, 2.
    #[cfg(feature = "controls")]
    Two,
    /// Read at the view's centre: the held `L_z`'s `2√(2K)` at the centre row's `K`.
    #[cfg(feature = "controls")]
    CentreRead,
}

/// The mass simplex at rest, `ν₀ = ½`, the register's buffer.
fn simplex() -> RestStart<MassSimplex<f64>, f64> {
    RestStart::new(MassSimplex {
        nu0: 0.5,
        eps_m: MASS_SIMPLEX_EPS_M.number(),
    })
}

/// The `(ν, K)` chart at the register's defaults, holding `L_z = 0`.
fn nu_k() -> HeldLz<Burrau<f64>, f64> {
    HeldLz::new(Burrau {
        nu_range: [EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number()],
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    })
}

/// `Φ_θ,L_z` at the register's defaults, holding `K₀` under the calibrated warp.
fn theta_lz() -> kernel::chart::HeldK<f64> {
    held_k(BurrauThetaLz {
        theta_range: [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()],
        k: BURRAU_THETA_LZ_K.number(),
        lz_fraction: 1.0,
    })
}

/// The `(ν, K)` chart's `K` at the window's centre row, under its warp.
#[cfg(feature = "controls")]
fn k_at_centre(w: &Window) -> f64 {
    K_MAX.number() * w.centre[1].powf(GAMMA_K.number())
}

/// The span a tilt carries, by the variant.
fn span_of(view: &View, k: u32, variant: Span) -> f64 {
    let own = view.tilt.expect("a tilt").span[0];
    let _ = k;
    match variant {
        Span::Object => own,
        #[cfg(feature = "controls")]
        Span::Two => 2.0,
        #[cfg(feature = "controls")]
        Span::CentreRead => match k {
            HELD_LZ => 2.0 * (2.0 * k_at_centre(&view.sim.chart.window)).sqrt(),
            _ => own,
        },
    }
}

/// `view` with its tilt's spans set to `span`.
fn with_span(view: &View, span: f64) -> View {
    View {
        tilt: view.tilt.map(|t| CurvedTilt {
            span: [span, span],
            ..t
        }),
        ..view.clone()
    }
}

/// The probe: every eighth of `u` across the zoom-1 window, at five rows.
fn probe() -> Vec<[f64; 2]> {
    (0..=8)
        .flat_map(|i| [0.1, 0.3, 0.5, 0.7, 0.9].map(|t| [f64::from(i) / 8.0, t]))
        .collect()
}

fn dist(p: [f64; 2], q: [f64; 2]) -> f64 {
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
}

/// `ν` of the Burrau right triangle the decode holds: `s₀₂/s₁₂ = 2ν/(1 + ν²)`.
fn nu_of(d: &Decoded<f64>) -> f64 {
    let r = d.ic.r;
    let rho = dist(r[0], r[2]) / dist(r[1], r[2]);
    (1.0 - (1.0 - rho * rho).sqrt()) / rho
}

fn lz_of(d: &Decoded<f64>) -> f64 {
    (0..3)
        .map(|i| d.ic.r[i][0] * d.ic.p[i][1] - d.ic.r[i][1] * d.ic.p[i][0])
        .sum()
}

fn k_of(d: &Decoded<f64>) -> f64 {
    (0..3)
        .map(|i| (d.ic.p[i][0].powi(2) + d.ic.p[i][1].powi(2)) / (2.0 * d.ic.m[i]))
        .sum()
}

/// One arm of the 90° check: `chart` tilted 90° into `k` in the zoom-1 window, each probe pixel's decoded hidden value
/// `read` against the sibling axis's `sibling(u)`.
fn arm<C>(
    name: &str,
    chart: C,
    k: u32,
    variant: Span,
    read: fn(&Decoded<f64>) -> f64,
    sibling: &dyn Fn(f64) -> f64,
) where
    C: SliderSpan + Tiltable<Param = f64> + ChartDecode + Copy,
{
    let view = tilt(&free(&chart, Window::SQUARE), &chart, sheet(90.0, 0.0, k));
    let view = with_span(&view, span_of(&view, k, variant));
    let tv = Shown(&view, &chart);
    for [s, t] in probe() {
        let [u, v] = view.sim.chart.window.at(s, t);
        let got = read(&tv.decode(u, v));
        let want = sibling(u);
        assert!(
            (got - want).abs() <= 1e-12 * (1.0 + want.abs()),
            "{name}: at a 90° tilt the hidden value at u = {u} is {got}, not the sibling axis's {want}"
        );
    }
}

fn check_ninety(variant: Span) {
    let (nu_min, nu_max) = (EUCLID_NU_MIN.number(), EUCLID_NU_MAX.number());
    arm("ν₀", simplex(), NU0, variant, nu_of, &|u| {
        nu_min + (nu_max - nu_min) * u
    });
    let k_max = K_MAX.number();
    arm("held L_z", nu_k(), HELD_LZ, variant, lz_of, &|u| {
        (2.0 * k_max).sqrt() * (2.0 * u - 1.0)
    });
    let held = theta_lz();
    let t0 = (held.chart.k / held.k_max).powf(held.gamma_k.recip());
    arm("held K", held, HELD_K, variant, k_of, &|u| {
        held.k_max * (t0 + u - 0.5).powf(held.gamma_k)
    });
}

#[test]
fn held_span_tilt_ninety() {
    check_ninety(Span::Object);
}

negative_control!(
    held_span_tilt_ninety,
    "a span of 2",
    expected = "not the sibling axis's",
    check_ninety(Span::Two)
);

mod centre_read {
    use super::*;
    negative_control!(
        held_span_tilt_ninety,
        "a span read at the view's centre",
        expected = "not the sibling axis's",
        check_ninety(Span::CentreRead)
    );
}

/// A pan of `view` at fixed `τ`: its window's centre moved, then the same tilt again through the object.
fn panned<C: SliderSpan>(view: &View, chart: &C, spec: TiltSpec) -> View {
    let mut moved = view.clone();
    moved.sim.chart.window.centre = [0.31, 0.72];
    tilt(&moved, chart, spec)
}

fn pan_arm<C: SliderSpan>(name: &str, chart: C, k: u32, variant: Span) {
    let spec = sheet(30.0, 0.0, k);
    let view = tilt(&free(&chart, Window::SQUARE), &chart, spec);
    let after = panned(&view, &chart, spec);
    assert_eq!(
        span_of(&after, k, variant).to_bits(),
        span_of(&view, k, variant).to_bits(),
        "{name}: a pan at fixed τ moved the span"
    );
}

fn check_pan(variant: Span) {
    pan_arm("ν₀", simplex(), NU0, variant);
    pan_arm("held L_z", nu_k(), HELD_LZ, variant);
    pan_arm("held K", theta_lz(), HELD_K, variant);
}

#[test]
fn held_span_tilt_pan() {
    check_pan(Span::Object);
}

negative_control!(
    held_span_tilt_pan,
    "a span read at the view's centre",
    expected = "a pan at fixed τ moved the span",
    check_pan(Span::CentreRead)
);

/// Whether the reopened chart keeps its stored span.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stored {
    Object,
    #[cfg(feature = "controls")]
    Latent,
}

fn saved_arm<C>(name: &str, chart: C, k: u32, stored: Stored)
where
    C: SliderSpan + Tiltable<Param = f64> + ChartDecode + ParentParams + Copy,
{
    let view = tilt(&free(&chart, Window::SQUARE), &chart, sheet(30.0, 0.0, k));
    let seg = Segment::save_view_curved(&view, &chart).expect("Save view as chart");
    let Map::Saved(saved) = &seg.b().map else {
        panic!("no saved chart")
    };
    let Some(Saved::Curved(curved)) = Saved::from_words(&saved.to_words()) else {
        panic!("not a curved chart")
    };
    assert_eq!(
        curved.span[0].to_bits(),
        view.tilt.expect("a tilt").span[0].to_bits(),
        "{name}: the stored span is not the view's"
    );
    #[cfg(feature = "controls")]
    let curved = match stored {
        Stored::Latent => engine::path::saved::Curved {
            span: [2.0, 2.0],
            ..curved
        },
        Stored::Object => curved,
    };
    let _ = stored;
    let reopened = View {
        map: Map::Saved(Box::new(Saved::Curved(curved))),
        ..seg.b().clone()
    };
    let Map::Saved(saved) = &reopened.map else {
        unreachable!()
    };
    let Saved::Curved(curved) = **saved else {
        unreachable!()
    };
    let b = shown::opened::<C>(&curved).expect("reopened");
    for [s, t] in probe() {
        let [u, v] = view.sim.chart.window.at(s, t);
        assert_eq!(
            bits(&b(u, v)),
            bits(&shown::decode(&view, &chart, u, v)),
            "{name}: the saved tilted chart does not reopen bitwise at ({s}, {t})"
        );
    }
}

fn check_saved(stored: Stored) {
    saved_arm("ν₀", simplex(), NU0, stored);
    saved_arm("held L_z", nu_k(), HELD_LZ, stored);
    saved_arm("held K", theta_lz(), HELD_K, stored);
}

#[test]
fn held_span_tilt_saved() {
    check_saved(Stored::Object);
}

negative_control!(
    held_span_tilt_saved,
    "a saved tilted chart reopened at the latent span, not its stored one",
    expected = "does not reopen bitwise",
    check_saved(Stored::Latent)
);

/// How a chart's span is read.
type SpanRead = fn(&dyn Fn(u32) -> Option<f64>, u32) -> Option<f64>;

fn own(span: &dyn Fn(u32) -> Option<f64>, k: u32) -> Option<f64> {
    span(k)
}

fn check_spans(read: SpanRead) {
    let at = |chart: &dyn Fn(u32) -> Option<f64>, k: u32| read(chart, k);
    assert_eq!(NU0_SPAN, 15.0 / 16.0, "ν₀'s span is not 15/16");
    assert_eq!(
        at(&|k| simplex().slider_span(k), NU0),
        Some(15.0 / 16.0),
        "ν₀'s span is not 15/16"
    );
    assert_eq!(
        at(&|k| simplex().slider_span(k), 2),
        Some(2.0),
        "a momentum control's span is not 2"
    );
    assert_eq!(
        at(&|k| nu_k().slider_span(k), HELD_LZ),
        Some(2.0 * (2.0 * K_MAX.number()).sqrt()),
        "the held L_z's span is not 2√(2K_max)"
    );
    assert_eq!(
        at(&|k| theta_lz().slider_span(k), HELD_K),
        Some(1.0),
        "the warped held K's span is not 1"
    );
    let linear = kernel::chart::HeldK {
        mapping: kernel::chart::Mapping::Linear,
        ..theta_lz()
    };
    assert_eq!(
        at(&|k| linear.slider_span(k), HELD_K),
        Some(linear.k_max),
        "the linear held K's span is not K_max"
    );
    assert_eq!(
        at(&|k| sphere().slider_span(k), MASS),
        Some(2.0),
        "a mass logit's span is not 2"
    );
    assert_eq!(
        at(&|k| sphere().slider_span(k), 0),
        None,
        "an axis is given a span"
    );
    let m = path_support::mixed();
    let frozen = (0..8).find(|k| kernel::chart::hidden::Hidden::hidden(&m, *k));
    let frozen = frozen.expect("a mixed chart has a frozen control");
    assert_eq!(
        at(&|k| m.slider_span(k), frozen),
        Some(2.0),
        "a mixed chart's frozen control's span is not 2"
    );
}

#[test]
fn held_span_tilt_spans() {
    check_spans(own);
}

/// Every span read as a latent slider's.
#[cfg(feature = "controls")]
fn latent(span: &dyn Fn(u32) -> Option<f64>, k: u32) -> Option<f64> {
    span(k).map(|_| 2.0)
}

negative_control!(
    held_span_tilt_spans,
    "every span read as a latent slider's 2",
    expected = "ν₀'s span is not 15/16",
    check_spans(latent)
);

// ── held_k_calibration ────────────────────────────────────────────────────────────────────────────────────────────

/// `Φ_θ,L_z` at `K₀` under the warp `(k_max, gamma_k)`.
fn theta_lz_at(k_max: f64, gamma_k: f64) -> kernel::chart::HeldK<f64> {
    kernel::chart::HeldK::new(theta_lz().chart, k_max, gamma_k)
}

/// The default tilted view's 32 × 32 pixel centres.
fn pixels() -> Vec<[f64; 2]> {
    let at = |k: u32| (f64::from(k) + 0.5) / 32.0;
    (0..32)
        .flat_map(|j| (0..32).map(move |i| [at(i), at(j)]))
        .collect()
}

/// `E = K + U` of a decoded state, `G = 1`.
fn energy(d: &Decoded<f64>) -> f64 {
    let ic = &d.ic;
    let pair = |i: usize, j: usize| -ic.m[i] * ic.m[j] / dist(ic.r[i], ic.r[j]);
    k_of(d) + pair(0, 1) + pair(0, 2) + pair(1, 2)
}

/// The default view tilted 90° into the held `K` on `τ₂`, the `L_z` axis, so the `θ` axis keeps the chart's whole range.
fn ninety_on_lz() -> TiltSpec {
    sheet(0.0, 90.0, HELD_K)
}

/// How many of the 90°-tilted view's pixels are bound under `held`, and how many it has.
fn bound_at_ninety(held: kernel::chart::HeldK<f64>) -> (usize, usize) {
    let view = tilt(&free(&held, Window::SQUARE), &held, ninety_on_lz());
    let tv = Shown(&view, &held);
    let all = pixels();
    let bound = all
        .iter()
        .filter(|[u, v]| energy(&tv.decode(*u, *v)) < 0.0)
        .count();
    (bound, all.len())
}

/// The candidate exponents, in increasing order.
const GAMMAS: [f64; 4] = [1.0, 1.5, 2.0, 3.0];

fn check_calibration(proposal: kernel::chart::HeldK<f64>) {
    let k0 = proposal.chart.k;
    assert_eq!(proposal.k_max, k0, "K_max is not the chart's calibrated K");
    let t0 = (k0 / proposal.k_max).powf(proposal.gamma_k.recip());
    assert_eq!(t0, 1.0, "t₀ is not 1");
    let mut passing = Vec::new();
    for gamma in GAMMAS {
        let (bound, n) = bound_at_ninety(theta_lz_at(k0, gamma));
        eprintln!(
            "held_k_calibration: γ_K = {gamma}: {bound}/{n} = {:.4} of the 90° view's pixels bound",
            bound as f64 / n as f64
        );
        if bound == n {
            passing.push(gamma);
        }
    }
    let chosen = passing.last().copied();
    assert_eq!(
        Some(proposal.gamma_k),
        chosen,
        "γ_K is not the largest candidate that keeps the 90° view bound (passing: {passing:?})"
    );
    let n = pixels().len();
    for tau in [15.0, 30.0, 45.0, 60.0, 90.0] {
        let view = tilt(
            &free(&proposal, Window::SQUARE),
            &proposal,
            sheet(tau, 0.0, HELD_K),
        );
        let tv = Shown(&view, &proposal);
        let floored = pixels()
            .into_iter()
            .filter(|&[u, v]| tv.held_at_floor(u, v))
            .count();
        let refused = pixels()
            .into_iter()
            .filter(|&[u, v]| tv.validate(u, v) != kernel::chart::ValidationResult::Valid)
            .count();
        eprintln!("held_k_calibration: τ = {tau}°: {floored}/{n} held at the floor, {refused}/{n} refused");
        assert_eq!(
            (floored, refused),
            (0, 0),
            "the default tilted view at τ = {tau}° leaves the warp"
        );
    }
    let k_at = |held: kernel::chart::HeldK<f64>| -> Vec<f64> {
        let view = tilt(
            &free(&held, Window::SQUARE),
            &held,
            sheet(30.0, 0.0, HELD_K),
        );
        let tv = Shown(&view, &held);
        pixels()
            .into_iter()
            .map(|[u, v]| k_of(&tv.decode(u, v)))
            .collect()
    };
    let base = k_at(proposal);
    let others = [
        ("K_max = K₀/2", k0 / 2.0, proposal.gamma_k),
        ("K_max = 2K₀", 2.0 * k0, proposal.gamma_k),
    ]
    .into_iter()
    .chain(
        GAMMAS
            .iter()
            .filter(|g| **g != proposal.gamma_k)
            .map(|g| ("γ_K other", k0, *g)),
    );
    for (label, k_max, gamma_k) in others {
        let held = theta_lz_at(k_max, gamma_k);
        let mut change: Vec<f64> = k_at(held)
            .iter()
            .zip(&base)
            .map(|(k, b)| (k - b).abs() / b.abs())
            .collect();
        let moved = change.iter().filter(|c| **c > 0.01).count();
        change.sort_by(f64::total_cmp);
        let (median, max) = (change[n / 2], change[n - 1]);
        eprintln!(
            "held_k_calibration: {label} (K_max = {k_max}, γ_K = {gamma_k}): moves {moved}/{n} = {:.3} of the default \
             30° view's pixels' K by > 1 % (|ΔK|/K median {median:.3}, max {max:.3})",
            moved as f64 / n as f64
        );
    }
}

#[test]
fn held_k_calibration() {
    check_calibration(theta_lz());
}

negative_control!(
    held_k_calibration,
    "the invariant charts' γ_K = 2 in place of the measured one",
    expected = "γ_K is not the largest candidate",
    check_calibration(theta_lz_at(BURRAU_THETA_LZ_K.number(), GAMMA_K.number()))
);

// ── The curved tilt's frames ──────────────────────────────────────────────────────────────────────────────────────
//
// The criterion: a curved tilt from 0° to 40° is a `CurvedTilt` family whose frame at `s` holds the tilt at `40·s`
// degrees, its map, targets and spans the end's, and the frame its record names, read back from its bytes, is that
// frame bit for bit; a tilt that changes its target is a cut; a non-finite angle is refused. Control: the frame taken
// as `A`, as a cut's is.

/// The frame between a segment's ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Between {
    Object,
    #[cfg(feature = "controls")]
    AsCut,
}

fn check_frames(between: Between) {
    let chart = sphere();
    let a = free(&chart, window(W, 0.25));
    let seg = Segment::curved_tilt(&a, &chart, &sheet(40.0, 0.0, MASS)).expect("a curved tilt");
    assert!(
        matches!(seg.family(), engine::path::Family::CurvedTilt { .. }),
        "not a curved tilt family"
    );
    for s in [0.25, 0.5, 0.75] {
        let frame = match between {
            Between::Object => seg.frame(s).expect("a frame"),
            #[cfg(feature = "controls")]
            Between::AsCut => seg.a().clone(),
        };
        let held = frame.tilt.map(|t| (t.tau1, t.tau2, t.x, t.span));
        assert_eq!(
            held,
            Some((0.0 + s * 40.0, 0.0, MASS, [2.0, 2.0])),
            "the frame at s = {s} is not the tilt at 40·s"
        );
        let record = engine::path::FrameRecord::read(&seg.record(s).expect("a record").to_bytes())
            .expect("the record reads back");
        assert_eq!(
            record.frame().expect("the record's frame").bytes(),
            frame.bytes(),
            "the record names another frame at s = {s}"
        );
    }
    assert!(
        matches!(
            Segment::curved_tilt(&a, &chart, &sheet(f64::NAN, 0.0, MASS)),
            Err(engine::path::PathError::Nav(
                engine::nav::NavError::NonFinite
            ))
        ),
        "a non-finite angle is accepted"
    );
    let other = Segment::curved_tilt(seg.b(), &chart, &sheet(40.0, 0.0, 7)).expect("a tilt");
    assert!(
        matches!(
            other.family(),
            engine::path::Family::Cut {
                label: engine::path::CutLabel::TiltReplaces
            }
        ),
        "a tilt into another target is not a cut"
    );
}

#[test]
fn curved_tilt_frames() {
    check_frames(Between::Object);
}

negative_control!(
    curved_tilt_frames,
    "the frame taken as A, as a cut's is",
    expected = "is not the tilt at 40·s",
    check_frames(Between::AsCut)
);

// ── curved_pivot_off_centre ───────────────────────────────────────────────────────────────────────────────────────

/// The off-centre pixel the lock is placed at.
const OFF: [f64; 2] = [0.3, 0.7];

/// What the off-centre checks break.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OffCentre {
    Object,
    /// The record dropped: every tilt turns about the window's centre.
    #[cfg(feature = "controls")]
    AboutCentre,
    /// The untilt sets the angles to zero and folds nothing.
    #[cfg(feature = "controls")]
    NoFold,
    /// The untilt folds the slice and leaves the window.
    #[cfg(feature = "controls")]
    NoWindow,
    /// The record released by unlock is cleared.
    #[cfg(feature = "controls")]
    ClearedOnUnlock,
    /// The old offsets kept in the record after the fold.
    #[cfg(feature = "controls")]
    StaleOffsets,
}

fn at_window(v: &View, [s, t]: [f64; 2]) -> [f64; 2] {
    v.sim.chart.window.at(s, t)
}

fn bits2(d: [f64; 2]) -> [u64; 2] {
    d.map(f64::to_bits)
}

/// The folded view's pinned pixel against the clicked state. Written before the run: where the window's re-centring
/// reaches the pinned point on both axes (`held`) the state is the clicked one bit for bit; where it cannot (the centre's
/// ulp is coarser than the point's) the pixel is one ulp of the point off, and every component of the state is within
/// `1e-12` relative to `max(1, |x|)` of the clicked one: the round-trip gate's `1e-13` order with margin, a bound the
/// one-ulp point shift must stay inside (measured on this fixture and printed: 2.8e-17).
fn assert_pinned(got: &Ic<f64>, want: &Ic<f64>, held: [bool; 2], what: &str) {
    if held == [true; 2] {
        assert_eq!(ic_bits(got), ic_bits(want), "{what}");
        return;
    }
    let (g, w) = (ic_words(got), ic_words(want));
    let worst = g
        .iter()
        .zip(&w)
        .map(|(a, b)| (a - b).abs() / b.abs().max(1.0))
        .fold(0.0f64, f64::max);
    println!("assert_pinned: held {held:?}, worst component difference {worst:e} (bound 1e-12)");
    assert!(worst <= 1e-12, "{what}: worst difference {worst:e}");
}

fn ic_words(ic: &Ic<f64>) -> Vec<f64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .copied()
        .collect()
}

fn check_off_centre(variant: OffCentre) {
    use engine::lock::FrozenControls;
    use engine::path::centre_u0;
    let chart = invariant_le();
    let tol = engine::lookup::Tolerances::register(128.0 * f64::EPSILON);
    let lockable = path_shim::lockable(&chart);
    let a = free(&chart, window([0.45, 0.55], 0.25));
    let a = tilt(&a, &chart, sheet(25.0, 0.0, MASS));
    let a = Segment::zoom(&a, 0.5).expect("a zoom").b().clone();
    let [u, v] = at_window(&a, OFF);
    let drawn = shown::decode(&a, &chart, u, v).ic;

    // (1) The clicked state is the drawn one, off its own point.
    assert!(
        Segment::lock_on_chart(&a, &lockable, (OFF[0], OFF[1]), &tol).is_err(),
        "the untilted chart's lock took a pixel the tilt moves"
    );
    let (seg, found) = Segment::lock_on_tilted(&a, &chart, &lockable, (OFF[0], OFF[1]), &tol)
        .expect("a lock off the centre");
    assert_eq!(
        ic_bits(&found.ic),
        ic_bits(&drawn),
        "the clicked state is not the state the view drew"
    );
    let mut view = seg.b().clone();
    let pivot = view.pivot.expect("a pivot record");
    assert!(
        pivot.d0.iter().any(|d| *d != 0.0),
        "the tilt left the pixel its own offsets"
    );
    assert_eq!(bits2(pivot.address), bits2(OFF), "the record's address");
    #[cfg(feature = "controls")]
    if variant == OffCentre::AboutCentre {
        view.pivot = None;
        view.pin = None;
    }

    // (2) The pin holds through tilts and zooms about it.
    let pinned = |v: &View| {
        let [u, w] = at_window(v, OFF);
        shown::decode(v, &chart, u, w).ic
    };
    type Step<'a> = &'a dyn Fn(&View) -> View;
    let steps: [Step; 5] = [
        &|v| tilt(v, &chart, sheet(-30.0, 15.0, MASS)),
        &|v| Segment::zoom(v, 1.25).expect("a zoom").b().clone(),
        &|v| {
            tilt(
                v,
                &chart,
                TiltSpec {
                    tau1: 10.0,
                    tau2: -20.0,
                    map: TiltMap::Lean,
                    x: MASS,
                    y: 0,
                },
            )
        },
        &|v| Segment::zoom(v, -0.6).expect("a zoom").b().clone(),
        &|v| tilt(v, &chart, sheet(60.0, 0.0, MASS)),
    ];
    for (i, step) in steps.iter().enumerate() {
        view = step(&view);
        assert_eq!(
            ic_bits(&pinned(&view)),
            ic_bits(&found.ic),
            "the pinned pixel moved after step {i}"
        );
    }

    // (3) The untilt.
    let before_u0 = centre_u0(&chart);
    let read = |k: u32| chart.frozen().get(k as usize).copied();
    let zero = sheet(0.0, 0.0, MASS);
    let (seg, folded, held) = match variant {
        #[cfg(feature = "controls")]
        OffCentre::NoFold => (
            Segment::curved_tilt(&view, &chart, &zero).expect("a tilt to zero"),
            chart,
            [true; 2],
        ),
        _ => Segment::untilt(&view, &chart, read).expect("an untilt"),
    };
    #[cfg_attr(not(feature = "controls"), allow(unused_mut))]
    let mut un = seg.b().clone();
    #[cfg(feature = "controls")]
    if variant == OffCentre::NoWindow {
        un.sim.chart.window = view.sim.chart.window;
    }
    assert!(un.tilt.expect("a tilt").spec().untilted(), "not untilted");
    let kept = un.pivot.expect("the record is kept");
    assert_eq!(
        bits2(kept.d0),
        bits2([-0.0, -0.0]),
        "d0 is not [-0, -0] after the untilt"
    );
    assert_eq!(
        bits2(kept.address),
        bits2(OFF),
        "the record's address moved"
    );
    let [u, w] = at_window(&un, OFF);
    assert_pinned(
        &shown::decode(&un, &folded, u, w).ic,
        &found.ic,
        held,
        "the pinned pixel moved after the untilt",
    );
    assert_ne!(
        centre_u0(&folded).to_bits(),
        before_u0.to_bits(),
        "the fold left U0 where it was"
    );
    let (again, folded2, _) =
        Segment::untilt(&un, &folded, |k| folded.frozen().get(k as usize).copied())
            .expect("a second untilt");
    assert_eq!(
        (
            bits2(again.b().sim.chart.window.centre),
            centre_u0(&folded2).to_bits()
        ),
        (
            bits2(un.sim.chart.window.centre),
            centre_u0(&folded).to_bits()
        ),
        "a second untilt folded again"
    );

    // (5) A later tilt about the folded view's pivot keeps the pin.
    #[cfg_attr(not(feature = "controls"), allow(unused_mut))]
    let mut later = un.clone();
    #[cfg(feature = "controls")]
    if variant == OffCentre::StaleOffsets {
        later.pivot = Some(engine::path::Pivot {
            d0: pivot.d0,
            ..kept
        });
    }
    let later = tilt(&later, &folded, sheet(20.0, 0.0, MASS));
    let [u, w] = at_window(&later, OFF);
    assert_pinned(
        &shown::decode(&later, &folded, u, w).ic,
        &found.ic,
        held,
        "the pinned pixel moved after a tilt",
    );
    let _ = zero;
}

#[test]
fn curved_pivot_off_centre() {
    check_off_centre(OffCentre::Object);
}

negative_control!(
    curved_pivot_off_centre,
    "a tilt about the window's centre with the off-centre pin",
    expected = "the pinned pixel moved after step",
    check_off_centre(OffCentre::AboutCentre)
);

#[cfg(feature = "controls")]
mod curved_pivot_off_centre_folds_offsets {
    use super::*;

    negative_control!(
        curved_pivot_off_centre,
        "an untilt that only zeroes the angles",
        expected = "d0 is not [-0, -0] after the untilt",
        check_off_centre(OffCentre::NoFold)
    );
}

#[cfg(feature = "controls")]
mod curved_pivot_off_centre_recentres {
    use super::*;

    negative_control!(
        curved_pivot_off_centre,
        "an untilt that folds the slice and leaves the window",
        expected = "the pinned pixel moved after the untilt",
        check_off_centre(OffCentre::NoWindow)
    );
}

#[cfg(feature = "controls")]
mod curved_pivot_off_centre_later_tilt {
    use super::*;

    negative_control!(
        curved_pivot_off_centre,
        "a later tilt that starts from the old d0",
        expected = "the pinned pixel moved after a tilt",
        check_off_centre(OffCentre::StaleOffsets)
    );
}

#[test]
fn curved_pivot_off_centre_released() {
    check_released(OffCentre::Object);
}

negative_control!(
    curved_pivot_off_centre_released,
    "a record cleared by unlock",
    expected = "the centred lock inherits no offset",
    check_released(OffCentre::ClearedOnUnlock)
);

/// An off-centre lock placed and released, then a centred lock: the record outlives the unlock, the centred lock's offsets
/// are the ones the view places the centre pixel at, and its untilt keeps the centre pixel on its state.
fn check_released(variant: OffCentre) {
    use engine::lock::FrozenControls;
    let chart = invariant_le();
    let tol = engine::lookup::Tolerances::register(128.0 * f64::EPSILON);
    let lockable = path_shim::lockable(&chart);
    let a = free(&chart, window([0.45, 0.55], 0.25));
    let a = tilt(&a, &chart, sheet(25.0, 0.0, MASS));
    let (locked, _) = Segment::lock_on_tilted(&a, &chart, &lockable, (OFF[0], OFF[1]), &tol)
        .expect("a lock off the centre");
    // A later tilt about the pin: the centre pixel no longer sits at the offsets the first tilt gave it.
    let turned = tilt(locked.b(), &chart, sheet(-40.0, 10.0, MASS));
    #[cfg_attr(not(feature = "controls"), allow(unused_mut))]
    let mut released = Segment::unlock(&turned).expect("an unlock").b().clone();
    assert_eq!(released.pivot, turned.pivot, "unlock changed the record");
    #[cfg(feature = "controls")]
    if variant == OffCentre::ClearedOnUnlock {
        released.pivot = None;
    }
    let _ = variant;
    let [u, v] = at_window(&released, [0.5, 0.5]);
    let (_, shift) = shown::at(&released, u, v).expect("a tilted view places the pixel");
    let (seg, found) = Segment::lock_on_tilted(&released, &chart, &lockable, (0.5, 0.5), &tol)
        .expect("a centred lock");
    let inherited = seg.b().pivot.expect("a record").d0;
    assert_ne!(inherited, [0.0, 0.0], "the centred lock inherits no offset");
    assert_eq!(
        bits2(inherited),
        bits2([shift.d[0], shift.d[1]]),
        "the centred lock's offsets are not the placed ones"
    );
    let read = |k: u32| chart.frozen().get(k as usize).copied();
    let (un, folded, held) = Segment::untilt(seg.b(), &chart, read).expect("an untilt");
    let [u, w] = at_window(un.b(), [0.5, 0.5]);
    assert_pinned(
        &shown::decode(un.b(), &folded, u, w).ic,
        &found.ic,
        held,
        "the centre pixel moved after the untilt",
    );
}

// ── saved_chart_wide ──────────────────────────────────────────────────────────────────────────────────────────────

fn lean2(tau1: f64, tau2: f64, x: u32, y: u32) -> TiltSpec {
    TiltSpec {
        tau1,
        tau2,
        map: TiltMap::Lean,
        x,
        y,
    }
}

fn lean1(tau1: f64, tau2: f64, x: u32) -> TiltSpec {
    TiltSpec {
        tau1,
        tau2,
        map: TiltMap::Lean,
        x,
        y: x,
    }
}

/// A saved level of `spec` about `centre`, at the latent controls' slider span.
fn level(spec: TiltSpec, centre: [f64; 2]) -> Link {
    Link::saved(&Level {
        tilt: spec,
        centre,
        span: [LATENT_SPAN, LATENT_SPAN],
    })
}

/// The window points of a 9 × 9 grid.
fn points() -> Vec<[f64; 2]> {
    (0..9)
        .flat_map(|j| (0..9).map(move |i| [0.05 + 0.1 * f64::from(i), 0.05 + 0.1 * f64::from(j)]))
        .collect()
}

/// The offset a placement gives the hidden coordinate `k`, zero where it names none.
fn offset(shift: &Shift<f64>, k: u32) -> f64 {
    shift
        .ids
        .iter()
        .zip(&shift.d)
        .filter(|(id, _)| **id == k)
        .map(|(_, d)| *d)
        .sum()
}

/// One Lean two-target level by the test's own trig: the window point `w` about `c` goes to
/// `c + (cos τ₁ Δu, cos τ₂ Δv)` with offsets `span·(sin τ₁ Δu, sin τ₂ Δv)`.
fn lean2_by_hand(tau: [f64; 2], c: [f64; 2], w: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let (t1, t2) = (tau[0].to_radians(), tau[1].to_radians());
    let (du, dv) = (w[0] - c[0], w[1] - c[1]);
    (
        [c[0] + t1.cos() * du, c[1] + t2.cos() * dv],
        [LATENT_SPAN * t1.sin() * du, LATENT_SPAN * t2.sin() * dv],
    )
}

fn check_four(swapped: bool) {
    let (spec1, c1) = (lean2(20.0, -35.0, 6, 7), [0.4, 0.6]);
    let (spec2, c2) = (lean2(15.0, 25.0, 2, 3), [0.3, 0.7]);
    let chain = Chain::new(&[level(spec1, c1), level(spec2, c2)]).expect("four coordinates");
    assert_eq!(chain.len(), 2);
    for w in points() {
        let (p, shift) = chain.place(w[0], w[1]);
        let (inner, off2) = lean2_by_hand([15.0, 25.0], c2, w);
        let (want, off1) = match swapped {
            false => lean2_by_hand([20.0, -35.0], c1, inner),
            true => lean2_by_hand([20.0, -35.0], c2, inner),
        };
        for (got, want) in p.iter().zip(&want) {
            assert!(
                (got - want).abs() < 1e-14,
                "the composed chart point is {got}, not {want}, at {w:?}"
            );
        }
        let wants = [(6, off1[0]), (7, off1[1]), (2, off2[0]), (3, off2[1])];
        for (k, want) in wants {
            let got = offset(&shift, k);
            assert!(
                (got - want).abs() < 1e-14,
                "the composed offset on {k} is {got}, not {want}, at {w:?}"
            );
        }
    }
}

#[test]
fn saved_chart_wide_four_coordinates() {
    check_four(false);
}

negative_control!(
    saved_chart_wide_four_coordinates,
    "the levels about the wrong centre must not place as the composition does",
    expected = "the composed chart point is",
    check_four(true)
);

fn check_shared(beside: bool) {
    let (a, b) = (30.0, 25.0);
    let c = [0.35, 0.6];
    let chain = Chain::new(&[level(sheet(a, 0.0, 6), c), level(sheet(b, 0.0, 6), c)])
        .expect("two tilts into one coordinate");
    let one = Pivoted::new(&sheet(a + b, 0.0, 6), c, c, [-0.0, -0.0], [LATENT_SPAN; 2]);
    for w in points() {
        let (p, shift) = chain.place(w[0], w[1]);
        let want = one.place(w[0], w[1]);
        let mut got_offset = offset(&shift, 6);
        if beside {
            // The later tilt's offset added beside the earlier one's, not through it.
            let du = w[0] - c[0];
            let inner = c[0] + b.to_radians().cos() * du;
            got_offset =
                LATENT_SPAN * (a.to_radians().sin() * (inner - c[0]) + b.to_radians().sin() * du);
        }
        for (g, x) in p.iter().zip(&want.point) {
            assert!((g - x).abs() < 1e-14, "the chart point is {g}, not {x}");
        }
        assert!(
            (got_offset - want.offsets[0]).abs() < 1e-14,
            "the offset is {got_offset}, not the one tilt by the sum of the angles' {}",
            want.offsets[0]
        );
    }
}

#[test]
fn saved_chart_wide_shared_target() {
    check_shared(false);
}

negative_control!(
    saved_chart_wide_shared_target,
    "a later offset added beside the earlier one's must not equal the one tilt by the sum of the angles",
    expected = "the offset is",
    check_shared(true)
);

/// A Lean level, then a Lean level into the same coordinate, against the test's own trig. The window goes through the
/// later level first: `u₁ = c + cos β·du`, offset `span·sin β·du`. The earlier level then takes `u₁`, and the later
/// offset enters it as `R·e_X = (−sin α, 0, cos α)`: the point moves by `−sin α·sin β·du` and the offset on the shared
/// coordinate is `span·(sin α·(u₁ − c) + cos α·sin β·du)`. `outer` is the earlier level's angle the chain is built with.
fn check_lean_then_tilt(outer: f64) {
    let (alpha, beta) = (35.0_f64, 20.0_f64);
    let c = [0.35, 0.6];
    let chain = Chain::new(&[
        level(lean1(outer, 0.0, 6), c),
        level(lean1(beta, 0.0, 6), c),
    ])
    .expect("two Lean levels into one coordinate");
    let (sa, ca) = (alpha.to_radians().sin(), alpha.to_radians().cos());
    let (sb, cb) = (beta.to_radians().sin(), beta.to_radians().cos());
    for w in points() {
        let (p, shift) = chain.place(w[0], w[1]);
        let du = w[0] - c[0];
        let u1 = cb * du;
        let want_u = c[0] + ca * u1 - sa * sb * du;
        let want_off = LATENT_SPAN * (sa * u1 + ca * sb * du);
        assert!(
            (p[0] - want_u).abs() < 1e-14,
            "the chart point is {}, not {want_u}, at {w:?}",
            p[0]
        );
        assert!(
            (p[1] - w[1]).abs() < 1e-14,
            "the second axis moved at {w:?}"
        );
        let got = offset(&shift, 6);
        assert!(
            (got - want_off).abs() < 1e-14,
            "the offset is {got}, not the hand trig's {want_off}, at {w:?}"
        );
    }
}

#[test]
fn saved_chart_wide_lean_then_tilt() {
    check_lean_then_tilt(35.0);
}

negative_control!(
    saved_chart_wide_lean_then_tilt,
    "an earlier level at another angle than the hand trig's must not place as it does",
    expected = "the chart point is",
    check_lean_then_tilt(40.0)
);

/// The weight the placement itself gives: `|m_u × m_v|` of the placed differences, the hidden rows in slider units.
fn placed_weight(chain: &Chain) -> f64 {
    let at = |u: f64, v: f64| {
        let (p, shift) = chain.place(u, v);
        let mut row = vec![p[0], p[1]];
        row.extend(shift.ids.iter().zip(&shift.d).map(|(id, d)| {
            if *id == u32::MAX {
                0.0
            } else {
                d / LATENT_SPAN
            }
        }));
        row
    };
    let (o, du, dv) = (at(0.5, 0.5), at(1.5, 0.5), at(0.5, 1.5));
    let mu: Vec<f64> = du.iter().zip(&o).map(|(a, b)| a - b).collect();
    let mv: Vec<f64> = dv.iter().zip(&o).map(|(a, b)| a - b).collect();
    let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
    (dot(&mu, &mu) * dot(&mv, &mv) - dot(&mu, &mv).powi(2)).sqrt()
}

fn check_weight(near_corner: bool) {
    let c = [0.5, 0.5];
    for spec in [
        lean1(30.0, -40.0, 6),
        sheet(30.0, -40.0, 6),
        lean2(30.0, -40.0, 6, 7),
        lean1(90.0, 90.0, 6),
        lean1(90.0, 0.0, 6),
        lean1(30.0, 180.0, 6),
    ] {
        let chain = Chain::new(&[level(spec, c)]).expect("one level");
        assert_eq!(
            chain.area_weight().to_bits(),
            spec.area_weight().to_bits(),
            "{spec:?}: one level's weight is not the tilt's own"
        );
        assert_eq!(chain.normal_zero(), spec.normal_zero(), "{spec:?}: repeats");
        assert_eq!(chain.strip(), spec.strip(), "{spec:?}: strip");
        assert_eq!(
            chain.system_image(kernel::chart::SystemImage::Bijective),
            spec.system_image(kernel::chart::SystemImage::Bijective),
            "{spec:?}: image"
        );
    }
    let two = Chain::new(&[
        level(lean2(20.0, -35.0, 6, 7), c),
        level(lean2(15.0, 25.0, 2, 3), c),
    ])
    .expect("distinct targets");
    assert!(
        (two.area_weight() - 1.0).abs() < 1e-14,
        "orthonormal levels on distinct targets weigh {}",
        two.area_weight()
    );
    let shared = Chain::new(&[
        level(lean1(30.0, -40.0, 6), c),
        level(sheet(20.0, 0.0, 7), c),
    ])
    .expect("a Lean level then another target");
    let want = placed_weight(&shared);
    assert!(
        (shared.area_weight() - want).abs() < 1e-12,
        "the weight is {}, the placement's own columns give {want}",
        shared.area_weight()
    );
    let overlap = Chain::new(&[
        level(sheet(30.0, 0.0, 6), c),
        level(sheet(25.0, 10.0, 6), c),
    ])
    .expect("one coordinate twice");
    let want = placed_weight(&overlap);
    assert!(
        (overlap.area_weight() - want).abs() < 1e-12,
        "the shared-target weight is {}, the placement's own columns give {want}",
        overlap.area_weight()
    );
    let last = if near_corner { 89.9 } else { 90.0 };
    let corner = Chain::new(&[
        level(sheet(20.0, 0.0, 6), c),
        level(lean1(90.0, last, 7), c),
    ])
    .expect("a corner last");
    assert!(
        corner.ray_degenerate(),
        "the corner chain is not ray-degenerate"
    );
    assert_eq!(corner.area_weight(), 0.0, "the corner chain weighs");
    assert_eq!(
        corner.system_image(kernel::chart::SystemImage::Bijective),
        kernel::chart::SystemImage::RayDegenerate
    );
}

#[test]
fn saved_chart_wide_weight_and_flag() {
    check_weight(false);
}

negative_control!(
    saved_chart_wide_weight_and_flag,
    "a chain a tenth of a degree off Lean's corner must not be ray-degenerate",
    expected = "is not ray-degenerate",
    check_weight(true)
);

fn refused(links: &[Link]) -> Option<&'static str> {
    match Chain::new(links) {
        Err(PathError::Refused(why)) => Some(why),
        _ => None,
    }
}

fn check_refusals(widen: bool) {
    let c = [0.5, 0.5];
    let five = [
        level(lean2(10.0, 10.0, 2, 3), c),
        level(lean2(10.0, 10.0, 4, 5), c),
        level(sheet(10.0, 0.0, if widen { 6 } else { 2 }), c),
    ];
    let why = refused(&five).expect("a fifth coordinate refused");
    assert!(why.contains("more than four"), "{why}");
    let clash = Link {
        span: [3.0, 3.0],
        ..level(sheet(10.0, 0.0, 6), c)
    };
    let why = refused(&[level(sheet(10.0, 0.0, 6), c), clash]).expect("two spans refused");
    assert!(why.contains("slider spans"), "{why}");
    let why = refused(&[
        level(lean1(90.0, 90.0, 6), c),
        level(sheet(10.0, 0.0, 6), c),
    ])
    .expect("a corner level has no frame");
    assert!(why.contains("rank-losing corner"), "{why}");
    let why = refused(&[
        level(lean1(30.0, -40.0, 6), c),
        level(sheet(10.0, 0.0, 6), c),
    ])
    .expect("a skewed level has no frame");
    assert!(why.contains("skewed pair"), "{why}");
    Chain::new(&[
        level(lean1(30.0, -40.0, 6), c),
        level(sheet(10.0, 0.0, 7), c),
    ])
    .expect("another coordinate needs no frame");
    let same = Chain::new(&[
        level(sheet(10.0, 0.0, 6), c),
        level(sheet(20.0, 0.0, 6), c),
        level(sheet(30.0, 0.0, 6), c),
    ])
    .expect("three tilts into one coordinate");
    assert_eq!(same.len(), 3);
}

#[test]
fn saved_chart_wide_refusals() {
    check_refusals(true);
}

negative_control!(
    saved_chart_wide_refusals,
    "a third level on a coordinate already reached is no fifth coordinate",
    expected = "a fifth coordinate refused",
    check_refusals(false)
);

fn check_repeats(turned_first: bool) {
    let c_a = [0.8, 0.2];
    let first_tau2 = if turned_first { 170.0 } else { 180.0 };
    let chain = Chain::new(&[
        level(lean2(30.0, first_tau2, 2, 3), c_a),
        level(lean2(25.0, 0.0, 4, 5), c_a),
    ])
    .expect("two levels");
    assert_eq!(chain.normal_zero(), [false, true], "the chain's repeats");
    let strip = chain.strip().expect("a strip along t");
    assert_eq!(strip.dir, [0.0, 1.0]);
    let turned = Chain::new(&[
        level(lean2(30.0, 40.0, 2, 3), c_a),
        level(lean2(25.0, 35.0, 4, 5), c_a),
    ])
    .expect("two tilted levels");
    assert_eq!(turned.normal_zero(), [false, false], "a fully turned chain");
    assert_eq!(turned.strip(), None);
    // The test's own placement: a is `c_a + cos 30 cos 25 (u − c_a)`, b is `2 c_b − v`, the second level's `τ₂ = 0`
    // and the first's `τ₂ = 180°`.
    let mut kept = 0u64;
    for j in 0..10 {
        let v = (f64::from(j) + 0.5) / 10.0;
        if 2.0 * c_a[1] - v >= 0.0 {
            kept += 10;
        }
    }
    assert_eq!(kept, 40, "the test's own count");
    let sphere = sphere();
    let total = chain.counted_total(&sphere, 10, 10);
    assert_eq!(total, kept, "the counted total");
    assert_eq!(chain.pixel(&sphere, 0.5, 0.05), Pixel::System);
    assert_eq!(chain.pixel(&sphere, 0.5, 0.95), Pixel::Repeat);
    let exp = ShapeSphere {
        map: kernel::chart::ShapeMap::Exponential,
        scale: 1.2,
        ..sphere
    };
    assert_eq!(
        Chain::new(&[])
            .expect("no levels")
            .counted_total(&exp, 17, 13),
        exp.exp_counted_total(17, 13),
        "an untilted chain counts as the chart does"
    );
    assert_eq!(
        chain.system_image(kernel::chart::SystemImage::Bijective),
        kernel::chart::SystemImage::Bijective
    );
}

#[test]
fn saved_chart_wide_repeats() {
    check_repeats(false);
}

negative_control!(
    saved_chart_wide_repeats,
    "a first level turned off the half turn is no repeat, so the chain must not count as one",
    expected = "the chain's repeats",
    check_repeats(true)
);

/// A saved sphere view tilted by `spec`, a Saved view of it still to tilt.
fn saved_view(spec: TiltSpec) -> View {
    saved_sphere_at(Save::Object, spec).1
}

fn check_again(drop_later: bool) {
    let first = sheet(25.0, -40.0, MASS);
    let s1 = saved_view(first);
    let second = lean2(20.0, 10.0, 7, 2);
    let tilted = tilt(&s1, &sphere(), second);
    let seg = Segment::save_view_again(&tilted).expect("save again");
    let words = match &seg.b().map {
        Map::Saved(saved) => saved.to_words(),
        _ => panic!("no saved chart"),
    };
    let read = Saved::from_words(&words).expect("the words read back");
    let Saved::Curved(mut curved) = read else {
        panic!("a curved chart")
    };
    assert_eq!(
        Map::Saved(Box::new(read)),
        seg.b().map,
        "the definition does not read back equal"
    );
    if drop_later {
        curved.again = [None; 2];
    }
    let reopened = View {
        map: Map::Saved(Box::new(Saved::Curved(curved))),
        ..seg.b().clone()
    };
    let (want, got) = (
        Chain::of_view(&tilted).expect("the tilted saved view"),
        Chain::of_view(&reopened).expect("the reopened chart"),
    );
    assert_eq!(want.len(), 2);
    for w in points() {
        let (a, b) = (want.place(w[0], w[1]), got.place(w[0], w[1]));
        assert_eq!(
            format!("{a:?}"),
            format!("{b:?}"),
            "the chart saved again does not reopen bitwise at {w:?}"
        );
    }
    // Then a third level fits and a fourth does not.
    let third = tilt(&reopened, &sphere(), sheet(15.0, 0.0, 3));
    let again = Segment::save_view_again(&third).expect("a third level");
    let full = tilt(again.b(), &sphere(), sheet(5.0, 0.0, 4));
    assert!(
        matches!(Segment::save_view_again(&full), Err(PathError::Refused(_))),
        "a chain past its levels is saved"
    );
}

#[test]
fn saved_chart_wide_saved_again() {
    check_again(false);
}

negative_control!(
    saved_chart_wide_saved_again,
    "a save that drops the later level must not reopen bitwise",
    expected = "does not reopen bitwise",
    check_again(true)
);

fn check_edit(moves_definition: bool) {
    let s1 = saved_view(sheet(25.0, -40.0, MASS));
    let words = |v: &View| match &v.map {
        Map::Saved(saved) => saved.to_words().map(f64::to_bits),
        _ => panic!("a saved chart"),
    };
    let panned = Segment::pan(&s1, 0.1, -0.05).expect("a saved curved chart pans");
    assert_ne!(
        key(&panned.b().sim),
        key(&s1.sim),
        "the pan moved no window"
    );
    let zoomed = Segment::zoom(panned.b(), 0.5).expect("a saved curved chart zooms");
    let mut after = zoomed.b().clone();
    if moves_definition {
        let Map::Saved(saved) = &mut after.map else {
            unreachable!()
        };
        let Saved::Curved(c) = **saved else {
            unreachable!()
        };
        **saved = Saved::Curved(engine::path::saved::Curved {
            centre: [c.centre[0] + 0.1, c.centre[1] - 0.05],
            ..c
        });
    }
    assert_eq!(words(&after), words(&s1), "the edit moved the definition");
    let latent = View::latent(sim(engine::contract::sim_config::Plane {
        z0: [0.0; 8],
        q1: std::array::from_fn(|i| f64::from(u8::from(i == 0))),
        q2: std::array::from_fn(|i| f64::from(u8::from(i == 1))),
    }));
    let oblique = Segment::save_view(&latent).expect("save").b().clone();
    match Segment::pan(&oblique, 0.1, 0.0) {
        Err(PathError::Refused(why)) => assert!(why.contains("definition"), "{why}"),
        other => panic!("a saved oblique chart's pan is {:?}", other.map(|_| ())),
    }
}

#[test]
fn saved_chart_wide_edit() {
    check_edit(false);
}

negative_control!(
    saved_chart_wide_edit,
    "a pan that moves the saved centre must change the definition",
    expected = "the edit moved the definition",
    check_edit(true)
);
