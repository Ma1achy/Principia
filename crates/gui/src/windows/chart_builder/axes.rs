//! The two axes: each of a kind, a latent direction, a physical quantity or a Burrau dimension, with the controls of
//! that kind. The axis keeps what every kind holds, so switching kind and back loses nothing.

use std::sync::OnceLock;

use eframe::egui::{self, Button, DragValue, RichText, Slider, Ui};
use engine::chart_preview::{self, Axis};
use engine::contract::sim_config::{Latent, LATENT_DIM};

use crate::explore::manifold_view::{axis, norm, AXES};
use crate::keyboard::scopes::{Adjust, Base, ScopeId};
use crate::windows::Keys;

/// An axis's kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A latent direction: any mix of the eight components, normalised.
    #[default]
    Latent,
    /// A physical quantity over a range.
    Physical,
    /// A Burrau dimension, Euclid's `(m, n)`.
    Burrau,
}

/// The kinds, in order, with their labels.
pub const KINDS: [(Kind, &str); 3] = [
    (Kind::Latent, "latent direction"),
    (Kind::Physical, "physical quantity"),
    (Kind::Burrau, "Burrau"),
];

/// A kind button's hover tip.
pub fn kind_tip(kind: Kind) -> &'static str {
    match kind {
        Kind::Latent => "Any mix of the latent coordinates",
        Kind::Physical => "A derived quantity (energy, L_z, …); makes the chart nonlinear",
        Kind::Burrau => "Euclid (m, n) → the primitive triple",
    }
}

/// A component slider's range: `[−1, 1]`.
pub const COMPONENT_RANGE: (f64, f64) = (-1.0, 1.0);
/// The span a physical range's arrow keys step across.
pub const RANGE_SPAN: (f64, f64) = (-3.0, 3.0);
/// The span Euclid's `m` and `n` are stepped across.
pub const EUCLID_SPAN: (u32, u32) = (1, 32);

/// The default physical quantity, as 03_chartbuilder.png reads.
pub const DEFAULT_QUANTITY: &str = "L_z";
/// The default physical range.
pub const DEFAULT_RANGE: [f64; 2] = [-0.40, 0.40];
/// The default Euclid `(m, n)`, the triple 5 · 12 · 13.
pub const DEFAULT_EUCLID: (u32, u32) = (3, 2);

/// What a Burrau draft opens on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Neighbourhood {
    /// The family's whole `m × ν` plane.
    #[default]
    Whole,
    /// The cell around `(m, n)`.
    Around,
}

/// The neighbourhoods, with their labels.
pub const NEIGHBOURHOODS: [(Neighbourhood, &str); 2] = [
    (Neighbourhood::Whole, "m × ν"),
    (Neighbourhood::Around, "around (m, n)"),
];

/// The physical quantities the registry offers, with what each holds fixed.
pub fn quantities() -> &'static [(&'static str, &'static str)] {
    static LIST: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    LIST.get_or_init(chart_preview::quantities)
}

/// The index of the default physical quantity.
pub fn default_quantity() -> usize {
    quantities()
        .iter()
        .position(|(name, _)| *name == DEFAULT_QUANTITY)
        .unwrap_or(0)
}

/// One axis of the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct AxisDraft {
    /// Which kind is chosen.
    pub kind: Kind,
    /// The latent direction.
    pub q: Latent,
    /// The physical quantity, by index in [`quantities`].
    pub quantity: usize,
    /// The physical range.
    pub range: [f64; 2],
    /// Euclid's `m`.
    pub m: u32,
    /// Euclid's `n`.
    pub n: u32,
    /// What the Burrau draft opens on.
    pub neighbourhood: Neighbourhood,
}

impl AxisDraft {
    /// A latent axis along `q`, every other kind at its default.
    pub fn latent(q: Latent) -> Self {
        Self {
            kind: Kind::Latent,
            q,
            quantity: default_quantity(),
            range: DEFAULT_RANGE,
            m: DEFAULT_EUCLID.0,
            n: DEFAULT_EUCLID.1,
            neighbourhood: Neighbourhood::default(),
        }
    }

    /// The unit direction of coordinate `i`.
    pub fn along(i: usize) -> Self {
        Self::latent(axis(i, 1.0))
    }

    /// The axis as the engine's draft names it.
    pub fn engine(&self) -> Axis {
        match self.kind {
            Kind::Latent => Axis::Latent(self.q),
            Kind::Physical => Axis::Physical {
                quantity: quantities()
                    .get(self.quantity)
                    .map_or_else(String::new, |(name, _)| (*name).to_owned()),
                range: self.range,
            },
            Kind::Burrau => Axis::Burrau {
                m: self.m,
                n: self.n,
            },
        }
    }

