//! Listen in the app: the synthesis allocates nothing in its callback, a hover's run is analysed on the real engine's `computeIC` and shows as labels and values, and the window is there only while
//! listen is on. Audio output itself is not tested. gui's tests have no route to `negative_control!` (`support`'s
//! note), so each check also runs on an input it must reject, through `rejects`.
//!
//! Pass criteria, fixed before the first run:
//! - **No allocation**: 300 callbacks of 512 frames make no allocation: a chord through every effect, a follow track in
//!   its place, its instrument changed, beats, and every event.
//! - **Real engine**: the default start's IC at the cursor point, marched by `computeIC`, voices at least one line.
//! - **Window**: with listen on the frame names "Listen" and its rows; with it off, neither.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use eframe::egui::{self, Event};
use engine::contract::sim_config::SimConfig;

use super::support::{click_scope, frame_texts, headless, real_app, rejects, rejects_with};
use crate::capture::hover_point;
use crate::listen::graph::recipes::Instrument;
use crate::listen::graph::scene::{Effects, Lines, Play, Scene, Shared, Voicer};
use crate::listen::graph::shots::Shot;
use crate::listen::voicing::Voicing;
use crate::listen::{note, Listen};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

/// Notes an allocation of `bytes` on this thread.
fn note_size(bytes: usize) {
    let _ = LARGEST.try_with(|l| l.set(l.get().max(bytes)));
}

