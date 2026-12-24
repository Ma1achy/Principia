// Mask: the first input where the third input's value reaches the threshold, else the second.
// @name Mask
// @group Combiner
// @about The first input where the mask reaches the threshold, else the second.
// @maps where · else · mask
// @glyph dropdown
// @picture text "◐"
// @uniform threshold: f32 = 0.5 [0.0, 1.0]
// @control threshold slider "Threshold"
fn combine(ctx: Ctx) -> vec3<f32> {
    if (ctx.input_count < 3u) { return ctx.inputs[0].xyz; }
    return select(ctx.inputs[1].xyz, ctx.inputs[0].xyz, ctx.inputs[2].x >= uniforms.threshold);
}
