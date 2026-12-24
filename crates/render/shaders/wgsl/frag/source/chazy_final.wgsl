// `chazy_final`: the kernel's final-motion class at the playhead, from the Chazy lane. The CPU twin is
// `render::chazy_lane::Chazy`.
// @name Chazy final motion class
// @group Source
// @about The final motion the three bodies are in at the playhead, in Chazy's classes.
// @maps final motion class
// @glyph name
// @class 0 "bound, or nobody has left yet"
// @class 1 "H"
// @class 2 "HP"
// @class 3 "P"
// @class 4 "HE"
// @class 5 "PE"
// @class 6 "OS"
// @class 7 "collision"
fn source(ctx: Ctx) -> Field {
    let c = chazy_read();
    if (!c.known) { return Field(canonical_nan(), 0.0, 0.0, CHAZY_NOT_MEASURED); }
    return Field(f32(c.final_motion), 0.0, 0.0, 0.0);
}
