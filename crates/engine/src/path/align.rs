//! Alignment of a blend's two ends without a lock (design § 17.10): a rigid motion `T` of the window's `[0,1]²`
//! addresses, a rotation about the centre and an offset, `T p = c + R(θ)(p − c) + o`, `c = (½, ½)`, chosen so that end
//! `B` read at `T p` matches end `A` read at `p`. It is content, not timing, and it is recorded ([`Align`]).
//!
//! **`T` is not applied to `B` outright.** `s = 1` has to be `B`, so the frame at `s` reads `B` at `T_s p`, `T_s = T^(1−s)`
//! along the one-parameter subgroup through `T`: at `s = 0` the whole of `T`, at `s = 1` exactly the identity, never
//! `T` faded by arithmetic. `T_λ` is the rotation by `λθ` about the motion's own fixed point; with the offset written
//! in the centre's frame, `o_λ = sin(λθ/2)/sin(θ/2) · R((λ−1)θ/2) · o`, which tends to `λ·o` as `θ → 0`, so a pure
//! offset moves along its straight line. Don't lerp `θ` and `o` separately: the offsets of the two ends would then
//! trace a different curve from the fixed-point rotation, and the frame's picture would swing round the centre.
//!
//! **The fit** is least squares on the decoded blocks ([`Blocks::vector`]) over the probe grid: the residual
//! `Y_A(p) − Y_B(T p)` at every probe where `A` carries a state and `B` carries one at the moved address. It is not
//! classical Procrustes, because `B` is read at moved addresses and its map is not linear, so two steps run, both
//! deterministic. The start is the better of the identity and an ICP seed: each of `A`'s probes is matched to the `B`
//! probe whose blocks are nearest, and the rigid motion that best takes the probes to their matches is the 2D
//! Procrustes closed form (the angle `atan2(Σ cross, Σ dot)` of the centred pairs). From it, Levenberg–Marquardt on
//! `(θ, o)` with central finite differences, at most [`ALIGN_ITERATIONS`] steps. Don't skip the seed: the residual is
//! flat or ragged away from the answer, and a Gauss–Newton step from the identity alone settles on a local match.
//!
//! **Where it applies.** The end `B` is moved as a view: on the latent plane (and an oblique saved chart), `T` is an
//! edit of the plane, `q₁′ = cos θ·q₁ + sin θ·q₂`, `q₂′ = −sin θ·q₁ + cos θ·q₂`, `z₀′ = z₀ + 2o₁q₁ + 2o₂q₂`; on a
//! kernel map's window only an offset is a window edit (a pan), and no window turns, so a rotation there is refused.
//! Under a lock the anchor is the correspondence, so alignment is off: a segment between locked views refuses one.

use ledger::constants::ALIGN_ITERATIONS;

use super::blend::{Blend, Blocks, Leaves, Pixel};
use super::retime::probe_grid;
use super::{family, Align, BlendPath, Map, PathError, View};
use crate::contract::set_field::SimField;

/// The most re-matchings the fit makes.
const ITERATIONS: usize = ALIGN_ITERATIONS.number() as usize;

/// The window's centre in address space.
fn centre() -> [f64; 2] {
    [0.5, 0.5]
}

/// `sin(x)/x`, with the series where `x` is small enough that the quotient would lose digits.
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-4 {
        let x2 = x * x;
        1.0 - x2 / 6.0 + x2 * x2 / 120.0
    } else {
        libm::sin(x) / x
    }
}

fn rotate(angle: f64, v: [f64; 2]) -> [f64; 2] {
    let (sin, cos) = (libm::sin(angle), libm::cos(angle));
    [cos * v[0] - sin * v[1], sin * v[0] + cos * v[1]]
}

impl Align {
    /// The identity: no rotation and no offset.
    pub fn identity() -> Align {
        Align {
            rotation: 0.0,
            offset: [0.0, 0.0],
        }
    }

