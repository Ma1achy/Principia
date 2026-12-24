// How near a direction is to another, ½(1 + n̂·p̂).
// @name Nearness
// @group Value
// @about How near a direction is to a place on the sphere: 1 there, 0 opposite it.
// @maps n̂ and a place
// @glyph name
// @picture lines "0,0 0.2,0.1 0.35,0.4 0.5,1 0.65,0.4 0.8,0.1 1,0"
// @input n
// @input site
// @port n "Direction" accepts vector | position required
// @port site "Place" accepts vector | position required
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    let p = ctx.inputs[1].xyz;
    if (!nhat_finite(n) || !nhat_finite(p)) { note_non_finite(); return canonical_nan(); }
    return clamp(0.5 * (1.0 + dot(n, p)), 0.0, 1.0);
}
