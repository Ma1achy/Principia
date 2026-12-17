//! Supersampling copies in the real side: `E` from the Run window's tier, each quad asked for as its centres and `E`
//! copies, and the picture the canvas resolves holding every copy. Pass criteria, written before the runs:
//!
//! - A side told `E = 3`, following the paced march at `N = 8` to the end, draws a payload of 4 copies whose copy `k`
//!   is, byte for byte in every record buffer, the grid it draws assembled from each cell's plane `k` of the CPU's
//!   supersampled field; and copy 0 is the field the side draws (what the lines, contours and hover read). At `E = 0` the payload is one copy, the
//!   field's own records. Control: the `E = 0` side checked against the 4-copy expectation.
//! - A side told `E = 3` over a backend that marches centres alone settles: the copies it refuses are not asked for
//!   again, no quad is failed, and every copy of the picture is copy 0's. Control: the same check on the side over the
//!   CPU, whose copies are not its centres.
//! - A side told `E = u32::MAX` on a device holding 3 planes of a picture settles within the frame bound of
//!   [`settled`], asks for no copy past copy 2 and asks for copy 2, and its picture holds 3 copies. Control: the side
//!   asking for `E` as told, at `E = 5`, asks for a copy past those drawn.
//! - The planes of `E + 1` under the canvas's caps: `u32::MAX` under no cap is `u32::MAX` planes, under a cap of 3 is
//!   3, and `E = 0` is 1, in arithmetic that holds on a 32-bit target. Control: the addition in a 32-bit `usize`,
//!   which wraps `u32::MAX + 1` to 0 and gives one plane.
//! - The app's frame tells the side the `E` of the Run window's quality as shown: 3 at High, the default, and 0 after
//!   Low is selected. Control: the side's `E` checked against Medium's.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use engine::contract::interface::EngineInterface;
use engine::contract::sim_config::SimConfig;
use engine::field::ensemble::{copies, Tier};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, RecordBytes, Stored};
use engine::field_service::Body;
use engine::quadtree::device::Device;
use engine::quadtree::grid::assemble;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};
use engine::quadtree::Quad;

use super::support::{headless, names, real_app, rejects};
use crate::layout::Placement;
use crate::real::paced::Paced;
use crate::real::{start, RealCanvas};
use crate::side::{capped_planes, EngineSide, FigureView, RealSide};
use crate::windows::quality::Mode;

const N: usize = 8;

/// A side over a canvas following the paced march at `N` texels with `E = e`, settled: every job done.
pub(super) fn settled(e: u32) -> (RealSide, Arc<RealCanvas>) {
    settled_on(e, Paced::new())
}

/// [`settled`], following `source`.
fn settled_on(e: u32, source: impl QuadSource + 'static) -> (RealSide, Arc<RealCanvas>) {
    settled_as(e, source, |side| side)
}

/// [`settled_on`], the side made by `make`.
fn settled_as(
    e: u32,
    source: impl QuadSource + 'static,
    make: impl FnOnce(RealSide) -> RealSide,
) -> (RealSide, Arc<RealCanvas>) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = make(
        RealSide::with_canvas(sim, render, canvas.clone())
            .following(source)
            .tracing_hover_inline(),
    );
    side.set_quad_resolution(N);
    side.set_copies(e);
    side.figure_view(FigureView {
        size: [16, 12],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 16, 12],
        background: [0, 0, 0],
    });
    let mut frames = 0;
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if !side.computing() {
            break;
        }
        frames += 1;
        assert!(frames < 1_000_000, "the march never finished");
    }
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    (side, canvas)
}

