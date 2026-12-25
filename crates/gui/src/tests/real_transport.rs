//! Playback on the real engine, through the app's frame: the app on the real side, following the CPU march on one worker
//! that takes 30 ms a quad more than the march, so a landing is slower than a frame of playback; 16 texels a quad,
//! refining off, the horizon 1, eight landings. Pass criteria, written before the first run:
//!
//! - **`real_play_draws_every_landing`.** Played from 0 with the loop on: the landings the figure is drawn at, repeats
//!   dropped, are 0 to 7, the horizon, then 0, none skipped; the playhead is never more than one landing past the
//!   figure; and play enters no undo. With the loop off the same landings, and the transport pauses at the horizon.
//!   Control: a side that never makes the clock wait for its figure skips a landing.
//! - **`real_play_draws_the_refined_quads`.** With refining on, one copy a sample and one level past the camera's, a
//!   landing given 60 s to refine and a cache that holds one and a half landings of the view, played from 0 to landing 4:
//!   each landing from 1 is drawn with one set of quads for as long as it stands, never coarse first, and the set is the
//!   one the figure at rest is drawn with after a scrub to that landing; at one landing at least it holds a quad below
//!   the cover. On every frame play waits for the next landing, no quad of the picture shown is pinned but its baseline
//!   cover and that cover's ancestors, and some of those frames show a picture with a quad below the cover. Controls: a
//!   side that gives a landing no time, which plays the cover; and one that keeps the leases of the picture shown.
//! - **`real_play_goes_on_from_its_marches`.** The same view on the CPU march, which keeps its marches: from landing 2 to 4
//!   every job, the root's and its four children's, each a centre and a copy, goes on from its kept march, ten a landing,
//!   and none is marched from 0, a pause at 3 and play again between them. Control: a side that keeps the marches of the
//!   quads asked for each frame alone.
//! - **`real_loop_and_restart_begin_the_marches_again`.** The refined view at the horizon 0.5, in a cache of one and a
//!   half landings, played on and brought back to 0 by the loop, then by a restart: at landings 1 to 3 after it every
//!   quad drawn is, byte for byte, the backend's march from 0, some jobs having begun from 0 and some gone on. Control: a
//!   kept march that hides that it stands ahead and answers with the records it has.
//! - **`real_play_hides_the_loading_mark`.** With refining on, a landing given no time to refine, so a job is in hand from
//!   the first landing on, over 60 frames of play the loading mark is on none; and the same on the Stain page's
//!   preview (`real_play_hides_the_previews_loading_mark`). Control: the same frames paused, after a
//!   scrub to 4 on a horizon of 8, where it is.
//! - **`real_pause_holds_and_catches_up`.** Played to 0.25, paused, and the view moved by a quarter each way: on every
//!   frame until the view has settled and for 10 frames after, the playhead stays; the figure ends at the paused
//!   landing with every quad of the view its own there. Control: the transport left playing.
//! - **`real_loop_restarts_on_latch`.** The engine test's quad whose every sample ends within a time of 1
//!   (`crates/engine/tests/transport.rs`), as the view's plane, at the horizon 2, under the stop option, the loop on:
//!   the figure returns to 0 from a landing short of the horizon's 16, at which every record it draws has latched, and
//!   at the landing before it one had not. Control: a side that never reports the latch, which plays on to
//!   the horizon.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::checkerboard::Checker;
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Checkerboard, Horizon, SimConfig};
use engine::contract::view_ui::Mode;
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Kept, Stored};
use engine::field_service::Body;
use engine::frame::transport::latched;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::QuadSource;

use super::real_play::InStep;
use super::support::{frame_texts, headless, rejects_with};
use crate::app::App;
use crate::capture::{render_frame_on, write, FORMAT};
use crate::explore::manifold_view::point;
use crate::explore::time::playhead_edit;
use crate::headless::Headless;
use crate::real::{capture_view, start, RealCanvas};
use crate::side::{ClockFault, EngineSide, RealSide};

