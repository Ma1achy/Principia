//! Merging under the playhead, measured: the live tree boundary by boundary on two real views, and whether a footprint
//! that resolves late in the run flips back and forth without a latch. A measurement: it reports and never fails on a
//! number.
//!
//! **The views** are `adaptive_measure`'s: *near-field* (the free-fall plane at Burrau's masses 3:4:5) and the *sea
//! chart* (the latent `config_stability` plane), horizon 10, the sim key's defaults otherwise (`Δ_sync = 1/8`, so 80
//! landings).
//!
//! **The march.** Lattices `T = 3..7` (`2^T` texels a side over the root), `E + 1 = 4` copies a texel (the shipped High
//! tier), each copy marched once in column mode and read at every fourth landing, `k = 4, 8, …, 80` (`t = 0.5, 1, …,
//! 10`): 20 boundaries, the last the horizon. Each row is read with its own landing's read-side values
//! (`Grid::with_top(k)`), never the horizon's. A footprint that flips between two sampled boundaries is not seen.
//!
//! **The tree.** `N = 8`, grain 8, the floor a trigger, `tau = 1e-2`, the register's `alpha_lo`, `MAX_REL_DEPTH = 6`,
//! the deepest level 4 (lattice 7). The screen is 32 px over the root, so the camera splits levels 0 and 1 and the
//! criterion decides depth from level 2 down: merges happen only where the criterion decides. At each boundary the live
//! tree ([`adaptive::live::Live`]) is passed until it stands still (every quad is held, so it converges), and its counts
//! read: resident (the quads the tree holds), computed (every quad the tree has taken in since the start, a quad taken in
//! again after a merge counted again) and merged (quads released).
//!
//! **The criteria, written before any run.**
//! 1. *The tree does not flip without a latch.* A *re-split* is a quad released by a merge at one boundary and taken in
//!    again at a later one. PASS iff on both views the re-splits are at most 5% of the quads released over the run.
//! 2. *A late-resolving footprint flips back and forth without a latch.* Per footprint (texel) of lattice 7: *late* iff
//!    it is unresolved at some boundary with `t > 5` and resolved at the horizon; a *flip* is a boundary at which it is
//!    unresolved after having been resolved at an earlier boundary that itself followed an unresolved one
//!    (unresolved → resolved → unresolved). YES iff on either view at least 10% of the late footprints flip at least
//!    once; else NO. Reported with the flips split by what made the footprint unresolved again (spread over `tau`, the
//!    copies' event classes disagreeing, undetermined): a running copy's event class is its tightest pair now, so class
//!    disagreement can change between landings for reasons that are not late resolution.
//! 3. *What a latch costs.* The same live tree with a per-footprint running-max latch (a footprint is unresolved at a
//!    boundary iff it has been unresolved at any boundary so far): resident (mean over the boundaries, peak, final) and
//!    computed with and without it, the difference and its share of the no-latch resident count. Reported, no pass.
//!    The latch lives here only, never in the engine.
//!
//! `cargo run --release -p engine --example merge_measure -- march <near|sea> <dir>` marches the lattices into `<dir>`
//! (a lattice already there is kept); `... -- replay <near|sea> <dir>` prints the tables.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use engine::chart_presets::ChartPreset;
use engine::contract::sim_config::{ChartId, Horizon, Links, SimConfig, Window};
use engine::field::record::{NoTap, Record};
use engine::field::Marcher;
use engine::first_slice::Quad as SliceQuad;
use engine::outcome_presets::Preset;
use engine::quadtree::adaptive::live::{self, Live};
use engine::quadtree::adaptive::{self, Camera, Decision, Floor, Held, Policy};
use engine::quadtree::resolve::{self, CopyIn, Counts, QuadResolve};
use engine::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

/// The finest lattice: level 4 at `N = 8`.
const FINEST: u32 = 7;
/// The coarsest lattice: an `N = 8` root.
const COARSEST: u32 = 3;
/// The copies marched a texel, `E + 1`.
const COPIES: usize = 4;
const HORIZON: f64 = 10.0;
/// Every `STRIDE`-th landing is a boundary.
const STRIDE: u32 = 4;
const TAU: f64 = 1e-2;
/// The screen's size over the root: the camera splits levels 0 and 1, the criterion decides from level 2.
const SCREEN_PX: f64 = 32.0;
/// The passes a boundary may take to stand still.
const PASSES: usize = 64;

