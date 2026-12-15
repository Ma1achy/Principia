//! Vulkan and DX12 compute with the setting off: every f32 square root in the module is replaced by a correctly rounded
//! one.
//!
//! Vulkan's `Sqrt` is "inherited from 1.0 / inversesqrt()", and NVIDIA's driver uses the latitude (14531 of 86016
//! fuzzed roots differ from the CPU's correctly rounded root, the ones shown one float low). DXIL's `Sqrt`, under
//! DXC's IEEE strictness too, is the same driver's root. The module is rewritten with the
//! divisions ([`super::division`]): each `Math { Sqrt }` on an f32 scalar or vector becomes a call to
//! `principia_sqrt`, the driver's root followed by exact correction steps.
//!
//! The method, for a positive normal `x` and a normal candidate `q`. With significands `X`, `Q` (24 bits, the hidden
//! bit set) and exponent fields `ex`, `eq`, the residual `x − q²` is, in units of `2^(2eq−300)`, the integer
//! `D = X·2^s − Q²`, `s = ex − 2eq + 150`. `(q ± ½ ulp)² = q² ± Q + ¼` in those units, so the next float up is nearer
//! when `D > Q`, the previous one when `D ≤ −Q`, and, when `q` is a power of two (`Q = 2^23`), whose gap below is
//! half, when `2D ≤ −Q` (the midpoint below is at `−Q/2 + 1/16`). A tie is impossible: `D` is an integer and each
//! midpoint is a quarter or a sixteenth off one. Each step moves `q` one float toward `√x` and leaves the correct
//! float where it is, so the loop stops at the first step that leaves `q` in place.
//!
//! The reach: the loop allows 14 moves, so it corrects a driver root within 14 floats of the correctly rounded one.
//! The inherited bound is the reciprocal root's 2 ULP (at most `2·2^-23` of `√x`, relative) and the division's 2.5
//! ULP (at most `2.5·2^-23`), `4.5·2^-23` of `√x` and a negligible cross term (WGSL's table states the same 4.5 ULP);
//! adjacent floats near `v` are more than `v·2^-24` apart, so with the correct root's own half ulp that is at most 10
//! gaps, below a power of two included. The other four are margin for a driver a little past its bound, and cost
//! nothing, since the loop stops at the first step that does not move. Within 14 floats, `|√x − q| ≤ 29 ulp(q)` and
//! `√x + q < 2^25.01
//! ulp(q)`, so `|D| < 2^30`, and `s` is 22 to 25. `X·2^s` and `Q²` need up to 49 bits, but `D` is their difference,
//! so the wrapped 32-bit difference `(X << s) − Q·Q` is `D` exactly, and `2D` fits an `i32`.
//!
//! The arithmetic is integer for the division's reasons ([`super::division`]): no `fma`, no split float products, no
//! Newton step on the driver's `inverseSqrt`. The domain is `x` and the driver's root positive and normal, read from
//! bit patterns; outside it (zero of either sign, subnormal, infinity, NaN, a negative) the driver's own root is
//! returned, unchanged. Don't let the helper's own `sqrt(a)` be rewritten: it is the starting root.

/// The scalar helper, the correction from a given starting root, and the step it repeats.
pub(super) const SCALAR: &str = r"
fn principia_sqrt_step(q: f32, x: f32) -> f32 {
    let qb = bitcast<u32>(q);
    let xb = bitcast<u32>(x);
    let qm = (qb & 0x7fffffu) | 0x800000u;
    let xm = (xb & 0x7fffffu) | 0x800000u;
    let shift = u32(i32(xb >> 23u) - 2 * i32(qb >> 23u) + 150);
    let r = bitcast<i32>((xm << shift) - qm * qm);
    let m = i32(qm);
    let up = r > m;
    let dn = select(-r >= m, -2 * r >= m, qm == 0x800000u);
    return select(select(q, bitcast<f32>(qb - 1u), dn), bitcast<f32>(qb + 1u), up);
}

fn principia_sqrt_from(a: f32, h: f32) -> f32 {
    let ab = bitcast<u32>(a);
    let hb = bitcast<u32>(h);
    let inside = ab >= 0x00800000u && ab <= 0x7f7fffffu && hb >= 0x00800000u && hb <= 0x7f7fffffu;
    var q = h;
    if (inside) {
        for (var i = 0u; i < 14u; i = i + 1u) {
            let next = principia_sqrt_step(q, a);
            if (bitcast<u32>(next) == bitcast<u32>(q)) {
                break;
            }
            q = next;
        }
    }
    return q;
}

fn principia_sqrt(a: f32) -> f32 {
    return principia_sqrt_from(a, sqrt(a));
}
";

/// The helpers' name prefix: a function of the module that starts with it is a helper, and is not rewritten.
pub(super) const PREFIX: &str = "principia_sqrt";

/// The helpers' WGSL: the scalar one, and for each width `n` of 2 to 4 the vector form, each component by the scalar
/// helper.
pub(super) fn helpers() -> String {
    let mut out = String::from(SCALAR);
    for n in 2..=4usize {
        let comps = ["x", "y", "z", "w"];
        let call = (0..n)
            .map(|k| format!("principia_sqrt(a.{})", comps[k]))
            .collect::<Vec<_>>()
            .join(", ");
        let v = format!("vec{n}<f32>");
        out.push_str(&format!(
            "fn principia_sqrt_v{n}(a: {v}) -> {v} {{ return {v}({call}); }}\n"
        ));
    }
    out
}

/// The helper's name for an f32 square root of width `n`, 1 for a scalar.
pub(super) fn helper_name(n: usize) -> String {
    match n {
        1 => PREFIX.to_owned(),
        n => format!("{PREFIX}_v{n}"),
    }
}