/// The drawn payload holds the drawn grid's `e + 1` planes, copy-major: plane `k` assembled from each cell's copy `k` of
/// the CPU's supersampled field; and copy 0's picture is the field drawn.
fn check_planes(side: &RealSide, canvas: &RealCanvas, sim: &SimConfig, e: u32) {
    let (grid, n) = side.drawn_grid().expect("a grid of quads drawn");
    let planes: Vec<_> = grid
        .cells()
        .into_iter()
        .map(|address| {
            let quad = Quad { address, n };
            engine::field::supersampled(&quad.sim(sim), quad.size(), e)
                .expect("the supersampled field")
        })
        .collect();
    let (held, bytes) = canvas.drawn_copies();
    assert_eq!(
        held,
        e + 1,
        "the picture holds {held} copies, not {}",
        e + 1
    );
    let pictures: Vec<Body> = (0..=e)
        .map(|k| {
            let cells: Vec<Body> = planes.iter().map(|p| Body::Stored(p.copy(k))).collect();
            let parts: Vec<_> = cells.iter().map(Some).collect();
            assemble(&grid, n, &parts).expect("the picture of a copy")
        })
        .collect();
    let want: Vec<RecordBytes> = pictures
        .iter()
        .map(|b| match b {
            Body::Stored(s) => s.bytes(),
            Body::Outcomes { .. } => panic!("a picture of stored quads holds records"),
        })
        .collect();
    // The byte comparison guards each copy's content only where the copies differ.
    for k in 1..want.len() {
        assert!(
            want[k].simstate != want[0].simstate,
            "copy {k} of this fixture is its centres"
        );
    }
    let joined = |f: fn(&RecordBytes) -> &Vec<u8>| -> Vec<u8> {
        want.iter().flat_map(|b| f(b).clone()).collect()
    };
    assert!(
        bytes.simstate == joined(|b| &b.simstate),
        "the copies' SimState records are not the planes'"
    );
    assert!(
        bytes.word == joined(|b| &b.word),
        "the copies' words are not the planes'"
    );
    assert!(
        bytes.ic == joined(|b| &b.ic),
        "the copies' descriptors are not the planes'"
    );
    let Body::Stored(centres) = &pictures[0] else {
        unreachable!()
    };
    assert_eq!(
        canvas.drawn_field(),
        centres.field,
        "the field drawn is not copy 0's"
    );
}

#[test]
fn real_copies_the_picture_holds_every_copy() {
    for e in [3, 0] {
        let (mut side, canvas) = settled(e);
        let sim = side.engine().snapshot().sim;
        check_planes(&side, &canvas, &sim, e);
    }
    rejects("the E = 0 side's picture taken for E = 3's", || {
        let (mut side, canvas) = settled(0);
        let sim = side.engine().snapshot().sim;
        check_planes(&side, &canvas, &sim, 3);
    });
}

/// The side's `E` after a frame of the app with the quality `mode`, against the tier `want`'s.
fn check_tier(mode: Option<Mode>, want: Tier) {
    let mut app = real_app();
    let mut h = headless();
    if let Some(mode) = mode {
        app.windows.run.quality.select(mode);
    }
    names(&mut h, &mut app);
    assert_eq!(
        app.side().copies(),
        copies(want),
        "the side's E is not {want:?}'s"
    );
}

#[test]
fn real_copies_the_run_windows_tier_drives_e() {
    check_tier(None, Tier::High);
    check_tier(Some(Mode::Tier(Tier::Low)), Tier::Low);
    rejects("the default's E taken for Medium's", || {
        check_tier(None, Tier::Medium)
    });
}

/// A backend of centres: the default refusal of every copy past 0.
struct Centres;

impl FieldBackend for Centres {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Cpu.stored_until(sim, size, cancel)
    }
}

/// The side settled over `backend` at `E = 3` failed no quad, and every copy of its picture is copy 0's.
fn check_centres_only(backend: Arc<dyn FieldBackend>) {
    let (side, canvas) = settled_on(3, Threaded::new(backend));
    let status = side.refinement().expect("a refinement status");
    assert_eq!(status.failed, 0, "a quad failed for its copies");
    let (held, bytes) = canvas.drawn_copies();
    let per = bytes.simstate.len() / held as usize;
    for k in 1..held as usize {
        assert!(
            bytes.simstate[k * per..(k + 1) * per] == bytes.simstate[..per],
            "copy {k} of the picture is not copy 0's"
        );
    }
}

