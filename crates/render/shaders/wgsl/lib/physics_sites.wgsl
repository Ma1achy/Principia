// The special configurations of three bodies of masses m as directions on the mass-weighted shape sphere: where the read
// side's `shape` takes each, in closed form. They read only the ratios of the masses, and move with them. The CPU twin is `crates/render/src/colour/scalar_field.rs`.

fn site_masses_ok(m: vec3<f32>) -> bool { return nhat_finite(m) && m.x > 0.0 && m.y > 0.0 && m.z > 0.0; }

// The collision of pair k, the two bodies that are not body k. All three are on the equator.
fn landmark_collision(m: vec3<f32>, k: u32) -> vec3<f32> {
    if (k == 2u) { return vec3<f32>(-1.0, 0.0, 0.0); }
    let total = m.x + m.y + m.z;
    let v = 2.0 * sqrt(m.x * m.y * m.z * total);
    if (k == 0u) {
        return vec3<f32>(m.y * total - m.x * m.z, v, 0.0) / ((m.x + m.y) * (m.y + m.z));
    }
    return vec3<f32>(m.x * total - m.y * m.z, -v, 0.0) / ((m.x + m.y) * (m.x + m.z));
}

// The equilateral triangle, bodies 0 → 1 → 2 anticlockwise for `side` 1, clockwise for −1. It is at the pole only at
// equal masses: don't write (0, 0, ±1).
fn landmark_lagrange(m: vec3<f32>, side: f32) -> vec3<f32> {
    let total = m.x + m.y + m.z;
    let pairs = m.x * m.y + m.y * m.z + m.z * m.x;
    let inner = m.x + m.y;
    let root = sqrt(m.x * m.y * m.z * total);
    let u = m.x * m.y * total - m.z * (m.x * m.x + m.x * m.y + m.y * m.y);
    return vec3<f32>(u / inner, root * (m.x - m.y) / inner, side * 1.7320508 * root) / pairs;
}

// Euler's quintic: three bodies on a line in the order a, b, c turn as one where the ratio x of the distance b–c to a–b
// is the positive root, the only one, of
//   (a+b)x⁵ + (3a+2b)x⁴ + (3a+b)x³ = (b+3c)x² + (2b+3c)x + (b+c).
// Newton on ln(left/right) as a function of ln x, whose slope lies between 1 and 5 at every x: four steps from x = 1
// reach the last bit of an f64 for mass ratios down to 10⁻⁹. Don't take Newton on the polynomial itself: from x = 1 it
// can step past 0.
fn landmark_euler_ratio(a: f32, b: f32, c: f32) -> f32 {
    var x = 1.0;
    for (var i = 0u; i < 4u; i++) {
        let l = vec3<f32>(3.0 * a + b, (3.0 * a + 2.0 * b) * x, (a + b) * x * x);
        let r = vec3<f32>(b + c, (2.0 * b + 3.0 * c) * x, (b + 3.0 * c) * x * x);
        let left = l.x + l.y + l.z;
        let right = r.x + r.y + r.z;
        let slope = 3.0 + (l.y + 2.0 * l.z) / left - (r.y + 2.0 * r.z) / right;
        x *= exp(log(right / (left * x * x * x)) / slope);
    }
    return x;
}

// The direction of three bodies on a line at the places x: on the equator, at twice the angle whose tangent is t, the
// third body's distance from the centre of the first two over their own, weighted by the masses.
fn site_on_line(m: vec3<f32>, x: vec3<f32>) -> vec3<f32> {
    let far = (m.x + m.y) * x.z - m.x * x.x - m.y * x.y;
    let t = far / (x.y - x.x) * sqrt(m.z / (m.x * m.y * (m.x + m.y + m.z)));
    return vec3<f32>(1.0 - t * t, 2.0 * t, 0.0) / (1.0 + t * t);
}

// Euler's collinear configuration with body j between the other two.
fn landmark_euler(m: vec3<f32>, j: u32) -> vec3<f32> {
    if (j == 0u) { return site_on_line(m, vec3<f32>(1.0, 0.0, 1.0 + landmark_euler_ratio(m.y, m.x, m.z))); }
    if (j == 1u) { return site_on_line(m, vec3<f32>(0.0, 1.0, 1.0 + landmark_euler_ratio(m.x, m.y, m.z))); }
    return site_on_line(m, vec3<f32>(0.0, 1.0 + landmark_euler_ratio(m.x, m.z, m.y), 1.0));
}

// All eight: 0 to 2 the collisions of pair 0, 1 and 2, 3 to 5 Euler's with body 0, 1 and 2 between, 6 and 7 Lagrange's,
// anticlockwise first.
fn site_physics(m: vec3<f32>, i: u32) -> vec3<f32> {
    if (i < 3u) { return landmark_collision(m, i); }
    if (i < 6u) { return landmark_euler(m, i - 3u); }
    return landmark_lagrange(m, select(1.0, -1.0, i == 7u));
}
