//! Export & share (render_gui_spec § "Export & share"; GUI_DESIGN_NOTES § "04 Windows"; 04_windows.png): the image,
//! its size in multiples of the view and its format, with the view embedded (pxpack) and optionally the stain's WGSL;
//! the state, as snapshot JSON (copy, save, load) and a share link; and present mode, which hides all chrome until Esc.
//! Every carrier holds the one sidecar ([`crate::share`]); the app writes and reads the files the controls ask for.
//!
//! The plan is unclear here; chose a path field over a native file dialog because the build has no dialog crate and
//! a dialog cannot be driven headless: Save PNG… and Save snapshot… write the field's path with their extension, and
//! Load… reads the file it names, a PNG, a snapshot or a share link.

use crate::keyboard::scopes::{Scope, ScopeId, ScopeTree};
use crate::share::Sidecar;
use crate::windows::{form_label, note, section, Keys};
use eframe::egui::{self, Button, Checkbox, RichText, Ui};

/// The window's scope.
pub const WINDOW: ScopeId = "win_export";
/// Its title, as 04_windows.png's.
pub const TITLE: &str = "Export & share";

/// The Image section.
pub const IMAGE: ScopeId = "ex_image";
/// The File section: the path the buttons below write to and load from.
pub const FILE_SECTION: ScopeId = "ex_file_section";
/// The path field.
pub const PATH: ScopeId = "ex_path";
/// The State section.
pub const STATE: ScopeId = "ex_state";
/// The Present section.
pub const PRESENT_SECTION: ScopeId = "ex_present_section";

/// The image's size, in multiples of the view.
pub const SIZE: ScopeId = "ex_size";
/// The image's format.
pub const FORMAT: ScopeId = "ex_format";
/// Embed the view (pxpack).
pub const PXPACK: ScopeId = "ex_pxpack";
/// Embed the stain's WGSL.
pub const WGSL: ScopeId = "ex_wgsl";
/// Save PNG….
pub const SAVE_PNG: ScopeId = "ex_save_png";
/// Copy snapshot (JSON).
pub const COPY_SNAPSHOT: ScopeId = "ex_copy_snapshot";
/// Save snapshot….
pub const SAVE_SNAPSHOT: ScopeId = "ex_save_snapshot";
/// Load….
pub const LOAD: ScopeId = "ex_load";
/// The share link's Copy.
pub const COPY_LINK: ScopeId = "ex_copy_link";
/// Present (hide all chrome).
pub const PRESENT: ScopeId = "ex_present";

/// The image sizes offered, in multiples of the view (04_windows.png shows "(2×)").
pub const MULTIPLES: [u32; 3] = [1, 2, 4];
/// The image format: PNG, the one that carries pxpack.
pub const PNG: &str = "PNG";
/// Present's label (04_windows.png).
pub const PRESENT_LABEL: &str = "Present";
/// Present's hover tip.
pub const PRESENT_NOTE: &str = "Hide all chrome · Esc returns";
/// The embed-the-view checkbox's hover tip.
pub const IMAGE_NOTE: &str = "Opening the PNG recreates the view";
/// The path field's label.
pub const FILE_LABEL: &str = "path";
/// The path field's starting stem, in the working directory.
pub const DEFAULT_STEM: &str = "principia-view";

/// Export & share's own choices: the GUI's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The size, by its index in [`MULTIPLES`]: 2× by default (04_windows.png).
    pub multiple: usize,
    /// Embed the view (pxpack): on by default.
    pub pxpack: bool,
    /// Embed the stain's WGSL: optional, off by default.
    pub wgsl: bool,
    /// The file the file controls write and read: a path, its extension set by the control that writes it.
    pub path: String,
    /// What the last file control did: what it wrote or read, or why not.
    pub note: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            multiple: 1,
            pxpack: true,
            wgsl: false,
            path: DEFAULT_STEM.to_owned(),
            note: None,
        }
    }
}

