//! The one search every list of the editor is typed into: the add menu, every dropdown and the library's filter.
//!
//! A search is words, not a string. Each word typed is matched against a row's label, group, description and other
//! names, in any order, and a row passes only when every word does. A word's best match counts, in this order: a label
//! word it begins, any word it begins, a word holding it, a synonym, its letters in order in the label, a typo. Where no
//! row passes, [`meant`] corrects the words typed to the nearest known ones.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// Words that mean the same, a line each: a search for one finds rows that say another.
const SYNONYMS: &[&str] = &[
    "colour color hue tint",
    "grey gray greyscale grayscale monochrome",
    "ramp gradient colormap colourmap cmap lut",
    "palette swatches categorical classes colours colors",
    "curve gamma tone transfer spline remap",
    "bands steps quantise quantize posterise posterize",
    "hue angle wheel direction rainbow cyclic",
    "site voronoi blend sites kernel vmf sphere",
    "channels uv rgb coordinates",
    "lightness brightness luminance value darken",
    "multiply times product darken",
    "mix lerp blend interpolate",
    "add plus sum",
    "subtract minus difference less",
    "screen lighten",
    "mask select where if threshold",
    "replace set lightness",
    "modulate scale lightness",
    "clamp limit saturate bound",
    "remap rescale normalise normalize range map",
    "power exponent gamma pow",
    "step threshold edge",
    "minimum min smallest",
    "maximum max largest",
    "constant number fixed",
    "reroute knot elbow bend",
    "outcome fate class status event state",
    "escaping escape ejection",
    "time clock duration when",
    "word letters symbols encounters",
    "energy hamiltonian",
    "angular momentum spin rotation",
    "ftle lyapunov chaos chaotic divergence stretching",
    "closest dmin pericentre pericenter approach distance",
    "shape triangle configuration sphere",
    "quad quadtree cell",
    "depth level",
    "invalid nan missing",
    "custom own yours",
    "sequential perceptual",
    "diverging signed",
];

/// Each word of [`SYNONYMS`] with every word on a line it is on.
static SAME: LazyLock<BTreeMap<&'static str, BTreeSet<&'static str>>> = LazyLock::new(|| {
    let mut out: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for line in SYNONYMS {
        for w in line.split(' ') {
            out.entry(w).or_default().extend(line.split(' '));
        }
    }
    out
});

/// The words of `s`, in lower case.
pub fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What a row is found by: its label's words, every word it says, and their synonyms.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    label: String,
    of_label: Vec<String>,
    said: Vec<String>,
    same: BTreeSet<&'static str>,
    /// The label's own words and their synonyms.
    own: BTreeSet<String>,
}

impl Index {
    /// The row reading `label`, with `more` said of it: its group, its description, its other names.
    pub fn new(label: &str, more: &[&str]) -> Self {
        let of_label = words(label);
        let mut said = of_label.clone();
        said.extend(more.iter().flat_map(|m| words(m)));
        let same = |of: &[String]| -> BTreeSet<&'static str> {
            let known = of.iter().filter_map(|w| SAME.get(w.as_str()));
            known.flatten().copied().collect()
        };
        let mut own: BTreeSet<String> = of_label.iter().cloned().collect();
        own.extend(same(&of_label).into_iter().map(str::to_owned));
        Self {
            label: label.to_lowercase(),
            own,
            same: same(&said),
            of_label,
            said,
        }
    }

    /// How well the typed word `t` matches, 0 where it does not.
    fn word(&self, t: &str) -> f32 {
        if self.of_label.iter().any(|w| w.starts_with(t)) {
            return 4.0;
        }
        if self.said.iter().any(|w| w.starts_with(t)) {
            return 3.0;
        }
        if self.said.iter().any(|w| w.contains(t)) {
            return 2.5;
        }
        if self.same.iter().any(|w| w.starts_with(t)) {
            return 2.0;
        }
        let long = t.chars().count();
        if long >= 3 {
            let mut left = t.chars().peekable();
            for c in self.label.chars() {
                left.next_if_eq(&c);
            }
            if left.peek().is_none() {
                return 1.2;
            }
        }
        let edits = match long {
            0..=3 => return 0.0,
            4..=5 => 1,
            _ => 2,
        };
        let near = |w: &str| {
            // Against the word's start too, so a typo in a word not yet finished is one.
            let start: String = w.chars().take(long + 1).collect();
            distance(t, w) <= edits || distance(t, &start) <= edits
        };
        // What a row is called before what is only said of it, and first the row whose own words say it too: "grdient" is the ramp that says "gradient" before the other ramps.
        let own = self.own.iter().any(|w| near(w));
        let said = self.said.iter().any(|w| near(w));
        match (own, said) {
            (true, true) => 1.1,
            (true, false) => 1.05,
            (false, true) => 1.0,
            (false, false) if self.same.iter().any(|w| near(w)) => 1.0,
            (false, false) => 0.0,
        }
    }

    /// How well the words `typed` match, each of them: 0 where one does not.
    pub fn score(&self, typed: &[String]) -> f32 {
        let mut sum = 0.0;
        for t in typed {
            match self.word(t) {
                0.0 => return 0.0,
                s => sum += s,
            }
        }
        if self.label.starts_with(&typed.join(" ")) {
            sum += 2.0;
        }
        sum
    }
}

