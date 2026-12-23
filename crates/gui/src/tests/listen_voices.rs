//! What Listen plays (`principia_listen.md` §5, §8, §9): the voices, the instruments, the strikes, the events and the
//! effects, on a run of the real engine and on scenes written here. Each check also runs on an input it must reject,
//! through `rejects_with`.
//!
//! Pass criteria, fixed before the first run:
//! - **Voices** (`listen_voices`): a line stepping 0.9 semitones a frame, 30 times, is one voice throughout, whose gain
//!   never leaves its level by more than 1 %; two lines 5 semitones apart, one after the other, are two voices, the
//!   second taken while below 10⁻³ and at its line's pitch from its first block; across a change of chord the largest
//!   sample-to-sample step is at most 2× the largest of the chords sounding steadily.
//! - **Struck floor** (`listen_struck_floor`): each of the twelve struck voices, 10 s after its strike, is within 1 % of
//!   `sus` × its level, struck once; a time constant `strike/3` after the decay begins it is within 3 % of `1/e` of the
//!   way there; the lines are the same under all 39 instruments; each recipe is §8's and the demo's, field for field.
//! - **Strikes on** (`listen_strikes_on`): the voice's strikes are 1 and one a frame that passes a syzygy, or one each
//!   `t_c/2`, counted here from the run; a line moved by 1.1 quarter-tones strikes and one moved by 0.6 does not until it is 1.2 away.
//! - **Events** (`listen_events`): the events told are those found here from the run by §9's table, each once, in the
//!   frame that passes it, a close approach's depth to 10⁻⁶.
//! - **Effects** (`listen_effects`): §9's mappings at inputs worked by hand, to 10⁻⁶; an octave of Doppler halves the
//!   pitch heard to 1 %.

use std::sync::{Arc, OnceLock};

use engine::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper};
use engine::hover::stepped::SteppedRun;
use engine::inspector::sonify::{self, EffectInputs, Ending, Listening, Run, Settings};

use super::support::rejects_with;
use crate::listen::graph::dsp::BLOCK;
use crate::listen::graph::recipes::{Instrument, Recipe, Wave, INSTRUMENTS, PLAIN};
use crate::listen::graph::scene::{Effects, Lines, Play, Scene, Shared, Voicer};
use crate::listen::graph::shots::Shot;
use crate::listen::graph::Graph;
use crate::listen::voicing::{Change, Conductor, Cue, Effect, Moments, Strikes, Voicing};

const RATE: f32 = 48_000.0;
const DT: f32 = BLOCK as f32 / RATE;
/// A frame of the app, in audio frames.
const FRAME: usize = 800;

fn instrument(id: &str) -> Instrument {
    Instrument::named(id).unwrap_or_else(|| panic!("no instrument {id}"))
}

fn follow(id: &str, lines: &[(f32, f32)]) -> Scene {
    let mut scene = Scene {
        instrument: instrument(id),
        play: Play::Follow,
        volume: 1.0,
        ..Scene::default()
    };
    for (hz, level) in lines {
        scene.lines.push(*hz, *level, 0.0);
    }
    scene
}

fn left(graph: &mut Graph, frames: usize) -> Vec<f32> {
    (0..frames).map(|_| graph.frame()[0]).collect()
}

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

/// The run and its ending as Listen makes them, every step a sample.
fn marched(sim: &SimConfig, at: [f64; 2]) -> (Run, Ending) {
    let start = sonify::start_at(sim, at).unwrap();
    let mut march = SteppedRun::new(&start, sim, None, 0.0).unwrap();
    while !march.advance(u32::MAX) {}
    let marched = march.finish();
    (marched.run, marched.ending.unwrap())
}

fn moments_of(run: &Run, t_c: f64, ending: &Ending) -> Moments {
    let effects = sonify::EffectTrack::of(run, t_c);
    Moments::of(&sonify::events(run), Some(ending), effects)
}

/// The run of the real engine the events and the strikes are read on, which ends as bodies 1 and 3 meet, how it ended,
/// what it is heard as and what happens along it.
fn real() -> &'static (Run, Ending, Listening, Moments) {
    static RUN: OnceLock<(Run, Ending, Listening, Moments)> = OnceLock::new();
    RUN.get_or_init(|| {
        let mut sim = crate::real::capture_view().0;
        sim.horizon.t = 60.0;
        // The start was picked by how this pair ends it; another pair's run ends otherwise.
        sim.integrator = Integrator {
            regularisation: Regularisation::None,
            stepper: Stepper::Rk4,
        };
        let (run, ending) = marched(&sim, [0.5 / 6.0, 4.5 / 6.0]);
        let listening = Listening::of(&run, &Settings::default());
        let moments = moments_of(&run, listening.pitch.t_c, &ending);
        (run, ending, listening, moments)
    })
}

// --- listen_voices ----------------------------------------------------------------------------------------------

/// A line drifting by `semitones` a frame.
fn check_drift(semitones: f32) {
    let mut graph = Graph::new(RATE);
    let place = |i: i32| 440.0 * libm::exp2f(i as f32 * semitones / 12.0);
    graph.play(&follow("sine", &[(place(0), 0.1)]));
    left(&mut graph, 20 * FRAME);
    for i in 1..=30i32 {
        graph.play(&follow("sine", &[(place(8 - (i % 16 - 8).abs()), 0.1)]));
        for _ in 0..FRAME / BLOCK {
            left(&mut graph, BLOCK);
            let voices = &graph.tracks[1].voices;
            let sounding: Vec<_> = voices.iter().filter(|v| v.gain.value > 1e-4).collect();
            assert_eq!(sounding.len(), 1, "a drifting line took another voice");
            let gain = sounding[0].gain.value;
            assert!((gain - 0.1).abs() < 1e-3, "the gain stepped to {gain}");
        }
    }
}

fn check_new_line() {
    let mut graph = Graph::new(RATE);
    graph.play(&follow("sine", &[(440.0, 0.1)]));
    left(&mut graph, 20 * FRAME);
    let line = 440.0 * libm::exp2f(5.0 / 12.0);
    graph.play(&follow("sine", &[(line, 0.1)]));
    let voices = &graph.tracks[1].voices;
    assert!(!voices[0].on && voices[0].gain.value > 0.09);
    assert!(voices[1].on && voices[1].gain.value < 1e-3 && voices[1].hz == line);
    // The one that takes the line is heard at its pitch from the start: its first periods are the line's.
    left(&mut graph, 20 * FRAME);
    let hz = pitch(&left(&mut graph, 48_000));
    assert!((hz / line - 1.0).abs() < 0.01, "{hz} Hz for {line}");
}

/// The pitch of a sine, by its rising zero crossings.
fn pitch(x: &[f32]) -> f32 {
    let rising: Vec<usize> = (1..x.len())
        .filter(|i| x[i - 1] < 0.0 && x[*i] >= 0.0)
        .collect();
    let (first, last) = (rising[0], rising[rising.len() - 1]);
    (rising.len() - 1) as f32 * RATE / (last - first) as f32
}

fn chord(serial: u32, fade: f32, hz: &[f32]) -> Scene {
    let lines: Vec<(f32, f32)> = hz.iter().map(|hz| (*hz, 0.07)).collect();
    Scene {
        play: Play::Chord { serial, loud: 1.0 },
        fade,
        ..follow("sine", &lines)
    }
}

/// The steps across a change from one chord to another, against the steady ones.
fn check_chords(fade: f32) {
    let mut graph = Graph::settled(RATE, Effects::default());
    graph.play(&chord(1, 0.14, &[220.0, 330.0, 440.0]));
    left(&mut graph, 24_000);
    let mut across = left(&mut graph, 4_816);
    let steady = largest_step(&across);
    graph.play(&chord(2, fade, &[262.0, 392.0, 523.0]));
    // The step into the first sample after the change counts: the two are joined.
    across.extend(left(&mut graph, 24_000));
    let steady = steady.max(largest_step(&left(&mut graph, 4_800)));
    let moved = largest_step(&across);
    assert!(
        moved <= 2.0 * steady,
        "a click: the largest step across the change is {moved}, the steady chords' {steady}"
    );
}

/// The cross-fade told for each change of what sounds.
fn check_fades() {
    let (_, _, listening, moments) = real();
    let shared = Arc::new(Shared::default());
    let mut conductor = Conductor::new(shared.clone());
    let sine = Voicing::default();
    let organ = Voicing {
        instrument: instrument("organ"),
        ..sine
    };
    let mut fade = |reading, change, head, voicing: &Voicing| {
        conductor.conduct(&Cue {
            reading,
            change,
            listening,
            moments,
            head,
            volume: 0.6,
            voicing,
        });
        shared.told().scene.fade
    };
    assert_eq!(fade(1, Change::Run, None, &sine), 0.2, "from silence");
    assert_eq!(fade(2, Change::Run, None, &sine), 0.14, "to another run");
    assert_eq!(
        fade(3, Change::Setting, None, &sine),
        0.16,
        "to another setting"
    );
    assert_eq!(
        fade(3, Change::Setting, None, &organ),
        0.16,
        "to another instrument"
    );
    assert_eq!(
        fade(3, Change::Setting, Some(4.0), &organ),
        0.12,
        "to the head"
    );
    assert_eq!(
        fade(3, Change::Setting, None, &organ),
        0.12,
        "from the head"
    );
    assert_eq!(
        fade(4, Change::Longer, None, &organ),
        0.26,
        "to the run gone on"
    );
}