#[test]
fn real_copies_a_backend_of_centres_draws_its_centres() {
    check_centres_only(Arc::new(Centres));
    rejects("the CPU's copies taken for its centres", || {
        check_centres_only(Arc::new(Cpu))
    });
}

/// A source that records the furthest copy asked for.
struct Recording {
    inner: Threaded,
    furthest: Arc<AtomicU32>,
}

impl QuadSource for Recording {
    fn submit(&mut self, request: &Request) -> JobId {
        self.furthest.fetch_max(request.copy(), Ordering::Relaxed);
        self.inner.submit(request)
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.inner.poll(budget)
    }

    fn cancel(&mut self, job: JobId) {
        self.inner.cancel(job)
    }

    fn busy(&self) -> bool {
        self.inner.busy()
    }

    fn device(&self) -> Device {
        self.inner.device()
    }
}

/// The side told `e` on a device of 3 planes, over a backend of centres (its copies are refused, not marched), asks
/// for copies up to the picture's last and none past it.
fn check_copies_asked(e: u32, make: fn(RealSide) -> RealSide) {
    let furthest = Arc::new(AtomicU32::new(0));
    let source = Recording {
        inner: Threaded::new(Arc::new(Centres)),
        furthest: furthest.clone(),
    };
    let (_side, canvas) = settled_as(e, source, |side| make(side.on_device_of_planes(3)));
    let (held, _) = canvas.drawn_copies();
    assert_eq!(
        held, 3,
        "the picture holds {held} copies, not the device's 3"
    );
    let furthest = furthest.load(Ordering::Relaxed);
    assert_eq!(
        furthest,
        held - 1,
        "the furthest copy asked for is {furthest}, not the picture's last"
    );
}

#[test]
fn real_copies_an_e_past_the_device_asks_for_the_copies_drawn() {
    check_copies_asked(u32::MAX, |side| side);
    rejects("the side asking for E as told", || {
        check_copies_asked(5, RealSide::asking_unclamped_copies)
    });
}

/// `planes(e, caps)` against the planes of `E + 1` under `caps`, at the largest `E` and the smallest.
fn check_capped(planes: fn(u32, &[usize]) -> usize) {
    assert_eq!(
        planes(u32::MAX, &[usize::MAX]),
        u32::MAX as usize,
        "u32::MAX under no cap"
    );
    assert_eq!(
        planes(u32::MAX, &[usize::MAX, 3]),
        3,
        "u32::MAX under a cap of 3"
    );
    assert_eq!(planes(0, &[usize::MAX]), 1, "E = 0");
}

#[test]
fn real_copies_the_largest_e_is_capped_on_a_32_bit_target() {
    check_capped(capped_planes);
    rejects("the addition in a 32-bit usize", || {
        check_capped(|e, caps| {
            let planes = caps.iter().fold(e.wrapping_add(1), |p, &cap| {
                p.min(cap.min(u32::MAX as usize) as u32)
            });
            planes.max(1) as usize
        })
    });
}

/// The side settled at `E = 1`, then `edit` sent and a frame shown: whether it marched anything, and the unresolved
/// count and `tau` of the quads drawn before and after.
fn after_edit(edit: engine::contract::set_field::SetField) -> (bool, (u32, f64), (u32, f64)) {
    let (mut side, _canvas) = settled(1);
    let read = |side: &RealSide| {
        let o = side.quad_overlay().expect("the quads drawn");
        let unresolved = o.resolves.values().map(|r| r.counts.unresolved).sum();
        (o.resolves.len(), (unresolved, o.tau))
    };
    let (resolved, before) = read(&side);
    assert!(resolved > 0, "no quad drawn is resolved");
    side.engine().set_field(edit);
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    let marched = side.computing();
    (marched, before, read(&side).1)
}

/// A new `tau` re-resolves the quads drawn, at the new `tau`, and marches nothing.
fn check_tau_edit(edit: engine::contract::set_field::SetField, tau: f64) {
    let (marched, before, after) = after_edit(edit);
    assert!(!marched, "a tau edit marched a quad");
    assert_eq!(after.1, tau, "the resolves are not at the new tau");
    assert!(
        after.0 <= before.0,
        "a looser tau unresolved more footprints: {before:?} → {after:?}"
    );
    println!("a tau edit: unresolved {before:?} → {after:?}");
}

