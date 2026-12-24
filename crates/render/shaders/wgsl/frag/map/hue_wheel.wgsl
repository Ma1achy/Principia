// A plane vector's direction as a hue, its length up to 1 as the chroma, at one lightness: OKLCh.
// @name Hue wheel
// @group Colour
// @about Direction as hue, length as chroma.
// @maps a vector's x and y
// @glyph name
// @picture gradient "#ed86a7 #ee8f63 #cba63a #86bd67 #1dc5ae #2ebbe8 #8ba6fd #ca91e3 #ed86a7"
// @mode 6
// @input v
// @port v "Vector" accepts vector | position required
// @uniform chroma: f32 = 0.13 [0, 0.3]
// @control chroma slider "Chroma"
// @uniform lightness_at: f32 = 0.74 [0, 1]
// @control lightness_at slider "Lightness"
// @uniform INVALID_OVERRIDE: u32 = 0 [0, 1]
// @uniform INVALID_COLOUR: vec3<f32> = (1.0, 0.0, 1.0)
// @control INVALID_OVERRIDE toggle "Override the invalid colour" in "Invalid"
// @control INVALID_COLOUR colour "Invalid colour" in "Invalid"
fn colour(ctx: Ctx) -> vec3<f32> {
    let v = ctx.inputs[0].xy;
    if (!is_finite(v.x) || !is_finite(v.y)) {
        note_non_finite();
        return invalid_colour(uniforms.INVALID_OVERRIDE != 0u, uniforms.INVALID_COLOUR);
    }
    let r = length(v);
    if (r == 0.0) { return ramp_grey(uniforms.lightness_at); }
    // The hue's cos and sin are the direction itself: an angle taken and undone would only lose bits.
    let ab = v / r * (uniforms.chroma * min(r, 1.0));
    return clamp(oklab_to_linear(vec3<f32>(uniforms.lightness_at, ab)), vec3<f32>(0.0), vec3<f32>(1.0));
}
