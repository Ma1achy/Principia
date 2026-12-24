// A class as a number: index k of n classes at k / (n − 1), the first at 0 and the last at 1.
// @name Class as value
// @group Value
// @about The class index, 0 to 1.
// @maps a class [categorical]
// @glyph name
// @picture lines "0,0 0.33,0 0.33,0.5 0.67,0.5 0.67,1 1,1"
// @mode 2
// @input k
// @port k "Class" accepts categorical required
// @uniform classes: u32 = 8 [2, 64]
// @control classes stepper "Classes"
fn value(ctx: Ctx) -> f32 {
    let k = ctx.inputs[0].x;
    if (!is_finite(k)) { note_non_finite(); return canonical_nan(); }
    return clamp(k / max(f32(uniforms.classes) - 1.0, 1.0), 0.0, 1.0);
}
