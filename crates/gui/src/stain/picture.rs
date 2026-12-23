//! The small pictures beside a row's label, on a dropdown's face and on a library row's key.
//!
//! A node's picture is what its source declares (`@picture`), else its glyph's: a shader you wrote has one the way a
//! shipped one does. An option's is by its words, in any shader.

use std::f32::consts::TAU;

use eframe::egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use engine::contract::display::fields::Kind;
use engine::contract::stain::describe::{Description, Pictogram, Shown};
use engine::render::colour::map_modes;

use super::controls;

/// A picture's size, in points.
pub const SIZE: Vec2 = vec2(28.0, 14.0);

/// One picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// Flat colours side by side.
    Steps(Vec<Color32>),
    /// Colours run into each other, evenly spaced.
    Gradient(Vec<Color32>),
    /// The colours, each darkened from top to bottom: a stain that darkens its colour by a value.
    Fade(Box<Picture>),
    /// Lines through points of the unit square, y up.
    Lines(Vec<Vec<[f32; 2]>>),
    /// Lines, and dots of the unit square.
    Drawn(Vec<Vec<[f32; 2]>>, Vec<[f32; 2]>),
    /// A few letters.
    Text(String),
}

const RED: Color32 = Color32::from_rgb(222, 45, 45);
const GREEN: Color32 = Color32::from_rgb(46, 188, 78);
const BLUE: Color32 = Color32::from_rgb(52, 98, 224);

/// The function `f` of the unit interval plotted.
fn plot(f: impl Fn(f32) -> f32) -> Picture {
    const N: usize = 24;
    let point = |i: usize| {
        let x = i as f32 / N as f32;
        [x, f(x).clamp(0.0, 1.0)]
    };
    Picture::Lines(vec![(0..=N).map(point).collect()])
}

/// The points of a circle about `c`, of radius `r` in y, drawn round at [`SIZE`].
fn ring(c: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    let narrow = SIZE.y / SIZE.x;
    (0..=16)
        .map(|i| {
            let (s, k) = libm::sincosf(TAU * i as f32 / 16.0);
            [c[0] + r * narrow * k, c[1] + r * s]
        })
        .collect()
}

/// Hues around the wheel.
pub fn hues() -> Picture {
    let at = |i: usize| {
        let (s, c) = libm::sincos(std::f64::consts::TAU * i as f64 / 12.0);
        controls::colour(map_modes::hue_wheel([c, s], 0.74, 0.13))
    };
    Picture::Gradient((0..=12).map(at).collect())
}

/// Two channels, x in the first and y in the second: neither, x, both, y.
fn channels([x, y]: [usize; 2]) -> Picture {
    let at = |on: &[usize]| {
        let c = [0, 1, 2].map(|k| if on.contains(&k) { 230 } else { 10 });
        Color32::from_rgb(c[0], c[1], c[2])
    };
    Picture::Gradient(vec![at(&[]), at(&[x]), at(&[x, y]), at(&[y])])
}

/// Greys from dark to light.
pub fn greys() -> Picture {
    Picture::Gradient(vec![Color32::from_gray(16), Color32::from_gray(230)])
}

/// The shipped ramp `name`'s colours.
pub fn ramp(name: &str) -> Option<Picture> {
    let at = |i: usize| map_modes::ramp(name, i as f64 / 11.0).map(controls::colour);
    (0..12)
        .map(at)
        .collect::<Option<Vec<_>>>()
        .map(Picture::Gradient)
}

