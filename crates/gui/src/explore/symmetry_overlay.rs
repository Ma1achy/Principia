//! The symmetry filter over the figure, on every chart that declares symmetries (the free-fall plane's mirror, the
//! acute-angle Burrau charts' leg swap): the engine's mask ([`engine::chart_authoring::symmetry::view_mask`]) of the span
//! shown, each blank cell painted in the window's clear colour, so each symmetry pair shows once. The field underneath
//! is the engine's, unchanged: the filter is display only, and turning it off shows the whole chart with no new run.

use std::cell::RefCell;

use eframe::egui::{pos2, Painter, Rect};
use engine::chart_authoring::symmetry::{
    canonical_statement, declares, frame_of, has_partners, view_mask, Mask, View,
};
use engine::contract::sim_config::SimConfig;

/// The menu's entry on a chart that declares symmetries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The chart shows pairs: the toggle is live, its tooltip the mask's statement of the canonical choice.
    Live(String),
    /// The chart's symmetries find no partner in it: the toggle is shown, not live, reading so.
    NoDuplicates,
}

/// The toggle's text on a chart with no pair.
pub const NO_DUPLICATES: &str = "no duplicates in this chart";

/// Points a side of the coarse lattice over the key's whole window that decides whether the chart has pairs.
pub const PROBE_CELLS: usize = 16;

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

/// A mask and the key and span it was built for.
type Built = (SimConfig, [f64; 4], Option<Mask>);

/// The last mask built and the key and span it was built for, and the last chart's entry.
#[derive(Debug, Default)]
pub struct Cache {
    mask: RefCell<Option<Built>>,
    entry: RefCell<Option<(SimConfig, Option<Entry>)>>,
}

impl Cache {
    /// The mask of `sim`'s chart over `span`, rebuilt only when the key or the span changes; `None` on a chart the
    /// filter has no frame for.
    fn with_mask<T>(
        &self,
        sim: &SimConfig,
        span: [f64; 4],
        f: impl FnOnce(Option<&Mask>) -> T,
    ) -> T {
        let mut slot = self.mask.borrow_mut();
        let fresh = matches!(&*slot, Some((s, sp, _)) if *s == sim.keyed() && *sp == span);
        if !fresh {
            *slot = Some((sim.keyed(), span, view_mask(sim, view_of(sim, span, CELLS))));
        }
        f(slot.as_ref().and_then(|(_, _, m)| m.as_ref()))
    }

    /// The blank cells' rectangles of `sim`'s chart over `clip` showing `span`; none on a chart the filter has no frame
    /// for.
    pub fn rects(&self, sim: &SimConfig, span: [f64; 4], clip: Rect) -> Vec<Rect> {
        self.with_mask(sim, span, |m| {
            m.map_or_else(Vec::new, |mask| blank_rects(mask, clip))
        })
    }

    /// The legend's line for `sim`'s chart showing `span` with the filter `on`: the canonical choice, or none while off
    /// or on a chart with no pair.
    pub fn legend_line(&self, sim: &SimConfig, span: [f64; 4], on: bool) -> Option<String> {
        let live = matches!(self.entry(sim), Some(Entry::Live(_)));
        self.with_mask(sim, span, |m| {
            engine::chart_authoring::symmetry::legend_line(m, on && live)
        })
    }

    /// The menu's entry for `sim`'s chart: none on a chart that declares no symmetry; on one that does, live where a
    /// point of a coarse lattice over the key's whole window has a partner, else "no duplicates in this chart". Rebuilt
    /// only when the key changes.
    pub fn entry(&self, sim: &SimConfig) -> Option<Entry> {
        let mut slot = self.entry.borrow_mut();
        if !matches!(&*slot, Some((s, _)) if *s == sim.keyed()) {
            let entry = declares(sim).then(|| {
                let view = view_of(sim, [0.0, 0.0, 1.0, 1.0], PROBE_CELLS);
                match frame_of(sim) {
                    Some((_, decl)) if has_partners(sim, view) == Some(true) => {
                        let names: Vec<&str> = decl.0.iter().map(|g| g.name).collect();
                        Entry::Live(canonical_statement(&names))
                    }
                    _ => Entry::NoDuplicates,
                }
            });
            *slot = Some((sim.keyed(), entry));
        }
        slot.as_ref().and_then(|(_, e)| e.clone())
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
    //   pairs every cell with one other), and its legend names the leg swap.
    // - On θ × K and θ × δm the blank half is the left (u < ½, θ < π/4): the painted rectangles cover the figure's left
    //   half and nothing of its right; on θ × L_z the bottom half (v < ½).
    // - On the Šuvakov plane, which declares nothing, the filter paints nothing.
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
            assert_eq!(
                mask.legend(),
                "symmetry pairs shown once (leg swap): the greatest (row v, then column u) of each orbit kept",
                "{preset:?}"
            );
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
        let suvakov = Preset::SuvakovPlane.sim();
        assert!(Cache::default().rects(&suvakov, whole, clip).is_empty());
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
