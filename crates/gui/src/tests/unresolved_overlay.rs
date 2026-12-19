//! The unresolved overlay, its readout and the Run window's split threshold. Pass criteria, written before the run, over
//! one quad of 2 × 2 footprints filling a 400 × 400 window, two copies each: footprint (1, 0) over `tau`, (0, 1) with a
//! non-finite copy, the other two resolved:
//! - the unresolved toggle alone outlines (1, 0) in the over-`tau` ink and (0, 1) in the undetermined ink, four sides
//!   each, on the footprint's own square on screen, and nothing else; with the toggle off, or no resolve for the quad,
//!   there is no outline;
//! - a mask's edges are merged runs: two footprints side by side are four edges, not six;
//! - the readout counts 2 unresolved of 4, 1 over `tau` and 1 undetermined, and under the pointer names the footprint,
//!   its ensemble spread and its verdict;
//! - a quad is resolved only once every copy is its own entry in the cache: with copy 1 still to come, `copy_body`
//!   would stand copy 0 in for it, and two identical copies read as resolved;
//! - a quad drawn at a landing is resolved from its copies at that landing, not from the horizon's;
//! - a typed split threshold above 0 and at most 1 is sent as one undoable `SimField::Quality`; 0, a negative, a value
//!   past 1, NaN and text are refused with a reason, and the value already held sends nothing.
//!
//! Each check also runs on an input it must reject.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{pos2, Pos2, Rect};
use engine::contract::render_state::Overlays;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::field_service::Body;
use engine::quadtree::cache::{QuadCache, QuadKey, Source as KeySource};
use engine::quadtree::repeat::Repeats;
use engine::quadtree::resolve::{of_reads, CopyIn, QuadResolve};
use engine::quadtree::state::QuadState;
use engine::quadtree::Quad;
use engine::quadtree::QuadAddress;
use engine::render::lines::draw::Request;
use engine::render::lines::model::Library;

use super::support::rejects_with;
use crate::explore::quad_overlay::{
    footprint_at, mask_edges, readout_job, requests, resolve_readout, screen_rect, Frame,
    UNDETERMINED_INK, UNRESOLVED_INK,
};
use crate::layout::Placement;
use crate::side::{OverlayQuad, QuadOverlay, QuadStatus, Resolves};
use crate::windows::run::{Draft, SPLIT_TAU_RANGE};

const FIGURE: Placement = Placement {
    centre: [0.0, 0.0],
    half: [0.5, 0.5],
};

const N: usize = 2;
const TAU: f64 = 0.01;

fn address() -> QuadAddress {
    QuadAddress {
        level: 0,
        i: 0,
        j: 0,
    }
}

fn window() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 400.0))
}

/// Two copies of each of the 2 × 2 footprints, footprint-major, row by row from the bottom.
fn resolve() -> QuadResolve {
    // A bounded copy: `sample_descriptor`'s state 1 (gui does not link the kernel, whose `STATE_BOUNDED` it is).
    const STATE_BOUNDED: u32 = 1;
    let copy = |n: [f32; 3]| CopyIn {
        n,
        class: 0,
        state: STATE_BOUNDED,
        unusable_from: None,
        branch: None,
        energy: [-1.0, -1.0],
        saturated: false,
        suspect: false,
        steps: Default::default(),
    };
    let x = [1.0, 0.0, 0.0];
    let reads = [
        [copy(x), copy(x)],
        [copy(x), copy([0.0, 1.0, 0.0])],
        [copy(x), copy([f32::NAN; 3])],
        [copy(x), copy(x)],
    ]
    .concat();
    of_reads(&reads, N, 2, 0, 10, TAU)
}

fn overlay(resolves: HashMap<QuadAddress, Arc<QuadResolve>>) -> QuadOverlay {
    QuadOverlay {
        quads: vec![OverlayQuad {
            rect: [0.0, 0.0, 1.0, 1.0],
            address: address(),
            state: QuadStatus::Computed,
            quad_state: QuadState::Held,
            stale_from: None,
            leaf: None,
        }],
        level: 0,
        n: N,
        cache: Default::default(),
        device: engine::quadtree::device::Device::Cpu,
        stops: Vec::new(),
        live: Default::default(),
        frontier: Default::default(),
        resolves,
        tau: TAU,
        refused_by_trust: 0,
        balance_forced: 2,
    }
}

