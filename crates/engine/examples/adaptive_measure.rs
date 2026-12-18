//! The adaptive quadtree measured: the decision grain, the copies and the screen floor, on two views, against uniform
//! refinement. A measurement: it reports and never fails on a number.
//!
//! **The views.** *Near-field*: the free-fall plane `(ξ, η)` at Burrau's masses 3:4:5 over the preset's window
//! (`[−1.5, 1.5]²`, both fixed bodies in it), the nearest chart we have to prin-rs's Burrau `near-field` body plane.
//! *Sea chart*: the latent chart's `config_stability` plane (prin-rs's own sea chart). Both at horizon 10 and with the
//! sim key's defaults otherwise. The screen is 256 × 256 physical pixels over the root square.
//!
//! **Precompute once, replay many** (prin-rs `metric.rs`). Texel level `T` is the lattice of `2^T × 2^T` texels over
//! the root; an `N × N` quad at level `L` is the block of lattice `L + log₂N` at `(i·N, j·N)`, and its `E + 1` copies are
//! the same Halton prefix at every level, so one march of lattices `T = 3..8` at eight copies a texel holds every quad
//! of every arm: `E + 1 = 4` is the prefix of 8. Each lattice is marched in quads of `min(64, 2^T)` texels (each its
//! own sim key, [`Quad::sim`]), so an `N = 64` quad is the march itself and an `N = 8` quad a block of it; the check
//! below says whether the two agree. Every arm is then a traversal of the lattices through the shipped
//! [`adaptive::tree`] and [`resolve::of_reads`], with no re-integration.
//!
//! **The score, written before any run.**
//! - *Trajectories* `B`: every quad of the converged tree, interior and leaf, at `N² · (E + 1)`.
//! - *Image error* `e`: the share of the 256² pixels whose payload distance to the reference exceeds `eps = 1e-2`. The
//!   reference is lattice 8's copy 0 (one sample a pixel); a pixel of a tree reads copy 0 of the texel of its leaf's
//!   quad under the pixel's centre. The distance is prin-rs's: `max(chord/2 of the unit shape vectors, [event class
//!   differs])`, 1 where exactly one side is unusable (sim or decode failed, or a non-finite `n̂`), 0 where both are.
//!   Never colour.
//! - *Uniform* at `N`: the whole lattice of each level `T` from the root's `log₂N`, cumulative trajectories
//!   `U(T) = Σ 4^t·(E + 1)` and error `u(T)`. `B_u(e)` is the least `U(T)` with `u(T) ≤ e`; the saving is
//!   `S = B_u(e) / B`.
//! - An arm is *acceptable* on a view iff `e ≤ 0.01` and `S ≥ 1`.
//! - The base arm is `N = 8`, grain 8, `E + 1 = 8`, the floor a veto, `tau = 1e-2`, `MAX_REL_DEPTH = 6`; each
//!   measurement changes one knob of it.
//!
//! **The criteria, written before any run.**
//! 1. *The decision grain*: `N = 8` against `N = 64` (grain 64), and `N = 64` with 8 × 8-texel blocks (grain 8). The
//!    plan's expectation: at `N = 64` "any footprint unresolved" fires on nearly every quad with structure, so `N = 64`
//!    loses. PASS iff `S(N = 8) ≥ 1.1·S(N = 64)` on the near-field view and `S(N = 64) ≤ 1.1·S(N = 8)` on both.
//!    Decision: `N = 64` decides whole quads iff `S(64) ≥ S(8)/1.1` on both views; else the block grain decides.
//! 2. *The copies*: `E + 1 = 4` against 8. Expectation (`tau` was set at 8 copies; fewer copies see less of a
//!    footprint): 4 under-refines. PASS iff on both views `e(4) ≥ e(8)` and the leaves of 4 are at most those of 8.
//! 3. *The screen floor*: a trigger (a quad in view splits to one pixel a texel) against a veto (Keep first).
//!    Expectation (the plan's prose, prin-rs FINDINGS §5): the trigger converges to the reference, `e = 0` at
//!    `B = U(8)`, so `S = 1`; the veto saves on the near-field view (`S ≥ 1.5` at `e ≤ 0.01`) and about nothing on the
//!    sea chart (`S < 1.5`). PASS iff all four hold. Decision: the veto is the default iff it is acceptable on both
//!    views and `S > 1.1` on at least one; else the trigger.
//! 4. *The block identity*: an `N = 8` quad marched alone and the same block of the `N = 64` march agree record for
//!    record in `n̂` and event class, every copy. PASS iff none differ; any that do are counted (the copies' starts are
//!    the same points through windows of different centre and half-width, so they may differ in the last bit).
//!
//! **Depth below the floor, and the stop** (`depth`), criteria written before any run. The screen is 64 px over the
//! root, so the floor is lattice 6 and lattices 7 and 8 lie below it; `N = 8`, grain 8, `E + 1 = 8`, the trigger. Arms:
//! *stop* (the criterion past the floor, the register's `alpha_lo`), *no stop* (`alpha_lo = 0`), *at the floor* (the
//! picture's budget at the floor's level: the criterion not read past it).
//! 5. Depth below the floor buys error back and the stop saves on it: PASS iff on both views `e(stop) ≤ e(at the
//!    floor)` and `B(stop) ≤ B(no stop)`, and on at least one `B(stop) < B(no stop)`.
//! 6. The weighted breakdown is not the leaf count: PASS iff on at least one view and arm the Floor's share of the
//!    foreclosed weight is at least twice its share of the stopped leaves.
//!    Added before their run: the same three arms at `N = 64` (the root at the floor, levels 1 and 2 below it), the
//!    shipped `N`, where an ancestor's box is 256 or 1024 footprints; criteria 5 and 6 read on them too.
//! 7. The second fix engages: reported, no pass: the judgements whose area exponent was negative, and how many of them
//!    the unfixed rule would have floored.
//!
//! `cargo run --release -p engine --example adaptive_measure -- march <near|sea> <dir>` marches the lattices into
//! `<dir>` (a lattice already there is kept, so a stopped run resumes); `... -- replay <near|sea> <dir>` prints the
//! tables; `... -- depth <near|sea> <dir>` the step-5 arms; `... -- check <near|sea>` runs the identity check.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use engine::chart_presets::ChartPreset;
use engine::contract::sim_config::{ChartId, Horizon, Links, SimConfig, Window};
use engine::field::supersampled;
use engine::first_slice::Quad as SliceQuad;
use engine::outcome_presets::Preset;
use engine::quadtree::adaptive::{self, no_gain, Camera, Decision, Floor, Gain, Held, Policy};
use engine::quadtree::resolve::{self, CopyIn, QuadResolve};
use engine::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;
use kernel::payload::{STATE_DECODE_FAILED, STATE_SIM_FAILED};

