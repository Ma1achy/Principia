//! `mock_compass_cube` (REQ-GUI-193; R-451 B1, B3 to B6; render_gui_spec § "The compass: look and views (R-451,
//! R-452)"): the cube as the nav-cube reference draws it, in the dev GUI's dark colours: the isometric projection and
//! its fit, the edges' depth order, opacity and width, the Lambert shade, the grid, the labels, corner numbers and
//! readout per mode, the drags at the reference's rates (the slice drag read along the drawn normal's screen direction,
//! R-465), and the easing, in the drawing only, the `SetField` carrying
//! the target. The drawing is compared with the reference's own records under
//! `fixtures/screenshot/01_main/compass/reference/` (each record's `made` says how it was made). Each check also runs
//! on an input it must reject (R-176, through `rejects`).

use std::path::PathBuf;

use eframe::egui::{pos2, vec2, Pos2, Rect};
use engine::contract::set_field::{Edit, SimField};
use engine::contract::sim_config::{Lock, Plane};

use super::compass_support::{app_at, drag, drawing, on_slice, plane, setfields, settle, view};
use super::support::{rejects, LEAN_FRAME};
use crate::capture::{self, CompassCase, Step};
use crate::explore::compass::{
    self, after, clip, drag_edit, ease, ease_factor, face_shade, fill_shade, grid, latent_normal,
    Cut, Drag, Drawing, Iso, Item, Shown, CORNERS, EASE_BASE, EASE_SNAP, EDGES, P3,
};
use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{Touch, View, Z0_HALF_RANGE};

/// The reference's square, 172 points, at the origin, as its records are.
fn square172() -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(172.0, 172.0))
}

fn free() -> Lock {
    Lock {
        locked: false,
        z_locked: [0.0; 8],
    }
}

/// The reference's record `name`.
fn record(name: &str) -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/screenshot/01_main/compass/reference")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).expect("a record")
}

fn f(v: &serde_json::Value) -> f64 {
    v.as_f64().expect("a number")
}

fn p2(v: &serde_json::Value) -> [f64; 2] {
    [f(&v[0]), f(&v[1])]
}

