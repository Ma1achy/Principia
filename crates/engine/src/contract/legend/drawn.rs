//! The legend of the stain the frame draws, built on the CPU from the graph as drawn, the field's records and the
//! pixels each sample covers on the figure (render_gui_spec §G6): [`classify`] is the one entry point, and every caller
//! goes through it, so the stain graph's evaluation, walking back from OUT through the generated node functions, takes
//! its body's place and nothing else changes.
//!
//! Until then the walk recognises the shapes the shipped colourings take, OUT ← (a ramp's styles) ← (Replace-L ← its
//! lightness) ← a colour, the Replace-L perhaps masked where a sample has no energy (the Chazy energy stains), and
//! reads every colour from where the shader reads it: a node's own params, else its source's declared defaults
//! (`render::colour::outcome`, `render::colour::chazy`, `render::colour::field_ramp`), never a copy. A colour node it
//! does not recognise gets the key its out-port describes (`out_key`), never a guessed one.
//!
//! **Shares are pixel counts.** [`classify`] gives each sample its class in each key, once per stain and field;
//! [`Classified::legend`] weights each sample by the figure pixels drawn from it, so a pan or a zoom recounts and reads
//! no record. A sample drawn the canvas background (a failed decode) leaves every share and the total, so a categorical
//! key's shares sum to 100 % of the pixels drawn in its classes.

use std::collections::BTreeMap;

use crate::contract::stain::chart_position;
use kernel::payload::{sd_state, SimState};
use render::colour::chazy::State;
use render::colour::combine::{self, LRange};
use render::colour::field_ramp::{
    self, Compaction, FieldRamp, Lut, Map, Polarity, Reads, ScalarField, Shown,
};
use render::colour::{chazy, outcome, palette};
use render::present::{self, Rgb};

use super::{out_key, Legend, LegendEntry, LegendKey, LegendValue, SwatchStyle};
use crate::contract::stain::describe::describe_node;
use crate::contract::stain::graph::{Node, NodeId, NodeKind, Occupant, StainGraph};
use crate::field::measured::scalar;
use crate::field::{Field, Stored};
use crate::uniform_echo::{MARCH, READ};

/// The title of the outcome palette's key.
pub const OUTCOME: &str = "outcome";

/// The labels of a field ramp's two styles, in its styles key's order.
pub const NOT_YET: &str = "not yet";
/// See [`NOT_YET`].
pub const NO_VALUE: &str = "no value";

/// The label of the samples whose records do not measure a stain's field.
pub const NOT_MEASURED: &str = "not measured";

/// The frame a legend is built from: what the figure draws.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// The graph the pipeline draws, which a stain still compiling or failing leaves the last that compiled.
    pub graph: &'a StainGraph,
    /// The samples' outcomes, row by row from the bottom left.
    pub field: &'a Field,
    /// The samples' records, where the field has them.
    pub records: Option<&'a Stored>,
    /// The measured range written into each node that takes one.
    pub ranges: &'a BTreeMap<NodeId, [f64; 2]>,
    /// The read side's `horizon_steps`, a step index's high end.
    pub horizon_steps: u32,
    /// How many samples a bar is drawn from, at equal steps over its domain; at least 2.
    pub bar_samples: usize,
}

/// A key, and each sample's class in it where its shares are counted: `None` for a sample drawn the canvas background,
/// and a class past the key's entries counted in the total and in no entry. A key whose shares are not counted keeps
/// its own.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    key: LegendKey,
    classes: Option<Vec<Option<u8>>>,
}

impl From<LegendKey> for Pending {
    fn from(key: LegendKey) -> Pending {
        Pending { key, classes: None }
    }
}

/// A stain's keys over a field, each sample classed: the legend of any view of it, by [`Classified::legend`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Classified {
    keys: Vec<Pending>,
}

impl Classified {
    /// The legend with sample `i` drawn on `weights[i]` figure pixels.
    pub fn legend(&self, weights: &[u64]) -> Legend {
        let keys = self
            .keys
            .iter()
            .map(|p| {
                let mut key = p.key.clone();
                if let (Some(classes), LegendKey::Categorical { entries, .. }) =
                    (&p.classes, &mut key)
                {
                    let mut counts = vec![0u64; entries.len()];
                    let mut total = 0u64;
                    for (class, &w) in classes.iter().zip(weights) {
                        let Some(k) = class else { continue };
                        total += w;
                        if let Some(c) = counts.get_mut(usize::from(*k)) {
                            *c += w;
                        }
                    }
                    for (e, c) in entries.iter_mut().zip(counts) {
                        e.share = share(c, total);
                    }
                }
                key
            })
            .collect();
        Legend { keys }
    }
}

