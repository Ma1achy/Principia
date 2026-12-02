//! The flat grid's copy offsets (`engine::variants`, on `FlatGrid`): copy 0 at the centre, copy `k` at Halton (2,3)
//! point `k` minus ½ in units of the texel.
//!
//! **The criteria, fixed before the first run.**
//! - copy 0's point is the texel's centre `((x + ½)/W, (y + ½)/W)`, bit for bit, and its offset is exactly `(0, 0)`;
//! - copy `k`'s point, for k = 1..=15, is `((x + ½ + oₓ)/W, (y + ½ + o_y)/W)` with `o = Halton(k) − ½`, equal bit for
//!   bit to the CPU field's `ensemble::point` on a `W × W` quad over the same window, for every sample of a depth-1
//!   grid;
//! - the records of copy `k` are the decode of that point: the records `latent_copies` writes for copy `k` equal
//!   `latent_records`' on a grid whose points were moved there, here checked as copy 0 of `latent_copies` equal
//!   `latent_records` word for word, and copy 1's differing from copy 0's in some record.
//!
//! **Controls.** The offsets applied along the swapped axes; copy 0 given copy 1's offset; the copies not offset.

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::ensemble::{offset, point};
use engine::field::latent;
use engine::first_slice::{uniforms, Quad};
use engine::flat_grid::FlatGrid;
use kernel::chart::Latent;
use validation::negative_control;

fn quad(grid: &FlatGrid) -> Quad<Latent<f32>> {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 1.0;
        q
    };
    Quad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [grid.width(), grid.width()],
    }
}

fn check_points(grid: &FlatGrid, at: impl Fn(&FlatGrid, usize, u32) -> [f64; 2]) {
    let q = quad(grid);
    let w = grid.width();
    for i in 0..grid.samples() {
        let [x, y] = grid.texel(i);
        let cpu_i = y * w + x;
        assert_eq!(
            at(grid, i, 0).map(f64::to_bits),
            grid.point(i).map(f64::to_bits),
            "sample {i}: copy 0 is not the centre"
        );
        for k in 1..=15 {
            assert_eq!(
                {
                    let [s, t] = at(grid, i, k);
                    q.window.at(s, t).map(f64::to_bits)
                },
                point(&q, cpu_i, k).map(f64::to_bits),
                "sample {i}: copy {k}'s point is not the CPU field's"
            );
        }
    }
}

#[test]
fn copy_offsets() {
    assert_eq!(offset(0), [0.0, 0.0]);
    check_points(&FlatGrid::new(1), |g, i, k| g.copy_point(i, k));
}

negative_control!(
    copy_offsets_swapped,
    "the offsets applied along the swapped axes",
    expected = "is not the CPU field's",
    check_points(&FlatGrid::new(1), |g, i, k| {
        if k == 0 {
            return g.point(i);
        }
        let [x, y] = g.texel(i);
        let w = g.width() as f64;
        let [ox, oy] = offset(k);
        [(x as f64 + 0.5 + oy) / w, (y as f64 + 0.5 + ox) / w]
    })
);

negative_control!(
    copy_offsets_copy0,
    "copy 0 given copy 1's offset",
    expected = "copy 0 is not the centre",
    check_points(&FlatGrid::new(1), |g, i, k| g.copy_point(i, k.max(1)))
);

fn records(copies: u32) -> (engine::flat_grid::Slots, engine::flat_grid::Slots) {
    let g = FlatGrid::new(0);
    let q = quad(&g);
    let sim = SimConfig {
        horizon: Horizon { t: 1.0 },
        ..q.sim_key()
    };
    let key = uniforms(1.0).expect("the march key");
    let k_stop = key.loop_values.horizon_steps;
    let base = g
        .latent_records(&latent(&sim), Window::SQUARE, &sim, key.radius, k_stop)
        .expect("records");
    let all = g
        .latent_copies(
            &latent(&sim),
            Window::SQUARE,
            &sim,
            key.radius,
            k_stop,
            copies,
        )
        .expect("copies");
    (base, all)
}

fn check_records(base: &engine::flat_grid::Slots, all: &engine::flat_grid::Slots) {
    let n = base.len();
    assert_eq!(all.len(), n * 2, "two copies of the samples");
    assert_eq!(
        &all.records[..base.records.len()],
        &base.records[..],
        "copy 0's records are not the centre's"
    );
    assert_ne!(
        &all.records[base.records.len()..],
        &base.records[..],
        "copy 1's records are copy 0's"
    );
}

#[test]
fn copy_offsets_records() {
    let (base, all) = records(1);
    check_records(&base, &all);
}

negative_control!(
    copy_offsets_records,
    "copies that are not offset",
    expected = "copy 1's records are copy 0's",
    {
        let (base, _) = records(1);
        check_records(&base, &base.repeated(1));
    }
);
