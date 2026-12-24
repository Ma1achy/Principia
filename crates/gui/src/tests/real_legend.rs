//! The Legend on the real engine: the keys of the colouring the figure draws, read from the frame itself.
//!
//! Pass criteria, fixed before the run:
//! - on the GPU, every pixel of the real canvas's draw that is not the canvas background is exactly one outcome
//!   entry's swatch, 8-bit code for 8-bit code, and each entry's share is the pixels drawn in its colour over the
//!   pixels drawn in any, to 1e-9; it holds for the shipped palette and for a swatch edited on the node;
//! - the real app's snapshot carries the outcome key, nine entries whose shares sum to 100 to 1e-9, and the panel
//!   draws their labels; switching the stain to Outcome × t_end adds its lightness bar and its styles;
//! - before the first draw the snapshot carries no key, and while a stain that does not compile is asked for the
//!   legend stays the one of the picture still drawn, equal to it;
//! - a capture's shot shows the outcome key's labels;
//! - a following side whose first quad has not landed carries no key, though its canvas has painted the stand-in;
//! - a picture of 4 copies (`E = 3`) carries the outcome key, nine entries summing to 100 to 1e-9;
//! - a sample's weight is the pixels of the clipped figure the draw at a placement takes from it, rows from the
//!   bottom, and a sample of a cell marked a repeat weighs 0;
//! - over the periodic `β` plane viewed past one period, a cell is marked its own system exactly where it lies in the
//!   first period, and there are cells of both kinds;
//! - while a stain fails and the payload changes under it, the legend stays the one last given, whatever the view.
//!
//! Each check is also run on an input it must reject (through `rejects`).

use std::sync::Arc;

use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::legend::drawn::{self, Frame, OUTCOME};
use engine::contract::legend::{Legend, LegendKey, SwatchStyle};
use engine::contract::render_state::{NodeId, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::snapshot::Snapshot;
use engine::contract::store::StateStore;
use engine::field::{Cpu, Field};
use engine::presets;
use engine::quadtree::device::Device;
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};

use super::real_stain_drawn::{every_class, plain, plain_in, PX};
use super::support::{frame_texts, headless, rejects};
use crate::app::App;
use crate::capture::{Shot, FORMAT};
use crate::cli::real::open_capture;
use crate::device::default_background;
use crate::headless::Headless;
use crate::real::legend::Counted;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, RealSide};

/// The outcome palette's node in the start graph.
const PALETTE: NodeId = NodeId(3);

/// The figure a plain draw of `field` covers: [`PX`] pixels a sample, the whole viewport drawn.
fn counted(field: &Field) -> Counted {
    let [w, h] = field.size.map(|n| (n * PX) as u32);
    Counted {
        viewport: [w, h],
        clip: [0, 0, w, h],
    }
}

/// The outcome key's entries as colour and share.
fn outcome_entries(l: &Legend) -> Vec<([u8; 3], f64, String)> {
    let Some(LegendKey::Categorical { title, entries }) = l.keys.first() else {
        panic!("no categorical key first: {l:?}");
    };
    assert_eq!(title, OUTCOME);
    entries
        .iter()
        .map(|e| match e.swatch {
            SwatchStyle::Flat(c) => (c, e.share, e.label.clone()),
            other => panic!("`{}` drawn {other:?}", e.label),
        })
        .collect()
}

/// Asserts `rgba`, a plain draw, is drawn in `l`'s outcome swatches alone, besides the background, and that each
/// share is its colour's pixels over the pixels drawn in any.
fn check_drawn(rgba: &[u8], l: &Legend) {
    let entries = outcome_entries(l);
    let background = default_background();
    let mut counts = vec![0u64; entries.len()];
    for px in rgba.chunks_exact(4) {
        let c = [px[0], px[1], px[2]];
        if c == background {
            continue;
        }
        let k = entries
            .iter()
            .position(|e| e.0 == c)
            .unwrap_or_else(|| panic!("the frame draws {c:?}, which is no swatch of the legend"));
        counts[k] += 1;
    }
    let total: u64 = counts.iter().sum();
    assert!(total > 0, "nothing drawn in a class");
    for (e, &n) in entries.iter().zip(&counts) {
        let want = 100.0 * n as f64 / total as f64;
        assert!(
            (e.1 - want).abs() < 1e-9,
            "`{}`'s share {} is not its drawn pixels' {want}",
            e.2,
            e.1
        );
    }
}