/// `count` of `total` in percent; undefined, NaN, where `total` is 0 (§G6: drawn "—", never 0).
pub fn share(count: u64, total: u64) -> f64 {
    if total == 0 {
        f64::NAN
    } else {
        100.0 * count as f64 / total as f64
    }
}

/// The legend of `frame`'s stain with sample `i` drawn on `weights[i]` pixels: [`classify`], then
/// [`Classified::legend`].
pub fn legend(frame: &Frame, weights: &[u64]) -> Legend {
    classify(frame).legend(weights)
}

/// `frame`'s stain's keys, one per dimension, the colour's first, then the lightness's, then a ramp's styles, each
/// sample classed in each key whose shares are counted.
pub fn classify(frame: &Frame) -> Classified {
    let mut keys = Vec::new();
    let Some(out) = frame.graph.nodes().find(|n| n.kind == NodeKind::Out) else {
        return Classified { keys };
    };
    let mut at = feeder(frame.graph, out.id, 0);
    // A ramp's styles over the combiner's colour: its own field and curve.
    let mut styles = None;
    if let Some(post) = at.filter(|n| named(n, render::registry::FIELD_STYLES)) {
        styles = Some(post);
        at = feeder(frame.graph, post.id, 0);
    }
    // Masked, the samples with no energy keep the class colour's own lightness: the keys are the masked combiner's.
    if let Some(mask) = at.filter(|n| {
        named(n, render::registry::MASK)
            && feeder(frame.graph, n.id, 2)
                .is_some_and(|m| named(m, render::registry::CHAZY_HAS_ENERGY))
    }) {
        at = feeder(frame.graph, mask.id, 0);
    }
    if let Some(time) = at.and_then(|n| time_keys(frame, n)) {
        return Classified { keys: time };
    }
    let Some(colour) = at else {
        return Classified { keys };
    };
    if let Some(values) = echo_keys(frame, colour) {
        return Classified { keys: values };
    }
    let (colour, lightness) = if named(colour, render::registry::REPLACE_L) {
        (
            feeder(frame.graph, colour.id, 0),
            Some((colour, feeder(frame.graph, colour.id, 1))),
        )
    } else {
        (Some(colour), None)
    };
    if let Some(c) = colour {
        if matches!(&c.occupant, Occupant::Named(o) if chart_position::is_colour(o)) {
            keys.extend(chart_position_keys(frame, c));
        } else {
            keys.extend(colour_key(frame, c));
        }
    }
    if let Some((combiner, Some(value))) = lightness {
        keys.extend(lightness_key(frame, combiner, value).map(Pending::from));
    }
    // A colour ramp draws its own styles; a lightness leaves them to its post.
    let styled = styles.or(colour.filter(|c| named(c, render::registry::FIELD_RAMP)));
    if let Some(n) = styled {
        keys.extend(styles_key(frame, n));
    }
    Classified { keys }
}

/// The uniform echo's keys where `n` is its view and the records hold their march's uniforms: the march's values, then
/// the read side's as sent. What the device received of the read side's is the picture's alone.
fn echo_keys(frame: &Frame, n: &Node) -> Option<Vec<Pending>> {
    if !named(n, render::registry::UNIFORM_ECHO) {
        return None;
    }
    let stored = frame.records?;
    let echo = stored.echo.as_ref()?;
    let entry = |label: &str, sent: String, received: String| LegendValue {
        label: label.to_owned(),
        differs: sent != received,
        value: if sent == received {
            sent
        } else {
            format!("{sent} ≠ {received}")
        },
    };
    let mut march: Vec<LegendValue> = MARCH
        .iter()
        .zip(echo.sent.march.iter().zip(&echo.received.march))
        .map(|(s, (&a, &b))| LegendValue {
            differs: a != b,
            ..entry(s.name, s.value(a), s.value(b))
        })
        .collect();
    let all = echo.sent.thresholds.len().to_string();
    march.push(entry(
        "N_sub thresholds",
        all,
        echo.thresholds_agreeing().to_string(),
    ));
    let r = &stored.read;
    // A stored record is read with no ensemble (`Record::read`).
    let read = [
        r.dt_macro.to_bits(),
        r.delta_0.to_bits(),
        r.n_renorm,
        r.horizon_steps,
        r.delta_sync.to_bits(),
        0,
    ];
    let read = READ.iter().zip(read).map(|(s, x)| {
        let value = s.value(x);
        entry(s.name, value.clone(), value)
    });
    let key = |title: &str, entries| {
        Pending::from(LegendKey::Values {
            title: title.to_owned(),
            entries,
        })
    };
    Some(vec![key("march", march), key("read side", read.collect())])
}

