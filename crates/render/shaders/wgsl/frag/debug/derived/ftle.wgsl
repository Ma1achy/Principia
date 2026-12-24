// The finalised FTLE, `S_final/(step_count · dt)` with the last partial renormalisation interval closed, `S_final = S +
// ln(δ/δ₀)`; never the plain `S/t`. It is NaN where `ftle_valid` is false, which draws the hatch; a valid value takes
// its literal place on Viridis.
// @name ftle
// @group Debug · derived
// @about The finalised finite-time Lyapunov exponent.
// @maps ftle [lin]
// @glyph name

// The value the view shows: the finalised FTLE.
fn view_value(ctx: Ctx) -> f32 {
    return ctx.sample.ftle;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_sentinel(view_value(ctx), ctx.frag_xy);
}
