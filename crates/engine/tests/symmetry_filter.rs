//! The symmetry filter's maths (`engine::chart_authoring::symmetry`, design § 10.4).
//!
//! **Criteria, written before the first run.**
//!
//! 1. *Display only* (`symmetry_filter_display_only`). Building the mask of a view changes no byte of the sim key's
//!    serialisation, of a synthetic payload's buffers, and no field of a statistic over the view's flat grid. A chart's
//!    list takes a new entry (a swap written afresh in the test) and the mask is the built-in entry's, bit for bit.
//! 2. *Fixed velocity* (`symmetry_filter_fixed_velocity`). On the spherical shape sphere at equal masses with fixed
//!    `p_ρ = (0.1, 0.1)`, `p_λ = 0`: after signed `C`, the mirror image of a pixel's state differs from it by at least
//!    0.05 in a block coordinate (`Π·p ≠ p`); the full-sphere mask blanks nothing and the legend reads "no duplicates in
//!    this chart". At `p_ρ = (0.1, 0)` the same view blanks exactly the pixels with `t < ½`, and a view holding only
//!    `t ∈ (0, 0.4)` blanks every pixel (the partners are out of the view, in the domain), one holding only `t > 0.6`
//!    blanks none. On the third-body plane at three unequal masses, at rest, and at equal masses with eq. 3's
//!    velocities, a declaration of the three swaps alone blanks nothing.
//! 3. *Mirror pairs* (`mirror_pairs_statistic_*`). On the third-body plane at rest, equal masses, the mirror declared,
//!    over an odd number of rows so the mirror line holds pixels: the default count is every start; the option is off by
//!    default; with it on, `2·paired − on_line = full`; the legend and the sidecar both carry the statement.
//! 4. *Synthetic payload* (`symmetry_mask_synthetic`). A synthetic payload whose rows `j` and `H − 1 − j` carry mirrored
//!    fields, blanked by the mask and filled from the kept half through the declared fields' maps, is the full payload
//!    bitwise: outcome and body fields equal, the signed field flipped.
//! 5. *Region D's area* (`symmetry_region_d_area`). On the lens with the mirror and the three swaps declared, the kept
//!    pixels' area is within `perimeter·diagonal` of `π/6 − √3/8`: D's perimeter `½ + √3/2 + π/3` (the axis `η = 0`, the
//!    axis `ξ = 0`, and the lens's arc), times one pixel's diagonal, since only the pixels the boundary crosses can
//!    be misclassified and each errs by at most its own area, the band being at most one diagonal wide.
//! 6. *A blend* (`symmetry_mask_blend`). On the blend below at `s = 0.5` with the sphere at rest, the mirror declared:
//!    the mask blanks exactly the pixels with `t < ½`, each blank pixel has a kept partner pixel in the view, and the
//!    partner relation is symmetric at the tolerance. When the sphere holds `p_ρ = (0.1, 0.1)`, which breaks the mirror
//!    at both ends, nothing is blanked.
//!
//! 7. *Orbits of more than two* (`mirror_pairs_statistic_orbits`). On region D's lens with the mirror and the three swaps,
//!    over the half `ξ < 0`, the paired count is one start per orbit: `(n + m) / 2` for `n` counted pixels of which `m`
//!    are on `η = 0`, since each orbit there is a mirror pair or a pixel on the line.
//! 8. *The poles* (`symmetry_mask_poles`). On the rest-velocity sphere at `p_ρ = (0.1, 0)`, a view of the pixel rows
//!    within `t < 0.002` of a pole blanks every pixel: the partner is found at any resolution, not only below a few
//!    hundred rows.
//!
//! The partner tolerance is `64·ε` in the block metric (the register's `ε_phys`), two chart points nearer than `1e-9`
//! are one point; on a blend, `256·ε`, twice the lock's tolerance `place` holds its point to, since the check adds the
//! decode's own rounding. The blend of criterion 6 is the spherical shape sphere over its whole square to the same chart
//! over the band `t ∈ [¼, ¾]` (the one registry chart under two windows, both symmetric about `t = ½`), so the
//! mirror's partner of the address `(s, t)` is `(s, 1 − t)`.

use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::chart_authoring::symmetry::{
    count, greatest, orbit, partners, relation_symmetric, swap_01, swap_02, swap_12, BlendFrame,
    Declaration, Fields, Frame, Mask, Restore, ShapeSphereFrame, StatisticOption, Symmetry,
    ThirdBodyFrame, Tolerances, View, MIRROR, PAIRED_STATEMENT,
};
use engine::contract::sim_config::Plane;
use engine::statistic::{fraction, FlatGrid, Sample, Weighting};
use engine::synthetic::{row, Synthetic};
use kernel::canon;
use kernel::chart::shape_sphere::ShapeMap;
use kernel::chart::third_body::ThirdBody;
use kernel::chart::ShapeSphere;
use kernel::decode::Ic;
use kernel::encode::place::blocks;
use kernel::generated::links::LinkParams;
use validation::negative_control;

const EPS: f64 = f64::EPSILON;

fn tol() -> Tolerances {
    Tolerances {
        partner: ledger::constants::EPS_PHYS.number() * EPS,
        distinct: 1e-9,
    }
}

fn third_body(m: [f64; 3], q: [f64; 4]) -> ThirdBody<f64> {
    ThirdBody {
        m,
        q,
        centre: [0.0, 0.0],
        half: [0.5, 3f64.sqrt() / 2.0],
    }
}

fn equal_rest() -> ThirdBody<f64> {
    let t = 1.0 / 3.0;
    third_body([t, t, t], [0.0; 4])
}

/// The logit that the default momentum link inverts: `q = q_max·(2σ(z) − 1)`.
fn z_of(p: f64) -> f64 {
    let x = p / LinkParams::<f64>::DEFAULT.q_max;
    if x == 0.0 {
        0.0
    } else {
        ((1.0 + x) / (1.0 - x)).ln()
    }
}

fn sphere(p_rho: [f64; 2], p_lambda: [f64; 2]) -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0, 0.0],
        z_mom: [
            z_of(p_rho[0]),
            z_of(p_rho[1]),
            z_of(p_lambda[0]),
            z_of(p_lambda[1]),
        ],
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 1. Display only.

/// The sim key's bytes, a synthetic payload's buffers and a statistic over the view's grid.
fn observed(view: &View) -> (Vec<u8>, Vec<Vec<u8>>, String) {
    let plane = Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    };
    let key = serde_json::to_vec(&crate::path_shim::sim_of(&plane)).expect("the key serialises");
    let payload = Synthetic::flat(row(16).expect("a row"), 0).bytes();
    let buffers = vec![
        payload.simstate,
        payload.word,
        payload.ic,
        payload.quad,
        payload.quad_frame,
        payload.chart_forbidden,
    ];
    let grid = FlatGrid {
        width: view.width,
        height: view.height,
    };
    let samples: Vec<Sample> = grid
        .centres()
        .enumerate()
        .map(|(k, (u, v))| Sample {
            u,
            v,
            counted: true,
            inside: k % 3 == 0,
        })
        .collect();
    let share = fraction(grid, &samples, Weighting::PerPixel).expect("a flat grid");
    (key, buffers, format!("{share:?}"))
}

fn run_display_only(feed_statistic: bool) {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let view = View::unit(12, 14);
    let before = observed(&view);
    let mask = Mask::build(&frame, &Declaration::third_body(&frame.chart), view, &tol());
    assert!(
        mask.blanked() > 0,
        "the filter blanks nothing: the test would not see a change"
    );
    let mut after = observed(&view);
    if feed_statistic {
        let grid = FlatGrid {
            width: view.width,
            height: view.height,
        };
        let samples: Vec<Sample> = grid
            .centres()
            .enumerate()
            .map(|(k, (u, v))| Sample {
                u,
                v,
                counted: !mask.blank[k],
                inside: k % 3 == 0,
            })
            .collect();
        after.2 = format!(
            "{:?}",
            fraction(grid, &samples, Weighting::PerPixel).expect("a flat grid")
        );
    }
    assert_eq!(before.0, after.0, "the sim key changed");
    assert_eq!(before.1, after.1, "the payload changed");
    assert_eq!(before.2, after.2, "the statistic changed");
}

#[test]
fn symmetry_filter_display_only() {
    run_display_only(false);
}