/// The keys of a Chazy time stain whose last node is `mask`: "when it was decided", its classes, then the bar of their
/// times; "what just changed", its classes dimmed as the picture has them, then the mark.
fn time_keys(frame: &Frame, mask: &Node) -> Option<Vec<Pending>> {
    use render::registry as r;
    let g = frame.graph;
    let by = feeder(g, mask.id, 2).filter(|_| named(mask, r::MASK))?;
    if named(by, r::CHAZY_IS_DECIDED) {
        let lit = feeder(g, mask.id, 0).filter(|n| named(n, r::REPLACE_L))?;
        let class = colour_key(frame, feeder(g, lit.id, 0)?)?;
        let time = lightness_key(frame, lit, feeder(g, lit.id, 1)?)?;
        let never = feeder(g, mask.id, 1).and_then(|n| feeder(g, n.id, 0))?;
        // The shares are left out: the app's records hold no time, so it cannot count the undecided.
        let styles = LegendKey::Categorical {
            title: "undecided".to_owned(),
            entries: vec![
                flat(
                    "not by the end of the run",
                    srgb8(colour_param(g, never, "grey", [0.0; 3])),
                ),
                LegendEntry {
                    swatch: SwatchStyle::NotYet,
                    ..flat(NOT_MEASURED, [0; 3])
                },
            ],
        };
        return Some(vec![class, Pending::from(time), Pending::from(styles)]);
    }
    if named(by, r::CHAZY_IS_MARKED) {
        let dimmed = feeder(g, mask.id, 1).filter(|n| named(n, r::MULTIPLY))?;
        let dim = one(g, feeder(g, dimmed.id, 1)?, "value", 1.0);
        let mut class = colour_key(frame, feeder(g, dimmed.id, 0)?)?;
        if let LegendKey::Categorical { entries, .. } = &mut class.key {
            for e in entries {
                if let SwatchStyle::Flat(c) = &mut e.swatch {
                    *c = srgb8(present::srgb8(*c).map(|x| x * dim));
                }
            }
        }
        let mark = feeder(g, mask.id, 0)?;
        let marks = LegendKey::Categorical {
            title: "since the previous playhead".to_owned(),
            entries: vec![
                flat("changed", srgb8(colour_param(g, mark, "mark", [1.0; 3]))),
                LegendEntry {
                    swatch: SwatchStyle::NotYet,
                    ..flat("no previous playhead", [0; 3])
                },
            ],
        };
        return Some(vec![class, Pending::from(marks)]);
    }
    None
}

/// An entry of one flat swatch, its share not counted.
fn flat(label: &str, swatch: [u8; 3]) -> LegendEntry {
    LegendEntry {
        label: label.to_owned(),
        swatch: SwatchStyle::Flat(swatch),
        share: f64::NAN,
        count: None,
    }
}

/// The node feeding in-port `port` of `to`.
fn feeder(g: &StainGraph, to: NodeId, port: u32) -> Option<&Node> {
    g.wires()
        .into_iter()
        .find(|w| w.to == to && w.port == port)
        .and_then(|w| g.node(w.from))
}

/// Whether `n` holds the shipped source `name`.
fn named(n: &Node, name: &str) -> bool {
    matches!(&n.occupant, Occupant::Named(o) if o == name)
}

/// Node `n`'s param `name` as the shader reads it: its own value, else its source's declared default.
pub(crate) fn param(g: &StainGraph, n: &Node, name: &str) -> Option<Vec<f64>> {
    n.params.get(name).cloned().or_else(|| {
        g.uniforms(n.id)
            .ok()?
            .into_iter()
            .find(|u| u.name == name)
            .map(|u| u.default)
    })
}

/// Node `n`'s scalar param `name`, or `or`.
pub(crate) fn one(g: &StainGraph, n: &Node, name: &str, or: f64) -> f64 {
    param(g, n, name)
        .and_then(|v| v.first().copied())
        .unwrap_or(or)
}

/// The 8-bit sRGB code of a linear colour, as the shader's output is stored.
fn srgb8(c: Rgb) -> [u8; 3] {
    c.map(outcome::encode8)
}

/// A colour param of `n` holding a linear RGB colour, as 8-bit sRGB; `or` where it holds none.
fn colour_param(g: &StainGraph, n: &Node, name: &str, or: Rgb) -> Rgb {
    match param(g, n, name).as_deref() {
        Some(&[r, g, b]) => [r, g, b],
        _ => or,
    }
}

/// The key of the colour node `n`.
fn colour_key(frame: &Frame, n: &Node) -> Option<Pending> {
    if named(n, outcome::name()) {
        return Some(outcome_key(frame, n));
    }
    for field in [&chazy::FINAL, &chazy::STATUS, &chazy::STRUCTURE_SHOWN] {
        let stain = chazy::shipped(field);
        if named(n, &stain.name) {
            return Some(chazy_key(frame, n, stain));
        }
    }
    if named(n, render::registry::FIELD_RAMP) {
        return ramp_key(frame, n).map(Pending::from);
    }
    let d = describe_node(n).ok()?;
    let key = out_key(&d.name, &d.out).unwrap_or(LegendKey::Number {
        title: d.name,
        range: String::new(),
        unit: None,
        not_set: None,
    });
    Some(key.into())
}

