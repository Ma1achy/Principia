//! The backwards table on the CPU: for a chart, the state-to-chart-point direction by a baked table and a search.
//!
//! **What it holds.** One table per chart plane at home scale, a `side × side` grid of nodes at the plane's pixel
//! centres `((i + ½)/side, (j + ½)/side)`, each node the chart's f64 forward value ([`Blocks::vector`], the nine
//! block coordinates `(μ₁, μ₂, n̂, p_ρ, p_λ)`, the metric the fold indicator uses), or none where the chart has no state
//! there. The table is the chart's, independent of the quadtree and the per-quad forward tables, and is rebuilt on a new
//! plane or chart, never on a pan, zoom or playhead move.
//!
//! **The key.** A state's key is its position in a two-dimensional plane through the nodes' block vectors: the plane
//! through their mean spanned by the direction to the farthest node and, orthogonal to it, the direction to the node
//! farthest from that line. The plane's bounding box is cut into `keys × keys` cells and a state falls in the cell of
//! its projection, clamped at the box's edge. Don't take the key from the chart's own `(u, v)`: the point of a state is
//! what is being asked for.
//!
//! **The bake** buckets each node into its cell. A cell with no node answers with the nearest filled cell's bucket
//! (a flood outward from the filled cells in index order), so the baked route has an answer everywhere.
//!
//! **The fold flag.** A cell is folded where its bucket holds nodes whose chart points are not neighbours: two parts of
//! the plane land in one key cell, which the key cannot tell apart, so the answer there is the nearest and not the only
//! copy. A node is folded where the signed fold indicator ([`fold_signs`]) puts it on the minority side.
//!
//! **The routes** ([`Route`]): `Baked`, the bucket the key's cell points to; `Scan(w)`, every bucket in the `w × w`
//! cells about the key's cell, the baked answer where none of them holds a node; `Exhaustive`, every node, the
//! reference a route's answer is judged against. Each returns the node nearest the query in the blocks' Euclidean
//! metric, the lowest index on a tie.
//!
//! **A state's key vector** ([`state_blocks`]) is taken from its canonical form (`kernel::canon::canonicalise`, step 0
//! the size gauge among its steps), so a state at any size `I` is looked up as its `I = 1` self. Don't read the blocks
//! off the raw state: at `I ≠ 1` they are another system's.
//!
//! **The time reverse** ([`Table::find_either`]): on an unfolded chart the table holds the first sheet only, so a state
//! is looked up as itself and as its time reverse (`p → −p`), the nearer kept and the reverse recorded. The metric is
//! invariant under `p → −p`, which is what makes that exact.
//!
//! The plan is unclear here (the key, its size and the scan's meaning are not defined anywhere): chose the key above
//! and a scan of `w × w` key cells, because the key then needs no per-chart knowledge and the scan's cost is a count
//! the caller sets.

use kernel::canon;
use kernel::decode::{Degenerate, Ic};

use crate::path::blend::{carries, fold_signs, Blocks, Folds};

/// A block vector `(μ₁, μ₂, n̂, p_ρ, p_λ)`.
pub type Vector = [f64; 9];

/// How a search is carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The bucket of the key's cell, or the nearest filled cell's.
    Baked,
    /// Every bucket in the `w × w` key cells about the key's cell.
    Scan(usize),
    /// Every node.
    Exhaustive,
}

/// What a search found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// The node, row-major from the bottom-left of the plane.
    pub node: usize,
    /// The distance from the query to the node's value, in the blocks' metric.
    pub distance: f64,
    /// The time reverse was the nearer ([`Table::find_either`]); `false` from a plain search.
    pub reversed: bool,
}

/// A chart's backwards table.
#[derive(Clone, Debug)]
pub struct Table {
    side: usize,
    keys: usize,
    nodes: Vec<Option<Vector>>,
    centre: Vector,
    axes: [Vector; 2],
    low: [f64; 2],
    span: [f64; 2],
    /// Per key cell, the start of its bucket in `members`, one past the last cell's end last.
    start: Vec<usize>,
    members: Vec<usize>,
    /// Per key cell, the filled cell whose bucket answers the baked route.
    answer: Vec<usize>,
    cell_fold: Vec<bool>,
    folds: Folds,
}

fn dot(a: &Vector, b: &Vector) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn minus(a: &Vector, b: &Vector) -> Vector {
    std::array::from_fn(|k| a[k] - b[k])
}

/// The unit vector along `v`, or the zero vector where `v` is zero.
fn unit(v: Vector) -> Vector {
    let n = dot(&v, &v).sqrt();
    match n > 0.0 {
        true => v.map(|c| c / n),
        false => [0.0; 9],
    }
}

/// The block vector of a canonical state `ic` decoded with `tag`, `None` where a blend would not carry it: a non-finite
/// state or a tag a blend drops.
pub fn forward_of(ic: &Ic<f64>, tag: Option<Degenerate>) -> Option<Vector> {
    carries(tag, ic).then(|| Blocks::of(ic).vector())
}

/// The key vector of a state at any size: the blocks of its canonical form.
pub fn state_blocks(ic: &Ic<f64>) -> Vector {
    Blocks::of(&canon::canonicalise(ic).ic).vector()
}

/// `v` as its time reverse: every momentum negated.
pub fn reversed(v: &Vector) -> Vector {
    std::array::from_fn(|k| if k >= 5 { -v[k] } else { v[k] })
}

impl Table {
    /// The table of `side × side` nodes with `keys × keys` key cells, node `(i, j)` the value of `forward` at the pixel
    /// centre `((i + ½)/side, (j + ½)/side)`. `side` is at least 3, the fold indicator's grid.
    pub fn bake(side: usize, keys: usize, forward: impl Fn([f64; 2]) -> Option<Vector>) -> Table {
        assert!(
            side >= 3 && keys >= 1,
            "a table needs three nodes a side and a key cell"
        );
        let centre_of = |i: usize| (i as f64 + 0.5) / side as f64;
        let nodes: Vec<Option<Vector>> = (0..side * side)
            .map(|k| forward([centre_of(k % side), centre_of(k / side)]))
            .collect();
        Self::from_nodes(side, keys, nodes)
    }

    /// The table of already evaluated `nodes`.
    pub fn from_nodes(side: usize, keys: usize, nodes: Vec<Option<Vector>>) -> Table {
        assert_eq!(nodes.len(), side * side, "one value a node");
        let valid: Vec<&Vector> = nodes.iter().flatten().collect();
        let mut centre = [0.0; 9];
        for v in &valid {
            for k in 0..centre.len() {
                centre[k] += v[k] / valid.len() as f64;
            }
        }
        // The farthest node from `from`, the lowest index on a tie, as a displacement from the centre with `along`
        // removed: the next axis.
        let farthest = |along: Option<&Vector>| -> Vector {
            let mut best = (0.0, [0.0; 9]);
            for v in &valid {
                let mut d = minus(v, &centre);
                if let Some(e) = along {
                    let c = dot(&d, e);
                    d = std::array::from_fn(|k| d[k] - c * e[k]);
                }
                let n = dot(&d, &d);
                if n > best.0 {
                    best = (n, d);
                }
            }
            unit(best.1)
        };
        let e1 = farthest(None);
        let e2 = farthest(Some(&e1));
        let axes = [e1, e2];
        let project = |v: &Vector| {
            let d = minus(v, &centre);
            [dot(&d, &axes[0]), dot(&d, &axes[1])]
        };
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for v in &valid {
            let p = project(v);
            for a in 0..2 {
                low[a] = low[a].min(p[a]);
                high[a] = high[a].max(p[a]);
            }
        }
        let (low, span) = match valid.is_empty() {
            true => ([0.0; 2], [0.0; 2]),
            false => (low, [high[0] - low[0], high[1] - low[1]]),
        };
        let folds = fold_signs(side, &nodes);
        let mut table = Table {
            side,
            keys,
            nodes,
            centre,
            axes,
            low,
            span,
            start: Vec::new(),
            members: Vec::new(),
            answer: Vec::new(),
            cell_fold: Vec::new(),
            folds,
        };
        table.fill();
        table
    }