#[test]
fn listen_voices() {
    check_drift(0.9);
    check_new_line();
    check_chords(0.14);
    check_fades();
    rejects_with(
        "a drifting line re-attacked",
        "a drifting line took another voice",
        || check_drift(1.5),
    );
    rejects_with("a chord replaced at once", "a click", || check_chords(0.0));
}

// --- listen_struck_floor ----------------------------------------------------------------------------------------

/// A voice of `sounds` struck once at 0.2 and left for 10 s, beaten every `again` seconds: it is at `recipe`'s floor.
fn check_floor(graph: &mut Graph, recipe: &Recipe, sounds: &'static Recipe, again: f32) {
    let (id, strike) = (recipe.id, recipe.strike.unwrap());
    let mut voice = graph.voice(sounds);
    voice.begin(220.0, DT);
    voice.strike(0.2, DT);
    let floor = 0.2 * recipe.sus;
    let blocks = |seconds: f32| (seconds / DT) as u32;
    let (begun, tau) = (blocks(0.02), blocks(0.02 + strike / 3.0));
    let (mut from, mut left) = (0.0, 0.0);
    for i in 1..=blocks(10.0) {
        // The gain alone: how it sounds is `listen_demo`'s.
        voice.gain.advance();
        if i % blocks(again) == 0 {
            voice.beat(DT);
        }
        if i == begun {
            from = voice.gain.value;
        }
        if i == tau {
            left = (voice.gain.value - floor) / (from - floor);
        }
    }
    let gain = voice.gain.value;
    assert_eq!(voice.strikes, 1, "{id} was struck again");
    assert!(
        (gain - floor).abs() < 0.01 * floor,
        "{id} rings at {gain}, not {floor}"
    );
    assert!(
        (left - libm::expf(-1.0)).abs() < 0.03,
        "{id} decays at another rate: {left}"
    );
}

/// The object literals of `INSTRUMENTS` in `text`: `id` and its fields, as JSON.
fn written(text: &str) -> Vec<(String, serde_json::Value)> {
    let from = text.find("sine:      {").expect("the instruments");
    text[from..]
        .lines()
        .map(str::trim)
        .take_while(|l| !["};", "```"].contains(l))
        .filter(|l| l.contains("{ name:"))
        .map(|line| {
            let (id, fields) = line.split_once(':').unwrap();
            let end = fields.rfind('}').unwrap() + 1;
            let mut json = String::new();
            let mut quoted = false;
            let mut word = String::new();
            for c in fields[..end].chars() {
                if c == '\'' {
                    quoted = !quoted;
                    json.push('"');
                } else if quoted {
                    json.push(c);
                } else if c.is_ascii_alphabetic() {
                    word.push(c);
                } else {
                    if !word.is_empty() {
                        let name = std::mem::take(&mut word);
                        json += &(if c == ':' {
                            format!("\"{name}\"")
                        } else {
                            name
                        });
                    }
                    json.push(c);
                }
            }
            let fields = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{id}: {e} {json}"));
            (id.to_string(), fields)
        })
        .collect()
}

