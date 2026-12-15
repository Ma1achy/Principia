//! DX12 compute with the setting off: every f32 `tanh` in the module is replaced by one built from `exp`.
//!
//! DXC lowers `tanh` to DXIL's `Htan`, which the driver implements as it likes, and NVIDIA's is far coarser than f32,
//! where Vulkan's on the same card is not. The module is rewritten by the same pass as the divisions and roots
//! ([`super::division`]): each `Math { Tanh }` on an f32 scalar or vector becomes a call to `principia_tanh`.
//!
//! The method, for `a = |x|`, the sign put back at the end. Below 0.625, the Taylor series to `x¹⁹` in Horner form on
//! `s = a²`: `a + a·(s·P(s))`, `P`'s coefficients the series' `2^2n (2^2n − 1) B_2n / (2n)!` rounded to f32; the next
//! term is under 0.1 ulp there. From 0.625, `1 − 2 / (exp(2a) + 1)`, with `a` clamped to 10, where it is 1 in f32;
//! an error of `u` ulp in `exp` moves the result by at most `0.69·u` ulp there (`2e/(e+1)² ≤ 0.345` for `e ≥ e^1.25`,
//! and the result's ulp is half `exp`'s relative one). With a correctly rounded `exp` the error stays under 1.35 ulp,
//! so `compute_entry_tanh_helper_on_gpu` holds the helper to `1.35 + 0.7·u`. NaN is returned as it came, and ±∞
//! gives ±1. Don't test for NaN with a float compare: a driver may assume no NaN and fold `a != a` to false (lavapipe
//! does); the bit pattern is read instead. Don't drop the series for the `exp` form below the switch: `1 − 2/(e + 1)`
//! cancels there, hundreds of ulp at 1e-3.

/// The scalar helper, its switch from the series to the `exp` form at `switch`.
fn scalar(switch: &str) -> String {
    format!(
        r"
fn principia_tanh(x: f32) -> f32 {{
    let bits = bitcast<u32>(x);
    let sign = bits & 0x80000000u;
    let a = bitcast<f32>(bits & 0x7fffffffu);
    var t: f32;
    if (a < {switch}) {{
        let s = a * a;
        var p = -0.00023912912;
        p = p * s + 0.0005900274;
        p = p * s - 0.0014558344;
        p = p * s + 0.003592128;
        p = p * s - 0.008863236;
        p = p * s + 0.021869488;
        p = p * s - 0.053968254;
        p = p * s + 0.13333334;
        p = p * s - 0.33333334;
        t = a + a * (s * p);
    }} else {{
        let e = exp(2.0 * min(a, 10.0));
        t = 1.0 - 2.0 / (e + 1.0);
    }}
    return select(bitcast<f32>(bitcast<u32>(t) | sign), x, (bits & 0x7fffffffu) > 0x7f800000u);
}}
"
    )
}

/// Where the helper switches from the series to the `exp` form.
const SWITCH: &str = "0.625";

/// The helpers' name prefix: a function of the module that starts with it is a helper, and is not rewritten.
pub(super) const PREFIX: &str = "principia_tanh";

/// The helpers' WGSL: the scalar one, and for each width `n` of 2 to 4 the vector form, each component by the scalar
/// helper.
pub(super) fn helpers() -> String {
    helpers_switching_at(SWITCH)
}

/// [`helpers`] with the switch at `switch`: a control's helper.
pub(super) fn helpers_switching_at(switch: &str) -> String {
    let mut out = scalar(switch);
    for n in 2..=4usize {
        let comps = ["x", "y", "z", "w"];
        let call = (0..n)
            .map(|k| format!("principia_tanh(a.{})", comps[k]))
            .collect::<Vec<_>>()
            .join(", ");
        let v = format!("vec{n}<f32>");
        out.push_str(&format!(
            "fn principia_tanh_v{n}(a: {v}) -> {v} {{ return {v}({call}); }}\n"
        ));
    }
    out
}

/// The helper's name for an f32 `tanh` of width `n`, 1 for a scalar.
pub(super) fn helper_name(n: usize) -> String {
    match n {
        1 => PREFIX.to_owned(),
        n => format!("{PREFIX}_v{n}"),
    }
}
