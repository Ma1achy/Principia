// Compose colour in RGB: three values into a colour's red, green and blue.
// @name Compose colour · RGB
// @group Math
// @about Red, green and blue, three values, into a colour.
// @maps three values
// @glyph name
// @picture text "RGB"
// @input red
// @input green
// @input blue
fn compose(ctx: Ctx) -> vec3<f32> {
    return clamp(vec3<f32>(ctx.inputs[0].x, ctx.inputs[1].x, ctx.inputs[2].x), vec3<f32>(0.0), vec3<f32>(1.0));
}
