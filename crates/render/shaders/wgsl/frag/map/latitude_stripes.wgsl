// Stripes along the circles of latitude.
// @name Latitude stripes
// @group Value
// @about Stripes around the poles: 0 or 1.
// @maps n̂
// @glyph name
// @picture lines "0.2,0.1 0.8,0.1 | 0.05,0.37 0.95,0.37 | 0.05,0.63 0.95,0.63 | 0.2,0.9 0.8,0.9"
// @mode 21
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: u32 = 6 [1, 16]
// @control frequency stepper "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return lattice_latitude(n, uniforms.frequency);
}
