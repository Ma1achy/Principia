// The levels between the quad and the ancestor drawn in its place, 0 where its own is drawn, on Viridis. The value has
// no upper bound, so by default (`RANGE_AUTO` 1) the ramp spans the measured range `u_range`; at 0 its low end is fixed
// at 0. A quad with no value holds NaN here, which draws the hatch.
// @name s_ancestor_gap
// @group Debug · structure
// @about The levels between the quad and the ancestor drawn in its place, 0 for its own payload.
// @maps ctx.quad.ancestor_gap [lin, measured range]
// @glyph name
// @uniform RANGE_AUTO: u32 = 1 [0, 1]
// @control RANGE_AUTO toggle "Auto range"
// @uniform u_range: vec2<f32> = (0.0, 1.0)
// @control u_range hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if ctx.quad.ancestor_gap == CTX_ABSENT_BITS {
        return debug_invalid(ctx.frag_xy);
    }
    let auto_range = uniforms.RANGE_AUTO != 0u;
    let t = range_norm(f32(ctx.quad.ancestor_gap), 0.0, uniforms.u_range.y, auto_range, uniforms.u_range);
    return ramp_viridis(t);
}
