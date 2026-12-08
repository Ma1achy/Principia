//! The footer (render_gui_spec §G2; 01_main.png; RQ-255, RQ-249): the warning and error counts since the session
//! began, the latest message, and, in the right group, the "mock engine" tag on the mock (REQ-GUI-167), in egui's
//! weak text colour, before the memory readout (GPU, heap) and the "? keys" hint. No passive-logging indicator: logging
//! is off (R-129). A click on it opens the console (§G12), and so does Enter on it: the footer is the keyboard's big
//! scope 8, after Legend (§G3; R-405). It opens, never toggles, the console (applied per R-369); × or Esc closes it.

use eframe::egui::{
    self, Align, Button, Color32, Layout as EguiLayout, Rect, RichText, Sense, Ui, UiBuilder,
};
use engine::contract::log::{LogEntry, Severity, Source};
use engine::contract::quality::DeviceTier;
use engine::contract::snapshot::LiveMemory;

use crate::app::{Actions, Counts};
use crate::explore::top_bar::ABSENT;
use crate::keyboard::scopes::{Scope, ScopeId, ScopeTree};
use crate::keyboard::Keyboard;

/// The footer's scope: big scope 8, after Legend (§G3; R-405). Enter on it opens the console, as its click does.
pub const FOOTER: ScopeId = "footer";

/// Joins the footer to `tree` as the last big scope.
pub fn register(tree: &mut ScopeTree) {
    tree.register(None, Scope::control(FOOTER, "Footer"));
}

/// The tag the footer carries on the mock (R-390; REQ-GUI-167).
pub const MOCK_TAG: &str = "mock engine";

/// The keyboard hint (render_gui_spec §G2).
pub const KEYS_HINT: &str = "? keys";

/// What the footer shows.
pub struct Footer<'a> {
    /// The counts since the session began.
    pub counts: Counts,
    /// The latest message, if any ([`latest`]).
    pub latest: Option<&'a LogEntry>,
    /// The snapshot's memory, if any.
    pub memory: Option<LiveMemory>,
    /// Where the field is computed ([`backend_readout`]).
    pub backend: String,
    /// Whether the engine is the mock.
    pub is_mock: bool,
    /// Whether the console is open.
    pub console_open: bool,
}

/// `bytes` in megabytes, 10^6 bytes, rounded: "464 MB".
pub fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.saturating_add(500_000) / 1_000_000)
}

/// The memory readout: "GPU 464 MB · heap 148 MB", "—" for each when absent (gui_state_contract §2).
pub fn memory_readout(memory: Option<LiveMemory>) -> String {
    let (gpu, heap) = memory.map_or((ABSENT.to_owned(), ABSENT.to_owned()), |m| {
        (megabytes(m.gpu_bytes), megabytes(m.heap_bytes))
    });
    format!("GPU {gpu} · heap {heap}")
}

/// Where the field is computed: "computing on GPU · <adapter>" on the GPU (the adapter's name where it is known),
/// "computing on CPU" otherwise.
pub fn backend_readout(tier: DeviceTier, adapter: Option<&str>) -> String {
    match (tier, adapter) {
        (DeviceTier::Gpu, Some(name)) => format!("computing on GPU · {name}"),
        (DeviceTier::Gpu, None) => "computing on GPU".to_owned(),
        (DeviceTier::Cpu, _) => "computing on CPU".to_owned(),
    }
}

/// The counts and the console's toggle: "⚠ 1 · × 0 · console ▴", "▾" while it is open.
pub fn counts_label(counts: Counts, console_open: bool) -> String {
    let arrow = if console_open { "▾" } else { "▴" };
    format!(
        "⚠ {} · × {} · console {arrow}",
        counts.warnings, counts.errors
    )
}

/// The colour an entry of `severity` is shown in.
pub fn severity_colour(visuals: &egui::Visuals, severity: Severity) -> Color32 {
    match severity {
        Severity::Error => visuals.error_fg_color,
        Severity::Warn => visuals.warn_fg_color,
        Severity::Info => visuals.weak_text_color(),
    }
}

/// The colour of the counts: the worst severity counted's, the button's own (`None`) while there is nothing to see.
pub fn counts_colour(visuals: &egui::Visuals, counts: Counts) -> Option<Color32> {
    let worst = if counts.errors > 0 {
        Severity::Error
    } else if counts.warnings > 0 {
        Severity::Warn
    } else {
        return None;
    };
    Some(severity_colour(visuals, worst))
}

/// What ends the log line of an edit marked "no history" (`engine::contract::store::set_field_message`).
pub const NO_HISTORY: &str = " (no history)";

/// The newest of `log`'s entries the footer shows as the latest message.
// The plan is unclear here: whether a logged edit marked "no history" is a message; chose not, because the pointer over
// the figure and playback send one a frame, and a warning would be gone before it was read. The console lists them.
pub fn latest(log: &[LogEntry]) -> Option<&LogEntry> {
    log.iter()
        .rev()
        .find(|e| !(e.source == Source::Contract && e.message.ends_with(NO_HISTORY)))
}

/// Draws the footer in `rect`; a click on it opens the console.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    footer: &Footer<'_>,
    keyboard: &mut Keyboard,
    actions: &mut Actions,
) {
    keyboard.place(FOOTER, rect);
    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
    let clicked = ui
        .interact(rect, ui.id().with("footer"), Sense::click())
        .clicked();
    let inner = rect.shrink2(egui::vec2(8.0, 0.0));
    // The right end first, so the latest message stops short of it, cut with "…" when it is long.
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(EguiLayout::right_to_left(Align::Center)),
    );
    right.label(RichText::new(KEYS_HINT).monospace());
    right.label(RichText::new(memory_readout(footer.memory)).monospace());
    right.label(RichText::new(&footer.backend).monospace());
    if footer.is_mock {
        right.label(RichText::new(MOCK_TAG).weak());
    }
    let right_edge = right.min_rect().min.x;
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(EguiLayout::left_to_right(Align::Center)),
    );
    let mut label = RichText::new(counts_label(footer.counts, footer.console_open)).monospace();
    if let Some(colour) = counts_colour(row.visuals(), footer.counts) {
        label = label.color(colour);
    }
    let toggle = row.add(Button::new(label)).clicked();
    if let Some(entry) = footer.latest {
        let colour = severity_colour(row.visuals(), entry.severity);
        let room = (right_edge - row.cursor().min.x - 16.0).max(0.0);
        row.scope(|ui| {
            ui.set_max_width(room);
            ui.add(
                egui::Label::new(RichText::new(&entry.message).monospace().color(colour))
                    .truncate(),
            );
        });
    }
    if clicked || toggle {
        actions.open.push(FOOTER);
    }
}
