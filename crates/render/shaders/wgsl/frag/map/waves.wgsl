// Three plane waves crossed at 60° in the equator's plane.
// @name Waves
// @group Value
// @about Three waves crossed at 60°.
// @maps n̂
// @glyph name
// @picture lines "0,0.50 0.06,0.78 0.12,0.90 0.19,0.78 0.25,0.50 0.31,0.22 0.38,0.10 0.44,0.22 0.50,0.50 0.56,0.78 0.62,0.90 0.69,0.78 0.75,0.50 0.81,0.22 0.88,0.10 0.94,0.22 1,0.50"
// @mode 18
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: f32 = 6 [0.5, 24]
// @control frequency slider "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return nhat_waves(n, uniforms.frequency);
}
