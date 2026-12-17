//! The symmetry filter's toggle on the real app (Overlays ▾, its SYMMETRY entry). Pass criteria, written before the run:
//!
//! - On the free-fall plane (masses 3:4:5, window ±1.5) with its field computed, the entry is live; one click turns the
//!   filter on and the figure's lower half (`η < 0`) is drawn in the window's clear colour: of a 24 × 12 lattice of
//!   points inside that half of the field rectangle, kept two pixels clear of the axis, at least 90% are the clear
//!   colour, and of the same lattice in the upper half at most 10%. One more click turns it off: the lower half's share
//!   is then at most 10%, the whole chart again. Neither click starts a job (the backend is entered no more) or edits
//!   the sim key. Control: the lower half's share read with the filter left off is under 90%.
//! - On the δm strip under a held `L_z = 0.3`, whose leg swap finds no partner, the entry reads "no duplicates in this
//!   chart", not live: a click on it leaves the filter off, and so does Enter on it, the menu opened with Enter and the
//!   entry reached with the arrows. Controls: the same click, and the same Enter, on the free-fall plane's live entry
//!   turn it on. The free-fall plane panned wholly onto its kept side still has pairs, its entry live; control: a chart
//!   that declares nothing has no live entry.
//! - Picking a chart sets the filter to that chart's default: any chart that is no paper frame off (every preset today),
//!   a chart whose default is on (a stand-in for a paper-frame preset) on; a pan keeps it. Control: a default on for
//!   every chart opens the free-fall plane with it on.
//!
//! Two reading conditions were added after the first run, the 90% and 10% bounds unchanged: the menu closed before the
//! lattice is read (the first run read 0.747, the open menu covering the figure), then the lines switched off (0.903
//! with them on: the contours, landmarks and equator draw over a blank cell by design, so they are not the field).

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{Key, Modifiers};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::field::{Cancel, Cpu, Field, FieldBackend, Stored};
use engine::outcome_presets::Preset;
use engine::quadtree::march::Threaded;

use super::support::{click_scope, headless, press, rejects_with};
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT};
use crate::explore::overlays_menu::{MENU, SYMMETRY};
use crate::explore::symmetry_overlay::Entry;
use crate::headless::Headless;
use crate::real::{start, RealCanvas};
use crate::side::RealSide;

/// A backend that computes on the CPU and counts the jobs it is given.
#[derive(Default)]
struct Counting {
    entered: AtomicUsize,
    active: AtomicUsize,
}

impl FieldBackend for Counting {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, engine::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
    ) -> Result<Stored, engine::field::FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, engine::field::FieldError> {
        self.entered.fetch_add(1, SeqCst);
        self.active.fetch_add(1, SeqCst);
        let out = Cpu.stored_until(sim, size, cancel);
        self.active.fetch_sub(1, SeqCst);
        out
    }
}

/// The real app on `chart`, its field computed at 16 texels a quad to `t = 4`.
fn app_on(
    chart: engine::contract::sim_config::Chart,
) -> (App<RealSide>, Headless, Arc<RealCanvas>, Arc<Counting>) {
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let backend = Arc::new(Counting::default());
    let side = RealSide::with_canvas(sim, render, canvas.clone())
        .following(Threaded::new(backend.clone()));
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(16);
    app.windows.run.refine = false;
    app.windows.run.motion = false;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Chart(chart)),
        no_history: false,
    });
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let _ = h.frame(&mut app, Vec::new());
        if backend.entered.load(SeqCst) >= 1 && backend.active.load(SeqCst) == 0 {
            break;
        }
        assert!(Instant::now() < end, "the field was never computed");
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h, canvas, backend)
}

fn free_fall_345() -> engine::contract::sim_config::Chart {
    let mut chart = Preset::FreeFall.sim().chart;
    chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses");
    chart
}

/// Opens Overlays ▾ and clicks the filter's entry.
fn click_entry(h: &mut Headless, app: &mut App<RealSide>) {
    if app.keyboard.place_of(SYMMETRY.0).is_none() {
        click_scope(h, app, MENU);
        for _ in 0..3 {
            let _ = h.frame(app, Vec::new());
        }
    }
    click_scope(h, app, SYMMETRY.0);
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
}