fn view(name: &str) -> SimConfig {
    let mut sim = match name {
        "near" => {
            let mut sim = Preset::FreeFall.sim();
            sim.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("Burrau's masses");
            sim
        }
        "sea" => {
            let quad = SliceQuad {
                chart: Latent {
                    z0: [0.0; 8],
                    q1: [0.0; 8],
                    q2: [0.0; 8],
                },
                window: Window::SQUARE,
                size: [1, 1],
            };
            let mut sim = quad.sim_key();
            sim.plane = ChartPreset::ConfigStability.plane();
            sim.links = Links::defaults();
            sim
        }
        other => panic!("no view {other}: near or sea"),
    };
    sim.horizon = Horizon::at(HORIZON);
    sim
}

/// One lattice: `side²` texels of `COPIES` copies at each boundary of `rows`, row-major then copy-major.
struct Lattice {
    side: usize,
    rows: Vec<u32>,
    reads: Vec<CopyIn>,
}

impl Lattice {
    fn at(&self, row: usize, copy: usize, x: usize, y: usize) -> &CopyIn {
        let s = self.side;
        &self.reads[((row * COPIES + copy) * s + y) * s + x]
    }
}

fn words(c: &CopyIn) -> [u32; 8] {
    [
        c.n[0].to_bits(),
        c.n[1].to_bits(),
        c.n[2].to_bits(),
        c.class,
        c.state,
        c.unusable_from.unwrap_or(u32::MAX),
        c.energy[0].to_bits(),
        c.energy[1].to_bits(),
    ]
}

fn of_words(w: &[u32]) -> CopyIn {
    CopyIn {
        n: [
            f32::from_bits(w[0]),
            f32::from_bits(w[1]),
            f32::from_bits(w[2]),
        ],
        class: w[3],
        state: w[4],
        unusable_from: (w[5] != u32::MAX).then_some(w[5]),
        branch: None,
        energy: [f32::from_bits(w[6]), f32::from_bits(w[7])],
        saturated: false,
        suspect: false,
        steps: Default::default(),
    }
}

fn path_of(dir: &Path, t: u32) -> PathBuf {
    dir.join(format!("live_{t}.bin"))
}

fn save(dir: &Path, t: u32, l: &Lattice) {
    let mut w: Vec<u32> = vec![l.side as u32, l.rows.len() as u32];
    w.extend(&l.rows);
    for c in &l.reads {
        w.extend(words(c));
    }
    let bytes: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
    let tmp = dir.join(format!("live_{t}.tmp"));
    std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(&bytes))
        .expect("write the lattice");
    std::fs::rename(tmp, path_of(dir, t)).expect("move the lattice in place");
}

fn load(dir: &Path, t: u32) -> Option<Lattice> {
    let mut bytes = Vec::new();
    std::fs::File::open(path_of(dir, t))
        .ok()?
        .read_to_end(&mut bytes)
        .ok()?;
    let w: Vec<u32> = bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let (side, n_rows) = (w[0] as usize, w[1] as usize);
    Some(Lattice {
        side,
        rows: w[2..2 + n_rows].to_vec(),
        reads: w[2 + n_rows..].chunks_exact(8).map(of_words).collect(),
    })
}

