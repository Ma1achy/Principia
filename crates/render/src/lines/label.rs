//! Labels along lines (principia_lines.md §7): placed every `spacing` px of arc length, turned to the line's tangent
//! and kept upright, offset above, below or on the line, and skipped where they would overlap one already placed.
//! Placement runs across every line in priority order, so the first line's labels win a collision.
//!
//! Overlap is the overlap of the labels' own rotated boxes, never of their bounding boxes: two labels on a diagonal
//! line have overlapping bounding boxes long before their text touches. The text's size comes from the caller's
//! `measure`, which the GUI backs with the real font, so the boxes here are the boxes it draws.

use super::model::{LabelStyle, Position};
use super::polyline::{Polyline, Pt, Span};

/// The minus sign: U+2212, never the hyphen.
pub const MINUS: char = '\u{2212}';

/// `value` to `precision` digits, trailing zeros dropped where `trim`, with a proper minus sign.
pub fn format_value(value: f64, precision: usize, trim: bool) -> String {
    let mut s = format!("{:.*}", precision, value.abs());
    if trim && s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    let zero = s.chars().all(|c| c == '0' || c == '.');
    if value < 0.0 && !zero {
        format!("{MINUS}{s}")
    } else {
        s
    }
}

/// A line to label: its path, its label style, and the value its labels show.
#[derive(Clone, Debug)]
pub struct Labelled {
    pub line: Polyline,
    pub style: LabelStyle,
    pub value: f64,
    /// Shown in place of the formatted value.
    pub text: Option<String>,
}

/// A placed label.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The index of the line it labels, in the order given.
    pub item: usize,
    /// The arc length along that line.
    pub s: f64,
    pub text: String,
    /// The box's centre in base px, y down.
    pub centre: Pt,
    /// The text's rotation in radians, in `(−π/2, π/2]` where upright.
    pub angle: f64,
    /// The box's width and height.
    pub size: [f64; 2],
}

/// The padding round a box, base px: labels keep this far apart.
pub const PAD: f64 = 2.0;

impl Placed {
    /// The box's corners, with `pad` added on every side.
    pub fn corners(&self, pad: f64) -> [Pt; 4] {
        let (c, s) = (libm::cos(self.angle), libm::sin(self.angle));
        let (hw, hh) = (self.size[0] / 2.0 + pad, self.size[1] / 2.0 + pad);
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| {
            [
                self.centre[0] + x * c - y * s,
                self.centre[1] + x * s + y * c,
            ]
        })
    }
}

/// Whether two convex quadrilaterals overlap (the separating-axis test on their edge normals).
pub fn overlap(a: &[Pt; 4], b: &[Pt; 4]) -> bool {
    for poly in [a, b] {
        for i in 0..4 {
            let (p, q) = (poly[i], poly[(i + 1) % 4]);
            let axis = [q[1] - p[1], p[0] - q[0]];
            let project = |r: &[Pt; 4]| {
                r.iter()
                    .map(|v| v[0] * axis[0] + v[1] * axis[1])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| {
                        (lo.min(d), hi.max(d))
                    })
            };
            let (pa, pb) = (project(a), project(b));
            if pa.1 < pb.0 || pb.1 < pa.0 {
                return false;
            }
        }
    }
    true
}

