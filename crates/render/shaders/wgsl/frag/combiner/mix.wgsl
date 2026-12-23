// Mix: the inputs blended in linear RGB; with two, the first at (1 − weight) and the second at weight, with more their
// mean.
// @name Mix
// @group Combiner
// @about Blends the inputs in linear RGB, by the weight with two.
// @maps colours and values
// @glyph dropdown
// @picture text "lerp"
// @uniform weight: f32 = 0.5 [0.0, 1.0]
// @control weight slider "Weight"
fn combine(ctx: Ctx) -> vec3<f32> {
    if (ctx.input_count < 2u) { return ctx.inputs[0].xyz; }
    if (ctx.input_count == 2u) { return mix(ctx.inputs[0].xyz, ctx.inputs[1].xyz, uniforms.weight); }
    var sum = vec3<f32>(0.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        sum = sum + ctx.inputs[k].xyz;
    }
    return sum / f32(ctx.input_count);
}
