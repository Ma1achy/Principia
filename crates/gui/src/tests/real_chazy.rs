//! The Chazy energy stains on the real canvas, which reads the fields from the records it draws.
//!
//! Pass criteria, fixed before the run, each on an 8-bit code to within 1 of the CPU twin's:
//! - a marched field drawn in either energy stain is each sample's class colour at the lightness of its energy, with
//!   the stain chosen after the payload was drawn in another;
//! - a second payload of the same size, drawn by the same view, is its own, not the first's;
//! - every copy of a picture of copies has its fields: none of its pixels is the "not measured" stipple.
//!
//! Each check is also run on an input it must reject (through `rejects`).

use engine::contract::render_state::StainGraph;
use engine::contract::sim_config::SimConfig;
use engine::contract::stain::preset;
use engine::field::{chazy, Cpu, FieldBackend, Stored};
use engine::render::colour::chazy::{energy, has_energy, shipped, Field, Sample, FINAL};
use engine::render::colour::chazy::{Shown, STRUCTURE_SHOWN};
use engine::render::colour::combine::{replace_l, LRange};
use engine::render::colour::outcome::encode8;
use engine::render::present;
use engine::render::presets::file::Section;

use super::real_stain_drawn::{plain, plain_in, PX};
use super::support::rejects;
use crate::mock::canvas::default_background;
use crate::real::{capture_view, Payload, RealCanvas};

const STAINS: [(&str, Field); 2] = [
    ("chazy_final_energy", FINAL),
    ("chazy_structure_energy", STRUCTURE_SHOWN),
];

const SIZE: [usize; 2] = [12, 12];

fn graph(name: &str) -> StainGraph {
    preset::graph(Section::Production, name).expect("the preset")
}

/// The captures' view marched to `t`.
fn stored(t: f64) -> Stored {
    let (sim, _) = capture_view();
    let sim = SimConfig {
        horizon: engine::contract::sim_config::Horizon::at(t),
        ..sim
    };
    Cpu.stored(&sim, SIZE).expect("the records")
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
        horizon: engine::contract::sim_config::Horizon::at(6.0),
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