fn check_recipe(recipe: &Recipe, id: &str, written: &serde_json::Value) {
    use serde_json::Value;
    let numbers = |v: &Value| -> Vec<f32> {
        let of = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
        of.iter().map(|x| x.as_f64().unwrap() as f32).collect()
    };
    let wave = |v: &Value, is: Wave| match (v.as_str(), is) {
        (Some("sine"), Wave::Sine)
        | (Some("square"), Wave::Square)
        | (Some("sawtooth"), Wave::Sawtooth)
        | (Some("triangle"), Wave::Triangle) => true,
        (None, Wave::Harmonics(h)) => numbers(v) == h,
        _ => false,
    };
    // Every field the demo writes is the recipe's, and one it does not is the fallback's.
    let r = recipe;
    let p = &PLAIN;
    let one = |x: f32| vec![x];
    let some = |x: Option<f32>| x.map(one).unwrap_or_default();
    let many = |x: Option<&[f32]>| x.map(<[f32]>::to_vec).unwrap_or_default();
    let of = |r: &Recipe| -> Vec<(&'static str, Vec<f32>)> {
        vec![
            ("mix", one(r.mix)),
            ("ratio", one(r.ratio)),
            ("det", one(r.det)),
            ("fm", some(r.fm)),
            ("fmenv", many(r.fmenv.as_ref().map(|x| &x[..]))),
            ("lp", some(r.lp)),
            ("q", one(r.q)),
            ("fenv", many(r.fenv.as_ref().map(|x| &x[..]))),
            ("fsweep", many(r.fsweep.as_ref().map(|x| &x[..]))),
            ("vib", many(r.vib.as_ref().map(|x| &x[..]))),
            ("bvib", many(r.bvib.as_ref().map(|x| &x[..]))),
            ("trem", many(r.trem.as_ref().map(|x| &x[..]))),
            ("unison", r.unison.to_vec()),
            ("umix", one(r.umix)),
            ("breath", some(r.breath)),
            ("breathQ", one(r.breath_q)),
            ("att", one(r.att)),
            ("glide", one(r.glide)),
            ("oct", one(r.oct as f32)),
            ("lvl", one(r.lvl)),
            ("strike", some(r.strike)),
            ("sus", one(r.sus)),
        ]
    };
    let object = written.as_object().unwrap();
    assert_eq!(id, r.id, "the order");
    let mut known = vec!["name", "a", "b", "formant", "oscOff", "retrig"];
    for ((field, mine), (_, plain)) in of(r).into_iter().zip(of(p)) {
        known.push(field);
        let want = object.get(field).map_or(plain, numbers);
        assert_eq!(mine, want, "{id}: {field}");
    }
    assert_eq!(object["name"], r.name, "{id}: name");
    assert!(wave(&object["a"], r.a), "{id}: a");
    match (object.get("b"), r.b) {
        (Some(v), Some(b)) => assert!(wave(v, b), "{id}: b"),
        (v, b) => assert!(v.is_none() && b.is_none(), "{id}: b"),
    }
    let formants: Vec<Vec<f32>> = object
        .get("formant")
        .and_then(Value::as_array)
        .map(|f| f.iter().map(&numbers).collect())
        .unwrap_or_default();
    assert_eq!(formants, r.formant, "{id}: formant");
    let flag = |name: &str| object.get(name).is_some_and(|v| v == true);
    assert_eq!(flag("oscOff"), r.osc_off, "{id}: oscOff");
    assert_eq!(flag("retrig"), r.retrig, "{id}: retrig");
    for field in object.keys() {
        assert!(known.contains(&field.as_str()), "{id}: no field {field}");
    }
}

