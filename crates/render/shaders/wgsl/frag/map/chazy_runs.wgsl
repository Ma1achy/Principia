// 1 where a sample has a motion to follow in time, which the time stains mask by: 0 for a collision, a failure, a failed
// decode and a class the run did not measure, which keep what their class stain draws.
// @name Has a motion
// @group Value
// @about 1 for a sample whose class is a motion, 0 for a collision, a failed run or an unmeasured class.
// @maps final motion class
// @glyph name
// @input class
// @port class "Class" accepts categorical required
fn value(ctx: Ctx) -> f32 {
    handles_validity();
    if (ctx.validity.forbidden || !(ctx.sample.state == STATE_ESCAPE || ctx.sample.state == STATE_BOUNDED
        || ctx.sample.state == STATE_RUNNING)) { return 0.0; }
    // The classes of motion are 0 to 6, 7 is the collision, and an unmeasured class is a NaN, tested by its bits because
    // a compiler may assume a comparison never meets one.
    let bits = bitcast<u32>(ctx.inputs[0].x) & 0x7fffffffu;
    if (bits > 0x7f800000u || ctx.inputs[0].x > 6.5) { return 0.0; }
    return 1.0;
}
