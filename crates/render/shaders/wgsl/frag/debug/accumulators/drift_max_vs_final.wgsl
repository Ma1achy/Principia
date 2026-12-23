// The drift-shape view (render contract Part 5, "Live-state & array inspection"; Part 6, "Drift shape"): the current
// drift's magnitude over the running maximum, `|H(r, p) − E_0| / dE_max` (`u_quantity` 0) or `|L_z(r, p) − Lz_0| /
// dLz_max` (1), on the viridis ramp over [0, 1]. Near 1 the drift is secular, still at its maximum; near 0 it was a
// transient spike that recovered: the reason both are kept (payload §5). Before any drift is latched, a maximum of 0,
// the ratio is undefined and the hatch is drawn, as for a non-finite operand.
//
// A maximum below the drift it is the maximum of is a broken latch, drawn red. The two are compared past their
// rounding: the drift views' neutral band, twice, once for the drift computed here and once for the march's, and half a
// code of the stored maximum.
// @name drift_max_vs_final
// @group Debug · accumulators
// @about The current drift over its running maximum: near 1 secular, near 0 a recovered spike.
// @maps current drift / maximum drift [lin, 0 to 1]
// @glyph name
// @uniform u_quantity: u32 = 0 [0, 1]
// @control u_quantity choice("energy", "L_z") "Quantity"

// The stored maximum's largest relative rounding, half the last place of its 8-bit fraction: 2⁻⁹.
const DRIFT_HALF_STEP: f32 = 0.001953125;

// The value the view shows: the ratio, NaN where it is undefined, −1 where the maximum is below the drift.
fn view_value(ctx: Ctx) -> f32 {
    let energy = uniforms.u_quantity == 0u;
    let drift = select(ctx.sample.Lz_drift, ctx.sample.energy_drift, energy);
    let top = select(ctx.sample.dLz_max, ctx.sample.dE_max, energy);
    if (dbg_drift_non_finite(drift) || dbg_drift_non_finite(top)) {
        return canonical_nan();
    }
    let last = abs(drift);
    if (top <= 0.0) {
        return canonical_nan();
    }
    let m = vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2);
    let band = select(
        dbg_drift_band_lz(ctx.sample.r, ctx.sample.p),
        dbg_drift_band_energy(ctx.sample.r, ctx.sample.p, m),
        energy,
    );
    if (last > top * (1.0 + DRIFT_HALF_STEP) + 2.0 * band) {
        return -1.0;
    }
    return last / top;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (is_absent_nan(v)) {
        return debug_invalid(ctx.frag_xy);
    }
    if (v < 0.0) {
        return dbg_flag(false);
    }
    return dbg_lin(v, 0.0, 1.0);
}
