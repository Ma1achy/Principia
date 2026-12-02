//! QA tests for TASK-M6-45, written from R-466 and its seven requirements, not from the implementation:
//!
//! - REQ-GUI-224 (the definition, §G7's table): the mock's presets carry the table's base point, centre and window.
//! - REQ-GUI-218 (K2, "at every tilt"): over every preset, every pair of targets its Tilt offers, and tilts, rotations
//!   and scales across their spans, ends included, each reset sets its section's values and only them, read in the
//!   preset's coordinates; the three in each of the six orders reach Home's view. The basis is built here from R-457
//!   E1's formula, not through the GUI's own, and the fixtures' `z₀` from nothing the code reads.
//! - REQ-GUI-222 (K11): dimming reads the preset's coordinates, never the tilted plane's: tilted, with `z₀` at the base
//!   point, Slice centre's and Navigate's resets stay dimmed while Tilt's and Home are live.
//! - REQ-GUI-219 (K1, K7): the Home key wherever the focus is, in places the task's tests leave out (Time's scrubber, a
//!   window's control, an open menu, the Stain page, the console's header and its log while navigating), Shift and Alt
//!   leaving it Home, the focus staying; after a mouse click, with the ring hidden; in a Slice centre number box being
//!   typed in, the caret, nothing reset; the Home button's tooltips, live and dimmed; and a window over the button:
//!   R-466 K7 makes it the one control over the figure, not a control over the windows, so a click on a window that
//!   lies over the corner is the window's.
//! - REQ-GUI-221 (K5, K10): locked as well as free, every way to a command is one entry, one undo restores `z₀` and the
//!   basis bit for bit, one redo sets them again.
//! - REQ-GUI-218 and K6 (the keyboard): Enter into a section, the arrows reach its reset last, Enter on it is its click,
//!   and a reset that dims keeps its place.
//! - REQ-GUI-224's zoom row, by the Chart's own preset edit: choosing a preset keeps `σ` and the row reads against the
//!   new window; the depth readout stays absolute.
//!
//! gui's tests have no route to `negative_control!` (R-187), so every test here runs its own control (R-176) in itself,
//! through [`rejects`]: the test's own check, on a real state the app is left in or read back from.
// The file name `qa_TASK-M6-45` gives a crate name that is not snake case.
#![allow(non_snake_case)]

use std::f64::consts::{FRAC_PI_2, PI};

use eframe::egui::{accesskit::Role, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2};
use eframe::egui::{Rect, Shape};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{
    Latent, Lock, Plane, SimConfig, SliceFrame, TiltMap, LATENT_DIM,
};
use engine::contract::view_ui::{KeyMode, Mode, Window};
use gui::app::App;
use gui::capture::{self, PIXELS_PER_POINT, SIZE};
use gui::explore::manifold_view::chart::preset_edit;
use gui::explore::manifold_view::reset::{
    self, command, enabled, home, home_enabled, home_rect, Section, ALREADY_HOME, HOME_TOOLTIP,
    NO_PRESET, SECTIONS,
};
use gui::explore::manifold_view::{
    self as mv, basis_edit, lock_edit, slice_axis, target_choices, z0_edit, View, PRESETS,
    PRESET_HOMES,
};
use gui::explore::{top_bar, FIGURE};
use gui::headless::Headless;
use gui::layout::Layout;
use gui::mock::MockEngine;
use gui::side::MockSide;
use gui::windows::{console, entry, run};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const NONE: Modifiers = Modifiers::NONE;
/// R-466 K11, K13: the tolerance of "at the preset's values".
const TOL: f64 = 1e-12;
/// A key no command has: it turns keyboard navigation on and does nothing else.
const UNBOUND: Key = Key::F12;

/// A row of §G7's table: the preset's axes, base point, centre and window.
type Row = ((usize, usize), Latent, (f64, f64), f64);

/// §G7's table as it was transcribed, each preset's axes, base point, centre and window, its `z_β` the control of the
/// sigmoid β link the table was written under, `β = π·σ(z_β)`.
const G7_SIGMOID: [Row; 6] = {
    let main = [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333];
    [
        ((0, 1), main, (0.180, 0.410), 1.0),
        (
            (2, 3),
            [0.250, 0.500, 0.125, -0.250, 0.0625, 0.375, 0.250, -0.125],
            (0.125, -0.250),
            0.5,
        ),
        ((4, 5), main, (0.0, 0.312), 1.0),
        ((6, 7), main, (0.333, 0.333), 1.0),
        ((0, 6), main, (0.180, 0.333), 1.0),
        ((5, 6), main, (0.312, 0.333), 1.0),
    ]
};

/// `z_β` of the main base point and of the second preset's, each the control of the periodic β link, `β = z_β + π/2`,
/// at the same β the table's value gave: `π·σ(0.410) − π/2` and `π·σ(0.500) − π/2`.
const Z_BETA: [f64; 2] = [0.31757693755701344, 0.3847173352672657];

/// §G7's table with each `z_β` converted: the base points', and the first preset's centre, the one preset whose plane
/// runs along `z_β`; its window is the same number.
const G7: [Row; 6] = {
    let mut table = G7_SIGMOID;
    let mut p = 0;
    while p < table.len() {
        table[p].1[1] = Z_BETA[if p == 1 { 1 } else { 0 }];
        p += 1;
    }
    table[0].2 .1 = Z_BETA[0];
    table
};

/// The periodic link's control at the β the sigmoid link gave its control `z`: `π·σ(z) − π/2`.
fn converted(z: f64) -> f64 {
    PI / (1.0 + (-z).exp()) - FRAC_PI_2
}

/// Asserts that `check` panics: the check can fail (R-176's control, run in the test).
fn rejects(what: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    assert!(
        outcome.is_err(),
        "the check passed on {what}, which it must reject"
    );
}

fn e(i: usize, s: f64) -> Latent {
    let mut v = [0.0; LATENT_DIM];
    v[i] = s;
    v
}

