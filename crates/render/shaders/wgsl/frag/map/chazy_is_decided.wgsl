// 1 where a sample's class was decided at a time, which a "when it was decided" stain masks its lit colour by.
// @name Has a time of decision
// @group Value
// @about 1 where the class settled at a time the run measured, else 0.
// @maps time
// @glyph name
// @input t
// @port t "Time" accepts scalar required
fn value(ctx: Ctx) -> f32 {
    handles_validity();
    // A collision, a failure and a failed decode keep what their class stain draws.
    if (ctx.validity.forbidden || !(ctx.sample.state == STATE_ESCAPE || ctx.sample.state == STATE_BOUNDED
        || ctx.sample.state == STATE_RUNNING)) { return 0.0; }
    return select(1.0, 0.0, (bitcast<u32>(ctx.inputs[0].x) & 0x7f800000u) == 0x7f800000u);
}
