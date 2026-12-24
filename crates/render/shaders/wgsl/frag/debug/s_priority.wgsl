// The scheduler's priority for the quad, `w_v·P_v + w_z·P_z + w_c·P_c + w_f·P_f`, on Viridis over the measured range:
// neither end is bounded. A quad with no value holds NaN here, which draws the hatch.
// @name s_priority
// @group Debug · structure
// @about The scheduler's priority for the quad.
// @maps ctx.quad.priority [lin, measured range]
// @glyph name
// @uniform RANGE_AUTO: u32 = 1 [0, 1]
// @control RANGE_AUTO toggle "Auto range"
// @uniform u_range: vec2<f32> = (0.0, 1.0)
// @control u_range hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if is_absent_nan(ctx.quad.priority) {
        return debug_invalid(ctx.frag_xy);
    }
    let auto_range = uniforms.RANGE_AUTO != 0u;
    let t = range_norm(ctx.quad.priority, uniforms.u_range.x, uniforms.u_range.y, auto_range, uniforms.u_range);
    return ramp_viridis(t);
}