/// Every copy of every sample of `quad` read at each landing of `rows`: `[row][copy][sample]`.
fn march_quad(anchor: &SimConfig, quad: Quad, rows: &[u32]) -> Vec<Vec<Vec<CopyIn>>> {
    let sim = quad.sim(anchor);
    let marcher = Marcher::new(&sim, quad.size(), false).expect("the quad's marcher");
    let grid = *marcher.grid();
    let reads: Vec<_> = rows.iter().map(|&k| grid.with_top(k).read()).collect();
    let len = marcher.len();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut out = vec![vec![vec![of_words(&[0; 8]); len]; COPIES]; rows.len()];
    let per: Vec<Vec<(usize, usize, Vec<CopyIn>)>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let (marcher, reads) = (&marcher, &reads);
                s.spawn(move || {
                    let mut got = Vec::new();
                    for i in (w..len).step_by(workers) {
                        for copy in 0..COPIES {
                            let (mut slot, ic) =
                                marcher.begin(i, copy as u32).expect("a sample begun");
                            slot.want(rows).expect("rows on the horizon's grid");
                            let mut guard = 0;
                            while !slot.go(u32::MAX, &mut NoTap) {
                                guard += 1;
                                assert!(guard < 1 << 20, "the column march never settled");
                            }
                            let taken = slot.take();
                            assert_eq!(
                                taken.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
                                rows,
                                "the column stopped on other rows"
                            );
                            let col: Vec<CopyIn> = taken
                                .iter()
                                .zip(reads)
                                .map(|((_, s), read)| {
                                    let record = Record {
                                        sim: s.sim,
                                        word: s.word,
                                        ic,
                                    };
                                    CopyIn::of(&record, read)
                                })
                                .collect();
                            got.push((i, copy, col));
                        }
                    }
                    got
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a worker"))
            .collect()
    });
    for (i, copy, col) in per.into_iter().flatten() {
        for (r, c) in col.into_iter().enumerate() {
            out[r][copy][i] = c;
        }
    }
    out
}

fn march_lattice(anchor: &SimConfig, t: u32, rows: &[u32]) -> Lattice {
    let side = 1usize << t;
    let c = side.min(64);
    let level = (t - c.trailing_zeros()) as i32;
    let quads = side / c;
    let mut reads = vec![of_words(&[0; 8]); rows.len() * COPIES * side * side];
    let start = Instant::now();
    for j in 0..quads {
        for i in 0..quads {
            let quad = Quad {
                address: QuadAddress {
                    level,
                    i: i as i32,
                    j: j as i32,
                },
                n: c,
            };
            let got = march_quad(anchor, quad, rows);
            for (r, copies) in got.iter().enumerate() {
                for (k, samples) in copies.iter().enumerate() {
                    for y in 0..c {
                        for x in 0..c {
                            let (gx, gy) = (i * c + x, j * c + y);
                            reads[((r * COPIES + k) * side + gy) * side + gx] = samples[y * c + x];
                        }
                    }
                }
            }
        }
        eprintln!(
            "  lattice {t}: row {} of {quads} at {:.0} s",
            j + 1,
            start.elapsed().as_secs_f64()
        );
    }
    Lattice {
        side,
        rows: rows.to_vec(),
        reads,
    }
}

/// The boundaries: every `STRIDE`-th landing up to the horizon's, which is the last.
fn boundaries(anchor: &SimConfig) -> Vec<u32> {
    let top = Marcher::new(anchor, [1, 1], false)
        .expect("the view's marcher")
        .top();
    let mut rows: Vec<u32> = (1..=top / STRIDE).map(|b| b * STRIDE).collect();
    if rows.last() != Some(&top) {
        rows.push(top);
    }
    rows
}

fn march(name: &str, dir: &Path) {
    std::fs::create_dir_all(dir).expect("the output directory");
    let anchor = view(name);
    let rows = boundaries(&anchor);
    eprintln!("{name}: boundaries {rows:?}");
    for t in COARSEST..=FINEST {
        if load(dir, t).is_some() {
            eprintln!("lattice {t}: held");
            continue;
        }
        let start = Instant::now();
        let l = march_lattice(&anchor, t, &rows);
        save(dir, t, &l);
        eprintln!(
            "lattice {t}: {} reads in {:.0} s",
            l.reads.len(),
            start.elapsed().as_secs_f64()
        );
    }
}

fn lattices(dir: &Path) -> BTreeMap<u32, Lattice> {
    (COARSEST..=FINEST)
        .map(|t| (t, load(dir, t).expect("marched: run `march` first")))
        .collect()
}

/// The tree's knobs: `N = 8`, grain 8, the trigger, `MAX_REL_DEPTH = 6`, the deepest level lattice 7's.
fn policy() -> Policy {
    Policy {
        grain: 8,
        max_rel_depth: 6,
        floor: Floor::Trigger,
        budget_level: Some((FINEST - 3) as i32),
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: false,
        grows: true,
    }
}

fn camera() -> Camera {
    Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        root_px: SCREEN_PX,
    }
}

