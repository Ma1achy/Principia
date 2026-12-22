//! `mock_time` (REQ-GUI-173; render_gui_spec §G2, §G3; R-404, R-409 G1–G6): Time plays through no-history `SetField`s
//! on the playhead, whole landings at the transport's landings per frame, and stops at the horizon `T`, or with the loop
//! on starts again from 0; restart puts it at 0; its step buttons move by one `TimeStep`,
//! each an undoable `SetField`; a scrub is live, its edit sent every frame the time moves, the drag one entry and one
//! console line (R-458 F2); Space plays in Time, in either mode;
//! in interaction mode on the scrubber, ← → step the time by `TimeStep`, on speed by `Bounded`. Each check also runs on
//! an input it must reject (R-176, through `rejects`).

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::sim_config::Horizon;
use engine::contract::view_ui::{KeyMode, Transport};
use engine::frame::transport::Figure;

use super::support::{focus, headless, keys_on, mock_app, playhead, press, rejects};
use crate::app::App;
use crate::clock::{Clock, Playing, TimeSource};
use crate::explore::time::{
    self, moved, speed_after, time_step, toggle_play, BACK, LOOP, PLAY, RESTART, SCRUBBER, SPEED,
    SPEED_DEFAULT, SPEED_RANGE, STEP, TIME,
};
use crate::headless::Headless;
use crate::mock::clock::MockClock;
use crate::mock::{MockEngine, MOCK_T_MAX};
use crate::side::{EngineSide, MockSide};

const NONE: Modifiers = Modifiers::NONE;

/// The app after one frame.
fn app() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

/// Runs `n` empty frames.
fn frames(h: &mut Headless, app: &mut App<MockSide>, n: usize) {
    for _ in 0..n {
        let _ = h.frame(app, Vec::new());
    }
}

/// The state after one more frame, which reads a snapshot (frames are further apart than the app's read interval): the
/// playhead and the undo depth.
fn now(h: &mut Headless, app: &mut App<MockSide>) -> (f64, u32) {
    let _ = h.frame(app, Vec::new());
    let s = app.snapshot();
    (s.render.playhead.t, s.history.undo_depth)
}

/// The playhead's `SetField` lines in the console from row `from`.
fn playhead_lines(app: &App<MockSide>, from: usize) -> Vec<String> {
    app.console()[from..]
        .iter()
        .map(|e| e.message.clone())
        .filter(|m| m.starts_with("SetField Playhead"))
        .collect()
}

/// Clicks Time's button `id` where it was last drawn.
fn press_button(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
    let rect = app.keyboard.place_of(id).expect("the button drawn").rect;
    for events in crate::capture::click(rect.center()) {
        let _ = h.frame(app, events);
    }
}

/// Sets the focus to `path` in `mode`.
fn focus_on(app: &mut App<MockSide>, path: &[&str], mode: KeyMode) {
    app.view.focus.path = path.iter().map(|s| (*s).to_owned()).collect();
    app.view.focus.mode = mode;
}

// --- Play: the clock's no-history edits, at the speed, up to T -------------------------------------------------------

/// Asserts the playhead's log `lines` are all no-history moves, and at least `min` of them.
fn check_no_history(lines: &[String], min: usize) {
    assert!(
        lines.len() >= min,
        "{} playhead edits: {lines:?}",
        lines.len()
    );
    for line in lines {
        assert!(line.ends_with("(no history)"), "{line}");
    }
}

#[test]
fn mock_time_play_advances_through_no_history_setfields() {
    let (mut app, mut h) = app();
    let from = app.console().len();
    press_button(&mut h, &mut app, PLAY);
    assert!(app.view.transport.playing, "▶ plays");
    frames(&mut h, &mut app, 30);
    let (t, depth) = now(&mut h, &mut app);
    assert!(
        (25.0..=35.0).contains(&(t / DELTA)),
        "about a landing a frame at speed 1: {t}"
    );
    assert_eq!((t / DELTA).fract(), 0.0, "between landings: {t}");
    assert_eq!(depth, 0, "playing enters nothing in the history");
    let lines = playhead_lines(&app, from);
    check_no_history(&lines, 20);
    rejects("a playhead edit with history", || {
        check_no_history(&["SetField Playhead.t 0 → 0.5".to_owned()], 1)
    });
    // ⏸ pauses: the playhead stays.
    press_button(&mut h, &mut app, PLAY);
    assert!(!app.view.transport.playing);
    let (paused, _) = now(&mut h, &mut app);
    frames(&mut h, &mut app, 10);
    assert_eq!(
        now(&mut h, &mut app).0,
        paused,
        "paused, the playhead stays"
    );
}

