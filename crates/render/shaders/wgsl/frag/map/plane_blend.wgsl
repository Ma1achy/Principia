// A plane vector drawn as a colour: the weighted mean of site colours, each weighted by how near the vector is to the
// site. A site is a point of the plane and each colour an OKLab swatch; the site blend beside this one takes directions
// on the sphere.
// @name Plane site blend
// @group Colour
// @about Weighted mean of site colours by nearness in the plane.
// @maps a vector's x and y
// @glyph name
// @picture gradient "#de2d2d #2ebc4e #3462e0"
// @mode 7
// @input v
// @port v "Vector" accepts vector | position required
// @uniform nearness: u32 = 0 [0, 5]
// @control nearness choice("smooth", "top 2", "top 3", "nearest", "top 4", "top 6") "Kernel" in "Weights"
// @uniform sharpness: f32 = 6.0 [0.5, 40]
// @control sharpness slider "Sharpness" in "Weights"
// @uniform mean_in: u32 = 0 [0, 1]
// @control mean_in choice("OKLab", "RGB") "Blend space" in "Colour"
// @uniform sites: list<vec2<f32>, 12> = [(1.0, 0.0), (0.5, 0.8660254), (-0.5, 0.8660254), (-1.0, 0.0), (-0.5, -0.8660254), (0.5, -0.8660254)]
// @control sites list "Sites" in "Sites"
// @uniform colours: list<vec3<f32>, 12> = [(0.75, 0.12, 0.0), (0.75, 0.06, 0.103923045), (0.75, -0.06, 0.103923045), (0.75, -0.12, 0.0), (0.75, -0.06, -0.103923045), (0.75, 0.06, -0.103923045)]
// @control colours hidden "Colours"
// @uniform INVALID_OVERRIDE: u32 = 0 [0, 1]
// @uniform INVALID_COLOUR: vec3<f32> = (1.0, 0.0, 1.0)
// @control INVALID_OVERRIDE toggle "Override the invalid colour" in "Invalid"
// @control INVALID_COLOUR colour "Invalid colour" in "Invalid"
fn colour(ctx: Ctx) -> vec3<f32> {
    let v = ctx.inputs[0].xy;
    // A site with no colour, or a colour with no site, is not drawn.
    let count = min(uniforms.sites.count, uniforms.colours.count);
    if (!is_finite(v.x) || !is_finite(v.y) || count == 0u) {
        if (count != 0u) { note_non_finite(); }
        return invalid_colour(uniforms.INVALID_OVERRIDE != 0u, uniforms.INVALID_COLOUR);
    }
    var at: array<vec3<f32>, 12>;
    var swatch: array<vec3<f32>, 12>;
    for (var i = 0u; i < 12u; i++) {
        at[i] = uniforms.sites.items[i].xyz;
        swatch[i] = uniforms.colours.items[i].xyz;
    }
    return site_blend_2d(v, at, swatch, count, uniforms.sharpness, uniforms.nearness, uniforms.mean_in);
}
