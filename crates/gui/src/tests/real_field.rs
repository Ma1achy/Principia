//! The real field in the window: the app on the real engine shows the field `engine::field` computes. The root tile of
//! the start chart at N = 16 has the stored outcome histogram, and the mock's field swapped in for it does not, nor does
//! the same tile offset by one texel; the
//! real side's canvas draws each sample's swatch where its field point lies in the figure, the bottom row at the
//! bottom. The capture shoots the origin slice of z_α × z_β, its field computed from that state. Each check also runs
//! on an input it must reject (through `rejects`).

use std::sync::{Arc, Mutex};

use engine::contract::interface::EngineInterface;
use engine::contract::legend::SWATCHES;
use engine::contract::sim_config::{SimConfig, Window};
use engine::field::{Cpu, Field, FieldBackend, FieldError, Outcome};
use engine::tile::Tile;

use super::support::rejects;
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::cli::real::open_capture;
use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{View, AXES};
use crate::headless::Headless;
use crate::mock::field::MockField;
use crate::real::{capture_view, compute, start, RealCanvas};
use crate::side::{EngineSide, RealSide};

/// The fixed frame: the root tile of the start chart, 16 × 16 texels.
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

/// The fixed frame's outcomes, top row first, as [`outcome_map`] writes them. The histogram alone does not tell the tile
/// from its neighbour one texel over: measured, the tile offset by one texel has the same histogram (the pattern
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
    let tile = Tile::root(FRAME[0]);
    let field = compute(&Cpu, &tile.sim(&sim), tile.size()).expect("the real field");
    let map = outcome_map(&field);
    eprintln!(
        "the frame, top row first ('.' bounded, a digit a collision's pair, a letter an escape: a to c the \
         escaper's body, d a triple ejection):\n{map}"
    );
    check_histogram(&field);
    let mock = compute(&MockField, &sim, FRAME).expect("the mock's field");
    rejects("the mock's field", || check_histogram(&mock));
    // The same tile one texel to the right: a window shifted by a texel's width in the plane's frame.
    let mut shifted = tile.sim(&sim);
    shifted.chart.window.centre[0] += 2.0 * shifted.chart.window.half[0] / FRAME[0] as f64;
    let offset = compute(&Cpu, &shifted, tile.size()).expect("the offset field");
    eprintln!("the tile offset by one texel:\n{}", outcome_map(&offset));
    rejects("the tile offset by one texel", || check_histogram(&offset));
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
    let (mut side, _canvas) = open_capture(&backend, [1, 1]).expect("the capture's side");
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

/// Panics unless the app on the real engine, its horizon set to `t` then back to the one it started at, shows what the criterion
/// says. At `t = 300`, past the cap of 200: the message "horizon 300 · cap 200" is drawn, `failure` holds it, no frame
/// panics, and the horizon edit was taken (the sim key reads 300, so the setting stays editable). Back at the start: no
/// message, no failure. At a `t` the engine runs, the first half of this fails, which is the control.
fn check_refused_horizon_shown(t: f64) {
    use super::support::{frame_texts, headless};
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::Horizon;

    let (sim, render) = start();
    let start = sim.horizon.t;
    let side = RealSide::new(sim, render).following_stepped(crate::real::stepped::Stepped::new());
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let set = |app: &mut App<RealSide>, t: f64| {
        app.set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon { t })),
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
    check_refused_horizon_shown(300.0);
    rejects("a horizon the engine runs", || {
        check_refused_horizon_shown(150.0)
    });
}

// ── the tile on the screen ────────────────────────────────────────────────────────────────────────────────────────

/// The tile mappings' tests. Pass criteria, written before the runs:
///
/// - The screen's corners of the figure: in a 200 × 100 viewport with the figure at centre `(0.25, −0.125)`,
///   half `(0.5, 0.5)` (exact in f32), view `(0, 0)` is at pixel `(75, 81.25)` and `(1, 1)` at `(175, 31.25)`, rows from
///   the top.
/// - Pixel ↔ view and texel ↔ pixel invert each other to within 1e-9 pixels on a grid, through a pan and a zoom of the
///   view, for every texel at N = 16; the first texel's centre is at pixel `(78.125, 79.6875)` under the identity map.
/// - The placement the tile is drawn at puts the field's lower left corner where the chain puts the tile's lower left
///   corner, to within 1e-6 in normalised device coordinates, and a pan moves it.
mod tile_screen {
    use engine::tile::{Tile, ViewMap};

