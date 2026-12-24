// The pass-through combiner: the first input, unchanged; the rest are not read.
// @name Pass-through
// @group Combiner
// @about The first input unchanged; the others are not read.
// @maps colours and values
// @glyph dropdown
// @picture text "→"
fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }
