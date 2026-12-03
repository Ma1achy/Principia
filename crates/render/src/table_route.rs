//! The fragment's table route: the CPU's backwards table (`engine::backwards_table`) as words a fragment searches.
//!
//! **What is uploaded.** [`Packed`] is one `u32` buffer, bound at [`crate::bind::TABLE_BINDING`]: a header, the key's
//! geometry (the mean, the two axes, the box), the nodes' block vectors, the cells' bucket starts, the buckets' members
//! and the baked answers, all f32 where a value and u32 where an index. The CPU table is the reference: nothing here
//! decides what the table holds, only how it is read ([`WGSL`] on the GPU, [`Packed::find`] its f32 twin).
//!
//! **The search** is the table's `Baked` route (`scan = 0`) or `Scan(w)`; `Exhaustive` is the reference, never run in
//! a fragment. The nearest node is the least squared distance in f32, the lowest node on an exact tie; f32 breaks a
//! near-tie the other way from f64's, so agreement with the CPU table is read as a distance, never a node index
//! (`fragment_table_route`). The time reverse is searched too, the nearer kept, as `Table::find_either` does.
//!
//! **What refines it.** [`WGSL`]'s `tbl_place` runs `k` Gauss–Newton steps on the chart's generated forward code
//! (`frag_decode`, then the blocks) from the node's point; with no forward code the table alone answers (`k = 0`).
//! The slopes are central differences of that code at a step of an eighth of a node: the generated decode carries no
//! slope code, and a difference only slows a Newton step, never moves the point it stops at.
//!
//! The plan is unclear here (the table's upload format, the step of the slopes and the count of steps are named
//! nowhere): chose the layout above, the eighth of a node and `k = 4`, because the CPU depth measurement's fragment
//! algorithm uses `k = 4` and a step of a node's fraction keeps f32 differences above rounding at the table's scale.

/// The route's WGSL: the table's binding and search, the blocks of a state and the Newton refinement. It calls the
/// chart's `frag_decode` and the generated `frag_encode`, so a module places it after both.
pub const WGSL: &str = include_str!("../wgsl/table_route.wgsl");

/// The header's length, in words.
pub const HEADER: usize = 16;

/// Words a node takes: nine block coordinates and a validity word.
pub const NODE_WORDS: usize = 10;

/// Words a query state takes in the test region ([`Packed::with_queries`]): fifteen f32 and one spare.
pub const QUERY_WORDS: usize = 16;

/// What a table is made of, read from `engine::backwards_table::Table`.
pub struct Parts<'a> {
    pub side: usize,
    pub keys: usize,
    pub nodes: &'a [Option<[f64; 9]>],
    pub centre: [f64; 9],
    pub axes: [[f64; 9]; 2],
    pub low: [f64; 2],
    pub span: [f64; 2],
    pub start: &'a [usize],
    pub members: &'a [usize],
    pub answer: &'a [usize],
}

/// A nearest node as the fragment finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub node: u32,
    /// The squared distance from the query, in f32.
    pub distance2: f32,
    /// The time reverse was the nearer.
    pub reversed: bool,
}

/// The table's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Packed {
    pub words: Vec<u32>,
}

/// The header's slots.
mod slot {
    pub const SIDE: usize = 0;
    pub const KEYS: usize = 1;
    pub const NODES: usize = 2;
    pub const START: usize = 3;
    pub const MEMBERS: usize = 4;
    pub const ANSWER: usize = 5;
    pub const GEOMETRY: usize = 6;
    pub const QUERIES: usize = 7;
    pub const STEP: usize = 8;
}

impl Packed {
    /// The words of `parts`: the header, the geometry (mean, two axes, `low`, `span`), the nodes, the bucket starts,
    /// the members and the answers.
    pub fn new(parts: &Parts<'_>) -> Packed {
        let mut words = vec![0u32; HEADER];
        let push_f = |w: &mut Vec<u32>, v: f64| w.push((v as f32).to_bits());
        words[slot::SIDE] = parts.side as u32;
        words[slot::KEYS] = parts.keys as u32;
        words[slot::GEOMETRY] = words.len() as u32;
        for c in parts.centre {
            push_f(&mut words, c);
        }
        for a in parts.axes {
            for c in a {
                push_f(&mut words, c);
            }
        }
        for c in parts.low.into_iter().chain(parts.span) {
            push_f(&mut words, c);
        }
        words[slot::NODES] = words.len() as u32;
        for n in parts.nodes {
            for k in 0..9 {
                push_f(&mut words, n.map_or(0.0, |v| v[k]));
            }
            words.push(u32::from(n.is_some()));
        }
        words[slot::START] = words.len() as u32;
        words.extend(parts.start.iter().map(|&i| i as u32));
        words[slot::MEMBERS] = words.len() as u32;
        words.extend(parts.members.iter().map(|&i| i as u32));
        words.push(0);
        words[slot::ANSWER] = words.len() as u32;
        words.extend(parts.answer.iter().map(|&i| i as u32));
        // The slopes' step: an eighth of a node.
        words[slot::STEP] = (0.125 / parts.side as f32).to_bits();
        Packed { words }
    }

