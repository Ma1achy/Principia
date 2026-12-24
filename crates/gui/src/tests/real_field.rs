//! The real field in the window: the app on the real engine shows the field `engine::field` computes. The root quad of
//! the start chart at N = 16 has the stored outcome histogram, and the mock's field swapped in for it does not, nor does
//! the same quad offset by one texel; the
//! real side's canvas draws each sample's swatch where its field point lies in the figure, the bottom row at the
//! bottom. The capture shoots the origin slice of z_α × z_β, its field computed from that state. Each check also runs
//! on an input it must reject (through `rejects`).

use engine::contract::sample::{Sample, Start};
use std::sync::{Arc, Mutex};

use eframe::egui;
use engine::contract::interface::EngineInterface;
use engine::contract::legend::SWATCHES;
use engine::contract::sim_config::{SimConfig, Window};
use engine::field::{Cpu, Field, FieldBackend, FieldError, Outcome};
use engine::quadtree::Quad;
use engine::render::lines::model::{
    Animation, ArrowShape, ArrowSpacing, Arrows, Colouring, Length, Library, LineRef, TimeTicks,
    Trace, TraceKind, TraceLook, TRACE,
};

use super::support::rejects;
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::cli::real::open_capture;
use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{View, AXES};
use crate::explore::trace_draw::TraceStyle;
use crate::headless::Headless;
use crate::mock::field::MockField;
use crate::real::{capture_view, compute, start, RealCanvas};
use crate::side::{EngineSide, RealSide};

/// The fixed frame: the root quad of the start chart, 16 × 16 texels.
const FRAME: [usize; 2] = [16, 16];

/// The `state` codes (payload §2).
const ESCAPE: u32 = 0;
const BOUNDED: u32 = 1;
const COLLISION: u32 = 2;

/// The fixed frame's histogram, `(state, detail, samples)`: 248 samples a triple ejection (`escape`, `detail` 3), 6
/// bounded at the horizon of 50 and 2 a collision of pair 1 (bodies 1 and 3), no failure of any kind.
///
/// The start chart, "z_α × z_β", runs along `z_β`: its 16 × 16 samples sit 2.0 rad across in `β` about `π/2`
/// under the periodic `β` link, and this is that plane's histogram.
///
/// Restored under escape-live-label's default, the Fewbody rule with the label live: the 248 triple ejections and the
/// two collisions are unchanged; the 4 single-body escapes (body 1) the closure rule labelled by `t = 50` are not yet
/// labelled by Fewbody's tidal test there, and read `bounded` (6 in all).
const STORED: &[(u32, u32, usize)] = &[(ESCAPE, 3, 248), (BOUNDED, 0, 6), (COLLISION, 1, 2)];

/// The fixed frame's outcomes, top row first, as [`outcome_map`] writes them. The histogram alone does not tell the quad
/// from its neighbour one texel over: measured, the quad offset by one texel has the same histogram (the pattern
/// shifted a texel, the new column the old one's colour), so the position of each outcome is stored too.
const STORED_MAP: &str = "dddddddd......dd
dddddddddddddddd
dddddddddddd1ddd
dddddddddddddddd
dddddddddddddddd
ddddddddddddddd1
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
dddddddddddddddd
";

/// Asserts that `field`'s histogram and map are the stored ones.
fn check_histogram(field: &Field) {
    assert_eq!(
        outcome_map(field),
        STORED_MAP,
        "the frame's map is not the stored one"
    );
    let got: Vec<(u32, u32, usize)> = field
        .histogram()
        .into_iter()
        .map(|(o, n)| (o.state, o.detail, n))
        .collect();
    assert_eq!(got, STORED, "the frame's histogram is not the stored one");
}

/// The field's outcomes as text, top row first: '.' bounded, a digit a collision's pair, a letter an escape.
fn outcome_map(field: &Field) -> String {
    (0..FRAME[1])
        .rev()
        .map(|y| {
            (0..FRAME[0])
                .map(|x| match field.at(x, y) {
                    Outcome { state: BOUNDED, .. } => '.',
                    Outcome {
                        state: COLLISION,
                        detail,
                    } => char::from(b'0' + detail as u8),
                    Outcome {
                        state: ESCAPE,
                        detail,
                    } => char::from(b'a' + detail as u8),
                    _ => '?',
                })
                .collect::<String>()
                + "\n"
        })
        .collect()
}

#[test]
fn the_real_frame_has_the_stored_histogram() {
    let (sim, _) = start();
    let quad = Quad::root(FRAME[0]);
    let field = compute(&Cpu, &quad.sim(&sim), quad.size()).expect("the real field");
    let map = outcome_map(&field);
    eprintln!(
        "the frame, top row first ('.' bounded, a digit a collision's pair, a letter an escape: a to c the \
         escaper's body, d a triple ejection):\n{map}"
    );
    check_histogram(&field);
    let mock = compute(&MockField, &sim, FRAME).expect("the mock's field");
    rejects("the mock's field", || check_histogram(&mock));
    // The same quad one texel to the right: a window shifted by a texel's width in the plane's frame.
    let mut shifted = quad.sim(&sim);
    shifted.chart.window.centre[0] += 2.0 * shifted.chart.window.half[0] / FRAME[0] as f64;
    let offset = compute(&Cpu, &shifted, quad.size()).expect("the offset field");
    eprintln!("the quad offset by one texel:\n{}", outcome_map(&offset));
    rejects("the quad offset by one texel", || check_histogram(&offset));
}

/// Asserts that the horizon `t` is the kernel's default.
fn check_default_horizon(t: f64) {
    let default = engine::contract::sim_uniforms::SimUniforms::default().t_horizon;
    assert_eq!(t, default, "the horizon is not the default");
}

/// The start state's horizon is the kernel's default.
#[test]
fn the_start_horizon_is_the_default() {
    let (sim, _) = start();
    check_default_horizon(sim.horizon.t);
    rejects("half the start horizon", || {
        check_default_horizon(sim.horizon.t / 2.0)
    });
}

/// A 2 × 2 field, rows from the bottom: collision 1–2 then bounded; bounded then the triple collision.
fn quadrants() -> Field {
    let o = |state, detail| Outcome { state, detail };
    Field {
        size: [2, 2],
        outcomes: vec![
            o(COLLISION, 2),
            o(BOUNDED, 0),
            o(BOUNDED, 0),
            o(COLLISION, 3),
        ],
    }
}

/// The app on the real side drawing `field`, one frame rendered: the pixels, and the canvas, for its placement.
fn drawn(field: &Field) -> (Vec<u8>, Arc<RealCanvas>) {
    let canvas = Arc::new(RealCanvas::open(field).expect("a GPU adapter for the real canvas"));
    let (sim, render) = start();
    let mut app = App::new(RealSide::with_canvas(sim, render, canvas.clone()), FORMAT);
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let _ = headless.frame(&mut app, Vec::new());
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut headless);
    (shot.rgba, canvas)
}

/// Asserts that the pixels `rgba`, drawn at `canvas`'s placement, show [`quadrants`]: at each field point `(s, t)`,
/// `t` up, the swatch of the sample there.
fn check_quadrants(rgba: &[u8], canvas: &RealCanvas) {
    let p = canvas.placement();
    let [w, h] = SIZE.map(|n| n as f32);
    for (s, t, k) in [(0.4, 0.4, 1), (0.6, 0.4, 0), (0.4, 0.6, 0), (0.6, 0.6, 4)] {
        let x = (p.centre[0] + (2.0 * s - 1.0) * p.half[0] + 1.0) / 2.0 * w;
        let y = (1.0 - (p.centre[1] + (2.0 * t - 1.0) * p.half[1])) / 2.0 * h;
        let i = (y as usize * SIZE[0] as usize + x as usize) * 4;
        assert_eq!(
            rgba[i..i + 3],
            SWATCHES[k].srgb8,
            "the pixel at field point ({s}, {t}) is not its sample's swatch"
        );
    }
}

#[test]
fn the_real_canvas_draws_each_sample_where_it_lies() {
    let (rgba, canvas) = drawn(&quadrants());
    check_quadrants(&rgba, &canvas);
    let mut flipped = quadrants();
    flipped.outcomes.rotate_left(2);
    let (rgba, canvas) = drawn(&flipped);
    rejects("the field drawn upside down", || {
        check_quadrants(&rgba, &canvas)
    });
}

/// A backend that integrates nothing: it records each sim key it is asked a field of, and answers all bounded.
#[derive(Default)]
struct Recording(Mutex<Vec<SimConfig>>);

impl FieldBackend for Recording {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        self.0.lock().expect("the record's lock").push(sim.clone());
        let bounded = Outcome {
            state: BOUNDED,
            detail: 0,
        };
        Ok(Field {
            size,
            outcomes: vec![bounded; size[0] * size[1]],
        })
    }
}

/// Asserts that `sim` is the origin slice of z_α × z_β: the chart on those two axes at scale 1 over its default
/// window, `τ₁ = τ₂ = γ = 0`, and every component of `z₀` 0.
fn check_origin_slice(sim: &SimConfig) {
    let view = View::read(sim);
    assert_eq!(
        (AXES[view.a], AXES[view.b]),
        ("z_α", "z_β"),
        "not the chart z_α × z_β"
    );
    assert_eq!(
        (view.tau1, view.tau2, view.gamma),
        (0.0, 0.0, 0.0),
        "the plane is tilted or turned"
    );
    assert_eq!(view.scale, 1.0, "the plane is zoomed");
    assert_eq!(sim.chart.window, Window::SQUARE, "not the default window");
    assert_eq!(sim.plane.z0, [0.0; 8], "a slice offset is not 0");
}

/// Asserts that the capture's one field was computed from `shown`, the state its app shows, and that `shown` is the
/// origin slice.
fn check_capture(computed: &[SimConfig], shown: &SimConfig) {
    assert_eq!(
        computed,
        std::slice::from_ref(shown),
        "the field was not computed, once, from the state the app shows"
    );
    check_origin_slice(shown);
}

/// The capture's side holds the origin slice of z_α × z_β and its field is computed from that state.
#[test]
fn the_capture_shoots_the_origin_slice() {
    let backend = Recording::default();
    let (mut side, _canvas) = open_capture(&backend, [1, 1], None).expect("the capture's side");
    let computed = backend.0.lock().expect("the record's lock").clone();
    let shown = side.engine().snapshot().sim;
    check_capture(&computed, &shown);
    assert_eq!(shown, capture_view().0);
    // The controls: a capture reading the start state, for its field, for its panels, and for both; no field; a tilt.
    let (opening, _) = start();
    rejects("a field computed from the start state", || {
        check_capture(std::slice::from_ref(&opening), &shown)
    });
    rejects("an app showing the start state", || {
        check_capture(&computed, &opening)
    });
    rejects("the start state throughout", || {
        check_capture(std::slice::from_ref(&opening), &opening)
    });
    rejects("no field computed", || check_capture(&[], &shown));
    let mut tilted = shown.clone();
    let angles = Angles {
        tau1: 30.0,
        tau2: 0.0,
        gamma: 0.0,
    };
    (tilted.plane.q1, tilted.plane.q2) = angles.apply(View::read(&shown)).basis();
    rejects("a tilted plane", || check_origin_slice(&tilted));
}

// ── a refused horizon is shown where the picture would be ────────────────────────────────────────────────────────

/// Panics unless the app on the real engine, on page `mode`, its horizon set to `t` then back to the one it started at, shows what the criterion
/// says. At `t = 300`, past the cap of 200: the message "horizon 300 · cap 200" is drawn, `failure` holds it, no frame
/// panics, and the horizon edit was taken (the sim key reads 300, so the setting stays editable). Back at the start: no
/// message, no failure. At a `t` the engine runs, the first half of this fails, which is the control.
fn check_refused_horizon_shown(t: f64, mode: Mode) {
    use super::support::{frame_texts, headless};
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::Horizon;

    let (sim, render) = start();
    let start = sim.horizon.t;
    let side = RealSide::new(sim, render)
        .following(crate::real::paced::Paced::new())
        .tracing_hover_inline();
    let mut app = App::new(side, FORMAT);
    app.view.mode = mode;
    let mut h = headless();
    let set = |app: &mut App<RealSide>, t: f64| {
        app.set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
            no_history: false,
        });
    };
    let message = format!("horizon {t} · cap 200");
    assert!(
        !frame_texts(&mut h, &mut app).contains(&message),
        "the message is drawn before the horizon is set"
    );
    set(&mut app, t);
    for _ in 0..4 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let shown = frame_texts(&mut h, &mut app);
    assert!(
        shown.contains(&message),
        "no `{message}` where the picture would be, in {shown:?}"
    );
    assert_eq!(app.side().failure(), Some(message.clone()));
    assert_eq!(
        app.side().engine().snapshot().sim.horizon.t,
        t,
        "the horizon edit was not taken"
    );
    set(&mut app, start);
    for _ in 0..4 {
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(
        app.side().failure(),
        None,
        "the message stays at the start horizon"
    );
    assert!(!frame_texts(&mut h, &mut app).contains(&message));
}

