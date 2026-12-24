// The quad's coherence on Viridis; complexity is 1 − coherence. The ramp spans [0, 1], or the measured range with
// `RANGE_AUTO` 1. A quad with no value holds NaN here, which draws the hatch.
// @name s_coherence
// @group Debug · structure
// @about The quad's coherence; complexity is 1 − coherence.
// @maps ctx.quad.coherence [lin, 0 to 1]
// @glyph name
// @uniform RANGE_AUTO: u32 = 0 [0, 1]
// @control RANGE_AUTO toggle "Auto range"
// @uniform u_range: vec2<f32> = (0.0, 1.0)
// @control u_range hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if is_absent_nan(ctx.quad.coherence) {
        return debug_invalid(ctx.frag_xy);
    }
    let auto_range = uniforms.RANGE_AUTO != 0u;
    let t = range_norm(ctx.quad.coherence, 0.0, 1.0, auto_range, uniforms.u_range);
    return ramp_viridis(t);
}