// SAFETY: every call forwards to `System`, which upholds `GlobalAlloc`'s contract.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|c| c.set(c.get() + 1));
        note_size(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|c| c.set(c.get() + 1));
        note_size(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The bytes of the largest single allocation `op` makes on this thread, granted or refused.
pub(super) fn largest_allocation(op: impl FnOnce()) -> usize {
    LARGEST.set(0);
    op();
    LARGEST.get()
}

fn allocations(op: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    op();
    ALLOCATIONS.with(Cell::get) - before
}

/// The allocations of 300 callbacks, the setup not counted; `extra` runs in each.
fn run_callbacks(extra: impl Fn(usize)) -> usize {
    let shared = Arc::new(Shared::default());
    let mut voicer = Voicer::new(48_000.0, shared.clone());
    let mut out = vec![0.0f32; 1024];
    let mut lines = Lines::NONE;
    for hz in [220.0, 330.0, 440.0] {
        lines.push(hz, 0.1, 0.5);
    }
    let chord = Scene {
        instrument: Instrument::named("supersaw").unwrap(),
        play: Play::Chord {
            serial: 1,
            loud: 1.0,
        },
        lines,
        fade: 0.1,
        volume: 0.6,
        effects: Effects {
            wet: 0.4,
            cents: 50.0,
            bits: 6,
            width: 1.5,
        },
    };
    let follow = Scene {
        play: Play::Follow,
        ..chord
    };
    let shots = [
        Shot::Close([0, 1], 0.5),
        Shot::Collision(None),
        Shot::Escape(None),
        Shot::Syzygy(1),
    ];
    let n = allocations(|| {
        for i in 0..300 {
            match i {
                0 => shared.tell(&chord, false, []),
                100 => shared.tell(&follow, false, []),
                200 => {
                    let harp = Instrument::named("harp").unwrap();
                    let struck = Scene {
                        instrument: harp,
                        ..follow
                    };
                    shared.tell(&struck, false, []);
                    shared.tell(&struck, true, shots.map(|s| (s, 0.8)));
                }
                _ => {}
            }
            voicer.fill(&mut out, 2);
            extra(i);
        }
    });
    assert!(out.iter().any(|x| *x != 0.0), "the callback is silent");
    assert_eq!(voicer.graph.shots.fired, 4);
    n
}

#[test]
fn listen_callback_allocates_nothing() {
    let n = run_callbacks(|_| {});
    assert_eq!(n, 0, "the audio callback allocated {n} times");
    rejects("a callback that allocates", || {
        let n = run_callbacks(|i| drop(std::hint::black_box(vec![i; 4])));
        assert_eq!(n, 0, "the audio callback allocated {n} times");
    });
}

#[test]
fn listen_names_a_pitch() {
    assert!(note(220.0).starts_with("A3 +0¢"), "{}", note(220.0));
    assert!(note(261.63).starts_with("C4"), "{}", note(261.63));
    rejects("a semitone up", || {
        assert!(note(233.08).starts_with("A3"), "{}", note(233.08))
    });
}

fn real_sim() -> SimConfig {
    crate::real::start().0
}

fn wait(listen: &mut Listen, sim: &SimConfig, at: [f64; 2]) {
    let begun = std::time::Instant::now();
    loop {
        listen.update(true, Some(at), sim, None);
        if !listen.busy() || begun.elapsed().as_secs() > 120 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn listen_hover_run_on_the_real_engine() {
    let sim = real_sim();
    let mut listen = Listen::new();
    wait(&mut listen, &sim, [0.57, 0.55]);
    let rows = listen.rows(None);
    println!("{rows:#?}");
    let has = |label: &str| rows.iter().any(|(l, _)| *l == label);
    assert!(
        has("t_c") && has("Octave shift") && has("Entropy"),
        "no analysis in {rows:?}"
    );
    // What sounds is the run's chord, each line at its level and the volume.
    let check_sounding = |volume: f64| {
        let now = listen.sounding().expect("the run at the cursor is silent");
        assert_eq!(now.run.at, [0.57, 0.55]);
        let chord = now.run.listening.sound(None);
        assert_eq!(now.lines.n, chord.lines.len());
        for ((hz, level, pan), line) in now.lines.iter().zip(&chord.lines) {
            let want = line.weight * chord.level * volume;
            assert!((f64::from(hz) / line.hz - 1.0).abs() < 1e-6);
            assert!((f64::from(pan) - line.pan).abs() < 1e-6);
            assert!(
                (f64::from(level) / want - 1.0).abs() < 1e-5,
                "a line sounds at {level}, not {want}"
            );
        }
    };
    check_sounding(listen.volume);
    rejects_with("another volume", "a line sounds at", || check_sounding(1.0));
    listen.update(false, None, &sim, None);
    assert!(listen.sounding().is_none(), "sounding while off");
    rejects("a run that never arrived", || {
        let mut idle = Listen::new();
        let rows = idle.rows(None);
        assert!(
            rows.iter().any(|(l, _)| *l == "t_c"),
            "no analysis in {rows:?}"
        );
        idle.update(false, None, &sim, None);
    });
}

#[test]
fn listen_window_shows_with_listen_on_only() {
    let mut app = real_app();
    let mut h = headless();
    for _ in 0..4 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let layout = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT);
    let off = frame_texts(&mut h, &mut app);
    assert!(
        !off.iter().any(|t| t == "Listen"),
        "the window is up with listen off: {off:?}"
    );
    // The Trajectory panel's own listen button, clicked where it is drawn.
    assert!(!app.trajectory.listen);
    click_scope(&mut h, &mut app, crate::explore::trajectory::LISTEN);
    assert!(
        app.trajectory.listen,
        "the panel's listen button did not turn listen on"
    );
    let at = hover_point(layout.figure);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
    let on = frame_texts(&mut h, &mut app);
    assert!(
        on.iter().any(|t| t == "Listen")
            && on.iter().any(|t| t == "Output")
            && on.iter().any(|t| t == "loudness")
            && on.iter().any(|t| t == "reset"),
        "no Listen window: {on:?}"
    );
    let missing = |shown: &[String]| -> Vec<&str> {
        let labels = crate::listen::voicing_view::LABELS.into_iter();
        labels.filter(|l| !shown.iter().any(|t| t == l)).collect()
    };
    assert_eq!(missing(&on), Vec::<&str>::new(), "controls not shown");
    assert!(on.iter().any(|t| t == "Sine (pure)"), "no instrument shown");
    // The readouts lengthen as the run lands: measure and scroll after it.
    let start = std::time::Instant::now();
    while app.listen.analysed.is_none() {
        assert!(start.elapsed().as_secs() < 50, "no run landed");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = h.frame(&mut app, Vec::new());
    }
    // With the controls first, all of the sound's own are in the window unscrolled.
    app.listen.controls_first = true;
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let names = super::support::names(&mut h, &mut app);
    let mine =
        |n: &&crate::headless::Name| crate::listen::voicing_view::LABELS.contains(&n.name.as_str());
    let label = |name: &str| {
        names
            .iter()
            .find(|n| n.name == name && n.rect.is_some())
            .unwrap()
            .rect
    };
    let left = label("instrument").unwrap()[0];
    let scale = f64::from(crate::capture::PIXELS_PER_POINT);
    let (edge, foot) = (layout.trajectory.left(), layout.trajectory.bottom());
    let (edge, foot) = (f64::from(edge) * scale, f64::from(foot) * scale);
    let mine: Vec<[f64; 4]> = names.iter().filter(mine).filter_map(|n| n.rect).collect();
    let low = mine.iter().fold(0.0, |low, r| r[3].max(low));
    assert!(
        low > 0.0 && low < foot,
        "a control ends at {low}, the window at {foot}"
    );
    // A window wider than the panel is pushed left, under the figure.
    let check_inside = |left: f64| {
        assert!(left >= edge, "the labels start at {left}, left of {edge}");
    };
    check_inside(left);
    rejects_with("a window pushed over the figure", "left of", || {
        check_inside(left - 40.0);
    });
    app.listen.controls_first = false;
    // `reset` puts the sound's own controls back too.
    let opens = Voicing::default();
    app.listen.voicing.instrument = Instrument::named("gong").unwrap();
    app.listen.voicing.crush.on = true;
    let on = frame_texts(&mut h, &mut app);
    assert!(on.iter().any(|t| t == "Gong"), "no instrument shown");
    // The button is under the controls: the wheel over the window brings it up.
    let over = layout.trajectory.center() + egui::vec2(0.0, 60.0);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(over)]);
    for _ in 0..30 {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = h.frame(&mut app, vec![wheel]);
    }
    for _ in 0..30 {
        let _ = h.frame(&mut app, Vec::new());
    }
    // The window's own reset, in line with its labels: other panels have one each.
    let names = super::support::names(&mut h, &mut app);
    let of = |n: &&crate::headless::Name, name: &str| n.name == name && n.rect.is_some();
    let label = names.iter().find(|n| of(n, "instrument")).unwrap();
    let left = label.rect.unwrap()[0];
    let r = names.iter().filter(|n| of(n, "reset"));
    let r = r.filter_map(|n| n.rect).find(|r| r[0] == left).unwrap();
    let middle = |a: f64, b: f64| ((a + b) / 2.0 / scale) as f32;
    let button = egui::pos2(middle(r[0], r[2]), middle(r[1], r[3]));
    assert!(
        button.y < layout.trajectory.bottom(),
        "reset is out of sight"
    );
    for events in crate::capture::click(button) {
        let _ = h.frame(&mut app, events);
    }
    assert_eq!(app.listen.voicing, opens, "reset left the voicing");
    rejects("labels of a window that is not up", || {
        assert_eq!(missing(&off), Vec::<&str>::new(), "controls not shown");
    });
    rejects("listen off read as on", || {
        assert!(
            off.iter().any(|t| t == "Listen"),
            "the window is up with listen off"
        );
    });
}

