// A checkerboard on the polar angle and the azimuth.
// @name Checkers
// @group Value
// @about A checkerboard on the sphere: 0 or 1.
// @maps n̂
// @glyph name
// @picture lines "0,0.33 1,0.33 | 0,0.67 1,0.67 | 0.33,0 0.33,1 | 0.67,0 0.67,1"
// @mode 20
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: u32 = 6 [1, 16]
// @control frequency stepper "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return lattice_checkers(n, uniforms.frequency);
}
