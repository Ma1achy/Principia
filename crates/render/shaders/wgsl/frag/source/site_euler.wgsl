// Euler's collinear configuration as a direction on the shape sphere, at the sample's masses.
// @name Euler configuration
// @group Source
// @about Three bodies in line that turn as one, on the shape sphere: it moves with the masses.
// @maps a place on the shape sphere
// @glyph name
// @picture lines "0.05,0.5 0.95,0.5 | 0.05,0.35 0.05,0.65 | 0.4,0.35 0.4,0.65 | 0.95,0.35 0.95,0.65"
// @uniform middle: u32 = 0 [0, 2]
// @control middle choice("1", "2", "3") "Body between"
fn source(ctx: Ctx) -> Field {
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    if (!site_masses_ok(m)) { note_non_finite(); return Field(canonical_nan()); }
    return Field(landmark_euler(m, uniforms.middle), 0.0);
}
