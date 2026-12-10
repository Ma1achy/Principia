//! Wrap, pole-crossing and the exponential map's repeat (chart_reference §5.4's shape-sphere rows).
//!
//! The spherical map's `θ` has period 1 in `s`; `φ` crosses the poles with period 2 in `t`, the partner `s` shifted by
//! half its period at each crossing. Both fold a pixel onto the canonical point in `[0,1]²` by exact subtraction of
//! the period, so dyadic `s` and `s + 1` resolve to the same bits; don't resolve through the map's trig, which returns
//! the same point to rounding only. The exponential map's `(r, ê) ↦ (2π − r, −ê)` is the repeat past `r = π`.

use super::{inside, Count, Kind, Resolved, Sheet};
use crate::chart_authoring::axis::Repetition;
use core::f64::consts::PI;
use kernel::chart::ShapeMap;

/// Each axis's kind and whether the tilt's normal leaves a repeat along it the same system: `[N_a = 0, N_b = 0]`,
/// decided exactly on the stored angles, `[true, true]` untilted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The kind on `s` (θ's edges).
    pub s: Kind,
    /// The kind on `t` (the poles).
    pub t: Kind,
    /// `[N_a = 0, N_b = 0]`.
    pub normal_zero: [bool; 2],
}

/// `x` less its whole periods, `[0, period)`: exact where `x` and `period` are dyadic.
#[inline]
fn modulo(x: f64, period: f64) -> f64 {
    x - period * (x / period).floor()
}

/// The spherical map's pixel at `(s, t)`: past the square folded onto the canonical point where its kind allows and
/// the tilt keeps the hidden offset (θ's period iff `N_a = 0`, the pole maps iff `N_a = N_b = 0`), else its own
/// system, counted; blank where its kind is blank.
pub fn spherical(at: [f64; 2], fold: Fold) -> Resolved {
    let [s, t] = at;
    if inside(s) && inside(t) {
        return Resolved::own(at);
    }
    // A blank edge blanks the pixel that crossed it: judged on the input, never on the point the pole shift lands on.
    if (!inside(s) && fold.s == Kind::Blank) || (!inside(t) && fold.t == Kind::Blank) {
        return Resolved::blank(at);
    }
    let [na, nb] = fold.normal_zero;
    // The periods and poles are the axes' declared repetition, which the edge kinds and tile reuse both read.
    let [theta, phi] = Repetition::shape_sphere(ShapeMap::Spherical);
    let (period, pole) = (
        theta.period.expect("the spherical map's θ repeats"),
        phi.pole.expect("the spherical map's φ crosses poles"),
    );
    let (mut s_out, mut t_out) = (s, t);
    let mut moved = None;
    if !inside(t) && fold.t == Kind::PoleCrossing && na && nb {
        let [lower, upper] = pole.poles;
        let tm = lower + modulo(t - lower, pole.period());
        let over = tm > upper;
        t_out = if over { 2.0 * upper - tm } else { tm };
        if over {
            s_out += 0.5 * period;
        }
        moved = Some(Kind::PoleCrossing);
    }
    // The half-period shift of a pole repeat is not the `s` edge: it wraps whatever its kind.
    let shifted_out = inside(s) && !inside(s_out);
    if !inside(s_out) && (shifted_out || (fold.s == Kind::Wrap && na)) {
        s_out = modulo(s_out, period);
        moved = moved.or(Some(Kind::Wrap));
    }
    match moved {
        Some(kind) => Resolved {
            at: [s_out, t_out],
            sheet: Sheet::One,
            applied: Some(kind),
            count: Count::Repeat,
        },
        None => Resolved::own(at),
    }
}

/// The tilt's normal `(N_a, N_b, N_d)` (the first row of `TiltSpec::inputs`): the hidden offset is `d = −(N_a·a + N_b·b)/N_d`
/// at the pixel's screen coordinates `(a, b)`.
pub type Normal = [f64; 3];

/// Whether the repeat's image shows the pixel's system under the tilt: always at `N_a = N_b = 0`. Otherwise the two
/// hidden offsets, taken at the pixel's screen coordinates and at the image's `k` times them (not at the image's rounded
/// pixel, whose round trip breaks `a = −b` by an ulp), must be equal, which `==` decides (`+0` equals `−0`: the level line through `n₀`), from the normal
/// where it is given and, where it is not, from the coordinate the one non-zero component follows. Don't compare with a
/// tolerance: it folds pixels near the line into a system they do not show.
fn same_offset(
    screen: [f64; 2],
    image: [f64; 2],
    normal_zero: [bool; 2],
    normal: Option<Normal>,
) -> bool {
    if normal_zero == [true, true] {
        return true;
    }
    if let Some([na, nb, nd]) = normal {
        let off = |p: [f64; 2]| (na * p[0] + nb * p[1]) / nd;
        return nd != 0.0 && off(screen) == off(image);
    }
    match normal_zero {
        [true, false] => screen[1] == image[1],
        [false, true] => screen[0] == image[0],
        _ => false,
    }
}

/// [`exponential_at`] without the tilt's normal: the single-zero cases are decided on the coordinate the other
/// component follows, the both-non-zero case never repeats.
pub fn exponential(at: [f64; 2], scale: f64, kind: Kind, normal_zero: [bool; 2]) -> Resolved {
    exponential_at(at, scale, kind, normal_zero, None)
}

/// The exponential map's pixel at `(u, v)` with extent `scale` (`d = ((2u − 1)·scale, (2v − 1)·scale)`, `r = ‖d‖`):
/// inside `r ≤ π` as written; past it the repeat map `(r, ê) ↦ (2π − r, −ê)` (reduced mod `2π`) where the tilt leaves
/// the hidden offset unchanged ([`same_offset`]), else affine, the formula continuing over the sphere again, counted;
/// a clamp lands on `−n₀`.
pub fn exponential_at(
    at: [f64; 2],
    scale: f64,
    kind: Kind,
    normal_zero: [bool; 2],
    normal: Option<Normal>,
) -> Resolved {
    let [u, v] = at;
    let d = [(2.0 * u - 1.0) * scale, (2.0 * v - 1.0) * scale];
    let r = libm::hypot(d[0], d[1]);
    if r <= PI {
        return Resolved::own(at);
    }
    let back = |rad: f64, sign: f64| {
        let k = sign * rad / r;
        [
            (d[0] * k / scale + 1.0) / 2.0,
            (d[1] * k / scale + 1.0) / 2.0,
        ]
    };
    match kind {
        Kind::Blank => Resolved::blank(at),
        Kind::Clamp => Resolved {
            at: back(PI, 1.0),
            sheet: Sheet::One,
            applied: Some(Kind::Clamp),
            count: Count::Clamped,
        },
        Kind::Repeat => {
            let rm = modulo(r, 2.0 * PI);
            let (rad, sign) = if rm > PI {
                (2.0 * PI - rm, -1.0)
            } else {
                (rm, 1.0)
            };
            let image = back(rad, sign);
            let k = sign * rad / r;
            if !same_offset(d, [d[0] * k, d[1] * k], normal_zero, normal) {
                return Resolved::own(at);
            }
            Resolved {
                at: image,
                sheet: Sheet::One,
                applied: Some(Kind::Repeat),
                count: Count::Repeat,
            }
        }
        _ => Resolved::own(at),
    }
}
