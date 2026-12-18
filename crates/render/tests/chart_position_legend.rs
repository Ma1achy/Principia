//! The state map's legend block and its mark (`render::chart_position::legend`; state map SM9).
//!
//! **Criteria, written before the runs.**
//! - On its own colour: for 2000 seeded systems on the chart per case (the plane under the one-to-one map, the Torus at
//!   4 across and "Along y"; the sphere's map; the simplex's), the colour the node draws at the point the mark gives,
//!   read back through the picture's own placing, is the system's own colour within 1 8-bit code per channel; and the
//!   block's texel under the mark is within its largest step to a neighbouring texel, plus 1 code, of that colour.
//!   Control: the mark read upside down.
//! - The block: 96 × 96 on the plane at aspect 1, 96 × 48 on the sphere, 96 × 83 on the simplex; on the simplex the
//!   texels past the triangle are exactly `rgb(18, 19, 21)` and those inside never are, about half of each (within 2 %
//!   of the triangle's share, `1/2`); "Along y" is brighter at the top row than at the bottom (y up), "Along x" at the
//!   right column than at the left; on the sphere the left column at mid-height is `+x̂`, a quarter across `+ŷ`, the
//!   top row `n̂₃ = +1`, and the mark puts `+ŷ` a quarter across and `+ẑ` on the top row, each within 10⁻⁶. Control:
//!   θ read the other way round.
//! - The ring's states: a system on the chart inside the square is marked white, one past the square (`u = 1.7`) and one
//!   left by `+x` (`+EDGE`) are marked grey and held to the edge (`at = 1` across), the sphere's `θ` is wrapped into
//!   `[0, 1)` (a point at `θ = −π/2` is marked at 3/4), and "no value", undetermined, ended and blank are not marked,
//!   each with its reason. Control: a mark that marks every result at its point.

use render::chart_position::legend::{
    field_at, mark, picture, Mark, Shape, PAST_SIMPLEX_SRGB8, WIDTH,
};
use render::chart_position::slot::NodeParams;
use render::chart_position::{code, result_colour_with, Quotient, Settings, Status, EDGE};
use render::colour::outcome::encode8;
use validation::negative_control;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn colour(f: [f32; 4], params: &NodeParams) -> [u8; 3] {
    let window = Settings::default().window;
    result_colour_with(f, params, &window, [0.0; 3], [0.0; 3])
        .expect("a colour on the chart")
        .map(|c| encode8(f64::from(c)))
}

fn diff(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0)
}

/// A system on the chart of `shape`, seeded.
fn system(shape: Shape, rng: &mut Rng) -> [f32; 4] {
    let on = |q| code(Status::On, q);
    match shape {
        Shape::Plane => [
            rng.next() as f32,
            rng.next() as f32,
            0.0,
            on(Quotient::Plane),
        ],
        Shape::Sphere => {
            let z = 2.0 * rng.next() - 1.0;
            let t = std::f64::consts::TAU * rng.next();
            let r = (1.0 - z * z).sqrt();
            [
                (r * t.cos()) as f32,
                (r * t.sin()) as f32,
                z as f32,
                on(Quotient::Sphere),
            ]
        }
        Shape::Simplex => [
            rng.next() as f32,
            rng.next() as f32,
            0.0,
            on(Quotient::Simplex),
        ],
    }
}

fn cases() -> Vec<(&'static str, Shape, NodeParams)> {
    let torus = NodeParams {
        gradient: 1,
        repeats: 3,
        ..NodeParams::default()
    };
    let along_y = NodeParams {
        gradient: 3,
        ..NodeParams::default()
    };
    vec![
        ("plane, one-to-one", Shape::Plane, NodeParams::default()),
        ("plane, Torus 4 across", Shape::Plane, torus),
        ("plane, along y", Shape::Plane, along_y),
        ("sphere", Shape::Sphere, NodeParams::default()),
        ("simplex", Shape::Simplex, NodeParams::default()),
    ]
}

