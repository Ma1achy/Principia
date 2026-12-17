// Chart position's colour (state map SM5, SM6, SM11): a Chart position field drawn by its status, and a point on the
// chart by the colour slot, a base and then up to three layers in order. The field's w is the status plus 16 times the
// quotient (render::chart_position::Status, Quotient); on a flat chart its x and y are the point in chart units, ±1e38
// on an axis that left, and z the frame, 0 the chart's and 1 the View's, which this node compacts to s. Left with no
// value draws rgb(62, 58, 66), past a bounded edge with none rgb(44, 50, 58), an undetermined run #141418, a blank
// sample the canvas background, and an ended run, "after its end", the `ended` colour. A field whose point is not
// finite has no value: noted, and drawn #141418. The CPU twin is render::chart_position::result_colour_with, its f64 map
// render::chart_position::slot, which says what each base, tiling, swatch and layer is.
// @name Chart position result
// @group Colour
// @about A Chart position field by its result: the point by a base and layers, left and past-edge in their own greys.
// @maps chart point
// @glyph name
// @input field
// @port field "Chart position" accepts vector required
// @uniform ended: vec3<f32> = (0.6926, 0.2379, 0.0113)
// @control ended colour "After its end"
// @uniform base: u32 = 0 [0, 2]
// @control base choice("Gradient", "Site blend", "Palette") "Base" in "Base"
// @uniform gradient: u32 = 0 [0, 4]
// @control gradient choice("One-to-one", "Torus", "Along x", "Along y", "Out from the centre") "Gradient" in "Base"
// @uniform repeats: u32 = 1 [0, 5]
// @control repeats choice("Once across", "2 across", "3 across", "4 across", "6 across", "8 across") "Repeats" in "Base"
// @uniform tiling: u32 = 0 [0, 7]
// @control tiling choice("Square", "Hexagons", "Triangles", "Brick", "Stripes along x", "Stripes along y", "Latitude × longitude", "Fibonacci cells") "Tiling" in "Base"
// @uniform tiles: u32 = 1 [0, 5]
// @control tiles choice("4", "6", "8", "12", "18", "24") "Tiles across" in "Base"
// @uniform swatches: u32 = 0 [0, 1]
// @control swatches choice("By index", "Golden angle") "Swatches" in "Base"
// @uniform spacing: u32 = 0 [0, 1]
// @control spacing choice("Chart units", "Squashed square") "Spacing" in "Base"
// @uniform lattice: u32 = 0 [0, 1]
// @control lattice choice("Hexagons", "Square") "Lattice" in "Site blend"
// @uniform kernel: u32 = 0 [0, 5] baked
// @control kernel choice("vMF", "top 2", "top 3", "top 4", "top 6", "nearest") "Kernel" in "Site blend"
// @uniform sharpness: f32 = 3.0 [0.5, 20.0]
// @control sharpness slider "Sharpness" in "Site blend"
// @uniform space: u32 = 0 [0, 1] baked
// @control space choice("OKLab", "RGB") "Blend space" in "Site blend"
// @uniform sites: list<vec3<f32>, 32> = [(1.0, 0.0, 0.0), (-1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, -1.0, 0.0), (0.0, 0.0, 1.0), (0.0, 0.0, -1.0)]
// The plan is unclear here; chose to leave the sphere's two lists undrawn, as Shape n̂'s Site blend does, until the inspector has a list control.
// @control sites hidden "Sites"
// @uniform colours: list<vec3<f32>, 32> = [(0.75, 0.12, 0.0), (0.75, -0.12, 1.4695762e-17), (0.75, -0.06, 0.103923045), (0.75, 0.06, -0.103923045), (0.75, -0.06, -0.103923045), (0.75, 0.06, 0.103923045)]
// @control colours hidden "Colours"
// @uniform layer1_pattern: u32 = 0 [0, 10]
// @control layer1_pattern choice("None", "Grid lines", "Checkerboard", "Hexagon edges", "Triangle edges", "Brick edges", "Stripes along x", "Stripes along y", "Rings", "Site dots", "Cell edges") "Pattern" in "Layer 1"
// @uniform layer1_n: u32 = 1 [0, 5]
// @control layer1_n choice("4", "6", "8", "12", "18", "24") "Across" in "Layer 1"
// @uniform layer1_colour: u32 = 0 [0, 3]
// @control layer1_colour choice("Dark", "Light", "Black", "White") "Colour" in "Layer 1"
// @uniform layer1_opacity: f32 = 0.5 [0.0, 1.0]
// @control layer1_opacity slider "Opacity" in "Layer 1" format percent
// @uniform layer2_pattern: u32 = 0 [0, 10]
// @control layer2_pattern choice("None", "Grid lines", "Checkerboard", "Hexagon edges", "Triangle edges", "Brick edges", "Stripes along x", "Stripes along y", "Rings", "Site dots", "Cell edges") "Pattern" in "Layer 2"
// @uniform layer2_n: u32 = 1 [0, 5]
// @control layer2_n choice("4", "6", "8", "12", "18", "24") "Across" in "Layer 2"
// @uniform layer2_colour: u32 = 0 [0, 3]
// @control layer2_colour choice("Dark", "Light", "Black", "White") "Colour" in "Layer 2"
// @uniform layer2_opacity: f32 = 0.5 [0.0, 1.0]
// @control layer2_opacity slider "Opacity" in "Layer 2" format percent
// @uniform layer3_pattern: u32 = 0 [0, 10]
// @control layer3_pattern choice("None", "Grid lines", "Checkerboard", "Hexagon edges", "Triangle edges", "Brick edges", "Stripes along x", "Stripes along y", "Rings", "Site dots", "Cell edges") "Pattern" in "Layer 3"
// @uniform layer3_n: u32 = 1 [0, 5]
// @control layer3_n choice("4", "6", "8", "12", "18", "24") "Across" in "Layer 3"
// @uniform layer3_colour: u32 = 0 [0, 3]
// @control layer3_colour choice("Dark", "Light", "Black", "White") "Colour" in "Layer 3"
// @uniform layer3_opacity: f32 = 0.5 [0.0, 1.0]
// @control layer3_opacity slider "Opacity" in "Layer 3" format percent
// The target's home rectangle's height over its width on screen, and the view's window in chart units for the View
// frame (its centre, then its half-widths signed so that up and right on the screen are +s). The host writes the
// window; `aspect` stays 1, the app's home charts being square.
// @uniform aspect: f32 = 1.0 [0.01, 100.0]
// @control aspect hidden "Aspect"
// @uniform window: vec4<f32> = (0.5, 0.5, 0.5, 0.5)
// @control window hidden "View window"

