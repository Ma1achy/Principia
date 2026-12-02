//! The descriptor audited at the inputs that feed it (pitfalls §9; `kernel::branch_inputs`): for each `packed_a` field,
//! the branch inputs the list names for it are fork-tested between the f32 and the f64 arm, and a packing-level control
//! reads 0 forks where the input-level control finds them. A descriptor is exactly as deterministic as the branches
//! feeding it, and the pack is the same shift-and-mask whatever feeds it.
//!
//! **Criteria, written before the first run.**
//! - `descriptor_input_forks`: every field has at least one listed input, and each input read on identical operands gives
//!   the same decision at f32 and f64 on every boundary state: 0 forks per field.
//! - `descriptor_input_forks_packing_level`: with the runtime-`pow` substep count feeding `saturated`, the input level
//!   finds at least one fork and the packing level, each arm's bucket packed and read back, reads 0. The count is whatever the boundary
//!   states give.
//!
//! **Domain** (pitfalls §10): fixed inputs, per step.

use kernel::detect::collision::{classify, Separations};
use kernel::driver::failure::state_detail;
use kernel::driver::substep::n_sub;
use validation::negative_control;
use validation::tier_l::{
    app_key, boundary_states, escape_at, inputs_of, lagged, pack_decisions, runtime_n_sub_f32,
    runtime_n_sub_f64,
};

/// The descriptor fields a listed branch input feeds. `last_symbol`, `i_max` and `departed` are fed by the word's
/// crossings and the Chazy latch, branch families this list does not enumerate.
const FIELDS: [&str; 5] = ["state", "detail", "saturated", "dmin_pair", "d_min"];

/// The inputs no float decides, or the exception: integers, and `E_0`'s sign, which `tier_l_e0_sign` reports.
const NOT_FORK_TESTED: [&str; 2] = ["horizon", "e0_sign"];

fn word(b: &[bool; 3]) -> u32 {
    b.iter().fold(0, |w, &x| w * 2 + u32::from(x))
}

/// One input's decision word on a state at f32 and at f64, the same bits widened; `other` is the state the f64 arm reads,
/// `s` again unless a control shows that an arm reading another state is noticed. `runtime` reads the substep count
/// through the runtime `pow` control instead of the written form.
fn decide(
    input: &str,
    s: &kernel::occupant::State<f32>,
    other: &kernel::occupant::State<f32>,
    runtime: bool,
) -> (u32, u32) {
    let (key, params, _) = app_key();
    let wide = other.r.map(|v| v.map(f64::from));
    let (d32, d64) = (Separations::of(&s.r), Separations::of(&wide));
    match input {
        "d2" => (d32.min().to_bits(), d64.min().to_bits()),
        "n_sub_bucket" | "cap" => {
            let (a, b) = if runtime {
                let d2 = d32.min();
                (
                    runtime_n_sub_f32(d2, key.r_sub as f32, key.gamma_sub as f32, params.n_max),
                    runtime_n_sub_f64(d2, key.r_sub, key.gamma_sub, params.n_max),
                )
            } else {
                (
                    n_sub(d32.min(), &params.table, params.n_max),
                    n_sub(d64.min(), &params.table, params.n_max),
                )
            };
            if input == "cap" {
                (u32::from(a == params.n_max), u32::from(b == params.n_max))
            } else {
                (a, b)
            }
        }
        "collision" => {
            let v = |d| kernel::stage::parity::verdict_word(&classify(d, &params.radius));
            (v(&d32), v(&d64))
        }
        "sim_failed" => (
            state_detail(&s.r, &s.p),
            state_detail(&wide, &other.p.map(|v| v.map(f64::from))),
        ),
        "nhat_chord" | "e_rel" | "escaper" => {
            let n_lag = lagged(s, 2.0);
            let (a, b) = (
                escape_at::<f32>(s, n_lag),
                escape_at::<f64>(other, lagged(other, 2.0)),
            );
            match input {
                "nhat_chord" => (u32::from(a.settled), u32::from(b.settled)),
                "e_rel" => (word(&a.unbound), word(&b.unbound)),
                _ => (
                    a.escaper.0 as u32 * 4 + a.escaper.1,
                    b.escaper.0 as u32 * 4 + b.escaper.1,
                ),
            }
        }
        other => panic!("{other} has no fork test here and is not named in NOT_FORK_TESTED"),
    }
}