/// The start graph with one swatch edited on the node.
fn edited() -> StainGraph {
    let mut g = start().1.stain_graph;
    let param = engine::contract::legend::SWATCHES[6].param;
    g.set_param(PALETTE, param, vec![0.2, 0.6, 0.9])
        .expect("a colour");
    g
}

/// `g`'s legend over `canvas`'s field as a plain draw of it covers the viewport, built straight from the engine.
fn legend_of(canvas: &RealCanvas, field: &Field, g: &StainGraph) -> Legend {
    let weights = crate::real::legend::weights(
        field.size,
        crate::layout::Placement::IDENTITY,
        Some(counted(field)),
        None,
    );
    drawn::legend(
        &Frame {
            graph: g,
            field,
            records: None,
            ranges: &canvas.reported().ranges,
            horizon_steps: 0,
            bar_samples: crate::real::legend::BAR_SAMPLES,
        },
        &weights,
    )
}

#[test]
fn real_legend_swatches_are_the_drawn_pixels() {
    let field = every_class();
    let canvas = RealCanvas::open(&field).expect("a GPU adapter for the real canvas");
    let shipped = plain(&canvas, field.size);
    check_drawn(&shipped, &canvas.legend(Some(counted(&field)), None));
    let drawn_edited = plain_in(&canvas, field.size, edited());
    assert_ne!(drawn_edited, shipped, "the edit drew nothing new");
    check_drawn(&drawn_edited, &canvas.legend(Some(counted(&field)), None));
    // A palette edit on one side only.
    let unedited = legend_of(&canvas, &field, &start().1.stain_graph);
    rejects("an edited draw keyed by the unedited palette", || {
        check_drawn(&drawn_edited, &unedited)
    });
    let edited_legend = legend_of(&canvas, &field, &edited());
    rejects("the shipped draw keyed by an edited palette", || {
        check_drawn(&shipped, &edited_legend)
    });
    // Shares that are not the drawn pixels': the legend of the whole draw held to its top half.
    let top = &shipped[..shipped.len() / 2];
    rejects("half the draw keyed by the whole one's shares", || {
        check_drawn(top, &canvas.legend(Some(counted(&field)), None))
    });
}

/// Asserts the snapshot carries the outcome key: nine entries whose shares sum to 100.
fn check_snapshot(s: &Snapshot) {
    let entries = outcome_entries(&s.legend);
    assert_eq!(entries.len(), 9, "{entries:?}");
    let sum: f64 = entries.iter().map(|e| e.1).sum();
    assert!((sum - 100.0).abs() < 1e-9, "the shares sum to {sum}");
}

/// Draws frames of `app` until its snapshot's legend passes `done`, at most 50; the snapshot is read every
/// `SNAPSHOT_INTERVAL_S`, and the figure keeps its last picture until a new stain has compiled.
fn draw_until(
    h: &mut Headless,
    app: &mut App<RealSide>,
    canvas: &RealCanvas,
    done: impl Fn(&Legend) -> bool,
) -> Vec<String> {
    for _ in 0..50 {
        let _ = frame_texts(h, app);
        let _ = crate::capture::render_frame_on(canvas, app, h);
        canvas.wait();
        if done(&app.snapshot().legend) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs_f64(
            crate::app::SNAPSHOT_INTERVAL_S,
        ));
    }
    frame_texts(h, app)
}