/// Every `N = 8` quad's resolve at boundary `row` (an index into the boundaries), each footprint unresolved also where
/// `latched` says it has been before.
fn resolves(
    l: &BTreeMap<u32, Lattice>,
    row: usize,
    latched: Option<&HashMap<u32, Vec<bool>>>,
) -> HashMap<QuadAddress, QuadResolve> {
    let mut out = HashMap::new();
    for (&t, lat) in l {
        let level = (t - 3) as i32;
        let across = 1i32 << level;
        for j in 0..across {
            for i in 0..across {
                let mut reads = Vec::with_capacity(64 * COPIES);
                for y in 0..8 {
                    for x in 0..8 {
                        for k in 0..COPIES {
                            reads.push(*lat.at(row, k, i as usize * 8 + x, j as usize * 8 + y));
                        }
                    }
                }
                let mut r = resolve::of_reads(&reads, 8, COPIES, level, lat.rows[row], TAU);
                if let Some(ever) = latched.and_then(|m| m.get(&t)) {
                    for y in 0..8 {
                        for x in 0..8 {
                            let g = (j as usize * 8 + y) * lat.side + i as usize * 8 + x;
                            if ever[g] {
                                r.footprints[y * 8 + x].unresolved = true;
                            }
                        }
                    }
                    r.counts = Counts::of(&r.footprints);
                }
                out.insert(QuadAddress { level, i, j }, r);
            }
        }
    }
    out
}

/// Each lattice's texels' unresolved flags at boundary `row`, from `held`.
fn flags(
    l: &BTreeMap<u32, Lattice>,
    held: &HashMap<QuadAddress, QuadResolve>,
) -> HashMap<u32, Vec<bool>> {
    let mut out = HashMap::new();
    for (&t, lat) in l {
        let mut v = vec![false; lat.side * lat.side];
        for (a, r) in held.iter().filter(|(a, _)| a.level == (t - 3) as i32) {
            for y in 0..8 {
                for x in 0..8 {
                    let g = (a.j as usize * 8 + y) * lat.side + a.i as usize * 8 + x;
                    v[g] = r.footprints[y * 8 + x].unresolved;
                }
            }
        }
        out.insert(t, v);
    }
    out
}

#[derive(Default)]
struct Run {
    /// Resident after each boundary's passes.
    resident: Vec<usize>,
    counts: live::Counts,
    released: usize,
    resplits: usize,
    /// Quads let go under a stop that is not a merge, and those of them taken in again.
    dropped: usize,
    retaken: usize,
    passes: usize,
    /// The boundaries at which the passes did not stand still within the cap.
    restless: usize,
    final_nodes: Vec<QuadAddress>,
    stops: BTreeMap<Decision, usize>,
    /// The releases by the stop over them, and the boundary each came at.
    released_under: BTreeMap<Decision, usize>,
    /// The parents remembered as merged for no gain, by boundary: a release under Floor without one is the pure tree's.
    remembered_at: BTreeMap<usize, usize>,
    released_at: BTreeMap<usize, usize>,
}

