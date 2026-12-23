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
//! **The frontier's margin** (`frontier`), criteria written before any run. The persistent frontier
//! ([`engine::quadtree::frontier`]) holds what the GUI side asks the planner for: the quads the tree's leaves show (in
//! view) and, within the refinement's cap, the criterion's off-screen quads (the *margin*). A scripted camera path over
//! the lattices: the root view, a zoom to half a side, two pans, a zoom to a quarter offset toward a corner, two pans
//! back, two zooms out (nine positions). The screen is 64 px across; `N = 8`, grain 8, `E + 1 = 8`, the trigger,
//! `MAX_REL_DEPTH` 6, the picture's budget at the finest lattice, the cap `REFINE_SAMPLES / N²` = 1024 quads. The roots
//! are the GUI side's: the level whose quad is under 2.5 figures across, covering the view in at most 25 cells. Each
//! frame the tree is decided from the quads held, the frontier follows it, its order is audited against the planner's
//! from-scratch rank, and the planner's budget (4) of the highest-ranked quads not held is computed by the next frame.
//! A position is held until nothing is left to compute or 400 frames pass. Per frame: the frontier's entries in view and
//! in the margin, the margin's reach (the farthest margin quad's gap from the view, in view widths), the entries one
//! update touched, and the entries the bounded walk scored for the top 4.
//! 8. *The camera is a filter, not a tie-break*: PASS iff on every frame of both views the margin holds at most as many
//!    entries as the view (refinement policy § 7 measured an unbounded frontier, 29 → 585 quads against ~130 in view).
//! 9. *The margin is bounded*: PASS iff on every frame of both views the margin's reach is under two view widths.
//! 10. *Persistence pays*: PASS iff on both views the median over frames of the entries an update touched (inserted,
//!     removed, reprioritised) is at most a quarter of the frontier's size.
//! 11. *The rebuild agrees*: PASS iff the frontier's order equals the from-scratch rank on every frame of both views.
//! 12. Reported, no pass: the bounded walk's scanned share for the top 4 (median and range), the share of the computed
//!     quads that were margin quads, and each position's frames until the view's own quads are all held (the refill).
//!     The prediction: the walk saves nothing (`w_v = 10` against `w_c = 3`, so every visible entry contends).
//!     The same path is also run cold from its second position (nothing held), with no pass of its own: from the root
//!     view the first position computes the whole root and no later margin asks for work.
//!
//! **The estimator's trust, and the sea** (`trust`, `sea`), criteria written before any run, on the same lattices at
//! eight copies a texel (`E + 1 = 8`).
//! 13. *`error_ratio` is scale-free*: the trust flag reads `error_ratio = σ_E(t) / σ_E(0)` against a fixed threshold
//!     (`refine_error_ratio_trust`), so it is fair across depths only if the ratio's distribution does not move with the
//!     cell. The expectation: `σ_E(0)` shrinks with the cell while the integration error does not, so the ratio rises
//!     with the lattice. PASS iff on both views the median finite `error_ratio` of lattice 8 is within a factor 2 of
//!     lattice 3's. Reported per lattice: the footprints, the share with no meter (NaN), the median, p90 and p99 of the
//!     finite ratios, the share untrusted, and the shares of footprints with a saturated and a drift-suspect copy.
//! 14. *The third scale*: reported, no pass: step 5's stop arm (64 px screen, `N = 8`) with the trust rule and without
//!     it (`third_scale` off): `B`, `e`, the Floor leaves, and the stops the rule refused.
//! 15. *The sparse estimator tracks the full CDF*: `sea_fraction(eps)` is the share of lattice 8's footprints with
//!     `ensemble_spread > eps` (a NaN spread is sea). The estimator reads `k` footprints of lattice 8 at the Halton (2,
//!     3) points of the root, the `b`-th estimate the points `b·k .. (b + 1)·k`. PASS iff for `k = 256`, every
//!     `eps ∈ {1e-1, 1e-2, 1e-3}`, both views and each of 16 blocks `b`, `|estimate − full| ≤ 3·√(p(1 − p)/k) + 1/k`,
//!     `p` the full fraction. Reported: the same at `k = 64` and `1024`, and whether each estimate names the full
//!     fraction's regime (gap under 0.005, bulk over 0.05, between).
//! 16. *The deepest level is the one that counts*: reported, no pass: the full `sea_fraction` of lattices 5 to 8 at
//!     each `eps`.
//!
//! **The integration floor and the 2:1 balance** (`integration`, `balance`), criteria written before any run, on
//! lattices 3–8 marched again with each copy's raw counters (`floor_hits`, `cap_hits`, its steps `total_substeps`,
//! `interval_capped`), `E + 1 = 8`, horizon 10. Under Heggie the entry-cap signal fired on every copy of both views,
//! so `saturated` separates nothing; these settle what the floor reads instead. Four markers of a copy the
//! integrator may not resolve: *S*, the separation floor fired (`floor_hits > 0`); *I*, an interval hit the per-interval
//! step cap (`interval_capped`); *C*, the entry-cap rate `cap_hits / steps` (a lower bound where the count saturated);
//! *D*, the drift-suspect predicate. A footprint's value of a marker is the share of its copies that fire (S, I, D) or
//! its copies' mean rate (C).
//! 17. *The counters are sane*: PASS iff on both views and every lattice each copy has `cap_hits ≤ steps` and
//!     `floor_hits ≤ steps`, and every copy that neither failed nor was masked has `steps > 0`.
//! 18. *What separates.* The ground truth: an unresolved footprint of lattice 6 *stays unresolved* where at least 8 of
//!     the 16 footprints of lattice 8 in its cell are unresolved, and *resolves* otherwise. A marker *separates* on a view
//!     iff it fires on between 0.1% and 90% of lattice 6's unresolved footprints (S, I, D: at least one copy; C: a value
//!     over the median of the footprints' values, so C always fires on about half and the band reads on its spread:
//!     C's p90 − p10 of the footprint values at least 0.05), and its AUC for "stays unresolved" over lattice 6's
//!     unresolved footprints (ties counted half) is at least 0.6. Reported per marker and view: the share firing, the
//!     AUC, the stay-unresolved share of footprints firing and not, and C's p10, p50, p90 over the copies.
//!     **The decision, written before the run:** the floor reads S if S separates on both views; else I if I does; else
//!     C, a copy limited where its rate is over 1/2, if C does; else S, which then never fires on these views, reported
//!     under "For the owner". D is the stop's second reading (`suspect_fraction`) whichever wins, so not a candidate.
//! 19. *The stop*: reported, no pass: step 5's arm (64 px screen, `N = 8`, grain 8, the trigger) with the integration
//!     floor and without it: `B`, `e`, the integration-floor leaves and their foreclosed share; and how many judged blocks
//!     reach each of the stop's two shares (limited, suspect) with and without the parent's box agreeing, so a stop that
//!     cannot fire on these views shows as such.
//! 20. *The balance*: PASS iff with the balance on, on both views, no two edge-adjacent leaves the view sees differ by
//!     more than one level, and without it (the control) at least one pair does on at least one view; if none does the
//!     control tests nothing and that is reported. Reported: `B` and `e` with and without, the balance-forced quads, and
//!     their share of `B`.
//!
//! `cargo run --release -p engine --example adaptive_measure -- march <near|sea> <dir>` marches the lattices into
//! `<dir>` (a lattice already there is kept, so a stopped run resumes); `... -- replay <near|sea> <dir>` prints the
//! tables; `... -- depth <near|sea> <dir>` the step-5 arms; `... -- frontier <near|sea> <dir>` the
//! frontier's margin; `... -- trust <near|sea> <dir>` criteria 13 and 14 and `... -- sea <near|sea> <dir>` 15 and 16; `... -- integration <near|sea> <dir>` 17 to 19 and `... -- balance <near|sea> <dir>` 20;
//! `... -- check <near|sea>` runs the identity check.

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
use engine::quadtree::resolve::{self, CopyIn, QuadResolve, Steps};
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