/// The default grid's landing.
const DELTA: f64 = 0.125;

/// A transport playing at `speed`.
fn transport(speed: f64, looping: bool) -> Transport {
    Transport {
        playing: true,
        speed,
        looping,
    }
}

/// Every playhead the clock writes under `transport`, from `t`, over `ticks` ticks of a running mock clock, the figure
/// always at the playhead.
fn written(transport: Transport, t: f64, t_max: f64, ticks: usize) -> Vec<f64> {
    let mut clock = Clock::new();
    let mut source = MockClock::running();
    let mut at = t;
    let mut out = Vec::new();
    for _ in 0..=ticks {
        let playing = Playing {
            transport,
            t: at,
            horizon: Horizon::at(t_max),
            figure: Figure {
                at_playhead: true,
                latched: false,
            },
        };
        if let Some(SetField {
            edit: Edit::Render(RenderField::Playhead(p)),
            no_history,
        }) = clock.frame(&mut source, &playing)
        {
            assert!(no_history);
            at = p.t;
            out.push(p.t);
        }
    }
    out
}

/// The clock's last playhead at `speed`, not looping.
fn played(speed: f64, t: f64, t_max: f64, ticks: usize) -> Option<f64> {
    written(transport(speed, false), t, t_max, ticks)
        .last()
        .copied()
}

#[test]
fn mock_time_speed_scales_play_and_stays_in_its_range() {
    let one = played(1.0, 0.0, MOCK_T_MAX, 60).unwrap();
    let two = played(2.0, 0.0, MOCK_T_MAX, 60).unwrap();
    assert_eq!(one, 60.0 * DELTA, "a landing a tick");
    assert_eq!(two, 120.0 * DELTA, "two landings a tick");
    assert_eq!(
        played(0.125, 0.0, MOCK_T_MAX, 60),
        Some(7.0 * DELTA),
        "a landing every eighth tick"
    );
    rejects("a speed that does not scale", || assert_eq!(one, two));
    // The speed's steps: R-404's Bounded, 1/100 of its range, kept in it, at both ends.
    let (lo, hi) = SPEED_RANGE;
    let step = (hi - lo) / 100.0;
    assert!((speed_after(SPEED_DEFAULT, 0.01) - (SPEED_DEFAULT + step)).abs() < 1e-12);
    assert!((speed_after(SPEED_DEFAULT, -0.01) - (SPEED_DEFAULT - step)).abs() < 1e-12);
    assert_eq!(speed_after(hi, 0.01), hi);
    assert_eq!(speed_after(hi - step / 2.0, 0.01), hi);
    assert_eq!(speed_after(lo, -0.01), lo);
    assert_eq!(speed_after(lo + step / 2.0, -0.01), lo);
    assert_eq!(speed_after(hi, 0.0), hi);
    assert_eq!(speed_after(lo, 0.0), lo);
    rejects("a speed past its top", || {
        assert!(speed_after(hi, 0.01) > hi)
    });
    // The transport starts at the default speed.
    let (app, _) = app();
    assert_eq!(app.view.transport.speed, SPEED_DEFAULT);
}

