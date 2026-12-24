// Replace-L, Principia's default combiner (dd_colouring §3.5): the first input, linear sRGB, to OKLab; L ← L_min +
// (L_max − L_min)·b, `b` the second input's value; (a, b_ab) untouched; back to linear sRGB. A bound lightness owns L and
// the colour contributes hue and chroma only. The defaults L_min = 0, L_max = 1 make it L = b. The result is not
// clamped: the gamut clamp is the display stage's. Keep in gamut, off by default, brings a colour that is out of gamut to
// the gamut's edge at its own L and hue. With no second input the colour is returned as it is. The CPU mirror is
// `crates/render/src/colour/combine.rs`.
// @name Replace-L
// @group Combiner
// @about The lightness sets OKLab L from L min to L max; the colour keeps its hue and chroma.
// @maps colour · lightness
// @glyph dropdown
// @picture text "L←"
// @uniform l_min: f32 = 0.0 [0.0, 1.0]
// @control l_min fields "L min" order 0
// @uniform l_max: f32 = 1.0 [0.0, 1.0]
// @control l_max fields "L max" order 1
// @uniform keep_in_gamut: u32 = 0 [0, 1]
// @control keep_in_gamut toggle "Keep in gamut" order 2

// The step in OKLab: L replaced, (a, b_ab) returned as given. L_min + (L_max − L_min)·b is evaluated as
// L_min·(1 − b) + L_max·b, the same value, exact at each end: b = 0 gives L_min, b = 1 gives L_max, and at the
// defaults it is b itself. Both limits are held to [0, 1]: past black or white no colour is in gamut.
fn replace_l_lab(lab: vec3<f32>, b: f32) -> vec3<f32> {
    let l_min = clamp(uniforms.l_min, 0.0, 1.0);
    let l_max = clamp(uniforms.l_max, 0.0, 1.0);
    return vec3<f32>(l_min * (1.0 - b) + l_max * b, lab.y, lab.z);
}

// How far past 0 or 1 rounding can put a channel of a colour in gamut. Don't make it 0: towards pure blue the gamut dips
// inward, so blue, rounded to just out, would be cut back to before the dip, a fifth of its chroma lost. Don't allow it in
// the search for the edge: near black a channel of 1e-6 is a large share of the colour.
const GAMUT_ROUNDING: f32 = 1e-6;

// Linear sRGB: a colour in gamut as `oklab_to_linear` gives it, bit for bit; one that is out with its chroma halved down
// on to the gamut's edge. Don't clamp the channels instead: that moves L and the hue. Don't scale by a function of L
// alone: that dulls the colours in gamut too.
fn kept_in_gamut(lab: vec3<f32>) -> vec3<f32> {
    let rgb = oklab_to_linear(lab);
    if (in_gamut(rgb, GAMUT_ROUNDING)) { return rgb; }
    var inside = 0.0;
    var outside = 1.0;
    for (var i = 0u; i < 20u; i++) {
        let mid = 0.5 * (inside + outside);
        if (in_gamut(oklab_to_linear(vec3<f32>(lab.x, mid * lab.y, mid * lab.z)), 0.0)) {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    return oklab_to_linear(vec3<f32>(lab.x, inside * lab.y, inside * lab.z));
}

fn in_gamut(rgb: vec3<f32>, room: f32) -> bool {
    return all(rgb >= vec3<f32>(-room)) && all(rgb <= vec3<f32>(1.0 + room));
}

fn combine(ctx: Ctx) -> vec3<f32> {
    let rgb = ctx.inputs[0].xyz;
    if (ctx.input_count < 2u) { return rgb; }
    let lab = replace_l_lab(linear_to_oklab(rgb), ctx.inputs[1].x);
    if (uniforms.keep_in_gamut != 0u) { return kept_in_gamut(lab); }
    return oklab_to_linear(lab);
}
