//! The keyboard on the real engine: synthetic keys on the app over `RealSide`, at the capture's view, its snapshot the
//! real state store's and its edits sent there. No field is marched but the one pinned sample. The pass criteria,
//! written before the first run (a "step" is `StepKind::base`'s, tolerances relative):
//!
//! - **Global keys.** Tab and Shift+Tab visit the eight big scopes in order, landing on each itself in navigation mode.
//!   On a Slice centre slider the arrows edit nothing until Enter, then move `z₀` by 1/100 of the slider's range, ×10
//!   with Shift, ×0.1 with Alt, within 10⁻⁹; Esc, and in a second run Enter, comes back to the same slider in
//!   navigation mode, and Esc again goes up. Ctrl+Z puts the view back bit for bit, in either mode, one entry a press.
//!   Controls: the slider in the other mode; Shift's step read as the base one; the view before the undo.
//! - **Focus shows as the ring and the breadcrumb alone**: two frames of the real app before and after a focus move, and
//!   before and after Enter on a slider, differ on no pixel off them, the contour lines at rest
//!   in each. Controls: the same frames with a slider moved, and with the lines not there.
//! - **In-scope keys.** The Figure's arrows pan by 1/20 of the view along `q₁` and `q₂` in interaction mode and nothing
//!   in navigation mode; + and − scale the basis by `2^∓0.25`, and Space keeps the pinned orbit, in either mode. The
//!   compass's arrows leave `z₀` bit for bit in Tilt and the basis bit for bit in Slice, a slice step 1/100 of the slice
//!   range; the Tilt and Slice buttons take Enter. Time's Space plays in either mode, and its scrubber steps in
//!   interaction mode only. No key edits anything from the Legend. Controls: the other mode, and the other button.
//! - **K with the pointer off the figure** locks at the view's centre while the focus is in the Figure, within 10⁻⁶, one
//!   entry; with the pointer over it, at the pointer. Control: the focus on another scope, where it locks nothing.
//! - **Held keys.** + and → held for a second of 20 ms frames, the system repeating every frame, act at the press, at
//!   the delay and at each interval after it, on those frames and no other, and a key pressed meanwhile ends it; K and
//!   Enter held the same way act once. So with the repeats marked and unmarked, as the window's events are. + let go
//!   after its Shift, so released as Equals, repeats no more and zooms at the next press. Control: one a frame, the
//!   system's rate.
//! - **A Mac browser's releases.** Its keys let go under Cmd come up only with Cmd, naming no physical key. Cmd+Shift+`=`
//!   released so zooms the interface once and never again in the second after; Cmd+Z three times on AZERTY, each
//!   released so, undoes three edits; three taps of Cmd+`=` with Cmd kept down zoom three times, and none after; a plain
//!   `+` released so repeats no more. Controls: the same `+` before its release, and one tap read as three.
//! - **F3 held** hides the layer and leaves it hidden. Control: F3 pressed twice.
//! - **The Trajectory views' keys.** On the real-space view the arrows pan it and + and − zoom it in interaction mode;
//!   in navigation mode no arrow or zoom key changes it. Control: the other mode.
//! - **`?` takes every key**: while its sheet is open no key changes the state, the history, the kept orbits, the
//!   transport or the focus. Control: the same keys with it closed.

use std::sync::Arc;

use eframe::egui::{Event, Key, Modifiers, Rect};
use engine::contract::sim_config::{Latent, Plane};
use engine::contract::view_ui::KeyMode;
use engine::field::Field;

use super::mock_keyboard::check_only_ring_and_breadcrumb;
use super::support::{focus, headless, press, rejects, settle_lines};
use crate::app::App;
use crate::capture::{final_shot, lock_point, Shot, FORMAT, PIXELS_PER_POINT};
use crate::explore::legend::LEGEND;
use crate::explore::manifold_view::{point, Touch, SLICE_CENTRE, SLIDERS, Z0_HALF_RANGE};
use crate::explore::time::{SCRUBBER, TIME};
use crate::explore::trajectory::{REAL_VIEW, TRAJECTORY};
use crate::explore::{COMPASS, COMPASS_SLICE, COMPASS_TILT, COMPASS_VIEW, FIGURE, MANIFOLD_VIEW};
use crate::headless::Headless;
use crate::keyboard::repeat::{DELAY_MS, INTERVAL_MS};
use crate::layout::Layout;
use crate::real::{capture_view, RealCanvas};
use crate::side::RealSide;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const NAV: KeyMode = KeyMode::Navigation;
const INTERACT: KeyMode = KeyMode::Interaction;
const ARROWS: [Key; 4] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
];

struct Rig {
    app: App<RealSide>,
    h: Headless,
}

/// The app at the capture's view with a horizon of 4, no canvas, so no quad is marched.
fn rig() -> Rig {
    let (mut sim, render) = capture_view();
    sim.horizon.t = 4.0;
    let mut rig = Rig {
        app: App::new(RealSide::new(sim, render), FORMAT),
        h: headless(),
    };
    rig.idle();
    rig
}

impl Rig {
    fn idle(&mut self) {
        let _ = self.h.frame(&mut self.app, Vec::new());
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        press(&mut self.h, &mut self.app, key, modifiers);
        self.idle();
    }

    /// The focus put on scope `id` in `mode` by keys alone: Tab to its big scope, Enter into each scope on the way and
    /// ↓ to the next one's place.
    fn go(&mut self, id: &str, mode: KeyMode) {
        let path = self.app.keyboard.tree(self.app.view.mode).path_to(id);
        self.app.view.focus.path.clear();
        self.app.view.focus.mode = NAV;
        for _ in 0..8 {
            self.key(Key::Tab, NONE);
            if focus(&self.app) == [path[0].as_str()] {
                break;
            }
        }
        for scope in &path[1..] {
            self.key(Key::Enter, NONE);
            for _ in 0..32 {
                if focus(&self.app).last() == Some(&scope.as_str()) {
                    break;
                }
                self.key(Key::ArrowDown, NONE);
            }
        }
        if mode == INTERACT {
            self.key(Key::Enter, NONE);
        }
        self.at(&path.iter().map(String::as_str).collect::<Vec<_>>(), mode);
    }

    fn at(&self, path: &[&str], mode: KeyMode) {
        assert_eq!(
            (focus(&self.app).as_slice(), self.app.view.focus.mode),
            (path, mode)
        );
    }

    fn plane(&self) -> Plane {
        self.app.snapshot().sim.plane.clone()
    }

    fn depth(&self) -> u32 {
        self.app.snapshot().history.undo_depth
    }

    fn layout(&self) -> Layout {
        Layout::new(self.h.screen(), PIXELS_PER_POINT)
    }
}

fn sub(a: &Latent, b: &Latent) -> Latent {
    std::array::from_fn(|i| a[i] - b[i])
}

fn norm(a: &Latent) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs(), "{a} is not {b}");
}

fn near_all(a: &Latent, b: &Latent, tol: f64) {
    assert!(norm(&sub(a, b)) <= tol, "{a:?} is not {b:?}");
}

fn basis(p: &Plane) -> (Latent, Latent) {
    (p.q1, p.q2)
}

fn event(key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers,
    }
}

// --- the global keys --------------------------------------------------------------------------------------------------

#[test]
fn real_keyboard_global_keys_tab_order() {
    let order = [
        "top_bar",
        MANIFOLD_VIEW,
        FIGURE,
        TRAJECTORY,
        COMPASS,
        TIME,
        LEGEND,
        "footer",
    ];
    let mut rig = rig();
    let depth = rig.depth();
    let mut landed = Vec::new();
    for _ in order {
        rig.key(Key::Tab, NONE);
        assert_eq!(rig.app.view.focus.mode, NAV);
        landed.push(focus(&rig.app).join("/"));
    }
    assert_eq!(landed, order);
    let mut back = Vec::new();
    for _ in 1..order.len() {
        rig.key(Key::Tab, SHIFT);
        back.push(focus(&rig.app).join("/"));
    }
    back.reverse();
    assert_eq!(back, order[..7]);
    assert_eq!(rig.depth(), depth, "moving the focus edits nothing");
    rejects("Tab landing on a scope's first element", || {
        assert_eq!(landed[1], format!("{MANIFOLD_VIEW}/chart"))
    });
}

#[test]
fn real_keyboard_global_keys_a_value_needs_enter_and_ctrl_z_undoes() {
    let slider = [MANIFOLD_VIEW, SLICE_CENTRE, SLIDERS[0]];
    let step = 0.01 * 2.0 * Z0_HALF_RANGE;
    let run = |mode: KeyMode, modifiers: Modifiers| {
        let mut rig = rig();
        rig.go(SLIDERS[0], mode);
        let (before, depth) = (rig.plane(), rig.depth());
        rig.key(Key::ArrowUp, modifiers);
        let moved = norm(&sub(&rig.plane().z0, &before.z0));
        (rig, before, depth, moved)
    };
    let (rig_nav, before, depth, still) = run(NAV, NONE);
    assert_eq!(rig_nav.plane(), before);
    assert_eq!((still, rig_nav.depth()), (0.0, depth));
    let (mut rig, before, depth, one) = run(INTERACT, NONE);
    near(one, step);
    rejects("the slider in navigation mode", || near(still, step));
    let (_, _, _, ten) = run(INTERACT, SHIFT);
    near(ten, 10.0 * step);
    near(run(INTERACT, ALT).3, 0.1 * step);
    rejects("Shift's step read as the base one", || near(ten, step));

    // Ctrl+Z, interacting and then navigating.
    let ctrl = Modifiers::CTRL;
    rig.at(&slider, INTERACT);
    let adjusted = rig.plane();
    assert_eq!(rig.depth(), depth + 1);
    rejects("the view before the undo", || assert_eq!(adjusted, before));
    rig.key(Key::Z, ctrl);
    assert_eq!((rig.plane(), rig.depth()), (before.clone(), depth));
    rig.at(&slider, INTERACT);
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::Escape, NONE);
    rig.at(&slider, NAV);
    rig.key(Key::Z, ctrl);
    assert_eq!((rig.plane(), rig.depth()), (before, depth));

    rig.key(Key::Enter, NONE);
    rig.at(&slider, INTERACT);
    rig.key(Key::Enter, NONE);
    rig.at(&slider, NAV);
    rig.key(Key::Enter, NONE);
    rig.key(Key::Tab, NONE);
    rig.at(&[FIGURE], NAV);
    rig.go(SLIDERS[0], NAV);
    rig.key(Key::Escape, NONE);
    rig.at(&slider[..2], NAV);
    rejects("an Esc that stays on the slider", || rig.at(&slider, NAV));
}

#[test]
fn real_keyboard_global_keys_focus_shows_as_the_ring_and_the_breadcrumb() {
    use Key::{ArrowDown, ArrowUp, Enter, Tab};
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let (sim, render) = capture_view();
    let mut side = RealSide::with_canvas(sim, render, canvas.clone());
    side.hold_clock();
    let mut rig = Rig {
        app: App::new(side, FORMAT),
        h: headless(),
    };
    // Don't press a key before the contour lines land, on a thread of their own: a shot would have them or not, and the
    // breadcrumb's letters would go into the font atlas ahead of the lines' labels, which shifts the labels' pixels by
    // a level.
    settle_lines(&mut rig.app, &mut rig.h);
    // The frame after `keys`, and where scope `id` is ringed.
    let shot = |rig: &mut Rig, keys: &[Key], id: &str| -> (Shot, Rect) {
        for key in keys {
            rig.key(*key, NONE);
        }
        settle_lines(&mut rig.app, &mut rig.h);
        let shot = final_shot(canvas.as_ref(), &mut rig.app, &mut rig.h);
        let place = rig.app.keyboard.place_of(id).expect("the scope is drawn");
        (shot, place.shown())
    };

    let (big, big_at) = shot(&mut rig, &[Tab, Tab], MANIFOLD_VIEW);
    rig.app.lines.visible = false;
    let (bare, _) = shot(&mut rig, &[], MANIFOLD_VIEW);
    rig.app.lines.visible = true;
    rejects("a frame shot before its contour lines", || {
        check_only_ring_and_breadcrumb(&big, &bare, &[big_at]);
    });
    let (section, section_at) = shot(&mut rig, &[Enter, ArrowDown], "navigate");
    let moved = check_only_ring_and_breadcrumb(&big, &section, &[big_at, section_at]);
    assert!(moved.iter().all(|n| *n > 0), "a ring not drawn: {moved:?}");

    let (nav, at) = shot(&mut rig, &[ArrowDown, Enter], SLIDERS[0]);
    let (interacting, _) = shot(&mut rig, &[Enter], SLIDERS[0]);
    let recoloured = check_only_ring_and_breadcrumb(&nav, &interacting, &[at]);
    assert!(recoloured[0] > 0, "the ring did not change colour");
    let (adjusted, _) = shot(&mut rig, &[ArrowUp], SLIDERS[0]);
    rejects("a frame with the slider moved", || {
        check_only_ring_and_breadcrumb(&nav, &adjusted, &[at]);
    });
}

