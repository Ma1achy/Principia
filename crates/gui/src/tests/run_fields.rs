//! `run_fields` and `recompute_cancel` (render_gui_spec §G5 "Run — from the top bar"; integrator_contract Part 3):
//! the Run window's fields under their contract names with the contract's defaults, `T_horizon`'s range and its
//! floor, `dt_macro` read-only and derived, the escape settings, the quality selector's "show your work" flow, and
//! Recompute and Cancel with progress. The Explore page draws none of the Run window's fields. Each check also runs on
//! an input it must reject.

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Collision, Horizon};
use engine::contract::sim_uniforms::SimUniforms;
use engine::contract::view_ui::Window;
use engine::field::ensemble::{copies, Tier};

use super::support::{click_scope, frame_texts, headless, mock_app, rejects, rejects_with};
use crate::app::App;
use crate::headless::Headless;
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};
use crate::side::MockSide;
use crate::windows::quality::{self, Knob, Mode, Settings};
use crate::windows::run::{self, Draft, EscapeRule, Integrator, Regularisation, Stepper};

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The app with the Run window open, focused on `(section, id)` so the window scrolls to it.
fn run_open(section: &str, id: &str) -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    app.view.focus.path = vec![run::WINDOW.to_owned(), section.to_owned(), id.to_owned()];
    settle(&mut h, &mut app);
    (app, h)
}

/// Part 3's user-exposed parameters, in its table's order, as the contract names them.
const PART_3: [&str; 11] = [
    "T_horizon",
    "Δ_sync",
    "N_max",
    "r_sub",
    "gamma_sub",
    "r_coll",
    "r_close",
    "eps_E",
    "eps_L",
    "tau",
    "escape window",
];

#[test]
fn run_fields_are_the_contract_names() {
    let check = |names: &[&str]| {
        assert_eq!(names, PART_3, "the Run window's field names");
        assert!(
            !names.iter().any(|n| n.to_lowercase().contains("tolerance")),
            "a tolerance field"
        );
    };
    check(&run::contract_names());
    rejects("a field named tolerance", || {
        let mut names = run::contract_names();
        names[2] = "tolerance";
        check(&names)
    });
    // Drawn: each name is in the window, the escape section included, and no tolerance or persistence field.
    let mut drawn = Vec::new();
    for (section, id) in [
        (run::INTEGRATION, run::T_HORIZON),
        (run::INTEGRATION, "run_eps_l"),
        (run::ESCAPE, "run_escape_window"),
    ] {
        let (mut app, mut h) = run_open(section, id);
        drawn.extend(frame_texts(&mut h, &mut app));
    }
    let lacks = |drawn: &[String], word: &str| {
        assert!(
            !drawn.iter().any(|n| n.to_lowercase().contains(word)),
            "`{word}` drawn"
        )
    };
    for name in PART_3 {
        assert!(drawn.iter().any(|n| n == name), "`{name}` not drawn");
    }
    lacks(&drawn, "tolerance");
    lacks(&drawn, "persistence");
    rejects("a window scanned for a word it draws", || {
        lacks(&drawn, "escape window")
    });
}

#[test]
fn run_fields_defaults_are_the_contracts() {
    let d = Draft::default();
    let part_3 = SimUniforms::default();
    assert_eq!(d.sim, part_3, "every value at Part 3's default");
    assert_eq!(d.t_horizon, 50.0);
    assert_eq!(d.t_horizon, part_3.t_horizon);
    let text = |id: &str| d.text[run::FIELDS.iter().position(|f| f.id == id).unwrap()].clone();
    assert_eq!(text("run_n_max"), "64");
    assert_eq!(text("run_r_coll"), "0.001");
    assert_eq!(text("run_tau"), "0.001");
    assert_eq!(text("run_escape_window"), "0.4");
    let heggie_rk4 = |o: Integrator| {
        assert_eq!(o.regularisation, Regularisation::Heggie);
        assert_eq!(o.stepper, Stepper::Rk4);
    };
    heggie_rk4(d.occupant);
    rejects("the previous default, Heggie × KDK", || {
        heggie_rk4(Integrator {
            regularisation: Regularisation::Heggie,
            stepper: Stepper::Kdk,
        })
    });
    // The escape rule's default is the kernel's own, and the first label does not stop the march.
    let kernel = std::any::type_name::<engine::field::DefaultRule<f64>>();
    let same_rule = |r: EscapeRule| {
        assert!(
            kernel.contains(&format!("::{}<", r.kernel_name())),
            "{r:?} is not {kernel}"
        )
    };
    same_rule(d.escape.rule);
    rejects("the closure rule as the default", || {
        same_rule(EscapeRule::Closure)
    });
    assert!(!d.escape.stop_on_escape, "the label is live by default");
}