    /// `T p`: `p` turned about the window's centre, then offset.
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        let turned = rotate(self.rotation, [p[0] - centre()[0], p[1] - centre()[1]]);
        [
            centre()[0] + turned[0] + self.offset[0],
            centre()[1] + turned[1] + self.offset[1],
        ]
    }

    /// `T^λ`, the one-parameter subgroup through `T`: exactly `T` at `λ = 1` and exactly the identity at `λ = 0`,
    /// compared exactly, never by arithmetic.
    pub fn power(&self, lambda: f64) -> Align {
        if lambda == 1.0 {
            return *self;
        }
        if lambda == 0.0 {
            return Align::identity();
        }
        let half = self.rotation / 2.0;
        let ratio = lambda * sinc(lambda * half) / sinc(half);
        let o = rotate((lambda - 1.0) * half, self.offset);
        Align {
            rotation: lambda * self.rotation,
            offset: [ratio * o[0], ratio * o[1]],
        }
    }

    /// The motion that takes `from` to `to` and, of two pairs, turns the segment between the first pair's points onto
    /// the second's: one pair fixes the offset, two a rotation and an offset (the scale a second pair would also fix
    /// is not read: a rigid motion). [`PathError::Refused`] where the two points of a pair of pairs coincide.
    pub fn from_points(pairs: &[([f64; 2], [f64; 2])]) -> Result<Align, PathError> {
        match pairs {
            [(from, to)] => Ok(Align {
                rotation: 0.0,
                offset: [to[0] - from[0], to[1] - from[1]],
            }),
            [(f1, t1), (f2, t2)] => {
                let (df, dt) = (
                    [f2[0] - f1[0], f2[1] - f1[1]],
                    [t2[0] - t1[0], t2[1] - t1[1]],
                );
                if df == [0.0, 0.0] || dt == [0.0, 0.0] {
                    return Err(PathError::Refused("two matching points that coincide"));
                }
                let rotation = libm::atan2(dt[1], dt[0]) - libm::atan2(df[1], df[0]);
                let rotation = libm::atan2(libm::sin(rotation), libm::cos(rotation));
                let at = Align {
                    rotation,
                    offset: [0.0, 0.0],
                }
                .apply(*f1);
                Ok(Align {
                    rotation,
                    offset: [t1[0] - at[0], t1[1] - at[1]],
                })
            }
            _ => Err(PathError::Refused("one or two matching points")),
        }
    }
}

/// `view` read at `T p`: the view whose pixel at `p` is `view`'s at `T p`. A view with a pin or an anchor, a blend and a
/// rotated kernel window are refused (the module's note).
pub fn moved(view: &View, t: &Align) -> Result<View, PathError> {
    if *t == Align::identity() {
        return Ok(view.clone());
    }
    if view.pin.is_some() || view.anchor.is_some() {
        return Err(PathError::Refused(
            "alignment under a lock: the anchor is the correspondence",
        ));
    }
    let mut moved = view.clone();
    match &view.map {
        Map::Latent | Map::Saved(_) if view.plane().is_ok() => {
            let plane = view.plane()?;
            let (sin, cos) = (libm::sin(t.rotation), libm::cos(t.rotation));
            let combine = |x: &[f64; 8], y: &[f64; 8], a: f64, b: f64| -> [f64; 8] {
                std::array::from_fn(|i| a * x[i] + b * y[i])
            };
            let (q1, q2) = match t.rotation == 0.0 {
                true => (plane.q1, plane.q2),
                false => (
                    combine(&plane.q1, &plane.q2, cos, sin),
                    combine(&plane.q1, &plane.q2, -sin, cos),
                ),
            };
            let z0 = std::array::from_fn(|i| {
                plane.z0[i] + 2.0 * t.offset[0] * plane.q1[i] + 2.0 * t.offset[1] * plane.q2[i]
            });
            moved.sim = super::apply(
                &view.sim,
                &[
                    family::edit(SimField::Z0(z0)),
                    family::edit(SimField::Basis { q1, q2 }),
                ],
            );
        }
        Map::Kernel(_) | Map::Saved(_) => {
            if t.rotation != 0.0 {
                return Err(PathError::Refused(
                    "a rotation of a kernel map's window: no window turns",
                ));
            }
            moved.sim.chart.window =
                family::pan_window(&view.sim.chart.window, t.offset[0], t.offset[1])?;
        }
        Map::Blend(_) => {
            return Err(PathError::Refused("alignment of a blend end"));
        }
        Map::Latent => unreachable!("a latent view has a plane"),
    }
    Ok(moved)
}

