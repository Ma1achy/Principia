// Lagrange's equilateral triangle as a direction on the shape sphere, at the sample's masses.
// @name Lagrange configuration
// @group Source
// @about The equilateral triangle, on the shape sphere: it moves with the masses.
// @maps a place on the shape sphere
// @glyph name
// @picture lines "0.05,0.1 0.95,0.1 0.5,0.88 0.05,0.1"
// @uniform turn: u32 = 0 [0, 1]
// @control turn choice("Anticlockwise", "Clockwise") "Bodies 1, 2, 3"
fn source(ctx: Ctx) -> Field {
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    if (!site_masses_ok(m)) { note_non_finite(); return Field(canonical_nan()); }
    return Field(landmark_lagrange(m, select(1.0, -1.0, uniforms.turn == 1u)), 0.0);
}