// The calibrations, the constants register's `chart_slot_*` entries (render's chart_position_slot test holds them).
const CPS_SPHERE_L0: f32 = 0.64;
const CPS_SPHERE_L_SLOPE: f32 = 0.2;
const CPS_SPHERE_C: f32 = 0.095;
const CPS_PLANE_L: f32 = 0.75;
const CPS_PLANE_C: f32 = 0.095;
const CPS_SIMPLEX_L: f32 = 0.7;
const CPS_SIMPLEX_C: f32 = 0.15;
const CPS_HUE_L: f32 = 0.75;
const CPS_HUE_C: f32 = 0.1;
const CPS_INDEX_L: f32 = 0.72;
const CPS_INDEX_C: f32 = 0.08;
const CPS_TRI_L_UP: f32 = 0.75;
const CPS_TRI_L_DOWN: f32 = 0.69;
const CPS_GOLDEN_L: f32 = 0.72;
const CPS_GOLDEN_C: f32 = 0.09;
const CPS_LINE_HALF: f32 = 0.045;
const CPS_DOT_RADIUS: f32 = 0.13;
const CPS_TORUS_R_MAJOR: f32 = 0.074;
const CPS_TORUS_R_MINOR: f32 = 0.037;
const CPS_TORUS_L0: f32 = 0.7;
const CPS_TORUS_R_L: f32 = 0.12;

const CPS_PI: f32 = 3.14159265358979;
const CPS_TAU: f32 = 6.28318530717959;
const CPS_SQRT3: f32 = 1.73205080756888;
const CPS_EDGE: f32 = 1.0e38;
// render::chart_position::slot::EDGE_INSET, 2⁻¹⁶: f32 holds 1 − 2⁻¹⁶ below 1, where it would round 1 − 10⁻⁹ to 1.
const CPS_EDGE_INSET: f32 = 1.52587890625e-5;

// A point as the slot reads it: the quotient (0 plane, 1 sphere, 2 simplex), the chart units (±∞ where left) and s on a
// flat chart, n̂ on the sphere, the masses on the simplex.
struct CpsPoint {
    q: u32,
    u: vec2<f32>,
    s: vec2<f32>,
    n: vec3<f32>,
    m: vec3<f32>,
    left: vec2<f32>,
}