#[test]
fn run_fields_typed_values_are_held_to_their_contract() {
    let mut d = Draft::default();
    d.type_field("run_r_coll", "0");
    assert_eq!(d.sim.r_coll, 0.0, "0 is no collision radius");
    assert_eq!(d.refused, None);
    d.type_field("run_r_coll", "-1");
    assert_eq!(d.sim.r_coll, 0.0, "a negative radius is refused");
    assert!(d.refused.is_some());
    d.type_field("run_n_max", "32");
    assert_eq!(d.sim.n_max, 32);
    let part_3 = SimUniforms::default();
    let mut want = part_3
        .with_substep_law(part_3.r_sub, part_3.gamma_sub, 32)
        .unwrap();
    want.r_coll = 0.0;
    assert_eq!(d.sim, want, "N_max regenerates the table");
    d.type_field("run_n_max", "100000");
    assert_eq!(d.sim.n_max, 32, "above the table refused");
    let refused = d.refused.clone().expect("a reason");
    assert_eq!(
        refused,
        (0, "too large".to_owned()),
        "beside N_max, in a few words"
    );
    rejects("a refusal that kept the typed value", || {
        let mut d = Draft::default();
        d.type_field("run_n_max", "100000");
        assert_eq!(d.sim.n_max, 64);
        d.sim.n_max = 100_000;
        assert_eq!(d.sim.n_max, 64)
    });
}

/// Each field writes its own `SimUniforms` field and no other: a distinct value typed into each.
#[test]
fn run_fields_each_field_writes_its_own_value() {
    let typed = [
        ("run_n_max", "32"),
        ("run_r_sub", "0.07"),
        ("run_gamma_sub", "2"),
        ("run_r_coll", "0.002"),
        ("run_r_close", "0.03"),
        ("run_eps_e", "2e-6"),
        ("run_eps_l", "3e-6"),
        ("run_tau", "0.004"),
        ("run_escape_window", "0.5"),
    ];
    assert_eq!(typed.len(), run::FIELDS.len());
    let mut d = Draft::default();
    for (id, text) in typed {
        d.type_field(id, text);
        assert_eq!(d.refused, None, "{id} {text}");
    }
    let mut want = SimUniforms::default()
        .with_substep_law(0.07, 2.0, 32)
        .unwrap();
    want.r_coll = 0.002;
    want.r_close = 0.03;
    want.eps_e = 2e-6;
    want.eps_l = 3e-6;
    want.tau = 0.004;
    want.escape_window = 0.5;
    let writes_its_own = |got: &SimUniforms| assert_eq!(*got, want);
    writes_its_own(&d.sim);
    rejects("eps_E written to eps_L", || {
        let mut swapped = d.sim;
        (swapped.eps_e, swapped.eps_l) = (swapped.eps_l, swapped.eps_e);
        writes_its_own(&swapped)
    });
    // Each shows its value back as it was typed, or in its own form.
    for (id, text) in typed {
        let shown = run::value(id, &d.sim);
        assert_eq!(
            shown.parse::<f64>().unwrap(),
            text.parse::<f64>().unwrap(),
            "{id}"
        );
    }
}

#[test]
fn run_fields_t_horizon_takes_its_range_and_refuses_below_the_floor() {
    let reason = "min 0.4";
    assert_eq!(run::t_reason(0.4), reason);
    let take = |typed: &str| {
        let mut d = Draft::default();
        d.type_t(typed);
        (d.t_horizon, d.t_refused)
    };
    assert_eq!(take("10"), (10.0, None));
    assert_eq!(take("0.4"), (0.4, None));
    assert_eq!(take("200"), (200.0, None));
    assert_eq!(take("201"), (200.0, None), "clamped to the cap");
    for below in ["0.39", "0"] {
        assert_eq!(take(below), (50.0, Some(reason.to_owned())), "{below}");
    }
    // Control: the old clamp to [50, 200] turns 10 into 50.
    let takes_ten = |t: f64| assert_eq!(t, 10.0);
    takes_ten(take("10").0);
    rejects("the clamp to [50, 200]", || {
        takes_ten(10f64.clamp(50.0, 200.0))
    });
    // The note is drawn beside the field only on a refused entry: not before, then on 0.39, then gone on 10.
    let note_shown =
        |app: &mut App<MockSide>, h: &mut Headless| frame_texts(h, app).iter().any(|n| n == reason);
    let (mut app, mut h) = run_open(run::INTEGRATION, run::T_HORIZON);
    let at_rest = note_shown(&mut app, &mut h);
    app.windows.run.type_t("0.39");
    let refused = note_shown(&mut app, &mut h);
    app.windows.run.type_t("10");
    let taken = note_shown(&mut app, &mut h);
    let only_on_refusal = |seen: [bool; 3]| assert_eq!(seen, [false, true, false]);
    only_on_refusal([at_rest, refused, taken]);
    rejects("a note shown at rest, as a standing caption", || {
        only_on_refusal([true, true, true])
    });
    app.windows.run.t_horizon = 50.0;
    // The floor is the engine's window: a window typed in the draft, which is not sent, moves no floor.
    let mut d = Draft::default();
    d.type_field("run_escape_window", "0.1");
    assert_eq!(d.sim.escape_window, 0.1);
    d.type_t("0.2");
    assert_eq!((d.t_horizon, d.t_refused.as_deref()), (50.0, Some(reason)));
    // Typed 10 then Recompute: the snapshot's horizon is 10.
    app.windows.run.type_t("10");
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        run::ACTIONS.to_owned(),
        run::RECOMPUTE.to_owned(),
    ];
    settle(&mut h, &mut app);
    click_scope(&mut h, &mut app, run::RECOMPUTE);
    settle(&mut h, &mut app);
    assert_eq!(app.snapshot().sim.horizon.t, 10.0);
}

