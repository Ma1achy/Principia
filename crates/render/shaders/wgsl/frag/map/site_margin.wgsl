// How much nearer a direction is to the nearest special configuration of the sample's masses than to the next, d₁ − d₂ of
// d = n̂·p̂: 0 on the edges between their cells.
// @name Site margin
// @group Value
// @about How much nearer the nearest landmark is than the next, by the cosines of their angles: 0 on the edge between two, clipped at 1.
// @maps n̂
// @glyph name
// @picture lines "0.5,0.5 0.5,1 | 0.5,0.5 0.05,0.2 | 0.5,0.5 0.95,0.2"
// @mode 24
// @input n
// @port n "Direction" accepts vector | position required
// @uniform sites: u32 = 0 [0, 3]
// @control sites choice("Collisions", "Euler", "Lagrange", "All") "Landmarks"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    if (!nhat_finite(n) || !site_masses_ok(m)) { note_non_finite(); return canonical_nan(); }
    // site_physics counts the collisions, then Euler's, then Lagrange's.
    var start = 0u;
    var end = 8u;
    switch uniforms.sites {
        case 0u: { end = 3u; }
        case 1u: { start = 3u; end = 6u; }
        case 2u: { start = 6u; }
        default: {}
    }
    var first = -1.0;
    var second = -1.0;
    for (var i = 0u; i < 8u; i++) {
        if (i < start || i >= end) { continue; }
        let d = dot(n, site_physics(m, i));
        second = max(second, min(d, first));
        first = max(first, d);
    }
    return clamp(first - second, 0.0, 1.0);
}
