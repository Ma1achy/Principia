// Chart position's result (state map SM5, SM6): a Chart position field drawn by its status, the point on the chart by
// SM6's linear map and every other result in its own colour. The field's w is the status plus 16 times the quotient
// (render::chart_position::Status, Quotient). On the chart, a plane's s is OKLab (0.75, 0.095 s_x, 0.095 s_y) and the
// sphere's n̂ is (0.64 + 0.20 n₃, 0.095 n₁, 0.095 n₂), linear and so one-to-one; a system left and drawn at its edge
// takes the edge's colour. Left with no value draws rgb(62, 58, 66), past a bounded edge with none rgb(44, 50, 58), an
// undetermined run #141418, a blank sample the canvas background, and an ended run, "after its end", the `ended`
// colour. A field whose point is not finite has no value: noted, and drawn #141418. The colour slot's bases and layers
// replace the map on the chart; the CPU twin is render::chart_position::result_colour.
// @name Chart position result
// @group Colour
// @about A Chart position field by its result: the point by a linear map, left and past-edge in their own greys.
// @maps chart point
// @glyph name
// @input field
// @port field "Chart position" accepts vector required
// @uniform ended: vec3<f32> = (0.6926, 0.2379, 0.0113)
// @control ended colour "After its end"

// Whether `x` is ±∞ or a NaN, by its bits.
fn cpr_non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let f = ctx.inputs[0];
    if (cpr_non_finite(f.x) || cpr_non_finite(f.y) || cpr_non_finite(f.z) || cpr_non_finite(f.w) || f.w < 0.0) {
        note_non_finite();
        return PRESENT_INVALID;
    }
    let code = u32(f.w);
    let status = code % 16u;
    let quotient = code / 16u;
    if (status == 4u) { return canvas_background(); }
    if (status == 3u) { return PRESENT_INVALID; }
    if (status == 6u) { return dbg_srgb8(vec3<u32>(62u, 58u, 66u)); }
    if (status == 7u) { return dbg_srgb8(vec3<u32>(44u, 50u, 58u)); }
    if (status == 5u) { return uniforms.ended; }
    if (quotient == 1u) { return oklab_to_linear(vec3<f32>(0.64 + 0.20 * f.z, 0.095 * f.x, 0.095 * f.y)); }
    return oklab_to_linear(vec3<f32>(0.75, 0.095 * f.x, 0.095 * f.y));
}
