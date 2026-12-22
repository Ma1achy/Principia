//! Playback's transport over the real march (`engine::frame::transport`). [`Player`] is the frame loop at its smallest:
//! the state store, the threaded CPU march, the quad cache and one [`Playback`] step a frame, the figure "at the
//! playhead" once every quad of the view is held at the playhead's landing. Pass criteria, written before the runs:
//!
//! - **`playhead_per_landing`.** On horizons of 4 at `Δ_sync` = 1/8 and 0.1, from 0: each of 20 frames at one landing a
//!   frame moves the playhead by exactly one landing, `t = k·Δ_sync` to the bit and the figure's landing `k`; at 3
//!   landings a frame, by three; at a quarter, one landing every fourth frame. From `t = 1.3`, between landings, the
//!   first frame lands on a whole landing. The last frame before the horizon stops at `T`. Playing the root 4 × 4 quad
//!   through landings 1 to 16, every landing's figure is drawn, each job goes on one landing from the last, and the one
//!   kept march holds the same bytes at landing 16 as at landing 1: the march keeps no history. Control: a playhead
//!   that advances by half of `Δ_sync` a frame.
//! - **`transport_semantics`.** From `t = 0` on a horizon of 1, eight landings: over 30 frames with the loop on, the
//!   figure's landings are 0 to 7, the horizon, then 0 again; the sim key's text and the undo depth are those of the
//!   start, and every playhead line of the log is marked "no history". Changing the speed, the loop and play / pause
//!   then removes and changes no cache entry. With the loop off the playhead stands at `T`. Control: the loop off,
//!   which shows no landing after the horizon.
//! - **`pause_catch_up_promotes`.** Playing two of the four level 1 quads to landing 5, paused, and the view moved to
//!   the other two: the playhead stays at landing 5 on every frame, and both new quads arrive with the records a march
//!   from 0 stores at landing 5. Control: the transport not paused, whose playhead moves on.
//! - **`restart_redecodes`.** Played to landing 6 and restarted: the playhead is at 0 and the figure's records are,
//!   byte for byte, a fresh decode's at landing 0. Control: the records drawn before the restart.
//! - **`latched_outcomes`.** Of the states a record holds short of the horizon, collision and the two failures are latched
//!   whatever the stop option, an escape under it alone, and running and bounded never. Control: an escape read as
//!   final with the option off.
//! - **`loop_restarts_on_latch`.** A 4 × 4 quad whose every sample ends before the horizon of 2 under the stop option:
//!   the figure's last landing before the loop's return to 0 is the first at which every sample has latched, found from
//!   the horizon's records alone (the first landing past each sample's `t_end`), and short of the horizon.
//!   Control: a figure that never reports the latch, which plays past it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::contract::store::StateStore;
use engine::field::{default_grid, Cancel, Cpu, FieldBackend, Record, Stored};
use engine::field_service::Body;
use engine::first_slice::Quad as SliceQuad;
use engine::frame::transport::{advance, latched, Figure, Playback, Settings, Step};
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{JobId, MarchCount, QuadSource, Request};
use engine::quadtree::{playhead_landing, Quad, QuadAddress};
use kernel::chart::Latent;
use kernel::payload::{
    set_state, tm_t_end_step, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE,
    STATE_RUNNING, STATE_SIM_FAILED,
};
use validation::negative_control;

const N: usize = 4;

/// The sim key of the start plane, `z₀ = 0` and the first two latent axes, seen through `window`.
fn key(horizon: Horizon, window: Window) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window,
        size: [1, 1],
    };
    SimConfig {
        horizon,
        ..quad.sim_key()
    }
}