const N: usize = 16;

/// How long a run may take before it is called stuck.
const LIMIT: Duration = Duration::from_secs(120);

/// The CPU march, each quad 30 ms slower.
struct Slow;

impl FieldBackend for Slow {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        std::thread::sleep(Duration::from_millis(30));
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }
}

struct Rig {
    app: App<RealSide>,
    headless: Headless,
    canvas: Arc<RealCanvas>,
    /// How long a run may take.
    limit: Duration,
    /// The jobs marched on from a kept march and from 0, by the landing the playhead stood at.
    marched: BTreeMap<u32, (u64, u64)>,
}

impl Rig {
    /// The app on `sim`, settled at `t = 0`.
    fn new(sim: SimConfig, adapt: impl FnOnce(RealSide) -> RealSide) -> Rig {
        Rig::on(sim, Threaded::with_workers(Arc::new(Slow), 1), N, adapt)
    }

    /// The same following `source`, `n` texels a quad.
    fn on(
        sim: SimConfig,
        source: impl QuadSource + 'static,
        n: usize,
        adapt: impl FnOnce(RealSide) -> RealSide,
    ) -> Rig {
        let canvas = Arc::new(
            RealCanvas::open(&Field {
                size: [2, 2],
                outcomes: vec![Default::default(); 4],
            })
            .expect("a GPU adapter for the real canvas"),
        );
        let side = RealSide::with_canvas(sim, start().1, canvas.clone()).following(source);
        let mut app = App::new(adapt(side), FORMAT);
        app.windows.run.quality.set_n(n);
        // One copy a sample, unless a test asks for more; the screenshot keeps the default quality.
        if n == N {
            app.windows.run.quality.custom.e = 0;
        }
        app.windows.run.refine = false;
        app.windows.run.gpu = false;
        app.windows.run.stand_in = false;
        app.set_field(playhead_edit(0.0));
        let mut rig = Rig {
            app,
            headless: headless(),
            canvas,
            limit: LIMIT,
            marched: BTreeMap::new(),
        };
        rig.until(|r| r.settled());
        rig
    }

    /// One frame, and what it marched. Don't count in the plays alone: the side's count is one frame's, and jobs also
    /// land in the frames between them.
    fn frame(&mut self) {
        frame_texts(&mut self.headless, &mut self.app);
        if let Some(m) = self.app.side().marched() {
            let landing = (self.t() * 8.0) as u32;
            let at = self.marched.entry(landing).or_default();
            *at = (at.0 + m.continued, at.1 + m.from_zero);
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    fn until(&mut self, done: impl Fn(&mut Rig) -> bool) {
        let end = Instant::now() + self.limit;
        loop {
            self.frame();
            if done(self) {
                return;
            }
            assert!(
                Instant::now() < end,
                "never done: the figure at {:?}, the playhead at {}",
                self.app.side().drawn_landing(),
                self.t()
            );
        }
    }

    /// The jobs marched so far, on from a kept march and from 0.
    fn jobs(&self) -> (u64, u64) {
        self.marched
            .values()
            .fold((0, 0), |sum, at| (sum.0 + at.0, sum.1 + at.1))
    }

    fn settled(&mut self) -> bool {
        !self.app.side().computing() && self.app.side().at_playhead()
    }

    fn t(&mut self) -> f64 {
        self.app.side().engine().snapshot().render.playhead.t
    }

    /// The quads drawn, each its own at the drawn landing: whether every sample of theirs has latched.
    fn latched(&mut self) -> bool {
        let drawn = self.app.side().drawn_bodies();
        !drawn.is_empty()
            && drawn.iter().all(|(_, body)| match body {
                Body::Stored(s) => s.records.iter().all(|r| latched(r, true)),
                Body::Outcomes { .. } => false,
            })
    }

    /// Plays until `done` of the landings drawn so far, each once a move: the landings.
    fn play(
        &mut self,
        looping: bool,
        mut each: impl FnMut(&mut Rig, Option<u32>),
        done: impl Fn(&mut Rig, &[Option<u32>]) -> bool,
    ) -> Vec<Option<u32>> {
        self.app.view.transport.looping = looping;
        self.app.view.transport.playing = true;
        let mut drawn = Vec::new();
        let end = Instant::now() + self.limit;
        // Record before asking whether it is done: the frame that draws the last picture may also stop play.
        loop {
            if let Some(landing) = self.app.side().drawn_landing() {
                each(self, landing);
                if drawn.last() != Some(&landing) {
                    drawn.push(landing);
                }
            }
            if done(self, &drawn) {
                return drawn;
            }
            assert!(Instant::now() < end, "never done: drawn {drawn:?}");
            self.frame();
        }
    }
}

/// The start state at the horizon `t`.
fn started(t: f64) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(t),
        ..start().0
    }
}

