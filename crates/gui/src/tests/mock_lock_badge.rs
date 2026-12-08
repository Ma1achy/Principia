//! `mock_lock_badge` (REQ-GUI-171; render_gui_spec §G2, §G4; chart_decoder_contract Part 4, "The lock"): K over a
//! point of the mock's figure locks there and leaves the view where it is; the gold reticle sits at that point; the
//! compass carries the gold pin; the badge reads "● locked" with the anchor's (fake) value; unlock emits the
//! `SetField` that clears the lock; open in Inspector requests the Inspector window. Each check also runs on an input
//! it must reject (R-176, through `rejects`).

use std::sync::Arc;

use eframe::egui::{self, Event, Key, Modifiers};
use engine::contract::set_field::{Edit, SimField};
use engine::contract::sim_config::Lock;
use engine::contract::view_ui::Window;

use super::support::{click, frame_texts, headless, rejects};
use crate::app::App;
use crate::capture::{lock_point, render_frame, Shot, FORMAT, LOCK_AT, PIXELS_PER_POINT};
use crate::explore::lock::{
    anchor_text, reticle_at, GOLD, LOCKED, OPEN_INSPECTOR, RETICLE_R, UNLOCK, UNLOCKED,
};
use crate::explore::manifold_view::point;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::canvas::MockCanvas;
use crate::mock::MockEngine;
use crate::side::MockSide;

struct Rig {
    canvas: Option<Arc<MockCanvas>>,
    app: App<MockSide>,
    headless: Headless,
    layout: Layout,
}

fn new_rig(with_canvas: bool) -> Rig {
    let canvas = with_canvas
        .then(|| Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas")));
    let app = App::new(MockSide::new(MockEngine::frozen(), canvas.clone()), FORMAT);
    let headless = headless();
    let layout = Layout::new(headless.screen(), PIXELS_PER_POINT);
    let mut rig = Rig {
        canvas,
        app,
        headless,
        layout,
    };
    for _ in 0..2 {
        let _ = rig.headless.frame(&mut rig.app, Vec::new());
    }
    rig
}

impl Rig {
    /// K with the pointer at `at`, as the `lock` step presses it.
    fn press_k_at(&mut self, at: egui::Pos2) {
        let _ = self
            .headless
            .frame(&mut self.app, vec![Event::PointerMoved(at)]);
        for events in crate::capture::key(Key::K, Modifiers::NONE) {
            let _ = self.headless.frame(&mut self.app, events);
        }
        let _ = self.headless.frame(&mut self.app, Vec::new());
    }

    fn lock(&mut self) {
        let at = lock_point(self.layout.figure);
        self.press_k_at(at);
    }

    fn shot(&mut self) -> Shot {
        let canvas = self.canvas.clone().expect("a rig with a canvas");
        render_frame(&canvas, &mut self.app, &mut self.headless)
    }
}

fn is_gold(p: [u8; 4]) -> bool {
    let g = GOLD.to_array();
    (0..3).all(|c| p[c].abs_diff(g[c]) <= 6)
}

/// The gold pixels of `shot` inside `rect` (in points).
fn gold_in(shot: &Shot, rect: egui::Rect) -> usize {
    let px = |v: f32| (v * PIXELS_PER_POINT).round() as usize;
    let mut n = 0;
    for y in px(rect.min.y)..px(rect.max.y) {
        for x in px(rect.min.x)..px(rect.max.x) {
            let i = (y * shot.size[0] as usize + x) * 4;
            if is_gold(shot.rgba[i..i + 4].try_into().unwrap()) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn mock_lock_badge_k_over_a_point_locks_there_and_leaves_the_view() {
    let mut rig = new_rig(false);
    let before = rig.app.snapshot().clone();
    let anchor = point(
        &before.sim.plane,
        f64::from(LOCK_AT.0),
        f64::from(LOCK_AT.1),
    );
    rig.lock();
    let after = rig.app.snapshot().clone();
    let close = |a: &[f64; 8], b: &[f64; 8]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
    assert!(after.sim.lock.locked, "K locked");
    assert!(
        close(&after.sim.lock.z_locked, &anchor),
        "at the point under the pointer: {:?}",
        after.sim.lock.z_locked
    );
    assert_eq!(
        after.sim.plane, before.sim.plane,
        "z₀ and the basis kept: locking does not move the view"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "the lock, undoable"
    );
    // Control: K with the pointer off the figure locks nothing.
    let mut off = new_rig(false);
    let outside = off.layout.compass.center();
    off.press_k_at(outside);
    let free = off.app.snapshot().sim.lock.clone();
    rejects("K off the figure", || assert!(free.locked, "K locked"));
    // Control: the figure's centre is not the point under the pointer.
    let centre = point(&before.sim.plane, 0.5, 0.5);
    rejects("the figure's centre", || {
        assert!(close(&after.sim.lock.z_locked, &centre))
    });
}

#[test]
fn mock_lock_badge_the_reticle_sits_at_the_pin() {
    let mut rig = new_rig(true);
    let figure = rig.layout.figure;
    let pin = lock_point(figure);
    let unlocked = rig.shot();
    rig.lock();
    let snapshot = rig.app.snapshot().clone();
    let at = reticle_at(&snapshot.sim.lock, &snapshot.sim.plane, rig.layout.field)
        .expect("the reticle in view");
    assert!(
        at.distance(pin) < 1e-3,
        "the reticle at {at:?}, the point locked {pin:?}"
    );
    // Its ring is drawn: gold about the pin, on the figure.
    let ring = egui::Rect::from_center_size(pin, egui::Vec2::splat(2.0 * RETICLE_R + 4.0));
    let locked = rig.shot();
    assert!(gold_in(&locked, ring) > 40, "the gold ring at the pin");
    rejects("the figure before locking", || {
        assert!(gold_in(&unlocked, ring) > 40)
    });
    let corner = egui::Rect::from_min_size(figure.min + egui::vec2(8.0, 8.0), ring.size());
    rejects("a corner of the figure", || {
        assert!(gold_in(&locked, corner) > 40)
    });
}

#[test]
fn mock_lock_badge_the_compass_carries_the_pin() {
    let mut rig = new_rig(true);
    let compass = rig.layout.compass;
    let free = rig.shot();
    rig.lock();
    let locked = rig.shot();
    assert!(
        gold_in(&locked, compass) > 40,
        "the gold pin on the compass"
    );
    rejects("the compass before locking", || {
        assert!(gold_in(&free, compass) > 40)
    });
}

#[test]
fn mock_lock_badge_reads_locked_at_z_locked_with_its_value() {
    let mut rig = new_rig(false);
    let free = frame_texts(&mut rig.headless, &mut rig.app);
    rig.lock();
    let z_locked = rig.app.snapshot().sim.lock.z_locked;
    let texts = frame_texts(&mut rig.headless, &mut rig.app);
    assert!(
        texts.iter().any(|t| t == LOCKED),
        "the badge reads {LOCKED:?}: {texts:?}"
    );
    let value = anchor_text(&z_locked);
    assert!(
        texts.iter().any(|t| t.starts_with(&value)),
        "the anchor's value {value:?}: {texts:?}"
    );
    assert!(
        free.iter().any(|t| t == UNLOCKED),
        "free, the badge reads {UNLOCKED:?}"
    );
    rejects("the panel before locking", || {
        assert!(free.iter().any(|t| t == LOCKED))
    });
    let other = anchor_text(&[0.0; 8]);
    rejects("another value", || {
        assert!(texts.iter().any(|t| t.starts_with(&other)))
    });
}

#[test]
fn mock_lock_badge_unlock_emits_the_setfield_clearing_the_lock() {
    let mut rig = new_rig(false);
    rig.lock();
    let before = rig.app.snapshot().clone();
    click(&mut rig.headless, &mut rig.app, UNLOCK);
    let _ = rig.headless.frame(&mut rig.app, Vec::new());
    let after = rig.app.snapshot().clone();
    assert_eq!(
        after.sim.lock,
        Lock {
            locked: false,
            z_locked: [0.0; 8]
        },
        "the lock cleared"
    );
    assert_eq!(
        after.sim.plane, before.sim.plane,
        "(z₀, q₁, q₂) left as it stands"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "one undoable SetField"
    );
    // It is a SetField: undo restores the lock.
    rig.app.undo();
    let _ = rig.headless.frame(&mut rig.app, Vec::new());
    assert_eq!(
        rig.app.snapshot().sim.lock,
        before.sim.lock,
        "undo restores the lock"
    );
    rejects("the snapshot before unlocking", || {
        assert_eq!(
            before.sim.lock,
            Lock {
                locked: false,
                z_locked: [0.0; 8]
            }
        );
    });
    // Free, unlock emits nothing.
    let mut out = crate::explore::manifold_view::Out::default();
    crate::explore::manifold_view::lock::unlock(&after.sim, &mut out);
    assert!(out.edits.is_empty(), "nothing to unlock");
    let mut out = crate::explore::manifold_view::Out::default();
    crate::explore::manifold_view::lock::unlock(&before.sim, &mut out);
    let edit = out.edits.first().map(|e| e.edit.clone());
    assert_eq!(
        edit,
        Some(Edit::Sim(SimField::Lock(Lock {
            locked: false,
            z_locked: [0.0; 8]
        }))),
        "locked, unlock is the SetField on the lock"
    );
}

#[test]
fn mock_lock_badge_open_in_inspector_requests_the_inspector() {
    let mut rig = new_rig(false);
    rig.lock();
    assert!(rig.app.view.windows.open.is_empty(), "no window yet");
    click(&mut rig.headless, &mut rig.app, OPEN_INSPECTOR);
    assert_eq!(
        rig.app.view.windows.open,
        vec![Window::Inspector],
        "the Inspector requested"
    );
    // Again: it is open, so not requested twice.
    click(&mut rig.headless, &mut rig.app, OPEN_INSPECTOR);
    assert_eq!(
        rig.app.view.windows.open,
        vec![Window::Inspector],
        "requested once"
    );
    // Control: free, the button is disabled and requests nothing.
    let mut free = new_rig(false);
    click(&mut free.headless, &mut free.app, OPEN_INSPECTOR);
    let open = free.app.view.windows.open.clone();
    rejects("open in Inspector while free", || {
        assert_eq!(open, vec![Window::Inspector])
    });
}

#[test]
fn mock_lock_badge_the_reticle_is_a_ring_with_four_ticks() {
    let mut rig = new_rig(false);
    rig.lock();
    let at = lock_point(rig.layout.figure);
    let shapes = super::support::shapes(&mut rig.headless, &mut rig.app);
    let check = |shapes: &[egui::Shape], at: egui::Pos2| {
        let close = |a: egui::Pos2, b: egui::Pos2| (a - b).length() < 1e-3;
        assert!(
            shapes.iter().any(|s| matches!(s, egui::Shape::Circle(c)
                if close(c.center, at) && c.radius == RETICLE_R && c.stroke.color == GOLD)),
            "the ring at {at:?}"
        );
        assert!(
            shapes.iter().any(|s| matches!(s, egui::Shape::Circle(c)
                if close(c.center, at) && c.radius == 2.5 && c.fill == GOLD)),
            "the dot"
        );
        for d in [
            egui::vec2(1.0, 0.0),
            egui::vec2(-1.0, 0.0),
            egui::vec2(0.0, 1.0),
            egui::vec2(0.0, -1.0),
        ] {
            let want = [
                at + d * (RETICLE_R - 4.0),
                at + d * (RETICLE_R + crate::explore::lock::RETICLE_TICK),
            ];
            assert!(
                shapes.iter().any(|s| matches!(s, egui::Shape::LineSegment { points, stroke }
                    if close(points[0], want[0]) && close(points[1], want[1]) && stroke.color == GOLD)),
                "the tick {want:?}"
            );
        }
    };
    check(&shapes, at);
    rejects("the reticle off the pin", || {
        check(&shapes, at + egui::vec2(5.0, 0.0))
    });
}

/// Enter on open in Inspector acts as its click: free, the button is disabled and Enter opens nothing; locked, Enter
/// opens the Inspector (code review 5529823383, finding 2).
#[test]
fn mock_lock_badge_enter_on_open_in_inspector_respects_the_lock() {
    let enter_on = |rig: &mut Rig| {
        let tree = rig.app.keyboard.tree(rig.app.view.mode);
        rig.app.view.focus.path = tree.path_to(crate::explore::manifold_view::OPEN_INSPECTOR);
        rig.app.view.focus.mode = engine::contract::view_ui::KeyMode::Navigation;
        let press = |down| eframe::egui::Event::Key {
            key: eframe::egui::Key::Enter,
            physical_key: None,
            pressed: down,
            repeat: false,
            modifiers: eframe::egui::Modifiers::NONE,
        };
        let _ = rig.headless.frame(&mut rig.app, vec![press(true)]);
        let _ = rig.headless.frame(&mut rig.app, vec![press(false)]);
        let _ = rig.headless.frame(&mut rig.app, Vec::new());
        rig.app.view.windows.open.clone()
    };
    let mut free = new_rig(false);
    let none = enter_on(&mut free);
    let closed = |open: &[Window]| assert!(open.is_empty(), "free: {open:?}");
    closed(&none);
    let mut locked = new_rig(false);
    locked.lock();
    assert_eq!(enter_on(&mut locked), vec![Window::Inspector], "locked");
    rejects("Enter opening the Inspector while free", || {
        closed(&[Window::Inspector])
    });
}

mod window_links {
    use crate::app::App;
    use crate::capture::{PIXELS_PER_POINT, SIZE};
    use crate::headless::{Headless, Name};
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{self, Event, Key, Modifiers, OutputCommand, PointerButton, Pos2};
    use engine::contract::canonical;
    use engine::contract::render_state::Playhead;
    use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
    use engine::contract::sim_config::{Horizon, Lock};
    use engine::contract::view_ui::{KeyMode, Window};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn fresh() -> (App<MockSide>, Headless) {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        let _ = h.frame(&mut app, Vec::new());
        (app, h)
    }

    fn layout() -> Layout {
        Layout::new(
            Headless::new(SIZE, PIXELS_PER_POINT).screen(),
            PIXELS_PER_POINT,
        )
    }

    fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// Presses and releases `key`, each its own frame, then one idle frame; returns what was copied in them.
    fn press(
        h: &mut Headless,
        app: &mut App<MockSide>,
        key: Key,
        modifiers: Modifiers,
    ) -> Vec<String> {
        let mut copied = Vec::new();
        for events in [
            vec![key_event(key, true, modifiers)],
            vec![key_event(key, false, modifiers)],
            Vec::new(),
        ] {
            let out = h.frame(app, events);
            for c in out.platform_output.commands {
                if let OutputCommand::CopyText(t) = c {
                    copied.push(t);
                }
            }
        }
        copied
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn labels(app: &App<MockSide>) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .labels(&app.view.focus.path)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn same(a: &str, b: &str) -> bool {
        a.to_lowercase() == b.to_lowercase()
    }

    fn check_path(got: &[String], want: &[&str], what: &str) {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same(g, w)),
            "{what}: the focus is {got:?}, the spec gives {want:?}"
        );
    }

    fn last_is(app: &App<MockSide>, label: &str) -> bool {
        labels(app).last().is_some_and(|l| same(l, label))
    }

    /// From where the focus is, moves among siblings (↓, →, ↑, then ←) until the last label is `label`.
    fn sibling(h: &mut Headless, app: &mut App<MockSide>, label: &str) {
        for key in [
            Key::ArrowDown,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowLeft,
        ] {
            for _ in 0..40 {
                if last_is(app, label) {
                    return;
                }
                press(h, app, key, NONE);
            }
        }
        panic!("no sibling `{label}`: the focus is {:?}", labels(app));
    }

    /// From no focus, walks the keys to the scope at `path` (labels): Tab to its big scope, then Enter into each level and
    /// the arrows along it. Every landing in navigation mode.
    fn walk_to(h: &mut Headless, app: &mut App<MockSide>, path: &[&str]) {
        app.view.focus.path.clear();
        for _ in 0..10 {
            press(h, app, Key::Tab, NONE);
            if labels(app).first().is_some_and(|l| same(l, path[0])) {
                break;
            }
        }
        check_path(&labels(app), &path[..1], "Tab to the big scope");
        for depth in 1..path.len() {
            press(h, app, Key::Enter, NONE);
            sibling(h, app, path[depth]);
            check_path(&labels(app), &path[..=depth], "the walk");
        }
        assert_eq!(
            app.view.focus.mode, NAV,
            "the walk lands in navigation mode"
        );
    }

    fn names(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Name> {
        let out = h.frame(app, Vec::new());
        h.names(&out)
    }

    fn names_in(names: &[Name], rect: egui::Rect) -> Vec<Name> {
        let p = f64::from(PIXELS_PER_POINT);
        let [x0, y0, x1, y1] = [
            f64::from(rect.min.x) * p,
            f64::from(rect.min.y) * p,
            f64::from(rect.max.x) * p,
            f64::from(rect.max.y) * p,
        ];
        names
            .iter()
            .filter(|n| {
                n.rect.is_some_and(|r| {
                    r[0] >= x0 - 0.5 && r[1] >= y0 - 0.5 && r[2] <= x1 + 0.5 && r[3] <= y1 + 0.5
                })
            })
            .cloned()
            .collect()
    }

    fn centre_of(names: &[Name], text: &str) -> Option<Pos2> {
        let p = PIXELS_PER_POINT;
        names
            .iter()
            .filter(|n| n.name == text)
            .find_map(|n| n.rect)
            .map(|r| {
                egui::pos2(
                    ((r[0] + r[2]) / 2.0) as f32 / p,
                    ((r[1] + r[3]) / 2.0) as f32 / p,
                )
            })
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        let _ = h.frame(app, vec![Event::PointerMoved(pos)]);
        let _ = h.frame(app, vec![button(true)]);
        let _ = h.frame(app, vec![button(false)]);
        let _ = h.frame(app, Vec::new());
    }

    /// Opens Windows › `entry` by the keys: the top bar's Windows, Enter, ↓ to the entry, Enter.
    fn open_from_windows_menu(h: &mut Headless, app: &mut App<MockSide>, entry: &str) {
        walk_to(h, app, &["top bar", "Windows"]);
        press(h, app, Key::Enter, NONE);
        sibling(h, app, entry);
        check_path(
            &labels(app),
            &["top bar", "Windows", entry],
            "Windows › entry",
        );
        press(h, app, Key::Enter, NONE);
        settle(h, app);
    }

    /// Tab (or Shift+Tab) inside the open window until the focus is in its section `section`.
    fn to_section(h: &mut Headless, app: &mut App<MockSide>, section: &str, modifiers: Modifiers) {
        for _ in 0..10 {
            if labels(app).get(1).is_some_and(|l| same(l, section)) {
                return;
            }
            press(h, app, Key::Tab, modifiers);
        }
        panic!("no section `{section}`: the focus is {:?}", labels(app));
    }

    /// Into the section the focus is on, if on it, and along to its element `label`.
    fn to_element(h: &mut Headless, app: &mut App<MockSide>, label: &str) {
        if labels(app).len() == 2 {
            press(h, app, Key::Enter, NONE);
        }
        sibling(h, app, label);
    }

    // --- §G5 Export & share: the share link carries the canonical snapshot ------------------------------------------------

    /// The value of RFC 3986 percent-decoding `text` (§2.1): `%XX` to its byte, every other byte as it is.
    fn percent_decode(text: &str) -> Option<String> {
        let b = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).ok()
    }

    /// The state a `principia://view?…` link carries, by its query's parameters: each value percent-decoded, and the one
    /// that is a JSON object returned. Checks the link is a URI: no character outside RFC 3986's unreserved, reserved and
    /// `%` (§2), so it survives a paste.
    fn link_state(link: &str) -> serde_json::Value {
        let query = link
            .strip_prefix("principia://view?")
            .unwrap_or_else(|| panic!("not a principia://view? link: {link}"));
        assert!(
            query
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c)),
            "the link has a character a URI may not carry: {link}"
        );
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .filter_map(|(_, v)| percent_decode(v))
            .filter_map(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
            .find(serde_json::Value::is_object)
            .unwrap_or_else(|| panic!("the link carries no state: {link}"))
    }

    /// The value of the first key `key` anywhere in `v`, depth first.
    fn find<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        match v {
            serde_json::Value::Object(m) => {
                m.get(key).or_else(|| m.values().find_map(|x| find(x, key)))
            }
            serde_json::Value::Array(a) => a.iter().find_map(|x| find(x, key)),
            _ => None,
        }
    }

    /// The share link carries `snapshot` (the Copy snapshot JSON) exactly, in its one canonical serialisation, and the
    /// state's horizon `t` and playhead `t`.
    fn check_link_carries(link: &str, snapshot: &str, horizon_t: f64, playhead_t: f64) {
        let state = link_state(link);
        let parsed: serde_json::Value =
            serde_json::from_str(snapshot).expect("the snapshot is JSON");
        assert_eq!(state, parsed, "the link's state is not the snapshot's");
        let text = serde_json::to_string(&state).unwrap();
        let decoded = link
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .filter_map(|(_, v)| percent_decode(v))
            .find(|v| serde_json::from_str::<serde_json::Value>(v).is_ok_and(|x| x == state))
            .unwrap();
        assert_eq!(
            decoded, snapshot,
            "the link's JSON is not the snapshot's text byte for byte"
        );
        assert_eq!(
            canonical::json_to_string(&state).expect("canonicalises"),
            decoded,
            "the link's JSON is not in its canonical (JCS) form: {text}"
        );
        let t_of = |k: &str| {
            find(&state, k)
                .and_then(|x| find(x, "t"))
                .and_then(serde_json::Value::as_f64)
        };
        assert_eq!(t_of("horizon"), Some(horizon_t), "the link's horizon");
        assert_eq!(t_of("playhead"), Some(playhead_t), "the link's playhead");
    }

    /// Copy snapshot (JSON) and Copy share link, by the keys in the open Export & share window: their clipboard texts.
    fn copy_both(h: &mut Headless, app: &mut App<MockSide>) -> (String, String) {
        to_section(h, app, "State", NONE);
        to_element(h, app, "Copy snapshot (JSON)");
        let snapshot = press(h, app, Key::Enter, NONE);
        to_element(h, app, "Copy share link");
        let link = press(h, app, Key::Enter, NONE);
        assert_eq!(
            (snapshot.len(), link.len()),
            (1, 1),
            "one copy each: {snapshot:?} {link:?}"
        );
        (snapshot[0].clone(), link[0].clone())
    }

    #[test]
    fn mock_windows_share_link_carries_the_canonical_snapshot() {
        let (mut app, mut h) = fresh();
        // A state off the mock's start, so the link carries what was set, both a SimConfig and a RenderState field.
        app.set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon { t: 137.5 })),
            no_history: false,
        });
        app.set_field(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t: 12.25 })),
            no_history: false,
        });
        settle(&mut h, &mut app);
        open_from_windows_menu(&mut h, &mut app, "Export & share");
        assert!(app.is_open(Window::Export));
        let (snapshot, link) = copy_both(&mut h, &mut app);
        check_link_carries(&link, &snapshot, 137.5, 12.25);
        // Controls: a link carrying the view's z₀ only (an illustrative link), and the link of another state, each fail.
        rejects("a link carrying z₀ only", || {
            check_link_carries(
                "principia://view?v=1&z0=0.100,0.200,0.300",
                &snapshot,
                137.5,
                12.25,
            )
        });
        rejects("the link checked against another horizon", || {
            check_link_carries(&link, &snapshot, 50.0, 12.25)
        });
        let raw = link.replacen("%22", "\"", 1);
        rejects("a link with an unescaped quote", || {
            check_link_carries(&raw, &snapshot, 137.5, 12.25)
        });
        // The link follows the state: another playhead, another link, carrying it.
        app.set_field(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t: 30.0 })),
            no_history: false,
        });
        settle(&mut h, &mut app);
        let (snapshot2, link2) = copy_both(&mut h, &mut app);
        assert_ne!(link2, link, "the link did not follow the playhead");
        check_link_carries(&link2, &snapshot2, 137.5, 30.0);
    }

    // --- §G5 Run: T_horizon is SimConfig's horizon, sent on Recompute ----------------------------------------------------

    /// The open Run window's Recompute, by the keys.
    fn recompute(h: &mut Headless, app: &mut App<MockSide>) {
        to_section(h, app, "Recompute", NONE);
        to_element(h, app, "Recompute");
        let _ = press(h, app, Key::Enter, NONE);
        settle(h, app);
    }

    fn check_horizon(got: f64, want: f64, what: &str) {
        assert_eq!(got, want, "{what}: the snapshot's horizon");
    }

    #[test]
    fn mock_windows_run_t_horizon_is_the_horizon_sent_on_recompute() {
        let (mut app, mut h) = fresh();
        // The state's T off the default 50, so a window that does not open on the state's T shows.
        app.set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon { t: 120.0 })),
            no_history: false,
        });
        settle(&mut h, &mut app);
        open_from_windows_menu(&mut h, &mut app, "Run");
        assert!(app.is_open(Window::Run));
        let depth = app.snapshot().history.undo_depth;
        // Recompute with T untouched: T stays the state's.
        recompute(&mut h, &mut app);
        check_horizon(
            app.snapshot().sim.horizon.t,
            120.0,
            "Recompute, T untouched",
        );
        rejects("a window opened on the default T", || {
            check_horizon(50.0, 120.0, "Recompute, T untouched")
        });
        // → on T_horizon, in interaction mode, raises T; Recompute sends it, inside [50, 200].
        to_section(&mut h, &mut app, "Integration", SHIFT);
        to_element(&mut h, &mut app, "T_horizon");
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        assert_eq!(app.view.focus.mode, INTERACT, "Enter on T_horizon");
        let _ = press(&mut h, &mut app, Key::ArrowRight, NONE);
        let _ = press(&mut h, &mut app, Key::Escape, NONE);
        assert_eq!(app.view.focus.mode, NAV);
        recompute(&mut h, &mut app);
        let t = app.snapshot().sim.horizon.t;
        assert!(t > 120.0 && t <= 200.0, "→ then Recompute: T {t}");
        // One undoable edit, logged as the contract gives it.
        let s = app.snapshot().history.undo_depth;
        assert!(s > depth, "Recompute's horizon edit is not in the history");
        let line = format!("SetField Horizon.t 120 → {t}");
        assert!(
            app.console().iter().any(|e| e.message == line),
            "no `{line}` in the console: {:?}",
            app.console().iter().map(|e| &e.message).collect::<Vec<_>>()
        );
        // Undo restores T.
        app.undo();
        settle(&mut h, &mut app);
        check_horizon(app.snapshot().sim.horizon.t, 120.0, "undo");
        // T stays in [50, 200]: → held to the top stops at 200.
        to_section(&mut h, &mut app, "Integration", SHIFT);
        to_element(&mut h, &mut app, "T_horizon");
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        for _ in 0..200 {
            let _ = h.frame(&mut app, vec![key_event(Key::ArrowRight, true, SHIFT)]);
            let _ = h.frame(&mut app, vec![key_event(Key::ArrowRight, false, SHIFT)]);
        }
        let _ = press(&mut h, &mut app, Key::Escape, NONE);
        recompute(&mut h, &mut app);
        check_horizon(
            app.snapshot().sim.horizon.t,
            200.0,
            "→ held, then Recompute",
        );
    }

    // --- §G4: open in Inspector is the lock badge's ----------------------------------------------------------------------

    #[test]
    fn mock_keyboard_open_in_inspector_acts_only_while_locked() {
        let path = ["Manifold view", "Navigate", "open in Inspector"];
        let (mut app, mut h) = fresh();
        assert!(!app.snapshot().sim.lock.locked, "the mock starts free");
        walk_to(&mut h, &mut app, &path);
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        let check_closed = |open: bool| {
            assert!(
                !open,
                "Enter on open in Inspector while free opened the Inspector"
            )
        };
        check_closed(app.is_open(Window::Inspector));
        // Locked, the same Enter opens it (the control: the check fails on it).
        let z0 = app.snapshot().sim.plane.z0;
        app.set_field(SetField {
            edit: Edit::Sim(SimField::Lock(Lock {
                locked: true,
                z_locked: z0,
            })),
            no_history: false,
        });
        settle(&mut h, &mut app);
        walk_to(&mut h, &mut app, &path);
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::Inspector),
            "Enter on open in Inspector while locked"
        );
        rejects("the Inspector opened while locked", || {
            check_closed(app.is_open(Window::Inspector))
        });
    }

    // --- §G2: Open full viewer… opens the Inspector ------------------------------------------------------------------------

    #[test]
    fn mock_windows_open_full_viewer_opens_the_inspector() {
        // By Enter: the Inspector takes the focus, and Esc from its top level returns it to Open full viewer….
        let (mut app, mut h) = fresh();
        walk_to(&mut h, &mut app, &["Trajectory", "Open full viewer…"]);
        assert!(!app.is_open(Window::Inspector));
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Inspector), "Enter on Open full viewer…");
        assert_eq!(
            app.view.focus.path.first().map(String::as_str),
            Some(crate::windows::entry(Window::Inspector).scope),
            "the Inspector takes the focus: {:?}",
            labels(&app)
        );
        for _ in 0..4 {
            if !app.is_open(Window::Inspector) {
                break;
            }
            let _ = press(&mut h, &mut app, Key::Escape, NONE);
        }
        assert!(!app.is_open(Window::Inspector), "Esc closes it");
        check_path(
            &labels(&app),
            &["Trajectory", "Open full viewer…"],
            "Esc back to the opener",
        );
        // By click.
        let (mut app, mut h) = fresh();
        let n = names_in(&names(&mut h, &mut app), layout().trajectory);
        let at = centre_of(&n, "Open full viewer…").expect("an Open full viewer…");
        click(&mut h, &mut app, at);
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::Inspector),
            "a click on Open full viewer…"
        );
    }

    // --- the wheel scrolls a window, and the focus moving scrolls it back ------------------------------------

    /// Whether the focused element is drawn inside its window's rect.
    fn focus_in_view(app: &App<MockSide>, window: Window) -> bool {
        let id = app.view.focus.path.last().expect("a focus").clone();
        let element = app.keyboard.place_of(&id).expect("the focus placed").rect;
        let frame = app
            .keyboard
            .place_of(crate::windows::entry(window).scope)
            .expect("the window placed")
            .rect;
        frame.expand(0.5).contains_rect(element)
    }

    #[test]
    fn mock_windows_the_wheel_scroll_stays_and_a_focus_move_scrolls_back() {
        let window = Window::Run;
        let (mut app, mut h) = fresh();
        open_from_windows_menu(&mut h, &mut app, "Run");
        settle(&mut h, &mut app);
        let landing = app.view.focus.path.clone();
        let id = landing.last().cloned().expect("a landing");
        let landing_label = labels(&app).last().cloned().unwrap();
        assert!(focus_in_view(&app, window), "the landing is in view");
        let top = |app: &App<MockSide>| app.keyboard.place_of(&id).expect("placed").rect.min.y;
        let before = top(&app);
        let frame = app
            .keyboard
            .place_of(crate::windows::entry(window).scope)
            .unwrap()
            .rect;
        let _ = h.frame(&mut app, vec![Event::PointerMoved(frame.center())]);
        for _ in 0..6 {
            let _ = h.frame(
                &mut app,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -8.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: NONE,
                }],
            );
        }
        settle(&mut h, &mut app);
        let scrolled = top(&app);
        assert!(
            scrolled < before - 50.0,
            "the wheel did not scroll the Run window: {before} → {scrolled}"
        );
        // It stays where the wheel left it, the focus unmoved, for many frames.
        for _ in 0..20 {
            let _ = h.frame(&mut app, Vec::new());
        }
        assert_eq!(app.view.focus.path, landing, "the focus moved");
        let later = top(&app);
        assert!(
            (later - scrolled).abs() < 1.0,
            "the window snapped back to its focus: {scrolled} → {later}"
        );
        assert!(
            !focus_in_view(&app, window),
            "the wheel left the landing in view"
        );
        // The focus moving scrolls its element into view: Tab to the next section and Shift+Tab back to the landing's.
        let _ = press(&mut h, &mut app, Key::Tab, NONE);
        let _ = press(&mut h, &mut app, Key::Tab, SHIFT);
        to_element(&mut h, &mut app, &landing_label);
        settle(&mut h, &mut app);
        assert_eq!(app.view.focus.path, landing, "back on the landing");
        assert!(
            focus_in_view(&app, window),
            "the focus moved back to the landing, out of view: {:?}",
            labels(&app)
        );
    }

    // --- §G8: the Inspector's readouts, on an orbit ------------------------------------------------------------------------

    /// The texts drawn in the Inspector, opened by IC Inspector… with the orbit under the pointer shown.
    fn inspector_on_an_orbit() -> (App<MockSide>, Headless, Vec<String>) {
        let (mut app, mut h) = fresh();
        let at = crate::capture::hover_point(layout().figure);
        for _ in 0..4 {
            let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        }
        walk_to(&mut h, &mut app, &["Trajectory", "IC Inspector…"]);
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Inspector), "IC Inspector…");
        let rect = app
            .keyboard
            .place_of(crate::windows::entry(Window::Inspector).scope)
            .expect("placed")
            .rect;
        let drawn = names_in(&names(&mut h, &mut app), rect)
            .into_iter()
            .map(|n| n.name)
            .collect();
        (app, h, drawn)
    }

    fn check_readouts(drawn: &[String]) {
        // §G8 "Readouts: latent `z`, `α, β`, masses, `E · L_z`, outcome, F₂ word, round-trip error, gauge error".
        for want in [
            "latent z", "α", "β", "masses", "E", "L_z", "outcome", "F₂", "round", "gauge",
        ] {
            assert!(
                drawn.iter().any(|t| t.contains(want)),
                "the Inspector draws no `{want}` readout: {drawn:?}"
            );
        }
    }

    #[test]
    fn mock_windows_inspector_draws_the_g8_readouts() {
        let (app, _, drawn) = inspector_on_an_orbit();
        assert!(
            app.windows.inspector.sample.is_some(),
            "the Inspector opened on no orbit"
        );
        check_readouts(&drawn);
        // Control: the Inspector opened on no orbit draws no readouts.
        let (mut app, mut h) = fresh();
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Inspector, None);
        settle(&mut h, &mut app);
        let rect = app
            .keyboard
            .place_of(crate::windows::entry(Window::Inspector).scope)
            .expect("placed")
            .rect;
        let empty: Vec<String> = names_in(&names(&mut h, &mut app), rect)
            .into_iter()
            .map(|n| n.name)
            .collect();
        rejects("the Inspector with no IC", || check_readouts(&empty));
    }

    /// A sample with the three bodies' paths `bodies` over `path_t`, its masses equal (`z[6] = z[7] = 0`, so the mass block
    /// sits at the simplex's centre).
    fn sample_with(bodies: [Vec<[f64; 2]>; 3], path_t: f64) -> engine::contract::sample::Sample {
        engine::contract::sample::Sample {
            at: [0.5, 0.5],
            ic: [0.0; 8],
            fate: None,
            t_end: None,
            ftle: Some(0.0),
            e0: -1.0,
            f2_word: String::new(),
            substeps: 0,
            min_separation: 1.0,
            energy_drift: 1e-6,
            path_t,
            shape: vec![[0.0, 0.0]; 3],
            bodies,
        }
    }

    #[test]
    fn inspector_l_z_and_masses_on_a_known_answer() {
        use crate::windows::inspector::{l_z, masses};
        // Equal masses from the mass block's centre, on the simplex.
        let free = |v0: f64| {
            sample_with(
                [
                    vec![[0.0, 1.0], [v0, 1.0], [2.0 * v0, 1.0]],
                    vec![[0.0, -1.0], [-1.0, -1.0], [-2.0, -1.0]],
                    vec![[0.0, 0.0]; 3],
                ],
                2.0,
            )
        };
        let m = masses(&free(1.0));
        assert!(
            m.iter().all(|x| (x - 1.0 / 3.0).abs() < 1e-12),
            "equal masses at the mass block's centre: {m:?}"
        );
        // L_z = Σ m (x v_y − y v_x): body 0 at (0, 1) moving +x at 1, body 1 at (0, −1) moving −x at 1, body 2 at rest;
        // each contributes −m, so L_z = −2/3. Free bodies keep their L_z, so any step of the path gives it.
        let check = |got: f64| assert!((got + 2.0 / 3.0).abs() < 1e-12, "L_z {got}, expected −2/3");
        check(l_z(&free(1.0)));
        // Control: body 0 moving −x cancels body 1, so L_z = 0, which the check rejects.
        let reversed = l_z(&free(-1.0));
        assert!(reversed.abs() < 1e-12, "the reversed L_z {reversed}");
        rejects("L_z of the reversed orbit", || check(reversed));
    }

    #[test]
    fn inspector_l_z_on_a_two_point_path() {
        use crate::windows::inspector::l_z;
        // Two points are one step, enough for a velocity: body 0 at (0, 1) moving +x at 1, body 1 at (0, −1) moving −x
        // at 1, body 2 at rest, masses equal; L_z = Σ m (x v_y − y v_x) = −2/3, as on the three-point path.
        let two = sample_with(
            [
                vec![[0.0, 1.0], [1.0, 1.0]],
                vec![[0.0, -1.0], [-1.0, -1.0]],
                vec![[0.0, 0.0]; 2],
            ],
            1.0,
        );
        let check = |got: f64| {
            assert!(
                (got + 2.0 / 3.0).abs() < 1e-12,
                "L_z on a two-point path {got}, expected −2/3"
            )
        };
        check(l_z(&two));
        // Control: an L_z that takes two points as too few (0) fails the check.
        rejects("an L_z of 0 on a two-point path", || check(0.0));
    }
}
