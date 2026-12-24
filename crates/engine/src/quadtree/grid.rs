//! A fixed grid of quads: the cells of one level that cover the visible part of the slice plane, each its own quad
//! address and rectangle, and the one picture their texels make.
//!
//! **The grid** ([`Grid`], the cover of a view at a level) is a block of the level's lattice, whose cells tile the plane edge to edge: cell `(i, j)` is
//! `[i·s, (i+1)·s] × [j·s, (j+1)·s]` with `s = 2^-level`, every edge shared bit for bit with its neighbour's (the
//! side is a power of two, so the corners are exact). It covers the view's rectangle with the fewest cells, and
//! at most `max_quads` of them: past that it is the block around the view's centre, and the view's outer part is
//! uncovered. A view edge within rounding of a seam is on the seam (an edge `1e-9` of a cell past it pulls in no
//! further cell), so a pan and back never reaches for a row nothing shows.
//!
//! **The order.** Quads compute nearest the view's centre first ([`Grid::centre_first`]), the nearest by the distance
//! of the cell's centre.
//!
//! **The picture.** Each quad samples its cell at the centres of an `N × N` lattice, so neighbours' texel centres are
//! one `s/N` apart across a seam and the blocks of quads make one lattice of `nx·N × ny·N` texels over the grid's
//! rectangle ([`assemble`]): the picture a canvas draws, with a blank texel where a quad is not yet computed.
//! Don't give a quad a window of its own that is not its cell's: the seams would shift a texel.

use std::borrow::Cow;

use super::cache::{QuadCache, QuadKey, Source};
use super::repeat::Repeats;
use super::{Quad, QuadAddress};
use crate::contract::sim_config::SimConfig;
use crate::edge::Count;
use crate::field::{Field, Outcome, Record, Stored, NO_STEPS};
use crate::field_service::Body;

/// A block of cells of one level: `across[0]` columns from `first[0]` and `across[1]` rows from `first[1]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Grid {
    /// The level of every cell.
    pub level: i32,
    /// The column and row of the lower left cell.
    pub first: [i32; 2],
    /// The columns and rows, at least one each.
    pub across: [u32; 2],
}

impl Grid {
    /// The side of a cell, in the root's units.
    fn side(level: i32) -> f64 {
        super::pow2(-level)
    }

    /// The grid that covers `rect`, `[u₀, v₀, u₁, v₁]` in plane coordinates, at `level`: whole cells, at most
    /// `max_quads` of them (at least one), the block around the rectangle's centre where it is more.
    pub fn covering(rect: [f64; 4], level: i32, max_quads: usize) -> Self {
        let side = Self::side(level);
        // A fraction of a cell: finer than a view edge is ever set, coarser than the rounding of a pan and back.
        let tol = 1e-9;
        let max = u32::try_from(max_quads.max(1)).unwrap_or(u32::MAX);
        let run = |lo: f64, hi: f64| {
            let (a, b) = (lo / side, hi / side);
            // Cells are `i32`s: a view that far out is clamped, never wrapped.
            let reach = f64::from(i32::MAX / 2);
            let first = (a + tol).floor().clamp(-reach, reach);
            let end = (b - tol).ceil().clamp(first + 1.0, reach + 1.0);
            let centre = (0.5 * (a + b)).floor().clamp(first, end - 1.0);
            (first, (end - first) as u32, centre)
        };
        let mut axes =
            [run(rect[0], rect[2]), run(rect[1], rect[3])].map(|(first, count, centre)| {
                let (first, count) = keep(first as i32, count, centre as i32, count.min(max));
                (first, count, centre as i32)
            });
        while u64::from(axes[0].1) * u64::from(axes[1].1) > u64::from(max) {
            let k = usize::from(axes[1].1 > axes[0].1);
            let (first, count, centre) = axes[k];
            let (first, count) = keep(first, count, centre, count - 1);
            axes[k] = (first, count, centre);
        }
        Self {
            level,
            first: axes.map(|a| a.0),
            across: axes.map(|a| a.1),
        }
    }

    /// How many cells.
    pub fn len(&self) -> usize {
        self.across[0] as usize * self.across[1] as usize
    }

