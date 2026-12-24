//! The constants register (dd_generation_root §3.8, "The constants register"): every settled constant is declared
//! once, here, with its value, its admissibility class (philosophy §4.2) and a citation of where it was measured or
//! derived (INDEX, "The evidence base"). A threshold on a quantity spanning decades also records its relative basis:
//! the observed distribution or the measured gap it was set from (pitfalls §3). [`gate`] refuses a register with an
//! entry missing any of these, naming the constant; `cargo xtask codegen` runs it before generating ([`crate::gen`]).
//! Code in the physics and engine crates reads its numbers from here, which `cargo xtask lint constants` checks.
//!
//! **Provisional entries** (R-427; REQ-SYS-081). A value the corpus leaves open may be entered with its proposed
//! number or threshold, marked `provisional` until a gate, a milestone's, and citing its calibration requirement
//! (R-71, R-182). It is read like any other entry ([`ConstantBuilder::number`]), never through a function standing in
//! for it (REQ-SYS-082). [`provisional_until`] lists the entries a gate's report gives, and an entry still marked
//! blocks its gate. The mark is not hashed into the schema version, as the citation is not ([`crate::version`]).

use crate::gen::GenError;

/// A constant's value (§3.8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// A settled number.
    Exact(f64),
    /// A settled threshold: the entry must record its [`RelativeBasis`].
    Threshold(f64),
    /// Not settled: a calibration requirement, which the citation names, until the human confirms the value (R-71).
    Calibration,
}

/// Why a constant is admissible (philosophy §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admissibility {
    /// Bounded by its own achievable maximum.
    AchievableMaximum,
    /// Fixed by a conservation law.
    ConservationLaw,
    /// Expressed in canonical units.
    CanonicalUnits,
}

/// Where a constant was measured or derived (INDEX, "The evidence base").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Citation {
    /// A section of the corpus: `file` from the repository root and the section's heading.
    Corpus {
        file: &'static str,
        section: &'static str,
    },
    /// A prin-rs `FINDINGS.md`, `README.md` or `results/` path at a prin-rs commit (R-159).
    PrinRs {
        commit: &'static str,
        path: &'static str,
    },
    /// The id of the calibration requirement that will settle the value (R-71).
    Calibration(&'static str),
}

/// A population in an observed distribution: its name, the closed range `[lo, hi]` of its values, and how many of
/// the distribution's observations it holds. A population is well formed when its ends are finite, `lo ≤ hi`, and
/// `count ≥ 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Population {
    pub name: &'static str,
    pub lo: f64,
    pub hi: f64,
    pub count: u64,
}

/// What a threshold was set from (pitfalls §3: "Set thresholds from the observed distribution, or from a measured
/// gap"). Either way the threshold sits between populations: at least one wholly below it, at least one wholly above
/// it, and none containing it (R-250).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RelativeBasis {
    /// The observed distribution at `source`: the populations it shows, and the percentile the threshold sits at.
    /// The percentile is derived from the populations' counts ([`percentile_below`]); the recorded one must equal it.
    Distribution {
        source: Citation,
        percentile: f64,
        populations: &'static [Population],
    },
    /// A gap measured at `source` between the population `below` and the population `above`.
    Gap {
        source: Citation,
        below: Population,
        above: Population,
    },
}

/// A complete register entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constant {
    pub name: &'static str,
    pub value: Value,
    pub class: Admissibility,
    pub citation: Citation,
    pub relative_basis: Option<RelativeBasis>,
    /// The gate until which the value is a proposal, if it is one (R-427).
    pub provisional: Option<&'static str>,
}

/// A register entry as written: each key is `None` until set. `relative_basis` is required of a threshold only;
/// `provisional` is set only on a proposed value (R-427): the milestone, `M0` … `M8`, whose gate confirms it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstantBuilder {
    pub name: &'static str,
    pub value: Option<Value>,
    pub class: Option<Admissibility>,
    pub citation: Option<Citation>,
    pub relative_basis: Option<RelativeBasis>,
    pub provisional: Option<&'static str>,
}

/// The milestones whose gates exist, in order: `plan/MILESTONES.md`'s gate blocks, `<!-- gate:M0 -->` to
/// `<!-- gate:M8 -->`. xtask's `milestones_are_the_plans_gate_blocks` test holds this list to that file, so the plan
/// stays its one source.
pub const MILESTONES: &[&str] = &["M0", "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8"];

/// Whether `gate` names an existing milestone's gate: one of [`MILESTONES`], exactly (no leading zeros, no case
/// change, no milestone past the plan's last).
pub fn is_milestone(gate: &str) -> bool {
    MILESTONES.contains(&gate)
}

impl ConstantBuilder {
    /// The number of this entry, settled or provisional, for code to read at compile time; a build error if it has
    /// none.
    pub const fn number(&self) -> f64 {
        match self.value {
            Some(Value::Exact(v)) | Some(Value::Threshold(v)) => v,
            _ => panic!("the register entry has no settled number"),
        }
    }

    /// The complete entry, or a line naming the constant and what is missing or wrong.
    pub fn build(&self) -> Result<Constant, String> {
        let name = self.name;
        let missing = |key| format!("constant `{name}` has no `{key}` (dd_generation_root §3.8)");
        let value = self.value.ok_or_else(|| missing("value"))?;
        let class = self.class.ok_or_else(|| missing("class"))?;
        let citation = self.citation.ok_or_else(|| missing("citation"))?;
        let pending = matches!(value, Value::Calibration);
        let calibration = matches!(citation, Citation::Calibration(_));
        match self.provisional {
            Some(gate) => check_provisional(name, gate, pending, calibration)?,
            None if pending != calibration => {
                return Err(format!(
                    "constant `{name}`: a value is pending exactly when the citation is its calibration requirement \
                     (R-71)"
                ))
            }
            None => {}
        }
        if let Value::Exact(v) | Value::Threshold(v) = value {
            if !v.is_finite() {
                return Err(format!(
                    "constant `{name}` = {v} is not finite (dd_generation_root §3.8)"
                ));
            }
        }
        if let Value::Threshold(v) = value {
            let basis = self.relative_basis.ok_or_else(|| {
                format!(
                    "threshold `{name}` has no relative basis: set it from the observed distribution or a measured \
                     gap (pitfalls §3)"
                )
            })?;
            check_basis(name, v, &basis)?;
        }
        Ok(Constant {
            name,
            value,
            class,
            citation,
            relative_basis: self.relative_basis,
            provisional: self.provisional,
        })
    }
}

/// `Ok` if the entry `name`, marked provisional until `gate`, is a well-formed proposal (R-427): `gate` names a
/// milestone, the value is a number or threshold, not `calibration` (`pending`), and the citation is the value's
/// calibration requirement (`calibration`). Otherwise a line naming the constant and what is wrong.
fn check_provisional(
    name: &str,
    gate: &str,
    pending: bool,
    calibration: bool,
) -> Result<(), String> {
    if !is_milestone(gate) {
        return Err(format!(
            "provisional constant `{name}` names no gate: `{gate}` is not a milestone, `M0` … (R-427)"
        ));
    }
    if pending {
        return Err(format!(
            "provisional constant `{name}` has no proposed value: its value is `calibration` (R-427)"
        ));
    }
    if !calibration {
        return Err(format!(
            "provisional constant `{name}` does not cite its calibration requirement (R-427)"
        ));
    }
    Ok(())
}

/// The names of the entries of `register` marked provisional until `gate`, in register order: the entries that
/// gate's report lists, each of which blocks the gate while it is so marked (R-427; dd_generation_root §3.8).
pub fn provisional_until(register: &[ConstantBuilder], gate: &str) -> Vec<&'static str> {
    register
        .iter()
        .filter(|k| k.provisional == Some(gate))
        .map(|k| k.name)
        .collect()
}

/// The percentile of the distribution `populations` at the threshold `v`: the share of its observations, in percent,
/// held by the populations wholly below `v` (R-250). It is `100 · below / total`, computed as one division of the
/// integer counts, so a recorded percentile equal to that quotient compares equal.
pub fn percentile_below(v: f64, populations: &[Population]) -> f64 {
    let total: u64 = populations.iter().map(|p| p.count).sum();
    let below: u64 = populations
        .iter()
        .filter(|p| p.hi < v)
        .map(|p| p.count)
        .sum();
    (100 * below) as f64 / total as f64
}

/// `Err` naming the threshold `name` and the population `p` if `p` is not well formed: finite ends, `lo ≤ hi`,
/// `count ≥ 1`.
fn check_population(name: &str, p: &Population) -> Result<(), String> {
    if !(p.lo.is_finite() && p.hi.is_finite() && p.lo <= p.hi && p.count >= 1) {
        return Err(format!(
            "threshold `{name}`: its population `{}` = [{}, {}] with count {} needs finite ends, lo ≤ hi and \
             count ≥ 1 (dd_generation_root §3.8)",
            p.name, p.lo, p.hi, p.count
        ));
    }
    Ok(())
}

/// `Ok` if the finite threshold `v` sits between populations of `basis` (R-250): each population is well formed,
/// none contains `v`, at least one lies wholly below and one wholly above it, a `gap` threshold lies inside its gap,
/// and a `distribution`'s recorded percentile equals the one its counts give. Otherwise a line naming the threshold
/// and what is wrong.
fn check_basis(name: &str, v: f64, basis: &RelativeBasis) -> Result<(), String> {
    let populations = match basis {
        RelativeBasis::Distribution { populations, .. } => populations.to_vec(),
        RelativeBasis::Gap { below, above, .. } => vec![*below, *above],
    };
    for p in &populations {
        check_population(name, p)?;
    }
    if let Some(p) = populations.iter().find(|p| p.lo <= v && v <= p.hi) {
        return Err(format!(
            "threshold `{name}` = {v} lies inside the range [{}, {}] of the population `{}`, at whatever percentile \
             (pitfalls §3; R-250)",
            p.lo, p.hi, p.name
        ));
    }
    let below = populations.iter().filter(|p| p.hi < v).count();
    let above = populations.iter().filter(|p| v < p.lo).count();
    if below == 0 || above == 0 {
        return Err(format!(
            "threshold `{name}` = {v} does not sit between populations: {below} of its basis's lie wholly below it \
             and {above} wholly above; it needs at least one of each (R-250)"
        ));
    }
    match basis {
        RelativeBasis::Gap { below, above, .. } if !(below.hi < v && v < above.lo) => Err(format!(
            "threshold `{name}` = {v} is not inside the measured gap ({}, {}) between `{}` and `{}` (pitfalls §3)",
            below.hi, above.lo, below.name, above.name
        )),
        RelativeBasis::Distribution {
            percentile,
            populations,
            ..
        } if *percentile != percentile_below(v, populations) => Err(format!(
            "threshold `{name}` records the {percentile}th percentile, but its populations' counts put it at the \
             {}th (R-250)",
            percentile_below(v, populations)
        )),
        _ => Ok(()),
    }
}

/// The generation gate: every entry of `register` built, or generation refused with a line naming each constant
/// that is incomplete or whose threshold has no admissible relative basis.
pub fn gate(register: &[ConstantBuilder]) -> Result<Vec<Constant>, GenError> {
    let (built, refused): (Vec<_>, Vec<_>) = register
        .iter()
        .map(ConstantBuilder::build)
        .partition(Result::is_ok);
    if refused.is_empty() {
        Ok(built.into_iter().map(Result::unwrap).collect())
    } else {
        Err(GenError::Constants(
            refused.into_iter().filter_map(Result::err).collect(),
        ))
    }
}

const PAYLOAD: &str = "docs/design/principia_dd_simstate_payload.md";

/// A settled number, admissible as bounded by its own achievable maximum, with its citation.
const fn maximum(name: &'static str, value: f64, citation: Citation) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::AchievableMaximum),
        citation: Some(citation),
        relative_basis: None,
        provisional: None,
    }
}

/// The dispatch limit on `horizon_steps = ⌈T/dt_macro⌉`: the greatest step count the exact u16 `times` holds; dispatch
/// refuses a configuration over it.
pub const HORIZON_STEPS_MAX: ConstantBuilder = maximum(
    "horizon_steps_max",
    65535.0,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-86 — The payload doc governs the eight payload items *(closes RQ-37)*",
    },
);

/// The free-group word's capacity in symbols: 1 + ⌊(121 − 2)/log₂3⌋, the most the 121-bit mixed-radix payload holds.
pub const FGW_CAPACITY: ConstantBuilder = maximum(
    "fgw_capacity",
    76.0,
    Citation::Corpus {
        file: PAYLOAD,
        section: "3. The word buffer — `free_group_word`",
    },
);

/// The word's truncation sentinel: `length_raw = 127`, the greatest value of the 7-bit length field.
pub const FGW_LENGTH_SENTINEL: ConstantBuilder = maximum(
    "fgw_length_sentinel",
    127.0,
    Citation::Corpus {
        file: PAYLOAD,
        section: "3. The word buffer — `free_group_word`",
    },
);

/// The most branch-cut crossings one accepted substep holds: one per cut, as a crossing is a sign change of a cut's
/// signed distance between the segment's two endpoints (dd_simstate_payload §3, the half-open sign convention), and the
/// word's generators `a` and `b` are two branch cuts (symbolic_dynamics_contract §1). The capacity of the march's
/// per-substep crossing list (`kernel::word::SubstepCrossings`), each slot reached by a constant index.
pub const MAX_CROSSINGS_PER_SUBSTEP: ConstantBuilder = maximum(
    "max_crossings_per_substep",
    2.0,
    Citation::Corpus {
        file: "docs/contracts/principia_symbolic_dynamics_contract.md",
        section: "1. Generator ↔ branch-cut convention",
    },
);

/// binary16's greatest finite value: the pack clamp, ±65504, applied before `pack2x16float`.
pub const F16_FINITE_MAX: ConstantBuilder = maximum(
    "f16_finite_max",
    65504.0,
    Citation::Corpus {
        file: PAYLOAD,
        section: "1. `SimState` — the hot struct",
    },
);

/// binary16's smallest positive subnormal, 2⁻²⁴: the floor a valid `d_min` below it is stored as (bits `0x0001`), so
/// 0.0 never appears (R-271). Admissible as the format's achievable extreme (R-278; dd_generation_root §3.8).
pub const F16_MIN_SUBNORMAL: ConstantBuilder = maximum(
    "f16_min_subnormal",
    1.0 / 16_777_216.0,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-271 — `d_min`'s unset value is +inf; stored values never reach 0.0 *(closes RQ-163, amends payload §1)*",
    },
);

/// `2³²`, the end of `u32`'s range: the least value a float holding a count may not be cast to `u32` from. A float is
/// clamped into `u32`'s range in its own type before the cast, as an out-of-range float-to-unsigned conversion is
/// undefined on the GPU (gpu_determinism_note § "The discipline", rule 3): `kernel::driver::advance::Count::whole`
/// reads it at each width, through the generated `U32_RANGE_END_F32` and its greatest float below, `U32_TOP_F32`
/// (`2³² − 2⁸`) and `U32_TOP_F64` (`2³² − 1`, `u32::MAX`). Admissible as the format's achievable extreme.
pub const U32_RANGE_END: ConstantBuilder = maximum(
    "u32_range_end",
    4_294_967_296.0,
    Citation::Corpus {
        file: "docs/notes/principia_gpu_determinism_note.md",
        section: "The discipline (each rule = one measured failure)",
    },
);

/// The floats a backend's f32 `sqrt` may be off the correctly rounded one, 6: WGSL gives `sqrt` `inverseSqrt`'s 2 ulp and
/// the reciprocal's 2.5, under 5 floats, and reading the start as an integer truncates it by one more.
/// `kernel::exact::root` corrects a start this far off to the root by integer residuals, twice as many steps down and up
/// as floats, since a float above a power of two is two integers of the root's scale. Admissible as the format's
/// achievable extreme: a count of floats, no unit.
pub const EXACT_ROOT_START_FLOATS: ConstantBuilder = maximum(
    "exact_root_start_floats",
    6.0,
    Citation::Corpus {
        file: "docs/notes/principia_gpu_determinism_note.md",
        section: "The discipline (each rule = one measured failure)",
    },
);

/// The samples in one chunk of a quad's forward table, 1024: the unit one thread fills at a time when the CPU builds
/// the table (R-926 item 6; `engine::forward_table`, TASK-M2-89). A scheduling unit, chosen before any run (applied per
/// R-369): which thread evaluates a sample changes nothing it writes, so the table is bitwise the same at any chunk
/// size, and it is no physical value and no calibration (R-71). Admissible as expressed in canonical units: a sample
/// count, no unit.
pub const FORWARD_TABLE_CHUNK: ConstantBuilder = ConstantBuilder {
    name: "forward_table_chunk",
    value: Some(Value::Exact(1024.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-926 — The new chart system: a chart is a map from named coordinates to a system state and a time, composed with a flat window of a centre and a basis, every view edit an edit of the window and an axis change a tilt to 90°; time the last coordinate of every map, the playhead the window's centre along it; a morph a blend of two charts' states, linear in masses, momenta and time and a slerp on shape, exact at both ends, navigated by one pixel-space edit on both ends; the lock one constraint, \"this pixel shows this system\", re-solved; the CPU evaluates charts in f64 and the GPU only integrates records, with no chart code in the integrator; per-quad forward tables and no inverse on that path; a backwards table with a table search fallback for the fragment's needs only; no refusal path; three slope tiers; table debug views; a small quad's one-cell table the linearised decoder *(supersedes R-839; amends R-842; refines R-902)*",
    }),
    relative_basis: None,
    provisional: None,
};

/// The survey's quad side `N`, 8: each layer-0 quad of the flat grid is `N × N` texels, dispatched as one workgroup of
/// `N² = 64` threads, one per texel (`engine::flat_grid`; the kernel's survey entry is `threads(64)`). A dispatch
/// shape, no physical value: which lane marches a sample changes nothing it writes. Admissible as expressed in
/// canonical units: a texel count, no unit.
pub const SURVEY_QUAD_SIDE: ConstantBuilder = ConstantBuilder {
    name: "survey_quad_side",
    value: Some(Value::Exact(8.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_systems_architecture.md",
        section: "5.5 THE DISPATCH SHAPE — one thread per texel, one dispatch per ensemble copy",
    }),
    relative_basis: None,
    provisional: None,
};

/// The side of one tile of the GPU survey's march, 64: a tile is `64² = 4096` slots, each tile's segment of the
/// live-slot list one dispatch, the tiles one after another (`engine::flat_grid`). Measured on the Mac's Metal against
/// 128 and 256 on the same lanes, the fastest kept. A dispatch shape, no physical value: which dispatch marches a slot
/// changes nothing it writes. Admissible as expressed in canonical units: a slot count, no unit.
pub const SURVEY_TILE_SIDE: ConstantBuilder = ConstantBuilder {
    name: "survey_tile_side",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_one_march.md",
        section: "Register and spill work",
    }),
    relative_basis: None,
    provisional: None,
};

/// The march's worker threads, 4: the quad jobs `engine::quadtree::march` runs at once, each on its own thread, the CPU
/// backend's own pool marching its lanes. It matches the planner's default of jobs in flight, so every job the planner
/// submits has a worker. A scheduling bound, no physical value: which thread marches a quad changes no bit it holds.
/// Admissible as expressed in canonical units: a thread count.
pub const MARCH_WORKERS: ConstantBuilder = ConstantBuilder {
    name: "march_workers",
    value: Some(Value::Exact(4.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_scheduler_contract.md",
        section: "Part 6 — The settled policy",
    }),
    relative_basis: None,
    provisional: None,
};

