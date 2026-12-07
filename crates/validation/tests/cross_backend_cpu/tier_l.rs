//! Tier L, on the CPU (parity contract § "Tier L"; `kernel::branch_inputs`): the quantised `d²` and the collision
//! decision under every fusion and flush-to-zero a backend may apply, the decisions of one step at f32 and at f64, the
//! escape decisions, the boundary states and the `E_0` sign. The native GPU's arms are `tier_l_gpu`.
//!
//! **Criteria, written before the first run.**
//! - `tier_l_d2`: for every fuzzed position pair, `d²` is bit-identical across the f32 and f64 casts of the positions and
//!   under all sixteen [`ARITHS`], and so is its bucket. The control, the superseded lone multiply and `fma`, differs on at
//!   least one pair.
//! - `tier_l_collision`: the same, for `d² < r_coll²`, on pairs within eight ulps of it.
//! - `tier_l_branches`: on every boundary state, `N_sub`, `d²`'s bits and the collision verdict are identical at f32 and
//!   f64; 0 forks. The boundary states pin to the fixture.
//! - `tier_l_escape`: `E_rel > 0`, the escaper and the settling test at f32 and f64 agree on every ordinary state; the
//!   decisions' margin is far above f32's eps there, so 0 forks. Near `E_rel = 0` the two widths are reported, not asserted.
//! - `tier_l_runtime_pow`: the spike's runtime `ceil((r_sub/√d²)^γ)` forks between f32 and f64 on at least one boundary
//!   state; the written form forks on none.
//! - `tier_l_e0_sign`: a report that covers every state and backend; the width is a proposal read from its widest fork.
//!
//! **Domain** (pitfalls §10): fixed inputs, per step. Nothing here says anything about a label along a trajectory.

use std::path::Path;

use kernel::detect::collision::Separations;
use kernel::driver::substep::n_sub;
use kernel::occupant::State;
use validation::harness::{cpu_step_once, plain_inputs, Plain};
use validation::negative_control;
use validation::tier_l::{
    app_key, boundary_states, d2_as, d2_superseded, decisions, e0_report, e0_states, fnv, forks,
    fuzz_pairs, pairs_near, runtime_n_sub_f32, runtime_n_sub_f64, state_words, Arith, ARITHS, SEED,
};

const FAR: [f32; 2] = [8.0, 8.0];
const PAIRS: usize = 20_000;

fn production(a: [f32; 2], b: [f32; 2]) -> f32 {
    Separations::of(&[a, b, FAR]).d2[2]
}

fn production_f64(a: [f32; 2], b: [f32; 2]) -> f32 {
    Separations::of(&[a.map(f64::from), b.map(f64::from), FAR.map(f64::from)]).d2[2]
}

// ── d² ───────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_d2(form: impl Fn([f32; 2], [f32; 2], Arith) -> f32) {
    let (_, params, _) = app_key();
    let bucket = |d2: f32| n_sub(d2, &params.table, params.n_max);
    for (a, b) in fuzz_pairs(PAIRS, SEED) {
        let want = production(a, b);
        assert_eq!(
            production_f64(a, b).to_bits(),
            want.to_bits(),
            "d² differs between the f32 and f64 casts: {a:?} {b:?}"
        );
        for arith in ARITHS {
            let got = form(a, b, arith);
            assert_eq!(
                got.to_bits(),
                want.to_bits(),
                "d² differs under {arith:?}: {a:?} {b:?}: {got:e} against {want:e}"
            );
            assert_eq!(
                bucket(got),
                bucket(want),
                "the bucket differs under {arith:?}"
            );
        }
    }
}

#[test]
fn tier_l_d2() {
    check_d2(d2_as);
}

negative_control!(
    tier_l_d2,
    "the superseded lone-multiply and fma form, fused on one backend, gives another d²",
    expected = "d² differs under",
    check_d2(|a, b, arith| d2_superseded(a, b, !arith.fuse[0], arith.ftz))
);

fn superseded_forks(
    pairs: &[([f32; 2], [f32; 2])],
    decide: impl Fn([f32; 2], [f32; 2], bool, bool) -> u32,
) -> usize {
    pairs
        .iter()
        .filter(|(a, b)| {
            let reference = decide(*a, *b, true, false);
            [(false, false), (true, true), (false, true)]
                .iter()
                .any(|&(fused, ftz)| decide(*a, *b, fused, ftz) != reference)
        })
        .count()
}