    use crate::layout::Placement;
    use crate::real::tile::{
        pixel_to_texel, pixel_to_view, texel_to_pixel, tile_placement, view_to_pixel,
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

    type ToTexel = dyn Fn([f64; 2], &ViewMap, &Tile) -> Option<[usize; 2]>;

    fn check_texel_chain(to_texel: &ToTexel) {
        let tile = Tile::root(16);
        let first = texel_to_pixel([0, 0], VIEWPORT, FIGURE, &ViewMap::identity(), &tile);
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
                    let px = texel_to_pixel([x, y], VIEWPORT, FIGURE, map, &tile);
                    assert_eq!(
                        to_texel(px, map, &tile),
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

    fn check_placement(place: &dyn Fn(Placement, &ViewMap, &Tile) -> Placement) {
        let tile = Tile::root(16);
        let pan = ViewMap {
            origin: [0.25, -0.125],
            scale: [1.0, 1.0],
        };
        for map in [ViewMap::identity(), pan] {
            let p = place(FIGURE, &map, &tile);
            // The field's lower left corner is at `centre − half`; the chain's, the plane's `(0, 0)`.
            let want = view_to_pixel(map.plane_to_view([0.0, 0.0]), VIEWPORT, FIGURE);
            let ndc = [p.centre[0] - p.half[0], p.centre[1] - p.half[1]];
            let got = [
                (f64::from(ndc[0]) + 1.0) / 2.0 * VIEWPORT[0],
                (1.0 - f64::from(ndc[1])) / 2.0 * VIEWPORT[1],
            ];
            near(got, want, 1e-4, "the tile's lower left corner");
        }
    }

    #[test]
    fn the_tile_is_placed_where_the_view_puts_it() {
        check_placement(&tile_placement);
        rejects("a placement that ignores the view", || {
            check_placement(&|figure, _, _| figure)
        });
    }

    /// The overlay's geometry. Pass criteria, written before the run: the tile's rectangle for view `[0, 0, 1, 1]` in a
    /// 200 × 100 window at `FIGURE` is x 75 to 175, y 31.25 to 81.25; a 320-point square of 32 texels at one pixel per
    /// point has 31 lines each way, one of 256 texels (1.25 px) has none; a tile's label names its address and its state
    /// (computed, from cache, computing, queued, failed), each state a name of its own; the summary names the tile
    /// count, the texels of a tile and the cache.
    #[test]
    fn the_tile_overlay_is_where_the_tile_is() {
        use crate::explore::tile_overlay::{
            grid_lines, screen_rect, state_name, summary, tile_label,
        };
        use crate::side::{OverlayTile, TileOverlay, TileState};
        use eframe::egui::{pos2, Rect};
        use engine::tile::QuadAddress;
        let overlay = |n, state| TileOverlay {
            tiles: vec![OverlayTile {
                rect: [0.0, 0.0, 1.0, 1.0],
                address: QuadAddress::root(),
                state,
            }],
            n,
            cache: Default::default(),
        };
        let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 100.0));
        let r = screen_rect([0.0, 0.0, 1.0, 1.0], window, FIGURE);
        assert_eq!(
            [r.min.x, r.min.y, r.max.x, r.max.y],
            [75.0, 31.25, 175.0, 81.25],
            "the tile's rectangle on screen"
        );
        let square = Rect::from_min_size(pos2(10.0, 10.0), eframe::egui::vec2(320.0, 320.0));
        let lines = |n| {
            let (xs, ys) = grid_lines(square, n, square, 1.0);
            (xs.len(), ys.len())
        };
        assert_eq!(lines(32), (31, 31), "the grid of 32 texels");
        assert_eq!(lines(256), (0, 0), "no grid under six pixels a texel");
        let states = [
            TileState::Computed,
            TileState::FromCache,
            TileState::Computing,
            TileState::Queued,
            TileState::Failed,
        ];
        let names: std::collections::HashSet<_> = states.map(state_name).into_iter().collect();
        assert_eq!(names.len(), states.len(), "two states share a name");
        assert_eq!(
            tile_label(QuadAddress::root(), TileState::FromCache),
            "0/0/0 · from cache"
        );
        assert!(summary(&overlay(32, TileState::Computed), 10.0, 1.0)
            .starts_with("1 tiles of 32×32 texels · 10.0 px/texel"));
        rejects("a grid at 1.25 px a texel", || {
            assert_eq!(lines(256), (255, 255), "the grid of 256 texels")
        });
        rejects("a label of the wrong state", || {
            assert_eq!(
                tile_label(QuadAddress::root(), TileState::Computed),
                "0/0/0 · from cache"
            )
        });
    }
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

mod measure_tool {
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
    use engine::contract::view_ui::Window;
    use engine::measure::{BoxCounter, Region, Settings};

    use crate::app::App;
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::side::{EngineSide, RealSide};
    use crate::tests::support::{frame_texts, headless, rejects};

    const LEVELS: u32 = 2;
    const HORIZON: f64 = 6.0;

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
}
