// The substeps taken, as ⌊log₂ total_substeps⌋, 0 for a total of 1 or less, on Viridis over [0, 31], the whole range of
// the stored u32.
// @name total_substeps_log2
// @group Debug · derived
// @about The total substeps taken, as ⌊log₂⌋.
// @maps total_substeps_log2 [lin, 0 to 31]
// @glyph name

// The value the view shows: the floor of the total's base-2 logarithm.
fn view_value(ctx: Ctx) -> f32 {
    return f32(ctx.sample.total_substeps_log2);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    return dbg_lin(view_value(ctx), 0.0, 31.0);
}
