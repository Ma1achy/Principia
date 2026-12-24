//! The equilateral preset of the side-ratio plane, picked as the chart picker picks it. Pass criteria, written before the
//! run:
//!
//! - At an odd 33 × 33 grid the preset's centre pixel is the equilateral triangle: its side ratios are exactly `(1, 1)`,
//!   its three separations are equal within 1e-12, and at every pixel that is a system the stored kinetic energy is 0.
//!   Controls: the pixel beside the centre is not equilateral; the `(L_z, E)` preset, whose starts move, is not at rest.
//! - A pixel's decoded triangle has the pixel's own side ratios within 1e-12, `r₂₃/r₁₃` across and `r₂₃/r₁₂` up. Control:
//!   the two read the other way round.
//! - In the real app with the preset picked, the pointer on a pixel right of and below the centre and the Inspector opened,
//!   the readout row and the measurements each show that pixel's two ratios to four decimals under
//!   [`SIDE_RATIOS`](crate::windows::inspector::readouts::SIDE_RATIOS). Control: the ratios swapped.
//! - Of a 24 × 24 lattice of points over the figure, every one whose surroundings (half a texel of the coarsest quad,
//!   1/16 of a ratio, each way) hold no triangle is the window's clear colour, and over nine tenths of those whose
//!   surroundings are all triangles are not. Control: the same reading of the figure mirrored left to right.
//! - The masses row edits the key's masses and keeps the chart. Control: the free-fall plane's key.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{pos2, Event};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::contract::view_ui::Window;
use engine::field::{Cpu, Field, FieldBackend};
use engine::hover::{trace, HoverKey, Trace};
use engine::outcome_presets::{masses_edit, Preset};
use engine::quadtree::march::Threaded;

use super::support::{frame_texts, headless, rejects_with};
use crate::app::App;
use crate::capture::{render_frame_on, write, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::headless::Headless;
use crate::real::{start, RealCanvas};
use crate::side::RealSide;
use crate::windows::inspector::readouts::{side_ratios, SIDE_RATIOS};

const N: usize = 33;

fn traced(sim: &SimConfig, texel: [usize; 2]) -> Trace {
    let key = HoverKey {
        sim: sim.clone(),
        size: [N, N],
        texel,
        budget: Some(1),
        gap: f64::MAX,
        view: [0.0, 0.0, 1.0, 1.0],
        start: None,
    };
    trace(&key, &|| false).expect("a trace")
}

/// `[r₁₂, r₂₃, r₁₃]`, bodies counted from 1.
fn sides(t: &Trace) -> [f64; 3] {
    let r = t.ic64.r;
    [(0, 1), (1, 2), (0, 2)]
        .map(|(j, k): (usize, usize)| (r[j][0] - r[k][0]).hypot(r[j][1] - r[k][1]))
}

fn check_centre(texel: [usize; 2]) {
    let t = traced(&Preset::SideRatio.sim(), texel);
    let [a, b, c] = sides(&t);
    assert!(
        t.uv == [1.0, 1.0] && (a - b).abs() < 1e-12 && (a - c).abs() < 1e-12,
        "pixel {texel:?} at {:?} is no equilateral triangle: {a} {b} {c}",
        t.uv
    );
}

fn check_rest(preset: Preset) {
    let mut sim = preset.sim();
    sim.horizon.t = 1.0;
    let stored = Cpu.stored(&sim, [N, N]).expect("the field");
    let moving = stored
        .records
        .iter()
        .filter(|r| f64::from(r.ic.K_0) != 0.0)
        .count();
    assert_eq!(moving, 0, "{moving} starts of {} move", preset.id());
}

#[test]
fn equilateral_preset_centre_is_the_equilateral_triangle_at_rest() {
    check_centre([N / 2, N / 2]);
    rejects_with("the pixel beside it", "is no equilateral triangle", || {
        check_centre([N / 2 + 1, N / 2])
    });
    check_rest(Preset::SideRatio);
    rejects_with("a preset whose starts move", "move", || {
        check_rest(Preset::LzEnergy)
    });
}

fn check_pixels(swap: bool) {
    for texel in [[7, 7], [20, 12], [14, 20], [31, 24]] {
        let t = traced(&Preset::SideRatio.sim(), texel);
        let [r12, r23, r13] = sides(&t);
        let mut got = [r23 / r13, r23 / r12];
        if swap {
            got.reverse();
        }
        assert!(
            (0..2).all(|k| (got[k] - t.uv[k]).abs() < 1e-12),
            "pixel {texel:?} is at {:?} and its sides have the ratios {got:?}",
            t.uv
        );
    }
}

#[test]
fn equilateral_preset_pixels_have_their_own_side_ratios() {
    check_pixels(false);
    rejects_with("the ratios swapped", "its sides have the ratios", || {
        check_pixels(true)
    });
}

/// The real app with the preset picked and its field computed on the CPU at 16 samples a quad to `t = 2`.
fn app() -> (App<RealSide>, Headless, Arc<RealCanvas>) {
    app_at(16, 2.0, headless())
}

/// [`app`] at `n` samples a quad to `t`, on the screen `h`.
fn app_at(n: usize, t: f64, mut h: Headless) -> (App<RealSide>, Headless, Arc<RealCanvas>) {
    let (mut sim, render) = start();
    sim.horizon.t = t;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let side =
        RealSide::with_canvas(sim, render, canvas.clone()).following(Threaded::new(Arc::new(Cpu)));
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(n);
    app.windows.run.refine = false;
    app.windows.run.motion = false;
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Chart(Preset::SideRatio.sim().chart)),
        no_history: false,
    });
    (app, h, canvas)
}

