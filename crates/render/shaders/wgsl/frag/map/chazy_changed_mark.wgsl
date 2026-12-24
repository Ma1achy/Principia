// The mark on a sample whose class just changed: `mark`, or the "not yet" stipple where there is no previous playhead
// to compare. The CPU twin is `render::colour::chazy::Time`.
// @name Just changed
// @group Colour
// @about White where the class changed; the not measured style before a second playhead.
// @maps 0 or 1
// @glyph name
// @input changed
// @port changed "Changed" accepts categorical required
// @uniform mark: vec3<f32> = (1.0, 1.0, 1.0)
// @control mark colour "Changed"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if (ctx.sample.state == STATE_DECODE_FAILED || ctx.validity.forbidden) { return canvas_background(); }
    // A Chazy source's CHAZY_NOT_MEASURED.
    if (ctx.inputs[0].w == 1.0) { return debug_not_yet(ctx.frag_xy); }
    return uniforms.mark;
}
