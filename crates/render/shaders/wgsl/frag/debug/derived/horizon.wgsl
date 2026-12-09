// The predictability-horizon map (dd_predictability_horizon §4.2): `t_max = ln(1/ε)/ftle`, the time at which an error of
// size `ε` has grown to the system's scale at the sample's own finite-time exponent. It reads the finalised `ftle`
// (`ctx.sample.ftle`) and nothing else: never the ensemble spread, which saturates at the measurement horizon. Where the
// sample has no valid shadow `ftle` is the absent NaN, so the horizon is too, and the hatch is drawn.
// `ε` is `EPS`, f32's unit roundoff by default: the f32 kernel's horizon, `ln(1/ε)/ftle`, 16.6 for `ftle = 1`.
// A sample whose exponent is not positive grows no error: its horizon is unbounded, read as the largest f32
// (`HORIZON_UNBOUNDED`) and drawn at the ramp's end, `ramp_viridis(1)`, where a bare division would give ±∞ or a negative time on exactly
// the most predictable samples. The ramp is `dbg_log` over `t_max`, `1 − 1/(1 + ln(1 + t_max))`.
// @name horizon
// @group Debug · derived
// @about The predictability horizon ln(1/ε)/ftle, from the finalised FTLE.
// @maps horizon [lin]
// @glyph name
// @uniform EPS: f32 = 1.1920929e-7
// @control EPS fields "ε"

// The horizon of a sample whose exponent is not positive: the largest f32, a finite mark that survives fast-math.
const HORIZON_UNBOUNDED: f32 = 3.4028235e38;

// The horizon `ln(1/eps)/lambda`. A non-finite exponent, by its bits, is no measurement (a shadow that coincided
// reads `-inf` through `ln 0`), so its horizon is the absent NaN. The sign is tested before the division, and a result
// past the f32 range is held at `HORIZON_UNBOUNDED`.
fn horizon_of(lambda: f32, eps: f32) -> f32 {
    if ((bitcast<u32>(lambda) & 0x7f800000u) == 0x7f800000u) { return canonical_nan(); }
    if (!(lambda > 0.0)) { return HORIZON_UNBOUNDED; }
    return min(-log(eps) / lambda, HORIZON_UNBOUNDED);
}

// The value the view shows: the horizon.
fn view_value(ctx: Ctx) -> f32 {
    return horizon_of(ctx.sample.ftle, uniforms.EPS);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let t = view_value(ctx);
    if (is_absent_nan(t)) { return debug_invalid(ctx.frag_xy); }
    if (t >= HORIZON_UNBOUNDED) { return ramp_viridis(1.0); }
    return dbg_log(t, 1.0);
}