/// `upside_down` reads the mark's `y` from the bottom.
fn check_own_colour(upside_down: bool) {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for (name, shape, params) in cases() {
        let block = picture(shape, &params, &Settings::default().window, false, WIDTH);
        let [w, h] = block.size;
        let (mut worst_point, mut worst_texel, mut over) = (0u8, 0i32, 0usize);
        for _ in 0..2000 {
            let f = system(shape, &mut rng);
            let own = colour(f, &params);
            let Mark::At { at, inside, .. } = mark(f) else {
                panic!("{name}: a system on the chart is not marked");
            };
            assert!(inside, "{name}: a system on the chart is not inside");
            let at = if upside_down {
                [at[0], 1.0 - at[1]]
            } else {
                at
            };
            let back = field_at(shape, at[0], at[1], false).map(|g| colour(g, &params));
            worst_point = worst_point.max(back.map_or(u8::MAX, |c| diff(c, own)));
            let (i, j) = (
                ((at[0] * w as f64) as usize).min(w - 1),
                ((at[1] * h as f64) as usize).min(h - 1),
            );
            let texel = block.at(i, j);
            let step = [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)]
                .iter()
                .filter_map(|(di, dj)| {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h)
                        .then(|| diff(block.at(x as usize, y as usize), texel))
                })
                .max()
                .unwrap_or(0);
            let miss = i32::from(diff(texel, own)) - i32::from(step) - 1;
            worst_texel = worst_texel.max(miss);
            over += usize::from(miss > 0);
        }
        println!(
            "{name}: worst code at the marked point {worst_point}; block texel under the mark past its step + 1 by \
             {worst_texel} at worst, {over} of 2000 past"
        );
        assert!(
            worst_point <= 1,
            "{name}: the mark is not on its own colour: {worst_point} codes"
        );
        assert!(
            over == 0,
            "{name}: the block's texel under the mark is not its colour: {worst_texel} codes"
        );
    }
}

#[test]
fn chart_position_ring_on_its_own_colour() {
    check_own_colour(false);
}

negative_control!(
    chart_position_ring_on_its_own_colour,
    "a mark read upside down is not on its own colour",
    expected = "the mark is not on its own colour",
    check_own_colour(true)
);

/// `flipped` reads the plane's block with its rows reversed.
fn check_shapes(flipped: bool) {
    let window = Settings::default().window;
    let d = NodeParams::default();
    let sizes: Vec<[usize; 2]> = [Shape::Plane, Shape::Sphere, Shape::Simplex]
        .iter()
        .map(|&s| picture(s, &d, &window, false, WIDTH).size)
        .collect();
    println!("sizes {sizes:?}");
    assert_eq!(sizes, vec![[96, 96], [96, 48], [96, 83]]);
    let simplex = picture(Shape::Simplex, &d, &window, false, WIDTH);
    let past = simplex
        .texels
        .iter()
        .filter(|&&c| c == PAST_SIMPLEX_SRGB8)
        .count();
    let share = past as f64 / simplex.texels.len() as f64;
    println!(
        "simplex: {past} of {} texels past the triangle, {share:.4}",
        simplex.texels.len()
    );
    assert!((share - 0.5).abs() <= 0.02, "the triangle's share: {share}");
    let lum = |c: [u8; 3]| c.iter().map(|&x| u32::from(x)).sum::<u32>();
    let along = |gradient: u32| {
        picture(
            Shape::Plane,
            &NodeParams {
                gradient,
                ..NodeParams::default()
            },
            &window,
            false,
            WIDTH,
        )
    };
    let mut y = along(3);
    if flipped {
        let w = y.size[0];
        y.texels = y.texels.chunks(w).rev().flatten().copied().collect();
    }
    let x = along(2);
    println!(
        "along y: top {} bottom {}; along x: left {} right {}",
        lum(y.at(48, 0)),
        lum(y.at(48, 95)),
        lum(x.at(0, 48)),
        lum(x.at(95, 48))
    );
    assert!(lum(y.at(48, 0)) > lum(y.at(48, 95)), "y is not up");
    assert!(lum(x.at(95, 48)) > lum(x.at(0, 48)), "x is not right");
}

#[test]
fn chart_position_block_shapes() {
    check_shapes(false);
}

negative_control!(
    chart_position_block_shapes,
    "a block drawn with y down",
    expected = "y is not up",
    check_shapes(true)
);

