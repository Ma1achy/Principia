// A plane vector's length as a number, 1 at the full length and past it.
// @name Length as value
// @group Value
// @about The magnitude, clipped at 1.
// @maps a vector's x and y
// @glyph name
// @picture lines "0.1,0.5 0.9,0.5 | 0.1,0.2 0.1,0.8 | 0.9,0.2 0.9,0.8"
// @mode 10
// @input v
// @port v "Vector" accepts vector | position required
// @uniform full: f32 = 1.0 [0.001, 1000]
// @control full log_slider "Full length"
fn value(ctx: Ctx) -> f32 {
    let v = ctx.inputs[0].xy;
    if (!is_finite(v.x) || !is_finite(v.y)) { note_non_finite(); return canonical_nan(); }
    return min(length(v) / uniforms.full, 1.0);
}