fn check_superseded_d2(decide: impl Fn([f32; 2], [f32; 2], bool, bool) -> u32) {
    let n = superseded_forks(&fuzz_pairs(PAIRS, SEED), decide);
    println!("the superseded d² forks on {n} of {PAIRS} pairs");
    assert!(n >= 1, "no pair forked under the superseded form");
}

#[test]
fn tier_l_d2_superseded_forks() {
    check_superseded_d2(|a, b, fused, ftz| d2_superseded(a, b, fused, ftz).to_bits());
}

negative_control!(
    tier_l_d2_superseded_forks,
    "the written form does not fork under any fusion or flush",
    expected = "no pair forked",
    check_superseded_d2(|a, b, fused, ftz| d2_as(
        a,
        b,
        Arith {
            fuse: [fused; 3],
            ftz
        }
    )
    .to_bits())
);

// ── Collision ────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_collision(form: impl Fn([f32; 2], [f32; 2], Arith) -> f32) {
    let (_, params, _) = app_key();
    let r2 = params.radius.squared();
    let mut fired = 0;
    for (a, b) in pairs_near(r2, PAIRS, SEED) {
        let want =
            kernel::detect::collision::classify(&Separations::of(&[a, b, FAR]), &params.radius);
        fired += usize::from(want.fired);
        for arith in ARITHS {
            let got = form(a, b, arith) < r2;
            assert_eq!(
                got, want.fired,
                "the collision decision differs under {arith:?}: {a:?} {b:?}"
            );
        }
    }
    assert!(
        fired > PAIRS / 10 && fired < PAIRS - PAIRS / 10,
        "the pairs do not straddle r_coll²: {fired} of {PAIRS} fire"
    );
}

#[test]
fn tier_l_collision() {
    check_collision(d2_as);
}

negative_control!(
    tier_l_collision,
    "the superseded d², unfused on one backend, decides a pair the other way",
    expected = "the collision decision differs under",
    check_collision(|a, b, arith| d2_superseded(a, b, arith.fuse[0], arith.ftz))
);

fn check_superseded_collision(decide: impl Fn([f32; 2], [f32; 2], bool, bool) -> u32) {
    let n = superseded_forks(
        &pairs_near(app_key().1.radius.squared(), PAIRS, SEED),
        decide,
    );
    println!("the superseded d² decides {n} of {PAIRS} pairs near r_coll differently");
    assert!(
        n >= 1,
        "no pair was decided differently by the superseded form"
    );
}

#[test]
fn tier_l_collision_superseded_forks() {
    let r2 = app_key().1.radius.squared();
    check_superseded_collision(move |a, b, fused, ftz| {
        u32::from(d2_superseded(a, b, fused, ftz) < r2)
    });
}

negative_control!(
    tier_l_collision_superseded_forks,
    "the written form decides every pair alike under every fusion",
    expected = "was decided differently",
    {
        let r2 = app_key().1.radius.squared();
        check_superseded_collision(move |a, b, fused, ftz| {
            u32::from(
                d2_as(
                    a,
                    b,
                    Arith {
                        fuse: [fused; 3],
                        ftz,
                    },
                ) < r2,
            )
        })
    }
);

// ── One step's decisions at f32 and f64 ─────────────────────────────────────────────────────────────────────────

fn check_branches(perturb: bool) {
    let (key, params, _) = app_key();
    let states = boundary_states(512);
    let at_f32 = plain_inputs(&states, key.dt_macro as f32, &params);
    let mut at_f64 = at_f32.clone();
    if perturb {
        at_f64.rotate_left(1);
    }
    let one = decisions(&cpu_step_once::<f32>(Plain::Kdk, &at_f32, &params));
    let two = decisions(&cpu_step_once::<f64>(Plain::Kdk, &at_f64, &params));
    let capped = one.iter().filter(|d| d[0] == params.n_max).count();
    let f = forks(&one, &two);
    println!(
        "{} states, {capped} at the cap {}, {} forks of N_sub, d² and the collision verdict",
        states.len(),
        params.n_max,
        f.len()
    );
    assert!(f.is_empty(), "the decisions fork at states {f:?}");
}

#[test]
fn tier_l_branches() {
    check_branches(false);
}

negative_control!(
    tier_l_branches,
    "the other arm reading another state is not identical input, and its decisions fork",
    expected = "the decisions fork",
    check_branches(true)
);

// ── The fixture ──────────────────────────────────────────────────────────────────────────────────────────────────

fn fixture() -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/gates/tier_l_boundary_states/states.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("its JSON")
}

