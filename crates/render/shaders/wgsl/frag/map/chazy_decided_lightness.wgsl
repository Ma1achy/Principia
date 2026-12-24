// How early a class was decided, as a lightness: 1 by `t_pale`, 0 at `t_dark` and after, even in log t between, because
// the times spread over decades. A time that is +∞ or not a number reads 0; what draws those is
// `chazy_undecided`. The CPU twin is `render::colour::chazy::decided_lightness`.
// @name Decided early to light
// @group Value
// @about Light where the class settled early, dark where it settled late, even in log time.
// @maps time
// @glyph ramp
// @input t
// @port t "Time" accepts scalar required
// @uniform t_pale: f32 = 10.0 [0.001, 100000.0]
// @control t_pale fields "Palest by"
// @uniform t_dark: f32 = 800.0 [0.001, 100000.0]
// @control t_dark fields "Darkest at"
fn value(ctx: Ctx) -> f32 {
    let t = ctx.inputs[0].x;
    if ((bitcast<u32>(t) & 0x7f800000u) == 0x7f800000u) { return 0.0; }
    if (t >= uniforms.t_dark) { return 0.0; }
    if (t <= uniforms.t_pale) { return 1.0; }
    return 1.0 - log(t / uniforms.t_pale) / log(uniforms.t_dark / uniforms.t_pale);
}
