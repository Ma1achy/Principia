// A number cut into equal steps: compacted to [0, 1] by the range, then band `floor(t · n)` of n, at even levels from 0
// for the first to 1 for the last. The top of the range is in the last band, not one past it.
// @name Bands
// @group Value
// @about Equal steps along the value.
// @maps a value
// @glyph name
// @picture lines "0,0 0.25,0 0.25,0.33 0.5,0.33 0.5,0.67 0.75,0.67 0.75,1 1,1"
// @mode 5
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
// @uniform bands: u32 = 6 [1, 32]
// @control bands stepper "Bands" in "Bands"
fn value(ctx: Ctx) -> f32 {
    let v = ctx.inputs[0].x;
    if (!is_finite(v) || uniforms.compaction.sentinel) {
        if (!is_finite(v)) { note_non_finite(); }
        return canonical_nan();
    }
    let t = uniforms.compaction.place;
    let n = max(f32(uniforms.bands), 1.0);
    return min(floor(t * n), n - 1.0) / max(n - 1.0, 1.0);
}
