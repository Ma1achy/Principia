// A number: a value that is the same at every pixel.
// @name Number
// @group Constant
// @about A value that is the same everywhere.
// @maps nothing
// @glyph name
// @picture text "0.5"
// @uniform value: f32 = 0.5
// @control value fields "Value"
fn number(ctx: Ctx) -> f32 { return uniforms.value; }
