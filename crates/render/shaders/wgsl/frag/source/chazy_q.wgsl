// `chazy_q`: K/|U| of the motion that is separating the bodies, 1 parabolic, from the Chazy lane. The CPU twin is
// `render::chazy_lane::Chazy`.
// @name Separating energy
// @group Source
// @about K/|U| of the separating motion at the playhead, or where the run stopped: below 1 bound, 1 parabolic, above 1 hyperbolic.
// @maps K/|U|
// @glyph name
// @symbol K/|U|
fn source(ctx: Ctx) -> Field {
    let c = chazy_read();
    if (!c.known) { return Field(canonical_nan(), 0.0, 0.0, CHAZY_NOT_MEASURED); }
    return Field(c.q, 0.0, 0.0, 0.0);
}
