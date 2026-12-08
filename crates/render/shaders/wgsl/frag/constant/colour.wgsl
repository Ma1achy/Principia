// A colour: the same at every pixel.
// @name Colour
// @group Constant
// @about A colour that is the same everywhere.
// @maps nothing
// @glyph name
// @uniform colour: vec3<f32> = (0.5, 0.5, 0.5)
// @control colour colour "Colour"
fn swatch(ctx: Ctx) -> vec3<f32> { return uniforms.colour; }
