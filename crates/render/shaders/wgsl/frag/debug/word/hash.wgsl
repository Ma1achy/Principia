// The whole word's hash as a colour: distinct words take distinct colours, so the picture shows topological basins,
// whose boundaries are finer than the outcome's. A truncated word's kept prefix is not the reduced word, so it draws
// the hatch.
// @name hash
// @group Debug · word
// @about The whole word's hash: distinct words take distinct colours.
// @maps word hash [categorical]
// @glyph name
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let w = ctx.sample.word;
    if (!fgw_reduced_length_valid(w)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_hash_word(w);
}
