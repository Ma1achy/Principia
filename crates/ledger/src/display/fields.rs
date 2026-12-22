//! One description per readable field: what a person reads for it and what kind of value it is, read alike by the
//! shaders' templates, the node system and the window. Keyed by the field's read path, `ctx.sample.<id>` for a
//! `SimState` member, stored or derived, and `ctx.ic.<id>` for an initial-condition member.
//!
//! **Labels only.** The ids stay: code, saved stains, export columns and the schema version read the ids, never these
//! texts, and nothing here is hashed into the schema version.
//!
//! **The kind is built, not copied** ([`kind_of`]). A field the ledger has an entry for takes its kind from that
//! entry's scale, range, sentinel and type: `categorical(n)` is [`Kind::Categorical`] with the description's `n`
//! classes, `flag` [`Kind::Flag`], a vector [`Kind::Vector`], or [`Kind::Point`] where the description names the space
//! it is a point of, and every other scale [`Kind::Number`]. Only a field with no ledger entry, a read-side quantity
//! derived at read with no presentation metadata of its own, carries its kind basis here ([`Own`]); a description that
//! carries one for a field the ledger describes is refused, so there is never a second copy.
//!
//! **Naming rules** ([`label_problems`]): a sentence-case noun phrase with no underscore and no 0-based id; a flag is a
//! question; anything that changes with the playhead ends in "now"; symbol and unit sit in their own slots, the symbol
//! with an ASCII fallback; bodies are numbered from 1.

use std::sync::OnceLock;

use crate::payload;
use crate::schema::{Bound, Entry, FieldType, Range, RangeState, Scale};

use super::{pair_names, shows_an_internal_id, Detail};

/// Where a class's colour comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swatch {
    /// The generated index palette's colour at this place.
    Index(u32),
    /// The outcome palette's, which colours a sample by its `state` and `detail` together; its colours are the
    /// palette source's declared defaults, never held here.
    Outcome,
}

/// One class of a categorical field: its stored code, what a person reads for it and its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub code: u32,
    pub name: &'static str,
    pub swatch: Swatch,
}

/// A magnitude field's polarity on the greyscale: which end is drawn white.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Magnitude {
    /// White is high.
    High,
    /// White is low, or early.
    Low,
}

/// The kind basis of a field the ledger has no entry for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Own {
    /// A yes-or-no value.
    Flag,
    /// A number on `scale` over `range`, declared by `citation`; with no citation the range is a gap.
    Number {
        scale: Scale,
        range: Range,
        citation: Option<&'static str>,
    },
    /// `k` components.
    Vector { k: u32 },
}

/// What a person reads for one readable field, and what the kind of its value is built from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Description {
    /// The read path, `ctx.sample.<id>` or `ctx.ic.<id>`.
    pub path: &'static str,
    pub label: &'static str,
    /// The symbol and its ASCII fallback.
    pub symbol: Option<(&'static str, &'static str)>,
    pub unit: Option<&'static str>,
    /// One of [`GROUPS`].
    pub group: &'static str,
    /// One line on what the value is.
    pub about: &'static str,
    /// Words a search matches besides the label, symbol and id.
    pub search: &'static [&'static str],
    /// A categorical field's classes, in code order.
    pub classes: &'static [Class],
    /// The space a vector field is a point of.
    pub point: Option<&'static str>,
    /// The kind basis of a field the ledger has no entry for.
    pub own: Option<Own>,
    /// The polarity of a magnitude field, drawn on the greyscale by default.
    pub magnitude: Option<Magnitude>,
}

/// A field's kind, what the window and the default colouring read.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Named classes; `not_set` is the code that means no class.
    Categorical {
        classes: &'static [Class],
        not_set: Option<u32>,
    },
    /// A yes-or-no value, with what each answer reads as.
    Flag { yes: &'static str, no: &'static str },
    /// A number on `scale` over `range`, in `unit`; `sentinel` is the value that means "not set".
    Number {
        scale: Scale,
        range: RangeState,
        unit: Option<&'static str>,
        sentinel: Option<f64>,
    },
    /// `k` components, not one point of a named space.
    Vector { k: u32 },
    /// A point of the named space.
    Point { space: &'static str },
}

/// A readable field: its description and its kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub description: &'static Description,
    pub kind: Kind,
}