fn press(times: f64) -> Adjust {
    Adjust {
        scope: run::T_HORIZON,
        kind: StepKind::Bounded,
        times,
        direction: if times > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        },
    }
}

/// ↓, Shift+↓ and Alt+↓.
const DOWNS: [f64; 3] = [-1.0, -10.0, -0.1];

#[test]
fn run_fields_t_horizon_arrows_stop_at_the_floor() {
    let at = |t: f64, times: f64| {
        let mut d = Draft {
            t_horizon: t,
            ..Default::default()
        };
        run::adjust(&press(times), &mut d);
        d.t_horizon
    };
    assert_eq!(at(10.0, -10.0), 0.4, "Shift+↓ at 10");
    for times in DOWNS {
        assert_eq!(at(0.4, times), 0.4, "↓ ×{times} at 0.4");
    }
    // The property every rule must keep: from any T in range, no ↓ goes below 0.4 or raises T, and a ↓ that would
    // cross the floor lands on it.
    let floor_kept = |step: &dyn Fn(f64, f64) -> f64| {
        for t in [0.4, 0.45, 1.0, 2.0, 10.0, 21.0, 50.0, 200.0] {
            for times in DOWNS {
                let next = step(t, times);
                assert!(next >= 0.4, "{t} ×{times} → {next}");
                assert!(next <= t, "{t} ×{times} raised to {next}");
            }
        }
        assert_eq!(step(10.0, -10.0), 0.4);
    };
    floor_kept(&at);
    // Controls: the old interim floor at the Alt step, 0.2; a clamp to 0; a press that raises T.
    let step = |t: f64, times: f64| t + times * 0.01 * (200.0 - 0.4);
    rejects("the interim floor at the Alt step, 0.2", || {
        floor_kept(&|t, times| {
            let n = step(t, times);
            if n > 0.0 {
                n
            } else if t > 0.2 {
                0.2
            } else {
                t
            }
        })
    });
    rejects("the mock's clamp to 0", || {
        floor_kept(&|t, times| step(t, times).clamp(0.0, 200.0))
    });
    rejects("a press that raises T", || {
        floor_kept(&|t, times| step(t, times).max(0.4).max(t))
    });
    rejects("Shift+↓ at 10 giving 20", || {
        floor_kept(&|t, times| if t == 10.0 { 20.0 } else { at(t, times) })
    });
    // ↑ stops at the cap.
    assert_eq!(at(199.0, 10.0), 200.0);
    assert_eq!(at(200.0, 1.0), 200.0);
}

/// `send` turns a typed `Δ_sync` into the edit, against `horizon`: a value the engine marches is sent with `T` kept, a
/// value equal to the snapshot's sends nothing, and one the engine refuses is held beside its few words.
fn check_delta_sync(send: &dyn Fn(&mut Draft, &str, &Horizon) -> Option<SetField>) {
    let horizon = Horizon::at(50.0);
    let sent = |e: Option<SetField>| match e.map(|e| e.edit) {
        Some(Edit::Sim(SimField::Horizon(h))) => Some(h),
        other => {
            assert!(other.is_none(), "not a horizon edit: {other:?}");
            None
        }
    };
    let mut d = Draft::default();
    let h = sent(send(&mut d, "0.25", &horizon)).expect("Δ_sync = 0.25 is sent");
    assert_eq!(h.delta_sync, 0.25, "the typed Δ_sync is not the one sent");
    assert_eq!(h.t, 50.0, "T is not kept");
    assert_eq!(d.delta_refused, None);
    assert!(
        sent(send(&mut d, "0.125", &horizon)).is_none(),
        "the snapshot's own Δ_sync sent"
    );
    for (typed, why) in [("0", "in ["), ("0.005", "in ["), ("1", "in ["), ("x", "")] {
        assert!(
            sent(send(&mut d, typed, &horizon)).is_none(),
            "{typed} sent"
        );
        let note = d.delta_refused.clone().unwrap_or_default();
        assert!(!note.is_empty() && note.contains(why), "{typed}: {note:?}");
        assert_eq!(d.delta_text, typed, "the typed text is not kept");
    }
    d.occupant.regularisation = Regularisation::None;
    assert!(
        sent(send(&mut d, "0.1235", &horizon)).is_none(),
        "0.1235 sent under none"
    );
    assert_eq!(d.delta_refused.as_deref(), Some("whole dt_step under none"));
    assert_eq!(
        sent(send(&mut d, "0.1", &horizon)).map(|h| h.delta_sync),
        Some(0.1),
        "a whole dt_step multiple under none is not sent"
    );
}