#[test]
fn real_copies_a_tau_edit_re_resolves_and_marches_nothing() {
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Horizon, Quality};
    let tau = 0.5;
    check_tau_edit(
        SetField {
            edit: Edit::Sim(SimField::Quality(Quality {
                tau,
                ..Quality::default()
            })),
            no_history: false,
        },
        tau,
    );
    super::support::rejects_with("a horizon edit", "a tau edit marched a quad", || {
        check_tau_edit(
            SetField {
                edit: Edit::Sim(SimField::Horizon(Horizon::at(3.0))),
                no_history: false,
            },
            Quality::default().tau,
        )
    });
}

/// A pinned IC traced, `edit` sent, and the IC asked again: the traces marched for it.
fn pinned_marches(edit: engine::contract::set_field::SetField) -> u64 {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let ic = sim.plane.z0;
    let mut side = RealSide::new(sim, render);
    side.compute_ic(&ic, [0.5, 0.5])
        .expect("the pinned IC's sample");
    side.engine().set_field(edit);
    side.compute_ic(&ic, [0.5, 0.5])
        .expect("the pinned IC's sample after the edit");
    side.ic_marches()
}

/// A new `tau` keeps the pinned IC's trace: one march for the two asks.
fn check_pinned_tau(edit: engine::contract::set_field::SetField) {
    assert_eq!(
        pinned_marches(edit),
        1,
        "a tau edit marched the pinned IC again"
    );
}

#[test]
fn real_copies_a_tau_edit_marches_no_pinned_ic() {
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Horizon, Quality};
    check_pinned_tau(SetField {
        edit: Edit::Sim(SimField::Quality(Quality {
            tau: 0.5,
            ..Quality::default()
        })),
        no_history: false,
    });
    super::support::rejects_with(
        "a horizon edit",
        "a tau edit marched the pinned IC again",
        || {
            check_pinned_tau(SetField {
                edit: Edit::Sim(SimField::Horizon(Horizon::at(3.0))),
                no_history: false,
            })
        },
    );
}

/// The side settled at `E = 0`, its hover traced whole on a texel, then `edit` sent and frames shown: whether the trace
/// in hand is still the one delivered before.
fn check_hover_kept(edit: engine::contract::set_field::SetField) {
    use engine::contract::render_state::Hover;
    use engine::contract::set_field::{Edit, RenderField, SetField};
    let (mut side, _canvas) = settled(0);
    side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::Hover(Hover {
            at: Some([0.3, 0.6]),
        })),
        no_history: true,
    });
    let begun = std::time::Instant::now();
    let before = loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if side
            .hover_path()
            .is_some_and(|p| p.complete && !p.points.is_empty())
        {
            break side.hover_trace().expect("the trace delivered").key.clone();
        }
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "the hover trace never came in"
        );
    };
    side.engine().set_field(edit);
    // Frames until the side has drawn what the edit asks for, then a few more for the tracer to follow it.
    let begun = std::time::Instant::now();
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    while side.computing() {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(300),
            "the edit's march never finished"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for _ in 0..4 {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
    }
    assert_eq!(
        side.hover_trace().map(|d| d.key.clone()),
        Some(before),
        "a tau edit traced the hover again"
    );
}

#[test]
fn real_copies_a_tau_edit_keeps_the_hover_trace() {
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Horizon, Quality};
    check_hover_kept(SetField {
        edit: Edit::Sim(SimField::Quality(Quality {
            tau: 0.5,
            ..Quality::default()
        })),
        no_history: false,
    });
    super::support::rejects_with(
        "a horizon edit",
        "a tau edit traced the hover again",
        || {
            check_hover_kept(SetField {
                edit: Edit::Sim(SimField::Horizon(Horizon::at(3.0))),
                no_history: false,
            })
        },
    );
}
