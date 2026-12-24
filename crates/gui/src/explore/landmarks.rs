//! The free-fall plane's landmarks and its equator, drawn by the line system (chart_reference §3.4; chart_composition
//! §8): where the plane's distinguished configurations sit, and the line of the collinear ones.
//!
//! The plane is geometric at every mass: bodies 0 and 1 sit at `(−½, 0)` and `(+½, 0)` and each pixel `(ξ, η)` is
//! body 2's start. So a landmark is a point of that plane:
//!
//! - **body 0 and body 1**, `(∓½, 0)`: body 2 starting on one is its collision with it;
//! - **the Lagrange points**, `(0, ±√3/2)`: the equilateral triangles, at every mass;
//! - **the Euler points**, on `η = 0`: the collinear central configurations, one for each body in the middle, the roots
//!   of Euler's quintic in the masses ([`euler_points`]). They move with the masses; at equal masses they are
//!   `(0, 0)` and `(∓3/2, 0)`.
//!
//! The equator is `η = 0`, every collinear start. An Euler label is the index of the middle body, as the masses row
//! (m₀ : m₁ : m₂) numbers the bodies.
//!
//! **The Šuvakov plane** ([`suvakov_requests`]) has its own: the markers of its preset (the rest start, a triple collision,
//! and at equal masses the three orbits printed in Šuvakov & Dmitrašinović 2013), each at its velocity `(p₁, p₂)` of the
//! plane, and the quarter circle `|p| = r` that bounds the region of negative energy, on the same two toggles.
//!
//! **The side-ratio plane** ([`side_ratio_requests`]) shows the free-fall plane's landmarks at their own side ratios, and the
//! collinear edge, which is the equator there, on the same two toggles.

use eframe::egui::Rect;
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::outcome_presets::ratios_at;
use engine::render::lines::draw::Request;
use engine::render::lines::model::{Library, LineRef, DASHED_SECONDARY};
use engine::render::lines::polyline::{Polyline, Pt};

use crate::explore::points::{label_over, label_style, marker_requests};

/// One landmark: its label and its point `(ξ, η)` of the plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub name: &'static str,
    pub at: [f64; 2],
}

/// The label of the equator.
pub const EQUATOR_LABEL: &str = "η = 0";