/// Chart position's colour node's keys, each colour through the node's CPU twin (`render::chart_position`), never a
/// copy: the slot drawn over the target chart (state map SM9), the block the hovered system is marked on; the base, a
/// bar along a 1D Gradient's axis or a line naming the base (the Torus with its period, the slot's `torus_period`);
/// then the results drawn in their own colours.
fn chart_position_keys(frame: &Frame, n: &Node) -> Vec<Pending> {
    use chart_position::slot::{self, Base, Gradient, Point, Quotient as Q};
    use chart_position::{Quotient, Resolved, Status, Target};
    let g = frame.graph;
    let params = slot::NodeParams::from_values(&|name: &str| param(g, n, name));
    let title = describe_node(n).map_or_else(|_| "Chart position".to_owned(), |d| d.name);
    let ended = colour_param(g, n, "ended", [0.0; 3]).map(|x| x as f32);
    let window = chart_position::Settings::default().window;
    let drawn = |status: Status, quotient: Quotient| {
        let f = [0.0, 0.0, 0.0, chart_position::code(status, quotient)];
        chart_position::result_colour_with(f, &params, &window, [0.0; 3], ended)
            .map(|c| srgb8(c.map(f64::from)))
    };
    let results = [
        (Status::LeftNone, "left the chart, no value"),
        (Status::PastEdgeNone, "past the edge, no value"),
        (Status::Undetermined, "undetermined"),
        (Status::Ended, "after its end"),
    ]
    .into_iter()
    .filter_map(|(status, label)| {
        Some(LegendEntry {
            label: label.to_owned(),
            swatch: SwatchStyle::Flat(drawn(status, Quotient::Plane)?),
            // The plan is unclear here; chose no share for a result, drawn "—", because the result is the projection's,
            // computed on the device from the live state, which no record holds.
            share: f64::NAN,
            count: None,
        })
    })
    .collect();
    let results = Pending::from(LegendKey::Categorical {
        title: format!("{title} · results"),
        entries: results,
    });
    let source = feeder(g, n.id, 0);
    let read = |name: &str, or: f64| source.map_or(or, |s| one(g, s, name, or)) as u32;
    let q = match chart_position::resolve(
        read("target", f64::from(chart_position::TARGET_VIEW)),
        read("view", 0.0),
    ) {
        Resolved::Sphere => Q::Sphere,
        Resolved::Chart(Target::MassSimplex) => Q::Simplex,
        Resolved::Chart(_) => Q::Plane,
        Resolved::None => return vec![results],
    };
    // The slot over the target chart, in the frame and window the node draws in, so the block and the figure are the
    // one map and the ring sits on its pixel's own colour.
    let view = chart_position::effective(
        if read("frame", 0.0) == chart_position::Frame::View as u32 {
            chart_position::Frame::View
        } else {
            chart_position::Frame::Chart
        },
        read("target", f64::from(chart_position::TARGET_VIEW)),
    ) == chart_position::Frame::View;
    let window = node_window(g, n);
    let shape = chart_position::legend::Shape::of(match q {
        Q::Sphere => Quotient::Sphere,
        Q::Simplex => Quotient::Simplex,
        _ => Quotient::Plane,
    });
    let chart = Pending::from(LegendKey::Chart {
        title: format!("{title} · on the target chart"),
        picture: chart_position::legend::picture(
            shape,
            &params,
            &window,
            view,
            chart_position::legend::WIDTH,
        ),
        mark: None,
    });
    let at = |p: Point| params.slot(q).colour(&p).ok().map(|c| srgb8(c.linear()));
    let samples = frame.bar_samples.max(2);
    let t = |k: usize| k as f64 / (samples - 1) as f64;
    let bar = |axis: &str, lo: f64, hi: f64, notes: [&str; 2], p: &dyn Fn(f64) -> Point| {
        let samples: Option<Vec<[u8; 3]>> = (0..samples).map(|k| at(p(t(k)))).collect();
        Some(LegendKey::Ramp {
            title: format!("{title} · {axis}"),
            lo,
            hi,
            lo_note: notes[0].to_owned(),
            hi_note: notes[1].to_owned(),
            samples: samples?,
        })
    };
    let slot = params.slot(q);
    let plane = |s: [f64; 2]| Point::Plane { u: s, s };
    let sphere = |theta: f64, phi: f64| {
        Point::Sphere([
            libm::sin(phi) * libm::cos(theta),
            libm::sin(phi) * libm::sin(theta),
            libm::cos(phi),
        ])
    };
    let tau = std::f64::consts::TAU;
    let base = match (&slot.base, q) {
        (
            Base::Gradient {
                kind: Gradient::First,
                ..
            },
            Q::Plane,
        ) => bar("along x", -1.0, 1.0, ["s_x = −1", "s_x = 1"], &|t| {
            plane([2.0 * t - 1.0, 0.0])
        }),
        (
            Base::Gradient {
                kind: Gradient::Second,
                ..
            },
            Q::Plane,
        ) => bar("along y", -1.0, 1.0, ["s_y = −1", "s_y = 1"], &|t| {
            plane([0.0, 2.0 * t - 1.0])
        }),
        (
            Base::Gradient {
                kind: Gradient::Radial,
                ..
            },
            Q::Plane,
        ) => bar(
            "out from the centre",
            0.0,
            std::f64::consts::SQRT_2,
            ["|s| = 0", "|s| = √2"],
            &|t| plane([t, t]),
        ),
        (
            Base::Gradient {
                kind: Gradient::First,
                ..
            },
            Q::Sphere,
        ) => bar("longitude", 0.0, 360.0, ["0°", "360°"], &|t| {
            sphere(tau * t, tau / 4.0)
        }),
        (
            Base::Gradient {
                kind: Gradient::Second,
                ..
            },
            Q::Sphere,
        ) => bar(
            "pole to pole",
            0.0,
            180.0,
            ["n̂₃ = 1", "n̂₃ = −1"],
            &|t| sphere(0.0, tau / 2.0 * t),
        ),
        (
            Base::Gradient {
                kind: Gradient::First,
                ..
            },
            Q::Simplex,
        ) => bar("m₂", 0.0, 1.0, ["m₂ = 0", "m₂ = 1"], &|t| {
            Point::Simplex([1.0 - t, t, 0.0])
        }),
        (
            Base::Gradient {
                kind: Gradient::Second,
                ..
            },
            Q::Simplex,
        ) => bar("m₃", 0.0, 1.0, ["m₃ = 0", "m₃ = 1"], &|t| {
            Point::Simplex([1.0 - t, 0.0, t])
        }),
        (
            Base::Gradient {
                kind: Gradient::Torus,
                repeats,
            },
            _,
        ) => {
            let p = slot::torus_period(q, &slot.geometry, *repeats).unwrap_or([f64::NAN; 2]);
            Some(LegendKey::Number {
                title: format!("{title} · Torus"),
                range: format!("period {} × {} chart units", p[0], p[1]),
                unit: None,
                not_set: None,
            })
        }
        (b, _) => {
            let named = match b {
                Base::Gradient { .. } => "one-to-one".to_owned(),
                Base::SphereSites(_) => "Site blend".to_owned(),
                Base::FlatSites(fs) => format!("Site blend, {} across", fs.n),
                Base::Palette(p) => {
                    use slot::Tiling as T;
                    let tiling = match p.tiling {
                        T::Square => "square",
                        T::Hexagons => "hexagons",
                        T::Triangles => "triangles",
                        T::Brick => "brick",
                        T::StripesX => "stripes along x",
                        T::StripesY => "stripes along y",
                        T::LatLon => "latitude × longitude",
                        T::Fibonacci => "Fibonacci cells",
                    };
                    format!("Palette, {tiling}, {} across", p.n)
                }
            };
            Some(LegendKey::Number {
                title: format!("{title} · {named}"),
                range: match q {
                    Q::Sphere => "the shape sphere's n̂".to_owned(),
                    Q::Simplex => "the masses (m₁, m₂, m₃)".to_owned(),
                    _ => "the chart's point (s_x, s_y)".to_owned(),
                },
                unit: None,
                not_set: None,
            })
        }
    };
    std::iter::once(chart)
        .chain(base.map(Pending::from))
        .chain([results])
        .collect()
}

