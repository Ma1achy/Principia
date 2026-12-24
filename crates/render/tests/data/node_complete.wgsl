// The complete example of a node: every declaration word, every control, control clause, format, port clause, subtype,
// uniform type and default word, in one colour node that draws a field through a lookup curve
// and a gradient, with sites and an image as its extra settings. The descriptive lines are comments; the code is the
// uniforms and `colour` below. Paste it into a colour node, or save it in your shaders folder, and the editor draws it
// as it draws one of ours.
// @id examples/complete
// @author The Principia authors
// @licence CC0-1.0
// @node_version 1.0
// @name Complete example
// @group Examples
// @about A field's value through a curve and a gradient, with every kind of setting the editor draws.
// @maps its field [lin, 0 to 1]
// @glyph swatches "Tints"
// @picture lines "0,0 0.5,0.7 1,1"
// @mode 14
// @symbol t
// @unit bands
// @class 0 "dark"
// @class 1 "bright"
// @input value
// @port value "Field" accepts scalar | vector | categorical | position | value required unit "ε"
// @input extra
// @port extra "Extra field" accepts scalar optional
// @uniform ramp: gradient<8> = oklab 0:(0.25, 0.0, 0.0) 1:(0.875, 0.0, 0.0)
// @control ramp gradient "Ramp" in "Tints"
// @uniform sites: list<vec3<f32>, 4> = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0)]
// @control sites list "Sites" in "Shape"
// @uniform curve: lut<8> = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 1.0]
// @control curve lut "Curve" in "Shape"
// @uniform source: field = d_min scalar baked
// @control source field "Field" in "Shape"
// @uniform other: field = state any
// @control other field "Other field" in "Shape"
// @uniform picture: image = none
// @control picture image "Picture" in "Shape"
// @uniform low: f32 = 0.0 [0, 1]
// @control low slider "Low" pair high soft [0, 1] unit "×" format fixed(2) in "Range" order 1
// @uniform high: f32 = 1.0 [0, 1]
// @control high slider "High" unit "%" format percent in "Range" order 2
// @uniform scale: f32 = 1.0 [0.01, 100]
// @control scale log_slider "Scale" format scientific in "Range" order 3
// @uniform bands: i32 = 4 [1, 32]
// @control bands stepper "Bands" format whole in "Range" order 4
// @uniform invert: u32 = 0 [0, 1]
// @control invert toggle "Invert"
// @uniform mode: u32 = 0 [0, 2]
// @control mode choice("bands", "smooth", "steps") "Mode"
// @uniform mask: u32 = 7
// @control mask flags("red", "green", "blue") "Channels"
// @uniform warm: vec3<f32> = (1.0, 0.5, 0.2)
// @control warm colour "Warm" in "Tints"
// @uniform cool: vec3<f32> = (0.2, 0.4, 1.0)
// @control cool colour "Cool" in "Tints"
// @uniform hue: f32 = 0.0
// @control hue angle "Hue turn"
// @uniform first: vec3<f32> = (0.0, 0.0, 0.0)
// @uniform second: vec3<f32> = (1.0, 1.0, 1.0)
// @control first gradient(second) "Two stops" in "Tints"
// @uniform offset: vec2<f32> = (0.0, 0.0)
// @control offset fields "Offset"
// @uniform measured: vec2<f32> = (0.0, 1.0)
// @control measured hidden "Measured range"
fn colour(ctx: Ctx) -> vec3<f32> {
    let u = clamp(ctx.inputs[0].x * uniforms.scale + uniforms.offset.x, uniforms.low, uniforms.high);
    let k = floor(u * f32(uniforms.bands)) / f32(uniforms.bands);
    let v = select(u, k, uniforms.mode != 1u);
    let w = select(v, 1.0 - v, uniforms.invert != 0u);
    let t = lut8_at(uniforms.curve, w * uniforms.source);
    let ramp = gradient8_at(uniforms.ramp, t);
    let tint = mix(uniforms.cool, uniforms.warm, 0.5 + 0.5 * cos(uniforms.hue));
    let keep = vec3<f32>(f32(uniforms.mask & 1u), f32((uniforms.mask >> 1u) & 1u), f32((uniforms.mask >> 2u) & 1u));
    let pick = uniforms.sites.items[0u].xyz * f32(uniforms.sites.count) * f32(uniforms.picture);
    var opposite = ctx;
    opposite.sample.n = -ctx.sample.n;
    let pattern = nhat_harmonic(5u, ctx.sample.n) * noise_octaves(ctx.sample.n, 4.0) * upstream(opposite).x;
    let landmark = site_physics(vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2), 0u);
    return (ramp * tint + 0.1 * pattern * landmark + pick + mix(uniforms.first, uniforms.second, 0.0)) * keep + 0.0 * uniforms.measured.x;
}
