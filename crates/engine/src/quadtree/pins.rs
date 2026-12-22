//! The baseline cover and its ancestor chain: the coarse quads a view falls back on, which eviction never takes.
//!
//! The chain climbs from the cover a level at a time and ends at the first level where the cover's ancestors are at most
//! two columns by two rows. Don't climb to one common ancestor: levels have no top (a negative level is coarser than the
//! root), and a view across a dyadic line may have none for any number of levels.
//!
//! An address here is a cell's own, never its canonical quad's: the caller's key names the entry.

use super::QuadAddress;

/// The cells of `cover`, all of one level, and their ancestors up to the chain's end, each once, finest first.
pub fn baseline_chain(cover: &[QuadAddress]) -> Vec<QuadAddress> {
    let mut chain = Vec::new();
    let mut level = distinct(cover.iter().copied());
    loop {
        let ends = fits_two_by_two(&level);
        let above = level
            .iter()
            .map(|a| a.level.checked_sub(1).and_then(|up| a.ancestor_at(up)))
            .collect::<Option<Vec<_>>>();
        chain.append(&mut level);
        match above {
            Some(up) if !ends => level = distinct(up.into_iter()),
            _ => return chain,
        }
    }
}

fn distinct(cells: impl Iterator<Item = QuadAddress>) -> Vec<QuadAddress> {
    let mut out: Vec<QuadAddress> = cells.collect();
    out.sort_by_key(|a| (a.j, a.i));
    out.dedup();
    out
}

/// Whether the cells lie in at most two columns and two rows; true of none.
fn fits_two_by_two(cells: &[QuadAddress]) -> bool {
    let spans = |of: fn(&QuadAddress) -> i32| {
        let (lo, hi) = cells
            .iter()
            .map(of)
            .fold((i32::MAX, i32::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)));
        i64::from(hi) - i64::from(lo) <= 1
    };
    spans(|a| a.i) && spans(|a| a.j)
}