    /// Whether there are no cells: never, a grid has at least one.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The cell at column `x` and row `y` of the block, from its lower left.
    pub fn cell(&self, x: u32, y: u32) -> QuadAddress {
        QuadAddress {
            level: self.level,
            i: self.first[0] + x as i32,
            j: self.first[1] + y as i32,
        }
    }

    /// The cells, row by row from the bottom left: the order [`assemble`] takes its bodies in.
    pub fn cells(&self) -> Vec<QuadAddress> {
        (0..self.across[1])
            .flat_map(|y| (0..self.across[0]).map(move |x| self.cell(x, y)))
            .collect()
    }

    /// The position of `address` among [`Grid::cells`], `None` for a cell outside the grid.
    pub fn position(&self, address: QuadAddress) -> Option<usize> {
        let at = |k: usize, c: i32| {
            let d = i64::from(c) - i64::from(self.first[k]);
            (0..i64::from(self.across[k]))
                .contains(&d)
                .then_some(d as usize)
        };
        (address.level == self.level)
            .then(|| Some(at(1, address.j)? * self.across[0] as usize + at(0, address.i)?))
            .flatten()
    }

    /// The union of the cells' rectangles, `[u₀, v₀, u₁, v₁]`.
    pub fn rect(&self) -> [f64; 4] {
        let (a, b) = (
            self.cell(0, 0).rect(),
            self.cell(self.across[0] - 1, self.across[1] - 1).rect(),
        );
        [a[0], a[1], b[2], b[3]]
    }

    /// The cells nearest `centre` (a plane point) first: by the squared distance of the cell's centre, then row, then
    /// column, so the order is the same for the same grid and centre.
    pub fn centre_first(&self, centre: [f64; 2]) -> Vec<QuadAddress> {
        let mut cells = self.cells();
        let distance = |a: &QuadAddress| {
            let r = a.rect();
            (0..2)
                .map(|k| (0.5 * (r[k] + r[k + 2]) - centre[k]).powi(2))
                .sum::<f64>()
        };
        cells.sort_by(|a, b| {
            distance(a)
                .total_cmp(&distance(b))
                .then(a.j.cmp(&b.j))
                .then(a.i.cmp(&b.i))
        });
        cells
    }
}

/// The run of `keep` cells inside the run `count` cells from `first`, as centred on the cell `centre` as the run's ends
/// allow.
fn keep(first: i32, count: u32, centre: i32, keep: u32) -> (i32, u32) {
    let lo = i64::from(centre) - i64::from((keep - 1) / 2);
    let lo = lo.clamp(i64::from(first), i64::from(first) + i64::from(count - keep));
    (lo as i32, keep)
}

/// The quads to compute for the cells of `order`, in order: each cell's canonical quad ([`Repeats::image`]) with the key
/// it is cached under, where the cache does not hold it. Cells that are images of one quad ask for it once. Looking
/// quads up changes no quad's recency. `source` is what computes them: a quad another source computed is missing.
pub fn missing(
    order: &[QuadAddress],
    anchor: &SimConfig,
    n: usize,
    source: &Source,
    cache: &QuadCache,
) -> Vec<(Quad, QuadKey)> {
    let mut todo: Vec<(Quad, QuadKey)> = Vec::new();
    for &address in order {
        let key = QuadKey::from(anchor, &Quad { address, n }, source.clone());
        if cache.contains(&key) || todo.iter().any(|(_, k)| *k == key) {
            continue;
        }
        let quad = Quad {
            address: key.address,
            n,
        };
        todo.push((quad, key));
    }
    todo
}

/// The bodies of the grid's cells, [`Grid::cells`]'s order, as [`assemble`] takes them: each cell's canonical quad from
/// `cache`, copied through its [`Image`] where the cell is not its own canonical quad, `None` where the quad is not
/// held. A canonical cell borrows its body; the full chart is drawn on every axis, so an image cell is filled, never
/// dropped. Only the quads `source` computed are drawn.
pub fn cell_bodies<'a>(
    grid: &Grid,
    anchor: &SimConfig,
    n: usize,
    source: &Source,
    cache: &'a QuadCache,
) -> Vec<Option<Cow<'a, Body>>> {
    let repeats = Repeats::of_sim(anchor);
    grid.cells()
        .into_iter()
        .map(|address| {
            let image = repeats.image(address);
            let key = QuadKey::from(anchor, &Quad { address, n }, source.clone());
            cache.peek(&key).map(|body| {
                if image.canonical == address {
                    Cow::Borrowed(body)
                } else {
                    Cow::Owned(image.apply(body, n))
                }
            })
        })
        .collect()
}