/// The quads the GPU's source marches at once, 2: each has one dispatch round on the device at a time, so this many rounds
/// at most are queued there ahead of a frame's own draw (`engine::quadtree::gpu`). The smallest number in the policy's 1
/// to 4 within 5% of the best throughput of them on a software adapter (`engine/examples/gpu_in_flight.rs`): more only
/// make a moved view wait longer. A scheduling bound, no physical value: each quad is marched
/// in buffers of its own, and which are marched together changes no bit of any. Provisional: to be
/// measured on a GPU. Admissible as expressed in canonical units: a job count.
pub const GPU_JOBS_IN_FLIGHT: ConstantBuilder = ConstantBuilder {
    name: "gpu_jobs_in_flight",
    value: Some(Value::Exact(2.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "scheduler_contract Part 6: the job limit within 1 to 4, by throughput and pan latency on a GPU",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// How long a worker thread sleeps between asking whether a GPU readback is in, 100 µs (`engine::dispatch::readback`).
/// Sleeping holds no lock of the device, which waiting in the driver would. A schedule, no physical value: it changes
/// when words are read, never the words. Admissible as expressed in canonical units: a count of microseconds.
pub const READBACK_POLL_MICROS: ConstantBuilder = ConstantBuilder {
    name: "readback_poll_micros",
    value: Some(Value::Exact(100.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_caching_contract.md",
        section: "Part 6 — The responsiveness invariant: the main thread never waits",
    }),
    relative_basis: None,
    provisional: None,
};

/// The measurement path's grid, 256 samples a side of the region (`engine::dispatch::measure`): a share of its 65,536
/// samples has a standard error of at most 0.2 %. A resolution, no physical value: each sample is a whole simulation
/// whatever the grid. Admissible as expressed in canonical units: a sample count.
// The plan is unclear here; chose 256 because the Measure tool's finest level but one is as fine.
pub const MEASURE_GRID_SIDE: ConstantBuilder = ConstantBuilder {
    name: "measure_grid_side",
    value: Some(Value::Exact(256.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_scheduler_contract.md",
        section: "Part 2 — Refinement density is not probability density (enforced here, because this is where it would break)",
    }),
    relative_basis: None,
    provisional: None,
};

/// The side of one quad of the measurement path's grid, 64 samples: one dispatch of the GPU survey, so each round of a
/// measurement is one dispatch between the view's. A dispatch shape, no physical value. Admissible as expressed in
/// canonical units: a sample count.
pub const MEASURE_QUAD_SIDE: ConstantBuilder = ConstantBuilder {
    name: "measure_quad_side",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_scheduler_contract.md",
        section: "Part 2 — Refinement density is not probability density (enforced here, because this is where it would break)",
    }),
    relative_basis: None,
    provisional: None,
};

/// The byte budget of the marches a quad source keeps between landings, 640 MiB (`engine::quadtree::march`): past it the
/// marches least useful to the view are dropped, and their quads march from 0 when next asked for. The refined view of a
/// 1024² figure at `N = 64` with 3 copies beside each quad is up to 84 marches (1 + 4 + 16 quads of 4 planes), each asked
/// on at every landing: 623 MiB at the 7.4 MiB a CPU march takes on a Mac, whose locks each hold 64 bytes more than
/// elsewhere, and 135 MiB at the GPU survey's 1.6. Don't set it under that view's: its quads past the budget march from
/// 0 at every landing. A memory bound, no physical value: a march begun again gives the same records. Admissible as expressed in canonical units: a byte count.
// The plan is unclear here; chose a budget of the marches' own beside the quad cache's.
pub const KEPT_MARCH_BYTES: ConstantBuilder = ConstantBuilder {
    name: "kept_march_bytes",
    value: Some(Value::Exact(671_088_640.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.2a Budgeting before allocating",
    }),
    relative_basis: None,
    provisional: None,
};

/// What a mutex holds outside itself from its first lock on Apple's systems, where std boxes a `pthread_mutex_t`, 64
/// bytes on a 64-bit one; it holds nothing outside itself elsewhere. A memory count, no physical value: it decides which
/// marches a budget keeps and no bit one holds. Admissible as expressed in canonical units: a byte count.
pub const LOCK_BOX_BYTES: ConstantBuilder = ConstantBuilder {
    name: "lock_box_bytes",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.2a Budgeting before allocating",
    }),
    relative_basis: None,
    provisional: None,
};

/// The byte budget of the marches a page keeps between landings (`engine::quadtree::march`'s `Stepped`), 144 MiB. A quad
/// copy's at `N = 64` is 6.85 MiB on wasm32: the root and its four children, every one of High's four copies, are 137.0
/// MiB. Play draws the coarsest whole picture at each landing, which is the root's; the default view at rest is 69
/// marches, 473 MiB, past what a page should hold of a memory that never shrinks, and what is dropped marches from 0.
/// Admissible as expressed in canonical units: a byte count.
pub const PAGE_KEPT_MARCH_BYTES: ConstantBuilder = ConstantBuilder {
    name: "page_kept_march_bytes",
    value: Some(Value::Exact(150_994_944.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.2a Budgeting before allocating",
    }),
    relative_basis: None,
    provisional: None,
};

/// The display-sized render targets the memory estimate counts: the swap chain's images and the final composite.
pub const DISPLAY_TARGETS: ConstantBuilder = ConstantBuilder {
    name: "display_targets",
    value: Some(Value::Exact(3.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_memory_tiers.md",
        section: "3. Memory model — payload + render targets",
    }),
    relative_basis: None,
    provisional: None,
};

/// The render-sized targets the memory estimate counts: the compositor's fresh layer, backdrop and blur
/// (`render::compositor::Layers`).
pub const RENDER_TARGETS: ConstantBuilder = ConstantBuilder {
    name: "render_targets",
    value: Some(Value::Exact(3.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_memory_tiers.md",
        section: "3. Memory model — payload + render targets",
    }),
    relative_basis: None,
    provisional: None,
};

