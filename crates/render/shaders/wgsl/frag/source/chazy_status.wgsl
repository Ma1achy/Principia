// `chazy_status`: what the kernel's classifier has committed to at the playhead, and its working states, from the
// Chazy lane. The CPU twin is `render::chazy_lane::Chazy`.
// @name Chazy status class
// @group Source
// @about What the Chazy classifier has committed to at the playhead, and its working states.
// @maps status class
// @glyph name
// @class 0 "committed"
// @class 1 "B-stable"
// @class 2 "B-so-far"
// @class 3 "excursion"
// @class 4 "transient"
// @class 5 "OS-candidate"
// @class 6 "collision"
fn source(ctx: Ctx) -> Field {
    let c = chazy_read();
    if (!c.known) { return Field(canonical_nan(), 0.0, 0.0, CHAZY_NOT_MEASURED); }
    return Field(f32(c.status), 0.0, 0.0, 0.0);
}