fn p3(v: &serde_json::Value) -> P3 {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

/// Within the goldens' 0.01 points.
fn near_point(a: Pos2, b: [f64; 2]) -> bool {
    (f64::from(a.x) - b[0]).abs() <= 0.01 && (f64::from(a.y) - b[1]).abs() <= 0.01
}

/// The labels `labels` of the reference's `want`, by text and place: H, the third axis and V, each a letter before the
/// reference's name (R-459 G1).
fn check_labels(labels: &[compass::Label], want: &serde_json::Value, what: &str) {
    let want = want.as_array().expect("labels");
    assert_eq!(labels.len(), want.len(), "{what}: {labels:?}");
    let letters = ["H ", "D ", "V "];
    for (i, (got, want)) in labels.iter().zip(want).enumerate() {
        let text = want["text"].as_str().expect("a text");
        let lettered = format!("{}{text}", letters[i.min(2)]);
        assert!(
            got.text == text || got.text == lettered,
            "{what}: {} for {text}",
            got.text
        );
        assert!(
            near_point(got.at, p2(&want["at"])),
            "{what}: {} at {:?}, the reference's {:?}",
            got.text,
            got.at,
            want["at"]
        );
    }
}

/// Asserts `d` draws the reference's record `r`: the corners, the edges in its order with their opacity and width, the
/// slice at its place among them, the polygon, the labels, the numbers and the readout.
fn check_reference(d: &Drawing, r: &serde_json::Value) {
    for (corner, want) in CORNERS
        .iter()
        .zip(r["corners"].as_array().expect("corners"))
    {
        assert!(
            near_point(d.iso.at(*corner), p2(want)),
            "{corner:?} at {:?}, the reference's {want:?}",
            d.iso.at(*corner)
        );
    }
    let items = r["items"].as_array().expect("items");
    assert_eq!(d.items.len(), items.len(), "the items");
    for (got, want) in d.items.iter().zip(items) {
        match got {
            Item::Edge {
                from,
                to,
                opacity,
                width,
            } => {
                let (a, b) = (p3(&want["edge"][0]), p3(&want["edge"][1]));
                assert!(
                    (a, b) == (*from, *to) || (b, a) == (*from, *to),
                    "the order: {from:?}–{to:?} for {want}"
                );
                assert!((opacity - f(&want["opacity"])).abs() <= 0.003, "{want}");
                assert!((width - f(&want["width"])).abs() <= 1e-6, "{want}");
            }
            Item::Slice => assert!(want.get("slice").is_some(), "the slice for {want}"),
        }
    }
    let slice = d.slice.as_ref().expect("a slice");
    let polygon: Vec<P3> = r["polygon"]
        .as_array()
        .expect("a polygon")
        .iter()
        .map(p3)
        .collect();
    assert_eq!(slice.points, polygon, "the polygon");
    for (p, want) in slice
        .points
        .iter()
        .zip(r["polygon_screen"].as_array().expect("on screen"))
    {
        assert!(near_point(d.iso.at(*p), p2(want)), "{p:?} at {want}");
    }
    check_labels(&d.labels, &r["labels"], "the labels");
    check_labels(&d.numbers, &r["numbers"], "the numbers");
    let readout: Vec<&str> = r["readout"]
        .as_array()
        .expect("a readout")
        .iter()
        .map(|l| l.as_str().expect("a line"))
        .collect();
    assert_eq!(d.readout, as_r457(&readout), "the readout");
}

/// The reference's readout as R-457 E6 reads it: each angle "τ₁ → z_q3 +30.0°" for the reference's "q₁→z_q3 +30.0°",
/// a zero angle "0.0°", and both targets named in every mode, so the untilted slice mode gains the targets' line. Values
/// only: the reference's mode line, "mode tilt", or its "mode slice · " prefix, is the lit Tilt or Slice button here.
fn as_r457(reference: &[&str]) -> Vec<String> {
    let mut lines = Vec::new();
    for line in reference {
        if *line == "mode tilt" {
            continue;
        }
        let line = line.strip_prefix("mode slice · ").unwrap_or(line);
        let mut line = line.replace("q₁→", "τ₁ → ").replace("q₂→", "τ₂ → ");
        if line.contains("τ₁ → ") {
            line = line.replace(" +0.0°", " 0.0°");
        }
        let normal = line.strip_prefix("plane ⟂ ").map(str::to_owned);
        lines.push(line);
        if let Some(axis) = normal {
            lines.push(format!("τ₁ → {axis} 0.0° · τ₂ → {axis} 0.0°"));
        }
    }
    lines
}

#[test]
fn mock_compass_cube_reads_the_reference_readout_as_r457() {
    let tilted = as_r457(&["mode tilt", "q₁→z_q3 +30.0° · q₂→z_q3 +0.0°", "γ +0.0°"]);
    assert_eq!(tilted, ["τ₁ → z_q3 +30.0° · τ₂ → z_q3 0.0°", "γ +0.0°"]);
    let slice = as_r457(&["mode slice · plane ⟂ z_q3", "z_q3 = +0.25 of range"]);
    assert_eq!(
        slice,
        [
            "plane ⟂ z_q3",
            "τ₁ → z_q3 0.0° · τ₂ → z_q3 0.0°",
            "z_q3 = +0.25 of range"
        ]
    );
    rejects("the slice mode without its targets", || {
        assert_eq!(slice.len(), 2)
    });
    rejects("the reference's mode line kept", || {
        assert!(tilted.iter().chain(&slice).any(|l| l.starts_with("mode ")))
    });
}

/// The untilted plane through depth `depth`, in `mode`, drawn in the reference's square.
fn untilted(depth: f64, mode: Touch) -> Drawing {
    let v = view(0.0, 0.0, 0.0, 1.0);
    compass::drawing(
        square172(),
        &plane(&v, [0.0, 0.0, depth]),
        &v,
        mode,
        &free(),
    )
}

#[test]
fn mock_compass_cube_draws_the_references_slice_mode() {
    for (name, depth) in [("slice_+0.25", 0.25), ("slice_0", 0.0)] {
        check_reference(&untilted(depth, Touch::Slice), &record(name));
    }
    let r = record("slice_+0.25");
    let v = view(0.0, 0.0, 0.0, 1.0);
    let off = compass::drawing(
        Rect::from_min_size(pos2(0.0, 0.0), vec2(171.0, 171.0)),
        &plane(&v, [0.0, 0.0, 0.25]),
        &v,
        Touch::Slice,
        &free(),
    );
    rejects("a square a point short", || check_reference(&off, &r));
    rejects("the wrong depth", || {
        check_reference(&untilted(0.0, Touch::Slice), &r)
    });
    rejects("tilt mode's corner numbers", || {
        check_reference(&untilted(0.25, Touch::Tilt), &r)
    });
}

#[test]
fn mock_compass_cube_tilt_mode_against_the_reference() {
    let d = untilted(0.0, Touch::Tilt);
    let tilt = record("tilt_0");
    // The corners and the edges are the reference's tilt mode at 0; its polygon, the horizontal plane, is not the
    // decoder's, which is the rectangle the reference's slice mode draws at depth 0.
    let mut slice = record("slice_0");
    slice["numbers"] = serde_json::json!([]);
    slice["readout"] = serde_json::json!(["mode tilt", tilt["readout"][1], "γ +0.0°"]);
    slice["items"] = tilt["items"].clone();
    check_reference(&d, &slice);
    assert!(d.numbers.is_empty(), "tilt mode numbers no corner");
    let mut horizontal = slice.clone();
    horizontal["polygon"] = tilt["polygon"].clone();
    rejects("the reference's horizontal tilt plane", || {
        check_reference(&d, &horizontal)
    });
    let mut wrong_edge = slice.clone();
    wrong_edge["labels"][1]["at"] = tilt["labels"][0]["at"].clone();
    rejects("the label on the bottom-left edge", || {
        check_reference(&d, &wrong_edge)
    });
}

#[test]
fn mock_compass_cube_readout_per_mode() {
    let v = view(30.0, -12.5, 45.0, 1.0);
    let p = plane(&v, [0.0, 0.0, -0.4]);
    let tilt = compass::readout(&p.z0, &v, Touch::Tilt);
    assert_eq!(tilt, ["τ₁ → z_q3 +30.0° · τ₂ → z_q3 -12.5°", "γ +45.0°"]);
    // Under the readout, Lean each axis's angle between the axes and each screen axis's components.
    let (q1, q2) = v.basis();
    assert_eq!(
        compass::axes_lines(&v, &q1, &q2),
        [
            "axes at 96.2°",
            "H = 0.65 z_α + 0.73 z_β + 0.21 z_q3",
            "V = −0.58 z_α + 0.66 z_β − 0.48 z_q3"
        ]
    );
    let slice = compass::readout(&p.z0, &v, Touch::Slice);
    assert_eq!(
        slice,
        [
            "τ₁ → z_q3 +30.0° · τ₂ → z_q3 -12.5°",
            "z_q3 = -0.40 of range"
        ]
    );
    // Tilted by τ₂ alone, slice mode reads the tilt, not "plane ⟂".
    let v2 = view(0.0, 5.0, 0.0, 1.0);
    assert_eq!(
        compass::readout(&p.z0, &v2, Touch::Slice)[0],
        "τ₁ → z_q3 0.0° · τ₂ → z_q3 +5.0°"
    );
    assert_eq!(compass::signed(-0.0, 1), "+0.0", "no negative zero");
    assert_eq!(compass::signed(0.0, 2), "+0.00");
    assert_eq!(compass::signed(-0.004, 2), "-0.00");
    rejects("slice mode reading 'plane ⟂' while tilted", || {
        assert_eq!(slice[0], "plane ⟂ z_q3")
    });
}

#[test]
fn mock_compass_cube_iso_and_its_fit() {
    let iso = Iso::fit(square172());
    assert_eq!((iso.cx, iso.cy), (86.0, 86.0));
    assert!((iso.s - 0.78 * 172.0 / 4.0).abs() < 1e-12, "{}", iso.s);
    let [x, y] = iso.at64([1.0, 0.0, 0.0]);
    assert!((x - (86.0 + iso.s * 3f64.sqrt() / 2.0)).abs() < 1e-12);
    assert!((y - (86.0 + iso.s / 2.0)).abs() < 1e-12);
    let [x, y] = iso.at64([0.0, 1.0, 0.0]);
    assert!(x == 86.0 && (y - (86.0 - iso.s)).abs() < 1e-12, "up is up");
    let [x, _] = iso.at64([0.0, 0.0, 1.0]);
    assert!((x - (86.0 - iso.s * 3f64.sqrt() / 2.0)).abs() < 1e-12);
    // The fit takes the smaller of the width's and the height's: wide, the height's; tall, the width's.
    let wide = Iso::fit(Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 100.0)));
    assert!((wide.s - 0.78 * 100.0 / 4.0).abs() < 1e-12);
    assert_eq!((wide.cx, wide.cy), (210.0, 70.0));
    let tall = Iso::fit(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 400.0)));
    assert!((tall.s - 0.78 * 100.0 / (2.0 * 3f64.sqrt())).abs() < 1e-12);
    rejects("the width's fit on a square", || {
        assert!((iso.s - 0.78 * 172.0 / (2.0 * 3f64.sqrt())).abs() < 1e-12)
    });
    // The depth order: the far edges first, the near last.
    let order: Vec<f64> = compass::items(None)
        .iter()
        .map(|i| match i {
            Item::Edge { from, to, .. } => compass::key(*from) + compass::key(*to),
            Item::Slice => unreachable!(),
        })
        .collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]), "{order:?}");
    assert_eq!(order.len(), EDGES.len());
}

