// A plane vector's direction as a number: its angle from +x, -π to π, onto [0, 1]. The zero vector, which has no
// direction, reads as +x does, 0.5.
// @name Angle as value
// @group Value
// @about The direction, 0 to 1.
// @maps a vector's x and y
// @glyph name
// @picture lines "0.9,0.1 0.2,0.1 0.7,0.9"
// @mode 9
// @input v
// @port v "Vector" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let v = ctx.inputs[0].xy;
    if (!is_finite(v.x) || !is_finite(v.y)) { note_non_finite(); return canonical_nan(); }
    // atan2(0, 0) is anything a backend likes.
    if (v.x == 0.0 && v.y == 0.0) { return 0.5; }
    return clamp((atan2(v.y, v.x) + 3.1415927) / 6.2831855, 0.0, 1.0);
}
