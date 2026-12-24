// How far a direction is from every binary collision, ½(1 − max n̂·b̂), the collisions where the sample's masses put them.
// Never above ½: the three, each weighted by its pair's mass, sum to 0, so one is always within a right angle.
// @name Collision distance
// @group Value
// @about How far from the nearest binary collision: 0 at one, ½ at most, at the poles.
// @maps n̂
// @glyph name
// @picture lines "0.95,0.50 0.92,0.67 0.82,0.82 0.67,0.92 0.50,0.95 0.33,0.92 0.18,0.82 0.08,0.67 0.05,0.50 0.08,0.33 0.18,0.18 0.33,0.08 0.50,0.05 0.67,0.08 0.82,0.18 0.92,0.33 0.95,0.50 | 0.05,0.5 0.95,0.5"
// @mode 16
// @input n
// @port n "Direction" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    if (!nhat_finite(n) || !site_masses_ok(m)) { note_non_finite(); return canonical_nan(); }
    let most = max(dot(n, landmark_collision(m, 0u)), max(dot(n, landmark_collision(m, 1u)), dot(n, landmark_collision(m, 2u))));
    return clamp(0.5 * (1.0 - most), 0.0, 1.0);
}