/// What the process holds whatever the settings, in bytes: the device, the driver and the compositor's pipelines.
/// Measured by `cargo xtask bench memory-fit-margin`.
pub const MEMORY_FIXED_BYTES: ConstantBuilder = ConstantBuilder {
    name: "memory_fixed_bytes",
    value: Some(Value::Exact(134_217_728.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "memory_tiers §8: the process beside the payload and the targets",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The share of a process estimate the fit check asks for on top of it. Measured by `cargo xtask bench
/// memory-fit-margin`.
pub const MEMORY_FIT_MARGIN: ConstantBuilder = ConstantBuilder {
    name: "memory_fit_margin",
    value: Some(Value::Exact(0.05)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "memory_tiers §7: the memory-fit safety margin",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The share of the memory a device has free that the computed quads and their kept marches may hold: the hard cap
/// (`engine::memory::budget`). Measured by `cargo xtask bench process-memory`. A memory bound, no physical value: which
/// quads are resident changes no bit a quad holds.
// The plan is unclear here; chose one share for every tier because the tier already sets how much a view needs, and the
// memory the rest of the machine needs is the same whichever tier runs.
pub const MEMORY_CAP_FRACTION: ConstantBuilder = ConstantBuilder {
    name: "memory_cap_fraction",
    value: Some(Value::Exact(0.5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "memory_tiers §4.1: the share of the free memory the cache may hold",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The share of its cap past which the quad cache is under pressure (`engine::memory::pressure`): the tree stops
/// growing there. The room above it holds the quads one frame may land, so the cache is never past its cap before the
/// tree has stopped. Measured by `cargo xtask bench process-memory`.
pub const MEMORY_PRESSURE_ONSET: ConstantBuilder = ConstantBuilder {
    name: "memory_pressure_onset",
    value: Some(Value::Exact(0.9)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "dd_telemetry_and_tiers 6.2a: where the tree stops growing",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The free memory taken for a device that does not say, 1 GiB: every browser but Chromium's, and an operating system
/// whose reading fails.
// The plan is unclear here; chose 1 GiB because half of it holds the default tier's whole view and a phone's browser
// ends a page that takes much more.
pub const MEMORY_ASSUMED_BYTES: ConstantBuilder = ConstantBuilder {
    name: "memory_assumed_bytes",
    value: Some(Value::Exact(1_073_741_824.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "memory_tiers §7: the memory of a device that does not report it",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The share of a machine's memory taken as free to a browser's page, which is told what the machine has and not what is
/// free of it (`engine::memory::device`).
// The plan is unclear here; chose a half because the system, the browser and its other pages hold much of a phone's
// memory, and no page can read how much.
pub const MEMORY_PAGE_SHARE: ConstantBuilder = ConstantBuilder {
    name: "memory_page_share",
    value: Some(Value::Exact(0.5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "memory_tiers §7: the share of a machine's memory free to a page",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The telemetry file's idle thinning, 300: one idle frame in this many is written (`engine::telemetry::writer`), one
/// in five seconds at 60 fps, and every frame that moved, played or computed. It bounds a file's size and changes
/// no record. Admissible as expressed in canonical units: a frame count. Provisional until the M5 gate.
pub const TELEMETRY_IDLE_KEEP: ConstantBuilder = ConstantBuilder {
    name: "telemetry_idle_keep",
    value: Some(Value::Exact(300.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "dd_telemetry_and_tiers 5: a long session's file size, with every motion frame kept",
    )),
    relative_basis: None,
    provisional: Some("M5"),
};

/// The one march's step cap per sync interval, 16384 steps, retakes counted: an interval that
/// reaches it lands with one step to the boundary, so it takes at most the cap and one step, or ends exhausted where
/// the step rule's own step falls short, and sets `budget_bits` bit 31
/// (docs/design/principia_one_march.md, "Chunks end only at landings"), so under a regulariser it decides the march
/// past a cap hit. Admissible as expressed in canonical units: a substep count, no unit.
pub const DISPATCH_CHUNK_SUBSTEPS: ConstantBuilder = ConstantBuilder {
    name: "dispatch_chunk_substeps",
    value: Some(Value::Exact(16384.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.3 Device loss, timeouts, driver resets",
    }),
    relative_basis: None,
    provisional: None,
};

/// The work one stepper call costs a survey thread beyond its force evaluations, 32 evaluations' worth: a call's
/// fixed cost, its step control, landing test, watchers and the regularisation's transform, which on a GPU outweighs
/// a light step's evaluations. A call of a pair costs its profile's `force_evals` plus this
/// (`engine::field::call_work`). Admissible as expressed in canonical units: a count of force evaluations.
pub const DISPATCH_CALL_WORK: ConstantBuilder = ConstantBuilder {
    name: "dispatch_call_work",
    value: Some(Value::Exact(32.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.3 Device loss, timeouts, driver resets",
    }),
    relative_basis: None,
    provisional: None,
};

/// The work one survey thread does in one dispatch before it stops at the next landing, 32768 units of
/// [`DISPATCH_CALL_WORK`]'s measure (a force evaluation each, a call its evaluations plus its fixed cost): the bound
/// that keeps a dispatch under a driver's watchdog (`engine::flat_grid::Chunk`). It counts every call, retakes too, at
/// its pair's cost, so a pair of heavy steps takes fewer calls per dispatch: about 900 of RK4's, 600 of Yoshida-6's
/// under a regulariser. At the costliest unit estimated (about 6.6 µs, Heggie) the bound is about 0.22 s. A thread's
/// work in one dispatch is under the bound plus one interval's. Admissible as expressed in canonical units: a count of
/// force evaluations.
pub const DISPATCH_CHUNK_WORK: ConstantBuilder = ConstantBuilder {
    name: "dispatch_chunk_work",
    value: Some(Value::Exact(32768.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_telemetry_and_tiers.md",
        section: "6.3 Device loss, timeouts, driver resets",
    }),
    relative_basis: None,
    provisional: None,
};

const COMPOSITION_HONESTY: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_composition.md",
    section: "17.11 Honesty",
};

/// The blend's mass hold (TASK-M2-90; composition § 17.11, "Out of feasible", item 2): the most ulps the held `M₀₁` is
/// stepped up from `ε_M01` until the decoder's guard passes. A loop's bound, not a tolerance: the guard's sum rounds
/// once, so the lifted pair passes within a couple. Admissible as expressed in canonical units: a count, no unit.
pub const BLEND_HOLD_STEPS: ConstantBuilder = ConstantBuilder {
    name: "blend_hold_steps",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_HONESTY),
    relative_basis: None,
    provisional: None,
};

/// The most a morph's patched quad may miss its exact decode by at the quad's outer points, over the distance between
/// neighbouring samples. With the 1.5 a quadratic error can grow by between the points, every sample stays within 1/32
/// of a step, under what a picture of the samples can show, wherever f64's rounding of the decode is well under that
/// step. A ratio, no unit.
pub const MORPH_PATCH_MISS: ConstantBuilder = ConstantBuilder {
    name: "morph_patch_miss",
    value: Some(Value::Exact(0.015625)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "2. Linearised decoder — IC precision",
    }),
    relative_basis: None,
    provisional: None,
};

/// The level from which a quad of a plane of unit directions is tried for a patch in place of its samples' own decodes. An
/// exponent of 2, no unit.
pub const DEEP_ZOOM_SWITCH_LEVEL: ConstantBuilder = ConstantBuilder {
    name: "deep_zoom_switch_level",
    value: Some(Value::Exact(20.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "2. Linearised decoder — IC precision",
    }),
    relative_basis: None,
    provisional: None,
};

/// What the largest miss of a quad's patch at its corners and edge midpoints is multiplied by to bound every sample's: 1.5
/// for a quadratic error, the rest for the cubic terms. A ratio, no unit.
pub const PATCH_BOUND: ConstantBuilder = ConstantBuilder {
    name: "patch_bound",
    value: Some(Value::Exact(2.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "2. Linearised decoder — IC precision",
    }),
    relative_basis: None,
    provisional: None,
};

/// The f64 ulps of the numbers a decode sums that a patched sample's bound allows for the decode's own rounding. A count,
/// no unit.
pub const PATCH_ROUNDING: ConstantBuilder = ConstantBuilder {
    name: "patch_rounding",
    value: Some(Value::Exact(8.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "2. Linearised decoder — IC precision",
    }),
    relative_basis: None,
    provisional: None,
};

/// The share of neighbouring samples along an axis with one f32 start from which the axis has run out of starts. Where
/// the numbers of a start step independently, a share `s` of equal neighbours leaves a split `2/(1 + √s)` times as many
/// starts along the axis: at a half, 1.17. Numbers that step together leave more, up to about twice. A share, no unit.
pub const F32_FLOOR_SHARE: ConstantBuilder = ConstantBuilder {
    name: "f32_floor_share",
    value: Some(Value::Exact(0.5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "4. Sliding depth bound",
    }),
    relative_basis: None,
    provisional: None,
};

/// The lines of samples read along each axis of a quad to tell whether it has run out of f32 starts. Two of `N`
/// neighbours each put the share within a few hundredths of the quad's. A count, no unit.
pub const F32_FLOOR_LINES: ConstantBuilder = ConstantBuilder {
    name: "f32_floor_lines",
    value: Some(Value::Exact(2.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "4. Sliding depth bound",
    }),
    relative_basis: None,
    provisional: None,
};

/// How far back out of the place a precision event began the view goes before the event ends, as a factor of its size: just
/// over a quarter of an octave, more than a hand on the wheel wavers and less than the octave between two levels.
pub const PRECISION_EVENT_MARGIN: ConstantBuilder = ConstantBuilder {
    name: "precision_event_margin",
    value: Some(Value::Exact(1.2)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "4. Sliding depth bound",
    }),
    relative_basis: None,
    provisional: None,
};

/// How far inside a view its outermost quads are read for the precision events, as a share of its side: under a texel's
/// width of a quad that fills it, so an edge on a seam reads the quad in view. No unit.
pub const PRECISION_EVENT_INSET: ConstantBuilder = ConstantBuilder {
    name: "precision_event_inset",
    value: Some(Value::Exact(0.0078125)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_deep_zoom.md",
        section: "4. Sliding depth bound",
    }),
    relative_basis: None,
    provisional: None,
};

/// The version of what a sim key's outputs mean, the first byte of the sim key: raised with every change to how a key's
/// march or its stored words read, so no output of an older march is taken for a newer one's. 3: `Δ_sync` a runtime
/// setting, the read side's landing count, Welford's `h` and the renormalisations read at the key's own `Δ_sync`. A
/// label, no unit.
pub const SIM_KEY_VERSION: ConstantBuilder = ConstantBuilder {
    name: "sim_key_version",
    value: Some(Value::Exact(3.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_one_march.md",
        section: "What changes in stored results",
    }),
    relative_basis: None,
    provisional: None,
};

/// The signed fold indicator's area floor (TASK-M2-90; composition § 17.11, "The signed fold indicator on a blend
/// chart"): `σ` is not defined where the probe's tangent plane, projected onto the reference's, keeps less than this
/// share of its area. A ratio of areas, no unit; the definition's, under physics review.
pub const FOLD_AREA_FLOOR: ConstantBuilder = ConstantBuilder {
    name: "fold_area_floor",
    value: Some(Value::Exact(1e-3)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_HONESTY),
    relative_basis: None,
    provisional: None,
};

const COMPOSITION_RETIME: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_composition.md",
    section: "17.9 Path shape and timing",
};

const COMPOSITION_ALIGNMENT: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_composition.md",
    section: "17.10 Without a lock: alignment",
};

/// The path probe grid's side, 16 (composition § 17.9, "Re-timing for constant visual speed"; § 17.10; § 17.11): the
/// `16 × 16` grid of pixel centres on which a path's arc length, alignment and Gram flags are read. A sampling count, no
/// unit; it decides which frames a table and a flag read, never what a stored bit means.
pub const PATH_PROBE_SIDE: ConstantBuilder = ConstantBuilder {
    name: "path_probe_side",
    value: Some(Value::Exact(16.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_RETIME),
    relative_basis: None,
    provisional: None,
};

/// The re-timing table's knots, 33 (composition § 17.9): the path parameters `j/32` at which the probe grid's chord
/// length is read. A sampling count, no unit.
pub const RETIME_KNOTS: ConstantBuilder = ConstantBuilder {
    name: "retime_knots",
    value: Some(Value::Exact(33.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_RETIME),
    relative_basis: None,
    provisional: None,
};

/// The Gram flag's low ratio, `10⁻³` (composition § 17.11, "Seams and degenerate frames"): a frame with a probe whose
/// area `√det(JᵀJ)` is below this share of the frame's median is `degenerate`. A ratio of areas, no unit.
pub const GRAM_LOW_RATIO: ConstantBuilder = ConstantBuilder {
    name: "gram_low_ratio",
    value: Some(Value::Exact(1e-3)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_HONESTY),
    relative_basis: None,
    provisional: None,
};

/// The Gram flag's high ratio, `10³` (composition § 17.11, "Seams and degenerate frames"): a probe whose area is above
/// this multiple of the frame's median makes the frame `degenerate`, the vortex round an antipodal tie. A ratio of
/// areas, no unit.
pub const GRAM_HIGH_RATIO: ConstantBuilder = ConstantBuilder {
    name: "gram_high_ratio",
    value: Some(Value::Exact(1e3)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_HONESTY),
    relative_basis: None,
    provisional: None,
};

/// The seam flag's jump, `0.1` (composition § 17.11): between two frames a knot apart, a change of more than this in the
/// share of probes outside the Gram band is `seam`. A share of the probe grid, no unit. The section gives no value, so
/// this is a proposed one: a flag's threshold, a bound on nothing stored.
pub const SEAM_JUMP: ConstantBuilder = ConstantBuilder {
    name: "seam_jump",
    value: Some(Value::Exact(0.1)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_HONESTY),
    relative_basis: None,
    provisional: None,
};

/// The alignment fit's iteration bound, 64 (composition § 17.10): the most re-matchings of the probe grid before the fit
/// stops where it is. A loop's bound, not a tolerance.
pub const ALIGN_ITERATIONS: ConstantBuilder = ConstantBuilder {
    name: "align_iterations",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(COMPOSITION_ALIGNMENT),
    relative_basis: None,
    provisional: None,
};

/// The split threshold `tau`, `10⁻²`, on a footprint's `ensemble_spread` (refinement policy § 1): a footprint whose
/// spread exceeds it is unresolved. Each contributor to `ensemble_spread` is divided by a bound on its maximum, so it
/// is a pure number in `[0, 1]`: `spread_event` reaches 1, `spread_shape` never exceeds 0.5. prin-rs's `tau_display`
/// default, set there at eight copies a footprint; unmeasured on our charts.
pub const REFINE_TAU: ConstantBuilder = ConstantBuilder {
    name: "refine_tau",
    value: Some(Value::Exact(0.01)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_refinement_policy.md",
        section: "1. The split rule — no exponent in the split test",
    }),
    relative_basis: None,
    provisional: None,
};

/// The area exponent's floor `alpha_lo` (refinement policy § 2): a split whose unresolved area, and whose spread, fell
/// by less than `2^alpha_lo` a level showed no gain, and its quad stops as `Floor`. A noise margin on a dimension, not a
/// dimension cut: don't raise it toward a dimension rung, which floors a fat fractal as it floors a sea.
pub const REFINE_ALPHA_LO: ConstantBuilder = ConstantBuilder {
    name: "refine_alpha_lo",
    value: Some(Value::Exact(0.005)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_refinement_policy.md",
        section: "2. The stop rule — `alpha_area` is a DIMENSION, not a tuned constant",
    }),
    relative_basis: None,
    provisional: None,
};

/// Neighbour agreement's bound, chord/2 on the unit shape sphere (about 11°): an unresolved footprint is structure
/// where two of its eight neighbours share its event class and land within it (refinement policy § 2.1). A random
/// neighbour lands in that cap a percent of the time, so two of eight agree by chance a few times in ten thousand.
pub const REFINE_STRUCTURE_AGREE: ConstantBuilder = ConstantBuilder {
    name: "refine_structure_agree",
    value: Some(Value::Exact(0.1)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_refinement_policy.md",
        section: "2.1 Two structural details, each of which cost a measurement",
    }),
    relative_basis: None,
    provisional: None,
};

/// The structured footprints below which a region's structure is chance and reads as none: prin-rs's guard for a
/// 64-footprint quad, the size of one decision block here.
pub const REFINE_STRUCTURE_MIN: ConstantBuilder = ConstantBuilder {
    name: "refine_structure_min",
    value: Some(Value::Exact(2.5)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_refinement_policy.md",
        section: "2.1 Two structural details, each of which cost a measurement",
    }),
    relative_basis: None,
    provisional: None,
};

/// The merge memory's band: a parent merged back for no gain stays stopped while its structured footprints stay within
/// this factor of the count it was merged at, either way (refinement policy § 3). Past it the region has changed (a
/// band collapsing to a filament, structure appearing in a sea) and the parent is decided afresh.
pub const REFINE_MERGE_BAND: ConstantBuilder = ConstantBuilder {
    name: "refine_merge_band",
    value: Some(Value::Exact(2.0)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_refinement_policy.md",
        section: "3. Merging — the split rule read backwards",
    }),
    relative_basis: None,
    provisional: None,
};

/// The trust flag's threshold on `error_ratio = σ_E(t) / σ_E(0)` (dd_generation_root § 3.7): a footprint whose ratio
/// exceeds it is untrusted, its spread part integration error. Exactly 1 under exact dynamics; a boolean, its
/// magnitude unstable. prin-rs's `refine_threshold`, the ratio above which it re-integrates a pixel.
pub const REFINE_ERROR_RATIO_TRUST: ConstantBuilder = ConstantBuilder {
    name: "refine_error_ratio_trust",
    value: Some(Value::Exact(10.0)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::PrinRs {
        commit: "57a7f5e",
        path: "README.md",
    }),
    relative_basis: None,
    provisional: None,
};

/// The integration floor's share: a block stops at the integration floor where at least this share of its unresolved
/// footprints have a copy the integrator did not resolve, and at least this share a drift-suspect copy, in the block and
/// in its box one level up (scheduler contract Part 4). Uncalibrated: a majority on each count.
pub const REFINE_FLOOR_SHARE: ConstantBuilder = ConstantBuilder {
    name: "refine_floor_share",
    value: Some(Value::Exact(0.5)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(Citation::Corpus {
        file: "docs/contracts/principia_scheduler_contract.md",
        section: "Part 4 — Terminal vs refinable, tied to the two floors",
    }),
    relative_basis: None,
    provisional: None,
};

/// A settled number of the chart (dd_decoder §3), admissible as expressed in canonical units (`G = M = I = 1`;
/// philosophy §4.2), with its citation. The link registry reads it by name (dd_generation_root §3.9).
const fn chart(name: &'static str, value: f64, citation: Citation) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(citation),
        relative_basis: None,
        provisional: None,
    }
}

const R10: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-10 — μ_max and q_max are settled *(closes RQ-8, amends R-5)*",
};

const CLAMPS: Citation = Citation::Corpus {
    file: "docs/contracts/principia_chart_decoder_contract.md",
    section: "Three hard requirements on any registered link",
};

/// `μ_max`: the mass logits' saturation, `μₖ = μ_max·tanh(z_μk)` (dd_decoder §3.1).
pub const MU_MAX: ConstantBuilder = chart("mu_max", 5.0, R10);

/// `q_max`: the free momenta's cap, `qₖ = q_max·(2σ(z_qk) − 1)` (dd_decoder §3.4).
pub const Q_MAX: ConstantBuilder = chart("q_max", 2.0, R10);

/// `α_min`: the general `α` link's polar margin, 0 for full-sphere coverage (dd_decoder §3.2).
pub const ALPHA_MIN: ConstantBuilder = chart(
    "alpha_min",
    0.0,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-21 — `α_min = 0` *(CD-1)*",
    },
);

/// `ε_μ`: the mass inverse's clamp, `|μₖ| ≤ (1 − ε_μ)·μ_max` (inverse_encode Part 3).
pub const EPS_MU: ConstantBuilder = chart("eps_mu", 1e-6, CLAMPS);

/// `ε_z`: the configuration inverse's clamp, `s ∈ [ε_z, 1 − ε_z]` (inverse_encode Part 3).
pub const EPS_Z: ConstantBuilder = chart("eps_z", 1e-6, CLAMPS);

/// `ε_q`: the free momentum inverse's clamp, `s ∈ [ε_q, 1 − ε_q]` (inverse_encode Part 3).
pub const EPS_Q: ConstantBuilder = chart("eps_q", 1e-6, CLAMPS);

/// `δ_λ`: the mirror tie-break, mirror iff `λ̃_y < −δ_λ` (dd_decoder §3.3; R-82).
pub const DELTA_LAMBDA: ConstantBuilder = chart(
    "delta_lambda",
    1e-12,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-82 — One mirror test, one seed rule *(closes RQ-33)*",
    },
);

/// `ε_w`: the seed-selection floor on the squared mass-weighted norm `‖w⁽²⁾‖²_m` (chart_reference §2.2; R-82).
pub const EPS_W: ConstantBuilder = chart(
    "eps_w",
    1e-10,
    Citation::Corpus {
        file: "docs/design/principia_chart_reference.md",
        section: "2.2 Deterministic momentum construction",
    },
);

/// The section `ε_M01` is proposed in (dd_decoder §3.1).
const M01_SECTION: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_decoder.md",
    section: "3.1 Mass",
};

/// `ε_M01`: the mass block's `DEGENERATE(M01_TINY)` threshold, `M₀₁ < ε_M01` (dd_decoder §3.1). REQ-DEC-039's
/// proposal (R-71), provisional until the M2 gate (R-427): a threshold in the measured gap at `μ_max = 5` between the
/// `stick_breaking` corner's pile-up at `ε_μ − ε_μ²/4` and the ternary plot's floor `2ε_m` (TASK-M2-02,
/// `fixtures/gates/m01_tiny/measurement.toml`; pitfalls §3).
pub const EPS_M01: ConstantBuilder = ConstantBuilder {
    name: "eps_m01",
    value: Some(Value::Threshold(1e-5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-DEC-039")),
    provisional: Some("M2"),
    relative_basis: Some(RelativeBasis::Gap {
        source: M01_SECTION,
        below: Population {
            name:
                "stick_breaking's saturated corner: M₀₁ at z_μ in {16, 40, 1e3, 1e38}², f64 and f32",
            lo: 9.9999975e-7,
            hi: 1e-6,
            count: 32,
        },
        above: Population {
            name: "the ternary plot's floor, the buffered vertex m₂ = 1: M₀₁ = 2ε_m",
            lo: 2e-4,
            hi: 2e-4,
            count: 1,
        },
    }),
};

/// `tanh_sat`: the bound dd_generation_root §3.9's `tanh` operator clamps its argument to, `tanh(clamp(x, ±tanh_sat))`,
/// a NaN kept (an R-72 definition, TASK-M2-06). REQ-DEC-047's proposal (R-71), provisional until the M2 gate (R-427):
/// `tanh` rounds to ±1 from `|x|` ≈ 9.01 at f32 and ≈ 19.06 at f64, so 20 changes no CPU value at either width, and it
/// lies below 43.671875, from which Metal's GPU `tanh` fails, 0 and then NaN.
pub const TANH_SAT: ConstantBuilder = proposed(
    "tanh_sat",
    20.0,
    Admissibility::CanonicalUnits,
    "REQ-DEC-047",
    "M2",
);

/// `K_max`, the invariant charts' warp scale (chart_reference §2.1; REQ-CHART-017): the kinetic energy at the top of
/// `(L_z, E)` and `(L_z, K)`, `K(t) = K_max·t^γ_K`, an energy in `G = M = I = 1`. REQ-CHART-044's proposal (R-71),
/// provisional until the M2 gate (R-427): 1, so the chart spans `E ∈ [U, U + 1]`, which holds the escape energy
/// `E = 0`, `K = |U|`, with room above it, for the bulk of the decoder's configurations: `|U|`'s 99th percentile is
/// 0.256 over `z` uniform on `[−1, 1]⁴` (none above 1) and 0.491 over `[−2, 2]⁴` (6 of 20 000 above 1), the golden
/// IC's 0.192. Its evidence, the renders and the measurement, is `fixtures/gates/invariant_warp/` (TASK-M2-12).
pub const K_MAX: ConstantBuilder = proposed(
    "k_max",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-044",
    "M2",
);

/// `γ_K`, the invariant charts' warp exponent (chart_reference §2.1; REQ-CHART-017), `γ_K ≥ 1`. REQ-CHART-044's
/// proposal (R-71), provisional until the M2 gate (R-427): 2, so `L_max(t) = √(2K_max)·t` is linear in `t` and the
/// rows crowd toward the apex `K → 0`, where `K_min = L_z²/2I` and `K` meet: 52 of 512 rows lie below `K = 0.01·K_max`
/// (6 at `γ_K = 1`), at the price of twice `γ_K = 1`'s row spacing at the top, `2K_max/511`. Its evidence is
/// `fixtures/gates/invariant_warp/` (TASK-M2-12).
pub const GAMMA_K: ConstantBuilder = proposed(
    "gamma_k",
    2.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-044",
    "M2",
);

/// The section the Euclid plane's defaults are given in (chart_reference §4.5).
const EUCLID_SECTION: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_reference.md",
    section: "4.5 The Burrau-family chart maps",
};

/// `m_min`, the Euclid plane's default lower `m`: `m(u) = m_min·(m_max/m_min)^u` on `[1, 32]` (chart_reference §4.5).
pub const EUCLID_M_MIN: ConstantBuilder = chart("euclid_m_min", 1.0, EUCLID_SECTION);

/// `m_max`, the Euclid plane's default upper `m` (chart_reference §4.5).
pub const EUCLID_M_MAX: ConstantBuilder = chart("euclid_m_max", 32.0, EUCLID_SECTION);

/// `ν_min`, the Euclid plane's default lower `ν`: `ν(v)` linear on `[1/32, 31/32]` (chart_reference §4.5).
pub const EUCLID_NU_MIN: ConstantBuilder = chart("euclid_nu_min", 0.03125, EUCLID_SECTION);

/// `ν_max`, the Euclid plane's default upper `ν` (chart_reference §4.5).
pub const EUCLID_NU_MAX: ConstantBuilder = chart("euclid_nu_max", 0.96875, EUCLID_SECTION);

/// Half-width, in chart units, of the Chart builder's view when it opens on the neighbourhood of a Burrau `(m, n)`: a
/// 1/16-wide window on each axis of the Euclid plane's square, small enough to show the point's surroundings.
pub const BURRAU_VIEW_HALF: ConstantBuilder = chart("burrau_view_half", 0.03125, EUCLID_SECTION);

/// `ε_m`, the ternary mass plot's default interior buffer: the masses are shrunk toward the barycentre,
/// `m ← (1 − 3ε_m)·m + ε_m·(1, 1, 1)`, default `10⁻⁴` (chart_reference §4.5).
pub const MASS_SIMPLEX_EPS_M: ConstantBuilder = chart("mass_simplex_eps_m", 1e-4, EUCLID_SECTION);

/// The tolerance to which Burrau at `ν = 1/2` reproduces `(3, 4, 5)` and the classical configuration (chart_reference
/// §5.2): an absolute bound, in units of the precision's machine epsilon, on the largest difference of any mass,
/// position or momentum component of the canonical `(m, r, p)` (`G = M = I = 1`). The components are not all at most 1
/// in magnitude: `I = 1` bounds a position only by `|rᵢ| ≤ 1/√mᵢ`, and at `ν = 1/2` `r₂_y = 3/√5 ≈ 1.342`. REQ-VAL-118's
/// proposal (R-71), provisional until the M2 gate (R-427). Its evidence, `fixtures/gates/burrau_nu_half/` (TASK-M2-10):
/// at f64 and f32 the `ν = 1/2` decode equals the `(m, n) = (2, 1)` construction bit for bit, every intermediate an
/// exact operation or one rounding of the same rational; the classical configuration, normalised and historical,
/// brought to the canonical section by `C`, differs from it by at most 2 `eps` (4 leaves a margin for a platform's
/// `sqrt`; 1 `eps` before R-547: the classical configuration's `I_in` is 0.2, so step 0 runs on it, and the unfused
/// `Wide` CoM and `I_in` R-547 requires round `I_in` one ulp above the former explicit-`fma` form, `0x1.999999999999cp-3`
/// against `0x1.999999999999bp-3` at f64, which moves the outputs by 1 `eps`).
pub const BURRAU_NU_HALF_TOL: ConstantBuilder = proposed(
    "burrau_nu_half_tol",
    4.0,
    Admissibility::CanonicalUnits,
    "REQ-VAL-118",
    "M2",
);

/// `θ_min`, the acute-angle Burrau charts' default lower acute angle, in radians: `θ(u) = θ_min + (θ_max − θ_min)·u`
/// (chart_reference §4.5). Proposed, provisional until the M2 gate:
/// `θ(31/32) = arctan(63/1984) ≈ 1.82°`, rounded to f32 (so the kernel's f32 uniform and the CPU's f64 chart hold the
/// same number), the acute angle of the Euclid plane's default `ν_max = 31/32`, so both Burrau shape charts reach the
/// same thinnest triangle; there the lightest mass is 1/64 of the total and `|U| ≈ 0.956`, and the strip's `E = 0` row
/// lies at `v ≈ 0.98` (at `π/4`, `v ≈ 0.44`). Its evidence, the renders
/// and the measurement, is `fixtures/gates/burrau_acute/`.
pub const BURRAU_THETA_MIN: ConstantBuilder = proposed(
    "burrau_theta_min",
    0.0317433662712574,
    Admissibility::CanonicalUnits,
    "REQ-CHART-045",
    "M2",
);

/// `θ_max`, the acute-angle Burrau charts' default upper acute angle, in radians (chart_reference §4.5). Proposed,
/// provisional until the M2 gate: `π/2 − θ_min` rounded to f32 (`θ_min + θ_max − π/2 ≈ 2.7e-9`, inside half an f32
/// ulp), below `π/2` at both widths, so the range is symmetric about `π/4`: the leg swap `θ ↦ π/2 − θ` maps the chart
/// onto itself, `u ↦ 1 − u`, each pixel's twin is on the chart, and the symmetry filter shows each pair once. At
/// `θ_max` the thinnest triangle is `θ_min`'s with its legs swapped (`ν = 1/63`, the lightest mass 1/64 of the total).
/// Its evidence is `fixtures/gates/burrau_acute/`.
pub const BURRAU_THETA_MAX: ConstantBuilder = proposed(
    "burrau_theta_max",
    1.539052963256836,
    Admissibility::CanonicalUnits,
    "REQ-CHART-045",
    "M2",
);

/// `K`, `Φ_θ,L_z`'s fixed kinetic energy, in `G = M = I = 1` (chart_reference §4.5). Proposed,
/// provisional until the M2 gate: 1/8, below `|U|` at every `θ` of the default range (`|U|` is least at the
/// isosceles triangle, 0.195 at `π/4`, and the same at `θ` and `π/2 − θ`), so every system of the chart is bound, `E < 0`,
/// with `2K/|U|` from 0.26 at `θ_min` and `θ_max` to 1.28 at `π/4`, about the virial balance `2K = |U|`. Its evidence is
/// `fixtures/gates/burrau_acute/`.
pub const BURRAU_THETA_LZ_K: ConstantBuilder = proposed(
    "burrau_theta_lz_k",
    0.125,
    Admissibility::CanonicalUnits,
    "REQ-CHART-046",
    "M2",
);

/// `γ_K`, `Φ_θ,L_z`'s held-`K` warp exponent, `K = K_max·t^γ_K` with `K_max` the chart's calibrated `K` (chart_reference
/// §4.5; R-833). REQ-CHART-141's proposal (R-71), provisional until the M2 gate (R-427): 1, the largest of `{1, 1.5, 2, 3}`
/// under which the default view tilted 90° into the held `K` over the chart's whole `θ` range, the rail's whole
/// `t₀ ± ½`, is bound at every pixel, as the chart's own `K` was chosen to make every one of its systems bound: on
/// 32 × 32 pixels 1 keeps all bound (at the rail's end `K = 3K₀/2 = 0.1875` against the least `|U|`, 0.1952, at `θ_max`),
/// 1.5 keeps 969, 2 keeps 898, 3 keeps 795. Its evidence is `engine/tests/curved_view.rs`, `held_k_calibration`
/// (TASK-M2-63).
pub const BURRAU_THETA_LZ_GAMMA_K: ConstantBuilder = proposed(
    "burrau_theta_lz_gamma_k",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-141",
    "M2",
);

/// A latent slider's span, the length of its rail `[−1, 1]` (render_gui_spec § G2, "The slider span"; R-920): what a
/// tilt into a latent control divides its hidden offset by (R-507 U1). A definition, not a calibration.
pub const LATENT_SLIDER_SPAN: ConstantBuilder = chart(
    "latent_slider_span",
    2.0,
    Citation::Corpus {
        file: "docs/gui/principia_render_gui_spec.md",
        section: "G2. Explore — the everyday view (`01_main.png`)",
    },
);

/// `λ_L`, `Φ_θ,L_z`'s `L_z` range as a fraction of the feasible `√(2IK)`: `L_z ∈ [−λ_L·√(2IK), λ_L·√(2IK)]`
/// (chart_reference §4.5). REQ-CHART-046's proposal (R-71), provisional until the M2 gate (R-427): 1, the whole feasible
/// band, from the counter-rotating rigid rotation through `L_z = 0` to the co-rotating one, feasible at every pixel, the
/// edges included. Its evidence is `fixtures/gates/burrau_acute/` (TASK-M2-11).
pub const BURRAU_THETA_LZ_FRACTION: ConstantBuilder = proposed(
    "burrau_theta_lz_fraction",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-046",
    "M2",
);

/// `τ_I`, step 0's skip tolerance, in eps of the precision (dd_encode §3.2; inverse-encode contract Parts 2 and 6;
/// R-547): step 0 is skipped, `λ = 1` and the state unchanged, where `|I_in − 1| ≤ τ_I = tau_i·ε`, `ε` the precision's
/// machine epsilon (`2⁻²³` at f32, `2⁻⁵²` at f64), so a canonical input, at `I = 1` only to rounding, raises no
/// `lookup_rescaled`. REQ-ENC-035's proposal (R-71), provisional until the M2 gate (R-427): 16 at both precisions, from
/// the measured `|I_in − 1|` of canonical-frame decodes of fuzzed `z`, as step 0 forms it (TASK-M2-47): at most 4 eps at
/// f64 and at f32 on the CPU over 64 144 decodes (`kernel/tests/canon.rs`, `scale_step_skip`; 4.5 at f32 over 200 000
/// in a longer run), and at most 6 f32 eps on Metal over 66 608 GPU decodes (`engine/tests/canon_gpu.rs`,
/// `canonicaliser_noop_gpu`, which CI runs on lavapipe too, printing its own); TASK-M2-07 measured up to 3. 16 leaves a
/// margin of 4 over the CPU and of 2.7 over Metal. A skipped state keeps its `|I_in − 1|`, so `C`'s output is at
/// `I = 1` to within `τ_I`, its positions within `τ_I/2`.
pub const TAU_I: ConstantBuilder = proposed(
    "tau_i",
    16.0,
    Admissibility::CanonicalUnits,
    "REQ-ENC-035",
    "M2",
);

/// `c`, the cut in `r` below which the shape sphere's f32 exponential sinc takes its series and reads no backend `sin`
/// (R-696; REQ-DEC-053): at `r < c`, `kernel::chart::shape_sphere::sinc_of`'s `sin r/r` is `1 − r²/3! + r⁴/5! − r⁶/7!`.
/// REQ-DEC-054's proposal (R-71), provisional until the M2 gate (R-427): 1/4. A form with no cut would be the kernel's
/// own `sin`, RQ-687's option (a), deferred to M4 (R-696), so the form has one. Its lower limit: WGSL bounds `sin` only
/// by an absolute `2⁻¹¹`, so a conforming backend may return 0 up to `r = 2⁻¹¹`, and from `c` up its `k` is off by at
/// most `2⁻¹¹/c` absolute, `2⁻⁹` here, about `2⁻⁹` relative at the cut itself; relative to `k` it grows without limit
/// towards π. Its upper limit: four terms keep the truncation, `r⁸/9!`, at 3.6·10⁻⁴ f32 eps
/// at 1/4 and 0.094 at 1/2; a larger cut moves more of the map's f32 bits for no gain the card's failure asks for. The
/// evidence, `kernel/tests/exponential_sinc.rs`'s exhaustive sweep against the f64 `sin r/r`, every f32 in `(0, 4)` on
/// the CPU, Apple's libm: at most 0.262 f32 eps below the cut, 0.982 from it up.
pub const SINC_CUT: ConstantBuilder = proposed(
    "sinc_cut",
    0.25,
    Admissibility::CanonicalUnits,
    "REQ-DEC-054",
    "M2",
);

/// The stated bound on the f32 `sin r/r` of [`SINC_CUT`], in f32 eps (`2⁻²³`) relative to the f64 `sin r/r`, on the CPU,
/// on both sides of the cut. REQ-DEC-054's proposal (R-71), provisional until the M2 gate (R-427): 2, twice the 0.982 eps
/// measured from the cut up: `sin` and the division round once each, about 1 eps at best, and CI's libms, unlike
/// Apple's, are bounded only to about an ulp. The series alone stays under 0.262 eps. On a backend, `sin`'s own bound
/// governs from the cut up, and `sinc_bound` does not claim it.
pub const SINC_BOUND: ConstantBuilder = proposed(
    "sinc_bound",
    2.0,
    Admissibility::CanonicalUnits,
    "REQ-DEC-054",
    "M2",
);

/// A proposed number (R-71), admissible as `class`, citing its calibration requirement `requirement` and marked
/// provisional until the gate `gate` (R-427; dd_generation_root §3.8).
const fn proposed(
    name: &'static str,
    value: f64,
    class: Admissibility,
    requirement: &'static str,
    gate: &'static str,
) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(class),
        citation: Some(Citation::Calibration(requirement)),
        relative_basis: None,
        provisional: Some(gate),
    }
}

/// The ruling that confirmed the M1 gate's provisional entries as proposed (dd_generation_root §3.8, `provisional`):
/// a value confirmed at its gate cites the ruling that records the confirmation, in place of its calibration
/// requirement.
const R428: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-428 — The M1 gate's nine provisional register entries are confirmed as proposed: the six log floors and the hatch's colours and stripe width; `d_min`'s floor at 2⁻¹⁴ is intended; `rho_ratio`'s and `r_min_pair_0`'s floors stay provisional until M2 *(amends R-401, R-419 and R-427 as they apply to these values)*",
};

/// A number the human confirmed at its gate (R-71), admissible as expressed in canonical units, citing the ruling that
/// confirmed it: a provisional entry whose mark has come off (R-427; dd_generation_root §3.8), or a calibration
/// entered once confirmed (R-433).
const fn confirmed(name: &'static str, value: f64, ruling: Citation) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(ruling),
        relative_basis: None,
        provisional: None,
    }
}