fn check_fixture(n: usize) {
    let states = boundary_states(n);
    let pin = fixture();
    let (count, hash) = (
        states.len() as u64,
        format!("{:016x}", fnv(state_words(&states))),
    );
    println!("{count} boundary states, fnv {hash}");
    assert_eq!(
        pin["states"].as_u64(),
        Some(count),
        "the boundary states' count is not the fixture's"
    );
    assert_eq!(
        pin["fnv"].as_str(),
        Some(hash.as_str()),
        "the boundary states' words are not the fixture's"
    );
}

#[test]
fn tier_l_boundary_states() {
    check_fixture(512);
}

negative_control!(
    tier_l_boundary_states,
    "a different set of ordinary states is not the fixture's",
    expected = "is not the fixture's",
    check_fixture(513)
);

// ── The runtime-pow control ──────────────────────────────────────────────────────────────────────────────────────

/// The forks between the f32 and the f64 arm over the boundary states, at the control's `N_sub` or the written form's.
fn n_forks(control: bool) -> usize {
    let (key, params, _) = app_key();
    let states = boundary_states(512);
    let mut n_forks = 0;
    for s in &states {
        let d2 = Separations::of(&s.r).min();
        let (a, b) = if control {
            (
                runtime_n_sub_f32(d2, key.r_sub as f32, key.gamma_sub as f32, params.n_max),
                runtime_n_sub_f64(d2, key.r_sub, key.gamma_sub, params.n_max),
            )
        } else {
            let wide = Separations::of(&s.r.map(|v| v.map(f64::from))).min();
            (
                n_sub(d2, &params.table, params.n_max),
                n_sub(wide, &params.table, params.n_max),
            )
        };
        n_forks += usize::from(a != b);
    }
    println!(
        "{} states, {n_forks} forks (runtime pow: {control})",
        states.len()
    );
    n_forks
}

fn check_pow_forks(control: bool) {
    assert!(n_forks(control) >= 1, "the runtime pow did not fork");
}

#[test]
fn tier_l_runtime_pow() {
    check_pow_forks(true);
}

negative_control!(
    tier_l_runtime_pow,
    "the written form, standing in for the control, forks nowhere",
    expected = "the runtime pow did not fork",
    check_pow_forks(false)
);

fn check_written(control: bool) {
    assert_eq!(n_forks(control), 0, "the written form forks");
}

#[test]
fn tier_l_written_form_does_not_fork() {
    check_written(false);
}

negative_control!(
    tier_l_written_form_does_not_fork,
    "the runtime pow, standing in for the written form, forks",
    expected = "the written form forks",
    check_written(true)
);

// ── The escape decisions ─────────────────────────────────────────────────────────────────────────────────────────

/// The states at which the arms' decisions differ: the second arm reads the states `shift` places on, which with a
/// shift is not identical input.
fn escape_forks(states: &[State<f32>], shift: usize) -> Vec<usize> {
    (0..states.len())
        .filter(|&i| {
            let (a, b) = (&states[i], &states[(i + shift) % states.len()]);
            validation::tier_l::escape_at::<f32>(a, validation::tier_l::lagged(a, 2.0))
                != validation::tier_l::escape_at::<f64>(b, validation::tier_l::lagged(b, 2.0))
        })
        .collect()
}

fn check_escape(shift: usize) {
    let states = validation::synth::ordinary(2_000, SEED);
    let f = escape_forks(&states, shift);
    println!(
        "{} states, {} forks of E_rel > 0, the escaper and the settling test",
        states.len(),
        f.len()
    );
    assert!(
        f.is_empty(),
        "the escape decisions fork at {} states",
        f.len()
    );
}

#[test]
fn tier_l_escape() {
    check_escape(0);
}

negative_control!(
    tier_l_escape,
    "the second arm reading another state is not identical input, and its decisions fork",
    expected = "the escape decisions fork",
    check_escape(1)
);

