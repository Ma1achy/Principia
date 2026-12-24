// The binary collision of two bodies as a direction on the shape sphere, at the sample's masses.
// @name Binary collision
// @group Source
// @about Where two bodies meet, on the shape sphere: it moves with the masses.
// @maps a place on the shape sphere
// @glyph name
// @picture lines "0.05,0.5 0.42,0.5 | 0.3,0.6 0.42,0.5 0.3,0.4 | 0.58,0.5 0.95,0.5 | 0.7,0.6 0.58,0.5 0.7,0.4"
// @uniform pair: u32 = 0 [0, 2]
// @control pair choice("1–2", "1–3", "2–3") "Bodies"
fn source(ctx: Ctx) -> Field {
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    if (!site_masses_ok(m)) { note_non_finite(); return Field(canonical_nan()); }
    return Field(landmark_collision(m, 2u - min(uniforms.pair, 2u)), 0.0);
}
