//! The acute-angle Burrau charts' symmetry filter over the figure: the engine's mask
//! ([`engine::chart_authoring::symmetry::view_mask`]) of the span shown, each blank cell painted in the window's clear
//! colour, so each leg-swap pair (θ and π/2 − θ, the same triangle with its legs' bodies swapped) shows once. The field
//! underneath is the engine's, unchanged: the filter is display only.

use std::cell::RefCell;

use eframe::egui::{pos2, Painter, Rect};
use engine::chart_authoring::symmetry::{view_mask, Mask, View};
use engine::contract::sim_config::SimConfig;

/// The menu entry's tooltip: the mask's legend under the leg swap.
pub const LEGEND: &str =
    "symmetry pairs shown once (leg swap): the greatest (row v, then column u) of each orbit kept";

/// Cells along each side of the span the mask is built on: fine enough that the kept edge reads straight, coarse
/// enough to build in a frame.
pub const CELLS: usize = 96;

/// The chart rectangle `span` (`[s₀, t₀, s₁, t₁]` of the key's window) shows, as the mask's view at `cells` a side.
pub fn view_of(sim: &SimConfig, span: [f64; 4], cells: usize) -> View {
    let w = &sim.chart.window;
    let at = |s: f64, i: usize| w.centre[i] + (2.0 * s - 1.0) * w.half[i];
    View {
        x: [at(span[0], 0), at(span[2], 0)],
        y: [at(span[1], 1), at(span[3], 1)],
        width: cells,
        height: cells,
    }
}

/// The screen rectangles of `mask`'s blank cells over `clip`, one per run of blank cells along a row: row 0 is the
/// view's lowest `v`, at the figure's bottom.
pub fn blank_rects(mask: &Mask, clip: Rect) -> Vec<Rect> {
    let (w, h) = (mask.view.width, mask.view.height);
    let (cw, ch) = (clip.width() / w as f32, clip.height() / h as f32);
    let mut out = Vec::new();
    for j in 0..h {
        let mut i = 0;
        while i < w {
            if !mask.blank[j * w + i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < w && mask.blank[j * w + i] {
                i += 1;
            }
            out.push(Rect::from_min_max(
                pos2(
                    clip.min.x + start as f32 * cw,
                    clip.max.y - (j + 1) as f32 * ch,
                ),
                pos2(clip.min.x + i as f32 * cw, clip.max.y - j as f32 * ch),
            ));
        }
    }
    out
}

/// The last mask built and the key and span it was built for.
#[derive(Debug, Default)]
pub struct Cache(RefCell<Option<(SimConfig, [f64; 4], Mask)>>);

impl Cache {
    /// The blank cells' rectangles of `sim`'s chart over `clip` showing `span`; none on a chart the filter has no frame
    /// for. The mask is rebuilt only when the key or the span changes.
    pub fn rects(&self, sim: &SimConfig, span: [f64; 4], clip: Rect) -> Vec<Rect> {
        let mut slot = self.0.borrow_mut();
        let fresh = matches!(&*slot, Some((s, sp, _)) if *s == sim.keyed() && *sp == span);
        if !fresh {
            *slot = view_mask(sim, view_of(sim, span, CELLS)).map(|m| (sim.keyed(), span, m));
        }
        slot.as_ref()
            .map_or_else(Vec::new, |(_, _, mask)| blank_rects(mask, clip))
    }
}

/// Paints the blank cells of `sim`'s chart over `clip` showing `span` in the window's clear colour.
pub fn paint(cache: &Cache, painter: &Painter, sim: &SimConfig, clip: Rect, span: [f64; 4]) {
    let colour = crate::app::clear_colour(&painter.ctx().global_style().visuals);
    let painter = painter.with_clip_rect(clip);
    for r in cache.rects(sim, span, clip) {
        painter.rect_filled(r, 0.0, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::rejects;
    use engine::outcome_presets::Preset;

    // Pass criteria, written before the run.
    // - On each acute-angle Burrau preset over its whole square, the mask blanks exactly half the cells (the leg swap
    //   pairs every cell with one other), and its legend is LEGEND.
    // - On θ × K and θ × δm the blank half is the left (u < ½, θ < π/4): the painted rectangles cover the figure's left
    //   half and nothing of its right; on θ × L_z the bottom half (v < ½).
    // - On the free-fall plane the filter paints nothing.
    // - Control: the fold left in, each key's θ range ending at π/4, one leg ordering: no pairs, nothing blank.
    fn check(fold: bool) {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(960.0, 960.0));
        let whole = [0.0, 0.0, 1.0, 1.0];
        for (preset, left) in [
            (Preset::BurrauThetaK, true),
            (Preset::BurrauThetaLz, false),
            (Preset::BurrauThetaDeltaM, true),
        ] {
            let mut sim = preset.sim();
            if fold {
                use engine::contract::sim_config::ChartId;
                let quarter = std::f64::consts::FRAC_PI_4;
                match &mut sim.chart.id {
                    ChartId::BurrauThetaK { theta_range, .. }
                    | ChartId::BurrauThetaLz { theta_range, .. }
                    | ChartId::BurrauThetaDeltaM { theta_range, .. } => theta_range[1] = quarter,
                    _ => unreachable!("an acute-angle Burrau preset"),
                }
            }
            let mask = view_mask(&sim, view_of(&sim, whole, CELLS)).expect("a Burrau chart");
            assert_eq!(mask.blanked(), CELLS * CELLS / 2, "{preset:?}: not half");
            assert_eq!(mask.legend(), LEGEND, "{preset:?}");
            let rects = Cache::default().rects(&sim, whole, clip);
            let area: f32 = rects.iter().map(|r| r.area()).sum();
            assert!(
                (area - 960.0 * 480.0).abs() < 1.0,
                "{preset:?}: area {area}"
            );
            for r in &rects {
                if left {
                    assert!(
                        r.max.x <= 480.0 + 1e-3,
                        "{preset:?}: {r:?} right of θ = π/4"
                    );
                } else {
                    assert!(r.min.y >= 480.0 - 1e-3, "{preset:?}: {r:?} above L_z = 0");
                }
            }
        }
        let free_fall = Preset::FreeFall.sim();
        assert!(Cache::default().rects(&free_fall, whole, clip).is_empty());
    }

    // Pass criterion, written before the run: the δm strip under a held L_z = 0.3 paints nothing (the mirror in the leg
    // swap reverses L_z, so no pixel has a twin). Control: the hold dropped before the mask is built, as a frame that
    // ignores it would, blanks half.
    fn check_held(drop_hold: bool) {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(960.0, 960.0));
        let whole = [0.0, 0.0, 1.0, 1.0];
        let mut sim = Preset::BurrauThetaDeltaM.sim();
        sim.chart.lz_star = Some(0.3);
        let mut built = sim.clone();
        if drop_hold {
            built.chart.lz_star = None;
        }
        let blank = view_mask(&built, view_of(&sim, whole, CELLS)).map_or(0, |m| m.blanked());
        assert_eq!(blank, 0, "a held L_z on the δm strip: {blank} cells blank");
        assert!(Cache::default().rects(&built, whole, clip).is_empty());
    }

    #[test]
    fn symmetry_overlay_held_lz_blanks_nothing() {
        check_held(false);
        rejects("the hold ignored", || check_held(true));
    }

    #[test]
    fn symmetry_overlay_blanks_the_leg_swap_half() {
        check(false);
        rejects("the fold left in", || check(true));
    }
}
