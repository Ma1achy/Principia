//! `mark_clamped_saturated`: Overlays › Chart › clamped / saturated areas is a toggle in the overlay set,
//! off by default, that marks exactly the pixels the edge kinds class clamped or saturated and no other, and tells the
//! figure's shader through one flag. Each check also runs on an input it must reject, through `rejects`.
//!
//! Criteria:
//! - The overlay is off in `Overlays::default()`, and the menu's toggle flips that flag and no other (exact).
//! - On a 24 × 24 grid of pixel centres over `[-½, 3/2]²`, resolved by the edge kinds (unfold on `s`, a squash past
//!   `t = 1`, a clamp below `t = 0`), the marked pixels are exactly those with `t < 0` or `t > 1`: 12 rows of 24, 288 of
//!   576. A pixel inside the square, and one the unfold alone moved, are never marked.
//! - Overlay off: every pixel's colour comes back bit for bit. On: an unmarked pixel's colour comes back bit for bit,
//!   a dimmed one is `0.45 ×` its colour within 1e-7 per channel, and the hatch covers exactly 16 of the 64 pixels of
//!   an 8 × 8 block.

use engine::contract::render_state::Overlays;
use engine::edge::{clamp, saturate, unfold, Kind, Resolved};

use super::support::rejects;
use crate::explore::clamped_marks::{
    mask, shade, uniform, Look, Uniform, DIM_PERCENT, HATCH_PERIOD, HATCH_RGB, HATCH_WIDTH,
};
use crate::explore::overlays_menu::{self, flag, toggled, GROUPS, TOGGLES};

const N: usize = 24;
const ID: &str = "ov_clamped_saturated";

fn centre(i: usize) -> f64 {
    -0.5 + (i as f64 + 0.5) / 12.0
}

/// The pixel at `at` after the edge kinds: the `t` edges act where they apply, else the `s` unfold.
fn resolved(at: [f64; 2]) -> Resolved {
    let squash = saturate::Squash {
        sigma: 1.0,
        p_s: 1.0,
        p0: 1.5,
    };
    let (up, _) = saturate::resolve(at, 1, &squash, Kind::Saturate, true);
    if up.applied.is_some() {
        return up;
    }
    let down = clamp::to_range(at, [(None, None), (Some(0.0), Some(1.0))], Kind::Clamp);
    if down.applied.is_some() {
        return down;
    }
    unfold::resolve(at, 0, Kind::Unfold, [true, true])
}

fn grid() -> Vec<([f64; 2], Resolved)> {
    (0..N)
        .flat_map(|j| (0..N).map(move |i| [centre(i), centre(j)]))
        .map(|at| (at, resolved(at)))
        .collect()
}

fn on(look: Look) -> Uniform {
    uniform(
        &Overlays {
            clamped_saturated: true,
            ..Overlays::default()
        },
        look,
    )
}

#[test]
fn mark_clamped_saturated_is_off_by_default_and_flips_alone() {
    assert!(!Overlays::default().clamped_saturated);
    assert_eq!(uniform(&Overlays::default(), Look::Dim).on, 0);
    let i = TOGGLES
        .iter()
        .position(|(id, _)| *id == ID)
        .expect("the toggle");
    let chart: usize = GROUPS[..2].iter().map(|(_, n)| n).sum();
    assert!(
        (chart..chart + GROUPS[2].1).contains(&i),
        "in the Chart group"
    );
    let flipped = toggled(&Overlays::default(), i);
    assert!(flipped.clamped_saturated);
    assert_eq!(
        flipped,
        Overlays {
            clamped_saturated: true,
            ..Overlays::default()
        }
    );
    assert_eq!(uniform(&flipped, Look::Hatch), Uniform { on: 1, look: 1 });
    assert_eq!(overlays_menu::count_on(&flipped), 1);
    rejects("a toggle that flips another flag", || {
        let mut wrong = Overlays::default();
        *flag(&mut wrong, i + 1) = true;
        assert_eq!(wrong, flipped);
    });
}

#[test]
fn mark_clamped_saturated_marks_exactly_the_clamped_and_saturated_pixels() {
    let pixels = grid();
    let got = mask(&pixels.iter().map(|(_, r)| *r).collect::<Vec<_>>());
    let want: Vec<bool> = pixels
        .iter()
        .map(|([_, t], _)| *t < 0.0 || *t > 1.0)
        .collect();
    assert_eq!(got, want);
    assert_eq!(got.iter().filter(|m| **m).count(), 288);
    // The unfold moved pixels with `s` outside the square and `t` inside: present, and not marked.
    let unfolded = pixels
        .iter()
        .filter(|([s, t], r)| {
            (0.0..=1.0).contains(t) && (*s < 0.0 || *s > 1.0) && r.applied.is_some()
        })
        .count();
    assert_eq!(unfolded, 12 * 12);
    rejects("a mask that also marks the unfold", || {
        let wrong: Vec<bool> = pixels.iter().map(|(_, r)| r.applied.is_some()).collect();
        assert_eq!(wrong, want);
    });
    rejects("a mask that marks a pixel inside the square", || {
        let wrong: Vec<bool> = pixels
            .iter()
            .map(|([s, t], r)| {
                (0.0..=1.0).contains(s) && (0.0..=1.0).contains(t)
                    || crate::explore::clamped_marks::marked(r)
            })
            .collect();
        assert_eq!(wrong, want);
    });
}

#[test]
fn mark_clamped_saturated_draws_only_marked_pixels_and_only_when_on() {
    let pixels = grid();
    let marks = mask(&pixels.iter().map(|(_, r)| *r).collect::<Vec<_>>());
    let rgb = |k: usize| {
        [
            0.2 + 0.01 * (k % 7) as f32,
            0.5,
            0.9 - 0.01 * (k % 5) as f32,
        ]
    };
    let off = uniform(&Overlays::default(), Look::Dim);
    for (k, m) in marks.iter().enumerate() {
        let xy = [(k % N) as u32, (k / N) as u32];
        assert_eq!(shade(rgb(k), *m, off, xy), rgb(k), "off changes pixel {k}");
        let dim = shade(rgb(k), *m, on(Look::Dim), xy);
        if *m {
            for (got, c) in dim.iter().zip(rgb(k)) {
                let w = c * (DIM_PERCENT as f32 / 100.0);
                assert!((got - w).abs() <= 1e-7, "dim {k}: {got} vs {w}");
            }
        } else {
            assert_eq!(dim, rgb(k), "a system pixel {k} dimmed");
        }
    }
    rejects(
        "a shade that ignores the mask and dims a system pixel",
        || {
            let inside = marks.iter().position(|m| !*m).expect("an unmarked pixel");
            assert_eq!(shade(rgb(inside), true, on(Look::Dim), [0, 0]), rgb(inside));
        },
    );
}

#[test]
fn mark_clamped_saturated_hatch_covers_its_share() {
    let rgb = [0.3, 0.6, 0.9];
    let stripes = (0..8u32)
        .flat_map(|y| (0..8u32).map(move |x| [x, y]))
        .filter(|xy| shade(rgb, true, on(Look::Hatch), *xy) == HATCH_RGB)
        .count();
    assert_eq!(stripes as u32, 8 * HATCH_WIDTH * 8 / HATCH_PERIOD);
    assert_eq!(stripes, 16);
    for xy in [[0, 5], [3, 3], [7, 0]] {
        if (xy[0] + xy[1]) % HATCH_PERIOD >= HATCH_WIDTH {
            assert_eq!(shade(rgb, true, on(Look::Hatch), xy), rgb);
        }
    }
    assert_eq!(shade(rgb, false, on(Look::Hatch), [0, 0]), rgb);
    rejects("a hatch that covers every pixel", || {
        assert_eq!(
            (0..64u32)
                .filter(|k| shade(rgb, true, on(Look::Dim), [k % 8, k / 8]) == HATCH_RGB)
                .count(),
            16
        );
    });
}
