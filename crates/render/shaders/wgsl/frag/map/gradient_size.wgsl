// How fast what is wired in changes over the shape sphere, |∇c| per radian: the input run again at two directions beside
// the sample's, at right angles. Only the direction is moved: an input that does not read it has no gradient here.
// A ramp draws a missing value in an ordinary colour, so its slope reads 0 there: wire the value in to see it missing.
// @name Slope
// @group Value
// @about The size of the gradient: how fast a colour or a value changes with the shape direction. A fine pattern needs a smaller step.
// @maps a colour or a value
// @glyph name
// @picture text "|∇|"
// @mode 25
// @uniform full: f32 = 4 [0.01, 1000]
// @control full log_slider "Full gradient" unit "/rad"
// @uniform step: f32 = 0.0002 [0.00005, 0.1]
// @control step log_slider "Step" unit "rad"
fn measure(ctx: Ctx, rgb: vec3<f32>) -> f32 {
    let n = ctx.sample.n;
    if (!nhat_finite(n) || !nhat_finite(rgb)) { note_non_finite(); return canonical_nan(); }
    // Don't step along two fixed axes: at n̂ = x̂ a step along x̂ leaves the direction where it is.
    let u = normalize(cross(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.7), n));
    let v = cross(n, u);
    let c = cos(uniforms.step);
    let s = sin(uniforms.step);
    var at = ctx;
    at.sample.n = c * n + s * u;
    let a = upstream(at).xyz - rgb;
    at.sample.n = c * n + s * v;
    let b = upstream(at).xyz - rgb;
    // Over √3, so that a grey's gradient is its value's.
    let g = sqrt((dot(a, a) + dot(b, b)) / 3.0) / uniforms.step;
    if (!is_finite(g)) { note_non_finite(); return canonical_nan(); }
    return min(g / uniforms.full, 1.0);
}