/// The stain set on `app`, recompiled.
fn set_stain(app: &mut App<RealSide>, g: StainGraph) {
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    app.side().recompile();
}

#[test]
fn real_legend_the_snapshot_carries_the_frames_keys() {
    let (side, canvas) = open_capture(&Cpu, [16, 16], None).expect("the real side");
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    // Nothing drawn yet: the opening field is a stand-in, and keys of it would be keys of no picture.
    let empty = |l: &Legend| assert!(l.keys.is_empty(), "keys before a draw: {l:?}");
    empty(&app.snapshot().legend);
    let texts = draw_until(&mut h, &mut app, &canvas, |l| !l.keys.is_empty());
    check_snapshot(app.snapshot());
    for e in outcome_entries(&app.snapshot().legend) {
        assert!(texts.contains(&e.2), "the panel does not show `{}`", e.2);
    }
    let drawn_outcome = app.snapshot().legend.clone();
    rejects("the keys of a drawn frame", || empty(&drawn_outcome));
    let (sim, render) = start();
    rejects("a store whose legend is never set", || {
        check_snapshot(&StateStore::new(sim, render).snapshot())
    });
    // A palette that does not compile: the figure keeps the last picture, and the legend keeps its keys.
    let mut broken = app.snapshot().render.stain_graph.clone();
    broken
        .set_occupant(
            PALETTE,
            engine::contract::stain::graph::Occupant::Custom(
                "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(nothing); }\n".into(),
            ),
        )
        .expect("the graph takes it");
    set_stain(&mut app, broken.clone());
    for _ in 0..10 {
        let _ = draw_until(&mut h, &mut app, &canvas, |_| true);
    }
    app.side().wait_for_stain();
    let _ = draw_until(&mut h, &mut app, &canvas, |_| true);
    assert!(
        !canvas.reported().problems.is_empty(),
        "the broken palette compiled"
    );
    let held = app.snapshot().legend.clone();
    assert_eq!(
        held, drawn_outcome,
        "the legend did not keep the last picture's keys"
    );
    let field = canvas.current().1.field.clone();
    let of_broken = drawn::legend(
        &Frame {
            graph: &broken,
            field: &field,
            records: None,
            ranges: &Default::default(),
            horizon_steps: 0,
            bar_samples: crate::real::legend::BAR_SAMPLES,
        },
        &vec![1; field.size[0] * field.size[1]],
    );
    rejects("the keys of the graph asked for, not drawn", || {
        assert_eq!(
            of_broken, drawn_outcome,
            "the legend did not keep the last picture's keys"
        )
    });
    // Another colouring: the keys follow it.
    set_stain(&mut app, presets::outcome_t_end().expect("a graph"));
    let texts = draw_until(&mut h, &mut app, &canvas, |l| l.keys.len() > 1);
    let keys = &app.snapshot().legend.keys;
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert!(
        matches!(&keys[1], LegendKey::Ramp { title, .. } if title == "lightness · t_end_step"),
        "{keys:?}"
    );
    assert!(
        texts.iter().any(|t| t == "t_end_step · styles"),
        "the panel does not show the styles key: {texts:?}"
    );
    check_snapshot(app.snapshot());
}

/// Asserts `names`, a shot's accessible names, hold the Legend's outcome key: its title and every label.
fn shows_outcome_key(names: &[crate::headless::Name], legend: &Legend) {
    let names: Vec<&str> = names.iter().map(|n| n.name.as_str()).collect();
    for (_, _, label) in outcome_entries(legend) {
        assert!(
            names.contains(&label.as_str()),
            "the shot does not show `{label}`"
        );
    }
}