/// The finest lattice: one texel a pixel of the 256 px screen.
const FINEST: u32 = 8;
/// The coarsest lattice: an `N = 8` root.
const COARSEST: u32 = 3;
/// The copies marched a texel.
const COPIES: usize = 8;
const HORIZON: f64 = 10.0;
const TAU: f64 = 1e-2;
const EPS: f64 = 1e-2;
const MAX_REL_DEPTH: u32 = 6;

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

/// One lattice: `side²` texels of `COPIES` copies, copy-major, and the landing they stand at.
struct Lattice {
    side: usize,
    landing: u32,
    reads: Vec<CopyIn>,
}

impl Lattice {
    fn at(&self, copy: usize, x: usize, y: usize) -> &CopyIn {
        &self.reads[copy * self.side * self.side + y * self.side + x]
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
    }
}

fn path_of(dir: &Path, t: u32) -> PathBuf {
    dir.join(format!("lattice_{t}.bin"))
}

fn save(dir: &Path, t: u32, l: &Lattice) {
    let mut bytes = Vec::with_capacity(8 + l.reads.len() * 32);
    for w in [l.side as u32, l.landing] {
        bytes.extend(w.to_le_bytes());
    }
    for c in &l.reads {
        for w in words(c) {
            bytes.extend(w.to_le_bytes());
        }
    }
    let tmp = dir.join(format!("lattice_{t}.tmp"));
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
    Some(Lattice {
        side: w[0] as usize,
        landing: w[1],
        reads: w[2..].chunks_exact(8).map(of_words).collect(),
    })
}