fn back_at_zero(drawn: &[Option<u32>]) -> bool {
    drawn.iter().skip(1).any(|l| *l == Some(0))
}

fn check_every_landing(looping: bool, adapt: impl FnOnce(RealSide) -> RealSide) {
    let mut rig = Rig::new(started(1.0), adapt);
    let depth = rig.app.side().engine().snapshot().history.undo_depth;
    let far = std::cell::Cell::new(0.0f64);
    let drawn = rig.play(
        looping,
        |r, landing| {
            let at = landing.map_or(1.0, |k| f64::from(k) / 8.0);
            far.set(far.get().max(r.t() - at));
        },
        |r, drawn| back_at_zero(drawn) || (r.settled() && !r.app.view.transport.playing),
    );
    let mut want: Vec<Option<u32>> = (0..8).map(Some).collect();
    want.push(None);
    if looping {
        want.push(Some(0));
    }
    eprintln!(
        "drawn {drawn:?}, the playhead at most {} ahead of the figure",
        far.get()
    );
    assert_eq!(drawn, want, "the landings drawn");
    assert!(far.get() <= 0.125, "the playhead ran ahead of the figure");
    assert_eq!(rig.app.view.transport.playing, looping);
    let after = rig.app.side().engine().snapshot().history.undo_depth;
    assert_eq!(after, depth, "play entered undo");
}

#[test]
fn real_play_draws_every_landing() {
    check_every_landing(true, |s| s);
    check_every_landing(false, |s| s);
    // Don't loop here: on a busy machine a clock that never waits laps the figure for ever, and nothing is drawn.
    rejects_with(
        "a side that never makes the clock wait",
        "the landings drawn",
        || check_every_landing(false, |s| s.misleading_the_clock(ClockFault::Unwaited)),
    );
}

/// Play by the side's own clock, the checkerboard on: the clock never leaves a landing with a texel still behind it, and
/// every landing is drawn. Halves are drawn on the way, or it would hold of a play with no checkerboard.
fn check_left_whole(adapt: impl FnOnce(RealSide) -> RealSide) {
    let mut sim = started(1.0);
    sim.quality.checkerboard = Checkerboard::Permanent;
    let mut rig = Rig::new(sim, adapt);
    let (halves, left) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    let drawn = rig.play(
        false,
        |r, _| {
            let side = r.app.side();
            if side.lag().is_some_and(|landings| landings > 0) {
                halves.set(halves.get() + 1);
                left.set(left.get() + usize::from(EngineSide::landing_whole(side)));
            }
        },
        |r, _| r.settled() && !r.app.view.transport.playing,
    );
    eprintln!(
        "{} frames drew a half, {} of them as the landing's whole; drawn {drawn:?}",
        halves.get(),
        left.get()
    );
    assert!(halves.get() > 0, "no half was drawn");
    assert_eq!(left.get(), 0, "the clock may leave a landing half marched");
    let mut want: Vec<Option<u32>> = (0..8).map(Some).collect();
    want.push(None);
    assert_eq!(drawn, want, "the landings drawn");
}

