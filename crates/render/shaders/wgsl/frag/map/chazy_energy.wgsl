// `chazy_q` as a lightness, b = q/(1 + q): no range, bound below ½, parabolic at ½, hyperbolic above. A q of +∞ is 1,
// and NaN 0, both tested on the bits. The CPU twin is `render::colour::chazy::energy`.
// @name Chazy energy lightness
// @group Value
// @about K/|U| on a scale with no range: dark bound, middle parabolic, light hyperbolic.
// @maps K/|U|
// @glyph name
// @input q
// @port q "Energy" accepts scalar required
fn value(ctx: Ctx) -> f32 {
    let q = ctx.inputs[0].x;
    let bits = bitcast<u32>(q);
    if ((bits & 0x7f800000u) == 0x7f800000u) { return select(0.0, 1.0, bits == 0x7f800000u); }
    if (q <= 0.0) { return 0.0; }
    return q / (1.0 + q);
}