/// The View frame's window the host wrote on Chart position's colour node `n` (centre, then signed half-widths), or
/// the chart's own square where none is written.
pub fn node_window(g: &StainGraph, n: &Node) -> chart_position::Window {
    match param(g, n, "window").as_deref() {
        Some(&[cx, cy, hx, hy]) => chart_position::Window {
            centre: [cx as f32, cy as f32],
            half: [hx as f32, hy as f32],
        },
        _ => chart_position::Settings::default().window,
    }
}

/// The outcome palette's key: the nine classes in the set the node shows, each its swatch as the node holds it,
/// through the class mask, each sample its class ([`crate::field::Outcome::class`]).
fn outcome_key(frame: &Frame, n: &Node) -> Pending {
    let p = outcome::shipped();
    let set = (one(frame.graph, n, p.set_param, 0.0) as usize).min(p.sets.len() - 1);
    let mask = one(frame.graph, n, palette::MASK_PARAM, f64::from(palette::ALL)) as u32;
    let classes = frame
        .field
        .outcomes
        .iter()
        .map(|o| o.class().and_then(|k| u8::try_from(k).ok()))
        .collect();
    let entries = p.sets[set]
        .1
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let declared = present::srgb8(s.srgb8);
            let held = colour_param(frame.graph, n, s.param, declared);
            LegendEntry {
                label: s.label.to_owned(),
                swatch: SwatchStyle::Flat(srgb8(palette::filter(held, k as u32, mask))),
                share: f64::NAN,
                count: None,
            }
        })
        .collect();
    Pending {
        key: LegendKey::Categorical {
            title: OUTCOME.to_owned(),
            entries,
        },
        classes: Some(classes),
    }
}

