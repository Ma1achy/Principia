//! Correctly rounded f32 products and square roots in integer arithmetic: the same bits on every backend, and the
//! CPU's, whether or not the backend contracts or approximates.
//!
//! **Why.** A float multiply that feeds an add may be fused by the driver (`a·b + c·d` as `fma(a, b, c·d)`), and
//! whether it is can differ between two sites of the same expression. WGSL bounds `sqrt` at a few ulp, so the NVIDIA
//! Vulkan driver's `sqrt` is one ulp low on some inputs. A value the march recomputes at a resume from stored words,
//! and the live march formed another way, is then not the same bits. [`product`] and [`root`] have no float multiply
//! and no `sqrt` in the arithmetic that rounds: there is nothing to fuse, and the result is IEEE's, so the CPU's
//! plain `a * b` and `sqrt(x)` are the same bits.
//!
//! **Product.** Both operands' significands as integers, multiplied exactly in 48 bits ([`crate::arctan::mul`]),
//! normalised and rounded to nearest with ties to even by [`crate::arctan::round`], subnormals included. A zero,
//! infinite or NaN operand, or a result past the overflow edge, returns the plain product: those are exact or
//! special on every backend.
//!
//! **Square root.** `x = M·2^(e−s)` with `M = m·2^s`, `m` the significand, and `s` 23 or 24 so that `e − s` is even;
//! `√x = √M·2^((e−s)/2)`, `√M` in `[2²³, 2²⁴)`. The integer root `r = ⌊√M⌋` is found from the backend's own `sqrt`
//! as a starting point, [`root_from`], then moved by integer residuals `M − r²` (exact in 48 bits): [`steps`] steps down
//! and [`steps`] up, each testing `r²` against `M`. The start is within [`EXACT_ROOT_START_FLOATS`] floats of the root whatever
//! the backend's `sqrt` does. The root rounds up exactly when `M − r² > r`, as `(r + ½)² = r² + r + ¼`, and no
//! tie exists. Don't start from a float residual, `x − q·q` by `fma` or a split product: a backend that contracts or
//! rounds `fma` as two operations breaks it (the reason `crate::arctan` is integer).

use crate::arctan::{mul, round, shl, sub, unpack, zeros, Words};
use crate::generated::constants::EXACT_ROOT_START_FLOATS;
use spirv_std::num_traits::Float;

/// The corrections' steps each side: twice the register's floats, since a float above a power of two is two integers of
/// the root's scale (the greatest `x` puts `√M` there).
#[inline]
pub fn steps() -> u32 {
    2 * EXACT_ROOT_START_FLOATS
}

/// `t` where `c` holds, else `f`; both are computed first.
#[inline]
fn select<T: Copy>(c: bool, t: T, f: T) -> T {
    if c {
        t
    } else {
        f
    }
}

/// `a·b` correctly rounded (the module's note), the same bits as the plain product on a backend that rounds it
/// correctly and does not fuse it. Not inlined: rust-gpu inlines everything else, and a dozen of these in one
/// expression make a dependency chain its backend overflows its stack on.
#[inline(never)]
pub fn product(a: f32, b: f32) -> f32 {
    let (ab, bb) = (a.to_bits(), b.to_bits());
    let (am, bm) = (ab & 0x7FFF_FFFF, bb & 0x7FFF_FFFF);
    let (ma, ea) = unpack(am);
    let (mb, eb) = unpack(bm);
    let sign = (ab ^ bb) & 0x8000_0000;
    let nan = (am > 0x7F80_0000)
        | (bm > 0x7F80_0000)
        | ((am == 0x7F80_0000) & (bm == 0))
        | ((bm == 0x7F80_0000) & (am == 0));
    let inf = (am == 0x7F80_0000) | (bm == 0x7F80_0000);
    let zero = (ma == 0) | (mb == 0);
    let p = mul(ma, mb);
    let shift = zeros(p);
    let ex = 64 - shift as i32 + ea + eb;
    let bits = round(shl(p, shift), ex) | sign;
    // The special cases from the bits, with no float multiply for a driver to hoist through the selects: a zero
    // operand gives a signed zero, an infinity or a result past the largest finite gives an infinity, and `0·∞` or a
    // NaN gives a quiet NaN.
    let bits = select(ex > 128, sign | 0x7F80_0000, bits);
    let bits = select(zero, sign, bits);
    let bits = select(inf, sign | 0x7F80_0000, bits);
    f32::from_bits(select(nan, 0x7FC0_0000, bits))
}