negative_control!(
    symmetry_filter_display_only,
    "a filter whose mask is read into the statistic changes the statistic",
    expected = "the statistic changed",
    run_display_only(true)
);

/// A swap of bodies 0 and 1 written in the test: a new list entry, with the filter unchanged.
fn new_swap_01() -> Symmetry {
    fn image(ic: &Ic<f64>) -> Ic<f64> {
        let mut out = *ic;
        out.m.swap(0, 1);
        out.r.swap(0, 1);
        out.p.swap(0, 1);
        out
    }
    Symmetry {
        name: "a new swap 0-1",
        image,
        fields: |f| f,
    }
}

fn run_new_entry(entry: Symmetry) {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let view = View::unit(12, 12);
    let built_in = Mask::build(&frame, &Declaration(vec![swap_01()]), view, &tol());
    let added = Mask::build(&frame, &Declaration(vec![entry]), view, &tol());
    assert!(built_in.blanked() > 0, "the built-in swap blanks nothing");
    assert_eq!(
        built_in.blank, added.blank,
        "the new entry's mask is not the built-in's"
    );
}

#[test]
fn symmetry_filter_display_only_new_entry() {
    run_new_entry(new_swap_01());
}

negative_control!(
    symmetry_filter_display_only_new_entry,
    "an entry that is the identity image is every pixel's own partner and blanks nothing",
    expected = "the new entry's mask is not the built-in's",
    run_new_entry(Symmetry {
        name: "identity",
        image: |ic| *ic,
        fields: |f| f,
    })
);

// ---------------------------------------------------------------------------------------------------------------------
// 2. Fixed velocity.

fn t_of(k: usize, view: &View) -> f64 {
    view.centre(k)[1]
}

/// The mirror image of a canonical state, taken through signed `C` again.
fn mirrored_blocks(ic: &Ic<f64>) -> [f64; 9] {
    let c = canon::canonicalise(ic).ic;
    let image = canon::canonicalise(&(MIRROR.image)(&c)).ic;
    blocks(&image)
}

/// What a blanking rule is: a pixel's blank flag, for a view, on the sphere.
type Rule<'a> = &'a dyn Fn(&ShapeSphere<f64>, &View) -> Vec<bool>;

fn filter_rule(chart: &ShapeSphere<f64>, view: &View) -> Vec<bool> {
    Mask::build(
        &ShapeSphereFrame(*chart),
        &Declaration::shape_sphere(),
        *view,
        &tol(),
    )
    .blank
}

/// The map's `(θ, π − φ)` alone: blanks the lower half, whatever the velocities.
#[cfg(feature = "controls")]
fn map_alone_rule(_: &ShapeSphere<f64>, view: &View) -> Vec<bool> {
    (0..view.width * view.height)
        .map(|k| t_of(k, view) > 0.5)
        .collect()
}

fn run_fixed_velocity(rule: Rule<'_>) {
    let broken = sphere([0.1, 0.1], [0.0, 0.0]);
    let view = View::unit(16, 16);

    // `Π·p ≠ p` after signed C first.
    let frame = ShapeSphereFrame(broken);
    let state = frame.decode([0.3, 0.8]).expect("a state");
    let a = blocks(&canon::canonicalise(&state).ic);
    let b = mirrored_blocks(&state);
    let apart = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max);
    assert!(
        apart >= 0.05,
        "the mirror image of the held momentum is its own: {apart}"
    );

    let blank = rule(&broken, &view);
    assert!(
        !blank.iter().any(|b| *b),
        "the filter blanked {} pixels where the held velocities break the mirror",
        blank.iter().filter(|b| **b).count()
    );
    let mask = Mask::build(&frame, &Declaration::shape_sphere(), view, &tol());
    assert_eq!(mask.legend(), "no duplicates in this chart");
}

#[test]
fn symmetry_filter_fixed_velocity() {
    run_fixed_velocity(&filter_rule);
}

negative_control!(
    symmetry_filter_fixed_velocity,
    "blanking by the map's (θ, π − φ) alone, with no partner check, blanks a chart whose velocities break the mirror",
    expected = "where the held velocities break the mirror",
    run_fixed_velocity(&map_alone_rule)
);

fn run_fixed_velocity_holds(rule: Rule<'_>) {
    let own_mirror = sphere([0.1, 0.0], [0.0, 0.0]);
    let full = View::unit(16, 16);
    let blank = rule(&own_mirror, &full);
    for (k, b) in blank.iter().enumerate() {
        assert_eq!(
            *b,
            t_of(k, &full) < 0.5,
            "pixel {k}: the mirror holds at p_ρ = (0.1, 0)"
        );
    }
    // The partner is out of the view and in the domain: still blank. And a view that holds only the kept half, none.
    let lower = View {
        y: [0.0, 0.4],
        ..full
    };
    let upper = View {
        y: [0.6, 1.0],
        ..full
    };
    assert!(
        rule(&own_mirror, &lower).iter().all(|b| *b),
        "a partner out of the view must still blank"
    );
    assert!(
        rule(&own_mirror, &upper).iter().all(|b| !*b),
        "the kept half blanked"
    );
}

#[test]
fn symmetry_filter_fixed_velocity_holds() {
    run_fixed_velocity_holds(&filter_rule);
}

negative_control!(
    symmetry_filter_fixed_velocity_holds,
    "a rule that blanks only where the partner is in the view fails the out-of-view case",
    expected = "a partner out of the view must still blank",
    run_fixed_velocity_holds(&|chart, view| {
        // Blank where the partner pixel is itself inside the view.
        let f = filter_rule(chart, view);
        let full = View::unit(view.width, view.height);
        f.iter()
            .enumerate()
            .map(|(k, b)| {
                *b && full
                    .pixel_of([view.centre(k)[0], 1.0 - view.centre(k)[1]])
                    .is_some_and(|_| {
                        let u = [view.centre(k)[0], 1.0 - view.centre(k)[1]];
                        view.pixel_of(u).is_some()
                    })
            })
            .collect()
    })
);

fn swaps_blank(chart: ThirdBody<f64>) -> usize {
    let frame = ThirdBodyFrame { chart, lens: false };
    let decl = Declaration(vec![swap_01(), swap_02(), swap_12()]);
    Mask::build(&frame, &decl, View::unit(14, 14), &tol()).blanked()
}

fn run_swaps_need_equal_rest(equal_masses_rest: bool) {
    assert_eq!(
        swaps_blank(third_body([0.2, 0.3, 0.5], [0.0; 4])),
        0,
        "a swap blanked at unequal masses"
    );
    let eq3 = RegionD::equal(Velocities::Eq3).chart();
    assert_eq!(
        swaps_blank(eq3),
        0,
        "a swap blanked at eq. 3's near-rest start"
    );
    if equal_masses_rest {
        assert_eq!(
            swaps_blank(equal_rest()),
            0,
            "a swap blanked at equal masses and exact rest"
        );
    }
}

#[test]
fn symmetry_filter_fixed_velocity_swaps() {
    run_swaps_need_equal_rest(false);
}

negative_control!(
    symmetry_filter_fixed_velocity_swaps,
    "at equal masses and exact rest the swaps do blank, so the same assertion fails there",
    expected = "a swap blanked at equal masses and exact rest",
    run_swaps_need_equal_rest(true)
);

// ---------------------------------------------------------------------------------------------------------------------
// 3. Mirror pairs counted once.

const ODD_ROWS: usize = 21;

fn mirror_mask() -> Mask {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    Mask::build(
        &frame,
        &Declaration(vec![MIRROR]),
        View::unit(12, ODD_ROWS),
        &tol(),
    )
}

fn on_line(mask: &Mask) -> u64 {
    (0..mask.blank.len())
        .filter(|k| (mask.view.centre(*k)[1] - 0.5).abs() < 1e-9)
        .count() as u64
}

fn run_default_counts_every_start(default: StatisticOption) {
    let mask = mirror_mask();
    let all = vec![true; mask.blank.len()];
    assert_eq!(
        count(&mask, &all, default),
        all.len() as u64,
        "the default count is not every start"
    );
    assert!(
        !StatisticOption::default().paired || default.paired,
        "the option is on by default"
    );
}

#[test]
fn mirror_pairs_statistic_default() {
    run_default_counts_every_start(StatisticOption::default());
    assert!(
        !StatisticOption::default().paired,
        "the option is on by default"
    );
}

