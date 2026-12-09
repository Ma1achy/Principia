// The functions a stain graph's generated code calls by name: hand-written, following the prelude, the colour-space
// maps, the presentation layer, the compactions and the ramps at assembly, so every node may call them. The CPU mirror
// is `crates/render/src/colour/stain_lib.rs`.
//
// Spaces: "linear" is linear sRGB, the colour slot's; "srgb" in a name is the encoded value, as in `colour_space.wgsl`.
// A function here that is also written in an earlier file wraps it; none re-derives a map.
//
// WGSL has no overloading, so the range-taking compactions are `stain_compact_*`, the compactions the field ramp calls
// by `compact_*` taking no range.

// Whether `x` is finite, by its bits: a test on the value would be free to assume the answer under fast-math.
fn is_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
}

// The invalid colour, linear: #141418, the presentation views'. `invalid_colour` swaps in a node's own.
const INVALID_COLOUR: vec3<f32> = PRESENT_INVALID;

fn invalid_colour(override_on: bool, colour: vec3<f32>) -> vec3<f32> {
    return select(INVALID_COLOUR, colour, override_on);
}

// The five compaction curves of a scalar map, finite `x` to t in [0, 1]. Only `lin` reads `lo` and `hi`; the others are
// range-free, as the field ramp's are, and read `scale` as their own parameter (ε, the period, x₀).
fn stain_compact_lin(x: f32, lo: f32, hi: f32, scale: f32) -> f32 {
    return range_norm(x, lo, hi, false, vec2<f32>(0.0));
}
fn stain_compact_log(x: f32, lo: f32, hi: f32, scale: f32) -> f32 { return compact_log(x, scale); }
fn stain_compact_cyclic(x: f32, lo: f32, hi: f32, scale: f32) -> f32 { return compact_cyclic(x, scale); }
fn stain_compact_diverging(x: f32, lo: f32, hi: f32, scale: f32) -> f32 { return compact_symlog(x, scale); }
fn stain_compact_flag(x: f32, lo: f32, hi: f32, scale: f32) -> f32 { return compact_flag(x); }

// A custom ramp of up to 8 stops, `stops[i] = (offset, linear r, g, b)` sorted by offset, the first `count`
// read: t clamped to the first and last stop, and mixed in linear RGB between, as `ramp_lerp` does. Equal offsets make
// a step, never a division by zero.
fn gradient(stops: array<vec4<f32>, 8>, count: u32, t: f32) -> vec3<f32> {
    let n = clamp(count, 1u, 8u);
    var s = stops;
    var out = s[n - 1u].yzw;
    if (t <= s[0].x) {
        return s[0].yzw;
    }
    for (var i = 0u; i < 7u; i++) {
        if (i + 1u >= n) { break; }
        if (t <= s[i + 1u].x) {
            let span = s[i + 1u].x - s[i].x;
            out = mix(s[i].yzw, s[i + 1u].yzw, (t - s[i].x) / select(span, 1.0, span == 0.0));
            break;
        }
    }
    return out;
}

// The monotone cubic Hermite through up to 8 points `(x, y)` sorted by x, the first `count` read (Fritsch–Carlson): the
// end tangents are the end slopes, an interior one the mean of its two slopes, or 0 where they change sign, and each
// segment's pair is then scaled onto the circle of radius 3 in (tangent/slope), which keeps the segment monotone, so
// the curve stays between its points' y values and never overshoots. The limiting runs segment by segment, each
// reading the tangent the one before it left; reordering it changes the curve. x outside the points holds the end
// value; the result is clamped to [0, 1], a map's range.
fn monotone_cubic(points: array<vec2<f32>, 8>, count: u32, t: f32) -> f32 {
    let n = clamp(count, 1u, 8u);
    var p = points;
    if (n == 1u || t <= p[0].x) { return p[0].y; }
    if (t >= p[n - 1u].x) { return p[n - 1u].y; }
    var d: array<f32, 8>;
    var m: array<f32, 8>;
    var k: array<f32, 8>;
    for (var i = 0u; i < 7u; i++) {
        if (i + 1u >= n) { break; }
        let dx = p[i + 1u].x - p[i].x;
        d[i] = select(dx, 1e-6, dx == 0.0);
        m[i] = (p[i + 1u].y - p[i].y) / d[i];
    }
    k[0] = m[0];
    for (var i = 1u; i < 7u; i++) {
        if (i + 1u >= n) { break; }
        k[i] = select((m[i - 1u] + m[i]) * 0.5, 0.0, m[i - 1u] * m[i] <= 0.0);
    }
    k[n - 1u] = m[n - 2u];
    for (var i = 0u; i < 7u; i++) {
        if (i + 1u >= n) { break; }
        if (m[i] == 0.0) {
            k[i] = 0.0;
            k[i + 1u] = 0.0;
            continue;
        }
        let a = k[i] / m[i];
        let b = k[i + 1u] / m[i];
        let h = sqrt(a * a + b * b);
        if (h > 3.0) {
            k[i] = 3.0 / h * a * m[i];
            k[i + 1u] = 3.0 / h * b * m[i];
        }
    }
    var seg = 0u;
    for (var i = 0u; i < 6u; i++) {
        if (i + 2u >= n) { break; }
        if (t > p[i + 1u].x) { seg = i + 1u; }
    }
    let h = d[seg];
    let s = (t - p[seg].x) / h;
    let s2 = s * s;
    let s3 = s2 * s;
    let y = (2.0 * s3 - 3.0 * s2 + 1.0) * p[seg].y + (s3 - 2.0 * s2 + s) * h * k[seg]
        + (-2.0 * s3 + 3.0 * s2) * p[seg + 1u].y + (s3 - s2) * h * k[seg + 1u];
    return clamp(y, 0.0, 1.0);
}

