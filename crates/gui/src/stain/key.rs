//! A stain's colour strip: the colours its graph paints, in the few points beside its name. A palette's swatches, a
//! ramp's gradient, a wheel's hues, darkened from top to bottom where a value darkens the colour. Read off the graph
//! with the settings it holds, so an edited stain's strip follows its edits, and off any shader the same way: what it
//! declares, its settings, then what its code calls.

use std::cell::RefCell;

use eframe::egui::Color32;
use engine::contract::render_state::{Node, NodeId, NodeKind, StainGraph};
use engine::contract::stain::assembled::node_source;
use engine::contract::stain::describe::{describe_node, Control, Description};
use engine::contract::stain::graph::PortType;
use engine::render::assemble::params::gradient_at;
use engine::render::colour::map_modes;
use engine::render::colour::site_blend::{blend, Kernel, Space};

use super::controls;
use super::picture::{self, Picture};

/// The strip of the stain `g`; none where nothing that says its colours feeds the output.
pub fn of(g: &StainGraph) -> Option<Picture> {
    let out = g.nodes().find(|n| n.kind == NodeKind::Out)?.id;
    let first = g.wires().into_iter().find(|w| w.to == out)?.from;
    walk(g, first, g.nodes().count())
}

/// [`of`], kept for the stains listed, which are asked for every frame.
pub fn kept(g: &StainGraph) -> Option<Picture> {
    type Kept = Vec<(StainGraph, Option<Picture>)>;
    thread_local! {
        static KEPT: RefCell<Kept> = const { RefCell::new(Vec::new()) };
    }
    KEPT.with_borrow_mut(|kept| {
        if let Some((_, p)) = kept.iter().find(|(of, _)| of == g) {
            return p.clone();
        }
        if kept.len() >= KEEP {
            kept.remove(0);
        }
        kept.push((g.clone(), of(g)));
        kept.last().and_then(|(_, p)| p.clone())
    })
}

/// How many strips are kept: every stain of yours and the one on the canvas, with room for a drag's last few.
const KEEP: usize = 2 * super::your_stains::MAX;

/// The strip of what node `id` gives, at most `left` nodes up.
fn walk(g: &StainGraph, id: NodeId, left: usize) -> Option<Picture> {
    let n = g.node(id)?;
    let gives = |id| Some(g.ports_of(id).ok()?.outputs.first()?.ty);
    let left = left.checked_sub(1)?;
    let into: Vec<(NodeId, PortType)> = g
        .wires()
        .iter()
        .filter(|w| w.to == id)
        .filter_map(|w| Some((w.from, gives(w.from)?)))
        .collect();
    let mut colours = into
        .iter()
        .filter(|(_, ty)| *ty == PortType::Vec3)
        .peekable();
    if colours.peek().is_some() {
        // The first that paints a field: a mask's mark, one flat colour, says nothing of the rest.
        let of = colours.find_map(|(from, _)| walk(g, *from, left))?;
        let darkened = into.iter().any(|(_, ty)| *ty == PortType::F32);
        return Some(match of {
            Picture::Fade(_) => of,
            of if darkened => Picture::Fade(Box::new(of)),
            of => of,
        });
    }
    match gives(id)? {
        PortType::Vec3 => painted(n).or_else(|| {
            // A colour made of numbers alone takes any hue at any lightness.
            let numbers = into.iter().any(|(_, ty)| *ty == PortType::F32);
            numbers.then(|| Picture::Fade(Box::new(picture::hues())))
        }),
        PortType::F32 => Some(picture::greys()),
        PortType::Field => None,
    }
}

fn is_painted(p: &Picture) -> bool {
    matches!(p, Picture::Steps(_) | Picture::Gradient(_))
}

/// The colours node `n` paints a field in, by its settings.
fn painted(n: &Node) -> Option<Picture> {
    let d = describe_node(n).ok()?;
    let low_is_bright = chosen(&d).any(|o| o == "low is bright");
    let p = sites(&d)
        .or_else(|| listed(&d))
        .or_else(|| {
            let named = chosen(&d).filter_map(picture::named);
            named.into_iter().find(is_painted)
        })
        .or_else(|| shown_classes(&d))
        .or_else(|| picture::of(&d).filter(is_painted))
        .or_else(|| {
            let source = node_source(n.kind, &n.occupant).ok()??;
            calls(&source)
        })?;
    Some(match p {
        Picture::Gradient(c) if low_is_bright => Picture::Gradient(c.into_iter().rev().collect()),
        p => p,
    })
}

