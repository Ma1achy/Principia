// The fragment's table route (render::table_route): the CPU backwards table's words, searched, and the Newton steps
// that refine its answer on the chart's generated forward code. Hand-written, not a translation: it calls the
// translation's `frag_decode`, `frag_encode` and the read side's `shape`, which a module places before it.

@group(2) @binding(4) var<storage, read> tbl: array<u32>;

fn tbl_f(i: u32) -> f32 { return bitcast<f32>(tbl[i]); }

fn tbl_finite(x: f32) -> bool { return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u; }

struct TblFound {
    node: u32,
    d2: f32,
    ok: bool,
    reversed: bool,
}

// The key cell of `q`: its projection on the two axes, cut into `keys × keys` cells, clamped at the box's edge.
fn tbl_cell(q: array<f32, 9>) -> u32 {
    let g = tbl[6];
    let keys = tbl[1];
    var xy = vec2<u32>(0u);
    for (var a = 0u; a < 2u; a++) {
        var d: array<f32, 9>;
        for (var k = 0u; k < 9u; k++) { d[k] = q[k] - tbl_f(g + k); }
        var p = 0.0;
        for (var k = 0u; k < 9u; k++) { p += d[k] * tbl_f(g + 9u + 9u * a + k); }
        let low = tbl_f(g + 27u + a);
        let span = tbl_f(g + 29u + a);
        var c = 0u;
        if (span > 0.0) {
            c = min(u32(max((p - low) / span * f32(keys), 0.0)), keys - 1u);
        }
        xy[a] = c;
    }
    return xy.y * keys + xy.x;
}

// The nearest node of bucket `cell` and `*best`: the least squared distance, the lowest node on a tie.
fn tbl_bucket(q: array<f32, 9>, cell: u32, best: ptr<function, TblFound>) {
    let a = tbl[tbl[3] + cell];
    let b = tbl[tbl[3] + cell + 1u];
    for (var i = a; i < b; i++) {
        let k = tbl[tbl[4] + i];
        let o = tbl[2] + k * 10u;
        if (tbl[o + 9u] == 0u) { continue; }
        var d = 0.0;
        for (var c = 0u; c < 9u; c++) {
            let x = q[c] - tbl_f(o + c);
            d += x * x;
        }
        if (!(*best).ok || d < (*best).d2 || (d == (*best).d2 && k < (*best).node)) {
            *best = TblFound(k, d, true, false);
        }
    }
}

// The baked route (`scan` 0) or the `scan × scan` cells about the key cell, the baked answer where none holds a node.
fn tbl_find_one(q: array<f32, 9>, scan: u32) -> TblFound {
    let keys = tbl[1];
    let cell = tbl_cell(q);
    var best = TblFound(0u, 0.0, false, false);
    if (scan > 0u) {
        let cx = cell % keys;
        let cy = cell / keys;
        let x0 = min(select(0u, cx - scan / 2u, cx > scan / 2u), select(0u, keys - scan, keys > scan));
        let y0 = min(select(0u, cy - scan / 2u, cy > scan / 2u), select(0u, keys - scan, keys > scan));
        let x1 = min(x0 + scan, keys);
        let y1 = min(y0 + scan, keys);
        for (var y = y0; y < y1; y++) {
            for (var x = x0; x < x1; x++) {
                tbl_bucket(q, y * keys + x, &best);
            }
        }
    }
    if (!best.ok) {
        tbl_bucket(q, tbl[tbl[5] + cell], &best);
    }
    return best;
}

// The nearer of `q` and its time reverse (the momenta negated), the direct on a tie.
fn tbl_find(q: array<f32, 9>, scan: u32) -> TblFound {
    var rev = q;
    for (var k = 5u; k < 9u; k++) { rev[k] = -q[k]; }
    let direct = tbl_find_one(q, scan);
    var reverse = tbl_find_one(rev, scan);
    if (direct.ok && reverse.ok && reverse.d2 < direct.d2) {
        reverse.reversed = true;
        return reverse;
    }
    return direct;
}

