// A direction on the sphere drawn as a colour: the weighted mean of site colours, each site weighted by how near the
// direction is to it. The kernel chooses the weights (vMF, the k nearest sharing the weight, or the nearest alone), the space
// chooses where the mean is taken. Both are written into the code where the node is made, so a node holds only the
// kernel and space it uses. The sites are unit directions and each colour is an OKLab swatch.
// @name Site blend
// @group Colour
// @about Weighted mean of site colours by nearness to each site's direction.
// @maps n̂
// @glyph name
// @picture gradient "#de2d2d #2ebc4e #3462e0"
// @input n
// @port n "Direction" accepts vector required
// @uniform kernel: u32 = 0 [0, 5] baked
// @control kernel choice("vMF", "top 2", "top 3", "top 4", "top 6", "nearest") "Kernel" in "Weights"
// The plan is unclear here; chose one sharpness for vMF's κ and the top-k's sharpness, and the number of sites kept
// as part of the kernel choice, because the plan itself calls for one blend-sharpness dial, and a setting that only
// one choice reads is a control the proof calls dead.
// @uniform sharpness: f32 = 3.0 [0.5, 20.0]
// @control sharpness slider "Sharpness" in "Weights"
// @uniform space: u32 = 0 [0, 1] baked
// @control space choice("OKLab", "RGB") "Blend space" in "Colour"
// @uniform sites: list<vec3<f32>, 32> = [(1.0, 0.0, 0.0), (-1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, -1.0, 0.0), (0.0, 0.0, 1.0), (0.0, 0.0, -1.0)]
// The plan is unclear here; chose to leave the two lists undrawn until the inspector has a list control, so their values are the host's to write.
// @control sites hidden "Sites"
// @uniform colours: list<vec3<f32>, 32> = [(0.75, 0.12, 0.0), (0.75, -0.12, 1.4695762e-17), (0.75, -0.06, 0.103923045), (0.75, 0.06, -0.103923045), (0.75, -0.06, -0.103923045), (0.75, 0.06, 0.103923045)]
// @control colours hidden "Colours"
// Whether `x` is ±∞ or a NaN, by its bits.
fn sb_non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let n = ctx.inputs[0].xyz;
    if (sb_non_finite(n.x) || sb_non_finite(n.y) || sb_non_finite(n.z)) {
        note_non_finite();
        return PRESENT_INVALID;
    }
    // A site with no colour, or a colour with no site, is not drawn.
    let count = min(uniforms.sites.count, uniforms.colours.count);
    if (count == 0u) { return PRESENT_INVALID; }
    var d: array<f32, 32>;
    for (var i = 0u; i < 32u; i++) {
        if (i >= count) { break; }
        d[i] = dot(n, uniforms.sites.items[i].xyz);
    }
    var w: array<f32, 32>;
    uniforms.kernel.weights
    uniforms.space.mean
    return rgb;
}