// ── The log floors (R-401, R-419, R-427, R-428; REQ-TOOL-160, REQ-TOOL-163) ─────────────────────────────────────
//
// Each log-scaled field with no ledger `floor` has its own display floor `ε_f`, in that field's own units, the
// magnitude where its compression sets in: the numeric view places `raw = 1 − 1/(1 + ln(1 + |x|/ε_f))`, `dbg_log`'s
// place (`crate::gen::numeric`). Each is a presentation constant, not §3.8's `floor?` key, which R-263 gives a sim-key
// parameter (the drifts' `eps_E` and `eps_L`, unchanged). Each is a power of two, so the f32 WGSL literal and the f64
// twin hold the same value and `|x|/ε_f` is exact. Each is admissible as expressed in its field's canonical units.
// Proposed, R-71, each provisional until the M1 gate (R-427), where the human confirmed all six as proposed (R-428):
// four are confirmed entries citing R-428; `rho_ratio`'s and `r_min_pair_0`'s, confirmed there provisionally, are
// marked provisional until the M2 gate, where they are re-confirmed, and cite REQ-TOOL-163 (R-419, R-428). They replace
// TASK-M1-09's single ε = 2⁻²⁴.

/// `d_min`'s floor, a distance in `G = M = I = 1`: 2⁻¹⁴ ≈ 6.10e-5, binary16's smallest normal. The `d_min` latch is
/// f16 (payload §1): at and above 2⁻¹⁴ it holds a constant 11-bit relative precision, below it a linear subnormal grid
/// of step 2⁻²⁴, down to the stored floor 2⁻²⁴ (R-271), so the view is logarithmic where the storage is and linear
/// where the storage is. It sits 2.2 decades below `r_close` = 0.01 and 1.2 below the default `r_coll` = 10⁻³
/// (integrator contract Part 3, Part 7), so every close approach above the default collision radius is placed in
/// decades; the subnormal band below it holds a value chiefly when `r_coll` is set under 2⁻¹⁴, or when a saturated,
/// under-resolved substep undershoots the default `r_coll` that far. The view reads the band through
/// `unpack2x16float`, which a GPU may flush to 0 (payload §1; R-271): there it draws at raw 0 under any floor. Whether
/// the floor is intended was stated, with its evidence, for the M1 gate (R-427; TASK-M1-18's PR), and the human
/// confirmed it: intended, since 2⁻²⁰ would compress `d_min` ∈ [6e-5, 1] from half the ramp to an eighth of it (R-428).
pub const LOG_FLOOR_D_MIN: ConstantBuilder = confirmed("log_floor_d_min", 1.0 / 16_384.0, R428);

/// `dE_max`'s floor, an absolute energy in the stored field's normalised units (`dE_max = max_t |ΔE(t)|`, an absolute
/// maximum, payload §2; R-401's note, R-403): 2⁻²⁰ ≈ 9.54e-7, the power of two nearest `eps_E`'s default 10⁻⁶
/// (integrator contract Part 3), the floor the drift `energy_drift`'s view takes, so the latch and the drift compress
/// at the same magnitude. The latch is `log16` (payload §2; R-632), which holds values down to 2⁻⁹⁶ in its 8-bit
/// fraction with no subnormals, so a value below the floor reads back as itself and draws at the floor.
/// *Was:* "The f16 latch holds it as 16 subnormal steps of 2⁻²⁴: the floor and the values below 2⁻¹⁴ are f16
/// subnormals, which a GPU that flushes them on unpack draws at raw 0 (payload §1; R-271)."
pub const LOG_FLOOR_DE_MAX: ConstantBuilder =
    confirmed("log_floor_dE_max", 1.0 / 1_048_576.0, R428);

/// `dLz_max`'s floor, an absolute angular momentum in the stored field's normalised units
/// (`dLz_max = max_t |ΔL_z(t)|`, payload §2; R-401's note, R-403): 2⁻²⁰ ≈ 9.54e-7, the power of two nearest `eps_L`'s
/// default 10⁻⁶ (integrator contract Part 3), as [`LOG_FLOOR_DE_MAX`] is `eps_E`'s, held in the `log16` latch as that
/// floor is (R-632; *was:* "and subnormal in the f16 latch as that floor is").
pub const LOG_FLOOR_DLZ_MAX: ConstantBuilder =
    confirmed("log_floor_dLz_max", 1.0 / 1_048_576.0, R428);

/// `dE_reg_max`'s floor, the regularised drift's maximum, an absolute energy as `dE_max` is (payload §1, §2; R-605):
/// 2⁻²⁰ ≈ 9.54e-7, [`LOG_FLOOR_DE_MAX`]'s value, so the two energies' latches compress at the same magnitude and a
/// view of either reads alike. Its own entry, as R-401 gives each log field one. Proposed by TASK-M3-41 (R-71),
/// provisional until the M3 gate, where the human confirms it with the energy-suspect threshold (REQ-PAY-111). The
/// regularised drift sits far below it at round-off (2e-13 to 6e-13 at f64, 3e-5 to 6e-5 at f32 on dd_integrator §5's
/// tests 2 and 7): the floor places the suspect band, not the round-off, which the view draws at its lowest colour.
pub const LOG_FLOOR_DE_REG_MAX: ConstantBuilder = proposed(
    "log_floor_dE_reg_max",
    1.0 / 1_048_576.0,
    Admissibility::CanonicalUnits,
    "REQ-PAY-111",
    "M3",
);

/// `closure_min`'s floor, a dimensionless chord `|n̂(t) − n̂(0)|` on the unit shape sphere: 2⁻²³ ≈ 1.19e-7, f32's
/// spacing on `[1, 2)`, the floor of a difference of two O(1) f32 states, where closure bottoms out on the f32 GPU
/// path ("~1e-7", payload §1). On that path a value below it is saturation, not an orbit's closure, so the view is
/// linear there. It is the f32 path's floor: the f64 CPU path resolves closures to ~1e-16 (payload §1), and under
/// 2⁻²³ those below about 5e-10 draw within one viridis step (1/255) of 0.
pub const LOG_FLOOR_CLOSURE_MIN: ConstantBuilder =
    confirmed("log_floor_closure_min", 1.0 / 8_388_608.0, R428);

/// `rho_ratio`'s floor, a dimensionless ratio, provisional (R-419): 2⁻²³ ≈ 1.19e-7. It assumes the mass-weighted
/// `‖ρ̃‖/‖λ̃‖`, which is `cot α` in the canonical-frame decode (`‖ρ̃‖ = cos α`, `‖λ̃‖ = sin α`, decoder §3.2): near
/// `α = π/2` the ratio is `≈ π/2 − α`, and f32 holds `α ∈ [1, π/2)` in steps of 2⁻²³, so the f32 decode's ratios
/// below 2⁻²³ are its first grid step alone. That is the f32 decode's floor: an f64 decode, stored to f32, holds
/// `cot α` far below it. TASK-M2-03 defines the ratio (REQ-PAY-088) and may choose otherwise; the
/// floor is re-confirmed at M2 either way (REQ-TOOL-163): confirmed provisionally at the M1 gate (R-428), it is marked
/// provisional until M2, citing REQ-TOOL-163.
pub const LOG_FLOOR_RHO_RATIO: ConstantBuilder = proposed(
    "log_floor_rho_ratio",
    1.0 / 8_388_608.0,
    Admissibility::CanonicalUnits,
    "REQ-TOOL-163",
    "M2",
);

/// `r_min_pair_0`'s floor, a distance in `G = M = I = 1` (decoder §2, §3.6): 2⁻¹⁴ ≈ 6.10e-5, [`LOG_FLOOR_D_MIN`]'s, the
/// other distance view's, so the two place a shared distance alike, 2.2 decades below `r_close` = 0.01. Its units are
/// assumed by nothing; its evidence, M1's showcase values, is provisional, re-given on decoded values at M2 (R-419,
/// REQ-TOOL-163): confirmed provisionally at the M1 gate (R-428), it is marked provisional until M2, citing
/// REQ-TOOL-163.
pub const LOG_FLOOR_R_MIN_PAIR_0: ConstantBuilder = proposed(
    "log_floor_r_min_pair_0",
    1.0 / 16_384.0,
    Admissibility::CanonicalUnits,
    "REQ-TOOL-163",
    "M2",
);

/// Each log-scaled field with no ledger `floor`, by its ledger name, with its floor's register entry: the numeric view
/// template reads `ε_f` from here (`crate::gen::numeric`), as TASK-M7-05's `log` compaction will ("its R-401 display
/// floor"). A log field not listed has no floor of its own, and its view is refused (R-401: no default).
pub const LOG_FLOORS: [(&str, ConstantBuilder); 7] = [
    ("d_min", LOG_FLOOR_D_MIN),
    ("dE_max", LOG_FLOOR_DE_MAX),
    ("dE_reg_max", LOG_FLOOR_DE_REG_MAX),
    ("dLz_max", LOG_FLOOR_DLZ_MAX),
    ("closure_min", LOG_FLOOR_CLOSURE_MIN),
    ("rho_ratio", LOG_FLOOR_RHO_RATIO),
    ("r_min_pair_0", LOG_FLOOR_R_MIN_PAIR_0),
];

// ── The invalid hatch (REQ-COL-055; R-71, R-132, R-136, R-427, R-428) ───────────────────────────────────────────
//
// `debug_invalid(frag_xy)`'s diagonal stripes (render contract, presentation layer): `half_period` pixels wide across
// `x + y`, alternating violet and cyan. Proposed, R-71, provisional until the M1 gate (R-427), where the human
// confirmed the pattern and its colours as proposed (R-428): each entry cites R-428. Each colour is a packed 8-bit
// sRGB triple, `0xRRGGBB`, and with the stripe width is admissible as expressed in the display's canonical units,
// 8-bit sRGB codes and device pixels. Each colour is farther
// in OKLab from every palette entry (the outcome palette, the `dbg_*` palettes, every LUT of colour_composition §7.1
// as its ramp draws it, the grey ramp and the OKLCH hue circle at L 0.75, C 0.12) than the flat magenta R-16 kept is
// from `#E034C6`, 0.101: violet is 0.142 from plasma near its stop 71, and cyan 0.112 from Turbo between its stops 83
// and 84 (`render/tests/prelude.rs`). `crate::gen::prelude::hatch` reads the three.

/// The hatch's first colour, violet `#9B00FF`, at `((p.x + p.y) >> 2) & 1 = 0`.
pub const HATCH_VIOLET: ConstantBuilder = confirmed("hatch_violet", 0x9b00ff as f64, R428);

/// The hatch's second colour, cyan `#48FFFF`, at `((p.x + p.y) >> 2) & 1 = 1`.
pub const HATCH_CYAN: ConstantBuilder = confirmed("hatch_cyan", 0x48ffff as f64, R428);

/// The hatch's stripe width in pixels, 4, a power of two: the pattern shifts `x + y` right by its log2.
pub const HATCH_HALF_PERIOD: ConstantBuilder = confirmed("hatch_half_period", 4.0, R428);

// ── The M1 gate's other calibrations (R-433; REQ-INT-086, REQ-VAL-122) ─────────────────────────────────────────────
//
// Two calibrations the human confirmed at the M1 gate (R-433) that had been held outside the register: `r_pole`, a
// parameter of `kernel::shape`, and the ‖n‖ = 1 test's tolerance, a definition in two test files. Each is a register
// entry, read from here.

/// The ruling that confirmed the M1 gate's other calibrations (dd_generation_root §3.8, `provisional`): `n_norm_tol`
/// cites it.
const R433: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-433 — The M1 gate's other calibrations are confirmed: `r_pole` = 0.01, a constants-register entry provisional until M3; the running grey `#4E4E4E`; the triple outcomes' `#D6A1FF` and `#000097`; the banding criterion, 1/16 of a step; the ‖n‖ = 1 tolerance, 64 U = 2⁻¹⁸, one register entry *(closes RQ-279; amends R-389, R-395, R-398, R-399 and R-428 as they apply to these values)*",
};

/// `r_pole`, the pole radius of the unwrapped phase `θ̃` (dd_integrator §3.7; R-389): below it, in
/// `√(n_u² + n_v²)` on the unit shape sphere, the longitude is not trusted and `θ̃` holds with a frozen reference.
/// 0.01, TASK-M1-11's proposal (REQ-INT-086; PR #158, physics review 5436669140): the longitude's round-off from `n`'s
/// grows as `1/√(n_u² + n_v²)`, so outside 0.01 a step's longitude delta is trustworthy at f32 and f64, and the parity
/// contract's one-code allowance for the stored pole reference needs it above about 2e-3 (REQ-INT-087). Confirmed by
/// the human at the M1 gate and marked provisional until M3 (R-433, R-427's principle), where it is re-confirmed
/// against real orbits' near-pole arcs (TASK-M3-11, which reports them against `π·r_pole` and `(π/2)·r_pole`); it cites
/// REQ-INT-086 until then. `kernel::shape`'s `theta_step` and `in_disc` take it as a parameter; no product code passes
/// it yet, and the kernel's tests read it from here.
pub const R_POLE: ConstantBuilder = proposed(
    "r_pole",
    0.01,
    Admissibility::CanonicalUnits,
    "REQ-INT-086",
    "M3",
);

// ── θ̃'s frozen pole reference and the closure's departure (R-397, R-37; REQ-INT-087, REQ-VAL-055) ─────────────────

/// The ruling that stores `θ̃`'s frozen pole reference in `_reserved` (payload §2): `theta_ref_steps` and
/// `theta_ref_none` cite it.
const R397: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-397 — `θ̃`'s frozen pole reference is stored in `_reserved` as a u16, with 0xFFFF for none; `SimState`'s size is unchanged *(closes RQ-226)*",
};

/// `theta_ref_steps`, the steps of `θ̃`'s stored pole reference over a turn: code `c` stands for the longitude
/// `c · 2π/65535` (payload §2, `_reserved`; R-397). 65535, the u16's greatest value, so the codes `0 … 65534` and the
/// sentinel fill it. It decides what `_reserved`'s bits mean, so it is hashed into the schema version
/// (`crate::version::STORED_BITS`).
pub const THETA_REF_STEPS: ConstantBuilder = maximum("theta_ref_steps", 65535.0, R397);

/// `theta_ref_none`, `_reserved`'s "no reference" sentinel, 0xFFFF: outside the pole disc, and R-392's IC that starts
/// inside it until its first exit (payload §2; R-397). The u16's greatest value, which no encode yields. Hashed into the
/// schema version (`crate::version::STORED_BITS`).
pub const THETA_REF_NONE: ConstantBuilder = maximum("theta_ref_none", 65535.0, R397);

/// The measured gap `δ_dep` is set in (`fixtures/gates/delta-dep/REPORT.md`, `cargo xtask gate delta-dep --propose`;
/// dd_validation_orbits §6).
const DELTA_DEP_SECTION: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_validation_orbits.md",
    section: "6. The closure field — from validation to discovery",
};

/// `δ_dep`'s value: the geometric middle of the measured gap, rounded to two significant figures, 1.78 decades from
/// each edge (`fixtures/gates/delta-dep/REPORT.md`; REQ-VAL-055).
pub const DELTA_DEP_VALUE: f64 = 0.025;

/// The population wholly below `δ_dep`: the figure-eight's first-return chords, f32 and f64, at `dt_macro` `10⁻³`
/// and `200/65535` (`validation::measure::delta_dep`).
pub const DELTA_DEP_BELOW: Population = Population {
    name: "the figure-eight's first-return chords",
    lo: 3.729e-4,
    hi: 4.155e-4,
    count: 4,
};

/// The population wholly above `δ_dep`: the generic fixtures' greatest chords over their horizons, f32 and f64 (the
/// six rest-start Pythagorean triangles, dd_integrator §5 test 7's hierarchy and the figure-eight).
pub const DELTA_DEP_ABOVE: Population = Population {
    name: "the generic fixtures' greatest chords",
    lo: 1.5167,
    hi: 2.0,
    count: 16,
};