fn resolved() -> QuadOverlay {
    overlay(HashMap::from([(address(), Arc::new(resolve()))]))
}

fn lines(overlays: &Overlays, overlay: &QuadOverlay) -> Vec<Request> {
    let library = Library::default();
    requests(
        overlays,
        Some(overlay),
        None,
        &Frame {
            library: &library,
            window: window(),
            placement: FIGURE,
            clip: window(),
            pixels_per_point: 1.0,
        },
    )
}

fn unresolved_only() -> Overlays {
    Overlays {
        unresolved: true,
        ..Overlays::default()
    }
}

/// The four sides of footprint `[x, y]`'s square on screen, each as its two ends rounded to the point.
fn sides(at: [usize; 2]) -> Vec<[[i64; 2]; 2]> {
    let r = screen_rect([0.0, 0.0, 1.0, 1.0], window(), FIGURE);
    let px = |x: usize| (r.min.x + x as f32 / N as f32 * r.width()).round() as i64;
    let py = |y: usize| (r.max.y - y as f32 / N as f32 * r.height()).round() as i64;
    let [x, y] = at;
    let mut out = vec![
        [[px(x), py(y)], [px(x + 1), py(y)]],
        [[px(x), py(y + 1)], [px(x + 1), py(y + 1)]],
        [[px(x), py(y)], [px(x), py(y + 1)]],
        [[px(x + 1), py(y)], [px(x + 1), py(y + 1)]],
    ];
    out.sort();
    out
}

/// The lines of `ink` in `got`, each as its two ends rounded to the point.
fn of_ink(got: &[Request], ink: [u8; 3]) -> Vec<[[i64; 2]; 2]> {
    let mut out: Vec<_> = got
        .iter()
        .filter(|r| r.style.stroke.colour == ink)
        .map(|r| {
            let p = |i: usize| {
                let [x, y] = r.line.points[i];
                [x.round() as i64, y.round() as i64]
            };
            [p(0), p(1)]
        })
        .collect();
    out.sort();
    out
}

fn check_outlines(lines_of: &dyn Fn(&Overlays, &QuadOverlay) -> Vec<Request>) {
    let got = lines_of(&unresolved_only(), &resolved());
    assert_eq!(got.len(), 8, "two footprints' four sides: {}", got.len());
    assert_eq!(
        of_ink(&got, UNRESOLVED_INK),
        sides([1, 0]),
        "the footprint over tau"
    );
    assert_eq!(
        of_ink(&got, UNDETERMINED_INK),
        sides([0, 1]),
        "the undetermined footprint"
    );
    assert!(
        lines_of(&Overlays::default(), &resolved()).is_empty(),
        "the toggle off still outlines"
    );
    assert!(
        lines_of(&unresolved_only(), &overlay(HashMap::new())).is_empty(),
        "a quad with no resolve is outlined"
    );
}

#[test]
fn the_unresolved_overlay_outlines_each_kind_on_its_footprint() {
    check_outlines(&lines);
    rejects_with(
        "the toggle drawing nothing",
        "two footprints' four sides",
        || check_outlines(&|_, o| lines(&Overlays::default(), o)),
    );
    rejects_with(
        "a resolve read in the other row order",
        "the footprint over tau",
        || {
            check_outlines(&|v, o| {
                let mut flipped = o.clone();
                for r in flipped.resolves.values_mut() {
                    let mut r2 = (**r).clone();
                    r2.footprints.swap(0, 2);
                    r2.footprints.swap(1, 3);
                    *r = Arc::new(r2);
                }
                lines(v, &flipped)
            })
        },
    );
}

/// A mask's edges: each `[[x₀, y₀], [x₁, y₁]]` in texel corners.
type Edges = Vec<[[usize; 2]; 2]>;

fn check_edges(edges_of: &dyn Fn(&[bool], usize) -> Edges) {
    assert_eq!(
        edges_of(&[true, true, false, false], 2).len(),
        4,
        "a pair side by side"
    );
    // Corner to corner, the middle boundaries are one line each across both cells: the outside's four and those two.
    assert_eq!(
        edges_of(&[true, false, false, true], 2).len(),
        6,
        "two cells corner to corner"
    );
    assert!(edges_of(&[false; 4], 2).is_empty(), "an empty mask");
}