/// The three Euler points on `η = 0` at the masses `m`, as `ξ` of body 2 with body 2 in the middle, body 0 in the
/// middle (`ξ < −½`), body 1 in the middle (`ξ > ½`): the collinear central configurations, where every body's
/// acceleration is `−λ` times its offset from the centre of mass with one `λ > 0`.
///
/// Euler's quintic is that condition on body 2's position. It is solved here as the sign change of the equation it comes
/// from, `a₀(x₁ − c) − a₁(x₀ − c)` with `a` the accelerations and `c` the centre of mass, in the interval of each body's
/// middle: a sign change from a scan over the interval, then bisected. A mass that is not positive and finite gives none.
pub fn euler_points(m: [f64; 3]) -> Option<[f64; 3]> {
    if !m.iter().all(|x| x.is_finite() && *x > 0.0) {
        return None;
    }
    let total = m[0] + m[1] + m[2];
    let accel = |x: [f64; 3], i: usize| -> f64 {
        (0..3)
            .filter(|j| *j != i)
            .map(|j| {
                let d = x[j] - x[i];
                m[j] * d / (d * d * d).abs()
            })
            .sum()
    };
    // Whether `xi` is a central configuration: one attractive `λ` for the three bodies, to 1e-9 of the largest
    // acceleration. A sign change beside a singular end, where cancellation flips the sign, is not.
    let central = |xi: f64| -> bool {
        let x = [-0.5, 0.5, xi];
        let c = (m[0] * x[0] + m[1] * x[1] + m[2] * x[2]) / total;
        let a = [accel(x, 0), accel(x, 1), accel(x, 2)];
        // `λ` from the body farthest from the centre of mass: one at it (equal masses, body 0 in the middle) has no offset.
        let far = (0..3)
            .max_by(|i, j| (x[*i] - c).abs().total_cmp(&(x[*j] - c).abs()))
            .unwrap_or(0);
        let lambda = -a[far] / (x[far] - c);
        let scale = a.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
        lambda.is_finite()
            && lambda > 0.0
            && (0..3).all(|i| (a[i] + lambda * (x[i] - c)).abs() <= 1e-9 * scale)
    };
    let f = |xi: f64| -> f64 {
        let x = [-0.5, 0.5, xi];
        let c = (m[0] * x[0] + m[1] * x[1] + m[2] * x[2]) / total;
        accel(x, 0) * (x[1] - c) - accel(x, 1) * (x[0] - c)
    };
    // The distances from a singular end to scan: a logarithmic grid from 10⁻¹² to 10⁹.
    let offsets: Vec<f64> = (-120..=90)
        .map(|e| libm::pow(10.0, f64::from(e) / 10.0))
        .collect();
    let root = |points: Vec<f64>| -> Option<f64> {
        points.windows(2).find_map(|w| {
            let (mut lo, mut hi) = (w[0], w[1]);
            let (flo, fhi) = (f(lo), f(hi));
            if !(flo.is_finite() && fhi.is_finite()) || flo * fhi > 0.0 {
                return None;
            }
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if (f(mid) < 0.0) == (flo < 0.0) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let xi = 0.5 * (lo + hi);
            central(xi).then_some(xi)
        })
    };
    // Body 2 in the middle: between the two bodies, dense at both. Body 0 in the middle: past body 0, out of reach of
    // the other two; and likewise body 1.
    let mut between: Vec<f64> = offsets
        .iter()
        .copied()
        .filter(|d| *d < 0.5)
        .flat_map(|d| [-0.5 + d, 0.5 - d])
        .chain((0..=200).map(|k| -0.5 + f64::from(k) / 200.0))
        .collect();
    between.sort_by(f64::total_cmp);
    between.dedup();
    let mid = root(between);
    let left = root(offsets.iter().rev().map(|d| -0.5 - d).collect());
    let right = root(offsets.iter().map(|d| 0.5 + d).collect());
    Some([mid?, left?, right?])
}

/// The landmarks of the plane at the masses `m`: the two bodies, the two Lagrange points and, where Euler's points solve,
/// those.
pub fn landmarks(m: [f64; 3]) -> Vec<Landmark> {
    let h = libm::sqrt(3.0) / 2.0;
    let mut out = vec![
        Landmark {
            name: "body 0",
            at: [-0.5, 0.0],
        },
        Landmark {
            name: "body 1",
            at: [0.5, 0.0],
        },
        Landmark {
            name: "Lagrange +",
            at: [0.0, h],
        },
        Landmark {
            name: "Lagrange −",
            at: [0.0, -h],
        },
    ];
    if let Some([mid, left, right]) = euler_points(m) {
        out.extend([
            Landmark {
                name: "Euler 2",
                at: [mid, 0.0],
            },
            Landmark {
                name: "Euler 0",
                at: [left, 0.0],
            },
            Landmark {
                name: "Euler 1",
                at: [right, 0.0],
            },
        ]);
    }
    out
}

/// The screen point of the plane point `at` in the figure `clip` showing `span` of the key's window: `(s, t)` of the
/// unit square is the window's `(2s − 1, 2t − 1)` half-widths from its centre.
pub fn to_screen(sim: &SimConfig, at: [f64; 2], clip: Rect, span: [f64; 4]) -> Pt {
    let w = &sim.chart.window;
    let s = (at[0] - w.centre[0]) / (2.0 * w.half[0]) + 0.5;
    let t = (at[1] - w.centre[1]) / (2.0 * w.half[1]) + 0.5;
    let fx = (s - span[0]) / (span[2] - span[0]);
    let fy = (t - span[1]) / (span[3] - span[1]);
    [
        f64::from(clip.min.x) + fx * f64::from(clip.width()),
        f64::from(clip.max.y) - fy * f64::from(clip.height()),
    ]
}

