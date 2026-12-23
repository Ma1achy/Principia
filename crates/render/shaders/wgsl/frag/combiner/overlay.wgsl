// Overlay: the first input multiplied where it is dark and screened where it is light, by the second.
// @name Overlay
// @group Combiner
// @about Multiplies where the first input is dark and screens where it is light.
// @maps base · blend
// @glyph dropdown
// @picture text "×+"
fn combine(ctx: Ctx) -> vec3<f32> {
    let a = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return a; }
    let b = ctx.inputs[1].xyz;
    let dark = 2.0 * a * b;
    let light = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - a) * (vec3<f32>(1.0) - b);
    return select(light, dark, a < vec3<f32>(0.5));
}
