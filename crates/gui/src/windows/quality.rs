//! The Run window's quality: a preset selector over one settings struct (gui_state_contract §6;
//! quality_device_note § "The auto → custom "show your work" flow"). Auto, a named tier or Custom fills the same
//! [`Settings`]; under Auto or a tier the fields show the values the preset gives, greyed, and touching any of them
//! switches to Custom from those values, so Custom starts from what the preset chose, never from blank fields.
//!
//! The tiers' values are memory_tiers §4 (depth, FTLE) and §4.1 (the frame budget), placeholders until the calibration
//! campaign sets them; `E` is the engine's own table (`engine::field::ensemble::copies`) and `N` the engine's quad
//! ([`crate::real::QUAD_N`]), never retyped. Don't give a tier an `N` of its own: the quad is the unit of compute and
//! storage, and the decision grain ([`crate::real::DECISION_GRAIN`]) is a block of it.
//!
//! Potato and Low keep `E = 0` and FTLE off, and take two add-ons that keep the tier selected: spread copy (`E = 1`)
//! and FTLE (the shadow on). The add-ons are `SimConfig`'s quality group ([`Addons`]), so they are on the sim key and in
//! the view record; this struct mirrors them from the snapshot.

use engine::contract::sim_config::Integrator;
use engine::field::ensemble::{copies, Tier};
use engine::variants::Selection;

/// The Potato and Low add-ons: `SimConfig`'s quality group.
pub type Addons = engine::contract::sim_config::Quality;

/// `E` under the spread-copy add-on: one Halton copy beside each sample, so the ensemble spread is read.
pub const SPREAD_COPIES: u32 = 1;

/// Whether `mode` takes the add-ons: Potato and Low, whose tiers alone have no copy and no shadow.
pub fn takes_addons(mode: Mode) -> bool {
    matches!(mode, Mode::Tier(Tier::Potato | Tier::Low))
}

/// One add-on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addon {
    /// Spread copy: `E` = [`SPREAD_COPIES`].
    SpreadCopy,
    /// FTLE: the Benettin shadow on.
    Ftle,
}

/// One fill of the settings struct: the knobs the Run window shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// `N`, samples per quad axis: one of [`crate::real::QUAD_RESOLUTIONS`], a multiple of the decision grain.
    pub n: u32,
    /// `MAX_REL_DEPTH`, the refinement depth budget.
    pub max_rel_depth: u32,
    /// `E`, ensemble copies beside each nominal sample.
    pub e: u32,
    /// FTLE, the Benettin shadow.
    pub ftle: bool,
    /// The frame budget in ms; `None` where the tier gives "best effort".
    pub frame_budget_ms: Option<f64>,
}

/// A named tier's settings (memory_tiers §4 and §4.1).
pub fn tier_settings(tier: Tier) -> Settings {
    let (max_rel_depth, ftle, frame_budget_ms) = match tier {
        Tier::Potato => (3, false, Some(41.7)),
        Tier::Low => (4, false, Some(33.0)),
        Tier::Medium => (5, true, Some(16.7)),
        Tier::High => (6, true, Some(16.7)),
        Tier::Ultra => (7, true, Some(16.7)),
        Tier::Extreme => (8, true, None),
    };
    Settings {
        n: crate::real::QUAD_N as u32,
        max_rel_depth,
        e: copies(tier),
        ftle,
        frame_budget_ms,
    }
}

/// What Auto resolves to here. The plan is unclear on what Auto shows before a device probe exists; chose High, the
/// tier memory_tiers §6 boots on the reference machines, so Auto shows a real tier's values, not invented ones.
pub const AUTO_TIER: Tier = Tier::High;

/// The selector's position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Auto: the arbiter's choice.
    #[default]
    Auto,
    /// A named tier's fixed values.
    Tier(Tier),
    /// The user's own values.
    Custom,
}

/// The tier's name as the selector shows it.
pub fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Potato => "Potato",
        Tier::Low => "Low",
        Tier::Medium => "Medium",
        Tier::High => "High",
        Tier::Ultra => "Ultra",
        Tier::Extreme => "Extreme",
    }
}

/// One editable knob, the subject of a [`Quality::touch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    /// `N`.
    N,
    /// `MAX_REL_DEPTH`.
    MaxRelDepth,
    /// `E`.
    E,
    /// The frame budget.
    FrameBudget,
}

impl Knob {
    /// Every text knob, in the order of [`Quality::text`].
    pub const ALL: [Knob; 4] = [Knob::FrameBudget, Knob::MaxRelDepth, Knob::E, Knob::N];
}

/// The selector and the struct it fills, with the text each knob's field shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Quality {
    /// The selector.
    pub mode: Mode,
    /// The Custom values: read only while [`Mode::Custom`] is selected.
    pub custom: Settings,
    /// Each knob's field text, in [`Knob::ALL`]'s order.
    pub text: [String; 4],
    /// The knob whose last typed value was refused, with the note shown beside it.
    pub refused: Option<(Knob, String)>,
    /// The add-ons, as the snapshot holds them ([`Quality::mirror`]): read only under Potato or Low.
    pub addons: Addons,
}

impl Default for Quality {
    fn default() -> Self {
        let mut q = Quality {
            mode: Mode::Auto,
            custom: tier_settings(AUTO_TIER),
            text: Default::default(),
            refused: None,
            addons: Addons::default(),
        };
        q.sync_text();
        q
    }
}