/// The requests of the landmarks and the equator of the free-fall plane `sim` over the figure `clip` showing `span`:
/// each landmark a marker with its name, the equator a dashed line across the figure labelled at its right end. None on
/// another chart.
pub fn requests(
    library: &Library,
    sim: &SimConfig,
    (landmarks_on, equator_on): (bool, bool),
    clip: Rect,
    span: [f64; 4],
) -> Vec<Request> {
    let m = match sim.chart.id {
        ChartId::ThirdBody { masses } => masses,
        ChartId::SideRatio { masses } => {
            return side_ratio_requests(
                library,
                sim,
                masses,
                (landmarks_on, equator_on),
                clip,
                span,
            )
        }
        _ => return suvakov_requests(library, sim, (landmarks_on, equator_on), clip, span),
    };
    let mut out = Vec::new();
    if equator_on {
        let y = to_screen(sim, [0.0, 0.0], clip, span)[1];
        if y >= f64::from(clip.min.y) && y <= f64::from(clip.max.y) {
            if let (Some(style), Some(label)) = (
                library.resolve(&LineRef::named(DASHED_SECONDARY)),
                label_style(library),
            ) {
                out.push(Request {
                    line: Polyline::open(vec![
                        [f64::from(clip.min.x), y],
                        [f64::from(clip.max.x), y],
                    ]),
                    style: style.clone(),
                    label: None,
                    text: None,
                });
                // A fifth of the way across: the landmarks sit on the equator at the figure's edges and middle, and a label on
                // the edge is cut off.
                let end = [
                    f64::from(clip.min.x) + 0.2 * f64::from(clip.width()),
                    y + 7.0,
                ];
                out.push(label_over(
                    &label,
                    end,
                    None,
                    Some(EQUATOR_LABEL.to_owned()),
                ));
            }
        }
    }
    if landmarks_on {
        for l in landmarks(m) {
            out.extend(marker_requests(
                library,
                to_screen(sim, l.at, clip, span),
                l.name,
                clip,
            ));
        }
    }
    out
}

/// The label of the side-ratio plane's collinear edge.
pub const COLLINEAR_LABEL: &str = "collinear";

/// The landmarks of the side-ratio plane at the masses `m`: the free-fall plane's, each at its own side ratios. The mirror
/// Lagrange point has the same sides and is not the chart's, and body 2 on body 0 is at infinity.
pub fn side_ratio_landmarks(m: [f64; 3]) -> Vec<Landmark> {
    landmarks(m)
        .into_iter()
        .filter(|l| l.at[1] >= 0.0)
        .map(|l| Landmark {
            name: l.name,
            at: ratios_at(l.at[0], l.at[1]),
        })
        .filter(|l| l.at.iter().all(|x| x.is_finite()))
        .collect()
}

/// The collinear edge's three branches where `r₂₃/r₁₂` is in `[low, high]`, each in `chords` chords: the images of the
/// equator's three pieces, with body 1, body 2 and body 0 in the middle. On a branch each ratio rises or falls throughout.
pub fn collinear_branches([low, high]: [f64; 2], chords: usize) -> [Vec<[f64; 2]>; 3] {
    let piece = |from: f64, to: f64, xi: fn(f64) -> f64| -> Vec<[f64; 2]> {
        let (from, to) = (low.max(from), high.min(to));
        if from >= to {
            return Vec::new();
        }
        (0..=chords)
            .map(|k| ratios_at(xi(from + (to - from) * k as f64 / chords as f64), 0.0))
            .filter(|p| p.iter().all(|x| x.is_finite()))
            .collect()
    };
    [
        piece(0.0, f64::INFINITY, |q| 0.5 + q),
        piece(0.0, 1.0, |q| 0.5 - q),
        piece(1.0, f64::INFINITY, |q| 0.5 - q),
    ]
}

/// The chords each branch of the collinear edge is drawn in.
const BRANCH_CHORDS: usize = 256;

