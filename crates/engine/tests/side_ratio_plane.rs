//! The side-ratio plane in the engine, on its preset (`(p, q) = (r₂₃/r₁₃, r₂₃/r₁₂)` over `[0, 2]²`, equal masses). Pass
//! criteria, written before the runs:
//!
//! - `side_ratio_plane_field`: at 32 × 32 to `t = 1`, a sample is `decode_failed` exactly where its two ratios close no
//!   triangle, both happen at a quarter of the samples or more, and every sample that is a triangle starts with no
//!   kinetic energy. Control: the triangles asked of the ratios with one inverted.
//! - `side_ratio_plane_skip`: of the level-3 quads over `[−⅛, 9/8]²` of the window at 8 texels, those answered without a
//!   march are exactly those with no texel that is a triangle, some are skipped, and some hold both. Control: a quad judged by its
//!   first texel.
//! - `side_ratio_plane_swap`: the symmetry filter at 32 × 32 blanks exactly the triangles with `p > q`, each restored
//!   from the sample mirrored in the diagonal; at masses whose bodies 2 and 3 differ it blanks nothing. Control: the unequal
//!   masses asked for the blanks.
//! - `side_ratio_plane_morphs`: on a path from the latent start plane and one from the free-fall plane to this one, over a
//!   16 × 16 lattice, the two ends are the two charts' own decodes bit for bit; between them (`s` = ¼, ½, ¾) a pixel is a
//!   system exactly where both ends have one, at rest where both ends are, and never a state in place of no triangle; and the same on the way back. Control: the
//!   tag dropped on its way into the path.

use engine::chart_authoring::symmetry::{view_mask, View as MaskView};
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::field::{Cpu, FieldBackend};
use engine::outcome_presets::Preset;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, Map, PathError, View};
use engine::quadtree::{domain, Quad, QuadAddress};
use kernel::chart::{Latent, SideRatio, ThirdBody};
use kernel::decode::Decoded;
use kernel::generated::links::Defaults;
use kernel::payload::STATE_DECODE_FAILED;
use validation::first_slice::{Preset as Shown, GRIDS};
use validation::negative_control;

use crate::blend_pairs::plane_of;
use crate::path_shim::sim_of;

/// Whether sides `pq, q, p` (over their common factor) close a triangle, from the sides alone.
fn triangle([p, q]: [f64; 2]) -> bool {
    let s = [p * q, q, p];
    p > 0.0 && q > 0.0 && (0..3).all(|k| s[k] <= s[(k + 1) % 3] + s[(k + 2) % 3])
}

/// The ratios at sample `k` of `n` a side over the window of `sim`.
fn ratios(sim: &SimConfig, k: usize, n: usize) -> [f64; 2] {
    sim.chart.window.at(
        ((k % n) as f64 + 0.5) / n as f64,
        ((k / n) as f64 + 0.5) / n as f64,
    )
}

fn check_field(read: fn([f64; 2]) -> [f64; 2]) {
    const N: usize = 32;
    let mut sim = Preset::SideRatio.sim();
    sim.horizon.t = 1.0;
    let stored = Cpu.stored(&sim, [N, N]).expect("the field");
    let mut systems = 0;
    for k in 0..N * N {
        let at = ratios(&sim, k, N);
        let is = stored.sample(k % N, k / N).state != STATE_DECODE_FAILED;
        assert_eq!(is, triangle(read(at)), "the ratios {at:?}: a system or not");
        if is {
            systems += 1;
            assert_eq!(
                f64::from(stored.records[k].ic.K_0),
                0.0,
                "{at:?} starts moving"
            );
        }
    }
    println!("side_ratio_plane_field: {systems} systems of {}", N * N);
    assert!(4 * systems >= N * N && 4 * (N * N - systems) >= N * N);
}

#[test]
fn side_ratio_plane_field() {
    check_field(|at| at);
}

negative_control!(
    side_ratio_plane_field,
    "one ratio read upside down",
    expected = "a system or not",
    check_field(|[p, q]| [1.0 / p, q])
);

fn check_skip(first_texel: bool) {
    const N: usize = 8;
    let sim = Preset::SideRatio.sim();
    let (mut skipped, mut both) = (0, 0);
    for j in -1..9 {
        for i in -1..9 {
            let quad = Quad {
                address: QuadAddress { level: 3, i, j },
                n: N,
            };
            let own = quad.sim(&sim);
            let held = (0..N * N).filter(|k| triangle(ratios(&own, *k, N))).count();
            let want = match first_texel {
                true => !triangle(ratios(&own, 0, N)),
                false => held == 0,
            };
            let skips = domain::outside(&own, quad.size(), 0).is_some();
            assert_eq!(
                skips,
                want,
                "the quad ({i}, {j}), {held} triangles of {}, skipped",
                N * N
            );
            skipped += usize::from(skips);
            both += usize::from(held > 0 && held < N * N);
        }
    }
    println!("side_ratio_plane_skip: {skipped} of 100 quads skipped, {both} hold both");
    assert!(skipped > 0 && both > 0);
}

#[test]
fn side_ratio_plane_skip() {
    check_skip(false);
}

negative_control!(
    side_ratio_plane_skip,
    "a quad judged by its first texel",
    expected = "skipped",
    check_skip(true)
);