// ── The list ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_listed(names: &[&str]) {
    use kernel::branch_inputs::{BRANCH_INPUTS, DECODE_BRANCHES};
    for n in names {
        assert!(
            DECODE_BRANCHES.contains(n),
            "the branch {n} is not listed in kernel::branch_inputs"
        );
    }
    for n in DECODE_BRANCHES {
        assert!(
            names.contains(&n),
            "the listed branch {n} is not one cross_backend reads"
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    for b in BRANCH_INPUTS {
        assert!(seen.insert(b.name), "{} is listed twice", b.name);
        assert!(
            !b.fields.is_empty() && !b.decisions.is_empty(),
            "{} feeds nothing",
            b.name
        );
    }
    let exceptions: Vec<_> = BRANCH_INPUTS
        .iter()
        .filter(|b| b.exception)
        .map(|b| b.name)
        .collect();
    assert_eq!(exceptions, ["e0_sign"], "the one exception is E_0's sign");
}

#[test]
fn tier_l_branch_inputs_listed() {
    let names: Vec<&str> = validation::cross_backend::LIST
        .iter()
        .map(|l| l.name)
        .collect();
    check_listed(&names);
}

negative_control!(
    tier_l_branch_inputs_listed,
    "a branch the kernel reads that the list lacks is reported",
    expected = "is not listed in kernel::branch_inputs",
    check_listed(&["skip", "a_branch_nobody_listed"])
);

// ── E_0's sign ───────────────────────────────────────────────────────────────────────────────────────────────────

/// The width a differing sign is read against, in f32 ulps of the larger of `|K_0|` and `|V_0|`: a proposal, which this
/// measurement tests and the report's widest fork is evidence for.
const WIDTH: f64 = 8.0;

fn energies<R>(states: &[State<f32>]) -> Vec<f64>
where
    R: kernel::occupant::StepReal + kernel::driver::substep::Quantise + From<f32> + Into<f64>,
{
    let (key, params, _) = app_key();
    cpu_step_once::<R>(
        Plain::Kdk,
        &plain_inputs(states, key.dt_macro as f32, &params),
        &params,
    )
    .iter()
    .map(|s| {
        s.reals
            .iter()
            .find(|r| r.0 == "H of the shared state")
            .expect("the energy")
            .1[0]
    })
    .collect()
}

/// The report of the energies as measured, printed; then of the same with one backend's `E_0` of the state furthest from
/// 0 read on the other side (`perturb`), which must be reported as past the width.
fn check_e0(perturb: bool) {
    let states = e0_states(40, SEED);
    let (e32, e64) = (energies::<f32>(&states), energies::<f64>(&states));
    let backends = ["CPU f32", "CPU f64"];
    let measured = e0_report(&backends, &[e32.clone(), e64.clone()], &states, WIDTH)
        .expect("every state is covered");
    println!(
        "{} states, {} forks of E_0 > 0, the widest {:.2} ulps, {} past the width {WIDTH}",
        measured.rows.len(),
        measured.forks().len(),
        measured.widest(),
        measured.past_width().len()
    );
    assert!(
        measured.rows.iter().all(|r| r.distance_ulps.is_finite()),
        "a distance is not finite"
    );
    let mut e32 = e32;
    if perturb {
        let far = e64
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        e32[far] = -e64[far];
    }
    let report = e0_report(&backends, &[e32, e64], &states, WIDTH).expect("every state is covered");
    let past = report.past_width().len() - measured.past_width().len();
    assert_eq!(
        past, 1,
        "the report does not name the perturbed state as past the width"
    );
}

#[test]
fn tier_l_e0_sign() {
    check_e0(true);
}

negative_control!(
    tier_l_e0_sign,
    "no perturbed energy, so none is past the width",
    expected = "does not name the perturbed state as past the width",
    check_e0(false)
);

#[test]
fn tier_l_e0_sign_reported() {
    let states = e0_states(40, SEED);
    let (a, b) = (energies::<f32>(&states), energies::<f64>(&states));
    let report = e0_report(
        &["CPU f32", "CPU f64"],
        &[a.clone(), b.clone()],
        &states,
        WIDTH,
    )
    .expect("covered");
    let by_hand = (0..states.len())
        .filter(|&i| (a[i] > 0.0) != (b[i] > 0.0))
        .count();
    println!(
        "widest fork {:.2} ulps of {} states, {by_hand} by hand",
        report.widest(),
        states.len()
    );
    assert_eq!(
        report.forks().len(),
        by_hand,
        "the report's forks are not the energies' sign differences"
    );
}

negative_control!(
    tier_l_e0_sign_reported,
    "a report built from different energies than were compared is not the differences",
    expected = "are not the energies' sign differences",
    {
        let states = e0_states(40, SEED);
        let (a, b) = (energies::<f32>(&states), energies::<f64>(&states));
        let flipped: Vec<f64> = a.iter().map(|x| -x).collect();
        let report =
            e0_report(&["a", "b"], &[flipped, b.clone()], &states, WIDTH).expect("covered");
        let by_hand = (0..states.len())
            .filter(|&i| (a[i] > 0.0) != (b[i] > 0.0))
            .count();
        assert_eq!(
            report.forks().len(),
            by_hand,
            "the report's forks are not the energies' sign differences"
        );
    }
);