/// The requests of the side-ratio plane's landmarks and collinear edge over the figure `clip` showing `span`: each
/// landmark a marker with its name, the edge's branches dashed, the first one in view labelled.
fn side_ratio_requests(
    library: &Library,
    sim: &SimConfig,
    m: [f64; 3],
    (landmarks_on, edge_on): (bool, bool),
    clip: Rect,
    span: [f64; 4],
) -> Vec<Request> {
    let mut out = Vec::new();
    if edge_on {
        let w = &sim.chart.window;
        let shown = |t: f64| w.centre[1] + (2.0 * t - 1.0) * w.half[1];
        let inside = |p: &Pt| {
            (f64::from(clip.min.x)..=f64::from(clip.max.x)).contains(&p[0])
                && (f64::from(clip.min.y)..=f64::from(clip.max.y)).contains(&p[1])
        };
        let mut labelled = false;
        for branch in collinear_branches([shown(span[1]), shown(span[3])], BRANCH_CHORDS) {
            let points: Vec<Pt> = branch
                .iter()
                .map(|p| to_screen(sim, *p, clip, span))
                .collect();
            // The part in view and one point past each end of it, so the line reaches the figure's edge.
            let (Some(first), Some(last)) = (
                points.iter().position(inside),
                points.iter().rposition(inside),
            ) else {
                continue;
            };
            let line = points[first.saturating_sub(1)..(last + 2).min(points.len())].to_vec();
            let middle = points[(first + last) / 2];
            let (Some(style), Some(label)) = (
                library.resolve(&LineRef::named(DASHED_SECONDARY)),
                label_style(library),
            ) else {
                continue;
            };
            out.push(Request {
                line: Polyline::open(line),
                style: style.clone(),
                label: None,
                text: None,
            });
            if !labelled {
                labelled = true;
                out.push(label_over(
                    &label,
                    [middle[0] + 6.0, middle[1] + 7.0],
                    None,
                    Some(COLLINEAR_LABEL.to_owned()),
                ));
            }
        }
    }
    if landmarks_on {
        for l in side_ratio_landmarks(m) {
            out.extend(marker_requests(
                library,
                to_screen(sim, l.at, clip, span),
                l.name,
                clip,
            ));
        }
    }
    out
}

/// The label of the edge of the Šuvakov plane's bound region.
pub const BOUND_EDGE_LABEL: &str = "E = 0";

/// The points the bound edge is drawn through: a quarter circle in 96 chords.
const EDGE_CHORDS: usize = 96;