// --- the in-scope keys ------------------------------------------------------------------------------------------------

#[test]
fn real_keyboard_in_scope_keys_figure() {
    for (key, sign, along_q1) in [
        (Key::ArrowRight, 1.0, true),
        (Key::ArrowLeft, -1.0, true),
        (Key::ArrowUp, 1.0, false),
        (Key::ArrowDown, -1.0, false),
    ] {
        for (modifiers, times) in [(NONE, 1.0), (SHIFT, 10.0), (ALT, 0.1)] {
            let mut rig = rig();
            rig.go(FIGURE, INTERACT);
            let (before, depth) = (rig.plane(), rig.depth());
            rig.key(key, modifiers);
            let after = rig.plane();
            let by = 0.05 * sign * times;
            let (s, t) = if along_q1 { (by, 0.0) } else { (0.0, by) };
            near_all(&after.z0, &point(&before, 0.5 + s, 0.5 + t), 1e-12);
            assert_eq!(basis(&after), basis(&before));
            assert_eq!(rig.depth(), depth + 1);
            rejects("a pan of the other size", || {
                near_all(
                    &after.z0,
                    &point(&before, 0.5 + 2.0 * s, 0.5 + 2.0 * t),
                    1e-12,
                )
            });
        }
        let mut rig = rig();
        rig.go(FIGURE, NAV);
        let (before, depth) = (rig.plane(), rig.depth());
        rig.key(key, NONE);
        assert_eq!((rig.plane(), rig.depth()), (before, depth), "{key:?}");
        assert_ne!(focus(&rig.app), [FIGURE], "{key:?} moves on");
    }
    for mode in [NAV, INTERACT] {
        for (key, octaves) in [(Key::Plus, 0.25), (Key::Equals, 0.25), (Key::Minus, -0.25)] {
            let mut rig = rig();
            rig.go(FIGURE, mode);
            let before = rig.plane();
            rig.key(key, NONE);
            let ratio = norm(&rig.plane().q1) / norm(&before.q1);
            near(ratio, 2f64.powf(-octaves));
            rejects("a zoom the other way", || near(ratio, 2f64.powf(octaves)));
            rig.at(&[FIGURE], mode);
        }
    }
}

#[test]
fn real_keyboard_in_scope_keys_space_keeps_the_orbit() {
    for mode in [NAV, INTERACT] {
        let mut rig = rig();
        rig.app.pin_at([0.35, 0.6]);
        rig.go(FIGURE, mode);
        rig.key(Key::Space, NONE);
        assert_eq!(rig.app.view.kept_orbits.orbits.len(), 1, "{mode:?}");
        rig.at(&[FIGURE], mode);
        rig.go(LEGEND, NAV);
        rig.key(Key::Space, NONE);
        let kept = rig.app.view.kept_orbits.orbits.len();
        rejects("Space on the Legend", || assert_eq!(kept, 2));
    }
}

