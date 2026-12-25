//! The Chazy energy stains on the real canvas, which reads the fields from the records it draws.
//!
//! Pass criteria, fixed before the run, each on an 8-bit code to within 1 of the CPU twin's:
//! - a marched field drawn in either energy stain is each sample's class colour at the lightness of its energy, with
//!   the stain chosen after the payload was drawn in another;
//! - a second payload of the same size, drawn by the same view, is its own, not the first's;
//! - a class is marked as changed only between two playheads of one march, the last two drawn: with the collision radius
//!   edited between them, or another size drawn between them, every sample is the "not measured" stipple;
//! - the ends of runs to 70 and 80, whose ticks are one, are two playheads: nothing is the stipple;
//! - in a picture with half its texels a landing behind, a texel is white at exactly the samples whose class changed
//!   between the last whole picture before its own landing and that landing, some at each of the two landings, also where
//!   the picture before was of the same kind;
//! - the window's own quads say their march: a moved playhead leaves no stipple, an edited radius is all stipple;
//! - every copy of a picture of copies has its fields: none of its pixels is the "not measured" stipple.
//! - "what just changed" is the stipple at the first playhead; at a second it is white at exactly the samples whose
//!   class changed since, some and not all, and stays so when the same playhead is delivered again; for another view at
//!   that time it is the stipple.
//!
//! Each check is also run on an input it must reject (through `rejects`).

use std::sync::Arc;

use engine::checkerboard::Checker;
use engine::contract::interface::EngineInterface;
use engine::contract::render_state::StainGraph;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Collision, Horizon, SimConfig};
use engine::contract::stain::preset;
use engine::contract::stain::view::FrameInputs;
use engine::field::{chazy, Cpu, FieldBackend, Stored};
use engine::quadtree::QuadAddress;
use engine::render::colour::chazy::{energy, has_energy, shipped, Field, Sample, FINAL};
use engine::render::colour::chazy::{Shown, STRUCTURE_SHOWN};
use engine::render::colour::combine::{replace_l, LRange};
use engine::render::colour::outcome::encode8;
use engine::render::pipeline_cache::{HOLD_BEHIND, HOLD_FRESH};
use engine::render::present;
use engine::render::presets::file::Section;

use super::real_copies::settled;
use super::real_stain_drawn::{plain, plain_in, PX};
use super::support::{rejects, rejects_with};
use crate::explore::time::playhead_edit;
use crate::mock::canvas::default_background;
use crate::real::held::PictureHold;
use crate::real::{capture_view, Payload, PlayheadsBroken, RealCanvas};
use crate::side::EngineSide;

const STAINS: [(&str, Field); 2] = [
    ("chazy_final_energy", FINAL),
    ("chazy_structure_energy", STRUCTURE_SHOWN),
];

const SIZE: [usize; 2] = [12, 12];

fn graph(name: &str) -> StainGraph {
    preset::graph(Section::Production, name).expect("the preset")
}

/// The captures' collision radius.
const R_COLL: f64 = 1e-3;

/// The captures' view to `t` with the collision radius `r_coll`.
fn sim_at(t: f64, r_coll: f64) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(t),
        collision: Collision { r_coll },
        ..capture_view().0
    }
}

fn stored_with(t: f64, r_coll: f64) -> Stored {
    Cpu.stored(&sim_at(t, r_coll), SIZE).expect("the records")
}

/// The captures' view marched to `t`.
fn stored(t: f64) -> Stored {
    stored_with(t, R_COLL)
}

/// `s` as a payload that says it was marched with the collision radius `r_coll`.
fn marched(s: Stored, r_coll: f64) -> Payload {
    Payload::stored(s).marched(&sim_at(1.0, r_coll))
}

/// The colours `field`'s energy stain draws `s` in, row by row from the bottom left.
fn twin(field: &Field, s: &Stored) -> Vec<[u8; 3]> {
    let range = LRange {
        l_min: 0.3,
        l_max: 0.9,
    };
    s.records
        .iter()
        .zip(&s.field.outcomes)
        .map(|(r, o)| {
            let c = chazy::read(r);
            let sample = Sample {
                state: engine::render::colour::chazy::State::from_code(o.state).expect("a state"),
                input: f64::from(if field.name == FINAL.name {
                    c.final_motion
                } else {
                    c.structure
                }),
                forbidden: false,
                measured: true,
                frag_xy: [0.0; 2],
            };
            let colour = match field.shown(&sample) {
                Shown::Background => return default_background(),
                Shown::Class(k) => shipped(field).swatch(0, k).linear,
                Shown::Invalid => present::srgb8(present::PRESENT_INVALID_SRGB8),
                Shown::NotMeasured => panic!("a measured sample"),
            };
            if has_energy(sample.state, c.q, false) {
                replace_l(range, colour, f64::from(energy(c.q))).map(encode8)
            } else {
                colour.map(encode8)
            }
        })
        .collect()
}

