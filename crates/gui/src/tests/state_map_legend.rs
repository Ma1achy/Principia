//! The state map's legend block in Explore (state map SM9; render_gui_spec §G6): the Chart position stain's colour slot
//! drawn over the target chart, with a ring at the hovered system.
//!
//! Pass criteria, written before the runs:
//! - Drawn: the panel paints the block in the picture's own aspect ratio (its mesh's bounds 96 : 96 for the plane,
//!   96 : 48 for the sphere, to 0.01), each texel's colour from the picture; a mark inside at `(0.25, 0.5)` is a ring
//!   of radius 6 at that point of the block, a 1.6 stroke in white over a 3 outline in `#0b0b0e`; a mark past the edge
//!   at `(1, 0.5)` is the same ring in `#a8a8a8`, its centre 5 inside the block's right edge; the readout under the
//!   block names where the system is, or why it is not marked. Control: the legend with no mark, which paints no ring.
//! - Marked from the pixel's own record: on the real side following the paced march over the start view (`N = 8`,
//!   horizon 4), the State map asked for, hovering each of four texels marks the system the texel's own record holds:
//!   the mark is the source's twin of the CPU's stored record of that texel, under the quad's sim key, equal to it, and
//!   the four marks differ. Control: the expectation taken from the texel to the right.

use std::sync::Arc;

use eframe::egui::{pos2, vec2, Rect, Shape};
use engine::contract::interface::EngineInterface;
use engine::contract::legend::{ChartMark, Legend, LegendKey};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::chart_position::legend::{picture, Shape as ChartShape, WIDTH};
use engine::contract::stain::chart_position::slot::NodeParams;
use engine::contract::stain::chart_position::Settings;
use engine::field::{Cpu, FieldBackend};

use super::mock_drawn::{legend_shapes, legend_texts};
use super::real_copies::settled;
use super::support::rejects_with;
use crate::explore::legend::{
    HOVER_TO_MARK, RING_INSIDE, RING_OUTLINE, RING_OUTLINE_SRGB8, RING_PAST, RING_PIN, RING_R,
    RING_STROKE,
};
use crate::side::{EngineSide, RealSide};

fn chart_legend(shape: ChartShape, mark: Option<ChartMark>) -> Legend {
    Legend {
        keys: vec![LegendKey::Chart {
            title: "State map · on the target chart".into(),
            picture: picture(
                shape,
                &NodeParams::default(),
                &Settings::default().window,
                false,
                WIDTH,
            ),
            mark,
        }],
    }
}

/// One ring stroke painted: `(centre, radius, width, colour)`.
type Stroke = (eframe::egui::Pos2, f32, f32, [u8; 3]);

/// The block's bounds (the largest mesh's) and the ring strokes painted.
fn painted(legend: &Legend) -> (Rect, Vec<Stroke>) {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 400.0));
    let shapes = legend_shapes(legend, rect, 1.0);
    let block = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) => Some(m.calc_bounds()),
            _ => None,
        })
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the block's mesh");
    let rings = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some((
                c.center,
                c.radius,
                c.stroke.width,
                [c.stroke.color.r(), c.stroke.color.g(), c.stroke.color.b()],
            )),
            _ => None,
        })
        .collect();
    (block, rings)
}

fn check_drawn(marked: bool) {
    let inside = ChartMark::At {
        at: [0.25, 0.5],
        inside: true,
        readout: "this pixel's system now: (0.250, 0.500)".into(),
    };
    let (block, rings) = painted(&chart_legend(
        ChartShape::Plane,
        marked.then(|| inside.clone()),
    ));
    println!("plane block {block:?}, rings {rings:?}");
    assert!(
        (block.width() / block.height() - 1.0).abs() < 0.01,
        "the plane's block is not square: {block:?}"
    );
    let at = block.min + vec2(0.25 * block.width(), 0.5 * block.height());
    assert_eq!(
        rings,
        vec![
            (at, RING_R, RING_OUTLINE, RING_OUTLINE_SRGB8),
            (at, RING_R, RING_STROKE, RING_INSIDE)
        ],
        "the ring inside"
    );
    let texts = legend_texts(
        &chart_legend(ChartShape::Plane, Some(inside)),
        Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 400.0)),
    );
    assert!(
        texts.iter().any(|(t, _)| t.contains("(0.250, 0.500)")),
        "the readout: {texts:?}"
    );
    let past = ChartMark::At {
        at: [1.0, 0.5],
        inside: false,
        readout: "past".into(),
    };
    let (block, rings) = painted(&chart_legend(ChartShape::Plane, Some(past)));
    let pinned = pos2(block.max.x - RING_PIN, block.min.y + 0.5 * block.height());
    assert_eq!(
        rings,
        vec![
            (pinned, RING_R, RING_OUTLINE, RING_OUTLINE_SRGB8),
            (pinned, RING_R, RING_STROKE, RING_PAST)
        ],
        "the ring past the edge"
    );
    let (sphere, _) = painted(&chart_legend(ChartShape::Sphere, None));
    assert!(
        (sphere.width() / sphere.height() - 2.0).abs() < 0.01,
        "the sphere's block is not 2 : 1: {sphere:?}"
    );
    let unmarked = legend_texts(
        &chart_legend(ChartShape::Plane, None),
        Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 400.0)),
    );
    assert!(
        unmarked.iter().any(|(t, _)| t == HOVER_TO_MARK),
        "no readout while nothing is hovered: {unmarked:?}"
    );
}