    /// What the quantity holds fixed, in words.
    pub fn holds(&self) -> &'static str {
        quantities()
            .get(self.quantity)
            .map_or("", |(_, holds)| holds)
    }
}

/// `v` normalised; `v` itself when it is zero.
pub fn unit(v: &Latent) -> Latent {
    let n = norm(v);
    if n > 0.0 {
        v.map(|x| x / n)
    } else {
        *v
    }
}

/// Each axis's scopes.
pub struct AxisIds {
    /// The section.
    pub section: ScopeId,
    /// Its heading.
    pub heading: &'static str,
    /// The kinds, in [`KINDS`]' order.
    pub kinds: [ScopeId; 3],
    /// Its Time button, beside the kinds: offered once per chart.
    pub time: ScopeId,
    /// The components, in [`AXES`]' order.
    pub components: [ScopeId; LATENT_DIM],
    /// Normalise.
    pub normalise: ScopeId,
    /// The physical quantity's picker.
    pub quantity: ScopeId,
    /// The physical range's two ends.
    pub range: [ScopeId; 2],
    /// Euclid's `m` and `n`.
    pub euclid: [ScopeId; 2],
    /// The Burrau neighbourhood's picker.
    pub neighbourhood: ScopeId,
}

/// The horizontal axis's section, `q₁`.
pub const HORIZONTAL: ScopeId = "cb_h";
/// The vertical axis's section, `q₂`.
pub const VERTICAL: ScopeId = "cb_v";

/// The two axes' scopes.
pub const AXIS_IDS: [AxisIds; 2] = [
    AxisIds {
        section: HORIZONTAL,
        heading: "Horizontal · q₁",
        kinds: ["cb_h_latent", "cb_h_physical", "cb_h_burrau"],
        time: "cb_h_time",
        components: [
            "cb_h_0", "cb_h_1", "cb_h_2", "cb_h_3", "cb_h_4", "cb_h_5", "cb_h_6", "cb_h_7",
        ],
        normalise: "cb_h_normalise",
        quantity: "cb_h_quantity",
        range: ["cb_h_range_lo", "cb_h_range_hi"],
        euclid: ["cb_h_m", "cb_h_n"],
        neighbourhood: "cb_h_neighbourhood",
    },
    AxisIds {
        section: VERTICAL,
        heading: "Vertical · q₂",
        kinds: ["cb_v_latent", "cb_v_physical", "cb_v_burrau"],
        time: "cb_v_time",
        components: [
            "cb_v_0", "cb_v_1", "cb_v_2", "cb_v_3", "cb_v_4", "cb_v_5", "cb_v_6", "cb_v_7",
        ],
        normalise: "cb_v_normalise",
        quantity: "cb_v_quantity",
        range: ["cb_v_range_lo", "cb_v_range_hi"],
        euclid: ["cb_v_m", "cb_v_n"],
        neighbourhood: "cb_v_neighbourhood",
    },
];

/// Enter on control `id` of axis `a`; whether it was one of the axis's.
pub fn activate(id: &str, a: usize, axis: &mut AxisDraft) -> bool {
    let ids = &AXIS_IDS[a];
    if let Some(k) = ids.kinds.iter().position(|k| *k == id) {
        axis.kind = KINDS[k].0;
    } else if id == ids.normalise {
        axis.q = unit(&axis.q);
    } else if id == ids.quantity {
        axis.quantity = (axis.quantity + 1) % quantities().len().max(1);
    } else if id == ids.neighbourhood {
        axis.neighbourhood = match axis.neighbourhood {
            Neighbourhood::Whole => Neighbourhood::Around,
            Neighbourhood::Around => Neighbourhood::Whole,
        };
    } else {
        return false;
    }
    true
}

/// The arrows on a value of axis `a`, in interaction mode, kept in its span; whether it was one of the axis's.
pub fn adjust(adjust: &Adjust, a: usize, axis: &mut AxisDraft) -> bool {
    let Base::OfRange(fraction) = adjust.delta() else {
        return false;
    };
    let ids = &AXIS_IDS[a];
    if let Some(i) = ids.components.iter().position(|c| *c == adjust.scope) {
        let (lo, hi) = COMPONENT_RANGE;
        axis.q[i] = (axis.q[i] + fraction * (hi - lo)).clamp(lo, hi);
    } else if let Some(i) = ids.range.iter().position(|c| *c == adjust.scope) {
        let (lo, hi) = RANGE_SPAN;
        axis.range[i] = (axis.range[i] + fraction * (hi - lo)).clamp(lo, hi);
    } else if let Some(i) = ids.euclid.iter().position(|c| *c == adjust.scope) {
        let (lo, hi) = EUCLID_SPAN;
        let step = (fraction * f64::from(hi - lo)).round() as i64;
        let value = if i == 0 { &mut axis.m } else { &mut axis.n };
        *value = (i64::from(*value) + step).clamp(i64::from(lo), i64::from(hi)) as u32;
    } else {
        return false;
    }
    true
}

