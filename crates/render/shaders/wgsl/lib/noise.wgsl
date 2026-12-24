// Value noise in 3-D: read at a point of the sphere it has no seam and no pole. The CPU twin is
// `crates/render/src/colour/scalar_field.rs`.

// A lattice point's value in [0, 1).
// Integers, not the usual fract(sin(x) · 43758): that keeps only the bits of sin a backend is free to choose.
fn noise_hash(p: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(p);
    var h = (u.x * 0x8da6b343u) ^ (u.y * 0xd8163841u) ^ (u.z * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32((h ^ (h >> 15u)) >> 8u) / 16777216.0;
}

// The lattice's values blended by the smoothstep of the place in the cell.
fn noise_value(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = mix(noise_hash(i), noise_hash(i + vec3<i32>(1, 0, 0)), s.x);
    let b = mix(noise_hash(i + vec3<i32>(0, 1, 0)), noise_hash(i + vec3<i32>(1, 1, 0)), s.x);
    let c = mix(noise_hash(i + vec3<i32>(0, 0, 1)), noise_hash(i + vec3<i32>(1, 0, 1)), s.x);
    let d = mix(noise_hash(i + vec3<i32>(0, 1, 1)), noise_hash(i + vec3<i32>(1, 1, 1)), s.x);
    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

// Four octaves, each twice as fine and half as strong, over their total weight: in [0, 1).
fn noise_octaves(n: vec3<f32>, f: f32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var g = 1.6 * f;
    for (var o = 0u; o < 4u; o++) {
        sum += amp * noise_value(g * n);
        amp *= 0.5;
        g *= 2.0;
    }
    return sum / 1.875;
}
