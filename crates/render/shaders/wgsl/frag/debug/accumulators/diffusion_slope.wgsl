// The diffusion slope `C_ty/C_tt(n)`: the Welford co-moment `C_ty` over the closed form `C_tt(n) = h²·n(n²−1)/12`, `n`
// the sample's `t_end_step`. A fit of fewer than two steps is NaN and draws the hatch; a valid one takes its literal
// place on Viridis.
// @name diffusion_slope
// @group Debug · accumulators
// @about The diffusion slope C_ty / C_tt(n) from the Welford co-moment.
// @maps diffusion slope [lin]
// @glyph name

// The value the view shows: the slope, NaN for `n < 2`.
fn view_value(ctx: Ctx) -> f32 {
    return diffusion_slope(ctx.sample.C_ty, ctx.sample.t_end_step, ctx.params.dt_macro);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_sentinel(view_value(ctx), ctx.frag_xy);
}