/// Asserts `rgba`, a plain draw, is `want` sample by sample, within one code.
fn check(rgba: &[u8], want: &[[u8; 3]]) {
    let [w, h] = SIZE;
    for (i, px) in rgba.chunks_exact(4).enumerate() {
        let (x, y) = (i % (w * PX) / PX, i / (w * PX) / PX);
        let want = want[(h - 1 - y) * w + x];
        assert!(
            px.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1),
            "sample ({x}, {y}) draws {px:?}, not {want:?}"
        );
    }
}

#[test]
fn real_chazy_stains_draw_the_records_energies() {
    let (first, second) = (stored(6.0), stored(20.0));
    let canvas = RealCanvas::of(Payload::stored(first.clone())).expect("a GPU adapter");
    let _ = plain(&canvas, SIZE);
    for (name, field) in &STAINS {
        let drawn = plain_in(&canvas, SIZE, graph(name));
        assert_eq!(canvas.reported().problems, Vec::<String>::new(), "{name}");
        check(&drawn, &twin(field, &first));
        rejects("another time's records", || {
            check(&drawn, &twin(field, &second))
        });
    }
    canvas.set_payload(Payload::stored(second.clone()));
    check(&plain(&canvas, SIZE), &twin(&STAINS[1].1, &second));
    // Records of outcomes alone measure none of it, and the picture is not the class colours.
    canvas.set_payload(Payload::outcomes(second.field.clone()).expect("the outcomes"));
    let unmeasured = plain(&canvas, SIZE);
    rejects("records that hold outcomes alone", || {
        check(&unmeasured, &twin(&STAINS[1].1, &second))
    });
}

/// How many pixels of `rgba` are one of the stipple's two colours.
fn stippled(rgba: &[u8]) -> usize {
    let codes: Vec<[u8; 3]> = (0..64)
        .map(|i| present::debug_not_yet([f64::from(i % 8) + 0.5, f64::from(i / 8) + 0.5]))
        .map(|c| c.map(encode8))
        .collect();
    rgba.chunks_exact(4)
        .filter(|px| codes.iter().any(|c| c[..] == px[..3]))
        .count()
}

#[test]
fn real_chazy_every_copy_is_measured() {
    let (sim, _) = capture_view();
    let sim = SimConfig {
        horizon: Horizon::at(6.0),
        ..sim
    };
    let copies = engine::field::supersampled(&sim, SIZE, 3).expect("the copies");
    let bodies = (0..4)
        .map(|k| engine::field_service::Body::Stored(copies.copy(k)))
        .collect();
    let canvas = RealCanvas::of(Payload::of_bodies(bodies).expect("a picture of copies"))
        .expect("a GPU adapter");
    assert_eq!(canvas.drawn_copies().0, 4, "the picture is not of 4 copies");
    let check = |rgba: &[u8]| assert_eq!(stippled(rgba), 0, "a pixel is not measured");
    check(&plain_in(&canvas, SIZE, graph(STAINS[0].0)));
    canvas.set_payload(Payload::outcomes(copies.copy(0).field).expect("the outcomes"));
    rejects("records that hold outcomes alone", || {
        check(&plain(&canvas, SIZE))
    });
}

#[test]
fn real_chazy_marks_what_changed_since_the_last_playhead() {
    let (first, second) = (stored(6.0), stored(20.0));
    let changed = |a: &Stored, b: &Stored| -> Vec<bool> {
        // `chazy_final` with a parabolic class joined to its hyperbolic one.
        let class = |s: &Stored, i: usize| match chazy::read(&s.records[i]).final_motion {
            2 | 3 => 1,
            5 => 4,
            c => c,
        };
        let status = |s: &Stored, i: usize| chazy::read(&s.records[i]).status;
        (0..a.records.len())
            .map(|i| class(a, i) != class(b, i) || status(a, i) != status(b, i))
            .collect()
    };
    let want = changed(&first, &second);
    let count = want.iter().filter(|c| **c).count();
    assert!(count > 0 && count < want.len(), "nothing to tell apart");
    let white = |rgba: &[u8], want: &[bool]| {
        let [w, h] = SIZE;
        for (i, px) in rgba.chunks_exact(4).enumerate() {
            let (x, y) = (i % (w * PX) / PX, i / (w * PX) / PX);
            let marked = px[..3] == [255; 3];
            assert_eq!(marked, want[(h - 1 - y) * w + x], "sample ({x}, {y})");
        }
    };
    let canvas = RealCanvas::of(marched(first.clone(), R_COLL)).expect("a GPU adapter");
    let alone = plain_in(&canvas, SIZE, graph("chazy_just_changed"));
    assert_eq!(canvas.reported().problems, Vec::<String>::new());
    let pixels = SIZE[0] * SIZE[1] * PX * PX;
    assert_eq!(stippled(&alone), pixels, "compared with no playhead");
    rejects("the first playhead", || white(&alone, &want));
    for _ in 0..2 {
        canvas.set_payload(marched(second.clone(), R_COLL));
        let drawn = plain(&canvas, SIZE);
        white(&drawn, &want);
        rejects("nothing changed", || {
            white(&drawn, &vec![false; want.len()])
        });
    }
    // Another view: the same samples, their starts told apart by one mass.
    let mut elsewhere = second.clone();
    elsewhere.records[0].ic.m0 = f32::from_bits(elsewhere.records[0].ic.m0.to_bits() ^ 1);
    canvas.set_payload(marched(elsewhere, R_COLL));
    assert_eq!(stippled(&plain(&canvas, SIZE)), pixels, "another view");
}

