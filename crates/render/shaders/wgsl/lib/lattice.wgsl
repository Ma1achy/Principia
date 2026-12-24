// Lattice classifiers on the polar angle and the azimuth: each 0 or 1. They call `fields_nhat.wgsl`'s angles and
// `noise.wgsl`'s hash. The CPU twin is `crates/render/src/colour/scalar_field.rs`.

// The cell of the direction and the place in it: `f` cells from pole to pole, and as many around, from -x, but an even
// number. An odd number of alternating columns meets itself at the azimuth's seam, two alike side by side.
struct LatticeCell {
    at: vec2<i32>,
    place: vec2<f32>,
}

fn lattice_cell(n: vec3<f32>, f: u32) -> LatticeCell {
    let around = f + f % 2u;
    let g = vec2<f32>(nhat_polar(n) * f32(f), fract(nhat_azimuth(n) + 0.5) * f32(around));
    // The south pole, and an azimuth that rounds up to a whole turn, are in the last cell.
    let c = min(floor(g), vec2<f32>(f32(f), f32(around)) - 1.0);
    return LatticeCell(vec2<i32>(c), g - c);
}

fn lattice_checkers(n: vec3<f32>, f: u32) -> f32 {
    let c = lattice_cell(n, f).at;
    return f32((c.x + c.y) & 1);
}

// 1 where cos(fθ) > 0, half a stripe at each pole.
fn lattice_latitude(n: vec3<f32>, f: u32) -> f32 {
    return f32((i32(floor(nhat_polar(n) * f32(f) + 0.5)) + 1) & 1);
}

// 1 where sin(fφ) > 0: f pairs of stripes, so no seam at any f.
fn lattice_longitude(n: vec3<f32>, f: u32) -> f32 {
    return select(0.0, 1.0, fract(nhat_azimuth(n) * f32(f)) < 0.5);
}

// Each cell split along one of its diagonals, which one by the cell's hash.
fn lattice_truchet(n: vec3<f32>, f: u32) -> f32 {
    let c = lattice_cell(n, f);
    let up = noise_hash(vec3<i32>(c.at, 0)) > 0.5;
    let first = select(c.place.x < c.place.y, c.place.x + c.place.y < 1.0, up);
    return select(1.0, 0.0, first);
}
