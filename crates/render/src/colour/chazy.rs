//! The Chazy flat stains read from their sources, and the twin of what they draw (drill-down §10.1 to §10.6).
//!
//! Each stain is a colour source whose one input is the class code of a Chazy field, [`FINAL`] (`chazy_final`, three
//! sets) or [`STATUS`] (`chazy_status`). No code names a source: a stain is found by what its `@maps` line says it
//! maps ([`Field::maps`]), and its swatches, sets and defaults are read from its declaration, as the outcome
//! palette's are ([`super::outcome`]).
//!
//! The plan is unclear here; chose to ship the stains as nodes, and no map presets: the preset suite they were to join
//! does not exist yet, and its entries will name these nodes.
//!
//! **Which class a sample draws** ([`Stain::draw`]) is decided before the input is read. A pixel the chart classifies
//! as not a system and a `decode_failed` sample draw the canvas background and are in no class. A collision-terminated
//! sample is the collision class whatever the input says. `sim_failed`, a reserved `state` code and an input that is
//! no code (NaN, out of range, unwired) draw `#141418`: in `chazy_final` that is B's own swatch and takes B's place in
//! the filter; in `chazy_status`, which has no black class, the colour alone, never muted. Everything else, a running
//! sample included, draws its class.
//!
//! **The ranks** are what greyscale mode (lightness `(r + ½)/K`) and hue mode (`t = r/K`) use for a categorical
//! field. Each is written in the drill-down's §10.9; the field's own code order is not a rank (H is code 1 and rank 6
//! in `chazy_final`).
//!
//! **The filter**: `class_mask` bit `k` shows the class of code `k`, in the code order of the field and of the
//! source's `flags` control; the rank is for the greyscale and hue modes only.

use ledger::display::State;

use super::palette;
use crate::assemble::{Control, Declaration, Glyph, UniformType};
use crate::present::{self, Rgb};
use crate::registry::{self, Entry};

/// One class of a Chazy field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub code: u32,
    pub label: &'static str,
    /// The class's place in greyscale and hue mode, `0..K`, darkest first.
    pub rank: u32,
}

const fn class(code: u32, label: &'static str, rank: u32) -> Class {
    Class { code, label, rank }
}

/// A Chazy field a stain reads.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    /// The start of the `@maps` line of the stain that draws it.
    pub maps: &'static str,
    /// The classes, in code order.
    pub classes: &'static [Class],
}

/// `chazy_final`: B, H, HP, P, HE, PE, OS, collision. Ranked B, OS, PE, HE, P, HP, H, collision.
pub const FINAL: Field = Field {
    name: "chazy_final",
    maps: "Chazy final motion class",
    classes: &[
        class(0, "bound, or nobody has left yet", 0),
        class(1, "H", 6),
        class(2, "HP", 5),
        class(3, "P", 4),
        class(4, "HE", 3),
        class(5, "PE", 2),
        class(6, "OS", 1),
        class(7, "collision", 7),
    ],
};

/// `chazy_status`: committed, B-stable, B-so-far, excursion, transient, OS-candidate, collision. Ranked B-so-far,
/// B-stable, excursion, OS-candidate, transient, committed, collision.
pub const STATUS: Field = Field {
    name: "chazy_status",
    maps: "Chazy status class",
    classes: &[
        class(0, "committed", 5),
        class(1, "B-stable", 1),
        class(2, "B-so-far", 0),
        class(3, "excursion", 2),
        class(4, "transient", 4),
        class(5, "OS-candidate", 3),
        class(6, "collision", 6),
    ],
};

/// `chazy_class`, the ten labels: H, HP, P, HE, PE, B-stable, B-so-far, transient, OS-candidate, excursion. Ranked
/// B-so-far, B-stable, excursion, OS-candidate, transient, PE, HE, P, HP, H.
pub const CLASS: Field = Field {
    name: "chazy_class",
    maps: "",
    classes: &[
        class(0, "H", 9),
        class(1, "HP", 8),
        class(2, "P", 7),
        class(3, "HE", 6),
        class(4, "PE", 5),
        class(5, "B-stable", 1),
        class(6, "B-so-far", 0),
        class(7, "transient", 4),
        class(8, "OS-candidate", 3),
        class(9, "excursion", 2),
    ],
};

