//! Listen in the app: the synthesis allocates nothing in its callback, a hover's run is analysed on the real engine's `computeIC` and shows as labels and values, and the window is there only while
//! listen is on. Audio output itself is not tested. gui's tests have no route to `negative_control!` (`support`'s
//! note), so each check also runs on an input it must reject, through `rejects`.
//!
//! Pass criteria, fixed before the first run:
//! - **No allocation**: 300 callbacks of 512 frames make no allocation: a chord through every effect, a follow track in
//!   its place, its instrument changed, beats, and every event.
//! - **Real engine**: the default start's IC at the cursor point, marched by `computeIC`, voices at least one line.
//! - **Window**: with listen on the frame shows its rows and controls; with it off, neither.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Event};
use engine::contract::interface::EngineInterface;
use engine::contract::sim_config::SimConfig;
use engine::quadtree::device::Device;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};

use super::support::{click_scope, frame_texts, headless, real_app, rejects, rejects_with};
use crate::capture::hover_point;
use crate::listen::graph::recipes::Instrument;
use crate::listen::graph::scene::{Effects, Lines, Play, Scene, Shared, Voicer, Voices};
use crate::listen::graph::shots::Shot;
use crate::listen::graph::Graph;
use crate::listen::known::{Known, Sweep};
use crate::listen::output::Output;
use crate::listen::run::Heard;
use crate::listen::view::note;
use crate::listen::voicing::Voicing;
use crate::listen::{spectrogram, Frame, Listen, Source, DWELL, STOPPED};
use crate::real::orbits::Site;
use crate::side::EngineSide;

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
    assert_eq!(shared.voices().iter().count(), 3, "the voices not written");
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

/// The start under `at`, as a cursor held there sends it.
fn under(sim: &SimConfig, at: [f64; 2]) -> Source {
    Source {
        start: engine::inspector::sonify::start_at(sim, at).expect("a start"),
        budget: None,
        held: false,
        at,
    }
}

fn frame<'a>(sim: &'a SimConfig, source: Option<Source>, now: f64) -> Frame<'a> {
    Frame {
        on: true,
        source,
        sim,
        site: Some(site(sim)),
        head: None,
        now,
        idle: true,
    }
}

/// The figure over the sim's own plane, drawn 500 points wide.
fn site(sim: &SimConfig) -> Site {
    (sim.keyed(), 1.0 / 256.0, [-2.0, -2.0, 2.0, 2.0])
}

