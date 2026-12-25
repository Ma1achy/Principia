//! The uniform echo on the real canvas and in the real app, over fields the engine marched.
//!
//! Pass criteria, fixed before the run, every bit exact, a colour within 1 of its 8-bit code:
//! - a field marched to 1 and drawn in the echo shows each of the march's values and the read side's as the bits the
//!   CPU's own arithmetic gives for the config, no row red; a payload marched to 2, drawn by the same view, shows its own;
//! - a value its march received otherwise than it was sent is a red row in the picture;
//! - a picture of 4 copies shows what one copy does, and a value one copy alone received wrongly is still red;
//! - the app's legend has two keys, "march" and "read side", the config's tick, horizon and collision radius in them as
//!   text and no value two values, and the panel shows their labels; a value received otherwise reads "sent ≠ received".
//!
//! Each check is also run on an input it must reject (through `rejects`).

use std::sync::Arc;

use engine::contract::legend::{Legend, LegendKey, LegendValue};
use engine::contract::render_state::StainGraph;
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::sim_config::{Collision, Horizon, SimConfig};
use engine::field::{Cpu, FieldBackend, Stored};
use engine::field_service::Body;
use engine::presets::named_view;
use engine::render::registry::UNIFORM_ECHO;

use super::real_stain_drawn::{plain, plain_in, PX};
use super::support::{frame_texts, headless, rejects};
use crate::app::App;
use crate::capture::FORMAT;
use crate::cli::real::open_capture;
use crate::real::{capture_view, Payload, RealCanvas};
use crate::side::EngineSide;

/// A sample to a bit across.
const SIDE: usize = 64;
const ROWS: usize = 11;
const R_COLL: f64 = 0.003;
/// The tick at every horizon here.
const DT: f64 = 0.001;

fn echo() -> StainGraph {
    named_view(UNIFORM_ECHO).expect("the view")
}

fn sim_at(t: f64) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(t),
        collision: Collision { r_coll: R_COLL },
        ..capture_view().0
    }
}

/// A march of 4 × 4 samples to `t`, its records repeated over the picture's.
fn stored(t: f64) -> Stored {
    let mut s = Cpu.stored(&sim_at(t), [4; 2]).expect("the records");
    let n = SIDE * SIDE / 16;
    s.field.size = [SIDE; 2];
    s.field.outcomes = s.field.outcomes.repeat(n);
    s.records = s.records.repeat(n);
    s
}

/// `s` with the march's value `k` received one more than it was sent.
fn received_otherwise(mut s: Stored, k: usize) -> Stored {
    let echo = s.echo.as_mut().expect("an echo");
    Arc::make_mut(echo).received.march[k] += 1;
    s
}

/// Row `k` of column `column` in `rgba`, a plain draw: its bits, and whether it is red.
fn row(rgba: &[u8], column: usize, k: usize) -> (u32, bool) {
    let y = (2 * k + 1) * SIDE / (4 * ROWS) * PX + PX / 2;
    let mut red = None;
    let bits = (0..32).fold(0u32, |word, b| {
        let x = (32 * column + b) * PX + PX / 2;
        let at = 4 * (y * SIDE * PX + x);
        let near = |c: [u8; 3]| rgba[at..].iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 1);
        let (lit, wrong) = match () {
            () if near([190, 221, 245]) => (true, false),
            () if near([24, 32, 46]) || near([38, 50, 70]) => (false, false),
            () if near([255, 120, 60]) => (true, true),
            () if near([110, 20, 0]) => (false, true),
            () => panic!("{:?} is no bit's colour", &rgba[at..at + 3]),
        };
        assert_eq!(*red.get_or_insert(wrong), wrong, "row {k} is red in part");
        word << 1 | u32::from(lit)
    });
    (bits, red == Some(true))
}

/// The rows a march of [`sim_at`]`(t)` must show, from the config alone: (column, row, bits).
fn want(t: f64) -> Vec<(usize, usize, u32)> {
    let dt = (DT as f32).to_bits();
    let r = R_COLL as f32;
    let landings = (t / 0.125) as u32;
    let ticks = (t / DT).round() as u32;
    vec![
        (0, 0, dt),
        (0, 1, landings),
        (0, 2, ticks),
        (0, 3, 0.125f32.to_bits()),
        (0, 8, r.to_bits()),
        (0, 9, (r * r).to_bits()),
        (1, 0, dt),
        (1, 3, ticks),
        (1, 4, 0.125f32.to_bits()),
        (1, 5, 0),
    ]
}

/// Asserts `rgba` shows `want`, that every row is `s`'s own value, and that none is red.
fn check(rgba: &[u8], s: &Stored, want: &[(usize, usize, u32)]) {
    for &(column, k, bits) in want {
        assert_eq!(
            row(rgba, column, k),
            (bits, false),
            "column {column} row {k}"
        );
    }
    let sent = s.echo.as_ref().expect("an echo").sent.march;
    for (k, bits) in sent.into_iter().enumerate() {
        assert_eq!(row(rgba, 0, k), (bits, false), "the march's row {k}");
    }
    for k in 0..6 {
        assert!(!row(rgba, 1, k).1, "the read side's row {k} is red");
    }
}

