// The live effort heatmap (render contract Part 6, "Live shape & accumulator views"): the steps each sample took in the
// interval that ends at the landing shown, on the viridis ramp over their octaves from 64 to 1024: an ordinary interval takes about
// a hundred at the default steps, a close encounter's up to eight times that. It moves over playback: an encounter's steps light its samples while it lasts and
// go dark after it. A sample that has stopped took none, the ramp's start. Where the counts are not known, the hatch.
// @name interval_steps
// @group Debug · accumulators
// @about The steps taken in the interval that ends at the playhead.
// @maps steps in the interval [log2, 64 to 1024]
// @glyph name

// The value the view shows: the steps, NaN where they are not known.
fn view_value(ctx: Ctx) -> f32 {
    return interval_steps();
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (is_absent_nan(v)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_lin(log2(max(v, 1.0)), 6.0, 10.0);
}
