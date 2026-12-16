//! The presets: saved pairs of axes, each with the home values the resets and Home read, kept in the GUI's own
//! settings and never in engine state.
//!
//! A preset on two latent coordinate axes at one scale `σ`, `q₁ = σ e_a`, `q₂ = σ e_b`, stores its `z₀` as the base
//! point, `(z₀[a], z₀[b])` as the centre and `σ` as the window. Any other pair, a physical or Burrau axis, a mix of
//! components, two scales, stores the whole saved triple `(z₀, q₁, q₂)` as its home view and reads 1× there.

use engine::chart_preview;
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, Plane, SliceFrame, Z_Q3};
use serde_json::{json, Value};

use super::axes::{unit, AxisDraft, Kind, KINDS, NEIGHBOURHOODS};
use super::{Draft, MAX_PRESETS};
use crate::explore::manifold_view::saved::SavedChart;
use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{basis_edit, z0_edit, PresetHome, AXES, PRESETS, PRESET_HOMES};

/// A preset's home values: what its section resets and Home read.
#[derive(Clone, Debug, PartialEq)]
pub struct Home {
    /// The base point: `z₀` of the home view.
    pub base: Latent,
    /// The centre `(u, v)`: the base point's coordinates on the two axes of a coordinate pair, the square's centre
    /// otherwise.
    pub centre: [f64; 2],
    /// The window `σ`: the scale at which the zoom reads 1×; 1 for a whole triple.
    pub window: f64,
    /// The whole saved triple, for a preset that is not two coordinate axes at one scale.
    pub whole: Option<Plane>,
}

/// The coordinate and scale of `q`, where it lies along one coordinate axis.
fn along(q: &Latent) -> Option<(usize, f64)> {
    let mut found = None;
    for (i, v) in q.iter().enumerate() {
        if *v != 0.0 {
            if found.is_some() {
                return None;
            }
            found = Some((i, *v));
        }
    }
    found.filter(|(_, v)| *v > 0.0)
}

impl Home {
    /// The home values of the chart `plane` on `axes`.
    pub fn of(axes: &[AxisDraft; 2], plane: &Plane) -> Self {
        let pair = match (axes[0].kind, axes[1].kind) {
            (Kind::Latent, Kind::Latent) => along(&plane.q1).zip(along(&plane.q2)),
            _ => None,
        };
        match pair {
            Some(((a, s1), (b, s2))) if a != b && s1 == s2 => Self {
                base: plane.z0,
                centre: [plane.z0[a], plane.z0[b]],
                window: s1,
                whole: None,
            },
            _ => Self {
                base: plane.z0,
                centre: chart_preview::square_centre(),
                window: 1.0,
                whole: Some(plane.clone()),
            },
        }
    }
}

/// A saved pair of axes.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Its name.
    pub name: String,
    /// The two axes.
    pub axes: [AxisDraft; 2],
    /// The warps, extensions, pair map and holds composed over the axes.
    pub composition: chart_preview::Composition,
    /// What its resets and Home read.
    pub home: Home,
    /// Whether it is one of the built-in six, which Save never overwrites.
    pub builtin: bool,
}

impl Preset {
    /// The plane of its home view: the whole triple, or `z₀` and the two coordinate axes at the window.
    pub fn plane(&self) -> Plane {
        if let Some(whole) = &self.home.whole {
            return whole.clone();
        }
        let at = |q: &Latent| {
            let (i, _) = along(&unit(q)).unwrap_or((0, 1.0));
            std::array::from_fn(|k| if k == i { self.home.window } else { 0.0 })
        };
        Plane {
            z0: self.home.base,
            q1: at(&self.axes[0].q),
            q2: at(&self.axes[1].q),
        }
    }

    /// The edits that set its home view, `z₀` and the basis as saved, bit for bit.
    pub fn edits(&self) -> Vec<SetField> {
        let Plane { z0, q1, q2 } = self.plane();
        vec![z0_edit(z0), basis_edit((q1, q2))]
    }