/// A Chazy stain's key: its classes in the set the node shows, each its swatch as the node holds it, through the class
/// mask, and each sample its class as [`chazy::Field::shown`] gives it. A field with samples not measured gains
/// the style they are drawn in.
fn chazy_key(frame: &Frame, n: &Node, stain: &chazy::Stain) -> Pending {
    let set = (one(frame.graph, n, &stain.set_param, 0.0) as usize).min(stain.sets.len() - 1);
    let mask = one(frame.graph, n, palette::MASK_PARAM, f64::from(palette::ALL)) as u32;
    let mut entries: Vec<LegendEntry> = stain
        .field
        .classes
        .iter()
        .map(|c| {
            let s = stain.swatch(set, c.code);
            let held = colour_param(frame.graph, n, &s.param, s.linear);
            LegendEntry {
                label: c.label.to_owned(),
                swatch: SwatchStyle::Flat(srgb8(palette::filter(held, c.code, mask))),
                share: f64::NAN,
                count: None,
            }
        })
        .collect();
    // The shares are the field's own only where its source feeds the node: any other input is the graph's to evaluate.
    let own = feeder(frame.graph, n.id, 0).is_some_and(|f| named(f, stain.field.name));
    let past = entries.len();
    let classes: Option<Vec<Option<u8>>> = own.then(|| {
        let shown = |state: u32, read: Option<render::chazy_lane::Chazy>| {
            let code = read.map(|c| match stain.field.name {
                name if name == chazy::FINAL.name => c.final_motion,
                name if name == chazy::STATUS.name => c.status,
                _ => c.structure,
            });
            let sample = chazy::Sample {
                state: State::from_code(state).unwrap_or(State::Reserved7),
                input: code.map_or(f64::NAN, f64::from),
                forbidden: false,
                measured: read.is_some(),
                frag_xy: [0.0; 2],
            };
            match stain.field.shown(&sample) {
                chazy::Shown::Background => None,
                chazy::Shown::Class(k) => u8::try_from(k).ok(),
                chazy::Shown::NotMeasured => u8::try_from(past).ok(),
                chazy::Shown::Invalid => u8::try_from(past + 1).ok(),
            }
        };
        match frame.records {
            Some(stored) => stored
                .records
                .iter()
                .map(|r| shown(sd_state(r.sim.packed_a), crate::field::chazy::measured(r)))
                .collect(),
            None => frame
                .field
                .outcomes
                .iter()
                .map(|o| shown(o.state, None))
                .collect(),
        }
    });
    let unmeasured = |c: &Vec<Option<u8>>| c.contains(&u8::try_from(past).ok());
    if own && (frame.records.is_none() || classes.as_ref().is_some_and(unmeasured)) {
        entries.push(LegendEntry {
            label: NOT_MEASURED.to_owned(),
            swatch: SwatchStyle::NotYet,
            share: f64::NAN,
            count: None,
        });
    }
    Pending {
        key: LegendKey::Categorical {
            title: describe_node(n).map_or_else(|_| stain.name.clone(), |d| d.name),
            entries,
        },
        classes,
    }
}

/// The field a field ramp node `n` reads, by its `field` param's index into the fields its uniform chooses among.
fn ramp_field(g: &StainGraph, n: &Node) -> Option<&'static str> {
    let u = g
        .uniforms(n.id)
        .ok()?
        .into_iter()
        .find(|u| u.name == "field")?;
    let names = u.field_names().ok()?;
    let i = param(g, n, "field")?.first().copied()? as usize;
    scalar_field(names.get(i)?).map(|f| f.field)
}

/// The scalar field `name` as a field ramp reads it, kept: reading it validates the ledger.
fn scalar_field(name: &str) -> Option<ScalarField> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock, PoisonError};
    static KEPT: OnceLock<Mutex<HashMap<String, Option<ScalarField>>>> = OnceLock::new();
    let mut kept = KEPT
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    kept.entry(name.to_owned())
        .or_insert_with(|| ScalarField::payload(name).ok())
        .clone()
}

