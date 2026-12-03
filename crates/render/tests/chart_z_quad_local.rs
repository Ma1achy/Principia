//! The quad-local `ctx.chart.z` lane (`render::chart_z`) at depths 21 and 30.
//!
//! **Criterion, written before the first run.** A quad of half-width `h = 2⁻ᵈ` about `(0.3, 0.6)` on the latent chart, 8
//! samples across at `δ = h(2t − 1)`, `t = (i + ½)/8`. The exact `z` is the chart's f64 `Φ` at `c + δ`. For each
//! adjacent pair along `u` and along `v`, every component whose exact delta is at least `2⁻⁵⁰` in size (a component the
//! pair actually separates) must be reproduced by the lane's offsets, `J_z·δ` differences, within 1/16 of the exact delta
//! and where the absolute f32 lane, `z` narrowed once, shows a delta that is zero or
//! off by more than 1/16 on some component, the offsets must hold: that is the depth the lane exists for, checked to
//! occur at both depths (`collapsed ≥ 1`). The absolute lane is `z` narrowed from the f64 sum, unchanged.
//! Control: a lane that sums `z₀ + J_z·δ` into one f32 fails the criterion.

use render::chart_z::QuadZ;
use validation::negative_control;
use validation::table_route::latent_z;

const CENTRE: [f64; 2] = [0.3, 0.6];

/// The slopes at the centre by central differences in f64 at `step`.
fn slopes(step: f64) -> [[f64; 8]; 2] {
    let d = |a: [f64; 2], b: [f64; 2]| {
        let (za, zb) = (latent_z(a[0], a[1]), latent_z(b[0], b[1]));
        std::array::from_fn(|k| (zb[k] - za[k]) / (2.0 * step))
    };
    [
        d([CENTRE[0] - step, CENTRE[1]], [CENTRE[0] + step, CENTRE[1]]),
        d([CENTRE[0], CENTRE[1] - step], [CENTRE[0], CENTRE[1] + step]),
    ]
}

/// Whether the lane's pairs hold the criterion at `depth`; `summed` is the control's lane: `z₀ + J_z·δ` in one f32.
fn check(depth: i32, summed: bool) {
    let h = (-f64::from(depth)).exp2();
    let z0 = latent_z(CENTRE[0], CENTRE[1]);
    let lane = QuadZ::new(z0, slopes(1e-3));
    let t = |i: usize| (i as f64 + 0.5) / 8.0;
    let delta = |i: usize, j: usize| [h * (2.0 * t(i) - 1.0), h * (2.0 * t(j) - 1.0)];
    let exact = |i, j| {
        let d = delta(i, j);
        latent_z(CENTRE[0] + d[0], CENTRE[1] + d[1])
    };
    let lane_of = |i, j| -> [f64; 8] {
        let d = delta(i, j);
        let off = lane.offset([d[0] as f32, d[1] as f32]);
        match summed {
            true => std::array::from_fn(|k| f64::from(lane.hi[k] + off[k])),
            false => off.map(f64::from),
        }
    };
    let absolute = |i, j| exact(i, j).map(|z| f64::from(z as f32));
    let (mut collapsed, mut worst) = (0, 0.0f64);
    for (a, b) in [((3, 3), (4, 3)), ((3, 3), (3, 4))] {
        let (ea, eb) = (exact(a.0, a.1), exact(b.0, b.1));
        let (la, lb) = (lane_of(a.0, a.1), lane_of(b.0, b.1));
        let (aa, ab) = (absolute(a.0, a.1), absolute(b.0, b.1));
        for k in 0..8 {
            let e = eb[k] - ea[k];
            if e.abs() < (-50f64).exp2() {
                continue;
            }
            let lane_delta = lb[k] - la[k];
            let abs_delta = ab[k] - aa[k];
            collapsed += usize::from((abs_delta - e).abs() > e.abs() / 16.0);
            worst = worst.max((lane_delta - e).abs() / e.abs());
            assert!(
                (lane_delta - e).abs() <= e.abs() / 16.0,
                "depth {depth} component {k}: the lane's delta {lane_delta:e} is off the exact {e:e} by over 1/16"
            );
        }
    }
    assert!(
        collapsed >= 1,
        "depth {depth}: the absolute lane did not collapse, so the test shows nothing"
    );
    println!("chart_z_quad_local depth {depth}: worst lane delta error {worst:.2e} of the exact delta (criterion 1/16); absolute lane off on {collapsed} components");
}

#[test]
fn chart_z_quad_local() {
    check(21, false);
    check(30, false);
}

negative_control!(
    chart_z_quad_local,
    "a lane that sums z₀ + J_z·δ into one f32 must fail the criterion",
    expected = "by over 1/16",
    check(30, true)
);