// Each component of `x` stretched over its measured range `[lo, hi]` onto [0, 1], by `range_norm`: a degenerate range
// reads 0.
fn remap_measured(x: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(
        range_norm(x.x, lo.x, hi.x, false, vec2<f32>(0.0)),
        range_norm(x.y, lo.y, hi.y, false, vec2<f32>(0.0)),
    );
}

// OKLCH, the hue h in radians and any size, to encoded sRGB clamped to the gamut. `oklch_to_linear` reduces the hue to
// [-π, π) before cos and sin.
fn oklch_to_srgb(l: f32, c: f32, h: f32) -> vec3<f32> {
    return linear_to_srgb(clamp(oklch_to_linear(l, c, h / 6.2831855), vec3<f32>(0.0), vec3<f32>(1.0)));
}

// The OKLab lightness of an encoded sRGB colour.
fn lightness(c: vec3<f32>) -> f32 {
    return srgb_to_oklab(c).x;
}

// The encoded sRGB colour `c` with its OKLab lightness set to `l` at its own a and b, clamped to the gamut.
fn with_lightness(c: vec3<f32>, l: f32) -> vec3<f32> {
    let lab = srgb_to_oklab(c);
    return linear_to_srgb(clamp(oklab_to_linear(vec3<f32>(l, lab.y, lab.z)), vec3<f32>(0.0), vec3<f32>(1.0)));
}

// Site blend. At most 12 sites, `sites[i]` a point in the plane (x, y) or a unit direction (x, y, z); `colours[i]` is
// that site's OKLab swatch, and the result linear RGB clamped to the gamut. Each site scores `d_i`, larger nearer, the
// weight is `exp(sharpness · (d_i − d_max))` over the sites the kernel keeps, 0 elsewhere, so the nearest weighs 1 and
// nothing overflows. On the sphere `d_i = n · p_i`, the von Mises–Fisher law with κ = sharpness; on the plane
// `d_i = −|x − p_i|²`, a Gaussian disc. The first site of the largest `d` wins a tie. `nearest` keeps one, so its
// weight is exactly 1 whatever the sharpness, never the limit of a large one.
const SITE_MAX: u32 = 12u;
const KERNEL_SMOOTH: u32 = 0u;
const KERNEL_TOP2: u32 = 1u;
const KERNEL_TOP3: u32 = 2u;
const KERNEL_NEAREST: u32 = 3u;
const KERNEL_TOP4: u32 = 4u;
const KERNEL_TOP6: u32 = 5u;
const SPACE_OKLAB: u32 = 0u;
const SPACE_RGB: u32 = 1u;

fn site_kept(kernel: u32, count: u32) -> u32 {
    var kept = count;
    kept = select(kept, 2u, kernel == KERNEL_TOP2);
    kept = select(kept, 3u, kernel == KERNEL_TOP3);
    kept = select(kept, 1u, kernel == KERNEL_NEAREST);
    kept = select(kept, 4u, kernel == KERNEL_TOP4);
    return select(kept, 6u, kernel == KERNEL_TOP6);
}

fn site_mix(
    d: array<f32, 12>,
    colours: array<vec3<f32>, 12>,
    count: u32,
    sharpness: f32,
    kernel: u32,
    space: u32,
) -> vec3<f32> {
    let n = min(count, SITE_MAX);
    if (n == 0u) { return vec3<f32>(0.0); }
    var first = 0u;
    for (var i = 1u; i < SITE_MAX; i++) {
        if (i >= n) { break; }
        if (d[i] > d[first]) { first = i; }
    }
    let top = d[first];
    var w: array<f32, 12>;
    var taken: array<u32, 12>;
    let kept = min(site_kept(kernel, n), n);
    for (var r = 0u; r < SITE_MAX; r++) {
        if (r >= kept) { break; }
        var pick = SITE_MAX;
        for (var i = 0u; i < SITE_MAX; i++) {
            if (i >= n) { break; }
            if (taken[i] == 0u && (pick == SITE_MAX || d[i] > d[pick])) { pick = i; }
        }
        taken[pick] = 1u;
        w[pick] = exp(sharpness * (d[pick] - top));
    }
    var acc = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = 0u; i < SITE_MAX; i++) {
        if (i >= n) { break; }
        let c = select(
            colours[i],
            linear_to_srgb(clamp(oklab_to_linear(colours[i]), vec3<f32>(0.0), vec3<f32>(1.0))),
            space == SPACE_RGB,
        );
        acc += w[i] * c;
        total += w[i];
    }
    let m = acc / total;
    return clamp(
        select(oklab_to_linear(m), srgb_to_linear(m), space == SPACE_RGB),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

fn site_blend_2d(
    x: vec2<f32>,
    sites: array<vec3<f32>, 12>,
    colours: array<vec3<f32>, 12>,
    count: u32,
    sharpness: f32,
    kernel: u32,
    space: u32,
) -> vec3<f32> {
    var d: array<f32, 12>;
    for (var i = 0u; i < SITE_MAX; i++) {
        if (i >= count) { break; }
        let q = x - sites[i].xy;
        d[i] = -dot(q, q);
    }
    return site_mix(d, colours, count, sharpness, kernel, space);
}

fn site_blend_s2(
    n: vec3<f32>,
    sites: array<vec3<f32>, 12>,
    colours: array<vec3<f32>, 12>,
    count: u32,
    sharpness: f32,
    kernel: u32,
    space: u32,
) -> vec3<f32> {
    var d: array<f32, 12>;
    for (var i = 0u; i < SITE_MAX; i++) {
        if (i >= count) { break; }
        d[i] = dot(n, sites[i]);
    }
    return site_mix(d, colours, count, sharpness, kernel, space);
}