#[test]
fn run_fields_delta_sync_is_typed_and_held_to_its_range() {
    check_delta_sync(&run::type_delta);
    // On the window: Δ_sync is a row of the integration section, and dt_macro and the fast-math box are gone.
    let (mut app, mut h) = run_open(run::INTEGRATION, run::T_HORIZON);
    let names = super::support::names(&mut h, &mut app);
    assert!(names.iter().any(|n| n.name == "Δ_sync"), "no Δ_sync label");
    assert!(
        !names.iter().any(|n| n.name == "dt_macro"),
        "dt_macro still shown"
    );
    assert!(
        !names.iter().any(|n| n.name.contains("fast-math")),
        "the fast-math box still shown"
    );
    assert!(app.keyboard.place_of(run::DELTA_SYNC).is_some());
    rejects(
        "an edit that sends the default Δ_sync, not the typed one",
        || {
            check_delta_sync(&|d, text, horizon| {
                run::type_delta(d, text, horizon).map(|_| SetField {
                    edit: Edit::Sim(SimField::Horizon(Horizon::at(horizon.t))),
                    no_history: false,
                })
            })
        },
    );
}

#[test]
fn recompute_cancel() {
    let horizon = Horizon::at(50.0);
    let mut d = Draft::default();
    run::activate(run::RECOMPUTE, &mut d, &horizon, &mut Vec::new());
    assert_eq!(d.progress, Some(0.0));
    d.tick(0.5);
    assert_eq!(d.progress, Some(0.25));
    assert!(d.running());
    run::activate(run::CANCEL, &mut d, &horizon, &mut Vec::new());
    let stopped = |d: &mut Draft| {
        assert_eq!(d.progress, None, "the progress resets");
        d.tick(1.0);
        assert_eq!(d.progress, None, "a cancelled recompute does not go on");
        assert!(!d.running());
    };
    stopped(&mut d);
    rejects("a Cancel that only pauses", || {
        let mut d = Draft {
            progress: Some(0.25),
            ..Default::default()
        };
        stopped(&mut d)
    });
    // On the mock, by the buttons: Recompute's progress moves frame by frame, Cancel resets it.
    let (mut app, mut h) = run_open(run::ACTIONS, run::RECOMPUTE);
    click_scope(&mut h, &mut app, run::RECOMPUTE);
    settle(&mut h, &mut app);
    let p = app.windows.run.progress.expect("running");
    assert!(p > 0.0 && p < 1.0, "{p}");
    click_scope(&mut h, &mut app, run::CANCEL);
    settle(&mut h, &mut app);
    stopped(&mut app.windows.run);
}

const HIGH: Settings = Settings {
    n: crate::real::QUAD_N as u32,
    max_rel_depth: 6,
    e: 3,
    ftle: true,
    frame_budget_ms: Some(16.7),
};

#[test]
fn run_fields_a_tier_shows_its_values_and_an_edit_switches_to_custom() {
    let mut q = quality::Quality::default();
    q.select(Mode::Tier(Tier::High));
    assert_eq!(q.shown(), HIGH);
    assert_eq!(q.shown().e, copies(Tier::High), "E is the engine's");
    assert!(q.greyed());
    assert_eq!(q.text, ["16.7", "6", "3", "64"]);
    // Edit E: Custom, with the other values kept.
    q.touch(Knob::E, "5");
    let custom_from_high = |q: &quality::Quality| {
        assert_eq!(q.mode, Mode::Custom);
        assert!(!q.greyed());
        assert_eq!(q.custom, Settings { e: 5, ..HIGH });
        assert_eq!(q.text, ["16.7", "6", "5", "64"]);
    };
    custom_from_high(&q);
    rejects("an edit that leaves the tier selected", || {
        let mut q = q.clone();
        q.mode = Mode::Tier(Tier::High);
        custom_from_high(&q)
    });
    rejects("Custom from a blank slate", || {
        let mut q = quality::Quality::default();
        q.select(Mode::Tier(Tier::Potato));
        q.touch(Knob::E, "5");
        custom_from_high(&q)
    });
    // A refused value moves to Custom but keeps the knob.
    let mut q = quality::Quality::default();
    q.select(Mode::Tier(Tier::High));
    q.touch(Knob::N, "12");
    assert_eq!(q.custom, HIGH, "N is one of the quad resolutions");
    assert!(q.refused.is_some());
    // FTLE toggled from Low: Custom with FTLE on and Low's other values.
    let mut q = quality::Quality::default();
    q.select(Mode::Tier(Tier::Low));
    q.toggle_ftle();
    assert_eq!(
        q.custom,
        Settings {
            ftle: true,
            ..quality::tier_settings(Tier::Low)
        }
    );
    // Every tier's E is the engine's.
    for t in Tier::ALL {
        assert_eq!(quality::tier_settings(t).e, copies(t), "{t:?}");
    }
}

