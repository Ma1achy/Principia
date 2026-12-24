// The height of a direction, n_z, from the south pole to the north.
// @name Height
// @group Value
// @about How far north the direction is: 0 at the south pole, 1 at the north.
// @maps n̂
// @glyph name
// @picture gradient "#101010 #e6e6e6"
// @mode 11
// @input n
// @port n "Direction" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return nhat_height(n);
}
