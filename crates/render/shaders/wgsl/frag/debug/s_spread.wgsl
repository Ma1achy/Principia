// The quad's ensemble spread on Viridis: the larger of the shape's and the event's, each in [0, 1]. The ramp spans [0,
// 1], or the measured range with `RANGE_AUTO` 1. With no ensemble (`has_ensemble()` false) it draws the hatch, whatever
// the quad holds. A quad with no value holds NaN here, which draws the hatch.
// @name s_spread
// @group Debug · structure
// @about The quad's ensemble spread, present when the view holds an ensemble.
// @maps ctx.quad.spread [lin, 0 to 1]
// @glyph name
// @uniform RANGE_AUTO: u32 = 0 [0, 1]
// @control RANGE_AUTO toggle "Auto range"
// @uniform u_range: vec2<f32> = (0.0, 1.0)
// @control u_range hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if !has_ensemble() || is_absent_nan(ctx.quad.spread) {
        return debug_invalid(ctx.frag_xy);
    }
    let auto_range = uniforms.RANGE_AUTO != 0u;
    let t = range_norm(ctx.quad.spread, 0.0, 1.0, auto_range, uniforms.u_range);
    return ramp_viridis(t);
}