/// `first` then `second` drawn, the canvas `broken` so: how many pixels of the second are the stipple.
fn stippled_after(first: Payload, second: Payload, broken: PlayheadsBroken) -> usize {
    let canvas = RealCanvas::of(first).expect("a GPU adapter");
    *canvas.playheads_broken.lock().expect("the lock") = broken;
    plain_in(&canvas, SIZE, graph("chazy_just_changed"));
    canvas.set_payload(second);
    stippled(&plain(&canvas, SIZE))
}

/// A changed class is time's only within one march: the playhead moved and the collision radius edited, the same
/// starts are compared with nothing.
#[test]
fn real_chazy_compares_no_two_marches() {
    let pixels = SIZE[0] * SIZE[1] * PX * PX;
    let first = marched(stored(6.0), R_COLL);
    let second = marched(stored_with(20.0, 0.0), 0.0);
    let check = |broken| {
        let n = stippled_after(first.clone(), second.clone(), broken);
        assert_eq!(n, pixels, "two marches compared");
    };
    check(PlayheadsBroken::Nothing);
    rejects("any march compared", || check(PlayheadsBroken::AnyMarch));
}

/// Two horizons past `T = 65.535`, whose ends are one tick, are two playheads.
#[test]
fn real_chazy_tells_long_playheads_apart() {
    let [first, second] = [70.0, 80.0].map(|t| marched(stored(t), R_COLL));
    assert_eq!(first.inputs.horizon_steps, second.inputs.horizon_steps);
    let check = |broken| {
        let n = stippled_after(first.clone(), second.clone(), broken);
        assert_eq!(n, 0, "the later playhead is compared with nothing");
    };
    check(PlayheadsBroken::Nothing);
    rejects("playheads told by their tick", || {
        check(PlayheadsBroken::ByTick)
    });
}

/// The playhead before is the last drawn at any size: a view of one size does not reach past the other's.
#[test]
fn real_chazy_compares_with_the_playhead_just_before() {
    let pixels = SIZE[0] * SIZE[1] * PX * PX;
    let after = |between: Option<f64>| {
        let canvas = RealCanvas::of(marched(stored(6.0), R_COLL)).expect("a GPU adapter");
        plain_in(&canvas, SIZE, graph("chazy_just_changed"));
        if let Some(t) = between {
            let small = Cpu.stored(&sim_at(t, R_COLL), [8, 8]).expect("the records");
            canvas.set_payload(marched(small, R_COLL));
            plain(&canvas, [8, 8]);
        }
        canvas.set_payload(marched(stored(20.0), R_COLL));
        stippled(&plain(&canvas, SIZE))
    };
    assert_eq!(
        after(Some(10.0)),
        pixels,
        "compared with the one before last"
    );
    assert_eq!(after(None), 0, "one size, not compared");
}

/// `at` with the texels off `checker`'s phase as `before` has them, a landing behind: the picture between a landing's two
/// halves.
fn checkered(at: &Stored, before: &Stored, checker: Checker, serial: u64) -> Payload {
    let mut s = at.clone();
    let late: Vec<bool> = (0..s.records.len()).map(|i| !checker.marches(i)).collect();
    for i in (0..late.len()).filter(|&i| late[i]) {
        s.records[i] = before.records[i];
        s.field.outcomes[i] = before.field.outcomes[i];
    }
    let mut p = marched(s, R_COLL);
    let class = |&late: &bool| if late { HOLD_BEHIND } else { HOLD_FRESH } as u8;
    p.serial = serial;
    p.hold = Some(Arc::new(PictureHold {
        after: u64::MAX,
        classes: late.iter().map(class).collect(),
        behind: FrameInputs {
            horizon_steps: before.read.horizon_steps,
            ..p.inputs
        },
        whole: None,
    }));
    p
}