#[test]
fn mock_time_play_stops_at_the_horizon() {
    // The clock: from just below T it writes T; from T, or past it, nothing.
    let below = MOCK_T_MAX - DELTA / 2.0;
    assert_eq!(played(1.0, below, MOCK_T_MAX, 1), Some(MOCK_T_MAX));
    assert_eq!(played(1.0, MOCK_T_MAX, MOCK_T_MAX, 5), None);
    assert_eq!(played(1.0, MOCK_T_MAX + 1.0, MOCK_T_MAX, 5), None);
    assert_eq!(
        played(1.0, MOCK_T_MAX - 1.0, MOCK_T_MAX, 120),
        Some(MOCK_T_MAX)
    );
    rejects("a clock that plays past T", || {
        assert_eq!(
            played(1.0, MOCK_T_MAX - 1.0, MOCK_T_MAX, 120),
            Some(MOCK_T_MAX + 1.0)
        )
    });
    // A paused clock writes nothing.
    let paused = Transport {
        playing: false,
        ..transport(1.0, false)
    };
    assert!(written(paused, 0.0, MOCK_T_MAX, 3).is_empty());
    // The app: playing from just below T, the playhead reaches T and the transport stops.
    let (mut app, mut h) = app();
    app.set_field(playhead(MOCK_T_MAX - 0.5, false));
    frames(&mut h, &mut app, 2);
    press_button(&mut h, &mut app, PLAY);
    frames(&mut h, &mut app, 30);
    assert_eq!(now(&mut h, &mut app).0, MOCK_T_MAX);
    assert!(!app.view.transport.playing, "at T the transport stops");
    // ▶ at T plays again from 0: one entry in the history.
    let depth = now(&mut h, &mut app).1;
    press_button(&mut h, &mut app, PLAY);
    let (t, after) = now(&mut h, &mut app);
    assert!(t < 1.0, "from the start: {t}");
    assert_eq!(after, depth + 1);
}

/// Play stops at the horizon however it came there. Pass criteria: the loop turned off with the playhead at `T`, and a
/// scrub to `T` while playing, each leave the transport paused there; the loop turned off just after it went back to 0
/// leaves it playing. Control: the loop left on at `T`.
#[test]
fn mock_time_play_does_not_stand_at_the_horizon() {
    let live = |app: &mut App<MockSide>| app.side().engine().snapshot().render.playhead.t;
    // Played with the loop on until the playhead is `at_end`, or is back from it.
    let looped = |at_end: bool| {
        let (mut app, mut h) = app();
        app.set_field(playhead(MOCK_T_MAX - 0.5, false));
        frames(&mut h, &mut app, 2);
        app.view.transport.looping = true;
        app.view.transport.playing = true;
        for _ in 0..200 {
            let t = live(&mut app);
            if if at_end { t >= MOCK_T_MAX } else { t < 1.0 } {
                return (app, h);
            }
            frames(&mut h, &mut app, 1);
        }
        panic!("the playhead never came there");
    };
    let check = |off: bool| {
        let (mut app, mut h) = looped(true);
        app.view.transport.looping = !off;
        frames(&mut h, &mut app, 3);
        assert!(!app.view.transport.playing, "play stands at the horizon");
        assert_eq!(live(&mut app), MOCK_T_MAX);
    };
    check(true);
    rejects("the loop left on", || check(false));

    let (mut app, mut h) = looped(false);
    app.view.transport.looping = false;
    frames(&mut h, &mut app, 3);
    assert!(app.view.transport.playing, "play stopped just after a loop");

    // The mock's frames are further apart than the app's snapshots, so the snapshot still at T is given to the clock.
    let (mut clock, mut source) = (Clock::new(), MockClock::running());
    let at_end = Playing {
        transport: transport(1.0, true),
        t: MOCK_T_MAX,
        horizon: Horizon::at(MOCK_T_MAX),
        figure: Figure {
            at_playhead: true,
            latched: false,
        },
    };
    assert_eq!(clock.playhead(MOCK_T_MAX), MOCK_T_MAX);
    while clock.frame(&mut source, &at_end).is_none() {}
    assert_eq!(clock.playhead(MOCK_T_MAX), 0.0, "the old snapshot is read");

    let (mut app, mut h) = self::app();
    app.view.transport.playing = true;
    app.set_field(playhead(MOCK_T_MAX, false));
    frames(&mut h, &mut app, 3);
    assert!(
        !app.view.transport.playing,
        "a scrub to the horizon plays on"
    );
}