/// The picture of a choice's option called `name`; none where the table has none.
pub fn named(name: &str) -> Option<Picture> {
    let name = name.to_lowercase();
    let sqrt = libm::sqrtf;
    Some(match name.as_str() {
        "your swatches" | "index palette" => {
            let gold = Color32::from_rgb(240, 222, 50);
            let pink = Color32::from_rgb(224, 50, 200);
            Picture::Steps(vec![RED, GREEN, BLUE, gold, pink])
        }
        "direction" => hues(),
        // A vector's x and y in two channels, around the unit square's edge.
        "red, green" => channels([0, 1]),
        "red, blue" => channels([0, 2]),
        "blue, green" => channels([2, 1]),
        "axes" => Picture::Gradient(vec![RED, GREEN, BLUE]),
        "low is bright" => plot(|x| 1.0 - x),
        // The range's curves and ends.
        "lin" | "high is bright" => plot(|x| x),
        "log" => plot(|x| libm::log10f(1.0 + 9.0 * x)),
        "cyclic" => plot(|x| (x * 2.5).fract()),
        "diverging" => plot(|x| match x < 0.5 {
            true => 0.5 - sqrt(0.5 - x) * 0.7,
            false => 0.5 + sqrt(x - 0.5) * 0.7,
        }),
        "flag" => plot(|x| f32::from(u8::from(x > 0.5))),
        "value" => Picture::Text("1.0".into()),
        "measured" => Picture::Lines(vec![
            vec![[0.0, 0.0], [0.0, 1.0]],
            vec![[0.2, 0.2], [0.4, 0.5], [0.6, 0.3], [0.8, 0.9]],
            vec![[1.0, 0.0], [1.0, 1.0]],
        ]),
        "horizon" => Picture::Lines(vec![
            vec![[0.0, 0.2], [1.0, 0.2]],
            vec![[0.85, 0.0], [0.85, 1.0]],
        ]),
        _ => return ramp(&name),
    })
}

