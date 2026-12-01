//! Measurement M-C: the unfold's second sheet is not a repeat of the square.
//!
//! **Criterion**, written before any run: on `InvariantLE` at the register's defaults (`K_max`, `γ_K`; the frozen
//! configuration of the decode's cross-backend preset), a 256 × 256 sampling of `s̃ ∈ [1, 2]`, `t ∈ [0, 1]`
//! (`s̃ = 1 + i/255`, `t = j/255`) resolved by [`engine::edge::unfold::fold`] and decoded on the sheet it names, against
//! the square's 256 × 256 grid (`s = i/255`, `t = j/255`) on sheet 1. A pixel matches a grid state when its positions
//! are equal bitwise, `==` per component, and `‖Δp‖₂ ≤ 10⁻¹²·‖p‖₂` over the six momentum components, `p` the grid
//! state's (a zero `p` matches only an exactly equal one). PASS if every matching pixel is on a fold column (`i = 0`,
//! `i = 255`) or the `t = 0` row (`j = 0`). The control, sheet 1 mirrored (the repeat `s' = 2 − s̃` on sheet 1), must
//! match every pixel, else the measurement cannot see a repeat and the result is void. Precondition: no grid or pixel
//! decode is `Degenerate`, else void.

use engine::edge::unfold::fold;
use engine::edge::Sheet;
use kernel::chart::invariant::{decode_on_sheet, Invariant};
use kernel::chart::InvariantLE;
use kernel::decode::invariant::{Outcome, Sheet as KSheet};
use kernel::generated::links::Defaults;
use validation::{negative_control, GAMMA_K, K_MAX};

const N: usize = 256;

type Pixel = fn(f64) -> (KSheet, f64);

/// The unfold's own pixel map: [`fold`] names the canonical coordinate and the sheet.
fn unfolded(s: f64) -> (KSheet, f64) {
    let (x, sheet, _) = fold(s);
    (
        match sheet {
            Sheet::One => KSheet::One,
            Sheet::Two => KSheet::Two,
        },
        x,
    )
}

/// Sheet 1 mirrored: the repeat the unfold must not be.
fn mirrored(s: f64) -> (KSheet, f64) {
    (KSheet::One, 2.0 - s)
}

/// The number of pixels matching a grid state, and those off the fold columns and the `t = 0` row that do.
fn measure(map: Pixel) -> (usize, Vec<(usize, usize)>) {
    let c = InvariantLE(Invariant {
        z_cfg: [0.4, -0.233_868_08],
        z_mass: [0.2, -0.5],
        k_max: K_MAX.number(),
        gamma_k: GAMMA_K.number(),
    });
    let at = |s: f64, t: f64, sheet: KSheet| {
        let (d, o) = decode_on_sheet::<Defaults, f64, _>(&c, s, t, sheet);
        assert_ne!(
            o,
            Outcome::Degenerate,
            "the default configuration has no qualifying seed at ({s}, {t}): the measurement is void"
        );
        (
            d.ic.r,
            d.ic.p.iter().flatten().copied().collect::<Vec<f64>>(),
        )
    };
    let norm = |p: &[f64]| p.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut grid: Vec<(f64, [[f64; 2]; 3], Vec<f64>)> = (0..N)
        .flat_map(|j| (0..N).map(move |i| (i, j)))
        .map(|(i, j)| {
            let (r, p) = at(i as f64 / 255.0, j as f64 / 255.0, KSheet::One);
            (norm(&p), r, p)
        })
        .collect();
    grid.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut matched = 0;
    let mut off_fold = Vec::new();
    for j in 0..N {
        for i in 0..N {
            let (sheet, sp) = map(1.0 + i as f64 / 255.0);
            let (r, p) = at(sp, j as f64 / 255.0, sheet);
            let n = norm(&p);
            // `‖Δp‖ ≥ |‖p‖ − ‖p_g‖|`, so only grid states within 10⁻¹²‖p_g‖ of the pixel's norm can match: a necessary
            // condition, so the window loses no match.
            let lo = grid.partition_point(|g| g.0 < n * (1.0 - 2e-12) - 1e-300);
            let hit = grid[lo..]
                .iter()
                .take_while(|g| g.0 <= n * (1.0 + 2e-12) + 1e-300)
                .any(|(gn, gr, gp)| {
                    let near = if *gn == 0.0 {
                        p.iter().zip(gp).all(|(a, b)| a == b)
                    } else {
                        norm(&p.iter().zip(gp).map(|(a, b)| a - b).collect::<Vec<_>>())
                            <= 1e-12 * gn
                    };
                    r == *gr && near
                });
            if hit {
                matched += 1;
                if !(i == 0 || i == N - 1 || j == 0) {
                    off_fold.push((i, j));
                }
            }
        }
    }
    (matched, off_fold)
}

fn check(map: Pixel) {
    let (matched, off_fold) = measure(map);
    println!(
        "M-C: {matched} of {} pixels match a grid state, {} off the fold columns and the t = 0 row",
        N * N,
        off_fold.len()
    );
    assert!(
        off_fold.is_empty(),
        "M-C fails: {} pixels off the fold columns and the t = 0 row match a grid state, first {:?}",
        off_fold.len(),
        &off_fold[..off_fold.len().min(5)]
    );
}

#[test]
fn invariant_second_sheet_mc() {
    let (control, _) = measure(mirrored);
    assert_eq!(
        control,
        N * N,
        "the control matches {control} of {} pixels, not all: the measurement cannot see a repeat, void",
        N * N
    );
    check(unfolded);
}

negative_control!(
    invariant_second_sheet_mc,
    "the repeat (sheet 1 mirrored) matches the square's states off the fold",
    expected = "M-C fails",
    check(mirrored)
);