/// The blend of `a` and `b` on `path` at `s`, `b` read at `T_s p` where an alignment is carried. The ends are the end
/// rule's own: at `s = 0` and `s = 1` `b` is the stored view, `T_1 = T` where it has no weight and `T_0 = id` where it
/// is the whole frame.
pub fn blend_at(
    a: &View,
    b: &View,
    path: BlendPath,
    align: Option<&Align>,
    s: f64,
) -> Result<Blend, PathError> {
    let b = match align {
        Some(t) if s != 0.0 && s != 1.0 => moved(b, &t.power(1.0 - s))?,
        _ => b.clone(),
    };
    Blend::new(a.clone(), b, path, s)
}

/// The decoded blocks at each probe: `None` where the pixel is blank.
fn blocks_at<L: Leaves>(
    view: &View,
    leaves: &L,
    at: impl Fn([f64; 2]) -> [f64; 2],
    probes: &[[f64; 2]],
) -> Result<Vec<Option<[f64; 9]>>, PathError> {
    probes
        .iter()
        .map(|p| {
            Ok(match super::anchor::state_at(view, leaves, at(*p))? {
                Pixel::State { decoded, .. } => Some(Blocks::of(&decoded.ic).vector()),
                Pixel::Blank(_) => None,
            })
        })
        .collect()
}

/// The residuals `Y_A(p) − Y_B(T p)`, flattened, over the probes where both carry a state, and their count.
fn residual(ya: &[Option<[f64; 9]>], yb: &[Option<[f64; 9]>]) -> Vec<f64> {
    ya.iter()
        .zip(yb)
        .filter_map(|(a, b)| Some((*a)?.into_iter().zip((*b)?).map(|(x, y)| x - y)))
        .flatten()
        .collect()
}

/// The residual at `T`, or `None` where no probe carries a state at both ends.
fn residual_at<L: Leaves>(
    ya: &[Option<[f64; 9]>],
    b: &View,
    leaves: &L,
    t: &Align,
    probes: &[[f64; 2]],
) -> Result<Option<Vec<f64>>, PathError> {
    let yb = blocks_at(b, leaves, |p| t.apply(p), probes)?;
    let r = residual(ya, &yb);
    Ok((!r.is_empty()).then_some(r))
}

/// The squared norm.
fn cost(r: &[f64]) -> f64 {
    r.iter().map(|x| x * x).sum()
}

/// The rigid motion that best takes the points `from` to `to` in the least-squares sense (2D Procrustes): the angle
/// from the centred pairs' cross and dot sums, the offset from the centroids, in `T`'s own form.
fn procrustes(from: &[[f64; 2]], to: &[[f64; 2]]) -> Align {
    let n = from.len() as f64;
    let mean = |v: &[[f64; 2]]| {
        [
            v.iter().map(|p| p[0]).sum::<f64>() / n,
            v.iter().map(|p| p[1]).sum::<f64>() / n,
        ]
    };
    let (mf, mt) = (mean(from), mean(to));
    let (mut cross, mut dot) = (0.0, 0.0);
    for (f, t) in from.iter().zip(to) {
        let (f, t) = ([f[0] - mf[0], f[1] - mf[1]], [t[0] - mt[0], t[1] - mt[1]]);
        cross += f[0] * t[1] - f[1] * t[0];
        dot += f[0] * t[0] + f[1] * t[1];
    }
    let rotation = libm::atan2(cross, dot);
    let turned = rotate(rotation, [mf[0] - centre()[0], mf[1] - centre()[1]]);
    Align {
        rotation,
        offset: [
            mt[0] - centre()[0] - turned[0],
            mt[1] - centre()[1] - turned[1],
        ],
    }
}

/// The ICP seed: each of `A`'s probes matched to the `B` probe with the nearest blocks, then [`procrustes`] of the matches.
fn seed(ya: &[Option<[f64; 9]>], yb: &[Option<[f64; 9]>], probes: &[[f64; 2]]) -> Option<Align> {
    let (mut from, mut to) = (Vec::new(), Vec::new());
    for (p, a) in probes.iter().zip(ya) {
        let Some(a) = a else { continue };
        let mut best: Option<(f64, usize)> = None;
        for (j, b) in yb.iter().enumerate() {
            let Some(b) = b else { continue };
            let d: f64 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
            if best.is_none_or(|(e, _)| d < e) {
                best = Some((d, j));
            }
        }
        if let Some((_, j)) = best {
            from.push(*p);
            to.push(probes[j]);
        }
    }
    (from.len() >= 2).then(|| procrustes(&from, &to))
}