#[test]
fn a_refused_horizon_is_shown_where_the_picture_would_be_and_the_app_runs_on() {
    for mode in [Mode::Explore, Mode::Stain] {
        check_refused_horizon_shown(300.0, mode);
        rejects("a horizon the engine runs", || {
            check_refused_horizon_shown(150.0, mode)
        });
    }
}

// ── the quad on the screen ────────────────────────────────────────────────────────────────────────────────────────

/// The quad mappings' tests. Pass criteria, written before the runs:
///
/// - The screen's corners of the figure: in a 200 × 100 viewport with the figure at centre `(0.25, −0.125)`,
///   half `(0.5, 0.5)` (exact in f32), view `(0, 0)` is at pixel `(75, 81.25)` and `(1, 1)` at `(175, 31.25)`, rows from
///   the top.
/// - Pixel ↔ view and texel ↔ pixel invert each other to within 1e-9 pixels on a grid, through a pan and a zoom of the
///   view, for every texel at N = 16; the first texel's centre is at pixel `(78.125, 79.6875)` under the identity map.
/// - The placement the quad is drawn at puts the field's lower left corner where the chain puts the quad's lower left
///   corner, to within 1e-6 in normalised device coordinates, and a pan moves it.
mod quad_screen {
    use engine::quadtree::{Quad, ViewMap};

    use crate::layout::Placement;
    use crate::real::quadtree::{
        pixel_to_texel, pixel_to_view, quad_placement, texel_to_pixel, view_to_pixel,
    };
    use crate::tests::support::rejects;

    const VIEWPORT: [f64; 2] = [200.0, 100.0];
    const FIGURE: Placement = Placement {
        centre: [0.25, -0.125],
        half: [0.5, 0.5],
    };

    fn near(a: [f64; 2], b: [f64; 2], tol: f64, what: &str) {
        for k in 0..2 {
            assert!((a[k] - b[k]).abs() <= tol, "{what}: {a:?} is not {b:?}");
        }
    }

    type ToView = dyn Fn([f64; 2], [f64; 2], Placement) -> [f64; 2];

    fn check_view_mapping(to_view: &ToView) {
        near(
            view_to_pixel([0.0, 0.0], VIEWPORT, FIGURE),
            [75.0, 81.25],
            1e-9,
            "view (0, 0)",
        );
        near(
            view_to_pixel([1.0, 1.0], VIEWPORT, FIGURE),
            [175.0, 31.25],
            1e-9,
            "view (1, 1)",
        );
        for x in 0..=10 {
            for y in 0..=10 {
                let st = [f64::from(x) / 10.0 - 0.3, f64::from(y) / 10.0 + 0.2];
                let px = view_to_pixel(st, VIEWPORT, FIGURE);
                near(
                    to_view(px, VIEWPORT, FIGURE),
                    st,
                    1e-9,
                    "pixel to view and back",
                );
            }
        }
    }

    #[test]
    fn the_view_and_the_screen_round_trip() {
        check_view_mapping(&pixel_to_view);
        rejects("a pixel to view with rows from the bottom", || {
            check_view_mapping(&|p, v, f| pixel_to_view([p[0], v[1] - p[1]], v, f))
        });
    }

    /// The level follows the view's size on screen. Pass criteria, written before the run: the root as large as the figure (the
    /// start view) stays at level 0 whatever the figure's size, the band being 0.5 to 2.5 figures; a view of `[0, 0, 0.1, 0.5]` in a 1000 × 500 px figure shows
    /// the root 10000 px across on its tighter axis (x), so its quad sizes at level 3, 1250 px in a band of 500 to 2500; a figure with no size
    /// keeps the level.
    fn check_level(root_px: &dyn Fn([f64; 4], [f64; 2]) -> f64) {
        use crate::real::quadtree::quad_band;
        let level = |rect, px, before| {
            engine::quadtree::level_for(root_px(rect, px), quad_band(px), before)
        };
        assert_eq!(level([0.0, 0.0, 1.0, 1.0], [1000.0, 1000.0], None), 0);
        assert_eq!(level([0.0, 0.0, 1.0, 1.0], [48.0, 32.0], None), 0);
        assert_eq!(level([0.0, 0.0, 0.1, 0.5], [1000.0, 500.0], None), 3);
        assert_eq!(level([0.0, 0.0, 1.0, 1.0], [0.0, 0.0], Some(2)), 2);
    }

    #[test]
    fn the_level_is_chosen_from_the_view_on_screen() {
        check_level(&crate::real::quadtree::root_px);
        rejects("the smaller axis's scale", || {
            check_level(&|r, px| {
                let a = px[0] / (r[2] - r[0]);
                let b = px[1] / (r[3] - r[1]);
                a.min(b)
            })
        });
    }

    type ToTexel = dyn Fn([f64; 2], &ViewMap, &Quad) -> Option<[usize; 2]>;

    fn check_texel_chain(to_texel: &ToTexel) {
        let quad = Quad::root(16);
        let first = texel_to_pixel([0, 0], VIEWPORT, FIGURE, &ViewMap::identity(), &quad);
        near(first, [78.125, 79.6875], 1e-9, "the first texel's centre");
        let maps = [
            ViewMap::identity(),
            ViewMap {
                origin: [0.25, -0.125],
                scale: [0.5, 0.5],
            },
        ];
        for map in &maps {
            for y in 0..16 {
                for x in 0..16 {
                    let px = texel_to_pixel([x, y], VIEWPORT, FIGURE, map, &quad);
                    assert_eq!(
                        to_texel(px, map, &quad),
                        Some([x, y]),
                        "texel ({x}, {y}) does not round trip through the screen"
                    );
                }
            }
        }
    }

    #[test]
    fn the_texel_and_the_screen_round_trip() {
        check_texel_chain(&|p, m, t| pixel_to_texel(p, VIEWPORT, FIGURE, m, t));
        rejects("a lookup one pixel off", || {
            check_texel_chain(&|p, m, t| {
                pixel_to_texel([p[0] + 20.0, p[1]], VIEWPORT, FIGURE, m, t)
            })
        });
    }

    fn check_placement(place: &dyn Fn(Placement, &ViewMap, &Quad) -> Placement) {
        let quad = Quad::root(16);
        let pan = ViewMap {
            origin: [0.25, -0.125],
            scale: [1.0, 1.0],
        };
        for map in [ViewMap::identity(), pan] {
            let p = place(FIGURE, &map, &quad);
            // The field's lower left corner is at `centre − half`; the chain's, the plane's `(0, 0)`.
            let want = view_to_pixel(map.plane_to_view([0.0, 0.0]), VIEWPORT, FIGURE);
            let ndc = [p.centre[0] - p.half[0], p.centre[1] - p.half[1]];
            let got = [
                (f64::from(ndc[0]) + 1.0) / 2.0 * VIEWPORT[0],
                (1.0 - f64::from(ndc[1])) / 2.0 * VIEWPORT[1],
            ];
            near(got, want, 1e-4, "the quad's lower left corner");
        }
    }

    #[test]
    fn the_quad_is_placed_where_the_view_puts_it() {
        check_placement(&quad_placement);
        rejects("a placement that ignores the view", || {
            check_placement(&|figure, _, _| figure)
        });
    }

    /// The overlay's geometry. Pass criteria, written before the run: the quad's rectangle for view `[0, 0, 1, 1]` in a
    /// 200 × 100 window at `FIGURE` is x 75 to 175, y 31.25 to 81.25; a 320-point square of 32 texels at one pixel per
    /// point has 31 lines each way, one of 256 texels (1.25 px) has none; the address label names the level and the
    /// cell; the cache label of a held quad names whether it was computed here or came from the cache, each state of
    /// the overlay a label of its own, and a cell drawn from an ancestor says so; the summary names the quad count, the
    /// texels of a quad and the cache.
    #[test]
    fn the_quad_overlay_is_where_the_quad_is() {
        use crate::explore::quad_overlay::{
            address_label, cache_label, grid_lines, rank_label, screen_rect, summary,
        };
        use crate::side::{OverlayQuad, QuadOverlay, QuadStatus};
        use eframe::egui::{pos2, Rect};
        use engine::quadtree::state::QuadState;
        use engine::quadtree::QuadAddress;
        let quad = |state, quad_state, stale_from| OverlayQuad {
            rect: [0.0, 0.0, 1.0, 1.0],
            address: QuadAddress::root(),
            state,
            quad_state,
            stale_from,
            leaf: None,
        };
        let overlay = |n, state, quad_state| QuadOverlay {
            quads: vec![quad(state, quad_state, None)],
            level: 0,
            n,
            cache: Default::default(),
            device: engine::quadtree::device::Device::Cpu,
            stops: Vec::new(),
            live: Default::default(),
            frontier: Default::default(),
            resolves: Default::default(),
            tau: Default::default(),
            refused_by_trust: 0,
            balance_forced: 0,
        };
        let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 100.0));
        let r = screen_rect([0.0, 0.0, 1.0, 1.0], window, FIGURE);
        assert_eq!(
            [r.min.x, r.min.y, r.max.x, r.max.y],
            [75.0, 31.25, 175.0, 81.25],
            "the quad's rectangle on screen"
        );
        let square = Rect::from_min_size(pos2(10.0, 10.0), eframe::egui::vec2(320.0, 320.0));
        let lines = |n| {
            let (xs, ys) = grid_lines(square, n, square, 1.0);
            (xs.len(), ys.len())
        };
        assert_eq!(lines(32), (31, 31), "the grid of 32 texels");
        assert_eq!(lines(256), (0, 0), "no grid under six pixels a texel");
        let states = [
            (QuadStatus::Computed, QuadState::Held),
            (QuadStatus::FromCache, QuadState::Held),
            (QuadStatus::Computing, QuadState::InFlight),
            (QuadStatus::Queued, QuadState::Queued),
            (QuadStatus::Failed, QuadState::Failed),
        ];
        let names: std::collections::HashSet<_> = states
            .map(|(s, q)| cache_label(&quad(s, q, None)))
            .into_iter()
            .collect();
        assert_eq!(names.len(), states.len(), "two states share a label");
        assert_eq!(address_label(QuadAddress::root()), "L0 · 0/0");
        assert_eq!(rank_label(0), "#1");
        assert_eq!(
            cache_label(&quad(QuadStatus::FromCache, QuadState::Held, None)),
            "held · from cache"
        );
        assert_eq!(
            cache_label(&quad(
                QuadStatus::Queued,
                QuadState::Queued,
                Some(QuadAddress {
                    level: -1,
                    i: 0,
                    j: 0
                })
            )),
            "queued · stale draw from L-1"
        );
        assert!(summary(
            &overlay(32, QuadStatus::Computed, QuadState::Held),
            10.0,
            1.0
        )
        .starts_with("1 quads of 32×32 texels · level 0 · 10.0 px/texel"));
        assert!(summary(
            &overlay(32, QuadStatus::Computed, QuadState::Held),
            10.0,
            1.0
        )
        .ends_with(" · keyed on CPU"));
        rejects("a grid at 1.25 px a texel", || {
            assert_eq!(lines(256), (255, 255), "the grid of 256 texels")
        });
        rejects("a label of the wrong state", || {
            assert_eq!(
                cache_label(&quad(QuadStatus::Computed, QuadState::Held, None)),
                "held · from cache"
            )
        });
    }
}