#[test]
fn mock_compass_cube_shade() {
    let l = (0.35f64 * 0.35 + 1.0 + 0.55 * 0.55).sqrt();
    assert!((face_shade([0.0, 1.0, 0.0]) - (0.2 + 0.8 / l)).abs() < 1e-12);
    assert!((face_shade([0.0, 0.0, 1.0]) - (0.2 + 0.8 * 0.55 / l)).abs() < 1e-12);
    // Two-sided: a normal facing away is turned to face the view.
    assert_eq!(face_shade([0.0, -1.0, 0.0]), face_shade([0.0, 1.0, 0.0]));
    assert_eq!(face_shade([0.0, 0.0, -1.0]), face_shade([0.0, 0.0, 1.0]));
    // Facing the view and away from the light, the ambient alone.
    let away = [1.0, -1.0, 0.65];
    assert!(away[0] + away[1] + away[2] > 0.0);
    assert!((face_shade(away) - 0.2).abs() < 1e-12);
    // Edge-on to the view, n·(1, 1, 1) = 0: not flipped, as the reference's strict `< 0`. (1, −1, 0) faces away from
    // the light, the ambient alone; (−1, 1, 0) toward it.
    assert_eq!(face_shade([1.0, -1.0, 0.0]), 0.2);
    let toward = 0.2 + 0.8 * 0.65 / (2f64.sqrt() * l);
    assert!((face_shade([-1.0, 1.0, 0.0]) - toward).abs() < 1e-12);
    rejects("a one-sided shade", || {
        assert!((face_shade([0.0, 0.0, -1.0]) - 0.2).abs() < 1e-12)
    });
    // The depth term, ±0.05 at the ends.
    let n = [0.0, 0.0, 1.0];
    assert!((fill_shade(n, 2.0) - face_shade(n) - 0.05).abs() < 1e-12);
    assert!((fill_shade(n, -2.0) - face_shade(n) + 0.05).abs() < 1e-12);
    assert_eq!(fill_shade(n, 0.0), face_shade(n));
}

#[test]
fn mock_compass_cube_clip_and_grid() {
    let sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut back = sq;
    back.reverse();
    for poly in [sq, back] {
        assert_eq!(
            clip(&poly, [-1.0, 0.5], [2.0, 0.5]),
            Some(([0.0, 0.5], [1.0, 0.5]))
        );
        assert_eq!(
            clip(&poly, [0.25, 0.25], [0.75, 0.5]),
            Some(([0.25, 0.25], [0.75, 0.5]))
        );
        assert_eq!(clip(&poly, [-1.0, 2.0], [2.0, 2.0]), None, "misses");
        assert_eq!(
            clip(&poly, [-1.0, 0.5], [0.5, -1.0]),
            None,
            "misses a corner"
        );
        assert_eq!(clip(&poly, [2.0, 0.0], [2.0, 1.0]), None, "beside an edge");
        assert_eq!(
            clip(&poly, [-1.0, 0.0], [2.0, 0.0]),
            Some(([0.0, 0.0], [1.0, 0.0])),
            "along an edge, kept"
        );
        assert_eq!(
            clip(&poly, [-1.0, 1.0], [1.0, -1.0]),
            None,
            "touches a corner"
        );
    }
    assert_eq!(
        clip(
            &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]],
            [0.0, 0.0],
            [1.0, 0.0]
        ),
        None,
        "no area"
    );
    rejects("a segment kept past the polygon", || {
        assert_eq!(
            clip(&sq, [-1.0, 0.5], [2.0, 0.5]),
            Some(([-1.0, 0.5], [2.0, 0.5]))
        )
    });
    // The grid of the untilted slice at 0.25: lines 0.5 apart from −1.9 about the foot, those inside the square.
    let c = Cut {
        normal: [0.0, 0.0, 1.0],
        offset: 0.25,
    };
    let poly = compass::cross_section(c);
    let lines = grid(c, &poly);
    assert_eq!(lines.len(), 8, "{lines:?}");
    for line in &lines {
        for p in line {
            assert!(
                (p[2] - 0.25).abs() < 1e-12
                    && p[0].abs() <= 1.0 + 1e-12
                    && p[1].abs() <= 1.0 + 1e-12
            );
        }
    }
    let mut at: Vec<f64> = lines
        .iter()
        .filter(|l| (l[0][0] - l[1][0]).abs() < 1e-12)
        .map(|l| l[0][0])
        .collect();
    at.sort_by(f64::total_cmp);
    let want: [f64; 4] = [-0.9, -0.4, 0.1, 0.6];
    assert!(
        at.len() == 4 && at.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-12),
        "{at:?}"
    );
    // Tilted and off the centre: every line ends on the polygon's boundary.
    let h = 0.5f64.sqrt();
    for c in [
        Cut {
            normal: [h, 0.0, h],
            offset: 0.9,
        },
        Cut {
            normal: [0.0, h, h],
            offset: -0.7,
        },
    ] {
        let poly = compass::cross_section(c);
        let lines = grid(c, &poly);
        assert!(lines.len() >= 4, "{lines:?}");
        let on_edge = |p: P3| {
            (0..poly.len()).any(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                let ab: P3 = std::array::from_fn(|k| b[k] - a[k]);
                let ap: P3 = std::array::from_fn(|k| p[k] - a[k]);
                let t = (0..3).map(|k| ab[k] * ap[k]).sum::<f64>()
                    / (0..3).map(|k| ab[k] * ab[k]).sum::<f64>();
                (-1e-9..=1.0 + 1e-9).contains(&t)
                    && (0..3).all(|k| (a[k] + t * ab[k] - p[k]).abs() < 1e-9)
            })
        };
        let n = poly.len() as f64;
        let centre: P3 = std::array::from_fn(|k| poly.iter().map(|p| p[k]).sum::<f64>() / n);
        rejects("a line ending inside the polygon", || {
            assert!(on_edge(centre), "{centre:?}")
        });
        for line in &lines {
            for p in line {
                assert!(
                    on_edge(*p),
                    "{p:?} of {line:?} is not on the polygon's boundary {poly:?}"
                );
            }
        }
    }
    // The drawn slice carries its grid: the rectangle's eight lines, and a triangle's too.
    let v0 = view(0.0, 0.0, 0.0, 1.0);
    let drawn = compass::slice_drawing(&plane(&v0, [0.0, 0.0, 0.25]).z0, &v0).expect("a slice");
    assert_eq!(drawn.grid, lines, "the slice's grid");
    let v1 = view(-45.0, -45.0, 0.0, 1.0);
    let triangle = compass::slice_drawing(&plane(&v1, [0.0, 0.0, 1.0]).z0, &v1).expect("a slice");
    assert_eq!(triangle.points.len(), 3);
    assert!(!triangle.grid.is_empty(), "a triangle's grid");
    rejects("a polygon drawn without its grid", || {
        assert!(drawn.grid.is_empty())
    });
    // The lines of constant y, along u = x, sit at the same steps.
    let mut ys: Vec<f64> = lines
        .iter()
        .filter(|l| (l[0][1] - l[1][1]).abs() < 1e-12)
        .map(|l| l[0][1])
        .collect();
    ys.sort_by(f64::total_cmp);
    assert!(
        ys.len() == 4 && ys.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-12),
        "{ys:?}"
    );
    // The hexagon reaches √2 from its centre: its grid has the lines 1.1 from the foot, of the steps past the cube's
    // half-width.
    let h3 = 1.0 / 3f64.sqrt();
    let hex = Cut {
        normal: [-h3, -h3, h3],
        offset: 0.0,
    };
    let hex_poly = compass::cross_section(hex);
    let (u, v) = compass::plane_basis(hex.normal);
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let at: Vec<f64> = grid(hex, &hex_poly)
        .iter()
        .flat_map(|l| {
            [u, v]
                .into_iter()
                .filter(move |w| (dot(l[0], *w) - dot(l[1], *w)).abs() < 1e-12)
                .map(move |w| dot(l[0], w))
        })
        .collect();
    assert!(at.iter().any(|c| (c - 1.1).abs() < 1e-12), "{at:?}");
    rejects("a grid reaching only to 0.6", || {
        assert!(at.iter().all(|c| *c < 0.6 + 1e-12))
    });
    rejects("a grid from the cube's centre", || {
        assert!(at.iter().any(|a| a.abs() < 1e-12))
    });
}