/// The picture of what `d` describes: the one it declares, else its glyph's.
pub fn of(d: &Description) -> Option<Picture> {
    let colours = |all: &[[u8; 3]]| {
        let colour = |c: &[u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        all.iter().map(colour).collect()
    };
    match &d.picture {
        Some(Pictogram::Text(t)) => Some(Picture::Text(t.clone())),
        Some(Pictogram::Steps(all)) => Some(Picture::Steps(colours(all))),
        Some(Pictogram::Gradient(all)) => Some(Picture::Gradient(colours(all))),
        Some(Pictogram::Lines(all)) => Some(Picture::Lines(all.clone())),
        None => shown(&d.glyph),
    }
}

/// The picture of glyph `g`.
fn shown(g: &Shown) -> Option<Picture> {
    match g {
        Shown::Swatches(chips) => Some(Picture::Steps(
            chips.iter().map(|s| controls::colour(s.rgb)).collect(),
        )),
        Shown::Gradient(stops) => Some(Picture::Gradient(
            stops.iter().map(|c| controls::colour(*c)).collect(),
        )),
        Shown::Ramp => Some(greys()),
        Shown::Name | Shown::Dropdown | Shown::None => None,
    }
}

/// The picture of the field `name`: what it is where its own words say, else its kind.
pub fn field(name: &str) -> Option<Picture> {
    let f = controls::described(name)?;
    let label = f.description.label.to_lowercase();
    let has = |w: &str| label.contains(w);
    let drawn = |lines: Vec<Vec<[f32; 2]>>, dots: &[[f32; 2]]| Picture::Drawn(lines, dots.to_vec());
    Some(if has("status") || has("outcome") {
        // Two bodies, and a third leaving.
        drawn(
            vec![vec![[0.42, 0.45], [0.66, 0.65]]],
            &[[0.12, 0.25], [0.26, 0.42], [0.82, 0.78]],
        )
    } else if has("time") {
        drawn(
            vec![
                ring([0.5, 0.45], 0.4),
                vec![[0.5, 0.75], [0.5, 0.45], [0.6, 0.35]],
            ],
            &[],
        )
    } else if has("word") {
        Picture::Text("ABC".into())
    } else if has("energy") {
        // A well, with a body in it.
        let well = (0..=16).map(|i| i as f32 / 16.0);
        let well = well.map(|x| [x, (4.0 * (x - 0.5) * (x - 0.5)).min(1.0)]);
        drawn(vec![well.collect()], &[[0.4, 0.2]])
    } else if has("angular") {
        drawn(vec![ring([0.5, 0.5], 0.42)], &[[0.5, 0.5], [0.71, 0.5]])
    } else if has("ftle") || has("spread") {
        drawn(
            vec![
                vec![[0.1, 0.5], [0.5, 0.62], [0.95, 0.98]],
                vec![[0.1, 0.5], [0.5, 0.38], [0.95, 0.02]],
            ],
            &[[0.1, 0.5]],
        )
    } else if has("closest") || has("separation") {
        drawn(
            vec![vec![[0.32, 0.5], [0.68, 0.5]]],
            &[[0.15, 0.5], [0.85, 0.5]],
        )
    } else if has("shape") {
        let (a, b, c) = ([0.15, 0.1], [0.45, 0.9], [0.85, 0.25]);
        drawn(vec![vec![a, b, c, a]], &[a, b, c])
    } else {
        match f.kind {
            Kind::Categorical { .. } => Picture::Steps(vec![RED, GREEN, BLUE]),
            Kind::Flag { .. } => {
                Picture::Steps(vec![Color32::from_gray(40), Color32::from_gray(220)])
            }
            Kind::Number { .. } => greys(),
            Kind::Vector { .. } | Kind::Point { .. } => Picture::Lines(vec![
                vec![[0.1, 0.1], [0.8, 0.9]],
                vec![[0.6, 0.9], [0.8, 0.9], [0.8, 0.5]],
            ]),
        }
    })
}

impl Picture {
    /// Paints it in `rect`, its lines and letters in `ink`.
    pub fn paint(&self, painter: &Painter, rect: Rect, ink: Color32) {
        let at = |p: &[f32; 2]| -> Pos2 {
            let r = rect.shrink(1.5);
            pos2(r.min.x + p[0] * r.width(), r.max.y - p[1] * r.height())
        };
        let lines = |all: &[Vec<[f32; 2]>]| {
            for line in all {
                let points = line.iter().map(at).collect();
                painter.add(Shape::line(points, Stroke::new(1.2, ink)));
            }
        };
        match self {
            Picture::Steps(colours) => strips(painter, rect, colours.len(), 1.0, |i| colours[i]),
            Picture::Gradient(colours) => {
                strips(painter, rect, 28, 0.0, |i| mixed(colours, i as f32 / 27.0))
            }
            Picture::Fade(of) => {
                of.paint(painter, rect, ink);
                strips_down(painter, rect);
            }
            Picture::Lines(all) => lines(all),
            Picture::Drawn(all, dots) => {
                lines(all);
                for d in dots {
                    painter.circle_filled(at(d), 1.8, ink);
                }
            }
            Picture::Text(t) => {
                let font = FontId::monospace(rect.height() * 0.8);
                painter.text(rect.center(), Align2::CENTER_CENTER, t, font, ink);
            }
        }
    }
}

/// `n` upright strips of `rect`, `gap` apart.
fn strips(painter: &Painter, rect: Rect, n: usize, gap: f32, colour: impl Fn(usize) -> Color32) {
    let w = rect.width() / n.max(1) as f32;
    for i in 0..n {
        let min = rect.min + vec2(i as f32 * w, 0.0);
        // Past its edge where there is no gap, so no seam shows between two.
        let strip = Rect::from_min_size(
            min,
            vec2(w - gap + if gap > 0.0 { 0.0 } else { 0.5 }, rect.height()),
        );
        painter.rect_filled(strip.intersect(rect), 0.0, colour(i));
    }
}

/// Darkens `rect` from nothing at its top to most of the way at its foot.
fn strips_down(painter: &Painter, rect: Rect) {
    const N: usize = 7;
    let h = rect.height() / N as f32;
    for i in 0..N {
        let strip = Rect::from_min_size(rect.min + vec2(0.0, i as f32 * h), vec2(rect.width(), h));
        let dark = (200 * i / (N - 1)) as u8;
        painter.rect_filled(strip, 0.0, Color32::from_black_alpha(dark));
    }
}

/// The colour a share `t` of the way along `colours`.
fn mixed(colours: &[Color32], t: f32) -> Color32 {
    let Some(last) = colours.len().checked_sub(1) else {
        return Color32::TRANSPARENT;
    };
    let x = t * last as f32;
    let k = (x as usize).min(last);
    colours[k].lerp_to_gamma(colours[(k + 1).min(last)], x - k as f32)
}