#[test]
fn real_play_leaves_no_landing_half_marched() {
    check_left_whole(|s| s);
    rejects_with(
        "a clock that takes the checkered half for the whole",
        "half marched",
        || check_left_whole(|s| s.misleading_the_clock(ClockFault::HalfUnread)),
    );
}

/// The least cache whose budget lets a view of the root and its four children, each its centre and one copy, be held at
/// the landing shown and the one coming in: less than four landings of it.
fn two_landings() -> usize {
    let quad = engine::quadtree::cache::quad_bytes(N);
    let quads = (1..)
        .find(|quads| engine::memory::budget::leaves_within(quads * quad, N, 2) >= 4)
        .expect("a cache that holds it");
    assert!(quads < 4 * 5 * 2, "nothing would be let go");
    quads * quad
}

fn check_refined(wait: u64, adapt: impl FnOnce(RealSide) -> RealSide) {
    let mut rig = Rig::new(started(1.0), |s| {
        adapt(s.play_waiting(Duration::from_secs(wait))).with_cache_of(two_landings())
    });
    rig.app.windows.run.refine = true;
    rig.app.windows.run.quality.custom.e = 1;
    rig.app.windows.run.quality.custom.max_rel_depth = 1;
    rig.until(|r| r.settled());
    let waits = std::cell::Cell::new(0);
    let sets = std::cell::RefCell::new(BTreeMap::<u32, BTreeSet<BTreeSet<String>>>::new());
    rig.play(
        false,
        |r, landing| {
            let k = landing.expect("short of the horizon");
            let set = r.app.side().drawn_from();
            if let Some(old) = r.app.side().old_leases() {
                assert_eq!(
                    old, 0,
                    "the picture shown keeps its leases while play waits"
                );
                waits.set(waits.get() + usize::from(set.len() > 1));
            }
            sets.borrow_mut().entry(k).or_default().insert(set);
        },
        |r, drawn| drawn.last() == Some(&Some(4)) && r.t() > 0.5,
    );
    assert!(waits.get() > 0, "play never waited on a refined picture");
    rig.app.view.transport.playing = false;
    let mut below = 0;
    for k in 1..=4u32 {
        rig.app.set_field(playhead_edit(f64::from(k) / 8.0));
        rig.until(|r| r.settled() && r.app.side().drawn_landing() == Some(Some(k)));
        let rest = rig.app.side().drawn_from();
        let played = &sets.borrow()[&k];
        let sizes: Vec<usize> = played.iter().map(BTreeSet::len).collect();
        eprintln!(
            "landing {k}: played {sizes:?} quads, at rest {}",
            rest.len()
        );
        assert_eq!(
            played.iter().collect::<Vec<_>>(),
            [&rest],
            "landing {k} was not played with the quads at rest"
        );
        below += usize::from(rest.len() > 1);
    }
    assert!(below > 0, "nothing was refined");
}

#[test]
fn real_play_draws_the_refined_quads() {
    check_refined(60, |s| s);
    rejects_with(
        "a side that gives a landing no time",
        "was not played with the quads at rest",
        || check_refined(0, |s| s),
    );
    rejects_with(
        "a side that keeps the leases of the picture shown",
        "the picture shown keeps its leases while play waits",
        || check_refined(60, |s| s.misleading_the_clock(ClockFault::OldLeases)),
    );
}

fn check_marches(adapt: impl FnOnce(RealSide) -> RealSide) {
    let source = InStep::new(Threaded::with_workers(Arc::new(Cpu), 2));
    let mut rig = Rig::on(started(1.0), source, N, |s| {
        adapt(s.play_waiting(Duration::from_secs(60)))
    });
    rig.app.windows.run.refine = true;
    rig.app.windows.run.quality.custom.e = 1;
    rig.app.windows.run.quality.custom.max_rel_depth = 1;
    rig.until(|r| r.settled());
    // Paused part way, then played on.
    for until in [0.25, 0.5] {
        rig.play(false, |_, _| {}, |r, _| r.t() > until);
        rig.app.view.transport.playing = false;
        (0..10).for_each(|_| rig.frame());
    }
    let marched = &rig.marched;
    eprintln!("marched, on from a kept march and from 0, by landing: {marched:?}");
    for k in 2..=4 {
        assert_eq!(marched[&k], (10, 0), "landing {k} was not gone on to");
    }
}