// A tile: its indices and a triangle's orientation.
struct CpsTile {
    i: i32,
    j: i32,
    o: i32,
}

// Whether `x` is ±∞ or a NaN, by its bits.
fn cpr_non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

fn cps_floor_i(x: f32) -> i32 { return i32(floor(x)); }
// `round` half up, as the twin's.
fn cps_round(x: f32) -> f32 { return floor(x + 0.5); }
fn cps_mod3(i: i32) -> i32 { return ((i % 3) + 3) % 3; }
fn cps_odd(i: i32) -> bool { return ((i % 2) + 2) % 2 == 1; }

// The 1D ramp: indigo, teal, yellow in OKLab.
fn cps_ramp(t_in: f32) -> vec3<f32> {
    let a = srgb_to_oklab(vec3<f32>(59.0, 47.0, 128.0) / 255.0);
    let b = srgb_to_oklab(vec3<f32>(33.0, 144.0, 141.0) / 255.0);
    let c = srgb_to_oklab(vec3<f32>(253.0, 231.0, 37.0) / 255.0);
    let t = clamp(t_in, 0.0, 1.0) * 2.0;
    let i = min(1.0, floor(t));
    let f = t - i;
    if (i < 1.0) { return a + (b - a) * f; }
    return b + (c - b) * f;
}

fn cps_hue(theta: f32) -> vec3<f32> {
    return vec3<f32>(CPS_HUE_L, CPS_HUE_C * cos(theta), CPS_HUE_C * sin(theta));
}

// The sphere's longitude in [0, 2π) and colatitude.
fn cps_lon(n: vec3<f32>) -> f32 {
    let t = atan2(n.y, n.x);
    return select(t, t + CPS_TAU, t < 0.0);
}
fn cps_colat(n: vec3<f32>) -> f32 { return acos(clamp(n.z, -1.0, 1.0)); }

fn cps_n_theta(n: u32) -> u32 { return 6u * max(1u, u32(cps_round(f32(n) / 6.0))); }
fn cps_rows(n: u32) -> u32 { return max(1u, u32(cps_round(f32(n) * uniforms.aspect))); }

// The home square's coordinate of a chart-unit `u`, ±∞ taking its edge inset by CPS_EDGE_INSET.
fn cps_at_edge(u: f32, left: f32) -> f32 {
    if (left > 0.0) { return 1.0 - CPS_EDGE_INSET; }
    if (left < 0.0) { return CPS_EDGE_INSET; }
    return u;
}

// The point's tile coordinates for spacing `n` (render::chart_position::slot::tile_xy).
fn cps_tile_xy(p: CpsPoint, n: u32, squashed: bool) -> vec2<f32> {
    let nf = f32(n);
    if (p.q == 1u) {
        let nt = f32(cps_n_theta(n));
        return vec2<f32>(cps_lon(p.n) / CPS_TAU * nt, cps_colat(p.n) / CPS_PI * nt / 2.0);
    }
    if (p.q == 2u) { return vec2<f32>(nf * (p.m.y + p.m.z / 2.0), nf * p.m.z * CPS_SQRT3 / 2.0); }
    if (squashed) { return clamp((p.s + 1.0) / 2.0, vec2<f32>(CPS_EDGE_INSET), vec2<f32>(1.0 - CPS_EDGE_INSET)) * nf; }
    let x = cps_at_edge(p.u.x, p.left.x);
    let y = cps_at_edge(p.u.y, p.left.y);
    return vec2<f32>(x * nf, y * f32(cps_rows(n)));
}

fn cps_hex_round(x: f32, y: f32) -> vec2<i32> {
    let big_r = 1.0 / CPS_SQRT3;
    let qf = (CPS_SQRT3 / 3.0 * x - y / 3.0) / big_r;
    let rf = (2.0 / 3.0 * y) / big_r;
    let sf = -qf - rf;
    var q = cps_round(qf);
    var r = cps_round(rf);
    let s = cps_round(sf);
    let dq = abs(q - qf);
    let dr = abs(r - rf);
    let ds = abs(s - sf);
    if (dq > dr && dq > ds) { q = -r - s; } else if (dr > ds) { r = -q - s; }
    return vec2<i32>(i32(q), i32(r));
}

