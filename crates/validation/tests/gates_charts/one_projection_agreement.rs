//! The one projection's native arm: the fragment entry's f32 source (`kernel::stage::fragment::project_at`, the code the
//! WGSL is translated from) against `place`'s f64 encode route (`kernel::encode::place`, the host's call of the same
//! `kernel::encode::project`), over the seeded states on every chart that has an inverse. The generated WGSL's arm is
//! `one_projection_agreement_gpu`.
//!
//! **Criteria.**
//!
//! 1. *Point.* The point is compared as the state it shows, never as a coordinate (a link's inverse near its clamp
//!    moves `z` by 0.1 for one f32 ulp of the input, so a `z` residual is the wrong measure). Where the f64 reference
//!    places the state, each of the nine block coordinates of the f64 decode of the f32 answer's point is within `F`
//!    f32 eps of the same of the reference's point, relative to `max(|x|, 1)`, `F` = `decode-f32-eps`'s threshold (the
//!    only f32-against-f64 calibration the kernel has; the projection's own value is proposed from the measured worst,
//!    never set here). Where the reference places nothing (NaN), so does the f32 answer. *Scope:* criterion 1 holds
//!    for the latent and mass-simplex charts (the only ones that read a latent control) on the states whose f64 encode has every latent control with `cosh²(z) ≤ F`, the link's `z`-per-`s` slope, so
//!    f32's one eps in `s` moves `z` at most `F` eps. Beyond it `1 − ε` is not one f32 number, so f32's clamped `z`
//!    differs from f64's (7.219 against 7.254; 13.745 against 13.724) and the plane's Gram solve carries that into the
//!    other coordinate. Those states are counted and held only to `NEAR_CLAMP_BOUND` (a regression bound, not a
//!    calibration); their status is criterion 2's.
//! 2. *Status.* `leaves` is equal outside the margin band. The band is the states whose f64 status changes under
//!    `BAND_ULPS` (16) f32 ulps on any one input word: there a backend's rounding may change the status, and either is
//!    accepted (the point is still held to criterion 1). The band's count is reported.
//! 3. *Coverage.* The seeded states put at least one state in the band, at least one `leaves` outside it and at least
//!    one placed outside it, so the status check and the band's rule are both exercised.
//!
//! **Controls.** The reference read at a state with one input word moved fails criterion 1 on a point or 2 on a status;
//! an answer with `leaves` inverted fails 2; an answer with its point moved for the near-clamp states only fails the
//! near-clamp bound.

#[path = "../projection/mod.rs"]
mod projection;

use projection::*;
use validation::negative_control;

/// Runs the comparison with `fault` injected and asserts one facet: `status` (criteria 2 and 3), `point` (criterion 1)
/// or `near_clamp` (the near-clamp bound).
fn run(fault: &str, facet: &str) {
    let states = seeded();
    let f = factor();
    let rep = compare(
        &states,
        &|chart, u, _i, ic| {
            let mut a = native(chart, u, ic);
            match fault {
                "leaves_inverted" => a.leaves = !a.leaves,
                "point_moved_near" if near_clamp(ic, f) => a.point[0] += 0.05,
                "other_state" => {
                    let mut moved = *ic;
                    moved.p[1][0] *= 1.5;
                    a = native(chart, u, &moved);
                }
                _ => {}
            }
            a
        },
        f,
    );
    eprintln!(
        "one_projection_agreement: {} states, band {}, left outside band {}, placed outside band {}, worst {:.3} eps at \
         {} (criterion {f}); {} states near a clamp, worst {:.3} eps there (reported)",
        rep.states,
        rep.band,
        rep.left_outside_band,
        rep.placed_outside_band,
        rep.worst,
        rep.worst_at,
        rep.near_clamp,
        rep.near_clamp_worst
    );
    let is_status = |m: &&String| m.contains("leaves ");
    match facet {
        "status" => {
            let bad: Vec<_> = rep.failures.iter().filter(is_status).take(5).collect();
            assert!(
                bad.is_empty(),
                "the f32 source disagrees with the f64 reference: {bad:?}"
            );
            assert!(
                rep.band > 0,
                "the seeded states put none in the margin band"
            );
            assert!(
                rep.left_outside_band > 0 && rep.placed_outside_band > 0,
                "the seeded states leave no state of one status outside the band"
            );
        }
        "point" => {
            let bad: Vec<_> = rep
                .failures
                .iter()
                .filter(|m| !is_status(m))
                .take(5)
                .collect();
            assert!(
                bad.is_empty(),
                "the f32 source disagrees with the f64 reference: {bad:?}"
            );
        }
        _ => assert!(
            rep.near_clamp_worst <= NEAR_CLAMP_BOUND,
            "the near-clamp states differ by {} eps, over the bound {NEAR_CLAMP_BOUND}",
            rep.near_clamp_worst
        ),
    }
}

#[test]
fn one_projection_agreement() {
    run("", "status");
}

negative_control!(
    one_projection_agreement,
    "an answer with its status inverted must fail the status check outside the band",
    expected = "the f32 source disagrees with the f64 reference",
    run("leaves_inverted", "status")
);

#[test]
fn one_projection_agreement_near_clamp() {
    run("", "near_clamp");
}

negative_control!(
    one_projection_agreement_near_clamp,
    "the f32 point moved by 0.05, for the near-clamp states only, must fail the near-clamp bound",
    expected = "the near-clamp states differ",
    run("point_moved_near", "near_clamp")
);

#[test]
fn one_projection_agreement_point() {
    run("", "point");
}

negative_control!(
    one_projection_agreement_point,
    "the f32 source read at another state must fail the point check",
    expected = "the f32 source disagrees with the f64 reference",
    run("other_state", "point")
);