/// `chazy_structure`: dispersal, hierarchy, interacting, oscillatory. Ranked oscillatory, interacting, hierarchy,
/// dispersal.
pub const STRUCTURE: Field = Field {
    name: "chazy_structure",
    maps: "",
    classes: &[
        class(0, "dispersal", 3),
        class(1, "hierarchy", 2),
        class(2, "interacting", 1),
        class(3, "oscillatory", 0),
    ],
};

impl Field {
    /// The class count `K`.
    pub fn k(&self) -> u32 {
        self.classes.len() as u32
    }

    /// The rank of the class of `code`; the class past the last, none, takes rank 0 as B does.
    pub fn rank(&self, code: u32) -> u32 {
        self.classes.get(code as usize).map_or(0, |c| c.rank)
    }

    /// Greyscale mode's lightness of the class of `code`: `(r + ½)/K`.
    pub fn grey(&self, code: u32) -> f64 {
        (f64::from(self.rank(code)) + 0.5) / f64::from(self.k())
    }

    /// Hue mode's turn of the class of `code`: `r/K`.
    pub fn turn(&self, code: u32) -> f64 {
        f64::from(self.rank(code)) / f64::from(self.k())
    }
}

/// The family of each `chazy_final` class in code order, an index into a four-family set's swatches: dispersal
/// (H, HP, P), escape (HE, PE), bound (B), oscillatory (OS), then collision.
pub const FAMILY: [usize; 8] = [2, 0, 0, 0, 1, 1, 3, 4];

/// One swatch of a set: the control's uniform, its label and its default, linear RGB.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub param: String,
    pub label: String,
    pub linear: Rgb,
}

impl Swatch {
    /// The 8-bit sRGB code nearest the swatch's f32.
    pub fn srgb8(&self) -> [u8; 3] {
        self.linear.map(super::outcome::encode8)
    }
}

/// What a sample is, as the stain reads it.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub state: State,
    /// The class code wired to the input: any f64, NaN included.
    pub input: f64,
    /// The chart classifies the sample as not a system.
    pub forbidden: bool,
}

/// A Chazy stain as its source declares it.
#[derive(Clone, Debug)]
pub struct Stain {
    pub field: Field,
    pub name: String,
    pub source: String,
    /// The `u32` uniform that selects the set shown; empty for a stain of one set.
    pub set_param: String,
    /// The sets by the selector's value, the first the default: each its name and its swatches.
    pub sets: Vec<(String, Vec<Swatch>)>,
}

impl Stain {
    /// The stain the colour source `source`, named `name`, declares for `field`; why not, where it declares none.
    pub fn read(field: Field, name: &str, source: &str) -> Result<Stain, String> {
        let d = Declaration::parse(source).map_err(|e| format!("{name}: {e}"))?;
        let shown = match &d.described.glyph {
            Some((Glyph::Swatches(Some(set)), _)) => set.as_str(),
            _ => return Err(format!("{name}: no `@glyph swatches \"<set>\"`")),
        };
        // A stain with one set, the status map, has no selector: its one set is the one the glyph names.
        let (set_param, names) = d
            .described
            .controls
            .iter()
            .find_map(|c| match &c.control {
                Control::Choice(names) if names.first().map(String::as_str) == Some(shown) => {
                    Some((c.uniform.clone(), names.clone()))
                }
                _ => None,
            })
            .unwrap_or_else(|| (String::new(), vec![shown.to_owned()]));
        let mut sets = Vec::new();
        for set in &names {
            let mut controls: Vec<_> = d
                .described
                .controls
                .iter()
                .filter(|c| c.control == Control::Colour && c.group.as_deref() == Some(set))
                .collect();
            controls.sort_by_key(|c| c.order.unwrap_or(i64::MAX));
            let mut swatches = Vec::new();
            for c in controls {
                let u = d
                    .uniforms
                    .iter()
                    .find(|u| u.name == c.uniform && u.ty == UniformType::Vec3)
                    .ok_or_else(|| format!("{name}: `{}` is no `vec3<f32>`", c.uniform))?;
                swatches.push(Swatch {
                    param: u.name.clone(),
                    label: c.label.clone(),
                    linear: [0, 1, 2].map(|i| f64::from(u.default[i] as f32)),
                });
            }
            let n = swatches.len();
            if n != field.classes.len() && !(field.name == FINAL.name && n == 5) {
                return Err(format!(
                    "{name}: the set `{set}` has {n} swatches, not one per class or family"
                ));
            }
            sets.push((set.clone(), swatches));
        }
        Ok(Stain {
            field,
            name: name.to_owned(),
            source: source.to_owned(),
            set_param,
            sets,
        })
    }

