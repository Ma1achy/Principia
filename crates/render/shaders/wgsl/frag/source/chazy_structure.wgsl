// `chazy_structure`: which bodies are separating from which at the playhead, from the Chazy lane. The CPU twin is
// `render::chazy_lane::Chazy`.
// @name Chazy structure class
// @group Source
// @about Which bodies are separating from which at the playhead.
// @maps structure class
// @glyph name
// @class 0 "dispersal"
// @class 1 "hierarchy"
// @class 2 "interacting"
// @class 3 "oscillatory"
fn source(ctx: Ctx) -> Field {
    let c = chazy_read();
    if (!c.known) { return Field(canonical_nan(), 0.0, 0.0, CHAZY_NOT_MEASURED); }
    return Field(f32(c.structure), 0.0, 0.0, 0.0);
}