    /// The buckets, the baked answer of every cell and the cells' fold flags.
    fn fill(&mut self) {
        let cells = self.keys * self.keys;
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); cells];
        for (k, v) in self.nodes.iter().enumerate() {
            if let Some(v) = v {
                buckets[self.cell_of(v)].push(k);
            }
        }
        self.start = Vec::with_capacity(cells + 1);
        self.members = Vec::new();
        for b in &buckets {
            self.start.push(self.members.len());
            self.members.extend(b);
        }
        self.start.push(self.members.len());
        let side = self.side;
        self.cell_fold = buckets
            .iter()
            .map(|b| {
                b.iter().any(|&a| {
                    b.iter().any(|&c| {
                        let (ax, ay) = (a % side, a / side);
                        let (cx, cy) = (c % side, c / side);
                        ax.abs_diff(cx).max(ay.abs_diff(cy)) > 1
                    })
                })
            })
            .collect();
        // The answers: a flood outward from the filled cells, in index order, to the eight neighbours.
        let mut answer = vec![usize::MAX; cells];
        let mut queue = std::collections::VecDeque::new();
        for (c, b) in buckets.iter().enumerate() {
            if !b.is_empty() {
                answer[c] = c;
                queue.push_back(c);
            }
        }
        let keys = self.keys;
        while let Some(c) = queue.pop_front() {
            let (cx, cy) = ((c % keys) as isize, (c / keys) as isize);
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= keys as isize || y >= keys as isize {
                    continue;
                }
                let n = y as usize * keys + x as usize;
                if answer[n] == usize::MAX {
                    answer[n] = answer[c];
                    queue.push_back(n);
                }
            }
        }
        self.answer = answer;
    }

    /// The key cell of a block vector: its projection's cell, clamped at the box's edge.
    fn cell_of(&self, v: &Vector) -> usize {
        let d = minus(v, &self.centre);
        let at = |a: usize| {
            let p = dot(&d, &self.axes[a]);
            match self.span[a] > 0.0 {
                true => {
                    let f = (p - self.low[a]) / self.span[a] * self.keys as f64;
                    (f.max(0.0) as usize).min(self.keys - 1)
                }
                false => 0,
            }
        };
        at(1) * self.keys + at(0)
    }

    /// The table as the words the fragment searches (`render::table_route`): the same nodes, key and buckets, rounded
    /// to f32.
    pub fn packed(&self) -> render::table_route::Packed {
        render::table_route::Packed::new(&render::table_route::Parts {
            side: self.side,
            keys: self.keys,
            nodes: &self.nodes,
            centre: self.centre,
            axes: self.axes,
            low: self.low,
            span: self.span,
            start: &self.start,
            members: &self.members,
            answer: &self.answer,
        })
    }

    /// The table's side, in nodes.
    pub fn side(&self) -> usize {
        self.side
    }

    /// The key cells a side.
    pub fn keys(&self) -> usize {
        self.keys
    }

    /// Node `k`'s value, none where the chart has no state there.
    pub fn node(&self, k: usize) -> Option<&Vector> {
        self.nodes[k].as_ref()
    }

    /// Node `k`'s chart point, in the plane's `[0, 1]²`.
    pub fn point(&self, k: usize) -> [f64; 2] {
        let c = |i: usize| (i as f64 + 0.5) / self.side as f64;
        [c(k % self.side), c(k / self.side)]
    }

    /// The nodes with a value.
    pub fn filled(&self) -> usize {
        self.nodes.iter().flatten().count()
    }

    /// The key cell of `v`.
    pub fn key(&self, v: &Vector) -> usize {
        self.cell_of(v)
    }

    /// Whether key cell `c` is folded: its bucket holds nodes whose chart points are not neighbours.
    pub fn cell_folded(&self, c: usize) -> bool {
        self.cell_fold[c]
    }

    /// The signed fold indicator of the nodes.
    pub fn folds(&self) -> &Folds {
        &self.folds
    }

    /// Whether node `k` is on the minority side of the signed fold indicator: where the plane is turned over, the sign
    /// fewer of the defined nodes carry.
    pub fn node_folded(&self, k: usize) -> bool {
        let s = self.folds.sigma[k];
        let negative = self.folds.sigma.iter().filter(|x| **x < 0).count();
        let positive = self.folds.sigma.iter().filter(|x| **x > 0).count();
        match negative.cmp(&positive) {
            std::cmp::Ordering::Less => s < 0,
            std::cmp::Ordering::Greater => s > 0,
            std::cmp::Ordering::Equal => false,
        }
    }

    /// The Chebyshev distance of two nodes' chart points, in nodes: the round trip's error in cells.
    pub fn cells_apart(&self, a: usize, b: usize) -> usize {
        let s = self.side;
        (a % s).abs_diff(b % s).max((a / s).abs_diff(b / s))
    }

    /// The nearest of `nodes` to `q` as `(squared distance, node)`, the lowest index on a tie, no farther than `init`'s
    /// answer where one is given.
    fn nearest(
        &self,
        q: &Vector,
        nodes: impl Iterator<Item = usize>,
        init: Option<(f64, usize)>,
    ) -> Option<(f64, usize)> {
        let mut best = init;
        for k in nodes {
            let Some(v) = &self.nodes[k] else { continue };
            // The sum stops once it passes the best so far, which a nearer node never does: the same value, sooner.
            let bound = best.map_or(f64::INFINITY, |(b, _)| b);
            let mut d = 0.0;
            for c in 0..q.len() {
                let x = q[c] - v[c];
                d += x * x;
                if d > bound {
                    break;
                }
            }
            if best.is_none_or(|(b, i)| d < b || (d == b && k < i)) {
                best = Some((d, k));
            }
        }
        best
    }

    fn found(best: Option<(f64, usize)>) -> Option<Found> {
        best.map(|(d, node)| Found {
            node,
            distance: d.sqrt(),
            reversed: false,
        })
    }

    fn bucket(&self, c: usize) -> &[usize] {
        &self.members[self.start[c]..self.start[c + 1]]
    }

    /// The node nearest the query vector `q` by `route`; none for a table with no node.
    pub fn find(&self, q: &Vector, route: Route) -> Option<Found> {
        if self.filled() == 0 {
            return None;
        }
        let cell = self.cell_of(q);
        let baked = || self.nearest(q, self.bucket(self.answer[cell]).iter().copied(), None);
        Self::found(match route {
            // Seeded with the baked answer, which only lets the search stop sooner: the minimum is the same.
            Route::Exhaustive => self.nearest(q, 0..self.nodes.len(), baked()),
            Route::Baked => baked(),
            Route::Scan(w) => {
                let (cx, cy) = (cell % self.keys, cell / self.keys);
                let first = |c: usize| c.saturating_sub(w / 2).min(self.keys.saturating_sub(w));
                let (x0, y0) = (first(cx), first(cy));
                let (x1, y1) = ((x0 + w).min(self.keys), (y0 + w).min(self.keys));
                let cells = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * self.keys + x));
                self.nearest(q, cells.flat_map(|c| self.bucket(c).iter().copied()), None)
                    .or_else(baked)
            }
        })
    }

    /// [`Table::find`] of `q` and of its time reverse, the nearer kept (the direct on a tie), the reverse recorded.
    pub fn find_either(&self, q: &Vector, route: Route) -> Option<Found> {
        let direct = self.find(q, route)?;
        match self.find(&reversed(q), route) {
            Some(r) if r.distance < direct.distance => Some(Found {
                reversed: true,
                ..r
            }),
            _ => Some(direct),
        }
    }
}