#[test]
fn real_keyboard_in_scope_keys_compass() {
    let run = |button: &str, mode: KeyMode, key: Key, modifiers: Modifiers| {
        let mut rig = rig();
        rig.go(button, NAV);
        rig.key(Key::Enter, NONE);
        rig.go(COMPASS_VIEW, mode);
        let before = rig.plane();
        rig.key(key, modifiers);
        (before, rig.plane(), rig.app.manifold.compass.mode)
    };
    for key in ARROWS {
        for button in [COMPASS_TILT, COMPASS_SLICE] {
            let (before, after, _) = run(button, NAV, key, NONE);
            assert_eq!(after, before, "{key:?} in navigation mode");
        }
        let (before, tilted, touch) = run(COMPASS_TILT, INTERACT, key, NONE);
        assert_eq!((touch, tilted.z0), (Touch::Tilt, before.z0));
        assert_ne!(basis(&tilted), basis(&before), "{key:?} tilts");
        let (before, sliced, touch) = run(COMPASS_SLICE, INTERACT, key, NONE);
        assert_eq!((touch, basis(&sliced)), (Touch::Slice, basis(&before)));
        near(
            norm(&sub(&sliced.z0, &before.z0)),
            0.01 * 2.0 * Z0_HALF_RANGE,
        );
        rejects("the slice read as a tilt", || {
            assert_eq!(sliced.z0, before.z0)
        });
    }
    // One axis tilts by 1°, 10° and 0.1°: the turned basis vector against the one it left.
    for (modifiers, degrees) in [(NONE, 1.0f64), (SHIFT, 10.0), (ALT, 0.1)] {
        let (b, t, _) = run(COMPASS_TILT, INTERACT, Key::ArrowRight, modifiers);
        let angle = |a: &Latent, b: &Latent| {
            let dot: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
            let cross = (norm(a) * norm(b)).powi(2) - dot * dot;
            cross.max(0.0).sqrt().atan2(dot).to_degrees()
        };
        let turned = angle(&t.q1, &b.q1).max(angle(&t.q2, &b.q2));
        assert!(
            (turned - degrees).abs() < 1e-6 * degrees.max(1.0),
            "{turned}° for {degrees}°"
        );
        let (b, s, _) = run(COMPASS_SLICE, INTERACT, Key::ArrowRight, modifiers);
        let moved = norm(&sub(&s.z0, &b.z0));
        near(moved, degrees * 0.02 * Z0_HALF_RANGE);
        rejects("a step twice the size", || {
            near(moved, 2.0 * degrees * 0.02 * Z0_HALF_RANGE)
        });
    }
}

#[test]
fn real_keyboard_in_scope_keys_time_and_legend() {
    for mode in [NAV, INTERACT] {
        let mut rig = rig();
        rig.go(SCRUBBER, mode);
        assert!(!rig.app.view.transport.playing);
        press(&mut rig.h, &mut rig.app, Key::Space, NONE);
        assert!(rig.app.view.transport.playing, "Space plays in {mode:?}");
    }
    let stepped = |mode: KeyMode| {
        let mut rig = rig();
        rig.app.set_field(super::support::playhead(2.0, true));
        rig.idle();
        rig.go(SCRUBBER, mode);
        rig.key(Key::ArrowLeft, NONE);
        rig.app.snapshot().render.playhead.t
    };
    assert_eq!(stepped(NAV), 2.0);
    assert!(stepped(INTERACT) < 2.0, "← steps back");
    rejects("the scrubber in navigation mode", || {
        assert!(stepped(NAV) < 2.0)
    });

    let mut rig = rig();
    rig.go(LEGEND, NAV);
    let before = (rig.app.snapshot().sim.clone(), rig.depth());
    for key in [
        Key::Enter,
        Key::Plus,
        Key::Minus,
        Key::Space,
        Key::K,
        Key::L,
    ] {
        rig.key(key, NONE);
        assert_eq!(
            (rig.app.snapshot().sim.clone(), rig.depth()),
            before,
            "{key:?}"
        );
        rig.at(&[LEGEND], NAV);
    }
    assert!(!rig.app.view.transport.playing);
    rig.go(FIGURE, NAV);
    rig.key(Key::Plus, NONE);
    rejects("+ on the Figure", || {
        assert_eq!(rig.app.snapshot().sim, before.0)
    });
}