/// The requests of the Šuvakov plane's markers and bound edge over the figure `clip` showing `span`: each landmark a
/// marker with its name, the bound edge `|p| = r` a dashed arc, labelled a fifth of the way along. None on another chart.
pub fn suvakov_requests(
    library: &Library,
    sim: &SimConfig,
    (landmarks_on, edge_on): (bool, bool),
    clip: Rect,
    span: [f64; 4],
) -> Vec<Request> {
    use engine::chart_authoring::suvakov::SuvakovPreset;
    let Some(m3) = engine::outcome_presets::suvakov_m3_of(sim) else {
        return Vec::new();
    };
    let preset = SuvakovPreset { m3 };
    let mut out = Vec::new();
    if edge_on {
        let r = preset.radius();
        let arc: Vec<Pt> = (0..=EDGE_CHORDS)
            .map(|k| {
                let a = core::f64::consts::FRAC_PI_2 * k as f64 / EDGE_CHORDS as f64;
                to_screen(sim, [r * libm::cos(a), r * libm::sin(a)], clip, span)
            })
            .collect();
        if let (Some(style), Some(label)) = (
            library.resolve(&LineRef::named(DASHED_SECONDARY)),
            label_style(library),
        ) {
            let at = arc[EDGE_CHORDS / 5];
            out.push(Request {
                line: Polyline::open(arc),
                style: style.clone(),
                label: None,
                text: None,
            });
            out.push(label_over(
                &label,
                [at[0] + 6.0, at[1] - 7.0],
                None,
                Some(BOUND_EDGE_LABEL.to_owned()),
            ));
        }
    }
    if landmarks_on {
        for l in preset.landmarks() {
            out.extend(marker_requests(
                library,
                to_screen(sim, l.p, clip, span),
                l.name,
                clip,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::rejects;
    use engine::outcome_presets::Preset;

    const H: f64 = 0.866_025_403_784_438_6;

    fn sim_at(masses: [f64; 3]) -> SimConfig {
        let mut sim = Preset::FreeFall.sim();
        sim.chart.id = ChartId::third_body(masses).expect("positive masses");
        sim
    }

    fn at(list: &[Landmark], name: &str) -> [f64; 2] {
        list.iter()
            .find(|l| l.name == name)
            .unwrap_or_else(|| panic!("no landmark `{name}` in {list:?}"))
            .at
    }

    fn near(a: [f64; 2], b: [f64; 2], tol: f64) {
        assert!(
            (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol,
            "{a:?} is not {b:?}"
        );
    }

    // Pass criteria, written before the run.
    // - At equal masses the landmarks are the configurations the shape decode names at its landmarks
    //   (`region_d_plane_landmarks`): body 2 on body 0 at (−½, 0) and on body 1 at (+½, 0), the Lagrange points at
    //   (0, ±√3/2) (all three separations equal), the Euler points at (0, 0), (−3/2, 0) and (+3/2, 0), each to 1e-9.
    // - Control: the bodies' labels swapped (body 0 read at +½) misses.
    fn check_equal(swap_bodies: bool) {
        let list = landmarks([1.0 / 3.0; 3]);
        let (a, b) = if swap_bodies {
            ("body 1", "body 0")
        } else {
            ("body 0", "body 1")
        };
        near(at(&list, a), [-0.5, 0.0], 1e-12);
        near(at(&list, b), [0.5, 0.0], 1e-12);
        near(at(&list, "Lagrange +"), [0.0, H], 1e-12);
        near(at(&list, "Lagrange −"), [0.0, -H], 1e-12);
        let d = |p: [f64; 2], q: [f64; 2]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
        let l = at(&list, "Lagrange +");
        assert!((d(l, [-0.5, 0.0]) - 1.0).abs() < 1e-12 && (d(l, [0.5, 0.0]) - 1.0).abs() < 1e-12);
        near(at(&list, "Euler 2"), [0.0, 0.0], 1e-9);
        near(at(&list, "Euler 0"), [-1.5, 0.0], 1e-9);
        near(at(&list, "Euler 1"), [1.5, 0.0], 1e-9);
    }

    #[test]
    fn the_landmarks_are_the_known_configurations_at_equal_masses() {
        check_equal(false);
        rejects("the two bodies swapped", || check_equal(true));
    }

    // Pass criteria, written before the run. At the masses 3:4:5 and 1 : 0.8 : 0.6 (ratios a mass-ordered mistake shows
    // at) each Euler point is a central configuration of the masses: every body's acceleration is −λ times its offset
    // from the centre of mass with one λ > 0, to 1e-9 of the largest acceleration, the middle body between the other two.
    // Control: the points of the masses 0 and 1 exchanged, judged at the true masses, are not one.
    fn residual(m: [f64; 3], xi: f64, mid_body: usize) -> f64 {
        let x = [-0.5, 0.5, xi];
        let total: f64 = m.iter().sum();
        let c: f64 = (0..3).map(|i| m[i] * x[i]).sum::<f64>() / total;
        let acc = |i: usize| -> f64 {
            (0..3)
                .filter(|j| *j != i)
                .map(|j| m[j] * (x[j] - x[i]) / (x[j] - x[i]).abs().powi(3))
                .sum()
        };
        let far = (0..3)
            .max_by(|i, j| (x[*i] - c).abs().total_cmp(&(x[*j] - c).abs()))
            .unwrap_or(0);
        let lambda = -acc(far) / (x[far] - c);
        assert!(lambda > 0.0, "λ = {lambda} is not attractive");
        let mut order = [0, 1, 2];
        order.sort_by(|a, b| x[*a].total_cmp(&x[*b]));
        assert_eq!(order[1], mid_body, "body {mid_body} is not in the middle");
        let scale = (0..3).map(|i| acc(i).abs()).fold(0.0, f64::max);
        (0..3)
            .map(|i| (acc(i) + lambda * (x[i] - c)).abs() / scale)
            .fold(0.0, f64::max)
    }

    fn check_euler(masses: [f64; 3], solved_for: [f64; 3]) {
        let [mid, left, right] = euler_points(solved_for).expect("solves");
        for (xi, body) in [(mid, 2), (left, 0), (right, 1)] {
            let r = residual(masses, xi, body);
            assert!(
                r < 1e-9,
                "masses {masses:?}: body {body} in the middle misses by {r:e}"
            );
        }
    }

    #[test]
    fn the_euler_points_are_central_configurations_at_unequal_masses() {
        for m in [[3.0, 4.0, 5.0], [1.0, 0.8, 0.6], [1.0, 1.0, 1.0]] {
            check_euler(m, m);
        }
        rejects("the masses 0 and 1 exchanged", || {
            check_euler([3.0, 4.0, 5.0], [4.0, 3.0, 5.0])
        });
    }

    #[test]
    fn a_mass_that_is_not_positive_has_no_euler_points() {
        assert!(euler_points([1.0, 0.0, 1.0]).is_none());
        assert!(euler_points([1.0, f64::NAN, 1.0]).is_none());
        assert!(euler_points([1.0, 1.0, 1.0]).is_some());
    }

    // Pass criteria, written before the run. The screen point of `(ξ, η)` on a 1000 × 800 figure at the key's window
    // (centre (0.25, −0.5), half (2, 1)) over the whole square: x = 500 + (ξ − 0.25)/4·1000, y = 400 − (η + 0.5)/2·800;
    // over the zoomed span [¼, ¼, ¾, ¾] the same point is twice as far from the centre of the figure. Control: the
    // window taken as the unit square (the latent chart's) places the body elsewhere.
    fn screen(sim: &SimConfig, p: [f64; 2], span: [f64; 4]) -> Pt {
        let clip = Rect::from_min_size(
            eframe::egui::pos2(10.0, 20.0),
            eframe::egui::vec2(1000.0, 800.0),
        );
        let q = to_screen(sim, p, clip, span);
        [q[0] - 10.0, q[1] - 20.0]
    }

    fn check_screen(unit_square: bool) {
        let mut sim = sim_at([1.0; 3]);
        sim.chart.window = engine::contract::sim_config::Window {
            centre: [0.25, -0.5],
            half: [2.0, 1.0],
        };
        if unit_square {
            sim.chart.window = engine::contract::sim_config::Window::SQUARE;
        }
        let whole = [0.0, 0.0, 1.0, 1.0];
        let p = screen(&sim, [-0.5, 0.0], whole);
        assert!(
            (p[0] - (500.0 + (-0.5 - 0.25) / 4.0 * 1000.0)).abs() < 1e-9,
            "{p:?}"
        );
        assert!(
            (p[1] - (400.0 - (0.0 + 0.5) / 2.0 * 800.0)).abs() < 1e-9,
            "{p:?}"
        );
        let z = screen(&sim, [-0.5, 0.0], [0.25, 0.25, 0.75, 0.75]);
        assert!((z[0] - 500.0).abs() > 0.0 && ((z[0] - 500.0) - 2.0 * (p[0] - 500.0)).abs() < 1e-9);
        assert!(((z[1] - 400.0) - 2.0 * (p[1] - 400.0)).abs() < 1e-9);
    }

    #[test]
    fn a_plane_point_is_placed_by_the_keys_window() {
        check_screen(false);
        rejects("the window taken as the unit square", || check_screen(true));
    }

    // Pass criteria, written before the run. On the free-fall plane at equal masses over a 1000 × 800 figure with the
    // landmarks and the equator on: seven markers (a diamond and a label each, the label text the landmark's name) and
    // the equator, whose line runs the figure's width at the figure's mid height (η = 0 on the window ±1.5); the body 1
    // marker's diamond is centred 1/6 of the width right of the centre. At masses 3:4:5 the Euler markers have moved and
    // the bodies' have not. Off, or on another chart, nothing. Controls: an equator along ξ = 0 fails the height test;
    // markers placed from the equal-masses Euler points at 3:4:5 fail the moved test.
    fn clip() -> Rect {
        Rect::from_min_size(
            eframe::egui::pos2(0.0, 0.0),
            eframe::egui::vec2(1000.0, 800.0),
        )
    }

    fn drawn(sim: &SimConfig, on: (bool, bool)) -> Vec<Request> {
        requests(&Library::default(), sim, on, clip(), [0.0, 0.0, 1.0, 1.0])
    }

    fn marker_centre(requests: &[Request], name: &str) -> Pt {
        let i = requests
            .iter()
            .position(|r| r.text.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no label `{name}`"));
        let diamond = &requests[i - 1].line.points;
        [
            diamond.iter().map(|p| p[0]).sum::<f64>() / 4.0,
            diamond.iter().map(|p| p[1]).sum::<f64>() / 4.0,
        ]
    }

    // Control: the equator drawn along ξ = 0 (the vertical line through the centre) in the place of the horizontal one.
    fn check_requests(equator_along_xi: bool) {
        let sim = sim_at([1.0 / 3.0; 3]);
        let mut all = drawn(&sim, (true, true));
        let labels = all.iter().filter(|r| r.text.is_some()).count();
        assert_eq!(
            labels,
            7 + 1,
            "seven landmarks and the equator are labelled"
        );
        if equator_along_xi {
            all[0].line.points = vec![[500.0, 0.0], [500.0, 800.0]];
        }
        let equator = &all[0].line.points;
        assert!(
            equator[0][1] == 400.0 && equator[1][1] == 400.0,
            "the equator is not at mid height: {equator:?}"
        );
        assert!(
            equator[0][0] == 0.0 && equator[1][0] == 1000.0,
            "the equator does not run the figure's width: {equator:?}"
        );
        let b1 = marker_centre(&all, "body 1");
        assert!((b1[0] - (500.0 + 1000.0 / 6.0)).abs() < 1e-9 && (b1[1] - 400.0).abs() < 1e-9);
        assert!(drawn(&sim, (false, false)).is_empty());
        assert!(requests(
            &Library::default(),
            &Preset::LzEnergy.sim(),
            (true, true),
            clip(),
            [0.0, 0.0, 1.0, 1.0]
        )
        .is_empty());
    }

    #[test]
    fn the_landmarks_and_the_equator_are_drawn_where_the_plane_puts_them() {
        check_requests(false);
        rejects("an equator along ξ = 0", || check_requests(true));
    }

    #[test]
    fn the_euler_markers_move_with_the_masses_and_the_bodies_do_not() {
        // A window wide enough that every Euler point is inside it: a marker outside the figure draws nothing.
        let wide = |m: [f64; 3]| {
            let mut sim = sim_at(m);
            sim.chart.window.half = [6.0; 2];
            drawn(&sim, (true, false))
        };
        let equal = wide([1.0 / 3.0; 3]);
        let unequal = wide([3.0, 4.0, 5.0]);
        let moved = |a: &[Request], b: &[Request], name: &str| {
            let (p, q) = (marker_centre(a, name), marker_centre(b, name));
            (p[0] - q[0]).abs() + (p[1] - q[1]).abs()
        };
        for name in ["body 0", "body 1", "Lagrange +", "Lagrange −"] {
            assert!(moved(&equal, &unequal, name) < 1e-9, "{name} moved");
        }
        for name in ["Euler 2", "Euler 0", "Euler 1"] {
            assert!(moved(&equal, &unequal, name) > 1.0, "{name} did not move");
        }
        rejects("the equal-masses points at 3:4:5", || {
            for name in ["Euler 2", "Euler 0", "Euler 1"] {
                assert!(moved(&equal, &equal, name) > 1.0, "{name} did not move");
            }
        });
    }

    // Pass criteria, written before the run. At equal masses on the window ±1.5 the Euler 0 and Euler 1 markers sit on
    // the figure's left and right edges (x = 0 and 1000): their diamonds stay centred there, and their labels' lines are
    // centred at least 30 px inside the edge, so the name is not cut. Control: the label at the marker's own x is
    // refused.
    fn check_edge_labels(unmoved: bool) {
        let all = drawn(&sim_at([1.0 / 3.0; 3]), (true, false));
        for (name, edge) in [("Euler 0", 0.0), ("Euler 1", 1000.0)] {
            let i = all
                .iter()
                .position(|r| r.text.as_deref() == Some(name))
                .expect("the label");
            let c = marker_centre(&all, name);
            assert!(
                (c[0] - edge).abs() < 1e-9,
                "{name} is not on the edge: {c:?}"
            );
            let line = &all[i].line.points;
            let mid = if unmoved {
                edge
            } else {
                0.5 * (line[0][0] + line[1][0]) - 0.5
            };
            assert!(
                (30.0..=970.0).contains(&mid),
                "{name}'s label is centred at {mid}, too near the edge"
            );
        }
    }

    #[test]
    fn a_marker_on_the_figures_edge_keeps_its_whole_name() {
        check_edge_labels(false);
        rejects("a label left on the edge", || check_edge_labels(true));
    }

    // Pass criteria, written before the run, for the side-ratio plane.
    // - At equal masses its landmarks are, to 1e-9: Lagrange at the ratios (1, 1); body 2 on body 1 (r₂₃ = 0) at (0, 0);
    //   Euler with body 2 in the middle at (1, ½), body 0 at (2, 2), body 1 at (½, 1). No mirror point, and no marker for
    //   body 2 on body 0, whose ratios are infinite. Control: the two ratios swapped.
    // - Every point of the collinear edge has one side the sum of the other two, to 1e-12 of it, and each side is the
    //   longest on one branch. Control: a point beside the edge.
    // - Over the preset's window each branch is a line that ends on the figure's edge or at a corner, one is labelled, and
    //   with the toggles off nothing is drawn. Control: the free-fall plane, whose equator is labelled otherwise.
    fn check_side_ratio_landmarks(swap: bool) {
        let list = side_ratio_landmarks([1.0 / 3.0; 3]);
        assert_eq!(list.len(), 5, "{list:?}");
        for (name, want) in [
            ("Lagrange +", [1.0, 1.0]),
            ("body 1", [0.0, 0.0]),
            ("Euler 2", [1.0, 0.5]),
            ("Euler 0", [2.0, 2.0]),
            ("Euler 1", [0.5, 1.0]),
        ] {
            let mut got = at(&list, name);
            if swap {
                got.reverse();
            }
            near(got, want, 1e-9);
        }
    }

    #[test]
    fn the_side_ratio_landmarks_are_the_known_triangles_at_equal_masses() {
        check_side_ratio_landmarks(false);
        rejects("the ratios swapped", || check_side_ratio_landmarks(true));
    }

    fn check_collinear(nudge: f64) {
        for (branch, longest) in collinear_branches([0.0, 3.0], 64).iter().zip([1, 2, 0]) {
            assert!(branch.len() > 60, "a branch of {} points", branch.len());
            for [p, q] in branch.iter().filter(|p| p[0] > 0.0) {
                let q = q + nudge;
                // `[S₁, S₂, S₃]` over their common factor: 0-based `r₁₂, r₀₂, r₀₁`.
                let s = [p * q, q, *p];
                let gap = s.iter().sum::<f64>() - 2.0 * s[longest];
                assert!(
                    gap.abs() <= 1e-12 * s[longest].max(1.0),
                    "({p}, {q}) misses the edge by {gap:e}"
                );
            }
        }
    }

    #[test]
    fn the_collinear_edge_is_where_one_side_is_the_other_two() {
        check_collinear(0.0);
        rejects("a point beside the edge", || check_collinear(1e-6));
    }

    fn check_side_ratio_drawn(sim: &SimConfig) {
        let edge = drawn(sim, (false, true));
        let lines: Vec<_> = edge.iter().filter(|r| r.text.is_none()).collect();
        assert!(!lines.is_empty(), "no collinear edge");
        for line in lines {
            for end in [line.line.points.first(), line.line.points.last()] {
                let [x, y] = *end.expect("a point");
                let gap = x.min(1000.0 - x).min(y).min(800.0 - y);
                assert!(gap <= 1.0, "the edge stops inside the figure at ({x}, {y})");
            }
        }
        let labels = edge
            .iter()
            .filter(|r| r.text.as_deref() == Some(COLLINEAR_LABEL))
            .count();
        assert_eq!(labels, 1, "the collinear edge's label");
        assert!(drawn(sim, (false, false)).is_empty());
        let l = marker_centre(&drawn(sim, (true, false)), "Lagrange +");
        near(l, [500.0, 400.0], 1e-6);
    }

    #[test]
    fn the_side_ratio_overlays_are_drawn_where_the_plane_puts_them() {
        check_side_ratio_drawn(&Preset::SideRatio.sim());
        rejects("the free-fall plane", || {
            check_side_ratio_drawn(&Preset::FreeFall.sim())
        });
    }
}