#[test]
fn real_uniform_echo_draws_the_marchs_uniforms() {
    let (one, two) = (stored(1.0), stored(2.0));
    let canvas = RealCanvas::of(Payload::stored(one.clone())).expect("a GPU adapter");
    let drawn = plain_in(&canvas, [SIDE; 2], echo());
    assert_eq!(canvas.reported().problems, Vec::<String>::new());
    check(&drawn, &one, &want(1.0));
    rejects("another horizon's values", || {
        check(&drawn, &two, &want(2.0))
    });
    canvas.set_payload(Payload::stored(two.clone()));
    check(&plain(&canvas, [SIDE; 2]), &two, &want(2.0));
    canvas.set_payload(Payload::stored(received_otherwise(two.clone(), 6)));
    let wrong = plain(&canvas, [SIDE; 2]);
    assert!(row(&wrong, 0, 6).1, "the blocks' row is not red");
    rejects("a value received otherwise than sent", || {
        check(&wrong, &two, &want(2.0))
    });
}

#[test]
fn real_uniform_echo_covers_every_copy() {
    let s = stored(1.0);
    let of = |last: Stored| {
        let bodies = [s.clone(), s.clone(), s.clone(), last];
        Payload::of_bodies(bodies.map(Body::Stored).into()).expect("a picture of copies")
    };
    let canvas = RealCanvas::of(of(s.clone())).expect("a GPU adapter");
    assert_eq!(canvas.drawn_copies().0, 4, "the picture is not of 4 copies");
    check(&plain_in(&canvas, [SIDE; 2], echo()), &s, &want(1.0)[..9]);
    canvas.set_payload(of(received_otherwise(s.clone(), 7)));
    let wrong = plain(&canvas, [SIDE; 2]);
    assert!(row(&wrong, 0, 7).1, "one copy's value is not red");
    rejects("a copy that received a value otherwise", || {
        check(&wrong, &s, &want(1.0)[..9])
    });
}

/// The entries of `l`'s key `title`.
fn values<'a>(l: &'a Legend, title: &str) -> &'a [LegendValue] {
    l.keys
        .iter()
        .find_map(|k| match k {
            LegendKey::Values { title: t, entries } if t == title => Some(entries.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no `{title}` key: {l:?}"))
}

fn check_legend(l: &Legend, want: &[(&str, &str, &str)]) {
    for (title, label, value) in want {
        let entry = values(l, title).iter().find(|e| e.label == *label);
        let entry = entry.unwrap_or_else(|| panic!("no `{label}` in `{title}`"));
        assert_eq!(
            (entry.value.as_str(), entry.differs),
            (*value, false),
            "{title}: {label}"
        );
    }
    assert_eq!(l.keys.len(), 2, "{l:?}");
    let entries = l.keys.iter().flat_map(|k| match k {
        LegendKey::Values { entries, .. } => entries.as_slice(),
        _ => &[],
    });
    for e in entries {
        assert!(!e.differs, "`{}` is {}", e.label, e.value);
    }
}

#[test]
fn real_uniform_echo_the_legend_gives_the_values() {
    let (side, canvas) = open_capture(&Cpu, [16, 16], None).expect("the real side");
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(echo())),
        no_history: false,
    });
    app.side().recompile();
    for _ in 0..50 {
        let _ = frame_texts(&mut h, &mut app);
        let _ = crate::capture::render_frame_on(canvas.as_ref(), &mut app, &mut h);
        canvas.wait();
        let keys = &app.snapshot().legend.keys;
        if matches!(keys.first(), Some(LegendKey::Values { .. })) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs_f64(
            crate::app::SNAPSHOT_INTERVAL_S,
        ));
    }
    let texts = frame_texts(&mut h, &mut app);
    let legend = app.snapshot().legend.clone();
    let sim = capture_view().0;
    let radius = (sim.collision.r_coll as f32).to_string();
    let ticks = (sim.horizon.t / DT).round() as u32;
    let ticks = ticks.to_string();
    let want = [
        ("march", "tick", "0.001"),
        ("march", "horizon tick", ticks.as_str()),
        ("march", "r_coll", radius.as_str()),
        ("march", "N_sub thresholds", "256"),
        ("read side", "horizon steps", ticks.as_str()),
        ("read side", "ensemble", "off"),
    ];
    check_legend(&legend, &want);
    for key in ["march", "read side"] {
        assert!(texts.iter().any(|t| t == key), "the panel has no `{key}`");
        for e in values(&legend, key) {
            for text in [&e.label, &e.value] {
                assert!(texts.contains(text), "the panel does not show `{text}`");
            }
        }
    }
    rejects("another tick", || {
        check_legend(&legend, &[("march", "tick", "0.002")])
    });
    let s = received_otherwise(stored(1.0), 1);
    let graph = echo();
    let shifted = engine::contract::legend::drawn::legend(
        &engine::contract::legend::drawn::Frame {
            graph: &graph,
            field: &s.field,
            records: Some(&s),
            ranges: &Default::default(),
            horizon_steps: s.read.horizon_steps,
            bar_samples: 16,
        },
        &vec![1; SIDE * SIDE],
    );
    let landings = &values(&shifted, "march")[1];
    assert_eq!((landings.value.as_str(), landings.differs), ("8 ≠ 9", true));
    rejects("a value received otherwise than sent", || {
        check_legend(&shifted, &[])
    });
}
