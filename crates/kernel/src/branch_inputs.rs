//! Every input of a branch the kernel takes, enumerated: the determinism pin's list (gpu_determinism_note § "The
//! one-line law"; integrator contract Part 4).
//!
//! **The rule each multi-op input is built to.** Only operations every IEEE backend rounds alike: a correctly rounded
//! `+`, `-`, `×` of two operands, or a product whose partial products are all exact ([`IeeeBits::product`]), a
//! comparison, and bit reads. Nothing relies on a backend fusing or not fusing a multiply into the add after it, no
//! intermediate can be subnormal (a flushing backend would read it as 0), and no `pow`, `sqrt` or `/` feeds a
//! decision. Don't write a decision's input as `fma(dy, dy, dx * dx)` or as `ceil((r_sub / √d²)^1.5)`: the first
//! forks between a fusing and a non-fusing backend and between flushing and not on a subnormal `dx * dx`, the second
//! on the driver's `pow`, `sqrt` and `/`.
//!
//! **What the tests read from it.** `validation`'s `tier_l`, `tier_l_boundary_states`, `tier_l_e0_sign` and
//! `descriptor_input_forks` take their inputs and their descriptor fields from [`BRANCH_INPUTS`], and fail where an
//! entry is missing, so a branch added to the kernel without an entry here is one no fork test covers. The decode's and
//! canon's branches are listed by `validation::cross_backend::LIST`; [`DECODE_BRANCHES`] names them so this list is
//! complete beside it.
//!
//! **The one exception** is [`E0_SIGN`]: the ionisation gate decides on the sign of the stored initial energy,
//! `E_0 = K_0 + V_0`, a sum of terms of opposite sign, which cancels, so two backends that differ by an ulp in `K_0` or
//! `V_0` can differ in its sign. It is read once per trajectory at `t = 0`, from a stored value, and no code reconciles
//! it between backends: the width of the disagreement is measured and reported (`tier_l_e0_sign`).
//!
//! [`IeeeBits::product`]: crate::real::IeeeBits::product

/// One branch input of the kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BranchInput {
    /// The name the tests and the reports use.
    pub name: &'static str,
    /// What it is, in the maths.
    pub formula: &'static str,
    /// The written form the kernel builds it in, with where it is.
    pub form: &'static str,
    /// The decisions it feeds.
    pub decisions: &'static [&'static str],
    /// The descriptor fields downstream of it: `packed_a`'s fields as `PackedA` names them.
    pub fields: &'static [&'static str],
    /// Whether it is the one enumerated input a backend's rounding may move ([`E0_SIGN`]).
    pub exception: bool,
}

/// The squared separation of a pair, position-quantised.
pub const D2: BranchInput = BranchInput {
    name: "d2",
    formula: "d² = Δx² + Δy² of two bodies' f32 positions",
    form: "each position cast to f32, one subtraction per axis, each square by `driver::substep::square` (0 below 2^-40, \
           else the exact-partials `IeeeBits::product`), one addition",
    decisions: &["n_sub", "cap", "collision", "dmin_pair"],
    fields: &["state", "detail", "dmin_pair", "d_min", "saturated"],
    exception: false,
};

/// The substep bucket.
pub const N_SUB_BUCKET: BranchInput = BranchInput {
    name: "n_sub_bucket",
    formula: "N_sub = the number of thresholds d² is below, at most N_max",
    form: "`d²` against the generated threshold table by comparison alone (`driver::substep::NsubThresholds::bucket`): \
           no `pow`, `sqrt` or `/` at run time",
    decisions: &["n_sub", "cap"],
    fields: &["saturated"],
    exception: false,
};

/// The step cap.
pub const CAP: BranchInput = BranchInput {
    name: "cap",
    formula: "N_sub = N_max",
    form: "an integer comparison on the bucket's count",
    decisions: &["cap", "saturated"],
    fields: &["saturated"],
    exception: false,
};

/// The collision test.
pub const COLLISION: BranchInput = BranchInput {
    name: "collision",
    formula: "d²ₖ < r_coll², per pair",
    form: "`d2` against the sim key's f32 threshold (`detect::collision::classify`), strictly; the threshold is formed \
           once on the host",
    decisions: &["collision", "triple_collision"],
    fields: &["state", "detail"],
    exception: false,
};