/// The capture's `run_*` steps, played as the capture plays them: two frames after the step, then the frame it
/// renders. The E field must be on screen inside the Run window showing its value, or the screenshot shows another
/// section.
#[test]
fn run_fields_the_capture_steps_show_the_e_field() {
    use crate::capture::{run_case, RunCase};
    let shown = |app: &mut App<MockSide>, h: &mut Headless, value: &str| {
        let names = super::support::names(h, app);
        let window = app.keyboard.place_of(run::WINDOW).expect("Run drawn").rect;
        let field = app.keyboard.place_of("run_ensemble").expect("E drawn").rect;
        assert!(
            window.contains(field.center()),
            "E at {field:?}, outside {window:?}"
        );
        let scale = f64::from(h.pixels_per_point());
        let drawn = names.iter().filter(|n| n.name == value).any(|n| {
            n.rect.is_some_and(|r| {
                field.contains(eframe::egui::pos2(
                    ((r[0] + r[2]) / 2.0 / scale) as f32,
                    ((r[1] + r[3]) / 2.0 / scale) as f32,
                ))
            })
        });
        assert!(drawn, "E does not show `{value}`");
    };
    let play = |cases: &[RunCase]| {
        let mut app = mock_app();
        let mut h = headless();
        for case in cases {
            for _ in 0..2 {
                let _ = h.frame(&mut app, Vec::new());
            }
            run_case(&mut app, &mut h, *case);
        }
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        (app, h)
    };
    let (mut app, mut h) = play(&[RunCase::High]);
    assert_eq!(app.windows.run.quality.mode, Mode::Tier(Tier::High));
    shown(&mut app, &mut h, "3");
    let (mut app, mut h) = play(&[RunCase::High, RunCase::EditE]);
    assert_eq!(app.windows.run.quality.mode, Mode::Custom);
    shown(&mut app, &mut h, "5");
    rejects("High's E after the edit", || shown(&mut app, &mut h, "3"));
}

/// High selected by its button, then a letter typed into the greyed E field: the selector moves to Custom with High's
/// values, the typed text refused as no number, so E keeps High's 3.
#[test]
fn run_fields_typing_into_a_greyed_field_switches_to_custom() {
    use eframe::egui::{Event, Key, Modifiers};
    let (mut app, mut h) = run_open(run::REFINEMENT, run::QUALITY_HIGH);
    click_scope(&mut h, &mut app, run::QUALITY_HIGH);
    settle(&mut h, &mut app);
    assert_eq!(app.windows.run.quality.mode, Mode::Tier(Tier::High));
    // The field in view and the keys' focus off it, so the click is what reaches it.
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        run::REFINEMENT.to_owned(),
        "run_ensemble".to_owned(),
    ];
    settle(&mut h, &mut app);
    app.view.focus.path.clear();
    settle(&mut h, &mut app);
    click_scope(&mut h, &mut app, "run_ensemble");
    let key = |pressed| Event::Key {
        key: Key::Q,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = h.frame(&mut app, vec![key(true), Event::Text("q".to_owned())]);
    let _ = h.frame(&mut app, vec![key(false)]);
    let _ = h.frame(&mut app, Vec::new());
    let q = &app.windows.run.quality;
    let custom_from_high = |q: &quality::Quality| {
        assert_eq!(q.mode, Mode::Custom);
        assert_eq!(q.custom, HIGH);
        assert_eq!(q.text[2], "3q");
        assert!(q.refused.is_some());
    };
    custom_from_high(q);
    rejects("a typed letter that left High selected", || {
        let mut q = q.clone();
        q.mode = Mode::Tier(Tier::High);
        custom_from_high(&q)
    });
}

/// Types `c` into the focused widget as a keyboard does: its key's press with its text, the release, one more frame.
fn type_char(h: &mut Headless, app: &mut App<MockSide>, c: char) {
    use eframe::egui::{Event, Key, Modifiers};
    let key = Key::from_name(&c.to_uppercase().to_string()).expect("a key");
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = h.frame(app, vec![event(true), Event::Text(c.to_string())]);
    let _ = h.frame(app, vec![event(false)]);
    let _ = h.frame(app, Vec::new());
}

