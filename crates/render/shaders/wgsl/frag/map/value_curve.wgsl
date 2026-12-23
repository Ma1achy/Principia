// A number shaped by a curve through points: compacted to [0, 1] by the range as a ramp's input is, then through the
// monotone cubic of the points, which never overshoots them. An input that is not finite is passed on as one, never as
// the low end, so what follows draws it as invalid.
// @name Curve
// @group Value
// @about A transfer curve you shape by its points.
// @maps a value
// @glyph name
// @picture lines "0,0 0.02,0.14 0.05,0.22 0.1,0.32 0.2,0.45 0.35,0.59 0.5,0.71 0.75,0.87 1,1"
// @mode 4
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
// @uniform points: list<vec2<f32>, 8> = [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)]
// @control points list "Points" in "Curve"
fn value(ctx: Ctx) -> f32 {
    let v = ctx.inputs[0].x;
    if (!is_finite(v) || uniforms.compaction.sentinel) {
        if (!is_finite(v)) { note_non_finite(); }
        return canonical_nan();
    }
    let t = uniforms.compaction.place;
    // With no points there is no curve to bend it.
    if (uniforms.points.count == 0u) { return t; }
    var p: array<vec2<f32>, 8>;
    for (var i = 0u; i < 8u; i++) { p[i] = uniforms.points.items[i].xy; }
    return monotone_cubic(p, uniforms.points.count, t);
}