/// Every glyph the window draws is in the app's font: a missing one draws as a box ("F□5" for a sharp sign).
fn undrawn(texts: &[String]) -> Vec<char> {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let font = eframe::egui::FontId::proportional(14.0);
    let mut bad: Vec<char> = texts
        .iter()
        .flat_map(|t| t.chars())
        .filter(|c| !ctx.fonts_mut(|f| f.has_glyph(&font, *c)))
        .collect();
    bad.sort_unstable();
    bad.dedup();
    bad
}

#[test]
fn listen_window_draws_every_glyph_it_can_show() {
    let sim = real_sim();
    let mut listen = Listen::new();
    let mut texts: Vec<String> = Vec::new();
    let mut gather = |listen: &Listen, head: Option<f64>| {
        for (label, value) in listen.rows(head) {
            texts.push(label.to_string());
            texts.extend(value.lines().map(str::to_string));
        }
    };
    gather(&listen, None);
    wait(&mut listen, &sim, [0.57, 0.55]);
    gather(&listen, None);
    gather(&listen, Some(3.0));
    // Every note name, at the extremes of the pitch fit and both signs of the cents.
    for step in 0..120 {
        let hz = 110.0 * libm::pow(2.0, f64::from(step) / 12.0 + 0.013);
        texts.push(note(hz));
        texts.push(note(hz * 0.99));
    }
    texts.extend(crate::listen_view::texts());
    texts.push(listen.output_line());
    let bad = undrawn(&texts);
    assert!(bad.is_empty(), "no glyph for {bad:?} in the window's texts");
    rejects("a sharp sign the font lacks", || {
        let bad = undrawn(&["F\u{266F}5".to_string()]);
        assert!(bad.is_empty(), "no glyph for {bad:?}");
    });
}