#[test]
fn mock_time_toggle_play_restarts_only_at_the_horizon() {
    let (app, _) = app();
    let snapshot = app.snapshot().clone();
    let t_max = snapshot.sim.horizon.t;
    let paused = || Transport {
        playing: false,
        ..transport(1.0, false)
    };
    let toggled = |t: f64, transport: &mut Transport| {
        let mut s = snapshot.clone();
        s.render.playhead.t = t;
        let mut edits = Vec::new();
        toggle_play(&s, transport, &mut edits);
        edits
    };
    let mut stopped = paused();
    assert_eq!(toggled(t_max, &mut stopped), [time::playhead_edit(0.0)]);
    assert!(stopped.playing);
    let mut stopped = paused();
    assert_eq!(
        toggled(t_max + 1.0, &mut stopped),
        [time::playhead_edit(0.0)]
    );
    let mut just_short = paused();
    assert!(toggled(t_max - 1e-9, &mut just_short).is_empty());
    assert!(just_short.playing);
    // Playing, at T, it pauses and moves nothing.
    let mut playing = transport(1.0, false);
    assert!(toggled(t_max, &mut playing).is_empty());
    assert!(!playing.playing);
    rejects("a play from T that does not restart", || {
        let mut transport = paused();
        assert!(toggled(t_max, &mut transport).is_empty())
    });
}

#[test]
fn mock_time_loop_starts_again_at_the_horizon() {
    // The clock: T is shown, then 0, then the first landing.
    let looped = |looping| written(transport(1.0, looping), MOCK_T_MAX - DELTA, MOCK_T_MAX, 3);
    let want = [MOCK_T_MAX, 0.0, DELTA];
    assert_eq!(looped(true), want);
    rejects("the loop off", || assert_eq!(looped(false), want));
    // The app: the loop button toggles, the loop enters no history and play goes on past T.
    let (mut app, mut h) = app();
    app.set_field(playhead(MOCK_T_MAX - 0.5, false));
    frames(&mut h, &mut app, 2);
    let depth = now(&mut h, &mut app).1;
    press_button(&mut h, &mut app, LOOP);
    assert!(app.view.transport.looping);
    press_button(&mut h, &mut app, PLAY);
    frames(&mut h, &mut app, 30);
    let (t, after) = now(&mut h, &mut app);
    assert!(app.view.transport.playing, "the loop plays on past T");
    assert!(t < MOCK_T_MAX / 2.0, "from the start again: {t}");
    assert_eq!(after, depth, "the loop enters nothing in the history");
    press_button(&mut h, &mut app, LOOP);
    assert!(!app.view.transport.looping);
}

#[test]
fn mock_time_restart_puts_the_playhead_at_zero() {
    for playing in [false, true] {
        let (mut app, mut h) = app();
        app.set_field(playhead(20.0, false));
        app.view.transport.playing = playing;
        frames(&mut h, &mut app, 2);
        let (t, depth) = now(&mut h, &mut app);
        assert!(t >= 20.0);
        rejects("a playhead that has not restarted", || assert!(t < 1.0));
        press_button(&mut h, &mut app, RESTART);
        let (t, after) = now(&mut h, &mut app);
        if playing {
            assert!(t < 1.0, "playing on from 0: {t}");
        } else {
            assert_eq!(t, 0.0);
        }
        assert_eq!(app.view.transport.playing, playing, "play and pause stand");
        assert_eq!(after, depth + 1, "one entry, as a step's");
    }
}

// --- Step and back: one TimeStep, each an undoable SetField ------------------------------------------------------------

#[test]
fn mock_time_step_is_one_time_step() {
    assert_eq!(time_step(MOCK_T_MAX), MOCK_T_MAX / 100.0);
    assert_eq!(moved(10.0, 0.5, 50.0), 10.5);
    assert_eq!(moved(49.8, 0.5, 50.0), 50.0);
    assert_eq!(moved(50.0, 0.0, 50.0), 50.0);
    assert_eq!(moved(0.2, -0.5, 50.0), 0.0);
    assert_eq!(moved(0.0, 0.0, 50.0), 0.0);
    rejects("a step past T", || assert!(moved(49.8, 0.5, 50.0) > 50.0));
    let (mut app, mut h) = app();
    let from = app.console().len();
    press_button(&mut h, &mut app, STEP);
    let (t, depth) = now(&mut h, &mut app);
    assert_eq!(t, time_step(MOCK_T_MAX));
    assert_eq!(depth, 1, "one undoable SetField");
    let lines = playhead_lines(&app, from);
    assert_eq!(lines.len(), 1, "{lines:?}");
    rejects("a step that left no entry", || assert_eq!(depth, 0));
    press_button(&mut h, &mut app, BACK);
    let (t, depth) = now(&mut h, &mut app);
    assert_eq!((t, depth), (0.0, 2));
    // Back at 0 stays at 0, still one entry.
    press_button(&mut h, &mut app, BACK);
    assert_eq!(now(&mut h, &mut app), (0.0, 3));
    // Undo takes the steps back.
    app.undo();
    app.undo();
    assert_eq!(now(&mut h, &mut app).0, time_step(MOCK_T_MAX));
}

