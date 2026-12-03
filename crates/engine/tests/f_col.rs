//! `f_col` (Trani et al. 2024): the fraction of a pixel's 12 nearest lattice neighbours with its own outcome class.
//!
//! **Criteria, written before the first run.**
//! - `f_col_uniform_and_odd_pixel`: on a uniform 9×9 map every pixel, the corners included, is exactly 1. With the centre
//!   pixel of another class, that pixel is exactly 0, and each of its 12 neighbours is exactly 11/12, every other pixel 1.
//!   Control: a diagnostic over the 8 nearest neighbours gives the centre's ring 7/8 and so misses 11/12.
//! - `f_col_boundary`: on a 10×10 map split into columns 0 to 4 and 5 to 9, a pixel in column 4 has 4 of its 12
//!   neighbours (the offsets with `dx ≥ 1`: three at `dx = 1`, one at `dx = 2`) in the other class: `f_col = 8/12`, which is
//!   not regular (regular is strictly above 2/3); column 3 has 1 of 12 across (`dx = 2`, `dy = 0`): `11/12`, regular;
//!   column 2 is 1. Control: the 8-neighbour diagnostic at column 4 gives 5/8, not 8/12.
//! - `f_col_edge`: the corner of a uniform map takes its in-map neighbours (5 of the 12) and is 1; a 1×1 map is NaN.
//!   Control: counting a missing neighbour as a different class gives the corner 5/12.

use engine::f_col::{f_col, is_regular};
use validation::negative_control;

/// The diagnostic over the offsets within `radius²`, for the controls.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
fn over(classes: &[u8], w: usize, h: usize, radius_sq: isize, missing_differs: bool) -> Vec<f64> {
    let mut out = Vec::new();
    for y in 0..h as isize {
        for x in 0..w as isize {
            let (mut n, mut same) = (0.0, 0.0);
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    if (dx, dy) == (0, 0) || dx * dx + dy * dy > radius_sq {
                        continue;
                    }
                    let (nx, ny) = (x + dx, y + dy);
                    let inside = nx >= 0 && ny >= 0 && nx < w as isize && ny < h as isize;
                    if !inside && !missing_differs {
                        continue;
                    }
                    n += 1.0;
                    if inside
                        && classes[(ny * w as isize + nx) as usize]
                            == classes[(y * w as isize + x) as usize]
                    {
                        same += 1.0;
                    }
                }
            }
            out.push(same / n);
        }
    }
    out
}

fn diagnostic(classes: &[u8], w: usize, h: usize, wrong: bool) -> Vec<f64> {
    if wrong {
        over(classes, w, h, 2, true)
    } else {
        f_col(classes, w, h)
    }
}

fn check_uniform_and_odd(radius: Option<isize>) {
    let (w, h) = (9, 9);
    let mut map = vec![0u8; w * h];
    let run = |m: &[u8]| match radius {
        None => f_col(m, w, h),
        Some(r) => over(m, w, h, r, false),
    };
    assert!(
        run(&map).iter().all(|&f| f == 1.0),
        "a uniform map is not all 1"
    );
    map[4 * w + 4] = 1;
    let f = run(&map);
    assert_eq!(f[4 * w + 4], 0.0, "the odd pixel is not 0");
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as isize - 4, y as isize - 4);
            let near = (dx, dy) != (0, 0) && dx * dx + dy * dy <= 4;
            if near {
                assert_eq!(
                    f[y * w + x],
                    11.0 / 12.0,
                    "a neighbour of the odd pixel misses 11/12"
                );
            } else if (dx, dy) != (0, 0) {
                assert_eq!(f[y * w + x], 1.0, "a far pixel is not 1");
            }
        }
    }
}

#[test]
fn f_col_uniform_and_odd_pixel() {
    check_uniform_and_odd(None);
}

negative_control!(
    f_col_uniform_and_odd_pixel,
    "the 8 nearest neighbours: the ring of the odd pixel misses 11/12",
    expected = "misses 11/12",
    check_uniform_and_odd(Some(2))
);

fn check_boundary(eight: bool) {
    let (w, h) = (10, 10);
    let map: Vec<u8> = (0..w * h).map(|i| u8::from(i % w >= 5)).collect();
    let f = if eight {
        over(&map, w, h, 2, false)
    } else {
        f_col(&map, w, h)
    };
    let row = 5;
    assert_eq!(f[row * w + 4], 8.0 / 12.0, "column 4 is not 8/12");
    assert!(!is_regular(f[row * w + 4]), "8/12 is regular");
    assert_eq!(f[row * w + 3], 11.0 / 12.0, "column 3 is not 11/12");
    assert!(is_regular(f[row * w + 3]), "11/12 is not regular");
    assert_eq!(f[row * w + 2], 1.0, "column 2 is not 1");
}

#[test]
fn f_col_boundary() {
    check_boundary(false);
}

negative_control!(
    f_col_boundary,
    "the 8 nearest neighbours: column 4 is 5/8",
    expected = "column 4 is not 8/12",
    check_boundary(true)
);

fn check_edge(wrong: bool) {
    let map = vec![3u8; 36];
    let corner = diagnostic(&map, 6, 6, wrong)[0];
    assert_eq!(
        corner, 1.0,
        "the corner of a uniform map is {corner}, not 1"
    );
    assert!(f_col(&[7u8], 1, 1)[0].is_nan(), "a 1×1 map is not NaN");
}

#[test]
fn f_col_edge() {
    check_edge(false);
}

negative_control!(
    f_col_edge,
    "a missing neighbour counted as another class: the corner is 5/12",
    expected = "the corner of a uniform map is",
    check_edge(true)
);
