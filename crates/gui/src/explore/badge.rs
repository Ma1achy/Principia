//! The decoder badge (render_gui_spec §G2's Figure, §G7a): in the figure's header strip, the chrome above the plot and
//! outside it, left-aligned. While any block is off its default it names each such block, "stick-breaking masses ·
//! μ_max 4 masses"; at the defaults it is empty. Don't put the chart's "a × b" name back in it: the axes' titles name
//! the axes beside them, and the corner name read as a stray label.

use eframe::egui::{self, Align, Layout as EguiLayout, Rect, RichText, Ui, UiBuilder};
use engine::contract::links::{badge_text, off_default};
use engine::contract::sim_config::Links;

/// The badge's text under `links`: each block off its default, after a "·"; empty at the defaults.
pub fn text(links: &Links) -> String {
    off_default(links)
        .into_iter()
        .map(|b| badge_text(b, b.of(links)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The badge's tooltip: off the default, the blocks that are.
pub fn tooltip(links: &Links) -> Option<String> {
    (!off_default(links).is_empty())
        .then(|| crate::explore::manifold_view::chart::links_tooltip(links))
}

/// Draws the badge `text` in the header strip `strip`, amber while the decoder is off its default, with `tooltip`; an
/// empty `text` draws nothing.
pub fn show(ui: &mut Ui, strip: Rect, text: &str, off: bool, tooltip: Option<String>) {
    if text.is_empty() {
        return;
    }
    let mut line = ui.new_child(
        UiBuilder::new()
            .max_rect(strip.shrink2(egui::vec2(6.0, 0.0)))
            .layout(EguiLayout::left_to_right(Align::Center)),
    );
    let mut rich = RichText::new(text).small();
    if off {
        rich = rich.color(line.visuals().warn_fg_color);
    }
    let badge = line.add(egui::Label::new(rich).truncate());
    if let Some(t) = tooltip {
        badge.on_hover_text(t);
    }
}