/// Clicks field `id` of `section` with the window scrolled to it and the keys' focus off it, so the click reaches it.
fn click_field(h: &mut Headless, app: &mut App<MockSide>, section: &str, id: &str) {
    app.view.focus.path = vec![run::WINDOW.to_owned(), section.to_owned(), id.to_owned()];
    settle(h, app);
    app.view.focus.path.clear();
    settle(h, app);
    click_scope(h, app, id);
}

/// Digits typed by the keys reach the fields: 5 after High's E of 3 makes E 35 under Custom; 0 after `T` = 50 then
/// Tab commits 500, clamped to 200, and sends it.
#[test]
fn run_fields_digits_typed_by_the_keys_reach_the_fields() {
    let (mut app, mut h) = run_open(run::REFINEMENT, run::QUALITY_HIGH);
    click_scope(&mut h, &mut app, run::QUALITY_HIGH);
    settle(&mut h, &mut app);
    click_field(&mut h, &mut app, run::REFINEMENT, "run_ensemble");
    type_char(&mut h, &mut app, '5');
    let q = &app.windows.run.quality;
    let e_35 = |q: &quality::Quality| {
        assert_eq!(q.mode, Mode::Custom);
        assert_eq!(q.custom, Settings { e: 35, ..HIGH });
    };
    e_35(q);
    rejects("a digit that never reached E", || {
        let mut q = q.clone();
        q.custom.e = 3;
        e_35(&q)
    });
    // T_horizon's box: a digit, then Tab, commits on leaving it.
    let (mut app, mut h) = run_open(run::INTEGRATION, run::T_TEXT);
    assert_eq!(app.windows.run.t_text, "50");
    click_field(&mut h, &mut app, run::INTEGRATION, run::T_TEXT);
    type_char(&mut h, &mut app, '0');
    assert_eq!(app.windows.run.t_text, "500", "typed, not yet taken");
    assert_eq!(app.windows.run.t_horizon, 50.0);
    super::support::press(
        &mut h,
        &mut app,
        eframe::egui::Key::Tab,
        eframe::egui::Modifiers::NONE,
    );
    settle(&mut h, &mut app);
    let run = &app.windows.run;
    assert_eq!((run.t_horizon, run.t_text.as_str()), (200.0, "200"));
    assert_eq!(
        app.snapshot().sim.horizon.t,
        200.0,
        "sent on leaving the box"
    );
}

/// The escape selector: every label a kernel rule name, and nothing drawn in the window beyond labels and values.
#[test]
fn run_fields_escape_rules_by_name_and_no_captions() {
    let names: Vec<&str> = run::ESCAPE_RULES.iter().map(|r| r.2).collect();
    assert_eq!(
        names,
        [
            "Fewbody",
            "Closure",
            "Energy floor",
            "Distance floor",
            "Chazy"
        ]
    );
    let captions = [
        "rarely changed",
        "below one closure window",
        "no collision fires",
        "kept for benchmarks",
        "parity is measured",
        "live at the playhead",
        "provisional",
        "termination test",
        "shape closure",
        "samples, depth",
        "quality: Custom",
        "preset's values",
        "T/65535",
        "from the top bar",
    ];
    let none = |drawn: &[String]| {
        for c in captions {
            assert!(!drawn.iter().any(|n| n.contains(c)), "caption `{c}` drawn");
        }
    };
    let mut drawn = Vec::new();
    for (section, id) in [
        (run::INTEGRATION, run::T_HORIZON),
        (run::INTEGRATION, run::DELTA_SYNC),
        (run::ESCAPE, "run_escape_window"),
        (run::REFINEMENT, run::FTLE),
    ] {
        let (mut app, mut h) = run_open(section, id);
        drawn.extend(frame_texts(&mut h, &mut app));
    }
    for rule in names {
        assert!(drawn.iter().any(|n| n == rule), "`{rule}` not drawn");
    }
    none(&drawn);
    rejects("a window with a standing caption", || {
        let mut with = drawn.clone();
        with.push("escape window provisional".to_owned());
        none(&with)
    });
}

/// The Explore page draws none of the Run window's fields: they are in the window only.
#[test]
fn run_fields_none_on_the_explore_page() {
    let none = |drawn: &[String]| {
        for name in run::contract_names() {
            assert!(!drawn.iter().any(|n| n == name), "`{name}` on the page");
        }
    };
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    let page = frame_texts(&mut h, &mut app);
    none(&page);
    let (mut app, mut h) = run_open(run::INTEGRATION, run::T_HORIZON);
    let with_run = frame_texts(&mut h, &mut app);
    rejects("the page with the Run window open", || none(&with_run));
}