negative_control!(
    mirror_pairs_statistic_default,
    "an option on by default counts pairs once and so not every start",
    expected = "the default count is not every start",
    run_default_counts_every_start(StatisticOption { paired: true })
);

fn run_paired(drop_a_start: bool) {
    let mut mask = mirror_mask();
    if drop_a_start {
        // A self-partner on the mirror line, given a partner that is not its image: a start dropped from the count.
        let k = (0..mask.blank.len())
            .find(|k| (mask.view.centre(*k)[1] - 0.5).abs() < 1e-9)
            .expect("a line pixel");
        // Listed as an orbit member of the last pixel, which is greater: the count drops the start though no pixel
        // shows it twice.
        let last = mask.blank.len() - 1;
        mask.orbit[k].push((last, mask.view.centre(last)));
    }
    let all = vec![true; mask.blank.len()];
    let full = count(&mask, &all, StatisticOption::default());
    let paired = count(&mask, &all, StatisticOption { paired: true });
    let line = on_line(&mask);
    assert!(line > 0, "no pixel is on the mirror line");
    assert_eq!(
        2 * paired - line,
        full,
        "the paired count is not half the full count up to the mirror line"
    );
}

#[test]
fn mirror_pairs_statistic_paired() {
    run_paired(false);
}

negative_control!(
    mirror_pairs_statistic_paired,
    "a paired count that drops a start of the computed chart is not half the full count",
    expected = "the paired count is not half the full count",
    run_paired(true)
);

fn run_sidecar(strip: bool) {
    let on = StatisticOption { paired: true };
    let mut sidecar = on.sidecar();
    let mut legend = on.legend();
    if strip {
        sidecar = sidecar.replace(PAIRED_STATEMENT, "");
    }
    assert!(
        sidecar.contains(PAIRED_STATEMENT),
        "the sidecar does not say the pairs are counted once"
    );
    legend = legend.trim().to_owned();
    assert!(
        legend.contains(PAIRED_STATEMENT),
        "the legend does not say the pairs are counted once"
    );
}

#[test]
fn mirror_pairs_statistic_sidecar() {
    run_sidecar(false);
}

negative_control!(
    mirror_pairs_statistic_sidecar,
    "a sidecar without the statement fails",
    expected = "the sidecar does not say",
    run_sidecar(true)
);

// ---------------------------------------------------------------------------------------------------------------------
// 4. Synthetic payload.

const W: usize = 16;
const H: usize = 16;

/// A payload whose pixel `(i, j)` and its mirror row `(i, H − 1 − j)` carry mirrored fields.
fn payload() -> Vec<Fields> {
    let mut f = vec![
        Fields {
            outcome: 0,
            body: 0,
            signed: 0.0
        };
        W * H
    ];
    for j in 0..H / 2 {
        for i in 0..W {
            let base = Fields {
                outcome: (7 * i + 13 * j) as u32 % 5,
                body: ((i + j) % 3) as u8,
                signed: 0.25 + (i * H + j) as f64,
            };
            f[j * W + i] = base;
            f[(H - 1 - j) * W + i] = Fields {
                signed: -base.signed,
                ..base
            };
        }
    }
    f
}

fn run_synthetic(declaration: &Declaration, shift_a_row: bool) {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let mut mask = Mask::build(&frame, &Declaration(vec![MIRROR]), View::unit(W, H), &tol());
    if shift_a_row {
        mask.blank.rotate_left(W);
        mask.restore.rotate_left(W);
    }
    let full = payload();
    let mut filtered: Vec<Fields> = full
        .iter()
        .zip(&mask.blank)
        .map(|(f, b)| {
            if *b {
                Fields {
                    outcome: u32::MAX,
                    body: u8::MAX,
                    signed: f64::NAN,
                }
            } else {
                *f
            }
        })
        .collect();
    mask.fill(declaration, &mut filtered);
    for (k, (a, b)) in filtered.iter().zip(&full).enumerate() {
        let same =
            a.outcome == b.outcome && a.body == b.body && a.signed.to_bits() == b.signed.to_bits();
        assert!(same, "pixel {k}: the filtered chart plus its mirror is not the full chart: {a:?} against {b:?}");
    }
}

#[test]
fn symmetry_mask_synthetic() {
    run_synthetic(&Declaration(vec![MIRROR]), false);
}

negative_control!(
    symmetry_mask_synthetic,
    "a mirror whose signed field is not flipped does not restore the full chart",
    expected = "is not the full chart",
    run_synthetic(
        &Declaration(vec![Symmetry {
            fields: |f| f,
            ..MIRROR
        }]),
        false
    )
);

#[test]
fn symmetry_mask_synthetic_canonical_row() {
    run_synthetic(&Declaration(vec![MIRROR]), false);
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let mask = Mask::build(&frame, &Declaration(vec![MIRROR]), View::unit(W, H), &tol());
    // The kept half is the rows of the greatest `v`, the last half of the rows: the half `η ≥ 0`.
    for k in 0..W * H {
        assert_eq!(
            mask.blank[k],
            k / W < H / 2,
            "pixel {k}: the canonical half is not the last rows"
        );
    }
}

negative_control!(
    symmetry_mask_synthetic_canonical_row,
    "a canonical side off by one row does not restore the full chart",
    expected = "is not the full chart",
    run_synthetic(&Declaration(vec![MIRROR]), true)
);

// ---------------------------------------------------------------------------------------------------------------------
// 5. Region D's area.

fn kept_area(decl: &Declaration, width: usize) -> (f64, f64) {
    let chart = RegionD::equal(Velocities::Rest).chart();
    let frame = ThirdBodyFrame { chart, lens: true };
    let height = (width as f64 * 3f64.sqrt()).round() as usize;
    let view = View::unit(width, height);
    let mask = Mask::build(&frame, decl, view, &tol());
    let (dx, dy) = (1.0 / width as f64, 3f64.sqrt() / height as f64);
    let kept = (0..width * height)
        .filter(|k| frame.in_domain(view.centre(*k)) && !mask.blank[*k])
        .count();
    (kept as f64 * dx * dy, dx.hypot(dy))
}

fn run_region_d(decl: &Declaration) {
    let chart = RegionD::equal(Velocities::Rest).chart();
    assert_eq!(
        Declaration::third_body(&chart).0.len(),
        4,
        "the equal-mass rest declaration is not the mirror and three swaps"
    );
    let (area, diagonal) = kept_area(decl, 64);
    let want = core::f64::consts::PI / 6.0 - 3f64.sqrt() / 8.0;
    let perimeter = 0.5 + 3f64.sqrt() / 2.0 + core::f64::consts::PI / 3.0;
    let bound = perimeter * diagonal;
    eprintln!("region D: kept area {area:.6}, D {want:.6}, bound {bound:.6}");
    assert!(
        (area - want).abs() <= bound,
        "the kept area {area} is outside the pixel bound {bound} of {want}"
    );
}

/// Every kept pixel of the lens, outside a one-pixel band, has `ξ ≥ 0` and `η ≥ 0`: the kept quarter is D itself, not
/// its reflection. `reflected` reads each kept pixel at the opposite chart point, which is the ascending order's kept set.
fn run_lens_quadrant(reflected: bool) {
    let chart = RegionD::equal(Velocities::Rest).chart();
    let frame = ThirdBodyFrame { chart, lens: true };
    let (width, height) = (64, (64.0 * 3f64.sqrt()).round() as usize);
    let view = View::unit(width, height);
    let mask = Mask::build(&frame, &Declaration::third_body(&chart), view, &tol());
    let band = (1.0 / width as f64).hypot(3f64.sqrt() / height as f64);
    let mut kept = 0;
    for k in 0..width * height {
        let u = view.centre(k);
        if mask.blank[k] || !frame.in_domain(u) {
            continue;
        }
        kept += 1;
        let at = if reflected {
            [1.0 - u[0], 1.0 - u[1]]
        } else {
            u
        };
        let [xi, eta] = chart.point::<f64>(at[0], at[1]);
        assert!(
            xi >= -band && eta >= -band,
            "pixel {k}: kept at (xi, eta) = ({xi}, {eta}), outside D"
        );
    }
    assert!(kept > 0, "nothing is kept");
}

#[test]
fn symmetry_region_d_quadrant() {
    run_lens_quadrant(false);
}