#[test]
fn mock_compass_cube_drags_at_the_references_rates() {
    let sq = square172();
    let flat = plane(&view(0.0, 0.0, 0.0, 1.0), [0.0, 0.0, 0.1]);
    // Slice: half the cube's width, √3·S, along the drawn normal's screen direction ŝ = (−√3/2, ½) moves the plane H
    // along its normal, a z₀ edit; the travel across ŝ does nothing (R-465).
    let half = 3f64.sqrt() * Iso::fit(sq).s;
    let s_hat = [-(3f64.sqrt()) / 2.0, 0.5];
    let along = |k: f64| vec2((s_hat[0] * k) as f32, (s_hat[1] * k) as f32);
    let mut d = Drag::start(Touch::Slice, &flat, &LEAN_FRAME);
    d.moved(along(half), sq);
    assert!((d.amount - Z0_HALF_RANGE).abs() < 1e-6, "{}", d.amount);
    let edit = drag_edit(&flat, &LEAN_FRAME, &d).expect("an edit");
    assert!(matches!(edit.edit, Edit::Sim(SimField::Z0(_))));
    let moved = after(&flat, &[edit]);
    let n = latent_normal(&flat, &LEAN_FRAME).expect("a normal");
    // The drag travels in f32 points, so the move is H to the pointer's precision, and exactly `amount` along the normal.
    for ((m, z), n) in moved.z0.iter().zip(&flat.z0).zip(&n) {
        assert!((m - z - d.amount * n).abs() < 1e-12);
        assert!((m - z - Z0_HALF_RANGE * n).abs() < 1e-6);
    }
    let mut across = Drag::start(Touch::Slice, &flat, &LEAN_FRAME);
    across.moved(
        vec2((s_hat[1] * half) as f32, (-s_hat[0] * half) as f32),
        sq,
    );
    assert!(
        across.amount.abs() < 1e-6,
        "a drag across ŝ: {}",
        across.amount
    );
    let mut right = Drag::start(Touch::Slice, &flat, &LEAN_FRAME);
    right.moved(vec2(half as f32, 0.0), sq);
    assert!(
        right.amount < 0.0,
        "a drag to the right moves along −e_d: {}",
        right.amount
    );
    rejects("a drag across ŝ that moves", || {
        assert!(right.amount.abs() < 1e-6)
    });
    // At a corner point the compass draws no plane, and a slice drag sends nothing.
    let corner = plane(&view(90.0, 90.0, 0.0, 1.0), [0.0; 3]);
    let mut at_corner = Drag::start(Touch::Slice, &corner, &LEAN_FRAME);
    at_corner.moved(along(half), sq);
    assert_eq!(drag_edit(&corner, &LEAN_FRAME, &at_corner), None);
    // The control: z₀ moved H along the rounding normal of q₁ × q₂, the plane x + y = c.
    let (q1, q2) = compass::frame_basis(&View::of(&corner));
    let rounding = [
        q1[1] * q2[2] - q1[2] * q2[1],
        q1[2] * q2[0] - q1[0] * q2[2],
        q1[0] * q2[1] - q1[1] * q2[0],
    ];
    let len = rounding.iter().map(|x| x * x).sum::<f64>().sqrt();
    let along = compass::lift(rounding.map(|x| x / len), &View::of(&corner));
    let rounded: [f64; 8] = std::array::from_fn(|i| corner.z0[i] + Z0_HALF_RANGE * along[i]);
    rejects("a corner slice drag along the rounding normal", || {
        let edit = drag_edit(&corner, &LEAN_FRAME, &at_corner).expect("an edit");
        assert_eq!(after(&corner, &[edit]).z0, rounded)
    });
    // Tilt: the full width is 180°, clamped at 90°; a quarter of the height up is +45° to τ₂.
    let mut t = Drag::start(Touch::Tilt, &flat, &LEAN_FRAME);
    t.moved(vec2(172.0, 0.0), sq);
    assert_eq!(t.tau, (90.0, 0.0));
    rejects("an unclamped tilt drag", || assert_eq!(t.tau.0, 180.0));
    t.moved(vec2(0.0, -43.0), sq);
    assert_eq!(t.tau, (90.0, 45.0));
    // Clamped as it moves: back half the width from the clamp is 0°, and the edit sets the plane it started on.
    t.moved(vec2(-86.0, 43.0), sq);
    assert_eq!(t.tau, (0.0, 0.0));
    let back = after(
        &flat,
        &[drag_edit(&flat, &LEAN_FRAME, &t).expect("an edit")],
    );
    let a = Angles::of(&View::of(&back));
    assert!(
        a.tau1.abs() < 1e-9 && a.tau2.abs() < 1e-9,
        "back where it started: {a:?}"
    );
    // γ kept through a tilt.
    let turned = plane(&view(0.0, 0.0, 30.0, 1.0), [0.0; 3]);
    let mut t = Drag::start(Touch::Tilt, &turned, &LEAN_FRAME);
    t.moved(vec2(43.0, 0.0), sq);
    let edit = drag_edit(&turned, &LEAN_FRAME, &t).expect("a tilt");
    let a = Angles::of(&View::of(&after(&turned, &[edit])));
    assert!(
        (a.tau1 - 45.0).abs() < 1e-9 && (a.gamma - 30.0).abs() < 1e-9,
        "{a:?}"
    );
}