/// Frames until `done` holds, at most five minutes.
fn until(
    app: &mut App<RealSide>,
    h: &mut Headless,
    what: &str,
    done: impl Fn(&mut App<RealSide>) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(300);
    while !done(app) {
        assert!(Instant::now() < end, "{what} never came");
        let _ = h.frame(app, Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn on_the_plane(app: &mut App<RealSide>) -> bool {
    app.side()
        .hover_trace()
        .is_some_and(|d| matches!(d.key.sim.chart.id, ChartId::SideRatio { .. }))
}

#[test]
fn equilateral_preset_inspector_shows_the_two_side_ratios() {
    let (mut app, mut h, _canvas) = app();
    let field = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT).field;
    // (1.3, 0.8) of the window [0, 2]²: a triangle, and no two of its sides alike.
    let at = pos2(
        field.min.x + 0.65 * field.width(),
        field.max.y - 0.4 * field.height(),
    );
    let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
    until(&mut app, &mut h, "the pixel's trace", on_the_plane);
    until(&mut app, &mut h, "the pixel's sample", |a| {
        a.trajectory.first().is_some()
    });
    let uv = app
        .side()
        .hover_trace()
        .and_then(|d| d.result.as_ref().ok())
        .expect("a trace")
        .uv;
    assert!(
        (uv[0] - 1.3).abs() < 0.1 && (uv[1] - 0.8).abs() < 0.1,
        "the pointer is on {uv:?}"
    );
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let texts = frame_texts(&mut h, &mut app);
    let ic = app.windows.inspector.ic.expect("the picked IC");
    let row = crate::windows::inspector::readouts::row(&ic, None, None);
    let measured = crate::windows::inspector::measurements::rows(&ic);
    let check = |want: String| {
        let of = |rows: Vec<(String, String)>| {
            rows.into_iter()
                .find(|(n, _)| n == SIDE_RATIOS)
                .map(|(_, v)| v)
        };
        let row = row.iter().map(|(n, v)| (n.to_string(), v.clone()));
        assert_eq!(of(row.collect()), Some(want.clone()), "the readout row");
        assert_eq!(of(measured.clone()), Some(want.clone()), "the measurements");
        assert!(
            texts.contains(&want),
            "{want} is not on the screen: {texts:?}"
        );
    };
    check(side_ratios(uv));
    rejects_with("the ratios swapped", "the readout row", || {
        check(side_ratios([uv[1], uv[0]]))
    });
}

/// Whether every point within `1/16` of the ratios `(p, q)` is a triangle, or none is; `None` where some are.
fn surroundings([p, q]: [f64; 2]) -> Option<bool> {
    let triangle = |p: f64, q: f64| {
        let s = [p * q, q, p];
        p > 0.0 && q > 0.0 && (0..3).all(|k| 2.0 * s[k] <= s.iter().sum::<f64>())
    };
    let steps = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|x| x / 16.0);
    let held = steps
        .iter()
        .flat_map(|dp| steps.iter().map(move |dq| (dp, dq)))
        .filter(|(dp, dq)| triangle(p + **dp, q + **dq))
        .count();
    // Every point of the diagonal is a triangle, and near the origin they are a cusp thinner than the steps.
    let r = 1.0 / 16.0;
    let diagonal = p.max(q) - r <= p.min(q) + r && p.min(q) + r > 0.0;
    match held {
        0 if !diagonal => Some(false),
        25 => Some(true),
        _ => None,
    }
}

#[test]
fn equilateral_preset_draws_no_triangle_as_the_canvas() {
    let (mut app, mut h, canvas) = app();
    // The lines (contours, landmarks, the collinear edge) draw over a blank cell by design; off, the lattice reads the
    // field.
    app.lines.visible = false;
    app.lines.landmarks = false;
    app.lines.equator = false;
    let field = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT).field;
    let centre = field.center();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(centre)]);
    until(&mut app, &mut h, "the preset's field", on_the_plane);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(pos2(1.0, 1.0))]);
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    let clear = crate::app::clear_colour(&h.ctx.global_style().visuals);
    let read = |mirror: bool| {
        let (mut out, mut out_clear, mut inside, mut inside_clear) = (0, 0, 0, 0);
        for j in 0..24 {
            for i in 0..24 {
                let (s, t) = ((i as f64 + 0.5) / 24.0, (j as f64 + 0.5) / 24.0);
                let of = surroundings([2.0 * if mirror { 1.0 - s } else { s }, 2.0 * t]);
                let x = (f64::from(field.min.x) + s * f64::from(field.width()))
                    * f64::from(PIXELS_PER_POINT);
                let y = (f64::from(field.max.y) - t * f64::from(field.height()))
                    * f64::from(PIXELS_PER_POINT);
                let at = 4 * (y as usize * shot.size[0] as usize + x as usize);
                let is_clear = shot.rgba[at..at + 3] == [clear.r(), clear.g(), clear.b()];
                if of == Some(false) {
                    out += 1;
                    out_clear += usize::from(is_clear);
                } else if of == Some(true) {
                    inside += 1;
                    inside_clear += usize::from(is_clear);
                }
            }
        }
        assert!(
            out > 60 && inside > 60,
            "{out} outside, {inside} inside: too few to tell"
        );
        assert!(
            out_clear == out && 10 * inside_clear < inside,
            "{out_clear} of {out} no triangles and {inside_clear} of {inside} triangles are the canvas"
        );
    };
    read(false);
    rejects_with("the figure mirrored", "are the canvas", || read(true));
}