/// The field ramp node `n` is, as its params make it: its field, curve and polarity, placing a value as a lightness. A
/// colour ramp's colour is [`ramp_colour`]'s.
fn field_ramp(g: &StainGraph, n: &Node) -> Option<FieldRamp> {
    let field = scalar_field(ramp_field(g, n)?)?;
    let range = param(g, n, "range").unwrap_or_else(|| vec![0.0, 1.0]);
    let compaction = Compaction::from_values(
        one(g, n, "curve", 0.0) as usize,
        [
            one(g, n, "low_end", 1.0) as usize,
            one(g, n, "high_end", 1.0) as usize,
        ],
        one(g, n, "symmetric", 0.0) != 0.0,
        [
            range.first().copied().unwrap_or(0.0),
            range.get(1).copied().unwrap_or(1.0),
        ],
        one(g, n, "scale", 1.0),
    )
    .ok()?;
    let polarity = if one(g, n, "polarity", 0.0) != 0.0 {
        Polarity::Low
    } else {
        Polarity::High
    };
    Some(FieldRamp::new(field, compaction, Map::Lightness).with_polarity(polarity))
}

/// The run-time values node `n` is drawn with: its measured range, else the header's, and the horizon.
fn reads(frame: &Frame, n: &Node) -> Reads {
    Reads {
        u_range: frame
            .ranges
            .get(&n.id)
            .copied()
            .unwrap_or(Reads::HEADER.u_range),
        horizon_steps: frame.horizon_steps,
    }
}

/// The domain a ramp's bar spans: a `lin` curve's ends as the draw places them; a cyclic curve's one period; the other
/// curves' measured range where the node has one.
// The plan is unclear here (the bar of a curve with no range); chose the measured range for `log`, `diverging` and
// `flag`, else `[0, scale]`, because those curves place every finite value and a bar needs two ends.
fn domain(ramp: &FieldRamp, reads: Reads) -> [f64; 2] {
    match ramp.compaction {
        Compaction::Lin { lo, hi } => [lo, hi],
        Compaction::LinRead { lo, hi, symmetric } => {
            if symmetric {
                let m =
                    ledger::gen::numeric::half_width(lo, hi, reads.u_range, reads.horizon_steps);
                [-m, m]
            } else {
                [
                    lo.at(reads.u_range[0], reads.horizon_steps),
                    hi.at(reads.u_range[1], reads.horizon_steps),
                ]
            }
        }
        Compaction::Cyclic { period } => [0.0, period],
        Compaction::Log { eps } => [0.0, reads.u_range[1].max(eps)],
        Compaction::Diverging { x0 } => {
            let m = reads.u_range[0].abs().max(reads.u_range[1].abs()).max(x0);
            [-m, m]
        }
        Compaction::Flag => [0.0, 1.0],
    }
}

/// The values a bar over `[lo, hi]` is drawn at, each placed by the ramp: `t`, the compacted value with its polarity.
fn placed(ramp: &FieldRamp, [lo, hi]: [f64; 2], reads: Reads, n: usize) -> Vec<f64> {
    let n = n.max(2);
    (0..n)
        .map(|i| {
            let x = lo + (hi - lo) * i as f64 / (n - 1) as f64;
            ramp.polarity.apply(ramp.compaction.place_at(x, reads))
        })
        .collect()
}

/// The colour field ramp node `n` draws at the placed value `t`: its `ramp` param's lookup table, or its own `colours`
/// gradient, the last of [`field_ramp::RAMPS`].
fn ramp_colour(g: &StainGraph, n: &Node, t: f64) -> Option<Rgb> {
    const LUTS: [Lut; 5] = [
        Lut::Viridis,
        Lut::Magma,
        Lut::Twilight,
        Lut::Coolwarm,
        Lut::Grey,
    ];
    let k = one(g, n, "ramp", 4.0) as usize;
    match LUTS.get(k) {
        Some(lut) if lut.name() == field_ramp::RAMPS[k] => Some(lut.colour(t)),
        Some(_) => None,
        None => render::assemble::params::gradient_at(&param(g, n, "colours")?, t as f32)
            .map(|c| c.map(f64::from)),
    }
}

/// A colour field ramp's bar: its ramp's colour at each placed value.
fn ramp_key(frame: &Frame, n: &Node) -> Option<LegendKey> {
    let ramp = field_ramp(frame.graph, n)?;
    let reads = reads(frame, n);
    let [lo, hi] = domain(&ramp, reads);
    let samples = placed(&ramp, [lo, hi], reads, frame.bar_samples)
        .into_iter()
        .map(|t| ramp_colour(frame.graph, n, t).map(srgb8))
        .collect::<Option<Vec<_>>>()?;
    Some(LegendKey::Ramp {
        title: ramp.field.field.to_owned(),
        lo,
        hi,
        lo_note: String::new(),
        hi_note: String::new(),
        samples,
    })
}