/// The words a stored read takes.
const WORDS: usize = 13;

fn words(c: &CopyIn) -> [u32; WORDS] {
    [
        c.n[0].to_bits(),
        c.n[1].to_bits(),
        c.n[2].to_bits(),
        c.class,
        c.state,
        c.unusable_from.unwrap_or(u32::MAX),
        c.energy[0].to_bits(),
        c.energy[1].to_bits(),
        u32::from(c.saturated)
            | u32::from(c.suspect) << 1
            | u32::from(c.steps.interval_capped) << 2,
        c.steps.floor_hits,
        c.steps.cap_hits,
        c.steps.taken,
        0,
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
        saturated: w[8] & 1 != 0,
        suspect: w[8] & 2 != 0,
        steps: Steps {
            floor_hits: w[9],
            cap_hits: w[10],
            taken: w[11],
            interval_capped: w[8] & 4 != 0,
        },
    }
}

fn path_of(dir: &Path, t: u32) -> PathBuf {
    dir.join(format!("lattice_{t}.bin"))
}

fn save(dir: &Path, t: u32, l: &Lattice) {
    let mut bytes = Vec::with_capacity(8 + l.reads.len() * 4 * WORDS);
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
        reads: w[2..].chunks_exact(WORDS).map(of_words).collect(),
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
    let mut reads = vec![of_words(&[0; WORDS]); side * side * COPIES];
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
    /// The trust rule.
    third_scale: bool,
    /// The integration floor.
    integration_floor: bool,
    /// The 2:1 balance.
    balance: bool,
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
    /// The quads the trust rule refused a Floor.
    refused: usize,
    /// The edge-adjacent pairs of leaves the view sees more than one level apart.
    unbalanced: usize,
    /// The quads the 2:1 balance made.
    forced: usize,
}

