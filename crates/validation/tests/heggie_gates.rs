//! Heggie's gates (TASK-M3-78): `radial-collision` (REQ-VAL-045), `hamiltonian-fd` (REQ-VAL-170, REQ-VAL-171) and
//! `separation-floor`'s Heggie arm (REQ-INT-105): their verdicts at and past their thresholds, their controls, their
//! refusals, their flags, and the runner on their fixtures. Each test registers its negative control (R-176).

use std::path::{Path, PathBuf};

use kernel::driver::advance::Cadence;
use kernel::occupant::{Geom, State};
use kernel::regularisation::az::{self as kaz, AzP, AzQ};
use kernel::regularisation::heggie::{HgP, HgQ, HgWatch};
use kernel::regularisation::pairs::HeggieTime;
use serde_json::json;
use validation::az::FLOOR_NAME;
use validation::decode_f32_eps::SplitMix;
use validation::gate::{self, Gate, GateConfig, Verdict};
use validation::heggie::{
    az_at, central, closest, decades, decide_fd, decide_regions, describe, differs_arm,
    discrepancy, distinct, draw, fall_per_halving, fall_verdict, falls, floor_control_heggie,
    halving, heggie_at, heggie_hamiltonian, incomplete, max_or_nan, passage, passes_through,
    propose_fd, propose_floor_heggie, propose_regions, radial_horizon, relative, round_up_one,
    rung_fault, tiny_above, uniform, unreadable, Closest, Fall, FdOccupant, HamiltonianFdGate,
    HgRecorder, Occupant, Passage, RadialCollisionGate, Reader, Separations, D_MIN_BELOW,
    FALL_PER_HALVING, FD_NAME, RADIAL_NAME,
};
use validation::negative_control;