// The tile of (X, Y) in tiling `t`, the node's `tiling` numbering.
fn cps_pattern(t: u32, x: f32, y: f32) -> CpsTile {
    if (t == 4u) { return CpsTile(cps_floor_i(x), 1, 0); }
    if (t == 5u) { return CpsTile(1, cps_floor_i(y), 0); }
    if (t == 3u) {
        let j = cps_floor_i(y);
        let i = cps_floor_i((x + f32(((j % 2) + 2) % 2)) / 2.0);
        return CpsTile(i - i32(ceil(f32(j) / 2.0)), j, 0);
    }
    if (t == 2u) {
        let jj = y / (CPS_SQRT3 / 2.0);
        let ii = x - jj / 2.0;
        let i = floor(ii);
        let j = floor(jj);
        return CpsTile(i32(i), i32(j), select(0, 1, (ii - i) + (jj - j) > 1.0));
    }
    if (t == 1u) {
        let h = cps_hex_round(x, y);
        return CpsTile(h.x, h.y, 0);
    }
    return CpsTile(cps_floor_i(x), cps_floor_i(y), 0);
}

// The Fibonacci cell point `i` of `count`.
fn cps_fib(i: u32, count: u32) -> vec3<f32> {
    let z = 1.0 - 2.0 * (f32(i) + 0.5) / f32(count);
    let r = sqrt(max(0.0, 1.0 - z * z));
    let t = CPS_PI * (3.0 - sqrt(5.0)) * f32(i);
    return vec3<f32>(r * cos(t), r * sin(t), z);
}

// The nearest Fibonacci cell point to `n` and its dot product.
fn cps_fib_near(n: vec3<f32>, count: u32) -> vec2<f32> {
    var best = 0u;
    var bd = -2.0;
    for (var i = 0u; i < 576u; i++) {
        if (i >= count) { break; }
        let d = dot(n, cps_fib(i, count));
        if (d > bd) { bd = d; best = i; }
    }
    return vec2<f32>(f32(best), bd);
}

// The golden-angle swatch of (i, j): its hue formed in integers, exact (render::chart_position::slot::golden).
fn cps_golden(i: i32, j: i32) -> vec3<f32> {
    let k = u32(((i * 7919 + j * 104729) % 500000 + 500000) % 500000);
    let a = ((((k * 190u) % 500000u) * 1000u) % 500000u + (k * 983u) % 500000u) % 500000u;
    let h = f32(a) * 72.0 / 100000.0 * CPS_PI / 180.0;
    return vec3<f32>(CPS_GOLDEN_L, CPS_GOLDEN_C * cos(h), CPS_GOLDEN_C * sin(h));
}

fn cps_swatch(golden: bool, i: i32, j: i32, o: i32) -> vec3<f32> {
    if (golden) { return cps_golden(2 * i + o, j); }
    return vec3<f32>(CPS_INDEX_L, CPS_INDEX_C * f32(cps_mod3(i) - 1), CPS_INDEX_C * f32(cps_mod3(j) - 1));
}

fn cps_tiles_across(at: u32) -> u32 {
    var t = array<u32, 6>(4u, 6u, 8u, 12u, 18u, 24u);
    return t[min(at, 5u)];
}

// The tiling the Palette takes on the point's quotient: the node's where the quotient offers it, else the quotient's
// first (render::chart_position::slot::offered_tilings).
fn cps_tiling(q: u32) -> u32 {
    let t = uniforms.tiling;
    if (q == 1u) { return select(6u, t, t == 4u || t == 5u || t == 6u || t == 7u); }
    if (q == 2u) { return select(2u, t, t == 2u || t == 4u || t == 5u); }
    return select(0u, t, t <= 5u);
}

fn cps_palette(p: CpsPoint) -> vec3<f32> {
    let n = cps_tiles_across(uniforms.tiles);
    let t = cps_tiling(p.q);
    let golden = uniforms.swatches == 1u;
    if (p.q == 1u && t == 7u) {
        return cps_golden(i32(cps_fib_near(p.n, n * n).x), 0);
    }
    var tile: CpsTile;
    if (p.q == 2u && (t == 4u || t == 5u)) {
        let at = select(p.m.z, p.m.y, t == 4u);
        let k = min(i32(n) - 1, cps_floor_i(at * f32(n)));
        tile = CpsTile(select(1, k, t == 4u), select(k, 1, t == 4u), 0);
    } else {
        let xy = cps_tile_xy(p, n, uniforms.spacing == 1u && p.q == 0u);
        tile = cps_pattern(select(t, 0u, t == 6u), xy.x, xy.y);
    }
    var lab = cps_swatch(golden, tile.i, tile.j, tile.o);
    if (!golden && t == 2u) { lab.x = select(CPS_TRI_L_DOWN, CPS_TRI_L_UP, tile.o == 1); }
    return lab;
}

