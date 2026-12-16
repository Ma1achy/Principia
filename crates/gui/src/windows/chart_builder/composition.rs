//! The composition panels (§G7, "Each axis is a primitive, a warp, an extension and what is held"): each axis's warp and
//! extension, the chart's pair map, hold `E` and hold `L_z`, and the chart's dimension: 2D, or 1D along one axis, the
//! other annotation-only (design § 10.1). Every control is a button that steps through the
//! options in turn, a click being Enter, so the keyboard reaches all of them; the values are drag values.
//!
//! The panels edit a [`Composition`] and nothing else: whether the pair they make is allowed is the authoring layer's
//! to say, read back through [`line`] under the Domain preview.

use eframe::egui::{Button, DragValue, RichText, Ui};
use engine::chart_preview::{
    ChartAxis, Composition, Constraints, Extension, PairMap, Refused, Warp,
};

use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree};
use crate::windows::Keys;

/// The panels' section.
pub const SECTION: ScopeId = "cb_composition";
/// Each axis's warp, then extension, then the power warp's exponent.
pub const AXIS_IDS: [[ScopeId; 3]; 2] = [
    ["cb_h_warp", "cb_h_extension", "cb_h_gamma"],
    ["cb_v_warp", "cb_v_extension", "cb_v_gamma"],
];
/// The pair map's button.
pub const PAIR_MAP: ScopeId = "cb_pair_map";
/// Hold `E` and hold `L_z`: the button, then the value held.
pub const HOLDS: [[ScopeId; 2]; 2] = [
    ["cb_hold_e", "cb_hold_e_value"],
    ["cb_hold_lz", "cb_hold_lz_value"],
];

/// The chart's dimension: 2D, or 1D along one axis.
pub const DIMENSION: ScopeId = "cb_dimension";

/// The exponent a power warp starts at.
const GAMMA: f64 = 2.0;
/// The exponent's span.
const GAMMA_SPAN: (f64, f64) = (0.25, 4.0);
/// The value a hold starts at: `E`, then `L_z`.
const HELD: [f64; 2] = [-1.0, 0.0];
/// The span of a held value.
const HELD_SPAN: (f64, f64) = (-8.0, 8.0);

/// Joins the panels' scopes to `tree`.
pub fn register(tree: &mut ScopeTree, window: ScopeId) {
    tree.register(Some(window), Scope::group(SECTION, "Composition"));
    for ids in &AXIS_IDS {
        tree.register(Some(SECTION), Scope::control(ids[0], "warp"));
        tree.register(Some(SECTION), Scope::control(ids[1], "extension"));
        tree.register(
            Some(SECTION),
            Scope::value(
                ids[2],
                "exponent",
                crate::keyboard::scopes::StepKind::Bounded,
            ),
        );
    }
    tree.register(Some(SECTION), Scope::control(PAIR_MAP, "pair map"));
    for (ids, label) in HOLDS.iter().zip(["hold E", "hold L_z"]) {
        tree.register(Some(SECTION), Scope::control(ids[0], label));
        tree.register(
            Some(SECTION),
            Scope::value(
                ids[1],
                "held value",
                crate::keyboard::scopes::StepKind::Bounded,
            ),
        );
    }
    tree.register(Some(SECTION), Scope::control(DIMENSION, "dimension"));
}

/// The dimension's name: `annotation` is the axis that is annotation-only, so a 1D chart is named by the other.
pub fn dimension_name(annotation: Option<ChartAxis>) -> &'static str {
    match annotation {
        None => "2D",
        Some(ChartAxis::Vertical) => "1D along horizontal",
        Some(ChartAxis::Horizontal) => "1D along vertical",
    }
}

fn next_dimension(annotation: Option<ChartAxis>) -> Option<ChartAxis> {
    match annotation {
        None => Some(ChartAxis::Vertical),
        Some(ChartAxis::Vertical) => Some(ChartAxis::Horizontal),
        Some(ChartAxis::Horizontal) => None,
    }
}

