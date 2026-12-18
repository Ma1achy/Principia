//! The quad's `N` agrees everywhere it is read: every tier of the Run window's quality table, the engine's quad
//! ([`crate::real::QUAD_N`]) the side computes, and the decision grain, whose blocks must tile it. The criterion is
//! written before the run; the controls (through `rejects_with`: gui's tests have no `negative_control!`) are the
//! table as it was, `N = 8` or 16 a tier, and a grain that does not divide the quad, and each fails.

use engine::field::ensemble::Tier;
use engine::quadtree::adaptive::effective_grain;

use super::support::rejects_with;
use crate::real::{DECISION_GRAIN, QUAD_N};
use crate::windows::quality::{n_allowed, tier_settings, Quality};

fn check(table: &dyn Fn(Tier) -> u32, grain: usize) {
    for t in Tier::ALL {
        assert_eq!(
            table(t) as usize,
            QUAD_N,
            "the table's N is not the engine's quad at {t:?}"
        );
    }
    assert_eq!(
        effective_grain(grain, QUAD_N),
        grain,
        "the decision grain does not tile the quad"
    );
    assert!(n_allowed(QUAD_N), "the quad is no N the Run window offers");
    // What the Run window shows at start is the table's, and so what the app gives the side.
    assert_eq!(Quality::default().shown().n as usize, QUAD_N);
    let (sim, render) = crate::real::start();
    let side = crate::side::RealSide::new(sim, render);
    assert_eq!(
        side.quad_resolution(),
        QUAD_N,
        "the side's quad is not the table's"
    );
}

#[test]
fn the_table_the_engine_and_the_decision_grain_agree_on_n() {
    check(&|t| tier_settings(t).n, DECISION_GRAIN);
    rejects_with(
        "the table as it was: N = 8 or 16 a tier",
        "the table's N is not the engine's quad",
        || {
            check(
                &|t| {
                    if matches!(t, Tier::Potato | Tier::Low) {
                        8
                    } else {
                        16
                    }
                },
                DECISION_GRAIN,
            )
        },
    );
    rejects_with(
        "a grain that does not divide the quad",
        "the decision grain does not tile the quad",
        || check(&|t| tier_settings(t).n, 48),
    );
}
