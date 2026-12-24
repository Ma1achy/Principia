// 1 where the coarse Chazy class is another than at the previous playhead, from the Chazy lane. The CPU twin is
// `render::chazy_lane::Chazy`.
// @name Class just changed
// @group Source
// @about 1 where the final-motion class changed since the previous playhead, else 0.
// @maps 0 or 1
// @glyph name
// @class 0 "unchanged"
// @class 1 "changed"
fn source(ctx: Ctx) -> Field {
    let r = chazy_changed_read();
    return Field(r.x, 0.0, 0.0, r.y);
}
