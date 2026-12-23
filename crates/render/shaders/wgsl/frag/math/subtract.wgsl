// Subtract: the first input less the second.
// @name Subtract
// @group Math
// @about The first input less the second.
// @maps values
// @glyph name
// @picture text "−"
// @input a
// @input b
fn math(ctx: Ctx) -> f32 { return ctx.inputs[0].x - ctx.inputs[1].x; }