    /// The values the manifold's resets and Home read for a coordinate pair.
    pub fn reset_home(&self) -> PresetHome {
        PresetHome {
            base: self.home.base,
            window: self.home.window,
        }
    }

    /// The saved chart the resets read for a preset that stores the whole triple.
    pub fn saved(&self) -> Option<SavedChart> {
        let plane = self.home.whole.clone()?;
        Some(SavedChart {
            name: self.name.clone(),
            plane,
            frame: SliceFrame::along(Z_Q3),
            parent: "Latent".to_owned(),
            angles: Angles {
                tau1: 0.0,
                tau2: 0.0,
                gamma: 0.0,
            },
            pin: None,
        })
    }

    /// It as the settings file holds it.
    pub fn to_json(&self) -> Value {
        let axis = |a: &AxisDraft| {
            let kind = KINDS.iter().position(|(k, _)| *k == a.kind).unwrap_or(0);
            let neighbourhood = NEIGHBOURHOODS
                .iter()
                .position(|(n, _)| *n == a.neighbourhood)
                .unwrap_or(0);
            json!({
                "kind": kind, "q": a.q, "quantity": super::axes::quantities().get(a.quantity).map(|(n, _)| *n),
                "range": a.range,
                "m": a.m, "n": a.n, "neighbourhood": neighbourhood,
            })
        };
        let mut home = json!({
            "base": self.home.base, "centre": self.home.centre, "window": self.home.window,
        });
        if let Some(whole) = &self.home.whole {
            home["whole"] = json!({ "z0": whole.z0, "q1": whole.q1, "q2": whole.q2 });
        }
        json!({
            "name": self.name, "axes": [axis(&self.axes[0]), axis(&self.axes[1])], "home": home,
            "composition": composition_json(&self.composition),
        })
    }

    /// The preset `value` holds; `None` for anything else.
    pub fn from_json(value: &Value) -> Option<Self> {
        let axis = |v: &Value| -> Option<AxisDraft> {
            let kind = KINDS
                .get(usize::try_from(v.get("kind")?.as_u64()?).ok()?)?
                .0;
            let neighbourhood = NEIGHBOURHOODS
                .get(usize::try_from(v.get("neighbourhood")?.as_u64()?).ok()?)?
                .0;
            Some(AxisDraft {
                kind,
                q: serde_json::from_value(v.get("q")?.clone()).ok()?,
                quantity: {
                    let name = v.get("quantity")?.as_str()?;
                    super::axes::quantities()
                        .iter()
                        .position(|(n, _)| *n == name)?
                },
                range: serde_json::from_value(v.get("range")?.clone()).ok()?,
                m: u32::try_from(v.get("m")?.as_u64()?).ok()?,
                n: u32::try_from(v.get("n")?.as_u64()?).ok()?,
                neighbourhood,
            })
        };
        let axes = value.get("axes")?.as_array()?;
        let home = value.get("home")?;
        let whole = match home.get("whole") {
            None => None,
            Some(w) => Some(serde_json::from_value::<Plane>(w.clone()).ok()?),
        };
        Some(Self {
            name: value.get("name")?.as_str()?.to_owned(),
            axes: [axis(axes.first()?)?, axis(axes.get(1)?)?],
            home: Home {
                base: serde_json::from_value(home.get("base")?.clone()).ok()?,
                centre: serde_json::from_value(home.get("centre")?.clone()).ok()?,
                window: home.get("window")?.as_f64()?,
                whole,
            },
            composition: match value.get("composition") {
                None => chart_preview::Composition::default(),
                Some(c) => composition_from_json(c)?,
            },
            builtin: false,
        })
    }
}

