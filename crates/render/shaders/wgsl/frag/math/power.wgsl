// Power: x to an exponent, from zero up.
// @name Power
// @group Math
// @about x to a power.
// @maps a value
// @glyph name
// @input x
// @uniform exponent: f32 = 2.0
// @control exponent fields "Exponent"
fn math(ctx: Ctx) -> f32 { return pow(max(ctx.inputs[0].x, 0.0), uniforms.exponent); }
