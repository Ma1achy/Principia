// A real spherical harmonic of a direction over its largest magnitude, −1 to 1 onto 0 to 1.
// @name Spherical harmonic
// @group Value
// @about A real spherical harmonic: 0.5 on its nodal lines, 0 or 1 where it is largest.
// @maps n̂
// @glyph name
// @picture text "Yℓm"
// @mode 17
// @input n
// @port n "Direction" accepts vector | position required
// @uniform harmonic: u32 = 5 [0, 14]
// @control harmonic choice("1, -1", "1, 0", "1, 1", "2, -2", "2, -1", "2, 0", "2, 1", "2, 2", "3, -3", "3, -2", "3, -1", "3, 0", "3, 1", "3, 2", "3, 3") "ℓ, m" in "Pattern"
fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!nhat_finite(n)) { note_non_finite(); return canonical_nan(); }
    return clamp(0.5 * nhat_harmonic(uniforms.harmonic, n) + 0.5, 0.0, 1.0);
}
