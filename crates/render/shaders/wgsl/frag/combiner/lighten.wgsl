// Lighten: the largest of the inputs, channel by channel.
// @name Lighten
// @group Combiner
// @about The largest of the inputs in each channel.
// @maps colours and values
// @glyph dropdown
// @picture text "▲"
fn combine(ctx: Ctx) -> vec3<f32> {
    var out = ctx.inputs[0].xyz;
    for (var k = 1u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = max(out, ctx.inputs[k].xyz);
    }
    return out;
}