fn read(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn check_default(starts: Instrument) {
    assert_eq!(starts.recipe().name, "Sine (pure)", "another default");
}

/// What the graph is told of the run at the head `head`, under `voicing`.
fn told(voicing: &Voicing, head: Option<f64>) -> Scene {
    let (_, _, listening, moments) = real();
    let shared = Arc::new(Shared::default());
    Conductor::new(shared.clone()).conduct(&Cue {
        reading: 1,
        change: Change::Run,
        listening,
        moments,
        head,
        volume: 0.6,
        voicing,
    });
    shared.told().scene
}

#[test]
fn listen_struck_floor() {
    let mut graph = Graph::new(RATE);
    let struck = || INSTRUMENTS.iter().filter(|r| r.strike.is_some());
    assert_eq!(struck().count(), 12);
    for r in struck() {
        check_floor(&mut graph, r, r, 100.0);
    }
    for path in [
        "docs/design/principia_listen.md",
        "docs/gui/reference/trace/trace_sound.html",
    ] {
        let written = written(&read(path));
        assert_eq!(written.len(), INSTRUMENTS.len(), "{path}");
        for (recipe, (id, fields)) in INSTRUMENTS.iter().zip(&written) {
            check_recipe(recipe, id, fields);
        }
    }
    for head in [None, Some(4.0)] {
        let lines = told(&Voicing::default(), head).lines;
        assert!(lines.n > 0);
        for instrument in Instrument::all() {
            let voicing = Voicing {
                instrument,
                ..Voicing::default()
            };
            assert_eq!(told(&voicing, head).lines, lines, "{instrument:?}");
        }
    }
    check_default(Voicing::default().instrument);

    let glass = instrument("glass").recipe();
    let leak = |r: Recipe| -> &'static Recipe { Box::leak(Box::new(r)) };
    rejects_with("a strike every 2 s", "was struck again", || {
        check_floor(&mut Graph::new(RATE), glass, glass, 2.0)
    });
    rejects_with("a decay to nothing", "glass rings at", || {
        let dies = Recipe { sus: 0.0, ..*glass };
        check_floor(&mut Graph::new(RATE), glass, leak(dies), 100.0);
    });
    rejects_with(
        "a decay at three times the rate's time",
        "decays at another rate",
        || {
            let slow = Recipe {
                strike: glass.strike.map(|s| 3.0 * s),
                ..*glass
            };
            check_floor(&mut Graph::new(RATE), glass, leak(slow), 100.0);
        },
    );
    rejects_with("Warm sine at launch", "another default", || {
        check_default(instrument("warm"))
    });
    rejects_with("another recipe's fields", "warm", || {
        let written = written(&read("docs/design/principia_listen.md"));
        let off = Recipe {
            lvl: 1.0,
            ..INSTRUMENTS[1]
        };
        check_recipe(&off, "warm", &written[1].1);
    });
}

// --- listen_strikes_on ------------------------------------------------------------------------------------------

/// The head's times over the run, a hundredth apart and then its end.
fn ticks(run: &Run) -> Vec<f64> {
    let n = libm::ceil(run.t_end() * 100.0) as usize;
    (0..=n)
        .map(|i| (i as f64 * 0.01).min(run.t_end()))
        .collect()
}

/// Plays the run's head under `voicing`: at each time, whether a beat fell and the events told.
fn played(voicing: &Voicing, at: &[Option<f64>], ending: &Ending) -> Vec<(bool, Vec<(Shot, f32)>)> {
    let (run, _, listening, _) = real();
    let moments = moments_of(run, listening.pitch.t_c, ending);
    let shared = Arc::new(Shared::default());
    let mut conductor = Conductor::new(shared.clone());
    let mut was = shared.told();
    at.iter()
        .map(|head| {
            conductor.conduct(&Cue {
                reading: 1,
                change: Change::Run,
                listening,
                moments: &moments,
                head: *head,
                volume: 0.6,
                voicing,
            });
            let now = shared.told();
            let told = (now.beats > was.beats, shared.newest(now.fired - was.fired));
            was = now;
            told
        })
        .collect()
}

fn heads(run: &Run) -> Vec<Option<f64>> {
    ticks(run).into_iter().map(Some).collect()
}

/// The syzygies of the run by their definition: the triangle's area changes sign, and the body between the others is
/// the one that sees them on opposite sides, read at the sample nearer the line: a tight pair turns far in one step.
fn syzygies(run: &Run) -> Vec<(f64, u8)> {
    let to = |i: usize, a: usize, b: usize| {
        let r = &run.r[i];
        [r[b][0] - r[a][0], r[b][1] - r[a][1]]
    };
    let area = |i: usize| {
        let (p, q) = (to(i, 0, 1), to(i, 0, 2));
        p[0] * q[1] - p[1] * q[0]
    };
    (1..run.t.len())
        .filter(|i| area(i - 1) * area(*i) < 0.0)
        .map(|i| {
            let near = if area(i - 1).abs() < area(i).abs() {
                i - 1
            } else {
                i
            };
            let cosine = |k: usize| {
                let (p, q) = (to(near, k, (k + 1) % 3), to(near, k, (k + 2) % 3));
                (p[0] * q[0] + p[1] * q[1]) / (libm::hypot(p[0], p[1]) * libm::hypot(q[0], q[1]))
            };
            let between = (0..3).min_by(|a, b| cosine(*a).total_cmp(&cosine(*b)));
            ((run.t[i - 1] + run.t[i]) / 2.0, between.unwrap() as u8)
        })
        .collect()
}

/// A marimba voice on one steady line as the beats `beats` fall, a frame each, and `extra` of its own: its strikes.
fn check_strikes(beats: &[bool], extra: impl Fn(usize) -> bool, want: usize) {
    let shared = Arc::new(Shared::default());
    let mut voicer = Voicer::new(RATE, shared.clone());
    let scene = follow("marimba", &[(440.0, 0.1)]);
    let mut out = [0.0; 2 * BLOCK];
    for (i, beat) in beats.iter().enumerate() {
        shared.tell(&scene, *beat || extra(i), []);
        voicer.fill(&mut out, 2);
    }
    let strikes = voicer.graph.tracks[1].voices[0].strikes as usize;
    assert_eq!(strikes, 1 + want, "struck by something else than its beats");
}

#[test]
fn listen_strikes_on() {
    let (run, ending, listening, _) = real();
    let beats = |strikes| -> Vec<bool> {
        let voicing = Voicing {
            strikes,
            ..Voicing::default()
        };
        assert!(strikes == Strikes::Crossing || voicing.divisions == 2);
        let told = played(&voicing, &heads(run), ending);
        told.into_iter().map(|t| t.0).collect()
    };
    assert_eq!(Voicing::default().strikes, Strikes::Syzygy);
    // Two in one frame are heard as one strike.
    let mut frames: Vec<i64> = syzygies(run)
        .iter()
        .map(|s| libm::ceil(s.0 * 100.0) as i64)
        .collect();
    let all = frames.len();
    frames.dedup();
    let syzygies = frames.len();
    let crossings = libm::floor(run.t_end() / (listening.pitch.t_c / 2.0)) as usize;
    println!("{all} syzygies in {syzygies} frames, {crossings} half crossing times");
    assert!(syzygies > 5 && crossings > 5 && syzygies != crossings);
    check_strikes(&beats(Strikes::Syzygy), |_| false, syzygies);
    check_strikes(&beats(Strikes::Crossing), |_| false, crossings);
    check_strikes(&beats(Strikes::LineChange), |_| false, 0);
    rejects_with("a strike on a timer", "struck by something else", || {
        check_strikes(&beats(Strikes::Syzygy), |i| i % 60 == 30, syzygies)
    });

    // The line's own move strikes whatever the beats are: the graph is not told which they are on.
    for (id, struck) in [("marimba", true), ("acid", false)] {
        let mut graph = Graph::new(RATE);
        let mut at = |quarters: f32, beat: bool| {
            graph.play(&follow(id, &[(440.0 * libm::exp2f(quarters / 48.0), 0.1)]));
            if beat {
                graph.beat();
            }
            left(&mut graph, FRAME);
            let v = &graph.tracks[1].voices[0];
            (v.strikes, v.notes, v.gain.target)
        };
        let first = at(0.0, false);
        let count = |x: (u32, u32, f32)| if struck { x.0 } else { x.1 };
        let from = count(first);
        assert_eq!(count(at(0.6, false)), from, "{id}: under a quarter-tone");
        assert_eq!(count(at(1.2, false)), from + 1, "{id}: past one");
        assert_eq!(count(at(1.2, false)), from + 1, "{id}: still there");
        assert_eq!(count(at(2.3, false)), from + 2, "{id}: past another");
        let beaten = at(2.3, true);
        assert_eq!(count(beaten), from + 3, "{id}: a beat");
        if !struck {
            assert_eq!(beaten.0, 0);
            assert_eq!(beaten.2, first.2, "a note event moved the gain");
        }
    }
}

// --- listen_events ----------------------------------------------------------------------------------------------

/// What §9's table finds along the run, with what ended it.
fn expected(run: &Run, voicing: &Voicing, ended: (f64, Shot)) -> Vec<(f64, Shot)> {
    let apart = |i: usize, [a, b]: [u8; 2]| {
        let (a, b) = (run.r[i][usize::from(a)], run.r[i][usize::from(b)]);
        libm::hypot(b[0] - a[0], b[1] - a[1])
    };
    let mut out = Vec::new();
    for pair in [[0, 1], [0, 2], [1, 2]]
        .into_iter()
        .filter(|_| voicing.close)
    {
        for i in 1..run.t.len() - 1 {
            let d = apart(i, pair);
            let sum = |k: usize| (0..3).map(|j| run.m[j] * run.r[i][j][k]).sum::<f64>();
            let com = [sum(0), sum(1)];
            let inertia: f64 = (0..3)
                .map(|j| {
                    let r = run.r[i][j];
                    run.m[j] * ((r[0] - com[0]).powi(2) + (r[1] - com[1]).powi(2))
                })
                .sum();
            let near = 0.2 * libm::sqrt(inertia);
            if d < apart(i - 1, pair) && d <= apart(i + 1, pair) && d < near {
                let depth = (libm::log10(near / d) / 2.0).min(1.0);
                out.push((run.t[i], Shot::Close(pair, depth as f32)));
            }
        }
    }
    if voicing.syzygy {
        let found = syzygies(run).into_iter();
        out.extend(found.map(|(t, body)| (t, Shot::Syzygy(body))));
    }
    let hears = match ended.1 {
        Shot::Collision(_) => voicing.collision,
        _ => voicing.escape,
    };
    out.extend(hears.then_some(ended));
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn check_events(voicing: &Voicing, heads: &[Option<f64>], ending: &Ending, want: &[(f64, Shot)]) {
    let told = played(voicing, heads, ending);
    let got: Vec<(f64, Shot, f32)> = heads
        .iter()
        .zip(&told)
        .flat_map(|(t, told)| told.1.iter().map(|s| (t.unwrap_or(-1.0), s.0, s.1)))
        .collect();
    assert_eq!(got.len(), want.len(), "events told, against the run's");
    for ((at, shot, level), (t, want)) in got.iter().zip(want) {
        // A syzygy is found between two samples, a thousandth apart.
        assert!(
            *at >= t - 2e-3 && *at < t + 0.012,
            "{want:?} at {at}, not {t}"
        );
        assert_eq!(*level, 0.8);
        match (shot, want) {
            (Shot::Close(a, x), Shot::Close(b, y)) => {
                assert!(a == b && (x - y).abs() < 1e-6, "{shot:?}, not {want:?}")
            }
            _ => assert_eq!(shot, want, "at {t}, told at {at}"),
        }
    }
}

/// The endings, by the payload's codes for state and detail, and their sounds.
const ENDINGS: [(u32, u32, Shot); 8] = [
    (2, 2, Shot::Collision(Some([0, 1]))),
    (2, 1, Shot::Collision(Some([0, 2]))),
    (2, 0, Shot::Collision(Some([1, 2]))),
    (2, 3, Shot::Collision(None)),
    (0, 0, Shot::Escape(Some(0))),
    (0, 1, Shot::Escape(Some(1))),
    (0, 2, Shot::Escape(Some(2))),
    (0, 3, Shot::Escape(None)),
];

/// The two ears' levels of an event played alone.
fn ears(shot: Shot) -> [f64; 2] {
    let mut graph = Graph::new(RATE);
    graph.fire(shot, 0.8);
    let x: Vec<[f32; 2]> = (0..24_000).map(|_| graph.frame()).collect();
    [0, 1].map(|ear| x.iter().map(|x| f64::from(x[ear]).powi(2)).sum::<f64>())
}

#[test]
fn listen_events() {
    let (run, met, ..) = real();
    let end = run.t_end();
    assert!(end < 60.0);
    let all = Voicing {
        syzygy: true,
        ..Voicing::default()
    };
    let own = (end, Shot::Collision(Some([0, 2])));
    check_events(&all, &heads(run), met, &expected(run, &all, own));
    for (state, detail, shot) in ENDINGS {
        let ending = Ending {
            state,
            detail,
            t: end,
        };
        let want = expected(run, &all, (end, shot));
        check_events(&all, &heads(run), &ending, &want);
    }
    let (state, detail, shot) = ENDINGS[0];
    let ending = Ending {
        state,
        detail,
        t: end,
    };
    let want = |v: &Voicing| expected(run, v, (end, shot));
    let closes = want(&all)
        .iter()
        .filter(|s| matches!(s.1, Shot::Close(..)))
        .count();
    println!("{} events, {closes} of them close", want(&all).len());
    assert!(closes >= 2);
    // Each switch silences its own events and no other's.
    let off: [fn(&mut Voicing); 4] = [
        |v| v.close = false,
        |v| v.collision = false,
        |v| v.escape = false,
        |v| v.syzygy = false,
    ];
    for off in off {
        let mut voicing = all;
        off(&mut voicing);
        check_events(&voicing, &heads(run), &ending, &want(&voicing));
    }
    assert!(!Voicing::default().syzygy);
    // No head, and a head that is not followed: nothing.
    check_events(&all, &vec![None; 100], &ending, &[]);
    rejects_with("each stretch passed twice", "events told", || {
        let twice: Vec<Option<f64>> = ticks(run)
            .windows(2)
            .flat_map(|w| [Some(w[0]), Some(w[1])])
            .flat_map(|t| [t, t])
            .collect::<Vec<_>>()
            .chunks(4)
            .flat_map(|c| [c[0], c[2], c[0], c[2]])
            .collect();
        check_events(&all, &twice, &ending, &want(&all));
    });
    rejects_with("an event with its switch off", "events told", || {
        check_events(&all, &heads(run), &ending, &want(&Voicing::default()));
    });

    // The bodies are heard from left to right, 1 to 3, and the glide falls towards the one that leaves.
    let [l, r] = ears(Shot::Escape(Some(2)));
    assert!(r > 10.0 * l, "body 3 leaves to the right: {l} {r}");
    let [l, r] = ears(Shot::Escape(Some(0)));
    assert!(l > 10.0 * r, "body 1 leaves to the left: {l} {r}");
    let [l, r] = ears(Shot::Syzygy(1));
    assert!((l / r - 1.0).abs() < 1e-3, "body 2 in the middle: {l} {r}");
}

// --- listen_effects ---------------------------------------------------------------------------------------------

/// The effects a window opens with, as the demo's marks for the amounts and the switches of the ruling.
fn check_effect_defaults(v: &Voicing) {
    let html = read("docs/gui/reference/trace/trace_sound.html");
    let value = |id: &str| -> f64 {
        let at = html.find(&format!("id=\"{id}\"")).unwrap();
        let rest = &html[at..];
        let rest = &rest[rest.find(" value=\"").unwrap() + 8..];
        rest[..rest.find('"').unwrap()].parse().unwrap()
    };
    for (name, on, id, effect) in [
        ("reverb", true, "fx_rev_a", v.reverb),
        ("doppler", true, "fx_dop_a", v.doppler),
        ("crush", false, "fx_crush_a", v.crush),
        ("width", true, "fx_width_a", v.width),
    ] {
        assert_eq!(effect.on, on, "{name} opens otherwise");
        assert_eq!(effect.amount, value(id), "{name}'s amount");
    }
    assert_eq!(v.event_level, value("sev"));
}

#[test]
fn listen_effects() {
    check_effect_defaults(&Voicing::default());
    rejects_with("the demo code's switches", "reverb opens otherwise", || {
        let off = |e: Effect| Effect { on: false, ..e };
        let v = Voicing::default();
        check_effect_defaults(&Voicing {
            reverb: off(v.reverb),
            doppler: off(v.doppler),
            width: off(v.width),
            ..v
        });
    });

    let mut v = Voicing::default();
    let x = EffectInputs {
        spread: 4.0,
        doppler: 0.5,
        entropy: 0.5,
        width: 0.04,
    };
    let check = |got: Effects, wet: f32, cents: f32, bits: u8, width: f32| {
        assert!(
            (got.wet - wet).abs() < 1e-6
                && (got.cents - cents).abs() < 1e-4
                && got.bits == bits
                && (got.width - width).abs() < 1e-6,
            "{got:?}, not wet {wet}, {cents} cents, {bits} bits, width {width}"
        );
    };
    // log2(4)/3 = 2/3: 1.4 (0.12 + 0.6); −400 · 1.5 · 0.5; crush off; 1.5 · 0.04 / 0.08.
    check(v.effects(&x), 1.008, -300.0, 16, 0.75);
    rejects_with("another spread", "not wet", || {
        check(
            v.effects(&EffectInputs { spread: 2.0, ..x }),
            1.008,
            -300.0,
            16,
            0.75,
        )
    });
    // The limits: 1.4 · 1.02; 1200 · 1.5 up; 0.15.
    let far = EffectInputs {
        spread: 100.0,
        doppler: -9.0,
        entropy: 0.9,
        width: 0.0,
    };
    check(v.effects(&far), 1.428, 1800.0, 16, 0.15);
    // 15 − 24 · 0.38 = 5.88, and 15 − 24 · 0.78 under 3.
    v.crush.on = true;
    assert_eq!(v.effects(&x).bits, 6);
    assert_eq!(v.effects(&far).bits, 3);
    v.reverb.amount = 2.5;
    v.doppler.amount = 3.0;
    assert_eq!(v.effects(&far).wet, 1.6);
    assert_eq!(v.effects(&far).cents, 2400.0);
    for e in [&mut v.reverb, &mut v.doppler, &mut v.crush, &mut v.width] {
        e.on = false;
    }
    assert_eq!(v.effects(&x), Effects::default());

    // Read at the head, and for a chord over the run, where nothing expands.
    let (run, _, listening, _) = real();
    let v = Voicing::default();
    let of = |entropy: f64, t: Option<f64>| {
        v.effects(&sonify::effect_inputs(run, listening.pitch.t_c, entropy, t))
    };
    assert_eq!(told(&v, None).effects, of(listening.whole.entropy, None));
    assert_eq!(told(&v, None).effects.cents, 0.0);
    let entropy = listening.sound(Some(4.0)).entropy;
    assert_eq!(told(&v, Some(4.0)).effects, of(entropy, Some(4.0)));
    assert_ne!(told(&v, Some(4.0)).effects.cents, 0.0);

    // In the graph: an octave down, one ear as the other, the hall after the sound, and the crush on the events too.
    let sine = follow("sine", &[(440.0, 0.1)]);
    let heard = |effects: Effects| {
        let mut graph = Graph::settled(RATE, effects);
        graph.play(&Scene { effects, ..sine });
        left(&mut graph, 48_000);
        graph
    };
    let plain = Effects::default();
    let down = Effects {
        cents: -1200.0,
        ..plain
    };
    let hz = pitch(&left(&mut heard(down), 24_000));
    assert!((hz / 220.0 - 1.0).abs() < 0.01, "an octave down is {hz} Hz");
    let mut panned = sine;
    panned.lines.pan[0] = 0.9;
    let gap = |width: f32| {
        let effects = Effects { width, ..plain };
        let mut graph = Graph::settled(RATE, effects);
        graph.play(&Scene { effects, ..panned });
        let x = (0..24_000).map(|_| graph.frame());
        x.map(|[l, r]| (l - r).abs()).fold(0.0, f32::max)
    };
    assert!(
        gap(0.0) < 1e-6 && gap(1.0) > 0.05,
        "{} {}",
        gap(0.0),
        gap(1.0)
    );
    let tail = |wet: f32| {
        let effects = Effects { wet, ..plain };
        let mut graph = heard(effects);
        graph.play(&Scene {
            play: Play::Nothing,
            lines: Lines::NONE,
            effects,
            ..sine
        });
        left(&mut graph, 48_000);
        largest_step(&left(&mut graph, 4_800))
    };
    assert!(
        tail(0.0) < 1e-6 && tail(0.8) > 1e-5,
        "{} {}",
        tail(0.0),
        tail(0.8)
    );
    let ticked = |bits: u8| {
        let mut graph = Graph::settled(RATE, Effects { bits, ..plain });
        graph.fire(Shot::Syzygy(1), 0.8);
        left(&mut graph, 4_800)
    };
    assert_ne!(ticked(16), ticked(4), "the crush passes the events by");
}