/// Places the labels of `items`, processed in `order` (indices into `items`; the list order for the top set to win).
pub fn place(
    items: &[Labelled],
    order: &[usize],
    measure: &dyn Fn(&str, f64) -> [f64; 2],
) -> Vec<Placed> {
    let mut placed: Vec<Placed> = Vec::new();
    for &item in order {
        let it = &items[item];
        // A value with no number has no label.
        if !it.value.is_finite() {
            continue;
        }
        let length = it.line.length();
        let spacing = it.style.spacing.max(1.0);
        let text = it.text.clone().unwrap_or_else(|| {
            format!(
                "{}{}",
                it.style.prefix,
                format_value(it.value, it.style.precision, it.style.trim_zeros)
            )
        });
        let size = measure(&text, it.style.size);
        let mut s = spacing / 2.0;
        while s < length {
            let (p, t) = it.line.at(s);
            let mut angle = libm::atan2(t[1], t[0]);
            if it.style.upright
                && (angle > core::f64::consts::FRAC_PI_2 + 1e-9
                    || angle <= -core::f64::consts::FRAC_PI_2 + 1e-9)
            {
                angle += if angle > 0.0 {
                    -core::f64::consts::PI
                } else {
                    core::f64::consts::PI
                };
            }
            // The upright frame's down: "above" is measured from it, so it stays on one side as the text turns.
            let down = [-libm::sin(angle), libm::cos(angle)];
            let away = match it.style.position {
                Position::OnLine => 0.0,
                Position::Above => -(it.style.offset_px + size[1] / 2.0),
                Position::Below => it.style.offset_px + size[1] / 2.0,
            };
            let candidate = Placed {
                item,
                s,
                text: text.clone(),
                centre: [p[0] + down[0] * away, p[1] + down[1] * away],
                angle,
                size,
            };
            let corners = candidate.corners(PAD / 2.0);
            if !placed
                .iter()
                .any(|q| overlap(&corners, &q.corners(PAD / 2.0)))
            {
                placed.push(candidate);
            }
            s += spacing;
        }
    }
    placed
}

/// The arc-length spans a label breaks its line over: where the style asks for a gap and the label is on the line.
pub fn gaps(placed: &[Placed], items: &[Labelled]) -> Vec<Vec<Span>> {
    let mut out = vec![Vec::new(); items.len()];
    for p in placed {
        let st = &items[p.item].style;
        if st.gap_under_label && st.position == Position::OnLine {
            let half = (p.size[0] * libm::fabs(libm::cos(p.angle))
                + p.size[1] * libm::fabs(libm::sin(p.angle)))
                / 2.0
                + PAD;
            out[p.item].push(Span {
                from: p.s - half,
                to: p.s + half,
            });
        }
    }
    out
}

