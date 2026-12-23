// Replace-L, Principia's default combiner (dd_colouring §3.5): the first input, linear sRGB, to OKLab; L ← L_min +
// (L_max − L_min)·b, `b` the second input's value; (a, b_ab) untouched; back to linear sRGB. A bound lightness owns L and
// the colour contributes hue and chroma only. The defaults L_min = 0, L_max = 1 make it L = b. The result is not
// clamped: the gamut clamp is the display stage's. With no second input the colour is returned as it is. The CPU mirror
// is `crates/render/src/colour/combine.rs`.
// @name Replace-L
// @group Combiner
// @about The lightness sets OKLab L from L min to L max; the colour keeps its hue and chroma.
// @maps colour · lightness
// @glyph dropdown
// @picture text "L←"
// @uniform l_min: f32 = 0.0
// @control l_min fields "L min" order 0
// @uniform l_max: f32 = 1.0
// @control l_max fields "L max" order 1

// The step in OKLab: L replaced, (a, b_ab) returned as given. L_min + (L_max − L_min)·b is evaluated as
// L_min·(1 − b) + L_max·b, the same value, exact at each end: b = 0 gives L_min, b = 1 gives L_max, and at the
// defaults it is b itself.
fn replace_l_lab(lab: vec3<f32>, b: f32) -> vec3<f32> {
    return vec3<f32>(uniforms.l_min * (1.0 - b) + uniforms.l_max * b, lab.y, lab.z);
}

fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    return oklab_to_linear(replace_l_lab(linear_to_oklab(rgb), ctx.inputs[1].x));
}