/// The option each choice of `d` is on.
fn chosen(d: &Description) -> impl Iterator<Item = &str> {
    d.controls.iter().filter_map(|c| match &c.control {
        Control::Choice(names) => names.get(*c.value.first()? as usize).map(String::as_str),
        _ => None,
    })
}

fn value<'a>(d: &'a Description, uniform: &str) -> Option<&'a [f64]> {
    let c = d.controls.iter().find(|c| c.uniform == uniform)?;
    Some(&c.value)
}

fn threes(v: &[f64]) -> Vec<[f64; 3]> {
    v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

/// A blend of colours by nearness to sites, once around the equator.
fn sites(d: &Description) -> Option<Picture> {
    const N: usize = 24;
    let (sites, colours) = (threes(value(d, "sites")?), threes(value(d, "colours")?));
    let kernel = match chosen(d).any(|o| o == "nearest") {
        true => Kernel::Nearest,
        false => Kernel::Vmf {
            kappa: *value(d, "sharpness")?.first()?,
        },
    };
    let at = |i: usize| {
        let (y, x) = libm::sincos(std::f64::consts::TAU * i as f64 / N as f64);
        controls::colour(blend(kernel, Space::Oklab, &sites, &colours, [x, y, 0.0]))
    };
    Some(Picture::Gradient((0..=N).map(at).collect()))
}

/// The colours a node holds as its own: a list of swatches or a gradient's stops, where it is set to them.
fn listed(d: &Description) -> Option<Picture> {
    let holds = |word: &str| chosen(d).any(|o| o == word);
    let colours =
        |v: &[f64]| -> Vec<Color32> { threes(v).into_iter().map(controls::colour).collect() };
    if holds("your swatches") {
        let n = value(d, "classes").and_then(|v| v.first().copied());
        let mut all = colours(value(d, "colours")?);
        all.truncate(n.map_or(all.len(), |n| n as usize));
        return (!all.is_empty()).then_some(Picture::Steps(all));
    }
    if holds("gradient") {
        let v = value(d, "colours")?;
        let at =
            |i: u8| gradient_at(v, f32::from(i) / 24.0).map(|c| controls::colour(c.map(f64::from)));
        return (0..=24)
            .map(at)
            .collect::<Option<_>>()
            .map(Picture::Gradient);
    }
    None
}

/// The swatches of the classes shown, where some are hidden.
fn shown_classes(d: &Description) -> Option<Picture> {
    let Some(Picture::Steps(all)) = picture::of(d) else {
        return None;
    };
    let bits = d.controls.iter().find_map(|c| match &c.control {
        Control::Flags(names) if names.len() == all.len() => Some(*c.value.first()? as u32),
        _ => None,
    })?;
    let on = |k: &usize| bits & (1 << k) != 0;
    let shown: Vec<Color32> = (0..all.len()).filter(on).map(|k| all[k]).collect();
    (!shown.is_empty()).then_some(Picture::Steps(shown))
}

/// The colours of the first colouring word `source` calls: a ramp's, a palette's, a flag's two, or the three
/// axes'.
fn calls(source: &str) -> Option<Picture> {
    let code = source.lines().map(|l| l.split("//").next().unwrap_or(""));
    let code: String = code.collect::<Vec<_>>().join("\n");
    let mut found: Option<(usize, Picture)> = None;
    let mut look = |word: &str, p: &dyn Fn() -> Option<Picture>| {
        let at = code.find(&format!("{word}("));
        if let Some(at) = at.filter(|at| found.as_ref().is_none_or(|(k, _)| at < k)) {
            found = p().map(|p| (at, p)).or(found.take());
        }
    };
    for ramp in map_modes::ramps() {
        look(&format!("ramp_{ramp}"), &|| picture::ramp(ramp));
    }
    for word in ["dbg_sentinel", "dbg_lin", "dbg_log"] {
        look(word, &|| picture::ramp("viridis"));
    }
    look("dbg_drift", &|| picture::ramp("coolwarm"));
    look("dbg_hash_word", &|| Some(picture::hues()));
    for word in ["categorical", "dbg_cat"] {
        look(word, &|| picture::named("index palette"));
    }
    look("dbg_flag", &|| {
        Some(Picture::Steps(vec![
            Color32::from_rgb(0xd5, 0x5e, 0x00),
            Color32::from_rgb(0x00, 0x9e, 0x73),
        ]))
    });
    for word in ["dbg_dircos3", "dbg_dircos6", "dbg_ternary"] {
        look(word, &|| picture::named("axes"));
    }
    found.map(|(_, p)| p)
}