#[test]
fn real_play_goes_on_from_its_marches() {
    check_marches(|s| s);
    rejects_with(
        "a side that keeps the marches asked for each frame alone",
        "was not gone on to",
        || check_marches(RealSide::keeping_the_asked_only),
    );
}

/// The CPU march; `ahead`, its kept marches hide where they stand and answer an earlier landing with the records they
/// have.
struct Hiding {
    ahead: bool,
}

struct Hidden {
    inner: Box<dyn Kept>,
    last: Option<Stored>,
}

impl FieldBackend for Hiding {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        let kept = Cpu.kept(sim, size, copy)?;
        if !self.ahead {
            return Some(kept);
        }
        Some(kept.map(|inner| Box::new(Hidden { inner, last: None }) as Box<dyn Kept>))
    }
}

impl Kept for Hidden {
    fn stands(&self) -> Option<u32> {
        self.inner.stands().map(|_| 0)
    }

    fn top(&self) -> u32 {
        self.inner.top()
    }

    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let to = landing.unwrap_or(self.inner.top());
        if self.last.is_none() || self.inner.stands().is_none_or(|at| to >= at) {
            self.last = self.inner.to_checkered(landing, checker, cancel)?;
        }
        Ok(self.last.clone())
    }

    fn texels(&self) -> &[u32] {
        self.inner.texels()
    }

    fn marched(&self) -> usize {
        self.inner.marched()
    }

    fn bytes(&self) -> usize {
        self.inner.bytes()
    }
}

/// How the playhead comes back to 0.
#[derive(Clone, Copy, Debug)]
enum Back {
    Loop,
    Restart,
}

fn check_back_to_zero(back: Back, ahead: bool) {
    let source = Threaded::with_workers(Arc::new(Hiding { ahead }), 2);
    // Each picture in play is compared with the whole march at its landing: the checkerboard, which shows half the
    // texels a landing behind in play, is off (its own tests hold what it draws).
    let mut sim = started(0.5);
    sim.quality.checkerboard = engine::contract::sim_config::Checkerboard::Off;
    let mut rig = Rig::on(sim, source, N, |s| {
        s.play_waiting(Duration::from_secs(60))
            .with_cache_of(two_landings())
    });
    rig.app.windows.run.refine = true;
    rig.app.windows.run.quality.custom.e = 1;
    rig.app.windows.run.quality.custom.max_rel_depth = 1;
    rig.until(|r| r.settled());
    rig.play(false, |_, _| {}, |_, drawn| drawn.last() == Some(&Some(3)));
    let before = rig.jobs();
    match back {
        Back::Loop => {
            rig.play(true, |_, _| {}, |_, drawn| back_at_zero(drawn));
        }
        Back::Restart => {
            rig.app.set_field(playhead_edit(0.0));
            rig.until(|r| r.app.side().drawn_landing() == Some(Some(0)));
        }
    }
    let mut seen = BTreeSet::new();
    rig.play(
        true,
        |r, landing| {
            let Some(k) = landing.filter(|k| (1..=3).contains(k) && seen.insert(*k)) else {
                return;
            };
            for (sim, body) in r.app.side().drawn_bodies() {
                let Body::Stored(drawn) = body else {
                    panic!("a body with no records");
                };
                let own = Cpu
                    .stored_at(&sim, [N; 2], 0, Some(k), &Cancel::new())
                    .expect("the quad's march")
                    .expect("a march nothing cancelled");
                let (a, b) = (drawn.bytes(), own.bytes());
                assert!(
                    [a.simstate, a.word, a.ic] == [b.simstate, b.word, b.ic],
                    "landing {k} drawn after the {back:?} is not the march from 0's"
                );
            }
        },
        |_, drawn| drawn.last() == Some(&Some(3)),
    );
    let jobs = rig.jobs();
    let (continued, from_zero) = (jobs.0 - before.0, jobs.1 - before.1);
    eprintln!("after the {back:?}: {continued} jobs gone on, {from_zero} from 0, checked {seen:?}");
    assert_eq!(seen.len(), 3, "a landing was not drawn");
    assert!(
        from_zero > 0,
        "nothing was marched again: the cache held it"
    );
    assert!(continued > 0, "nothing went on from its march");
}

