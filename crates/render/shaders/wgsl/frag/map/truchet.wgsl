// A checkerboard's cells, each split along one of its diagonals.
// @name Truchet
// @group Value
// @about Cells split along a diagonal, chosen by chance: 0 or 1.
// @maps n̂
// @glyph name
// @picture lines "0,0 0.5,0.5 0,1 | 0.5,0.5 1,0 | 0.5,1 1,0.5"
// @mode 23
// @input n
// @port n "Direction" accepts vector | position required
// @uniform frequency: u32 = 6 [1, 16]
// @control frequency stepper "Frequency" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return lattice_truchet(n, uniforms.frequency);
}