#[test]
fn mock_compass_cube_easing() {
    assert!((ease_factor(1.0 / 60.0) - (1.0 - 0.0016f64.powf(1.0 / 60.0))).abs() < 1e-15);
    assert_eq!(ease_factor(0.125), ease_factor(0.05), "dt capped at 0.05 s");
    assert!(ease_factor(0.05) > ease_factor(0.049));
    assert_eq!(ease_factor(-1.0), 0.0);
    assert_eq!(ease(0.0, 1.0, 0.5), 0.5);
    assert_eq!(
        ease(0.0, 2.0 * EASE_SNAP, 0.5),
        2.0 * EASE_SNAP,
        "snapped at the cut"
    );
    assert_eq!(ease(0.0, 4.0 * EASE_SNAP, 0.5), 2.0 * EASE_SNAP);
    // γ the short way round: 170° to −170° passes 180°.
    let from = Shown::of(&plane(&view(0.0, 0.0, 170.0, 1.0), [0.0; 3]), &LEAN_FRAME);
    let to = Shown::of(&plane(&view(0.0, 0.0, -170.0, 1.0), [0.0; 3]), &LEAN_FRAME);
    let k = ease_factor(1.0 / 60.0);
    let next = Shown::eased(Some(from), to, 1.0 / 60.0);
    let want = 170f64.to_radians() + 20f64.to_radians() * k;
    assert!(
        (next.view.gamma - want).abs() < 1e-12,
        "{}",
        next.view.gamma.to_degrees()
    );
    rejects("γ the long way round", || {
        assert!((next.view.gamma - (170f64.to_radians() - 340f64.to_radians() * k)).abs() < 1e-12)
    });
    // The tilts and the point, at dt = 1/60 s and at the cap: a headless frame of 0.125 s eases as 0.05 s.
    let flat = Shown::of(
        &plane(&view(0.0, 0.0, 0.0, 1.0), [0.0, 0.0, 0.0]),
        &LEAN_FRAME,
    );
    let tilted = Shown::of(
        &plane(&view(30.0, -20.0, 0.0, 1.0), [0.2, 0.0, 0.5]),
        &LEAN_FRAME,
    );
    for (dt, k) in [(1.0 / 60.0, k), (0.125, ease_factor(0.05))] {
        let next = Shown::eased(Some(flat), tilted, dt);
        assert!(
            (next.view.tau1 - 30f64.to_radians() * k).abs() < 1e-12,
            "{dt}"
        );
        assert!(
            (next.view.tau2 + 20f64.to_radians() * k).abs() < 1e-12,
            "{dt}"
        );
        assert!((next.point[2] - tilted.point[2] * k).abs() < 1e-12, "{dt}");
    }
    let capped = Shown::eased(Some(flat), tilted, 0.125);
    rejects("dt uncapped", || {
        assert!(
            (capped.view.tau1 - 30f64.to_radians() * (1.0 - EASE_BASE.powf(0.125))).abs() < 1e-12
        )
    });
    assert_eq!(
        Shown::eased(None, to, 1.0 / 60.0),
        to,
        "from nothing, at once"
    );
    let mut other = to;
    other.view.d = other.view.a;
    assert_eq!(
        Shown::eased(Some(from), other, 1.0 / 60.0),
        other,
        "a new frame, at once"
    );
}

#[test]
fn mock_compass_cube_eases_the_drawing_and_sends_the_target() {
    let flat = plane(&view(0.0, 0.0, 0.0, 1.0), [0.0; 3]);
    let (mut app, mut h) = app_at(&flat);
    let start = app.console().len();
    let sq = super::compass_support::square(&h);
    let from = on_slice(&drawing(&h, &app));
    drag(&mut h, &mut app, from, vec2(sq.width() / 4.0, 0.0));
    assert_eq!(setfields(&app, start), ["basis"], "one edit");
    let sent: Plane = app.snapshot().sim.plane.clone();
    let target = Angles::of(&View::of(&sent));
    assert!(
        (target.tau1 - 45.0).abs() < 1e-9,
        "the target sent: {target:?}"
    );
    let compass = app.manifold.compass;
    assert!(compass.moving, "still easing");
    let shown = compass.shown.expect("shown").view.tau1.to_degrees();
    assert!(shown > 0.0 && shown < 45.0, "the drawing eases: {shown}");
    rejects("an eased value sent through the contract", || {
        assert!((target.tau1 - shown).abs() < 1e-9)
    });
    settle(&mut h, &mut app);
    let rest = app.manifold.compass.shown.expect("shown").view;
    assert!(
        (rest.tau1.to_degrees() - 45.0).abs() < 1e-9,
        "at rest, the target"
    );
    assert_eq!(
        setfields(&app, start),
        ["basis"],
        "the easing sends nothing"
    );
}