// The nine block coordinates of a canonical state (kernel::encode::place::blocks).
fn tbl_blocks(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> array<f32, 9> {
    let w1 = m.y / (m.x + m.y);
    let n = shape(r, m);
    let p2 = p[2];
    var o: array<f32, 9>;
    o[0] = log(m.y) - log(m.x);
    o[1] = log(m.z) - log(m.x);
    o[2] = n.x;
    o[3] = n.y;
    o[4] = n.z;
    o[5] = p[1].x + w1 * p2.x;
    o[6] = p[1].y + w1 * p2.y;
    o[7] = p2.x;
    o[8] = p2.y;
    return o;
}

struct TblForward {
    v: array<f32, 9>,
    ok: bool,
}

// The chart's forward map at `uv` in the block coordinates: the generated decode, then the blocks.
fn tbl_forward(uv: vec2<f32>) -> TblForward {
    let d = frag_decode(uv);
    var o: TblForward;
    o.v = tbl_blocks(d.m, d.r, d.p);
    o.ok = d.tag == 0u;
    for (var k = 0u; k < 9u; k++) { o.ok = o.ok && tbl_finite(o.v[k]); }
    return o;
}

struct TblRefined {
    uv: vec2<f32>,
    res2: f32,
}

// `steps` Gauss–Newton steps from `seed` toward the block vector `q`, the slopes central differences of step `h`. A
// step that cannot be taken (the decode degenerate or non-finite, `JᵀJ` singular) keeps the point.
fn tbl_newton(q: array<f32, 9>, seed: vec2<f32>, steps: u32, h: f32) -> TblRefined {
    var x = seed;
    for (var s = 0u; s < steps; s++) {
        let f0 = tbl_forward(x);
        let up = tbl_forward(x + vec2<f32>(h, 0.0));
        let um = tbl_forward(x - vec2<f32>(h, 0.0));
        let vp = tbl_forward(x + vec2<f32>(0.0, h));
        let vm = tbl_forward(x - vec2<f32>(0.0, h));
        if (!(f0.ok && up.ok && um.ok && vp.ok && vm.ok)) { break; }
        var a11 = 0.0;
        var a12 = 0.0;
        var a22 = 0.0;
        var g1 = 0.0;
        var g2 = 0.0;
        for (var k = 0u; k < 9u; k++) {
            let ju = (up.v[k] - um.v[k]) / (2.0 * h);
            let jv = (vp.v[k] - vm.v[k]) / (2.0 * h);
            let r = f0.v[k] - q[k];
            a11 += ju * ju;
            a12 += ju * jv;
            a22 += jv * jv;
            g1 += ju * r;
            g2 += jv * r;
        }
        let det = a11 * a22 - a12 * a12;
        if (!(det > 0.0)) { break; }
        let d1 = -(a22 * g1 - a12 * g2) / det;
        let d2 = -(a11 * g2 - a12 * g1) / det;
        if (!(tbl_finite(d1) && tbl_finite(d2))) { break; }
        x = x + vec2<f32>(d1, d2);
    }
    var o: TblRefined;
    o.uv = x;
    o.res2 = 0.0;
    let f = tbl_forward(x);
    if (f.ok) {
        for (var k = 0u; k < 9u; k++) {
            let r = f.v[k] - q[k];
            o.res2 += r * r;
        }
    } else {
        o.res2 = bitcast<f32>(0x7fc00000u);
    }
    return o;
}

struct TblPlaced {
    uv: vec2<f32>,
    res2: f32,
    node: u32,
    d2: f32,
    reversed: bool,
    ok: bool,
}

// Where the state with block vector `q` is on the chart: the table's node, then `steps` Newton steps on the chart's
// forward code (none: the table alone, the node's own point, which is also the answer where the chart has no forward
// code).
fn tbl_place(q: array<f32, 9>, scan: u32, steps: u32) -> TblPlaced {
    var o: TblPlaced;
    let f = tbl_find(q, scan);
    o.ok = f.ok;
    o.node = f.node;
    o.d2 = f.d2;
    o.reversed = f.reversed;
    if (!f.ok) { return o; }
    let side = f32(tbl[0]);
    let seed = vec2<f32>((f32(f.node % tbl[0]) + 0.5) / side, (f32(f.node / tbl[0]) + 0.5) / side);
    var goal = q;
    if (f.reversed) {
        for (var k = 5u; k < 9u; k++) { goal[k] = -q[k]; }
    }
    let r = tbl_newton(goal, seed, steps, tbl_f(8));
    o.uv = r.uv;
    o.res2 = r.res2;
    return o;
}

// The block vector of the canonical form of sample `i`'s state in the test region (render::table_route::Packed::with_queries).
fn tbl_query_blocks(i: u32) -> array<f32, 9> {
    let o = tbl[7] + i * 16u;
    let m = vec3<f32>(tbl_f(o), tbl_f(o + 1u), tbl_f(o + 2u));
    var r: array<vec2<f32>, 3>;
    var p: array<vec2<f32>, 3>;
    for (var b = 0u; b < 3u; b++) {
        r[b] = vec2<f32>(tbl_f(o + 3u + 2u * b), tbl_f(o + 4u + 2u * b));
        p[b] = vec2<f32>(tbl_f(o + 9u + 2u * b), tbl_f(o + 10u + 2u * b));
    }
    let c = frag_encode(m, r, p).canonical;
    return tbl_blocks(c.m, c.r, c.p);
}