/// The escape selector and the stop checkbox are the snapshot's `SimConfig::escape` and nothing else: picking a rule or
/// toggling the stop option sends one undoable `SimField::Escape` carrying the new group, and the draft shows what the
/// snapshot holds after the engine applies it, an undo included. `own_state` is the control's bug: a draft the app
/// never refreshes from the snapshot, so an undone choice still shows.
fn check_one_source(own_state: bool) {
    use engine::contract::sim_config::Escape;
    let horizon = Horizon::at(run::T_DEFAULT);
    let mut snapshot = Escape::default();
    let mut d = Draft::default();
    d.mirror(&snapshot);
    let mut edits = Vec::new();
    run::activate("run_rule_chazy", &mut d, &horizon, &mut edits);
    run::activate(run::STOP_ON_ESCAPE, &mut d, &horizon, &mut edits);
    let sent: Vec<&Escape> = edits
        .iter()
        .map(|e| match &e.edit {
            Edit::Sim(SimField::Escape(g)) => g,
            other => panic!("the escape selector sent {other:?}"),
        })
        .collect();
    assert_eq!(sent.len(), 2, "one edit per change");
    assert!(edits.iter().all(|e| !e.no_history), "undoable");
    assert_eq!(
        (sent[1].rule, sent[1].stop_on_escape),
        (EscapeRule::Chazy, true),
        "the last edit carries the group the draft shows"
    );
    snapshot = sent[1].clone();
    d.mirror(&snapshot);
    assert_eq!(d.escape, snapshot);
    // An undo puts the snapshot back; the window shows it.
    snapshot = Escape::default();
    if !own_state {
        d.mirror(&snapshot);
    }
    assert_eq!(
        d.escape, snapshot,
        "the Run window keeps escape state of its own, not the snapshot's"
    );
}

#[test]
fn run_fields_escape_is_the_sim_configs() {
    check_one_source(false);
    rejects("a draft that is not refreshed from the snapshot", || {
        check_one_source(true)
    });
}

/// The occupant selectors are the snapshot's `SimConfig::integrator` and nothing else: picking a regularisation or a
/// stepper sends one undoable `SimField::Integrator` carrying the whole pair, a pair measured not to work included, and
/// the draft shows what the snapshot holds after the engine applies it, an undo
/// included. `own_state` is the control's bug: a draft the app never refreshes from the snapshot.
fn check_occupant_one_source(own_state: bool) {
    let horizon = Horizon::at(run::T_DEFAULT);
    let mut snapshot = Integrator::default();
    let mut d = Draft::default();
    d.mirror_occupant(&snapshot);
    let mut edits = Vec::new();
    run::activate("run_reg_logh", &mut d, &horizon, &mut edits);
    run::activate("run_step_kdk", &mut d, &horizon, &mut edits);
    run::activate(run::AARSETH, &mut d, &horizon, &mut edits);
    let sent: Vec<Integrator> = edits
        .iter()
        .map(|e| match &e.edit {
            Edit::Sim(SimField::Integrator(i)) => *i,
            other => panic!("the occupant selector sent {other:?}"),
        })
        .collect();
    assert_eq!(sent.len(), 3, "one edit per change");
    assert!(edits.iter().all(|e| !e.no_history), "undoable");
    assert_eq!(
        sent,
        [
            Integrator {
                regularisation: Regularisation::LogH,
                stepper: Stepper::Rk4
            },
            Integrator {
                regularisation: Regularisation::LogH,
                stepper: Stepper::Kdk
            },
            Integrator {
                regularisation: Regularisation::AarsethZare,
                stepper: Stepper::Kdk
            },
        ],
        "each edit carries the pair the draft shows"
    );
    assert!(
        engine::field::occupant::warning(sent[2]).is_some(),
        "Aarseth–Zare × KDK carries its warning"
    );
    snapshot = sent[2];
    d.mirror_occupant(&snapshot);
    assert_eq!(d.occupant, snapshot);
    snapshot = Integrator::default();
    if !own_state {
        d.mirror_occupant(&snapshot);
    }
    assert_eq!(
        d.occupant, snapshot,
        "the Run window keeps occupant state of its own, not the snapshot's"
    );
}

#[test]
fn run_fields_occupant_is_the_sim_configs() {
    check_occupant_one_source(false);
    rejects("a draft that is not refreshed from the snapshot", || {
        check_occupant_one_source(true)
    });
}