impl Field {
    /// The id the code reads, the path's last part (`E_0`, `m0`).
    pub fn id(&self) -> &'static str {
        id_of(self.description.path)
    }

    /// Whether `search` passes it: the label, symbol, ASCII symbol, id, group or a search word holds the search's
    /// text, case aside; an empty search passes every field.
    pub fn passes(&self, search: &str) -> bool {
        let s = search.trim().to_lowercase();
        if s.is_empty() {
            return true;
        }
        let d = self.description;
        let hit = |t: &str| t.to_lowercase().contains(&s);
        hit(d.label)
            || hit(self.id())
            || hit(d.group)
            || d.symbol.is_some_and(|(u, a)| hit(u) || hit(a))
            || d.search.iter().any(|w| hit(w))
    }
}

/// The groups, in the order the picker shows them.
pub const GROUPS: [&str; 9] = [
    STATUS, TIME, ENERGY, ENCOUNTERS, SHAPE, CHAOS, EFFORT, PHASE, INITIAL,
];

const STATUS: &str = "Status and classification";
const TIME: &str = "Time";
const ENERGY: &str = "Energy and angular momentum";
const ENCOUNTERS: &str = "Close encounters";
const SHAPE: &str = "Shape and return";
const CHAOS: &str = "Chaos and mixing";
const EFFORT: &str = "Integrator effort";
const PHASE: &str = "Phase space";
const INITIAL: &str = "Initial conditions";

/// The prefix of a `SimState` member's read path.
pub const SAMPLE: &str = "ctx.sample.";
/// The prefix of an `ICDescriptor` member's read path.
pub const IC: &str = "ctx.ic.";

/// The read path of a field as the read side names it (`state`, `ic.m0`).
pub fn path_of(field: &str) -> String {
    match field.strip_prefix("ic.") {
        Some(ic) => format!("{IC}{ic}"),
        None => format!("{SAMPLE}{field}"),
    }
}

/// The id at the end of `path`.
pub fn id_of(path: &str) -> &str {
    path.strip_prefix(SAMPLE)
        .or_else(|| path.strip_prefix(IC))
        .unwrap_or(path)
}

const fn d(path: &'static str, label: &'static str, group: &'static str) -> Description {
    Description {
        path,
        label,
        symbol: None,
        unit: None,
        group,
        about: "",
        search: &[],
        classes: &[],
        point: None,
        own: None,
        magnitude: None,
    }
}

impl Description {
    const fn sym(mut self, symbol: &'static str, ascii: &'static str) -> Self {
        self.symbol = Some((symbol, ascii));
        self
    }
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = Some(unit);
        self
    }
    const fn about(mut self, about: &'static str) -> Self {
        self.about = about;
        self
    }
    const fn search(mut self, words: &'static [&'static str]) -> Self {
        self.search = words;
        self
    }
    const fn classes(mut self, classes: &'static [Class]) -> Self {
        self.classes = classes;
        self
    }
    const fn point(mut self, space: &'static str) -> Self {
        self.point = Some(space);
        self
    }
    const fn own(mut self, own: Own) -> Self {
        self.own = Some(own);
        self
    }
    const fn magnitude(mut self, m: Magnitude) -> Self {
        self.magnitude = Some(m);
        self
    }
}

