// Modulate-L: the first input's OKLab L scaled by the second input's value; hue and chroma kept.
// @name Modulate-L
// @group Combiner
// @about The lightness scales the colour's own OKLab L; hue and chroma stay.
// @maps colour · lightness
// @glyph dropdown
// @picture text "L×"
fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    let lab = linear_to_oklab(rgb);
    return oklab_to_linear(vec3<f32>(lab.x * ctx.inputs[1].x, lab.y, lab.z));
}
