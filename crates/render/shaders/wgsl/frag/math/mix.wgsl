// Mix: a·(1 − t) + b·t.
// @name Mix
// @group Math
// @about a·(1 − t) + b·t.
// @maps values
// @glyph name
// @picture text "lerp"
// @input a
// @input b
// @input t
fn math(ctx: Ctx) -> f32 { return mix(ctx.inputs[0].x, ctx.inputs[1].x, ctx.inputs[2].x); }
