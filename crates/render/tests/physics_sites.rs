//! The special configurations of three bodies as places on the shape sphere (`render::colour::scalar_field`), and which
//! library files a stain's code holds. Pass criteria, written before the runs:
//!
//! - `equal_masses_put_the_landmarks_on_the_table`: at equal masses the eight are the integrator note's table, within
//!   1e-15 a component.
//! - `the_fields_are_what_they_are_called`: height, polar angle, azimuth, every harmonic, and the collision distance
//!   opposite a collision at equal masses, at directions whose values follow from their definitions, within 1e-15; so a
//!   sign wrong in both the node and its twin is caught. Control: the directions upside down.
//! - `a_collision_is_never_far`: the distance is 0 at each collision and ½ at the poles, and nowhere above ½, at 4096
//!   random masses and directions. Control: a limit of 0.45.
//! - `euler_configurations_turn_as_one`: at 4096 random masses, ratios to 1000, the pull on each body at Euler's ratio is
//!   the same multiple of its place from the centre of mass, within 1e-12 of the largest pull. Control: the ratio of
//!   the order reversed.
//! - `the_quintic_gives_the_published_points`: with the Moon's share of the mass read off the Earth's place in the
//!   table, the Earth's distances from L1, L2 and L3 in Newtonian gravity are the table's (E. Battista
//!   et al., arXiv:1507.02902v4, Table I, printed to 16 digits), within 1e-14 of each. Control: the Earth and the Moon
//!   exchanged.
//! - `every_landmark_is_its_configuration`: each of the eight at 512 random masses is the shape map of three bodies
//!   placed so, within 1e-12 a component, and one unit long. Control: the masses of bodies 0 and 1 exchanged.
//! - `a_stain_holds_only_the_library_it_calls`: no file's functions are in the code of a stain that calls none; one
//!   that calls a file has it and those it calls, and no other.

use render::assemble::{Kind, Node, Occupant, Stain, Tier};
use render::colour::scalar_field::{
    azimuth, collision, euler, euler_ratio, harmonic, height, lagrange, physics, polar, stability,
    Direction,
};
use validation::negative_control;

