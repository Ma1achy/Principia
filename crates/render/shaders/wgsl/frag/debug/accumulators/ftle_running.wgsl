// The FTLE-running accumulator view (render contract Part 5, "Live-state & array inspection"; debug_tooling_plan §E):
// the Benettin sum over the elapsed time, `S/t` with `t = step_count · dt_macro`, a live approximation; the finalised
// read, `S_final/(step_count · dt)`, is the derived `ftle` view's (payload §5). Undefined before the first step, where
// it reads the canonical quiet NaN and draws the hatch; otherwise its literal place on the viridis ramp (R-136).
// @name ftle_running
// @group Debug · accumulators
// @about The running FTLE, the Benettin sum over the elapsed time.
// @maps running FTLE [lin]
// @glyph name

// The value the view shows: `S/(step_count · dt_macro)`, NaN at `step_count = 0`.
fn view_value(ctx: Ctx) -> f32 {
    let n = ctx.sample.t_end_step;
    return select(canonical_nan(), ctx.sample.S / (f32(n) * ctx.params.dt_macro), n > 0u);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_sentinel(view_value(ctx), ctx.frag_xy);
}