/// The alignment of `b` to `a` that minimises `Σ‖Y_A(p) − Y_B(T p)‖²` over the probe grid (the module's note): pure,
/// deterministic and recorded. The identity where no probe carries a state at both ends, or where nothing improves on
/// it.
pub fn fit<L: Leaves>(a: &View, b: &View, leaves: &L) -> Result<Align, PathError> {
    let probes = probe_grid();
    let ya = blocks_at(a, leaves, |p| p, &probes)?;
    let yb = blocks_at(b, leaves, |p| p, &probes)?;
    let Some(r0) = residual_at(&ya, b, leaves, &Align::identity(), &probes)? else {
        return Ok(Align::identity());
    };
    let mut t = Align::identity();
    let mut best = cost(&r0);
    if let Some(candidate) = seed(&ya, &yb, &probes) {
        if let Some(r) = residual_at(&ya, b, leaves, &candidate, &probes)? {
            if cost(&r) < best {
                (t, best) = (candidate, cost(&r));
            }
        }
    }
    let mut damping = 1e-3;
    let step = 1e-6;
    for _ in 0..ITERATIONS {
        if best == 0.0 {
            break;
        }
        let params = [t.rotation, t.offset[0], t.offset[1]];
        let with = |k: usize, h: f64| {
            let mut p = params;
            p[k] += h;
            Align {
                rotation: p[0],
                offset: [p[1], p[2]],
            }
        };
        let r = residual_at(&ya, b, leaves, &t, &probes)?.expect("the current motion has probes");
        let mut jac: Vec<[f64; 3]> = vec![[0.0; 3]; r.len()];
        let mut usable = true;
        for k in 0..3 {
            let (up, down) = (
                residual_at(&ya, b, leaves, &with(k, step), &probes)?,
                residual_at(&ya, b, leaves, &with(k, -step), &probes)?,
            );
            match (up, down) {
                (Some(u), Some(d)) if u.len() == r.len() && d.len() == r.len() => {
                    for (i, row) in jac.iter_mut().enumerate() {
                        row[k] = (u[i] - d[i]) / (2.0 * step);
                    }
                }
                _ => usable = false,
            }
        }
        if !usable {
            break;
        }
        let mut normal = [[0.0; 3]; 3];
        let mut gradient = [0.0; 3];
        for (row, ri) in jac.iter().zip(&r) {
            for i in 0..3 {
                gradient[i] += row[i] * ri;
                for j in 0..3 {
                    normal[i][j] += row[i] * row[j];
                }
            }
        }
        let mut accepted = false;
        for _ in 0..16 {
            let mut m = normal;
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += damping * normal[i][i].max(f64::MIN_POSITIVE);
            }
            let Some(delta) = solve3(m, gradient.map(|g| -g)) else {
                damping *= 10.0;
                continue;
            };
            let candidate = Align {
                rotation: params[0] + delta[0],
                offset: [params[1] + delta[1], params[2] + delta[2]],
            };
            if let Some(rr) = residual_at(&ya, b, leaves, &candidate, &probes)? {
                let c = cost(&rr);
                if c < best {
                    let small = delta.iter().all(|d| d.abs() < 1e-14);
                    (t, best) = (candidate, c);
                    damping = (damping / 10.0).max(1e-12);
                    accepted = !small;
                    break;
                }
            }
            damping *= 10.0;
        }
        if !accepted {
            break;
        }
    }
    Ok(t)
}

/// `m x = rhs` by Gaussian elimination with partial pivoting; `None` where `m` is singular.
fn solve3(mut m: [[f64; 3]; 3], mut rhs: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|i, j| m[*i][col].abs().total_cmp(&m[*j][col].abs()))?;
        if m[pivot][col] == 0.0 || !m[pivot][col].is_finite() {
            return None;
        }
        m.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in col + 1..3 {
            let f = m[row][col] / m[col][col];
            let pivot_row = m[col];
            for (cell, p) in m[row].iter_mut().zip(pivot_row).skip(col) {
                *cell -= f * p;
            }
            rhs[row] -= f * rhs[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let tail: f64 = (row + 1..3).map(|k| m[row][k] * x[k]).sum();
        x[row] = (rhs[row] - tail) / m[row][row];
    }
    Some(x)
}