/// Closes Overlays ▾, which covers the figure's left side, by a click on the Legend panel's title.
fn close_menu(h: &mut Headless, app: &mut App<RealSide>) {
    let legend = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT).legend;
    for events in crate::capture::click(legend.center()) {
        let _ = h.frame(app, events);
    }
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
    assert!(
        app.keyboard.place_of(SYMMETRY.0).is_none(),
        "the menu is still open"
    );
}

/// Enter on the filter's entry, the menu open on it.
fn enter_entry(h: &mut Headless, app: &mut App<RealSide>) {
    // Don't set the focus path to the entry and press Enter: the layer acts on a menu's entry only with that menu open,
    // and takes a Tab before its first key, so it would do nothing whatever the guard does. Walk there as a person
    // does: Tab, Enter on the top bar, the arrows to Overlays ▾, Enter to open it, the arrows to the entry.
    press(h, app, Key::Tab, Modifiers::NONE);
    press(h, app, Key::Enter, Modifiers::NONE);
    let at =
        |app: &App<RealSide>, id: &str| app.view.focus.path.last().map(String::as_str) == Some(id);
    for _ in 0..12 {
        if at(app, MENU) {
            break;
        }
        press(h, app, Key::ArrowRight, Modifiers::NONE);
    }
    press(h, app, Key::Enter, Modifiers::NONE);
    for _ in 0..60 {
        if at(app, SYMMETRY.0) {
            break;
        }
        press(h, app, Key::ArrowDown, Modifiers::NONE);
    }
    assert!(
        at(app, SYMMETRY.0),
        "the arrows never reached the entry: {:?}",
        app.view.focus.path
    );
    press(h, app, Key::Enter, Modifiers::NONE);
    let _ = h.frame(app, Vec::new());
}

/// The shares of the clear colour on the lower and the upper half of the field rectangle.
fn clear_shares(app: &mut App<RealSide>, h: &mut Headless, canvas: &RealCanvas) -> (f64, f64) {
    let shot = render_frame_on(canvas, app, h);
    let clear = crate::app::clear_colour(&h.ctx.global_style().visuals);
    let ppp = f64::from(PIXELS_PER_POINT);
    let field = crate::layout::Layout::new(h.screen(), PIXELS_PER_POINT).field;
    let (x0, y0) = (f64::from(field.min.x) * ppp, f64::from(field.min.y) * ppp);
    let (w, hh) = (
        f64::from(field.width()) * ppp,
        f64::from(field.height()) * ppp,
    );
    let share = |lower: bool| {
        let (mut n, mut hit) = (0, 0);
        for j in 0..12 {
            for i in 0..24 {
                let x = x0 + w * (i as f64 + 0.5) / 24.0;
                let half = (hh / 2.0 - 2.0) * (j as f64 + 0.5) / 12.0;
                let y = if lower {
                    y0 + hh / 2.0 + 2.0 + half
                } else {
                    y0 + half
                };
                let k = 4 * (y as usize * shot.size[0] as usize + x as usize);
                n += 1;
                hit += usize::from(shot.rgba[k..k + 3] == [clear.r(), clear.g(), clear.b()]);
            }
        }
        hit as f64 / n as f64
    };
    (share(true), share(false))
}

fn check_toggle(click: bool) {
    let (mut app, mut h, canvas, backend) = app_on(free_fall_345());
    // The lines (contours, landmarks, the equator) draw over a blank cell by design; off, the lattice reads the field.
    app.lines.visible = false;
    app.lines.landmarks = false;
    app.lines.equator = false;
    assert!(matches!(
        app.lines.symmetry_mask.entry(&app.snapshot().sim),
        Some(Entry::Live(_))
    ));
    let (sim, jobs) = (app.snapshot().sim.clone(), backend.entered.load(SeqCst));
    if click {
        click_entry(&mut h, &mut app);
        close_menu(&mut h, &mut app);
    }
    let (lower, upper) = clear_shares(&mut app, &mut h, &canvas);
    eprintln!("filter on: clear colour on {lower:.3} of the lower half, {upper:.3} of the upper");
    assert!(lower >= 0.9, "the lower half not blank: {lower}");
    assert!(upper <= 0.1, "the upper half blank: {upper}");
    click_entry(&mut h, &mut app);
    close_menu(&mut h, &mut app);
    assert!(!app.lines.symmetry, "one click did not turn it off");
    let (lower, _) = clear_shares(&mut app, &mut h, &canvas);
    eprintln!("filter off: clear colour on {lower:.3} of the lower half");
    assert!(lower <= 0.1, "the whole chart not back: {lower}");
    assert_eq!(
        backend.entered.load(SeqCst),
        jobs,
        "the toggle started a job"
    );
    assert_eq!(app.snapshot().sim, sim, "the toggle edited the sim key");
}