/// The classes named `names`, each at its place as its code: drawn on the outcome palette where `outcome`, else each
/// at its own place on the generated index palette.
const fn indexed<const N: usize>(names: [&'static str; N], outcome: bool) -> [Class; N] {
    let mut out = [Class {
        code: 0,
        name: "",
        swatch: Swatch::Outcome,
    }; N];
    let mut i = 0;
    while i < N {
        out[i] = Class {
            code: i as u32,
            name: names[i],
            swatch: if outcome {
                Swatch::Outcome
            } else {
                Swatch::Index(i as u32)
            },
        };
        i += 1;
    }
    out
}

/// What a person reads for each of `payload::states()`, at its code.
const STATE_NAMES: [&str; payload::states().len()] = [
    "escape",
    "bounded",
    "collision",
    "running",
    "simulation failed",
    "decode failed",
];

/// `state`'s classes, at its codes (payload §2), drawn on the outcome palette.
pub const STATE_CLASSES: [Class; payload::states().len()] = indexed(STATE_NAMES, true);

/// `detail`'s class names: a body under escape and the pair opposite it under collision, then all three; a failure's
/// category otherwise, which the status names.
const fn detail_names() -> [&'static str; 4] {
    [
        concat!(body!(0), " / ", pair!(0)),
        concat!(body!(1), " / ", pair!(1)),
        concat!(body!(2), " / ", pair!(2)),
        "all three",
    ]
}

/// `detail`'s classes, drawn on the outcome palette.
pub const DETAIL_CLASSES: [Class; Detail::ALL.len()] = indexed(detail_names(), true);

/// `dmin_pair`'s classes, its pair ids by their bodies (its unset code is the ledger's sentinel).
pub const PAIR_CLASSES: [Class; pair_names().len()] = indexed(pair_names(), false);

/// `last_symbol`'s classes, the word's letters at their frozen codes (payload §3).
pub const SYMBOL_CLASSES: [Class; payload::symbols().len()] = indexed(payload::symbols(), false);

/// `[0, 1]`: a fraction of the horizon, by its definition.
const fn fraction() -> Range {
    Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Closed(1.0),
    }
}

/// `[0, ∞)`: a count.
const fn count() -> Range {
    Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    }
}

/// The whole part of the base-2 logarithm of a `u32`, `[0, 31]`.
const fn log2_of_u32() -> Range {
    Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Closed((u32::BITS - 1) as f64),
    }
}

/// The word's basis: its four `u32` codes.
const fn word_codes() -> Own {
    Own::Vector { k: 4 }
}

const fn number(range: Range, citation: &'static str) -> Own {
    Own::Number {
        scale: Scale::Lin,
        range,
        citation: Some(citation),
    }
}

