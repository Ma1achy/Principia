// Add: the sum of its inputs.
// @name Add
// @group Math
// @about The sum of the inputs.
// @maps values
// @glyph name
// @picture text "+"
fn math(ctx: Ctx) -> f32 {
    var out = 0.0;
    for (var k = 0u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = out + ctx.inputs[k].x;
    }
    return out;
}
