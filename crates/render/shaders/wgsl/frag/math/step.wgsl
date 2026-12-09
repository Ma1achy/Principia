// Step: 0 below the edge, 1 at or above it.
// @name Step
// @group Math
// @about 0 below the edge, 1 above.
// @maps a value
// @glyph name
// @input x
// @uniform edge: f32 = 0.5
// @control edge fields "Edge"
fn math(ctx: Ctx) -> f32 { return step(uniforms.edge, ctx.inputs[0].x); }