// --- the capture's cases and record (R-451 B8) ------------------------------------------------------------------------

/// The case `case` captured on `01_main`, its record, and the record of the drawing at rest on the case's plane.
fn captured(case: CompassCase) -> (serde_json::Value, serde_json::Value) {
    let (_, rec) = capture::shoot_case(
        super::mock_keyboard::canvas(),
        "01_main",
        &[Step::Compass(case)],
    );
    let rec = rec.expect("a record on 01_main");
    let ((t1, t2, g), depth, mode) = case.parameters();
    // The capture runs the app at launch, under Tip as sheet, the default map.
    let v = View {
        map: engine::contract::sim_config::TiltMap::Sheet,
        ..view(t1, t2, g, 1.0)
    };
    let layout = crate::layout::Layout::new(
        super::support::headless().screen(),
        capture::PIXELS_PER_POINT,
    );
    let sq = compass::square(layout.compass);
    let at_rest = compass::drawing(sq, &plane(&v, [0.0, 0.0, depth]), &v, mode, &free());
    let mut want = compass::record(&at_rest, sq);
    want["pixels_per_point"] = serde_json::json!(capture::PIXELS_PER_POINT);
    (rec, want)
}

/// Asserts the record's polygon is the cycle `want`, within 1e-12.
fn check_polygon(rec: &serde_json::Value, want: &[P3]) {
    let got: Vec<P3> = rec["polygon"]
        .as_array()
        .expect("a polygon")
        .iter()
        .map(p3)
        .collect();
    let n = want.len();
    let near = |a: P3, b: P3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12);
    assert!(
        got.len() == n
            && (0..n).any(|s| {
                (0..n).all(|i| near(got[i], want[(s + i) % n]))
                    || (0..n).all(|i| near(got[i], want[(s + n - i) % n]))
            }),
        "{got:?} for {want:?}"
    );
}

#[test]
fn mock_compass_cube_capture_records_each_case_at_rest() {
    let t = 30f64.to_radians().tan();
    let m = (45.0 * 2f64.sqrt()).to_radians();
    let k = 1.0 - m.cos() / (m.sin() / 2f64.sqrt());
    let cases: [(CompassCase, Vec<P3>, &str); 4] = [
        (
            CompassCase::Slice,
            vec![
                [-1.0, -1.0, 0.25],
                [1.0, -1.0, 0.25],
                [1.0, 1.0, 0.25],
                [-1.0, 1.0, 0.25],
            ],
            "plane ⟂ z_q3",
        ),
        (
            CompassCase::Tilt0,
            vec![
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [1.0, 1.0, 0.0],
                [-1.0, 1.0, 0.0],
            ],
            "γ ",
        ),
        (
            CompassCase::TiltRect,
            vec![
                [1.0, 1.0, t],
                [1.0, -1.0, t],
                [-1.0, -1.0, -t],
                [-1.0, 1.0, -t],
            ],
            "γ ",
        ),
        // Tip as sheet, the default: the turn by m = 45√2° about (e_a − e_b)/√2, normal
        // (−sin m/√2, −sin m/√2, cos m), so the plane meets the edge (−1, y, −1) at y = 1 − cos m/(sin m/√2).
        (
            CompassCase::TiltHex,
            vec![
                [1.0, -1.0, 0.0],
                [1.0, -k, 1.0],
                [-k, 1.0, 1.0],
                [-1.0, 1.0, 0.0],
                [-1.0, k, -1.0],
                [k, -1.0, -1.0],
            ],
            "γ ",
        ),
    ];
    // Each mode by a line only it reads: slice mode's normal, tilt mode's rotation.
    for (case, polygon, mode_line) in cases {
        let (rec, want) = captured(case);
        let lines = rec["readout"].as_array().expect("a readout");
        assert!(
            lines
                .iter()
                .any(|l| l.as_str().is_some_and(|l| l.starts_with(mode_line))),
            "{case:?}: {lines:?}"
        );
        assert_eq!(rec["square"], serde_json::json!([172.0, 172.0]));
        check_polygon(&rec, &polygon);
        assert_eq!(rec, want, "{case:?} recorded at rest");
    }
    // The control: the hexagon case recorded while the compass still eases, a few frames from flat.
    let (rec, _) = captured(CompassCase::TiltHex);
    let flat = view(0.0, 0.0, 0.0, 1.0);
    let mut shown = Shown::of(&plane(&flat, [0.0; 3]), &LEAN_FRAME);
    let target = Shown::of(&plane(&view(45.0, 45.0, 0.0, 1.0), [0.0; 3]), &LEAN_FRAME);
    for _ in 0..3 {
        shown = Shown::eased(Some(shown), target, 0.125);
    }
    let layout = crate::layout::Layout::new(
        super::support::headless().screen(),
        capture::PIXELS_PER_POINT,
    );
    let sq = compass::square(layout.compass);
    let easing = compass::drawing(
        sq,
        &shown.plane(&plane(&flat, [0.0; 3])),
        &shown.view,
        Touch::Tilt,
        &free(),
    );
    let mut early = compass::record(&easing, sq);
    early["pixels_per_point"] = serde_json::json!(capture::PIXELS_PER_POINT);
    rejects("a record taken before the compass is at rest", || {
        assert_eq!(rec, early)
    });
    let (_, none) = capture::shoot_case(super::mock_keyboard::canvas(), "02_stain", &[]);
    assert_eq!(none, None, "no compass on the Stain page");
}

#[test]
fn mock_compass_cube_case_edits_set_the_frame_and_keep_the_rest() {
    let v = view(10.0, -20.0, 30.0, 0.5);
    let mut start = plane(&v, [0.4, -0.3, 0.6]);
    start.z0[0] = 0.123;
    for case in [
        CompassCase::Slice,
        CompassCase::Tilt0,
        CompassCase::TiltRect,
        CompassCase::TiltHex,
    ] {
        let ((t1, t2, g), depth, _) = case.parameters();
        let mut sim = super::support::state(0.0).0;
        sim.slice.frame = LEAN_FRAME;
        sim.plane = start.clone();
        let set = after(&start, &case.edits(&sim));
        let sv = View::of(&set);
        for (i, (got, was)) in set.z0.iter().zip(&start.z0).enumerate() {
            let want = if i == sv.a || i == sv.b {
                0.0
            } else if i == sv.d {
                depth * Z0_HALF_RANGE
            } else {
                *was
            };
            assert_eq!(*got, want, "{case:?}: z₀[{i}]");
        }
        let a = Angles::of(&sv);
        assert!(
            (a.tau1 - t1).abs() < 1e-9 && (a.tau2 - t2).abs() < 1e-9 && (a.gamma - g).abs() < 1e-9,
            "{case:?}: {a:?}"
        );
        assert!((sv.scale - 0.5).abs() < 1e-12, "the scale kept");
        rejects("the scale reset", || {
            assert!((sv.scale - 1.0).abs() < 1e-12)
        });
    }
}