/// R-457 E1's basis, written out here: `u₁ = cos τ₁ e_a + sin τ₁ e_X`, `u₂ = cos τ₂ e_b + sin τ₂ e_Y`, `q₁ = σ(cos γ u₁ +
/// sin γ u₂)`, `q₂ = σ(cos γ u₂ − sin γ u₁)`.
fn e1_basis(
    (a, b): (usize, usize),
    (x, y): (usize, usize),
    sigma: f64,
    (t1, t2, g): (f64, f64, f64),
) -> (Latent, Latent) {
    let (mut u1, mut u2) = ([0.0; LATENT_DIM], [0.0; LATENT_DIM]);
    u1[a] = t1.cos();
    u1[x] += t1.sin();
    u2[b] = t2.cos();
    u2[y] += t2.sin();
    let (mut q1, mut q2) = ([0.0; LATENT_DIM], [0.0; LATENT_DIM]);
    for i in 0..LATENT_DIM {
        q1[i] = sigma * (g.cos() * u1[i] + g.sin() * u2[i]);
        q2[i] = sigma * (g.cos() * u2[i] - g.sin() * u1[i]);
    }
    (q1, q2)
}

/// `edits` applied to `sim`: a reset and Home may edit only `z₀` and the basis, so any other field panics here, which
/// also holds the targets, H, V and D still. The slice frame's angles, stored beside the basis, follow it in the same
/// edit: an edit of the frame that changes nothing else carries the basis.
fn apply(sim: &mut SimConfig, edits: &[SetField]) {
    for edit in edits {
        match &edit.edit {
            Edit::Sim(SimField::Z0(z0)) => sim.plane.z0 = *z0,
            Edit::Sim(SimField::Basis { q1, q2 }) => {
                sim.plane.q1 = *q1;
                sim.plane.q2 = *q2;
            }
            Edit::Sim(SimField::SliceFrame {
                frame,
                basis: Some((q1, q2)),
            }) if SliceFrame {
                tau1: 0.0,
                tau2: 0.0,
                ..*frame
            } == SliceFrame {
                tau1: 0.0,
                tau2: 0.0,
                ..sim.slice.frame
            } =>
            {
                sim.slice.frame = *frame;
                sim.plane.q1 = *q1;
                sim.plane.q2 = *q2;
            }
            other => panic!("a reset edited {other:?}"),
        }
    }
}

fn near(a: &Latent, b: &Latent) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= TOL)
}

fn base_sim() -> SimConfig {
    let (mut app, mut h) = rig();
    let _ = h.frame(&mut app, Vec::new());
    app.snapshot().sim.clone()
}

/// `base` at preset `p`, the pose given, targets `(x, y)`, `z₀` off the base point in all eight coordinates.
fn pose(
    base: &SimConfig,
    p: usize,
    (x, y): (usize, usize),
    sigma: f64,
    angles: (f64, f64, f64),
) -> SimConfig {
    let mut sim = base.clone();
    let (a, b) = PRESETS[p];
    let (q1, q2) = e1_basis((a, b), (x, y), sigma, angles);
    sim.plane = Plane {
        z0: std::array::from_fn(|i| PRESET_HOMES[p].base[i] + 0.0625 * (i as f64 + 1.0)),
        q1,
        q2,
    };
    // The basis is Lean each axis's, its angles stored as set beside it.
    sim.slice.frame = SliceFrame {
        normal: u32::try_from(slice_axis(a, b)).expect("an index"),
        tilt_x: u32::try_from(x).expect("an index"),
        tilt_y: u32::try_from(y).expect("an index"),
        tilt_map: TiltMap::Lean,
        tau1: angles.0.to_degrees(),
        tau2: angles.1.to_degrees(),
    };
    sim
}

/// Whether `after` is what `section`'s reset of `sim` must leave (K2).
fn section_ok(
    sim: &SimConfig,
    after: &SimConfig,
    p: usize,
    (x, y): (usize, usize),
    sigma: f64,
    angles: (f64, f64, f64),
    section: Section,
) -> bool {
    let (a, b) = PRESETS[p];
    let home_at = PRESET_HOMES[p];
    let (z, was) = (&after.plane.z0, &sim.plane.z0);
    match section {
        Section::SliceCentre => {
            (0..LATENT_DIM).all(|i| {
                let want = if i == a || i == b {
                    was[i]
                } else {
                    home_at.base[i]
                };
                z[i].to_bits() == want.to_bits()
            }) && after.plane.q1 == sim.plane.q1
                && after.plane.q2 == sim.plane.q2
        }
        Section::Tilt => {
            z == was && near(&after.plane.q1, &e(a, sigma)) && near(&after.plane.q2, &e(b, sigma))
        }
        Section::Navigate => {
            let (q1, q2) = e1_basis((a, b), (x, y), home_at.window, angles);
            (0..LATENT_DIM).all(|i| {
                let want = if i == a || i == b {
                    home_at.base[i]
                } else {
                    was[i]
                };
                (z[i] - want).abs() <= TOL
            }) && near(&after.plane.q1, &q1)
                && near(&after.plane.q2, &q2)
        }
    }
}

/// `section`'s reset is dimmed on `after`.
fn dimmed_after(after: &SimConfig, section: Section) -> Result<(), String> {
    if enabled(after, section) {
        return Err(format!("{section:?} still live after its reset"));
    }
    Ok(())
}

/// `sim` reads as preset `p`.
fn reads_preset(sim: &SimConfig, p: usize) -> Result<(), String> {
    match View::read(sim).preset {
        Some(read) if read == p => Ok(()),
        read => Err(format!("the preset read {read:?}")),
    }
}

/// `s` is preset `p`'s home view, with Home dimmed on it.
fn home_view(s: &SimConfig, p: usize) -> Result<(), String> {
    let (a, b) = PRESETS[p];
    let w = PRESET_HOMES[p].window;
    if !(near(&s.plane.z0, &PRESET_HOMES[p].base)
        && near(&s.plane.q1, &e(a, w))
        && near(&s.plane.q2, &e(b, w)))
    {
        return Err(format!("left {:?}", s.plane));
    }
    if home_enabled(s) {
        return Err("Home live at home".to_owned());
    }
    Ok(())
}

