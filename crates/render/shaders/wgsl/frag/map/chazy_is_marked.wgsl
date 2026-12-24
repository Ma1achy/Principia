// 1 where `chazy_changed_mark` draws over the dimmed class: the class changed, there is no previous playhead, or the
// sample is not drawn at all, whose background no dimming may touch.
// @name Is marked
// @group Value
// @about 1 where the class changed or cannot be compared, else 0.
// @maps 0 or 1
// @glyph name
// @input changed
// @port changed "Changed" accepts categorical required
fn value(ctx: Ctx) -> f32 {
    handles_validity();
    if (ctx.sample.state == STATE_DECODE_FAILED || ctx.validity.forbidden || ctx.inputs[0].w == 1.0) { return 1.0; }
    return ctx.inputs[0].x;
}