negative_control!(
    symmetry_region_d_quadrant,
    "the ascending order keeps D's reflection, whose pixels have xi, eta below zero",
    expected = "outside D",
    run_lens_quadrant(true)
);

#[test]
fn symmetry_region_d_area() {
    run_region_d(&Declaration::third_body(
        &RegionD::equal(Velocities::Rest).chart(),
    ));
}

negative_control!(
    symmetry_region_d_area,
    "with the swap of bodies 0 and 1 undeclared the filter keeps the half lens, not D",
    expected = "outside the pixel bound",
    run_region_d(&Declaration(vec![MIRROR, swap_02(), swap_12()]))
);

// ---------------------------------------------------------------------------------------------------------------------
// The relations: the partner check is symmetric, the orbit's greatest member is the kept one, no pair loses both members.

/// A frame whose inverse answers only from the upper half: a partner is found one way and not back.
#[cfg(feature = "controls")]
struct UpperOnly(ThirdBodyFrame);

#[cfg(feature = "controls")]
impl Frame for UpperOnly {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        self.0.decode(u)
    }
    fn locate(&self, state: &Ic<f64>, near: [f64; 2]) -> Vec<[f64; 2]> {
        if near[1] < 0.5 {
            return Vec::new();
        }
        self.0.locate(state, near)
    }
    fn in_domain(&self, u: [f64; 2]) -> bool {
        self.0.in_domain(u)
    }
}

fn run_relation<F: Frame>(frame: &F, chart: &ThirdBody<f64>) {
    let view = View::unit(24, 42);
    let decl = Declaration::third_body(chart);
    for k in 0..view.width * view.height {
        let u = view.centre(k);
        if !frame.in_domain(u) {
            continue;
        }
        for g in &decl.0 {
            assert!(
                relation_symmetric(frame, g, u, &tol()),
                "the partner relation of {} is not symmetric at {u:?}",
                g.name
            );
        }
        let members = orbit(frame, &decl, u, &tol(), 64);
        let points: Vec<[f64; 2]> = members.iter().map(|m| m.0).collect();
        let kept = points[greatest(&points, &tol())];
        let mut reversed = points.clone();
        reversed.reverse();
        assert_eq!(
            kept,
            reversed[greatest(&reversed, &tol())],
            "pixel {k}: the kept member depends on the order found"
        );
    }
}

#[test]
fn symmetry_filter_relation() {
    let chart = RegionD::equal(Velocities::Rest).chart();
    run_relation(&ThirdBodyFrame { chart, lens: true }, &chart);
}

negative_control!(
    symmetry_filter_relation,
    "an inverse that answers from one half only gives a partner relation that is not symmetric",
    expected = "is not symmetric",
    {
        let chart = RegionD::equal(Velocities::Rest).chart();
        run_relation(&UpperOnly(ThirdBodyFrame { chart, lens: true }), &chart)
    }
);

fn run_pairs_once(naive: bool) {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let view = View::unit(8, 10);
    let decl = Declaration(vec![MIRROR]);
    let mask = Mask::build(&frame, &decl, view, &tol());
    let blank: Vec<bool> = (0..view.width * view.height)
        .map(|k| {
            if naive {
                // Blank wherever a partner is shown, with no order: both members of a pair go.
                let others = partners(&frame, &MIRROR, view.centre(k), &tol());
                others.iter().any(|v| !tol_same(*v, view.centre(k)))
            } else {
                mask.blank[k]
            }
        })
        .collect();
    for k in 0..blank.len() {
        let u = view.centre(k);
        for v in partners(&frame, &MIRROR, u, &tol()) {
            let j = view.pixel_of(v).expect("the partner is in the view");
            assert!(
                !(blank[k] && blank[j]),
                "pixels {k} and {j}: a pair with both members blanked"
            );
        }
    }
}

fn tol_same(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) <= tol().distinct
}

#[test]
fn symmetry_filter_pairs_once() {
    run_pairs_once(false);
}

negative_control!(
    symmetry_filter_pairs_once,
    "a rule that blanks wherever a partner is shown, with no order, blanks both members",
    expected = "a pair with both members blanked",
    run_pairs_once(true)
);

// ---------------------------------------------------------------------------------------------------------------------
// 6. A blend of two mirror-declaring charts.

use engine::contract::sim_config::Window;
use engine::path::blend::{Blend, ChartLeaves};
use engine::path::{BlendPath, View as PathView};
use kernel::chart::lock_solve::{Damping, Spec};
use kernel::encode::place::{Reading, Settings};
use kernel::generated::links::Defaults;