/// A warp's name.
pub fn warp_name(warp: Warp) -> &'static str {
    match warp {
        Warp::Feasibility => "feasibility",
        Warp::Linear => "linear",
        Warp::Power(_) => "power",
        Warp::Log => "log",
    }
}

/// An extension's name; `None` is the row's natural one.
pub fn extension_name(extension: Option<Extension>) -> &'static str {
    match extension {
        None => "natural",
        Some(Extension::Affine) => "affine",
        Some(Extension::Bounded) => "bounded",
        Some(Extension::Periodic) => "periodic",
        Some(Extension::None) => "none",
    }
}

/// A pair map's name.
pub fn pair_map_name(map: PairMap) -> &'static str {
    match map {
        PairMap::Independent => "independent",
        PairMap::Polar {
            pole_crossing: false,
        } => "polar, bounded at the pole",
        PairMap::Polar {
            pole_crossing: true,
        } => "polar, crossing the pole",
        PairMap::LogPolar => "log-polar",
    }
}

fn next_warp(warp: Warp) -> Warp {
    match warp {
        Warp::Feasibility => Warp::Linear,
        Warp::Linear => Warp::Power(GAMMA),
        Warp::Power(_) => Warp::Log,
        Warp::Log => Warp::Feasibility,
    }
}

fn next_extension(extension: Option<Extension>) -> Option<Extension> {
    match extension {
        None => Some(Extension::Affine),
        Some(Extension::Affine) => Some(Extension::Bounded),
        Some(Extension::Bounded) => Some(Extension::Periodic),
        Some(Extension::Periodic | Extension::None) => None,
    }
}

fn next_pair_map(map: PairMap) -> PairMap {
    match map {
        PairMap::Independent => PairMap::Polar {
            pole_crossing: false,
        },
        PairMap::Polar {
            pole_crossing: false,
        } => PairMap::Polar {
            pole_crossing: true,
        },
        PairMap::Polar {
            pole_crossing: true,
        } => PairMap::LogPolar,
        PairMap::LogPolar => PairMap::Independent,
    }
}

/// The hold `h` (`E`, then `L_z`) of `constraints`.
fn held(constraints: &mut Constraints, h: usize) -> &mut Option<f64> {
    if h == 0 {
        &mut constraints.hold_e
    } else {
        &mut constraints.hold_lz
    }
}

/// Enter on control `id`; whether it was one of the panels'.
pub fn activate(id: &str, composition: &mut Composition) -> bool {
    for (a, ids) in AXIS_IDS.iter().enumerate() {
        if id == ids[0] {
            composition.warps[a] = next_warp(composition.warps[a]);
            return true;
        }
        if id == ids[1] {
            composition.extensions[a] = next_extension(composition.extensions[a]);
            return true;
        }
    }
    if id == PAIR_MAP {
        composition.pair_map = next_pair_map(composition.pair_map);
        return true;
    }
    if id == DIMENSION {
        composition.annotation = next_dimension(composition.annotation);
        return true;
    }
    for (h, ids) in HOLDS.iter().enumerate() {
        if id == ids[0] {
            let slot = held(&mut composition.constraints, h);
            *slot = slot.is_none().then_some(HELD[h]);
            return true;
        }
    }
    false
}

/// The arrows on a value, kept in its span; whether it was one of the panels'.
pub fn adjust(adjust: &Adjust, composition: &mut Composition) -> bool {
    let Base::OfRange(fraction) = adjust.delta() else {
        return false;
    };
    for (a, ids) in AXIS_IDS.iter().enumerate() {
        if adjust.scope == ids[2] {
            if let Warp::Power(gamma) = &mut composition.warps[a] {
                let (lo, hi) = GAMMA_SPAN;
                *gamma = (*gamma + fraction * (hi - lo)).clamp(lo, hi);
            }
            return true;
        }
    }
    for (h, ids) in HOLDS.iter().enumerate() {
        if adjust.scope == ids[1] {
            if let Some(value) = held(&mut composition.constraints, h) {
                let (lo, hi) = HELD_SPAN;
                *value = (*value + fraction * (hi - lo)).clamp(lo, hi);
            }
            return true;
        }
    }
    false
}

