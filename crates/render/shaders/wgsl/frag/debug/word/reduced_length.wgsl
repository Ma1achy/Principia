// The net reduced branch-cut crossings on Viridis over [0, 76] (`FGW_CAPACITY`). Where the word is truncated the length
// is not known, so the hatch is drawn, never 127, the code stored for it.
// @name reduced_length
// @group Debug · word
// @about The net reduced branch-cut crossings.
// @maps fgw_reduced_length [lin, 0 to 76]
// @glyph name

// The value the view shows: the reduced length, NaN where it is invalid.
fn view_value(ctx: Ctx) -> f32 {
    let w = ctx.sample.word;
    return select(canonical_nan(), f32(fgw_reduced_length(w)), fgw_reduced_length_valid(w));
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let w = ctx.sample.word;
    if (!fgw_reduced_length_valid(w)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_lin(f32(fgw_reduced_length(w)), 0.0, f32(FGW_CAPACITY));
}