// --- Defaults: the app starts where the proof of concept starts -------------------------------------------------

/// The proof of concept's initial value of control `id`: a range's `value`, a select's `selected` option, a checkbox's
/// `checked` as "1" or "0".
fn poc_default(html: &str, id: &str) -> String {
    let at = html
        .find(&format!("id=\"{id}\""))
        .unwrap_or_else(|| panic!("no control {id} in the proof of concept"));
    let tag_end = html[at..].find('>').unwrap() + at;
    let tag = &html[at..tag_end];
    if tag.contains("type=\"checkbox\"") || html[..at].ends_with("type=\"checkbox\" ") {
        return if tag.contains("checked") { "1" } else { "0" }.into();
    }
    if let Some(v) = tag.find("value=\"") {
        let rest = &tag[v + 7..];
        return rest[..rest.find('"').unwrap()].to_string();
    }
    // A select: its `selected` option, within the select's own element.
    let end = html[at..].find("</select>").unwrap() + at;
    let body = &html[at..end];
    let sel = body
        .find(" selected")
        .unwrap_or_else(|| panic!("{id} selects nothing"));
    let head = &body[..sel];
    let v = head.rfind("value=\"").unwrap();
    let rest = &head[v + 7..];
    rest[..rest.find('"').unwrap()].to_string()
}

fn check_defaults(listen: &Listen, html: &str) {
    use engine::inspector::sonify::{Channels, Listen as Mode, Loudness, Signal, WindowKind};
    let s = &listen.settings;
    let num = |id: &str| poc_default(html, id).parse::<f64>().unwrap();
    let table: [(&str, String, String); 12] = [
        ("svol", num("svol").to_string(), listen.volume.to_string()),
        ("smin", num("smin").to_string(), s.min_level.to_string()),
        ("smax", num("smax").to_string(), s.max_level.to_string()),
        ("swin", num("swin").to_string(), s.fixed.to_string()),
        (
            "speaks",
            num("speaks").to_string(),
            (s.voices as f64).to_string(),
        ),
        ("shor", num("shor").to_string(), listen.horizon.to_string()),
        ("sref", num("sref").to_string(), s.f_ref.to_string()),
        (
            "sfit",
            poc_default(html, "sfit"),
            if s.fit { "1" } else { "0" }.into(),
        ),
        (
            "sloud",
            poc_default(html, "sloud"),
            match s.loudness {
                Loudness::Follows => "move",
                Loudness::Normalised => "norm",
            }
            .into(),
        ),
        (
            "smode",
            poc_default(html, "smode"),
            match s.listen {
                Mode::Follow => "follow",
                Mode::WholeRun => "whole",
            }
            .into(),
        ),
        (
            "swmode",
            poc_default(html, "swmode"),
            match s.window {
                WindowKind::FixedCentred => "fixed",
                WindowKind::Grows => "grow",
                WindowKind::GrowsLastHalf => "half",
            }
            .into(),
        ),
        (
            "ssig and schan",
            format!(
                "{} {}",
                poc_default(html, "ssig"),
                poc_default(html, "schan")
            ),
            format!(
                "{} {}",
                match s.signal {
                    Signal::AnglesRotation => "rot",
                    Signal::AnglesOnly => "angles",
                    Signal::ShapeVector => "vector",
                },
                match s.channels {
                    Channels::Winding => "wind",
                    Channels::Stereo => "stereo",
                    Channels::Mono => "mono",
                }
            ),
        ),
    ];
    for (id, poc, app) in table {
        assert_eq!(
            poc, app,
            "{id}: the proof of concept starts at {poc}, the app at {app}"
        );
    }
}