#[test]
fn real_loop_and_restart_begin_the_marches_again() {
    for back in [Back::Loop, Back::Restart] {
        check_back_to_zero(back, false);
        rejects_with(
            "a kept march that hides that it is ahead",
            "is not the march from 0's",
            || check_back_to_zero(back, true),
        );
    }
}

fn check_no_mark(mode: Mode, playing: bool) {
    let mut rig = Rig::new(started(8.0), |s| s.play_waiting(Duration::ZERO));
    rig.app.windows.run.refine = true;
    rig.app.view.mode = mode;
    let over = if mode == Mode::Stain {
        "preview"
    } else {
        "figure"
    };
    if playing {
        rig.app.view.transport.playing = true;
    } else {
        rig.app.set_field(playhead_edit(4.0));
    }
    let mut computing = 0;
    for frame in 0..60 {
        rig.frame();
        computing += u32::from(rig.app.side().computing());
        assert!(
            !crate::loading::shown(&rig.headless.ctx, over),
            "the loading mark is over the {over} at frame {frame}"
        );
    }
    eprintln!("computing on {computing} of 60 frames");
    assert!(computing > 50, "nothing was in hand to mark");
}

#[test]
fn real_play_hides_the_loading_mark() {
    check_no_mark(Mode::Explore, true);
    let over = "the loading mark is over the figure";
    rejects_with("a scrub, paused", over, || {
        check_no_mark(Mode::Explore, false)
    });
}

#[test]
fn real_play_hides_the_previews_loading_mark() {
    check_no_mark(Mode::Stain, true);
    let over = "the loading mark is over the preview";
    rejects_with("a scrub, paused", over, || {
        check_no_mark(Mode::Stain, false)
    });
}

fn check_pause(paused: bool) {
    let mut rig = Rig::new(started(1.0), |s| s);
    rig.play(true, |_, _| {}, |r, _| r.t() >= 0.25);
    rig.app.view.transport.playing = !paused;
    let t = rig.t();
    let plane = rig.app.side().engine().snapshot().sim.plane;
    rig.app.set_field(SetField {
        edit: Edit::Sim(SimField::Z0(point(&plane, 0.75, 0.75))),
        no_history: false,
    });
    let end = Instant::now() + LIMIT;
    let mut after = 0;
    while after < 10 {
        assert!(Instant::now() < end, "the view never settled");
        rig.frame();
        assert_eq!(rig.t(), t, "the playhead moved while paused");
        after += usize::from(rig.settled());
    }
    assert_eq!(
        rig.app.side().drawn_landing(),
        Some(Some((t * 8.0) as u32)),
        "the figure is not at the paused landing"
    );
    let own = rig.app.side().drawn_bodies().len();
    let quads = rig.app.side().refinement().map_or(0, |r| r.quads);
    eprintln!("paused at {t}: {own} of {quads} quads their own");
    assert!(quads >= 2, "the view shows {quads} quads, not several");
    assert_eq!(own, quads, "a quad of the view did not catch up");
}

#[test]
fn real_pause_holds_and_catches_up() {
    check_pause(true);
    rejects_with(
        "the transport left playing",
        "the playhead moved while paused",
        || check_pause(false),
    );
}