/// The boundary states with a NaN or an infinity in each component of `(r, p)` in turn, for the finite-state test.
fn non_finite(base: &kernel::occupant::State<f32>) -> Vec<kernel::occupant::State<f32>> {
    let mut out = Vec::new();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for k in 0..12 {
            let mut s = *base;
            let v = if k < 6 {
                &mut s.r[k / 2][k % 2]
            } else {
                &mut s.p[(k - 6) / 2][k % 2]
            };
            *v = bad;
            out.push(s);
        }
    }
    out
}

/// The states `input` is fork-tested on: the boundary states, and for the finite-state test those with a non-finite
/// component too.
fn pool_of(input: &str) -> Vec<kernel::occupant::State<f32>> {
    let mut pool = boundary_states(512);
    if input == "sim_failed" {
        let bad = non_finite(&pool[0]);
        pool.extend(bad);
    }
    pool
}

/// The states at which `input`'s decision differs between the arms. With `skew` the f64 arm reads the next state: not
/// identical input, which every row must notice.
fn forks_at(input: &str, runtime: bool, skew: bool) -> (usize, usize) {
    let pool = pool_of(input);
    let n = (0..pool.len())
        .filter(|&i| {
            let other = &pool[if skew { (i + 1) % pool.len() } else { i }];
            let (a, b) = decide(input, &pool[i], other, runtime);
            a != b
        })
        .count();
    (n, pool.len())
}

fn check_fields(runtime: bool) {
    for field in FIELDS {
        let inputs = inputs_of(field);
        assert!(!inputs.is_empty(), "no listed input feeds {field}");
        let mut forks = 0;
        for input in inputs.iter().filter(|i| !NOT_FORK_TESTED.contains(&i.name)) {
            let (n, of) = forks_at(input.name, runtime, false);
            println!("{field}: input {} forks at {n} of {of} states", input.name);
            forks += n;
        }
        assert_eq!(forks, 0, "{field} forks at its inputs");
    }
}

#[test]
fn descriptor_input_forks() {
    check_fields(false);
}

negative_control!(
    descriptor_input_forks,
    "the runtime-pow substep count feeding saturated forks at its input",
    expected = "forks at its inputs",
    check_fields(true)
);

/// A row that cannot fork guards nothing: with the f64 arm reading another state, the collision and finite-state rows
/// (and the others) must each find a fork.
fn check_rows_bite(skew: bool) {
    for input in ["d2", "collision", "sim_failed", "n_sub_bucket", "e_rel"] {
        let (n, of) = forks_at(input, false, skew);
        println!("{input}: {n} of {of} forks with the arms on other states: {skew}");
        assert!(n >= 1, "the {input} row finds no fork");
    }
}

#[test]
fn descriptor_input_rows_bite() {
    check_rows_bite(true);
}

negative_control!(
    descriptor_input_rows_bite,
    "with both arms on the same state, no row finds a fork",
    expected = "row finds no fork",
    check_rows_bite(false)
);

/// The `saturated` bit, each arm's own bucket packed (the input level) and each bucket packed and read back (the packing
/// level), and the forks of each.
fn forks_by_level(runtime: bool) -> (usize, usize) {
    let (_, params, _) = app_key();
    let (mut input_level, mut packing_level) = (0, 0);
    for s in boundary_states(512) {
        let (a, b) = decide("n_sub_bucket", &s, &s, runtime);
        let pack = |n| pack_decisions(n, params.n_max, false, 0);
        input_level += usize::from(pack(a) != pack(b));
        // The pack read back: a pack that corrupts the field, whatever fed it, shows here.
        let read = |n| kernel::payload::roundtrip::PackedA::unpack(pack(n)).saturated;
        packing_level += usize::from(read(a) != (a == params.n_max))
            + usize::from(read(b) != (b == params.n_max));
    }
    println!(
        "saturated: {input_level} forks at the input level, {packing_level} at the packing level"
    );
    (input_level, packing_level)
}

fn check_packing_level(runtime: bool) {
    let (input_level, packing_level) = forks_by_level(runtime);
    assert!(input_level >= 1, "the input level finds no fork");
    assert_eq!(packing_level, 0, "the packing level reads a fork");
}

#[test]
fn descriptor_input_forks_packing_level() {
    check_packing_level(true);
}

negative_control!(
    descriptor_input_forks_packing_level,
    "with the written form feeding it, the input level finds no fork either",
    expected = "the input level finds no fork",
    check_packing_level(false)
);
