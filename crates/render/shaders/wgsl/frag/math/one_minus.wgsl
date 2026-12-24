// One minus: 1 − x.
// @name One minus
// @group Math
// @about 1 − x.
// @maps a value
// @glyph name
// @picture lines "0,1 1,0"
// @input x
fn math(ctx: Ctx) -> f32 { return 1.0 - ctx.inputs[0].x; }
