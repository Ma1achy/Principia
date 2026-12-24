// The word's symbol at slot `u_k` as a flat colour: a = 0, A = 1, b = 2, B = 3. A slot past the word's end, or a word
// that is truncated, has none and draws the hatch.
// @name symbol_at_k
// @group Debug · word
// @about The word's symbol at slot k, a = 0, A = 1, b = 2, B = 3.
// @maps symbol at slot k [categorical]
// @glyph name
// @uniform u_k: u32 = 0 [0, 75]
// @control u_k stepper "Slot k"

// The value the view shows: the symbol's code, NaN where there is none or the word is truncated.
fn view_value(ctx: Ctx) -> f32 {
    let w = ctx.sample.word;
    let s = fgw_symbol(w, uniforms.u_k);
    return select(canonical_nan(), f32(s), fgw_reduced_length_valid(w) && s != FGW_NO_SYMBOL);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let w = ctx.sample.word;
    let s = fgw_symbol(w, uniforms.u_k);
    if (!fgw_reduced_length_valid(w) || s == FGW_NO_SYMBOL) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_cat(s, 4u);
}