/// Whether the cell `address` is drawn from another quad: its canonical quad is a different cell.
pub fn is_reused(anchor: &SimConfig, address: QuadAddress) -> bool {
    Repeats::of_sim(anchor).image(address).canonical != address
}

/// How many of the grid's cells are drawn from another quad, and how many are their own quad: the area statistics count
/// only the latter as systems, the former are repeats ([`Count::Repeat`]).
pub fn reused_cells(grid: &Grid, anchor: &SimConfig) -> [usize; 2] {
    let reused = grid
        .cells()
        .into_iter()
        .filter(|&a| is_reused(anchor, a))
        .count();
    [reused, grid.len() - reused]
}

/// The count of the pixels of the cell `address`: a system where it is its own canonical quad, a repeat where it is an
/// image of one.
pub fn count_of(anchor: &SimConfig, address: QuadAddress) -> Count {
    if is_reused(anchor, address) {
        Count::Repeat
    } else {
        Count::System
    }
}

/// The picture of the grid's quads: `bodies` are the quads' bodies, [`Grid::cells`]'s order, `None` where a quad is not
/// held. See [`assemble_from`], which this is with each quad drawn whole.
pub fn assemble(grid: &Grid, n: usize, bodies: &[Option<&Body>]) -> Option<Body> {
    let parts: Vec<Option<(&Body, [f64; 4])>> = bodies
        .iter()
        .map(|b| b.map(|b| (b, [0.0, 0.0, 1.0, 1.0])))
        .collect();
    assemble_from(grid, n, &parts)
}