/// This workspace's root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A scratch directory for reports.
fn out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("heggie-gates-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

fn config(name: &str, threshold: f64) -> GateConfig {
    let mut c = gate::config(&root(), name).expect("the gate's gate.json");
    c.threshold.value = threshold;
    c
}

// ── radial-collision ───────────────────────────────────────────────────────────────────────────────────────────

/// A `radial-collision` input at `η = 0.01` on the fixtures' four-rung halving ladder.
fn radial_input(occupant: &str, reader: &str) -> serde_json::Value {
    json!({
        "description": "a test input", "occupant": occupant, "reader": reader, "eta": 0.01,
        "ladder": [0.01, 0.005, 0.0025, 0.00125]
    })
}

/// `falls` and the ladder's checks at their edges: a fall per halving of exactly `1/2` falls, a hair less does not; the
/// fall per halving reads every rung (a first-order fall reads `1`, a rise `−1`); fewer than two rungs never fall; a
/// halving ladder is refused unless each rung is exactly half the one before, positive and finite; and the proposal's
/// minimum is the least length every sub-ladder from the gate's `η` or finer holds at.
fn check_falls(f: impl Fn(&[f64]) -> bool) {
    assert!(
        f(&[1.0, 0.5, 0.5]),
        "a fall of exactly 1/2 per halving does not read as falling"
    );
    assert!(
        !f(&[1.0, 0.5, 0.5 * 1.000_001]),
        "a fall short of 1/2 per halving reads as falling"
    );
    assert_eq!(fall_per_halving(&[4.0, 2.0, 1.0]), 1.0);
    assert_eq!(fall_per_halving(&[1.0, 2.0, 4.0, 8.0]), -1.0);
    assert_eq!(
        fall_per_halving(&[8.0, 4.0, 2.0, 1.0, 8.0]),
        0.2,
        "every rung read"
    );
    assert!(fall_per_halving(&[1.0]).is_nan());
    assert!(f(&[2.0, 1.0]), "two rungs, a fall of 2");
    assert!(!f(&[1.0]), "one rung");
    assert!(!f(&[]), "no rung");
    assert_eq!(FALL_PER_HALVING, 0.5);
    assert!(halving(&[0.01, 0.005]) && halving(&[0.01, 0.005, 0.0025]));
    for bad in [
        &[0.01][..],
        &[0.01, 0.01],
        &[0.005, 0.01],
        &[0.01, 0.005, 0.005],
        &[0.0, 0.0],
        &[f64::INFINITY, f64::INFINITY],
        &[-0.01, -0.005],
    ] {
        assert!(!halving(bad), "{bad:?} reads as halving");
    }
    let v = [
        (0.02, 4, Fall::Falls),
        (0.01, 2, Fall::Falls),
        (0.01, 3, Fall::Flat),
        (0.005, 2, Fall::Flat),
        (0.005, 3, Fall::Flat),
    ];
    assert_eq!(
        decide_regions(&v, 0.01, 4),
        Some(3),
        "the least length that holds"
    );
    assert_eq!(
        decide_regions(&v, 0.02, 4),
        None,
        "the coarse start counted"
    );
    assert_eq!(decide_regions(&[(0.01, 3, Fall::Flat)], 0.01, 3), Some(2));
    assert_eq!(decide_regions(&[(0.01, 3, Fall::Falls)], 0.01, 3), None);
}

#[test]
fn radial_collision_falls() {
    check_falls(falls);
}

negative_control!(
    radial_collision_falls,
    "the old reading, the first and last rungs alone against 2^(n − 1)",
    expected = "a fall of exactly 1/2 per halving does not read as falling",
    check_falls(|x: &[f64]| x.len() > 1 && x[0] >= x[x.len() - 1] * 2f64.powi(x.len() as i32 - 1))
);

/// A region decision: `(start, length, verdict)` per sub-ladder, the gate's `η` and the longest length, to the minimum.
type Decide = fn(&[(f64, usize, Fall)], f64, usize) -> Option<usize>;

/// The proposal's minimum needs a sub-ladder measured at it: where every eligible sub-ladder of two rungs falls and the
/// ladder holds no eligible one of three, no minimum holds, not a vacuous three; one measured sub-ladder that does not
/// fall gives two. `decide` is the decision (the control passes the vacuous reading, which accepts an `n` it measured
/// nothing at).
fn check_regions_evidence(decide: Decide) {
    assert_eq!(
        decide(
            &[
                (0.02, 3, Fall::Falls),
                (0.02, 2, Fall::Falls),
                (0.01, 2, Fall::Falls)
            ],
            0.01,
            3
        ),
        None,
        "a minimum proposed with no sub-ladder measured at it"
    );
    assert_eq!(
        decide(&[(0.02, 3, Fall::Falls), (0.01, 2, Fall::Flat)], 0.01, 3),
        Some(2)
    );
}

#[test]
fn radial_collision_regions_evidence() {
    check_regions_evidence(decide_regions);
}

negative_control!(
    radial_collision_regions_evidence,
    "the vacuous reading, every eligible sub-ladder of none reading \"does not fall\"",
    expected = "a minimum proposed with no sub-ladder measured at it",
    check_regions_evidence(|v, eta_gate, longest| {
        (2..=longest).find(|&n| {
            v.iter()
                .filter(|&&(start, len, _)| start <= eta_gate && len >= n)
                .all(|&(_, _, f)| f == Fall::Flat)
        })
    })
);

/// A passage that ended marching at `t = 2` with the Cartesian read-out `cartesian`.
fn rung(cartesian: f64) -> Passage {
    Passage {
        d_min: 1e-30,
        d_image: 1e-16,
        regularised: 1e-14,
        cartesian,
        steps: 100,
        end: kaz::End::Marching,
        t: 2.0,
    }
}

/// The fall with `η` is undetermined, never "does not fall", where a read-out is not finite and positive: a NaN on any
/// rung, `0` on the coarsest or a finer one, `+∞` or a negative value, or fewer than two rungs; the least positive
/// read-outs still read, and a fall still falls. A rung whose read-out cannot be read is named, and an undetermined
/// sub-ladder is never evidence for the region minimum (REQ-VAL-080, REQ-VAL-357). `verdict` is the verdict (the
/// control passes the old reading, `falls` alone, under which a NaN or `−∞` slope reads "does not fall").
fn check_fall_undetermined(verdict: fn(&[f64]) -> Fall) {
    for i in 0..3 {
        let mut x = [1e-13; 3];
        x[i] = f64::NAN;
        assert_eq!(
            verdict(&x),
            Fall::Undetermined,
            "a NaN read-out at rung {i} not undetermined"
        );
    }
    for x in [
        [0.0, 1e-13, 1e-13],
        [1e-13, 1e-13, 0.0],
        [f64::INFINITY, 1e-13, 1e-13],
        [1e-13, -1e-13, 1e-13],
    ] {
        assert_eq!(verdict(&x), Fall::Undetermined, "{x:?} not undetermined");
    }
    assert_eq!(verdict(&[1e-13]), Fall::Undetermined, "one rung");
    assert_eq!(verdict(&[f64::MIN_POSITIVE, f64::MIN_POSITIVE]), Fall::Flat);
    assert_eq!(verdict(&[4.0, 2.0, 1.0]), Fall::Falls);
    let named = unreadable(0.005, &rung(f64::NAN)).expect("a NaN read-out named");
    assert!(named.contains("η = 0.005"), "{named}");
    assert!(
        unreadable(0.005, &rung(0.0)).is_some(),
        "a zero read-out read"
    );
    assert_eq!(unreadable(0.005, &rung(f64::MIN_POSITIVE)), None);
    assert_eq!(
        decide_regions(&[(0.01, 2, Fall::Undetermined)], 0.01, 2),
        None,
        "an undetermined sub-ladder taken as evidence"
    );
    assert_eq!(
        decide_regions(
            &[(0.01, 2, Fall::Undetermined), (0.01, 3, Fall::Flat)],
            0.01,
            3
        ),
        Some(3)
    );
}

#[test]
fn radial_collision_fall_undetermined() {
    check_fall_undetermined(fall_verdict);
}

negative_control!(
    radial_collision_fall_undetermined,
    "the old reading, `falls` alone, under which a NaN slope reads \"does not fall\"",
    expected = "a NaN read-out at rung 0 not undetermined",
    check_fall_undetermined(|x| if falls(x) { Fall::Falls } else { Fall::Flat })
);

/// A rung fault: the rung's `η`, its passage and the horizon, to why it cannot be read.
type RungFault = fn(f64, &Passage, f64) -> Option<String>;

/// A passage that did not end `Marching` at the horizon, `t = 2`, is undetermined and named: one that stopped
/// non-finite, spent its budget, ended at an event, or ended marching one ulp short of `t = 2`; a passage that ended
/// marching at `t = 2` with a readable read-out is read (R-566, REQ-VAL-080). `fault` is the rung's check (the control
/// passes the read-out check alone, which reads a passage however it ended).
fn check_incomplete(fault: RungFault) {
    let horizon = radial_horizon();
    assert_eq!(horizon, 2.0, "the radial collision's horizon");
    for end in [kaz::End::NonFinite, kaz::End::Exhausted, kaz::End::Done] {
        let mut p = rung(1e-13);
        p.end = end;
        let named =
            fault(0.005, &p, horizon).unwrap_or_else(|| panic!("a rung that ended {end:?} read"));
        assert!(named.contains("η = 0.005"), "{named}");
    }
    let mut short = rung(1e-13);
    short.t = horizon.next_down();
    assert!(
        fault(0.005, &short, horizon).is_some(),
        "a rung that stopped short of the horizon read"
    );
    assert_eq!(fault(0.005, &rung(1e-13), horizon), None);
    let named = incomplete("the passage at η = 0.01", &short, horizon).expect("named");
    assert!(named.contains("the passage at η = 0.01"), "{named}");
    assert_eq!(
        incomplete("the passage at η = 0.01", &rung(1e-13), horizon),
        None
    );
}

#[test]
fn radial_collision_incomplete() {
    check_incomplete(rung_fault);
}

negative_control!(
    radial_collision_incomplete,
    "the read-out check alone, which reads a passage however it ended",
    expected = "a rung that ended NonFinite read",
    check_incomplete(|eta, p, _horizon| unreadable(eta, p))
);

/// The read-outs' arm on the gate's own passage, here at `η = 0.005` on a ladder starting at `0.01`, so that no ladder
/// rung's check reads it: a NaN or infinite Cartesian read-out, or a NaN regularised drift, fails the arm under both
/// occupants with a line naming the passage, though `NaN != x`; finite read-outs that differ hold; equal ones hold
/// under Aarseth–Zare alone (REQ-VAL-080). `arm` is the arm (the control passes the plain `!=` reading).
fn check_differs_arm(arm: fn(f64, &Passage, Occupant) -> (bool, String)) {
    for occupant in [Occupant::Heggie, Occupant::AarsethZare] {
        for (cartesian, regularised) in
            [(f64::NAN, 1e-14), (f64::INFINITY, 1e-14), (2e-13, f64::NAN)]
        {
            let mut p = rung(cartesian);
            p.regularised = regularised;
            let (holds, line) = arm(0.005, &p, occupant);
            assert!(
                !holds,
                "{occupant:?}: a non-finite read-out ({cartesian:e}, {regularised:e}) passed the differs arm"
            );
            assert!(
                line.contains("η = 0.005") && line.contains("not both finite"),
                "{line}"
            );
        }
        let (holds, _) = arm(0.005, &rung(2e-13), occupant);
        assert!(holds, "{occupant:?}: differing finite read-outs failed");
    }
    let mut same = rung(1e-14);
    same.regularised = 1e-14;
    assert!(
        !arm(0.005, &same, Occupant::Heggie).0,
        "Heggie's equal read-outs held"
    );
    assert!(
        arm(0.005, &same, Occupant::AarsethZare).0,
        "Aarseth–Zare's equal read-outs failed"
    );
}

#[test]
fn radial_collision_differs_arm() {
    check_differs_arm(differs_arm);
}

negative_control!(
    radial_collision_differs_arm,
    "the plain `!=` reading, under which a NaN read-out differs",
    expected = "a non-finite read-out",
    check_differs_arm(|_eta, p, occupant| {
        (
            distinct(p.cartesian != p.regularised, occupant),
            "not both finite η = 0.005".to_owned(),
        )
    })
);

/// `radial-collision --propose` prints each occupant's passages, every sub-ladder's verdict and the decision.
fn check_regions(ladder: &[f64]) {
    let out = propose_regions(ladder, 0.01);
    for part in [
        "## Heggie + RK4",
        "## AarsethZare + RK4",
        "| 0.01 to 0.005 | 2 |",
        "| 0.005 to 0.0025 | 2 |",
        "| 0.01 to 0.0025 | 3 |",
        "Sub-ladders reading \"falls\"",
    ] {
        assert!(out.contains(part), "no `{part}` in {out}");
    }
    assert!(
        out.contains("**Proposed:** a region minimum of") || out.contains("**No minimum holds**"),
        "{out}"
    );
}

#[test]
fn radial_collision_propose() {
    check_regions(&[0.01, 0.005, 0.0025]);
    gate::run_flags(&root(), RADIAL_NAME, &["--propose"]).expect("the proposal");
}

negative_control!(
    radial_collision_propose,
    "a ladder one rung short",
    expected = "no `| 0.005 to 0.0025 | 2 |`",
    check_regions(&[0.01, 0.005])
);

/// Both occupants' passages go below `1e-10` and hold the regularised drift below `1e-12`, the Cartesian read-out after
/// the passage differing from it, and the read-outs' arm Heggie's alone; the gate passes just above the read drift and
/// fails at it; the Cartesian reader fails under both; the report prints the passage and each region of the ladder; an
/// unknown occupant or reader and a short ladder are refused; the runner gives each fixture its expected outcome.
/// `reader` is the gate's reader for the passing verdicts (the control points it at the Cartesian).
fn check_radial(reader: &str) {
    for (name, occupant) in [
        ("heggie", Occupant::Heggie),
        ("aarseth-zare", Occupant::AarsethZare),
    ] {
        let p = passage(occupant, 0.01);
        println!("radial-collision: {name}: {p:?}");
        assert!(p.d_min < D_MIN_BELOW, "{name}: d_min {:.3e}", p.d_min);
        assert!(
            p.regularised < 1e-12,
            "{name}: the regularised drift {:.3e}",
            p.regularised
        );
        if occupant == Occupant::Heggie {
            assert_ne!(
                p.cartesian, p.regularised,
                "{name}: the Cartesian read-out is the regularised drift"
            );
        }
        assert_eq!(Reader::Regularised.read(&p), p.regularised);
        assert_eq!(Reader::Cartesian.read(&p), p.cartesian);
        let at = |threshold: f64, reader: &str| {
            RadialCollisionGate
                .run(
                    &config(RADIAL_NAME, threshold),
                    "t",
                    &radial_input(name, reader),
                )
                .map(|r| r.verdict)
        };
        let read = p.regularised;
        assert_eq!(
            at(read.next_up(), reader),
            Ok(Verdict::Pass),
            "{name}: just above the read drift"
        );
        assert_eq!(
            at(read, reader),
            Ok(Verdict::Fail),
            "{name}: at the read drift"
        );
        // The reader check binds under both occupants: on this passage the two read-outs differ under each.
        assert_ne!(
            p.cartesian.to_bits(),
            p.regularised.to_bits(),
            "{name}: the read-outs coincide"
        );
        assert_eq!(
            at(1.0, "cartesian"),
            Ok(Verdict::Fail),
            "{name}: the Cartesian reader"
        );
        let report = RadialCollisionGate
            .run(
                &config(RADIAL_NAME, 1e-12),
                "t",
                &radial_input(name, reader),
            )
            .expect("a report");
        let line = describe(&p);
        assert!(
            line.contains(&format!(
                "d_min {:.3e} (the Cartesian image's {:.3e})",
                p.d_min, p.d_image
            )) && line.contains(&format!("the regularised drift {:.3e}", p.regularised))
                && line.contains(&format!(
                    "the Cartesian read-out after the passage {:.3e}",
                    p.cartesian
                ))
                && line.contains(&format!("{} steps", p.steps)),
            "{line}"
        );
        assert!(report.scatter[0].ends_with(&line), "{:?}", report.scatter);
        for eta in [0.01, 0.005, 0.0025, 0.00125] {
            let rung = format!(
                "the ladder's region at η = {eta}: {}",
                describe(&passage(occupant, eta))
            );
            assert!(report.scatter.contains(&rung), "{name}: no region {rung}");
        }
    }
    let refused = |input: serde_json::Value, reads: &str| {
        let e = RadialCollisionGate
            .run(&config(RADIAL_NAME, 1e-12), "t", &input)
            .expect_err("refused");
        assert!(e.contains(reads), "{e}");
    };
    refused(radial_input("logh", "regularised"), "no occupant `logh`");
    refused(radial_input("heggie", "other"), "no reader `other`");
    refused(
        json!({ "description": "", "occupant": "heggie", "reader": "regularised", "eta": 0.01, "ladder": [0.01] }),
        "two rungs or more",
    );
    let two = json!({ "description": "", "occupant": "heggie", "reader": "regularised", "eta": 0.01, "ladder": [0.01, 0.005] });
    assert!(
        RadialCollisionGate
            .run(&config(RADIAL_NAME, 1e-12), "t", &two)
            .is_ok(),
        "a ladder of two rungs refused"
    );
    assert!(
        distinct(true, Occupant::Heggie) && distinct(true, Occupant::AarsethZare),
        "differing read-outs"
    );
    assert!(
        distinct(false, Occupant::AarsethZare),
        "Aarseth–Zare's read-outs may coincide"
    );
    assert!(
        !distinct(false, Occupant::Heggie),
        "Heggie's read-outs coincide and pass"
    );
    assert_eq!(relative(3.0, 2.0), 0.5);
    assert_eq!(relative(1.0, -2.0), 1.5);
    gate::run(&root(), RADIAL_NAME, &out("radial")).expect("each input its expected outcome");
}

#[test]
fn radial_collision_gate() {
    check_radial("regularised");
}

negative_control!(
    radial_collision_gate,
    "the gate's reader pointed at the Cartesian read-out",
    expected = "just above the read drift",
    check_radial("cartesian")
);

/// An input whose `η` is not the ladder's first rung runs its own passage at that `η`, not the first rung's: the report's
/// passage line is the passage at `η = 0.005` on the ladder `[0.01, 0.005]`, under both occupants. `expected` is the `η`
/// whose passage the line must show (the control points it at the first rung).
fn check_eta_off_first_rung(expected: f64) {
    for (name, occupant) in [
        ("heggie", Occupant::Heggie),
        ("aarseth-zare", Occupant::AarsethZare),
    ] {
        let own = describe(&passage(occupant, 0.005));
        assert_ne!(
            own,
            describe(&passage(occupant, 0.01)),
            "{name}: the two rungs' passages read alike"
        );
        let input = json!({
            "description": "", "occupant": name, "reader": "regularised", "eta": 0.005, "ladder": [0.01, 0.005]
        });
        let report = RadialCollisionGate
            .run(&config(RADIAL_NAME, 1e-12), "t", &input)
            .expect("a report");
        assert_eq!(
            report.scatter[0],
            format!(
                "{occupant:?} + RK4 at η = 0.005: {}",
                describe(&passage(occupant, expected))
            ),
            "{name}: the passage at η = 0.005 is not the one reported"
        );
    }
}

#[test]
fn radial_collision_eta_off_first_rung() {
    check_eta_off_first_rung(0.005);
}

negative_control!(
    radial_collision_eta_off_first_rung,
    "the passage expected at the ladder's first rung, not the input's η",
    expected = "the passage at η = 0.005 is not the one reported",
    check_eta_off_first_rung(0.01)
);

/// The gate refuses an input whose own `η`, apart from the ladder's, is not finite and positive, before any passage runs:
/// a passage at `η = 0` would never advance. The control offers a working `η` as one to refuse.
fn check_eta_refused(etas: &[f64]) {
    for &eta in etas {
        let input = json!({
            "description": "", "occupant": "heggie", "reader": "regularised", "eta": eta, "ladder": [0.01, 0.005]
        });
        match RadialCollisionGate.run(&config(RADIAL_NAME, 1e-12), "t", &input) {
            Err(e) => assert!(e.contains("is not finite and positive"), "{e}"),
            Ok(_) => panic!("η = {eta} is not refused"),
        }
    }
}

#[test]
fn radial_collision_eta_refused() {
    check_eta_refused(&[0.0, -0.01]);
}

negative_control!(
    radial_collision_eta_refused,
    "a working η, 0.005, offered as one to refuse",
    expected = "is not refused",
    check_eta_refused(&[0.005])
);

// ── hamiltonian-fd ─────────────────────────────────────────────────────────────────────────────────────────────

/// A `hamiltonian-fd` input over 8 states.
fn fd_input(occupant: &str, flip: bool, samples: u32) -> serde_json::Value {
    json!({ "description": "a test input", "occupant": occupant, "step": 1e-5, "samples": samples, "seed": 7, "flip": flip })
}

/// Each occupant's rates against the finite difference: the gate passes at the measured discrepancy and fails just
/// below it; the flipped sign fails; an unknown occupant and no samples are refused; the proposal's decision takes the
/// least row (the first on a tie) at ten times its discrepancy rounded up to one digit; the runner gives each fixture its
/// expected outcome. `flip` is the gate's input for the passing verdicts (the control flips it).
fn check_fd(flip: bool) {
    for (name, o) in [
        ("heggie-eq20", FdOccupant::HeggieEq20),
        ("heggie-eq22", FdOccupant::HeggieEq22),
        ("aarseth-zare", FdOccupant::AarsethZare),
    ] {
        assert_eq!(FdOccupant::parse(name), Some(o));
        let d = discrepancy(o, 1e-5, 8, 7, false);
        let flipped = discrepancy(o, 1e-5, 8, 7, true);
        println!("hamiltonian-fd: {name}: {d:.3e}, flipped {flipped:.3e}");
        assert!(
            d < 1e-6 && flipped > 0.5,
            "{name}: {d:.3e}, flipped {flipped:.3e}"
        );
        let at = |threshold: f64, flip: bool| {
            HamiltonianFdGate
                .run(&config(FD_NAME, threshold), "t", &fd_input(name, flip, 8))
                .map(|r| r.verdict)
        };
        assert_eq!(at(d, flip), Ok(Verdict::Pass), "{name}: at the discrepancy");
        assert_eq!(
            at(d.next_down(), flip),
            Ok(Verdict::Fail),
            "{name}: below it"
        );
        assert_eq!(at(1e-6, true), Ok(Verdict::Fail), "{name}: flipped");
    }
    assert_eq!(FdOccupant::parse("nothing"), None);
    for (input, reads) in [
        (fd_input("nothing", false, 8), "no occupant `nothing`"),
        (fd_input("heggie-eq20", false, 0), "no samples"),
    ] {
        let e = HamiltonianFdGate
            .run(&config(FD_NAME, 1.0), "t", &input)
            .expect_err("refused");
        assert!(e.contains(reads), "{e}");
    }
    let near = |x: f64, y: f64| ((x - y) / y).abs() < 1e-12;
    assert!(
        near(round_up_one(1.2e-9), 2e-9) && near(round_up_one(0.31), 0.4),
        "rounded up to one digit"
    );
    assert_eq!(round_up_one(3.0), 3.0, "a single digit kept");
    let (step, tolerance) =
        decide_fd(&[(1e-3, 4e-8), (1e-4, 2.4e-9), (1e-5, 2.4e-9), (1e-6, 5e-9)])
            .expect("a decision");
    assert!(
        step == 1e-4 && near(tolerance, 3e-8),
        "the least row, the first on a tie: {step:e}, {tolerance:e}"
    );
    let (step, tolerance) = decide_fd(&[(1e-3, 1.2e-9), (1e-4, 2.2e-9)]).expect("a decision");
    assert!(
        step == 1e-3 && near(tolerance, 2e-8),
        "the first row least: {step:e}, {tolerance:e}"
    );
    gate::run(&root(), FD_NAME, &out("fd")).expect("each input its expected outcome");
}

#[test]
fn hamiltonian_fd_gate() {
    check_fd(false);
}

negative_control!(
    hamiltonian_fd_gate,
    "the gate's input with a sign flipped",
    expected = "at the discrepancy",
    check_fd(true)
);

/// A proposal decision: rows `(step, largest discrepancy)` to the step and tolerance, or the steps not finite.
type DecideFd = fn(&[(f64, f64)]) -> Result<(f64, f64), Vec<f64>>;

/// The proposal proposes nothing where any row's discrepancy is not finite, and names its step: a NaN in the first row
/// or in a later one, or an infinite row, never passed over or carried into the tolerance; finite rows still decide;
/// and `propose_fd` over a step too small to move a component prints no proposal, naming it (REQ-VAL-080). `decide` is
/// the decision (the control passes the least-row choice that skips a NaN row).
fn check_fd_rows(decide: DecideFd) {
    for (table, steps) in [
        (vec![(1e-3, f64::NAN), (1e-4, 2e-9)], vec![1e-3]),
        (
            vec![(1e-3, 4e-8), (1e-4, f64::NAN), (1e-5, 2e-9)],
            vec![1e-4],
        ),
        (vec![(1e-3, 4e-8), (1e-4, f64::INFINITY)], vec![1e-4]),
        (vec![(1e-3, f64::NAN), (1e-4, f64::NAN)], vec![1e-3, 1e-4]),
    ] {
        assert_eq!(
            decide(&table),
            Err(steps),
            "a non-finite row passed over: {table:?}"
        );
    }
    let (step, tolerance) = decide(&[(1e-3, 4e-8), (1e-4, 2e-9)]).expect("finite rows decide");
    assert!(
        step == 1e-4 && ((tolerance - 2e-8) / 2e-8).abs() < 1e-12,
        "{step:e}, {tolerance:e}"
    );
    let out = propose_fd(&[1e-5, 1e-300], 2, 7);
    assert!(
        out.contains("**No proposal:** the discrepancy at step 1e-300 is not finite.")
            && !out.contains("**Proposed:**"),
        "{out}"
    );
}

#[test]
fn hamiltonian_fd_rows_non_finite() {
    check_fd_rows(decide_fd);
}

negative_control!(
    hamiltonian_fd_rows_non_finite,
    "the least-row choice, which passes over a NaN row",
    expected = "a non-finite row passed over",
    check_fd_rows(|table| {
        let mut best = table[0];
        for &row in &table[1..] {
            if row.1 < best.1 {
                best = row;
            }
        }
        Ok((best.0, round_up_one(10.0 * best.1)))
    })
);

/// The discrepancy's reductions keep a non-finite sample: `max_or_nan` is NaN where either operand is, and the larger
/// otherwise; at step `zero` every central difference is `0/0`, so every occupant's discrepancy, flipped or not, is NaN,
/// not the `0` a NaN-dropping `f64::max` leaves; the gate refuses a step of `0` or below; and at a step too small to
/// move any component (`1e-300`) the gate fails on the non-finite discrepancy (REQ-VAL-080). The control offers a
/// working step as `zero`.
fn check_fd_non_finite(zero: f64) {
    assert!(
        max_or_nan(f64::NAN, 1.0).is_nan() && max_or_nan(1.0, f64::NAN).is_nan(),
        "a NaN dropped by the reduction"
    );
    assert_eq!(max_or_nan(1.0, 2.0), 2.0);
    assert_eq!(max_or_nan(2.0, 1.0), 2.0);
    for o in FdOccupant::ALL {
        for flip in [false, true] {
            let d = discrepancy(o, zero, 2, 7, flip);
            assert!(
                d.is_nan(),
                "{o:?}: the discrepancy at step {zero:e} is not NaN: {d:e}"
            );
        }
    }
    for step in [0.0, -1e-5] {
        let input = json!({ "description": "", "occupant": "heggie-eq20", "step": step, "samples": 2, "seed": 7, "flip": false });
        let e = HamiltonianFdGate
            .run(&config(FD_NAME, 1.0), "t", &input)
            .expect_err("a step of 0 or below refused");
        assert!(e.contains("is not finite and positive"), "{e}");
    }
    let input = json!({ "description": "", "occupant": "heggie-eq20", "step": 1e-300, "samples": 2, "seed": 7, "flip": false });
    let report = HamiltonianFdGate
        .run(&config(FD_NAME, 1.0), "t", &input)
        .expect("a report");
    assert_eq!(report.verdict, Verdict::Fail, "a NaN discrepancy passed");
    assert!(
        report.negative_results[0].contains("is not finite"),
        "{:?}",
        report.negative_results
    );
}

#[test]
fn hamiltonian_fd_non_finite() {
    check_fd_non_finite(0.0);
}

negative_control!(
    hamiltonian_fd_non_finite,
    "a working step, 1e-5, offered as the step every difference reads 0/0 at",
    expected = "is not NaN",
    check_fd_non_finite(1e-5)
);

/// The gate's flags: `hamiltonian-fd` and `radial-collision` take `--propose` alone.
fn check_flags(name: &str, args: &[&str], reads: &str) {
    let e = gate::run_flags(&root(), name, args).expect_err("the flags were not refused");
    assert!(e.contains(reads), "{e}");
}

#[test]
fn heggie_gate_flags_refused() {
    check_flags(FD_NAME, &["--nothing"], "usage: --propose");
    check_flags(FD_NAME, &["--propose", "x"], "unrecognised flags");
    check_flags(RADIAL_NAME, &["--nothing"], "usage: --propose");
}

negative_control!(
    heggie_gate_flags_refused,
    "a flag the gate takes",
    expected = "the flags were not refused",
    check_flags(FD_NAME, &["--propose"], "")
);

// ── separation-floor's Heggie arm ──────────────────────────────────────────────────────────────────────────────

/// Heggie's floor control: a `TINY` ten times the passage's least pre-floor `dt/dτ` floors steps, the reference's none,
/// another is refused; the proposal carries Heggie's table; the runner gives each control its expected outcome.
fn check_floor(tiny: &str) {
    let (md, floored) = floor_control_heggie("t", "a test input", tiny).expect("the control");
    assert!(floored, "the floor binds above the least value: {md}");
    let (_, floored) = floor_control_heggie("t", "", "reference").expect("the control");
    assert!(!floored, "the reference's TINY floors a step");
    assert!(floor_control_heggie("t", "", "other")
        .unwrap_err()
        .contains("no TINY `other`"));
    let proposal = propose_floor_heggie();
    assert!(
        proposal.contains("## Heggie's arm") && proposal.contains("| Eq. 22 | f64 |"),
        "{proposal}"
    );
    gate::run(&root(), FLOOR_NAME, &out("floor")).expect("each control its expected outcome");
}

#[test]
fn separation_floor_heggie() {
    check_floor("above");
}

negative_control!(
    separation_floor_heggie,
    "the reference's TINY as the control that must bind",
    expected = "the floor binds above the least value",
    check_floor("reference")
);

/// The `"above"` control's `TINY` is ten times the least pre-floor `dt/dτ`, exactly. `tiny` is the rule checked (the
/// control adds the factor rather than multiplying by it). A quick check: a wrong factor gives a `TINY` near or past
/// `10`, and the control's march, which has no step budget, then runs for hours.
fn check_tiny_above(tiny: impl Fn(f64) -> f64) {
    for least in [2.0, 1e-12, 3.5e-200] {
        assert_eq!(
            tiny(least).to_bits(),
            (10.0 * least).to_bits(),
            "TINY is not ten times the least value {least:e}"
        );
    }
}

#[test]
fn separation_floor_tiny_above() {
    check_tiny_above(tiny_above);
}

negative_control!(
    separation_floor_tiny_above,
    "the factor added to the least value, not multiplied",
    expected = "TINY is not ten times the least value",
    check_tiny_above(|l| 10.0 + l)
);

// ── the helpers ────────────────────────────────────────────────────────────────────────────────────────────────

/// A state of three bodies at `r`, unit masses, at rest.
fn at_rest(r: [[f64; 2]; 3]) -> State<f64> {
    State {
        m: [1.0; 3],
        r,
        p: [[0.0; 2]; 3],
    }
}

/// The gates' helpers at their values: `closest` (the least pair separation, here `5`, the pair `(0, 1)`), the
/// `Closest` cadence keeping its least, `decades`, `passes_through` at its edge, the watches' finiteness tests, `uniform`
/// as the affine map of the generator's 53 bits, and `central` on a cubic, whose central difference is `3x² + δ²`.
fn check_helpers(closest: impl Fn(&[[f64; 2]; 3]) -> f64) {
    let near = [[1.0, 1.0], [4.0, 5.0], [20.0, 0.0]];
    let far = [[0.0, 0.0], [0.0, 30.0], [40.0, 0.0]];
    assert_eq!(closest(&near), 5.0, "the closest pair");
    assert_eq!(closest(&far), 30.0, "the closest pair, far");
    let mut cadence = Closest::default();
    assert_eq!(cadence.d_min, f64::INFINITY);
    for r in [near, far] {
        let mut s = at_rest(r);
        let mut g = Geom::new(&s.m, &s.r);
        Cadence::<f64>::after_step(&mut cadence, &mut s, &mut g);
        assert_eq!(cadence.d_min, 5.0, "the cadence keeps the least");
        assert!(!Cadence::<f64>::done(&cadence));
    }
    assert!(
        (decades(Some(1e-30), 1e-37) - 7.0).abs() < 1e-9,
        "seven decades"
    );
    assert!(decades(None, 1e-37).is_nan());
    assert!(!passes_through(D_MIN_BELOW), "d_min at the bound passes");
    assert!(passes_through(D_MIN_BELOW.next_down()));
    let hq = |x: f64| HgQ {
        q: [[x, 0.5], [0.25, 1.0], [1.0, 2.0]],
        t: 0.0,
    };
    let hp = HgP {
        p: [[0.1, 0.2], [0.3, 0.4], [0.5, 0.6]],
    };
    let aq = |x: f64| AzQ {
        u1: [x, 0.5],
        u2: [0.25, 1.0],
        t: 0.0,
    };
    let ap = AzP {
        p1: [0.1, 0.2],
        p2: [0.3, 0.4],
    };
    for x in [1.0, f64::NAN] {
        let finite = x.is_finite();
        assert_eq!(
            HgWatch::finite(&mut HgRecorder::default(), &hq(x), &hp),
            finite
        );
        assert_eq!(
            HgWatch::finite(&mut Separations::default(), &hq(x), &hp),
            finite
        );
        assert_eq!(
            kaz::Watch::finite(&mut Separations::default(), &aq(x), &ap),
            finite
        );
    }
    let mut rng = SplitMix::new(7);
    let t = (rng.clone().next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    assert_eq!(uniform(&mut rng, 2.0, 5.0), 2.0 + 3.0 * t, "uniform");
    let cube = |x: &[f64]| x[0] * x[0] * x[0];
    let d = central(&cube, &[3.0, 0.0], 0, 1e-2);
    assert!((d - (27.0 + 0.03 * 0.03)).abs() < 1e-9, "central: {d}");
}

#[test]
fn heggie_gate_helpers() {
    check_helpers(closest::<f64>);
}

negative_control!(
    heggie_gate_helpers,
    "a closest pair read with a sum where the difference belongs",
    expected = "the closest pair",
    check_helpers(|r: &[[f64; 2]; 3]| (r[0][0] + r[1][0]).hypot(r[0][1] - r[1][1]))
);

/// `az_at` builds the system the kernel's registration builds from the same state: the masses' factors `μ` and `K`, the
/// energy, the floor and the `(u, p)`, the reference body `0` (not in the longest pair, `(1, 2)`).
fn check_az_at(permute: bool) {
    let s = State {
        m: [1.0, 2.0, 3.0],
        r: [[0.0, 0.0], [1.0, 0.2], [-0.5, 1.3]],
        p: [[0.3, -0.1], [-0.2, 0.4], [-0.1, -0.3]],
    };
    let (system, q, p) = kaz::register(&s, 1e-300);
    assert_eq!(system.a, 0);
    let x = [
        q.u1[0], q.u1[1], q.u2[0], q.u2[1], p.p1[0], p.p1[1], p.p2[0], p.p2[1], system.e,
    ];
    let m = if permute {
        [system.mabc[1], system.mabc[0], system.mabc[2]]
    } else {
        system.mabc
    };
    let built = az_at(&x, m);
    assert_eq!(built.system, system, "the registration's system");
    assert_eq!(built.q, q);
    assert_eq!(built.p, p);
}

#[test]
fn heggie_fd_az_at() {
    check_az_at(false);
}

negative_control!(
    heggie_fd_az_at,
    "the masses permuted",
    expected = "the registration's system",
    check_az_at(true)
);

/// The finite-difference check's draws: each component on its range, both signs reached; Aarseth–Zare's `|R₃|` at least
/// `0.1`, by the kernel's own `|R₃|`; and each Heggie draw's Hamiltonian under its own time transformation, the masses
/// the draw's first three values.
fn check_draws(swap: bool) {
    for occupant in FdOccupant::ALL {
        // logH's draws, on their own ranges, are `logh_fd_draws`' (`tests/logh_gates.rs`).
        if matches!(occupant, FdOccupant::LogH | FdOccupant::LogHTtl) {
            continue;
        }
        let mut rng = SplitMix::new(11);
        let (n, ranges): (usize, [(f64, f64); 3]) = match occupant {
            FdOccupant::AarsethZare => (4, [(-1.2, 1.2), (-1.0, 1.0), (-3.0, 1.0)]),
            _ => (6, [(-1.2, 1.2), (-1.0, 1.0), (-3.0, 1.0)]),
        };
        let mut seen = [(f64::INFINITY, f64::NEG_INFINITY); 3];
        for _ in 0..2000 {
            let mut masses_rng = rng.clone();
            let masses = [0; 3].map(|_| uniform(&mut masses_rng, 0.3, 3.0));
            let d = draw(occupant, &mut rng);
            assert_eq!(d.x.len(), 2 * n + 1);
            for (i, &v) in d.x.iter().enumerate() {
                let g = (i / n).min(2);
                assert!(
                    v >= ranges[g].0 && v <= ranges[g].1,
                    "{occupant:?}: x[{i}] = {v}"
                );
                seen[g] = (seen[g].0.min(v), seen[g].1.max(v));
            }
            match occupant {
                FdOccupant::AarsethZare => {
                    let at = az_at(&d.x, masses);
                    let r3 = at.system.r3(&at.q);
                    assert!(r3 >= 0.1, "{occupant:?}: |R₃| = {r3}");
                }
                FdOccupant::LogH | FdOccupant::LogHTtl => unreachable!("skipped above"),
                FdOccupant::HeggieEq20 | FdOccupant::HeggieEq22 => {
                    let eq20 = (occupant == FdOccupant::HeggieEq20) != swap;
                    let time = if eq20 {
                        HeggieTime::Eq20
                    } else {
                        HeggieTime::Eq22
                    };
                    let at = heggie_at(&d.x, masses, time);
                    assert_eq!(
                        (d.hamiltonian)(&d.x),
                        heggie_hamiltonian(&at.system, &at.q, &at.p),
                        "{occupant:?}: the draw's Hamiltonian"
                    );
                }
            }
        }
        for (g, (lo, hi)) in seen.iter().enumerate() {
            assert!(
                *lo < ranges[g].0 / 2.0 && *hi > ranges[g].1 / 2.0,
                "{occupant:?}: group {g} spans {lo}..{hi}"
            );
        }
    }
}

#[test]
fn heggie_fd_draws() {
    check_draws(false);
}

negative_control!(
    heggie_fd_draws,
    "Heggie's time transformations swapped",
    expected = "the draw's Hamiltonian",
    check_draws(true)
);

/// `hamiltonian-fd --propose` runs and prints its proposal: the table, the criterion, the control and the step.
fn check_propose(args: &[&str]) {
    assert!(
        gate::run_flags(&root(), FD_NAME, args).is_ok(),
        "the proposal's flag refused"
    );
    let out = propose_fd(&[1e-5, 1e-6], 4, 7);
    for part in [
        "| step | Heggie Eq. 20 | Heggie Eq. 22 | Aarseth–Zare | logH | logH-TTL | largest |",
        "| 1e-5 |",
        "| 1e-6 |",
        "The control, one momentum rate's sign flipped",
        "**Proposed:** step 1e-",
    ] {
        assert!(out.contains(part), "no `{part}` in {out}");
    }
}

#[test]
fn hamiltonian_fd_propose() {
    check_propose(&["--propose"]);
}

negative_control!(
    hamiltonian_fd_propose,
    "a flag the gate does not take",
    expected = "the proposal's flag refused",
    check_propose(&["--nothing"])
);

/// The radial collision gate on Kepler passages, proposals and floors.
mod radial_gate {
    use std::path::{Path, PathBuf};

    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::State;
    use kernel::regularisation::az as kaz;
    use kernel::regularisation::heggie as hg;
    use kernel::regularisation::pairs::HeggieTime;
    use serde_json::json;
    use validation::az::{conditions, energy, radial, Landing, Quiet, SeparationFloorGate};
    use validation::decode_f32_eps::SplitMix;
    use validation::gate::{self, Gate, GateSpec, MeasurementGate, Minimum, RegionCount, Verdict};
    use validation::heggie::{
        az_at, az_gamma, discrepancy_at, draw, falls, heggie_at, heggie_hamiltonian, hg_conditions,
        hg_floor_run, passage, propose_floor_heggie, uniform, Draw, FdOccupant, Occupant,
        RadialCollisionGate, D_MIN_BELOW, RADIAL_NAME,
    };
    use validation::negative_control;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    // ── the radial collision case (dd_validation_orbits § 2; REQ-VAL-045) ─────────────────────────────────────────────

    /// Two-body radial (e = 1) Kepler separation at time `t` from rest at separation `d0`, total mass `mu` (G = 1): from
    /// apocentre, `r = a(1 − cos E)`, `t = √(a³/μ)(E − sin E − π)`, `a = d0/2`, continued through the collision
    /// (`E > 2π`), where the regularised orbit bounces.
    fn kepler_radial(d0: f64, mu: f64, t: f64) -> f64 {
        let a = d0 / 2.0;
        let target = std::f64::consts::PI + t / (a.powi(3) / mu).sqrt();
        let mut e = target;
        for _ in 0..200 {
            let f = e - e.sin() - target;
            let fp = 1.0 - e.cos();
            if fp.abs() < 1e-300 {
                e += 1e-3;
                continue;
            }
            e -= f / fp;
        }
        a * (1.0 - e.cos())
    }

    /// The free-fall collision time of the pair from rest at `d0`: `π/2·√(d0³/(2μ))`.
    fn t_collision(d0: f64, mu: f64) -> f64 {
        std::f64::consts::FRAC_PI_2 * (d0.powi(3) / (2.0 * mu)).sqrt()
    }

    /// The case the gate's values name: two equal masses (the colliding pair, the closest two) from rest, the third far
    /// away (at least ten pair separations from the pair's centre), the free-fall collision inside the run.
    fn check_case(s: &State<f64>, t_end: f64) {
        let d = |i: usize, j: usize| (s.r[i][0] - s.r[j][0]).hypot(s.r[i][1] - s.r[j][1]);
        let pairs = [(0, 1, 2), (0, 2, 1), (1, 2, 0)];
        let (i, j, k) = pairs
            .into_iter()
            .min_by(|a, b| d(a.0, a.1).total_cmp(&d(b.0, b.1)))
            .expect("three pairs");
        assert_eq!(s.m[i], s.m[j], "the colliding pair's masses are not equal");
        for b in 0..3 {
            assert!(
                s.p[b] == [0.0, 0.0],
                "body {b} is not at rest: {:?}",
                s.p[b]
            );
        }
        let centre = [(s.r[i][0] + s.r[j][0]) / 2.0, (s.r[i][1] + s.r[j][1]) / 2.0];
        let far = (s.r[k][0] - centre[0]).hypot(s.r[k][1] - centre[1]);
        assert!(
            far >= 10.0 * d(i, j),
            "the third body is not far away: {far} against the pair's {}",
            d(i, j)
        );
        let tc = t_collision(d(i, j), s.m[i] + s.m[j]);
        assert!(
            tc < t_end,
            "the pair does not collide inside the run: {tc} against {t_end}"
        );
    }

    #[test]
    fn qa_radial_case_is_the_gates() {
        let f = radial();
        let t_end = f.delta_sync * f64::from(f.boundaries);
        check_case(&f.state, t_end);
    }

    negative_control!(
        qa_radial_case_is_the_gates,
        "the pair given momentum: no longer from rest",
        expected = "is not at rest",
        {
            let f = radial();
            let mut s = f.state;
            s.p[0] = [0.1, 0.0];
            s.p[1] = [-0.1, 0.0];
            check_case(&s, f.delta_sync * f64::from(f.boundaries));
        }
    );

    /// The pair's separation after a march to `t_end` against the analytic radial Kepler separation. The third body at
    /// distance `D = 20` perturbs the pair's relative motion by its tide, `≈ m₃·d/D³` against the pair's `μ/d²`, a
    /// relative `≈ 6e-5` at `d ≈ 1`; the tolerance `1e-3` is that bound times about 15. A march that stalls before the
    /// collision, stops at it or loses the bounce does not land on the analytic separation.
    fn check_kepler(name: &str, s: &State<f64>, t: f64) {
        let f = radial();
        let s0 = f.state;
        let d0 = (s0.r[0][0] - s0.r[1][0]).hypot(s0.r[0][1] - s0.r[1][1]);
        let expect = kepler_radial(d0, s0.m[0] + s0.m[1], t);
        let got = (s.r[0][0] - s.r[1][0]).hypot(s.r[0][1] - s.r[1][1]);
        assert!(
            ((got - expect) / expect).abs() < 1e-3,
            "{name}: the pair's separation at t = {t} is {got}, the radial Kepler orbit's {expect}"
        );
    }

    /// Both occupants' marches of the passage to `t = 2` at `η = 0.01`: the march ended normally at `t = 2`, past the
    /// analytic collision time, on the analytic separation; the gate's passage goes below `1e-10` and the regularised drift
    /// below `1e-12` (REQ-VAL-045's values; R-257, R-566).
    fn check_marches(kepler: impl Fn(&str, &State<f64>, f64)) {
        let f = radial();
        let t_end = f.delta_sync * f64::from(f.boundaries);
        assert_eq!(t_end, 2.0);
        let hp = hg_conditions::<f64>(0.01, f.delta_sync, hg::DEFAULT_TIME);
        let h = hg::march::<Rk4, f64, Quiet, kaz::ExplicitTest>(
            &f.state,
            f.boundaries,
            &hp,
            &mut Quiet,
            &mut kaz::ExplicitTest,
        );
        assert_eq!(h.count.end, kaz::End::Marching, "Heggie: {:?}", h.count.end);
        assert_eq!(h.t, t_end, "Heggie: the march ended at {}", h.t);
        kepler("Heggie", &h.state, h.t);
        let ap = conditions::<f64>(0.01, f.delta_sync, Landing::Fix);
        let a = kaz::march::<Rk4, f64, Quiet, kaz::ExplicitTest>(
            &f.state,
            0,
            f.boundaries,
            kaz::AzCount::new(),
            &ap,
            &mut Quiet,
            &mut kaz::ExplicitTest,
        );
        assert_eq!(
            a.count.end,
            kaz::End::Marching,
            "Aarseth–Zare: {:?}",
            a.count.end
        );
        assert_eq!(a.t, t_end, "Aarseth–Zare: the march ended at {}", a.t);
        kepler("Aarseth–Zare", &a.state, a.t);
        assert!(
            t_collision(1.0, 2.0 / 3.0) < t_end,
            "the collision is not inside the run"
        );
        // The Cartesian energy of the end state, the diagnostic read-out after the passage, is bounded too (R-566: read
        // only from a run that did not stop at an event, as these did not).
        for (name, s) in [("Heggie", &h.state), ("Aarseth–Zare", &a.state)] {
            let rel = ((energy(s) - energy(&f.state)) / energy(&f.state)).abs();
            assert!(
                rel < 1e-9,
                "{name}: the Cartesian energy after the passage drifted {rel:e}"
            );
        }
        for occupant in [Occupant::Heggie, Occupant::AarsethZare] {
            let p = passage(occupant, 0.01);
            assert!(p.d_min < 1e-10, "{occupant:?}: d_min {:e}", p.d_min);
            assert!(
                p.regularised < 1e-12,
                "{occupant:?}: drift {:e}",
                p.regularised
            );
            assert!(p.d_min >= 0.0 && p.d_min.is_finite());
            assert_eq!(p.t, t_end, "{occupant:?}: the passage ended at {}", p.t);
        }
        assert_eq!(D_MIN_BELOW, 1e-10, "dd_validation_orbits § 2's d_min");
    }

    #[test]
    fn qa_radial_passage_meets_kepler() {
        check_marches(check_kepler);
    }

    negative_control!(
        qa_radial_passage_meets_kepler,
        "the analytic separation read at the run's start, as if the march had not moved",
        expected = "the radial Kepler orbit's",
        check_marches(|name, s, _t| check_kepler(name, s, 0.0))
    );

    // ── the gate's verdicts, regions and ladder (REQ-VAL-045, REQ-VAL-357) ─────────────────────────────────────────────

    fn input(occupant: &str, reader: &str, ladder: &[f64]) -> serde_json::Value {
        json!({ "description": "qa", "occupant": occupant, "reader": reader, "eta": 0.01, "ladder": ladder })
    }

    const LADDER: [f64; 4] = [0.01, 0.005, 0.0025, 0.00125];

    /// The gate's threshold is REQ-VAL-045's `1e-12`, its region minimum REQ-VAL-357's; under each occupant the
    /// regularised reader passes and the Cartesian reader fails; the region count is the ladder's rungs, and a ladder
    /// shorter than a declared minimum of 4 (REQ-VAL-357's proposal) is flagged.
    fn check_gate(reader: &str) {
        let c = gate::config(&root(), RADIAL_NAME).expect("gate.json");
        assert_eq!(c.threshold.value, 1e-12, "REQ-VAL-045's |dE/E| < 1e-12");
        assert_eq!(c.threshold.requirement, "REQ-VAL-045");
        assert!(
            matches!(&c.min_regions, Minimum::NotCalibrated { requirement } if requirement == "REQ-VAL-357")
                || matches!(&c.min_regions, Minimum::Declared { requirement, .. } if requirement == "REQ-VAL-357"),
            "the region minimum is not REQ-VAL-357's: {:?}",
            c.min_regions
        );
        for occupant in ["heggie", "aarseth-zare"] {
            let r = RadialCollisionGate
                .run(&c, "qa", &input(occupant, reader, &LADDER))
                .expect("a report");
            assert_eq!(
                r.verdict,
                Verdict::Pass,
                "{occupant}: {:?}",
                r.negative_results
            );
            let r = RadialCollisionGate
                .run(&c, "qa", &input(occupant, "cartesian", &LADDER))
                .expect("a report");
            assert_eq!(
                r.verdict,
                Verdict::Fail,
                "{occupant}: the Cartesian reader passed"
            );
        }
        let mut declared = c.clone();
        declared.min_regions = Minimum::Declared {
            value: 4,
            requirement: "REQ-VAL-357".to_owned(),
        };
        let r = RadialCollisionGate
            .run(&declared, "qa", &input("heggie", reader, &LADDER[..3]))
            .expect("a report");
        let regions = r.regions.expect("a region section");
        assert_eq!(
            regions.count,
            RegionCount::Recorded(3),
            "the count is not the ladder's"
        );
        assert!(
            regions
                .flags()
                .iter()
                .any(|f| f.contains("fewer than the 4")),
            "a verdict from 3 regions against a minimum of 4 is not flagged: {:?}",
            regions.flags()
        );
        let r = RadialCollisionGate
            .run(&declared, "qa", &input("heggie", reader, &LADDER))
            .expect("a report");
        let regions = r.regions.expect("a region section");
        assert_eq!(regions.count, RegionCount::Recorded(4));
        assert!(regions.flags().is_empty(), "{:?}", regions.flags());
    }

    #[test]
    fn qa_radial_gate_verdicts_and_regions() {
        check_gate("regularised");
    }

    negative_control!(
        qa_radial_gate_verdicts_and_regions,
        "the gate's reader pointed at the Cartesian read-out",
        expected = "Pass",
        check_gate("cartesian")
    );

    /// The checked-in ladder is a halving ladder of four rungs, coarsest first, the passage's `η` its first (REQ-VAL-357's
    /// proposal of 4); and the "does not fall with η" control is read over a halving ladder only: a ladder that does not
    /// halve rung by rung (a constant one, on which no read-out can fall, or one finest first) is refused or fails, never
    /// passes.
    fn check_ladder(ladders: &[&[f64]]) {
        for name in [
            "heggie.json",
            "aarseth_zare.json",
            "cartesian_reader.json",
            "aarseth_zare_cartesian_reader.json",
        ] {
            let text =
                std::fs::read_to_string(root().join("fixtures/gates/radial-collision").join(name))
                    .expect("the fixture");
            let v: serde_json::Value = serde_json::from_str(&text).expect("json");
            let ladder: Vec<f64> = v["ladder"]
                .as_array()
                .expect("a ladder")
                .iter()
                .map(|x| x.as_f64().expect("a number"))
                .collect();
            assert_eq!(ladder.len(), 4, "{name}: REQ-VAL-357's 4 rungs");
            assert_eq!(v["eta"].as_f64(), Some(ladder[0]), "{name}");
            for w in ladder.windows(2) {
                assert_eq!(
                    w[1],
                    w[0] / 2.0,
                    "{name}: the ladder does not halve: {ladder:?}"
                );
            }
        }
        let c = gate::config(&root(), RADIAL_NAME).expect("gate.json");
        for ladder in ladders {
            let verdict = RadialCollisionGate
                .run(&c, "qa", &input("heggie", "regularised", ladder))
                .map(|r| r.verdict);
            assert!(
            verdict != Ok(Verdict::Pass),
            "a ladder that does not halve, {ladder:?}, passes the \"does not fall with η\" control"
        );
        }
    }

    #[test]
    fn qa_radial_ladder_halves() {
        check_ladder(&[&[0.01, 0.01, 0.01, 0.01], &[0.00125, 0.0025, 0.005, 0.01]]);
    }

    negative_control!(
        qa_radial_ladder_halves,
        "the checked-in halving ladder offered as one that does not halve",
        expected = "passes the \"does not fall with η\" control",
        check_ladder(&[&LADDER])
    );

    /// `falls`, the control's criterion, against read-outs of a known order in a halving `η`: a first-order fall
    /// (`∝ η`) and a fourth-order fall read as falling; a flat read-out and one rising with refinement do not.
    fn check_falls(falls: impl Fn(&[f64]) -> bool) {
        let at = |p: i32| -> Vec<f64> { LADDER.iter().map(|e: &f64| 1e-10 * e.powi(p)).collect() };
        assert!(falls(&at(1)), "a first-order fall does not read as falling");
        assert!(
            falls(&at(4)),
            "a fourth-order fall does not read as falling"
        );
        assert!(!falls(&at(0)), "a flat read-out reads as falling");
        assert!(
            !falls(&at(-1)),
            "a read-out rising with refinement reads as falling"
        );
    }

    #[test]
    fn qa_radial_falls_criterion() {
        check_falls(falls);
    }

    negative_control!(
        qa_radial_falls_criterion,
        "a criterion that never reads a fall",
        expected = "a first-order fall does not read as falling",
        check_falls(|_x: &[f64]| false)
    );

    // ── hamiltonian-fd (REQ-VAL-170, REQ-VAL-171) ─────────────────────────────────────────────────────────────────────

    /// `L(u)w` (integrator contract Part 2b).
    fn l(u: [f64; 2], w: [f64; 2]) -> [f64; 2] {
        [u[0] * w[0] - u[1] * w[1], u[1] * w[0] + u[0] * w[1]]
    }

    fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
        a[0] * b[0] + a[1] * b[1]
    }

    /// Heggie's `Γ* = (H − h)·R₀R₁R₂` with `H` the contract's energy of the pair variables `qᵢ = L(Qᵢ)Qᵢ`,
    /// `pᵢ = L(Qᵢ)Pᵢ/(2Rᵢ)`: `E = Σᵢ [|pᵢ|²/(2μᵢ) − pⱼ·pₖ/mᵢ − mⱼmₖ/|qᵢ|]`. `coupling` is the coupling term's sign.
    fn heggie_gamma_from_energy(x: &[f64], m: [f64; 3], coupling: f64) -> f64 {
        let qq = |i: usize| [x[2 * i], x[2 * i + 1]];
        let pp = |i: usize| [x[6 + 2 * i], x[7 + 2 * i]];
        let h = x[12];
        let r: Vec<f64> = (0..3).map(|i| dot(qq(i), qq(i))).collect();
        let p: Vec<[f64; 2]> = (0..3)
            .map(|i| {
                let w = l(qq(i), pp(i));
                [w[0] / (2.0 * r[i]), w[1] / (2.0 * r[i])]
            })
            .collect();
        let q: Vec<[f64; 2]> = (0..3).map(|i| l(qq(i), qq(i))).collect();
        let mut e = 0.0;
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            let mu = m[j] * m[k] / (m[j] + m[k]);
            let qi = dot(q[i], q[i]).sqrt();
            e +=
                dot(p[i], p[i]) / (2.0 * mu) - coupling * dot(p[j], p[k]) / m[i] - m[j] * m[k] / qi;
        }
        (e - h) * r[0] * r[1] * r[2]
    }

    /// Aarseth–Zare's `Γ = A·B·(H − E)`, `H` the contract's physical energy of `R₁ = L(u₁)u₁`, `R₂ = L(u₂)u₂`,
    /// `P₁ = L₁p₁/(2A)`, `P₂ = L₂p₂/(2B)`, `R₃ = R₂ − R₁`.
    fn az_gamma_from_energy(x: &[f64], m: [f64; 3]) -> f64 {
        let (u1, u2, p1, p2, e) = ([x[0], x[1]], [x[2], x[3]], [x[4], x[5]], [x[6], x[7]], x[8]);
        let [ma, mb, mc] = m;
        let (a, b) = (dot(u1, u1), dot(u2, u2));
        let (r1, r2) = (l(u1, u1), l(u2, u2));
        let w1 = l(u1, p1);
        let w2 = l(u2, p2);
        let pp1 = [w1[0] / (2.0 * a), w1[1] / (2.0 * a)];
        let pp2 = [w2[0] / (2.0 * b), w2[1] / (2.0 * b)];
        let (mu1, mu2) = (ma * mb / (ma + mb), ma * mc / (ma + mc));
        let r3 = (r2[0] - r1[0]).hypot(r2[1] - r1[1]);
        let h = dot(pp1, pp1) / (2.0 * mu1) + dot(pp1, pp2) / ma + dot(pp2, pp2) / (2.0 * mu2)
            - ma * mb / a
            - ma * mc / b
            - mb * mc / r3;
        a * b * (h - e)
    }

    /// At random states, the Hamiltonians the check differentiates are the contract's, to round-off: Heggie's `Γ*`
    /// (Eq. 20) equals `(H − h)·R₀R₁R₂` from the contract's energy, `Γ**` (Eq. 22) is `Γ*·S^{−3/2}`, Aarseth–Zare's `Γ` is
    /// `A·B·(H − E)`; and the analytic `dt/dτ` is the contract's, `R₀R₁R₂` under Eq. 20 and `R₀R₁R₂/S^{3/2}` under Eq. 22.
    fn check_hamiltonians(coupling: f64) {
        let mut rng = SplitMix::new(0x5161_7878);
        for n in 0..64 {
            let m = [
                uniform(&mut rng, 0.3, 3.0),
                uniform(&mut rng, 0.3, 3.0),
                uniform(&mut rng, 0.3, 3.0),
            ];
            let mut x: Vec<f64> = (0..6).map(|_| uniform(&mut rng, -1.2, 1.2)).collect();
            x.extend((0..6).map(|_| uniform(&mut rng, -1.0, 1.0)));
            x.push(uniform(&mut rng, -3.0, 1.0));
            let r: Vec<f64> = (0..3)
                .map(|i| x[2 * i].powi(2) + x[2 * i + 1].powi(2))
                .collect();
            let s: f64 = r.iter().sum();
            let ours = heggie_gamma_from_energy(&x, m, coupling);
            let hg20 = heggie_at(&x, m, HeggieTime::Eq20);
            let theirs = heggie_hamiltonian(&hg20.system, &hg20.q, &hg20.p);
            let scale = ours.abs().max(theirs.abs()).max(1.0);
            assert!(
                (ours - theirs).abs() <= 1e-12 * scale,
                "state {n}: Heggie's Γ* {theirs} is not (H − h)·R₀R₁R₂ {ours}"
            );
            let hg22 = heggie_at(&x, m, HeggieTime::Eq22);
            let g22 = heggie_hamiltonian(&hg22.system, &hg22.q, &hg22.p);
            let want22 = ours / s.powf(1.5);
            assert!(
                (g22 - want22).abs() <= 1e-12 * want22.abs().max(1.0),
                "state {n}: Heggie's Γ** {g22} is not Γ*·S^(−3/2) {want22}"
            );
            // dt/dτ from the kernel's rates, as the gate's draws read them.
            for (time, want) in [
                (FdOccupant::HeggieEq20, r[0] * r[1] * r[2]),
                (FdOccupant::HeggieEq22, r[0] * r[1] * r[2] / s.powf(1.5)),
            ] {
                let rates = heggie_dt(&x, m, time);
                assert!(
                    (rates - want).abs() <= 1e-13 * want.abs(),
                    "state {n}: {time:?}'s dt/dτ {rates} is not {want}"
                );
            }
            let mut xa: Vec<f64>;
            loop {
                xa = (0..4).map(|_| uniform(&mut rng, -1.2, 1.2)).collect();
                let (r1, r2) = (
                    l([xa[0], xa[1]], [xa[0], xa[1]]),
                    l([xa[2], xa[3]], [xa[2], xa[3]]),
                );
                if (r2[0] - r1[0]).hypot(r2[1] - r1[1]) >= 0.1 {
                    break;
                }
            }
            xa.extend((0..4).map(|_| uniform(&mut rng, -1.0, 1.0)));
            xa.push(uniform(&mut rng, -3.0, 1.0));
            let at = az_at(&xa, m);
            let theirs = az_gamma(&at.system, &at.q, &at.p);
            let ours = az_gamma_from_energy(&xa, m);
            assert!(
                (ours - theirs).abs() <= 1e-11 * ours.abs().max(theirs.abs()).max(1.0),
                "state {n}: Aarseth–Zare's Γ {theirs} is not A·B·(H − E) {ours}"
            );
        }
    }

    /// `dt/dτ` from the kernel's rates at the flat state `x` with masses `m`, as the gate reads them.
    fn heggie_dt(x: &[f64], m: [f64; 3], occupant: FdOccupant) -> f64 {
        use kernel::regularisation::form::Flow;
        let time = match occupant {
            FdOccupant::HeggieEq20 => HeggieTime::Eq20,
            _ => HeggieTime::Eq22,
        };
        let at = heggie_at(x, m, time);
        let (dq, _) = at.system.rates(&at.q, &at.p);
        dq.t
    }

    #[test]
    fn qa_fd_hamiltonians_are_the_contracts() {
        check_hamiltonians(1.0);
    }

    negative_control!(
        qa_fd_hamiltonians_are_the_contracts,
        "Heggie's energy with its coupling term's sign flipped",
        expected = "is not (H − h)·R₀R₁R₂",
        check_hamiltonians(-1.0)
    );

    /// A draw whose analytic rates are `d`'s with `edit` applied to the flat vector `(∂Γ/∂p…, −∂Γ/∂q…, dt/dτ)`.
    fn edited(d: Draw, edit: impl Fn(&mut [f64]) + 'static) -> Draw {
        let Draw {
            x,
            hamiltonian,
            rates,
            differenced,
        } = d;
        Draw {
            x,
            hamiltonian,
            differenced,
            rates: Box::new(move |y| {
                let (dq, dp, dt) = rates(y);
                let n = dq.len();
                let mut all: Vec<f64> = dq.into_iter().chain(dp).chain([dt]).collect();
                edit(&mut all);
                let last = all.len() - 1;
                (all[..n].to_vec(), all[n..last].to_vec(), all[last])
            }),
        }
    }

    /// At the gate's step and tolerance (`gate.json`, REQ-VAL-171's proposal, the fixtures' step), each occupant's
    /// unedited rates pass over 16 random states; a sign flip of any one rate, position, momentum or `dt/dτ`, fails at
    /// least one of them; and so does `dt/dτ` scaled by `1 + 1e-6`, a wrong time transformation's error two orders above
    /// the tolerance.
    fn check_fd(edit_baseline: bool) {
        let c = gate::config(&root(), "hamiltonian-fd").expect("gate.json");
        let tol = c.threshold.value;
        assert_eq!(c.threshold.requirement, "REQ-VAL-171");
        let text =
            std::fs::read_to_string(root().join("fixtures/gates/hamiltonian-fd/heggie_eq22.json"))
                .expect("the fixture");
        let v: serde_json::Value = serde_json::from_str(&text).expect("json");
        let step = v["step"].as_f64().expect("a step");
        for occupant in FdOccupant::ALL {
            let n = match occupant {
                FdOccupant::AarsethZare => 9,
                _ => 13,
            };
            let base = worst_of(occupant, step, None, edit_baseline);
            assert!(
                base <= tol,
                "{occupant:?}: the unedited rates fail: {base:e} > {tol:e}"
            );
            for c in 0..n {
                let d = worst_of(occupant, step, Some(Edit::Flip(c)), false);
                assert!(
                    d > tol,
                    "{occupant:?}: component {c}'s flipped sign passes: {d:e} <= {tol:e}"
                );
            }
            let d = worst_of(occupant, step, Some(Edit::ScaleDt(1.0 + 1e-6)), false);
            assert!(
                d > tol,
                "{occupant:?}: dt/dτ scaled by 1 + 1e-6 passes: {d:e} <= {tol:e}"
            );
        }
    }

    #[derive(Clone, Copy)]
    enum Edit {
        Flip(usize),
        ScaleDt(f64),
    }

    /// The largest discrepancy over 16 draws of `occupant` at `step`, the rates edited by `edit`; with `flip_first`, the
    /// first momentum rate's sign flipped as well (the control's baseline).
    fn worst_of(occupant: FdOccupant, step: f64, edit: Option<Edit>, flip_first: bool) -> f64 {
        let mut rng = SplitMix::new(0x7161);
        (0..16)
            .map(|_| {
                let d = draw(occupant, &mut rng);
                let d = match edit {
                    None => d,
                    Some(Edit::Flip(c)) => edited(d, move |a: &mut [f64]| a[c] = -a[c]),
                    Some(Edit::ScaleDt(k)) => edited(d, move |a: &mut [f64]| {
                        let last = a.len() - 1;
                        a[last] *= k;
                    }),
                };
                discrepancy_at(&d, step, flip_first)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn qa_fd_every_rate_can_fail() {
        check_fd(false);
    }

    negative_control!(
        qa_fd_every_rate_can_fail,
        "the baseline with the first momentum rate's sign flipped",
        expected = "the unedited rates fail",
        check_fd(true)
    );

    // ── separation-floor's Heggie arm (REQ-INT-105; integrator contract Part 6) ───────────────────────────────────────

    /// On the radial collision passage at f64, under Eq. 20 and Eq. 22, with `factor` scaling the `TINY` below every
    /// pre-floor value: a `TINY` half the least of the pre-floor `dt/dτ`, `S` and `Rᵢ` floors no step (the floor acts only
    /// where one is below it); one twice the least `dt/dτ` floors at least one step and no more than were taken. Through the
    /// gate, the Heggie control above binds and the reference's does not, and another occupant is refused.
    fn check_floor(factor: f64) {
        let f = radial();
        for time in [HeggieTime::Eq20, HeggieTime::Eq22] {
            let base = hg_floor_run::<f64>(&f, time, None);
            assert_eq!(
                base.floored, 0,
                "{time:?}: the reference's TINY floors a step on the passage"
            );
            let dt = base.least.dt_dtau.expect("a step");
            let s = base.least.s.expect("a step");
            let r = base.least.r.expect("a step");
            assert!(dt > 0.0 && s > 0.0 && r > 0.0, "{time:?}: {:?}", base.least);
            let below = factor * dt.min(s).min(r);
            let run = hg_floor_run::<f64>(&f, time, Some(below));
            assert_eq!(
                run.floored, 0,
                "{time:?}: a TINY {below:e} below every pre-floor value floors {} step(s)",
                run.floored
            );
            let above = hg_floor_run::<f64>(&f, time, Some(2.0 * dt));
            assert!(
                above.floored >= 1 && above.floored <= above.steps,
                "{time:?}: a TINY twice the least dt/dτ floors {} of {} steps",
                above.floored,
                above.steps
            );
        }
        let spec = gate::spec(&root(), "separation-floor").expect("gate.json");
        let GateSpec::Measurement(config) = spec else {
            panic!("separation-floor is a measurement");
        };
        let control = |tiny: &str, occupant: &str| {
            SeparationFloorGate.control(
                &config,
                "qa",
                &json!({ "description": "qa", "tiny": tiny, "occupant": occupant }),
            )
        };
        let up = control("above", "heggie").expect("the control");
        assert_eq!(up.verdict, Verdict::Pass, "{}", up.markdown);
        let reference = control("reference", "heggie").expect("the control");
        assert_eq!(reference.verdict, Verdict::Fail, "{}", reference.markdown);
        assert!(
            control("above", "logh-or-other").is_err(),
            "an unknown occupant is not refused"
        );
    }

    #[test]
    fn qa_floor_counts_every_floored_step() {
        check_floor(0.5);
    }

    negative_control!(
        qa_floor_counts_every_floored_step,
        "a TINY ten times the least pre-floor value offered as one below every value",
        expected = "below every pre-floor value floors",
        check_floor(10.0)
    );

    /// The proposal's Heggie arm covers each fixture (the radial collision passage and the close-encounter fixtures) under
    /// both time transformations at both widths, each row with its floored count, and reports the reference's values beside
    /// it (REQ-INT-105's verify).
    fn check_proposal(proposal: &str) {
        let rows: Vec<&str> = proposal
            .lines()
            .filter(|l| {
                l.starts_with("| ") && (l.contains("| Eq. 20 |") || l.contains("| Eq. 22 |"))
            })
            .collect();
        for fixture in [
            radial().name,
            validation::az::hierarchy().name,
            validation::az::burrau().name,
        ] {
            for time in ["Eq. 20", "Eq. 22"] {
                for width in ["f32", "f64"] {
                    let want = format!("| {fixture} | {time} | {width} |");
                    assert!(
                        rows.iter().any(|r| r.starts_with(&want)),
                        "the proposal has no row {want}:\n{proposal}"
                    );
                }
            }
        }
        assert!(
            proposal.contains("1e-37") && proposal.contains("1e-300"),
            "the reference's values are not reported:\n{proposal}"
        );
    }

    #[test]
    fn qa_floor_proposal_covers_heggie() {
        check_proposal(&propose_floor_heggie());
    }

    negative_control!(
        qa_floor_proposal_covers_heggie,
        "the proposal with its Eq. 20 rows dropped",
        expected = "the proposal has no row",
        {
            let p = propose_floor_heggie();
            let kept: Vec<&str> = p.lines().filter(|l| !l.contains("| Eq. 20 |")).collect();
            check_proposal(&kept.join("\n"));
        }
    );
}

/// A non-halving radial ladder is refused.
mod radial_ladder {
    use std::path::{Path, PathBuf};

    use serde_json::json;
    use validation::gate::{self, Gate};
    use validation::heggie::{propose_regions, RadialCollisionGate, RADIAL_NAME};
    use validation::negative_control;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Each ladder is refused by the gate, under both occupants, with an error naming the halving ladder, not run to a
    /// verdict of any kind.
    fn check_refused(ladders: &[&[f64]]) {
        let c = gate::config(&root(), RADIAL_NAME).expect("gate.json");
        for occupant in ["heggie", "aarseth-zare"] {
            for ladder in ladders {
                let input = json!({
                    "description": "qa", "occupant": occupant, "reader": "regularised", "eta": 0.01, "ladder": ladder
                });
                match RadialCollisionGate.run(&c, "qa", &input) {
                    Ok(r) => panic!(
                        "{occupant}: the ladder {ladder:?} is not refused: verdict {:?}",
                        r.verdict
                    ),
                    Err(e) => assert!(
                        e.contains("halving ladder"),
                        "{occupant}: {ladder:?} refused for another reason: {e}"
                    ),
                }
            }
        }
    }

    #[test]
    fn qa_radial_non_halving_ladder_refused() {
        check_refused(&[
            // one rung: no fall to read
            &[0.01],
            // nearly halving, but a rung off by a part in a thousand
            &[0.01, 0.005, 0.0025 * 1.001, 0.00125],
            // thirding, not halving
            &[0.01, 0.01 / 3.0, 0.01 / 9.0],
            // finest first
            &[0.0025, 0.005, 0.01],
            // a rung repeated
            &[0.01, 0.005, 0.005, 0.0025],
            // a step of zero or below
            &[0.0, 0.0],
            &[-0.01, -0.005],
        ]);
    }

    negative_control!(
        qa_radial_non_halving_ladder_refused,
        "a ladder that halves exactly, offered as one to refuse",
        expected = "is not refused",
        check_refused(&[&[0.01, 0.005, 0.0025, 0.00125]])
    );

    /// `--propose`'s output over `ladder`: both occupants' passages at every rung, and the minimum `expected`.
    fn check_proposal(ladder: &[f64], expected: usize) {
        let out = propose_regions(ladder, 0.01);
        assert!(out.contains("REQ-VAL-357"), "{out}");
        for occupant in ["## Heggie + RK4", "## AarsethZare + RK4"] {
            assert!(out.contains(occupant), "no {occupant} in {out}");
        }
        for e in ladder {
            assert!(
                out.lines()
                    .filter(|l| l.starts_with(&format!("| {e} |")))
                    .count()
                    == 2,
                "the rung η = {e} is not printed under both occupants: {out}"
            );
        }
        let want = format!("**Proposed:** a region minimum of {expected}.");
        assert!(out.contains(&want), "the proposal is not {expected}: {out}");
    }

    #[test]
    fn qa_radial_proposal_is_four() {
        check_proposal(
            &[0.02, 0.01, 0.005, 0.0025, 0.00125, 0.000625, 0.0003125],
            4,
        );
    }

    negative_control!(
    qa_radial_proposal_is_four,
    "the proposal over a ladder stopping at η = 0.005, which cannot show four rungs from the gate's η",
    expected = "the proposal is not 4",
    check_proposal(&[0.02, 0.01, 0.005], 4)
);
}

/// A non-finite rate is kept and a radial minimum is never vacuous.
mod radial_nonfinite {
    use validation::decode_f32_eps::SplitMix;
    use validation::heggie::{discrepancy_at, draw, propose_regions, Draw, FdOccupant, REGION_ETA};
    use validation::negative_control;

    /// A draw whose analytic rates, as the flat vector `(∂Γ/∂p…, −∂Γ/∂q…, dt/dτ)`, have component `at` set to `value`.
    fn with_component(d: Draw, at: usize, value: f64) -> Draw {
        let Draw {
            x,
            hamiltonian,
            rates,
            differenced,
        } = d;
        Draw {
            x,
            hamiltonian,
            differenced,
            rates: Box::new(move |y| {
                let (dq, dp, dt) = rates(y);
                let n = dq.len();
                let mut all: Vec<f64> = dq.into_iter().chain(dp).chain([dt]).collect();
                all[at] = value;
                let last = all.len() - 1;
                (all[..n].to_vec(), all[n..last].to_vec(), all[last])
            }),
        }
    }

    /// For each occupant, a NaN put into one analytic rate, first, middle or last (`dt/dτ`), makes the discrepancy at
    /// that state NaN, flipped or not: a `0.0`-seeded `f64::max` fold drops it wherever it sits. `value` is what is put
    /// there (the control puts a finite, wrong rate).
    fn check_nan_kept(value: f64) {
        let mut rng = SplitMix::new(0x0078_0080);
        for o in FdOccupant::ALL {
            let base = draw(o, &mut rng);
            let len = base.x.len();
            for at in [0, len / 2, len - 1] {
                let d = with_component(draw(o, &mut rng), at, value);
                for flip in [false, true] {
                    let r = discrepancy_at(&d, 1e-5, flip);
                    assert!(
                    r.is_nan(),
                    "{o:?}: rate {at} of {len} set to {value}, flip {flip}: the discrepancy is not NaN: {r:e}"
                );
                }
            }
        }
    }

    #[test]
    fn qa_fd_nan_rate_kept() {
        check_nan_kept(f64::NAN);
    }

    negative_control!(
        qa_fd_nan_rate_kept,
        "a finite wrong rate, 1e6, put where the NaN goes",
        expected = "the discrepancy is not NaN",
        check_nan_kept(1e6)
    );

    /// `--propose` over `ladder` with the gate's `η` proposes no minimum: it says none holds and states no number.
    fn check_no_vacuous_minimum(ladder: &[f64]) {
        let out = propose_regions(ladder, REGION_ETA);
        assert!(
            !out.contains("**Proposed:**"),
            "a minimum proposed with no sub-ladder measured at it: {out}"
        );
        assert!(out.contains("No minimum holds"), "{out}");
    }

    #[test]
    fn qa_radial_no_vacuous_minimum() {
        // The gate's η is the finest rung: no sub-ladder of two rungs or more starts at it or finer.
        check_no_vacuous_minimum(&[0.02, REGION_ETA]);
    }

    negative_control!(
        qa_radial_no_vacuous_minimum,
        "the contract's seven-rung ladder, whose minimum stands on measured sub-ladders",
        expected = "a minimum proposed with no sub-ladder measured at it",
        check_no_vacuous_minimum(&validation::heggie::REGION_LADDER)
    );
}