/// The edge-adjacent pairs of `tree`'s seen leaves more than one level apart, by every pair's rectangles: two leaves are
/// adjacent where they share an edge of positive length. Don't walk the address lattice here: the tree's balance does,
/// and a check sharing its walk would share its faults.
fn level_gaps(tree: &adaptive::Tree) -> usize {
    let cells: Vec<QuadAddress> = tree
        .leaves
        .iter()
        .filter(|l| l.seen)
        .map(|l| l.cell)
        .collect();
    let mut gaps = 0;
    for (k, a) in cells.iter().enumerate() {
        for b in &cells[k + 1..] {
            let (ra, rb) = (a.rect(), b.rect());
            let overlap = |lo0: f64, hi0: f64, lo1: f64, hi1: f64| hi0.min(hi1) > lo0.max(lo1);
            let beside = ((ra[2] == rb[0] || rb[2] == ra[0])
                && overlap(ra[1], ra[3], rb[1], rb[3]))
                || ((ra[3] == rb[1] || rb[3] == ra[1]) && overlap(ra[0], ra[2], rb[0], rb[2]));
            gaps += usize::from(beside && (a.level - b.level).abs() > 1);
        }
    }
    gaps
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
            third_scale: true,
            integration_floor: false,
            balance: false,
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
        third_scale: arm.third_scale,
        integration_floor: arm.integration_floor,
        balance: arm.balance,
        grows: true,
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
        refused: tree.refused_by_trust.len(),
        unbalanced: level_gaps(&tree),
        forced: tree.balance_forced.len(),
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

/// The frontier's camera path: nine views, each `[u₀, v₀, u₁, v₁]` of the root square.
const PATH: [[f64; 4]; 9] = [
    [0.0, 0.0, 1.0, 1.0],
    [0.25, 0.25, 0.75, 0.75],
    [0.375, 0.25, 0.875, 0.75],
    [0.5, 0.25, 1.0, 0.75],
    [0.6, 0.35, 0.85, 0.6],
    [0.5, 0.35, 0.75, 0.6],
    [0.4, 0.4, 0.65, 0.65],
    [0.25, 0.25, 0.75, 0.75],
    [0.0, 0.0, 1.0, 1.0],
];

/// One frame of the frontier's run.
struct FrontierFrame {
    position: usize,
    len: usize,
    in_view: usize,
    margin: usize,
    reach: f64,
    /// The margin's entries not held: work the margin asks for.
    margin_queued: usize,
    /// The view's entries not held.
    view_queued: usize,
    touched: usize,
    scanned: usize,
    agrees: bool,
    /// The quads computed this frame, and how many were margin quads.
    computed: usize,
    computed_margin: usize,
}

/// How far `rect` lies outside `view`, in view widths: 0 where they overlap.
fn gap(rect: [f64; 4], view: [f64; 4]) -> f64 {
    let width = view[2] - view[0];
    let dx = (view[0] - rect[2]).max(rect[0] - view[2]).max(0.0);
    let dy = (view[1] - rect[3]).max(rect[1] - view[3]).max(0.0);
    dx.max(dy) / width
}

/// The GUI side's roots for `view` on a `figure`-px screen: the level whose quad is under 2.5 figures across, and the
/// grid at it, coarsened until it covers the view in at most 25 cells.
fn roots_of(view: [f64; 4], figure: f64) -> Vec<QuadAddress> {
    use engine::quadtree::grid::Grid;
    let side = view[2] - view[0];
    let root_px = figure / side;
    let mut level = 0;
    while root_px * engine::quadtree::pow2(-level) >= 2.5 * figure {
        level += 1;
    }
    while Grid::covering(view, level, usize::MAX).len() > 25 {
        level -= 1;
    }
    Grid::covering(view, level, 25).cells()
}

/// The frontier's run over the path from position `from` on, nothing held at the start.
fn frontier(name: &str, dir: &Path, from: usize) {
    use engine::quadtree::frontier::Frontier;
    use engine::quadtree::planner;
    let mut lattices = BTreeMap::new();
    for t in COARSEST..=FINEST {
        lattices.insert(
            t,
            load(dir, t).unwrap_or_else(|| panic!("lattice {t} not marched")),
        );
    }
    let (n, figure, cap, budget, frames_max) = (8usize, 64.0, 65536usize / 64, 4usize, 400usize);
    let all = resolves(&lattices, n, COPIES);
    let policy = Policy {
        grows: true,
        grain: 8,
        max_rel_depth: MAX_REL_DEPTH,
        floor: Floor::Trigger,
        budget_level: Some((FINEST - log2(n)) as i32),
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: false,
        balance: false,
    };
    let settings = planner::Settings::default();
    let mut held: std::collections::HashSet<QuadAddress> = std::collections::HashSet::new();
    let mut fr = Frontier::new();
    let mut frames: Vec<FrontierFrame> = Vec::new();
    let mut refill: Vec<(usize, Option<usize>, usize)> = Vec::new();
    // Each position's cover area off screen, in view areas.
    let mut off_screen: Vec<f64> = Vec::new();
    for (position, view) in PATH.iter().copied().enumerate().skip(from) {
        let camera = Camera {
            view,
            root_px: figure / (view[2] - view[0]),
        };
        let pcam = planner::Camera {
            view,
            pointer: None,
            rested: true,
        };
        let roots = roots_of(view, figure);
        let mut drained_view = None;
        let mut frame = 0;
        while frame < frames_max {
            let look = |a: QuadAddress| {
                if held.contains(&a) {
                    all.get(&a).map_or(Held::Not, Held::Resolved)
                } else {
                    Held::Not
                }
            };
            let tree = adaptive::tree(&roots, n, &look, &camera, &policy);
            // What the side asks for: the picture's quads, then the criterion's off-screen ones within the cap.
            let mut asked = tree.drawn();
            let room = cap.saturating_sub(asked.len());
            asked.extend(tree.beyond().into_iter().take(room));
            let complexity: HashMap<QuadAddress, f64> =
                tree.leaves.iter().map(|l| (l.from, l.complexity)).collect();
            let wanted: Vec<planner::Wanted> = asked
                .iter()
                .map(|&address| planner::Wanted {
                    address,
                    complexity: complexity.get(&address).copied().unwrap_or(0.0),
                })
                .collect();
            let changes = fr.follow(&wanted);
            let order = fr.order(&pcam, &settings);
            let agrees = fr.agrees(&pcam, &settings, &wanted);
            let (_, scanned) = fr.top_k_bounded(budget, &pcam, &settings);
            let sees = |a: QuadAddress| camera.sees(a);
            let in_view = order.iter().filter(|r| sees(r.wanted.address)).count();
            let reach = order
                .iter()
                .filter(|r| !sees(r.wanted.address))
                .map(|r| gap(r.wanted.address.rect(), view))
                .fold(0.0, f64::max);
            let view_todo = order
                .iter()
                .filter(|r| sees(r.wanted.address) && !held.contains(&r.wanted.address))
                .count();
            if view_todo == 0 && drained_view.is_none() {
                drained_view = Some(frame);
            }
            let next: Vec<QuadAddress> = order
                .iter()
                .map(|r| r.wanted.address)
                .filter(|a| !held.contains(a))
                .take(budget)
                .collect();
            frames.push(FrontierFrame {
                position,
                len: order.len(),
                in_view,
                margin: order.len() - in_view,
                reach,
                margin_queued: order
                    .iter()
                    .filter(|r| !sees(r.wanted.address) && !held.contains(&r.wanted.address))
                    .count(),
                view_queued: view_todo,
                touched: changes.inserted + changes.removed + changes.reprioritised,
                scanned,
                agrees,
                computed: next.len(),
                computed_margin: next.iter().filter(|a| !sees(**a)).count(),
            });
            if next.is_empty() {
                break;
            }
            held.extend(next);
            frame += 1;
        }
        let cover: f64 = roots
            .iter()
            .map(|a| {
                let r = a.rect();
                (r[2] - r[0]) * (r[3] - r[1])
            })
            .sum();
        let seen = (view[2] - view[0]) * (view[3] - view[1]);
        off_screen.push((cover - seen) / seen);
        refill.push((position, drained_view, frame));
    }
    assert!(
        frames.iter().any(|f| f.margin > 0),
        "no frame holds a margin quad: the path never exercised the margin"
    );
    println!("view {name}, the path from position {from}: 64 px screen, N = 8, grain 8, E+1 = 8, trigger, cap {cap}, budget {budget} a frame");
    println!("| position | view | frames | refill (frames to view drained) | max len | max in view | max margin | max margin/in view | max reach | max view queued | max margin queued | touched per frame (min, median, max) | cover off screen, view areas |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for ((position, drained, total), off) in refill.iter().zip(&off_screen) {
        let fs: Vec<&FrontierFrame> = frames.iter().filter(|f| f.position == *position).collect();
        let ratio = fs
            .iter()
            .map(|f| f.margin as f64 / (f.in_view.max(1)) as f64)
            .fold(0.0, f64::max);
        let mut touched: Vec<usize> = fs.iter().map(|f| f.touched).collect();
        touched.sort_unstable();
        println!(
            "| {position} | {:?} | {total} | {} | {} | {} | {} | {ratio:.3} | {:.3} | {} | {} | {}, {}, {} | {off:.2} |",
            PATH[*position],
            drained.map_or("never".into(), |d| d.to_string()),
            fs.iter().map(|f| f.len).max().unwrap_or(0),
            fs.iter().map(|f| f.in_view).max().unwrap_or(0),
            fs.iter().map(|f| f.margin).max().unwrap_or(0),
            fs.iter().map(|f| f.reach).fold(0.0, f64::max),
            fs.iter().map(|f| f.view_queued).max().unwrap_or(0),
            fs.iter().map(|f| f.margin_queued).max().unwrap_or(0),
            touched.first().copied().unwrap_or(0),
            touched.get(touched.len() / 2).copied().unwrap_or(0),
            touched.last().copied().unwrap_or(0),
        );
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
    };
    let touched = median(
        frames
            .iter()
            .map(|f| f.touched as f64 / f.len.max(1) as f64)
            .collect(),
    );
    let scans: Vec<f64> = frames
        .iter()
        .map(|f| f.scanned as f64 / f.len.max(1) as f64)
        .collect();
    let (lo, hi) = (
        scans.iter().copied().fold(f64::INFINITY, f64::min),
        scans.iter().copied().fold(0.0, f64::max),
    );
    let computed: usize = frames.iter().map(|f| f.computed).sum();
    let computed_margin: usize = frames.iter().map(|f| f.computed_margin).sum();
    let filter = frames.iter().all(|f| f.margin <= f.in_view);
    let bounded = frames.iter().all(|f| f.reach < 2.0);
    let agrees = frames.iter().filter(|f| f.agrees).count();
    println!("frames {}", frames.len());
    println!(
        "8. margin <= in view on every frame: {} (worst frame margin {} in view {})",
        if filter { "PASS" } else { "FAIL" },
        frames
            .iter()
            .max_by_key(|f| f.margin as i64 - f.in_view as i64)
            .map_or(0, |f| f.margin),
        frames
            .iter()
            .max_by_key(|f| f.margin as i64 - f.in_view as i64)
            .map_or(0, |f| f.in_view),
    );
    println!(
        "9. reach < 2 view widths on every frame: {} (max {:.3})",
        if bounded { "PASS" } else { "FAIL" },
        frames.iter().map(|f| f.reach).fold(0.0, f64::max)
    );
    println!(
        "10. median touched / len <= 0.25: {} ({touched:.4})",
        if touched <= 0.25 { "PASS" } else { "FAIL" }
    );
    println!(
        "11. rebuild agrees: {} ({agrees} of {} frames)",
        if agrees == frames.len() {
            "PASS"
        } else {
            "FAIL"
        },
        frames.len()
    );
    println!(
        "12. bounded walk scanned / len for the top {budget}: median {:.3}, range {lo:.3}..{hi:.3}; margin quads computed {computed_margin} of {computed} ({:.3})",
        median(scans.clone()),
        computed_margin as f64 / computed.max(1) as f64
    );
    println!("bands at the end (band: entries): {:?}", fr.histogram());
}

/// Every lattice from `COARSEST` to `FINEST`, marched into `dir`.
fn all_lattices(dir: &Path) -> BTreeMap<u32, Lattice> {
    (COARSEST..=FINEST)
        .map(|t| {
            (
                t,
                load(dir, t).unwrap_or_else(|| panic!("lattice {t} not marched")),
            )
        })
        .collect()
}

/// Each texel's copies of lattice `l`, row by row from the bottom left.
fn texels(l: &Lattice) -> impl Iterator<Item = Vec<CopyIn>> + '_ {
    (0..l.side * l.side).map(|i| {
        (0..COPIES)
            .map(|k| *l.at(k, i % l.side, i / l.side))
            .collect()
    })
}

