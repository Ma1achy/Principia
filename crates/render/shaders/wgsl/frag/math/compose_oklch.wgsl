// Compose colour in OKLCh: three values into a colour, lightness, chroma and hue (the hue a fraction of a turn).
// @name Compose colour · OKLCh
// @group Math
// @about Lightness, chroma and hue, three values, into a colour.
// @maps three values
// @glyph name
// @picture text "LCh"
// @input lightness
// @input chroma
// @input hue
fn compose(ctx: Ctx) -> vec3<f32> {
    let h = ctx.inputs[2].x * 6.283185307179586;
    return oklab_to_linear(vec3<f32>(ctx.inputs[0].x, ctx.inputs[1].x * cos(h), ctx.inputs[1].x * sin(h)));
}