    /// The stain among `entries` whose `@maps` line starts `field.maps`; refused where there is none or more.
    pub fn find(field: Field, entries: &[Entry]) -> Result<Stain, String> {
        let mut found = Vec::new();
        for e in entries
            .iter()
            .filter(|e| e.slot == crate::assemble::Shape::Colour)
        {
            let d = Declaration::parse(&e.source).map_err(|why| format!("{}: {why}", e.id))?;
            if d.described
                .maps
                .as_deref()
                .is_some_and(|m| m.starts_with(field.maps))
            {
                found.push(Stain::read(field, e.name(), &e.source)?);
            }
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(format!("no colour source declares `@maps {}`", field.maps)),
            _ => Err(format!(
                "more than one colour source declares `@maps {}`",
                field.maps
            )),
        }
    }

    /// The swatch of the class of `code` in set `set`: the class's own, or its family's in a four-family set.
    pub fn swatch(&self, set: usize, code: u32) -> &Swatch {
        let swatches = &self.sets[set].1;
        let at = if swatches.len() == self.field.classes.len() {
            code as usize
        } else {
            FAMILY[code as usize]
        };
        &swatches[at]
    }

    /// The colour a sample draws, linear RGB: set `set`, class mask `mask`, `background` the canvas's.
    pub fn draw(&self, set: usize, s: Sample, mask: u32, background: Rgb) -> Rgb {
        let last = self.field.k() - 1;
        let invalid = present::srgb8(present::PRESENT_INVALID_SRGB8);
        let by_input = |v: f64| {
            // A code is an integer in range, as the shader reads it; anything else, NaN included, is no class.
            (v.is_finite() && v >= 0.0 && v < f64::from(last) + 0.5)
                .then(|| (v + 0.5).floor() as u32)
        };
        if s.forbidden || s.state == State::DecodeFailed {
            return background;
        }
        let none = self.field.name == STATUS.name;
        let code = if s.state == State::Collision {
            Some(last)
        } else if s.state == State::SimFailed || s.state.code() > State::DecodeFailed.code() {
            None
        } else {
            by_input(s.input)
        };
        match code {
            Some(k) => palette::filter(self.swatch(set, k).linear, k, mask),
            None if none => invalid,
            None => palette::filter(self.swatch(set, 0).linear, 0, mask),
        }
    }
}

/// The shipped stain of `field`, read from the registry once. The registry is built into the crate, so a registry
/// without exactly one is a defect of the build, which the crate's tests catch.
pub fn shipped(field: &Field) -> &'static Stain {
    use std::sync::OnceLock;
    static FINAL_STAIN: OnceLock<Stain> = OnceLock::new();
    static STATUS_STAIN: OnceLock<Stain> = OnceLock::new();
    let cell = if field.name == STATUS.name {
        &STATUS_STAIN
    } else {
        &FINAL_STAIN
    };
    cell.get_or_init(|| {
        registry::registry()
            .map_err(|e| e.to_string())
            .and_then(|entries| Stain::find(*field, &entries))
            .unwrap_or_else(|why| panic!("the shipped {} stain: {why}", field.name))
    })
}