/// What an Export & share control asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Copy this text to the clipboard.
    Copy(String),
    /// Enter present mode.
    Present,
    /// Draw the figure at `multiple` times its pixels and write it as a PNG to `path`, the sidecar in its low bits
    /// when `pxpack`, the stain's WGSL beside it when `wgsl`.
    SavePng {
        /// Where.
        path: std::path::PathBuf,
        /// The size, in multiples of the view.
        multiple: u32,
        /// Embed the view in the low bits.
        pxpack: bool,
        /// Embed the stain's WGSL.
        wgsl: bool,
    },
    /// Write the snapshot JSON to this path.
    SaveSnapshot(std::path::PathBuf),
    /// Load the view this file, or share link, holds.
    Load(String),
}

pub use crate::share::{link_snapshot, LINK_PREFIX};

/// How much of the share link the window shows; Copy takes the whole link.
pub const LINK_SHOWN: usize = 72;

/// The snapshot JSON of `sidecar`.
pub fn snapshot_json(sidecar: &Sidecar) -> Result<String, String> {
    sidecar.to_json()
}

/// The share link of `sidecar`.
pub fn share_link(sidecar: &Sidecar) -> Result<String, String> {
    sidecar.link()
}

/// `path` with its extension set to `extension`.
pub fn with_extension(path: &str, extension: &str) -> std::path::PathBuf {
    std::path::Path::new(path.trim()).with_extension(extension)
}

/// The bytes Load reads for the path field's `path`: the file as typed, else the `.png` Save image writes from it,
/// else the `.json` Save snapshot writes, so Load straight after either Save finds the file. Only a missing file
/// moves on to the next; any other error is reported.
pub fn read_saved(path: &str) -> Result<Vec<u8>, String> {
    let typed = std::path::PathBuf::from(path.trim());
    let mut missing = None;
    for at in [
        typed.clone(),
        with_extension(path, "png"),
        with_extension(path, "json"),
    ] {
        match std::fs::read(&at) {
            Ok(bytes) => return Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing = missing.or(Some(e)),
            Err(e) => return Err(format!("{}: {e}", at.display())),
        }
    }
    Err(format!(
        "{}: {}",
        typed.display(),
        missing.map_or_else(String::new, |e| e.to_string())
    ))
}

/// What the window shows of `link`: its first [`LINK_SHOWN`] characters, then its length.
pub fn link_shown(link: &str) -> String {
    let n = link.chars().count();
    if n <= LINK_SHOWN {
        link.to_owned()
    } else {
        let head: String = link.chars().take(LINK_SHOWN).collect();
        format!("{head}… ({n} characters)")
    }
}

/// The image's size in pixels at `multiple` times a view of `view` pixels.
pub fn image_size(view: [u32; 2], multiple: u32) -> [u32; 2] {
    view.map(|v| v * multiple)
}

/// Joins the window's sections and elements to `tree`, in order.
pub fn register(tree: &mut ScopeTree) {
    tree.register(Some(WINDOW), Scope::group(FILE_SECTION, "File"));
    tree.register(Some(FILE_SECTION), Scope::text(PATH, FILE_LABEL));
    tree.register(Some(WINDOW), Scope::group(IMAGE, "Image"));
    for (id, label) in [
        (SIZE, "size"),
        (FORMAT, "format"),
        (PXPACK, "embed the view (pxpack)"),
        (WGSL, "embed the stain's WGSL"),
        (SAVE_PNG, "Save PNG…"),
    ] {
        tree.register(Some(IMAGE), Scope::control(id, label));
    }
    tree.register(Some(WINDOW), Scope::group(STATE, "State"));
    for (id, label) in [
        (COPY_SNAPSHOT, "Copy snapshot (JSON)"),
        (SAVE_SNAPSHOT, "Save snapshot…"),
        (LOAD, "Load…"),
        (COPY_LINK, "Copy share link"),
    ] {
        tree.register(Some(STATE), Scope::control(id, label));
    }
    tree.register(Some(WINDOW), Scope::group(PRESENT_SECTION, "Present"));
    tree.register(Some(PRESENT_SECTION), Scope::control(PRESENT, "Present"));
}