#[test]
fn mock_compass_cube_record_and_write() {
    let sq = Rect::from_min_size(pos2(12.0, 30.0), vec2(172.0, 172.0));
    let v = view(30.0, 0.0, 0.0, 1.0);
    let lock = Lock {
        locked: true,
        z_locked: plane(&v, [0.1, 0.2, 0.05]).z0,
    };
    let d = compass::drawing(sq, &plane(&v, [0.1, 0.2, 0.05]), &v, Touch::Slice, &lock);
    let rec = compass::record(&d, sq);
    assert_eq!(rec["origin"], serde_json::json!([12.0, 30.0]));
    assert_eq!(rec["centre"], serde_json::json!([86.0, 86.0]));
    assert_eq!(f(&rec["s"]), d.iso.s);
    let corner = p2(&rec["corners"][1]);
    let [x, y] = d.iso.at64(CORNERS[1]);
    assert_eq!(corner, [x - 12.0, y - 30.0]);
    let slice = d.slice.as_ref().expect("a slice");
    assert_eq!(rec["fill"], true);
    assert_eq!(rec["grid"], slice.grid.len());
    assert_eq!(
        rec["polygon"].as_array().expect("points").len(),
        slice.points.len()
    );
    let screen = p2(&rec["polygon_screen"][0]);
    let [x, y] = d.iso.at64(slice.points[0]);
    assert_eq!(screen, [x - 12.0, y - 30.0]);
    let at = d
        .items
        .iter()
        .position(|i| *i == Item::Slice)
        .expect("in the order");
    assert_eq!(f(&rec["items"][at]["slice"]), slice.key);
    let edge = d
        .items
        .iter()
        .position(|i| *i != Item::Slice)
        .expect("an edge");
    let Item::Edge {
        from,
        opacity,
        width,
        ..
    } = &d.items[edge]
    else {
        unreachable!()
    };
    assert_eq!(p3(&rec["items"][edge]["edge"][0]), *from);
    assert_eq!(f(&rec["items"][edge]["opacity"]), *opacity);
    assert_eq!(f(&rec["items"][edge]["width"]), *width);
    let [x, y] = d.iso.at64(*from);
    assert_eq!(p2(&rec["items"][edge]["screen"][0]), [x - 12.0, y - 30.0]);
    assert_eq!(rec["labels"][0]["text"], d.labels[0].text);
    assert_eq!(
        p2(&rec["labels"][0]["at"]),
        [
            f64::from(d.labels[0].at.x) - 12.0,
            f64::from(d.labels[0].at.y) - 30.0
        ]
    );
    assert_eq!(
        rec["numbers"].as_array().expect("numbers").len(),
        d.numbers.len()
    );
    assert_eq!(rec["readout"], serde_json::json!(d.readout));
    let pin = d.pin.expect("locked");
    let [x, y] = d.iso.at64(pin);
    assert_eq!(p2(&rec["pin"]), [x - 12.0, y - 30.0]);
    // An edge contact: outlined, not filled.
    let n = compass::drawn_normal(&v).expect("a plane");
    let past = plane(&v, [n[0] * 5.0, n[1] * 5.0, n[2] * 5.0]);
    let contact = compass::record(&compass::drawing(sq, &past, &v, Touch::Slice, &free()), sq);
    assert_eq!(contact["fill"], false);
    assert_eq!(contact["grid"], 0);
    assert_eq!(contact["pin"], serde_json::Value::Null);
    // Written beside the capture, and refused where the directory cannot be made.
    let out = crate::tests::scratch_path::unique(
        None,
        format!("gui-compass-record-{}", std::process::id()),
    );
    let _ = std::fs::remove_dir_all(&out);
    capture::write_compass(&rec, &out).expect("written");
    let back: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join(capture::COMPASS)).expect("read"))
            .expect("json");
    assert_eq!(back, rec);
    let blocked = out.join(capture::COMPASS).join("below");
    let err = capture::write_compass(&rec, &blocked).expect_err("a file in the way");
    assert!(err.starts_with("cannot create"), "{err}");
    std::fs::remove_dir_all(&out).expect("scratch removed");
    rejects("a record at the square's corner, not its centre", || {
        assert_eq!(rec["centre"], serde_json::json!([98.0, 116.0]))
    });
}

#[test]
fn mock_compass_cube_plane_basis_turns_its_helper_at_0_9() {
    let cross = |a: P3, b: P3| -> P3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |a: P3| -> P3 {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        a.map(|x| x / l)
    };
    let basis = |helper: P3, n: P3| -> (P3, P3) {
        let u = unit(cross(helper, n));
        (u, cross(n, u))
    };
    let (up, x) = ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
    // Below |n_y| = 0.9 the vertical is the helper; at it and above, x, as the reference's `Math.abs(nn[1]) < 0.9`.
    for (ny, helper) in [
        (0.9, x),
        (-0.9, x),
        (0.95, x),
        (0.899_999, up),
        (-0.899_999, up),
        (0.0, up),
    ] {
        let n: P3 = [0.0, ny, (1.0f64 - ny * ny).sqrt()];
        assert_eq!(compass::plane_basis(n), basis(helper, n), "n_y = {ny}");
    }
    let n = [0.0, 0.9, 0.19f64.sqrt()];
    rejects("the vertical as the helper at 0.9", || {
        assert_eq!(compass::plane_basis(n), basis(up, n))
    });
}

// --- labels on every edge, the colours, the turn, and the pin and a corner contact as painted -------------------------

