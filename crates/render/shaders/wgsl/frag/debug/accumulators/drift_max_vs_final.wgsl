// The current drift's magnitude over its running maximum, `|H(r, p) − E_0| / dE_max` (`u_quantity` 0) or `|L_z(r, p) −
// Lz_0| / dLz_max` (1), on Viridis over [0, 1]. Near 1 the drift is secular, still at its maximum; near 0 it was a
// spike that recovered. Before any drift the maximum is 0, the ratio undefined, and the hatch is drawn.
// @name drift_max_vs_final
// @group Debug · accumulators
// @about The current drift over its running maximum: near 1 secular, near 0 a recovered spike.
// @maps current drift / maximum drift [lin, 0 to 1]
// @glyph name
// @uniform u_quantity: u32 = 0 [0, 1]
// @control u_quantity choice("energy", "L_z") "Quantity"

// The value the view shows: the ratio, NaN where the maximum is not positive.
fn view_value(ctx: Ctx) -> f32 {
    let energy = uniforms.u_quantity == 0u;
    let last = abs(select(ctx.sample.Lz_drift, ctx.sample.energy_drift, energy));
    let top = select(ctx.sample.dLz_max, ctx.sample.dE_max, energy);
    return select(canonical_nan(), last / top, top > 0.0);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (is_absent_nan(v)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_lin(v, 0.0, 1.0);
}
