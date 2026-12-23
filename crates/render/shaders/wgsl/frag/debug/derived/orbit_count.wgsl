// The completed revolutions, ⌊|θ̃|/2π⌋ of the running phase `theta`, at its literal place on Viridis.
// @name orbit_count
// @group Debug · derived
// @about The completed revolutions of the running phase.
// @maps orbit_count [lin]
// @glyph name

// The value the view shows: the completed revolutions.
fn view_value(ctx: Ctx) -> f32 {
    return f32(orbit_count(ctx.sample.theta));
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_sentinel(view_value(ctx), ctx.frag_xy);
}