/// The quad lines are the line engine's, a toggle each. Pass criteria, written before the run: over two quads of 8 texels
/// in a 400 × 200 window (the second half off the figure, the first held, the second queued and drawn stale), a queue
/// of one quad to compute (the second) and one cancelled (the first):
/// - quad lines alone gives one closed, unlabelled border for each quad (2);
/// - the texel grid alone gives the texel lines inside the figure (14 in the first quad, 7 + 7 of the second's that
///   are on the figure), none labelled;
/// - quad labels alone gives one labelled mark for each quad (2), reading its level and address;
/// - queue ranks alone gives one mark for the one quad to compute, reading `#1`;
/// - cancelled quads alone gives one closed border, reading its address and `cancelled`;
/// - cache state alone gives one labelled mark for each quad (2), reading its state;
/// - no two toggles give a line in common, all on gives exactly the lines of the six together, and none on gives none;
/// - with no quad data there are no lines, with quad data but the toggle off there are none, and the lines go through
///   the engine's `build` to a mesh and labels; the part drawn by egui (the summary readout) puts no stroked line or
///   rectangle on the screen.
///
/// Each check also runs on an input it must reject: a toggle that shows another toggle's lines.
mod quad_lines {
    use super::rejects;
    use crate::explore::quad_overlay::{
        address_label, cache_label, grid_lines, paint_summary, rank_label, requests, screen_rect,
        Frame,
    };
    use crate::layout::Placement;
    use crate::side::{OverlayQuad, QuadOverlay, QuadQueue, QuadStatus};
    use eframe::egui::{self, pos2, Rect, Shape};
    use engine::contract::render_state::Overlays;
    use engine::quadtree::state::QuadState;
    use engine::quadtree::QuadAddress;
    use engine::render::lines::draw::{build, Request};
    use engine::render::lines::ink::Func;
    use engine::render::lines::model::Library;

    const FIGURE: Placement = Placement {
        centre: [0.0, 0.0],
        half: [0.5, 1.0],
    };

    fn address(i: i32) -> QuadAddress {
        QuadAddress { level: 0, i, j: 0 }
    }

    const RECTS: [[f64; 4]; 2] = [[0.0, 0.0, 1.0, 1.0], [-1.0, 0.0, 0.0, 1.0]];

    fn overlay() -> QuadOverlay {
        let quad = |rect, i, state, quad_state, stale_from| OverlayQuad {
            rect,
            address: address(i),
            state,
            quad_state,
            stale_from,
            leaf: None,
        };
        QuadOverlay {
            quads: vec![
                quad(RECTS[0], 0, QuadStatus::Computed, QuadState::Held, None),
                quad(
                    RECTS[1],
                    -1,
                    QuadStatus::Queued,
                    QuadState::Queued,
                    Some(QuadAddress {
                        level: -1,
                        i: -1,
                        j: 0,
                    }),
                ),
            ],
            level: 0,
            n: 8,
            cache: Default::default(),
            device: engine::quadtree::device::Device::Cpu,
            stops: Vec::new(),
            live: Default::default(),
            frontier: Default::default(),
            resolves: Default::default(),
            tau: Default::default(),
            refused_by_trust: 0,
            balance_forced: 0,
        }
    }

    fn queue() -> QuadQueue {
        QuadQueue {
            ranked: vec![(address(-1), RECTS[1])],
            cancelled: vec![(address(0), RECTS[0])],
            in_flight: 0,
        }
    }

    fn window() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 200.0))
    }

    /// The overlay set with only the toggle `i` of the six on, in the menu's order.
    fn only(i: usize) -> Overlays {
        let mut o = Overlays::default();
        *crate::explore::overlays_menu::flag(&mut o, i) = true;
        o
    }

    /// The lines for `overlays` over the two quads and the queue.
    fn lines(overlays: &Overlays) -> Vec<Request> {
        let library = Library::default();
        requests(
            overlays,
            Some(&overlay()),
            Some(&queue()),
            &Frame {
                library: &library,
                window: window(),
                placement: FIGURE,
                clip: window(),
                pixels_per_point: 1.0,
            },
        )
    }

    /// A line as it is told apart from the others: its points, whether it closes, and its text.
    type Print = (Vec<[i64; 2]>, bool, Option<String>);

    fn print(r: &Request) -> Print {
        let at = |p: &[f64; 2]| {
            [
                (p[0] * 1000.0).round() as i64,
                (p[1] * 1000.0).round() as i64,
            ]
        };
        (
            r.line.points.iter().map(at).collect(),
            r.line.closed,
            r.text.clone(),
        )
    }

    fn inside(rect: [f64; 4]) -> usize {
        let (xs, ys) = grid_lines(screen_rect(rect, window(), FIGURE), 8, window(), 1.0);
        xs.len() + ys.len()
    }

    /// The toggles of the six, in the menu's order, with the lines each gives over the fixture.
    fn check_toggles(lines_of: &dyn Fn(&Overlays) -> Vec<Request>) {
        let counts = [2, inside(RECTS[0]) + inside(RECTS[1]), 2, 1, 1, 2];
        assert_eq!(inside(RECTS[0]), 14, "7 texel lines each way");
        // The menu's order: quad lines, texel grid, quad labels, queue ranks, cancelled quads, cache state.
        let mut seen: Vec<Print> = Vec::new();
        for (i, want) in counts.into_iter().enumerate() {
            let got = lines_of(&only(i));
            assert_eq!(got.len(), want, "toggle {i} gives {} lines", got.len());
            for r in &got {
                let p = print(r);
                assert!(!seen.contains(&p), "toggle {i} gives a line another gives");
                seen.push(p);
            }
        }
        let mut all = Overlays::default();
        for i in 0..6 {
            *crate::explore::overlays_menu::flag(&mut all, i) = true;
        }
        let got: Vec<Print> = lines_of(&all).iter().map(print).collect();
        assert_eq!(got.len(), seen.len(), "all on is not the six together");
        for p in &seen {
            assert!(got.contains(p), "all on lacks a line of a toggle");
        }
        assert!(
            lines_of(&Overlays::default()).is_empty(),
            "a toggle off still shows lines"
        );
    }

    #[test]
    fn each_quad_toggle_gives_its_own_lines_and_no_other() {
        check_toggles(&lines);
        // Quad lines that also draws the labels: the labels are another toggle's.
        rejects("quad lines drawing the labels", || {
            check_toggles(&|o| {
                lines(&Overlays {
                    quad_labels: o.quad_labels || o.quad_lines,
                    ..o.clone()
                })
            })
        });
        // Cache state that leaves its lines off.
        rejects("cache state drawing nothing", || {
            check_toggles(&|o| {
                lines(&Overlays {
                    cache_state: false,
                    ..o.clone()
                })
            })
        });
    }

    #[test]
    fn no_quad_data_is_no_quad_lines() {
        let library = Library::default();
        let frame = Frame {
            library: &library,
            window: window(),
            placement: FIGURE,
            clip: window(),
            pixels_per_point: 1.0,
        };
        let mut all = Overlays::default();
        for i in 0..6 {
            *crate::explore::overlays_menu::flag(&mut all, i) = true;
        }
        assert!(requests(&all, None, None, &frame).is_empty());
        assert!(!requests(&all, Some(&overlay()), None, &frame).is_empty());
        rejects("lines with no quad data", || {
            assert!(!requests(&all, None, None, &frame).is_empty())
        });
    }

    fn check_through_the_engine(overlays: &Overlays) {
        let reqs = lines(overlays);
        assert!(!reqs.is_empty(), "no quad lines for the engine");
        let measure = |t: &str, size: f64| [t.chars().count() as f64 * size * 0.6, size * 1.2];
        let drawing = build(&reqs, &Func(|_| [0.1; 3]), &measure);
        assert!(!drawing.items.is_empty(), "the engine drew no mesh");
        let texts: Vec<&str> = drawing
            .labels
            .iter()
            .map(|t| t.placed.text.as_str())
            .collect();
        let mut want = Vec::new();
        for quad in &overlay().quads {
            want.push(address_label(quad.address));
            want.push(cache_label(quad));
        }
        want.push(rank_label(0));
        want.push(format!("{} · cancelled", address(0)));
        for w in want {
            assert!(texts.contains(&w.as_str()), "no label {w}: {texts:?}");
        }
    }

    #[test]
    fn the_quad_lines_are_drawn_by_the_line_engine() {
        let mut all = Overlays::default();
        for i in 0..6 {
            *crate::explore::overlays_menu::flag(&mut all, i) = true;
        }
        check_through_the_engine(&all);
        rejects("the toggles off, with no lines", || {
            check_through_the_engine(&Overlays::default())
        });
    }

    /// The strokes egui itself draws for `paint` over one frame: line segments, stroked paths and stroked rectangles.
    fn egui_strokes(paint: impl Fn(&egui::Painter)) -> usize {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(&ui.ctx().layer_painter(egui::LayerId::background()));
        });
        fn count(shape: &Shape) -> usize {
            match shape {
                Shape::Vec(v) => v.iter().map(count).sum(),
                Shape::LineSegment { .. } => 1,
                Shape::Path(p) => usize::from(p.stroke.width > 0.0),
                Shape::Rect(r) => usize::from(r.stroke.width > 0.0),
                _ => 0,
            }
        }
        output.textures_delta.clear();
        output.shapes.iter().map(|c| count(&c.shape)).sum()
    }

    fn check_egui_draws_no_line(extra: bool) {
        let n = egui_strokes(|painter| {
            paint_summary(painter, &overlay(), window(), FIGURE, window());
            if extra {
                painter.rect_stroke(
                    window(),
                    0.0,
                    egui::Stroke::new(2.0, egui::Color32::RED),
                    egui::StrokeKind::Middle,
                );
            }
        });
        assert_eq!(n, 0, "egui drew {n} stroked shapes of the quad overlay");
    }

    #[test]
    fn egui_draws_no_quad_line() {
        check_egui_draws_no_line(false);
        rejects("a border drawn by egui", || check_egui_draws_no_line(true));
    }
}

/// The chart grid's geometry and ground. Pass criteria, written before the run: axes `−0.25 … 0.25` over a 500 × 300
/// point figure get the mock-up's step of 0.1, so five lines each way at x = 50, 150, 250, 350, 450 and y = 270, 210,
/// 150, 90, 30 (the vertical axis grows upward), none labelled (values are on the axes); a window ten units wide steps
/// up to 0.5 so the lines stay at least 12 points apart; the ground under a point is the quad's sample in the quad
/// (rows from the top, `t` up), a transparent sample or a point past the quad the background.
mod grid {
    use super::rejects;
    use crate::explore::axis_labels::Axis;
    use crate::explore::lines::grid_requests;
    use crate::side::FigureGround;
    use eframe::egui::{pos2, Rect};
    use engine::render::lines::draw::Request;
    use engine::render::lines::model::Library;

    fn axes(low: f64, high: f64) -> [Axis; 2] {
        let axis = |name: &str| Axis {
            name: name.to_owned(),
            low,
            high,
        };
        [axis("h"), axis("v")]
    }

