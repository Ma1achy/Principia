// The diffusion-slope accumulator view (render contract Part 5, "Live-state & array inspection"; debug_tooling_plan
// §E; render contract Part 6, "Diffusion (Welford)"): `C_ty/C_tt(n)` from the Welford co-moment `C_ty` and the
// closed-form `C_tt(n) = h²·n(n²−1)/12`, computed in the fragment by the read side's own `diffusion_slope` (payload §4,
// §5), `n` the landings the sample completed and `h = Δ_sync`: the march samples `y` once a landing. Don't pass
// `t_end_step` and the tick: they differ from those by `Δ_sync/τ`, and the slope by as much. An invalid fit, `n < 2`,
// reads NaN and draws the hatch; a valid one its literal place on the viridis ramp.
// @name diffusion_slope
// @group Debug · accumulators
// @about The diffusion slope C_ty / C_tt(n) from the Welford co-moment.
// @maps diffusion slope [lin]
// @glyph name

// The value the view shows: the slope, NaN for `n < 2`.
fn view_value(ctx: Ctx) -> f32 {
    let h = ctx.params.delta_sync;
    return diffusion_slope(ctx.sample.C_ty, landings(ctx.sample.t_end_step, h, ctx.params.dt_macro), h);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_sentinel(view_value(ctx), ctx.frag_xy);
}
