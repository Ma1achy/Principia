// Stripes from pole to pole.
// @name Longitude stripes
// @group Value
// @about Stripes from pole to pole: 0 or 1.
// @maps n̂
// @glyph name
// @picture lines "0.5,1 0.1,0.75 0.1,0.25 0.5,0 | 0.5,1 0.37,0.75 0.37,0.25 0.5,0 | 0.5,1 0.63,0.75 0.63,0.25 0.5,0 | 0.5,1 0.9,0.75 0.9,0.25 0.5,0"
// @mode 22
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: u32 = 6 [1, 16]
// @control frequency stepper "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return lattice_longitude(n, uniforms.frequency);
}