/// Four landings one after the other: a picture with texels a landing behind marks each texel by its own landing, against
/// the last whole picture before that landing, and is itself never what a later one is compared with.
#[test]
fn real_chazy_compares_each_texel_at_its_own_landing() {
    const FINE: [usize; 2] = [48, 48];
    let landing = |k: u32| {
        Cpu.stored(&sim_at(f64::from(k) / 8.0, R_COLL), FINE)
            .expect("the records")
    };
    let runs: Vec<Stored> = (24..28).map(landing).collect();
    let checker = |k: u32| Checker::at(QuadAddress::root(), FINE, k);
    // `chazy_final` with a parabolic class joined to its hyperbolic one, and the collision's own.
    let class = |s: &Stored, i: usize| {
        let c = chazy::read(&s.records[i]);
        let coarse = match c.final_motion {
            2 | 3 => 1,
            5 => 4,
            f => f,
        };
        (coarse, c.status)
    };
    // The run a texel stands at in the picture of run `k`, and the run it is compared with, where the whole pictures
    // drawn before are `whole`.
    let want = |k: usize, whole: &[usize]| -> Vec<bool> {
        let c = checker(24 + k as u32);
        (0..FINE[0] * FINE[1])
            .map(|i| {
                let own = if c.marches(i) { k } else { k - 1 };
                let with = *whole.iter().filter(|&&w| w < own).max().expect("a run");
                class(&runs[own], i) != class(&runs[with], i)
            })
            .collect()
    };
    let marked = |rgba: &[u8]| -> Vec<bool> {
        let [w, h] = FINE;
        let mut out = vec![false; w * h];
        for (i, px) in rgba.chunks_exact(4).enumerate() {
            let (x, y) = (i % (w * PX) / PX, i / (w * PX) / PX);
            out[(h - 1 - y) * w + x] = px[..3] == [255; 3];
        }
        out
    };
    let check = |broken: PlayheadsBroken| {
        let canvas = RealCanvas::of(marched(runs[0].clone(), R_COLL)).expect("a GPU adapter");
        *canvas.playheads_broken.lock().expect("the lock") = broken;
        plain_in(&canvas, FINE, graph("chazy_just_changed"));
        canvas.set_payload(marched(runs[1].clone(), R_COLL));
        plain(&canvas, FINE);
        // Checkered at the next landing, then at the one after with the whole picture between never drawn.
        for (k, before) in [(2, &[0usize, 1][..]), (3, &[0, 1][..])] {
            let c = checker(24 + k as u32);
            canvas.set_payload(checkered(&runs[k], &runs[k - 1], c, k as u64));
            let drawn = plain(&canvas, FINE);
            let want = want(k, before);
            for late in [false, true] {
                let of = |i: &usize| c.marches(*i) != late;
                let n = (0..want.len()).filter(of).filter(|&i| want[i]).count();
                assert!(n > 0, "no texel changed at run {k}, late {late}");
            }
            let got = marked(&drawn);
            let wrong = (0..want.len()).filter(|&i| got[i] != want[i]).count();
            assert_eq!(wrong, 0, "{wrong} texels are marked by another landing");
        }
    };
    check(PlayheadsBroken::Nothing);
    rejects_with(
        "a checkered picture compared as a whole one",
        "are marked by another landing",
        || check(PlayheadsBroken::CheckeredAsWhole),
    );
}

/// The window tells the canvas which march each picture is of: the playhead moved is compared, and after an edit of the
/// collision radius at the same playhead nothing is.
#[test]
fn real_chazy_side_says_its_march() {
    let (mut side, canvas) = settled(0);
    canvas.set_stain(graph("chazy_just_changed"));
    // The share of the picture that is the stipple once `edit`'s quads are drawn.
    let mut after = |edit: SetField| {
        side.engine().set_field(edit);
        for _ in 0..100_000 {
            side.show_span([0.0, 0.0, 1.0, 1.0]);
            if !side.computing() {
                break;
            }
        }
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        assert!(!side.computing() && side.at_playhead(), "never settled");
        let size = canvas.drawn_field().size;
        let _ = plain(&canvas, size);
        canvas.wait();
        let drawn = plain(&canvas, size);
        stippled(&drawn) as f64 / (drawn.len() / 4) as f64
    };
    let moved = [2.0, 3.0].map(|t| after(playhead_edit(t)));
    let edited = after(SetField {
        edit: Edit::Sim(SimField::Collision(Collision { r_coll: 0.05 })),
        no_history: false,
    });
    let check = |moved: f64, edited: f64| {
        assert_eq!(moved, 0.0, "a moved playhead is compared with nothing");
        assert_eq!(edited, 1.0, "an edited march is compared");
    };
    check(moved[1], edited);
    rejects("an edit compared", || check(moved[1], moved[1]));
    rejects("a move not compared", || check(edited, edited));
}
