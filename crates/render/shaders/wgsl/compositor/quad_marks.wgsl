// The quad marks, two fixed compositor passes over the picture the stain drew, each reading what the scheduler says of
// the quad under a pixel. The data beneath still reads through both.
//
// `fallback_tint`: a quad whose ancestor gap is above 0 draws an ancestor's payload in its place, and is mixed 0.4 of
// the way toward pink #FF69FF. A flat tint, no pattern, in a colour no palette entry has.
//
// `pending_hatch`: a pending quad has lines along the anti-diagonal, 2 px wide every 8 px across `x − y`, in blue
// #0000FF. Not `debug_invalid`'s hatch, whose stripes run across `x + y`, 4 px each, violet and cyan over the whole
// pixel, so a pending quad never reads as NaN.

@group(0) @binding(0) var mark_source: texture_2d<f32>;
// The grid: its quads across and up, and a quad's side in pixels.
@group(0) @binding(1) var<uniform> mark_grid: vec4<u32>;
// Each quad's state and ancestor gap, quads counted along rows from the bottom-left.
@group(0) @binding(2) var<storage, read> mark_quads: array<vec2<u32>>;

// 8-bit sRGB.
const FALLBACK_TINT_SRGB8: vec3<f32> = vec3<f32>(255.0, 105.0, 255.0);
const FALLBACK_OPACITY: f32 = 0.4;
const PENDING_SRGB8: vec3<f32> = vec3<f32>(0.0, 0.0, 255.0);
// The period and the line width, in pixels, across x − y.
const PENDING_PERIOD: i32 = 8;
const PENDING_LINE: i32 = 2;
const PENDING_STATE: u32 = 1u;
// The absence NaN's bits: a quad with no gap written.
const MARK_ABSENT_BITS: u32 = 0x7fc00000u;

// The passes draw into a linear target, so a mark's colour is decoded.
fn mark_linear(srgb8: vec3<f32>) -> vec3<f32> {
    let c = srgb8 / 255.0;
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// The state and ancestor gap of the quad under the pixel `p`, whose row counts from the top.
fn mark_quad(p: vec2<u32>) -> vec2<u32> {
    let side = mark_grid.z;
    let up = mark_grid.y * side - 1u - p.y;
    return mark_quads[(up / side) * mark_grid.x + p.x / side];
}

@fragment
fn fallback_tint(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(pos.xy);
    let c = textureLoad(mark_source, p, 0);
    let gap = mark_quad(p).y;
    if gap == 0u || gap == MARK_ABSENT_BITS {
        return c;
    }
    return vec4<f32>(mix(c.rgb, mark_linear(FALLBACK_TINT_SRGB8), FALLBACK_OPACITY), c.a);
}

@fragment
fn pending_hatch(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(pos.xy);
    let c = textureLoad(mark_source, p, 0);
    if mark_quad(p).x != PENDING_STATE {
        return c;
    }
    let q = vec2<i32>(p);
    // `& (period − 1)` is `x − y` modulo the period, a power of two, for negative differences too.
    let on = ((q.x - q.y) & (PENDING_PERIOD - 1)) < PENDING_LINE;
    return vec4<f32>(select(c.rgb, mark_linear(PENDING_SRGB8), on), c.a);
}