fn run(l: &BTreeMap<u32, Lattice>, latch: bool) -> Run {
    let rows = l[&FINEST].rows.len();
    let roots = [QuadAddress::root()];
    let (camera, policy) = (camera(), policy());
    let mut live = Live::new();
    let mut out = Run::default();
    let mut gone: HashSet<QuadAddress> = HashSet::new();
    let mut let_go: HashSet<QuadAddress> = HashSet::new();
    let mut ever: HashMap<u32, Vec<bool>> = HashMap::new();
    for row in 0..rows {
        let held = if latch {
            let now = flags(l, &resolves(l, row, None));
            for (t, v) in now {
                let e = ever.entry(t).or_insert_with(|| vec![false; v.len()]);
                for (a, b) in e.iter_mut().zip(v) {
                    *a |= b;
                }
            }
            resolves(l, row, Some(&ever))
        } else {
            resolves(l, row, None)
        };
        let look = |a: QuadAddress| held.get(&a).map_or(Held::Not, Held::Resolved);
        let mut still = false;
        for _ in 0..PASSES {
            let p = live.pass(&roots, 8, &look, &camera, &policy);
            out.passes += 1;
            for a in &p.taken {
                if gone.remove(a) {
                    out.resplits += 1;
                }
                if let_go.remove(a) {
                    out.retaken += 1;
                }
            }
            let over: HashMap<QuadAddress, Decision> =
                p.tree.leaves.iter().map(|l| (l.cell, l.decision)).collect();
            out.dropped += p.dropped.len();
            if !p.remembered.is_empty() {
                *out.remembered_at.entry(row).or_default() += p.remembered.len();
            }
            let_go.extend(p.dropped.iter().copied());
            for n in &p.released {
                gone.insert(n.address);
                out.released += 1;
                *out.released_at.entry(row).or_default() += 1;
                let mut at = Some(n.address);
                while let Some(a) = at {
                    if let Some(d) = over.get(&a) {
                        *out.released_under.entry(*d).or_default() += 1;
                        break;
                    }
                    at = a.parent();
                }
            }
            if row + 1 == rows {
                out.final_nodes = p.tree.nodes.iter().map(|n| n.address).collect();
                out.stops = p.tree.stops();
            }
            if p.still() {
                still = true;
                break;
            }
        }
        if !still {
            out.restless += 1;
        }
        out.resident.push(live.counts().resident);
    }
    out.counts = live.counts();
    out
}

/// The static tree at the horizon: [`adaptive::tree`] on the last boundary's resolves.
fn static_at_horizon(l: &BTreeMap<u32, Lattice>) -> Vec<QuadAddress> {
    let held = resolves(l, l[&FINEST].rows.len() - 1, None);
    let look = |a: QuadAddress| held.get(&a).map_or(Held::Not, Held::Resolved);
    adaptive::tree(&[QuadAddress::root()], 8, &look, &camera(), &policy())
        .nodes
        .iter()
        .map(|n| n.address)
        .collect()
}

/// Criterion 2 on lattice 7: late footprints, and the flips (unresolved → resolved → unresolved) by cause.
fn footprint_flips(l: &BTreeMap<u32, Lattice>) {
    let lat = &l[&FINEST];
    let rows = lat.rows.len();
    let level = (FINEST - 3) as i32;
    // Per texel, per boundary: (unresolved, over tau, disagree, undetermined).
    let mut series: Vec<Vec<[bool; 4]>> = vec![Vec::with_capacity(rows); lat.side * lat.side];
    for row in 0..rows {
        let held = resolves(l, row, None);
        for (a, r) in held.iter().filter(|(a, _)| a.level == level) {
            for y in 0..8 {
                for x in 0..8 {
                    let g = (a.j as usize * 8 + y) * lat.side + a.i as usize * 8 + x;
                    let f = &r.footprints[y * 8 + x];
                    series[g].push([f.unresolved, f.over_tau, f.disagree, f.undetermined]);
                }
            }
        }
    }
    let half = lat
        .rows
        .iter()
        .position(|&k| f64::from(k) / 8.0 > HORIZON / 2.0)
        .unwrap_or(rows);
    let (mut late, mut late_flip, mut any_flip, mut flips) = (0usize, 0usize, 0usize, 0usize);
    let mut cause = [0usize; 3];
    let mut unresolved_ever = 0usize;
    for s in &series {
        let u: Vec<bool> = s.iter().map(|f| f[0]).collect();
        if u.iter().any(|&b| b) {
            unresolved_ever += 1;
        }
        let is_late = u[half..].iter().any(|&b| b) && !u[rows - 1];
        // Unresolved, then resolved, then unresolved again: each re-entry is a flip.
        let (mut seen_u, mut seen_r_after, mut n) = (false, false, 0usize);
        for (b, f) in s.iter().enumerate() {
            if f[0] {
                if seen_r_after {
                    n += 1;
                    for c in 0..3 {
                        if f[c + 1] {
                            cause[c] += 1;
                        }
                    }
                    seen_r_after = false;
                }
                seen_u = true;
            } else if seen_u {
                seen_r_after = true;
            }
            let _ = b;
        }
        flips += n;
        if n > 0 {
            any_flip += 1;
        }
        if is_late {
            late += 1;
            if n > 0 {
                late_flip += 1;
            }
        }
    }
    let total = series.len();
    let by_boundary: Vec<usize> = (0..rows)
        .map(|b| series.iter().filter(|s| s[b][0]).count())
        .collect();
    println!("unresolved footprints of lattice 7 at each boundary: {by_boundary:?}");
    println!(
        "footprints of lattice 7: {total}; unresolved at some boundary {unresolved_ever}; flipping at least once {any_flip} \
         ({:.1}% of all); flips {flips}",
        100.0 * any_flip as f64 / total as f64
    );
    println!(
        "late (unresolved after t = {}, resolved at the horizon): {late}; of them flipping at least once {late_flip} ({:.1}%)",
        HORIZON / 2.0,
        if late > 0 { 100.0 * late_flip as f64 / late as f64 } else { 0.0 }
    );
    println!(
        "flips by what made the footprint unresolved again: spread over tau {}, classes disagree {}, undetermined {}",
        cause[0], cause[1], cause[2]
    );
}

