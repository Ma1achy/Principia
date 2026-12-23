// Power: x to an exponent, from zero up.
// @name Power
// @group Math
// @about x to a power.
// @maps a value
// @glyph name
// @picture lines "0,0 0.1,0 0.2,0.01 0.3,0.03 0.4,0.06 0.5,0.12 0.6,0.22 0.7,0.34 0.8,0.51 0.9,0.73 1,1"
// @input x
// @uniform exponent: f32 = 2.0
// @control exponent fields "Exponent"
fn math(ctx: Ctx) -> f32 { return pow(max(ctx.inputs[0].x, 0.0), uniforms.exponent); }