/// `δ_dep`, the closure minimum's departure threshold on the shape sphere (payload § "Why closure is here"): the
/// minimum of `|n̂(t) − n̂(0)|` starts once it has first exceeded `δ_dep`, a chord on the unit sphere, so a pure number,
/// scale-free, and then fallen (`kernel::driver::closure`). Set in the measured gap (pitfalls §3) between the periodic
/// fixtures' closures at their return and the generic fixtures' excursions, at its geometric middle (the value is set by
/// measurement: `validation::measure::delta_dep` reports the gap), provisional until the M3 gate.
pub const DELTA_DEP: ConstantBuilder = ConstantBuilder {
    name: "delta_dep",
    value: Some(Value::Threshold(DELTA_DEP_VALUE)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-VAL-055")),
    provisional: Some("M3"),
    relative_basis: Some(RelativeBasis::Gap {
        source: DELTA_DEP_SECTION,
        below: DELTA_DEP_BELOW,
        above: DELTA_DEP_ABOVE,
    }),
};

// ── The diverging fields' x₀ (REQ-COL-065, REQ-COL-066; R-71, R-411, R-427) ──────────────────────────────────────
//
// Each `diverging` field with no ledger `floor` has its own `x₀`, in that field's units, the magnitude where its
// symlog's compression sets in (dd_colouring §3.6): `b = ½ + ½·sign(x)·(1 − 1/(1 + ln(1 + |x|/x₀)))`, linear below it
// and logarithmic above. Each is a presentation constant, admissible as expressed in its field's canonical units
// (`G = M = I = 1`), and a power of two, so `|x|/x₀` is exact. Proposed, R-71, with its evidence on TASK-M7-05's PR,
// each provisional until the M7 gate (R-427), citing REQ-COL-066. The drifts take their floors, `eps_E` and `eps_L`,
// sim-key parameters, and are not here.

/// `E_0`'s `x₀`, an energy: 1, one unit of the normalised system's binding energy (the golden IC's `E_0 = −1/(3√3)`
/// ≈ −0.192). The fixture slices' `E_0` (−0.53 … −0.08) is drawn in the linear zone; the hypercube's (−0.13 … 78.8)
/// is compressed into the ramp's upper half, `b` ≈ 0.69 … 0.91.
pub const DIVERGING_X0_E_0: ConstantBuilder = proposed(
    "diverging_x0_E_0",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-COL-066",
    "M7",
);

/// `Lz_0`'s `x₀`, an angular momentum: 1, as `E_0`'s. The fixture slices' `Lz_0` (−0.29 … −0.03) is drawn in the
/// linear zone; the hypercube's (−6.6 … 5.5) spans `b` ≈ 0.22 … 0.80 from its 1st to its 99th percentile.
pub const DIVERGING_X0_LZ_0: ConstantBuilder = proposed(
    "diverging_x0_Lz_0",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-COL-066",
    "M7",
);

/// Each `diverging` field with no ledger `floor`, by its ledger name, with its `x₀`'s register entry: TASK-M7-05's
/// `diverging` compaction reads `x₀` from here. A diverging field neither here nor with a floor has no compaction, and
/// its ramp is refused (dd_colouring §3.6).
pub const DIVERGING_X0: [(&str, ConstantBuilder); 2] =
    [("E_0", DIVERGING_X0_E_0), ("Lz_0", DIVERGING_X0_LZ_0)];

/// The tolerance on `‖n‖ − 1` at f32 of the paired test asserting `‖n‖ = 1` for vector fields (REQ-VAL-122;
/// gui_state_contract §4): 64 U = 2⁻¹⁸ ≈ 3.81e-6, U = 2⁻²⁴ the f32 unit roundoff. `n = (a − b, 2p, 2q)/I` is exactly
/// unit for any `ρ̃`, `λ̃`, so only the rounding of `a`, `b`, `p`, `q`, `I`, the three divisions and the fragment's
/// `length` departs from it, about 30 U to first order, rounded up (TASK-M1-12, PR #179). Confirmed by the human at the
/// M1 gate (R-433), one entry in place of two test files' definitions.
pub const N_NORM_TOL: ConstantBuilder = confirmed("n_norm_tol", 1.0 / 262_144.0, R433);

/// The cross-check of the invariant charts' gradient: how far a pixel's `E₀` may lie from its row's target, and a row
/// from constant, in f32 `ε` of `max(|E|, 1)`. The decode's own rounding measures 4.5; the solve that forgets the rigid
/// rotation's energy, 8.4e6.
pub const INVARIANT_GRADIENT_TOL_EPS: ConstantBuilder = proposed(
    "invariant_gradient_tol_eps",
    256.0,
    Admissibility::CanonicalUnits,
    "render contract Part 6, Cross-check views: the chart gradient's tolerance",
    "M4",
);

/// The cross-check of the diffusion slope: how far the streamed slope may lie from the least-squares line through the
/// same landings, in f32 `ε` of the steepest slope `n` landings can hold, `6/(n·Δ_sync)`. At 80 landings a `y`'s own
/// rounding, at most about 28 `ε`, tilts the line by up to 14, and the running sums, one rounding a landing, add about 40.
pub const WELFORD_SLOPE_TOL_EPS: ConstantBuilder = proposed(
    "welford_slope_tol_eps",
    64.0,
    Admissibility::CanonicalUnits,
    "render contract Part 6, Cross-check views: the diffusion slope's tolerance",
    "M4",
);

// ── The shape-sphere chart's calibrations (REQ-CHART-049, REQ-CHART-053; R-71, R-181, R-427) ────────────────────
//
// Two tolerances TASK-M2-08 proposes with their evidence, each provisional until the M2 gate (R-427) and read from
// here by the tests and the `shape-roundtrip` gate: dimensionless differences of points on the unit shape sphere, so
// admissible as expressed in canonical units.

/// The agreement of `kernel::shape`'s `n` with the IC Inspector's (`docs/gui/reference/ic_inspector.html`) on
/// `fixtures/ic_inspector/shape_vec.json`'s 1000 random ICs, the largest absolute difference in any component
/// (REQ-CHART-049): 16ε = 2⁻⁴⁸ ≈ 3.55e-15, ε = 2⁻⁵² the f64 epsilon. TASK-M2-08's proposal (R-71): the inspector reaches
/// `n` by another route, canonicalising, then `α = atan2(‖λ̃‖, ‖ρ̃‖)`, `β = atan2(λ̃_y, λ̃ₓ)` and `(cos 2α, sin 2α cos β,
/// sin 2α sin β)`, so the two differ by rounding alone: measured, worst 6.94e-16 (3.1ε) over `shape` and `shape_vec`
/// on the raw and the decoded ICs, and 1.10e-15 (5.0ε) for the collision landmarks against its `collisionPhi`; 16ε
/// covers them by 5.1× and 3.2×, while the superseded negative-cross sign misses by O(1).
pub const SHAPE_VEC_JS_TOL: ConstantBuilder = proposed(
    "shape_vec_js_tol",
    1.0 / 281_474_976_710_656.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-049",
    "M2",
);

/// The shape-sphere round trip's bound, `max ‖shape(Φ(u, v)) − n(u, v)‖` with `Φ` alone (R-178), over the
/// `shape-roundtrip` gate's samples (REQ-CHART-053): 10⁻¹³ absolute, R-181's value. TASK-M2-08's proposal (R-71,
/// R-181): measured on `random.json`'s 208 704 samples (random masses, both hemispheres, both maps, polar radii down
/// to 10⁻¹⁵ about `n₀ = ±1`, and the eight poles), worst 1.06e-15, so 10⁻¹³ covers it by 95×.
pub const SHAPE_ROUNDTRIP_BOUND: ConstantBuilder = proposed(
    "shape_roundtrip_bound",
    1e-13,
    Admissibility::CanonicalUnits,
    "REQ-CHART-053",
    "M2",
);

/// `ε_phys`, the round trip's tolerance in physical units, `‖D(z) − D(E(D(z)))‖_phys ≤ ε_phys` (inverse-encode Part
/// 4; REQ-ENC-024), as `k` in `ε_phys = k·ε_R`, `ε_R` the precision's machine epsilon: 64, so 64·2⁻⁵² ≈ 1.42e-14 at
/// f64 and 64·2⁻²³ ≈ 7.63e-6 at f32. TASK-M2-16's proposal (R-71): the `encode-eps-phys` gate's `interior.json`, 65 536
/// points on each registered chart and 2²⁰ latent `z` on `[−6, 6]⁸`, the defaults links, at f64 and f32, measures a
/// worst interior residual of 21.90 `ε_R` (the ternary mass plot, f64); seeds 2 to 9 of the same draws, about 3.1·10⁷
/// interior samples in all, give at most 25.64 (the 8-D latent interior, f32), so 64 covers them by 2.5×. These
/// measurements were made under R-141's fold, every shape sphere decode on the upper hemisphere; R-544 makes the shape
/// sphere the whole sphere, its gate rows taken against `C(x)`, and they are kept, not re-measured (R-544, "Results
/// measured under one hemisphere").
pub const EPS_PHYS: ConstantBuilder = proposed(
    "eps_phys",
    64.0,
    Admissibility::CanonicalUnits,
    "REQ-ENC-024",
    "M2",
);

/// The lock's tolerance, as `k` in `k·ε_R`, in `‖·‖_phys` (the norm `ε_phys` is stated in, inverse-encode Part 4): how
/// far the state a locked view shows at its pin may drift from the pinned state along a locked path where the target
/// holds it, and how close a chart's nearest point to the anchor must come for the chart to hold it.
pub const LOCK_TOLERANCE: ConstantBuilder = proposed(
    "lock_tolerance",
    128.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-158",
    "M2",
);

/// The near-match tolerance of the points of interest's "similar systems" overlay, as a fraction of each picked
/// property's range over the frame: a pixel matches where every picked property is within it of the saved point's value
/// (`engine::points_of_interest::match_measure`). A calibration, set by measurement (`points_of_interest_maths`).
pub const NEAR_MATCH_TOLERANCE: ConstantBuilder = proposed(
    "near_match_tolerance",
    0.001953125,
    Admissibility::CanonicalUnits,
    "REQ-GUI-428",
    "M2",
);

/// The lock's re-solve's residual target (`path::anchor`'s solver settings), as `k` in `k·ε_R`, in the block
/// coordinates the solve minimises in: where a nearest-point, re-hold or slide solve stops as on the image. Below
/// `lock_tolerance`, so a hold is never judged at the point its solve stopped. A calibration: twice the worst residual
/// the re-hold and nearest-point solves stop at with no target (their floor, 14.7 `ε`, the exponential sphere's
/// re-hold), on the lock sweep's hold pairs at its 16 × 16 pins, rounded up to a power of two (PR #72). Measured on
/// two pairs only, the two whose ends re-solve (mixed to mixed; latent to the exponential shape sphere): a hold pair on
/// another chart whose solves' floor is above it would show as frames that slide where they should hold, not as an
/// error, so a new hold pair needs its floor measured (`path_lock_solve_floor`).
pub const LOCK_SOLVE_TOLERANCE: ConstantBuilder = proposed(
    "lock_solve_tolerance",
    32.0,
    Admissibility::CanonicalUnits,
    "REQ-CHART-158",
    "M2",
);

/// Lookup's layer-3 tolerance, decode sanity: the CoM at the origin and `Σpᵢ = 0` within it, as `k` in `k·ε_R` on the
/// residuals `‖Σmᵢrᵢ‖/R_x` and `‖Σpᵢ‖/P_x`, `R_x` and `P_x` Part 4's extents (inverse-encode § "Chart-aware
/// validation", layer 3; REQ-ENC-027): 16, so 16·2⁻⁵² ≈ 3.55e-15 at f64 and 16·2⁻²³ ≈ 1.91e-6 at f32. TASK-M2-19's
/// proposal (R-71): the `decode-sanity` gate's `fuzz.json`, 65 536 points on each registered chart and 2²⁰ latent `z`
/// on `[−16, 16]⁸`, past every control's saturation, the defaults links, at f64 and f32, measures a worst of 1.54
/// `ε_R` (`Σpᵢ`, the `latent` chart's row, f64; the 8-D latent `z`'s worst is 1.47), so 16 covers it by 10×; no
/// decoded mass is not positive.
pub const DECODE_SANITY: ConstantBuilder = proposed(
    "decode_sanity",
    16.0,
    Admissibility::CanonicalUnits,
    "REQ-ENC-027",
    "M2",
);

/// The literature import's tolerance (inverse-encode contract Part 7; dd_validation_orbits §1.6 and §2; REQ-VAL-019,
/// REQ-VAL-120): `k` in `|X − X_paper| ≤ k·ε·|X_paper|`, `ε = 2⁻⁵²`, on each start's `E`, `L_z`, `R` and
/// `L_z²·|E|/(G²·M⁵)` after multiplying back by the recorded rescale, the import at f64: 256, so 256·2⁻⁵² ≈ 5.68e-14.
/// TASK-M2-20's proposal (R-71): the `literature-import` gate's `literature.json`, the Burrau rest start and Table 1's
/// 100 region-D near-rest starts, measures a worst of 89.74 `ε` (`L_z²·|E|/(G²·M⁵)`, `N = 56`; `L_z`'s worst is
/// 46.68 and `E`'s 3.89), so 256 covers it by 2.9×; the physical residual `‖D(z) − C(x)‖_phys` is at most 5.4e-16 and
/// `κ(x)`, the encode Jacobian's weighted norm at the start (inverse-encode contract Part 4), lies in [3.37, 142].
pub const LITERATURE_IMPORT_TOL: ConstantBuilder = proposed(
    "literature_import_tol",
    256.0,
    Admissibility::CanonicalUnits,
    "REQ-VAL-120",
    "M2",
);

/// Lookup's layer-1 zero-class band, `k` in `|v| ≤ k·ε_R·S_v` for class 0, `S_v` the first-order bound on the
/// rounding of `L_z` or `E`, on the entered state's extents, or of a clamp's move or the value after it
/// (inverse-encode § "Chart-aware validation", "The zero class in floating point" and "The class a clamp moves";
/// REQ-ENC-036, REQ-ENC-037, REQ-ENC-038): 16, so `k·ε` ≈ 3.55e-15 at f64. The band absorbs rounding only; a clamp's
/// class is read from its move, so `k` has no bound below. TASK-M2-19's proposal (R-71):
/// `lookup_validation_ladder_zero_band_measure`, 2²⁰ states decoded from latent `z` on `[−8, 8]⁸`, 16 in every 18
/// with one control pushed to `±20` so that it clamps, each against a random gauge image of itself (offsets and
/// boosts on `[−8, 8)²`, scales `2^±12`, either parity), measures a worst difference of 1.18 `ε` of the bound for
/// `C`'s `L_z` and `E` and 1.95 `ε` for the moves and the values after them, so 16 covers both by 8×.
pub const ZERO_CLASS: ConstantBuilder = proposed(
    "zero_class",
    16.0,
    Admissibility::CanonicalUnits,
    "REQ-ENC-037",
    "M2",
);

// ── The steppers' coefficients (dd_integrator §3.2; REQ-INT-037, REQ-INT-056; R-501, R-515) ─────────────────────
//
// The free weights of Yoshida's two compositions, as dd_integrator §3.2 prints them; each consistency weight `w₀` and
// the kick sequences are derived from them in f64 by the steppers' emitter (`crate::gen::steppers`), which writes them
// into the kernel. Pure numbers, the same in any units, so admissible as expressed in canonical units (applied per
// R-369, as the chart constants are). Citation: Yoshida, H. (1990), "Construction of higher order symplectic
// integrators", Phys. Lett. A 150, 262–268 (R-501); the paper is not in the corpus, and the register cites the section
// that prints the digits.

/// The section that prints the steppers' coefficients.
const OCCUPANTS: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_integrator.md",
    section: "3.2 Occupants",
};

/// A stepper coefficient of dd_integrator §3.2, with its citation.
const fn coefficient(name: &'static str, value: f64) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(OCCUPANTS),
        relative_basis: None,
        provisional: None,
    }
}

/// Yoshida-4's `w₁ = 1 / (2 − 2^{1/3})`, correctly rounded to f64 (Yoshida 1990, the fourth-order symmetric triple
/// composition, in closed form; R-515).
pub const YOSHIDA4_W1: ConstantBuilder = coefficient("yoshida4_w1", 1.3512071919596575);

/// Yoshida-6's `w₁` (Yoshida 1990, Table 1, solution A).
pub const YOSHIDA6_W1: ConstantBuilder = coefficient("yoshida6_w1", -1.17767998417887);

/// Yoshida-6's `w₂` (Yoshida 1990, Table 1, solution A).
pub const YOSHIDA6_W2: ConstantBuilder = coefficient("yoshida6_w2", 0.235573213359357);

/// Yoshida-6's `w₃` (Yoshida 1990, Table 1, solution A).
pub const YOSHIDA6_W3: ConstantBuilder = coefficient("yoshida6_w3", 0.784513610477560);

/// dd_integrator §5 test 3's rounding-level criterion (REQ-VAL-191), as `k` in `k·ε_R`, `ε_R` the precision's machine
/// epsilon: the residual of `STEP(dt)`, momentum negation, `STEP(dt)`, negation, its Euclidean norm over the positions
/// and momenta divided by the state's, below which the state counts as returned. TASK-M3-02's proposal (R-71),
/// provisional until the M3 gate (R-427). The criterion holds only in its domain, [`STEP_REVERSAL_EDGE_F64`] (10⁻²)
/// `≤ dt/τ ≤` [`STEP_REVERSAL_EDGE_MAX`] (1) at f64 and [`STEP_REVERSAL_EDGE_F32`] (0.4) `≤ dt/τ ≤`
/// [`STEP_REVERSAL_EDGE_MAX`] at f32, where `τ` is the step's shortest two-body time: the least `√(r³ / (G m_pair))`,
/// `G = 1`, `m_pair = mᵢ + mⱼ`, over the three pairs at every position at which test 3 evaluates the force, every force
/// evaluation of `STEP(dt)` from the state and of `STEP(dt)` from its momentum-negated result, the start's positions
/// included (the f64 step's positions at either precision). The start's positions alone do not bound the step's
/// conditioning: a pair already approaching, or one a stage brings close (Burrau's start at rest), passes far closer
/// within one step than the start's `τ` says (qa reviews 5608308863 Q1 and Q2). In the domain dd's named controls, RK4
/// and Yoshida-4 with its stages made asymmetric `(w₁, w₁, w₀)`, read above the criterion at the same dt; outside it a
/// residual under the criterion says nothing, and no verdict is taken there (REQ-VAL-191). Its evidence,
/// `crates/kernel/tests/occupant.rs` (`step_reversibility`, `step_reversibility_upper_edge`,
/// `step_reversibility_domain`), on six fixtures, a generic state, a close pair, Burrau's (3, 4, 5) start at rest and
/// three approaching pairs (equal masses, speed and impact parameter 1 and 0.05, 5 and 0.05, 2 and 0.003), at the dt
/// ladder, at each edge and across the domain at 16 points per decade: KDK, Yoshida-4 and Yoshida-6 at most 1.3 `ε_R`
/// at f64 and 0.92 `ε_R` at f32 there, and at most 3.31 `ε_R` at f64 and 2.35 `ε_R` at f32 (Burrau, dt/τ 0.777 and
/// 0.764) on qa's placement, 1,993 cells over the domain (`crates/kernel/tests/qa_TASK-M3-02.rs`), so 16 covers them by
/// 4.8×; RK4 at least 68 `ε_R` at f64 and 98 `ε_R` at f32, both on the approach at the lower edge, 4.3× and 6.1× the
/// criterion; the asymmetric Yoshida-4 at least 5.2·10⁷ `ε_R` at f64 and 7.7·10⁴ `ε_R` at f32. Below the domain a
/// control's time-asymmetry, relative `O((dt/τ)⁴)` for the asymmetric Yoshida-4 (its stages satisfy `Σw = 1` and
/// `Σw³ = 0`, so the first term odd under reversal of their order is the `h⁴` commutator `[A₁, A₃]`) and `O((dt/τ)⁶)`
/// for RK4 (even order: the `h⁵` terms of `Φ_h` and `Φ_{−h}` cancel in `Φ_{−h}∘Φ_h`), falls under the precision's
/// rounding.
pub const STEP_REVERSAL_TOL: ConstantBuilder = proposed(
    "step_reversal_tol",
    16.0,
    Admissibility::CanonicalUnits,
    "REQ-VAL-191",
    "M3",
);

/// The f64 lower edge of [`STEP_REVERSAL_TOL`]'s domain (REQ-VAL-191): the smallest `dt/τ`, `τ` the step's shortest
/// two-body time ([`STEP_REVERSAL_TOL`]'s), at which test 3 discriminates at f64. TASK-M3-02's proposal (R-71),
/// provisional until the M3 gate (R-427). Its evidence, [`STEP_REVERSAL_TOL`]'s: at the edge RK4 reads 68 `ε_R` on the
/// approach, 4.3× the criterion, and 86 to 5.2·10³ `ε_R` on the other fixtures.
pub const STEP_REVERSAL_EDGE_F64: ConstantBuilder = proposed(
    "step_reversal_edge_f64",
    1e-2,
    Admissibility::CanonicalUnits,
    "REQ-VAL-191",
    "M3",
);

/// The f32 lower edge of [`STEP_REVERSAL_TOL`]'s domain (REQ-VAL-191): the smallest `dt/τ`, `τ` the step's, at which
/// test 3 discriminates at f32. TASK-M3-02's proposal (R-71), provisional until the M3 gate (R-427). Its evidence,
/// [`STEP_REVERSAL_TOL`]'s: at the edge RK4 reads 98 `ε_R` on the approach, 6.1× the criterion, and 120 to 1.8·10³
/// `ε_R` on the other fixtures; on the approach it reads 22 `ε_R` at dt/τ 0.30, 1.4×, and 3.6 `ε_R` at 0.21. *Was:*
/// 0.3, on the start's `τ` (fix rounds 2 to 4).
pub const STEP_REVERSAL_EDGE_F32: ConstantBuilder = proposed(
    "step_reversal_edge_f32",
    0.4,
    Admissibility::CanonicalUnits,
    "REQ-VAL-191",
    "M3",
);

/// The upper edge of [`STEP_REVERSAL_TOL`]'s domain (REQ-VAL-191), at f64 and f32: the largest `dt/τ`, `τ` the step's,
/// at which the criterion is applied. TASK-M3-02's proposal (R-71), provisional until the M3 gate (R-427). Its
/// evidence, [`STEP_REVERSAL_TOL`]'s, and a sweep of eleven fixtures (those six, a hierarchical triple, a rotating
/// Lagrange triangle and approaches at speed 0.75 and 2 with impact parameters 0.01 and 0.003) at 32 points per decade:
/// KDK, Yoshida-4 and Yoshida-6 at most 2.2 `ε_R` up to dt/τ 1 on that sweep and 3.31 `ε_R` on qa's placement (Burrau,
/// f64, dt/τ 0.777), 4.8× under the criterion, 2.0 from 1 to 1.2, 3.9 up to 2, and up to 22 `ε_R` at f64 and 44 `ε_R`
/// at f32 between 2 and 4, where the step's conditioning amplifies rounding past the criterion. *Was:* 0.5, on the
/// start's `τ` (fix round 4).
pub const STEP_REVERSAL_EDGE_MAX: ConstantBuilder = proposed(
    "step_reversal_edge_max",
    1.0,
    Admissibility::CanonicalUnits,
    "REQ-VAL-191",
    "M3",
);

// ── The curve projection's search (dd_encode §3.4; REQ-ENC-020; TASK-M2-18) ──────────────────────────────────────
//
// The minimiser `kernel::encode::curve::nearest` reads, as dd_encode §3.4's "As built" defines it (R-72, applied per
// R-369): a grid over the chart's `ν` span, then a fixed count of golden-section steps. None decides what the payload
// stores, so none is hashed (`crate::version::STORED_BITS`). The kernel reads each from its generated
// `generated/constants.rs` (`crate::gen::links`).

/// The section that defines the curve projection's minimiser.
const CURVE_PROJECTION_SECTION: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_encode.md",
    section: "3.4 Curve projection (off-curve input) — metric pinned",
};