/// The bar of the lightness `value` feeds Replace-L `combiner` with: the lightness at each placed value pushed through
/// the combiner over a neutral grey, so the bar is the lightness the picture takes, its ends marked dark or light.
fn lightness_key(frame: &Frame, combiner: &Node, value: &Node) -> Option<LegendKey> {
    let range = LRange {
        l_min: one(frame.graph, combiner, "l_min", LRange::DEFAULT.l_min),
        l_max: one(frame.graph, combiner, "l_max", LRange::DEFAULT.l_max),
    };
    let grey = present::ramp_grey(0.5);
    let bar = |ts: &[f64]| -> Vec<[u8; 3]> {
        ts.iter()
            .map(|&t| srgb8(combine::replace_l(range, grey, t).map(|c| c.clamp(0.0, 1.0))))
            .collect()
    };
    if named(value, render::registry::CHAZY_ENERGY) {
        let n = frame.bar_samples.max(2);
        let ts: Vec<f64> = (0..n).map(|i| i as f64 / (n - 1) as f64).collect();
        return Some(LegendKey::Ramp {
            title: "lightness · q/(1 + q), q = K/|U|, parabolic at 0.5".to_owned(),
            lo: 0.0,
            hi: 1.0,
            lo_note: "bound".to_owned(),
            hi_note: "unbound".to_owned(),
            samples: bar(&ts),
        });
    }
    if named(value, render::registry::CHAZY_DECIDED_LIGHTNESS) {
        let [pale, dark] = ["t_pale", "t_dark"].map(|p| one(frame.graph, value, p, f64::NAN));
        // Even in log time, as the lightness is, so the bar's ends are logs.
        let n = frame.bar_samples.max(2);
        let ts: Vec<f64> = (0..n).map(|i| 1.0 - i as f64 / (n - 1) as f64).collect();
        return Some(LegendKey::Ramp {
            title: "lightness · log₁₀ of the time decided".to_owned(),
            lo: libm::log10(pale),
            hi: libm::log10(dark),
            lo_note: "early".to_owned(),
            hi_note: "late".to_owned(),
            samples: bar(&ts),
        });
    }
    if !named(value, render::registry::VALUE_RAMP) {
        let d = describe_node(value).ok()?;
        return out_key(&format!("lightness · {}", d.name), &d.out);
    }
    let ramp = field_ramp(frame.graph, value)?;
    let reads = reads(frame, value);
    let [lo, hi] = domain(&ramp, reads);
    let ts = placed(&ramp, [lo, hi], reads, frame.bar_samples);
    let end = |t: f64, other: f64| if t < other { "dark" } else { "light" }.to_owned();
    let (first, last) = (ts[0], ts[ts.len() - 1]);
    Some(LegendKey::Ramp {
        title: format!("lightness · {}", ramp.field.field),
        lo,
        hi,
        lo_note: end(first, last),
        hi_note: end(last, first),
        samples: bar(&ts),
    })
}

/// The read side's validity of `lane` for `s`: its `<lane>_valid` member where it holds one, else true.
fn gate(s: &SimState, lane: &str) -> bool {
    scalar(s, &format!("{lane}_valid")).is_none_or(|v| v != 0.0)
}

/// A field ramp's styles, the samples it does not place: the "not yet" style at the field's unset value and its invalid
/// treatment, each with its share of the pixels drawn; a placed sample counts in the total. A field with no records has
/// no shares.
fn styles_key(frame: &Frame, n: &Node) -> Option<Pending> {
    let ramp = field_ramp(frame.graph, n)?;
    let reads = reads(frame, n);
    let invalid = if one(frame.graph, n, "INVALID_OVERRIDE", 0.0) != 0.0 {
        colour_param(
            frame.graph,
            n,
            "INVALID_COLOUR",
            field_ramp::override_default(),
        )
    } else {
        present::present_invalid()
    };
    let classes = frame.records.map(|stored| {
        stored
            .records
            .iter()
            .map(|r| {
                let s = r.read(&stored.read);
                let x = scalar(&s, ramp.field.field).unwrap_or(f32::NAN);
                match ramp.shown_in(x, gate(&s, ramp.field.lane), reads, false, s.state) {
                    Shown::Blank => None,
                    Shown::NotYet => Some(0),
                    Shown::Invalid => Some(1),
                    Shown::Ramp(_) => Some(2),
                }
            })
            .collect()
    });
    let entry = |label: &str, swatch| LegendEntry {
        label: label.to_owned(),
        swatch,
        share: f64::NAN,
        count: None,
    };
    Some(Pending {
        key: LegendKey::Categorical {
            title: format!("{} · styles", ramp.field.field),
            entries: vec![
                entry(NOT_YET, SwatchStyle::NotYet),
                entry(NO_VALUE, SwatchStyle::Flat(srgb8(invalid))),
            ],
        },
        classes,
    })
}