#[test]
fn equilateral_preset_masses_edit_keeps_the_chart() {
    let check = |sim: &SimConfig| {
        let Some(SimField::Chart(chart)) = masses_edit(sim, [3.0, 4.0, 5.0]) else {
            panic!("the masses make no edit")
        };
        assert_eq!(
            chart.id,
            ChartId::side_ratio([3.0, 4.0, 5.0]).expect("masses"),
            "the edit left the side-ratio plane"
        );
        assert_eq!(chart.window, Preset::SideRatio.window(), "the window moved");
    };
    check(&Preset::SideRatio.sim());
    rejects_with("the free-fall plane", "left the side-ratio plane", || {
        check(&Preset::FreeFall.sim())
    });
}

/// The preset with the pointer on a pixel, then the Inspector on that pixel. It writes pictures and judges nothing, so
/// it is ignored: `PRIN_SHOT_DIR=<dir> cargo test --release -p gui --lib equilateral_preset_shots -- --ignored`.
#[test]
#[ignore = "writes screenshots under PRIN_SHOT_DIR"]
fn equilateral_preset_shots() {
    let dir = std::env::var_os("PRIN_SHOT_DIR").expect("PRIN_SHOT_DIR names the directory");
    let (mut app, mut h, canvas) = app_at(64, 50.0, Headless::new(SIZE, PIXELS_PER_POINT));
    let field = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT).field;
    until(&mut app, &mut h, "the settled field", |a| {
        a.side().refinement().is_some_and(|r| r.settled())
    });
    let at = pos2(
        field.min.x + 0.65 * field.width(),
        field.max.y - 0.4 * field.height(),
    );
    let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
    until(&mut app, &mut h, "the pixel's trace", on_the_plane);
    until(&mut app, &mut h, "the pixel's sample", |a| {
        a.trajectory.first().is_some()
    });
    let shoot = |app: &mut App<RealSide>, h: &mut Headless, name: &str| {
        for _ in 0..8 {
            let _ = h.frame(app, Vec::new());
        }
        let _ = render_frame_on(canvas.as_ref(), app, h);
        canvas.wait();
        let shot = render_frame_on(canvas.as_ref(), app, h);
        write(&shot, &std::path::Path::new(&dir).join(name)).expect("written");
    };
    shoot(&mut app, &mut h, "side_ratio_plane");
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    shoot(&mut app, &mut h, "side_ratio_inspector");
}