// The Torus at the period position (X, Y).
fn cps_torus(xy: vec2<f32>) -> vec3<f32> {
    let th = CPS_TAU * (xy.x - floor(xy.x));
    let ph = CPS_TAU * (xy.y - floor(xy.y));
    let c = CPS_TORUS_R_MAJOR + CPS_TORUS_R_MINOR * cos(ph);
    return vec3<f32>(CPS_TORUS_L0 + CPS_TORUS_R_L * sin(ph), c * cos(th), c * sin(th));
}

// The one-to-one map of SM6's table.
fn cps_position(p: CpsPoint) -> vec3<f32> {
    if (p.q == 1u) { return vec3<f32>(CPS_SPHERE_L0 + CPS_SPHERE_L_SLOPE * p.n.z, CPS_SPHERE_C * p.n.x, CPS_SPHERE_C * p.n.y); }
    if (p.q == 2u) {
        var ab = vec2<f32>(0.0);
        for (var i = 0u; i < 3u; i++) {
            let h = CPS_TAU * f32(i) / 3.0 + 0.5;
            ab += p.m[i] * vec2<f32>(cos(h), sin(h));
        }
        return vec3<f32>(CPS_SIMPLEX_L, CPS_SIMPLEX_C * ab.x, CPS_SIMPLEX_C * ab.y);
    }
    return vec3<f32>(CPS_PLANE_L, CPS_PLANE_C * p.s.x, CPS_PLANE_C * p.s.y);
}

fn cps_gradient(p: CpsPoint) -> vec3<f32> {
    let g = uniforms.gradient;
    if (p.q == 0u) {
        if (g == 1u) {
            var reps = array<u32, 6>(1u, 2u, 3u, 4u, 6u, 8u);
            return cps_torus(cps_tile_xy(p, reps[min(uniforms.repeats, 5u)], false));
        }
        if (g == 2u) { return cps_ramp((p.s.x + 1.0) / 2.0); }
        if (g == 3u) { return cps_ramp((p.s.y + 1.0) / 2.0); }
        if (g == 4u) { return cps_ramp(length(p.s) / sqrt(2.0)); }
    } else if (p.q == 1u) {
        if (g == 2u) { return cps_hue(cps_lon(p.n)); }
        if (g == 3u) { return cps_ramp(cps_colat(p.n) / CPS_PI); }
    } else {
        if (g == 2u) { return cps_ramp(p.m.y); }
        if (g == 3u) { return cps_ramp(p.m.z); }
    }
    return cps_position(p);
}

// The sphere's Site blend: Shape n̂'s, its kernel and blend space written in by the same words.
fn cps_sphere_sites(n: vec3<f32>) -> vec3<f32> {
    let count = min(uniforms.sites.count, uniforms.colours.count);
    if (count == 0u) { return PRESENT_INVALID; }
    var d: array<f32, 32>;
    for (var i = 0u; i < 32u; i++) {
        if (i >= count) { break; }
        d[i] = dot(n, uniforms.sites.items[i].xyz);
    }
    var w: array<f32, 32>;
    uniforms.kernel.weights
    uniforms.space.mean
    return rgb;
}

// A flat Site blend: the 5 × 5 lattice sites round the point, flat distance, Shape n̂'s kernel and blend space.
fn cps_flat_sites(p: CpsPoint) -> vec3<f32> {
    let n = cps_tiles_across(uniforms.tiles);
    let xy = cps_tile_xy(p, n, false);
    let golden = uniforms.swatches == 1u;
    let count = 25u;
    var d: array<f32, 32>;
    var site_colours: array<vec3<f32>, 32>;
    var at = 0u;
    if (uniforms.lattice == 0u) {
        let h = cps_hex_round(xy.x, xy.y);
        for (var dq = -2; dq <= 2; dq++) {
            for (var dr = -2; dr <= 2; dr++) {
                let q = h.x + dq;
                let r = h.y + dr;
                let c = vec2<f32>(f32(q) + f32(r) / 2.0, f32(r) * CPS_SQRT3 / 2.0);
                let e = xy - c;
                d[at] = -dot(e, e);
                site_colours[at] = cps_swatch(golden, q, r, 0);
                at++;
            }
        }
    } else {
        let i0 = cps_floor_i(xy.x);
        let j0 = cps_floor_i(xy.y);
        for (var di = -2; di <= 2; di++) {
            for (var dj = -2; dj <= 2; dj++) {
                let i = i0 + di;
                let j = j0 + dj;
                let e = xy - vec2<f32>(f32(i) + 0.5, f32(j) + 0.5);
                d[at] = -dot(e, e);
                site_colours[at] = cps_swatch(golden, i, j, 0);
                at++;
            }
        }
    }
    var w: array<f32, 32>;
    uniforms.kernel.weights
    uniforms.space.mean_local
    return rgb;
}