/// Each held cell's four sides, less those it shares with another held cell: the edges unmerged.
fn unmerged(mask: &[bool], n: usize) -> Edges {
    let held = |x: i64, y: i64| {
        (0..n as i64).contains(&x)
            && (0..n as i64).contains(&y)
            && mask[y as usize * n + x as usize]
    };
    let mut out = Vec::new();
    for y in 0..n {
        for x in 0..n {
            if !mask[y * n + x] {
                continue;
            }
            let (xi, yi) = (x as i64, y as i64);
            for (nx, ny, edge) in [
                (xi, yi - 1, [[x, y], [x + 1, y]]),
                (xi, yi + 1, [[x, y + 1], [x + 1, y + 1]]),
                (xi - 1, yi, [[x, y], [x, y + 1]]),
                (xi + 1, yi, [[x + 1, y], [x + 1, y + 1]]),
            ] {
                if !held(nx, ny) {
                    out.push(edge);
                }
            }
        }
    }
    out
}

#[test]
fn a_masks_edges_are_merged_runs() {
    check_edges(&mask_edges);
    rejects_with("each cell's own sides", "a pair side by side", || {
        check_edges(&unmerged)
    });
}

fn check_readout(o: &QuadOverlay) {
    let r = screen_rect([0.0, 0.0, 1.0, 1.0], window(), FIGURE);
    let pointer = Pos2::new(r.min.x + 0.75 * r.width(), r.max.y - 0.25 * r.height());
    let at = footprint_at(o, pointer, window(), FIGURE);
    let text = resolve_readout(o, at);
    for want in [
        "unresolved 2 of 4 footprints",
        "over τ 1",
        "undetermined 1",
        "no spread 1",
        "untrusted 0",
        "sea_fraction(τ) of the footprints shown 0.5000 ·",
        "Floor refused by trust in 0 quads",
        "balance-forced 2 quads",
        "at the separation floor 0",
        "drift-suspect 0",
        "texel (1, 0)",
        "ensemble spread",
        "· unresolved",
    ] {
        assert!(text.contains(want), "the readout lacks `{want}`: {text}");
    }
}

#[test]
fn the_readout_counts_the_footprints_and_reads_the_one_under_the_pointer() {
    check_readout(&resolved());
    rejects_with("a quad not yet resolved", "the readout lacks", || {
        check_readout(&overlay(HashMap::new()))
    });
}

/// The edit a typed split threshold sends, through `type_tau`, from the default draft.
fn typed(
    type_tau: &dyn Fn(&mut Draft, &str) -> Option<SetField>,
    text: &str,
) -> (Option<f64>, bool) {
    let mut d = Draft::default();
    let edit = type_tau(&mut d, text);
    let tau = edit.map(|e| {
        assert!(!e.no_history, "a split threshold is undoable");
        match e.edit {
            Edit::Sim(SimField::Quality(q)) => q.tau,
            other => panic!("not a quality edit: {other:?}"),
        }
    });
    (tau, d.tau_refused.is_some())
}

fn check_typed(type_tau: &dyn Fn(&mut Draft, &str) -> Option<SetField>) {
    assert_eq!(typed(type_tau, "0.02"), (Some(0.02), false), "0.02");
    assert_eq!(typed(type_tau, "1"), (Some(1.0), false), "1");
    for refused in ["0", "-0.1", "1.5", "NaN", "inf", "abc", ""] {
        assert_eq!(
            typed(type_tau, refused),
            (None, true),
            "`{refused}` was taken"
        );
    }
    let held = Draft::default().resolve.tau.to_string();
    assert_eq!(
        typed(type_tau, &held),
        (None, false),
        "the value held sends an edit"
    );
    let mut d = Draft::default();
    let _ = type_tau(&mut d, "2");
    assert_eq!(
        d.tau_refused.as_deref(),
        Some(SPLIT_TAU_RANGE),
        "the reason for 2"
    );
}

#[test]
fn a_typed_split_threshold_is_sent_or_refused() {
    check_typed(&|d, t| d.type_tau(t));
    rejects_with("a threshold that takes any number", "was taken", || {
        check_typed(&|d, t| {
            let tau = t.trim().parse::<f64>().ok()?;
            d.resolve.tau = tau;
            Some(SetField {
                edit: Edit::Sim(SimField::Quality(d.resolve.clone())),
                no_history: false,
            })
        })
    });
}