/// Frames at the time `now` until `done`, or two minutes.
fn frames_until(
    listen: &mut Listen,
    sim: &SimConfig,
    source: Option<Source>,
    now: f64,
    done: impl Fn(&Listen) -> bool,
) {
    let begun = std::time::Instant::now();
    loop {
        listen.update(frame(sim, source, now));
        if done(listen) {
            return;
        }
        assert!(begun.elapsed().as_secs() < 120, "the run never came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn wait(listen: &mut Listen, sim: &SimConfig, at: [f64; 2]) {
    let source = Some(under(sim, at));
    listen.update(frame(sim, source, 0.0));
    frames_until(listen, sim, source, 0.0, |l| !l.pending());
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
        has("t_c") && has("Pitch") && has("Entropy"),
        "no analysis in {rows:?}"
    );
    // What sounds is the run's chord, each line at its level and the volume.
    let check_told = |volume: f64| {
        let scene = listen.told().scene;
        let Play::Chord { loud, .. } = scene.play else {
            panic!("the run at the cursor is silent: {rows:?}");
        };
        let chord = listen.sound(None);
        assert!(!chord.lines.is_empty(), "no line in {rows:?}");
        assert_eq!(scene.lines.n, chord.lines.len());
        for ((hz, level, pan), line) in scene.lines.iter().zip(&chord.lines) {
            let want = line.weight * chord.level * volume;
            let level = level * loud * scene.volume;
            assert!((f64::from(hz) / line.hz - 1.0).abs() < 1e-6);
            assert!((f64::from(pan) - line.pan).abs() < 1e-6);
            assert!(
                (f64::from(level) / want - 1.0).abs() < 1e-5,
                "a line is told at {level}, not {want}"
            );
        }
    };
    check_told(listen.volume);
    rejects_with("another volume", "a line is told at", || check_told(1.0));
    let mut off = frame(&sim, None, 0.0);
    off.on = false;
    listen.update(off);
    assert_eq!(
        listen.told().scene.play,
        Play::Nothing,
        "sounding while off"
    );
    rejects("a run that never arrived", || {
        let rows = Listen::new().rows(None);
        assert!(
            rows.iter().any(|(l, _)| *l == "t_c"),
            "no analysis in {rows:?}"
        );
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
        !off.iter().any(|t| t == "loudness"),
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
        on.iter().any(|t| t == "Output")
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
    // The readouts lengthen as a run lands: measure and scroll after it. No figure is drawn here to trace one from.
    horizon(&mut app, &mut h, 20.0);
    app.listen.known = Some(Known::Eight);
    let start = std::time::Instant::now();
    while app.listen.heard.is_none() || app.listen.busy() {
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
            off.iter().any(|t| t == "loudness"),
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
    gather(&listen, Some(0.5));
    gather(&listen, Some(1e6));
    let heard = listen.heard.as_ref().expect("a run");
    let read = &heard.read.listening;
    for (a, whole) in [(&read.whole, true), (&read.frames[3].1, false)] {
        texts.push(crate::listen::spectrum::title(read, a, whole));
    }
    // Every note name, at the extremes of the pitch fit and both signs of the cents.
    for step in 0..120 {
        let hz = 110.0 * libm::pow(2.0, f64::from(step) / 12.0 + 0.013);
        texts.push(note(hz));
        texts.push(note(hz * 0.99));
    }
    texts.extend(crate::listen::view::texts());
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
    use crate::listen::spectrum::peak_chips;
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
    assert!(!listen.pending(), "the first run did not land");
    let source = Some(under(&sim, [0.57, 0.55]));
    edit(&mut sim);
    listen.update(frame(&sim, source, 0.0));
    listen.pending()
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

// --- The longer run (`listen_dwell`) ---------------------------------------------------------------------------------
//
// Pass criteria, fixed before the first run. The map's horizon is 20, Listen's 60, the runs the figure-eight (bounded),
// one its event ends before 20 and one that parts without stopping; each is made on the thread and in frame slices.
// - **Held, it goes on**: 0.27 s after the start came nothing past the map's horizon is asked for; from 0.28 s it is, and
//   a pin asks for it in the first frame after its first run landed.
// - **In one frame**: in the frame the scene told first changes to the longer run's, its line is there, of the same march,
//   reaching past t = 59; in every frame before, neither is. The fade is 260 ms.
// - **It is the same run going on**: the longer run's samples begin with the shorter one's.
// - **An ended run is not extended**, however long it is held.
// - **A cursor that moves on cancels it**: no longer run of the start it left is ever heard.
// - **The map**: in the app, the cursor held until its run has gone on and a second more, no quad is asked for and the
//   sim state is the same.

/// What a frame shows of Listen: how far the sound's run went, and how far its line does.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    sound: f64,
    line: Option<f64>,
}

fn shown(listen: &Listen) -> Option<Shown> {
    let heard = listen.heard.as_ref()?;
    Some(Shown {
        sound: heard.read.listening.t_end,
        line: listen
            .line()
            .and_then(|(_, _, line)| line.marks.last().map(|m| m.0)),
    })
}

/// Fails unless every frame's sound is of the run its line is, past the map's horizon `t`.
fn check_together(frames: &[Shown], t: f64) {
    for shown in frames {
        let (heard, drawn) = (
            shown.sound > t + 0.5,
            shown.line.is_some_and(|l| l > t + 0.5),
        );
        assert!(
            heard == drawn,
            "the sound and the trace are not of one run: {shown:?}"
        );
    }
    let last = frames.last().expect("frames");
    assert!(last.sound > 59.0, "the run did not go on: {last:?}");
}

fn known(which: Known) -> Source {
    Source {
        start: which.start(),
        budget: None,
        held: false,
        at: [0.5; 2],
    }
}

fn twenty() -> SimConfig {
    let mut sim = real_sim();
    sim.horizon.t = 20.0;
    sim
}

/// The frames from the first run's landing to the longer one's, the start `held` or dwelt on.
fn goes_on(mut listen: Listen, held: bool) -> Vec<Shown> {
    let sim = twenty();
    let source = Some(Source {
        held,
        ..known(Known::Eight)
    });
    // Held or not, the first run is asked for first: what ends it is not known before.
    listen.update(frame(&sim, source, 5.0));
    let far = |l: &Listen| shown(l).is_some_and(|s| s.sound > 20.5);
    frames_until(&mut listen, &sim, source, 5.0, |l| l.heard.is_some());
    let short = listen.heard.clone().expect("a run");
    assert!(short.bounded() && !short.onward());
    let mut frames = vec![shown(&listen).unwrap()];
    if !held {
        listen.update(frame(&sim, source, 5.0 + DWELL - 0.01));
        assert!(!listen.pending(), "it went on before the dwell");
        assert!(listen.busy(), "no frame is asked for at the dwell's end");
    }
    let now = if held { 5.0 } else { 5.0 + DWELL + 1e-9 };
    listen.update(frame(&sim, source, now));
    assert!(listen.pending(), "it was not asked to go on");
    let before = listen.told().scene;
    while !far(&listen) {
        frames.push(shown(&listen).unwrap());
        assert_eq!(listen.told().scene, before, "the sound changed first");
        listen.update(frame(&sim, source, now));
        std::thread::sleep(std::time::Duration::from_micros(200));
        assert!(frames.len() < 200_000, "the longer run never came");
    }
    frames.push(shown(&listen).unwrap());
    let after = listen.told().scene;
    let serial = |scene: &Scene| match scene.play {
        Play::Chord { serial, .. } => serial,
        play => panic!("no chord: {play:?}"),
    };
    assert_ne!(serial(&after), serial(&before), "the sound did not change");
    assert_eq!(after.fade, 0.260);
    let long = listen.heard.clone().expect("a run");
    let n = short.marched.run.t.len() - 1;
    assert!(
        long.marched.run.r[..n] == short.marched.run.r[..n],
        "the longer run is another run"
    );
    // The cursor gone, it is still the run shown.
    listen.update(frame(&sim, None, now + 1.0));
    assert!(!listen.pending() && far(&listen));
    frames
}

/// Whether the run of `source`, held a minute, was asked to go on past the first that landed.
fn asked_on(source: Source) -> bool {
    let sim = twenty();
    let mut listen = Listen::new();
    frames_until(&mut listen, &sim, Some(source), 0.0, |l| l.heard.is_some());
    listen.update(frame(&sim, Some(source), 60.0));
    listen.pending() || listen.heard.as_ref().unwrap().onward()
}

/// Burrau's triangle at three tenths of its size, whose bodies collide well before t = 20.
fn ended_start() -> Source {
    let mut source = known(Known::Burrau);
    source.start.r = source.start.r.map(|r| r.map(|x| 0.3 * x));
    source
}

/// A start of the default map whose bodies part before t = 20, by an event its march does not stop at.
fn parted_start() -> Source {
    under(&twenty(), [0.57, 0.55])
}

#[test]
fn listen_dwell() {
    for held in [false, true] {
        for listen in [Listen::new(), Listen::in_frames()] {
            check_together(&goes_on(listen, held), 20.0);
        }
    }
    let check_ended = |source: Source| {
        assert!(!asked_on(source), "a run its event ended was sent on");
    };
    for ended in [ended_start(), parted_start()] {
        check_ended(ended);
        check_ended(Source {
            held: true,
            ..ended
        });
    }
    rejects_with("a run that can go on", "was sent on", || {
        check_ended(known(Known::Eight))
    });
    rejects_with("the sound without the trace", "not of one run", || {
        let mut frames = goes_on(Listen::new(), true);
        frames.last_mut().unwrap().line = None;
        check_together(&frames, 20.0);
    });
}

/// The longest run heard of the first start, the cursor `moving` on once its longer run is asked for.
fn heard_after_leaving(mut listen: Listen, moving: bool) -> f64 {
    let sim = twenty();
    let source = known(Known::Eight);
    let first = Some(source);
    frames_until(&mut listen, &sim, first, 0.0, |l| l.heard.is_some());
    listen.update(frame(&sim, first, 1.0));
    assert!(listen.pending(), "it was not asked to go on");
    let next = if moving {
        Some(under(&sim, [0.57, 0.55]))
    } else {
        first
    };
    let mut longest = 0.0_f64;
    for _ in 0..600 {
        listen.update(frame(&sim, next, 1.1));
        let heard = listen.heard.as_ref().unwrap();
        if heard.key.start == source.start {
            longest = longest.max(heard.read.listening.t_end);
        }
        if !listen.pending() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    longest
}

#[test]
fn listen_dwell_cancelled() {
    let check = |longest: f64| assert!(longest < 20.5, "the run the cursor left went on");
    check(heard_after_leaving(Listen::new(), true));
    check(heard_after_leaving(Listen::in_frames(), true));
    rejects_with("a cursor that stays", "went on", || {
        check(heard_after_leaving(Listen::new(), false))
    });
}

/// Hears one run, changes the start or `f_ref` for a frame, then puts it back (`undone`) or leaves it, and goes on for
/// `wait`, or until something else is heard. Fails if what is heard at the end is not what was heard first; gives how
/// long that took.
fn check_undone(
    mut listen: Listen,
    moved: bool,
    undone: bool,
    wait: std::time::Duration,
) -> std::time::Duration {
    let sim = twenty();
    let first = Some(ended_start());
    frames_until(&mut listen, &sim, first, 0.0, |l| l.heard.is_some());
    let was = listen.settings;
    let heard = |l: &Listen| {
        let h = l.heard.as_ref().expect("a run");
        (h.key.start, h.read.listening.settings)
    };
    let asked = heard(&listen);
    assert!(asked.1 == was && !listen.pending());
    let source = if moved { Some(parted_start()) } else { first };
    if !moved {
        listen.settings.f_ref = 2.0 * was.f_ref;
    }
    listen.update(frame(&sim, source, 0.0));
    let source = if undone { first } else { source };
    if undone {
        listen.settings = was;
    }
    let begun = std::time::Instant::now();
    while begun.elapsed() < wait && heard(&listen) == asked {
        listen.update(frame(&sim, source, 0.0));
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    let took = begun.elapsed();
    assert!(
        heard(&listen) == asked,
        "what is heard is not what is asked for, {took:?} on"
    );
    took
}

/// A change put back before its run is made leaves the run heard as it was. Criterion, fixed before the first run: the
/// start and the settings heard are the ones asked for, five times as long after the change as its run takes to come
/// when the change is left, and a second at least. The change left in place is the control.
#[test]
fn listen_change_put_back() {
    for moved in [false, true] {
        for make in [Listen::new, Listen::in_frames] {
            let begun = std::time::Instant::now();
            let long = std::time::Duration::from_secs(60);
            rejects_with("a change left", "not what is asked for", || {
                check_undone(make(), moved, false, long);
            });
            let least = std::time::Duration::from_secs(1);
            check_undone(make(), moved, true, (5 * begun.elapsed()).max(least));
        }
    }
}

/// While the map computes, a run made in frame slices goes on by nothing; the run under the cursor is still made.
#[test]
fn listen_dwell_waits_for_the_map() {
    let sim = twenty();
    let run = |idle: bool| {
        let mut listen = Listen::in_frames();
        let source = Some(known(Known::Eight));
        let step = |listen: &mut Listen, now: f64| {
            listen.update(Frame {
                idle,
                ..frame(&sim, source, now)
            });
        };
        for _ in 0..20_000 {
            step(&mut listen, 0.0);
            if listen.heard.is_some() {
                break;
            }
        }
        assert!(listen.heard.is_some(), "the run under the cursor waited");
        for _ in 0..20_000 {
            step(&mut listen, 1.0);
            if !listen.pending() {
                break;
            }
        }
        listen.heard.unwrap().onward()
    };
    let check = |went_on: bool| assert!(!went_on, "it went on under a computing map");
    check(run(false));
    rejects_with("an idle map", "went on under", || check(run(true)));
}

// --- The spectrogram is display only (`listen_display_only`) ----------------------------------------------------------
//
// Pass criteria, fixed before the first run, on the figure-eight and a run of the map to t = 60:
// - What Listen voices, its whole analysis and every frame, is `Listening::of` the run alone, bit for bit, under every
//   window kind: nothing the picture does reaches it.
// - Each column's row is §11's formula worked out again from the frame's spectrum to 10⁻⁹, and blank exactly where its bin is
//   under 4 or past the last.
// - Each silence names its reason.

/// §11's formula, written out from the document.
fn contrast(mono: &[f32], df: f64, hz_per: f64) -> Vec<Option<f64>> {
    let rows = 240;
    let (lo, hi) = (30.0_f64.ln(), 6000.0_f64.ln());
    let raw: Vec<Option<f64>> = (0..rows)
        .map(|r| {
            let f = (lo + (hi - lo) * (1.0 - (f64::from(r) + 0.5) / f64::from(rows))).exp();
            let k = f / hz_per / df;
            let k0 = k.floor();
            if k0 < 4.0 || k0 as usize + 1 >= mono.len() {
                return None;
            }
            let (a, b) = (mono[k0 as usize], mono[k0 as usize + 1]);
            let m = f64::from(a) * (1.0 - (k - k0)) + f64::from(b) * (k - k0);
            Some(20.0 * m.max(f64::MIN_POSITIVE).log10())
        })
        .collect();
    let top = raw.iter().flatten().fold(f64::MIN, |a, b| a.max(*b));
    let raw: Vec<Option<f64>> = raw.iter().map(|v| v.map(|v| v.max(top - 90.0))).collect();
    (0..raw.len())
        .map(|r| {
            let near: Vec<f64> = (0..raw.len())
                .filter(|s| s.abs_diff(r) <= 16)
                .filter_map(|s| raw[s])
                .collect();
            let mean = near.iter().sum::<f64>() / near.len() as f64;
            raw[r].map(|db| ((db - mean + 3.0) / 14.0).clamp(0.0, 1.0).powf(0.8))
        })
        .collect()
}

fn check_column(got: &[Option<f64>], want: &[Option<f64>]) {
    assert_eq!(got.len(), want.len());
    for (r, (g, w)) in got.iter().zip(want).enumerate() {
        let same = match (g, w) {
            (Some(g), Some(w)) => (g - w).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        };
        assert!(same, "row {r} is {g:?}, not the formula's {w:?}");
    }
}

fn check_voiced(
    heard: &engine::inspector::sonify::Listening,
    alone: &engine::inspector::sonify::Listening,
) {
    assert!(heard == alone, "the picture reached what is voiced");
}

#[test]
fn listen_display_only() {
    use engine::inspector::sonify::{Listening, WindowKind};
    let sim = twenty();
    let mut listen = Listen::new();
    let mut seen = 0;
    for source in [known(Known::Eight), under(&sim, [0.57, 0.55])] {
        for window in [
            WindowKind::FixedCentred,
            WindowKind::Grows,
            WindowKind::GrowsLastHalf,
        ] {
            listen.settings.window = window;
            listen.update(frame(&sim, Some(source), 0.0));
            frames_until(&mut listen, &sim, Some(source), 0.0, |l| !l.pending());
            let heard = listen.heard.as_ref().expect("a run");
            let read = &heard.read.listening;
            check_voiced(read, &Listening::of(&heard.marched.run, &listen.settings));
            for (_, a) in read.frames.iter().step_by(3) {
                let m = &a.magnitudes;
                if m.mono.is_empty() {
                    continue;
                }
                let want = contrast(&m.mono, m.df, read.pitch.hz(1.0));
                check_column(&spectrogram::column(m, &read.pitch), &want);
                seen += 1;
            }
        }
    }
    assert!(seen > 50, "only {seen} columns");
    let heard = listen.heard.clone().expect("a run");
    let read = &heard.read.listening;
    let m = &read.frames[read.frames.len() / 2].1.magnitudes;
    // At a bin a semitone wide the low rows fall on the first four bins.
    let coarse = engine::inspector::sonify::Magnitudes {
        df: read.pitch.frequency(30.0),
        ..m.clone()
    };
    let column = spectrogram::column(&coarse, &read.pitch);
    check_column(&column, &contrast(&m.mono, coarse.df, read.pitch.hz(1.0)));
    let blank = column.iter().filter(|v| v.is_none()).count();
    assert!(blank > 0, "no row fell on the first four bins");
    rejects_with("the raw decibels drawn", "not the formula's", || {
        let raw: Vec<Option<f64>> = spectrogram::column(m, &read.pitch)
            .iter()
            .map(|v| v.map(|v| v + 0.01))
            .collect();
        check_column(&raw, &contrast(&m.mono, m.df, read.pitch.hz(1.0)));
    });
    rejects_with(
        "the contrast leaking into the lines",
        "what is voiced",
        || {
            let mut leaked = read.clone();
            let peak = &mut leaked.whole.mono[0].0;
            peak.weight *= spectrogram::column(m, &read.pitch)
                .iter()
                .flatten()
                .fold(0.0, |a, b| a + b);
            check_voiced(&leaked, read);
        },
    );
}

fn state_row(listen: &Listen, head: Option<f64>) -> String {
    let rows = listen.rows(head);
    rows.iter()
        .find(|r| r.0 == "State")
        .expect("a state")
        .1
        .clone()
}

#[test]
fn listen_display_only_names_a_silence() {
    use engine::inspector::sonify::Signal;
    let sim = twenty();
    let say = |source: Source, signal: Signal, head: Option<f64>| {
        let mut listen = Listen::new();
        listen.settings.signal = signal;
        frames_until(&mut listen, &sim, Some(source), 0.0, |l| l.heard.is_some());
        // What sounded before the head's place dies away first.
        let begun = std::time::Instant::now();
        loop {
            listen.update(Frame {
                head,
                ..frame(&sim, Some(source), 0.0)
            });
            if !listen.moving() || begun.elapsed().as_secs() > 20 {
                return state_row(&listen, head);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let check = |state: &str, why: &str| {
        assert!(
            state.starts_with(why),
            "the state is {state:?}, not {why:?}"
        );
    };
    let angles = Signal::AnglesOnly;
    let rotation = Signal::AnglesRotation;
    check(
        &say(known(Known::Lagrange), angles, None),
        "silent: the shape does not move",
    );
    let ended = say(ended_start(), rotation, Some(19.9));
    check(&ended, "silent: the run ended at t = ");
    assert!(ended.contains(" by "), "no event in {ended:?}");
    let mut no_system = known(Known::Eight);
    no_system.start.degenerate = Some(1);
    check(&say(no_system, rotation, None), "silent: not a system");
    check(&say(known(Known::Eight), rotation, None), "sounding");
    rejects_with("a run that sounds", "the state is", || {
        check(
            &say(known(Known::Eight), rotation, None),
            "silent: the shape does not move",
        )
    });
}

// --- The known orbits and the sweep (`listen_known_orbits`) -----------------------------------------------------------
//
// Pass criteria, fixed before the first run:
// - Each orbit's start is §12's masses, positions and velocities to 10⁻¹⁵, its masses summing to 1 and its centre of mass
//   at rest at the origin to 10⁻¹⁵.
// - Its button pins it, and with no dwell the run goes on to Listen's horizon, or to its own end before that.
// - A sweep's points are §12's at every 60 ms to 10⁻¹², along the row it began on, held 2 % in from the edges; it is over
//   once across, or pressed again; and over a sweep in the app the engine is sent no `SetField`.

type Bodies = ([f64; 3], [[f64; 2]; 3], [[f64; 2]; 3]);

/// §12's digits.
fn in_the_document(known: Known) -> Bodies {
    let third = 1.0 / 3.0;
    let (rx, ry) = (0.97000436, 0.24308753);
    let s = 3.0_f64.sqrt().recip();
    let (vx, vy) = (-0.93240737 * s, -0.86473146 * s);
    let eight = |k: f64| {
        (
            [third; 3],
            [[-rx, ry], [rx, -ry], [0.0, 0.0]],
            [[-vx / 2.0 * k, -vy / 2.0], [-vx / 2.0, -vy / 2.0], [vx, vy]],
        )
    };
    match known {
        Known::Eight => eight(1.0),
        Known::EightPerturbed => eight(1.01),
        Known::Burrau => (
            [0.25, third, 5.0 / 12.0],
            [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
            [[0.0; 2]; 3],
        ),
        Known::Lagrange => {
            let h = 3.0_f64.sqrt() / 2.0;
            let w = (1.0 / (3.0 * 3.0_f64.sqrt())).sqrt();
            (
                [third; 3],
                [[1.0, 0.0], [-0.5, h], [-0.5, -h]],
                [[0.0, w], [-w * h, -0.5 * w], [w * h, -0.5 * w]],
            )
        }
    }
}

fn check_known(got: &engine::contract::sample::Start, (m, r, v): Bodies, balanced: bool) {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-15, "{a} is not the document's {b}");
    near(got.m.iter().sum(), 1.0);
    for i in 0..3 {
        near(got.m[i], m[i]);
        for k in 0..2 {
            near(got.r[i][k], r[i][k]);
            near(got.p[i][k], m[i] * v[i][k]);
        }
    }
    for k in 0..2 {
        near((0..3).map(|i| got.m[i] * got.r[i][k]).sum(), 0.0);
        if balanced {
            near((0..3).map(|i| got.p[i][k]).sum(), 0.0);
        }
    }
}

#[test]
fn listen_known_orbits() {
    for known in Known::ALL {
        // A push on one body moves the centre of mass.
        let balanced = known != Known::EightPerturbed;
        check_known(&known.start(), in_the_document(known), balanced);
    }
    rejects_with("a digit off", "is not the document's", || {
        let mut start = Known::Burrau.start();
        start.r[1][0] += 1e-8;
        check_known(&start, in_the_document(Known::Burrau), true);
    });
}

fn listening_app() -> (
    crate::app::App<crate::side::RealSide>,
    crate::headless::Headless,
) {
    let mut app = real_app();
    let mut h = headless();
    app.trajectory.listen = true;
    for _ in 0..4 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h)
}

fn horizon(
    app: &mut crate::app::App<crate::side::RealSide>,
    h: &mut crate::headless::Headless,
    t: f64,
) {
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::Horizon;
    app.side().engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
        no_history: false,
    });
    let _ = h.frame(app, Vec::new());
}

/// Frames until the run of `known` has gone as far as it goes, the button pressed.
fn check_pinned(known: Known, pressed: Known) {
    let (mut app, mut h) = listening_app();
    horizon(&mut app, &mut h, 20.0);
    app.listen.known = Some(pressed);
    let begun = std::time::Instant::now();
    loop {
        let _ = h.frame(&mut app, Vec::new());
        let there = app.listen.heard.as_ref().is_some_and(|heard| {
            heard.key.start == pressed.start() && heard.marched.run.t_end() > 54.0
        });
        if there {
            break;
        }
        assert!(begun.elapsed().as_secs() < 30, "{pressed:?} never came");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let pin = app.trajectory.pin.as_ref().expect("a pin");
    assert!(
        pin.sample.start == known.start(),
        "{known:?} was not the orbit pinned"
    );
}

#[test]
fn listen_known_orbits_pinned() {
    std::thread::scope(|s| {
        for known in Known::ALL {
            s.spawn(move || check_pinned(known, known));
        }
    });
    rejects_with("another button", "was not the orbit pinned", || {
        check_pinned(Known::Eight, Known::Lagrange)
    });
}

fn check_sweep(sweep: &Sweep, row: f64) {
    for k in 0..=166 {
        let now = 3.0 + 0.06 * f64::from(k);
        let at = sweep.at(now + 0.03).expect("under way");
        let want = 0.02 + 0.96 * 0.06 * f64::from(k) / 10.0;
        assert!(
            (at[0] - want).abs() < 1e-12 && (at[1] - row).abs() < 1e-12,
            "step {k} is at {at:?}, not ({want}, {row})"
        );
    }
    assert_eq!(sweep.at(13.2), None, "still under way past its time");
}

#[test]
fn listen_known_orbits_sweep() {
    check_sweep(&Sweep::begin(3.0, Some(0.3), 10.0), 0.3);
    check_sweep(&Sweep::begin(3.0, None, 10.0), 0.5);
    check_sweep(&Sweep::begin(3.0, Some(1.0), 10.0), 0.98);
    rejects_with("another row", "step 0 is at", || {
        check_sweep(&Sweep::begin(3.0, Some(0.4), 10.0), 0.3)
    });
}

/// Over a sweep in the app: the starts heard, with the sim and render states the engine holds unchanged unless `edited`.
fn check_sweep_in_the_app(edited: bool) {
    // The app's own opening view: along the skeleton state's middle row every point is one start.
    let (sim, render) = crate::real::start();
    let mut app = crate::app::App::new(
        crate::side::RealSide::new(sim, render),
        crate::capture::FORMAT,
    );
    let mut h = headless();
    app.trajectory.listen = true;
    horizon(&mut app, &mut h, 4.0);
    let held = |app: &mut crate::app::App<crate::side::RealSide>| {
        let snapshot = app.side().engine().snapshot();
        (snapshot.sim.clone(), snapshot.render.hover.clone())
    };
    let before = held(&mut app);
    app.listen.sweep_seconds = 3.0;
    app.listen.press_sweep();
    h.set_frame_step(0.004);
    let mut starts: Vec<engine::contract::sample::Start> = Vec::new();
    let begun = std::time::Instant::now();
    while starts.len() < 4 {
        let _ = h.frame(&mut app, Vec::new());
        assert!(
            app.listen.sweeping(),
            "it stopped after {} runs",
            starts.len()
        );
        if let Some(heard) = &app.listen.heard {
            if starts.last() != Some(&heard.key.start) {
                starts.push(heard.key.start);
            }
        }
        assert!(
            begun.elapsed().as_secs() < 60,
            "{} runs heard",
            starts.len()
        );
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    if edited {
        let edit = crate::explore::hover_label::hover_edit(Some([0.5, 0.5]));
        app.side().engine().set_field(edit);
        let _ = h.frame(&mut app, Vec::new());
    }
    assert!(
        held(&mut app) == before,
        "the sweep edited the engine's state"
    );
    app.listen.press_sweep();
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.listen.sweeping(), "pressed again, it goes on");
}

#[test]
fn listen_known_orbits_sweep_in_the_app() {
    check_sweep_in_the_app(false);
    rejects_with("a sweep that moves the hover", "edited the engine", || {
        check_sweep_in_the_app(true)
    });
}

/// What making a run costs, by phase and by the longest single step: printed, not judged.
#[test]
#[ignore = "a measurement"]
fn listen_costs() {
    use crate::listen::run::{Job, Key, Work};
    for (map, t) in [
        (4.0, 4.0),
        (50.0, 50.0),
        (50.0, 60.0),
        (50.0, 150.0),
        (50.0, 400.0),
    ] {
        for (name, source) in [
            ("figure-eight", known(Known::Eight)),
            ("default map", parted_start()),
        ] {
            let mut sim = real_sim();
            sim.horizon.t = map;
            let near = Key::new(source.start, &sim, None).unwrap();
            let begun = std::time::Instant::now();
            let mut work = Work::new(Job {
                key: near.to(t),
                near,
                site: Some(site(&sim)),
                sim,
                settings: Default::default(),
                have: None,
            })
            .unwrap();
            let mut phases: Vec<(&str, f64, f64)> = Vec::new();
            loop {
                let phase = work.phase();
                let at = std::time::Instant::now();
                let done = work.step().unwrap();
                let ms = at.elapsed().as_secs_f64() * 1e3;
                match phases.last_mut() {
                    Some(last) if last.0 == phase => {
                        last.1 += ms;
                        last.2 = last.2.max(ms);
                    }
                    _ => phases.push((phase, ms, ms)),
                }
                if done {
                    break;
                }
            }
            let heard = work.finish();
            println!(
                "T {t:>3} {name}: {:.1} ms, {} samples, {} frames, line {:?}",
                begun.elapsed().as_secs_f64() * 1e3,
                heard.marched.run.t.len(),
                heard.read.listening.frames.len(),
                heard
                    .placed
                    .as_ref()
                    .and_then(|p| p.1.as_ref().map(|l| (l.points.len(), l.truncated))),
            );
            for (phase, all, most) in phases {
                println!("      {phase:<8} {all:>8.1} ms, longest step {most:.2} ms");
            }
        }
    }
}

/// Fails unless the window has room, inside its panel, in one `height` points high just when `shown` says.
fn check_room(height: f32, shown: bool) {
    use eframe::egui::{pos2, vec2, Rect};
    let panel = Rect::from_min_size(pos2(900.0, 30.0), vec2(300.0, height));
    // The listen row at the panel's top, in it and past its end.
    for row in [0.0, 200.0, 900.0] {
        let room = crate::listen::view::room(panel, row);
        assert!(
            room.is_some() == shown && room.is_none_or(|r| panel.contains_rect(r)),
            "in {panel:?}, the row to {row}, the window's room is {room:?}"
        );
    }
}

/// The panel's geometry alone: a debug build's egui stops a frame this short whether or not Listen is on.
#[test]
fn listen_window_needs_room() {
    for (height, shown) in [(0.0, false), (119.0, false), (120.0, true), (500.0, true)] {
        check_room(height, shown);
    }
    rejects_with("a panel with room", "the window's room is", || {
        check_room(500.0, false)
    });
}

/// Fails unless the window, `grown` past its room, is inside the panel: the figure's painter covers what is outside it.
fn check_inside(grown: f32) {
    let (mut app, mut h) = listening_app();
    horizon(&mut app, &mut h, 4.0);
    app.listen.known = Some(Known::Eight);
    let begun = std::time::Instant::now();
    while app.listen.heard.is_none() {
        let _ = h.frame(&mut app, Vec::new());
        assert!(begun.elapsed().as_secs() < 30, "no run came");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = h.frame(&mut app, Vec::new());
    let id = eframe::egui::Id::new(crate::listen::view::WINDOW_ID);
    let window = h.ctx.memory(|m| m.area_rect(id)).expect("the window");
    let panel = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT).trajectory;
    assert!(
        panel.expand(0.5).contains_rect(window.expand(grown)),
        "the window {window:?} is out of the panel {panel:?}"
    );
}

#[test]
fn listen_window_is_inside_its_panel() {
    check_inside(0.0);
    rejects_with("a window wider than its room", "out of the panel", || {
        check_inside(8.0)
    });
}

/// The app over a map its quads are marched for on threads, and a place the cursor's run is bounded at.
struct Bench {
    app: crate::app::App<crate::side::RealSide>,
    h: crate::headless::Headless,
    at: eframe::egui::Pos2,
    arms: u32,
}

/// What the cursor does over an arm: held on a bounded run, always moving, or moving half a second and held the next; or
/// it is away and the figure-eight is pinned, whose line stays in view to the end.
#[derive(Clone, Copy, Debug)]
enum Cursor {
    Held,
    Moving,
    StopAndGo,
    Pinned,
}

/// One arm of [`listen_frames`]: the milliseconds each frame took while the map computed and after, those after that
/// a longer run was in the making in and those it was shown in, the seconds the map took to come in, and how many frames
/// had a longer run shown or in the making, while it computed and after.
struct Arm {
    computing: Vec<f64>,
    idle: Vec<f64>,
    making: Vec<f64>,
    shown: Vec<f64>,
    map: f64,
    onward: [usize; 2],
}

impl Bench {
    /// Its quads marched on threads.
    fn new() -> Self {
        // The first frames compile the stain; the search over the figure outlasts them.
        Self::over(threads(), 20.0, 5)
    }

    /// Its quads marched by `source` to `t`, `warm` seconds at least spent finding the place.
    fn over(source: impl QuadSource + 'static, t: f64, warm: u64) -> Self {
        let (sim, render) = crate::real::capture_view();
        let blank = engine::field::Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        };
        let canvas = crate::real::RealCanvas::open(&blank).expect("an adapter");
        let side = crate::side::RealSide::with_canvas(sim, render, std::sync::Arc::new(canvas))
            .following(source);
        let mut app = crate::app::App::new(side, crate::capture::FORMAT);
        app.windows.run.quality.set_n(16);
        app.windows.run.refine = false;
        app.trajectory.listen = true;
        let h = headless();
        let figure =
            crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT).figure;
        let mut bench = Self {
            app,
            h,
            at: figure.center(),
            arms: 0,
        };
        horizon(&mut bench.app, &mut bench.h, t);
        let begun = std::time::Instant::now();
        for k in 0.. {
            let n = k as f32;
            let off = eframe::egui::vec2((n * 0.618).fract() - 0.5, (n * 0.414).fract() - 0.5);
            let at = figure.center() + 0.7 * off * figure.height();
            app_until_heard(&mut bench, at);
            let heard = bench.app.listen.heard.as_ref();
            if heard.is_some_and(|h| h.bounded()) && begun.elapsed().as_secs() >= warm {
                bench.at = at;
                return bench;
            }
            assert!(begun.elapsed().as_secs() < 40, "no bounded run found");
        }
        unreachable!()
    }

    /// Sixty frames a second over a map of one quad computed anew, and for 90 frames after it is in.
    fn arm(&mut self, cursor: Cursor, longer: bool, in_frames: bool) -> Arm {
        self.arms += 1;
        self.app.listen = if in_frames {
            Listen::in_frames()
        } else {
            Listen::new()
        };
        // Never 20, whose map the bench has already: it would come from the cache.
        let map = 7.5 + 0.125 * f64::from(self.arms);
        self.app.listen.horizon = if longer { 400.0 } else { map };
        self.h.set_frame_step(1.0 / 60.0);
        let mut got = Arm {
            computing: vec![],
            idle: vec![],
            making: vec![],
            shown: vec![],
            map: f64::NAN,
            onward: [0; 2],
        };
        let start = std::time::Instant::now();
        horizon(&mut self.app, &mut self.h, map);
        self.app.trajectory.pin = None;
        if matches!(cursor, Cursor::Pinned) {
            self.app.listen.known = Some(Known::Eight);
        }
        for k in 0..1200 {
            if got.idle.len() == 90 {
                break;
            }
            let begun = std::time::Instant::now();
            let moves = match cursor {
                Cursor::Held | Cursor::Pinned => false,
                Cursor::Moving => true,
                Cursor::StopAndGo => k / 30 % 2 == 0,
            };
            let x = if moves {
                40.0 * (k as f32 * 0.05).sin()
            } else {
                0.0
            };
            let at = self.at + eframe::egui::vec2(x, 0.0);
            let moved = vec![eframe::egui::Event::PointerMoved(at)];
            let _ = self.h.frame(&mut self.app, moved);
            let ms = begun.elapsed().as_secs_f64() * 1e3;
            if got.map.is_nan() {
                got.computing.push(ms);
                // Not `computing()`: it counts the run under the cursor too.
                let quads = self.app.side().refinement();
                if k > 3 && quads.is_some_and(|q| q.held == q.quads && q.computing == 0) {
                    got.map = start.elapsed().as_secs_f64();
                }
            } else {
                got.idle.push(ms);
                if self.app.listen.going_on(map) {
                    let making = self.app.listen.pending();
                    let of = if making {
                        &mut got.making
                    } else {
                        &mut got.shown
                    };
                    of.push(ms);
                }
            }
            got.onward[usize::from(!got.map.is_nan())] +=
                usize::from(self.app.listen.going_on(map));
            let rest = 1.0 / 60.0 - begun.elapsed().as_secs_f64();
            std::thread::sleep(std::time::Duration::from_secs_f64(rest.max(0.0)));
        }
        got
    }
}

fn app_until_heard(bench: &mut Bench, at: eframe::egui::Pos2) {
    for _ in 0..200 {
        let moved = vec![eframe::egui::Event::PointerMoved(at)];
        let _ = bench.h.frame(&mut bench.app, moved);
        // While the cursor moves its run is cut short: the whole one comes some frames after it stops.
        let under = bench.app.side().hover_start();
        let heard = bench.app.listen.heard.as_ref().map(|h| &h.key);
        if heard.is_some_and(|k| under == Some((k.start, None)) && k.budget.is_none()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn threads() -> Threaded {
    Threaded::new(Arc::new(engine::field::Cpu))
}

/// The march on threads, the quads asked of it counted.
struct Asked {
    march: Threaded,
    quads: Arc<AtomicUsize>,
}

impl QuadSource for Asked {
    fn submit(&mut self, request: &Request) -> JobId {
        self.quads.fetch_add(1, Ordering::Relaxed);
        self.march.submit(request)
    }
    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.march.poll(budget)
    }
    fn cancel(&mut self, job: JobId) {
        self.march.cancel(job);
    }
    fn busy(&self) -> bool {
        self.march.busy()
    }
    fn device(&self) -> Device {
        self.march.device()
    }
}

/// Holds the cursor until its run has gone on and for a second after, the map's horizon `edited` meanwhile or not: fails
/// if a quad was asked for or the engine's sim state changed.
fn check_map_unchanged(bench: &mut Bench, quads: &AtomicUsize, edited: Option<f64>) {
    let begun = std::time::Instant::now();
    let hold = |bench: &mut Bench, until: &dyn Fn(&mut Bench) -> bool| {
        while !until(bench) {
            let moved = vec![eframe::egui::Event::PointerMoved(bench.at)];
            let _ = bench.h.frame(&mut bench.app, moved);
            assert!(begun.elapsed().as_secs() < 40, "the wait never ended");
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    };
    hold(bench, &|b| !b.app.side().computing());
    let sim = bench.app.side().engine().snapshot().sim;
    let before = quads.load(Ordering::Relaxed);
    assert!(before > 0, "no quad was ever asked for");
    if let Some(t) = edited {
        horizon(&mut bench.app, &mut bench.h, t);
    } else {
        hold(bench, &|b| {
            b.app.listen.heard.as_ref().is_some_and(Heard::onward)
        });
    }
    let on = std::time::Instant::now();
    hold(bench, &|_| on.elapsed().as_secs_f64() > 1.0);
    let after = quads.load(Ordering::Relaxed);
    assert!(
        after == before && bench.app.side().engine().snapshot().sim == sim,
        "the longer run changed the map: {before} quads asked for, then {after}"
    );
}

#[test]
fn listen_dwell_leaves_the_map() {
    let quads = Arc::new(AtomicUsize::new(0));
    let source = Asked {
        march: threads(),
        quads: quads.clone(),
    };
    // Most runs are bounded at so near a horizon, so the place is found at once.
    let mut bench = Bench::over(source, 1.0, 0);
    check_map_unchanged(&mut bench, &quads, None);
    rejects_with("an edit of the map's horizon", "changed the map", || {
        check_map_unchanged(&mut bench, &quads, Some(0.5))
    });
}

/// The vertices of the frames that draw each of `frames` in turn: a run of a hundred points moved by so much, the
/// playhead, and the name of its line's style.
fn trace_frames(frames: &[(f64, Option<f64>, &str)]) -> Vec<Vec<eframe::egui::epaint::Vertex>> {
    use eframe::egui::{pos2, vec2, Context, RawInput, Rect};
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
    let mut style = crate::explore::trace_draw::TraceStyle::default();
    let ticks = style.trace.look.ticks.as_mut().expect("ticks by default");
    ticks.labels = true;
    let draw = |(shift, playhead, line): (f64, Option<f64>, &str)| {
        let mut style = style.clone();
        style.trace.line = engine::render::lines::model::LineRef::named(line);
        let k = |i: usize| i as f64 / 99.0;
        let path = crate::side::HoverPath {
            points: (0..100)
                .map(|i| Some([0.1 + 0.7 * k(i) + shift, 0.5 + 0.3 * libm::sin(9.0 * k(i))]))
                .collect(),
            complete: true,
            label: None,
            ink: (0..100).map(|i| 1.0 - 0.8 * k(i) as f32).collect(),
            marks: (0..100).map(|i| (12.0 * k(i), i)).collect(),
            ending: Some(crate::side::Ending::Horizon),
        };
        let input = RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let library = Default::default();
            crate::explore::trace_draw::draw(
                ui.ctx(),
                (rect, rect),
                &path,
                &style,
                &library,
                playhead,
            )
        });
        out.textures_delta.clear();
        let drawn = ctx.tessellate(out.shapes, 1.0);
        drawn
            .into_iter()
            .flat_map(|p| match p.primitive {
                eframe::egui::epaint::Primitive::Mesh(mesh) => mesh.vertices,
                eframe::egui::epaint::Primitive::Callback(_) => vec![],
            })
            .collect()
    };
    frames.iter().map(|frame| draw(*frame)).collect()
}

/// A trace drawn again is kept, not stroked anew. Criterion, fixed before the first run: its later frames are its first,
/// vertex for vertex, and after a change of its place, its playhead or its line it is the one drawn afresh with that,
/// each vertex's place and colour: not its place in the glyphs' atlas, which each context fills in its own order.
#[test]
fn listen_a_trace_kept_is_the_trace_drawn() {
    use eframe::egui::epaint::Vertex;
    use engine::render::lines::model::{GRID, TRACE};
    const OTHER: &str = "the kept trace is another picture";
    let check = |got: &[Vertex], want: &[Vertex]| {
        let of = |v: &[Vertex]| v.iter().map(|v| (v.pos, v.color)).collect::<Vec<_>>();
        assert!(of(got) == of(want), "{OTHER}");
    };
    let first = (0.0, None, TRACE);
    for changed in [
        (0.1, None, TRACE),
        (0.0, Some(6.0), TRACE),
        (0.0, None, GRID),
    ] {
        let frames = trace_frames(&[first, first, first, changed, changed]);
        assert!(frames[0].len() > 400, "no trace was drawn");
        assert!(frames[1] == frames[0] && frames[2] == frames[0], "{OTHER}");
        let afresh = &trace_frames(&[changed])[0];
        check(&frames[3], afresh);
        check(&frames[4], afresh);
        rejects_with("a trace kept as it was", OTHER, || {
            check(&frames[2], afresh)
        });
    }
}

/// Whether the longer run delays a frame or the map's quads: each arm with Listen's horizon at 400 against the same with it
/// at the map's own, in turn, twelve times, over a map of one quad marched on the CPU's threads. The control runs twice in
/// each turn: how far its two arms are apart is what the machine does by itself.
///
/// Criteria, fixed before this form's first run in a release build: over the twelve, the 99th percentile frame is within
/// 1 ms of the control's while the map computes and after, and the map's median time to come in within 5 % of the
/// control's. Printed, not judged, but for the held arm on a thread, which measures nothing unless a run went on in it.
#[test]
#[ignore = "a measurement"]
fn listen_frames() {
    let mut bench = Bench::new();
    for in_frames in [false, true] {
        for cursor in [
            Cursor::Held,
            Cursor::Moving,
            Cursor::StopAndGo,
            Cursor::Pinned,
        ] {
            let mut of = [(); 3].map(|()| (vec![], vec![], vec![], vec![], vec![], [0; 2]));
            for k in 0..36 {
                let arm = bench.arm(cursor, k % 3 == 1, in_frames);
                let sum = &mut of[k % 3];
                sum.0.extend(arm.computing);
                sum.1.extend(arm.idle);
                sum.2.extend(arm.making);
                sum.3.extend(arm.shown);
                sum.4.push(arm.map);
                for (sum, n) in sum.5.iter_mut().zip(arm.onward) {
                    *sum += n;
                }
            }
            let names = ["control", "longer ", "control again"];
            for (name, (busy, idle, making, shown, mut map, onward)) in names.into_iter().zip(of) {
                let of = |mut f: Vec<f64>| {
                    if f.is_empty() {
                        return "none".to_string();
                    }
                    f.sort_by(f64::total_cmp);
                    let q = |p: f64| f[((f.len() - 1) as f64 * p) as usize];
                    let (mid, high, most) = (q(0.5), q(0.99), q(1.0));
                    format!("{mid:.2} / {high:.2} / {most:.2} of {}", f.len())
                };
                map.sort_by(f64::total_cmp);
                println!(
                    "{} {cursor:?} {name}: frame median / p99 / longest, computing {}, idle {} (longer run in the making {}, shown {}) ms; map in {:.2?} s; frames with a longer run {onward:?}",
                    if in_frames { "in frames" } else { "on thread" },
                    of(busy),
                    of(idle),
                    of(making),
                    of(shown),
                    map,
                );
                if !in_frames && matches!(cursor, Cursor::Held) && name == "longer " {
                    assert!(onward[1] > 0, "no run went on: nothing was measured");
                }
            }
        }
    }
}

// --- The voices shown (`listen_voices_shown`) ----------------------------------------------------------------------
//
// Pass criteria, fixed before the first run. The samples the graph renders are projected on each voice shown, a twentieth
// of a second about the moment it is read (a longer window reads a fade high), under the compressor's threshold, with no crush, width or reverb.
// - **Level**: in each ear every voice shown is there at its gain, times one constant an instrument, within 2 % of the
//   loudest: a chord to either side a semitone up by Doppler, two chords at five moments of a cross-over, and a music
//   box, an octave above its lines, from 0.1 s to 1.5 s after its strike.
// - **Pitch**: a voice 35 ms into a glide of 12 Hz is within 0.1 % of the pitch rendered.
// - **Stopped**: 0.5 s after the last callback, or with the output closed, no voice is shown and the state is silent.

/// The frames the compressor holds the sound back by.
const HELD_BACK: usize = 288;

/// Each voice's pitch and its gain in each ear.
type HeardAt = Vec<(f32, [f32; 2])>;
/// The voices a graph told a scene is taken to have.
type Showing = fn(&Graph, &Scene) -> HeardAt;

fn as_heard(graph: &Graph, _: &Scene) -> HeardAt {
    let mut voices = Voices::default();
    graph.voices(&mut voices);
    voices.iter().collect()
}

/// The lines asked for, taken for the voices.
fn as_told(_: &Graph, scene: &Scene) -> HeardAt {
    let loud = match scene.play {
        Play::Chord { loud, .. } => loud,
        _ => 1.0,
    };
    let lines = scene.lines.iter();
    lines
        .map(|(hz, level, pan)| {
            let ears = crate::listen::graph::dsp::panned(pan);
            (hz, ears.map(|p| p * level * loud * scene.volume))
        })
        .collect()
}

/// `x` projected on `hz` under a Hann window: its amplitude and phase.
fn projected(x: &[f64], hz: f64) -> (f64, f64) {
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    let n = x.len() as f64;
    for (i, x) in x.iter().enumerate() {
        let turn = core::f64::consts::TAU * i as f64;
        let w = 0.5 - 0.5 * (turn / n).cos();
        let (s, c) = (turn * hz / 48_000.0).sin_cos();
        (re, im, all) = (re + w * x * c, im - w * x * s, all + w);
    }
    (2.0 * re.hypot(im) / all, im.atan2(re))
}

/// What is shown at the middle of the next `n` frames, and those frames, each ear's.
fn moment(graph: &mut Graph, scene: &Scene, n: usize, show: Showing) -> (HeardAt, [Vec<f64>; 2]) {
    let before: Vec<_> = (0..n / 2).map(|_| graph.frame()).collect();
    let shown = show(graph, scene);
    let after: Vec<_> = (0..n / 2 + HELD_BACK).map(|_| graph.frame()).collect();
    let all: Vec<_> = before.into_iter().chain(after).skip(HELD_BACK).collect();
    let ears = [0, 1].map(|ear| all.iter().map(|x| f64::from(x[ear])).collect());
    (shown, ears)
}

fn sounded(id: &str, serial: u32, lines: &[(f32, f32, f32)], cents: f32) -> Scene {
    let mut scene = Scene {
        instrument: Instrument::named(id).unwrap(),
        play: Play::Chord { serial, loud: 0.8 },
        lines: Lines::NONE,
        fade: 0.26,
        volume: 0.5,
        effects: Effects {
            cents,
            ..Effects::default()
        },
    };
    for (hz, level, pan) in lines {
        scene.lines.push(*hz, *level, *pan);
    }
    scene
}

/// Fails unless every voice shown is rendered at its gain times the constant `k`, which the first moment sets.
fn check_levels(graph: &mut Graph, scene: &Scene, k: &mut Option<f64>, show: Showing) {
    let (shown, ears) = moment(graph, scene, 2_400, show);
    assert!(!shown.is_empty(), "no voice shown");
    let loudest = shown.iter().flat_map(|v| v.1).fold(0.0, f32::max);
    for (hz, gains) in &shown {
        for (gain, x) in gains.iter().zip(&ears) {
            let rendered = projected(x, f64::from(*hz)).0;
            let k = *k.get_or_insert(rendered / f64::from(*gain));
            let off = (rendered / k - f64::from(*gain)).abs() / f64::from(loudest);
            assert!(
                off < 0.02,
                "{hz} Hz is shown at {gain}, and rendered at {}",
                rendered / k
            );
        }
    }
}

fn render(graph: &mut Graph, seconds: f64) {
    for _ in 0..(seconds * 48_000.0) as usize {
        graph.frame();
    }
}

fn check_sides(show: Showing) {
    let mut graph = Graph::new(48_000.0);
    let lines = [(330.0, 0.05, -0.9), (550.0, 0.03, 0.9), (770.0, 0.04, 0.2)];
    let scene = sounded("sine", 1, &lines, 100.0);
    graph.play(&scene);
    render(&mut graph, 3.0);
    let mut k = None;
    check_levels(&mut graph, &scene, &mut k, show);
    // The constant is the compressor's own gain, not a level read off the display.
    assert!((1.0..4.0).contains(&k.unwrap()), "{k:?}");
}

fn check_crossing(show: Showing) {
    let mut graph = Graph::new(48_000.0);
    let one = sounded("sine", 1, &[(330.0, 0.05, -0.5)], 0.0);
    graph.play(&one);
    render(&mut graph, 3.0);
    let mut k = None;
    check_levels(&mut graph, &one, &mut k, show);
    let two = sounded("sine", 2, &[(550.0, 0.05, 0.5)], 0.0);
    graph.play(&two);
    for _ in 0..5 {
        check_levels(&mut graph, &two, &mut k, show);
    }
}

fn check_dying(show: Showing) {
    let mut graph = Graph::settled(48_000.0, Effects::default());
    let mut scene = sounded(
        "musicbox",
        1,
        &[(330.0, 0.05, -0.5), (440.0, 0.03, 0.5)],
        0.0,
    );
    (scene.volume, scene.fade) = (1.0, 0.001);
    graph.play(&scene);
    render(&mut graph, 0.05);
    let mut k = None;
    for _ in 0..12 {
        check_levels(&mut graph, &scene, &mut k, show);
        render(&mut graph, 0.02);
    }
}

fn check_glide(show: Showing) {
    let mut graph = Graph::new(48_000.0);
    let at = |hz: f32| Scene {
        play: Play::Follow,
        ..sounded("sine", 0, &[(hz, 0.05, 0.0)], 30.0)
    };
    graph.play(&at(440.0));
    render(&mut graph, 3.0);
    let on = at(452.0);
    graph.play(&on);
    render(&mut graph, 0.025);
    let (shown, [left, _]) = moment(&mut graph, &on, 960, show);
    let hz = f64::from(shown[0].0);
    // How much faster than the pitch shown the phase turns over 480 frames, from one half's start to the other's.
    let (first, second) = (projected(&left[..480], hz).1, projected(&left[480..], hz).1);
    let turn = core::f64::consts::TAU;
    let gained = second - first - turn * hz * 0.01;
    let slip = (gained + turn / 2.0).rem_euclid(turn) - turn / 2.0;
    let rendered = hz + slip / (turn * 0.01);
    assert!(
        (rendered / hz - 1.0).abs() < 1e-3,
        "{hz} Hz is shown, and {rendered} Hz rendered"
    );
}

#[test]
fn listen_voices_shown() {
    type Check = (&'static str, fn(Showing));
    let checks: [Check; 4] = [
        ("a chord to either side", check_sides),
        ("a cross-over", check_crossing),
        ("a struck voice", check_dying),
        ("a glide", check_glide),
    ];
    for (what, check) in checks {
        println!("{what}");
        check(as_heard);
        rejects_with(what, "Hz is shown", || check(as_told));
    }
}

/// A line in both ears is a voice in each, a chip and a row for it once.
#[test]
fn listen_voices_at_one_pitch() {
    let voices = vec![
        (262.0, [0.02, 0.01]),
        (131.0, [0.01, 0.0]),
        (262.05, [0.01, 0.03]),
        (264.0, [0.001, 0.0]),
    ];
    let check = |shown: &[(f64, [f64; 2])]| {
        assert_eq!(shown.len(), 3, "a pitch is named twice: {shown:?}");
        assert!((shown[0].1[0] - 0.03).abs() < 1e-12 && (shown[0].1[1] - 0.04).abs() < 1e-12);
        assert_eq!((shown[1].0, shown[2].0), (131.0, 264.0));
    };
    check(&crate::listen::at_one_pitch(voices.clone()));
    rejects_with("each voice by itself", "named twice", || check(&voices));
}

/// The controls are under the readouts, so what stops sounding may not take a row away.
#[test]
fn listen_rows_stay_as_voices_come_and_go() {
    let sim = twenty();
    let mut listen = Listen::new();
    listen.horizon = sim.horizon.t;
    frames_until(&mut listen, &sim, Some(known(Known::Eight)), 0.0, |l| {
        l.heard.is_some() && l.voices().next().is_some()
    });
    let rows = |l: &Listen| l.rows(None);
    let sounding = rows(&listen);
    listen.close_output();
    listen.update(frame(&sim, Some(known(Known::Eight)), 0.0));
    let silent = rows(&listen);
    assert!(listen.voices().next().is_none(), "voices still sound");
    // This run is too short for an interval to be named.
    assert_eq!(sounding.last(), Some(&("Interval", "—".to_string())));
    let check = |silent: &[(&'static str, String)]| {
        let labels = |rows: &[(&'static str, String)]| rows.iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(labels(silent), labels(&sounding), "a row came or went");
    };
    check(&silent);
    rejects_with(
        "a voice's row only while it sounds",
        "a row came or went",
        || {
            let kept: Vec<_> = silent.iter().filter(|r| r.1 != "—").cloned().collect();
            check(&kept);
        },
    );
}

/// The controls stay where they are as the output stops, and the voices with it.
#[test]
fn listen_controls_stay_as_the_sound_stops() {
    let (mut app, mut h) = listening_app();
    let control = |app: &mut crate::app::App<crate::side::RealSide>,
                   h: &mut crate::headless::Headless| {
        let names = super::support::names(h, app);
        let named = names.iter().find(|n| n.name == "instrument");
        named.and_then(|n| n.rect).expect("the instrument's label")[1]
    };
    let no_run = control(&mut app, &mut h);
    horizon(&mut app, &mut h, 20.0);
    app.listen.known = Some(Known::Eight);
    let mut until = |app: &mut _, done: fn(&Listen) -> bool| {
        let begun = std::time::Instant::now();
        loop {
            let at = control(app, &mut h);
            if done(&app.listen) {
                return at;
            }
            assert!(begun.elapsed().as_secs() < 50, "it never came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let sounding = until(&mut app, |l| {
        l.heard.is_some() && !l.busy() && l.voices().next().is_some()
    });
    assert_eq!(state_row(&app.listen, None), "sounding");
    app.listen.stop_output();
    let stopped = until(&mut app, |l| l.voices().next().is_none());
    assert_eq!(
        state_row(&app.listen, None),
        "silent: the output is not running"
    );
    let check = |was: f64| assert_eq!(was, stopped, "the controls moved");
    check(sounding);
    rejects_with("the rows of a run not there yet", "moved", || check(no_run));
}

/// The state shown `after` seconds past the last callback of an output, `closed` or only stopped.
fn check_stopped(closed: bool, after: f64) {
    let sim = twenty();
    let mut listen = Listen::new();
    // No longer run is asked for as the time passes.
    listen.horizon = sim.horizon.t;
    let source = Some(known(Known::Eight));
    frames_until(&mut listen, &sim, source, 0.0, |l| {
        l.heard.is_some() && l.voices().next().is_some()
    });
    assert_eq!(state_row(&listen, None), "sounding");
    if closed {
        listen.close_output();
    } else {
        listen.stop_output();
        // Its last callback is taken in at the time 0.
        listen.update(frame(&sim, source, 0.0));
    }
    listen.update(frame(&sim, source, after));
    let state = state_row(&listen, None);
    let why = if closed { "closed" } else { "not running" };
    assert!(
        listen.voices().next().is_none() && state == format!("silent: the output is {why}"),
        "an output that has gone is shown as {state:?}"
    );
}

#[test]
fn listen_voices_shown_stopped() {
    check_stopped(true, 0.0);
    check_stopped(false, STOPPED);
    rejects_with(
        "an output that still may call",
        "an output that has gone",
        || check_stopped(false, 0.9 * STOPPED),
    );
}

// --- No device (`listen_no_device`) --------------------------------------------------------------------------------
//
// Pass criteria, fixed before the first run: a test build asking for the real output is refused before a device is
// looked for; Listen turned on in the app plays to the silent output, which calls back on a thread of its own.

fn check_refused(output: Result<Output, String>) {
    let why = output.err().expect("a test build opened an output");
    assert_eq!(why, "a test build opens no audio device");
}

#[cfg(any(target_os = "macos", target_os = "windows", feature = "audio"))]
#[test]
fn listen_no_device() {
    check_refused(Output::open(Arc::new(Shared::default())));
    rejects_with("an output that opens", "opened an output", || {
        check_refused(Output::silent(Arc::new(Shared::default())))
    });
    let (mut app, mut h) = listening_app();
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.listen.output_line(), "silent");
    let shared = Arc::new(Shared::default());
    let _output = Output::silent(shared.clone()).unwrap();
    let begun = std::time::Instant::now();
    while shared.heard_on.lock().unwrap().is_none() {
        assert!(begun.elapsed().as_secs() < 20, "it never called back");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let on = *shared.heard_on.lock().unwrap();
    assert_ne!(on, Some(std::thread::current().id()));
}