// Whether layer pattern `pat` (the node's numbering) at spacing `n` is in band at `p`.
fn cps_in_band(p: CpsPoint, pat: u32, n: u32) -> bool {
    if (p.q == 1u && (pat == 9u || pat == 10u)) {
        let count = n * n;
        let sp = sqrt(4.0 * CPS_PI / f32(count));
        let near = cps_fib_near(p.n, count);
        if (pat == 9u) { return acos(min(1.0, near.y)) < CPS_DOT_RADIUS * sp; }
        let a = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(p.n.z) < 0.9);
        let t1 = normalize(cross(p.n, a));
        let t2 = cross(p.n, t1);
        let e = CPS_LINE_HALF * sp;
        var offs = array<vec2<f32>, 4>(vec2<f32>(e, 0.0), vec2<f32>(-e, 0.0), vec2<f32>(0.0, e), vec2<f32>(0.0, -e));
        for (var k = 0u; k < 4u; k++) {
            let m = normalize(p.n + offs[k].x * t1 + offs[k].y * t2);
            if (cps_fib_near(m, count).x != near.x) { return true; }
        }
        return false;
    }
    let xy = cps_tile_xy(p, n, uniforms.spacing == 1u && p.q == 0u);
    let lw = CPS_LINE_HALF;
    if (pat == 1u) { return abs(xy.x - cps_round(xy.x)) < lw || abs(xy.y - cps_round(xy.y)) < lw; }
    if (pat == 2u) { return cps_odd(cps_floor_i(xy.x) + cps_floor_i(xy.y)); }
    if (pat == 6u) { return cps_odd(cps_floor_i(xy.x)); }
    if (pat == 7u) { return cps_odd(cps_floor_i(xy.y)); }
    if (pat == 9u) { return length(xy - floor(xy) - 0.5) < CPS_DOT_RADIUS; }
    if (pat == 8u) {
        var centre = p;
        centre.u = vec2<f32>(0.5);
        centre.left = vec2<f32>(0.0);
        centre.m = vec3<f32>(1.0 / 3.0);
        let c = cps_tile_xy(centre, n, false);
        let r = length(xy - c);
        return abs(r - cps_round(r)) < lw;
    }
    if (pat >= 3u && pat <= 5u) {
        let t = pat - 2u;
        let a = cps_pattern(t, xy.x, xy.y);
        var offs = array<vec2<f32>, 4>(vec2<f32>(lw, 0.0), vec2<f32>(-lw, 0.0), vec2<f32>(0.0, lw), vec2<f32>(0.0, -lw));
        for (var k = 0u; k < 4u; k++) {
            let b = cps_pattern(t, xy.x + offs[k].x, xy.y + offs[k].y);
            if (b.i != a.i || b.j != a.j || b.o != a.o) { return true; }
        }
    }
    return false;
}

// Whether the quotient offers layer pattern `pat`: on the sphere its own, no flat tile edges and no rings.
fn cps_offered(q: u32, pat: u32) -> bool {
    if (pat == 0u) { return false; }
    if (q == 1u) { return pat == 1u || pat == 2u || pat == 6u || pat == 7u || pat == 9u || pat == 10u; }
    return pat != 10u;
}

fn cps_layer_lab(c: u32) -> vec3<f32> {
    var l = array<f32, 4>(0.25, 0.96, 0.08, 1.0);
    return vec3<f32>(l[min(c, 3u)], 0.0, 0.0);
}