/// K in `scope`, with the pointer over the figure at the capture's lock point when `over`: the app after it, and the
/// plane and undo depth before it.
fn lock_from(scope: &str, mode: KeyMode, over: bool) -> (Rig, Plane, u32) {
    let mut rig = rig();
    rig.go(scope, mode);
    if over {
        let at = lock_point(rig.layout().field);
        let _ = rig.h.frame(&mut rig.app, vec![Event::PointerMoved(at)]);
    }
    let (plane, depth) = (rig.plane(), rig.depth());
    rig.key(Key::K, NONE);
    (rig, plane, depth)
}

#[test]
fn real_keyboard_in_scope_keys_k_locks_without_the_pointer() {
    for mode in [NAV, INTERACT] {
        let (rig, plane, depth) = lock_from(FIGURE, mode, false);
        let lock = &rig.app.snapshot().sim.lock;
        assert!(lock.locked, "K with the focus in the Figure, {mode:?}");
        near_all(&lock.z_locked, &point(&plane, 0.5, 0.5), 1e-6);
        assert_eq!((rig.plane(), rig.depth()), (plane.clone(), depth + 1));
        let (rig, plane, _) = lock_from(FIGURE, mode, true);
        let at_pointer = rig.app.snapshot().sim.lock.z_locked;
        rejects("the centre, with the pointer over the figure", || {
            near_all(&at_pointer, &point(&plane, 0.5, 0.5), 1e-6)
        });
    }
    let (rig, ..) = lock_from(LEGEND, NAV, false);
    let locked = rig.app.snapshot().sim.lock.locked;
    rejects("K with the focus on the Legend", || assert!(locked));
}

// --- held keys --------------------------------------------------------------------------------------------------------

/// `key` held on the Figure in interaction mode, the pointer over it, for 51 frames of 20 ms, the system repeating it on
/// every one, `marked` as a repeat or not, with `other` pressed on frame 10: the undo depth gained by each frame.
fn held(key: Key, marked: bool, other: Option<Key>) -> Vec<u32> {
    let mut rig = rig();
    rig.go(FIGURE, INTERACT);
    let at = lock_point(rig.layout().field);
    let _ = rig.h.frame(&mut rig.app, vec![Event::PointerMoved(at)]);
    rig.h.set_frame_step(0.02);
    rig.idle();
    let depth = rig.depth();
    (0..=50)
        .map(|i| {
            let held = event(key, true, marked && i > 0, NONE);
            let pressed = match other {
                Some(o) if i == 10 => event(o, true, false, NONE),
                // The system repeats the last key pressed alone.
                Some(o) if i > 10 => event(o, true, marked, NONE),
                _ => held,
            };
            let _ = rig.h.frame(&mut rig.app, vec![pressed]);
            // The edit is in the snapshot of the frame that sent it.
            rig.depth() - depth
        })
        .collect()
}

/// The presses due by frame `i` of 20 ms: the press, then the delay's and one an interval.
fn due(i: u64) -> u32 {
    let t = i * 20;
    if t < DELAY_MS {
        1
    } else {
        2 + ((t - DELAY_MS) / INTERVAL_MS) as u32
    }
}

#[test]
fn real_keyboard_in_scope_keys_held() {
    let want: Vec<u32> = (0..=50).map(due).collect();
    for marked in [true, false] {
        for key in [Key::Plus, Key::ArrowRight] {
            let acted = held(key, marked, None);
            assert_eq!(acted, want, "{key:?}, marked {marked}");
            rejects("the system's rate, one a frame", || {
                assert_eq!(acted, (1..=51).collect::<Vec<u32>>())
            });
            // L edits nothing.
            let ended = held(key, marked, Some(Key::L));
            assert_eq!(ended, [1; 51], "{key:?} after L, marked {marked}");
        }
        assert_eq!(held(Key::K, marked, None), [1; 51], "K held locks once");

        let mut rig = rig();
        rig.go(FIGURE, NAV);
        for i in 0..51 {
            let enter = event(Key::Enter, true, marked && i > 0, NONE);
            let _ = rig.h.frame(&mut rig.app, vec![enter]);
            rig.at(&[FIGURE], INTERACT);
        }
    }
}

