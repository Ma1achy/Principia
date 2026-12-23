// A number drawn as a colour: whatever is wired in, compacted to [0, 1] by the curve over the range, the polarity
// applied, through the ramp. Unlike the field ramp it reads its wire, not the sample, so a scalar field and a computed
// value both feed it. The curve, the range's ends, the polarity and the ramp are written into the code where the node
// is made.
// @name Colour ramp
// @group Colour
// @about A gradient along the value.
// @maps a value
// @glyph name
// @picture gradient "#440154 #3b528b #21918c #5ec962 #fde725"
// @mode 3
// @input x
// @port x "Value" accepts scalar | value required
// @uniform compaction: u32 = 0 [0, 4] baked
// @control compaction choice("lin", "log", "cyclic", "diverging", "flag") "Curve" in "Range"
// @uniform scale: f32 = 1.0 baked
// @control scale fields "Scale (ε, period or x₀)" in "Range"
// @uniform range: vec2<f32> = (0.0, 1.0) baked
// @control range fields "Range" in "Range"
// @uniform low_end: u32 = 1 [0, 2] baked
// @control low_end choice("value", "measured", "horizon") "Low end" in "Range"
// @uniform high_end: u32 = 1 [0, 2] baked
// @control high_end choice("value", "measured", "horizon") "High end" in "Range"
// @uniform symmetric: u32 = 0 [0, 1] baked
// @control symmetric toggle "Symmetric about zero" in "Range"
// @uniform polarity: u32 = 0 [0, 1] baked
// @control polarity choice("high is bright", "low is bright") "Polarity" in "Range"
//? when uniforms.compaction.measured
// @uniform u_range: vec2<f32> = (0.0, 1.0)
//? when uniforms.compaction.measured
// @control u_range hidden "Measured range"
// @uniform ramp: u32 = 0 [0, 12] baked
// @control ramp choice("viridis", "magma", "twilight", "coolwarm", "grey", "gradient", "inferno", "plasma", "cividis", "turbo", "ice", "cubehelix", "principia") "Ramp" in "Ramp"
//? when uniforms.ramp.gradient
// @uniform colours: gradient<8> = linear 0:(0.0, 0.0, 0.0) 1:(1.0, 1.0, 1.0)
//? when uniforms.ramp.gradient
// @control colours gradient "Colours" in "Ramp"
// @uniform INVALID_OVERRIDE: u32 = 0 [0, 1]
// @uniform INVALID_COLOUR: vec3<f32> = (1.0, 0.0, 1.0)
// @control INVALID_OVERRIDE toggle "Override the invalid colour" in "Invalid"
// @control INVALID_COLOUR colour "Invalid colour" in "Invalid"
fn colour(ctx: Ctx) -> vec3<f32> {
    let v = ctx.inputs[0].x;
    if (!is_finite(v) || uniforms.compaction.sentinel) {
        if (!is_finite(v)) { note_non_finite(); }
        return invalid_colour(uniforms.INVALID_OVERRIDE != 0u, uniforms.INVALID_COLOUR);
    }
    let t = uniforms.compaction.place;
    return uniforms.ramp.of;
}
