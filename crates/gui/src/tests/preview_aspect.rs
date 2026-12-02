//! Every preview of the slice keeps the viewport's aspect (render_gui_spec §G1): the Stain page's preview
//! and the Chart builder's quick render are the Explore figure's aspect, in a window of any shape, and never stretched
//! or cropped; the Chart builder's domain preview is the chart's own square.
//!
//! Pass criteria: in each of three window shapes, a preview's width equals its height times the
//! figure's aspect within one pixel an edge; the three shapes give figures whose aspects differ by more than 5 %, so
//! the check is not met by a preview that is square always.

use eframe::egui::Rect;
use engine::contract::view_ui::Mode;

use super::support::{click, mock_app, rejects};
use crate::capture::{PIXELS_PER_POINT, SIZE};
use crate::headless::Headless;
use crate::layout::Layout;

/// Three window shapes: the default, wider and narrower.
const SHAPES: [[u32; 2]; 3] = [SIZE, [2700, 1350], [1700, 1350]];

fn aspect(r: Rect) -> f32 {
    r.width() / r.height()
}

/// Whether `r` has `figure`'s aspect, within a pixel an edge.
fn keeps(r: Rect, figure: Rect) -> bool {
    (r.width() - r.height() * aspect(figure)).abs() <= 1.0 / PIXELS_PER_POINT
}

fn figure(h: &Headless) -> Rect {
    Layout::new(h.screen(), h.pixels_per_point()).figure
}

#[test]
fn preview_aspect_stain_preview_follows_the_window() {
    let mut aspects = Vec::new();
    for shape in SHAPES {
        let mut app = mock_app();
        app.view.mode = Mode::Stain;
        let mut h = Headless::new(shape, PIXELS_PER_POINT);
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let preview = app.stain.preview.expect("the preview drawn");
        assert!(preview.width() > 0.0 && preview.height() > 0.0);
        assert!(keeps(preview, figure(&h)), "{shape:?}: {preview:?}");
        aspects.push(aspect(figure(&h)));
    }
    let (lo, hi) = (
        aspects.iter().copied().fold(f32::MAX, f32::min),
        aspects.iter().copied().fold(0.0, f32::max),
    );
    assert!(hi / lo > 1.05, "the shapes give one aspect: {aspects:?}");
    rejects("a preview of one aspect in every shape", || {
        assert!(aspects.iter().all(|a| (a - aspects[0]).abs() < 1e-3))
    });
}

#[test]
fn preview_aspect_chart_builder_quick_render_follows_the_window() {
    for shape in SHAPES {
        let mut app = mock_app();
        let mut h = Headless::new(shape, PIXELS_PER_POINT);
        let _ = h.frame(&mut app, Vec::new());
        click(&mut h, &mut app, "Chart builder…");
        for _ in 0..8 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let [domain, quick] = app.windows.chart.previews.expect("both previews drawn");
        let fig = figure(&h);
        assert!(keeps(quick, fig), "{shape:?}: {quick:?} against {fig:?}");
        assert!(
            (domain.width() - domain.height()).abs() < 0.01,
            "{domain:?}"
        );
        // Within the cell beside the domain, and never over it.
        assert!(quick.width() <= domain.width() + 0.01 && quick.height() <= domain.height() + 0.01);
        assert!(!domain.intersects(quick));
        rejects("a square quick render", || {
            assert!(keeps(
                Rect::from_min_size(quick.min, quick.size() * 0.0 + domain.size()),
                fig
            ))
        });
    }
}
