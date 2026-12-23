// Clamp: x held between a minimum and a maximum.
// @name Clamp
// @group Math
// @about x held between min and max.
// @maps a value
// @glyph name
// @picture lines "0,0.2 0.31,0.2 0.69,0.8 1,0.8"
// @input x
// @uniform lo: f32 = 0.0
// @control lo fields "Min"
// @uniform hi: f32 = 1.0
// @control hi fields "Max"
fn math(ctx: Ctx) -> f32 { return clamp(ctx.inputs[0].x, uniforms.lo, uniforms.hi); }