    fn check_lines(lines: &dyn Fn(&[Axis; 2], Rect) -> Vec<Request>) {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 300.0));
        let got = lines(&axes(-0.25, 0.25), clip);
        assert_eq!(got.len(), 10, "five lines each way");
        let at: Vec<[f64; 2]> = got.iter().map(|r| r.line.points[0]).collect();
        let xs: Vec<f64> = at[..5].iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = at[5..].iter().map(|p| p[1]).collect();
        // The map from axis value to pixel is a division and a product: equal to a hundredth of a pixel-millionth.
        let close = |got: &[f64], want: [f64; 5], what: &str| {
            assert!(
                got.len() == 5 && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9),
                "{what}: {got:?}"
            );
        };
        close(
            &xs,
            [50.0, 150.0, 250.0, 350.0, 450.0],
            "the vertical lines' x",
        );
        close(
            &ys,
            [270.0, 210.0, 150.0, 90.0, 30.0],
            "the horizontal lines' y",
        );
        assert!(
            got.iter().all(|r| r.label.is_none()),
            "a grid line is labelled"
        );
    }

    #[test]
    fn the_grid_is_at_round_axis_values() {
        let library = Library::default();
        check_lines(&|axes, clip| grid_requests(&library, axes, clip));
        rejects("a grid with the axes reversed", || {
            check_lines(&|[h, v], clip| {
                let flip = |a: &Axis| Axis {
                    low: a.high,
                    high: a.low,
                    ..a.clone()
                };
                grid_requests(&library, &[flip(h), flip(v)], clip)
            })
        });
    }

    fn check_thinning(lines: &dyn Fn(&[Axis; 2], Rect) -> Vec<Request>) {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(450.0, 300.0));
        let got = lines(&axes(-5.0, 5.0), clip);
        let xs: Vec<f64> = got
            .iter()
            .filter(|r| r.line.points[0][0] == r.line.points[1][0])
            .map(|r| r.line.points[0][0])
            .collect();
        let least = xs
            .windows(2)
            .map(|w| w[1] - w[0])
            .fold(f64::INFINITY, f64::min);
        assert!(least >= 12.0, "two grid lines {least} points apart");
    }

    #[test]
    fn a_wide_window_steps_the_grid_up() {
        let library = Library::default();
        check_thinning(&|axes, clip| grid_requests(&library, axes, clip));
        rejects("a grid that keeps the mock-up's step at any width", || {
            check_thinning(&|axes, clip| {
                // The same lines at 0.1 whatever the window: a hundred of them across ten units.
                let one = grid_requests(&library, &super::grid::axes(-0.25, 0.25), clip);
                let step = f64::from(clip.width()) / (axes[0].high - axes[0].low) * 0.1;
                (0..100)
                    .map(|k| Request {
                        line: engine::render::lines::polyline::Polyline::open(vec![
                            [k as f64 * step, 0.0],
                            [k as f64 * step, 300.0],
                        ]),
                        ..one[0].clone()
                    })
                    .collect()
            })
        });
    }

    fn ground() -> FigureGround {
        // 2 × 2 samples, rows from the top: red, green / blue, a transparent one.
        FigureGround {
            rect: [0.25, 0.25, 0.75, 0.75],
            size: [2, 2],
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, //
                0, 0, 255, 255, 9, 9, 9, 0,
            ],
            background: [1, 2, 3],
        }
    }

    fn check_ground(at: &dyn Fn(&FigureGround, [f64; 2]) -> [u8; 3]) {
        let g = ground();
        assert_eq!(at(&g, [0.3, 0.7]), [255, 0, 0], "top left");
        assert_eq!(at(&g, [0.7, 0.7]), [0, 255, 0], "top right");
        assert_eq!(at(&g, [0.3, 0.3]), [0, 0, 255], "bottom left");
        assert_eq!(at(&g, [0.7, 0.3]), [1, 2, 3], "a transparent sample");
        assert_eq!(at(&g, [0.1, 0.1]), [1, 2, 3], "past the quad");
    }

    #[test]
    fn the_ground_is_the_quads_sample_where_the_quad_is() {
        check_ground(&|g, v| g.at(v));
        rejects("a lookup with rows from the bottom", || {
            check_ground(&|g, v| g.at([v[0], 1.0 - v[1]]))
        });
    }
}

/// The contour sets over the field. Pass criteria, written before the run: on a 5 × 4 field whose `E` is the sample's
/// column, the level 1.5 is one vertical line at sample position x = 1.5, which a 500 × 400 point figure showing the
/// quad's whole rectangle draws at x = 200 (the samples are cells: the centre of column 0 is a tenth of the width in)
/// and, from the bottom row, at y = 350; a hidden set and a set whose expression names nothing draw no line; the
/// all-lines entry shows or hides every line, and its count is the sets shown, the grid and the axes.
mod contours {
    use crate::explore::lines::{extract_sets, to_screen, Act, LinesState};
    use crate::side::FigureScalars;
    use crate::tests::support::rejects;
    use eframe::egui::{pos2, Rect};
    use engine::render::lines::model::ReadAt;
    use std::sync::Arc;

    fn scalars() -> FigureScalars {
        let (w, h) = (5, 4);
        FigureScalars {
            id: 1,
            rect: [0.0, 0.0, 1.0, 1.0],
            size: [w, h],
            names: vec!["E", "virial"],
            columns: Arc::new(vec![
                (0..w * h).map(|i| (i % w) as f64).collect(),
                vec![1.0; w * h],
            ]),
        }
    }

    fn check_mapping(to_screen: &dyn Fn([f64; 2]) -> [f64; 2]) {
        let sets = {
            let mut state = LinesState::default();
            state.sets.truncate(1);
            state.sets[0].read_at = ReadAt::Playhead;
            state.sets[0].levels = engine::render::lines::model::Levels::List(vec![1.5]);
            state.sets
        };
        let contours = extract_sets(&sets, &scalars(), &mut [None]);
        assert_eq!(contours[0].len(), 1, "one line at the level");
        let at = to_screen([1.5, 0.0]);
        assert_eq!(at, [200.0, 350.0], "the line's screen point");
    }

    #[test]
    fn a_contour_is_drawn_where_its_level_is() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 400.0));
        let span = [0.0, 0.0, 1.0, 1.0];
        check_mapping(&|p| to_screen(p, &scalars(), clip, span));
        rejects("samples taken as points, not cells", || {
            check_mapping(&|p| to_screen([p[0] - 0.5, p[1] - 0.5], &scalars(), clip, span))
        });
    }

    /// The two sets over the field, the first hidden or not; `ignore` is the control: visibility not read.
    fn check_sets(hide: bool, ignore: bool) {
        let mut state = LinesState::default();
        for set in &mut state.sets {
            set.read_at = ReadAt::Playhead;
        }
        state.sets[0].levels = engine::render::lines::model::Levels::List(vec![1.5]);
        state.sets[0].visible = !hide || ignore;
        let drawn = extract_sets(&state.sets, &scalars(), &mut [None; 2]);
        assert_eq!(drawn[0].is_empty(), hide, "a hidden set drew");
        state.sets[1].expr = "nothing".to_owned();
        assert!(
            extract_sets(&state.sets, &scalars(), &mut [None; 2])[1].is_empty(),
            "an unknown name drew"
        );
    }

    #[test]
    fn hidden_and_unreadable_sets_draw_nothing() {
        check_sets(false, false);
        check_sets(true, false);
        rejects("a set drawn though hidden", || check_sets(true, true));
    }

    #[test]
    fn all_lines_show_and_hide_together() {
        let mut state = LinesState::default();
        assert_eq!(
            state.count(true),
            2 + 1 + 1,
            "two sets, the grid and the axes"
        );
        assert_eq!(state.count(false), 3);
        state.apply(&Act::Set(0));
        assert_eq!(state.count(false), 2);
        state.apply(&Act::All);
        assert!(!state.visible);
        assert_eq!(state.count(true), 0, "hidden, nothing counts");
        state.apply(&Act::All);
        assert!(state.visible);
        rejects("a count that ignores the axes", || {
            assert_eq!(LinesState::default().count(false), 2);
        });
    }
}

// --- The hover: the trajectory under the cursor, traced on the figure --------------------------------------------------
//
// Pass criteria, written before the runs. The side is the real one over the stored 16 × 16 frame of the start view,
// the cursor at a figure point (a no-history hover edit), the frames run until the trace is in:
//
// - The cursor's texel is the one the engine samples there: the view point (s, t) over texel (⌊16s⌋, ⌊16t⌋), `t` up,
//   whose trace starts from that texel's chart point (`first_slice::Quad::uv`) bit for bit. Control: the texel mirrored in `t`.
// - The trace's end state is the field's outcome for that texel, and the path ends where the outcome says: a
//   collision's march stops before the horizon, a bounded one's runs to it. Control: the neighbouring texel's outcome.
// - Moving the cursor to another texel leaves no path of the old one: every path drawn is of the texel under the
//   cursor. Control: the old texel's path against the new texel.
// - Off the figure the hover has no path and no label; the label names the outcome the texel is coloured by.
// - The browser's inline tracer, run on the calling thread, delivers the trace the worker does, bit for bit.

use engine::contract::display;
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::view_ui::Mode;
use engine::first_slice::Quad as SliceQuad;
use engine::hover::{trace, HoverKey};

use crate::real::hover::{HoverTracer, DWELL_FRAMES};
use crate::side::HoverPath;

/// The view point at the centre of texel `(x, y)` of the 16 × 16 frame.
fn centre(x: usize, y: usize) -> [f64; 2] {
    [(x as f64 + 0.5) / 16.0, (y as f64 + 0.5) / 16.0]
}

/// The real side drawing the stored frame of the start view, canvas-less: the hover reads the field and the sim key.
fn hover_side() -> (RealSide, Field, SimConfig) {
    let (sim, render) = start();
    let quad = Quad::root(FRAME[0]);
    let quad_sim = quad.sim(&sim);
    let field = compute(&Cpu, &quad_sim, quad.size()).expect("the real field");
    let side = RealSide::new(sim, render).drawing(quad_sim.clone(), field.clone());
    (side, field, quad_sim)
}

fn hover_at(side: &mut RealSide, at: Option<[f64; 2]>) {
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::Hover(engine::contract::render_state::Hover {
            at,
        })),
        no_history: true,
    });
}

/// Frames until the side's hover path has `ready`, or panics after a timeout: each frame hands the side the key, as
/// the app does.
fn until(side: &mut RealSide, ready: impl Fn(&HoverPath) -> bool) -> HoverPath {
    let begun = std::time::Instant::now();
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if let Some(path) = side.hover_path().filter(|p| ready(p)) {
            return path;
        }
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "the hover trace never came in"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The whole trace of the texel under the cursor.
fn whole(side: &mut RealSide) -> HoverPath {
    until(side, |p| p.complete && !p.points.is_empty())
}

fn delivered_texel(side: &RealSide) -> [usize; 2] {
    side.hover_trace()
        .and_then(|d| d.result.as_ref().ok())
        .map(|t| t.texel)
        .expect("a trace")
}

/// The texel under the cursor is the engine's: the trace starts from `first_slice::Quad::uv` of `want`.
fn check_texel(side: &RealSide, quad_sim: &SimConfig, want: [usize; 2]) {
    let d = side.hover_trace().expect("a trace");
    let t = d.result.as_ref().expect("a trace, not a refusal");
    let slice = SliceQuad {
        chart: engine::field::latent(quad_sim),
        window: quad_sim.chart.window,
        size: FRAME,
    };
    let uv = slice.uv(want[1] * FRAME[0] + want[0]);
    assert_eq!(t.texel, want, "the cursor is over another texel");
    assert_eq!(t.uv, uv, "the trace starts at another chart point");
}

#[test]
fn real_hover_traces_the_texel_under_the_cursor() {
    let (mut side, _, quad_sim) = hover_side();
    // The collision of pair 1 at texel (12, 13): [`STORED_MAP`]'s '1' on its row 2.
    hover_at(&mut side, Some(centre(12, 13)));
    let _ = whole(&mut side);
    check_texel(&side, &quad_sim, [12, 13]);
    rejects("the texel mirrored in t", || {
        check_texel(&side, &quad_sim, [12, 2]);
    });
}

/// Pass criteria, written before the run. The real side follows the CPU field over a canvas, panned half a quad so the
/// picture is two quads; the cursor is at view point (0.9, 0.5), in the right-hand one (the overlay's rectangles say
/// which). The trace is of that quad's texel: its key is the quad's own sim key (`Quad::sim` of the anchor), its texel
/// `⌊N·(s − s₀)/(s₁ − s₀)⌋` across and likewise up in that quad's rectangle, its chart point `first_slice::Quad::uv` of the quad's
/// window bit for bit, and its first vertex on that chart point to 1e-9. Control: the other quad claimed to hold it.
fn check_hover_reads_the_quad_under_the_cursor(claim_other_quad: bool) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(engine::quadtree::march::Threaded::new(Arc::new(Cpu)));
    side.set_quad_resolution(16);
    side.figure_view(crate::side::FigureView {
        size: [48, 32],
        placement: crate::layout::Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 32],
        background: [0, 0, 0],
    });
    let settle = |side: &mut RealSide| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            side.show_span([0.0, 0.0, 1.0, 1.0]);
            if !side.computing() {
                break;
            }
            assert!(std::time::Instant::now() < end, "the field never came in");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        side.show_span([0.0, 0.0, 1.0, 1.0]);
    };
    settle(&mut side);
    let anchor = side.engine().snapshot().sim;
    let mut z0 = anchor.plane.z0;
    for (z, q) in z0.iter_mut().zip(anchor.plane.q1) {
        *z += 1.0 * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Z0(z0)),
        no_history: false,
    });
    settle(&mut side);
    let overlay = side.quad_overlay().expect("the grid's overlay");
    assert_eq!(overlay.quads.len(), 2, "two quads after the half-quad pan");
    let at = [0.9, 0.5];
    let holds = |r: &[f64; 4]| r[0] <= at[0] && at[0] < r[2] && r[1] <= at[1] && at[1] < r[3];
    let (held, other): (Vec<&crate::side::OverlayQuad>, Vec<_>) =
        overlay.quads.iter().partition(|t| holds(&t.rect));
    assert_eq!(
        (held.len(), other.len()),
        (1, 1),
        "one quad holds the cursor"
    );
    let quad = if claim_other_quad { other[0] } else { held[0] };
    hover_at(&mut side, Some(at));
    let _ = whole(&mut side);
    let d = side.hover_trace().expect("a trace");
    let t = d.result.as_ref().expect("a trace, not a refusal");
    let n = 16.0;
    let [s0, t0, s1, t1] = quad.rect;
    let texel = [
        (n * (at[0] - s0) / (s1 - s0)).floor() as usize,
        (n * (at[1] - t0) / (t1 - t0)).floor() as usize,
    ];
    let cell = Quad {
        address: quad.address,
        n: 16,
    };
    let cell_sim = cell.sim(&anchor);
    assert!(d.key.sim == cell_sim, "the trace is of another quad");
    assert_eq!(t.texel, texel, "the cursor is over another texel");
    let slice = SliceQuad {
        chart: engine::field::latent(&cell_sim),
        window: cell_sim.chart.window,
        size: [16, 16],
    };
    let uv = slice.uv(texel[1] * 16 + texel[0]);
    assert_eq!(t.uv, uv, "the trace starts at another chart point");
    let first = t.points[0].expect("a first vertex");
    assert!(
        (first[0] - uv[0]).abs() < 1e-9 && (first[1] - uv[1]).abs() < 1e-9,
        "the line starts off the hovered pixel: {first:?} against {uv:?}"
    );
}