#[test]
fn real_legend_a_capture_shows_the_keys_it_draws() {
    // A capture's frames run headless, painting nothing, until its shot.
    let shoot = |shot: fn(&dyn Canvas, &mut App<RealSide>, &mut Headless) -> Shot| {
        let (side, canvas) = open_capture(&Cpu, [16, 16], None).expect("the real side");
        let mut app = App::new(side, FORMAT);
        let mut h = headless();
        for _ in 0..3 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let shot = shot(canvas.as_ref(), &mut app, &mut h);
        (shot.names, app.snapshot().legend.clone())
    };
    let (names, legend) = shoot(crate::capture::final_shot);
    shows_outcome_key(&names, &legend);
    let (unpainted, _) = shoot(crate::capture::render_frame_on);
    rejects("a shot whose frame is the first painted", || {
        shows_outcome_key(&unpainted, &legend)
    });
}

/// A quad source that never delivers: the window's first frames, before any quad lands.
pub(super) struct Never(pub(super) u64);

impl QuadSource for Never {
    fn submit(&mut self, _: &Request) -> JobId {
        self.0 += 1;
        JobId(self.0)
    }

    fn poll(&mut self, _: usize) -> Vec<Delivery> {
        Vec::new()
    }

    fn cancel(&mut self, _: JobId) {}

    fn busy(&self) -> bool {
        true
    }

    fn device(&self) -> Device {
        Device::Cpu
    }
}

#[test]
fn real_legend_no_keys_before_a_quad_lands() {
    let (sim, render) = start();
    let canvas = Arc::new(RealCanvas::of(crate::real::blank()).expect("the real canvas"));
    let side = RealSide::with_canvas(sim, render, canvas.clone()).following(Never(0));
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    for _ in 0..3 {
        let _ = crate::capture::render_frame_on(canvas.as_ref(), &mut app, &mut h);
        canvas.wait();
    }
    let empty = |l: &Legend| assert!(l.keys.is_empty(), "keys of the stand-in: {l:?}");
    empty(&app.snapshot().legend);
    // The canvas keys the stand-in it painted: the side is what holds them back.
    let painted = canvas.legend(None, None);
    rejects("the stand-in's own keys", || empty(&painted));
}

#[test]
fn real_legend_a_picture_of_copies_keys_its_centres() {
    let (side, canvas) = super::real_copies::settled(3);
    assert_eq!(canvas.drawn_copies().0, 4, "the picture is not of 4 copies");
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let before = app.snapshot().clone();
    for _ in 0..3 {
        let _ = crate::capture::render_frame_on(canvas.as_ref(), &mut app, &mut h);
        canvas.wait();
    }
    check_snapshot(app.snapshot());
    rejects("the snapshot before the picture was painted", || {
        check_snapshot(&before)
    });
}

/// Asserts the weights of a 2 × 2 field drawn over the right half of an 8 × 8 viewport, its bottom two pixel rows
/// clipped off, with the right column of cells marked repeats where `repeats` is: columns of 2 pixels each, the top
/// row of samples 4 pixels high and the bottom one 2.
fn check_weights(weights: &[u64], repeats: bool) {
    let want = if repeats { [4, 0, 8, 0] } else { [4, 4, 8, 8] };
    assert_eq!(weights, want, "the weights are not the drawn pixels'");
}

#[test]
fn real_legend_weights_are_the_figures_own_pixels() {
    let placement = crate::layout::Placement {
        centre: [0.5, 0.0],
        half: [0.5, 1.0],
    };
    let counted = Some(Counted {
        viewport: [8, 8],
        clip: [0, 0, 8, 6],
    });
    let systems = crate::real::legend::Systems {
        across: [2, 1],
        own: vec![true, false],
    };
    let plain = crate::real::legend::weights([2, 2], placement, counted, None);
    check_weights(&plain, false);
    let own = crate::real::legend::weights([2, 2], placement, counted, Some(&systems));
    check_weights(&own, true);
    let flipped: Vec<u64> = plain[2..].iter().chain(&plain[..2]).copied().collect();
    rejects("the rows taken from the top", || {
        check_weights(&flipped, false)
    });
    rejects("every copy counted", || check_weights(&plain, true));
}