#[test]
fn mock_time_enter_on_a_button_is_its_click() {
    for (id, want) in [(STEP, time_step(MOCK_T_MAX)), (BACK, 0.0)] {
        let (mut app, mut h) = app();
        app.set_field(playhead(0.0, false));
        frames(&mut h, &mut app, 2);
        focus_on(&mut app, &[TIME, id], KeyMode::Navigation);
        keys_on(&mut h, &mut app);
        press(&mut h, &mut app, Key::Enter, NONE);
        assert_eq!(now(&mut h, &mut app).0, want, "{id}");
        assert_eq!(
            app.view.focus.mode,
            KeyMode::Navigation,
            "a button starts no interaction"
        );
    }
    let (mut app, mut h) = app();
    focus_on(&mut app, &[TIME, PLAY], KeyMode::Navigation);
    keys_on(&mut h, &mut app);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert!(app.view.transport.playing, "Enter on ▶ plays");
    rejects("an Enter on ▶ that does nothing", || {
        assert!(!app.view.transport.playing)
    });
}

// --- The scrub: live, one entry and one line -------------------------------------------------------------------------

/// Drags the scrubber from fraction `from` of its rail to each of `to`, then releases: the frames' events.
fn drag(app: &App<MockSide>, from: f32, to: &[f32]) -> Vec<Vec<Event>> {
    let rail = app
        .keyboard
        .place_of(SCRUBBER)
        .expect("the scrubber drawn")
        .rect;
    let at = |f: f32| {
        egui::pos2(
            rail.left() + 8.0 + (rail.width() - 16.0) * f,
            rail.center().y,
        )
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    let mut frames = vec![
        vec![Event::PointerMoved(at(from))],
        vec![button(at(from), true)],
    ];
    for f in to {
        frames.push(vec![Event::PointerMoved(at(*f))]);
    }
    let end = at(*to.last().unwrap_or(&from));
    frames.push(vec![button(end, false)]);
    frames.push(Vec::new());
    frames
}

#[test]
fn mock_time_scrub_is_live_and_one_entry() {
    let (mut app, mut h) = app();
    let from = app.console().len();
    let to = [0.3, 0.5, 0.7];
    let events = drag(&app, 0.1, &to);
    let n = events.len();
    let mut during = Vec::new();
    for (i, e) in events.into_iter().enumerate() {
        let _ = h.frame(&mut app, e);
        if (2..n - 2).contains(&i) {
            let s = app.snapshot();
            during.push((s.history.undo_depth, s.render.playhead.t));
        }
    }
    // While dragged, the playhead follows the pointer every frame, the whole drag one entry (R-458 F2).
    assert_eq!(during.len(), to.len(), "{during:?}");
    for ((depth, t), f) in during.iter().zip(to) {
        assert_eq!(*depth, 1, "one entry while dragged: {during:?}");
        assert!(
            (t - f64::from(f) * MOCK_T_MAX).abs() < 0.05 * MOCK_T_MAX,
            "the playhead at {f} of the rail: {during:?}"
        );
    }
    rejects("a scrub applied only on release", || {
        assert!(during.iter().all(|(depth, _)| *depth == 0))
    });
    let (t, depth) = now(&mut h, &mut app);
    assert_eq!(depth, 1, "one entry for the scrub");
    assert_eq!(
        playhead_lines(&app, from).len(),
        1,
        "one line for the scrub"
    );
    assert!(
        (t - 0.7 * MOCK_T_MAX).abs() < 0.05 * MOCK_T_MAX,
        "the release's time: {t}"
    );
    rejects("a scrub of three entries", || assert_eq!(depth, 3));
    // One undo restores the time before the scrub.
    app.undo();
    let (t, depth) = now(&mut h, &mut app);
    assert_eq!((t, depth), (0.0, 0), "one undo of the scrub");
    // A click on the rail, no drag: one SetField too.
    for e in drag(&app, 0.2, &[]) {
        let _ = h.frame(&mut app, e);
    }
    let (t, depth) = now(&mut h, &mut app);
    assert_eq!(depth, 1);
    assert!((t - 0.2 * MOCK_T_MAX).abs() < 0.05 * MOCK_T_MAX, "{t}");
}

// --- The keys: Space plays in Time; the arrows on the scrubber and on speed in interaction mode ------------------------

#[test]
fn mock_time_space_plays_in_time_in_either_mode() {
    for (path, mode) in [
        (&[TIME][..], KeyMode::Navigation),
        (&[TIME, SCRUBBER][..], KeyMode::Navigation),
        (&[TIME, SCRUBBER][..], KeyMode::Interaction),
    ] {
        let (mut app, mut h) = app();
        focus_on(&mut app, path, mode);
        press(&mut h, &mut app, Key::Space, NONE);
        assert!(
            app.view.transport.playing,
            "Space plays at {path:?} in {mode:?}"
        );
        press(&mut h, &mut app, Key::Space, NONE);
        assert!(!app.view.transport.playing, "Space again pauses");
    }
    // Outside Time, Space plays nothing.
    let (mut app, mut h) = app();
    focus_on(&mut app, &[crate::explore::COMPASS], KeyMode::Navigation);
    press(&mut h, &mut app, Key::Space, NONE);
    let playing = app.view.transport.playing;
    assert!(!playing);
    rejects("Space in the Compass playing", || assert!(playing));
}

/// The playhead and speed after `keys` on Time's `element`, after Enter starts interaction mode.
fn after_keys(element: &str, keys: &[(Key, Modifiers)]) -> (f64, f64, u32) {
    let (mut app, mut h) = app();
    focus_on(&mut app, &[TIME, element], KeyMode::Navigation);
    keys_on(&mut h, &mut app);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(
        app.view.focus.mode,
        KeyMode::Interaction,
        "Enter on {element}"
    );
    for (key, modifiers) in keys {
        press(&mut h, &mut app, *key, *modifiers);
    }
    let (t, depth) = now(&mut h, &mut app);
    (t, app.view.transport.speed, depth)
}

#[test]
fn mock_time_arrows_step_the_scrubber_in_interaction_mode() {
    let step = time_step(MOCK_T_MAX);
    let right = (Key::ArrowRight, NONE);
    let left = (Key::ArrowLeft, NONE);
    let (t, _, depth) = after_keys(SCRUBBER, &[right, right]);
    assert!((t - 2.0 * step).abs() < 1e-9, "→ → is two steps: {t}");
    assert_eq!(depth, 2, "each step an undoable SetField");
    let (t, _, _) = after_keys(SCRUBBER, &[right, right, left]);
    assert!((t - step).abs() < 1e-9, "{t}");
    let (t, _, _) = after_keys(SCRUBBER, &[(Key::ArrowRight, Modifiers::SHIFT)]);
    assert!((t - 10.0 * step).abs() < 1e-9, "Shift is ×10: {t}");
    let (t, _, _) = after_keys(SCRUBBER, &[left]);
    assert_eq!(t, 0.0, "← at 0 stays at 0");
    rejects("a step of a whole unit of t", || {
        let (t, _, _) = after_keys(SCRUBBER, &[right]);
        assert!((t - 1.0).abs() < 1e-9)
    });
    // On speed, the arrows move the speed by Bounded and leave the playhead.
    let (lo, hi) = SPEED_RANGE;
    let (t, speed, depth) = after_keys(SPEED, &[right]);
    assert!(
        (speed - (SPEED_DEFAULT + (hi - lo) / 100.0)).abs() < 1e-12,
        "{speed}"
    );
    assert_eq!(
        (t, depth),
        (0.0, 0),
        "the speed is the transport's, no SetField"
    );
    // In navigation mode the arrows move between Time's elements, not the time.
    let (mut app, mut h) = app();
    focus_on(&mut app, &[TIME, SPEED], KeyMode::Navigation);
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), [TIME, SCRUBBER]);
    assert_eq!(now(&mut h, &mut app).0, 0.0);
}