/// Every readable field's description.
pub const DESCRIPTIONS: &[Description] = &[
    // Status and classification.
    d("ctx.sample.state", "Status now", STATUS)
        .classes(&STATE_CLASSES)
        .about("What has happened so far: escape, bounded, collision, still running, or a failure.")
        .search(&["outcome", "class", "basin"]),
    d("ctx.sample.detail", "Status detail", STATUS)
        .classes(&DETAIL_CLASSES)
        .about("Which body escaped or which pair collided; under a failure, its category.")
        .search(&["escaper", "pair", "outcome"]),
    d("ctx.sample.is_resolved_outcome", "Classified yet?", STATUS)
        .own(Own::Flag)
        .about("Yes once the status is escape, bounded or collision."),
    d("ctx.sample.is_running", "Still running?", STATUS)
        .own(Own::Flag)
        .about("Yes while the sample is still being marched."),
    d("ctx.sample.is_finished", "Finished?", STATUS)
        .own(Own::Flag)
        .about("Yes for every status but running, the reserved codes included."),
    d("ctx.sample.is_failed", "Failed?", STATUS)
        .own(Own::Flag)
        .about("Yes for a simulation or decode failure and the reserved codes; a step budget that ran out is not one."),
    // The plan's label, "Chazy latch I_max", holds an underscore; chose the id in the symbol slot, because labels have
    // none.
    d("ctx.sample.I_max", "Chazy latch level", STATUS)
        .sym("Iₘₐₓ", "I_max")
        .unit("half-octaves")
        .about("The Chazy latch: the largest moment of inertia so far, in half-octaves above its start I₀, at most 31.")
        .search(&["chazy", "inertia"]),
    d("ctx.sample.last_symbol", "Last word letter", STATUS)
        .classes(&SYMBOL_CLASSES)
        .about("The last letter written to the free-group word: a, A, b or B.")
        .search(&["symbol", "word", "braid"]),
    // The plan names no label for the word; chose one beside the letter it ends in, a vector of its four codes.
    d("ctx.sample.word", "Word now", STATUS)
        .own(word_codes())
        .about("The free-group word so far, packed in four codes; not a geometric vector.")
        .search(&["symbol", "braid", "free group"]),
    // Time.
    d("ctx.sample.t_end_step", "Steps completed", TIME)
        .sym("n_end", "n_end")
        .unit("steps")
        .magnitude(Magnitude::Low)
        .about("Macro-steps marched: final once the sample finishes, live while it runs.")
        .search(&["t_end", "time", "duration"]),
    d("ctx.sample.t_end_fraction", "Time reached", TIME)
        .sym("t_end/T", "t_end/T")
        .unit("fraction of T")
        .own(number(fraction(), "t_end_step over horizon_steps (payload §6)"))
        .about("The steps completed as a fraction of the horizon T.")
        .search(&["t_end", "time"]),
    // Energy and angular momentum.
    d("ctx.sample.E_0", "Initial energy", ENERGY)
        .sym("E₀", "E0")
        .unit("nbu")
        .about("The total energy at the start, K₀ + V₀.")
        .search(&["energy"]),
    d("ctx.sample.Lz_0", "Initial angular momentum", ENERGY)
        .sym("L_z,0", "Lz0")
        .unit("nbu")
        .about("The angular momentum at the start.")
        .search(&["angular momentum", "Lz"]),
    d("ctx.sample.energy_drift", "Energy drift now", ENERGY)
        .sym("ΔE", "dE")
        .unit("nbu")
        .about("The current energy minus the initial energy, H(r, p) − E₀.")
        .search(&["energy error", "conservation"]),
    d("ctx.sample.Lz_drift", "Angular-momentum drift now", ENERGY)
        .sym("ΔL_z", "dLz")
        .unit("nbu")
        .about("The current angular momentum minus the initial.")
        .search(&["angular momentum error", "conservation"]),
    d("ctx.sample.dE_reg_final", "Final energy drift", ENERGY)
        .sym("ΔE_end", "dE_end")
        .unit("nbu")
        .about("The energy drift at the last step, signed, from the regularised energy.")
        .search(&["energy error"]),
    d("ctx.sample.dE_reg_max", "Largest energy drift", ENERGY)
        .sym("max|ΔE|", "max|dE|")
        .unit("nbu")
        .about("The largest energy drift so far, from the regularised energy.")
        .search(&["energy error"]),
    d("ctx.sample.dE_max", "Largest energy drift, Cartesian", ENERGY)
        .sym("max|ΔE_cart|", "max|dE_cart|")
        .unit("nbu")
        .about("The largest Cartesian energy drift so far; a diagnostic only under regularisation.")
        .search(&["energy error"]),
    d("ctx.sample.dLz_max", "Largest angular-momentum drift", ENERGY)
        .sym("max|ΔL_z|", "max|dLz|")
        .unit("nbu")
        .about("The largest angular-momentum drift so far.")
        .search(&["angular momentum error"]),
    // Close encounters.
    d("ctx.sample.d_min", "Closest approach", ENCOUNTERS)
        .sym("d_min", "d_min")
        .unit("nbu")
        .about("The smallest separation of any pair so far.")
        .search(&["distance", "separation", "encounter"]),
    d("ctx.sample.dmin_pair", "Closest pair", ENCOUNTERS)
        .classes(&PAIR_CLASSES)
        .about("The pair whose separation was the closest approach.")
        .search(&["pair", "encounter"]),
    d("ctx.sample.t_dmin_step", "Step of closest approach", ENCOUNTERS)
        .unit("steps")
        .about("The macro-step at which the closest approach happened."),
    d("ctx.sample.t_dmin_fraction", "Closest-approach time", ENCOUNTERS)
        .sym("t_dmin/T", "t_dmin/T")
        .unit("fraction of T")
        .own(number(fraction(), "t_dmin_step over horizon_steps (payload §6)"))
        .about("The step of closest approach as a fraction of the horizon T."),
    // Shape and return.
    d("ctx.sample.n", "Shape now", SHAPE)
        .sym("n̂", "n_hat")
        .point("shape sphere")
        .about("The triangle's shape as a point on the shape sphere, size and rotation removed.")
        .search(&["shape sphere", "montgomery"]),
    d("ctx.sample.theta", "Shape longitude, unwrapped", SHAPE)
        .sym("θ̃", "theta")
        .unit("rad")
        .about("The shape's longitude on the shape sphere, unwrapped, so it counts turns.")
        .search(&["winding", "angle", "phase"]),
    d("ctx.sample.orbit_count", "Turns on the shape sphere", SHAPE)
        .unit("count")
        .own(number(count(), "⌊|θ̃| / 2π⌋ (payload §5)"))
        .about("Whole turns of the shape's longitude, ⌊|θ̃| / 2π⌋.")
        .search(&["winding", "orbits"]),
    d("ctx.sample.retrograde", "Turning clockwise on the shape sphere?", SHAPE)
        .own(Own::Flag)
        .about("Yes where the unwrapped longitude θ̃ is below zero; not the sign of L_z.")
        .search(&["winding", "sense"]),
    d("ctx.sample.departed", "Left the starting shape?", SHAPE)
        .about("Yes once the shape has moved away from where it started; closest return is read only then.")
        .search(&["closure", "return"]),
    d("ctx.sample.closure_min", "Closest return to the starting shape", SHAPE)
        .sym("min|n̂−n̂₀|", "min|n-n0|")
        .about("The nearest the shape has come back to its start since it left.")
        .search(&["closure", "periodic", "return"]),
    d("ctx.sample.closure_step", "Step of closest return", SHAPE)
        .unit("steps")
        .about("The macro-step of the closest return to the starting shape.")
        .search(&["closure"]),
    // Chaos and mixing.
    d("ctx.sample.ftle", "FTLE", CHAOS)
        .sym("λ", "lambda")
        .unit("1/time")
        .magnitude(Magnitude::High)
        .about("The finite-time Lyapunov exponent: how fast nearby starts separate.")
        .search(&["Lyapunov", "chaos"]),
    d("ctx.sample.ftle_valid", "FTLE valid?", CHAOS)
        .own(Own::Flag)
        .about("Yes where the FTLE can be read: its tier on, the sample not failed, a renormalisation done.")
        .search(&["Lyapunov"]),
    d("ctx.sample.S", "Benettin sum", CHAOS)
        .sym("S", "S")
        .about("The running sum of the shadow's log stretch factors, from which the FTLE is read.")
        .search(&["Lyapunov", "Benettin"]),
    d("ctx.sample.diffusion", "Shape spreading rate", CHAOS)
        .sym("dy/dt", "dy/dt")
        .unit("1/time")
        .magnitude(Magnitude::High)
        .about("The slope of the squared shape distance against time, from its running regression.")
        .search(&["diffusion", "mixing"]),
    d("ctx.sample.diffusion_slope_valid", "Spreading rate valid?", CHAOS)
        .own(Own::Flag)
        .about("Yes once enough steps have been taken for the spreading rate to be read.")
        .search(&["diffusion"]),
    d("ctx.sample.mean_y", "Mean squared shape distance", CHAOS)
        .sym("⟨y⟩", "<y>")
        .about("The time average of y, the squared chord on the shape sphere from the start.")
        .search(&["diffusion"]),
    d("ctx.sample.C_ty", "Spreading co-moment", CHAOS)
        .sym("C_ty", "C_ty")
        .about("The running co-moment of time and y that the spreading rate is read from.")
        .search(&["diffusion"]),
    d("ctx.sample.ensemble_spread", "Ensemble spread (per footprint)", CHAOS)
        .own(Own::Number {
            scale: Scale::Lin,
            range: Range::UNBOUNDED,
            citation: None,
        })
        .magnitude(Magnitude::High)
        .about("How far the ensemble copies of one footprint disagree; a footprint's value, not a sample's.")
        .search(&["ensemble", "uncertainty"]),
    // Integrator effort.
    d("ctx.sample.total_substeps", "Substeps, total", EFFORT)
        .sym("ΣN_sub", "sum N_sub")
        .unit("count")
        .about("Every substep the integrator has taken.")
        .search(&["work", "cost", "N_sub"]),
    d("ctx.sample.total_substeps_log2", "Substeps, total (log₂)", EFFORT)
        .unit("count")
        .own(number(log2_of_u32(), "⌊log₂⌋ of a u32 total (payload §6)"))
        .about("The whole part of the base-2 logarithm of the substep total.")
        .search(&["work", "cost"]),
    d("ctx.sample.saturated", "Hit the substep cap?", EFFORT)
        .about("Yes once any step needed the most substeps allowed.")
        .search(&["N_max", "saturation"]),
    d("ctx.sample.budget_exhausted", "Step budget ran out?", EFFORT)
        .about("Yes once the sample's step budget was spent before it finished.")
        .search(&["budget"]),
    d("ctx.sample.floor_hits", "Separation-floor hits", EFFORT)
        .unit("steps")
        .about("Steps at which a separation met the integrator's floor; saturated, it reads at least.")
        .search(&["floor"]),
    d("ctx.sample.cap_hits", "Entry-size cap hits", EFFORT)
        .unit("steps")
        .about("Steps at which the regularised entry size met its cap; saturated, it reads at least.")
        .search(&["cap"]),
    d("ctx.sample.interval_capped", "Interval step cap hit?", EFFORT)
        .about("Yes once an interval took the most steps allowed.")
        .search(&["cap", "interval"]),
    d("ctx.sample.coll_floor", "Collision-test floor", EFFORT)
        .unit("code")
        .about("The floor the collision test used, as a code: 2^(code − 41), from 1.")
        .search(&["collision", "floor"]),
    // Phase space.
    d("ctx.sample.r", "Positions now", PHASE)
        .sym("r", "r")
        .unit("nbu")
        .about("The three bodies' positions in the centre-of-mass frame, x and y each.")
        .search(&["position"]),
    d("ctx.sample.p", "Momenta now", PHASE)
        .sym("p", "p")
        .unit("nbu")
        .about("The three bodies' momenta in the centre-of-mass frame, x and y each.")
        .search(&["momentum"]),
    d("ctx.sample.r_sh", "Shadow positions now", PHASE)
        .about("The Benettin shadow's positions, a nearby start marched beside the sample.")
        .search(&["shadow", "Lyapunov"]),
    d("ctx.sample.p_sh", "Shadow momenta now", PHASE)
        .about("The Benettin shadow's momenta, a nearby start marched beside the sample.")
        .search(&["shadow", "Lyapunov"]),
    // Initial conditions.
    d("ctx.ic.m0", "Mass of body 1", INITIAL)
        .sym("m₁", "m1")
        .about("Body 1's mass, a fraction of the total.")
        .search(&["mass"]),
    d("ctx.ic.m1", "Mass of body 2", INITIAL)
        .sym("m₂", "m2")
        .about("Body 2's mass, a fraction of the total.")
        .search(&["mass"]),
    d("ctx.ic.m2", "Mass of body 3", INITIAL)
        .sym("m₃", "m3")
        .about("Body 3's mass, a fraction of the total.")
        .search(&["mass"]),
    d("ctx.ic.q_mass", "Mass ratio, bodies 1–2", INITIAL)
        .sym("q", "q")
        .about("The smaller of bodies 1 and 2's masses over the larger.")
        .search(&["mass"]),
    d("ctx.ic.rho_mag", "Inner-pair size", INITIAL)
        .sym("|ρ̃|", "|rho|")
        .about("The mass-weighted separation of bodies 1 and 2, with the outer size squared summing to 1.")
        .search(&["jacobi", "rho"]),
    d("ctx.ic.lambda_mag", "Outer size", INITIAL)
        .sym("|λ̃|", "|lambda|")
        .about("The mass-weighted distance of body 3 from the inner pair's centre of mass.")
        .search(&["jacobi", "lambda"]),
    d("ctx.ic.rho_ratio", "Size ratio", INITIAL)
        .sym("|ρ̃|/|λ̃|", "|rho|/|lambda|")
        .about("The inner-pair size over the outer size.")
        .search(&["jacobi", "hierarchy"]),
    d("ctx.ic.rho_angle", "Angle between ρ and λ", INITIAL)
        .unit("rad")
        .about("The signed angle from the inner-pair vector to the outer one.")
        .search(&["jacobi", "angle"]),
    d("ctx.ic.K_0", "Initial kinetic energy", INITIAL)
        .sym("K₀", "K0")
        .unit("nbu")
        .search(&["energy"]),
    d("ctx.ic.V_0", "Initial potential energy", INITIAL)
        .sym("V₀", "V0")
        .unit("nbu")
        .search(&["energy"]),
    d("ctx.ic.virial_ratio", "Virial ratio", INITIAL)
        .sym("2K₀/|V₀|", "2K0/|V0|")
        .about("Twice the initial kinetic energy over the size of the potential energy.")
        .search(&["energy", "virial"]),
    d("ctx.ic.r_min_pair_0", "Smallest initial separation", INITIAL)
        .sym("r_min,0", "rmin0")
        .unit("nbu")
        .about("The smallest separation of any pair at the start.")
        .search(&["distance", "separation"]),
];

