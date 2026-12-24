// A colour map laid round the shape sphere with no seam: 16 of its colours round the equator, its last at the north pole
// and its first at the south, each weighted by the vMF law exp(κ n̂·p) and averaged on the encoded sRGB. No longitude is
// formed, so nothing jumps where one would wrap: don't replace the blend by a lookup at atan2(n.y, n.x). The largest n̂·p
// is taken off each before the exp, which leaves the mean as it is and keeps the weights at most 1. The sites and the
// chosen map's colours are written into the code where the node is made (`render::colour::lut_sphere`, its CPU twin).
// @name Colour map sphere
// @group Colour
// @about A colour map laid round the shape sphere with no seam. Its colours change fastest near longitude 351° (342° for Cool-warm), where the map closes.
// @maps n̂
// @glyph name
// @picture gradient "#440154 #3b528b #21918c #5ec962 #fde725 #440154"
// @input n
// @port n "Direction" accepts vector required
// @uniform colour_map: u32 = 0 [0, 7] baked
// @control colour_map choice("viridis", "cividis", "plasma", "magma", "inferno", "coolwarm", "principia", "cubehelix") "Colour map" in "Colour"
// @uniform sharpness: f32 = 4.0 [0.5, 20.0]
// @control sharpness slider "Sharpness" in "Weights"
fn colour(ctx: Ctx) -> vec3<f32> {
    let n = ctx.inputs[0].xyz;
    if (!is_finite(n.x) || !is_finite(n.y) || !is_finite(n.z)) {
        note_non_finite();
        return PRESENT_INVALID;
    }
    var sites = uniforms.colour_map.sites;
    var swatches = uniforms.colour_map.swatches;
    var top = dot(n, sites[0]);
    for (var i = 1u; i < 18u; i++) {
        top = max(top, dot(n, sites[i]));
    }
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = 0u; i < 18u; i++) {
        let w = exp(uniforms.sharpness * (dot(n, sites[i]) - top));
        sum += w * swatches[i];
        total += w;
    }
    return srgb_to_linear(clamp(sum / total, vec3<f32>(0.0), vec3<f32>(1.0)));
}
