// What a sample draws where no time of decision can light it: `grey` where nothing is decided, the "not yet" stipple
// where the run did not measure it. The CPU twin is `render::colour::chazy::Time`.
// @name Undecided
// @group Colour
// @about Grey where the class had not settled by the end of the run; the not measured style where the run did not measure it.
// @maps time
// @glyph name
// @input t
// @port t "Time" accepts scalar required
// #808080.
// @uniform grey: vec3<f32> = (0.21586053, 0.21586053, 0.21586053)
// @control grey colour "Not settled"
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    // A Chazy source's CHAZY_NOT_MEASURED.
    if (ctx.inputs[0].w == 1.0) { return debug_not_yet(ctx.frag_xy); }
    return uniforms.grey;
}