/// Every readable field's read path: each read-side member, stored or derived, and each initial-condition member. The
/// word's components (`word.x` …) are parts of `word`, not fields of their own.
pub fn readable() -> Vec<String> {
    let l = crate::layout();
    let entries = crate::gen::validate(&l).unwrap_or_default();
    crate::gen::read::fields(&l.words, &entries)
        .into_iter()
        .filter(|f| !f.starts_with("word."))
        .map(|f| path_of(&f))
        .collect()
}

/// `d`'s kind, built from the ledger's `entry` for the field where there is one, and from `d`'s own basis where there
/// is none; or why it has none.
pub fn kind_of(d: &'static Description, entry: Option<&Entry>) -> Result<Kind, String> {
    let path = d.path;
    let categorical = |n: u32| {
        if d.classes.len() != n as usize {
            return Err(format!(
                "`{path}` is categorical with {n} classes but its description names {}",
                d.classes.len()
            ));
        }
        if d.classes
            .iter()
            .enumerate()
            .any(|(i, c)| c.code != i as u32)
        {
            return Err(format!(
                "`{path}`'s classes are not at codes 0 to {}",
                n - 1
            ));
        }
        Ok(())
    };
    let kind = match (entry, d.own) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "`{path}` carries a kind of its own, but the ledger describes it: a second copy"
            ))
        }
        (None, None) => {
            return Err(format!(
                "`{path}` has no ledger entry and no kind of its own"
            ))
        }
        (Some(e), None) => match (&e.ty, e.scale) {
            (FieldType::Vector { k, .. }, _) => match d.point {
                Some(space) if *k == 3 => Kind::Point { space },
                Some(_) => return Err(format!("`{path}` is a point of {k} components, not 3")),
                None => Kind::Vector { k: *k },
            },
            (_, Scale::Categorical(n)) => {
                categorical(n)?;
                Kind::Categorical {
                    classes: d.classes,
                    not_set: e.sentinel.map(|s| s as u32),
                }
            }
            (_, Scale::Flag) => Kind::Flag {
                yes: "yes",
                no: "no",
            },
            (_, scale) => Kind::Number {
                scale,
                range: e.range_state(),
                unit: d.unit,
                sentinel: e.sentinel,
            },
        },
        (None, Some(own)) => match own {
            Own::Flag => Kind::Flag {
                yes: "yes",
                no: "no",
            },
            Own::Vector { k } => Kind::Vector { k },
            Own::Number {
                scale,
                range,
                citation,
            } => Kind::Number {
                scale,
                range: match citation {
                    Some(citation) => RangeState::Declared { range, citation },
                    None => RangeState::Gap,
                },
                unit: d.unit,
                sentinel: None,
            },
        },
    };
    if !matches!(kind, Kind::Categorical { .. }) && !d.classes.is_empty() {
        return Err(format!("`{path}` names classes but is not categorical"));
    }
    if !matches!(kind, Kind::Point { .. }) && d.point.is_some() {
        return Err(format!("`{path}` names a space but is no vector of 3"));
    }
    Ok(kind)
}