fn check_swap(masses: [f64; 3], twins: bool) {
    const N: usize = 32;
    let mut sim = Preset::SideRatio.sim();
    sim.chart.id = ChartId::side_ratio(masses).expect("masses");
    let mask = view_mask(
        &sim,
        MaskView {
            x: [0.0, 2.0],
            y: [0.0, 2.0],
            width: N,
            height: N,
        },
    )
    .expect("a frame");
    for k in 0..N * N {
        let at @ [p, q] = ratios(&sim, k, N);
        let blank = twins && triangle(at) && p > q;
        assert_eq!(mask.blank[k], blank, "the ratios {at:?}: blank or not");
        if blank {
            let from = mask.restore[k].as_ref().map(|r| r.from);
            assert_eq!(
                from,
                Some(k % N * N + k / N),
                "{at:?} is not restored from its mirror image"
            );
        }
    }
}

#[test]
fn side_ratio_plane_swap() {
    check_swap([1.0; 3], true);
    check_swap([2.0, 1.0, 1.0], true);
    check_swap([1.0, 1.0, 2.0], false);
}

negative_control!(
    side_ratio_plane_swap,
    "bodies 2 and 3 of unequal masses asked for a twin",
    expected = "blank or not",
    check_swap([1.0, 1.0, 2.0], true)
);

/// The side-ratio plane's leaves, its tag kept or dropped (the control's break).
struct SideLeaves {
    chart: ChartLeaves<SideRatio<f64>, Defaults>,
    keep: bool,
}

impl Leaves for SideLeaves {
    fn decode(&self, view: &View, address: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = self.chart.decode(view, address)?;
        if !self.keep {
            d.degenerate = None;
        }
        Ok(d)
    }
}

/// `chart`, whose window is the key's, as a path's end.
fn view_of<C: kernel::chart::Chart>(chart: &C, preset: Preset) -> View {
    View::kernel(chart, preset.sim()).expect("a registry chart")
}

fn check_morph<L: Leaves>(from: &View, leaves: &L, reversed: bool) {
    const N: usize = 16;
    let t = 1.0 / 3.0;
    let side = SideRatio {
        m: [t; 3],
        centre: [0.5; 2],
        half: [0.5; 2],
    };
    let to = view_of(&side, Preset::SideRatio);
    assert!(matches!(to.map, Map::Kernel(_)));
    let (a, b) = match reversed {
        false => (from.clone(), to.clone()),
        true => (to.clone(), from.clone()),
    };
    let path = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 0.0).expect("a path");
    let (mut systems, mut blanks) = (0, 0);
    for k in 0..N * N {
        let at = [
            ((k % N) as f64 + 0.5) / N as f64,
            ((k / N) as f64 + 0.5) / N as f64,
        ];
        let ends = [&a, &b].map(|v| leaves.decode(v, at).expect("a decode"));
        for (s, end) in [(0.0, &ends[0]), (1.0, &ends[1])] {
            let Pixel::State { decoded, .. } = path
                .at(s)
                .expect("a share")
                .decode(leaves, at)
                .expect("a pixel")
            else {
                panic!("the end {s} at {at:?} is blank");
            };
            assert_eq!(
                *decoded, *end,
                "the end {s} at {at:?} is not its chart's own"
            );
        }
        let is = triangle(ratios(&to.sim, k, N));
        for s in [0.25, 0.5, 0.75] {
            let pixel = path
                .at(s)
                .expect("a share")
                .decode(leaves, at)
                .expect("a pixel");
            match pixel {
                Pixel::State { decoded, .. } => {
                    assert!(is, "no triangle at {at:?} gives a state at s = {s}");
                    systems += 1;
                    let numbers = decoded.ic.r.iter().chain(&decoded.ic.p).flatten();
                    assert!(numbers.clone().all(|x| x.is_finite()), "{at:?} at s = {s}");
                    if ends.iter().all(|e| e.ic.p == [[0.0; 2]; 3]) {
                        assert_eq!(decoded.ic.p, [[0.0; 2]; 3], "{at:?} at s = {s} moves");
                    }
                }
                Pixel::Blank(_) => {
                    assert!(!is, "the triangle at {at:?} is blank at s = {s}");
                    blanks += 1;
                }
            }
        }
    }
    println!("side_ratio_plane_morphs: {systems} systems and {blanks} blanks between the ends");
    assert!(systems > 0 && blanks > 0);
}

fn check_morphs(keep: bool) {
    let side = || {
        let t = 1.0 / 3.0;
        ChartLeaves::<_, Defaults>::new(SideRatio {
            m: [t; 3],
            centre: [0.5; 2],
            half: [0.5; 2],
        })
        .expect("a registry chart")
    };
    let latent = View::latent(sim_of(&plane_of(
        &<Latent<f32> as Shown>::quad(GRIDS[0], [16, 16]).chart,
    )));
    let free_fall = ThirdBody {
        m: [1.0 / 3.0; 3],
        q: [0.0; 4],
        centre: [0.5; 2],
        half: [0.5; 2],
    };
    for reversed in [false, true] {
        check_morph(
            &latent,
            &(
                LatentLeaves::<Defaults>::new(),
                SideLeaves {
                    chart: side(),
                    keep,
                },
            ),
            reversed,
        );
        check_morph(
            &view_of(&free_fall, Preset::FreeFall),
            &(
                ChartLeaves::<_, Defaults>::new(free_fall).expect("a registry chart"),
                SideLeaves {
                    chart: side(),
                    keep,
                },
            ),
            reversed,
        );
    }
}

#[test]
fn side_ratio_plane_morphs() {
    check_morphs(true);
}

negative_control!(
    side_ratio_plane_morphs,
    "the tag dropped on its way into the path",
    expected = "gives a state",
    check_morphs(false)
);
