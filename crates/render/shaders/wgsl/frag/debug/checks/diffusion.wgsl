// The diffusion cross-check (render contract Part 6, "Cross-check views"): the read side's slope against `C_ty`, and
// `C_ty` against the largest any fit can reach. Green where both hold, red where either fails; the hatch before the
// second landing, and for a non-finite accumulator.
// - The read side's slope is the slope computed here from `C_ty`, over `C_tt = h²·Σ(i − (n + 1)/2)²` in its other closed
//   form, `h²·(n³ − n)/12`, `n` the sample's own landings and `h = Δ_sync`, to `DIFFUSION_TOL`.
// - `y`, a squared chord of the unit sphere, is in `[0, 4]`, so `Σ(y − ȳ)² ≤ n·ȳ·(4 − ȳ)` and, by Cauchy–Schwarz,
//   `|C_ty| ≤ √(C_tt·n·ȳ·(4 − ȳ))`. It is met to `4nε`, the f32 running sum's rounding.
//
// Green does not certify the accumulators. The slope is recomputed from the same `C_ty`, so it checks the read alone, and
// the bound catches only a co-moment too large for any `y` in `[0, 4]` of that mean: a deviation from the wrong mean, a
// landing skipped or a landing count one out stays inside it. `validation::cross_checks` checks the accumulators,
// against the marched states.
// @name diffusion
// @group Debug · checks
// @about Whether the diffusion slope is its co-moment's, and the co-moment is one a fit can reach.
// @maps C_ty, mean_y against the slope [flag]
// @glyph name

// 16 f32 ε: the two forms round nine times between them, two of those divisions, which WGSL allows 2.5 ulp.
const DIFFUSION_TOL: f32 = 1.9073486e-6;
const DIFFUSION_EPS: f32 = 1.1920929e-7;

// The value the view shows: 1 agrees, 0 disagrees, NaN where there is no fit.
fn view_value(ctx: Ctx) -> f32 {
    let c_ty = ctx.sample.C_ty;
    let mean = ctx.sample.mean_y;
    let n = landings(ctx.sample.t_end_step, ctx.params.delta_sync, ctx.params.dt_macro);
    if (n < 2u || dbg_drift_non_finite(c_ty) || dbg_drift_non_finite(mean)) {
        return canonical_nan();
    }
    let m = f32(n);
    let h = ctx.params.delta_sync;
    let c_tt = h * h * (m * m * m - m) / 12.0;
    let slope = c_ty / c_tt;
    if (dbg_drift_non_finite(ctx.sample.diffusion)) {
        return 0.0;
    }
    let slopes = abs(ctx.sample.diffusion - slope) <= DIFFUSION_TOL * abs(slope);
    let rounding = 4.0 * m * DIFFUSION_EPS;
    let spread = m * mean * (4.0 - mean);
    let inside = mean >= 0.0 && mean <= 4.0 * (1.0 + rounding);
    let bounded = abs(c_ty) <= sqrt(c_tt) * (sqrt(max(spread, 0.0)) * (1.0 + rounding) + 4.0 * m * rounding);
    return select(0.0, 1.0, slopes && inside && bounded);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (is_absent_nan(v)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_flag(v == 1.0);
}
