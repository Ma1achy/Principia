// The quad's outcome impurity, 1 − its largest class fraction, on Magma. The ramp spans [0, 1], or the measured range
// with `RANGE_AUTO` 1. A quad with no value holds NaN here, which draws the hatch.
// @name s_impurity
// @group Debug · structure
// @about The quad's outcome impurity, 1 − its largest class fraction.
// @maps ctx.quad.impurity [lin, 0 to 1]
// @glyph name
// @uniform RANGE_AUTO: u32 = 0 [0, 1]
// @control RANGE_AUTO toggle "Auto range"
// @uniform u_range: vec2<f32> = (0.0, 1.0)
// @control u_range hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if is_absent_nan(ctx.quad.impurity) {
        return debug_invalid(ctx.frag_xy);
    }
    let auto_range = uniforms.RANGE_AUTO != 0u;
    let t = range_norm(ctx.quad.impurity, 0.0, 1.0, auto_range, uniforms.u_range);
    return ramp_magma(t);
}
