// Remap: x from one range onto another.
// @name Remap
// @group Math
// @about x from one range onto another.
// @maps a value
// @glyph name
// @picture lines "0,0.25 1,0.75"
// @input x
// @uniform in_lo: f32 = 0.0
// @control in_lo fields "In min"
// @uniform in_hi: f32 = 1.0
// @control in_hi fields "In max"
// @uniform out_lo: f32 = 0.0
// @control out_lo fields "Out min"
// @uniform out_hi: f32 = 1.0
// @control out_hi fields "Out max"
fn math(ctx: Ctx) -> f32 {
    let span = uniforms.in_hi - uniforms.in_lo;
    let width = select(1.0, span, span != 0.0);
    return (ctx.inputs[0].x - uniforms.in_lo) / width * (uniforms.out_hi - uniforms.out_lo) + uniforms.out_lo;
}
