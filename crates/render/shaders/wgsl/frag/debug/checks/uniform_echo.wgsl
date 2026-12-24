// The uniform echo (render contract Part 6, "Uniform echo"): the simulation's uniforms as the device received them, over
// the whole picture. The top half is a row a value (`render::uniform_echo`'s `MARCH` on the left, `READ` on the right),
// its 32 cells the bits the device received, the highest first, light where set; the bottom half is the 256 `N_sub`
// thresholds, 32 a row from the top left, on viridis over their exponent. A value the device received otherwise than it
// was sent is red: its row, or its threshold's cell. The hatch where no march's uniforms are known.
//
// The read side's values are read here from the uniforms bound for this draw, never from the table, which holds them as
// sent.
// @name uniform_echo
// @group Debug · checks
// @about The simulation's uniforms as the device received them.
// @maps the bound uniforms against the CPU's [bits]
// @glyph name
// The plan is unclear here; chose a value's bits over one flat colour because 8 bits a channel would round a float.

const ECHO_ROWS: u32 = 11u;
const ECHO_BITS: u32 = 32u;
const ECHO_THRESHOLD_ROWS: u32 = 8u;
// The thresholds' exponents drawn: the default table's, 2⁻¹⁹·³ to 2⁻⁸·⁶, and a margin.
const ECHO_LOG2: vec2<f32> = vec2<f32>(-24.0, -8.0);

// Value `k` of the read side's as this draw received it.
fn echo_read_received(ctx: Ctx, k: u32) -> u32 {
    switch k {
        case 0u: { return bitcast<u32>(ctx.params.dt_macro); }
        case 1u: { return bitcast<u32>(ctx.params.delta_0); }
        case 2u: { return ctx.params.n_renorm; }
        case 3u: { return ctx.params.horizon_steps; }
        case 4u: { return bitcast<u32>(ctx.params.delta_sync); }
        default: { return select(0u, 1u, has_ensemble()); }
    }
}

fn echo_bit(pair: vec2<u32>, bit: u32, row: u32) -> vec3<f32> {
    let lit = extractBits(pair.y, ECHO_BITS - 1u - bit, 1u) == 1u;
    if (pair.x != pair.y) {
        return dbg_srgb8(select(vec3<u32>(110u, 20u, 0u), vec3<u32>(255u, 120u, 60u), lit));
    }
    let off = select(vec3<u32>(24u, 32u, 46u), vec3<u32>(38u, 50u, 70u), (row & 1u) == 1u);
    return dbg_srgb8(select(off, vec3<u32>(190u, 221u, 245u), lit));
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    if (!uniform_echo_known()) {
        return debug_invalid(ctx.frag_xy);
    }
    let uv = uniform_echo_uv();
    let down = 1.0 - uv.y;
    if (down >= 0.5) {
        let row = min(u32((down - 0.5) * 2.0 * f32(ECHO_THRESHOLD_ROWS)), ECHO_THRESHOLD_ROWS - 1u);
        let pair = uniform_echo_threshold(row * ECHO_BITS + min(u32(uv.x * f32(ECHO_BITS)), ECHO_BITS - 1u));
        if (pair.x != pair.y) {
            return dbg_flag(false);
        }
        return dbg_lin(log2(bitcast<f32>(pair.y)), ECHO_LOG2.x, ECHO_LOG2.y);
    }
    let row = min(u32(down * 2.0 * f32(ECHO_ROWS)), ECHO_ROWS - 1u);
    let across = min(u32(uv.x * 2.0 * f32(ECHO_BITS)), 2u * ECHO_BITS - 1u);
    let bit = across % ECHO_BITS;
    if (across < ECHO_BITS) {
        return echo_bit(uniform_echo_march(row), bit, row);
    }
    if (row >= 6u) {
        return dbg_srgb8(vec3<u32>(12u, 14u, 18u));
    }
    return echo_bit(vec2<u32>(uniform_echo_read(row), echo_read_received(ctx, row)), bit, row);
}