#[test]
fn real_hover_reads_the_texel_from_the_grid_quad_that_holds_it() {
    check_hover_reads_the_quad_under_the_cursor(false);
    rejects("the other quad as the one holding the cursor", || {
        check_hover_reads_the_quad_under_the_cursor(true);
    });
}

/// The hover's path ends as the field says: its outcome the field's, a collision before the horizon, a bounded sample at it.
fn check_end(side: &RealSide, field: &Field, horizon: f64, texel: [usize; 2], collides: bool) {
    let t = side
        .hover_trace()
        .and_then(|d| d.result.as_ref().ok())
        .expect("a trace");
    let o = field.at(texel[0], texel[1]);
    assert_eq!(
        t.outcome.map(|o| (o.state, o.detail)),
        Some((o.state, o.detail)),
        "the trace ends in another outcome than the field's"
    );
    let end = *t.times.last().expect("a state");
    if collides {
        assert!(end < horizon, "the collision's path runs to the horizon");
    } else {
        assert!(end >= horizon - 0.25, "the bounded path stops short");
    }
}

#[test]
fn real_hover_trace_ends_as_the_field_says() {
    let (mut side, field, _) = hover_side();
    let horizon = side.engine().snapshot().sim.horizon.t;
    hover_at(&mut side, Some(centre(12, 13)));
    let _ = whole(&mut side);
    check_end(&side, &field, horizon, [12, 13], true);
    rejects("the neighbouring texel's outcome", || {
        check_end(&side, &field, horizon, [11, 13], true);
    });
    // A bounded sample (row 0, column 10): its path runs to the horizon.
    hover_at(&mut side, Some(centre(10, 15)));
    let _ = whole(&mut side);
    check_end(&side, &field, horizon, [10, 15], false);
    rejects("a bounded sample read as a collision", || {
        check_end(&side, &field, horizon, [10, 15], true);
    });
}

#[test]
fn real_hover_moving_on_leaves_no_path_of_the_old_texel() {
    let (mut side, _, _) = hover_side();
    hover_at(&mut side, Some(centre(12, 13)));
    let _ = whole(&mut side);
    assert_eq!(delivered_texel(&side), [12, 13]);
    hover_at(&mut side, Some(centre(3, 4)));
    // Every frame until the new trace is whole draws a path of the texel under the cursor, or none.
    let begun = std::time::Instant::now();
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        let path = side.hover_path().expect("a hover path");
        if !path.points.is_empty() {
            assert_eq!(
                delivered_texel(&side),
                [3, 4],
                "the old texel's path is drawn"
            );
            if path.complete {
                break;
            }
        }
        assert!(begun.elapsed() < std::time::Duration::from_secs(300));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    rejects("the old texel's path", || {
        assert_eq!(
            delivered_texel(&side),
            [12, 13],
            "the old texel's path is drawn"
        );
    });
}

#[test]
fn real_hover_off_the_figure_has_no_path_and_the_label_is_the_outcome() {
    let (mut side, field, _) = hover_side();
    hover_at(&mut side, Some(centre(12, 13)));
    let path = whole(&mut side);
    let o = field.at(12, 13);
    assert_eq!(
        path.label.as_deref(),
        display::name_of(o.state, o.detail),
        "the label is not the pixel's outcome"
    );
    assert_eq!(path.label.as_deref(), Some("collision 1–3"));
    rejects("a label of another outcome", || {
        let other = field.at(0, 0);
        assert_eq!(
            path.label.as_deref(),
            display::name_of(other.state, other.detail)
        );
    });
    hover_at(&mut side, None);
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.hover_path().is_none(), "a path off the figure");
    rejects("a cursor still on the figure", || {
        hover_at(&mut side, Some(centre(12, 13)));
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        assert!(side.hover_path().is_none(), "a path off the figure");
    });
}

#[test]
fn real_hover_inline_tracer_is_the_workers() {
    // A bounded texel (row 0, column 10): its march runs the whole horizon, so the moving budget cuts it.
    let (_, _, quad_sim) = hover_side();
    let key = HoverKey {
        gap: 0.002,
        view: [-0.5, -0.5, 1.5, 1.5],
        sim: quad_sim,
        size: FRAME,
        texel: [10, 15],
        budget: None,
        start: None,
    };
    let want = trace(&key, &|| false).expect("a trace");
    let mut inline = HoverTracer::new(true);
    for _ in 0..=DWELL_FRAMES {
        inline.follow(Some(key.clone()));
    }
    let got = inline.trace().and_then(|d| d.result.as_ref().ok());
    assert_eq!(got, Some(&want), "the inline trace is not the worker's");
    // The moving budget alone is a prefix, flagged incomplete.
    let mut moving = HoverTracer::new(true);
    moving.follow(Some(key.clone()));
    let cut = moving
        .trace()
        .and_then(|d| d.result.as_ref().ok())
        .expect("a cut trace");
    assert!(!cut.complete && cut.times.len() < want.times.len());
    rejects("a cut trace read as the whole one", || {
        assert_eq!(
            Some(cut),
            Some(&want),
            "the inline trace is not the worker's"
        );
    });
}

// The app draws the path: with the pointer over a texel's centre in the figure, the frames that bring the whole trace
// in paint a polyline with a point for each state of the path's longest unbroken run, and, beside the cursor, the
// outcome's name; with the pointer off the figure they paint neither. Control: the pointer off the figure.

/// The points of the longest unbroken run of `points`.
fn longest_run(points: &[Option<[f64; 2]>]) -> usize {
    points
        .split(|p| p.is_none())
        .map(<[_]>::len)
        .max()
        .unwrap_or(0)
}

/// The stroked lines among `shapes` with more than `points` points: the trace's line, which is cut into stretches of one
/// opacity, is one or more of them.
fn painted_lines(shapes: &[egui::Shape], points: usize) -> usize {
    shapes
        .iter()
        .filter(|s| matches!(s, egui::Shape::Path(p) if p.points.len() > points))
        .count()
}

fn check_drawn(over_figure: bool) {
    let (side, _, _) = hover_side();
    let mut app = App::new(side, FORMAT);
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let _ = headless.frame(&mut app, Vec::new());
    let layout = crate::layout::Layout::new(headless.screen(), PIXELS_PER_POINT);
    let [s, t] = centre(12, 13);
    let at = if over_figure {
        crate::explore::hover_label::figure_pos(layout.field, s, t)
    } else {
        egui::pos2(1.0, 1.0)
    };
    let _ = headless.frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    let begun = std::time::Instant::now();
    while over_figure
        && !app
            .side()
            .hover_path()
            .is_some_and(|p| p.complete && !p.points.is_empty())
    {
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "no trace"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = headless.frame(&mut app, Vec::new());
    }
    let shapes = super::support::shapes(&mut headless, &mut app);
    let texts = super::support::painted(&mut headless, &mut app);
    let run = longest_run(&app.side().hover_path().expect("a hover path").points);
    assert!(run > 1, "the path has no line to draw");
    assert!(painted_lines(&shapes, 50) > 0, "no path is drawn");
    assert!(
        texts.iter().any(|t| t == "collision 1–3"),
        "no label is drawn"
    );
}

#[test]
fn real_hover_the_app_draws_the_path_and_the_label() {
    check_drawn(true);
    rejects("the pointer off the figure", || check_drawn(false));
}

/// The app with the cursor over texel (12, 13), its trace in; or off the figure.
fn hovered_app(over_figure: bool) -> (App<RealSide>, Headless) {
    let (side, _, _) = hover_side();
    let mut app = App::new(side, FORMAT);
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let _ = headless.frame(&mut app, Vec::new());
    let layout = crate::layout::Layout::new(headless.screen(), PIXELS_PER_POINT);
    let [s, t] = centre(12, 13);
    let at = if over_figure {
        crate::explore::hover_label::figure_pos(layout.field, s, t)
    } else {
        egui::pos2(1.0, 1.0)
    };
    let _ = headless.frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    let begun = std::time::Instant::now();
    while over_figure
        && !app
            .side()
            .hover_path()
            .is_some_and(|p| p.complete && !p.points.is_empty())
    {
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "no trace"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = headless.frame(&mut app, Vec::new());
    }
    for _ in 0..3 {
        let _ = headless.frame(&mut app, Vec::new());
    }
    (app, headless)
}

fn check_panel(over_figure: bool) {
    let (mut app, _) = hovered_app(over_figure);
    let sample = app
        .trajectory
        .first()
        .cloned()
        .expect("the Trajectory panel shows no orbit under the cursor");
    // The orbit is the traced one: three bodies' paths and the shape sphere's, one point to a sync boundary.
    assert!(sample.bodies.iter().all(|b| b.len() >= 3), "no body path");
    assert_eq!(sample.shape.len(), sample.bodies[0].len());
    let trace = app
        .side()
        .hover_trace()
        .and_then(|d| d.result.as_ref().ok())
        .expect("a trace");
    assert_eq!(
        sample.bodies[0][0], trace.ic64.r[0],
        "the orbit starts at the IC marched"
    );
    assert_eq!(sample.bodies[0].len(), trace.states.len());
    // Read at the horizon, its fate is the field's outcome for the pixel.
    let mut snapshot = app.snapshot().clone();
    snapshot.render.playhead.t = snapshot.sim.horizon.t;
    let decided = app
        .side()
        .hover_sample(&snapshot)
        .expect("a sample at the horizon");
    assert_eq!(decided.fate.as_deref(), Some("collision 1–3"));
    // "Kept orbits" keeps it.
    crate::explore::trajectory::keep_first(&mut app.view.kept_orbits, &mut app.trajectory);
    assert_eq!(
        app.view.kept_orbits.orbits,
        vec![sample],
        "nothing was kept"
    );
}

#[test]
fn real_hover_the_trajectory_panel_shows_the_hovered_orbit_and_keeps_it() {
    check_panel(true);
    rejects("the pointer off the figure", || check_panel(false));
}

// The pinned and kept orbits on the figure. Pass criteria, written before the runs:
//
// - A kept orbit's path starts within 1e-5 of the figure at the texel it was kept from.
// - Tilting the plane moves the path with no march, the path before shown until the new one is placed. Controls: the
//   plane left as it was, and a horizon changed, which has no path until it is marched again.
// - An orbit whose march panics is given up on and the one after it is marched, within a minute. Control: a march that
//   comes in.
// - Changing the view's momentum link leaves the path as it was, point for point. Control: the orbit the changed links
//   make of the kept `z`.
// - An orbit pinned under another momentum link and integrated again at a longer horizon starts bit for bit where it did.
//   Control: it is marched from its sample's latent point.
// - With one orbit kept and one pinned the app strokes a line in the first kept colour and one in the trace's own, with
//   the pointer off the figure. Control: with neither, no line of either colour.

