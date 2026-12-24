//! The uniform echo on this machine's device, with no kernel module: the survey's own buffers, written as a round writes
//! them, and the echo's pass over them.
//!
//! Pass criteria, written before the runs, all exact, bit for bit:
//!
//! - `the_device_receives_what_the_cpu_sent`: every value of [`MARCH`] and every threshold the device read is the key's,
//!   at two landings of one kept survey, for a key whose values are pairwise different. Controls: `r_coll` written one
//!   word on; the second landing's uniform never written; one threshold an ulp up.
//! - `every_shift_is_seen`: each value of [`MARCH`] written one word on makes the echo disagree at that value. Control: a
//!   shift by no word.
//! - `the_lanes_on_the_cpu_receive_the_same`: the survey's lanes' words and the field's are the key's, at a landing and at
//!   the horizon, through the kept and the whole marches, and both fields' records carry the same echo. Control: the
//!   field's grid topped a landing on.
//! - `a_picture_keeps_a_quads_fault`: the echo over three quads, the second's `η` and the third's threshold wrong, shows
//!   both faults and every other value as sent. Control: the first quad's echo alone.

use kernel::chart::Latent;
use validation::gpu::GpuHarness;
use validation::negative_control;

use super::*;
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::field::{Cancel, Cpu, FieldBackend, Stored};
use crate::first_slice::{uniforms_for, Quad};
use crate::flat_grid::{survey_uniforms, FlatGrid, Slots, Survey};
use crate::quadtree::gpu::{pad, OnCpu, SurveyField};

/// Where [`MARCH`]'s values sit among the survey uniform's 16 words.
#[cfg(feature = "controls")]
const AT: [usize; MARCH.len()] = [0, 1, 5, 12, 13, 14, 15, 2, 7, 6, 3];

/// A key past `T = 65.535`, where the tick is not `dt_step`, that stops on an escape.
fn sim() -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let mut sim = SimConfig {
        horizon: Horizon::at(70.0),
        ..quad.sim_key()
    };
    sim.escape.stop_on_escape = true;
    sim.collision.r_coll = 0.003;
    sim
}

fn key() -> MarchKey {
    uniforms_for(&sim()).unwrap_or_else(|e| panic!("{e}"))
}

/// `key` with its march topped at `landing`.
fn topped(mut key: MarchKey, landing: u32) -> MarchKey {
    key.loop_values.horizon_steps =
        Ticks::new(key.delta_sync, key.loop_values.dt_macro).landing(landing);
    key
}

/// What the device receives of `sent`'s values at landings 3 and 8 of a kept survey, each uniform written by `write`,
/// beside each key.
fn landings(
    bound: &MarchKey,
    write: impl Fn(&Survey, &wgpu::Queue, u32, &SurveyUniforms),
) -> Vec<Echo> {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let grid = FlatGrid::new(0);
    let mut slots = Slots::with_capacity(grid.samples());
    pad(&mut slots, grid.samples());
    let mut survey =
        Survey::new(h.device(), &grid, bound, 0, &slots, true).unwrap_or_else(|e| panic!("{e}"));
    let pass = Pass::default();
    [3, 8]
        .map(|k| {
            let at = topped(*bound, k);
            survey.retop(&at, None).unwrap_or_else(|e| panic!("{e}"));
            write(&survey, h.queue(), k, &survey.uniform());
            let landing = survey
                .read_landing(h.device(), h.queue(), &pass)
                .unwrap_or_else(|e| panic!("{e}"));
            Echo {
                sent: Words::of_key(&topped(key(), k)),
                received: landing.uniforms,
            }
        })
        .to_vec()
}

fn check_received(echoes: &[Echo]) {
    for echo in echoes {
        for (k, s) in MARCH.iter().enumerate() {
            let (a, b) = (echo.sent.march[k], echo.received.march[k]);
            assert_eq!(a, b, "{} sent {a:#x}, received {b:#x}", s.name);
        }
        assert_eq!(echo.thresholds_agreeing(), NSUB_TABLE_MAX, "a threshold");
        assert!(echo.agrees());
    }
}

#[test]
fn the_device_receives_what_the_cpu_sent() {
    let sent = Words::of_key(&topped(key(), 8)).march;
    for (k, a) in sent.iter().enumerate() {
        assert!(!sent[k + 1..].contains(a), "{} is repeated", MARCH[k].name);
    }
    check_received(&landings(&key(), |s, q, _, u| s.send(q, u)));
}

/// The uniform's words with the one at `at` written one word on, the next in its place.
#[cfg(feature = "controls")]
fn shifted(u: &SurveyUniforms, at: usize, by: usize) -> [u32; 16] {
    let mut words = [0; 16];
    let rows = [u.key, u.slice, u.chunk, u.sync].map(|r| r.to_array());
    words.copy_from_slice(rows.as_flattened());
    words.swap(at, (at + by) % 16);
    words
}