#[test]
fn real_keyboard_in_scope_keys_a_plus_released_as_equals_ends() {
    let on_equals = |key: Key, pressed: bool, modifiers: Modifiers| Event::Key {
        key,
        physical_key: Some(Key::Equals),
        pressed,
        repeat: false,
        modifiers,
    };
    let mut rig = rig();
    rig.go(FIGURE, NAV);
    let depth = rig.depth();
    let plus = || vec![on_equals(Key::Plus, true, SHIFT)];
    let _ = rig.h.frame(&mut rig.app, plus());
    // Held past the delay, the frames 0.15 s apart, it repeats.
    for _ in 0..5 {
        rig.idle();
    }
    let repeated = rig.depth();
    rejects("a held + that does not repeat", || {
        assert_eq!(repeated, depth + 1)
    });
    let up = vec![on_equals(Key::Equals, false, NONE)];
    let _ = rig.h.frame(&mut rig.app, up);
    let released = rig.depth();
    for _ in 0..10 {
        rig.idle();
    }
    assert_eq!(rig.depth(), released, "let go, + repeats no more");
    let _ = rig.h.frame(&mut rig.app, plus());
    assert_eq!(rig.depth(), released + 1, "the next press zooms");
}

/// `key` on the key marked `place`, down or up.
fn on(key: Key, place: Option<Key>, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: place,
        pressed,
        repeat: false,
        modifiers,
    }
}

#[test]
fn real_keyboard_global_keys_a_mac_browsers_releases() {
    let cmd = Modifiers::COMMAND;
    // Cmd+Shift+=, on the Equals key.
    let mut rig = rig();
    let shifted = cmd | SHIFT;
    let _ = rig.h.frame(
        &mut rig.app,
        vec![on(Key::Plus, Some(Key::Equals), true, shifted)],
    );
    let _ = rig
        .h
        .frame(&mut rig.app, vec![on(Key::Plus, None, false, NONE)]);
    rig.idle();
    let once = rig.h.ctx.zoom_factor();
    assert!(once > 1.0, "Cmd and + zooms the interface: {once}");
    for _ in 0..8 {
        rig.idle();
    }
    assert_eq!(rig.h.ctx.zoom_factor(), once, "nothing is held");
    assert_eq!(rig.app.keyboard.next_repeat_s(), None);

    // Cmd tapped with = three times and kept down: no release until Cmd's.
    let mut rig = self::rig();
    let taps: Vec<f32> = (0..3)
        .map(|_| {
            let tap = vec![on(Key::Equals, Some(Key::Equals), true, cmd)];
            let _ = rig.h.frame(&mut rig.app, tap);
            rig.idle();
            rig.h.ctx.zoom_factor()
        })
        .collect();
    assert!(1.0 < taps[0] && taps[0] < taps[1] && taps[1] < taps[2]);
    for _ in 0..8 {
        rig.idle();
    }
    assert_eq!(rig.h.ctx.zoom_factor(), taps[2], "a tap does not repeat");
    rejects("one tap read as three", || assert_eq!(taps[0], taps[2]));

    // Cmd+Z on AZERTY, where Z is on the key marked W.
    let mut rig = self::rig();
    rig.go(SLIDERS[0], INTERACT);
    let depth = rig.depth();
    for _ in 0..3 {
        rig.key(Key::ArrowUp, NONE);
    }
    assert_eq!(rig.depth(), depth + 3);
    for left in [2, 1, 0] {
        let _ = rig
            .h
            .frame(&mut rig.app, vec![on(Key::Z, Some(Key::W), true, cmd)]);
        let _ = rig
            .h
            .frame(&mut rig.app, vec![on(Key::Z, None, false, NONE)]);
        rig.idle();
        assert_eq!(rig.depth(), depth + left);
    }

    // + pressed alone, then Cmd: released with Cmd.
    let mut rig = self::rig();
    rig.go(FIGURE, NAV);
    let depth = rig.depth();
    let down = vec![on(Key::Plus, Some(Key::Equals), true, SHIFT)];
    let _ = rig.h.frame(&mut rig.app, down);
    for _ in 0..5 {
        rig.idle();
    }
    let held = rig.depth();
    let _ = rig
        .h
        .frame(&mut rig.app, vec![on(Key::Plus, None, false, NONE)]);
    for _ in 0..8 {
        rig.idle();
    }
    assert_eq!(rig.depth(), held);
    rejects("the + before its release", || assert_eq!(held, depth + 1));
}

