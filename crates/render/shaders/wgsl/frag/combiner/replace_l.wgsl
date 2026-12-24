// Replace-L, Principia's default combiner (dd_colouring §3.5): the first input, linear sRGB, to OKLab; L ← L_min +
// (L_max − L_min)·b, `b` the second input's value; (a, b_ab) untouched; back to linear sRGB. A bound lightness owns L and
// the colour contributes hue and chroma only. The defaults L_min = 0, L_max = 1 make it L = b. The result is not
// clamped: the gamut clamp is the display stage's. Keep in gamut, off by default, also scales (a, b_ab) down, so every
// colour stays in gamut at its L. With no second input the colour is returned as it is. The CPU mirror is
// `crates/render/src/colour/combine.rs`.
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
// @uniform keep_in_gamut: u32 = 0 [0, 1]
// @control keep_in_gamut toggle "Keep in gamut" order 2

// The step in OKLab: L replaced, (a, b_ab) returned as given. L_min + (L_max − L_min)·b is evaluated as
// L_min·(1 − b) + L_max·b, the same value, exact at each end: b = 0 gives L_min, b = 1 gives L_max, and at the
// defaults it is b itself.
fn replace_l_lab(lab: vec3<f32>, b: f32) -> vec3<f32> {
    return vec3<f32>(uniforms.l_min * (1.0 - b) + uniforms.l_max * b, lab.y, lab.z);
}

// Linear sRGB with the chroma scaled by min(1, L/0.75, (1 − L)/0.35), 0 where L is outside [0, 1]; a colour still out of
// gamut, as Viridis's yellow is at L = 0.5, then has its chroma halved down on to the gamut's edge. Don't clamp the
// channels instead: that moves L and the hue.
fn kept_in_gamut(lab: vec3<f32>) -> vec3<f32> {
    let k = clamp(min(lab.x / 0.75, (1.0 - lab.x) / 0.35), 0.0, 1.0);
    let scaled = vec3<f32>(lab.x, k * lab.y, k * lab.z);
    let rgb = oklab_to_linear(scaled);
    if (in_gamut(rgb)) { return rgb; }
    var inside = 0.0;
    var outside = 1.0;
    for (var i = 0u; i < 20u; i++) {
        let mid = 0.5 * (inside + outside);
        if (in_gamut(oklab_to_linear(vec3<f32>(scaled.x, mid * scaled.y, mid * scaled.z)))) {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    return oklab_to_linear(vec3<f32>(scaled.x, inside * scaled.y, inside * scaled.z));
}

fn in_gamut(rgb: vec3<f32>) -> bool {
    return all(rgb >= vec3<f32>(0.0)) && all(rgb <= vec3<f32>(1.0));
}

fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    let lab = replace_l_lab(linear_to_oklab(rgb), ctx.inputs[1].x);
    if (uniforms.keep_in_gamut != 0u) { return kept_in_gamut(lab); }
    return oklab_to_linear(lab);
}