/// A knob's value as its field shows it.
pub fn knob_text(s: &Settings, knob: Knob) -> String {
    match knob {
        Knob::N => s.n.to_string(),
        Knob::MaxRelDepth => s.max_rel_depth.to_string(),
        Knob::E => s.e.to_string(),
        Knob::FrameBudget => s
            .frame_budget_ms
            .map_or("best effort".to_owned(), |b| b.to_string()),
    }
}

impl Quality {
    /// The values the fields show: the preset's, or Custom's own.
    pub fn shown(&self) -> Settings {
        match self.mode {
            Mode::Auto => tier_settings(AUTO_TIER),
            Mode::Tier(t) => {
                let mut s = tier_settings(t);
                if takes_addons(self.mode) {
                    if self.addons.spread_copy {
                        s.e = SPREAD_COPIES;
                    }
                    s.ftle |= self.addons.ftle;
                }
                s
            }
            Mode::Custom => self.custom,
        }
    }

    /// What the shown settings dispatch on the survey's variants under `integrator`: the shadow and `E`.
    pub fn selection(&self, integrator: Integrator) -> Selection {
        let s = self.shown();
        Selection {
            integrator,
            ftle: s.ftle,
            copies: s.e,
        }
    }

    /// Takes the snapshot's add-ons, so an undo, a redo or a loaded view shows. The plan is unclear on a loaded view
    /// whose add-ons are on while the selector is off Potato and Low; chose to keep them and read them only once Potato
    /// or Low is selected, because the record holds the add-ons and not the tier.
    pub fn mirror(&mut self, addons: &Addons) {
        if self.addons != *addons {
            self.addons = addons.clone();
            self.sync_text();
        }
    }

    /// Turns `addon` on or off with the tier left selected, and gives the quality group to send as the undoable edit.
    pub fn set_addon(&mut self, addon: Addon, on: bool) -> Addons {
        match addon {
            Addon::SpreadCopy => self.addons.spread_copy = on,
            Addon::Ftle => self.addons.ftle = on,
        }
        self.sync_text();
        self.addons.clone()
    }

    /// Whether the fields are read-only, greyed: under Auto or a tier.
    pub fn greyed(&self) -> bool {
        self.mode != Mode::Custom
    }

    /// Selects `mode`. Custom picked by itself starts from what was shown.
    pub fn select(&mut self, mode: Mode) {
        if mode == Mode::Custom && self.mode != Mode::Custom {
            self.custom = self.shown();
        }
        self.mode = mode;
        self.refused = None;
        self.sync_text();
    }

    /// Sets every field's text from [`Quality::shown`].
    pub fn sync_text(&mut self) {
        let s = self.shown();
        for (text, knob) in self.text.iter_mut().zip(Knob::ALL) {
            *text = knob_text(&s, knob);
        }
    }

    /// Switches to Custom from what is shown, if it is not there already: the first touch of any field.
    fn switch_to_custom(&mut self) {
        if self.mode != Mode::Custom {
            self.custom = self.shown();
            self.mode = Mode::Custom;
        }
    }

    /// The user typed `text` into `knob`'s field: the selector moves to Custom with the shown values, and the typed
    /// value replaces the knob's if it is valid; otherwise it is refused with its reason and the knob keeps its value.
    pub fn touch(&mut self, knob: Knob, text: &str) {
        self.switch_to_custom();
        let i = Knob::ALL.iter().position(|k| *k == knob).expect("a knob");
        self.text[i] = text.to_owned();
        self.refused = match parse(knob, text.trim()) {
            Ok(v) => {
                match v {
                    Parsed::Int(n) => match knob {
                        Knob::N => self.custom.n = n,
                        Knob::MaxRelDepth => self.custom.max_rel_depth = n,
                        _ => self.custom.e = n,
                    },
                    Parsed::Budget(b) => self.custom.frame_budget_ms = b,
                }
                None
            }
            Err(reason) => Some((knob, reason.to_owned())),
        };
    }

    /// Sets `N` as a typed value would: Custom from the shown values where it differs, refused where it is no quad the
    /// engine computes.
    pub fn set_n(&mut self, n: usize) {
        if self.shown().n as usize != n {
            self.touch(Knob::N, &n.to_string());
        }
    }

    /// The FTLE switch toggled: Custom from the shown values, with FTLE flipped.
    pub fn toggle_ftle(&mut self) {
        let ftle = !self.shown().ftle;
        self.switch_to_custom();
        self.custom.ftle = ftle;
        self.sync_text();
    }
}

enum Parsed {
    Int(u32),
    Budget(Option<f64>),
}

fn parse(knob: Knob, text: &str) -> Result<Parsed, &'static str> {
    match knob {
        Knob::FrameBudget if text == "best effort" => Ok(Parsed::Budget(None)),
        Knob::FrameBudget => match text.parse::<f64>() {
            Ok(b) if b.is_finite() && b > 0.0 => Ok(Parsed::Budget(Some(b))),
            _ => Err("must be > 0"),
        },
        Knob::N => match text.parse::<usize>() {
            Ok(n) if n_allowed(n) => Ok(Parsed::Int(n as u32)),
            _ => Err("16, 32, 64, 128 or 256"),
        },
        Knob::MaxRelDepth | Knob::E => text
            .parse::<u32>()
            .map(Parsed::Int)
            .map_err(|_| "whole number"),
    }
}

/// Whether `N = n` is a quad the engine computes: one of [`crate::real::QUAD_RESOLUTIONS`], whose blocks of the decision
/// grain tile it.
pub fn n_allowed(n: usize) -> bool {
    crate::real::QUAD_RESOLUTIONS.contains(&n) && n.is_multiple_of(crate::real::DECISION_GRAIN)
}