fn numbers() -> impl FnMut() -> f64 {
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn near(got: Direction, want: Direction, tol: f64, what: &str) -> f64 {
    let off = (0..3).fold(0f64, |a, k| a.max((got[k] - want[k]).abs()));
    assert!(off <= tol, "{what}: {got:?} for {want:?}, off by {off:e}");
    off
}

fn check_table(m: [f64; 3]) {
    let h = 0.75f64.sqrt();
    let b = [[0.5, h, 0.0], [0.5, -h, 0.0], [-1.0, 0.0, 0.0]];
    for (k, b) in b.into_iter().enumerate() {
        near(collision(m, k), b, 1e-15, "a collision");
        near(euler(m, k), b.map(|v| -v), 1e-15, "an Euler point");
    }
    near(lagrange(m, true), [0.0, 0.0, 1.0], 1e-15, "Lagrange's");
    near(lagrange(m, false), [0.0, 0.0, -1.0], 1e-15, "Lagrange's");
}

#[test]
fn equal_masses_put_the_landmarks_on_the_table() {
    check_table([1.0; 3]);
}

negative_control!(
    equal_masses_put_the_landmarks_on_the_table,
    "one mass a thousandth more",
    expected = "a collision",
    check_table([1.0, 1.0, 1.001])
);

fn check_fields(up: f64) {
    let (h, r) = (0.5, 0.5f64.sqrt());
    let is = |what: &str, got: f64, want: f64| {
        assert!((got - want).abs() <= 1e-15, "{what}: {got} for {want}");
    };
    let north = [0.0, 0.0, up];
    is("Height north", height(north), 1.0);
    is("Height on the equator", height([1.0, 0.0, 0.0]), 0.5);
    is("Polar angle north", polar(north), 0.0);
    is("Polar angle half way down", polar([r, 0.0, r * up]), 0.25);
    is("Azimuth of +y", azimuth([0.0, 1.0, 0.0]), 0.25);
    is("Azimuth of −y", azimuth([0.0, -1.0, 0.0]), 0.75);
    let equal = [1.0; 3];
    let opposite = collision(equal, 0).map(|c| -c);
    is("opposite a collision", stability(opposite, equal), 0.25);
    // (ℓ, m) from (1, −1), m fastest, each where the formula is short; the last constants are the largest of
    // sin θ (5 cos² θ − 1) and of cos θ sin² θ.
    let (one, two) = (3.0 * 15f64.sqrt() / 16.0, 1.5 * 3f64.sqrt());
    let table = [
        ([0.0, 1.0, 0.0], 1.0),
        ([0.0, 0.0, 1.0], 1.0),
        ([1.0, 0.0, 0.0], 1.0),
        ([r, r, 0.0], 1.0),
        ([0.0, r, r], 1.0),
        ([1.0, 0.0, 0.0], -0.5),
        ([r, 0.0, r], 1.0),
        ([0.0, 1.0, 0.0], -1.0),
        ([0.75f64.sqrt(), h, 0.0], 1.0),
        ([h, h, r], two * r * h),
        ([0.0, 1.0, 0.0], -one),
        ([0.0, 0.0, 1.0], 1.0),
        ([1.0, 0.0, 0.0], -one),
        ([r, 0.0, r], two * r * h),
        ([1.0, 0.0, 0.0], 1.0),
    ];
    for (k, ([x, y, z], want)) in (0u32..).zip(table) {
        is(&format!("harmonic {k}"), harmonic(k, [x, y, z * up]), want);
    }
}

#[test]
fn the_fields_are_what_they_are_called() {
    check_fields(1.0);
}

negative_control!(
    the_fields_are_what_they_are_called,
    "north and south exchanged",
    expected = "Height north",
    check_fields(-1.0)
);

fn check_distance(most: f64) {
    let mut next = numbers();
    for _ in 0..4096 {
        let m = [0; 3].map(|_| 10f64.powf(-3.0 * next()));
        for k in 0..3 {
            assert!(stability(collision(m, k), m) <= 1e-15, "at a collision");
        }
        for z in [1.0, -1.0] {
            assert!((stability([0.0, 0.0, z], m) - 0.5).abs() <= 1e-15, "a pole");
        }
        let v = [0; 3].map(|_| 2.0 * next() - 1.0);
        let long = v.iter().map(|c| c * c).sum::<f64>().sqrt();
        let far = stability(v.map(|c| c / long), m);
        assert!(far <= most + 1e-15, "{far} from every collision");
    }
}

#[test]
fn a_collision_is_never_far() {
    check_distance(0.5);
}

negative_control!(
    a_collision_is_never_far,
    "a limit of 0.45",
    expected = "from every collision",
    check_distance(0.45)
);

/// How far the three pulls are from one multiple of the places, over the largest.
fn imbalance([a, b, c]: [f64; 3], x: f64) -> f64 {
    let (m, r) = ([a, b, c], [0.0, 1.0, 1.0 + x]);
    let centre = (b + c * r[2]) / (a + b + c);
    let pull = [0, 1, 2].map(|i: usize| {
        (0..3)
            .filter(|&j| j != i)
            .map(|j| m[j] * (r[j] - r[i]).signum() / (r[j] - r[i]).powi(2))
            .sum::<f64>()
    });
    // The outer two share the multiple that their separation gives.
    let rate = (pull[2] - pull[0]) / (r[2] - r[0]);
    let most = pull.iter().fold(0f64, |a, p| a.max(p.abs()));
    (0..3).fold(0f64, |w, i| w.max((pull[i] - rate * (r[i] - centre)).abs())) / most
}

fn check_balance(x: fn([f64; 3]) -> f64) {
    let mut next = numbers();
    let mut worst = 0f64;
    for _ in 0..4096 {
        let m = [0; 3].map(|_| 10f64.powf(-3.0 * next()));
        let off = imbalance(m, x(m));
        assert!(off <= 1e-12, "masses {m:?}: the pulls are off by {off:e}");
        worst = worst.max(off);
    }
    println!("the worst imbalance {worst:.1e} of 1e-12");
}

#[test]
fn euler_configurations_turn_as_one() {
    check_balance(|[a, b, c]| euler_ratio(a, b, c));
}

negative_control!(
    euler_configurations_turn_as_one,
    "the ratio of the bodies in the other order",
    expected = "the pulls are off",
    check_balance(|[a, b, c]| euler_ratio(c, b, a))
);

fn check_published(exchanged: bool) {
    // Metres: the separation, the Earth's distance from each point, and L1 from the centre of mass.
    let apart = 3.844e8;
    let published = [
        3.263_762_881_738_878e8,
        4.489_205_600_344_675e8,
        3.816_747_156_939_623e8,
    ];
    let share = (published[0] - 3.217_044_369_761_366e8) / apart;
    let (earth, moon) = if exchanged {
        (share, 1.0 - share)
    } else {
        (1.0 - share, share)
    };
    let got = [
        apart / (1.0 + euler_ratio(earth, 0.0, moon)),
        apart * (1.0 + euler_ratio(earth, moon, 0.0)),
        apart / euler_ratio(0.0, earth, moon),
    ];
    for (k, (g, p)) in got.iter().zip(published).enumerate() {
        let off = (g / p - 1.0).abs();
        println!("L{}: {g:.7} m for {p:.7} m, {off:.1e} of 1e-14", k + 1);
        assert!(off <= 1e-14, "L{} is off by {off:e}", k + 1);
    }
}

#[test]
fn the_quintic_gives_the_published_points() {
    check_published(false);
}

negative_control!(
    the_quintic_gives_the_published_points,
    "the Earth and the Moon exchanged",
    expected = "L1 is off",
    check_published(true)
);

/// The shape map of the bodies at `r`, from the mass-weighted Jacobi vectors.
fn shape(m: [f64; 3], r: [[f64; 2]; 3]) -> Direction {
    let inner = m[0] + m[1];
    let a = (m[0] * m[1] / inner).sqrt();
    let b = (m[2] * inner / (inner + m[2])).sqrt();
    let p = [0, 1].map(|k| a * (r[1][k] - r[0][k]));
    let l = [0, 1].map(|k| b * (r[2][k] - (m[0] * r[0][k] + m[1] * r[1][k]) / inner));
    let (pp, ll) = (p[0] * p[0] + p[1] * p[1], l[0] * l[0] + l[1] * l[1]);
    [
        (pp - ll) / (pp + ll),
        2.0 * (p[0] * l[0] + p[1] * l[1]) / (pp + ll),
        2.0 * (p[0] * l[1] - p[1] * l[0]) / (pp + ll),
    ]
}

fn check_configurations(of: fn([f64; 3]) -> [Direction; 8]) {
    let mut next = numbers();
    let mut worst = 0f64;
    for _ in 0..512 {
        let m = [0; 3].map(|_| 10f64.powf(-3.0 * next()));
        let got = of(m);
        for (i, g) in got.into_iter().enumerate() {
            let mut r = [[0.0; 2]; 3];
            match i {
                0..=2 => r[i] = [0.6, 0.8],
                3..=5 => {
                    let j = i - 3;
                    let (a, c) = ((j + 1) % 3, (j + 2) % 3);
                    r[a] = [-1.0, 0.0];
                    r[c] = [euler_ratio(m[a], m[j], m[c]), 0.0];
                }
                _ => {
                    r[1] = [1.0, 0.0];
                    r[2] = [
                        0.5,
                        if i == 6 {
                            0.75f64.sqrt()
                        } else {
                            -0.75f64.sqrt()
                        },
                    ];
                }
            }
            worst = worst.max(near(g, shape(m, r), 1e-12, &format!("landmark {i}")));
            let length = g.iter().map(|v| v * v).sum::<f64>().sqrt();
            assert!(
                (length - 1.0).abs() <= 1e-12,
                "landmark {i} is {length} long"
            );
        }
    }
    println!("the farthest component {worst:.1e} of 1e-12");
}

#[test]
fn every_landmark_is_its_configuration() {
    check_configurations(physics);
}

negative_control!(
    every_landmark_is_its_configuration,
    "the masses of the first two bodies exchanged",
    expected = "landmark 0",
    check_configurations(|[a, b, c]| physics([b, a, c]))
);

fn code(map: &str) -> String {
    let node = |kind, occupant, inputs: &[Option<usize>]| Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    };
    let stain = Stain::new(vec![
        node(Kind::Source, Occupant::Field("n".into()), &[]),
        node(Kind::Map, Occupant::Named(map.into()), &[Some(0)]),
        node(Kind::Out, Occupant::None, &[Some(1)]),
    ])
    .unwrap_or_else(|e| panic!("{e}"));
    render::assemble::assemble(&stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source
}

/// The files, by a function of each, that the code of the map `map` holds.
fn check_library(map: &str, want: [bool; 4]) {
    let code = code(map);
    let has = ["nhat_finite", "noise_hash", "lattice_cell", "site_physics"]
        .map(|f| code.contains(&format!("fn {f}(")));
    assert_eq!(has, want, "the library of {map}");
}

#[test]
fn a_stain_holds_only_the_library_it_calls() {
    check_library("length_value", [false; 4]);
    check_library("height", [true, false, false, false]);
    check_library("noise", [true, true, false, false]);
    check_library("checkers", [true, true, true, false]);
    check_library("stability", [true, false, false, true]);
}

negative_control!(
    a_stain_holds_only_the_library_it_calls,
    "a stain of checkers for one that calls nothing",
    expected = "the library of checkers",
    check_library("checkers", [false; 4])
);
