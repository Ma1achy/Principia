// When the present coarse class was first committed, for good so far, from the Chazy lane; +∞ where nothing is decided.
// Only an offline run measures it: the records of the app's runs do not hold it. The CPU twin is
// `render::chazy_lane::Chazy`.
// @name Time decided
// @group Source
// @about The first landing at which the present final-motion class had settled, at most one landing late; measured by an offline run only.
// @maps time
// @glyph name
// @symbol t
fn source(ctx: Ctx) -> Field {
    let r = chazy_decided_read();
    return Field(r.x, 0.0, 0.0, r.y);
}
