// The current shape `n` and its running, unwrapped phase `θ̃`, by `u_mode`:
// - 0: `½(n̂ + 1)` as linear RGB, the direction cosines of `n`;
// - 1: Twilight, a cyclic map, at `θ̃/2π` mod 1;
// - 2: `‖n‖ − 1`, the normalisation error, at its literal place on Viridis: flat zero is expected, as `n` is derived
//   afresh each step.
// Where `n` is undefined (the bodies coincide, `0/0`) or `θ̃` is not finite, every mode draws the hatch.
// @name live_shape
// @group Debug · structure
// @about The current shape n and its running phase, by mode.
// @maps the current shape n and phase θ̃
// @glyph name
// @uniform u_mode: u32 = 0 [0, 2]
// @control u_mode choice("direction cosines", "phase θ̃", "‖n‖ − 1") "Mode"

// Whether `x` is not finite, NaN or ±inf, by its exponent bits: WGSL has no `isnan`.
fn live_shape_nonfinite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let n = ctx.sample.n;
    if (uniforms.u_mode == 0u) {
        return dbg_dircos3(n, ctx.frag_xy);
    }
    if (uniforms.u_mode == 1u) {
        let theta = ctx.sample.theta;
        if (live_shape_nonfinite(theta)) {
            return debug_invalid(ctx.frag_xy);
        }
        return ramp_twilight(fract(theta / 6.2831855));
    }
    if (live_shape_nonfinite(n.x) || live_shape_nonfinite(n.y) || live_shape_nonfinite(n.z)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_sentinel(length(n) - 1.0, ctx.frag_xy);
}