/// One section's reset from `sim`, checked against K2.
fn check_section(
    sim: &SimConfig,
    p: usize,
    targets: (usize, usize),
    sigma: f64,
    angles: (f64, f64, f64),
    section: Section,
) -> Result<(), String> {
    let edits = command(sim, section);
    if section == Section::Tilt && angles == (0.0, 0.0, 0.0) {
        // At home already: dimmed, and it sends nothing (K10).
        return if edits.is_empty() {
            Ok(())
        } else {
            Err("Tilt at home sent edits".to_owned())
        };
    }
    if edits.is_empty() {
        return Err(format!("{section:?}: a reset that does nothing"));
    }
    let mut after = sim.clone();
    apply(&mut after, &edits);
    dimmed_after(&after, section)?;
    if !section_ok(sim, &after, p, targets, sigma, angles, section) {
        return Err(format!(
            "{section:?} moved what it must not: {:?}",
            after.plane
        ));
    }
    Ok(())
}

/// The sweep: `Err` names the first pose that fails.
fn sweep(
    base: &SimConfig,
    run: impl Fn(&SimConfig, usize, (usize, usize), f64, (f64, f64, f64)) -> Result<(), String>,
) -> Result<usize, String> {
    let taus = [-FRAC_PI_2, -1.1, -0.2, 0.0, 0.3, 1.3, FRAC_PI_2];
    let gammas = [-PI, -2.0, -0.4, 0.0, 0.7, 2.5, PI];
    let mut n = 0;
    for p in 0..PRESETS.len() {
        let (a, b) = PRESETS[p];
        let choices = target_choices(a, b);
        for &x in &choices {
            for &y in &choices {
                for &sigma in &[PRESET_HOMES[p].window / 8.0, PRESET_HOMES[p].window * 3.0] {
                    for &t1 in &taus {
                        for &t2 in &taus {
                            // Both tilted fully into one target: the two vectors coincide, no plane.
                            if x == y && t1.abs() == FRAC_PI_2 && t2.abs() == FRAC_PI_2 {
                                continue;
                            }
                            for &g in &gammas {
                                let angles = (t1, t2, g);
                                let sim = pose(base, p, (x, y), sigma, angles);
                                run(&sim, p, (x, y), sigma, angles).map_err(|why| {
                                    format!(
                                        "preset {p}, X {x}, Y {y}, σ {sigma}, {angles:?}: {why}"
                                    )
                                })?;
                                n += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(n)
}

fn rig() -> (App<MockSide>, Headless) {
    (
        App::new(MockSide::new(MockEngine::frozen(), None), FORMAT),
        Headless::new(SIZE, PIXELS_PER_POINT),
    )
}

struct Rig {
    app: App<MockSide>,
    h: Headless,
}

impl Rig {
    fn new(p: usize) -> Self {
        let (mut app, mut h) = rig();
        let _ = h.frame(&mut app, Vec::new());
        let (a, b) = PRESETS[p];
        let w = PRESET_HOMES[p].window;
        app.set_field(z0_edit(PRESET_HOMES[p].base));
        app.set_field(basis_edit((e(a, w), e(b, w))));
        let mut rig = Self { app, h };
        rig.idle(3);
        rig
    }

    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            let _ = self.h.frame(&mut self.app, Vec::new());
        }
    }

    fn sim(&self) -> &SimConfig {
        &self.app.snapshot().sim
    }

    fn depth(&self) -> u32 {
        self.app.snapshot().history.undo_depth
    }

    /// All three sections off home: `z₀` in all eight coordinates, the tilts on, the scale doubled. Directly through
    /// the contract, each edit its own entry.
    fn moved(&mut self) {
        let p = View::read(self.sim()).preset.expect("a preset");
        let (a, b) = PRESETS[p];
        let frame = self.sim().slice.frame;
        let (x, y) = (frame.tilt_x as usize, frame.tilt_y as usize);
        let w = PRESET_HOMES[p].window;
        let z0: Latent =
            std::array::from_fn(|i| PRESET_HOMES[p].base[i] + 0.03125 * (i as f64 + 1.0));
        self.app.set_field(z0_edit(z0));
        self.app.set_field(basis_edit(e1_basis(
            (a, b),
            (x, y),
            2.0 * w,
            (0.3, -0.2, 0.4),
        )));
        self.idle(3);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for events in capture::key(key, modifiers) {
            let _ = self.h.frame(&mut self.app, events);
        }
        self.idle(1);
    }

    /// The focus at `id`, keyboard navigation on.
    fn focus(&mut self, id: &str) {
        self.app.view.focus.path = self.app.keyboard.tree(self.app.view.mode).path_to(id);
        self.key(UNBOUND, NONE);
    }

    fn click(&mut self, at: Pos2) {
        for events in capture::click(at) {
            let _ = self.h.frame(&mut self.app, events);
        }
        self.idle(1);
    }

    fn click_scope(&mut self, id: &str) {
        let at = self
            .app
            .keyboard
            .place_of(id)
            .unwrap_or_else(|| panic!("{id} placed"))
            .rect
            .center();
        self.click(at);
    }

    fn canvas(&self) -> Rect {
        Layout::with_splits(self.h.screen(), PIXELS_PER_POINT, &self.app.splits).figure
    }

    fn button(&self) -> Rect {
        home_rect(self.canvas())
    }

    fn open(&mut self, window: Window) {
        self.idle(1);
        self.app.open_window(&self.h.ctx, window, None);
        self.idle(4);
    }

    fn drawn(&self, window: Window) -> Rect {
        self.app
            .keyboard
            .place_of(entry(window).scope)
            .unwrap_or_else(|| panic!("{window:?} drawn"))
            .rect
    }

    /// A pointer drag from `from` to `to`, released, then frames to settle.
    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
        for k in 1..=4 {
            frames.push(vec![Event::PointerMoved(
                from + (to - from) * (k as f32 / 4.0),
            )]);
        }
        frames.push(vec![button(to, false)]);
        for events in frames {
            let _ = self.h.frame(&mut self.app, events);
        }
        self.idle(4);
    }

    /// Asserts the preset's home view, within R-466's tolerance.
    fn at_home(&self, p: usize, what: &str) {
        let (a, b) = PRESETS[p];
        let w = PRESET_HOMES[p].window;
        let plane = &self.sim().plane;
        assert!(
            near(&plane.z0, &PRESET_HOMES[p].base),
            "{what}: z₀ {plane:?}"
        );
        assert!(near(&plane.q1, &e(a, w)), "{what}: q₁ {plane:?}");
        assert!(near(&plane.q2, &e(b, w)), "{what}: q₂ {plane:?}");
    }

    /// The tooltips showing after the pointer rests at `at`.
    fn tooltip(&mut self, at: Pos2) -> String {
        let _ = self.h.frame(&mut self.app, vec![Event::PointerMoved(at)]);
        let mut texts = String::new();
        for _ in 0..80 {
            let out = self.h.frame(&mut self.app, Vec::new());
            for clipped in &out.shapes {
                flatten(&clipped.shape, &mut texts);
            }
        }
        texts
    }
}

fn flatten(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-224: the table.

fn check_table(table: &[Row; 6]) {
    for (p, &(axes, base, centre, window)) in table.iter().enumerate() {
        assert_eq!(PRESETS[p], axes, "preset {p}'s axes");
        assert_eq!(PRESET_HOMES[p].base, base, "preset {p}'s base point");
        assert_eq!(
            PRESET_HOMES[p].centre(axes.0, axes.1),
            centre,
            "preset {p}'s centre"
        );
        assert_eq!(PRESET_HOMES[p].window, window, "preset {p}'s window");
    }
}

#[test]
fn qa_presets_carry_g7_table() {
    check_table(&G7);
    // Each converted `z_β` is the table's own through the conversion, to a few ulps of its rounding.
    for (p, (new, old)) in G7.iter().zip(&G7_SIGMOID).enumerate() {
        let (z, want) = (new.1[1], converted(old.1[1]));
        assert!(
            (z - want).abs() <= 4.0 * f64::EPSILON,
            "preset {p}'s z_β {z}, converted {want}"
        );
    }
    rejects("a z_β left as the sigmoid link's", || {
        assert!((G7_SIGMOID[0].1[1] - converted(0.410)).abs() <= 4.0 * f64::EPSILON)
    });
    // Control: the table as transcribed, its `z_β` still the sigmoid link's.
    rejects("the table before the conversion", || {
        check_table(&G7_SIGMOID)
    });
    assert_ne!(PRESET_HOMES[0].base, PRESET_HOMES[1].base, "other values");
    let (mu1, mu2) = (PRESET_HOMES[0].base[6], PRESET_HOMES[0].base[7]);
    assert!(
        mu1 != 0.0 && mu2 != 0.0,
        "non-zero masses in the test preset"
    );
    // Control: a table a digit off.
    let mut wrong = G7;
    wrong[1].3 = 1.0;
    rejects("a window the table does not hold", || check_table(&wrong));
}

#[test]
fn qa_mock_opens_at_home() {
    let (mut app, mut h) = rig();
    let _ = h.frame(&mut app, Vec::new());
    let at_home = |app: &App<MockSide>| {
        assert!(!home_enabled(&app.snapshot().sim), "the mock opens at home");
    };
    at_home(&app);
    // Control: the same check on the app moved.
    let mut z0 = app.snapshot().sim.plane.z0;
    z0[2] += 0.25;
    app.set_field(z0_edit(z0));
    let _ = h.frame(&mut app, Vec::new());
    rejects("an app moved off home", || at_home(&app));
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-218: at every tilt.

#[test]
fn qa_each_reset_alone_over_every_preset_target_and_tilt() {
    let base = base_sim();
    let n = sweep(&base, |sim, p, targets, sigma, angles| {
        reads_preset(sim, p)?;
        for section in SECTIONS {
            check_section(sim, p, targets, sigma, angles, section)?;
        }
        Ok(())
    })
    .unwrap_or_else(|why| panic!("{why}"));
    assert!(n > 100_000, "the sweep ran {n} poses");

    // Controls, each what a GUI with the fault would leave, from one tilted pose with `z_μ1` as Y.
    let (p, targets, sigma, angles) = (0, (5, 6), 2.0, (0.3, 0.4, 0.2));
    let sim = pose(&base, p, targets, sigma, angles);
    let good =
        |after: &SimConfig, section| section_ok(&sim, after, p, targets, sigma, angles, section);
    // A reset that does nothing, on the check of what it leaves and on the check that it dims.
    for section in SECTIONS {
        rejects("a reset that does nothing", || assert!(good(&sim, section)));
        assert!(dimmed_after(&sim, section).is_err(), "{section:?} is live");
    }
    // Another preset's reading: the pose is not preset 1's.
    assert!(reads_preset(&sim, 1).is_err(), "the pose is preset {p}'s");
    // K2's first reading: `z₀ ← z₀ + P⊥(b − z₀)`, across the tilted plane.
    let mut across = sim.clone();
    let (q1, q2) = (sim.plane.q1, sim.plane.q2);
    let dot = |u: &Latent, v: &Latent| u.iter().zip(v).map(|(a, b)| a * b).sum::<f64>();
    let d: Latent = std::array::from_fn(|i| PRESET_HOMES[p].base[i] - sim.plane.z0[i]);
    let (g11, g12, g22) = (dot(&q1, &q1), dot(&q1, &q2), dot(&q2, &q2));
    let (d1, d2) = (dot(&d, &q1), dot(&d, &q2));
    let det = g11 * g22 - g12 * g12;
    let (s, t) = ((g22 * d1 - g12 * d2) / det, (g11 * d2 - g12 * d1) / det);
    for i in 0..LATENT_DIM {
        across.plane.z0[i] += d[i] - s * q1[i] - t * q2[i];
    }
    rejects("a Slice centre reset across the tilted plane", || {
        assert!(good(&across, Section::SliceCentre))
    });
    // A reset to literal zero.
    let mut zeroed = sim.clone();
    for i in (0..LATENT_DIM).filter(|i| ![0, 1].contains(i)) {
        zeroed.plane.z0[i] = 0.0;
    }
    rejects("a Slice centre reset to literal zero", || {
        assert!(good(&zeroed, Section::SliceCentre))
    });
    // A reset that also resets another section.
    let mut both = sim.clone();
    apply(&mut both, &command(&sim, Section::Tilt));
    apply(&mut both, &command(&sim, Section::SliceCentre));
    rejects("a Tilt reset that also resets Slice centre", || {
        assert!(good(&both, Section::Tilt))
    });
}

#[test]
fn qa_three_resets_in_all_orders_are_home_over_every_preset_target_and_tilt() {
    const ORDERS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let base = base_sim();
    let n = sweep(&base, |sim, p, _, _, _| {
        for order in ORDERS {
            let mut s = sim.clone();
            for i in order {
                let edits = command(&s, SECTIONS[i]);
                apply(&mut s, &edits);
            }
            home_view(&s, p).map_err(|why| format!("{order:?}: {why}"))?;
        }
        let mut s = sim.clone();
        apply(&mut s, &home(sim));
        home_view(&s, p).map_err(|why| format!("Home: {why}"))
    })
    .unwrap_or_else(|why| panic!("{why}"));
    assert!(n > 100_000, "the sweep ran {n} poses");
    // Controls: the check on a pose off home, and two of the three, neither of which is it.
    let sim = pose(&base, 1, (0, 6), 0.25, (0.3, 0.2, 0.1));
    assert!(home_view(&sim, 1).is_err(), "the pose is off home");
    let mut s = sim.clone();
    for section in [Section::Tilt, Section::Navigate] {
        let edits = command(&s, section);
        apply(&mut s, &edits);
    }
    rejects("two resets taken for Home", || {
        assert!(near(&s.plane.z0, &PRESET_HOMES[1].base))
    });
    assert!(home_view(&s, 1).is_err(), "two resets are no Home");
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-222: the preset's coordinates, never the row's figures.

#[test]
fn qa_dimming_tilted_reads_the_preset_coordinates() {
    let base = base_sim();
    let w = PRESET_HOMES[1].window;
    let mut sim = pose(&base, 1, (0, 6), w, (0.4, -0.3, 0.2));
    sim.plane.z0 = PRESET_HOMES[1].base;
    let slice_dimmed = |s: &SimConfig| {
        assert!(!enabled(s, Section::SliceCentre), "z₀ is at the base point");
    };
    let navigate_dimmed = |s: &SimConfig| {
        assert!(
            !enabled(s, Section::Navigate),
            "z₀ at the centre, σ at the window"
        );
    };
    slice_dimmed(&sim);
    navigate_dimmed(&sim);
    assert!(enabled(&sim, Section::Tilt));
    assert!(home_enabled(&sim));
    // Controls: a coordinate on an axis moved lights Navigate alone, one off them Slice centre alone; untilted and at
    // the window, Tilt and Home are dimmed.
    let mut moved = sim.clone();
    moved.plane.z0[2] += 1e-9;
    rejects("z₀ moved on an axis", || navigate_dimmed(&moved));
    slice_dimmed(&moved);
    let mut moved = sim.clone();
    moved.plane.z0[6] += 1e-9;
    rejects("z₀ moved off the axes", || slice_dimmed(&moved));
    navigate_dimmed(&moved);
    let mut untilted = sim.clone();
    apply(&mut untilted, &command(&sim, Section::Tilt));
    rejects("Tilt at home read as live", || {
        assert!(enabled(&untilted, Section::Tilt))
    });
    rejects("Home at home read as live", || {
        assert!(home_enabled(&untilted))
    });
    // A window of 0.5: the zoom compared as log₂(σ / σ_h), on both sides of K11's tolerance.
    let scaled = |octaves: f64| {
        let mut s = base.clone();
        let (a, b) = PRESETS[1];
        let sigma = w * octaves.exp2();
        s.plane = Plane {
            z0: PRESET_HOMES[1].base,
            q1: e(a, sigma),
            q2: e(b, sigma),
        };
        s
    };
    assert!(!enabled(&scaled(5e-13), Section::Navigate));
    assert!(enabled(&scaled(5e-12), Section::Navigate));
    rejects("σ = 1 taken for the window of a preset of 0.5", || {
        assert!(!enabled(&scaled(1.0), Section::Navigate))
    });
}

#[test]
fn qa_no_preset_every_command_is_empty() {
    // A basis out of every preset's frame: all eight coordinates in both vectors.
    let mut none = Rig::new(0);
    none.app.set_field(basis_edit((
        std::array::from_fn(|i| 0.1 + 0.01 * i as f64),
        std::array::from_fn(|i| 0.3 - 0.02 * i as f64),
    )));
    none.idle(3);
    let sim = none.sim();
    assert_eq!(View::read(sim).preset, None, "no preset holds it");
    let dimmed = |s: &SimConfig| {
        for section in SECTIONS {
            assert!(!enabled(s, section));
        }
        assert!(!home_enabled(s));
    };
    let empty = |s: &SimConfig| {
        for section in SECTIONS {
            assert!(command(s, section).is_empty());
        }
        assert!(home(s).is_empty());
    };
    let no_preset = |s: &SimConfig| assert_eq!(reset::dimmed_because(s), NO_PRESET);
    dimmed(sim);
    empty(sim);
    no_preset(sim);
    // Controls: the same three checks on a moved view with its preset active, read back from the app.
    let mut live = Rig::new(0);
    live.moved();
    assert!(View::read(live.sim()).preset.is_some(), "a preset holds it");
    rejects("a moved view dimmed", || dimmed(live.sim()));
    rejects("a moved view with no command", || empty(live.sim()));
    rejects("a preset read as none", || no_preset(live.sim()));
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-219: the Home key, wherever the focus is.

/// The Home key on `rig`, moved, with the focus where it is: the home view of preset `p`, one entry, the focus and the
/// mode unchanged. The same check is run on the moved view before the key, and on each fault set in the app after it: a
/// focus moved, a mode left, an entry too many.
fn check_home_key(rig: &mut Rig, p: usize, what: &str, modifiers: Modifiers) {
    let (path, mode) = (rig.app.view.focus.path.clone(), rig.app.view.focus.mode);
    let depth = rig.depth();
    let landed = |rig: &Rig| {
        rig.at_home(p, what);
        assert_eq!(rig.depth(), depth + 1, "{what}: one entry");
        assert_eq!(rig.app.view.focus.path, path, "{what}: the focus stays");
        assert_eq!(rig.app.view.focus.mode, mode, "{what}: the mode stays");
    };
    rejects(&format!("{what}: a view off home"), || landed(rig));
    rig.key(Key::Home, modifiers);
    landed(rig);
    rig.app.view.focus.mode = match mode {
        KeyMode::Navigation => KeyMode::Interaction,
        KeyMode::Interaction => KeyMode::Navigation,
    };
    rejects(&format!("{what}: a mode left"), || landed(rig));
    rig.app.view.focus.mode = mode;
    rig.app.view.focus.path.pop();
    rejects(&format!("{what}: a focus moved"), || landed(rig));
    rig.app.view.focus.path.clone_from(&path);
    let z0 = rig.sim().plane.z0;
    let mut off = z0;
    off[2] += 0.25;
    rig.app.set_field(z0_edit(off));
    rig.app.set_field(z0_edit(z0));
    rig.idle(1);
    rejects(&format!("{what}: more entries"), || landed(rig));
}

/// The Home key from `id`, `enter` going in first, on a moved rig.
fn home_from(setup: impl Fn(&mut Rig), id: &str, enter: bool, modifiers: Modifiers) {
    let mut rig = Rig::new(0);
    setup(&mut rig);
    rig.moved();
    rig.focus(id);
    if enter {
        rig.key(Key::Enter, NONE);
        assert_eq!(rig.app.view.focus.mode, KeyMode::Interaction, "{id}");
    }
    check_home_key(&mut rig, 0, id, modifiers);
}

#[test]
fn qa_home_key_on_elements_of_every_kind() {
    let plain = |_: &mut Rig| {};
    let run_open = |rig: &mut Rig| rig.open(Window::Run);
    let console_open = |rig: &mut Rig| rig.open(Window::Console);
    home_from(plain, gui::explore::time::SCRUBBER, true, NONE);
    home_from(plain, mv::ZOOM, true, NONE);
    home_from(plain, mv::TILT_X, false, NONE);
    home_from(run_open, run::T_HORIZON, false, NONE);
    home_from(run_open, run::T_HORIZON, true, NONE);
    home_from(console_open, console::HEADER, false, NONE);
    home_from(console_open, console::LOG, false, NONE);
    // Shift and Alt leave it Home.
    home_from(plain, FIGURE, false, Modifiers::SHIFT);
    home_from(plain, mv::SLIDERS[2], true, Modifiers::ALT);
    // Control: End and Page Up are no Home.
    let mut rig = Rig::new(0);
    rig.moved();
    let before = rig.sim().plane.clone();
    rig.focus(FIGURE);
    rig.key(Key::End, NONE);
    rig.key(Key::PageUp, NONE);
    let untouched = |rig: &Rig| assert_eq!(rig.sim().plane, before);
    untouched(&rig);
    rejects("a Home key that did nothing", || {
        rig.key(Key::PageDown, NONE);
        rig.at_home(0, "Page Down")
    });
    // The same check after a real Home.
    rig.key(Key::Home, NONE);
    rejects("the Home key taken for End", || untouched(&rig));
}

#[test]
fn qa_home_key_with_a_menu_open_and_on_the_stain_page() {
    // View's menu open from the keyboard.
    let mut rig = Rig::new(0);
    rig.moved();
    rig.focus("view");
    rig.key(Key::Enter, NONE);
    check_home_key(&mut rig, 0, "View's menu open", NONE);
    // On the Stain page, navigating and interacting.
    for enter in [false, true] {
        let mut rig = Rig::new(1);
        rig.moved();
        rig.app.view.mode = Mode::Stain;
        rig.idle(3);
        rig.focus(gui::stain::CANVAS);
        if enter {
            rig.key(Key::Enter, NONE);
        }
        check_home_key(&mut rig, 1, "the Stain page", NONE);
    }
}

#[test]
fn qa_home_key_after_a_mouse_click_acts_and_shows_the_ring() {
    let mut rig = Rig::new(0);
    rig.moved();
    let hidden = |rig: &Rig| assert!(!rig.app.keyboard.navigating(), "the click hid the ring");
    let shown = |rig: &Rig| assert!(rig.app.keyboard.navigating(), "the key shows the ring (K1)");
    rig.key(UNBOUND, NONE);
    rejects("the ring on before the click", || hidden(&rig));
    let beside = rig.button().center() - vec2(90.0, -40.0);
    rig.click(beside);
    hidden(&rig);
    rejects("the ring off after the click", || shown(&rig));
    rejects("a view off home", || rig.at_home(0, "after a click"));
    rig.key(Key::Home, NONE);
    rig.at_home(0, "after a click");
    shown(&rig);
}

/// Slider 2's number box on a moved rig: `.25` typed over its text, the Home key if `home_key`, `-`, Enter. Returns the
/// rig, and `q₁` when the text was typed.
fn type_in_the_box(home_key: bool) -> (Rig, Latent) {
    let mut rig = Rig::new(0);
    rig.moved();
    let row = rig
        .app
        .keyboard
        .place_of(mv::SLIDERS[2])
        .expect("placed")
        .rect;
    let out = rig.h.frame(&mut rig.app, Vec::new());
    let update = out.platform_output.accesskit_update.expect("a tree");
    let at = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::SpinButton)
        .filter_map(|(_, n)| n.bounds())
        .map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
        .find(|c| (c.y - row.center().y).abs() < row.height() && c.x > row.min.x)
        .expect("slider 2's number box");
    rig.click(at);
    let select_all = Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let _ = rig.h.frame(&mut rig.app, vec![select_all]);
    let _ = rig
        .h
        .frame(&mut rig.app, vec![Event::Text(".25".to_owned())]);
    let q1 = rig.sim().plane.q1;
    if home_key {
        rig.key(Key::Home, NONE);
    }
    (rig, q1)
}

/// The rest of [`type_in_the_box`]: `-` at the caret, then Enter.
fn finish_typing(rig: &mut Rig) {
    let _ = rig.h.frame(&mut rig.app, vec![Event::Text("-".to_owned())]);
    rig.key(Key::Enter, NONE);
    rig.idle(2);
}

#[test]
fn qa_home_key_in_a_number_box_moves_the_caret() {
    let nothing_reset =
        |rig: &Rig, q1: &Latent| assert_eq!(rig.sim().plane.q1, *q1, "nothing reset");
    let caret_at_start = |rig: &Rig| {
        assert_eq!(rig.sim().plane.z0[2], -0.25, "the caret went to the start");
        assert_ne!(rig.sim().plane.z0[2], PRESET_HOMES[0].base[2]);
    };
    let (mut rig, q1) = type_in_the_box(true);
    nothing_reset(&rig, &q1);
    finish_typing(&mut rig);
    caret_at_start(&rig);
    // Control: the same script without the key leaves the caret at the end, ".25-", which is no number.
    let (mut plain, _) = type_in_the_box(false);
    finish_typing(&mut plain);
    rejects("a key that left the caret", || caret_at_start(&plain));
    // Control: the key out of the field is Home, which resets `q₁`.
    let mut home_run = Rig::new(0);
    home_run.moved();
    let q1 = home_run.sim().plane.q1;
    home_run.key(Key::Home, NONE);
    home_run.at_home(0, "the key out of the field");
    rejects("a Home run from the field", || {
        nothing_reset(&home_run, &q1)
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-219, K7: the button.

#[test]
fn qa_home_button_tooltips() {
    let mut rig = Rig::new(0);
    let at = rig.button().center();
    let texts = rig.tooltip(at);
    assert!(texts.contains(ALREADY_HOME), "dimmed at home: {texts}");
    rejects("a dimmed button read as live", || {
        assert!(texts.contains(HOME_TOOLTIP))
    });
    // No preset: the tooltip says so.
    let q1: Latent = std::array::from_fn(|i| 0.1 + 0.01 * i as f64);
    let q2: Latent = std::array::from_fn(|i| 0.3 - 0.02 * i as f64);
    let mut rig = Rig::new(0);
    rig.app.set_field(basis_edit((q1, q2)));
    rig.idle(3);
    let texts = rig.tooltip(at);
    assert!(texts.contains(NO_PRESET), "no preset: {texts}");
    rejects("no preset read as at home", || {
        assert!(texts.contains(ALREADY_HOME))
    });
    // Live.
    let mut rig = Rig::new(0);
    rig.moved();
    let texts = rig.tooltip(at);
    assert!(texts.contains(HOME_TOOLTIP), "live: {texts}");
    rejects("a live button read as dimmed", || {
        assert!(texts.contains(ALREADY_HOME))
    });
    rejects("a live button read as no preset", || {
        assert!(texts.contains(NO_PRESET))
    });
}

/// A window lying over the button's corner, which is not the figure: the click is the window's.
#[test]
fn qa_home_button_does_not_take_a_click_on_a_window_over_it() {
    let mut rig = Rig::new(0);
    rig.moved();
    rig.open(Window::Run);
    let corner = rig.button().center();
    // The window is dragged so that its title, a label that takes no command, lies over the corner: found where it is
    // drawn, so the click tests the window's cover and not one of its controls. The title, not a row below it, as the
    // corner sits near the screen's top, where the window cannot rise further.
    let title = |rig: &mut Rig| {
        let output = rig.h.frame(&mut rig.app, Vec::new());
        let scale = rig.h.pixels_per_point();
        let window = rig.drawn(Window::Run);
        rig.h
            .names(&output)
            .into_iter()
            .filter(|n| n.name == run::TITLE)
            .filter_map(|n| n.rect)
            .map(|r| {
                Rect::from_min_max(
                    pos2(r[0] as f32 / scale, r[1] as f32 / scale),
                    pos2(r[2] as f32 / scale, r[3] as f32 / scale),
                )
            })
            .find(|r| window.contains(r.center()))
            .expect("Run's title drawn in its window")
    };
    let at = title(&mut rig).center();
    rig.drag(at, corner);
    let r = rig.drawn(Window::Run);
    assert!(r.expand(-4.0).contains(corner), "{r:?} covers {corner:?}");
    let l = title(&mut rig);
    assert!(
        l.expand(1.0).contains(corner),
        "the title {l:?} over {corner:?}"
    );
    let (plane, depth) = (rig.sim().plane.clone(), rig.depth());
    let unmoved = |rig: &Rig| assert_eq!(rig.sim().plane, plane, "the click was the window's");
    let no_command = |rig: &Rig| assert_eq!(rig.depth(), depth, "no command");
    rig.click(corner);
    unmoved(&rig);
    no_command(&rig);
    // Control: with the window closed, the same click is Home, which the same two checks refuse.
    rig.app.close_window(&rig.h.ctx, Window::Run);
    rig.idle(3);
    rig.click(corner);
    rig.at_home(0, "the button uncovered");
    rejects("a click that moved the view", || unmoved(&rig));
    rejects("a click that ran a command", || no_command(&rig));
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-221: one entry, every way, locked and free.

type Way = (&'static str, fn(&mut Rig));

fn ways() -> Vec<Way> {
    vec![
        ("Slice centre's reset", |rig| {
            rig.click_scope(Section::SliceCentre.scope())
        }),
        ("Tilt's reset", |rig| rig.click_scope(Section::Tilt.scope())),
        ("Navigate's reset", |rig| {
            rig.click_scope(Section::Navigate.scope())
        }),
        ("the Home button", |rig| {
            let at = rig.button().center();
            rig.click(at);
        }),
        ("the Home key", |rig| rig.key(Key::Home, NONE)),
        ("View › Home", |rig| {
            rig.focus(top_bar::HOME.0);
            rig.key(Key::Enter, NONE);
        }),
    ]
}

/// A moved rig on the second preset, locked if `locked`, the pin off the centre, so the lock's rule has work to do.
fn entry_rig(locked: bool) -> Rig {
    let mut rig = Rig::new(1);
    rig.moved();
    if locked {
        let plane = rig.sim().plane.clone();
        let z_locked: Latent =
            std::array::from_fn(|i| plane.z0[i] + 0.25 * plane.q1[i] - 0.5 * plane.q2[i]);
        rig.app.set_field(lock_edit(Lock {
            locked: true,
            z_locked,
        }));
        rig.idle(3);
    }
    rig
}

/// Every way to a command is one entry, one undo restoring it bit for bit and one redo setting it again. Each check is
/// also run on the state that refutes it, read back from the app: before the way, before the undo, before the redo, and
/// after a further edit and a changed lock; then on a Home really sent as separate entries.
fn one_entry(locked: bool) {
    for (what, way) in ways() {
        let mut rig = entry_rig(locked);
        let (before, lock, depth) = (rig.sim().plane.clone(), rig.sim().lock.clone(), rig.depth());
        let acted = |rig: &Rig| assert_ne!(rig.sim().plane, before, "{what} acted");
        let one = |rig: &Rig| assert_eq!(rig.depth(), depth + 1, "{what}: one entry");
        let lock_kept = |rig: &Rig| assert_eq!(rig.sim().lock, lock, "{what}: the lock stays");
        let undone = |rig: &Rig| assert_eq!(rig.depth(), depth, "{what}: one undo");
        let restored = |rig: &Rig| {
            assert_eq!(rig.sim().plane, before, "{what}: restored bit for bit");
        };
        rejects("a command that did nothing", || acted(&rig));
        rejects("no entry", || one(&rig));
        way(&mut rig);
        let after = rig.sim().plane.clone();
        let redone = |rig: &Rig| assert_eq!(rig.sim().plane, after, "{what}: redo sets it again");
        acted(&rig);
        one(&rig);
        lock_kept(&rig);
        rejects("an undo that left the depth", || undone(&rig));
        rejects("an undo that restored nothing", || restored(&rig));
        rig.app.undo();
        rig.idle(3);
        undone(&rig);
        restored(&rig);
        rejects("a redo that set nothing", || redone(&rig));
        rig.app.redo();
        rig.idle(3);
        redone(&rig);
        // A further entry, and a lock changed, read back from the app.
        let mut z0 = after.z0;
        z0[2] += 0.25;
        rig.app.set_field(z0_edit(z0));
        rig.app.set_field(lock_edit(Lock {
            locked: !lock.locked,
            z_locked: lock.z_locked,
        }));
        rig.idle(3);
        rejects("two entries", || one(&rig));
        rejects("a lock changed", || lock_kept(&rig));
    }
    // A Home really sent as separate entries.
    let mut rig = entry_rig(locked);
    let depth = rig.depth();
    let one = |rig: &Rig| assert_eq!(rig.depth(), depth + 1, "one entry");
    let sim = rig.sim().clone();
    for edit in home(&sim) {
        rig.app.set_field(edit);
    }
    rig.idle(3);
    rejects("a command of two entries", || one(&rig));
}

#[test]
fn qa_each_way_is_one_entry_free() {
    one_entry(false);
}

#[test]
fn qa_each_way_is_one_entry_locked() {
    one_entry(true);
}

// ---------------------------------------------------------------------------------------------------------------------
// K6: the keyboard reaches each reset, last.

/// The arrows from the focus to `id`, ↓ alone.
fn walk_to(rig: &mut Rig, id: &str) {
    let mut steps = 0;
    while rig.app.view.focus.path.last().map(String::as_str) != Some(id) {
        steps += 1;
        assert!(steps < 20, "the arrows never reach {id}");
        rig.key(Key::ArrowDown, NONE);
    }
}

#[test]
fn qa_each_reset_is_reached_last_and_enter_is_its_click() {
    for section in SECTIONS {
        let id = section.scope();
        let mut rig = Rig::new(0);
        rig.moved();
        let parent = match section {
            Section::SliceCentre => mv::SLICE_CENTRE,
            Section::Tilt => mv::TILT,
            Section::Navigate => mv::NAVIGATE,
        };
        let on_reset = |rig: &Rig| {
            assert_eq!(
                rig.app.view.focus.path.last().map(String::as_str),
                Some(id),
                "{section:?}: on its reset"
            );
        };
        let not_on_reset = |rig: &Rig| {
            assert_ne!(
                rig.app.view.focus.path.last().map(String::as_str),
                Some(id),
                "Enter lands on the section's first element"
            );
        };
        let acted = |rig: &Rig| assert!(!enabled(rig.sim(), section), "{section:?}: Enter acted");
        rig.focus(parent);
        rig.key(Key::Enter, NONE);
        not_on_reset(&rig);
        rejects("the first element taken for the reset", || on_reset(&rig));
        walk_to(&mut rig, id);
        rejects("the reset taken for the first element", || {
            not_on_reset(&rig)
        });
        rig.key(Key::ArrowDown, NONE);
        on_reset(&rig);
        // Control: another section's reset is never reached from here.
        let other = SECTIONS.into_iter().find(|s| *s != section).expect("three");
        rejects("a reset out of this section", || {
            walk_to(&mut rig, other.scope())
        });
        on_reset(&rig);
        rejects("an Enter that did nothing", || acted(&rig));
        rig.key(Key::Enter, NONE);
        acted(&rig);
        // Dimmed, it keeps its place, and Enter on it is nothing.
        let (plane, depth) = (rig.sim().plane.clone(), rig.depth());
        let nothing = |rig: &Rig| {
            assert_eq!(rig.sim().plane, plane);
            assert_eq!(rig.depth(), depth);
        };
        on_reset(&rig);
        rig.key(Key::Enter, NONE);
        nothing(&rig);
        // Control: the same check on a real edit.
        let mut z0 = plane.z0;
        z0[2] += 0.25;
        rig.app.set_field(z0_edit(z0));
        rig.idle(1);
        rejects("an Enter that sent an edit", || nothing(&rig));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// REQ-GUI-224: the zoom row against the window, the preset chosen on the Chart.

#[test]
fn qa_choosing_a_preset_keeps_sigma_and_home_reads_its_window() {
    let chosen = |view: &View| {
        assert_eq!(view.preset, Some(1));
        assert_eq!(view.scale, 1.0, "§G2: choosing a preset keeps σ");
        assert_eq!(view.zoom_row(), -1.0, "log₂(σ_h / σ) = log₂ 0.5");
        assert_eq!(view.zoom(), 0.0, "the depth stays absolute");
    };
    let homed = |view: &View| {
        assert_eq!(view.zoom_row(), 0.0, "× 1.00 at the window");
        assert_eq!(view.zoom(), 1.0, "the depth reads −log₂ 0.5");
    };
    let mut rig = Rig::new(0);
    let sim = rig.sim().clone();
    let view = View::read(&sim);
    // Controls: before the choice, it is the other preset; after it, not yet home.
    rejects("the first preset taken for the second", || chosen(&view));
    rig.app.set_field(preset_edit(&sim, view, 1));
    rig.idle(3);
    let view = View::read(rig.sim());
    chosen(&view);
    assert!(
        enabled(rig.sim(), Section::Navigate),
        "off this preset's window"
    );
    rejects("a choice taken for home", || homed(&view));
    rejects("a view off home", || rig.at_home(1, "the second preset"));
    rig.key(Key::Home, NONE);
    rig.at_home(1, "the second preset");
    let view = View::read(rig.sim());
    homed(&view);
    // Controls: at home the first preset's window is no home of this one, and Navigate is dimmed.
    rejects("σ = 1 as the second preset's home", || chosen(&view));
    rejects("Navigate live at home", || {
        assert!(enabled(rig.sim(), Section::Navigate))
    });
}