/// Asserts `own` marks a cell of `grid` its own system exactly where the cell lies in the first period of `v`, `[0, 1)`
/// on the periodic `β` plane, and that both kinds are there.
fn check_own_systems(grid: &engine::quadtree::grid::Grid, own: &[bool]) {
    let cells = grid.cells();
    assert_eq!(cells.len(), own.len());
    for (a, &own) in cells.iter().zip(own) {
        let r = a.rect();
        let first = r[1] >= 0.0 && r[3] <= 1.0;
        assert_eq!(own, first, "cell {a:?} at v {:?}: own {own}", [r[1], r[3]]);
    }
    assert!(
        own.contains(&true) && own.contains(&false),
        "one kind of cell only: {own:?}"
    );
}

#[test]
fn real_legend_a_view_past_one_period_counts_each_system_once() {
    let (mut sim, render) = start();
    sim.horizon.t = 2.0;
    // `z_α × z_β` with `z_β = (2v − 1)·π`: a period of 1 in `v`.
    let axis = |k: usize, c: f64| core::array::from_fn(|i| if i == k { c } else { 0.0 });
    sim.plane = engine::contract::sim_config::Plane {
        z0: [0.0; 8],
        q1: axis(0, 1.0),
        q2: axis(1, std::f64::consts::PI),
    };
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(crate::real::paced::Paced::new())
        .tracing_hover_inline();
    side.set_quad_resolution(8);
    side.set_copies(0);
    side.figure_view(crate::side::FigureView {
        size: [16, 32],
        placement: crate::layout::Placement::IDENTITY,
        clip: [0, 0, 16, 32],
        background: [0, 0, 0],
    });
    let span = [0.0, 0.0, 1.0, 2.0];
    let mut frames = 0;
    loop {
        side.show_span(span);
        if !side.computing() {
            break;
        }
        frames += 1;
        assert!(frames < 1_000_000, "the march never finished");
    }
    side.show_span(span);
    let (grid, _) = side.drawn_grid().expect("a picture of quads");
    let systems = side.systems().expect("a picture anchored on its quads");
    assert_eq!(systems.across, grid.across);
    check_own_systems(&grid, &systems.own);
    let every = vec![true; systems.own.len()];
    rejects("every copy counted", || check_own_systems(&grid, &every));
}

#[test]
fn real_legend_a_failing_stain_keeps_its_legend_over_new_records() {
    let field = every_class();
    let canvas = RealCanvas::open(&field).expect("a GPU adapter for the real canvas");
    let _ = plain(&canvas, field.size);
    let held = canvas.legend(Some(counted(&field)), None);
    assert!(!held.keys.is_empty(), "no legend of the first draw");
    // A palette that does not compile: the last picture's pipeline draws on.
    let mut broken = start().1.stain_graph;
    broken
        .set_occupant(
            PALETTE,
            engine::contract::stain::graph::Occupant::Custom(
                "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(nothing); }\n".into(),
            ),
        )
        .expect("the graph takes it");
    let _ = plain_in(&canvas, field.size, broken);
    assert!(
        !canvas.reported().problems.is_empty(),
        "the broken palette compiled"
    );
    // New records of another size, and a view of them.
    let other = Field {
        size: [4, 4],
        outcomes: every_class().outcomes[..16].to_vec(),
    };
    canvas.set_payload(crate::real::Payload::outcomes(other.clone()).expect("a payload"));
    let _ = plain(&canvas, other.size);
    let kept = canvas.legend(Some(counted(&other)), None);
    assert_eq!(kept, held, "the legend is not the one last given");
    // The stain sound again: the new records are classed, and their legend is another.
    let _ = plain_in(&canvas, other.size, start().1.stain_graph);
    let fresh = canvas.legend(Some(counted(&other)), None);
    rejects("the new records' own legend", || {
        assert_eq!(fresh, held, "the legend is not the one last given")
    });
}