/// The composition as the settings file holds it: each choice by name, each number as a float, which the file reads back
/// bit for bit.
fn composition_json(c: &chart_preview::Composition) -> Value {
    use chart_preview::{Extension, PairMap, Warp};
    let warp = |w: &Warp| match w {
        Warp::Feasibility => json!("feasibility"),
        Warp::Linear => json!("linear"),
        Warp::Power(g) => json!({ "power": g }),
        Warp::Log => json!("log"),
    };
    let extension = |e: &Option<Extension>| match e {
        None => json!("natural"),
        Some(Extension::Affine) => json!("affine"),
        Some(Extension::Bounded) => json!("bounded"),
        Some(Extension::Periodic) => json!("periodic"),
        Some(Extension::None) => json!("none"),
    };
    let pair_map = match c.pair_map {
        PairMap::Independent => json!("independent"),
        PairMap::Polar { pole_crossing } => json!({ "polar": pole_crossing }),
        PairMap::LogPolar => json!("log-polar"),
    };
    json!({
        "warps": [warp(&c.warps[0]), warp(&c.warps[1])],
        "extensions": [extension(&c.extensions[0]), extension(&c.extensions[1])],
        "pair_map": pair_map,
        "hold_e": c.constraints.hold_e, "hold_lz": c.constraints.hold_lz,
        "annotation": match c.annotation {
            None => json!(null),
            Some(chart_preview::ChartAxis::Horizontal) => json!("horizontal"),
            Some(chart_preview::ChartAxis::Vertical) => json!("vertical"),
        },
    })
}

/// The composition `value` holds; `None` for anything else.
fn composition_from_json(value: &Value) -> Option<chart_preview::Composition> {
    use chart_preview::{Constraints, Extension, PairMap, Warp};
    let warp = |v: &Value| -> Option<Warp> {
        match v.as_str() {
            Some("feasibility") => Some(Warp::Feasibility),
            Some("linear") => Some(Warp::Linear),
            Some("log") => Some(Warp::Log),
            _ => Some(Warp::Power(v.get("power")?.as_f64()?)),
        }
    };
    let extension = |v: &Value| -> Option<Option<Extension>> {
        Some(match v.as_str()? {
            "natural" => None,
            "affine" => Some(Extension::Affine),
            "bounded" => Some(Extension::Bounded),
            "periodic" => Some(Extension::Periodic),
            "none" => Some(Extension::None),
            _ => return None,
        })
    };
    let pair_map = match value.get("pair_map")? {
        v if v.as_str() == Some("independent") => PairMap::Independent,
        v if v.as_str() == Some("log-polar") => PairMap::LogPolar,
        v => PairMap::Polar {
            pole_crossing: v.get("polar")?.as_bool()?,
        },
    };
    let held = |key: &str| -> Option<Option<f64>> {
        let v = value.get(key)?;
        if v.is_null() {
            Some(None)
        } else {
            Some(Some(v.as_f64()?))
        }
    };
    let warps = value.get("warps")?.as_array()?;
    let extensions = value.get("extensions")?.as_array()?;
    Some(chart_preview::Composition {
        warps: [warp(warps.first()?)?, warp(warps.get(1)?)?],
        extensions: [
            extension(extensions.first()?)?,
            extension(extensions.get(1)?)?,
        ],
        pair_map,
        constraints: Constraints {
            hold_e: held("hold_e")?,
            hold_lz: held("hold_lz")?,
        },
        annotation: match value.get("annotation")? {
            Value::Null => None,
            v => Some(match v.as_str()? {
                "horizontal" => chart_preview::ChartAxis::Horizontal,
                "vertical" => chart_preview::ChartAxis::Vertical,
                _ => return None,
            }),
        },
    })
}

/// The built-in presets: the Manifold view's six, named by their axes, each at §G7's home values.
pub fn builtin() -> Vec<Preset> {
    PRESETS
        .iter()
        .zip(PRESET_HOMES)
        .map(|(&(a, b), home)| Preset {
            name: format!("{} × {}", AXES[a], AXES[b]),
            axes: [AxisDraft::along(a), AxisDraft::along(b)],
            composition: chart_preview::Composition::default(),
            home: Home {
                base: home.base,
                centre: home.centre(a, b).into(),
                window: home.window,
                whole: None,
            },
            builtin: true,
        })
        .collect()
}