fn place_settings() -> Settings {
    Settings {
        solve: Spec::new(
            64,
            32.0 * EPS,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: 128.0 * EPS,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

fn run_blend(chart: ShapeSphere<f64>, expect_blank: bool) {
    let plane = Plane {
        z0: [0.0; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    };
    let mut full = crate::path_shim::sim_of(&plane);
    full.chart.window = Window::SQUARE;
    let mut band = full.clone();
    band.chart.window = Window {
        centre: [0.5, 0.5],
        half: [0.5, 0.25],
    };
    let a = PathView::kernel(&chart, full).expect("a registry chart");
    let b = PathView::kernel(&chart, band).expect("a registry chart");
    let blend = Blend::new(a, b, BlendPath::BlockLine, 0.5).expect("a blend");
    let leaves = ChartLeaves::<_, Defaults>::new(chart).expect("a registry chart");
    let frame = BlendFrame {
        blend: &blend,
        leaves: &leaves,
        ends: (&chart, &chart),
        step: 1e-6,
        settings: place_settings(),
    };
    let tolerances = Tolerances {
        partner: 256.0 * EPS,
        distinct: 1e-9,
    };
    let view = View::unit(6, 8);
    let decl = Declaration::shape_sphere();
    let mask = Mask::build(&frame, &decl, view, &tolerances);
    let blanked = mask.blanked();
    if expect_blank {
        for k in 0..view.width * view.height {
            assert_eq!(
                mask.blank[k],
                view.centre(k)[1] < 0.5,
                "pixel {k}: the blend's mask is not the half t < 1/2"
            );
            assert_eq!(
                mask.restore[k].is_some(),
                mask.blank[k],
                "pixel {k}: a blank pixel has no kept partner in the view"
            );
            assert!(
                relation_symmetric(&frame, &MIRROR, view.centre(k), &tolerances),
                "pixel {k}: the partner relation is not symmetric"
            );
        }
        assert_eq!(blanked, view.width * view.height / 2);
    } else {
        assert_eq!(
            blanked, 0,
            "the blend that breaks the mirror blanked {blanked} pixels"
        );
    }
}

#[test]
fn symmetry_mask_blend() {
    run_blend(sphere([0.0; 2], [0.0; 2]), true);
}

negative_control!(
    symmetry_mask_blend,
    "a blend that breaks the mirror, read as if the mirror held, blanks nothing and fails the blanking check",
    expected = "the blend's mask is not the half",
    run_blend(sphere([0.1, 0.1], [0.0, 0.0]), true)
);

#[test]
fn symmetry_mask_blend_broken() {
    run_blend(sphere([0.1, 0.1], [0.0, 0.0]), false);
}

negative_control!(
    symmetry_mask_blend_broken,
    "a blend that keeps the mirror blanks, so the 'blanks nothing' check fails on it",
    expected = "the blend that breaks the mirror blanked",
    run_blend(sphere([0.0; 2], [0.0; 2]), false)
);

// ---------------------------------------------------------------------------------------------------------------------
// The representative does not depend on the order the orbit was found in.

/// Three points each within `distinct` of the next in row, but the first and last a row apart: a pairwise tolerant
/// order cycles on them (A after B and B after C by column, C after A by row).
const CHAIN: [[f64; 2]; 3] = [[0.75, 0.25], [0.5, 0.34375], [0.25, 0.4375]];

fn run_permutations(pairwise: bool) {
    let tolerances = Tolerances {
        partner: 0.0,
        distinct: 0.125,
    };
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let kept: Vec<[f64; 2]> = orders
        .iter()
        .map(|o| {
            let points = o.map(|i| CHAIN[i]);
            if pairwise {
                // The fold over a pairwise tolerant `precedes`: keeps whichever point the fold meets last.
                let before = |a: [f64; 2], b: [f64; 2]| {
                    let far = (a[1] - b[1]).abs() > tolerances.distinct;
                    if far {
                        a[1] > b[1]
                    } else {
                        a[0] > b[0]
                    }
                };
                points
                    .iter()
                    .fold(points[0], |a, m| if before(*m, a) { *m } else { a })
            } else {
                points[greatest(&points, &tolerances)]
            }
        })
        .collect();
    assert!(
        kept.iter().all(|k| *k == kept[0]),
        "the kept member depends on the order the orbit was found in: {kept:?}"
    );
}

#[test]
fn symmetry_filter_representative_order() {
    run_permutations(false);
}

negative_control!(
    symmetry_filter_representative_order,
    "a pairwise tolerant order keeps a different point for different discovery orders",
    expected = "depends on the order the orbit was found in",
    run_permutations(true)
);

// ---------------------------------------------------------------------------------------------------------------------
// The paired statistic on a view that shows only the blank half, and the restore of a two-symmetry chain.

/// A start counted once each: every pixel of a view showing only the blank half is counted, since its kept partner is
/// outside the view. `dropped` is the rule that drops every blank pixel.
fn run_half_view(dropped: bool) {
    let frame = ThirdBodyFrame {
        chart: equal_rest(),
        lens: false,
    };
    let view = View {
        x: [0.0, 1.0],
        y: [0.0, 0.5],
        width: W,
        height: H / 2,
    };
    let mut mask = Mask::build(&frame, &Declaration(vec![MIRROR]), view, &tol());
    assert_eq!(mask.blanked(), W * H / 2, "the half view is not all blank");
    if dropped {
        // Each start listed as the orbit member of its right neighbour: pairs that are not images.
        for k in (0..W * H / 2).step_by(2) {
            let (a, b) = (mask.view.centre(k), mask.view.centre(k + 1));
            mask.orbit[k].push((k + 1, b));
            mask.orbit[k + 1].push((k, a));
        }
    }
    let all = vec![true; W * H / 2];
    let paired = count(&mask, &all, StatisticOption { paired: true });
    assert_eq!(
        paired,
        count(&mask, &all, StatisticOption::default()),
        "the paired count of the half view drops starts whose partner is not shown"
    );
}

#[test]
fn mirror_pairs_statistic_half_view() {
    run_half_view(false);
}

negative_control!(
    mirror_pairs_statistic_half_view,
    "starts listed as each other's orbit members are counted once, not each",
    expected = "drops starts whose partner is not shown",
    run_half_view(true)
);

fn run_chain(chain: Vec<usize>) {
    let decl = Declaration(vec![swap_01(), swap_12()]);
    let mask = Mask {
        view: View::unit(2, 1),
        blank: vec![false, true],
        restore: vec![None, Some(Restore { from: 0, chain })],
        declared: vec!["0<->1", "1<->2"],
        orbit: vec![Vec::new(); 2],
        tolerances: tol(),
    };
    let mut fields = vec![
        Fields {
            outcome: 0,
            body: 0,
            signed: 1.0,
        };
        2
    ];
    mask.fill(&decl, &mut fields);
    // From the kept member the way back is the chain reversed: swap 1<->2 (body 0 stays), then swap 0<->1 (body 1).
    assert_eq!(fields[1].body, 1, "the chain is not restored in reverse");
}

#[test]
fn symmetry_filter_chain_reversal() {
    run_chain(vec![0, 1]);
}

negative_control!(
    symmetry_filter_chain_reversal,
    "a chain given in the forward order restores a different body",
    expected = "the chain is not restored in reverse",
    run_chain(vec![1, 0])
);

// ---------------------------------------------------------------------------------------------------------------------
// Equal columns in one row: the pick does not depend on the input order.

/// Two points tie on the greatest `u` and sit in one row by the chain, a row's tolerance apart in raw `v`.
const TIED: [[f64; 2]; 3] = [[0.75, 0.25], [0.25, 0.34375], [0.75, 0.4375]];

fn run_tied_columns(tie_break: bool) {
    let tolerances = Tolerances {
        partner: 0.0,
        distinct: 0.125,
    };
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let kept: Vec<[f64; 2]> = orders
        .iter()
        .map(|o| {
            let points = o.map(|i| TIED[i]);
            if tie_break {
                points[greatest(&points, &tolerances)]
            } else {
                // The same row and column order with the first of equals kept: the input order decides.
                let best = points
                    .iter()
                    .fold(points[0], |a, m| if m[0] > a[0] { *m } else { a });
                best
            }
        })
        .collect();
    assert!(
        kept.iter().all(|k| *k == kept[0]),
        "equal columns: the kept member depends on the input order: {kept:?}"
    );
}

#[test]
fn symmetry_filter_tied_columns() {
    run_tied_columns(true);
}

negative_control!(
    symmetry_filter_tied_columns,
    "keeping the first of equal columns depends on the input order",
    expected = "depends on the input order",
    run_tied_columns(false)
);

// ---------------------------------------------------------------------------------------------------------------------
// The paired count with orbits of more than two members.

/// The number of classes of the counted pixels, two being one class when one is in the other's orbit: the starts the
/// paired count must give, found by joining pixels, not by the count's own rule.
fn classes(mask: &Mask, inside: &[bool]) -> u64 {
    let mut parent: Vec<usize> = (0..inside.len()).collect();
    fn root(parent: &mut [usize], mut k: usize) -> usize {
        while parent[k] != k {
            parent[k] = parent[parent[k]];
            k = parent[k];
        }
        k
    }
    for k in (0..inside.len()).filter(|k| inside[*k]) {
        for m in mask.orbit[k].iter().filter(|m| inside[m.0]) {
            let (a, b) = (root(&mut parent, k), root(&mut parent, m.0));
            parent[a] = b;
        }
    }
    (0..inside.len())
        .filter(|k| inside[*k] && root(&mut parent, *k) == *k)
        .count() as u64
}

/// What counting a start once for each pixel whose kept member is counted gives: the rule that drops a blank pixel
/// when its kept member is counted.
fn kept_member_rule(mask: &Mask, inside: &[bool]) -> u64 {
    (0..inside.len())
        .filter(|&k| {
            let covered = mask.restore[k]
                .as_ref()
                .is_some_and(|r| inside[r.from] && !mask.blank[r.from]);
            inside[k] && !(mask.blank[k] && covered)
        })
        .count() as u64
}

fn run_orbit_count(kept_member: bool) {
    let chart = RegionD::equal(Velocities::Rest).chart();
    let frame = ThirdBodyFrame { chart, lens: true };
    let (width, height) = (32, (32.0 * 3f64.sqrt()).round() as usize);
    let view = View::unit(width, height);
    let decl = Declaration::third_body(&chart);
    let mask = Mask::build(&frame, &decl, view, &tol());
    // The half of the lens with xi < 0: its orbits hold a mirror pair whose kept member (xi > 0) is outside it.
    let inside: Vec<bool> = (0..width * height)
        .map(|k| frame.in_domain(view.centre(k)) && view.centre(k)[0] < 0.5)
        .collect();
    assert!(
        mask.orbit.iter().any(|o| o.len() > 2),
        "no orbit of more than two members in the view"
    );
    let want = classes(&mask, &inside);
    // Closed form: each orbit over xi < 0 is a pair {(-xi, eta), (-xi, -eta)}, or one pixel on eta = 0.
    let n = inside.iter().filter(|i| **i).count() as u64;
    let on_axis = (0..width * height)
        .filter(|k| {
            inside[*k] && chart.point::<f64>(view.centre(*k)[0], view.centre(*k)[1])[1].abs() < 1e-9
        })
        .count() as u64;
    assert_eq!(
        want,
        (n + on_axis) / 2,
        "the orbits of the mask are not the lens's (±xi, ±eta)"
    );
    let got = if kept_member {
        kept_member_rule(&mask, &inside)
    } else {
        count(&mask, &inside, StatisticOption { paired: true })
    };
    assert_eq!(got, want, "the paired count is not one per orbit");
}

#[test]
fn mirror_pairs_statistic_orbits() {
    run_orbit_count(false);
}

negative_control!(
    mirror_pairs_statistic_orbits,
    "dropping a blank pixel when its kept member is counted counts a mirror pair twice",
    expected = "the paired count is not one per orbit",
    run_orbit_count(true)
);

// ---------------------------------------------------------------------------------------------------------------------
// The poles: the partner is found a few thousandths of the sphere from its pole.

/// The sphere's inverse by `acos`, whose error grows as `ε / sin θ` towards the poles.
#[cfg(feature = "controls")]
struct AcosSphere(ShapeSphereFrame);

#[cfg(feature = "controls")]
impl Frame for AcosSphere {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        self.0.decode(u)
    }

    fn locate(&self, state: &Ic<f64>, _near: [f64; 2]) -> Vec<[f64; 2]> {
        let c = canon::canonicalise(state).ic;
        let n = kernel::shape::shape(c.r, c.m);
        let turn = core::f64::consts::TAU;
        let s = libm::atan2(n[1], n[0]).rem_euclid(turn) / turn;
        let t = 1.0 - libm::acos(n[2].clamp(-1.0, 1.0)) / core::f64::consts::PI;
        vec![[s, t]]
    }
}

fn run_poles<F: Frame>(frame: &F) {
    // Two rows with centres at t = 0.0005 and 0.0015: as close to the pole as the rows of a 1000-row view.
    let view = View {
        x: [0.0, 1.0],
        y: [0.0, 0.002],
        width: 8,
        height: 2,
    };
    let mask = Mask::build(frame, &Declaration::shape_sphere(), view, &tol());
    let missed = mask.blank.iter().filter(|b| !**b).count();
    assert_eq!(missed, 0, "{missed} pole pixels lost their partner");
}

#[test]
fn symmetry_mask_poles() {
    run_poles(&ShapeSphereFrame(sphere([0.1, 0.0], [0.0, 0.0])));
}

negative_control!(
    symmetry_mask_poles,
    "an inverse by acos loses the partner on the pole rows",
    expected = "pole pixels lost their partner",
    run_poles(&AcosSphere(ShapeSphereFrame(sphere(
        [0.1, 0.0],
        [0.0, 0.0]
    ))))
);

/// The acute-angle Burrau charts' leg swap through the symmetry filter (`engine::chart_authoring::symmetry`, design
/// § 10.4; chart_reference § 4.5): over the full range `θ ∈ (0, π/2)` both labellings of each shape are drawn, and with
/// the filter on the leg swap is shown once.
///
/// **Criteria, written before the first run.** On each of `Φ_θ,K`, `Φ_θ,L_z` and the δm strip toward equal masses, at
/// the register's default ranges, on a 32 × 32 view of the unit square (an even grid, so no pixel centre is its own
/// twin), with the leg swap declared:
/// 1. the partner relation is symmetric at the tolerance at every pixel;
/// 2. exactly half the pixels, 512, are blank;
/// 3. every blank pixel's kept member is a pixel of the view that is not blank, so no pair loses both;
/// 4. the kept half is `θ > π/4` (`u > ½`) on `Φ_θ,K` and the δm strip, whose twin is `(1 − u, v)`, and `v > ½` on
///    `Φ_θ,L_z`, whose twin is `(1 − u, 1 − v)` (the mirror reverses `L_z`): the greatest of each orbit, row first;
/// 5. the legend names the leg swap and the rule;
/// 6. a blank pixel filled from its kept pixel through the declared fields reads its body index 1 ↔ 2 exchanged and its
///    signed field flipped;
/// 7. the mirror alone and the 1 ↔ 2 swap alone each blank nothing: neither is a symmetry of these charts.
///
/// The partner tolerance is the register's `ε_phys` in `ε` (64 `ε`) in the block metric, two chart points nearer than
/// 1e-9 are one point, as above.
///
/// **Controls**: the leg swap undeclared (an empty declaration blanks nothing); the fold left in (the charts on
/// `[θ_min, π/4]`, one leg ordering, blank nothing).
mod burrau_acute {
    use engine::chart_authoring::symmetry::{
        relation_symmetric, swap_12, BurrauAcuteFrame, Declaration, Fields, Frame, Mask,
        Tolerances, View, MIRROR,
    };
    use kernel::chart::{BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz};
    use validation::{
        negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
        BURRAU_THETA_MIN, GAMMA_K, K_MAX,
    };

    fn tol() -> Tolerances {
        Tolerances {
            partner: ledger::constants::EPS_PHYS.number() * f64::EPSILON,
            distinct: 1e-9,
        }
    }

    /// The three charts on `range`, each with the half its filter keeps: `true` where the twin is `(1 − u, v)`.
    fn frames(range: [f64; 2]) -> [(&'static str, BurrauAcuteFrame, bool); 3] {
        [
            (
                "Φ_θ,K",
                BurrauAcuteFrame::ThetaK {
                    chart: BurrauThetaK {
                        theta_range: range,
                        k_max: K_MAX.number(),
                        gamma_k: GAMMA_K.number(),
                    },
                    lz: 0.0,
                },
                true,
            ),
            (
                "Φ_θ,L_z",
                BurrauAcuteFrame::ThetaLz(BurrauThetaLz {
                    theta_range: range,
                    k: BURRAU_THETA_LZ_K.number(),
                    lz_fraction: BURRAU_THETA_LZ_FRACTION.number(),
                }),
                false,
            ),
            (
                "δm",
                BurrauAcuteFrame::DeltaM(BurrauThetaDeltaM {
                    theta_range: range,
                    m_target: BurrauThetaDeltaM::<f64>::equal_masses(),
                }),
                true,
            ),
        ]
    }

    fn default_range() -> [f64; 2] {
        [BURRAU_THETA_MIN.number(), BURRAU_THETA_MAX.number()]
    }

    const SIDE: usize = 32;

    /// Criteria 1–6 on `frames` under `decl` (the module's note).
    fn check_shown_once(frames: &[(&'static str, BurrauAcuteFrame, bool)], decl: &Declaration) {
        let view = View::unit(SIDE, SIDE);
        let t = tol();
        for (name, frame, columns) in frames {
            let mask = Mask::build(frame, decl, view, &t);
            assert_eq!(
                mask.blanked(),
                SIDE * SIDE / 2,
                "{name}: {} of {} pixels blank, not half",
                mask.blanked(),
                SIDE * SIDE
            );
            for k in 0..SIDE * SIDE {
                let u = view.centre(k);
                for g in &decl.0 {
                    assert!(
                        relation_symmetric(frame, g, u, &t),
                        "{name}: the partner relation is not symmetric at {u:?}"
                    );
                }
                let kept_half = if *columns { u[0] > 0.5 } else { u[1] > 0.5 };
                assert_eq!(
                    mask.blank[k], !kept_half,
                    "{name}: the pixel at {u:?} is blank = {}",
                    mask.blank[k]
                );
                if mask.blank[k] {
                    let r = mask.restore[k].as_ref().unwrap_or_else(|| {
                        panic!("{name}: the blank pixel at {u:?} has no kept pixel in view")
                    });
                    assert!(
                        !mask.blank[r.from],
                        "{name}: the pair of {u:?} loses both members"
                    );
                }
            }
            assert_eq!(
                mask.legend(),
                "symmetry pairs shown once (leg swap): the greatest (row v, then column u) of each orbit kept",
                "{name}: the legend"
            );
            let mut fields: Vec<Fields> = (0..SIDE * SIDE)
                .map(|k| Fields {
                    outcome: 7,
                    body: if view.centre(k)[0] > 0.5 { 1 } else { 0 },
                    signed: if mask.blank[k] { f64::NAN } else { 0.25 },
                })
                .collect();
            mask.fill(decl, &mut fields);
            for k in (0..SIDE * SIDE).filter(|&k| mask.blank[k]) {
                let from = mask.restore[k].as_ref().unwrap().from;
                let want_body = if view.centre(from)[0] > 0.5 { 2 } else { 0 };
                assert_eq!(
                    (fields[k].outcome, fields[k].body, fields[k].signed),
                    (7, want_body, -0.25),
                    "{name}: the filled pixel at {:?}",
                    view.centre(k)
                );
            }
        }
    }

    #[test]
    fn burrau_acute_full_range() {
        let fs = frames(default_range());
        check_shown_once(&fs, &Declaration::burrau_acute());
        // Criterion 7: neither part of the leg swap alone is a symmetry of these charts.
        for decl in [Declaration(vec![MIRROR]), Declaration(vec![swap_12()])] {
            for (name, frame, _) in &fs {
                let mask = Mask::build(frame, &decl, View::unit(SIDE, SIDE), &tol());
                assert_eq!(
                    mask.blanked(),
                    0,
                    "{name}: {} alone blanks {} pixels",
                    decl.0[0].name,
                    mask.blanked()
                );
                assert_eq!(mask.legend(), "no duplicates in this chart");
            }
        }
        // Both labellings are drawn: the decode at a pixel and at its twin differ (two labelled systems) and both are in the
        // domain.
        for (name, frame, columns) in &fs {
            let (u, w) = ([0.2, 0.3], if *columns { [0.8, 0.3] } else { [0.8, 0.7] });
            assert!(
                frame.in_domain(u) && frame.in_domain(w),
                "{name}: a twin is not drawn"
            );
            assert_ne!(
                frame.decode(u),
                frame.decode(w),
                "{name}: the twins decode alike"
            );
        }
    }

    negative_control!(
        burrau_acute_full_range,
        "the leg swap undeclared must fail the check",
        expected = "pixels blank, not half",
        check_shown_once(&frames(default_range()), &Declaration(Vec::new()))
    );

    /// The second control arm: the fold left in, the charts on `[θ_min, π/4]`.
    #[cfg(feature = "controls")]
    mod burrau_acute_full_range_fold_left_in {
        use super::*;

        #[test]
        #[should_panic(expected = "pixels blank, not half")]
        fn negative_control() {
            validation::control::run("pixels blank, not half", || {
                check_shown_once(
                    &frames([BURRAU_THETA_MIN.number(), std::f64::consts::FRAC_PI_4]),
                    &Declaration::burrau_acute(),
                )
            })
        }
    }
}

mod display {
    //! The symmetry filter as a display option on the real engine (design § 10.4): a real run's field put back together
    //! from its kept half, the legend's statement of the canonical choice, and each preset's default.
    //!
    //! **Criteria, written before the first run.**
    //!
    //! 1. *A rest chart, one copy* (`symmetry_filter_rest_reconstructs`). The free-fall plane at the masses 3:4:5 (the
    //!    mirror its only exact symmetry), at rest, its window `ξ, η ∈ [−1.5, 1.5]`, computed by the CPU backend at 16 × 16
    //!    to `t = 4`. The filter's mask of that window at the field's own grid blanks exactly the 128 samples of the bottom
    //!    eight rows (`η < 0`) and restores each from the sample in the same column and the mirrored row. Each blank sample
    //!    put back from its kept twin through the mirror equals the computed one bit for bit: the outcome's state and
    //!    detail equal, every `x` of the final positions and momenta equal and every `y` its negation, and the filter's
    //!    fields (the outcome, the closest pair, the signed final `y` of body 0) restored by `Mask::fill` equal. The run is
    //!    not trivial: at least two outcome codes, and the signed field nonzero at half the samples or more. Controls: a
    //!    mirror whose signed field is not flipped, and the canonical side taken one row off, each fail.
    //! 2. *The statement* (`symmetry_filter_statement`). With the filter on, the legend's line states the canonical choice,
    //!    naming the declared symmetries: "symmetry pairs shown once (mirror): the greatest (row v, then column u) of each
    //!    orbit kept" on the free-fall plane, "(leg swap)" on the acute Burrau charts; off, it states nothing; the δm strip
    //!    under a held `L_z` declares symmetries and has no frame, so no mask. Every preset opens with the filter off (none
    //!    is a paper frame) and a chart that is no preset opens off. Controls: the statement dropped, and the default on for
    //!    every chart, each fail.
    //! 3. *Partners off the view* (`symmetry_filter_partners_off_view`). The free-fall plane with its window centred at
    //!    `η = 2` (`η ∈ [0.5, 3.5]`, wholly on the kept side) blanks no cell of a 16² mask, yet has partners (the mirror's,
    //!    at `η < 0`, in the domain), so the chart has duplicates. Control: deciding by the mask's blank count reads "no
    //!    duplicates".

    use engine::chart_authoring::symmetry::{
        declares, frame_of, has_partners, legend_line, opens_on, view_mask, Declaration, Fields,
        Mask, Symmetry, View, MIRROR,
    };
    use engine::contract::sim_config::{ChartId, SimConfig};
    use engine::field::{Cpu, FieldBackend, Stored};
    use engine::outcome_presets::Preset;
    use validation::negative_control;

    const N: usize = 16;

    fn free_fall_345() -> SimConfig {
        let mut sim = Preset::FreeFall.sim();
        sim.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses");
        sim.horizon.t = 4.0;
        sim
    }

    /// The key's whole window at `n` a side, in the chart's own coordinates.
    fn window_view(sim: &SimConfig, n: usize) -> View {
        let w = &sim.chart.window;
        View {
            x: [w.centre[0] - w.half[0], w.centre[0] + w.half[0]],
            y: [w.centre[1] - w.half[1], w.centre[1] + w.half[1]],
            width: n,
            height: n,
        }
    }

    fn fields_of(stored: &Stored) -> Vec<Fields> {
        (0..N * N)
            .map(|k| {
                let s = stored.sample(k % N, k / N);
                Fields {
                    outcome: s.state << 16 | s.detail,
                    body: s.dmin_pair as u8,
                    signed: f64::from(s.r[0][1]),
                }
            })
            .collect()
    }

    /// The mirror with its signed field left as it is: the first control's mutation.
    const UNFLIPPED: Symmetry = Symmetry {
        name: "mirror",
        image: MIRROR.image,
        fields: |f| f,
    };

    fn run_rest(signed_flipped: bool, row_shift: usize) {
        let sim = free_fall_345();
        let stored = Cpu.stored(&sim, [N, N]).expect("the free-fall field");
        let mut mask: Mask =
            view_mask(&sim, window_view(&sim, N)).expect("the free-fall plane's frame");
        assert_eq!(
            mask.declared,
            vec!["mirror"],
            "the free-fall plane declares the mirror only"
        );
        for k in 0..N * N {
            assert_eq!(
                mask.blank[k],
                k / N < N / 2,
                "sample {k}: not the bottom half blank"
            );
        }
        for k in 0..N * N / 2 {
            let r = mask.restore[k]
                .as_mut()
                .expect("a blank sample restored from the view");
            let (i, j) = (k % N, k / N);
            assert_eq!(
                r.from,
                (N - 1 - j) * N + i,
                "sample {k}: not its mirrored row"
            );
            r.from = (r.from + row_shift * N) % (N * N);
        }
        let decl = Declaration(vec![if signed_flipped { MIRROR } else { UNFLIPPED }]);
        let full = fields_of(&stored);
        let mut outcomes: Vec<u32> = full.iter().map(|f| f.outcome).collect();
        outcomes.sort_unstable();
        outcomes.dedup();
        let nonzero = full.iter().filter(|f| f.signed != 0.0).count();
        // A run whose fields are all one outcome, or whose signed field is zero everywhere, would pass whatever the mirror
        // does to them.
        assert!(
            outcomes.len() >= 2 && nonzero >= N * N / 2,
            "a trivial run: {outcomes:?}, {nonzero} nonzero"
        );
        eprintln!(
            "rest run: outcome codes {outcomes:?}, signed field nonzero at {nonzero} of {}",
            N * N
        );
        let mut filtered = full.clone();
        for (k, f) in filtered.iter_mut().enumerate() {
            if mask.blank[k] {
                *f = Fields {
                    outcome: u32::MAX,
                    body: u8::MAX,
                    signed: f64::NAN,
                };
            }
        }
        mask.fill(&decl, &mut filtered);
        let mut wrong = 0;
        for k in 0..N * N {
            let (a, b) = (filtered[k], full[k]);
            if a.outcome != b.outcome
                || a.body != b.body
                || a.signed.to_bits() != b.signed.to_bits()
            {
                wrong += 1;
            }
        }
        let mut state_wrong = 0;
        for k in 0..N * N / 2 {
            let from = mask.restore[k].as_ref().map(|r| r.from).expect("restored");
            let (kept, blank) = (
                stored.sample(from % N, from / N),
                stored.sample(k % N, k / N),
            );
            let flip = |y: f32| if signed_flipped { -y } else { y };
            let same = kept.state == blank.state
                && kept.detail == blank.detail
                && (0..3).all(|b| {
                    kept.r[b][0].to_bits() == blank.r[b][0].to_bits()
                        && kept.p[b][0].to_bits() == blank.p[b][0].to_bits()
                        && flip(kept.r[b][1]).to_bits() == blank.r[b][1].to_bits()
                        && flip(kept.p[b][1]).to_bits() == blank.p[b][1].to_bits()
                });
            state_wrong += usize::from(!same);
        }
        eprintln!(
            "rest reconstruction: {wrong} of {} fields and {state_wrong} of {} states differ",
            N * N,
            N * N / 2
        );
        assert_eq!(
            wrong, 0,
            "the chart not reconstructed: {wrong} samples' fields differ"
        );
        assert_eq!(
            state_wrong, 0,
            "the chart not reconstructed: {state_wrong} samples' states differ"
        );
    }

    #[test]
    fn symmetry_filter_rest_reconstructs() {
        run_rest(true, 0);
    }

    negative_control!(
        symmetry_filter_rest_reconstructs,
        "the mirror's signed field not flipped: the restored half's final y has the wrong sign",
        expected = "not reconstructed",
        run_rest(false, 0)
    );

    mod canonical_side_off_by_one_row {
        use super::*;

        #[test]
        fn symmetry_filter_rest_reconstructs_one_row_off() {
            run_rest(true, 0);
        }

        negative_control!(
            symmetry_filter_rest_reconstructs_one_row_off,
            "the canonical side taken one row off: each blank sample restored from its twin's neighbour",
            expected = "not reconstructed",
            run_rest(true, 1)
        );
    }

    const MIRROR_LINE: &str =
        "symmetry pairs shown once (mirror): the greatest (row v, then column u) of each orbit kept";
    const LEG_SWAP_LINE: &str =
        "symmetry pairs shown once (leg swap): the greatest (row v, then column u) of each orbit kept";

    fn run_statement(drop_statement: bool, opens: fn(&SimConfig) -> bool) {
        let line = |mask: Option<&Mask>, on: bool| {
            if drop_statement {
                None
            } else {
                legend_line(mask, on)
            }
        };
        for (sim, want) in [
            (Preset::FreeFall.sim(), MIRROR_LINE),
            (free_fall_345(), MIRROR_LINE),
            (Preset::BurrauThetaK.sim(), LEG_SWAP_LINE),
            (Preset::BurrauThetaLz.sim(), LEG_SWAP_LINE),
            (Preset::BurrauThetaDeltaM.sim(), LEG_SWAP_LINE),
        ] {
            assert!(declares(&sim), "{:?} declares no symmetry", sim.chart.id);
            let mask = view_mask(&sim, window_view(&sim, 8)).expect("a frame");
            assert_eq!(
                line(Some(&mask), true).as_deref(),
                Some(want),
                "the statement of {:?}",
                sim.chart.id
            );
            assert_eq!(
                line(Some(&mask), false),
                None,
                "a statement with the filter off"
            );
        }
        let mut held = Preset::BurrauThetaDeltaM.sim();
        held.chart.lz_star = Some(0.3);
        assert!(
            declares(&held) && frame_of(&held).is_none(),
            "the held δm strip"
        );
        assert!(
            !declares(&Preset::SuvakovPlane.sim()),
            "the Šuvakov plane declares a symmetry"
        );
        for preset in Preset::ALL {
            assert!(
                !opens(&preset.sim()),
                "{preset:?} opens on, and is no paper frame"
            );
        }
        let mut edited = Preset::BurrauThetaK.sim();
        if let ChartId::BurrauThetaK { k_max, .. } = &mut edited.chart.id {
            *k_max *= 0.5;
        }
        assert!(
            Preset::of(&edited).is_none(),
            "an edited chart is no preset"
        );
        assert!(!opens(&edited), "a chart that is no preset opens on");
    }

    #[test]
    fn symmetry_filter_statement() {
        run_statement(false, opens_on);
    }

    negative_control!(
        symmetry_filter_statement,
        "the statement dropped from the legend",
        expected = "the statement of",
        run_statement(true, opens_on)
    );

    mod default_on_everywhere {
        use super::*;

        #[test]
        fn symmetry_filter_statement_defaults() {
            run_statement(false, opens_on);
        }

        negative_control!(
            symmetry_filter_statement_defaults,
            "the filter's default on for every chart",
            expected = "opens on",
            run_statement(false, |_| true)
        );
    }

    fn run_off_view(by_blank_count: bool) {
        let mut sim = free_fall_345();
        sim.chart.window.centre = [0.0, 2.0];
        let view = window_view(&sim, N);
        let mask = view_mask(&sim, view).expect("the free-fall plane's frame");
        assert_eq!(mask.blanked(), 0, "a view on the kept side blanked cells");
        let duplicates = if by_blank_count {
            mask.blanked() > 0
        } else {
            has_partners(&sim, view).expect("a frame")
        };
        assert!(
            duplicates,
            "read as no duplicates although every start has its mirror in the domain"
        );
    }

    #[test]
    fn symmetry_filter_partners_off_view() {
        run_off_view(false);
    }

    negative_control!(
        symmetry_filter_partners_off_view,
        "the chart's duplicates decided by the view's blank count",
        expected = "read as no duplicates",
        run_off_view(true)
    );
    /// The free-fall plane at `lz_star` has no frame, no mask and no partners.
    fn check_held_lz_no_filter(lz_star: Option<f64>) {
        let mut sim = free_fall_345();
        sim.chart.lz_star = lz_star;
        assert!(declares(&sim), "the free-fall plane declares nothing");
        assert!(frame_of(&sim).is_none(), "the held plane has a frame");
        assert!(
            view_mask(&sim, window_view(&sim, N)).is_none(),
            "the held plane has a mask"
        );
        assert_eq!(
            has_partners(&sim, window_view(&sim, N)),
            None,
            "the held plane has partners"
        );
    }

    // Pass criterion, written before the run: the free-fall plane with `L_z = 0.3` held starts every pixel as the
    // rigid rotation at 0.3; the mirror reverses `L_z`, so no pixel has a twin on the chart: no frame, no mask, and
    // no partners, so the entry reads "no duplicates". Control: the same plane unheld, which has a frame.
    #[test]
    fn symmetry_filter_held_lz_free_fall() {
        check_held_lz_no_filter(Some(0.3));
    }

    negative_control!(
        symmetry_filter_held_lz_free_fall,
        "the free-fall plane unheld checked as the held one is",
        expected = "the held plane has a frame",
        check_held_lz_no_filter(None)
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// The filter on a tilted view.

/// Burrau θ–K, tilted 20° into its held `L_z` when `tilted`.
fn burrau_theta_k(tilted: bool) -> engine::contract::sim_config::SimConfig {
    use engine::contract::sim_config::{ChartTilt, TiltMap};
    let mut sim = engine::outcome_presets::Preset::BurrauThetaK.sim();
    if tilted {
        let tilt = ChartTilt {
            tau1: 20.0,
            tau2: 0.0,
            map: TiltMap::Sheet,
            x: kernel::chart::construction::HELD_LZ,
            y: kernel::chart::construction::HELD_LZ,
            pivot: [0.5, 0.5],
        };
        sim.chart.id = sim.chart.id.with_tilt(Some(tilt)).expect("a curved chart");
    }
    sim
}

/// The key `sim` has no leg-swap frame and no mask.
fn check_no_filter(sim: &engine::contract::sim_config::SimConfig) {
    use engine::chart_authoring::symmetry::{frame_of, view_mask};
    assert!(frame_of(sim).is_none(), "the view has a leg-swap frame");
    assert!(
        view_mask(sim, View::unit(8, 8)).is_none(),
        "the view has a mask"
    );
}

// Pass criterion, written before the run: Burrau θ–K tilted 20° into its held `L_z` has no leg-swap frame and no mask,
// since a tilt gives a pixel and its mirrored twin different offsets; the same key untilted has both. Control: the
// untilted key checked as the tilted one is, which has a frame.
#[test]
fn symmetry_filter_off_on_a_tilted_view() {
    use engine::chart_authoring::symmetry::{frame_of, view_mask};
    let untilted = burrau_theta_k(false);
    assert!(
        frame_of(&untilted).is_some(),
        "the untilted chart has no frame"
    );
    assert!(
        view_mask(&untilted, View::unit(8, 8)).is_some(),
        "the untilted chart has no mask"
    );
    check_no_filter(&burrau_theta_k(true));
}

negative_control!(
    symmetry_filter_off_on_a_tilted_view,
    "the untilted key checked as the tilted one is",
    expected = "the view has a leg-swap frame",
    check_no_filter(&burrau_theta_k(false))
);