fn replay(name: &str, dir: &Path) {
    let l = lattices(dir);
    let rows = &l[&FINEST].rows;
    println!("{name}: boundaries (landings) {rows:?}");
    footprint_flips(&l);
    let stat = static_at_horizon(&l);
    println!();
    println!("| arm | resident mean | peak | final | computed | released | re-splits | re-splits / released | passes | boundaries restless |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    let mut by_arm = Vec::new();
    for (arm, latch) in [("no latch", false), ("latch", true)] {
        let r = run(&l, latch);
        let mean = r.resident.iter().sum::<usize>() as f64 / r.resident.len() as f64;
        let peak = r.resident.iter().copied().max().unwrap_or(0);
        println!(
            "| {arm} | {mean:.1} | {peak} | {} | {} | {} | {} | {:.3} | {} | {} |",
            r.counts.resident,
            r.counts.computed,
            r.released,
            r.resplits,
            if r.released > 0 {
                r.resplits as f64 / r.released as f64
            } else {
                0.0
            },
            r.passes,
            r.restless
        );
        println!("  resident by boundary: {:?}", r.resident);
        println!(
            "  let go under a stop that is not a merge or with the view: {}, of them taken in again: {}",
            r.dropped, r.retaken
        );
        println!(
            "  released under: {:?}; at boundaries (index: count) {:?}",
            r.released_under
                .iter()
                .map(|(d, c)| format!("{} {c}", d.name()))
                .collect::<Vec<_>>(),
            r.released_at
        );
        println!(
            "  no-gain merges remembered at boundaries (index: count) {:?}",
            r.remembered_at
        );
        println!(
            "  stops at the horizon: {:?}",
            r.stops
                .iter()
                .map(|(d, c)| format!("{} {c}", d.name()))
                .collect::<Vec<_>>()
        );
        by_arm.push((arm, mean, peak, r));
    }
    let (_, m0, p0, r0) = &by_arm[0];
    let (_, m1, p1, r1) = &by_arm[1];
    println!(
        "latch cost: resident mean {:+.1} ({:+.1}%), peak {:+} , final {:+}, computed {:+}",
        m1 - m0,
        100.0 * (m1 - m0) / m0.max(1.0),
        *p1 as i64 - *p0 as i64,
        r1.counts.resident as i64 - r0.counts.resident as i64,
        r1.counts.computed as i64 - r0.counts.computed as i64
    );
    let live_final: HashSet<_> = r0.final_nodes.iter().copied().collect();
    let stat_set: HashSet<_> = stat.iter().copied().collect();
    println!(
        "the static tree at the horizon: {} quads; the live tree's (no latch) {}; in both {}; live only {}; static only {}",
        stat_set.len(),
        live_final.len(),
        live_final.intersection(&stat_set).count(),
        live_final.difference(&stat_set).count(),
        stat_set.difference(&live_final).count()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let what = args.get(1).map(String::as_str);
    let name = args.get(2).map(String::as_str).unwrap_or("near");
    let dir = args.get(3).map(PathBuf::from);
    match (what, dir) {
        (Some("march"), Some(dir)) => march(name, &dir),
        (Some("replay"), Some(dir)) => replay(name, &dir),
        _ => eprintln!("merge_measure march|replay <near|sea> <dir>"),
    }
}
