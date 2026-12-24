// Multiply, a built-in combiner: the product of its inputs in linear space, so the first keeps its own L structure. A
// value is a grey, so a colour times a lightness is `rgb·b`. The CPU mirror is `crates/render/src/colour/combine.rs`.
// @name Multiply
// @group Combiner
// @about The inputs multiplied in linear RGB: the colour keeps its own L structure.
// @maps colours and values
// @glyph dropdown
// @picture text "×"
fn combine(ctx: Ctx) -> vec3<f32> {
    var out = ctx.inputs[0].xyz;
    for (var k = 1u; k < 8u; k = k + 1u) {
        if (k >= ctx.input_count) { break; }
        out = out * ctx.inputs[k].xyz;
    }
    return out;
}