/// The picture of the grid's cells: each part is a body and the rectangle of it, in its own `[0, 1]²`, that the cell
/// shows (a cell's own quad is the whole of it; an ancestor standing in for the cell is the part it covers, its texels
/// repeated). `None` where a cell has no part. The result is `nx·N × ny·N` samples with each cell's block where it
/// belongs and a blank sample (the default outcome, a zero record that has the masses of one present) in the others.
/// `None` where no cell has a part.
///
/// All stored where every body present is: one picture of records, read at the first one's values (a quad whose values
/// differ is left blank, never read at another's). Otherwise outcomes alone. A stand-in's records are a copy in this
/// picture only: the cache holds the ancestor once.
pub fn assemble_from(grid: &Grid, n: usize, parts: &[Option<(&Body, [f64; 4])>]) -> Option<Body> {
    assert_eq!(parts.len(), grid.len(), "a part for each cell, or none");
    fn outcomes_of(b: &Body) -> &Field {
        match b {
            Body::Stored(s) => &s.field,
            Body::Outcomes { field, .. } => field,
        }
    }
    let bodies: Vec<Option<&Body>> = parts.iter().map(|p| p.map(|(b, _)| b)).collect();
    let first = bodies.iter().flatten().next()?;
    let stored = bodies
        .iter()
        .flatten()
        .all(|b| matches!(b, Body::Stored(_)));
    let read = match first {
        Body::Stored(s) => Some(s.read),
        Body::Outcomes { .. } => None,
    };
    let bodies: Vec<Option<&Body>> = bodies
        .iter()
        .map(|b| {
            b.filter(|b| match (b, read) {
                (Body::Stored(s), Some(r)) if stored => s.read == r,
                _ => true,
            })
        })
        .collect();
    let [nx, ny] = grid.across.map(|a| a as usize);
    let width = nx * n;
    let mut field = Field {
        size: [width, ny * n],
        outcomes: vec![Outcome::default(); width * ny * n],
    };
    let mut records = Vec::new();
    let counted = bodies
        .iter()
        .flatten()
        .any(|b| matches!(b, Body::Stored(s) if s.steps.is_some()));
    let mut steps = (stored && counted).then(|| vec![NO_STEPS; width * ny * n]);
    if stored {
        let donor = bodies.iter().flatten().find_map(|b| match b {
            Body::Stored(s) => s.records.first().copied(),
            Body::Outcomes { .. } => None,
        });
        // The read side takes the masses from the first record: a blank one there must carry them.
        let mut blank = Record::default();
        if let Some(d) = donor {
            (blank.ic.m0, blank.ic.m1, blank.ic.m2) = (d.ic.m0, d.ic.m1, d.ic.m2);
        }
        records = vec![blank; width * ny * n];
    }
    for (c, body) in bodies.iter().enumerate() {
        let Some(body) = body else { continue };
        let uv = parts[c].map_or([0.0, 0.0, 1.0, 1.0], |(_, uv)| uv);
        let whole = uv == [0.0, 0.0, 1.0, 1.0];
        let (cx, cy) = (c % nx, c / nx);
        let from = outcomes_of(body);
        let at = |k: usize, lo: f64, hi: f64| source_texel(k, lo, hi, n);
        for y in 0..n {
            let dst = (cy * n + y) * width + cx * n;
            if whole {
                let src = y * n;
                field.outcomes[dst..dst + n].copy_from_slice(&from.outcomes[src..src + n]);
                if let Body::Stored(s) = body {
                    records[dst..dst + n].copy_from_slice(&s.records[src..src + n]);
                    if let (Some(to), Some(t)) = (&mut steps, &s.steps) {
                        to[dst..dst + n].copy_from_slice(&t[src..src + n]);
                    }
                }
                continue;
            }
            let row = at(y, uv[1], uv[3]) * n;
            for x in 0..n {
                let src = row + at(x, uv[0], uv[2]);
                field.outcomes[dst + x] = from.outcomes[src];
                if let Body::Stored(s) = body {
                    records[dst + x] = s.records[src];
                    if let (Some(to), Some(t)) = (&mut steps, &s.steps) {
                        to[dst + x] = t[src];
                    }
                }
            }
        }
    }
    if stored {
        let Body::Stored(s) = first else { return None };
        return Some(Body::Stored(Stored {
            field,
            records,
            read: s.read,
            steps,
        }));
    }
    let why = bodies.iter().flatten().find_map(|b| match b {
        Body::Outcomes { why, .. } => Some(why.clone()),
        Body::Stored(_) => None,
    })?;
    Some(Body::Outcomes { field, why })
}

/// The source texel under the middle of destination texel `k` along an axis of a cell `n` texels across, drawn from the
/// part `[lo, hi]` of its quad: what [`assemble_from`] copies and [`behind_from`] reads, so the two agree texel for texel.
fn source_texel(k: usize, lo: f64, hi: f64, n: usize) -> usize {
    let u = lo + (k as f64 + 0.5) / n as f64 * (hi - lo);
    ((u * n as f64).floor().max(0.0) as usize).min(n - 1)
}

/// Which texels of the picture [`assemble_from`] makes of `grid` stand a landing behind it (`crate::checkerboard`):
/// `parts[c]` is cell `c`'s checkerboard as the picture draws it (`Checker::drawn`) and the part of its quad it shows,
/// for a cell drawn from a checkered body, and `None` for a whole one or a blank. A texel is behind where its source
/// texel is off its phase. Row by row from the bottom, one plane: every copy of a texel stands at one landing.
pub fn behind_from(
    grid: &Grid,
    n: usize,
    parts: &[Option<(crate::checkerboard::Checker, [f64; 4])>],
) -> Vec<bool> {
    assert_eq!(parts.len(), grid.len(), "a part for each cell, or none");
    let [nx, ny] = grid.across.map(|a| a as usize);
    let width = nx * n;
    let mut behind = vec![false; width * ny * n];
    for (c, part) in parts.iter().enumerate() {
        let Some((checker, uv)) = part else { continue };
        let (cx, cy) = (c % nx, c / nx);
        for y in 0..n {
            let row = source_texel(y, uv[1], uv[3], n) * n;
            for x in 0..n {
                let src = row + source_texel(x, uv[0], uv[2], n);
                behind[(cy * n + y) * width + cx * n + x] = !checker.marches(src);
            }
        }
    }
    behind
}
