// Chroma × lightness: the first input's OKLab chroma scaled by the second input's value; lightness and hue kept.
// @name Chroma × lightness
// @group Combiner
// @about The value scales the colour's OKLab chroma; lightness and hue stay.
// @maps colour · value
// @glyph dropdown
// @picture text "C×"
fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    let lab = linear_to_oklab(rgb);
    return oklab_to_linear(vec3<f32>(lab.x, lab.y * ctx.inputs[1].x, lab.z * ctx.inputs[1].x));
}
