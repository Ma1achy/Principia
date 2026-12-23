// A colour with its OKLab lightness kept between two levels, in either order, its a and b unchanged. With "fade", a colour under the low
// level also loses colour in the ratio of its lightness to the level, so a dark one reads as grey, not as a strong hue.
// @name Lightness range
// @group Colour
// @about Keeps the lightness between two levels.
// @maps a colour
// @glyph name
// @picture lines "0,0.2 0.31,0.2 0.69,0.8 1,0.8"
// @mode 12
// @uniform low: f32 = 0.2 [0, 1]
// @control low slider "L min"
// @uniform high: f32 = 0.9 [0, 1]
// @control high slider "L max"
// @uniform fade: u32 = 0 [0, 1]
// @control fade toggle "Fade low colours"
fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {
    let lab = linear_to_oklab(rgb);
    let low = min(uniforms.low, uniforms.high);
    let l = clamp(lab.x, low, max(uniforms.low, uniforms.high));
    let faded = uniforms.fade != 0u && lab.x < low;
    let ab = lab.yz * select(1.0, max(lab.x, 0.0) / max(low, 1e-6), faded);
    return clamp(oklab_to_linear(vec3<f32>(l, ab)), vec3<f32>(0.0), vec3<f32>(1.0));
}