/// The presets the settings file holds.
pub fn read_list(value: &Value) -> Result<Vec<Preset>, String> {
    value
        .as_array()
        .ok_or("`chart_presets` is not a list")?
        .iter()
        .map(|v| Preset::from_json(v).ok_or_else(|| "a chart preset is not readable".to_owned()))
        .collect()
}

impl Draft {
    /// Chooses preset `i`: the draft takes its axes and home view.
    pub fn pick(&mut self, i: usize) {
        if let Some(p) = self.presets.get(i) {
            // As the Manifold view's picker does: the axes change, the view's centre and zoom stay.
            self.axes = p.axes.clone();
            self.composition = p.composition.clone();
            self.preset = Some(i);
            self.edited = false;
        }
    }

    /// The draft as a preset's home values: `z₀` and the axes at the scales the view had.
    pub fn home(&self) -> Home {
        Home::of(&self.axes, &self.plane())
    }

    /// Saves the draft: over the chosen preset where that is one of the user's and the draft was edited, else as a new
    /// one named after the chosen. Nothing past [`MAX_PRESETS`].
    pub fn save(&mut self) {
        let home = self.home();
        if let (Some(i), true) = (self.preset, self.edited) {
            if let Some(p) = self.presets.get_mut(i).filter(|p| !p.builtin) {
                p.axes = self.axes.clone();
                p.composition = self.composition.clone();
                p.home = home;
                self.edited = false;
                return;
            }
        }
        if self.presets.len() >= MAX_PRESETS {
            return;
        }
        let name = self
            .preset
            .and_then(|i| self.presets.get(i))
            .map_or_else(|| "my chart".to_owned(), |p| format!("my {}", p.name));
        self.presets.push(Preset {
            name,
            axes: self.axes.clone(),
            composition: self.composition.clone(),
            home,
            builtin: false,
        });
        self.preset = Some(self.presets.len() - 1);
        self.edited = false;
    }

    /// Duplicates the chosen preset, its home values kept: the copy is the user's.
    pub fn duplicate(&mut self) {
        let Some(p) = self.preset.and_then(|i| self.presets.get(i)).cloned() else {
            return;
        };
        if self.presets.len() >= MAX_PRESETS {
            return;
        }
        self.presets.push(Preset {
            name: format!("{} (copy)", p.name),
            builtin: false,
            ..p
        });
        self.preset = Some(self.presets.len() - 1);
    }

    /// Deletes the chosen preset; the last one stays.
    pub fn delete(&mut self) {
        if self.presets.len() > 1 {
            if let Some(i) = self.preset {
                self.presets.remove(i);
                self.preset = None;
            }
        }
    }

    /// Renames preset `i`.
    pub fn rename(&mut self, i: usize, name: &str) {
        if let Some(p) = self.presets.get_mut(i) {
            p.name = name.to_owned();
        }
    }

    /// The user's presets, as the settings keep them.
    pub fn user_presets(&self) -> impl Iterator<Item = &Preset> {
        self.presets.iter().filter(|p| !p.builtin)
    }

    /// Sets the presets the settings hold after the built-in ones.
    pub fn set_user_presets(&mut self, saved: Vec<Preset>) {
        self.presets.retain(|p| p.builtin);
        let room = MAX_PRESETS.saturating_sub(self.presets.len());
        self.presets.extend(saved.into_iter().take(room));
    }
}

/// The lengths of `q₁` and `q₂` of a plane: the scales the draft's unit axes are put back at.
pub fn scales_of(plane: &Plane) -> [f64; 2] {
    let len = |q: &Latent| crate::explore::manifold_view::norm(q);
    [len(&plane.q1), len(&plane.q2)]
}

/// What a preset names, for the breadcrumb: its slot's static label (the scope tree's labels are static).
pub const PRESET_LABELS: [&str; MAX_PRESETS] = [
    "preset 1",
    "preset 2",
    "preset 3",
    "preset 4",
    "preset 5",
    "preset 6",
    "preset 7",
    "preset 8",
    "preset 9",
    "preset 10",
    "preset 11",
    "preset 12",
    "preset 13",
    "preset 14",
    "preset 15",
    "preset 16",
];
