//! The navigation stop past an edge: the view's centre may cross onto an unfold sheet and stops at a clamped or
//! saturated area.
//!
//! The kernel's generic rule ([`kernel::chart::nav::nav_stop`]) runs unchanged; this module only builds the view it
//! asks for. A centre whose pixel resolves to a clamped, saturated or blank area has no view (the stop names `Φ`), a
//! centre on an unfold sheet or a repeat is a system and passes, and `validate` reads the point the kinds resolved to,
//! the sheet-2 point's fold, so a pan across the fold lands on sheet 2 with `validate` passing.
//!
//! Don't skip the edge check on a centre inside `[0,1]²`: such a pixel resolves to itself and always passes, so the
//! one rule needs no second path.

use super::{Count, Resolved};
use kernel::chart::nav::View as NavView;
use kernel::chart::Chart;

/// Whether a centre that resolved to `r` may be a view's centre.
pub fn centre_allowed(r: &Resolved) -> bool {
    matches!(r.count, Count::System | Count::Repeat)
}

/// The view of `chart` whose centre is `centre` after its edges: `resolve` gives the resolved pixel. `None` where
/// the centre is a clamped, saturated or blank area.
pub fn edge_view<C: Chart>(
    chart: C,
    centre: [f64; 2],
    resolve: impl Fn([f64; 2]) -> Resolved,
) -> Option<NavView<C>> {
    let r = resolve(centre);
    centre_allowed(&r).then_some(NavView {
        chart,
        centre: r.at,
    })
}