/// The axis's column: its kind buttons, then the controls of each kind, those of the kinds not chosen disabled.
/// Clicks of buttons are pushed to `clicked`; whether a value was edited by the pointer is returned.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    a: usize,
    axis: &mut AxisDraft,
    clicked: &mut Vec<ScopeId>,
) -> bool {
    let ids = &AXIS_IDS[a];
    let mut edited = false;
    let response = ui
        .scope(|ui| {
            ui.label(RichText::new(ids.heading).strong());
            ui.horizontal_wrapped(|ui| {
                for (id, (kind, label)) in ids.kinds.iter().zip(KINDS) {
                    let button = ui
                        .add(Button::selectable(axis.kind == kind, label))
                        .on_hover_text(kind_tip(kind));
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
            });
            let latent = axis.kind == Kind::Latent;
            for (i, id) in ids.components.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([40.0, 18.0], egui::Label::new(AXES[i]));
                    let (lo, hi) = COMPONENT_RANGE;
                    let mut v = axis.q[i];
                    let slider =
                        ui.add_enabled(latent, Slider::new(&mut v, lo..=hi).fixed_decimals(2));
                    if slider.changed() {
                        axis.q[i] = v;
                        edited = true;
                    }
                    keys.place(id, &slider);
                });
            }
            ui.horizontal(|ui| {
                let button = ui.add_enabled(latent, Button::new("normalise"));
                if button.clicked() {
                    clicked.push(ids.normalise);
                }
                keys.place(ids.normalise, &button);
                ui.label(
                    RichText::new(format!("|q| = {:.3}", norm(&axis.q)))
                        .monospace()
                        .weak(),
                );
            });
            edited |= physical(ui, keys, ids, axis, clicked);
            edited |= burrau(ui, keys, ids, axis, clicked);
        })
        .response;
    keys.place_rect(ui, ids.section, response.rect);
    ui.add_space(8.0);
    edited
}

/// The physical-quantity controls: the quantity, its range and what it holds fixed.
fn physical(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    ids: &AxisIds,
    axis: &mut AxisDraft,
    clicked: &mut Vec<ScopeId>,
) -> bool {
    let on = axis.kind == Kind::Physical;
    let mut edited = false;
    ui.horizontal(|ui| {
        ui.label("quantity");
        let name = quantities().get(axis.quantity).map_or("", |(n, _)| n);
        let button = ui.add_enabled(on, Button::new(name));
        if button.clicked() {
            clicked.push(ids.quantity);
        }
        keys.place(ids.quantity, &button);
    });
    ui.horizontal(|ui| {
        ui.label("range");
        for (i, id) in ids.range.iter().enumerate() {
            let drag = ui.add_enabled(
                on,
                DragValue::new(&mut axis.range[i])
                    .fixed_decimals(2)
                    .speed(0.01),
            );
            edited |= drag.changed();
            keys.place(id, &drag);
            if i == 0 {
                ui.label("to");
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("holding fixed");
        ui.label(RichText::new(axis.holds()).monospace().weak());
    });
    edited
}

/// The Burrau controls: Euclid's `(m, n)`, its triple and the neighbourhood.
fn burrau(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    ids: &AxisIds,
    axis: &mut AxisDraft,
    clicked: &mut Vec<ScopeId>,
) -> bool {
    let on = axis.kind == Kind::Burrau;
    let mut edited = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Euclid (m, n)");
        for (i, id) in ids.euclid.iter().enumerate() {
            let value = if i == 0 { &mut axis.m } else { &mut axis.n };
            let drag = ui.add_enabled(
                on,
                DragValue::new(value).range(EUCLID_SPAN.0..=EUCLID_SPAN.1),
            );
            edited |= drag.changed();
            keys.place(id, &drag);
        }
        match chart_preview::euclid_triple(axis.m, axis.n) {
            Some([a, b, c]) => ui.label(RichText::new(format!("→ triple {a} · {b} · {c}")).weak()),
            None => ui.label(RichText::new("not a primitive triple").weak()),
        };
    });
    ui.horizontal(|ui| {
        ui.label("neighbourhood");
        let label = NEIGHBOURHOODS
            .iter()
            .find(|(n, _)| *n == axis.neighbourhood)
            .map_or("", |(_, l)| *l);
        let button = ui.add_enabled(on, Button::new(label));
        if button.clicked() {
            clicked.push(ids.neighbourhood);
        }
        keys.place(ids.neighbourhood, &button);
    });
    edited
}