/// The `q`-quantile of `v`, sorted.
fn quantile(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// Criteria 13 and 14: `error_ratio` across the lattices, and the step-5 stop arm with the trust rule and without.
fn trust(name: &str, dir: &Path) {
    let lattices = all_lattices(dir);
    let threshold = ledger::constants::REFINE_ERROR_RATIO_TRUST.number();
    println!("view {name}: error_ratio per lattice, E+1 = {COPIES}, trust threshold {threshold}");
    println!("| lattice | footprints | no meter (NaN) | infinite | median | p90 | p99 | untrusted | a saturated copy | a drift-suspect copy | copies saturated |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let mut medians = BTreeMap::new();
    for (&t, l) in &lattices {
        let (mut ratios, mut nan, mut inf, mut untrusted, mut saturated, mut suspect) =
            (Vec::new(), 0usize, 0usize, 0usize, 0usize, 0usize);
        let copies_saturated = l.reads.iter().filter(|c| c.saturated).count();
        let all = l.side * l.side;
        for c in texels(l) {
            let r = resolve::error_ratio(&c.iter().map(|c| c.energy).collect::<Vec<_>>());
            if r.is_nan() {
                nan += 1;
            } else if r.is_infinite() {
                inf += 1;
            } else {
                ratios.push(r);
            }
            untrusted += usize::from(r > threshold);
            saturated += usize::from(c.iter().any(|c| c.saturated));
            suspect += usize::from(c.iter().any(|c| c.suspect));
        }
        ratios.sort_by(f64::total_cmp);
        let share = |k: usize| k as f64 / all as f64;
        let m = quantile(&ratios, 0.5);
        medians.insert(t, m);
        println!(
            "| {t} | {all} | {:.4} | {:.4} | {m:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} |",
            share(nan),
            share(inf),
            quantile(&ratios, 0.9),
            quantile(&ratios, 0.99),
            share(untrusted),
            share(saturated),
            share(suspect),
            copies_saturated as f64 / l.reads.len() as f64,
        );
    }
    let (m3, m8) = (medians[&COARSEST], medians[&FINEST]);
    let factor = m8 / m3;
    println!(
        "13. median finite error_ratio, lattice {FINEST} over lattice {COARSEST}: {factor:.4} ({}, within a factor 2 iff 0.5 <= it <= 2)",
        if (0.5..=2.0).contains(&factor) { "within" } else { "outside" }
    );
    println!();
    println!("14. view {name}: the step-5 stop arm, 64 px screen, N = 8, grain 8, E+1 = {COPIES}");
    println!("| arm | B | e | Floor leaves | stops refused | stops |");
    println!("|---|---|---|---|---|---|");
    for (label, third_scale) in [("trust rule", true), ("no trust rule", false)] {
        let arm = Arm {
            name: label,
            root_px: 64.0,
            third_scale,
            ..Arm::screen()
        };
        let s = score(&lattices, &arm);
        println!(
            "| {label} | {} | {:.5} | {} | {} | {:?} |",
            s.trajectories,
            s.error,
            s.stops.get(&Decision::Floor).copied().unwrap_or(0),
            s.refused,
            s.stops
        );
    }
}

/// Criteria 15 and 16: the sparse estimator of `sea_fraction` against the full fraction of the finest lattice, and the
/// full fraction across the lattices.
fn sea(name: &str, dir: &Path) {
    use engine::quadtree::sea::{estimate, sea_fraction, Regime};
    let lattices = all_lattices(dir);
    let spreads: BTreeMap<u32, Vec<f64>> = lattices
        .iter()
        .map(|(&t, l)| {
            let s = texels(l)
                .map(|c| resolve::footprint(&c, l.landing, TAU).ensemble_spread)
                .collect();
            (t, s)
        })
        .collect();
    let side = 1usize << FINEST;
    let finest = &spreads[&FINEST];
    let at = |[u, v]: [f64; 2]| {
        let to = |c: f64| ((c * side as f64) as usize).min(side - 1);
        finest[to(v) * side + to(u)]
    };
    println!("view {name}: sea_fraction(eps) of lattice {FINEST}, the estimator's 16 blocks");
    println!("| eps | full p | k | blocks within 3σ + 1/k | worst deviation / bound | regime (full) | blocks naming it |");
    println!("|---|---|---|---|---|---|---|");
    for eps in [1e-1, 1e-2, 1e-3] {
        let p = sea_fraction(finest.iter().copied(), eps);
        for k in [64, 256, 1024] {
            let (mut within, mut worst, mut named) = (0, 0.0f64, 0);
            for b in 0..16 {
                let e = estimate(k, b, eps, at);
                let bound = 3.0 * e.sigma(p) + 1.0 / k as f64;
                let d = (e.fraction - p).abs();
                within += usize::from(d <= bound);
                worst = worst.max(d / bound);
                named += usize::from(e.regime() == Regime::of(p));
            }
            println!(
                "| {eps:e} | {p:.5} | {k} | {within} of 16 | {worst:.3} | {} | {named} of 16 |",
                Regime::of(p).name()
            );
        }
    }
    println!();
    println!("16. view {name}: the full sea_fraction(eps) by lattice");
    println!("| lattice | eps 1e-1 | eps 1e-2 | eps 1e-3 |");
    println!("|---|---|---|---|");
    for t in 5..=FINEST {
        let s = &spreads[&t];
        let f = |eps| sea_fraction(s.iter().copied(), eps);
        println!("| {t} | {:.5} | {:.5} | {:.5} |", f(1e-1), f(1e-2), f(1e-3));
    }
}

/// Criteria 17 to 19: the copies' raw counters, which marker separates footprints that stay unresolved from those
/// that resolve, and the step-5 arm with the integration floor and without.
fn integration(name: &str, dir: &Path) {
    let lattices = all_lattices(dir);
    println!("17. view {name}: the raw counters, E+1 = {COPIES}");
    println!("| lattice | copies | cap_hits > steps | floor_hits > steps | usable with no step | a copy at the separation floor | an interval capped | entry-cap rate p10 / p50 / p90 |");
    println!("|---|---|---|---|---|---|---|---|");
    let mut sane = true;
    for (&t, l) in &lattices {
        let mut rates: Vec<f64> = l
            .reads
            .iter()
            .filter(|c| c.steps.taken > 0)
            .map(|c| f64::from(c.steps.cap_hits) / f64::from(c.steps.taken))
            .collect();
        rates.sort_by(f64::total_cmp);
        let over_cap = l
            .reads
            .iter()
            .filter(|c| c.steps.cap_hits > c.steps.taken)
            .count();
        let over_floor = l
            .reads
            .iter()
            .filter(|c| c.steps.floor_hits > c.steps.taken)
            .count();
        let idle = l
            .reads
            .iter()
            .filter(|c| usable_state(c) && c.steps.taken == 0)
            .count();
        sane &= over_cap == 0 && over_floor == 0 && idle == 0;
        let all = l.reads.len() as f64;
        println!(
            "| {t} | {} | {over_cap} | {over_floor} | {idle} | {:.5} | {:.5} | {:.4} / {:.4} / {:.4} |",
            l.reads.len(),
            l.reads.iter().filter(|c| c.steps.floor_hits > 0).count() as f64 / all,
            l.reads.iter().filter(|c| c.steps.interval_capped).count() as f64 / all,
            quantile(&rates, 0.1),
            quantile(&rates, 0.5),
            quantile(&rates, 0.9),
        );
    }
    println!("17. {}", if sane { "PASS" } else { "FAIL" });
    println!();
    // Added after the run: the entry-cap rate by the copy's state at the landing, to read whether it is a proxy for
    // the outcome.
    let l8 = &lattices[&FINEST];
    println!("17a (added after the run). view {name}: lattice {FINEST}'s entry-cap rate by the copy's state");
    println!("| state | copies | share | rate p10 / p50 / p90 |");
    println!("|---|---|---|---|");
    for (label, state) in [
        ("escape", kernel::payload::STATE_ESCAPE),
        ("bounded", kernel::payload::STATE_BOUNDED),
        ("collision", kernel::payload::STATE_COLLISION),
        ("running", kernel::payload::STATE_RUNNING),
        ("sim failed", STATE_SIM_FAILED),
        ("decode failed", STATE_DECODE_FAILED),
    ] {
        let mut rates: Vec<f64> = l8
            .reads
            .iter()
            .filter(|c| c.state == state && c.steps.taken > 0)
            .map(|c| f64::from(c.steps.cap_hits) / f64::from(c.steps.taken))
            .collect();
        let count = l8.reads.iter().filter(|c| c.state == state).count();
        rates.sort_by(f64::total_cmp);
        if rates.is_empty() {
            println!(
                "| {label} | {count} | {:.4} | - |",
                count as f64 / l8.reads.len() as f64
            );
            continue;
        }
        println!(
            "| {label} | {count} | {:.4} | {:.4} / {:.4} / {:.4} |",
            count as f64 / l8.reads.len() as f64,
            quantile(&rates, 0.1),
            quantile(&rates, 0.5),
            quantile(&rates, 0.9),
        );
    }
    println!();

    // 18: lattice 6's unresolved footprints against their 16 footprints of lattice 8.
    let (l6, l8) = (&lattices[&6], &lattices[&FINEST]);
    let unresolved8: Vec<bool> = texels(l8)
        .map(|c| resolve::footprint(&c, l8.landing, TAU).unresolved)
        .collect();
    let side8 = l8.side;
    let mut rows: Vec<([f64; 4], bool)> = Vec::new();
    for (i, c) in texels(l6).enumerate() {
        if !resolve::footprint(&c, l6.landing, TAU).unresolved {
            continue;
        }
        let (x, y) = (i % l6.side, i / l6.side);
        let below = (0..16)
            .filter(|k| unresolved8[(4 * y + k / 4) * side8 + 4 * x + k % 4])
            .count();
        let share =
            |f: fn(&CopyIn) -> bool| c.iter().filter(|c| f(c)).count() as f64 / c.len() as f64;
        let rate = c
            .iter()
            .filter(|c| c.steps.taken > 0)
            .map(|c| f64::from(c.steps.cap_hits) / f64::from(c.steps.taken))
            .sum::<f64>()
            / c.len() as f64;
        rows.push((
            [
                share(|c| c.steps.floor_hits > 0),
                share(|c| c.steps.interval_capped),
                rate,
                share(|c| c.suspect),
            ],
            below >= 8,
        ));
    }
    let stays = rows.iter().filter(|r| r.1).count();
    println!(
        "18. view {name}: {} unresolved footprints of lattice 6, {stays} stay unresolved at lattice {FINEST} (>= 8 of 16)",
        rows.len()
    );
    println!("| marker | firing share | AUC | stays, firing | stays, not firing | separates |");
    println!("|---|---|---|---|---|---|");
    let mut verdicts = BTreeMap::new();
    for (k, label) in [
        "S separation floor",
        "I interval capped",
        "C entry-cap rate",
        "D drift-suspect",
    ]
    .into_iter()
    .enumerate()
    {
        let mut values: Vec<f64> = rows.iter().map(|r| r.0[k]).collect();
        values.sort_by(f64::total_cmp);
        let cut = if k == 2 { quantile(&values, 0.5) } else { 0.0 };
        let fires = |v: f64| v > cut;
        let firing = rows.iter().filter(|r| fires(r.0[k])).count();
        let share = firing as f64 / rows.len().max(1) as f64;
        let stays_of = |on: bool| {
            let of: Vec<_> = rows.iter().filter(|r| fires(r.0[k]) == on).collect();
            of.iter().filter(|r| r.1).count() as f64 / of.len().max(1) as f64
        };
        let auc = auc(&rows.iter().map(|r| (r.0[k], r.1)).collect::<Vec<_>>());
        let band = if k == 2 {
            quantile(&values, 0.9) - quantile(&values, 0.1) >= 0.05
        } else {
            (0.001..=0.9).contains(&share)
        };
        let separates = band && auc >= 0.6;
        verdicts.insert(k, separates);
        println!(
            "| {label} | {share:.5} | {auc:.4} | {:.4} | {:.4} | {} |",
            stays_of(true),
            stays_of(false),
            if separates { "yes" } else { "no" }
        );
    }
    let pick = if verdicts[&0] {
        "S"
    } else if verdicts[&1] {
        "I"
    } else if verdicts[&2] {
        "C"
    } else {
        "none separates: S"
    };
    println!("18. on this view the decision reads: {pick}");
    println!();

    // 19: the step-5 arm with the floor and without, and what the stop's shares reach.
    println!("19. view {name}: the step-5 arm, 64 px screen, N = 8, grain 8, E+1 = {COPIES}, the trigger");
    println!("| arm | B | e | integration-floor leaves | their foreclosed share | stops |");
    println!("|---|---|---|---|---|---|");
    for (label, on) in [("integration floor", true), ("no integration floor", false)] {
        let arm = Arm {
            name: label,
            root_px: 64.0,
            integration_floor: on,
            ..Arm::screen()
        };
        let s = score(&lattices, &arm);
        let foreclosed: f64 = s.breakdown.iter().map(|b| b.foreclosed).sum();
        let ours = s
            .breakdown
            .iter()
            .find(|b| b.decision == Decision::IntegrationFloor)
            .map_or(0.0, |b| b.foreclosed);
        println!(
            "| {label} | {} | {:.5} | {} | {:.4} | {:?} |",
            s.trajectories,
            s.error,
            s.stops
                .get(&Decision::IntegrationFloor)
                .copied()
                .unwrap_or(0),
            if foreclosed > 0.0 {
                ours / foreclosed
            } else {
                0.0
            },
            s.stops
        );
    }
    let held = resolves(&lattices, 8, COPIES);
    let share = ledger::constants::REFINE_FLOOR_SHARE.number();
    let (mut judged, mut lim, mut sus, mut both, mut persisting) = (0, 0, 0, 0, 0);
    for (a, r) in &held {
        let c = &r.counts;
        if a.level < 1 || c.unresolved == 0 {
            continue;
        }
        judged += 1;
        let least = share * f64::from(c.unresolved);
        let l = f64::from(c.limited) >= least;
        let s = f64::from(c.suspect) >= least;
        lim += usize::from(l);
        sus += usize::from(s);
        both += usize::from(adaptive::integration_limited(c));
        let parent = a.parent().and_then(|p| held.get(&p));
        let boxed = parent.is_some_and(|p| {
            let (ox, oy) = ((a.i & 1) as usize * 4, (a.j & 1) as usize * 4);
            let f: Vec<_> = p.region([ox, ox + 4], [oy, oy + 4]).copied().collect();
            adaptive::integration_limited(&resolve::Counts::of(&f))
        });
        persisting += usize::from(adaptive::integration_limited(c) && boxed);
    }
    println!(
        "19. quads of levels >= 1 with something unresolved: {judged}; limited share reached {lim}, suspect share {sus}, \
         both {both}, both with the parent's box agreeing {persisting}"
    );
}

/// Criterion 20: the 2:1 balance on the step-5 arm, on and off.
fn balance(name: &str, dir: &Path) {
    let lattices = all_lattices(dir);
    println!("20. view {name}: the step-5 arm, 64 px screen, grain 8, E+1 = {COPIES}, the trigger");
    println!("| arm | B | e | leaves | pairs more than a level apart | balance-forced quads | their share of B |");
    println!("|---|---|---|---|---|---|---|");
    // The N = 64, grain 8 rows were added after the run: the shipped quad, whose leaves are quadrants of their quads.
    for (label, on, n) in [
        ("balance", true, 8),
        ("no balance", false, 8),
        ("N=64 balance (added after the run)", true, 64),
        ("N=64 no balance (added after the run)", false, 64),
    ] {
        let arm = Arm {
            name: label,
            n,
            root_px: 64.0,
            integration_floor: true,
            balance: on,
            ..Arm::screen()
        };
        let s = score(&lattices, &arm);
        let per = (arm.n * arm.n * arm.copies) as u64;
        println!(
            "| {label} | {} | {:.5} | {} | {} | {} | {:.4} |",
            s.trajectories,
            s.error,
            s.leaves,
            s.unbalanced,
            s.forced,
            (s.forced as u64 * per) as f64 / s.trajectories as f64
        );
    }
}

/// A copy that neither failed nor was masked.
fn usable_state(c: &CopyIn) -> bool {
    c.state != STATE_SIM_FAILED && c.state != STATE_DECODE_FAILED
}

/// The area under the ROC curve of `values` for their labels: the chance a labelled value exceeds an unlabelled one, ties
/// counted half (Mann–Whitney). NaN where either class is empty.
fn auc(values: &[(f64, bool)]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (pos, neg) = (
        v.iter().filter(|x| x.1).count() as f64,
        v.iter().filter(|x| !x.1).count() as f64,
    );
    if pos == 0.0 || neg == 0.0 {
        return f64::NAN;
    }
    // The positives' rank sum, each tie group at its mean rank.
    let mut rank_sum = 0.0;
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j < v.len() && v[j].0.total_cmp(&v[i].0).is_eq() {
            j += 1;
        }
        let mean = (i + j + 1) as f64 / 2.0;
        rank_sum += mean * v[i..j].iter().filter(|x| x.1).count() as f64;
        i = j;
    }
    (rank_sum - pos * (pos + 1.0) / 2.0) / (pos * neg)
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
        (Some("trust"), Some(dir)) => trust(name, &dir),
        (Some("sea"), Some(dir)) => sea(name, &dir),
        (Some("integration"), Some(dir)) => integration(name, &dir),
        (Some("balance"), Some(dir)) => balance(name, &dir),
        (Some("frontier"), Some(dir)) => {
            frontier(name, &dir, 0);
            frontier(name, &dir, 1);
        }
        (Some("check"), _) => check(name),
        _ => eprintln!(
            "adaptive_measure march|replay|depth|frontier|trust|sea|integration|balance <near|sea> <dir>, or check <near|sea>"
        ),
    }
}