#[test]
fn listen_starts_at_the_proof_of_concepts_defaults() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/gui/reference/trace/trace_sound.html");
    let html = std::fs::read_to_string(&path).unwrap();
    check_defaults(&Listen::new(), &html);
    rejects("a volume the proof of concept does not start at", || {
        let mut l = Listen::new();
        l.volume = 0.8;
        check_defaults(&l, &html);
    });
    rejects("a shorter horizon", || {
        let mut l = Listen::new();
        l.horizon = 20.0;
        check_defaults(&l, &html);
    });
}

/// The peak chips of the spectrum, the proof of concept's way: harmonics a chip's width apart (720, 1440, 2160, 2880 Hz
/// on the real run) get chips that never overlap and stay inside the plot. The control places every chip level with
/// its dot, as a placement that ignores its neighbours would, and those do overlap.
#[test]
fn spectrum_peak_chips_never_overlap() {
    use crate::listen_view::peak_chips;
    use eframe::egui::{pos2, Rect};
    let plot = Rect::from_min_max(pos2(40.0, 32.0), pos2(500.0, 150.0));
    let dots = [
        pos2(300.0, 40.0),
        pos2(360.0, 45.0),
        pos2(420.0, 52.0),
        pos2(480.0, 58.0),
    ];
    let widths = [78.0; 4];
    let height = 12.0;
    let overlap =
        |chips: &[Rect]| (0..chips.len()).any(|i| (0..i).any(|j| chips[i].intersects(chips[j])));
    let chips = peak_chips(&dots, &widths, plot, height);
    assert_eq!(chips.len(), 4);
    assert!(!overlap(&chips), "{chips:?}");
    assert!(
        !chips.iter().any(|c| dots.iter().any(|d| c.contains(*d))),
        "a chip covers a dot"
    );
    assert!(chips
        .iter()
        .all(|c| c.left() >= plot.left() && c.right() <= plot.right()));
    let naive: Vec<Rect> = dots
        .iter()
        .zip(widths)
        .map(|(d, w)| {
            Rect::from_min_size(pos2(d.x + 6.0, d.y - height), eframe::egui::vec2(w, height))
        })
        .collect();
    rejects("level chips overlap", || assert!(!overlap(&naive)));
}

/// Listen settled on a hover point, then `edit` applied to its sim and the same point hovered: whether it asked again.
fn listen_asks_again(edit: impl FnOnce(&mut SimConfig)) -> bool {
    let mut sim = real_sim();
    sim.horizon.t = 4.0;
    let mut listen = Listen::new();
    wait(&mut listen, &sim, [0.57, 0.55]);
    assert!(!listen.busy(), "the first run did not land");
    edit(&mut sim);
    listen.update(true, Some([0.57, 0.55]), &sim, None);
    listen.busy()
}

#[test]
fn listen_a_tau_edit_asks_nothing() {
    assert!(
        !listen_asks_again(|s| s.quality.tau = 0.5),
        "a tau edit asked Listen's run again"
    );
    super::support::rejects_with(
        "a horizon edit",
        "a tau edit asked Listen's run again",
        || {
            assert!(
                !listen_asks_again(|s| s.horizon.t = 3.0),
                "a tau edit asked Listen's run again"
            );
        },
    );
}
