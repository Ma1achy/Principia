// 1 where a sample's motion has an energy to show and 0 where it has none: a collision, a failed run, a sample the run
// did not measure, a q that is NaN. A Chazy energy stain masks by it, so those samples keep their class colour's own
// lightness: relit by Replace-L, a collision would leave the one collision colour every stain shares. The CPU twin is
// `render::colour::chazy::has_energy`.
// @name Has a separating motion
// @group Value
// @about 1 where the motion has an energy to show, 0 for a collision, a failed run or an unmeasured sample.
// @maps K/|U|
// @glyph name
// @input q
// @port q "Energy" accepts scalar required
fn value(ctx: Ctx) -> f32 {
    let bits = bitcast<u32>(ctx.inputs[0].x) & 0x7fffffffu;
    if (ctx.sample.state == STATE_COLLISION || bits > 0x7f800000u) { return 0.0; }
    return 1.0;
}