/// The panels: a row of buttons per axis, the pair map, and the two holds. Clicks of buttons are pushed to `clicked`;
/// whether a value was edited by the pointer is returned.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    composition: &mut Composition,
    clicked: &mut Vec<ScopeId>,
) -> bool {
    let mut edited = false;
    let response = ui
        .scope(|ui| {
            ui.label(RichText::new("Composition").strong());
            for (a, (ids, side)) in AXIS_IDS.iter().zip(["horizontal", "vertical"]).enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(side).weak());
                    let warp = ui.add(Button::new(format!(
                        "warp: {}",
                        warp_name(composition.warps[a])
                    )));
                    if warp.clicked() {
                        clicked.push(ids[0]);
                    }
                    keys.place(ids[0], &warp);
                    let power = matches!(composition.warps[a], Warp::Power(_));
                    let mut gamma = match composition.warps[a] {
                        Warp::Power(g) => g,
                        _ => GAMMA,
                    };
                    let drag = ui.add_enabled(
                        power,
                        DragValue::new(&mut gamma)
                            .range(GAMMA_SPAN.0..=GAMMA_SPAN.1)
                            .speed(0.01)
                            .prefix("γ "),
                    );
                    if power && drag.changed() {
                        composition.warps[a] = Warp::Power(gamma);
                        edited = true;
                    }
                    keys.place(ids[2], &drag);
                    let extension = ui.add(Button::new(format!(
                        "extension: {}",
                        extension_name(composition.extensions[a])
                    )));
                    if extension.clicked() {
                        clicked.push(ids[1]);
                    }
                    keys.place(ids[1], &extension);
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("pair map").weak());
                let button = ui.add(Button::new(pair_map_name(composition.pair_map)));
                if button.clicked() {
                    clicked.push(PAIR_MAP);
                }
                keys.place(PAIR_MAP, &button);
            });
            for (h, (ids, label)) in HOLDS.iter().zip(["hold E", "hold L_z"]).enumerate() {
                ui.horizontal(|ui| {
                    let slot = *held(&mut composition.constraints, h);
                    let button = ui.add(Button::selectable(slot.is_some(), label));
                    if button.clicked() {
                        clicked.push(ids[0]);
                    }
                    keys.place(ids[0], &button);
                    let mut value = slot.unwrap_or(HELD[h]);
                    let drag = ui.add_enabled(
                        slot.is_some(),
                        DragValue::new(&mut value)
                            .range(HELD_SPAN.0..=HELD_SPAN.1)
                            .speed(0.01),
                    );
                    if slot.is_some() && drag.changed() {
                        *held(&mut composition.constraints, h) = Some(value);
                        edited = true;
                    }
                    keys.place(ids[1], &drag);
                });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("dimension").weak());
                let button = ui.add(Button::new(dimension_name(composition.annotation)));
                if button.clicked() {
                    clicked.push(DIMENSION);
                }
                keys.place(DIMENSION, &button);
            });
        })
        .response;
    keys.place_rect(ui, SECTION, response.rect);
    ui.add_space(8.0);
    edited
}

/// The one line under the hatch (§6.3): the refusal's name and reason, or the labels, read from what the validator
/// said, so neither is written twice.
pub fn line(why: &Result<Vec<String>, Refused>) -> String {
    match why {
        Err(Refused { name, text }) => {
            format!(
                "refused  {name}: {}",
                text.strip_prefix("refused: ").unwrap_or(text)
            )
        }
        Ok(labels) => format!("labels  {}", labels.join(" · ")),
    }
}
