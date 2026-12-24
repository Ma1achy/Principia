// The margin `top1 − top2` of two fields on the grey ramp, OKLab L equal to it clamped to [0, 1]: white where `top1` is
// far above `top2`, black where it is not above it, so a swapped pair of wires is all black.
//
// A margin that is not finite draws `PRESENT_INVALID` and is noted for the debug view. Test each input by its bits, not
// only the difference: fast-math may fold `x − x` to 0 where one source feeds both, and ∞ − ∞ would then draw the
// ramp's black on one backend alone.
// @name Margin
// @group Colour
// @about The margin top1 − top2 on the grey ramp, white where top1 is far above top2.
// @maps top1 − top2 [lin, 0 to 1]
// @glyph name
// @input top1
// @input top2
// Whether `x` is ±∞ or a NaN, by its bits: every exponent bit set.
fn margin_non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let top1 = ctx.inputs[0].x;
    let top2 = ctx.inputs[1].x;
    let margin = top1 - top2;
    if (margin_non_finite(top1) || margin_non_finite(top2) || margin_non_finite(margin)) {
        note_non_finite();
        return PRESENT_INVALID;
    }
    return ramp_grey(margin);
}
