// The winding cross-check (render contract Part 6, "Cross-check views"): the derived count and sense against the running
// phase `θ̃` they are read from. Green where `θ̃` lies in the turn the count names, `2π·count ≤ |θ̃| < 2π·(count + 1)`,
// and its sign bit is the sense; red where either disagrees; the hatch for a non-finite `θ̃`.
//
// The bracket is met in f32 to `4ε·|θ̃|`: the count divides by 2π and floors, the bracket multiplies back, and each
// rounds by an ε at most, so a phase within that of a whole turn may be counted on either side of it.
// @name winding
// @group Debug · checks
// @about Whether the turn count and sense agree with the running phase.
// @maps orbit_count, retrograde against θ̃ [flag]
// @glyph name

const WINDING_TURN: f32 = 6.2831855;
const WINDING_ROUNDING: f32 = 4.7683716e-7;

// The value the view shows: 1 agrees, 0 disagrees, NaN for a non-finite phase.
fn view_value(ctx: Ctx) -> f32 {
    let theta = ctx.sample.theta;
    if (dbg_drift_non_finite(theta)) {
        return canonical_nan();
    }
    let size = abs(theta);
    let low = f32(orbit_count(theta)) * WINDING_TURN;
    let slack = WINDING_ROUNDING * size;
    let in_turn = size - low >= -slack && size - low < WINDING_TURN + slack;
    let backwards = extractBits(bitcast<u32>(theta), 31u, 1u) == 1u && size > 0.0;
    return select(0.0, 1.0, in_turn && backwards == retrograde(theta));
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (is_absent_nan(v)) {
        return debug_invalid(ctx.frag_xy);
    }
    return dbg_flag(v == 1.0);
}