/// The copies of quad `quad` of `anchor`, footprint-major, and the landing they stand at.
fn march_quad(anchor: &SimConfig, quad: Quad) -> (Vec<CopyIn>, u32) {
    let s = supersampled(&quad.sim(anchor), quad.size(), COPIES as u32 - 1).expect("the quad");
    let planes: Vec<_> = (0..COPIES as u32).map(|k| s.copy(k)).collect();
    let refs: Vec<_> = planes.iter().collect();
    let reads = resolve::reads(&refs).expect("the copies' reads");
    (reads, resolve::horizon_landing(&planes[0].read))
}

fn march_lattice(anchor: &SimConfig, t: u32) -> Lattice {
    let side = 1usize << t;
    let c = side.min(64);
    let level = (t - c.trailing_zeros()) as i32;
    let quads = side / c;
    let mut reads = vec![of_words(&[0; 8]); side * side * COPIES];
    let mut landing = 0;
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
            let (r, l) = march_quad(anchor, quad);
            landing = l;
            for y in 0..c {
                for x in 0..c {
                    for k in 0..COPIES {
                        let (gx, gy) = (i * c + x, j * c + y);
                        reads[k * side * side + gy * side + gx] = r[(y * c + x) * COPIES + k];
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
        landing,
        reads,
    }
}

fn march(name: &str, dir: &Path) {
    std::fs::create_dir_all(dir).expect("the output directory");
    let anchor = view(name);
    for t in COARSEST..=FINEST {
        if load(dir, t).is_some() {
            eprintln!("lattice {t}: held");
            continue;
        }
        let start = Instant::now();
        let l = march_lattice(&anchor, t);
        save(dir, t, &l);
        eprintln!(
            "lattice {t}: {} trajectories in {:.0} s",
            l.reads.len(),
            start.elapsed().as_secs_f64()
        );
    }
}

/// Criterion 4: an `N = 8` quad at level 3 against the same block of the `N = 64` march at level 0.
fn check(name: &str) {
    let anchor = view(name);
    let (big, _) = march_quad(&anchor, Quad::root(64));
    let (i, j) = (5, 2);
    let small_quad = Quad {
        address: QuadAddress { level: 3, i, j },
        n: 8,
    };
    let (small, _) = march_quad(&anchor, small_quad);
    let mut differ = 0;
    for y in 0..8 {
        for x in 0..8 {
            for k in 0..COPIES {
                let a = &small[(y * 8 + x) * COPIES + k];
                let (gx, gy) = (i as usize * 8 + x, j as usize * 8 + y);
                let b = &big[(gy * 64 + gx) * COPIES + k];
                if a.n.map(f32::to_bits) != b.n.map(f32::to_bits) || a.class != b.class {
                    differ += 1;
                }
            }
        }
    }
    println!(
        "check {name}: {differ} of {} records differ between the N = 8 quad 3/{i}/{j} and its block of the N = 64 root",
        64 * COPIES
    );
}

fn usable(c: &CopyIn) -> bool {
    c.state != STATE_SIM_FAILED
        && c.state != STATE_DECODE_FAILED
        && c.n.iter().all(|x| x.is_finite())
}

/// prin-rs's payload distance on copy 0.
fn distance(a: &CopyIn, b: &CopyIn) -> f64 {
    match (usable(a), usable(b)) {
        (false, false) => 0.0,
        (true, true) => {
            let chord = (0..3)
                .map(|k| (f64::from(a.n[k]) - f64::from(b.n[k])).powi(2))
                .sum::<f64>()
                .sqrt();
            (chord / 2.0).max(f64::from(u8::from(a.class != b.class)))
        }
        _ => 1.0,
    }
}

/// The image error of a picture whose pixel `(x, y)` reads `pixel(x, y)`, against lattice `FINEST`'s copy 0.
fn image_error(lattices: &BTreeMap<u32, Lattice>, pixel: &dyn Fn(usize, usize) -> CopyIn) -> f64 {
    let r = &lattices[&FINEST];
    let mut off = 0usize;
    for y in 0..r.side {
        for x in 0..r.side {
            if distance(&pixel(x, y), r.at(0, x, y)) > EPS {
                off += 1;
            }
        }
    }
    off as f64 / (r.side * r.side) as f64
}

/// Copy 0 of lattice `t` under the centre of pixel `(x, y)` of the finest lattice.
fn read_at(lattices: &BTreeMap<u32, Lattice>, t: u32, x: usize, y: usize) -> CopyIn {
    let shift = FINEST - t;
    *lattices[&t].at(0, x >> shift, y >> shift)
}

struct Arm {
    name: &'static str,
    n: usize,
    grain: usize,
    copies: usize,
    floor: Floor,
    /// The screen's size over the root, in pixels.
    root_px: f64,
    alpha_lo: f64,
    /// The deepest level the arm may reach; the finest lattice's otherwise.
    deepest: Option<i32>,
}

struct Scored {
    trajectories: u64,
    error: f64,
    leaves: usize,
    stops: BTreeMap<Decision, usize>,
    /// The share of the screen's pixels under each stop.
    area: BTreeMap<Decision, f64>,
    /// The finest lattice's pixels under a Keep leaf, and the lattice each reads.
    kept: Vec<(usize, usize, u32)>,
    deepest: i32,
    breakdown: Vec<adaptive::Stop>,
    gains: Vec<Gain>,
}

fn log2(n: usize) -> u32 {
    n.trailing_zeros()
}

/// Every quad's resolve at `N = n`, `e1` copies, from the lattices.
fn resolves(
    lattices: &BTreeMap<u32, Lattice>,
    n: usize,
    e1: usize,
) -> HashMap<QuadAddress, QuadResolve> {
    let mut out = HashMap::new();
    for (&t, l) in lattices {
        let Some(level) = t.checked_sub(log2(n)) else {
            continue;
        };
        let across = 1i32 << level;
        for j in 0..across {
            for i in 0..across {
                let mut reads = Vec::with_capacity(n * n * e1);
                for y in 0..n {
                    for x in 0..n {
                        for k in 0..e1 {
                            reads.push(*l.at(k, i as usize * n + x, j as usize * n + y));
                        }
                    }
                }
                let address = QuadAddress {
                    level: level as i32,
                    i,
                    j,
                };
                out.insert(
                    address,
                    resolve::of_reads(&reads, n, e1, level as i32, l.landing, TAU),
                );
            }
        }
    }
    out
}

impl Arm {
    /// The replay's screen: 256 px, one texel of the finest lattice a pixel, the register's `alpha_lo`. Its other fields are
    /// placeholders every arm sets.
    fn screen() -> Self {
        Self {
            name: "",
            n: 8,
            grain: 8,
            copies: COPIES,
            floor: Floor::Trigger,
            root_px: f64::from(1u32 << FINEST),
            alpha_lo: Policy::alpha_lo(),
            deepest: None,
        }
    }
}

fn camera(root_px: f64) -> Camera {
    Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        root_px,
    }
}

/// The arm's policy: the picture's budget is the finest lattice marched, or the arm's own cap.
fn policy_of(arm: &Arm) -> Policy {
    Policy {
        grain: arm.grain,
        max_rel_depth: MAX_REL_DEPTH,
        floor: arm.floor,
        budget_level: Some(arm.deepest.unwrap_or((FINEST - log2(arm.n)) as i32)),
        alpha_lo: arm.alpha_lo,
    }
}

fn score(lattices: &BTreeMap<u32, Lattice>, arm: &Arm) -> Scored {
    let held = resolves(lattices, arm.n, arm.copies);
    let policy = policy_of(arm);
    let camera = camera(arm.root_px);
    let tree = adaptive::tree(
        &[QuadAddress::root()],
        arm.n,
        &|a| held.get(&a).map_or(Held::Not, Held::Resolved),
        &camera,
        &policy,
    );
    assert!(tree.converged(), "{}: a quad not held", arm.name);
    let per = (arm.n * arm.n * arm.copies) as u64;
    let trajectories = tree.nodes.len() as u64 * per;
    // Each pixel reads its leaf: the region holding the pixel's centre.
    let side = 1usize << FINEST;
    let mut owner = vec![0u32; side * side];
    let mut area: BTreeMap<Decision, f64> = BTreeMap::new();
    let mut kept = Vec::new();
    for leaf in &tree.leaves {
        let r = leaf.cell.rect();
        *area.entry(leaf.decision).or_default() += (r[2] - r[0]) * (r[3] - r[1]);
        if leaf.decision == Decision::Keep {
            let t = leaf.from.level as u32 + log2(arm.n);
            let to = |u: f64| (u * side as f64).round() as usize;
            for y in to(r[1])..to(r[3]) {
                for x in to(r[0])..to(r[2]) {
                    kept.push((x, y, t));
                }
            }
        }
        let r = leaf.cell.rect();
        let t = leaf.from.level as u32 + log2(arm.n);
        let to = |u: f64| (u * side as f64).round() as usize;
        for y in to(r[1])..to(r[3]) {
            for x in to(r[0])..to(r[2]) {
                owner[y * side + x] = t;
            }
        }
    }
    let error = image_error(lattices, &|x, y| {
        read_at(lattices, owner[y * side + x], x, y)
    });
    Scored {
        trajectories,
        error,
        leaves: tree.leaves.len(),
        stops: tree.stops(),
        area,
        kept,
        deepest: tree.finest().unwrap_or(0),
        breakdown: tree.breakdown(policy.deepest(&camera)),
        gains: gains(&tree, &held),
    }
}

/// Every split judgement of `tree`: the gain of each node and leaf quad with a resolved ancestor, as the tree reads it
/// (from the grandparent where held, else the parent).
fn gains(tree: &adaptive::Tree, held: &HashMap<QuadAddress, QuadResolve>) -> Vec<Gain> {
    let mut quads: Vec<QuadAddress> = tree.nodes.iter().map(|n| n.address).collect();
    quads.extend(tree.leaves.iter().map(|l| l.from));
    quads.sort_by_key(|a| (a.level, a.i, a.j));
    quads.dedup();
    quads
        .iter()
        .filter_map(|&a| {
            let r = held.get(&a)?;
            [2, 1].into_iter().find_map(|k| {
                let from = a.parent_at(a.level - k)?;
                Gain::of(r, a, held.get(&from)?, from)
            })
        })
        .collect()
}

/// A uniform curve: each level `T`, the trajectories `U(T)` to it and its error `u(T)`.
type Curve = Vec<(u32, u64, f64)>;

/// The uniform curve at `N = n`, `e1` copies.
fn uniform(lattices: &BTreeMap<u32, Lattice>, n: usize, e1: usize) -> Curve {
    let mut out = Vec::new();
    let mut cumulative = 0u64;
    for t in log2(n)..=FINEST {
        cumulative += (1u64 << (2 * t)) * e1 as u64;
        let e = image_error(lattices, &|x, y| read_at(lattices, t, x, y));
        out.push((t, cumulative, e));
    }
    out
}

fn saving(curve: &[(u32, u64, f64)], s: &Scored) -> f64 {
    let b_u = curve
        .iter()
        .find(|(_, _, u)| *u <= s.error)
        .map_or(curve.last().map_or(0, |c| c.1), |c| c.1);
    b_u as f64 / s.trajectories as f64
}

fn replay(name: &str, dir: &Path) {
    let mut lattices = BTreeMap::new();
    for t in COARSEST..=FINEST {
        lattices.insert(
            t,
            load(dir, t).unwrap_or_else(|| panic!("lattice {t} not marched")),
        );
    }
    let arms = [
        Arm {
            name: "base: N=8 grain 8 E+1=8 veto",
            n: 8,
            grain: 8,
            copies: 8,
            floor: Floor::Veto,
            ..Arm::screen()
        },
        Arm {
            name: "1: N=64 grain 64",
            n: 64,
            grain: 64,
            copies: 8,
            floor: Floor::Veto,
            ..Arm::screen()
        },
        Arm {
            name: "1: N=64 grain 8 (blocks)",
            n: 64,
            grain: 8,
            copies: 8,
            floor: Floor::Veto,
            ..Arm::screen()
        },
        Arm {
            name: "2: E+1=4",
            n: 8,
            grain: 8,
            copies: 4,
            floor: Floor::Veto,
            ..Arm::screen()
        },
        Arm {
            name: "3: floor trigger",
            n: 8,
            grain: 8,
            copies: 8,
            floor: Floor::Trigger,
            ..Arm::screen()
        },
        Arm {
            name: "3: N=64 grain 8, floor trigger",
            n: 64,
            grain: 8,
            copies: 8,
            floor: Floor::Trigger,
            ..Arm::screen()
        },
        Arm {
            name: "N=64 grain 8, E+1=4, veto",
            n: 64,
            grain: 8,
            copies: 4,
            floor: Floor::Veto,
            ..Arm::screen()
        },
    ];
    let mut curves: HashMap<(usize, usize), Curve> = HashMap::new();
    for (n, e1) in [(8, 8), (64, 8), (8, 4), (64, 4)] {
        curves.insert((n, e1), uniform(&lattices, n, e1));
    }
    println!("view {name}: uniform refinement");
    println!("| N | E+1 | T | U(T) | u(T) |");
    println!("|---|---|---|---|---|");
    for ((n, e1), curve) in {
        let mut c: Vec<_> = curves.iter().collect();
        c.sort_by_key(|(k, _)| **k);
        c
    } {
        for (t, u, e) in curve {
            println!("| {n} | {e1} | {t} | {u} | {e:.5} |");
        }
    }
    println!();
    let mut base_kept = Vec::new();
    println!("view {name}: arms");
    println!("| arm | B | e | S | acceptable | leaves | deepest | stops (share of the screen) |");
    println!("|---|---|---|---|---|---|---|---|");
    for arm in &arms {
        let s = score(&lattices, arm);
        let sv = saving(&curves[&(arm.n, arm.copies)], &s);
        let stops: Vec<String> = s
            .stops
            .iter()
            .map(|(d, c)| format!("{} {c} ({:.1}%)", d.name(), 100.0 * s.area[d]))
            .collect();
        println!(
            "| {} | {} | {:.5} | {:.3} | {} | {} | {} | {} |",
            arm.name,
            s.trajectories,
            s.error,
            sv,
            if s.error <= 0.01 && sv >= 1.0 {
                "yes"
            } else {
                "no"
            },
            s.leaves,
            s.deepest,
            stops.join(", ")
        );
        if arm.name.starts_with("base") {
            base_kept = s.kept;
        }
    }
    println!();
    kept_pixels(&lattices, &base_kept);
    println!();
    resolved_grains(&lattices);
}

/// The step-5 arms on a 64 px screen (the floor at lattice 6): the stop, no stop, and the criterion not read past the
/// floor. Their trees, scores, weighted stop breakdowns and the split judgements' exponents.
fn depth(name: &str, dir: &Path) {
    let mut lattices = BTreeMap::new();
    for t in COARSEST..=FINEST {
        lattices.insert(
            t,
            load(dir, t).unwrap_or_else(|| panic!("lattice {t} not marched")),
        );
    }
    let screen = 64.0;
    // At 64 px the floor is level 3 at N = 8 (8 px a texel at the root) and level 0 at N = 64.
    let mut arms = Vec::new();
    for (n, floor_level, label) in [
        (8, 3, ["stop", "no stop", "at the floor"]),
        (64, 0, ["N=64 stop", "N=64 no stop", "N=64 at the floor"]),
    ] {
        arms.push(Arm {
            name: label[0],
            n,
            root_px: screen,
            ..Arm::screen()
        });
        arms.push(Arm {
            name: label[1],
            n,
            root_px: screen,
            alpha_lo: 0.0,
            ..Arm::screen()
        });
        arms.push(Arm {
            name: label[2],
            n,
            root_px: screen,
            deepest: Some(floor_level),
            ..Arm::screen()
        });
    }
    println!("view {name}: 64 px screen, grain 8, E+1 = 8, trigger, MAX_REL_DEPTH {MAX_REL_DEPTH}");
    println!(
        "| arm | B | e | S | leaves | deepest | stops: foreclosed share (leaves, leaf share) |"
    );
    println!("|---|---|---|---|---|---|---|");
    let mut all = Vec::new();
    for arm in &arms {
        let s = score(&lattices, arm);
        let sv = saving(&uniform(&lattices, arm.n, COPIES), &s);
        let leaves: usize = s.breakdown.iter().map(|b| b.leaves).sum();
        let foreclosed: f64 = s.breakdown.iter().map(|b| b.foreclosed).sum();
        let stops: Vec<String> = s
            .breakdown
            .iter()
            .map(|b| {
                format!(
                    "{} {:.1}% ({}, {:.1}%)",
                    b.decision.name(),
                    if foreclosed > 0.0 {
                        100.0 * b.foreclosed / foreclosed
                    } else {
                        0.0
                    },
                    b.leaves,
                    100.0 * b.leaves as f64 / leaves.max(1) as f64
                )
            })
            .collect();
        println!(
            "| {} | {} | {:.5} | {:.3} | {} | {} | {} |",
            arm.name,
            s.trajectories,
            s.error,
            sv,
            s.leaves,
            s.deepest,
            stops.join(", ")
        );
        all.push((arm.name, s));
    }
    println!();
    floors(&lattices, &arms[0]);
    println!();
    println!("| arm | judgements | area exponent < 0 (refused) | of them the unfixed rule floors | not judged (None: an empty box, or structure discovered) | full noise (0) | no gain |");
    println!("|---|---|---|---|---|---|---|");
    for (arm, s) in &all {
        let lo = Policy::alpha_lo();
        let negative: Vec<&Gain> = s
            .gains
            .iter()
            .filter(|g| g.area.is_some_and(|a| a < 0.0))
            .collect();
        let unfixed = negative
            .iter()
            .filter(|g| g.spread.is_none_or(|x| x < lo))
            .count();
        println!(
            "| {arm} | {} | {} | {unfixed} | {} | {} | {} |",
            s.gains.len(),
            negative.len(),
            s.gains.iter().filter(|g| g.area.is_none()).count(),
            s.gains.iter().filter(|g| g.area == Some(0.0)).count(),
            s.gains
                .iter()
                .filter(|g| no_gain(g.area, g.spread, lo))
                .count(),
        );
    }
}

/// Each Floor leaf of `arm`'s tree: its cell, the quad it is drawn from, that quad's gain and counts, and the share of
/// the finest lattice's pixels under it whose payload differs past `EPS` from the quad's reading.
fn floors(lattices: &BTreeMap<u32, Lattice>, arm: &Arm) {
    let held = resolves(lattices, arm.n, arm.copies);
    let tree = adaptive::tree(
        &[QuadAddress::root()],
        arm.n,
        &|a| held.get(&a).map_or(Held::Not, Held::Resolved),
        &camera(arm.root_px),
        &policy_of(arm),
    );
    println!("{}: Floor leaves", arm.name);
    println!(
        "| cell | from | alpha_area | spread exponent | unresolved | structured | pixels | past eps | deepest: unresolved \
         share (leaf's) | deepest: structured share |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    let bottom = FINEST - log2(arm.n);
    let side = 1usize << FINEST;
    for l in tree.leaves.iter().filter(|l| l.decision == Decision::Floor) {
        let r = &held[&l.from];
        let gain = [2, 1].into_iter().find_map(|k| {
            let from = l.from.parent_at(l.from.level - k)?;
            Gain::of(r, l.from, held.get(&from)?, from)
        });
        let rect = l.cell.rect();
        let to = |u: f64| (u * side as f64).round() as usize;
        let t = l.from.level as u32 + log2(arm.n);
        let (mut pixels, mut over) = (0usize, 0usize);
        for y in to(rect[1])..to(rect[3]) {
            for x in to(rect[0])..to(rect[2]) {
                pixels += 1;
                over += usize::from(
                    distance(&read_at(lattices, t, x, y), lattices[&FINEST].at(0, x, y)) > EPS,
                );
            }
        }
        // The quads of the deepest lattice under the leaf: what refining it would have found.
        let d = bottom as i32 - l.from.level;
        let (mut u, mut st, mut fp) = (0u64, 0u64, 0u64);
        for i in (l.from.i << d)..((l.from.i + 1) << d) {
            for j in (l.from.j << d)..((l.from.j + 1) << d) {
                if let Some(q) = held.get(&QuadAddress {
                    level: bottom as i32,
                    i,
                    j,
                }) {
                    u += u64::from(q.counts.unresolved);
                    st += u64::from(q.counts.structured);
                    fp += u64::from(q.counts.footprints);
                }
            }
        }
        let share = |x: u64, n: u64| x as f64 / n.max(1) as f64;
        println!(
            "| {:?} | {:?} | {:?} | {:?} | {} | {} | {pixels} | {over} | {:.3} ({:.3}) | {:.3} |",
            (l.cell.level, l.cell.i, l.cell.j),
            (l.from.level, l.from.i, l.from.j),
            gain.and_then(|g| g.area),
            gain.and_then(|g| g.spread),
            r.counts.unresolved,
            r.counts.structured,
            share(u, fp),
            share(
                u64::from(r.counts.unresolved),
                u64::from(r.counts.footprints)
            ),
            share(st, fp),
        );
    }
}

/// What the pixels under the base arm's Keep leaves are, split by the lattice they read: above the floor (a coarser
/// lattice, the saving) or at it (the finest lattice itself, exact by construction). For each, the finest lattice's copy
/// 0 by class, state and usability against the copy 0 each pixel reads, the largest distance and how many differ past
/// `EPS`.
fn kept_pixels(lattices: &BTreeMap<u32, Lattice>, kept: &[(usize, usize, u32)]) {
    let r = &lattices[&FINEST];
    for (name, above) in [("above the floor", true), ("at the floor", false)] {
        let mut by: BTreeMap<(u32, u32, bool), usize> = BTreeMap::new();
        let (mut max, mut over, mut both_unusable, mut count) = (0.0f64, 0usize, 0usize, 0usize);
        // Per lattice read: the pixels, those past eps by event class, and those past eps on the shape alone.
        let mut per: BTreeMap<u32, (usize, usize, usize)> = BTreeMap::new();
        for &(x, y, t) in kept.iter().filter(|k| (k.2 < FINEST) == above) {
            let truth = r.at(0, x, y);
            let read = read_at(lattices, t, x, y);
            *by.entry((truth.class, truth.state, usable(truth)))
                .or_default() += 1;
            let d = distance(&read, truth);
            max = max.max(d);
            over += usize::from(d > EPS);
            both_unusable += usize::from(!usable(truth) && !usable(&read));
            count += 1;
            let e = per.entry(t).or_default();
            e.0 += 1;
            if d > EPS {
                if read.class != truth.class || usable(&read) != usable(truth) {
                    e.1 += 1;
                } else {
                    e.2 += 1;
                }
            }
        }
        println!(
            "kept pixels {name}: {count} of {}; differing past eps {over}; largest distance {max:.5}; both unusable {both_unusable}",
            r.side * r.side
        );
        println!("| lattice read | pixels | past eps by class | past eps on the shape |");
        println!("|---|---|---|---|");
        for (t, (c, class, shape)) in per {
            println!("| {t} | {c} | {class} | {shape} |");
        }
        println!("| class | state | usable | pixels |");
        println!("|---|---|---|---|");
        for ((class, state, u), c) in by {
            println!("| {class} | {state} | {u} | {c} |");
        }
        println!();
    }
}

/// Per level of the `N = 64` tree: the 8 × 8 blocks and the 32 × 32 quadrants with no unresolved footprint.
fn resolved_grains(lattices: &BTreeMap<u32, Lattice>) {
    let held = resolves(lattices, 64, COPIES);
    println!("| level | quads | 8×8 blocks resolved | quadrants resolved |");
    println!("|---|---|---|---|");
    for level in 0..=(FINEST - log2(64)) as i32 {
        let quads: Vec<_> = held.iter().filter(|(a, _)| a.level == level).collect();
        let (mut blocks, mut quadrants) = (0usize, 0usize);
        for (_, r) in &quads {
            blocks += adaptive::block_counts(r, 8)
                .iter()
                .filter(|c| c.unresolved == 0)
                .count();
            quadrants += adaptive::block_counts(r, 32)
                .iter()
                .filter(|c| c.unresolved == 0)
                .count();
        }
        println!(
            "| {level} | {} | {blocks} of {} | {quadrants} of {} |",
            quads.len(),
            quads.len() * 64,
            quads.len() * 4
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let what = args.get(1).map(String::as_str);
    let name = args.get(2).map(String::as_str).unwrap_or("near");
    let dir = args.get(3).map(PathBuf::from);
    match (what, dir) {
        (Some("march"), Some(dir)) => march(name, &dir),
        (Some("replay"), Some(dir)) => replay(name, &dir),
        (Some("depth"), Some(dir)) => depth(name, &dir),
        (Some("check"), _) => check(name),
        _ => eprintln!("adaptive_measure march|replay|depth <near|sea> <dir>, or check <near|sea>"),
    }
}
