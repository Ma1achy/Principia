// The angle of a direction from the north pole, over π.
// @name Polar angle
// @group Value
// @about The angle from the north pole: 0 there, 1 at the south.
// @maps n̂
// @glyph name
// @picture lines "0.2,0.95 0.2,0.1 0.8,0.7 | 0.2,0.6 0.4,0.56 0.53,0.41"
// @mode 14
// @input n
// @port n "Direction" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return nhat_polar(n);
}
