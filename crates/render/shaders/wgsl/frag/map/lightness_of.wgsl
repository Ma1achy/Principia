// A colour's OKLab lightness as a number.
// @name Lightness of
// @group Value
// @about The lightness of a colour.
// @maps a colour
// @glyph name
// @mode 13
fn measure(ctx: Ctx, rgb: vec3<f32>) -> f32 {
    return linear_to_oklab(rgb).x;
}