/// [`hover_side`]'s side at a short horizon: the orbits' lines are the property, not the field behind them.
fn orbit_side() -> RealSide {
    let (mut sim, render) = start();
    sim.horizon = engine::contract::sim_config::Horizon::at(2.0);
    let quad = Quad::root(FRAME[0]);
    let quad_sim = quad.sim(&sim);
    let field = compute(&Cpu, &quad_sim, quad.size()).expect("the real field");
    RealSide::new(sim, render).drawing(quad_sim, field)
}

/// The path from `z` on the figure, once its run is in.
fn orbit_path(side: &mut RealSide, z: &Start) -> HoverPath {
    let begun = std::time::Instant::now();
    loop {
        let path = side.orbit_paths(&[*z]).remove(0);
        if let Some(path) = path.filter(|_| !side.orbits().pending()) {
            return path;
        }
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "the orbit's run never came in"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The sample of texel (12, 13) of the start view.
fn kept_sample(side: &mut RealSide) -> Sample {
    let quad_sim = Quad::root(FRAME[0]).sim(&side.engine().snapshot().sim);
    let key = HoverKey {
        sim: quad_sim,
        size: FRAME,
        texel: [12, 13],
        budget: Some(1),
        gap: 1.0,
        view: [0.0, 0.0, 1.0, 1.0],
        start: None,
    };
    let trace = trace(&key, &|| false).expect("a trace");
    engine::hover::sample::of(&trace, centre(12, 13), 0.0, 1.0)
}

/// What the view changes under a kept orbit.
#[derive(Clone, Copy, PartialEq)]
enum Change {
    Nothing,
    Tilt,
    Horizon,
}

fn check_orbit_follows(change: Change) {
    let mut side = orbit_side();
    let z = kept_sample(&mut side).start;
    let before = orbit_path(&mut side, &z);
    let [s, t] = centre(12, 13);
    let [a, b] = before.points[0].expect("a start");
    assert!(
        (a - s).abs() < 1e-5 && (b - t).abs() < 1e-5,
        "the orbit starts at ({a}, {b}), not at its texel"
    );
    if change == Change::Tilt {
        let plane = side.engine().snapshot().sim.plane.clone();
        let mut q1 = plane.q1.map(|q| 0.8 * q);
        q1[2] = 0.6;
        side.engine().set_field(SetField {
            edit: Edit::Sim(engine::contract::set_field::SimField::Basis { q1, q2: plane.q2 }),
            no_history: true,
        });
    }
    if change == Change::Horizon {
        let horizon = engine::contract::sim_config::Horizon::at(3.0);
        side.engine().set_field(SetField {
            edit: Edit::Sim(engine::contract::set_field::SimField::Horizon(horizon)),
            no_history: true,
        });
    }
    let stale = side.orbit_paths(&[z]).remove(0).expect("no run was lost");
    assert!(
        !side.orbits().marching(),
        "the tilt marched the orbit again"
    );
    assert_eq!(
        stale.points, before.points,
        "the line shown while the new one is placed"
    );
    let after = orbit_path(&mut side, &z);
    assert_ne!(
        after.points, before.points,
        "the path did not follow the plane"
    );
}

#[test]
fn real_orbits_are_traced_and_follow_the_plane() {
    check_orbit_follows(Change::Tilt);
    rejects("the plane left as it was", || {
        check_orbit_follows(Change::Nothing)
    });
    rejects("a change that needs another march", || {
        check_orbit_follows(Change::Horizon)
    });
}

/// Two orbits, the march of the first panicking where `panics`: it is given up on, and the second's comes in.
fn check_panicked_orbit(panics: bool) {
    use crate::real::orbits::OrbitTraces;
    let (mut sim, _) = start();
    sim.horizon = engine::contract::sim_config::Horizon::at(0.5);
    let mut z = sim.plane.z0;
    let first = Start::of_latent(z);
    z[0] += 0.1;
    let second = Start::of_latent(z);
    let bad = engine::hover::orbit_key(&sim, &first).expect("a key");
    let service =
        engine::hover::HoverService::with_runner(std::sync::Arc::new(move |key, stop| {
            assert!(!(panics && *key == bad), "this orbit's march panics");
            trace(key, stop)
        }));
    let mut orbits = OrbitTraces::on(service);
    let begun = std::time::Instant::now();
    let site = (sim.clone(), 0.01, [0.0, 0.0, 1.0, 1.0]);
    loop {
        orbits.follow(&[first, second], &sim);
        orbits.place(&site);
        if !orbits.pending() {
            break;
        }
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(60),
            "an orbit is asked for still"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(orbits.line(&second, &sim).is_some(), "the second");
    assert!(orbits.line(&first, &sim).is_none(), "the first");
}

#[test]
fn real_orbits_go_on_past_a_march_that_panics() {
    check_panicked_orbit(true);
    rejects("a march that comes in", || check_panicked_orbit(false));
}

/// The path of a kept orbit once the view's momentum link has changed; `redecoded` takes the orbit the changed links make
/// of its `z`.
fn check_orbit_survives_links(redecoded: bool) {
    let mut side = orbit_side();
    let sample = kept_sample(&mut side);
    let mut z = sample.start;
    let before = orbit_path(&mut side, &z);
    let mut links = side.engine().snapshot().sim.links.clone();
    let momenta = engine::contract::links::Block::Momenta;
    *momenta.of_mut(&mut links) = engine::contract::links::switched(momenta.of(&links), "tanh_q");
    side.engine().set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Links(links)),
        no_history: true,
    });
    if redecoded {
        let sim = side.engine().snapshot().sim.clone();
        let other = engine::hover::trace_ic(&sim, sample.ic, &|| false).expect("a trace");
        z = engine::hover::sample::of(&other, [0.5; 2], 0.0, 1.0).start;
    }
    let after = orbit_path(&mut side, &z);
    assert_eq!(after.points, before.points, "another orbit is drawn");
}

#[test]
fn real_orbits_stay_the_ones_kept_when_the_links_change() {
    check_orbit_survives_links(false);
    rejects("its z decoded under the new links", || {
        check_orbit_survives_links(true)
    });
}

/// An orbit pinned under the `tanh_q` momentum link, integrated again after an edit to the horizon: from its own start, or
/// where `by_latent` from its sample's latent point.
fn check_repinned(by_latent: bool) {
    let (mut sim, render) = start();
    sim.horizon = engine::contract::sim_config::Horizon::at(1.0);
    let momenta = engine::contract::links::Block::Momenta;
    *momenta.of_mut(&mut sim.links) =
        engine::contract::links::switched(momenta.of(&sim.links), "tanh_q");
    let z = sim.plane.z0;
    let mut side = RealSide::new(sim, render);
    let pinned = side.compute_ic(&z, [0.5; 2]).expect("the pin's sample");
    side.engine().set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Horizon(
            engine::contract::sim_config::Horizon::at(2.0),
        )),
        no_history: true,
    });
    let again = if by_latent {
        side.compute_ic(&pinned.ic, pinned.at)
    } else {
        side.reintegrate(&pinned)
    };
    let again = again.expect("the pin's sample");
    assert!(again.path_t > pinned.path_t, "the horizon was not read");
    assert_eq!(again.start, pinned.start, "another orbit is pinned");
}

#[test]
fn real_orbits_a_pin_integrated_again_is_the_orbit_pinned() {
    check_repinned(false);
    rejects("marched from its latent point", || check_repinned(true));
}

