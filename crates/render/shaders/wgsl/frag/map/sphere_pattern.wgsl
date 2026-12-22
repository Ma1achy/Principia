// A pattern on the sphere as a number in [0, 1], from the direction wired in: a coordinate of it, a stripe or check of
// those, a spherical harmonic, three crossed waves, or value noise.
// @name Sphere pattern
// @group Value
// @about A pattern on the shape sphere.
// @maps n̂
// @glyph name
// @mode 11
// @input n
// @port n "Direction" accepts vector | position required
// @uniform pattern: u32 = 0 [0, 8]
// @control pattern choice("n_z", "polar angle θ", "azimuth φ", "checkers", "latitude stripes", "longitude stripes", "harmonic Yℓm", "Turing waves", "Perlin noise") "Pattern" in "Pattern"
// @uniform frequency: u32 = 6 [1, 16]
// @control frequency stepper "Frequency" in "Pattern"
// @uniform harmonic: u32 = 2 [0, 8]
// @control harmonic choice("1, 0", "2, -2", "2, -1", "2, 0", "2, 1", "2, 2", "3, 0", "3, 2", "3, 3") "ℓ, m" in "Pattern"
fn harmonic(k: u32, n: vec3<f32>) -> f32 {
    let xx = n.x * n.x;
    let yy = n.y * n.y;
    let zz = n.z * n.z;
    switch k {
        case 0u: { return 0.4886 * n.z; }
        case 1u: { return 1.0926 * n.x * n.y; }
        case 2u: { return 1.0926 * n.y * n.z; }
        case 3u: { return 0.3154 * (2.0 * zz - xx - yy); }
        case 4u: { return 1.0926 * n.x * n.z; }
        case 5u: { return 0.5463 * (xx - yy); }
        case 6u: { return 0.373 * n.z * (2.0 * zz - 3.0 * (xx + yy)); }
        case 7u: { return 1.445 * (xx - yy) * n.z; }
        default: { return 0.59 * n.x * (xx - 3.0 * yy); }
    }
}

// Integers, not the usual fract(sin(x) · 43758): that keeps only the bits of sin a backend is free to choose.
fn lattice(p: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(p);
    var h = (u.x * 0x8da6b343u) ^ (u.y * 0xd8163841u) ^ (u.z * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32((h ^ (h >> 15u)) >> 8u) / 16777216.0;
}

fn noise(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let s = f * f * (3.0 - 2.0 * f);
    let at = array<f32, 4>(
        mix(lattice(i), lattice(i + vec3<i32>(1, 0, 0)), s.x),
        mix(lattice(i + vec3<i32>(0, 1, 0)), lattice(i + vec3<i32>(1, 1, 0)), s.x),
        mix(lattice(i + vec3<i32>(0, 0, 1)), lattice(i + vec3<i32>(1, 0, 1)), s.x),
        mix(lattice(i + vec3<i32>(0, 1, 1)), lattice(i + vec3<i32>(1, 1, 1)), s.x),
    );
    return mix(mix(at[0], at[1], s.y), mix(at[2], at[3], s.y), s.z);
}

// sin(2πx), its argument reduced to one turn first: WGSL bounds the error of sin only near 0.
fn wave(x: f32) -> f32 { return sin(6.2831855 * (x - round(x))); }

fn value(ctx: Ctx) -> f32 {
    let n = ctx.inputs[0].xyz;
    if (!is_finite(n.x) || !is_finite(n.y) || !is_finite(n.z)) { note_non_finite(); return canonical_nan(); }
    let pole = n.x == 0.0 && n.y == 0.0;
    let theta = select(atan2(length(n.xy), n.z) / 3.1415927, select(0.0, 1.0, n.z < 0.0), pole);
    // The azimuth from -x, in turns; at a pole, which has none, half a turn.
    var phi = 0.5;
    if (!pole) { phi = atan2(n.y, n.x) / 6.2831855 + 0.5; }
    let f = f32(uniforms.frequency);
    let lat = u32(max(floor(theta * f), 0.0));
    let lon = u32(max(floor(phi * f), 0.0));
    switch uniforms.pattern {
        case 0u: { return clamp(0.5 * (n.z + 1.0), 0.0, 1.0); }
        case 1u: { return clamp(theta, 0.0, 1.0); }
        case 2u: { return fract(phi + 0.5); }
        case 3u: { return f32((lat + lon) % 2u); }
        case 4u: { return f32(lat % 2u); }
        case 5u: { return f32(lon % 2u); }
        case 6u: { return clamp(harmonic(uniforms.harmonic, n) / 2.8 + 0.5, 0.0, 1.0); }
        case 7u: {
            let g = 0.6 * f;
            let w = wave(g * n.x) + wave(g * (0.5 * n.x + 0.866 * n.y)) + wave(g * (0.5 * n.x - 0.866 * n.y));
            return clamp(w / 6.0 + 0.5, 0.0, 1.0);
        }
        default: {
            var sum = 0.0;
            var amp = 1.0;
            var g = 1.6 * f;
            for (var o = 0u; o < 4u; o++) {
                sum += amp * noise(g * n);
                amp *= 0.5;
                g *= 2.0;
            }
            return sum / 1.875;
        }
    }
}