/// The integer root `⌊√M⌋` of the 48-bit `M`, from a start `q` within [`steps`] of it.
#[inline(never)]
fn floor_root(m: Words, q: u32) -> u32 {
    let mut q = q;
    let n = steps();
    let mut i = 0;
    while i < n {
        let over = greater(mul(q, q), m);
        q = select(over, q - 1, q);
        i += 1;
    }
    let mut i = 0;
    while i < n {
        let next = q + 1;
        let fits = !greater(mul(next, next), m);
        q = select(fits, next, q);
        i += 1;
    }
    q
}

/// `a > b` as 64-bit numbers.
#[inline]
fn greater(a: Words, b: Words) -> bool {
    (a.hi > b.hi) | ((a.hi == b.hi) & (a.lo > b.lo))
}

/// `√x` correctly rounded from the backend's own root `start` of `x` (the module's note), for `x` positive and normal.
/// Any other `x` returns `start`. `start` is `x.sqrt()` in [`root`]; a test passes a start off by up to
/// [`EXACT_ROOT_START_FLOATS`] floats, as a backend's `sqrt` may be. Not inlined, as [`product`] is not.
#[inline(never)]
pub fn root_from(x: f32, start: f32) -> f32 {
    let bits = x.to_bits();
    let (m, e) = unpack(bits);
    // Written out, not as `Range::contains`, for rust-gpu, as `Advance::advance`'s guard is.
    #[allow(clippy::manual_range_contains)]
    let in_domain = (bits >= 0x0080_0000) & (bits < 0x7F80_0000);
    // `M = m·2^s`, `s` 23 or 24 by the parity of `e`; `e − s` even. `e & 1` is the parity of an `i32`'s low bit.
    let s = select(e & 1 == 0, 24, 23);
    let big = shl(Words { hi: 0, lo: m }, s as u32);
    let k = (e - s) >> 1;
    // The start as an integer near `√M`: its significand moved by the exponent gap to `2^k`, a shift of at most one
    // place when the start is within a few floats of `√x`. Read from the bits, not converted from the float: the
    // gap is exact and no float-to-integer conversion enters the kernel.
    let (ms, es) = unpack(start.to_bits() & 0x7FFF_FFFF);
    let gap = es - k;
    let q = select(
        gap >= 0,
        ms << (gap as u32 & 31),
        ms >> ((0 - gap) as u32 & 31),
    );
    let q = select(q < 1 << 22, 1 << 22, select(q > 1 << 25, 1 << 25, q));
    let q = select(in_domain, q, 1 << 23);
    let r = floor_root(big, q);
    let rem = sub(big, mul(r, r));
    let up = (rem.hi == 0) & (rem.lo > r);
    let root = r + select(up, 1, 0);
    // `root·2^k` with `root` in `[2²³, 2²⁴]`: the exponent field takes `k + 23 + 127`, and `2²⁴` carries into it.
    // Wrapping: the sum is formed for every `x` and selected away outside the domain, where `k` is whatever the bits gave.
    let out = f32::from_bits((((k + 150) as u32) << 23).wrapping_add(root.wrapping_sub(1 << 23)));
    select(in_domain, out, start)
}

/// `√x` correctly rounded (the module's note): [`root_from`] the backend's own `sqrt`.
#[inline]
pub fn root(x: f32) -> f32 {
    root_from(x, Float::sqrt(x))
}
