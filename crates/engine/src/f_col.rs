//! The `f_col` diagnostic (Trani et al. 2024, A&A 689, A24, via design `principia_dd_replication.md` § 5.12): for each
//! pixel of a map of outcome classes, the fraction of its 12 nearest neighbours that have its own class. A pixel is
//! regular where the fraction is above 2/3 and chaotic where it is not.
//!
//! **The 12 nearest** on the pixel lattice are the offsets `(dx, dy)` with `dx² + dy² ≤ 4`, not the origin: 4 at distance
//! 1, 4 at `√2` and 4 at 2. The next ring is `√5`, so the 12 are a whole ring set and no tie breaks them.
//!
//! The plan is unclear here; chose, at the map's border, the neighbours that lie inside the map (the fraction of those),
//! and a map too small to have any (one pixel) is NaN, because a missing neighbour is no evidence of a different class.

/// The fraction above which a pixel is regular.
pub fn regular_above() -> f64 {
    2.0 / 3.0
}

/// The offsets of the 12 nearest lattice neighbours.
fn neighbours() -> impl Iterator<Item = (isize, isize)> {
    (-2isize..=2)
        .flat_map(|dy| (-2isize..=2).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| (dx, dy) != (0, 0) && dx * dx + dy * dy <= 4)
}

/// `f_col` of every pixel of the `width × height` map `classes`, row-major: the fraction of its in-map nearest
/// neighbours of the same class; NaN with no neighbour.
pub fn f_col<T: PartialEq>(classes: &[T], width: usize, height: usize) -> Vec<f64> {
    assert_eq!(classes.len(), width * height, "the map's size");
    let mut out = Vec::with_capacity(classes.len());
    for y in 0..height {
        for x in 0..width {
            let (mut inside, mut same) = (0u32, 0u32);
            for (dx, dy) in neighbours() {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                    continue;
                }
                inside += 1;
                same +=
                    u32::from(classes[ny as usize * width + nx as usize] == classes[y * width + x]);
            }
            out.push(if inside == 0 {
                f64::NAN
            } else {
                f64::from(same) / f64::from(inside)
            });
        }
    }
    out
}

/// Whether a pixel of fraction `f` is regular: strictly above 2/3.
pub fn is_regular(f: f64) -> bool {
    f > regular_above()
}