// Layer slot `k`'s pattern, spacing, colour and opacity.
fn cps_layer(k: u32) -> vec4<f32> {
    if (k == 0u) { return vec4<f32>(f32(uniforms.layer1_pattern), f32(uniforms.layer1_n), f32(uniforms.layer1_colour), uniforms.layer1_opacity); }
    if (k == 1u) { return vec4<f32>(f32(uniforms.layer2_pattern), f32(uniforms.layer2_n), f32(uniforms.layer2_colour), uniforms.layer2_opacity); }
    return vec4<f32>(f32(uniforms.layer3_pattern), f32(uniforms.layer3_n), f32(uniforms.layer3_colour), uniforms.layer3_opacity);
}

// The slot: the base, then each layer in order, mixed in OKLab where in band. The base is kept as it is where no layer
// is in band, so the sphere's Site blend is Shape n̂'s to the bit.
fn cps_slot(p: CpsPoint) -> vec3<f32> {
    var lab = vec3<f32>(0.0);
    var rgb = vec3<f32>(0.0);
    var linear = false;
    if (uniforms.base == 1u) {
        linear = true;
        if (p.q == 1u) { rgb = cps_sphere_sites(p.n); } else { rgb = cps_flat_sites(p); }
    } else if (uniforms.base == 2u) {
        lab = cps_palette(p);
    } else {
        lab = cps_gradient(p);
    }
    for (var k = 0u; k < 3u; k++) {
        let l = cps_layer(k);
        let pat = u32(l.x);
        if (!cps_offered(p.q, pat) || l.w == 0.0) { continue; }
        if (!cps_in_band(p, pat, cps_tiles_across(u32(l.y)))) { continue; }
        if (linear) { lab = linear_to_oklab(rgb); linear = false; }
        lab = lab * (1.0 - l.w) + cps_layer_lab(u32(l.z)) * l.w;
    }
    if (linear) { return rgb; }
    return oklab_to_linear(lab);
}

// Axis `k` of a flat field compacted in its frame (render::chart_position::compact).
fn cps_compact(f: vec4<f32>, k: u32, bounded: bool) -> f32 {
    let u = f[k];
    if (abs(u) >= CPS_EDGE) {
        // In the View frame the limit of tanh((u − c)/h): the half-width is signed.
        if (f.z == 1.0) { return sign(u) * select(1.0, -1.0, uniforms.window[k + 2u] < 0.0); }
        return sign(u);
    }
    if (f.z == 1.0) { return tanh((u - uniforms.window[k]) / uniforms.window[k + 2u]); }
    if (bounded) { return 2.0 * u - 1.0; }
    return tanh(2.0 * u - 1.0);
}

fn cps_simplex_edge(u: f32) -> f32 {
    if (u >= CPS_EDGE) { return 1.0 - CPS_EDGE_INSET; }
    if (u <= -CPS_EDGE) { return CPS_EDGE_INSET; }
    return u;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    let f = ctx.inputs[0];
    if (cpr_non_finite(f.x) || cpr_non_finite(f.y) || cpr_non_finite(f.z) || cpr_non_finite(f.w) || f.w < 0.0) {
        note_non_finite();
        return PRESENT_INVALID;
    }
    let code = u32(f.w);
    let status = code % 16u;
    let quotient = code / 16u;
    if (status == 4u) { return canvas_background(); }
    if (status == 3u) { return PRESENT_INVALID; }
    if (status == 6u) { return dbg_srgb8(vec3<u32>(62u, 58u, 66u)); }
    if (status == 7u) { return dbg_srgb8(vec3<u32>(44u, 50u, 58u)); }
    if (status == 5u) { return uniforms.ended; }
    var p: CpsPoint;
    if (quotient == 1u) {
        p.q = 1u;
        p.n = f.xyz;
    } else {
        p.q = select(0u, 2u, quotient == 2u);
        p.left = vec2<f32>(select(0.0, sign(f.x), abs(f.x) >= CPS_EDGE), select(0.0, sign(f.y), abs(f.y) >= CPS_EDGE));
        p.u = f.xy;
        p.s = vec2<f32>(cps_compact(f, 0u, p.q == 2u), cps_compact(f, 1u, p.q == 2u));
        // A left axis takes the simplex's edge before the masses are formed (render::chart_position::simplex_edge).
        let uv = vec2<f32>(cps_simplex_edge(f.x), cps_simplex_edge(f.y));
        let y = (1.0 - uv.x) * uv.y;
        p.m = vec3<f32>((1.0 - uv.x) - y, uv.x, y);
    }
    return cps_slot(p);
}