#[test]
fn symmetry_filter_toggle() {
    check_toggle(true);
    rejects_with("the filter left off", "the lower half not blank", || {
        check_toggle(false)
    });
}

fn check_no_partners(chart: engine::contract::sim_config::Chart, enter: bool) {
    let (mut app, mut h, _canvas, _) = app_on(chart);
    if enter {
        enter_entry(&mut h, &mut app);
    } else {
        click_entry(&mut h, &mut app);
    }
    assert!(!app.lines.symmetry, "the toggle turned on");
}

#[test]
fn symmetry_filter_toggle_no_partners() {
    let mut held = Preset::BurrauThetaDeltaM.sim().chart;
    held.lz_star = Some(0.3);
    let (app, _, _, _) = app_on(held.clone());
    assert_eq!(
        app.lines.symmetry_mask.entry(&app.snapshot().sim),
        Some(Entry::NoDuplicates)
    );
    drop(app);
    for enter in [false, true] {
        check_no_partners(held.clone(), enter);
        rejects_with(
            "the free-fall plane's live entry",
            "the toggle turned on",
            || check_no_partners(free_fall_345(), enter),
        );
    }
}

/// The free-fall plane panned wholly onto its kept side (`η ∈ [0.5, 3.5]`) still has pairs: the entry is live.
#[test]
fn symmetry_filter_toggle_live_off_the_mirror_line() {
    let mut chart = free_fall_345();
    chart.window.centre = [0.0, 2.0];
    let mut sim = Preset::FreeFall.sim();
    sim.chart = chart;
    let cache = crate::explore::symmetry_overlay::Cache::default();
    assert!(
        matches!(cache.entry(&sim), Some(Entry::Live(_))),
        "the entry is not live"
    );
    rejects_with(
        "a chart that declares nothing",
        "the entry is not live",
        || {
            let other = Preset::SuvakovPlane.sim();
            assert!(
                matches!(cache.entry(&other), Some(Entry::Live(_))),
                "the entry is not live"
            );
        },
    );
}

fn check_defaults(opens_on: fn(&SimConfig) -> bool) {
    let mut lines = crate::explore::lines::LinesState::default();
    let burrau = Preset::BurrauThetaK.sim();
    lines.follow_chart(&burrau, opens_on);
    lines.symmetry = true;
    let mut panned = burrau.clone();
    panned.chart.window.centre[0] += 0.1;
    lines.follow_chart(&panned, opens_on);
    assert!(lines.symmetry, "a pan reset the filter");
    for preset in Preset::ALL {
        lines.follow_chart(&Preset::BurrauThetaK.sim(), |_| true);
        lines.follow_chart(&preset.sim(), opens_on);
        let want = preset == Preset::BurrauThetaK;
        assert_eq!(
            lines.symmetry, want,
            "{preset:?} opens with the filter {}",
            lines.symmetry
        );
    }
    let mut paper = crate::explore::lines::LinesState::default();
    paper.follow_chart(&Preset::FreeFall.sim(), opens_on);
    paper.follow_chart(&Preset::BurrauThetaLz.sim(), |_| true);
    assert!(
        paper.symmetry,
        "a paper-frame chart opens with the filter off"
    );
}

#[test]
fn symmetry_filter_toggle_defaults() {
    check_defaults(engine::chart_authoring::symmetry::opens_on);
    rejects_with(
        "a default on for every chart",
        "opens with the filter",
        || check_defaults(|_| true),
    );
}

fn check_not_painted(sim: &SimConfig) {
    let mut lines = crate::explore::lines::LinesState::default();
    lines.symmetry = true;
    assert!(
        !lines.symmetry_painted(sim),
        "the filter paints under a no-duplicates entry"
    );
}

/// A filter left on paints nothing on a chart whose entry reads "no duplicates" (the δm chart with `L_z = 0.3` held).
#[test]
fn symmetry_filter_toggle_off_entry_paints_nothing() {
    let mut held = Preset::BurrauThetaDeltaM.sim();
    held.chart.lz_star = Some(0.3);
    check_not_painted(&held);
    rejects_with(
        "the free-fall plane's live entry",
        "the filter paints under a no-duplicates entry",
        || check_not_painted(&Preset::FreeFall.sim()),
    );
}
