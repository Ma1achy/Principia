// The quad's state as a flat colour: 0 loaded, 1 pending, 2 refinable, 3 terminal, 4 stale. A code past 4 takes its
// place in the palette's cycle, not the hatch. A quad with no value holds NaN here, which draws the hatch.
// @name s_state
// @group Debug · structure
// @about The quad's state: loaded, pending, refinable, terminal or stale.
// @maps ctx.quad.state [categorical]
// @glyph name
fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if ctx.quad.state == CTX_ABSENT_BITS {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_cat(ctx.quad.state, 5u);
}
