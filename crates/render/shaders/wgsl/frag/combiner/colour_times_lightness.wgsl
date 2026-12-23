// Colour × lightness: the first input, darkened by the value of every other input.
// @name Colour × lightness
// @group Combiner
// @about The first input times the lightness of each of the others, in linear RGB.
// @maps colour · lightness…
// @glyph dropdown
// @picture text "c·L"
fn combine(ctx: Ctx) -> vec3<f32> {
    var out = ctx.inputs[0].xyz;
    for (var k = 1u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = out * ctx.inputs[k].x;
    }
    return out;
}
