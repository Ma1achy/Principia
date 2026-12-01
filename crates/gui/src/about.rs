//! The About window (Help › About): which build this is. An indev build says "Indev build" with its tag; any other
//! says "development build"; both give the full commit and a link to it. The stamp is `build.rs`'s.

use eframe::egui::{self, RichText};

/// The commit this build was made from, or `unknown` outside a git checkout.
pub const COMMIT: &str = env!("PRIN_BUILD_COMMIT");
/// The indev tag, set by the indev workflow; empty in any other build.
pub const TAG: &str = env!("PRIN_BUILD_TAG");

/// The window's title.
pub const TITLE: &str = "About Principia";

/// The repository the commit link points into.
const REPO: &str = "https://github.com/Ma1achy/Principia";

/// The window's lines for a build stamped with `tag` (empty when not indev) and `commit`.
pub fn lines(tag: &str, commit: &str) -> Vec<String> {
    if tag.is_empty() {
        vec!["development build".to_owned(), format!("Commit: {commit}")]
    } else {
        vec![
            "Indev build".to_owned(),
            format!("Tag: {tag}"),
            format!("Commit: {commit}"),
        ]
    }
}

/// The link to `commit` on GitHub, none when the build knows no commit.
pub fn commit_url(commit: &str) -> Option<String> {
    (commit != "unknown").then(|| format!("{REPO}/commit/{commit}"))
}

/// Draws the window while `open`; its × and Close clear `open`.
pub fn show(ctx: &egui::Context, open: &mut bool) {
    let mut close = false;
    egui::Window::new(TITLE)
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            let lines = lines(TAG, COMMIT);
            ui.label(RichText::new(&lines[0]).heading());
            for line in &lines[1..] {
                ui.label(RichText::new(line).monospace());
            }
            if let Some(url) = commit_url(COMMIT) {
                ui.hyperlink_to("This commit on GitHub", url);
            }
            ui.add_space(6.0);
            close = ui.button("Close").clicked();
        });
    if close {
        *open = false;
    }
}