fn check_orbits_drawn(there: bool) {
    let mut side = orbit_side();
    let sample = kept_sample(&mut side);
    let mut app = App::new(side, FORMAT);
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let _ = headless.frame(&mut app, Vec::new());
    if there {
        app.view.kept_orbits.orbits.push(sample.clone());
        let inputs = crate::explore::trajectory::Inputs::of(app.snapshot());
        app.trajectory.pin(sample, inputs);
    }
    let begun = std::time::Instant::now();
    loop {
        let _ = headless.frame(&mut app, Vec::new());
        if !app.side().orbits().pending() {
            break;
        }
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "the orbits' runs never came in"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let shapes = super::support::shapes(&mut headless, &mut app);
    let figure = crate::layout::Layout::new(headless.screen(), PIXELS_PER_POINT).figure;
    let stroked = |[r, g, b]: [u8; 3]| {
        let colour = egui::Color32::from_rgb(r, g, b);
        shapes.iter().any(|s| match s {
            egui::Shape::Path(p) => {
                p.stroke.color == egui::epaint::ColorMode::Solid(colour)
                    && figure.contains(p.points[0])
            }
            // A trace drawn before is a mesh. The start star is one of its colour too, of 11 vertices.
            egui::Shape::Mesh(m) => {
                let of = |v: &&egui::epaint::Vertex| v.color == colour && figure.contains(v.pos);
                m.vertices.iter().filter(of).count() > 11
            }
            _ => false,
        })
    };
    let own = Library::default()
        .resolve(&app.trace_style.trace.line)
        .expect("a style");
    for colour in [
        engine::render::lines::model::TRACE_PALETTE[0],
        own.stroke.colour,
    ] {
        assert!(stroked(colour), "no line in {colour:?} on the figure");
    }
}

#[test]
fn real_orbits_kept_and_pinned_are_drawn_on_the_figure() {
    check_orbits_drawn(true);
    rejects("nothing kept and nothing pinned", || {
        check_orbits_drawn(false)
    });
}

/// The trace's settings as the proof of concept starts them (`docs/gui/reference/trace/trace_markers.html`: the `value`
/// and `checked` of its controls and the constants of `drawTrace`), written out here, not read from the app's own.
fn poc_defaults() -> TraceStyle {
    TraceStyle {
        trace: Trace {
            kind: TraceKind::Hover,
            line: LineRef::named(TRACE),
            length: Length::ToPlayhead,
            break_at_chart_exit: true,
            look: TraceLook {
                // `<input id="fade" checked>`, `Math.max(0.18, Math.exp(-d / 1.2))`
                fade: Some(0.18),
                // `<option value="2" selected>Every 2</option>`, `<input id="tickl" checked>`
                ticks: Some(TimeTicks {
                    every: 2.0,
                    labels: true,
                }),
                arrows: Arrows {
                    // `<option value="filled" selected>`, `<input id="asz" value="8">`, `<option value="dt" selected>`,
                    // `aval` 10 / 10
                    shape: ArrowShape::Filled,
                    size: 8.0,
                    spacing: ArrowSpacing::Time(1.0),
                    // Not the proof of concept's: a fast stretch of the orbit crosses the figure between two time steps.
                    fill: true,
                },
                // `<select id="col">` starts on a fixed colour
                colouring: Colouring::Fixed,
                // `<option value="playhead" selected>`, `<input id="head" checked>`, `ghost` unchecked
                animation: Animation::Playhead,
                head_marker: true,
                ghost: false,
            },
        },
        // `<input id="isz" value="1.4">`, `m_end checked`, `m_pin checked`
        icon_size: 1.4,
        end_icon: true,
        pin_icons: true,
    }
}

fn check_defaults(app_default: TraceStyle, width: f64) {
    assert_eq!(
        app_default,
        poc_defaults(),
        "the trace starts off the proof of concept's settings"
    );
    // `<input type="color" id="colv" value="#fff27a">`, `<input id="tw" value="2.2">`, and the outline
    // `lineWidth = w + 2.2`, half of it on each side.
    let line = Library::default().resolve(&app_default.trace.line).unwrap();
    assert_eq!(line.stroke.colour, [0xff, 0xf2, 0x7a]);
    assert_eq!(line.stroke.width, width);
    assert_eq!(line.outline.unwrap().width, 1.1);
    // The fade's floor and its scale live where the ink is made, in the engine: the proof of concept's too.
    assert_eq!(engine::hover::path::FADE_FLOOR, 0.18);
    assert_eq!(engine::hover::path::FADE_SCALE, 1.2);
}

#[test]
fn the_trace_starts_at_the_proof_of_concepts_settings() {
    check_defaults(TraceStyle::default(), 2.2);
    rejects("a width of 2.3", || {
        check_defaults(TraceStyle::default(), 2.3)
    });
    rejects("arrows of 9 px", || {
        let mut style = TraceStyle::default();
        style.trace.look.arrows.size = 9.0;
        check_defaults(style, 2.2)
    });
}

// ---- Measure on the real engine. -----------------------------------------------------------------------------------
//
// Pass criteria, written before the runs:
// - With the Measure window closed a drag on the figure places no region; open, the same drag places one, the sim key
//   unmoved. Control: the closed drag judged as having placed a region.
// - The count the app runs over the dragged region ends with a fit equal, bit for bit, to `engine::measure`'s own
//   count of the region the side resolved, at the same levels; the window writes `D = … ± …`. Control: a fit whose
//   dimension is 0.1 off.
// - Closing the window drops the region. Control: a window left open keeps it.
// - The grid the app marches over the dragged region gives each outcome class the count a march of the region in one
//   piece on the CPU gives it, on the device the figure's quads are computed on; the window writes the shares, which sum
//   to 100% within their rounding. Control: the counts of the region's left half.

mod measure_tool {
    use std::sync::Arc;

    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
    use engine::contract::sim_config::Window as Rect;
    use engine::contract::view_ui::Window;
    use engine::dispatch::measure::Cut;
    use engine::field::{Cpu, FieldBackend};
    use engine::measure::{BoxCounter, Region, Settings};
    use engine::quadtree::device::{Device, Gpu, ModuleHash};
    use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};

    use crate::app::App;
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::side::{EngineSide, RealSide};
    use crate::tests::support::{frame_texts, headless, rejects};

    const LEVELS: u32 = 2;
    const HORIZON: f64 = 6.0;
    const CUT: Cut = Cut { across: 2, n: 4 };

    /// A source that delivers no quad, so the figure's own do not hold the pool, and says its backend, the CPU's, is a
    /// GPU's, so the grid does not wait for the count.
    struct Backed;

    impl QuadSource for Backed {
        fn submit(&mut self, _: &Request) -> JobId {
            JobId(0)
        }

        fn poll(&mut self, _: usize) -> Vec<Delivery> {
            Vec::new()
        }

        fn cancel(&mut self, _: JobId) {}

        fn busy(&self) -> bool {
            true
        }

        fn device(&self) -> Device {
            Gpu::web("test", "backed", ModuleHash::of(""))
        }

        fn backend(&self) -> Option<Arc<dyn FieldBackend>> {
            Some(Arc::new(Cpu))
        }
    }

    fn drag(h: &mut Headless, app: &mut App<RealSide>, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = h.frame(app, vec![Event::PointerMoved(from)]);
        let _ = h.frame(app, vec![button(from, true)]);
        for k in 1..=4 {
            let at = from + (to - from) * (k as f32 / 4.0);
            let _ = h.frame(app, vec![Event::PointerMoved(at)]);
        }
        let _ = h.frame(app, vec![button(to, false)]);
    }

    fn settle(h: &mut Headless, app: &mut App<RealSide>) {
        for frame in 0..100_000 {
            let _ = h.frame(app, Vec::new());
            if !app.dimension.running() {
                return;
            }
            assert!(frame < 99_999, "the count never finished");
        }
    }

    fn square(h: &Headless) -> (Pos2, Pos2) {
        let figure = Layout::new(h.screen(), h.pixels_per_point()).field;
        let side = figure.width().min(figure.height()) * 0.9;
        let from = figure.center() - eframe::egui::vec2(side, side) / 2.0;
        (from, from + eframe::egui::vec2(side, side))
    }

    fn check_placed(app: &App<RealSide>, placed: bool) {
        assert_eq!(app.dimension.has_region(), placed, "a region placed");
    }

    #[test]
    fn measure_runs_on_the_real_engine_over_a_dragged_region() {
        let (mut sim, render) = crate::real::start();
        sim.horizon.t = HORIZON;
        let mut app = App::new(RealSide::new(sim, render), crate::capture::FORMAT);
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let (from, to) = square(&h);
        // Closed: the drag is the figure's pan.
        drag(&mut h, &mut app, from, to);
        check_placed(&app, false);
        rejects("a region placed with the window closed", || {
            check_placed(&app, true)
        });
        // Open: the same drag places a region and moves nothing.
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Measure, None);
        app.dimension.levels = LEVELS;
        app.dimension.cut = CUT;
        let _ = h.frame(&mut app, Vec::new());
        let sim = app.snapshot().sim.clone();
        drag(&mut h, &mut app, from, to);
        check_placed(&app, true);
        assert_eq!(app.snapshot().sim.clone(), sim, "the drag moved the view");
        settle(&mut h, &mut app);
        // A finished count asks for no further frame: an open window must not hold the app at a continuous repaint.
        let again = app.dimension.run();
        assert!(!again, "a finished count still asks for a repaint");
        // Control: what a finished count answered when it kept asking.
        let kept_asking = true;
        rejects("a finished count asking for a repaint", || {
            assert!(!kept_asking, "a finished count still asks for a repaint");
        });
        let reading = app.dimension.reading();
        eprintln!(
            "points {:?} samples {} failure {:?}",
            reading.points, reading.samples, reading.failure
        );
        // This side's source has no backend, as the page's has none: the grid is marched on this thread after the count.
        let shares = reading.shares.as_ref().expect("the grid");
        assert!(shares.counts.is_some() && shares.device == Device::Cpu);
        let fit = reading.fit.expect("a fit over the dragged region");
        let plane = reading.plane.expect("the region");
        let key = app
            .side()
            .measure_region([0.0, 0.0, 1.0, 1.0])
            .expect("a key");
        let direct = |plane: [f64; 4]| {
            let settings = Settings {
                levels: LEVELS,
                ..Settings::default()
            };
            let mut counter = BoxCounter::new(settings);
            let mut region = Region::new(&key.sim, plane, counter.settings().base, true);
            loop {
                if let Some(done) = counter.step(&mut region, 4096).expect("a count") {
                    return done.fit.expect("a fit");
                }
            }
        };
        assert_eq!(fit, direct(plane), "the app's count is the engine's");
        rejects("another dimension", || {
            let mut other = fit;
            other.dimension += 0.1;
            assert_eq!(other, direct(plane), "the app's count is the engine's");
        });
        let texts = frame_texts(&mut h, &mut app);
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("D = ") && t.contains(" ± ")),
            "no `D = … ± …` in {texts:?}"
        );
        // Closing the window leaves the tool.
        app.close_window(&ctx, Window::Measure);
        let _ = h.frame(&mut app, Vec::new());
        check_placed(&app, false);
        rejects("a region kept after the window closed", || {
            check_placed(&app, true)
        });
    }

    #[test]
    fn the_measure_windows_shares_are_the_regions() {
        // The zero view: the start's plane nearly all flies apart.
        let (mut sim, render) = crate::real::capture_view();
        sim.horizon.t = HORIZON;
        let mut app = App::new(
            RealSide::new(sim, render).following(Backed),
            crate::capture::FORMAT,
        );
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Measure, None);
        app.dimension.cut = CUT;
        let _ = h.frame(&mut app, Vec::new());
        let (from, to) = square(&h);
        drag(&mut h, &mut app, from, to);
        // The count, far longer, is not waited for.
        let done = |app: &App<RealSide>| {
            let shares = app.dimension.reading().shares.expect("a grid");
            assert_eq!(shares.failure, None);
            shares.counts.is_some()
        };
        while !done(&app) {
            let _ = h.frame(&mut app, Vec::new());
        }
        let plane = app.dimension.reading().plane.expect("the region");
        let key = app
            .side()
            .measure_region([0.0, 0.0, 1.0, 1.0])
            .expect("a key");
        let on = app.side().measure_backend().expect("a backend").1;
        let shares = app.dimension.reading().shares.expect("the grid's shares");
        assert_eq!(shares.device, on);
        let rows = crate::windows::measure::share_rows(&shares);
        let counts = shares.counts.expect("every sample");
        let whole = |plane: [f64; 4]| {
            let mut sim = key.sim.clone();
            sim.chart.window = Rect {
                centre: [0, 1].map(|k| (plane[k] + plane[k + 2]) / 2.0),
                half: [0, 1].map(|k| (plane[k + 2] - plane[k]) / 2.0),
            };
            let field = Cpu.stored(&sim, [CUT.side(); 2]).expect("the region");
            field.field.classes()
        };
        eprintln!("shares {rows:?} of {plane:?}");
        assert_eq!(counts, whole(plane), "the shares are not the region's");
        rejects("the counts of the region's left half", || {
            let half = [plane[0], plane[1], (plane[0] + plane[2]) / 2.0, plane[3]];
            assert_eq!(counts, whole(half), "the shares are not the region's");
        });
        let texts = frame_texts(&mut h, &mut app);
        let written = |label: &str, value: &str| {
            texts.iter().any(|t| t == label) && texts.iter().any(|t| t == value)
        };
        assert!(
            rows.iter().all(|(l, v)| written(l, v)),
            "{rows:?} not in {texts:?}"
        );
        let percent: Vec<f64> = rows
            .iter()
            .filter_map(|(_, v)| v.strip_suffix('%')?.parse().ok())
            .collect();
        assert!(percent.len() > 1, "one outcome alone");
        let off = percent.iter().sum::<f64>() - 100.0;
        assert!(
            off.abs() <= 0.05 * percent.len() as f64 + 1e-9,
            "{percent:?}"
        );
    }
}

/// Points of interest on the real engine: a saved pixel's state, its star on the figure where the latent chart passes
/// through it, the similar-systems contour through it, and none of it on the sim key.
///
/// Criteria, written before the first run: a point saved at pixel `a` is `Filled` with `|at − a| ≤ 1e-6` and an
/// off-slice distance at most the lock's tolerance (`128·ε`); its star's centre is within 0.01 px of where `a` lies on
/// the figure; a plane moved off the point's slice by 0.25 in a hidden coordinate gives `Hollow`, its distance above the
/// tolerance, labelled on the star; the contour of the point's own property passes within 0.75 of a sample cell of the
/// star's centre, on each of five frames of a path that keeps the point in its plane (zoom, pan, turn); saving and
/// showing a point changes no byte of the sim key.
mod points_of_interest {
    use eframe::egui::{self, Rect};
    use engine::contract::sim_config::{Plane, SimConfig};
    use engine::points_of_interest::Mark;
    use engine::render::lines::draw::Request;
    use engine::render::lines::model::Library;

    use super::rejects;
    use crate::explore::points::{
        similar_requests, star_requests, stars, Act, PointsState, CONTOUR_SAMPLES, FILL_RINGS,
        STAR_RADIUS_PX,
    };
    use crate::real::capture_view;

    const LOCK: f64 = 128.0 * f64::EPSILON;
    const HOME: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
    const A: [f64; 2] = [0.3, 0.7];