/// What is wrong with `label` as a label, empty where nothing is: no underscore, no internal id, sentence case, at most
/// [`label_max`] characters, and a question exactly where `flag`.
pub fn label_problems(label: &str, flag: bool) -> Vec<String> {
    let mut out = Vec::new();
    if label.contains('_') {
        out.push(format!("`{label}` holds an underscore"));
    }
    if shows_an_internal_id(label) {
        out.push(format!("`{label}` shows an internal id"));
    }
    if !label.chars().next().is_some_and(char::is_uppercase) {
        out.push(format!("`{label}` does not start with a capital"));
    }
    if label.chars().count() > label_max() {
        out.push(format!(
            "`{label}` is longer than {} characters",
            label_max()
        ));
    }
    if flag != label.ends_with('?') {
        out.push(if flag {
            format!("`{label}` is a flag but not a question")
        } else {
            format!("`{label}` is a question but not a flag")
        });
    }
    out
}

/// The longest label, in characters: a naming rule, not a register constant.
pub const fn label_max() -> usize {
    40
}

/// What is wrong with `descriptions` as the descriptions of the fields `readable`, by the ledger's `entries`: each
/// readable field described exactly once, each description naming a readable field, each kind built, labels unique and
/// well formed, each group one of [`GROUPS`]. Empty where nothing is.
pub fn problems(
    descriptions: &'static [Description],
    readable: &[String],
    entries: &[Entry],
) -> Vec<String> {
    let mut out = Vec::new();
    for path in readable {
        let n = descriptions.iter().filter(|d| d.path == path).count();
        if n != 1 {
            out.push(format!("`{path}` has {n} descriptions, not one"));
        }
    }
    for (i, d) in descriptions.iter().enumerate() {
        if !readable.iter().any(|p| p == d.path) {
            out.push(format!(
                "`{}` is described but is no readable field",
                d.path
            ));
        }
        if descriptions[..i].iter().any(|o| o.label == d.label) {
            out.push(format!("the label `{}` is given twice", d.label));
        }
        if !GROUPS.contains(&d.group) {
            out.push(format!(
                "`{}`'s group `{}` is none of the groups",
                d.path, d.group
            ));
        }
        let entry = entries.iter().find(|e| e.name == id_of(d.path));
        match kind_of(d, entry) {
            Ok(kind) => out.extend(label_problems(d.label, matches!(kind, Kind::Flag { .. }))),
            Err(why) => out.push(why),
        }
    }
    out
}

