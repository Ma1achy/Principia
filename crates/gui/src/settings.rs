//! The GUI's own settings, kept across sessions (R-461 I4; R-462 J5): each window's place, by its name, the panel
//! layout, each splitter's place and the console's height (R-463 K1), and the preference Centre on pin when locking
//! (render_gui_spec §G4). Never the contract (gui_state_contract §2): not undoable, never read by the engine.
//!
//! **How they are stored** (TASK-M6-42's choice): one JSON file, `gui_settings.json`, in a `principia` directory under
//! the platform's config directory ([`platform_path`]), written by the `serde_json` the crate already depends on and
//! the standard library alone, so no dependency is added; eframe's own persistence would add its `persistence`
//! feature's crates and keep egui's memory as well. The file is
//! `{"windows": {"<name>": {"x": …, "y": …, "w": …, "h": …}, …}, "layout": {"<splitter>": …, …, "console_top": …}}`,
//! each place in points, each splitter a fraction of the window's width, or height (`crate::layout::Splits`), and
//! `console_top` the console's top edge, a fraction of the window's height; `"lock": {"centre_on_pin": true}` with the
//! preference on, written only then; `"saved_charts": [{…}, …]` with any (`SavedChart::to_json`), written as a save,
//! a rename and a delete, each with its `"pin"` while pinned; `"preset_pins": {"<preset>": {…}}` with any; one the file does not name is at its default, as `console_top` is never written until the edge is dragged. It is written each time a window's move or resize ends, a splitter's drag ends, a
//! splitter is reset and the layout is reset, and as the console's height is dragged or reset, through a file beside it renamed over it, so a write cut short leaves
//! the last one.
//!
//! A file that cannot be read is ignored, logged once to the console, and replaced on the next save; with no file,
//! every window opens at the artboards' place and every splitter is at 01_main.png's. A failed save is logged once to the console; nothing else depends on it.

use std::path::{Path, PathBuf};

use eframe::egui::{pos2, vec2, Rect};
use engine::path::leaf::CentreOnPin;
use serde_json::{json, Map, Value};

use crate::explore::manifold_view::saved::{self, SavedChart};
use crate::layout::{Splits, Splitter};
use crate::windows::chart_builder::presets::{self, Preset};
use crate::windows::{self, place::Places};

/// The settings file's name.
pub const FILE: &str = "gui_settings.json";

/// The console's top edge's name in the file's layout (R-463 K1).
pub const CONSOLE_TOP: &str = "console_top";

/// The lock's preferences' name in the file.
pub const LOCK: &str = "lock";

/// Centre on pin when locking's name in the file's lock object.
pub const CENTRE_ON_PIN: &str = "centre_on_pin";

/// The saved charts' name in the file.
pub const SAVED_CHARTS: &str = "saved_charts";

/// The Chart builder's presets' name in the file.
pub const CHART_PRESETS: &str = "chart_presets";

/// The presets' pins' name in the file: each pinned preset's whole `Links`, by the preset's name.
pub const PRESET_PINS: &str = "preset_pins";

/// The directory under the platform's config directory that holds it.
pub const DIR: &str = "principia";

/// The GUI's settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// Each window's place.
    pub places: Places,
    /// Each splitter's place (R-462 J5).
    pub layout: Splits,
    /// Centre on pin when locking (render_gui_spec §G4), off by default.
    pub centre_on_pin: CentreOnPin,
    /// The saved charts (render_gui_spec §G2, Save view as chart), in order.
    pub saved_charts: Vec<SavedChart>,
    /// The Chart builder's presets the user saved, after the built-in ones (render_gui_spec §G7).
    pub chart_presets: Vec<Preset>,
    /// Each pinned preset's links, by the preset's name (render_gui_spec §G7's presets).
    pub preset_pins: std::collections::BTreeMap<String, engine::contract::sim_config::Links>,
}

impl Settings {
    /// The settings as the file's text.
    pub fn to_json(&self) -> String {
        let mut windows = Map::new();
        for (window, rect) in self.places.rects() {
            windows.insert(
                windows::entry(*window).name.to_owned(),
                json!({ "x": rect.min.x, "y": rect.min.y, "w": rect.width(), "h": rect.height() }),
            );
        }
        let mut layout = Map::new();
        for splitter in Splitter::ALL {
            layout.insert(splitter.name().to_owned(), json!(self.layout.get(splitter)));
        }
        if let Some(top) = self.layout.console_top() {
            layout.insert(CONSOLE_TOP.to_owned(), json!(top));
        }
        let mut root = json!({ "windows": windows, "layout": layout });
        if self.centre_on_pin == CentreOnPin::On {
            root[LOCK] = json!({ CENTRE_ON_PIN: true });
        }
        if !self.saved_charts.is_empty() {
            root[SAVED_CHARTS] = self.saved_charts.iter().map(SavedChart::to_json).collect();
        }
        if !self.chart_presets.is_empty() {
            root[CHART_PRESETS] = self.chart_presets.iter().map(Preset::to_json).collect();
        }
        if !self.preset_pins.is_empty() {
            let pins: Map<String, Value> = self
                .preset_pins
                .iter()
                .map(|(name, links)| (name.clone(), saved::pin_json(links)))
                .collect();
            root[PRESET_PINS] = Value::Object(pins);
        }
        let mut text =
            serde_json::to_string_pretty(&root).expect("a JSON value of finite numbers serialises");
        text.push('\n');
        text
    }