/// A system inside the square within [`RING_PIN`] of its edge: its ring sits at its own point, not pinned in; marked
/// past the edge (`inside` false), the same point is pinned, which the control reads.
fn check_near_edge(inside: bool) {
    let near = ChartMark::At {
        at: [0.02, 0.5],
        inside,
        readout: "this pixel's system now: (0.020, 0.500)".into(),
    };
    let (block, rings) = painted(&chart_legend(ChartShape::Plane, Some(near)));
    let at = block.min + vec2(0.02 * block.width(), 0.5 * block.height());
    println!(
        "near the edge: point {at:?}, {:.2} pt in; rings {rings:?}",
        at.x - block.min.x
    );
    assert!(
        at.x - block.min.x < RING_PIN,
        "the point is not within the pin"
    );
    assert_eq!(
        rings.iter().map(|r| r.0).collect::<Vec<_>>(),
        vec![at, at],
        "the ring near the edge is not at its point"
    );
    assert_eq!(
        rings[1].3, RING_INSIDE,
        "the ring near the edge is not white"
    );
}

#[test]
fn state_map_legend_inside_ring_near_the_edge() {
    check_near_edge(true);
    rejects_with(
        "the same point marked past the edge, so pinned",
        "the ring near the edge is not at its point",
        || check_near_edge(false),
    );
}

#[test]
fn state_map_legend_block_and_ring_drawn() {
    check_drawn(true);
    rejects_with("a legend with no mark", "the ring inside", || {
        check_drawn(false)
    });
}

/// The State map, asked for on `side`, its stain assembled.
fn state_map(side: &mut RealSide) {
    let g = engine::contract::stain::preset::library()
        .expect("the presets")
        .into_iter()
        .find(|p| p.id == "state_map")
        .expect("the State map preset")
        .graph;
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    side.wait_for_stain();
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

fn hover(side: &mut RealSide, at: [f64; 2]) {
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::Hover(engine::contract::render_state::Hover {
            at: Some(at),
        })),
        no_history: true,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

/// `shift` takes the expectation from the texel `shift` to the right.
fn check_marked(side: &mut RealSide, shift: usize) {
    let mut marks = Vec::new();
    for at in [[0.31, 0.44], [0.69, 0.56], [0.12, 0.88], [0.56, 0.19]] {
        hover(side, at);
        let key = side.hover_key().expect("a texel under the cursor");
        let got = side.chart_mark().expect("a mark");
        let stored = Cpu
            .stored(&key.sim, key.size)
            .unwrap_or_else(|e| panic!("{e}"));
        let [x, y] = [key.texel[0] + shift, key.texel[1]];
        let record = stored.record(x, y);
        let state = record.read(&stored.read);
        let graph = crate::real::chart_position_view(
            side.engine().snapshot().render.stain_graph.clone(),
            &side.engine().snapshot().sim,
        )
        .0;
        let want = engine::contract::stain::chart_position::mark(
            &graph,
            &side.engine().snapshot().sim,
            &state,
            [record.ic.m0, record.ic.m1, record.ic.m2],
        )
        .expect("the State map's mark");
        println!("texel {:?}: {got:?}", key.texel);
        assert_eq!(
            got, want,
            "the mark is not the hovered texel's own record's"
        );
        marks.push(got);
    }
    marks.dedup();
    assert_eq!(marks.len(), 4, "two texels marked the same: {marks:?}");
}

#[test]
fn state_map_legend_marks_the_hovered_record() {
    let (mut side, _canvas): (RealSide, Arc<crate::real::RealCanvas>) = settled(0);
    state_map(&mut side);
    check_marked(&mut side, 0);
    rejects_with(
        "the expectation taken from the next texel",
        "the mark is not the hovered texel's own record's",
        || check_marked(&mut side, 1),
    );
}