/// A field a person would look for that nothing in the payload gives: listed as absent, never made up from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Absent {
    pub label: &'static str,
    /// One of [`GROUPS`].
    pub group: &'static str,
    /// The readable field that says the most of what it would, by its read path.
    pub instead: &'static str,
}

/// The fields the payload lacks.
pub const ABSENT: [Absent; 4] = [
    Absent {
        label: "Escaping body",
        group: STATUS,
        instead: "ctx.sample.detail",
    },
    Absent {
        label: "Escape direction",
        group: STATUS,
        instead: "ctx.sample.state",
    },
    Absent {
        label: "Eight-class word",
        group: SHAPE,
        instead: "ctx.sample.last_symbol",
    },
    Absent {
        label: "Continuous time to event",
        group: TIME,
        instead: "ctx.sample.t_end_step",
    },
];

/// The [`ABSENT`] fields whose label or group holds `search`, case aside.
pub fn absent(search: &str) -> impl Iterator<Item = &'static Absent> {
    let s = search.trim().to_lowercase();
    ABSENT.iter().filter(move |a| {
        [a.label, a.group]
            .iter()
            .any(|t| t.to_lowercase().contains(&s))
    })
}

/// Every readable field, its description and its kind, in the table's order; refused where [`problems`] finds any.
pub fn fields() -> Result<&'static [Field], String> {
    static FIELDS: OnceLock<Result<Vec<Field>, String>> = OnceLock::new();
    FIELDS
        .get_or_init(|| {
            let l = crate::layout();
            let entries = crate::gen::validate(&l).map_err(|e| e.to_string())?;
            let wrong = problems(DESCRIPTIONS, &readable(), &entries);
            if !wrong.is_empty() {
                return Err(wrong.join("; "));
            }
            DESCRIPTIONS
                .iter()
                .map(|d| {
                    let entry = entries.iter().find(|e| e.name == id_of(d.path));
                    Ok(Field {
                        description: d,
                        kind: kind_of(d, entry)?,
                    })
                })
                .collect()
        })
        .as_ref()
        .map(Vec::as_slice)
        .map_err(Clone::clone)
}

/// The readable field `field` names: its read path (`ctx.sample.state`), or its name as the read side gives it
/// (`state`, `ic.m0`).
pub fn field(field: &str) -> Option<&'static Field> {
    let path = if field.starts_with(SAMPLE) || field.starts_with(IC) {
        field.to_owned()
    } else {
        path_of(field)
    };
    fields().ok()?.iter().find(|f| f.description.path == path)
}

/// The readable field a picker's or a ramp's field name `name` is: [`field`]'s, else the initial-condition member's of
/// that name. A field ramp names its fields by ledger entry, an initial condition's with no `ic.` (`m0`).
pub fn named(name: &str) -> Option<&'static Field> {
    field(name).or_else(|| field(&format!("ic.{name}")))
}