/// `log₂` of the search's grid, 6: `2⁶ = 64` cells, 65 points, the span's edges included (dd_encode §3.4, "The
/// minimiser"). Admissible as expressed in canonical units, the span's own: the spacing is the span times `2⁻⁶`, a
/// power of two, so it and every grid fraction `k·2⁻⁶` are exact at both widths and no division is formed (dd_encode
/// §3.4, "The branch inputs").
pub const CURVE_GRID_LOG2: ConstantBuilder = ConstantBuilder {
    name: "curve_grid_log2",
    value: Some(Value::Exact(6.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(CURVE_PROJECTION_SECTION),
    relative_basis: None,
    provisional: None,
};

/// The golden-section steps inside the best grid point's two cells, 80, a fixed count (dd_encode §3.4, "The
/// minimiser"). Admissible as bounded by its own achievable maximum: each step shrinks the bracket by `1/φ`, so 80
/// take its width, `2/64` of the span, to `(2/64)·φ⁻⁸⁰ < 10⁻¹⁷`, past f64's resolution on `(0, 1)`; a further step
/// resolves nothing.
pub const CURVE_GOLDEN_STEPS: ConstantBuilder =
    maximum("curve_golden_steps", 80.0, CURVE_PROJECTION_SECTION);

/// `1/φ = (√5 − 1)/2`, the golden section's ratio (dd_encode §3.4, "The branch inputs": a constant, correctly rounded
/// at each width, never a runtime `sqrt`): 0.6180339887498949, the f64 nearest, bits `0x3FE3_C6EF_372F_E950`. Its
/// rounding to f32, `0x3F1E_377A`, is the f32 nearest to `1/φ` as well, so the one value serves both widths with no
/// double-rounding error (the kernel's `encode_curve_primitives` holds both). Admissible as expressed in canonical
/// units: a pure number.
pub const INV_PHI: ConstantBuilder = ConstantBuilder {
    name: "inv_phi",
    value: Some(Value::Exact(0.6180339887498949)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(CURVE_PROJECTION_SECTION),
    relative_basis: None,
    provisional: None,
};

/// The ruling that confirmed `arctan_sum_bits` (dd_generation_root §3.8, `provisional`): the entry cites it in place of
/// its calibration requirement.
const R699: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-699 — `arctan_sum_bits` = 100 is confirmed as proposed: mid-plateau, with margin on both sides *(closes RQ-635)*",
};

/// The fraction bits of the arctangent generator's integer sum (`crate::gen::arctan`; RQ-628's option (a)), 100: each
/// `atan(k/8)` is summed in units of `2⁻¹⁰⁰` before rounding to the Q0.64 and Q2.62 words the kernel's file holds. Not in
/// that file, and only the generator reads it. The corpus gives no such precision, so this was REQ-GEN-044's proposal
/// (R-71), TASK-M2-26's, provisional until the M2 gate (R-427), and the human confirmed it as proposed ahead of that
/// gate (R-699, closing RQ-635): a confirmed entry citing that ruling (REQ-GEN-045). A choice on a measured plateau, not
/// a derivation: the generator's sum in exact integers writes the same table at every count from 72 to 121 bits. At 71
/// three of its eleven words differ, at 122 a product passes `2¹²⁸`, and the stated bound on those products, a term
/// below `2^bits` times a numerator below `2¹⁴`, proves it up to 114. 100 is a round number with 28 bits of room above
/// the first count that writes the table and 22 below the first that overflows. Admissible as expressed in canonical
/// units, a pure number, as [`CURVE_GRID_LOG2`] is; no class fits a working precision exactly, and R-699 lets this one
/// stand.
pub const ARCTAN_SUM_BITS: ConstantBuilder = confirmed("arctan_sum_bits", 100.0, R699);

/// The section that defines `hue_wheel` (R-72).
const PRELUDE_SECTION: Citation = Citation::Corpus {
    file: "docs/gui/principia_render_gui_spec.md",
    section: "10.1 The shared prelude library",
};

/// `hue_wheel(t)`'s OKLCH lightness, 0.75: the lightness at which the sRGB gamut holds the largest chroma at every hue
/// (render_gui_spec §10.1). Admissible as the gamut's achievable extreme.
pub const HUE_WHEEL_L: ConstantBuilder = ConstantBuilder {
    name: "hue_wheel_l",
    value: Some(Value::Exact(0.75)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(PRELUDE_SECTION),
    relative_basis: None,
    provisional: None,
};

/// `hue_wheel(t)`'s OKLCH chroma, 0.12: the largest chroma the sRGB gamut holds at every hue at L 0.75, 0.1275, less a
/// margin (render_gui_spec §10.1). Admissible as bounded by its own achievable maximum.
pub const HUE_WHEEL_C: ConstantBuilder = ConstantBuilder {
    name: "hue_wheel_c",
    value: Some(Value::Exact(0.12)),
    class: Some(Admissibility::AchievableMaximum),
    citation: Some(PRELUDE_SECTION),
    relative_basis: None,
    provisional: None,
};

// ── Chart position's colour slot (state map SM6, SM11): the prototype's values, proposed, each confirmed at the M7 gate ──
//
// Each is a presentation constant: it decides no stored bit. Render reads them, and the shader's colour node holds the
// same literals, which `render`'s `chart_position_slot` test holds to these.

/// The requirement the colour slot's calibrations are proposed under, each the prototype's value with its evidence,
/// confirmed at the M7 gate: state map SM6 and SM11.
const CHART_SLOT: &str = "state map SM6 and SM11 calibrations";

/// The shape sphere's one-to-one map's lightness at the equator, `L = L₀ + slope·n₃` (state map SM6): 0.64, the prototype's; 0 out-of-gamut samples over the sphere with its chroma.
pub const CHART_SLOT_SPHERE_L0: ConstantBuilder = proposed(
    "chart_slot_sphere_l0",
    0.64,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The shape sphere's one-to-one map's lightness slope along `n₃` (state map SM6): 0.20, the prototype's.
pub const CHART_SLOT_SPHERE_L_SLOPE: ConstantBuilder = proposed(
    "chart_slot_sphere_l_slope",
    0.2,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The shape sphere's one-to-one map's chroma scale, `(a, b) = C·(n₁, n₂)` (state map SM6): 0.095, the prototype's, the largest that keeps the map in gamut.
pub const CHART_SLOT_SPHERE_C: ConstantBuilder = proposed(
    "chart_slot_sphere_c",
    0.095,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The plane's one-to-one map's lightness (state map SM6): 0.75, the prototype's.
pub const CHART_SLOT_PLANE_L: ConstantBuilder = proposed(
    "chart_slot_plane_l",
    0.75,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The plane's one-to-one map's chroma scale, `(a, b) = C·(sₓ, s_y)` (state map SM6): 0.095, the prototype's, the largest that keeps `[−1, 1]²` in gamut.
pub const CHART_SLOT_PLANE_C: ConstantBuilder = proposed(
    "chart_slot_plane_c",
    0.095,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The cylinder's 2D map's lightness at `s = 0` (state map SM6): 0.66, the prototype's.
pub const CHART_SLOT_CYLINDER_L0: ConstantBuilder = proposed(
    "chart_slot_cylinder_l0",
    0.66,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The cylinder's 2D map's lightness span, `L = L₀ + slope·tanh(v/κ)` (state map SM6): 0.12, the prototype's.
pub const CHART_SLOT_CYLINDER_L_SLOPE: ConstantBuilder = proposed(
    "chart_slot_cylinder_l_slope",
    0.12,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The cylinder's 2D map's chroma, `(a, b) = C·(cos θ, sin θ)` (state map SM6): 0.09, the prototype's.
pub const CHART_SLOT_CYLINDER_C: ConstantBuilder = proposed(
    "chart_slot_cylinder_c",
    0.09,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The cylinder's line compaction, `s = tanh(v/κ)` (state map SM6): 0.6, the dilation's home half-range.
pub const CHART_SLOT_CYLINDER_KAPPA: ConstantBuilder = proposed(
    "chart_slot_cylinder_kappa",
    0.6,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The simplex's 2D map's lightness (state map SM6): 0.70, the prototype's.
pub const CHART_SLOT_SIMPLEX_L: ConstantBuilder = proposed(
    "chart_slot_simplex_l",
    0.7,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The simplex's 2D map's chroma scale, `(a, b) = C·Σ mᵢ ûᵢ` (state map SM6): 0.15, the prototype's 1.5 × 0.10.
pub const CHART_SLOT_SIMPLEX_C: ConstantBuilder = proposed(
    "chart_slot_simplex_c",
    0.15,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The colour slot's hue circle's OKLCH lightness (state map SM11): 0.75, the prototype's.
pub const CHART_SLOT_HUE_L: ConstantBuilder = proposed(
    "chart_slot_hue_l",
    0.75,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The colour slot's hue circle's OKLCH chroma (state map SM11): 0.10, the prototype's.
pub const CHART_SLOT_HUE_C: ConstantBuilder = proposed(
    "chart_slot_hue_c",
    0.1,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The index swatches' lightness (state map SM11): 0.72, the prototype's.
pub const CHART_SLOT_INDEX_L: ConstantBuilder = proposed(
    "chart_slot_index_l",
    0.72,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The index swatches' chroma step, `(a, b) = C·(i mod 3 − 1, j mod 3 − 1)` (state map SM11): 0.08, the prototype's, the ±C square in sRGB from L 0.65 to 0.80.
pub const CHART_SLOT_INDEX_C: ConstantBuilder = proposed(
    "chart_slot_index_c",
    0.08,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The triangles' index swatch lightness where the triangle points down (`o = 1`, state map SM11): 0.75, the code's.
pub const CHART_SLOT_TRI_L_UP: ConstantBuilder = proposed(
    "chart_slot_tri_l_up",
    0.75,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The triangles' index swatch lightness where `o = 0` (state map SM11): 0.69, the code's.
pub const CHART_SLOT_TRI_L_DOWN: ConstantBuilder = proposed(
    "chart_slot_tri_l_down",
    0.69,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The golden-angle swatches' OKLCH lightness (state map SM11): 0.72, the prototype's.
pub const CHART_SLOT_GOLDEN_L: ConstantBuilder = proposed(
    "chart_slot_golden_l",
    0.72,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The golden-angle swatches' OKLCH chroma (state map SM11): 0.09, the prototype's.
pub const CHART_SLOT_GOLDEN_C: ConstantBuilder = proposed(
    "chart_slot_golden_c",
    0.09,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The tilings' and lattices' default spacing, tiles across the square (state map SM11, SM13's tiling defaults): 6, the prototype's.
pub const CHART_SLOT_TILES_ACROSS: ConstantBuilder = proposed(
    "chart_slot_tiles_across",
    6.0,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// A layer's line half-width in tile units, and the offset a tile edge is found at (state map SM11): 0.045, the prototype's.
pub const CHART_SLOT_LINE_HALF: ConstantBuilder = proposed(
    "chart_slot_line_half",
    0.045,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// A site dot's radius in tile units (state map SM11): 0.13, the prototype's.
pub const CHART_SLOT_DOT_RADIUS: ConstantBuilder = proposed(
    "chart_slot_dot_radius",
    0.13,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The Torus gradient's major radius `R` in OKLab `(a, b)` (state map SM6): 0.074, the prototype's, 0.9745 of the largest in-gamut scale of `(R, r)`.
pub const CHART_SLOT_TORUS_R_MAJOR: ConstantBuilder = proposed(
    "chart_slot_torus_r_major",
    0.074,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The Torus gradient's tube radius `r` in chroma (state map SM6): 0.037, the prototype's.
pub const CHART_SLOT_TORUS_R_MINOR: ConstantBuilder = proposed(
    "chart_slot_torus_r_minor",
    0.037,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The Torus gradient's centre lightness `L₀` (state map SM6): 0.70, the prototype's.
pub const CHART_SLOT_TORUS_L0: ConstantBuilder = proposed(
    "chart_slot_torus_l0",
    0.7,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The Torus gradient's tube radius `r_L` in lightness (state map SM6): 0.12, the prototype's.
pub const CHART_SLOT_TORUS_R_L: ConstantBuilder = proposed(
    "chart_slot_torus_r_l",
    0.12,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The Torus gradient's default Repeats across the square (state map SM11): 2, the prototype's.
pub const CHART_SLOT_TORUS_REPEATS: ConstantBuilder = proposed(
    "chart_slot_torus_repeats",
    2.0,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// Displacement's brightness at no displacement, `B = floor + span·min(1, d/(D/2))` (state map SM11): 0.18, the prototype's.
pub const CHART_SLOT_DISP_FLOOR: ConstantBuilder = proposed(
    "chart_slot_disp_floor",
    0.18,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// Displacement's brightness span (state map SM11): 0.66, the prototype's.
pub const CHART_SLOT_DISP_SPAN: ConstantBuilder = proposed(
    "chart_slot_disp_span",
    0.66,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// Left its starting tile's brightness where the tile is the same (state map SM11): 0.30, the prototype's.
pub const CHART_SLOT_TILE_SAME: ConstantBuilder = proposed(
    "chart_slot_tile_same",
    0.3,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// Left its starting tile's brightness where it left the tile (state map SM11): 0.78, the prototype's.
pub const CHART_SLOT_TILE_LEFT: ConstantBuilder = proposed(
    "chart_slot_tile_left",
    0.78,
    Admissibility::CanonicalUnits,
    CHART_SLOT,
    "M7",
);

/// The calibration the colour-map sphere's two values are proposed under: dd_colouring §5 unit test 4.
const LUT_SPHERE: &str = "dd_colouring unit test 4: the LUT sphere's blend";

/// The colour-map sphere's default vMF sharpness, 4: the colour explorer's. The larger it is the nearer the equator is to
/// the map and the harder the edge where a map that is not cyclic closes.
pub const LUT_SPHERE_KAPPA: ConstantBuilder = proposed(
    "lut_sphere_kappa",
    4.0,
    Admissibility::CanonicalUnits,
    LUT_SPHERE,
    "M7",
);

/// How far the colour-map sphere's equator may be from its map, an OKLab distance, at the default sharpness: 0.06. The
/// largest over the offered maps is 0.050, cubehelix's, away from where the ring closes.
pub const LUT_SPHERE_TOLERANCE: ConstantBuilder = proposed(
    "lut_sphere_tolerance",
    0.06,
    Admissibility::CanonicalUnits,
    LUT_SPHERE,
    "M7",
);

/// The bound on a custom-stop ramp's OKLab `a` and `b`, each in `[−1, 1]` (colour_composition §9.4, "The custom-stop
/// ramp"; R-72, REQ-COL-140): within it the OKLab→linear conversion's cubes stay at most 13.5 in magnitude, so the
/// ramp's linear sRGB is finite, and every sRGB colour lies inside it. Admissible as expressed in canonical units: an
/// OKLab coordinate, a pure number.
pub const RAMP_OKLAB_AB_MAX: ConstantBuilder = ConstantBuilder {
    name: "ramp_oklab_ab_max",
    value: Some(Value::Exact(1.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_colour_composition.md",
        section: "9. The stain editor's composition resolutions (R-72; REQ-COL-054)",
    }),
    relative_basis: None,
    provisional: None,
};

// ── The substep law (dd_integrator §3.3; integrator_contract Part 3, Part 4; R-502) ───────────────────────────────
//
// `N_sub = min(bucket(d²), N_max)`, the bucket a comparison of the position-quantised `d²` against the sim key's
// thresholds `THR[n] = round_f32((r_sub·n^{−1/γ_sub})²)`, `n = 1 … L_max`, generated on the host per sim key (R-502).
// The three defaults are the sim key's, the integrator contract's Part 3 values, user-adjustable; `cargo xtask codegen`
// evaluates the default table from them (`crate::gen::nsub`), which the host generator must reproduce bit for bit
// (REQ-INT-092). The table's maximum length is a calibration (REQ-INT-094). Pure numbers or lengths in canonical units.

/// The section that owns the substep law's parameters and their defaults.
const SUBSTEP_PARAMETERS: Citation = Citation::Corpus {
    file: "docs/contracts/principia_integrator_contract.md",
    section: "Part 3 — Parameter ownership (who owns what)",
};

/// `r_sub`'s default, 0.05, a length: the separation below which a macro-step takes more than one substep, the scale
/// of the substep law `N_sub = clamp(⌈(r_sub/r_min)^{γ_sub}⌉, 1, N_max)` (dd_integrator §3.3). A sim-key value.
pub const R_SUB: ConstantBuilder = ConstantBuilder {
    name: "r_sub",
    value: Some(Value::Exact(0.05)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(SUBSTEP_PARAMETERS),
    relative_basis: None,
    provisional: None,
};

/// `gamma_sub`'s default, 1.5, the substep law's exponent (dd_integrator §3.3). A sim-key value.
pub const GAMMA_SUB: ConstantBuilder = ConstantBuilder {
    name: "gamma_sub",
    value: Some(Value::Exact(1.5)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(SUBSTEP_PARAMETERS),
    relative_basis: None,
    provisional: None,
};

/// `N_max`'s default, 64, the substep cap per macro-step (R-68: the corpus's default wins). A sim-key value, at most
/// [`NSUB_TABLE_MAX`]; the host generator refuses one above it or below 1 (R-502).
pub const N_MAX: ConstantBuilder = ConstantBuilder {
    name: "n_max",
    value: Some(Value::Exact(64.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(SUBSTEP_PARAMETERS),
    relative_basis: None,
    provisional: None,
};

/// `L_max`, the `N_sub` threshold table's maximum length (R-502; REQ-INT-094): the number of thresholds `SimUniforms`
/// holds, the leaves of the comparison tree less one, and the largest `N_max` the host generator accepts. 256,
/// TASK-M3-03's proposal (R-71), provisional until the M3 gate. Its evidence: the table takes `4·L_max` = 1 KiB of
/// `SimUniforms` on every backend, as 64 rows of four u32 (a uniform array's 16-byte stride, so no padding), within
/// WebGPU's default 64 KiB uniform binding and Vulkan's guaranteed 16 KiB; the generated tree is 256 comparisons and
/// 257 leaves, at most `⌈log₂ 257⌉` = 9 comparisons deep per lookup; and with `horizon_steps` at most 65535
/// ([`HORIZON_STEPS_MAX`]) the exact `total_substeps` u32 holds `65535 × 256` = 16,776,960 ≤ 2³² − 1 with room, the bound
/// allowing an `N_max` up to 65537. Four times the default `N_max`, so raising the cap to resolve close encounters
/// before the integration floor (integrator_contract Part 3) has two doublings of room.
pub const NSUB_TABLE_MAX: ConstantBuilder = proposed(
    "nsub_table_max",
    256.0,
    Admissibility::CanonicalUnits,
    "REQ-INT-094",
    "M3",
);

/// The least threshold the host generator accepts where it decides `N_sub` (`THR[n]`, `n < N_max`), `2⁻⁵⁵`, a `d²`.
/// Derived from the bucket's `d²` form (dd_integrator §3.3, the determinism pin; R-547): the square's floor sets an
/// axis square below `2⁻⁸⁰` to 0, lowering `d²` by less than `2⁻⁷⁹`, so at a threshold of at least `2⁻⁵⁵` it moves a
/// decision only within `2⁻²⁴` relative of the edge, one f32 unit roundoff beside the threshold's and `d²`'s own
/// roundings (`kernel::driver::nsub_table`). Below it the floor alone could decide `N_sub` against the specification
/// (REQ-INT-028), so the generator refuses such a sim key (R-502); `2⁻⁵⁵` is a closest approach of about `5·10⁻⁹`
/// canonical lengths. A settled consequence of the floor, not a calibration.
pub const NSUB_THRESHOLD_LEAST: ConstantBuilder = ConstantBuilder {
    name: "nsub_threshold_least",
    value: Some(Value::Exact(2.775_557_561_562_891_4e-17)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Corpus {
        file: "docs/design/principia_dd_integrator.md",
        section: "3.3 Substep law — and the determinism pin, made concrete",
    }),
    relative_basis: None,
    provisional: None,
};

// ── The wrapper's loop parameters (integrator_contract Part 3, Part 5; R-132, R-575, R-610; TASK-M3-06) ───────────
//
// `SimUniforms`' defaults (engine's `contract::sim_uniforms`), each a sim-key value in canonical units (`G = M = I = 1`,
// Part 5), and the horizon's cap and macro-step floor, to which dispatch holds a sim key (engine's
// `dispatch::validate`). The substep law's three defaults are above.

/// A settled default of the wrapper's loop, admissible as expressed in canonical units, with its citation.
const fn wrapper(name: &'static str, value: f64, citation: Citation) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(citation),
        relative_basis: None,
        provisional: None,
    }
}

/// `T_horizon`'s default, 50, physical time in canonical units (Part 3, Part 5; R-132, kept by R-575 and R-610).
pub const T_HORIZON_DEFAULT: ConstantBuilder =
    wrapper("t_horizon_default", 50.0, SUBSTEP_PARAMETERS);

/// The horizon's cap, 200: `T_horizon ∈ [0.4, 200]`, the cap until long horizons are measured for cost (R-610). The
/// floor is no entry of its own: it is one escape window, [`ESCAPE_WINDOW`], and follows the window's value.
pub const T_HORIZON_MAX: ConstantBuilder = wrapper(
    "t_horizon_max",
    200.0,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section: "R-610 — The horizon's floor is one closure window, 0.4, below which the escape arm cannot fire, and the settings say so; the cap stays at 200 until long horizons are measured for cost: `T_horizon ∈ [0.4, 200]`, default 50 *(closes RQ-555; amends R-575's interim range)*",
    },
);

/// The macro-step's floor, `10⁻³`: `dt_macro = max(10⁻³, T/65535)` (R-132), so the macro-step is `10⁻³` up to
/// `T = 65.535` and `T/65535` above, where `⌈T/dt_macro⌉` stays at [`HORIZON_STEPS_MAX`].
pub const DT_MACRO_FLOOR: ConstantBuilder = wrapper(
    "dt_macro_floor",
    1e-3,
    Citation::Corpus {
        file: "fixtures/ledger/rulings.md",
        section:
            "R-132 — The R-71/R-72 classification is accepted, with three changes *(closes RQ-110)*",
    },
);

/// The escape window, 0.4 time units, provisional (R-29): the window `|Δn̂|` is taken over (Part 3). The horizon's
/// floor is one window (R-610): below it the escape arm cannot fire. Its confirmation is REQ-EVT-033's calibration over a
/// window ladder holding 0.4 (TASK-M3-34, `cargo xtask gate escape-window-ladder --propose`), so the entry is provisional
/// until M3 under that requirement (R-698).
pub const ESCAPE_WINDOW: ConstantBuilder = proposed(
    "escape_window",
    0.4,
    Admissibility::CanonicalUnits,
    "REQ-EVT-033",
    "M3",
);

/// The distance floor's reach, 10, in units of the initial hyperradius `R_0`: the escape rule `DistanceFloor`
/// (`kernel::detect::escape_rule`) fires where the farthest body is beyond `10 R_0` from the other two's centre of mass,
/// prin-rs's naive distance baseline ("the farthest body beyond `10 R0` has escaped"), ported as measured there.
pub const ESCAPE_DISTANCE_FLOOR: ConstantBuilder = ConstantBuilder {
    name: "escape_distance_floor",
    value: Some(Value::Exact(10.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::PrinRs {
        commit: "57a7f5e",
        path: "results/chazy/README.md",
    }),
    relative_basis: None,
    provisional: None,
};

/// The escape settling threshold `tau`, `10⁻³`, a bound on `|Δn̂|`, a pure number: Part 3 gives no value, and R-173
/// rules this one, the provisional `tau` (REQ-EVT-024), prin-rs's `CLOSURE_TAU`, inside the recorded range
/// `7.04·10⁻⁵ … 2.70·10⁻²` and near its geometric mean. The confirmed `tau`, REQ-EVT-025's calibration inside the
/// re-measured gap, replaces it at the M3 gate, so the entry is provisional until M3 and cites that requirement
/// (R-427; dd_generation_root §3.8). Re-measured by TASK-M3-34 (`cargo xtask gate tau-gap --propose`): no false positive
/// up to 1.353e-2, but the gap its criterion reads is 1.08× and its middle half holds no one-figure value, so the
/// value stays at 1e-3 until the owner settles it.
pub const TAU: ConstantBuilder = proposed(
    "tau",
    1e-3,
    Admissibility::CanonicalUnits,
    "REQ-EVT-025",
    "M3",
);

/// The Chazy classifier's parabolic band `ε`, 0.05, the half-width of the band in a two-body `K/U` about 1
/// (chazy drill-down §3.3): prin-rs PR #32's `ChazyCfg::default()`, not swept (§11.2). Provisional until the M7 gate,
/// where REQ-EVT-028's calibration confirms it (R-427).
pub const CHAZY_EPSILON: ConstantBuilder = proposed(
    "chazy_epsilon",
    0.05,
    Admissibility::CanonicalUnits,
    "REQ-EVT-028",
    "M7",
);

/// The Chazy classifier's `h_far`, 5: the hierarchy ratio a body must pass to commit, and the dispersal distance in
/// units of `R_0` (chazy drill-down §3.3): prin-rs PR #32's default; 3, 5 and 10 tried, 3 and 5 within 2 points of
/// correct share (§4.1, §11.2). Provisional until the M7 gate (REQ-EVT-029; R-427).
pub const CHAZY_H_FAR: ConstantBuilder = proposed(
    "chazy_h_far",
    5.0,
    Admissibility::CanonicalUnits,
    "REQ-EVT-029",
    "M7",
);

/// The Chazy classifier's `os_ratio`, 25: `I_max / I` above which a bound system reads OS-candidate (chazy drill-down
/// §3.3): prin-rs PR #32's default, measured at the snapshot cadence, not swept, the label unvalidated (§4.2, §11.2).
/// Provisional until the M7 gate (REQ-EVT-030; R-427).
pub const CHAZY_OS_RATIO: ConstantBuilder = proposed(
    "chazy_os_ratio",
    25.0,
    Admissibility::CanonicalUnits,
    "REQ-EVT-030",
    "M7",
);

/// The Chazy classifier's tidal tolerance `δ`, `10⁻⁵`, read only by the tidal gate and the Fewbody reference
/// (chazy drill-down §3.3, §3.6, §3.7). Provisional until the M7 gate, with `h_far` (REQ-EVT-029; R-427).
pub const CHAZY_DELTA: ConstantBuilder = proposed(
    "chazy_delta",
    1e-5,
    Admissibility::CanonicalUnits,
    "REQ-EVT-029",
    "M7",
);

/// A calibration of a Chazy time stain, citing the `section` of the Chazy drill-down that gives it.
const fn chazy_time(name: &'static str, value: f64, section: &'static str) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(Citation::Corpus {
            file: "docs/design/principia_dd_chazy_final_motion.md",
            section,
        }),
        relative_basis: None,
        provisional: None,
    }
}

/// The time by which a class that settled is drawn palest in the "when it was decided" stain, 10 (chazy drill-down
/// §10.8.1). Its shader's `t_pale`.
pub const CHAZY_DECIDED_PALE: ConstantBuilder =
    chazy_time("chazy_decided_pale", 10.0, "10.8.1 When it was decided");

/// The time from which a class that settled is drawn darkest in the "when it was decided" stain, 800 (chazy drill-down
/// §10.8.1). Its shader's `t_dark`.
pub const CHAZY_DECIDED_DARK: ConstantBuilder =
    chazy_time("chazy_decided_dark", 800.0, "10.8.1 When it was decided");

/// How far the "what just changed" stain dims a sample whose class did not change: its class's linear colour times 0.25,
/// which is OKLab lightness times 0.63.
pub const CHAZY_UNCHANGED_DIM: ConstantBuilder =
    chazy_time("chazy_unchanged_dim", 0.25, "10.8.2 What just changed");

const ONE_CLOCK: Citation = Citation::Corpus {
    file: "docs/design/principia_one_march.md",
    section: "One clock",
};

/// `Δ_sync`'s default, 1/8 of a time unit: the one sampling grid, `t = k·Δ_sync`, for every pair, independent of the
/// horizon and of frame timing. A runtime setting on the sim key; at 1/8 the march is bitwise the one the regularisers'
/// fixed reference quantum `Δ_ref` sizes its steps from.
pub const DELTA_SYNC: ConstantBuilder = wrapper("delta_sync", 0.125, ONE_CLOCK);

/// `Δ_sync`'s floor, 1/100 of a time unit. The stored event ticks are `τ = dt_step`, or `T/65535` past
/// `T = 65.535`, at most `200/65535 ≈ 0.00305` at the horizon's cap; a landing grid at or finer than the tick puts two
/// landings on one tick, and `n_land = ⌊t_end_step·τ/Δ_sync⌋` no longer counts them. 0.01 is over three ticks at the
/// cap, so every interval keeps ticks of its own.
pub const DELTA_SYNC_MIN: ConstantBuilder = wrapper("delta_sync_min", 0.01, ONE_CLOCK);

/// The collision radius `r_coll`'s default, `10⁻³` of `R`, a length in canonical units, where `R = √I = 1` (Part 5): it
/// separates tail from bulk on the slices measured, and no more (Part 7). A user-exposed sim-key value, nonzero by
/// default (dd_generation_root §3.7, "Open").
pub const R_COLL: ConstantBuilder = wrapper(
    "r_coll",
    1e-3,
    Citation::Corpus {
        file: "docs/contracts/principia_integrator_contract.md",
        section: "Part 7 — Detectors as the `SimState` producer",
    },
);

/// The softening length `epsilon`'s default, 0, a length in canonical units: optional, fixed at `t = 0`, never
/// co-moving; a run with `epsilon > 0` is tagged and never pooled with one at 0 (dd_generation_root §3.7, "Open").
pub const EPSILON: ConstantBuilder = wrapper(
    "epsilon",
    0.0,
    Citation::Corpus {
        file: "docs/design/principia_dd_generation_root.md",
        section: "Open",
    },
);

/// `r_close`'s default, 0.01, the close-encounter counting distance, a length (Part 3).
pub const R_CLOSE: ConstantBuilder = wrapper("r_close", 0.01, SUBSTEP_PARAMETERS);

/// `eps_E`'s default, `10⁻⁶`, the relative energy drift's floor at rest starts (Part 3).
pub const EPS_E: ConstantBuilder = wrapper("eps_e", 1e-6, SUBSTEP_PARAMETERS);

/// `eps_L`'s default, `10⁻⁶`, the relative angular momentum drift's floor at rest starts (Part 3).
pub const EPS_L: ConstantBuilder = wrapper("eps_l", 1e-6, SUBSTEP_PARAMETERS);

/// The gravitational constant `G`, 1 (Part 3; Part 5's unit system).
pub const G: ConstantBuilder = wrapper("g", 1.0, SUBSTEP_PARAMETERS);

/// The total mass `M_total`, 1 (Part 3; Part 5's unit system).
pub const M_TOTAL: ConstantBuilder = wrapper("m_total", 1.0, SUBSTEP_PARAMETERS);

/// The section that places the chart's addressing space: `Φ : [0,1]² → Y`, `(s, t) ∈ [0,1]²` (chart_decoder_contract
/// Part 3).
const ADDRESSING: Citation = Citation::Corpus {
    file: "docs/contracts/principia_chart_decoder_contract.md",
    section: "Part 3 — Charts",
};

/// The centre of the view's window over a chart's whole square `[0,1]²`, `Φ`'s own domain, on each axis
/// (chart_decoder_contract Part 3; engine's `Window::SQUARE`, TASK-M2-21).
pub const WINDOW_SQUARE_CENTRE: ConstantBuilder = chart("window_square_centre", 0.5, ADDRESSING);

/// The half-width of the view's window over a chart's whole square `[0,1]²` on each axis (chart_decoder_contract
/// Part 3; engine's `Window::SQUARE`, TASK-M2-21).
pub const WINDOW_SQUARE_HALF: ConstantBuilder = chart("window_square_half", 0.5, ADDRESSING);

const JACOBI_AC: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_composition.md",
    section: "3.2 The primitives of the full order",
};

/// `L`, the collinear-perpendicular Jacobi plane's home preset: the paper's `L = ac + bd` at `b = 1`, 0.9, the third of
/// the four values its Figs. 7 and 8 scan (Janković, Dmitrašinović & Šuvakov 2020, Comput. Phys. Commun. 250, 107052,
/// p. 9).
pub const JACOBI_AC_HOME_L: ConstantBuilder = chart("jacobi_ac_home_l", 0.9, JACOBI_AC);

/// The Jacobi plane's home window on `a`, the paper's range of Figs. 7 and 8, `[0.10, 0.29]` (same page).
pub const JACOBI_AC_A_MIN: ConstantBuilder = chart("jacobi_ac_a_min", 0.10, JACOBI_AC);
/// See [`JACOBI_AC_A_MIN`].
pub const JACOBI_AC_A_MAX: ConstantBuilder = chart("jacobi_ac_a_max", 0.29, JACOBI_AC);

/// The Jacobi plane's home window on `c`, `[−2.9, −1.1]` (same page).
pub const JACOBI_AC_C_MIN: ConstantBuilder = chart("jacobi_ac_c_min", -2.9, JACOBI_AC);
/// See [`JACOBI_AC_C_MIN`].
pub const JACOBI_AC_C_MAX: ConstantBuilder = chart("jacobi_ac_c_max", -1.1, JACOBI_AC);

/// The `a` at which a body sits at the other two's midpoint: `1/√3` (the plane's `ξ = −√3/(2a)` is then `−3/2`).
pub const JACOBI_AC_A_MIDPOINT: ConstantBuilder =
    chart("jacobi_ac_a_midpoint", 0.577_350_269_189_625_7, JACOBI_AC);

/// The `a` at which two bodies meet: `√3`.
pub const JACOBI_AC_A_COLLISION: ConstantBuilder =
    chart("jacobi_ac_a_collision", 1.732_050_807_568_877_2, JACOBI_AC);

/// `z_q3`'s index in the latent `z ∈ ℝ⁸`, 5: chart_decoder_contract Part 2's block order puts the momentum block at
/// `z[2:6]`, its controls `z_q0 … z_q3` in turn, so `z_q3` is its last (the order `z_α, z_β, z_q0, z_q1, z_q2, z_q3,
/// z_μ1, z_μ2`, R-457). The slice frame's default, the GUI's slice axis before R-459 (gui_state_contract §2; engine's
/// `Z_Q3`, TASK-M6-38). Admissible as expressed in canonical units: a dimension index, no unit.
pub const SLICE_AXIS_Z_Q3: ConstantBuilder = chart(
    "slice_axis_z_q3",
    5.0,
    Citation::Corpus {
        file: "docs/contracts/principia_chart_decoder_contract.md",
        section: "Part 2 — The decoder",
    },
);

// ── The invariant monitor and the drift views (TASK-M3-05; REQ-INT-085, REQ-TOOL-150; R-71, R-381, R-382) ──────────
//
// The relative-drift floors' defaults, the names the read side and the views read `EPS_E` and `EPS_L` by, and three
// values the corpus leaves open, each proposed with its evidence and provisional until the M3 gate (R-427): the drift
// suspect predicates' two thresholds (REQ-INT-085) and the `lin` override's ranges of the two drift views
// (REQ-TOOL-150). The evidence is `validation::drift`'s measurement on dd_integrator §5's tests 2 and 7, Euler, RK4,
// KDK, Yoshida-4 and Yoshida-6 at CPU-f32 and CPU-f64 through the one wrapper, read as the predicates read it: the
// stored latches, the f16 `dE_max` and `dLz_max`, and the stored `E_0` (`crates/validation/tests/drift_proposals.rs`,
// which prints the table). Each threshold and range is a power of two, so the f32 WGSL literal and the f64 value are
// the one number.

/// `ε_E`'s default, 10⁻⁶: the relative energy drift's floor, `δ_E = ΔE / max(ε_E, |E₀|)`, a sim-key parameter
/// (integrator contract Part 3; dd_integrator §3.5). The energy-suspect predicate and the energy-drift view's
/// compactions read it where no sim key gives another. It is the register's [`EPS_E`], Part 3's one row, so a ruling
/// that changes the sim key's default changes this floor with it.
pub const EPS_E_DEFAULT: ConstantBuilder = EPS_E;

/// `ε_L`'s default, 10⁻⁶: the relative `L_z` drift's floor, `δ_L = ΔL_z / max(ε_L, |L_{z,0}|)`, a sim-key parameter
/// (integrator contract Part 3; dd_integrator §3.5). The `L_z`-drift view's compactions read it where no sim key gives
/// another. It is the register's [`EPS_L`], Part 3's one row, so a ruling that changes the sim key's default changes
/// this floor with it.
pub const EPS_L_DEFAULT: ConstantBuilder = EPS_L;

/// The measurement the drift thresholds and ranges are proposed from (dd_integrator §5's tests 2 and 7).
const DRIFT_MEASUREMENT: Citation = Citation::Corpus {
    file: "docs/design/principia_dd_integrator.md",
    section: "5. Unit tests",
};

/// The energy-suspect threshold `τ_E` on the relative energy drift the stored latches give,
/// `dE_max / max(ε_E, |E_0|) > τ_E` (dd_integrator §3.5; payload §5). A proposal, provisional until the M3 gate: 2⁻⁸ ≈
/// 3.91e-3, the power of two at the geometric middle of the gap on test 2's orbit (marched at `dt_step = 0.001` to
/// `T = 200`) between the symplectic occupants, at most 7.99e-5 (KDK at f32), and Euler, 0.134 at f32 and f64. On test 2
/// Euler lights it and no symplectic occupant does at either precision, test 2's pass condition; RK4 reads 6.04e-5 at
/// f32, unlit. On test 7's close encounter KDK's recovered spike reads 8.82e-3 at f32 and 8.89e-3 at f64 and lights it,
/// recorded, not a criterion; Yoshida-4 and Yoshida-6 read at most 1.87e-4, and Euler 1.70.
pub const SUSPECT_ENERGY_THRESHOLD: ConstantBuilder = ConstantBuilder {
    name: "suspect_energy_threshold",
    value: Some(Value::Threshold(1.0 / 256.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-INT-085")),
    provisional: Some("M3"),
    relative_basis: Some(RelativeBasis::Gap {
        source: DRIFT_MEASUREMENT,
        below: Population {
            name: "test 2's orbit, KDK, Yoshida-4 and Yoshida-6 at f32 and f64: the stored dE_max / max(ε_E, |E_0|)",
            lo: 0.0,
            hi: 7.9883e-5,
            count: 6,
        },
        above: Population {
            name: "test 2's orbit, Euler at f32 and f64: the stored dE_max / max(ε_E, |E_0|)",
            lo: 0.13433,
            hi: 0.13433,
            count: 2,
        },
    }),
};

/// The `L_z`-suspect threshold `τ_L` on the absolute `L_z` drift the stored latch gives, `dLz_max > τ_L`
/// (dd_integrator §3.5; payload §5). A proposal, provisional until the M3 gate: 2⁻¹⁴ ≈ 6.10e-5, the power of two at
/// the geometric middle of the gap between the symplectic occupants' round-off on tests 2 and 7, at most 1.13e-5 (KDK
/// at f32, test 2), and Euler's drift on test 2, 2.39e-4 at f32 and f64. Euler lights it on test 2, and no symplectic
/// occupant on either test at either precision; RK4 reads at most 3.23e-6, unlit, recorded with no requirement.
pub const SUSPECT_LZ_THRESHOLD: ConstantBuilder = ConstantBuilder {
    name: "suspect_lz_threshold",
    value: Some(Value::Threshold(1.0 / 16_384.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration("REQ-INT-085")),
    provisional: Some("M3"),
    relative_basis: Some(RelativeBasis::Gap {
        source: DRIFT_MEASUREMENT,
        below: Population {
            name: "tests 2 and 7, KDK, Yoshida-4 and Yoshida-6 at f32 and f64: the stored dLz_max",
            lo: 0.0,
            hi: 1.1265e-5,
            count: 12,
        },
        above: Population {
            name: "test 2's orbit, Euler at f32 and f64: the stored dLz_max",
            lo: 2.3890e-4,
            hi: 2.3937e-4,
            count: 2,
        },
    }),
};

/// The energy-drift view's `lin` range `R`, `range_norm(x, −R, R, false, ·)` (render contract Part 5). A proposal,
/// provisional until the M3 gate: 2⁻⁴ = 0.0625, a power of two that holds Euler's drift on test 2's orbit, final and
/// max, 1.57e-2 at f32 and f64, so Euler's final drift sits at `t` ≈ 0.63, inside the ramp, and RK4's, 6.88e-6 at f32,
/// at the neutral's side, a distinct pixel; the symplectic occupants read as the neutral `c0`, as the proposal allows.
/// Test 7's drifts, Euler's 0.29, saturate, recorded.
pub const DRIFT_LIN_R_E: ConstantBuilder = proposed(
    "drift_lin_r_E",
    1.0 / 16.0,
    Admissibility::CanonicalUnits,
    "REQ-TOOL-150",
    "M3",
);

/// The `L_z`-drift view's `lin` range `R` (render contract Part 5). A proposal, provisional until the M3 gate: 2⁻¹⁰ ≈
/// 9.77e-4, a power of two that holds Euler's `L_z` drift on test 2's orbit, final and max, at most 2.39e-4, so
/// Euler's final drift, 3.58e-5 at f32 and 3.21e-5 at f64, sits at `t` ≈ 0.52 and RK4's, −2.30e-6 at f32, at
/// `t` ≈ 0.499, distinct pixels; test 7's, Euler's 1.1e-2, saturates.
pub const DRIFT_LIN_R_LZ: ConstantBuilder = proposed(
    "drift_lin_r_Lz",
    1.0 / 1024.0,
    Admissibility::CanonicalUnits,
    "REQ-TOOL-150",
    "M3",
);
/// The ruling that settles the tilt's two maps, Tip as sheet's wrap in total tip and Lean each axis's dead zone
/// (R-474).
const R474: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-474 — RQ-340 is ruled: two tilt maps, \"Tip as sheet\", the nav cube's axis-angle map and the default, and \"Lean each axis\", today's, an option, differing only with one target and both angles set; Tip as sheet carries on over the pole, wrapped only in total tip at 360° and never folded onto its 180° partner; planes are compared up to sign and never written back; the map is recorded everywhere as `tilt_map`; the compass draws the active map, B11 revisited; Lean's Gram factor and warnings; every readout shows each axis's components *(closes RQ-340; amends R-451, R-457 and R-459)*",
};

/// `|τ|` at Lean each axis's dead zone, 90, in degrees: there the other angle stops moving the plane, and with one
/// target `|τ₁| = |τ₂| = 90°` is the rank-losing corner (R-474 R8). Admissible as expressed in canonical units: the
/// stored angles' own unit, degrees, exact.
pub const TILT_RIGHT_ANGLE: ConstantBuilder = chart("tilt_right_angle", 90.0, R474);

/// The total tip past which Tip as sheet wraps, 180, in degrees: for `m > 180°` the angles become `τ·(m − 360)/m`
/// (R-474 R3, K3). Admissible as expressed in canonical units: degrees, exact.
pub const TILT_HALF_TURN: ConstantBuilder = chart("tilt_half_turn", 180.0, R474);

/// A whole turn, 360, in degrees: Tip as sheet's angles are wrapped in total tip at 360°, `τ·(m − 360)/m` (R-474 R3,
/// K3). Admissible as expressed in canonical units: degrees, exact.
pub const TILT_TURN: ConstantBuilder = chart("tilt_turn", 360.0, R474);

/// The table of the construction charts' hidden coordinates, their physical parameters (R-633; chart_reference §4.5,
/// "Hidden coordinates under tilt and slice"): `ν₀` on the mass simplex, the held `L_z` on `(ν, K)` and `Φ_θ,K`, the
/// held `K` on `Φ_θ,L_z`.
const HIDDEN_PHYSICAL: Citation = Citation::Corpus {
    file: "docs/design/principia_chart_reference.md",
    section: "4.5 The Burrau-family chart maps",
};

/// `ν₀`'s index as a hidden coordinate, 8: the first index past the latent `z ∈ ℝ⁸`'s controls `0..8`
/// (chart_decoder_contract Part 2's block order), so a tilt or a slice of it moves no latent control (R-633;
/// chart_reference §4.5's table; `kernel::chart::construction::NU0`, TASK-M2-52). Admissible as expressed in canonical
/// units: a dimension index, no unit.
pub const HIDDEN_NU0: ConstantBuilder = chart("hidden_nu0", 8.0, HIDDEN_PHYSICAL);

/// The held `L_z`'s index as a hidden coordinate on `(ν, K)` and `Φ_θ,K`, 9: the next past `ν₀`'s (R-633;
/// chart_reference §4.5's table; `kernel::chart::construction::HELD_LZ`, TASK-M2-52). Admissible as expressed in
/// canonical units: a dimension index, no unit.
pub const HIDDEN_HELD_LZ: ConstantBuilder = chart("hidden_held_lz", 9.0, HIDDEN_PHYSICAL);

/// The held `K`'s index as a hidden coordinate on `Φ_θ,L_z`, 10: the next past the held `L_z`'s (R-633;
/// chart_reference §4.5's table; `kernel::chart::construction::HELD_K`, TASK-M2-52). Admissible as expressed in
/// canonical units: a dimension index, no unit.
pub const HIDDEN_HELD_K: ConstantBuilder = chart("hidden_held_k", 10.0, HIDDEN_PHYSICAL);

/// A saved chart travels by value (R-483 H3; R-475 L4, L5): its definition, the parent's params included, as doubles.
const SAVED_BY_VALUE: Citation = Citation::Corpus {
    file: "fixtures/ledger/rulings.md",
    section: "R-483 — Export, sharing and the embedded record carry the decoder: `SimConfig`'s `Links` holds each block's link id and parameter values, the one place they live, written in full even at the defaults; the embedded record's list gains the links, the tilt fields, the energy-axis mappings and a saved chart by value; a record's decoder is the build's registry plus its links, an unknown or changed link refused and never substituted; an old record reads under its own build's defaults; capacity is re-measured and a record never truncated; a link change between keyframes is a cut; the sim key and the compatibility signature gain the parameter values; two questions queued (RQ-384, RQ-385)",
};

/// A saved curved chart's header, 11 words: the kind, the parent's registry index, the slice centre's two, the stored
/// angles `τ₁`, `τ₂`, the map, the targets `X`, `Y` and the two spans (`engine::path::saved`).
/// Admissible as expressed in canonical units: a word count, no unit.
pub const SAVED_HEADER_WORDS: ConstantBuilder = chart("saved_header_words", 11.0, SAVED_BY_VALUE);

/// A saved curved chart's parent, 20 words: its form, then its params, the longest being the shape sphere's 19
/// (a parent chart's id and params; `kernel::chart::parent::PARAMS`). Admissible as
/// expressed in canonical units: a word count, no unit.
pub const SAVED_PARENT_WORDS: ConstantBuilder = chart("saved_parent_words", 20.0, SAVED_BY_VALUE);

/// A saved curved chart saved again carries its later levels `R′`, `R″` after the parent's params: 2 of them
/// (`engine::path::saved`). Admissible as expressed in canonical units: a count, no unit.
pub const SAVED_AGAIN_LEVELS: ConstantBuilder = chart("saved_again_levels", 2.0, SAVED_BY_VALUE);

/// One later level of a saved chart, 10 words: whether it is present, the stored angles `τ₁`, `τ₂`, the map, the
/// targets `X`, `Y`, the two spans and the centre's two (`engine::path::saved`). Admissible as expressed in canonical
/// units: a word count, no unit.
pub const SAVED_LEVEL_WORDS: ConstantBuilder = chart("saved_level_words", 10.0, SAVED_BY_VALUE);

/// A saved oblique chart, 25 words: the kind, then `z₀`, `q₁`, `q₂`, eight each (`engine::path::saved`).
/// Admissible as expressed in canonical units: a word count, no unit.
pub const SAVED_OBLIQUE_WORDS: ConstantBuilder = chart("saved_oblique_words", 25.0, SAVED_BY_VALUE);

// ── The collision test's floor's record (integrator_contract Part 7, "The floor's record, defined"; R-954, R-973;
// REQ-EVT-035; TASK-M3-71) ───────────────────────────────────────────────────────────────────────────────────────────
//
// The payload's `coll_floor` stores the floor `2^c` as the code `c + 41`, `c = clamp(e − 23, −40, 104)` (dd_simstate_payload
// §2, `coll_floor_bits`), which `kernel::detect::collision` forms and `engine::export::below_floor` reads, through the
// generated `FLOOR_CODE_BIAS`, `FLOOR_EXP_MIN` and `FLOOR_EXP_MAX`.

/// Part 7, where the floor's record is defined (R-954, R-973; REQ-EVT-035).
const COLL_FLOOR_RECORD: Citation = Citation::Corpus {
    file: "docs/contracts/principia_integrator_contract.md",
    section: "Part 7 — Detectors as the `SimState` producer",
};

/// The least floor's exponent, −40: below `2⁻⁴⁰` the collision test's per-axis square is 0
/// (`kernel::driver::substep::square`), so no floor below it is resolved (Part 7; R-973). Admissible as the test's own
/// achievable extreme.
pub const FLOOR_EXP_MIN: ConstantBuilder = maximum("floor_exp_min", -40.0, COLL_FLOOR_RECORD);

/// The greatest floor's exponent, 104: the f32 spacing at the largest finite exponent, `2¹²⁷⁻²³` (Part 7; R-973).
/// Admissible as the format's achievable extreme.
pub const FLOOR_EXP_MAX: ConstantBuilder = maximum("floor_exp_max", 104.0, COLL_FLOOR_RECORD);

/// The code's bias, 41: the floor `2^c` is stored as `c + 41`, so codes run from 1 (`2⁻⁴⁰`) to 145 (`2¹⁰⁴`) and 0 is
/// "not recorded" (dd_simstate_payload §2, `coll_floor_bits`; Part 7; R-973). Admissible as expressed in canonical
/// units: a code offset, no unit.
pub const FLOOR_CODE_BIAS: ConstantBuilder = chart("floor_code_bias", 41.0, COLL_FLOOR_RECORD);

/// A number of the hover trace, expressed in the plane's canonical units, cited to the lines design's traces section.
const fn trace(name: &'static str, value: f64) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(Citation::Corpus {
            file: "docs/design/principia_lines.md",
            section: "8. Traces",
        }),
        relative_basis: None,
        provisional: None,
    }
}

/// The deepest midpoint halving of one integrator step when the trace is densified.
pub const TRACE_MAX_DEPTH: ConstantBuilder = trace("trace_max_depth", 14.0);
/// The most points one trace holds; past it the line is cut and the trace is marked incomplete.
pub const TRACE_MAX_POINTS: ConstantBuilder = trace("trace_max_points", 200_000.0);
/// The largest turn, in radians, between a densified piece and its halves before the piece is split again.
pub const TRACE_TURN: ConstantBuilder = trace("trace_turn", 0.35);
/// The reciprocal of the shortest piece, as a fraction of the smoothing gap, that is still split for turning.
pub const TRACE_SHORTEST: ConstantBuilder = trace("trace_shortest", 64.0);
/// The plane distance below which consecutive interior steps are thinned before densifying.
pub const TRACE_STEP_GAP: ConstantBuilder = trace("trace_step_gap", 2e-3);
/// The lowest ink a point off the slice plane fades to.
pub const TRACE_FADE_FLOOR: ConstantBuilder = trace("trace_fade_floor", 0.18);
/// The off-plane distance over which ink falls by a factor e.
pub const TRACE_FADE_SCALE: ConstantBuilder = trace("trace_fade_scale", 1.2);
/// The plane distance at which the f32 field march and the f64 trace march are said to have parted.
pub const TRACE_PART: ConstantBuilder = trace("trace_part", 1e-3);

/// A chord mark of the CPU / GPU comparison, a distance on the shape sphere, cited to the honesty design's marks.
const fn honesty(name: &'static str, value: f64) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(Citation::Corpus {
            file: "docs/design/principia_honesty_precision.md",
            section: "3.2 The chord and the two marks",
        }),
        relative_basis: None,
        provisional: None,
    }
}

/// "Faithful until": the chord between two runs past which they are no longer in the linear regime.
pub const HONESTY_FAITHFUL: ConstantBuilder = honesty("honesty_faithful", 1e-3);
/// "Parted at": the chord between two runs past which they have decorrelated.
pub const HONESTY_PARTED: ConstantBuilder = honesty("honesty_parted", 0.1);

/// The Inspector's two-path agreement factor `k`: the two ingestion paths agree where the Part 4 distance between an
/// IC's chart-encode state `D(E(C(x)))` and `C(x)` is at most `k·max(κ_C, 1)·ε₆₄`, below the conditioning threshold.
/// Proposed from the `inspector-routing` gate's measurement over random ICs, provisional until the M8 gate.
pub const ROUTING_AGREEMENT: ConstantBuilder = ConstantBuilder {
    name: "routing_agreement",
    value: Some(Value::Exact(30.0)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "ic_inspector_scratchpad, Degeneracy routing: the two paths' agreement factor",
    )),
    relative_basis: None,
    provisional: Some("M8"),
};

/// The IC record's residual bound: a reopened `principia.ic/1` record whose stored `z` lies within this Euclidean
/// distance on ℝ⁸ of the `z` recomputed from its `as_built` is recovered with the residual shown, and one beyond it is
/// corrupt (ic_save §3.2). Reopened on the build that saved it the residual is exactly 0; only another build's encode
/// can move it, so the bound is the `inspector-roundtrip` gate's on `‖z − E(D(z))‖`, 1.2e-13, a whole decode and encode
/// of rounding. Provisional until the M8 gate.
pub const IC_RESIDUAL_BOUND: ConstantBuilder = ConstantBuilder {
    name: "ic_residual_bound",
    value: Some(Value::Exact(1.2e-13)),
    class: Some(Admissibility::CanonicalUnits),
    citation: Some(Citation::Calibration(
        "ic_save 3.2: the bound on the IC record's z residual",
    )),
    relative_basis: None,
    provisional: Some("M8"),
};

/// A number of the browser build's membrane, cited to the section that sets its rhythm.
const fn membrane(name: &'static str, value: f64) -> ConstantBuilder {
    ConstantBuilder {
        name,
        value: Some(Value::Exact(value)),
        class: Some(Admissibility::CanonicalUnits),
        citation: Some(Citation::Corpus {
            file: "docs/contracts/principia_caching_contract.md",
            section: "Part 6a — The threading model: the render loop lives in a worker (and that worker is the wasm engine)",
        }),
        relative_basis: None,
        provisional: None,
    }
}

/// The least time between two snapshots posted to the GUI, in milliseconds.
pub const SNAPSHOT_PERIOD_MS: ConstantBuilder = membrane("snapshot_period_ms", 100.0);
/// The most bytes of one snapshot's text. The plan is unclear here (it says GUI-sized); chose half a mebibyte because it is
/// under the 64 × 64 quad's records, the smallest thing that must never cross.
pub const SNAPSHOT_MAX_BYTES: ConstantBuilder = membrane("snapshot_max_bytes", 524_288.0);
/// The fixed-point steps in one unit of an input cell: 32 bits then hold 32,767 points at a 65,536th.
pub const INPUT_SCALE: ConstantBuilder = membrane("input_scale", 65_536.0);

/// The register: the constants the payload ledger uses (TASK-M0-08), the word's per-substep crossing capacity
/// (TASK-M3-15), the chart constants the link registry reads
/// (TASK-M2-01; dd_generation_root §3.9), the invariant charts' warp defaults (TASK-M2-12), the Burrau `ν = 1/2`
/// tolerance and the Euclid plane's defaults (TASK-M2-10), the acute-angle Burrau charts' defaults (TASK-M2-11), step
/// 0's skip tolerance `τ_I` (TASK-M2-47; REQ-ENC-035), the presentation constants the generated views and the prelude read: the log floors, the hatch and the hue wheel
/// (TASK-M1-18; R-427), `r_pole` and the ‖n‖ = 1 tolerance (R-433), the shape-sphere chart's two tolerances
/// (TASK-M2-08; REQ-CHART-049, REQ-CHART-053), the curve projection's search (TASK-M2-18; REQ-ENC-020), and the
/// diverging fields' `x₀` (TASK-M7-05; REQ-COL-066). No `diffusion` sentinel: an invalid fit reads NaN by the predicate
/// `n ≥ 2` (R-245). Then the steppers' coefficients and test 3's rounding-level criterion (TASK-M3-02; REQ-INT-037,
/// REQ-VAL-191), and the substep law's defaults and its threshold table's maximum length (TASK-M3-03; R-502,
/// REQ-INT-094), and the view window's square (TASK-M2-21), and the slice frame's default axis (TASK-M6-38), and the
/// wrapper's loop parameters' defaults, the horizon's cap and the macro-step's floor (TASK-M3-06; R-132, R-610), with the
/// sync quantum `Δ_sync` (TASK-M3-40; REQ-INT-080), and the
/// tilt's angles in degrees (TASK-M2-36; R-474), and the construction charts' physical hidden coordinates' indices
/// (TASK-M2-52; R-633), and a saved chart's word counts (TASK-M2-40; R-475, R-483), and the custom-stop ramp's OKLab
/// bound (TASK-M7-11), and the arctangent generator's working precision (TASK-M2-26; REQ-GEN-044). Then the drift
/// suspect predicates' thresholds and the drift views' `lin` ranges (TASK-M3-05; REQ-INT-085, REQ-TOOL-150). Then the
/// collision floor's record's exponent bounds and code bias (TASK-M3-71; R-973, REQ-EVT-035). And the axis cap.
pub const REGISTER: &[ConstantBuilder] = &[
    HORIZON_STEPS_MAX,
    FGW_CAPACITY,
    FGW_LENGTH_SENTINEL,
    MAX_CROSSINGS_PER_SUBSTEP,
    F16_FINITE_MAX,
    F16_MIN_SUBNORMAL,
    U32_RANGE_END,
    EXACT_ROOT_START_FLOATS,
    FORWARD_TABLE_CHUNK,
    SURVEY_QUAD_SIDE,
    SURVEY_TILE_SIDE,
    DISPLAY_TARGETS,
    RENDER_TARGETS,
    MEMORY_FIXED_BYTES,
    MEMORY_FIT_MARGIN,
    MEMORY_CAP_FRACTION,
    MEMORY_PRESSURE_ONSET,
    MEMORY_ASSUMED_BYTES,
    MEMORY_PAGE_SHARE,
    MARCH_WORKERS,
    GPU_JOBS_IN_FLIGHT,
    READBACK_POLL_MICROS,
    MEASURE_GRID_SIDE,
    MEASURE_QUAD_SIDE,
    KEPT_MARCH_BYTES,
    PAGE_KEPT_MARCH_BYTES,
    LOCK_BOX_BYTES,
    TELEMETRY_IDLE_KEEP,
    DISPATCH_CHUNK_SUBSTEPS,
    DISPATCH_CALL_WORK,
    DISPATCH_CHUNK_WORK,
    BLEND_HOLD_STEPS,
    MORPH_PATCH_MISS,
    DEEP_ZOOM_SWITCH_LEVEL,
    PATCH_BOUND,
    PATCH_ROUNDING,
    F32_FLOOR_SHARE,
    F32_FLOOR_LINES,
    PRECISION_EVENT_MARGIN,
    PRECISION_EVENT_INSET,
    SIM_KEY_VERSION,
    FOLD_AREA_FLOOR,
    PATH_PROBE_SIDE,
    RETIME_KNOTS,
    GRAM_LOW_RATIO,
    GRAM_HIGH_RATIO,
    SEAM_JUMP,
    ALIGN_ITERATIONS,
    REFINE_TAU,
    REFINE_ALPHA_LO,
    REFINE_STRUCTURE_AGREE,
    REFINE_STRUCTURE_MIN,
    REFINE_MERGE_BAND,
    REFINE_ERROR_RATIO_TRUST,
    REFINE_FLOOR_SHARE,
    MU_MAX,
    Q_MAX,
    ALPHA_MIN,
    EPS_MU,
    EPS_Z,
    EPS_Q,
    DELTA_LAMBDA,
    EPS_W,
    EPS_M01,
    TANH_SAT,
    K_MAX,
    GAMMA_K,
    BURRAU_NU_HALF_TOL,
    EUCLID_M_MIN,
    EUCLID_M_MAX,
    EUCLID_NU_MIN,
    EUCLID_NU_MAX,
    BURRAU_VIEW_HALF,
    MASS_SIMPLEX_EPS_M,
    BURRAU_THETA_MIN,
    BURRAU_THETA_MAX,
    BURRAU_THETA_LZ_K,
    BURRAU_THETA_LZ_FRACTION,
    BURRAU_THETA_LZ_GAMMA_K,
    LATENT_SLIDER_SPAN,
    TAU_I,
    SINC_CUT,
    SINC_BOUND,
    LOG_FLOOR_D_MIN,
    LOG_FLOOR_DE_MAX,
    LOG_FLOOR_DE_REG_MAX,
    LOG_FLOOR_DLZ_MAX,
    LOG_FLOOR_CLOSURE_MIN,
    LOG_FLOOR_RHO_RATIO,
    LOG_FLOOR_R_MIN_PAIR_0,
    HATCH_VIOLET,
    HATCH_CYAN,
    HATCH_HALF_PERIOD,
    HUE_WHEEL_L,
    HUE_WHEEL_C,
    RAMP_OKLAB_AB_MAX,
    CHART_SLOT_SPHERE_L0,
    CHART_SLOT_SPHERE_L_SLOPE,
    CHART_SLOT_SPHERE_C,
    CHART_SLOT_PLANE_L,
    CHART_SLOT_PLANE_C,
    CHART_SLOT_CYLINDER_L0,
    CHART_SLOT_CYLINDER_L_SLOPE,
    CHART_SLOT_CYLINDER_C,
    CHART_SLOT_CYLINDER_KAPPA,
    CHART_SLOT_SIMPLEX_L,
    CHART_SLOT_SIMPLEX_C,
    CHART_SLOT_HUE_L,
    CHART_SLOT_HUE_C,
    CHART_SLOT_INDEX_L,
    CHART_SLOT_INDEX_C,
    CHART_SLOT_TRI_L_UP,
    CHART_SLOT_TRI_L_DOWN,
    CHART_SLOT_GOLDEN_L,
    CHART_SLOT_GOLDEN_C,
    CHART_SLOT_TILES_ACROSS,
    CHART_SLOT_LINE_HALF,
    CHART_SLOT_DOT_RADIUS,
    CHART_SLOT_TORUS_R_MAJOR,
    CHART_SLOT_TORUS_R_MINOR,
    CHART_SLOT_TORUS_L0,
    CHART_SLOT_TORUS_R_L,
    CHART_SLOT_TORUS_REPEATS,
    CHART_SLOT_DISP_FLOOR,
    CHART_SLOT_DISP_SPAN,
    CHART_SLOT_TILE_SAME,
    CHART_SLOT_TILE_LEFT,
    LUT_SPHERE_KAPPA,
    LUT_SPHERE_TOLERANCE,
    R_POLE,
    THETA_REF_STEPS,
    THETA_REF_NONE,
    DELTA_DEP,
    N_NORM_TOL,
    SHAPE_VEC_JS_TOL,
    SHAPE_ROUNDTRIP_BOUND,
    EPS_PHYS,
    LOCK_TOLERANCE,
    LOCK_SOLVE_TOLERANCE,
    NEAR_MATCH_TOLERANCE,
    INVARIANT_GRADIENT_TOL_EPS,
    WELFORD_SLOPE_TOL_EPS,
    DECODE_SANITY,
    ZERO_CLASS,
    LITERATURE_IMPORT_TOL,
    CURVE_GRID_LOG2,
    CURVE_GOLDEN_STEPS,
    INV_PHI,
    DIVERGING_X0_E_0,
    DIVERGING_X0_LZ_0,
    YOSHIDA4_W1,
    YOSHIDA6_W1,
    YOSHIDA6_W2,
    YOSHIDA6_W3,
    STEP_REVERSAL_TOL,
    STEP_REVERSAL_EDGE_F64,
    STEP_REVERSAL_EDGE_F32,
    STEP_REVERSAL_EDGE_MAX,
    R_SUB,
    GAMMA_SUB,
    N_MAX,
    NSUB_TABLE_MAX,
    NSUB_THRESHOLD_LEAST,
    T_HORIZON_DEFAULT,
    T_HORIZON_MAX,
    DT_MACRO_FLOOR,
    ESCAPE_WINDOW,
    ESCAPE_DISTANCE_FLOOR,
    TAU,
    CHAZY_EPSILON,
    CHAZY_H_FAR,
    CHAZY_OS_RATIO,
    CHAZY_DELTA,
    CHAZY_DECIDED_PALE,
    CHAZY_DECIDED_DARK,
    CHAZY_UNCHANGED_DIM,
    DELTA_SYNC,
    DELTA_SYNC_MIN,
    R_COLL,
    EPSILON,
    R_CLOSE,
    EPS_E,
    EPS_L,
    G,
    M_TOTAL,
    WINDOW_SQUARE_CENTRE,
    WINDOW_SQUARE_HALF,
    JACOBI_AC_HOME_L,
    JACOBI_AC_A_MIN,
    JACOBI_AC_A_MAX,
    JACOBI_AC_C_MIN,
    JACOBI_AC_C_MAX,
    JACOBI_AC_A_MIDPOINT,
    JACOBI_AC_A_COLLISION,
    SLICE_AXIS_Z_Q3,
    SUSPECT_ENERGY_THRESHOLD,
    SUSPECT_LZ_THRESHOLD,
    DRIFT_LIN_R_E,
    DRIFT_LIN_R_LZ,
    TILT_RIGHT_ANGLE,
    TILT_HALF_TURN,
    TILT_TURN,
    HIDDEN_NU0,
    HIDDEN_HELD_LZ,
    HIDDEN_HELD_K,
    SAVED_HEADER_WORDS,
    SAVED_PARENT_WORDS,
    SAVED_OBLIQUE_WORDS,
    SAVED_AGAIN_LEVELS,
    SAVED_LEVEL_WORDS,
    ARCTAN_SUM_BITS,
    FLOOR_EXP_MIN,
    FLOOR_EXP_MAX,
    FLOOR_CODE_BIAS,
    TRACE_MAX_DEPTH,
    TRACE_MAX_POINTS,
    TRACE_TURN,
    TRACE_SHORTEST,
    TRACE_STEP_GAP,
    TRACE_FADE_FLOOR,
    TRACE_FADE_SCALE,
    TRACE_PART,
    HONESTY_FAITHFUL,
    HONESTY_PARTED,
    ROUTING_AGREEMENT,
    IC_RESIDUAL_BOUND,
    SNAPSHOT_PERIOD_MS,
    SNAPSHOT_MAX_BYTES,
    INPUT_SCALE,
];
