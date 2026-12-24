// Fields of the shape direction n̂, a unit vector: each a number in [0, 1]. Placed only in a stain whose nodes call one
// (`render::colour::scalar_field::library`), so any node may. The CPU twin is `crates/render/src/colour/scalar_field.rs`.

// Whether every component of the direction is a number.
fn nhat_finite(n: vec3<f32>) -> bool { return is_finite(n.x) && is_finite(n.y) && is_finite(n.z); }

// n_z from the south pole, 0, to the north, 1.
fn nhat_height(n: vec3<f32>) -> f32 { return clamp(0.5 * (n.z + 1.0), 0.0, 1.0); }

// The angle from the north pole over π. Not acos: it loses half its digits at the poles.
fn nhat_polar(n: vec3<f32>) -> f32 {
    if (n.x == 0.0 && n.y == 0.0) { return select(0.0, 1.0, n.z < 0.0); }
    return clamp(atan2(length(n.xy), n.z) / 3.1415927, 0.0, 1.0);
}

// The azimuth from +x in turns, in [0, 1); a pole, which has none, reads 0.
fn nhat_azimuth(n: vec3<f32>) -> f32 {
    // atan2(0, 0) is anything a backend likes.
    if (n.x == 0.0 && n.y == 0.0) { return 0.0; }
    return fract(atan2(n.y, n.x) / 6.2831855);
}

// The real spherical harmonic Yℓm over its largest magnitude, in [-1, 1]; k counts (ℓ, m) from (1, -1) with m fastest.
// Positive m goes with cos(mφ), negative with sin(|m|φ), no Condon–Shortley sign.
fn nhat_harmonic(k: u32, n: vec3<f32>) -> f32 {
    let c2 = n.x * n.x - n.y * n.y;
    let s2 = 2.0 * n.x * n.y;
    let z2 = n.z * n.z;
    switch k {
        case 0u: { return n.y; }
        case 1u: { return n.z; }
        case 2u: { return n.x; }
        case 3u: { return s2; }
        case 4u: { return 2.0 * n.y * n.z; }
        case 5u: { return 1.5 * z2 - 0.5; }
        case 6u: { return 2.0 * n.x * n.z; }
        case 7u: { return c2; }
        case 8u: { return n.y * (3.0 * n.x * n.x - n.y * n.y); }
        // (3√3/2) and, below, 3√15/16: one over the largest magnitude of each polynomial on the sphere.
        case 9u: { return 2.5980762 * s2 * n.z; }
        case 10u: { return 0.72618437 * n.y * (5.0 * z2 - 1.0); }
        case 11u: { return n.z * (2.5 * z2 - 1.5); }
        case 12u: { return 0.72618437 * n.x * (5.0 * z2 - 1.0); }
        case 13u: { return 2.5980762 * c2 * n.z; }
        default: { return n.x * (n.x * n.x - 3.0 * n.y * n.y); }
    }
}

// sin(2πx), its argument reduced to one turn first: WGSL bounds the error of sin only near 0.
fn nhat_wave(x: f32) -> f32 { return sin(6.2831855 * (x - round(x))); }

// The mean of three plane waves whose directions are 60° apart in the equator's plane, `f` of the pattern's cells
// across, from -1 to 1 onto [0, 1].
fn nhat_waves(n: vec3<f32>, f: f32) -> f32 {
    let g = 0.6 * f;
    let w = nhat_wave(g * n.x) + nhat_wave(g * (0.5 * n.x + 0.8660254 * n.y)) + nhat_wave(g * (0.5 * n.x - 0.8660254 * n.y));
    return clamp(w / 6.0 + 0.5, 0.0, 1.0);
}