/// The horizon.
pub const HORIZON: BranchInput = BranchInput {
    name: "horizon",
    formula: "macro-step count against horizon_steps",
    form: "integers: the counter and the sim key's `horizon_steps`, compared (`driver::terminal::finished`)",
    decisions: &["bounded", "finished"],
    fields: &["state"],
    exception: false,
};

/// The finite-state test.
pub const SIM_FAILED: BranchInput = BranchInput {
    name: "sim_failed",
    formula: "a non-finite component of (r, p), and whether it is a NaN",
    form: "the exponent and fraction fields of each of the twelve components, read from the bits \
           (`driver::failure::state_bits`)",
    decisions: &["sim_failed", "failure_cause"],
    fields: &["state", "detail"],
    exception: false,
};

/// The window's settling test.
pub const NHAT_CHORD: BranchInput = BranchInput {
    name: "nhat_chord",
    formula: "|Δn̂| < tau, the shape point's chord over the window",
    form: "`Σ(Nₖ − J·n̂_lagₖ)² < tau²·J²` in `canon::Wide` operations (`detect::escape::settled`): no `/`, the root \
           `s` a software one",
    decisions: &["escape"],
    fields: &["state", "detail"],
    exception: false,
};

/// The unbound test.
pub const E_REL: BranchInput = BranchInput {
    name: "e_rel",
    formula: "E_rel > 0 for the farthest body",
    form: "`|W|⁴·|D|² > 4·(M_pair + m_b)²·m_b⁴·M_pair⁶` in `canon::Wide` operations (`detect::escape::Relative`): no \
           `/` or `√`",
    decisions: &["escape", "escaper"],
    fields: &["state", "detail"],
    exception: false,
};

/// Which body is the farthest.
pub const ESCAPER: BranchInput = BranchInput {
    name: "escaper",
    formula: "the body with the largest d, the lowest index of a tie",
    form: "`|D_a|²·M_b² > |D_b|²·M_a²` in `canon::Wide` operations (`detect::escape::escaper_of`)",
    decisions: &["escaper"],
    fields: &["detail"],
    exception: false,
};

/// The ionisation gate's sign.
pub const E0_SIGN: BranchInput = BranchInput {
    name: "e0_sign",
    formula: "E_0 > 0, the stored initial energy",
    form: "the sign of the stored `E_0` (`detect::escape::ionised`), formed once at t = 0 from `K_0 + V_0`, which cancels; \
           the one input here that two backends may decide differently, reported by distance from 0 in ulps of the \
           larger of |K_0| and |V_0|",
    decisions: &["triple_ejection"],
    fields: &["detail"],
    exception: true,
};

/// Every input of the trajectory side, in the order the tests report them.
pub const BRANCH_INPUTS: [BranchInput; 10] = [
    D2,
    N_SUB_BUCKET,
    CAP,
    COLLISION,
    HORIZON,
    SIM_FAILED,
    NHAT_CHORD,
    E_REL,
    ESCAPER,
    E0_SIGN,
];

/// The decode's and canon's branches, by the names `validation::cross_backend::LIST` gives them: their inputs are
/// that list's rows, each a form read at `canon.rs`, `decode/mass.rs`, `decode/invariant.rs` or the descriptor.
pub const DECODE_BRANCHES: [&str; 17] = [
    "skip",
    "coincidence",
    "rho_zero",
    "rho_x_zero",
    "rho_y_zero",
    "lambda_signs",
    "M01_TINY",
    "INVARIANT_INFEASIBLE",
    "ENERGY_INFEASIBLE",
    "ENERGY_UNSCALABLE",
    "pole_rho_ratio",
    "pole_v0",
    "pole_virial",
    "angle_cross_zero",
    "angle_dot_zero",
    "angle_dot_negative",
    "sphere_inverse_pole",
];

/// The input named `name`.
pub fn input(name: &str) -> Option<&'static BranchInput> {
    BRANCH_INPUTS.iter().find(|b| b.name == name)
}

/// The inputs that feed the descriptor field `field`.
pub fn feeding(field: &str) -> impl Iterator<Item = &'static BranchInput> + '_ {
    BRANCH_INPUTS
        .iter()
        .filter(move |b| b.fields.contains(&field))
}