    /// These words with the test region appended: one state a sample, [`QUERY_WORDS`] words each, `(m, r, p)` as f32.
    pub fn with_queries(mut self, states: &[[f32; 15]]) -> Packed {
        self.words[slot::QUERIES] = self.words.len() as u32;
        for s in states {
            self.words.extend(s.iter().map(|v| v.to_bits()));
            self.words.push(0);
        }
        self
    }

    fn at(&self, slot: usize) -> usize {
        self.words[slot] as usize
    }

    fn f(&self, i: usize) -> f32 {
        f32::from_bits(self.words[i])
    }

    /// The table's side, in nodes.
    pub fn side(&self) -> usize {
        self.at(slot::SIDE)
    }

    /// The step of the fragment's slopes, in the chart's address.
    pub fn step(&self) -> f32 {
        self.f(slot::STEP)
    }

    /// Node `k`'s block vector, none where the chart has no state.
    pub fn node(&self, k: usize) -> Option<[f32; 9]> {
        let o = self.at(slot::NODES) + k * NODE_WORDS;
        (self.words[o + 9] != 0).then(|| std::array::from_fn(|c| self.f(o + c)))
    }

    /// Node `k`'s chart point, in the plane's `[0, 1]²`.
    pub fn point(&self, k: usize) -> [f32; 2] {
        let s = self.side();
        let c = |i: usize| (i as f32 + 0.5) / s as f32;
        [c(k % s), c(k / s)]
    }

    /// The key cell of `q`: its projection's cell, clamped at the box's edge, every sum in order and in f32 as the
    /// fragment forms it.
    fn cell_of(&self, q: &[f32; 9]) -> usize {
        let g = self.at(slot::GEOMETRY);
        let keys = self.at(slot::KEYS);
        let d: [f32; 9] = std::array::from_fn(|k| q[k] - self.f(g + k));
        let at = |a: usize| {
            let mut p = 0.0f32;
            for (k, dk) in d.iter().enumerate() {
                p += dk * self.f(g + 9 + 9 * a + k);
            }
            let (low, span) = (self.f(g + 27 + a), self.f(g + 29 + a));
            match span > 0.0 {
                true => (((p - low) / span * keys as f32).max(0.0) as usize).min(keys - 1),
                false => 0,
            }
        };
        at(1) * keys + at(0)
    }

    fn bucket(&self, cell: usize) -> impl Iterator<Item = usize> + '_ {
        let (s, m) = (self.at(slot::START), self.at(slot::MEMBERS));
        let (a, b) = (
            self.words[s + cell] as usize,
            self.words[s + cell + 1] as usize,
        );
        (a..b).map(move |i| self.words[m + i] as usize)
    }

    fn nearest(
        &self,
        q: &[f32; 9],
        nodes: impl Iterator<Item = usize>,
        init: Option<(f32, usize)>,
    ) -> Option<(f32, usize)> {
        let mut best = init;
        for k in nodes {
            let Some(v) = self.node(k) else { continue };
            let mut d = 0.0f32;
            for (a, b) in q.iter().zip(&v) {
                let x = a - b;
                d += x * x;
            }
            if best.is_none_or(|(b, i)| d < b || (d == b && k < i)) {
                best = Some((d, k));
            }
        }
        best
    }

    /// The node nearest `q` by the baked route (`scan = 0`) or the `scan × scan` cells about its key cell.
    pub fn find_one(&self, q: &[f32; 9], scan: u32) -> Option<(f32, usize)> {
        let keys = self.at(slot::KEYS);
        let cell = self.cell_of(q);
        let answer = self.at(slot::ANSWER);
        let baked = || self.nearest(q, self.bucket(self.words[answer + cell] as usize), None);
        if scan == 0 {
            return baked();
        }
        let w = scan as usize;
        let (cx, cy) = (cell % keys, cell / keys);
        let first = |c: usize| c.saturating_sub(w / 2).min(keys.saturating_sub(w));
        let (x0, y0) = (first(cx), first(cy));
        let (x1, y1) = ((x0 + w).min(keys), (y0 + w).min(keys));
        let cells = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * keys + x));
        self.nearest(q, cells.flat_map(|c| self.bucket(c)), None)
            .or_else(baked)
    }

    /// [`Packed::find_one`] of `q` and of its time reverse, the nearer kept, the direct on a tie.
    pub fn find(&self, q: &[f32; 9], scan: u32) -> Option<Found> {
        let direct = self.find_one(q, scan)?;
        let reverse = {
            let mut r = *q;
            r[5..].iter_mut().for_each(|c| *c = -*c);
            r
        };
        Some(match self.find_one(&reverse, scan) {
            Some((d, k)) if d < direct.0 => Found {
                node: k as u32,
                distance2: d,
                reversed: true,
            },
            _ => Found {
                node: direct.1 as u32,
                distance2: direct.0,
                reversed: false,
            },
        })
    }
}
