// Add: the inputs summed in linear RGB, held at 1.
// @name Add
// @group Combiner
// @about The inputs summed in linear RGB, at most 1.
// @maps colours and values
// @glyph dropdown
// @picture text "+"
fn combine(ctx: Ctx) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        sum = sum + ctx.inputs[k].xyz;
    }
    return min(sum, vec3<f32>(1.0));
}
