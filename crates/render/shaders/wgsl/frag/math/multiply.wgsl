// Multiply: the product of its inputs.
// @name Multiply
// @group Math
// @about The product of the inputs.
// @maps values
// @glyph name
// @picture text "×"
fn math(ctx: Ctx) -> f32 {
    var out = 1.0;
    for (var k = 0u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = out * ctx.inputs[k].x;
    }
    return out;
}