    /// The settings the file's `text` holds, or why it cannot be read: not JSON, not an object, a place that is not
    /// four finite numbers with a positive size, or a splitter's place that is not a number in `[0, 1]`. A window or a
    /// splitter name the GUI does not have is skipped.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let root = value.as_object().ok_or("not a JSON object")?;
        let mut rects = Vec::new();
        if let Some(places) = root.get("windows") {
            let places = places.as_object().ok_or("`windows` is not an object")?;
            for (name, place) in places {
                let rect = rect(place)
                    .ok_or_else(|| format!("the place of `{name}` is not x, y, w, h"))?;
                if let Some(e) = windows::REGISTRY.iter().find(|e| e.name == name) {
                    rects.push((e.window, rect));
                }
            }
        }
        let mut layout = Splits::default();
        if let Some(splits) = root.get("layout") {
            let splits = splits.as_object().ok_or("`layout` is not an object")?;
            let fraction = |name: &str| -> Result<Option<f32>, String> {
                splits
                    .get(name)
                    .map(|at| {
                        at.as_f64()
                            .filter(|v| (0.0..=1.0).contains(v))
                            .map(|v| v as f32)
                            .ok_or_else(|| format!("the splitter `{name}` is not in [0, 1]"))
                    })
                    .transpose()
            };
            for splitter in Splitter::ALL {
                if let Some(at) = fraction(splitter.name())? {
                    layout.set(splitter, at);
                }
            }
            layout.set_console_top(fraction(CONSOLE_TOP)?);
        }
        let mut centre_on_pin = CentreOnPin::Off;
        if let Some(lock) = root.get(LOCK) {
            let on = lock
                .as_object()
                .ok_or("`lock` is not an object")?
                .get(CENTRE_ON_PIN)
                .map(|v| v.as_bool().ok_or("`centre_on_pin` is not true or false"))
                .transpose()?;
            if on == Some(true) {
                centre_on_pin = CentreOnPin::On;
            }
        }
        let saved_charts = root
            .get(SAVED_CHARTS)
            .map_or_else(|| Ok(Vec::new()), saved::read_list)?;
        let chart_presets = root
            .get(CHART_PRESETS)
            .map_or_else(|| Ok(Vec::new()), presets::read_list)?;
        let preset_pins = match root.get(PRESET_PINS) {
            None => Default::default(),
            Some(pins) => serde_json::from_value(pins.clone())
                .map_err(|e| format!("`{PRESET_PINS}` is not each preset's whole links: {e}"))?,
        };
        Ok(Self {
            places: Places::remembered(rects),
            layout,
            centre_on_pin,
            saved_charts,
            chart_presets,
            preset_pins,
        })
    }
}

/// A place's rect: `{x, y, w, h}`, each finite, `w` and `h` positive, and its far edges `x + w` and `y + h` finite.
fn rect(place: &Value) -> Option<Rect> {
    let get = |k: &str| {
        place
            .get(k)
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
    };
    let (x, y, w, h) = (get("x")?, get("y")?, get("w")?, get("h")?);
    // Each value finite is not enough: x + w, or y + h, may overflow f32, and egui takes no infinite rect.
    let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
    (w > 0.0 && h > 0.0 && rect.is_finite()).then_some(rect)
}

/// Where the settings are kept: a file, or nowhere, the default (the tests' GUIs, and a platform with no config
/// directory): each GUI then starts with the defaults and saves nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    path: Option<PathBuf>,
}

/// What loading the settings found: the settings, and the console's line when the file could not be read.
#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    /// The settings: the file's, or the defaults.
    pub settings: Settings,
    /// Why the file was ignored, as the console's line.
    pub ignored: Option<String>,
}

impl Store {
    /// Settings kept in the file at `path`.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
        }
    }

    /// Settings kept in the platform's config directory ([`platform_path`]), or nowhere without one.
    pub fn platform() -> Self {
        Self {
            path: platform_path(),
        }
    }

    /// The file, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Loads the settings: the defaults with no store or no file; the defaults and the console's line when the file
    /// cannot be read.
    pub fn load(&self) -> Loaded {
        let Some(path) = &self.path else {
            return Loaded::default();
        };
        let read = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::default(),
            Err(e) => Err(e.to_string()),
            Ok(text) => Settings::from_json(&text),
        };
        match read {
            Ok(settings) => Loaded {
                settings,
                ignored: None,
            },
            Err(why) => Loaded {
                settings: Settings::default(),
                ignored: Some(format!(
                    "the GUI's settings at {} could not be read ({why}); the defaults are used, and the file is \
                     replaced on the next save",
                    path.display()
                )),
            },
        }
    }

    /// Saves `settings`, through a file beside the store's renamed over it; nothing with no store.
    pub fn save(&self, settings: &Settings) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let part = path.with_extension("json.part");
            std::fs::write(&part, settings.to_json())?;
            std::fs::rename(&part, path)
        };
        write().map_err(|e| {
            format!(
                "the GUI's settings could not be saved at {} ({e})",
                path.display()
            )
        })
    }
}

/// The settings file under the platform's config directory: `~/Library/Application Support` on macOS, `%APPDATA%` on
/// Windows, else `$XDG_CONFIG_HOME` or `~/.config`; none when the variable it reads is unset.
pub fn platform_path() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library").join("Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join(DIR).join(FILE))
}