/// Enter on control `id`, as its click, with the view's sidecar.
pub fn activate(id: &str, state: &mut State, sidecar: &Sidecar) -> Option<Act> {
    let copy = |text: Result<String, String>, state: &mut State| match text {
        Ok(text) => Some(Act::Copy(text)),
        Err(why) => {
            state.note = Some(why);
            None
        }
    };
    match id {
        SIZE => state.multiple = (state.multiple + 1) % MULTIPLES.len(),
        PXPACK => state.pxpack = !state.pxpack,
        WGSL => state.wgsl = !state.wgsl,
        SAVE_PNG => {
            return Some(Act::SavePng {
                path: with_extension(&state.path, "png"),
                multiple: MULTIPLES[state.multiple],
                pxpack: state.pxpack,
                wgsl: state.wgsl,
            })
        }
        SAVE_SNAPSHOT => return Some(Act::SaveSnapshot(with_extension(&state.path, "json"))),
        LOAD => return Some(Act::Load(state.path.trim().to_owned())),
        COPY_SNAPSHOT => return copy(snapshot_json(sidecar), state),
        COPY_LINK => return copy(share_link(sidecar), state),
        PRESENT => return Some(Act::Present),
        _ => {}
    }
    None
}

/// Draws the window's content, `view` the figure's size in pixels; its clicks act as Enter does.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    state: &mut State,
    sidecar: &Sidecar,
    view: [u32; 2],
) -> Option<Act> {
    let mut clicked: Vec<ScopeId> = Vec::new();
    section(ui, keys, FILE_SECTION, "File", |ui, keys| {
        ui.horizontal(|ui| {
            form_label(ui, FILE_LABEL);
            let field = ui.text_edit_singleline(&mut state.path);
            keys.place(PATH, &field);
        });
    });
    section(ui, keys, IMAGE, "Image", |ui, keys| {
        ui.horizontal(|ui| {
            form_label(ui, "size");
            let multiple = MULTIPLES[state.multiple];
            let [w, h] = image_size(view, multiple);
            let size = ui.button(format!("{w} × {h} ({multiple}×)"));
            let format = ui.add(Button::selectable(true, PNG));
            for (id, r) in [(SIZE, &size), (FORMAT, &format)] {
                if r.clicked() {
                    clicked.push(id);
                }
                keys.place(id, r);
            }
        });
        let mut pxpack = state.pxpack;
        let embed = ui
            .add(Checkbox::new(&mut pxpack, "embed the view (pxpack)"))
            .on_hover_text(IMAGE_NOTE);
        let mut wgsl = state.wgsl;
        let shader = ui.add(Checkbox::new(&mut wgsl, "embed the stain's WGSL"));
        let save = ui.button("Save PNG…");
        for (id, r) in [(PXPACK, &embed), (WGSL, &shader), (SAVE_PNG, &save)] {
            if r.clicked() {
                clicked.push(id);
            }
            keys.place(id, r);
        }
    });
    section(ui, keys, STATE, "State", |ui, keys| {
        ui.horizontal_wrapped(|ui| {
            for (id, label) in [
                (COPY_SNAPSHOT, "Copy snapshot (JSON)"),
                (SAVE_SNAPSHOT, "Save snapshot…"),
                (LOAD, "Load…"),
            ] {
                let button = ui.button(label);
                if button.clicked() {
                    clicked.push(id);
                }
                keys.place(id, &button);
            }
        });
        ui.horizontal(|ui| {
            form_label(ui, "share link");
            // The link's head and its length: the whole state is longer than the window; Copy takes all of it.
            let link = share_link(sidecar).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(link_shown(&link)).monospace()).wrap());
        });
        let copy = ui.button("Copy");
        if copy.clicked() {
            clicked.push(COPY_LINK);
        }
        keys.place(COPY_LINK, &copy);
        if let Some(text) = &state.note {
            note(ui, text);
        }
    });
    section(ui, keys, PRESENT_SECTION, "Present", |ui, keys| {
        ui.horizontal(|ui| {
            let present = ui.button(PRESENT_LABEL).on_hover_text(PRESENT_NOTE);
            if present.clicked() {
                clicked.push(PRESENT);
            }
            keys.place(PRESENT, &present);
        });
    });
    let mut act = None;
    for id in clicked {
        act = activate(id, state, sidecar).or(act);
    }
    act
}
