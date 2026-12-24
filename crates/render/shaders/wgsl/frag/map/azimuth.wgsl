// The azimuth of a direction, in turns from +x.
// @name Azimuth
// @group Value
// @about The angle around the equator, from +x: 0 to 1 is one turn.
// @maps n̂
// @glyph name
// @picture gradient "#101010 #e6e6e6 #101010 #e6e6e6"
// @mode 15
// @input n
// @port n "Direction" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return nhat_azimuth(n);
}