#[test]
fn mock_time_scopes_in_order_and_their_kinds() {
    let (app, _) = app();
    let tree = app.keyboard.tree(engine::contract::view_ui::Mode::Explore);
    assert_eq!(
        tree.children(Some(TIME)),
        [RESTART, BACK, PLAY, STEP, LOOP, SPEED, SCRUBBER]
    );
    use crate::keyboard::scopes::{Arrows, StepKind};
    assert_eq!(
        tree.get(SCRUBBER).map(|s| s.arrows),
        Some(Arrows::Adjust(StepKind::TimeStep))
    );
    assert_eq!(
        tree.get(SPEED).map(|s| s.arrows),
        Some(Arrows::Adjust(StepKind::Bounded))
    );
    for id in [RESTART, BACK, PLAY, STEP, LOOP] {
        assert!(tree.get(id).unwrap().activates, "{id}");
    }
    rejects("Time's elements in another order", || {
        assert_eq!(
            tree.children(Some(TIME)),
            [BACK, RESTART, PLAY, STEP, LOOP, SPEED, SCRUBBER]
        )
    });
}

#[test]
fn mock_time_readouts_and_ticks() {
    assert_eq!(time::readout(12.4), "t 12.40");
    assert_eq!(time::speed_readout(1.0), "1.00 /frame");
    // The playhead's boundary is the latest at or before it, in integers: 12.4 = 99·Δ + 0.025, and 12.5 is boundary 100.
    assert_eq!(time::boundary_readout(12.4, 0.125), "boundary 99 · Δ 0.125");
    assert_eq!(
        time::boundary_readout(12.5, 0.125),
        "boundary 100 · Δ 0.125"
    );
    assert_eq!(time::boundary_readout(-1.0, 0.125), "");
    rejects(
        "the nearest boundary, not the latest at or before the time",
        || {
            assert_eq!(
                time::boundary_readout(12.45, 0.125),
                "boundary 100 · Δ 0.125"
            )
        },
    );
    // On the key's own grid: at Δ_sync = 0.25, 12.4 is boundary 49.
    assert_eq!(time::boundary_readout(12.4, 0.25), "boundary 49 · Δ 0.25");
    rejects("the default grid read at another Δ_sync", || {
        assert_eq!(time::boundary_readout(12.4, 0.125), "boundary 49 · Δ 0.25")
    });
    // A grid that is not dyadic: 12.4 is landing 124 at Δ_sync = 0.1.
    assert_eq!(time::boundary_readout(12.4, 0.1), "boundary 124 · Δ 0.1");
    rejects("the default grid read at Δ_sync = 0.1", || {
        assert_eq!(time::boundary_readout(12.4, 0.125), "boundary 124 · Δ 0.1")
    });
    assert_eq!(time::number(50.0), "50");
    assert_eq!(time::number(12.5), "12.5");
    let ticks: Vec<String> = time::ticks(50.0).into_iter().map(|(_, s)| s).collect();
    assert_eq!(ticks, ["0", "10", "20", "30", "40", "50"]);
    rejects("ticks of another horizon", || {
        let t: Vec<String> = time::ticks(40.0).into_iter().map(|(_, s)| s).collect();
        assert_eq!(t, ["0", "10", "20", "30", "40", "50"])
    });
    // The mock's horizon is 01_main.png's 50. Running, its clock holds no seconds, so what turns reads the wall clock;
    // frozen, it holds them at its start.
    let mut engine = MockEngine::new();
    assert_eq!(engine.snapshot().sim.horizon.t, MOCK_T_MAX);
    let clock = engine.clock();
    for _ in 0..30 {
        clock.tick();
    }
    assert_eq!(clock.held_seconds(), None);
    rejects("a running clock's ticks as seconds", || {
        assert_eq!(clock.held_seconds(), Some(0.5))
    });
    let mut frozen = MockClock::frozen();
    for _ in 0..30 {
        frozen.tick();
    }
    assert_eq!(frozen.held_seconds(), Some(0.0));
}

/// A time source that holds no seconds, by the trait's default.
struct Fixed(f64);

impl TimeSource for Fixed {
    fn tick(&mut self) {}
    fn now(&self) -> f64 {
        self.0
    }
    fn rate_hz(&self) -> f64 {
        60.0
    }
}

#[test]
fn mock_time_a_source_holds_no_seconds_by_default() {
    assert_eq!(Fixed(2.5).held_seconds(), None);
    rejects("its now held as its seconds", || {
        assert_eq!(Fixed(2.5).held_seconds(), Some(2.5))
    });
}