/// The marks `mark_of` gives: inside, past the square, left by `+x`, the sphere wrapped, and the results with none.
fn check_states(mark_of: fn([f32; 4]) -> Mark) {
    let plane = |u: f32, v: f32, s: Status| [u, v, 0.0, code(s, Quotient::Plane)];
    let at = |m: Mark| match m {
        Mark::At { at, inside, .. } => Some((at, inside)),
        Mark::Unmarked(_) => None,
    };
    assert_eq!(
        at(mark_of(plane(0.25, 0.5, Status::On))),
        Some(([0.25, 0.5], true)),
        "inside"
    );
    assert_eq!(
        at(mark_of(plane(1.7, 0.5, Status::On))),
        Some(([1.0, 0.5], false)),
        "past the square"
    );
    assert_eq!(
        at(mark_of(plane(EDGE, 0.25, Status::Left))),
        Some(([1.0, 0.75], false)),
        "left by +x"
    );
    let sphere = mark_of([0.0, -1.0, 0.0, code(Status::On, Quotient::Sphere)]);
    let Some((s, true)) = at(sphere.clone()) else {
        panic!("the sphere's point: {sphere:?}");
    };
    assert!(
        (s[0] - 0.75).abs() < 1e-6 && (s[1] - 0.5).abs() < 1e-6,
        "θ wrapped: {s:?}"
    );
    for status in [
        Status::LeftNone,
        Status::PastEdgeNone,
        Status::Undetermined,
        Status::Ended,
        Status::Blank,
    ] {
        let m = mark_of(plane(0.25, 0.5, status));
        let Mark::Unmarked(why) = &m else {
            panic!("{status:?} is marked: {m:?}");
        };
        assert!(!why.is_empty(), "{status:?} says nothing");
    }
}

#[test]
fn chart_position_ring_states() {
    check_states(mark);
}

/// A mark that marks every result at its point, as if it had one.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
fn marks_everything(f: [f32; 4]) -> Mark {
    let q = render::chart_position::decode(f[3]).map_or(Quotient::Plane, |(_, q)| q);
    mark([f[0], f[1], f[2], code(Status::On, q)])
}

negative_control!(
    chart_position_ring_states,
    "a mark that marks a result with no point",
    expected = "is marked",
    check_states(marks_everything)
);

/// The sphere's orientation against fixed points, not the mark's own inverse: the block's left column at mid-height
/// is `n̂ = +x̂` (θ = 0), a quarter across is `+ŷ` (θ grows toward `+y`), its top row is `n̂₃ = +1`; and the mark puts
/// `+ŷ` a quarter across at mid-height and `+ẑ` on the top row. `mirrored` reads θ the other way round.
fn check_sphere(mirrored: bool) {
    let flip = |mut f: [f32; 4]| {
        if mirrored {
            f[1] = -f[1];
        }
        f
    };
    let at = |x: f64, y: f64| flip(field_at(Shape::Sphere, x, y, false).expect("the sphere"));
    let near = |f: [f32; 4], n: [f32; 3]| (0..3).all(|k| (f[k] - n[k]).abs() < 1e-6);
    let on = code(Status::On, Quotient::Sphere);
    println!(
        "sphere block: left {:?}, quarter {:?}, top {:?}",
        at(0.0, 0.5),
        at(0.25, 0.5),
        at(0.5, 0.0)
    );
    assert!(near(at(0.0, 0.5), [1.0, 0.0, 0.0]), "θ = 0 is not +x");
    assert!(
        near(at(0.25, 0.5), [0.0, 1.0, 0.0]),
        "θ does not grow toward +y"
    );
    assert!(at(0.5, 0.0)[2] > 0.999_999, "the top row is not n₃ = +1");
    let marked = |n: [f32; 3]| match mark(flip([n[0], n[1], n[2], on])) {
        Mark::At { at, .. } => at,
        other => panic!("{n:?} is not marked: {other:?}"),
    };
    let (y, z) = (marked([0.0, 1.0, 0.0]), marked([0.0, 0.0, 1.0]));
    println!("sphere marks: +y at {y:?}, +z at {z:?}");
    assert!(
        (y[0] - 0.25).abs() < 1e-6 && (y[1] - 0.5).abs() < 1e-6,
        "the mark of +y is not a quarter across"
    );
    assert!(z[1].abs() < 1e-6, "the mark of +z is not on the top row");
}

#[test]
fn chart_position_block_sphere_orientation() {
    check_sphere(false);
}

negative_control!(
    chart_position_block_sphere_orientation,
    "θ read the other way round",
    expected = "θ does not grow toward +y",
    check_sphere(true)
);