/// A quad of `N` texels, its copy 0 held and copy 1 held only where `second` is: resolved, counted held by `held`.
fn resolves_of(second: bool, held: Option<&dyn Fn(&QuadKey) -> bool>) -> bool {
    resolves_at(second, held, (None, None))
}

/// [`resolves_of`] with the copies held at landing `stored` and the resolve made for the picture at landing `asked`.
fn resolves_at(
    second: bool,
    held: Option<&dyn Fn(&QuadKey) -> bool>,
    (stored, asked): (Option<u32>, Option<u32>),
) -> bool {
    let (mut anchor, _) = crate::real::start();
    anchor.horizon.t = 0.5;
    let quad = Quad {
        address: address(),
        n: N,
    };
    let body = || {
        let stored = engine::field::stored(&quad.sim(&anchor), [N, N]).expect("a quad's field");
        Body::Stored(stored)
    };
    let source = KeySource::cpu();
    let mut cache = QuadCache::default();
    let key = |k| QuadKey::of_copy(&anchor, &quad, source.clone(), k).at_landing(stored);
    cache.insert(key(0), body());
    if second {
        cache.insert(key(1), body());
    }
    let repeats = Repeats::of_sim(&anchor);
    let mut resolves = Resolves::default();
    let contains = |k: &QuadKey| cache.contains(k);
    resolves.under(&anchor, N, 2, asked);
    resolves.resolve(
        &cache,
        &anchor,
        address(),
        (N, 2),
        &repeats,
        (&source, asked),
        held.unwrap_or(&contains),
    );
    resolves.quads.contains_key(&address())
}

fn check_held(held: Option<&dyn Fn(&QuadKey) -> bool>) {
    assert!(
        !resolves_of(false, held),
        "a quad with a copy still to come is resolved"
    );
    assert!(
        resolves_of(true, held),
        "a quad of every copy is not resolved"
    );
}

#[test]
fn a_quad_is_resolved_only_once_every_copy_is_held() {
    check_held(None);
    rejects_with(
        "a resolve through copy 0's stand-in for a copy still to come",
        "a quad with a copy still to come is resolved",
        || check_held(Some(&|_| true)),
    );
}

/// The copies resolved are those at the landing drawn, `landing` making the resolve for the picture at landing 8.
fn check_landing(landing: &dyn Fn(Option<u32>) -> Option<u32>) {
    assert!(
        resolves_at(true, None, (Some(8), landing(Some(8)))),
        "a quad whose copies are held at the landing drawn is not resolved"
    );
    assert!(
        !resolves_at(true, None, (None, landing(Some(8)))),
        "a picture at a landing is resolved from the horizon's copies"
    );
}

#[test]
fn a_quad_is_resolved_from_its_copies_at_the_landing_drawn() {
    check_landing(&|l| l);
    rejects_with(
        "a resolve that keys the copies at the horizon whatever the landing",
        "a quad whose copies are held at the landing drawn is not resolved",
        || check_landing(&|_| None),
    );
}

/// The real app's counts line, laid out by `job` for a figure 300 points wide: no line runs past it.
fn check_readout_fits(job: fn(String, f32) -> eframe::egui::text::LayoutJob) {
    let ctx = eframe::egui::Context::default();
    // The fonts load on the first frame.
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let width = 300.0;
    let text = "unresolved 25094 of 65536 footprints · over τ 25094 · classes disagree 24083 · undetermined 3 · \
                exhausted 3 · seam 0\nL2 · 2/2 texel (19, 12): ensemble spread 0.0029"
        .to_owned();
    let galley = ctx.fonts_mut(|f| f.layout_job(job(text, width)));
    assert!(
        galley.size().x <= width,
        "the readout runs past the figure: {} of {width}",
        galley.size().x
    );
}

#[test]
fn the_readout_wraps_within_the_figure() {
    check_readout_fits(readout_job);
    rejects_with(
        "the readout laid out on one line",
        "the readout runs past the figure",
        || {
            check_readout_fits(|text, _| {
                eframe::egui::text::LayoutJob::simple_singleline(
                    text,
                    eframe::egui::FontId::monospace(12.0),
                    eframe::egui::Color32::WHITE,
                )
            })
        },
    );
}