fn render(t: f64) -> RenderState {
    RenderState {
        stain_graph: engine::stain::StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

fn bytes(s: &Stored) -> Vec<u8> {
    let b = s.bytes();
    [b.simstate, b.word, b.ic].concat()
}

/// The frame loop at its smallest ([the module](self)).
struct Player {
    store: StateStore,
    source: Threaded,
    cache: QuadCache,
    playback: Playback,
    settings: Settings,
    playing: bool,
    /// The quads the view shows.
    view: Vec<QuadAddress>,
    flight: Vec<(JobId, QuadKey)>,
    /// The landings the figure was drawn at, each once a move of the playhead.
    drawn: Vec<Option<u32>>,
    /// What the source marched for each landing drawn.
    marched: Vec<MarchCount>,
    /// Never reports the latch: a control's.
    blind: bool,
}

impl Player {
    fn new(sim: SimConfig, view: Vec<QuadAddress>, looping: bool) -> Self {
        Self {
            store: StateStore::new(sim, render(0.0)),
            source: Threaded::with_workers(Arc::new(Cpu), 1),
            cache: QuadCache::default(),
            playback: Playback::default(),
            settings: Settings {
                speed: 1.0,
                looping,
            },
            playing: true,
            view,
            flight: Vec::new(),
            drawn: Vec::new(),
            marched: Vec::new(),
            blind: false,
        }
    }

    fn landing(&self) -> Option<u32> {
        playhead_landing(self.store.sim(), self.store.render().playhead.t)
    }

    fn quad(&self, address: QuadAddress) -> (Quad, QuadKey) {
        let quad = Quad { address, n: N };
        let key = QuadKey::from(self.store.sim(), &quad, Source::cpu()).at_landing(self.landing());
        (quad, key)
    }

    /// The records of the view's quads at the playhead's landing, once all are held.
    fn figure(&self) -> Option<Vec<&Stored>> {
        self.view
            .iter()
            .map(|&a| match self.cache.peek(&self.quad(a).1)? {
                Body::Stored(s) => Some(s),
                Body::Outcomes { .. } => None,
            })
            .collect()
    }

    /// One frame: the finished quads taken in, the playhead stepped, the view's missing quads asked for.
    fn frame(&mut self) {
        for d in self.source.poll(usize::MAX) {
            let at = self.flight.iter().position(|(job, _)| *job == d.job);
            let (_, key) = self.flight.remove(at.expect("a job in flight"));
            self.cache.insert(key, d.result.expect("the job's body"));
        }
        let stop = self.store.sim().escape.stop_on_escape;
        let figure = self.figure().map(|quads| {
            quads
                .iter()
                .all(|s| s.records.iter().all(|r| latched(r, stop)))
        });
        let landing = self.landing();
        if figure.is_some() && self.drawn.last() != Some(&landing) {
            self.drawn.push(landing);
            self.marched.push(self.source.marched());
        }
        if self.playing {
            let figure = Figure {
                at_playhead: figure.is_some(),
                latched: figure == Some(true) && !self.blind,
            };
            let (horizon, t) = (&self.store.sim().horizon, self.store.render().playhead.t);
            match self.playback.frame(horizon, t, self.settings, figure) {
                Step::Hold => {}
                Step::To(t) => self.playhead(t, true),
                Step::Restart => self.playhead(0.0, true),
            }
        }
        for address in self.view.clone() {
            let (quad, key) = self.quad(address);
            if self.cache.contains(&key) || self.flight.iter().any(|(_, k)| *k == key) {
                continue;
            }
            let job = self.source.submit(&Request {
                quad,
                sim: quad.sim(self.store.sim()),
                key: key.clone(),
                checker: None,
            });
            self.flight.push((job, key));
        }
    }

    fn playhead(&mut self, t: f64, no_history: bool) {
        self.store.set_field(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history,
        });
    }

    /// Frames until `done`, at most 120 s.
    fn until(&mut self, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(120);
        while !done(self) {
            assert!(
                Instant::now() < end,
                "never done: drawn {:?}, the playhead at {}",
                self.drawn,
                self.store.render().playhead.t
            );
            self.frame();
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn cached(&self) -> Vec<QuadKey> {
        self.cache.keys().cloned().collect()
    }
}

/// The records a march from 0 stores for the quad at `address` at `landing`.
fn from_zero(sim: &SimConfig, address: QuadAddress, landing: u32) -> Vec<u8> {
    let sim = Quad { address, n: N }.sim(sim);
    let stored = Cpu
        .stored_at(&sim, [N; 2], 0, Some(landing), &Cancel::new())
        .expect("the quad's march")
        .expect("a march nothing cancelled");
    bytes(&stored)
}

// --- the playhead's step ------------------------------------------------------------------------------------------

const DRAWN: Figure = Figure {
    at_playhead: true,
    latched: false,
};

/// `step(playback, horizon, t, speed)` is one frame's new playhead.
fn check_per_landing(step: &dyn Fn(&mut Playback, &Horizon, f64, f64) -> f64) {
    for delta_sync in [0.125, 0.1] {
        let horizon = Horizon { t: 4.0, delta_sync };
        let sim = key(horizon.clone(), Window::SQUARE);
        for (speed, landings) in [(1.0, 1), (3.0, 3)] {
            let (mut playback, mut t) = (Playback::default(), 0.0);
            for k in 1..=20u32 {
                t = step(&mut playback, &horizon, t, speed);
                let want = (f64::from(k * landings) * delta_sync).min(horizon.t);
                assert_eq!(
                    t, want,
                    "frame {k} at {landings} landings a frame is not a whole landing on"
                );
                let landing = (want < horizon.t).then_some(k * landings);
                assert_eq!(playhead_landing(&sim, t), landing, "the figure at {t}");
            }
        }
        let (mut playback, mut t) = (Playback::default(), 0.0);
        for frame in 1..=20u32 {
            t = step(&mut playback, &horizon, t, 0.25);
            assert_eq!(t, f64::from(frame / 4) * delta_sync, "a quarter a frame");
        }
        let t = step(&mut Playback::default(), &horizon, 1.3, 1.0);
        let k = (1.3 / delta_sync + 1e-9).floor() + 1.0;
        assert_eq!(t, k * delta_sync, "from between landings");
        let t = step(&mut Playback::default(), &horizon, 3.99, 8.0);
        assert_eq!(t, 4.0, "the horizon");
    }
}

fn stepped(playback: &mut Playback, horizon: &Horizon, t: f64, speed: f64) -> f64 {
    let settings = Settings {
        speed,
        looping: false,
    };
    match playback.frame(horizon, t, settings, DRAWN) {
        Step::Hold => t,
        Step::To(t) => t,
        Step::Restart => panic!("no loop"),
    }
}

#[test]
fn playhead_per_landing() {
    check_per_landing(&stepped);
    assert_eq!(advance(&Horizon::at(4.0), -1.0, 1), 0.125, "from before 0");
    let mut p = Player::new(
        key(Horizon::at(4.0), Window::SQUARE),
        vec![QuadAddress::root()],
        false,
    );
    p.until(|p| p.drawn.last() == Some(&Some(16)));
    let want: Vec<Option<u32>> = (0..=16).map(Some).collect();
    assert_eq!(p.drawn, want, "a landing was not drawn");
    for (k, m) in p.marched.iter().enumerate().skip(1) {
        assert_eq!(
            (m.landings, m.from_zero, m.kept),
            (1, 0, 1),
            "landing {k} is not one landing on from the last: {m:?}"
        );
    }
    let held = |k: usize| p.marched[k].kept_bytes;
    println!("the kept march: {} bytes at 1, {} at 16", held(1), held(16));
    assert_eq!(held(16), held(1), "the march grew with the landings");
}

negative_control!(
    playhead_per_landing,
    "a playhead that advances by half of Δ_sync a frame",
    expected = "is not a whole landing on",
    check_per_landing(&|_, h, t, speed| (t + 0.5 * speed * h.delta_sync).min(h.t))
);

// --- the transport's semantics ------------------------------------------------------------------------------------

fn check_semantics(looping: bool) {
    let sim = key(Horizon::at(1.0), Window::SQUARE);
    let mut p = Player::new(sim.clone(), vec![QuadAddress::root()], true);
    p.settings.looping = looping;
    let text = |s: &SimConfig| engine::contract::canonical::to_string(s).expect("the key's text");
    let (start, depth) = (text(&sim), p.store.snapshot().history.undo_depth);
    let mut want: Vec<Option<u32>> = (0..8).map(Some).collect();
    want.push(None);
    p.until(|p| p.drawn.len() == want.len());
    for _ in 0..30 {
        p.frame();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(p.drawn[..want.len()], want[..], "the landings drawn");
    assert_eq!(
        p.drawn.get(want.len()),
        Some(&Some(0)),
        "after the horizon the loop did not start again from 0"
    );
    let snapshot = p.store.snapshot();
    assert_eq!(text(&snapshot.sim), start, "playback moved the sim key");
    assert_eq!(snapshot.history.undo_depth, depth, "playback entered undo");
    let lines: Vec<&str> = snapshot
        .log
        .iter()
        .map(|e| e.message.as_str())
        .filter(|m| m.starts_with("SetField Playhead"))
        .collect();
    assert!(lines.len() >= want.len(), "{lines:?}");
    assert!(
        lines.iter().all(|m| m.ends_with("(no history)")),
        "{lines:?}"
    );
    // The transport's own fields: paused, whatever its speed and loop, no entry comes, goes or moves.
    p.playing = false;
    p.until(|p| p.flight.is_empty() && p.figure().is_some());
    let (held, t) = (p.cached(), p.store.render().playhead.t);
    for (speed, looping) in [(8.0, false), (0.125, true), (1.0, false)] {
        p.settings = Settings { speed, looping };
        p.frame();
        assert_eq!(p.cached(), held, "the transport changed the cache");
        assert!(p.flight.is_empty(), "the transport asked for a march");
    }
    assert_eq!(p.store.render().playhead.t, t, "paused, the playhead moved");
}

#[test]
fn transport_semantics() {
    check_semantics(true);
    // With the loop off play stands at the horizon.
    let stands = Playback::default().frame(
        &Horizon::at(1.0),
        1.0,
        Settings {
            speed: 1.0,
            looping: false,
        },
        DRAWN,
    );
    assert_eq!(stands, Step::Hold);
}

negative_control!(
    transport_semantics,
    "the loop off",
    expected = "the loop did not start again from 0",
    check_semantics(false)
);

// --- pause ---------------------------------------------------------------------------------------------------------

fn check_pause(paused: bool) {
    let sim = key(Horizon::at(4.0), Window::SQUARE);
    let children = QuadAddress::root().children().expect("the level 1 quads");
    let mut p = Player::new(sim.clone(), children[..2].to_vec(), false);
    p.until(|p| p.drawn.last() == Some(&Some(4)));
    p.until(|p| p.landing() == Some(5));
    p.playing = !paused;
    p.view = children[2..].to_vec();
    assert!(p.figure().is_none(), "the new quads are already held");
    let end = Instant::now() + Duration::from_secs(120);
    let mut landed = 0;
    while landed < 5 && Instant::now() < end {
        p.frame();
        assert_eq!(p.landing(), Some(5), "the playhead moved while paused");
        landed += usize::from(p.figure().is_some());
        std::thread::sleep(Duration::from_millis(1));
    }
    let figure = p.figure().expect("the new quads never caught up");
    for (&address, stored) in p.view.iter().zip(figure) {
        assert!(
            bytes(stored) == from_zero(&sim, address, 5),
            "the quad at {address:?} is not the march's at landing 5"
        );
    }
}

#[test]
fn pause_catch_up_promotes() {
    check_pause(true);
}

negative_control!(
    pause_catch_up_promotes,
    "the transport not paused",
    expected = "the playhead moved while paused",
    check_pause(false)
);

// --- restart -------------------------------------------------------------------------------------------------------

fn check_restart(stale: bool) {
    let sim = key(Horizon::at(4.0), Window::SQUARE);
    let root = QuadAddress::root();
    let mut p = Player::new(sim.clone(), vec![root], false);
    p.until(|p| p.drawn.last() == Some(&Some(6)));
    p.playing = false;
    p.until(|p| p.figure().is_some());
    let before = bytes(p.figure().expect("the figure")[0]);
    // The view's quads at 0 were kept from the first frames: dropped, so the restart decodes them again.
    let zero = p.quad(root).1.at_landing(Some(0));
    assert!(p.cache.remove(&zero), "landing 0 was never held");
    p.playhead(0.0, false);
    p.until(|p| p.figure().is_some());
    assert_eq!(p.store.render().playhead.t, 0.0);
    let after = match stale {
        true => before,
        false => bytes(p.figure().expect("the figure")[0]),
    };
    assert!(
        after == from_zero(&sim, root, 0),
        "the restarted states are not a fresh decode's at t = 0"
    );
}

#[test]
fn restart_redecodes() {
    check_restart(false);
}

negative_control!(
    restart_redecodes,
    "the states drawn before the restart",
    expected = "are not a fresh decode's",
    check_restart(true)
);

// --- the latch -----------------------------------------------------------------------------------------------------

fn check_outcomes(latched: &dyn Fn(&Record, bool) -> bool) {
    let stored = Cpu
        .stored_at(
            &Quad {
                address: QuadAddress::root(),
                n: 1,
            }
            .sim(&key(Horizon::at(1.0), Window::SQUARE)),
            [1; 2],
            0,
            Some(1),
            &Cancel::new(),
        )
        .expect("one sample's march")
        .expect("a march nothing cancelled");
    for (state, without, with) in [
        (STATE_RUNNING, false, false),
        (STATE_BOUNDED, false, false),
        (STATE_ESCAPE, false, true),
        (STATE_COLLISION, true, true),
        (STATE_SIM_FAILED, true, true),
        (STATE_DECODE_FAILED, true, true),
    ] {
        let mut record = stored.records[0];
        record.sim.packed_a = set_state(record.sim.packed_a, state);
        assert_eq!(
            [latched(&record, false), latched(&record, true)],
            [without, with],
            "state {state}, the stop option off and on"
        );
    }
}

#[test]
fn latched_outcomes() {
    check_outcomes(&latched);
}

negative_control!(
    latched_outcomes,
    "an escape read as final with the stop option off",
    expected = "state 0, the stop option off and on",
    check_outcomes(&|r, _| latched(r, true))
);

// --- the loop on the latch ----------------------------------------------------------------------------------------

/// The quad `path` down from the root, a child's index a level.
fn down(path: &[usize]) -> QuadAddress {
    path.iter().fold(QuadAddress::root(), |a, &i| {
        a.children().expect("a level below")[i]
    })
}

/// The first quad of level 3 ends whole within a time of 1 under the stop option.
fn check_latch(blind: bool) {
    let mut sim = key(Horizon::at(2.0), Window::SQUARE);
    sim.escape.stop_on_escape = true;
    let address = down(&[0, 0, 0]);
    let stored = Cpu
        .stored_at(
            &Quad { address, n: N }.sim(&sim),
            [N; 2],
            0,
            None,
            &Cancel::new(),
        )
        .expect("the quad's march")
        .expect("a march nothing cancelled");
    let last = stored
        .records
        .iter()
        .map(|r| tm_t_end_step(r.sim.times))
        .max()
        .expect("sixteen samples");
    let (grid, top) = (default_grid(16), 16);
    let first = (0..=top)
        .find(|&k| grid.tick_of(k) >= last)
        .expect("a landing past the last sample's end");
    println!("the last sample ends at step {last}: latched whole from landing {first} of {top}");
    assert!(1 < first && first < top, "the quad does not end early");
    let mut p = Player::new(sim, vec![address], true);
    p.blind = blind;
    p.until(|p| p.drawn.iter().skip(1).any(|l| *l == Some(0)) || p.drawn.last() == Some(&None));
    let end = p.drawn.iter().skip(1).position(|l| *l == Some(0));
    let end = end.map_or(p.drawn.len(), |i| i + 1);
    let want: Vec<Option<u32>> = (0..=first).map(Some).collect();
    assert_eq!(p.drawn[..end], want[..], "the loop's landings");
}

#[test]
fn loop_restarts_on_latch() {
    check_latch(false);
}

negative_control!(
    loop_restarts_on_latch,
    "a figure that never reports the latch",
    expected = "the loop's landings",
    check_latch(true)
);