/// `r_coll` is the snapshot's `SimConfig::collision` and nothing else: a typed radius the march takes is one undoable
/// `SimField::Collision`, one it would refuse is none, with its reason and the typed text kept, and the draft shows the
/// snapshot's radius after an undo. `own_state` is the control's bug: a draft never refreshed from the snapshot.
fn check_r_coll_one_source(own_state: bool) {
    let mut d = Draft::default();
    let edit = d.type_r_coll("0.002").expect("a new radius is sent");
    assert!(!edit.no_history, "undoable");
    let Edit::Sim(SimField::Collision(sent)) = edit.edit else {
        panic!("r_coll sent {:?}", edit.edit);
    };
    assert_eq!(sent, Collision { r_coll: 0.002 });
    assert!(d.type_r_coll("0.002").is_none(), "the same radius sent");
    // 1e20's square is past f32's largest number.
    for typed in ["-1", "1e20", "inf", "x"] {
        assert!(d.type_r_coll(typed).is_none(), "{typed} sent");
        assert!(d.refused.is_some(), "{typed}: no reason");
        d.mirror_collision(&sent);
        let shown = &d.text[run::FIELDS
            .iter()
            .position(|f| f.id == run::R_COLL)
            .unwrap()];
        assert_eq!(shown, typed, "the typed text is not kept");
    }
    // An undo puts the snapshot back; the window shows it.
    if !own_state {
        d.mirror_collision(&Collision::default());
    }
    let shown = d.text[run::FIELDS
        .iter()
        .position(|f| f.id == run::R_COLL)
        .unwrap()]
    .clone();
    assert_eq!(
        (d.sim.r_coll, shown.as_str(), d.refused),
        (0.001, "0.001", None),
        "the Run window keeps an r_coll of its own, not the snapshot's"
    );
}

#[test]
fn run_fields_r_coll_is_the_sim_configs() {
    check_r_coll_one_source(false);
    rejects_with(
        "a draft that is not refreshed from the snapshot",
        "keeps an r_coll of its own",
        || check_r_coll_one_source(true),
    );
}

/// `r_coll` typed by the keys: 2 after `0.001` is not sent while the box is being typed in, and Tab sends 0.0012.
#[test]
fn run_fields_r_coll_is_sent_on_leaving_the_box() {
    let (mut app, mut h) = run_open(run::INTEGRATION, run::R_COLL);
    click_field(&mut h, &mut app, run::INTEGRATION, run::R_COLL);
    type_char(&mut h, &mut app, '2');
    let holds = |app: &App<MockSide>, want: f64| {
        assert_eq!(app.snapshot().sim.collision.r_coll, want, "the radius held")
    };
    holds(&app, 0.001);
    super::support::press(
        &mut h,
        &mut app,
        eframe::egui::Key::Tab,
        eframe::egui::Modifiers::NONE,
    );
    settle(&mut h, &mut app);
    holds(&app, 0.0012);
    rejects_with("the radius before", "the radius held", || {
        holds(&app, 0.001)
    });
}

/// A loaded view brings its collision radius. Control: the view loaded without it.
#[test]
fn run_fields_a_loaded_view_brings_its_r_coll() {
    let loaded = |saved: f64| {
        let (mut app, mut h) = (mock_app(), headless());
        settle(&mut h, &mut app);
        let mut sim = app.snapshot().sim.clone();
        sim.collision.r_coll = saved;
        let link = crate::share::Sidecar::of(&sim, &app.snapshot().render, app.view.f3_fill)
            .link()
            .expect("a link");
        app.load(&link).expect("loaded");
        settle(&mut h, &mut app);
        app.snapshot().sim.collision.r_coll
    };
    let brings = |r: f64| assert_eq!(r, 0.0125, "the loaded radius");
    brings(loaded(0.0125));
    rejects_with("the default radius saved", "the loaded radius", || {
        brings(loaded(0.001))
    });
}

/// The note beside `r_coll` is shown exactly where the substeps reach `N_max` above it, checked against the kernel's own
/// table: `N_sub` is `N_max` just inside [`run::saturation_radius`] and less just outside. Control: the radius doubled.
#[test]
fn run_fields_r_coll_says_where_the_substeps_cap_first() {
    let sim = SimUniforms::default();
    let none = Integrator {
        regularisation: Regularisation::None,
        stepper: Stepper::Kdk,
    };
    let at = |r: f64| sim.thresholds.bucket((r * r) as f32).min(sim.n_max);
    let caps_at = |r: f64| {
        assert_eq!(at(r * 0.99), sim.n_max, "capped just inside {r}");
        assert!(at(r * 1.01) < sim.n_max, "not capped just outside {r}");
    };
    let r = run::saturation_radius(&sim);
    caps_at(r);
    rejects_with("twice the radius", "capped just inside", || {
        caps_at(2.0 * r)
    });
    let shown = |o, r_coll| run::caps_first(o, &SimUniforms { r_coll, ..sim });
    assert!(shown(none, r * 0.99) && !shown(none, r * 1.01));
    assert!(!shown(Integrator::default(), 0.0), "no N_max under Heggie");
    // In the window, beside the field, under `none` and not under the default occupant.
    let drawn = |to: Option<&str>| {
        let (mut app, mut h) = run_open(run::INTEGRATION, run::R_COLL);
        if let Some(id) = to {
            click_field(&mut h, &mut app, run::INTEGRATION, id);
            settle(&mut h, &mut app);
        }
        frame_texts(&mut h, &mut app)
            .iter()
            .any(|t| t == "substeps cap first")
    };
    assert!(drawn(Some("run_reg_none")), "no note under none");
    assert!(!drawn(None), "the note under Heggie");
}
