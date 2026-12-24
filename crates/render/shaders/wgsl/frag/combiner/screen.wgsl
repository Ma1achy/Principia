// Screen: one minus the product of one minus each input.
// @name Screen
// @group Combiner
// @about Lightens: one minus the product of one minus each input.
// @maps colours and values
// @glyph dropdown
// @picture text "1−×"
fn combine(ctx: Ctx) -> vec3<f32> {
    var rest = vec3<f32>(1.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        rest = rest * (vec3<f32>(1.0) - ctx.inputs[k].xyz);
    }
    return vec3<f32>(1.0) - rest;
}