#[test]
fn mock_compass_cube_an_edge_label_stands_out_from_the_centre() {
    let iso = Iso::fit(square172());
    for (i, j) in EDGES {
        let edge = [CORNERS[i], CORNERS[j]];
        let l = compass::edge_label(&iso, edge, "x".to_owned(), false);
        let ([ax, ay], [bx, by]) = (iso.at64(edge[0]), iso.at64(edge[1]));
        let (mx, my) = ((ax + bx) / 2.0, (ay + by) / 2.0);
        let (ox, oy) = (f64::from(l.at.x) - mx, f64::from(l.at.y) - my);
        // LABEL_OUT from the edge's middle, square to the edge.
        assert!((ox.hypot(oy) - compass::LABEL_OUT).abs() < 1e-3, "{edge:?}");
        assert!((ox * (bx - ax) + oy * (by - ay)).abs() < 1e-3, "{edge:?}");
        let (px, py) = (-(by - ay), bx - ax);
        let towards = (mx - iso.cx) * px + (my - iso.cy) * py;
        if towards == 0.0 {
            // An edge pointing exactly at the centre, as (−1, −1, −1)–(−1, 1, −1): its own left-hand normal, (−dy, dx).
            assert!(ox * px + oy * py > 0.0, "{edge:?}: {ox}, {oy}");
        } else if towards.abs() > 1e-9 {
            assert!(
                (mx - iso.cx) * ox + (my - iso.cy) * oy > 0.0,
                "{edge:?} labelled inward: {ox}, {oy}"
            );
        }
        // Between, an edge pointing at the centre to within rounding: either side.
    }
    let vertical = [CORNERS[0], CORNERS[2]];
    assert_eq!(vertical, [[-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0]]);
    let l = compass::edge_label(&iso, vertical, "x".to_owned(), false);
    assert!(
        f64::from(l.at.x) > iso.cx,
        "right of the vertical edge: {l:?}"
    );
    let inward = compass::edge_label(&iso, compass::WIDTH_EDGE, "x".to_owned(), false);
    rejects("a label inward of its edge", || {
        assert!(f64::from(inward.at.y) < iso.cy)
    });
}

#[test]
fn mock_compass_cube_colours_from_the_dark_theme() {
    let v = eframe::egui::Visuals::dark();
    let (dark, light) = compass::fill_tones(&v);
    assert_eq!(
        (dark, light),
        (v.selection.bg_fill, v.selection.stroke.color)
    );
    assert_ne!(dark, light);
    let rgb = |c: eframe::egui::Color32| [c.r(), c.g(), c.b()];
    assert_eq!(rgb(compass::fill_colour(&v, 0.0)), rgb(dark));
    assert_eq!(rgb(compass::fill_colour(&v, 1.0)), rgb(light));
    let half = compass::fill_colour(&v, 0.5);
    for (k, got) in rgb(half).into_iter().enumerate() {
        let (a, b) = (f64::from(rgb(dark)[k]), f64::from(rgb(light)[k]));
        assert_eq!(got, (a + (b - a) * 0.5) as u8, "channel {k}");
    }
    assert_eq!(compass::label_colour(&v, true), v.hyperlink_color);
    assert_eq!(compass::label_colour(&v, false), v.strong_text_color());
    assert_eq!(compass::plane_colour(&v), v.selection.stroke.color);
    assert_eq!(
        compass::edge_colour(&v),
        v.widgets.noninteractive.fg_stroke.color
    );
    rejects("the fill's tones swapped", || {
        assert_eq!(rgb(compass::fill_colour(&v, 0.0)), rgb(light))
    });
}

#[test]
fn mock_compass_cube_turn_between_takes_the_short_way() {
    use std::f64::consts::PI;
    let d = |a: f64, b: f64| compass::turn_between(a.to_radians(), b.to_radians()).to_degrees();
    assert!(
        (d(170.0, -170.0) + 20.0).abs() < 1e-9,
        "{}",
        d(170.0, -170.0)
    );
    assert!((d(-170.0, 170.0) - 20.0).abs() < 1e-9);
    assert!((d(30.0, 10.0) - 20.0).abs() < 1e-9);
    assert!((d(10.0, 30.0) + 20.0).abs() < 1e-9);
    // Half a turn is +π, in (−π, π].
    assert_eq!(compass::turn_between(PI, 0.0), PI);
    rejects("the long way round", || {
        assert!((d(170.0, -170.0) - 340.0).abs() < 1e-9)
    });
}

#[test]
fn mock_compass_cube_paints_the_pin_and_a_corner_contact() {
    use crate::explore::compass::PINNED;
    use crate::explore::lock::GOLD;
    use eframe::egui::Shape;
    let v = view(-45.0, -45.0, 0.0, 1.0);
    // z₀ far along the normal (1, 1, 1): the offset clamps to √3, the contact the corner (1, 1, 1).
    let mut past = plane(&v, [3.0, 3.0, 3.0]);
    let (mut app, mut h) = app_at(&past);
    let d = drawing(&h, &app);
    let slice = d.slice.clone().expect("the contact");
    assert_eq!(slice.points, [[1.0, 1.0, 1.0]], "the corner contact");
    let shapes = super::compass_support::compass_shapes(&mut h, &mut app);
    super::compass_support::check_painted(&shapes, &d);
    // Locked: the pin's stalk, dot and head, and "pinned" beside the head.
    past.z0 = plane(&v, [0.2, 0.1, -0.3]).z0;
    let (mut app, mut h) = app_at(&past);
    app.set_field(crate::explore::manifold_view::lock_edit(Lock {
        locked: true,
        z_locked: past.z0,
    }));
    let _ = h.frame(&mut app, Vec::new());
    settle(&mut h, &mut app);
    let d = drawing(&h, &app);
    let centre = d.iso.at(d.pin.expect("locked"));
    let head = centre - vec2(0.0, 18.0);
    let shapes = super::compass_support::compass_shapes(&mut h, &mut app);
    let close = |a: Pos2, b: Pos2| (a - b).length() < 1e-3;
    assert!(shapes.iter().any(|s| matches!(s, Shape::Circle(c)
        if c.fill == GOLD && c.radius == 5.0 && close(c.center, head))));
    assert!(shapes
        .iter()
        .any(|s| matches!(s, Shape::LineSegment { points, stroke }
        if stroke.color == GOLD && close(points[0], centre) && close(points[1], head))));
    let text = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Text(t) if t.galley.text() == PINNED => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("the pin's label");
    assert!((text.left() - (head.x + 8.0)).abs() < 1e-3, "{text:?}");
    assert!((text.center().y - head.y).abs() < 1e-3, "{text:?}");
    rejects("the head below the pin", || {
        assert!(shapes.iter().any(|s| matches!(s, Shape::Circle(c)
            if c.radius == 5.0 && close(c.center, centre + vec2(0.0, 18.0)))))
    });
}