/// `spans` with every `gap` taken out.
pub fn cut(spans: &[Span], gaps: &[Span]) -> Vec<Span> {
    let mut out = spans.to_vec();
    for g in gaps {
        out = out
            .into_iter()
            .flat_map(|s| {
                if g.to <= s.from || g.from >= s.to {
                    vec![s]
                } else {
                    let mut parts = Vec::new();
                    if g.from > s.from {
                        parts.push(Span {
                            from: s.from,
                            to: g.from,
                        });
                    }
                    if g.to < s.to {
                        parts.push(Span {
                            from: g.to,
                            to: s.to,
                        });
                    }
                    parts
                }
            })
            .collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::model::{Library, GRID};
    use validation::negative_control;

    fn measure(text: &str, size: f64) -> [f64; 2] {
        [text.chars().count() as f64 * size * 0.6, size * 1.2]
    }

    fn item(points: Vec<Pt>, value: f64, spacing: f64) -> Labelled {
        let mut style = Library::default().styles[GRID].label.clone();
        style.position = Position::OnLine;
        style.precision = 1;
        style.trim_zeros = true;
        style.spacing = spacing;
        Labelled {
            line: Polyline::open(points),
            style,
            value,
            text: None,
        }
    }

    /// A horizontal line (the first set, value −1.5, labels every 100 px: at x = 50, 150, 250, 350) crossed by a vertical
    /// one (the second set, labels every 100 px from 50 px in: at y = 0, 100, 200), whose label at (150, 100) falls
    /// on the first's. No two placed boxes overlap; the first set keeps all four labels and the second two, its
    /// colliding one skipped; a negative value has U+2212 and no hyphen. `reversed` places in reverse list order.
    fn labels_hold(reversed: bool) {
        let a = item(vec![[0.0, 100.0], [400.0, 100.0]], -1.5, 100.0);
        let b = item(vec![[150.0, -50.0], [150.0, 250.0]], 2.0, 100.0);
        let items = [a, b];
        let order: Vec<usize> = if reversed { vec![1, 0] } else { vec![0, 1] };
        let placed = place(&items, &order, &measure);
        for (i, p) in placed.iter().enumerate() {
            for q in &placed[i + 1..] {
                assert!(
                    !overlap(&p.corners(0.0), &q.corners(0.0)),
                    "two labels overlap"
                );
            }
        }
        let count = |k: usize| placed.iter().filter(|p| p.item == k).count();
        assert_eq!(
            count(0),
            4,
            "the top set lost a label to the lower set: {} of 4 kept",
            count(0)
        );
        assert_eq!(count(1), 2, "the second set kept {} of its 2", count(1));
        let first = placed.iter().find(|p| p.item == 0).unwrap();
        assert_eq!(first.text, "\u{2212}1.5");
        assert!(!first.text.contains('-'));
        let l = item(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 300.0]], 1.0, 100.0);
        let placed = place(std::slice::from_ref(&l), &[0], &measure);
        let s: Vec<f64> = placed.iter().map(|p| p.s).collect();
        assert_eq!(s, vec![50.0, 150.0, 250.0, 350.0]);
        // A line drawn right to left is labelled upright all the same.
        let back = item(vec![[400.0, 0.0], [0.0, 0.0]], 1.0, 100.0);
        for p in place(std::slice::from_ref(&back), &[0], &measure) {
            assert!(p.angle.abs() < 1e-9, "a label is upside down: {}", p.angle);
        }
        // "Above" is above the upright text however the line runs, and the library's default puts a label there.
        let mut up = item(vec![[400.0, 100.0], [0.0, 100.0]], 1.0, 100.0);
        up.style.position = Position::Above;
        up.style.offset_px = 11.0;
        for p in place(std::slice::from_ref(&up), &[0], &measure) {
            assert!(
                p.centre[1] < 100.0 - 11.0,
                "an above label is below its line"
            );
        }
        assert_eq!(
            Library::default().styles[GRID].label.position,
            Position::Above
        );
        assert_eq!(format_value(-0.0001, 2, true), "0");
        assert_eq!(format_value(0.25, 3, true), "0.25");
        assert_eq!(format_value(-0.2, 3, false), "\u{2212}0.200");
    }

    /// A line whose value is not a number is left unlabelled; one with a number gets its labels.
    fn non_finite(value: f64) {
        let l = item(vec![[0.0, 0.0], [400.0, 0.0]], value, 100.0);
        let placed = place(std::slice::from_ref(&l), &[0], &measure);
        assert!(placed.is_empty(), "{} labels for {value}", placed.len());
    }

    #[test]
    fn label_non_finite() {
        non_finite(f64::NAN);
        non_finite(f64::INFINITY);
    }

    negative_control!(
        label_non_finite,
        "a finite value, which is labelled",
        expected = "labels for",
        non_finite(1.0)
    );

    #[test]
    fn line_labels() {
        labels_hold(false);
    }

    negative_control!(
        line_labels,
        "placement in reverse list order keeps the lower set's label",
        expected = "the top set lost a label",
        labels_hold(true)
    );

    /// A line given words to show labels with exactly those words, never the value's number and prefix: a line of
    /// value 3 with the text "1/3/2" is labelled "1/3/2" at every spacing, and the box measured is the text's.
    fn text_replaces_the_number(use_text: bool) {
        let mut l = item(vec![[0.0, 0.0], [400.0, 0.0]], 3.0, 100.0);
        if use_text {
            l.text = Some("1/3/2".to_owned());
        }
        let placed = place(std::slice::from_ref(&l), &[0], &measure);
        assert!(!placed.is_empty(), "no label placed");
        for p in &placed {
            assert_eq!(p.text, "1/3/2", "the label shows its number, not its text");
            assert_eq!(p.size, measure("1/3/2", l.style.size));
        }
    }

    #[test]
    fn a_label_can_be_words() {
        text_replaces_the_number(true);
    }

    negative_control!(
        a_label_can_be_words,
        "a line with no text shows its number",
        expected = "not its text",
        text_replaces_the_number(false)
    );
}