fn check_latch(adapt: impl FnOnce(RealSide) -> RealSide) {
    // The quad is the first eighth of the plane each way: the view is the plane about its centre, an eighth as wide.
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f64 } else { 0.0 });
    let mut sim = started(2.0);
    sim.plane.z0 = [0.0; 8];
    sim.plane.q1 = axis(0);
    sim.plane.q2 = axis(1);
    sim.plane.z0 = point(&sim.plane, 1.0 / 16.0, 1.0 / 16.0);
    sim.plane.q1 = axis(0).map(|q| q / 8.0);
    sim.plane.q2 = axis(1).map(|q| q / 8.0);
    sim.escape.stop_on_escape = true;
    let mut rig = Rig::new(sim, adapt);
    let ended = std::cell::RefCell::new(Vec::<(Option<u32>, bool)>::new());
    let drawn = rig.play(
        true,
        |r, landing| {
            // As the clock leaves it: the first frame to draw a landing may draw half of it a landing behind.
            let read = (landing, r.latched());
            let mut ended = ended.borrow_mut();
            match ended.last_mut() {
                Some(last) if last.0 == landing => *last = read,
                _ => ended.push(read),
            }
        },
        |_, drawn| back_at_zero(drawn),
    );
    let last = drawn[drawn.len() - 2];
    eprintln!("drawn {drawn:?}");
    let k = last.expect("play went on to the horizon");
    let at = |k: u32| {
        ended
            .borrow()
            .iter()
            .find(|(l, _)| *l == Some(k))
            .map(|(_, latched)| *latched)
    };
    assert_eq!(at(k), Some(true), "the loop left {k} with a sample going");
    assert_eq!(at(k - 1), Some(false), "the loop waited past the latch");
}

#[test]
fn real_loop_restarts_on_latch() {
    check_latch(|s| s);
    rejects_with(
        "a side that never reports the latch",
        "play went on to the horizon",
        || check_latch(|s| s.misleading_the_clock(ClockFault::LatchUnread)),
    );
}

/// The app part way through play at the window's own settings, and what play draws: a picture, and each landing's quads by
/// level and time on screen, printed; no judgement. `PRIN_SHOT_DIR=<dir> cargo test --release -p gui --lib
/// real_transport_shot -- --ignored --nocapture`.
#[test]
#[ignore = "writes a screenshot under PRIN_SHOT_DIR"]
fn real_transport_shot() {
    let dir = std::env::var_os("PRIN_SHOT_DIR").expect("PRIN_SHOT_DIR names the directory");
    let (mut sim, _) = capture_view();
    sim.horizon = Horizon::at(6.0);
    let mut rig = Rig::on(
        sim,
        Threaded::new(Arc::new(Cpu)),
        crate::real::QUAD_N,
        |s| s,
    );
    rig.app.windows.run.refine = true;
    rig.until(|r| r.settled());
    let mut last = (None, Instant::now());
    rig.play(
        true,
        |r, landing| {
            if last.0 != Some(landing) {
                let mut levels = BTreeMap::<String, usize>::new();
                for quad in r.app.side().drawn_from() {
                    let level = quad.split('/').next().expect("a level").to_owned();
                    *levels.entry(level).or_default() += 1;
                }
                let ms = last.1.elapsed().as_millis();
                println!("landing {landing:?} after {ms} ms, quads by level {levels:?}");
                last = (Some(landing), Instant::now());
            }
        },
        |r, _| r.t() >= 3.0,
    );
    let canvas = rig.canvas.clone();
    let _ = render_frame_on(canvas.as_ref(), &mut rig.app, &mut rig.headless);
    canvas.wait();
    let shot = render_frame_on(canvas.as_ref(), &mut rig.app, &mut rig.headless);
    write(&shot, &std::path::Path::new(&dir).join("transport")).expect("written");
}
