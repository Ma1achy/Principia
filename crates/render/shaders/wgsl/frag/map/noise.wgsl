// Four octaves of value noise in 3-D, read on the sphere.
// @name Noise
// @group Value
// @about Smooth noise with finer noise on it, with no seam.
// @maps n̂
// @glyph name
// @picture lines "0,0.4 0.1,0.6 0.2,0.5 0.3,0.8 0.4,0.7 0.5,0.3 0.6,0.45 0.7,0.2 0.8,0.6 0.9,0.5 1,0.7"
// @mode 19
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: f32 = 6 [0.5, 24]
// @control frequency slider "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return noise_octaves(n, uniforms.frequency);
}
