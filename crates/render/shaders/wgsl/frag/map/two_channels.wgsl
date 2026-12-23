// Two components into two colour channels, each stretched over its own range onto [0, 1], the third held at 0.16. The
// channels are encoded sRGB, so equal steps of a component look about equal.
// @name Channels
// @group Colour
// @about Two components into red and green, red and blue, or blue and green.
// @maps a vector's x and y
// @glyph name
// @picture gradient "#de2d2d #e6dc3c #2ebc4e"
// @mode 8
// @input v
// @port v "Vector" accepts vector | position required
// @uniform pair: u32 = 0 [0, 2]
// @control pair choice("red, green", "red, blue", "blue, green") "Channels"
// The plan is unclear here; chose typed ends, because the window measures a range for one number, not one per component.
// @uniform low: vec2<f32> = (0.0, 0.0)
// @control low fields "Low" in "Range"
// @uniform high: vec2<f32> = (1.0, 1.0)
// @control high fields "High" in "Range"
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
    let t = remap_measured(v, uniforms.low, uniforms.high);
    var c = vec3<f32>(t.x, t.y, 0.16);
    if (uniforms.pair == 1u) { c = vec3<f32>(t.x, 0.16, t.y); }
    if (uniforms.pair == 2u) { c = vec3<f32>(0.16, t.y, t.x); }
    return srgb_to_linear(c);
}