negative_control!(
    the_device_receives_what_the_cpu_sent,
    "`r_coll` written one word on",
    expected = "r_coll sent",
    check_received(&landings(&key(), |s, q, _, u| s.send_words(q, &shifted(u, AT[8], 1))))
);

#[cfg(feature = "controls")]
mod late {
    use super::*;

    negative_control!(
        the_device_receives_what_the_cpu_sent,
        "the second landing's uniform never written",
        expected = "landings sent",
        check_received(&landings(&key(), |s, q, k, u| if k == 3 {
            s.send(q, u)
        }))
    );
}

#[cfg(feature = "controls")]
mod threshold {
    use super::*;

    negative_control!(
        the_device_receives_what_the_cpu_sent,
        "one threshold bound an ulp up",
        expected = "a threshold",
        {
            let mut bound = key();
            bound.loop_values.thresholds.rows[20].z += 1;
            check_received(&landings(&bound, |s, q, _, u| s.send(q, u)));
        }
    );
}

#[cfg(feature = "controls")]
fn check_shifts(by: usize) {
    for (k, &at) in AT.iter().enumerate() {
        for echo in landings(&key(), |s, q, _, u| s.send_words(q, &shifted(u, at, by))) {
            assert_ne!(
                echo.sent.march[k], echo.received.march[k],
                "{} shifted and not seen",
                MARCH[k].name
            );
        }
    }
}

#[cfg(feature = "controls")]
#[test]
fn every_shift_is_seen() {
    check_shifts(1);
}

negative_control!(
    every_shift_is_seen,
    "a shift by no word",
    expected = "tick shifted and not seen",
    check_shifts(0)
);

/// The echoes of a small quad marched to `landing` by the CPU's field and the survey's lanes, whole and kept.
fn marched(landing: Option<u32>) -> Vec<Arc<Echo>> {
    let sim = sim();
    let of = |s: Option<Stored>| s.and_then(|s| s.echo).expect("a marched quad's echo");
    let survey = SurveyField::new(OnCpu);
    let backends: [&dyn FieldBackend; 2] = [&Cpu, &survey];
    let mut out = Vec::new();
    for b in backends {
        let whole = b.stored_at(&sim, [2, 2], 0, landing, &Cancel::new());
        out.push(of(whole.unwrap_or_else(|e| panic!("{e}"))));
        let mut kept = b
            .kept(&sim, [2, 2], 0)
            .expect("a kept march")
            .unwrap_or_else(|e| panic!("{e}"));
        let kept = kept.to(landing, &Cancel::new());
        out.push(of(kept.unwrap_or_else(|e| panic!("{e}"))));
    }
    out
}

fn check_lanes(sent: impl Fn(Option<u32>) -> Words) {
    for landing in [Some(5), None] {
        for echo in marched(landing) {
            check_received(&[*echo]);
            assert_eq!(echo.sent, sent(landing), "the key's own at {landing:?}");
        }
    }
}

#[test]
fn the_lanes_on_the_cpu_receive_the_same() {
    check_lanes(|k| Words::of_key(&k.map_or(key(), |k| topped(key(), k))));
    let u = survey_uniforms(&key(), 64).unwrap_or_else(|e| panic!("{e}"));
    let lanes = Words::of_survey(&u, &key().loop_values.thresholds);
    assert_eq!(lanes, Words::of_key(&key()));
}

negative_control!(
    the_lanes_on_the_cpu_receive_the_same,
    "the grid topped a landing on",
    expected = "the key's own",
    check_lanes(|k| Words::of_key(&k.map_or(key(), |k| topped(key(), k + 1))))
);

fn check_merged(over: fn(&[Arc<Echo>]) -> Option<Arc<Echo>>) {
    let sent = Words::of_key(&key());
    let mut quads = [Echo {
        sent,
        received: sent,
    }; 3];
    quads[1].received.march[4] ^= 1;
    quads[2].received.thresholds[200] ^= 1;
    let got = over(&quads.map(Arc::new)).expect("three quads' echo");
    let mut want = sent;
    want.march[4] ^= 1;
    want.thresholds[200] ^= 1;
    assert_eq!(got.sent, sent);
    assert!(got.received == want, "a quad's fault is hidden");
}

#[test]
fn a_picture_keeps_a_quads_fault() {
    check_merged(|quads| Echo::over(quads));
}

negative_control!(
    a_picture_keeps_a_quads_fault,
    "the first quad's echo alone",
    expected = "a quad's fault is hidden",
    check_merged(|quads| quads.first().cloned())
);
