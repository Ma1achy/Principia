// Minimum: the smallest of its inputs.
// @name Minimum
// @group Math
// @about The smallest of the inputs.
// @maps values
// @glyph name
// @picture text "min"
fn math(ctx: Ctx) -> f32 {
    var out = ctx.inputs[0].x;
    for (var k = 1u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = min(out, ctx.inputs[k].x);
    }
    return out;
}