/// The edits between `a` and `b`: letters added, dropped, changed, or two neighbours swapped.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let change = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut least = change.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(before[j - 2] + 1);
            }
            row.push(least);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// The rows of `rows` that `typed` finds, best first, of equals the shorter label first; all of them where nothing is typed.
pub fn find(rows: &[Index], typed: &[String]) -> Vec<usize> {
    if typed.is_empty() {
        return (0..rows.len()).collect();
    }
    let mut found: Vec<(usize, f32)> = rows
        .iter()
        .enumerate()
        .map(|(k, r)| (k, r.score(typed)))
        .filter(|(_, s)| *s > 0.0)
        .collect();
    // The shorter label, as what is typed is more of it: "lyapunov" is the FTLE before a sum the FTLE is read from.
    found.sort_by(|a, b| {
        let long = |k: usize| rows[k].label.chars().count();
        b.1.total_cmp(&a.1).then(long(a.0).cmp(&long(b.0)))
    });
    found.into_iter().map(|(k, _)| k).collect()
}

/// `typed` with each word corrected to the nearest one `rows` know, a word near none dropped; none where all are.
pub fn meant(rows: &[Index], typed: &[String]) -> Option<Vec<String>> {
    let known: BTreeSet<&str> = rows
        .iter()
        .flat_map(|r| {
            let said = r.said.iter().map(String::as_str);
            said.chain(r.same.iter().copied())
        })
        .collect();
    let out: Vec<String> = typed
        .iter()
        .filter_map(|t| {
            let near = known.iter().map(|w| (distance(t, w), *w)).min()?;
            // Half the word's letters at most, so what is kept still shares half of what was typed.
            (near.0 <= t.chars().count().div_ceil(2).max(2)).then(|| near.1.to_owned())
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::rejects;

    /// Pass criterion: each search finds the row named first among these: by a word begun, by either of two words in
    /// any order, by a synonym, by a swap, a letter dropped and a letter wrong. Too short or too far a word finds none.
    #[test]
    fn a_word_is_found_begun_misspelt_or_said_another_way() {
        let rows = [
            ("Colour ramp", "A gradient along the value."),
            ("Palette", "A colour per class."),
            ("Multiply", "The product of two."),
            ("Inferno", ""),
        ]
        .map(|(label, about)| Index::new(label, &["Map", about]));
        let check = |typed: &str, want: Option<usize>| {
            assert_eq!(find(&rows, &words(typed)).first().copied(), want, "{typed}");
        };
        let cases = [
            ("inf", 3),
            ("ramp colour", 0),
            ("cmap", 0),
            ("swatches", 1),
            ("mutliply", 2),
            ("paltte", 1),
            ("infermo", 3),
        ];
        for (typed, want) in cases {
            check(typed, Some(want));
            rejects("another row", || check(typed, Some((want + 1) % 4)));
        }
        for none in ["zzqx", "ramp zzqx", "xq"] {
            check(none, None);
            rejects("a row found", || check(none, Some(0)));
        }
    }

    /// Pass criterion: a typo finds the row whose own words say the word before a shorter one that only means it.
    #[test]
    fn a_typo_finds_the_row_that_says_the_word_first() {
        let check = |first: &str| {
            let rows = [
                Index::new("FTLE ramp", &["The FTLE as a colour."]),
                Index::new("Colour ramp", &[first]),
            ];
            assert_eq!(find(&rows, &words("grdient")), [1, 0]);
        };
        check("A gradient along the value.");
        rejects("a row that does not say it", || check("Along the value."));
    }

    /// Pass criterion: a word found nowhere is corrected to the nearest known one, and one near none to nothing.
    #[test]
    fn a_word_near_a_known_one_is_corrected() {
        let rows = [Index::new("Palette", &["Map"]), Index::new("Curve", &[])];
        let check = |typed: &str, want: Option<&str>| {
            let meant = meant(&rows, &words(typed)).map(|w| w.join(" "));
            assert_eq!(meant.as_deref(), want, "{typed}");
        };
        check("pqlxtte", Some("palette"));
        check("zzqxzzqx", None);
        rejects("the word as typed", || check("pqlxtte", Some("pqlxtte")));
        rejects("a correction", || check("zzqxzzqx", Some("curve")));
    }
}