    fn clip() -> Rect {
        Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(700.0, 650.0))
    }

    fn plane() -> Plane {
        capture_view().0.plane
    }

    /// The state saved from pixel `A` of the capture's plane, under the name "a".
    fn saved() -> PointsState {
        let mut state = PointsState::default();
        state.last_hover = Some(A);
        state.apply(&Act::Save("a".to_owned()), &plane());
        assert_eq!(state.note, None, "a first save is refused");
        state
    }

    /// The screen position of the chart point `at` on `clip()` showing `span`.
    fn screen(at: [f64; 2], span: [f64; 4]) -> [f64; 2] {
        let c = clip();
        [
            f64::from(c.min.x) + (at[0] - span[0]) / (span[2] - span[0]) * f64::from(c.width()),
            f64::from(c.max.y) - (at[1] - span[1]) / (span[3] - span[1]) * f64::from(c.height()),
        ]
    }

    /// The centre of the star the requests draw first: its top vertex is one radius above it.
    fn star_centre(requests: &[Request]) -> [f64; 2] {
        let top = requests[0].line.points[0];
        [top[0], top[1] + STAR_RADIUS_PX]
    }

    fn distance_to(requests: &[Request], p: [f64; 2]) -> f64 {
        let mut best = f64::INFINITY;
        for r in requests {
            for w in r.line.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                let d = [b[0] - a[0], b[1] - a[1]];
                let len2 = d[0] * d[0] + d[1] * d[1];
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
                };
                let q = [a[0] + t * d[0], a[1] + t * d[1]];
                best = best.min(libm::hypot(p[0] - q[0], p[1] - q[1]));
            }
        }
        best
    }

    /// A point saved from a pixel is filled where the plane passes through it, its star at that pixel, one star's
    /// rings for a filled star and one for a hollow, the distance on it.
    fn filled(star_offset: f64) {
        let state = saved();
        let marks = stars(&state.store, &plane());
        let Mark::Filled { at, off_slice, .. } = marks[0].mark else {
            panic!(
                "the plane through the point does not fill its star: {:?}",
                marks[0].mark
            );
        };
        assert!(
            libm::hypot(at[0] - A[0], at[1] - A[1]) <= 1e-6 && off_slice <= LOCK,
            "the star is not at its pixel within the lock's tolerance"
        );
        let requests = star_requests(&Library::default(), &marks, clip(), HOME);
        assert_eq!(
            requests.len(),
            FILL_RINGS.len() + 1,
            "a filled star's rings and its label"
        );
        assert_eq!(
            requests.last().and_then(|r| r.label),
            Some(off_slice),
            "the distance is not on the star"
        );
        let drawing = engine::render::lines::draw::build(
            &requests,
            &engine::render::lines::ink::Func(|_| [0.0; 3]),
            &|t: &str, size: f64| [t.chars().count() as f64 * size * 0.6, size],
        );
        assert_eq!(drawing.labels.len(), 1, "the star's label is not placed");
        let c = star_centre(&requests);
        let want = screen(A, HOME);
        let off = libm::hypot(c[0] - want[0] - star_offset, c[1] - want[1]);
        assert!(off <= 0.01, "the star is {off} px off its pixel");
    }

    #[test]
    fn points_of_interest_filled_star_at_its_pixel() {
        filled(0.0);
        rejects("a star drawn one pixel off", || filled(1.0));
    }

    /// A plane moved off the slice gives a hollow star at the nearest chart point, labelled with its distance.
    fn hollow(offset: f64) {
        let state = saved();
        let mut moved = plane();
        moved.z0[5] += offset;
        let marks = stars(&state.store, &moved);
        let Mark::Hollow { off_slice, .. } = marks[0].mark else {
            panic!(
                "a plane off the slice by {offset} does not give a hollow star: {:?}",
                marks[0].mark
            );
        };
        assert!(off_slice > LOCK, "the distance is not above the tolerance");
        let requests = star_requests(&Library::default(), &marks, clip(), HOME);
        assert_eq!(
            requests.len(),
            2,
            "a hollow star is one outline and its label"
        );
        assert_eq!(
            requests.last().and_then(|r| r.label),
            Some(off_slice),
            "the distance is not on the star"
        );
    }

    #[test]
    fn points_of_interest_hollow_star_off_the_slice() {
        hollow(0.25);
        rejects("a plane that still holds the point", || hollow(0.0));
    }

    /// The contour of the point's own property passes through its star on each frame of a path that keeps it in its
    /// plane: zoom, pan and turn. `other` draws the contour of a second point's value instead.
    fn overlay_through_star(other: bool) {
        let star_store = saved().store;
        let mut state = saved();
        state.similar = vec!["E".to_owned()];
        if other {
            let mut elsewhere = PointsState::default();
            elsewhere.last_hover = Some([0.8, 0.2]);
            elsewhere.apply(&Act::Save("b".to_owned()), &plane());
            state.store = elsewhere.store;
        }
        let cell = f64::from(clip().width()) / CONTOUR_SAMPLES as f64;
        for (k, frame) in frames().into_iter().enumerate() {
            let mark = stars(&star_store, &frame)[0].mark;
            let Mark::Filled { at, .. } = mark else {
                panic!("frame {k}: the path left the point: {mark:?}");
            };
            let contours = similar_requests(&state, &Library::default(), &frame, clip(), HOME);
            assert!(!contours.is_empty(), "frame {k}: no contour");
            let d = distance_to(&contours, screen(at, HOME));
            assert!(
                d <= 0.75 * cell,
                "frame {k}: the contour passes {d} px from the star, a cell is {cell}"
            );
        }
    }

    /// Five frames of one plane through the point: zoom, pan and turn, each within the same plane.
    fn frames() -> Vec<Plane> {
        let base = plane();
        let scaled = |k: f64| {
            let mut p = base.clone();
            p.q1 = p.q1.map(|v| v * k);
            p.q2 = p.q2.map(|v| v * k);
            p
        };
        let mut panned = base.clone();
        for i in 0..8 {
            panned.z0[i] += 0.2 * base.q1[i];
        }
        let mut turned = base.clone();
        let (c, s) = (libm::cos(0.3), libm::sin(0.3));
        for i in 0..8 {
            turned.q1[i] = c * base.q1[i] + s * base.q2[i];
            turned.q2[i] = -s * base.q1[i] + c * base.q2[i];
        }
        vec![base.clone(), scaled(0.8), scaled(1.25), panned, turned]
    }

    #[test]
    fn points_of_interest_overlay_passes_through_the_star() {
        overlay_through_star(false);
        rejects("another point's property value", || {
            overlay_through_star(true)
        });
    }

    /// Saving and showing a point changes no byte of the sim key, and a point held in the sim would.
    fn off_the_key(into_sim: bool) {
        let (mut sim, _) = capture_view();
        let before = serde_json::to_string(&sim).expect("the key");
        let mut state = saved();
        state.apply(&Act::Show, &sim.plane);
        state.apply(&Act::Similar("E".to_owned()), &sim.plane);
        if into_sim {
            sim.plane.z0[0] = state.store.points()[0].state.m[0];
        }
        let after = serde_json::to_string::<SimConfig>(&sim).expect("the key");
        assert_eq!(before, after, "a point changed the sim key");
    }

    #[test]
    fn points_of_interest_change_no_sim_key() {
        off_the_key(false);
        rejects("a point in the sim key", || off_the_key(true));
    }

    /// A refused input has its note, and a success none.
    #[test]
    fn points_of_interest_refusals_are_noted() {
        let mut state = PointsState::default();
        state.apply(&Act::Save("a".to_owned()), &plane());
        assert_eq!(state.note.as_deref(), Some("no pixel was under the cursor"));
        state.last_hover = Some(A);
        state.apply(&Act::Save("  ".to_owned()), &plane());
        assert_eq!(state.note.as_deref(), Some("a name is needed"));
        state.apply(&Act::Save("a".to_owned()), &plane());
        assert_eq!(state.note, None);
        state.apply(&Act::Save("a".to_owned()), &plane());
        assert_eq!(state.note.as_deref(), Some("that name is taken"));
        rejects("a duplicate saved twice", || {
            assert_eq!(state.store.points().len(), 2, "a duplicate was saved");
        });
    }

    /// The real app, with the pointer over the figure (or not), then Overlays ▾ driven by clicks: the name typed in its
    /// field and Save pressed. Pass criteria, written before the run: with the pointer over the figure, the point is
    /// saved under the typed name and the overlay pass is handed requests for its star; with the pointer never over
    /// the figure, nothing is saved, the note says so and no request is made.
    fn save_through_the_menu(hover: bool) -> (PointsState, Vec<Request>) {
        use crate::app::App;
        use crate::explore::overlays_menu::{POINTS_NAME, POINTS_SAVE};
        use crate::tests::support::{click, click_scope, wheel_to};

        let (side, _, _) = super::hover_side();
        let mut app = App::new(side, super::FORMAT);
        let mut h = super::Headless::new(super::SIZE, super::PIXELS_PER_POINT);
        let _ = h.frame(&mut app, Vec::new());
        let layout = crate::layout::Layout::new(h.screen(), super::PIXELS_PER_POINT);
        if hover {
            let [s, t] = super::centre(12, 13);
            let at = crate::explore::hover_label::figure_pos(layout.field, s, t);
            let _ = h.frame(&mut app, vec![egui::Event::PointerMoved(at)]);
            let begun = std::time::Instant::now();
            while app.lines.points.last_hover.is_none() {
                assert!(
                    begun.elapsed() < std::time::Duration::from_secs(300),
                    "the pointer over the figure gave no pixel"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
                let _ = h.frame(&mut app, Vec::new());
            }
        }
        click(&mut h, &mut app, "Overlays ▾ 1");
        wheel_to(&mut h, &mut app, "overlays", POINTS_NAME.0);
        click_scope(&mut h, &mut app, POINTS_NAME.0);
        let _ = h.frame(&mut app, vec![egui::Event::Text("a".to_owned())]);
        let _ = h.frame(&mut app, Vec::new());
        click_scope(&mut h, &mut app, POINTS_SAVE.0);
        let _ = h.frame(&mut app, Vec::new());
        let requests = app.points_requests(layout.field, HOME);
        (std::mem::take(&mut app.lines.points), requests)
    }

    #[test]
    fn the_menu_saves_the_hovered_pixel_and_the_overlay_pass_gets_its_star() {
        let check = |hover: bool| {
            let (state, requests) = save_through_the_menu(hover);
            assert_eq!(state.note, None, "the save was refused");
            assert_eq!(state.store.points().len(), 1, "no point was saved");
            assert_eq!(state.store.points()[0].name, "a");
            assert!(!requests.is_empty(), "no star request is made");
        };
        check(true);
        rejects("a save with no pixel hovered", || check(false));
        let (state, requests) = save_through_the_menu(false);
        assert_eq!(state.note.as_deref(), Some("no pixel was under the cursor"));
        assert!(requests.is_empty());
    }

    /// Pass criteria, written before the run: a star whose chart point is outside the view draws nothing, and the same
    /// star inside the view draws its rings and label.
    #[test]
    fn a_star_off_the_view_draws_nothing() {
        let state = saved();
        let marks = stars(&state.store, &plane());
        let library = Library::default();
        let seen = star_requests(&library, &marks, clip(), HOME);
        assert!(!seen.is_empty());
        let away = [2.0, 2.0, 3.0, 3.0];
        assert!(star_requests(&library, &marks, clip(), away).is_empty());
        rejects("the view that holds the star drawing nothing", || {
            assert!(star_requests(&library, &marks, clip(), HOME).is_empty())
        });
    }

    /// Pass criteria, written before the run: the list holds `MAX_POINTS`, the next save is refused with a note, and
    /// removing a place frees it.
    #[test]
    fn the_list_is_full_at_its_limit() {
        use crate::explore::points::MAX_POINTS;
        let mut state = PointsState::default();
        state.last_hover = Some(A);
        for i in 0..MAX_POINTS {
            state.apply(&Act::Save(format!("p{i}")), &plane());
        }
        assert_eq!(state.store.points().len(), MAX_POINTS);
        state.apply(&Act::Save("extra".to_owned()), &plane());
        assert_eq!(state.note.as_deref(), Some("the list is full"));
        assert_eq!(state.store.points().len(), MAX_POINTS);
        state.apply(&Act::RemoveAt(0), &plane());
        assert_eq!(state.store.points().len(), MAX_POINTS - 1);
        state.apply(&Act::Save("extra".to_owned()), &plane());
        assert_eq!(state.note, None);
        rejects("a ninth point accepted", || {
            assert_eq!(state.store.points().len(), MAX_POINTS + 1)
        });
    }
}

/// The chart the app is started on picks the backend its field is computed by: `area_perimeter` is the CPU batch chart
/// over the plane's square, whose field is not the plane chart's, and a chart with no such name is refused, naming it.
/// Criteria, written before the run: on the capture view at 8 × 8 and horizon 2, the two backends' stored records
/// differ in at least one pixel's descriptor; `latent` is `Cpu`'s field bit for bit; `nonesuch` is refused.
mod chart_choice {
    use super::*;
    use crate::cli::real::backend_named;

    fn view() -> SimConfig {
        let (mut sim, _) = capture_view();
        sim.horizon.t = 2.0;
        sim
    }

    type Pick<'a> = &'a dyn Fn(&str) -> Result<Arc<dyn FieldBackend>, String>;

    fn check(pick: Pick) {
        let sim = view();
        let plane = Cpu.stored(&sim, [8, 8]).expect("the plane's field");
        let latent = pick("latent")
            .expect("latent")
            .stored(&sim, [8, 8])
            .expect("latent field");
        assert_eq!(
            latent.field, plane.field,
            "latent is the plane chart's field"
        );
        let batch = pick("area_perimeter")
            .expect("area_perimeter")
            .stored(&sim, [8, 8])
            .expect("the batch field");
        let differs = batch
            .records
            .iter()
            .zip(&plane.records)
            .any(|(a, b)| a.ic.V_0.to_bits() != b.ic.V_0.to_bits());
        assert!(
            differs,
            "the CPU batch chart's starts are the plane chart's"
        );
        let refused = pick("nonesuch").err().unwrap_or_default();
        assert!(
            refused.contains("nonesuch"),
            "an unknown chart is refused by name: {refused:?}"
        );
    }

    #[test]
    fn the_chart_the_app_starts_on_picks_its_field() {
        check(&backend_named);
        rejects("every name taken for the plane chart", || {
            check(&|name| {
                if name == "nonesuch" {
                    Err(name.to_owned())
                } else {
                    backend_named("latent")
                }
            })
        });
    }
}