#[test]
fn real_keyboard_global_keys_f3_held_toggles_once() {
    let mut rig = rig();
    rig.h.set_frame_step(0.02);
    for _ in 0..51 {
        let _ = rig
            .h
            .frame(&mut rig.app, vec![event(Key::F3, true, false, NONE)]);
        assert!(!rig.app.shown, "F3 held");
    }
    let _ = rig
        .h
        .frame(&mut rig.app, vec![event(Key::F3, false, false, NONE)]);
    rig.key(Key::F3, NONE);
    let shown = rig.app.shown;
    rejects("F3 pressed twice", || assert!(!shown));
}

#[test]
fn real_keyboard_in_scope_keys_trajectory_views() {
    let changes = |mode: KeyMode, key: Key| {
        let mut rig = rig();
        rig.app.pin_at([0.35, 0.6]);
        rig.go(REAL_VIEW, mode);
        let view = |rig: &Rig| rig.app.trajectory.views_of(rig.app.trajectory.tab).real;
        let before = view(&rig);
        rig.key(key, NONE);
        view(&rig) != before
    };
    for key in ARROWS.into_iter().chain([Key::Plus, Key::Minus]) {
        assert!(changes(INTERACT, key), "{key:?} in interaction mode");
        let navigating = changes(NAV, key);
        assert!(!navigating, "{key:?} in navigation mode");
        rejects("the other mode", || assert!(navigating));
    }
}

// --- the shortcuts sheet ----------------------------------------------------------------------------------------------

#[test]
fn real_keyboard_global_keys_the_sheet_takes_every_key() {
    let run = |open: bool| {
        let mut rig = rig();
        rig.app.pin_at([0.35, 0.6]);
        rig.go(FIGURE, INTERACT);
        rig.key(Key::ArrowRight, NONE);
        let at = lock_point(rig.layout().field);
        let _ = rig.h.frame(&mut rig.app, vec![Event::PointerMoved(at)]);
        if open {
            rig.key(Key::Questionmark, SHIFT);
        }
        let state = |rig: &Rig| {
            (
                rig.app.snapshot().sim.clone(),
                rig.depth(),
                rig.app.view.kept_orbits.clone(),
                rig.app.view.transport.playing,
                rig.app.view.focus.clone(),
                rig.app.trajectory.listen,
            )
        };
        let mut before = state(&rig);
        [
            (Key::Plus, NONE),
            (Key::Minus, SHIFT),
            (Key::K, NONE),
            (Key::P, NONE),
            (Key::L, NONE),
            (Key::Space, NONE),
            (Key::ArrowUp, NONE),
            (Key::Tab, NONE),
            (Key::Z, Modifiers::CTRL),
        ]
        .into_iter()
        .filter(|&(key, modifiers)| {
            rig.key(key, modifiers);
            let after = state(&rig);
            let changed = after != before;
            before = after;
            changed
        })
        .map(|(key, _)| key)
        .collect::<Vec<_>>()
    };
    let changed = run(true);
    assert!(changed.is_empty(), "behind the sheet: {changed:?}");
    let closed = run(false);
    rejects("the keys with the sheet closed", || {
        assert!(closed.is_empty())
    });
}
