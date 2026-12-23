//! Listen's synthesis graph against the sounds of the demo it is transcribed from, and its place in the app: the one
//! source of samples for every platform.
//!
//! `fixtures/listen/demo.json` holds the levels and the spectra of 50 sounds that `scripts/listen_demo/render.mjs`
//! renders with the demo's own code in Chromium; `LISTEN_DEMO_RENDERS=<its out dir>` makes `listen_demo` write the
//! fixture anew.
//!
//! Pass criteria, fixed before the first run:
//! - **Demo** (`listen_demo`): each sound's root mean square, an ear at a time, is within 0.1 dB of the demo's, and each
//!   third of an octave from 22 Hz to 22 kHz that is within 40 dB of its loudest is within 1 dB.
//! - **Graph** (`listen_graph`): the callback's samples, in buffers of any size, are the graph's bit for bit; it
//!   answers while the frame loop holds the scene; each part of a recipe the demo's `makeVoice` reads changes the
//!   graph's sound by more than −60 dB when it is taken out.
//! - **Thread** (`listen_output_thread`): a `cpal` stream on ALSA's null device computes the samples on a thread that is
//!   not the one that opened it.
//! - **Room** (`listen_room`): the reverb's parts sum to the direct convolution to 10⁻⁵ of its largest value.

use std::sync::Arc;

use super::support::rejects_with;
use crate::listen::graph::dsp::{Fourier, Random, BLOCK};
use crate::listen::graph::recipes::{Instrument, Recipe, Wave};
use crate::listen::graph::room::{impulse, Room};
use crate::listen::graph::scene::{Effects, Lines, Play, Scene, Shared, Voicer};
use crate::listen::graph::shots::Shot;
use crate::listen::graph::Graph;

const RATE: f32 = 48_000.0;
const DT: f32 = BLOCK as f32 / RATE;
/// The frame the scenes through the whole chain begin at, as the demo's do.
const BEGIN: usize = 12_032;

type Frames = Vec<[f32; 2]>;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn instrument(id: &str) -> Instrument {
    Instrument::named(id).unwrap_or_else(|| panic!("no instrument {id}"))
}

fn lines(of: &[(f32, f32, f32)]) -> Lines {
    let mut lines = Lines::NONE;
    for (hz, level, pan) in of {
        lines.push(*hz, *level, *pan);
    }
    lines
}

fn take(graph: &mut Graph, until: usize, out: &mut Frames) {
    while out.len() < until {
        out.push(graph.frame());
    }
}

// --- listen_demo ------------------------------------------------------------------------------------------------

/// The frames of a voice that are measured, the first second of the demo's two.
const VOICE: usize = 48_000;

/// A voice alone.
fn voice(graph: &mut Graph, recipe: &'static Recipe) -> Frames {
    graph.rewind();
    let mut voice = graph.voice(recipe);
    voice.begin(220.0, DT);
    if voice.struck() {
        voice.strike(0.2, DT);
    } else {
        voice.set_level(0.2, 0.01, DT);
    }
    let mut out = Vec::new();
    while out.len() < VOICE {
        let [l, r] = graph.alone(&mut voice);
        out.extend(l.iter().zip(&r).map(|(l, r)| [*l, *r]));
    }
    out
}

/// The demo's chord of two lines in the left ear and one in the right, as the analysis would weigh it.
fn chord(serial: u32, loud: f32, left: &[(f32, f32)], right: &[(f32, f32)]) -> Scene {
    let mut of = Vec::new();
    for (set, pan) in [(left, -0.9), (right, 0.9)] {
        let sum: f32 = set.iter().map(|x| x.1).sum();
        of.extend(set.iter().map(|(hz, a)| (*hz, 0.22 * a / sum * 1.3, pan)));
    }
    Scene {
        play: Play::Chord { serial, loud },
        lines: lines(&of),
        fade: 0.14,
        volume: 1.0,
        ..Scene::default()
    }
}

/// Every scenario of `render.mjs`, by its name.
fn sounds() -> Vec<(String, Frames)> {
    let mut graph = Graph::new(RATE);
    let mut out: Vec<(String, Frames)> = Instrument::all()
        .map(|i| {
            let recipe = i.recipe();
            (format!("voice_{}", recipe.id), voice(&mut graph, recipe))
        })
        .collect();

    let first = |effects: Effects| Scene {
        effects,
        ..chord(1, 0.8, &[(220.0, 1.0), (330.0, 0.5)], &[(440.0, 0.7)])
    };
    let effects = Effects {
        wet: 0.4,
        width: 1.5,
        ..Effects::default()
    };
    let (mut graph, mut x) = (Graph::settled(RATE, effects), Vec::new());
    let organ = |scene: Scene| Scene {
        instrument: instrument("organ"),
        effects,
        ..scene
    };
    take(&mut graph, BEGIN, &mut x);
    graph.play(&organ(first(effects)));
    take(&mut graph, 60_032, &mut x);
    graph.play(&organ(chord(2, 0.5, &[(262.0, 1.0)], &[(392.0, 1.0)])));
    take(&mut graph, 144_000, &mut x);
    out.push(("chord".into(), x));

    let (mut graph, mut x) = (Graph::settled(RATE, Effects::default()), Vec::new());
    for i in 0..45 {
        // A scheduled change waits for the browser's next 128 frames.
        let at = ((BEGIN - 32 + i * 2_880) as f64 / 128.0).ceil() as usize * 128;
        take(&mut graph, at, &mut x);
        let drifting = 220.0 * libm::exp2f(i as f32 / 45.0);
        let other = if i < 22 { 500.0 } else { 900.0 };
        let each = 0.22 / 1.5 * 0.8;
        graph.play(&Scene {
            instrument: instrument("strings"),
            play: Play::Follow,
            lines: lines(&[(drifting, each, -0.45), (other, 0.5 * each, 0.63)]),
            fade: 0.12,
            volume: 1.0,
            effects: Effects::default(),
        });
    }
    take(&mut graph, 144_000, &mut x);
    out.push(("track".into(), x));

    let crush = Effects {
        bits: 4,
        ..Effects::default()
    };
    let (mut graph, mut x) = (Graph::settled(RATE, crush), Vec::new());
    take(&mut graph, BEGIN, &mut x);
    graph.play(&Scene {
        fade: 0.03,
        ..first(crush)
    });
    take(&mut graph, 48_000, &mut x);
    out.push(("crush".into(), x));

    let mut graph = Graph::new(RATE);
    for (name, shot) in [
        ("close", Shot::Close([0, 1], 0.6)),
        ("tom", Shot::Collision(Some([0, 1]))),
        ("snare", Shot::Collision(Some([0, 2]))),
        ("rim", Shot::Collision(Some([1, 2]))),
        ("crash", Shot::Collision(None)),
        ("escape", Shot::Escape(Some(2))),
        ("ejection", Shot::Escape(None)),
        ("tick", Shot::Syzygy(0)),
    ] {
        graph.shots = crate::listen::graph::shots::Shots::new(Random::seeded(0x2545_f491));
        let mut x = vec![[0.0; 2]; BEGIN];
        graph.fire(shot, 0.8);
        take(&mut graph, 96_000, &mut x);
        out.push((format!("event_{name}"), x));
    }
    out
}

/// A sound's level in an ear, in dB, and its power in each third of an octave.
#[derive(Clone, Debug)]
struct Measured {
    rms: f64,
    bands: Vec<f64>,
}

const BANDS: usize = 30;
const SEGMENT: usize = 8192;

/// Averages the spectra of half-overlapped Hann windows. Don't transform the whole sound at once: its ends are cut, and
/// what that leaks at the loud pitches hides the quiet bands.
fn measure(fourier: &Fourier, x: &[f32]) -> Measured {
    let mut bands = vec![0.0f64; BANDS];
    let hann: Vec<f32> = (0..SEGMENT)
        .map(|i| {
            let u = i as f64 / SEGMENT as f64;
            (0.5 - 0.5 * libm::cos(2.0 * core::f64::consts::PI * u)) as f32
        })
        .collect();
    let mut from = 0;
    while from + SEGMENT <= x.len() {
        let mut re: Vec<f32> = hann.iter().zip(&x[from..]).map(|(h, x)| h * x).collect();
        let mut im = vec![0.0; SEGMENT];
        fourier.run(&mut re, &mut im);
        for k in 1..SEGMENT / 2 {
            let hz = k as f64 * f64::from(RATE) / SEGMENT as f64;
            let band = libm::floor(libm::log2(hz / 22.0) * 3.0);
            if (0.0..BANDS as f64).contains(&band) {
                bands[band as usize] += f64::from(re[k] * re[k] + im[k] * im[k]);
            }
        }
        from += SEGMENT / 2;
    }
    let decibels = |power: f64| 10.0 * libm::log10(power.max(1e-20));
    let power: f64 = x.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
    Measured {
        rms: decibels(power / x.len() as f64),
        bands: bands.into_iter().map(decibels).collect(),
    }
}

fn both(fourier: &Fourier, x: &Frames) -> [Measured; 2] {
    let ear = |k: usize| measure(fourier, &x.iter().map(|x| x[k]).collect::<Vec<f32>>());
    let left = ear(0);
    // A voice alone is the same in both.
    let right = if x.iter().all(|[l, r]| l == r) {
        left.clone()
    } else {
        ear(1)
    };
    [left, right]
}

/// How far `mine` is from the demo's: the level's difference, and the largest of a band that counts and where.
fn apart(mine: &Measured, demo: &Measured) -> (f64, f64, f64) {
    let loudest = demo.bands.iter().copied().fold(f64::MIN, f64::max);
    let mut worst = (0.0f64, 0.0f64);
    for (i, (a, b)) in mine.bands.iter().zip(&demo.bands).enumerate() {
        if a.max(*b) > loudest - 40.0 && (a - b).abs() > worst.0.abs() {
            worst = (a - b, 22.0 * libm::exp2(i as f64 / 3.0));
        }
    }
    (mine.rms - demo.rms, worst.0, worst.1)
}

fn check_sound(name: &str, mine: &[Measured; 2], demo: &[Measured; 2]) {
    for (ear, (mine, demo)) in ["left", "right"].iter().zip(mine.iter().zip(demo)) {
        let (level, band, hz) = apart(mine, demo);
        println!(
            "{name:16} {ear:5} {:7.2} dB, off by {level:+.3} dB; the worst band by {band:+.2} dB at {hz:.0} Hz",
            demo.rms
        );
        assert!(level.abs() < 0.1, "{name}'s level is off by {level} dB");
        assert!(
            band.abs() < 1.0,
            "{name}'s spectrum is off by {band} dB at {hz} Hz"
        );
    }
}

/// The demo's measurements, by name.
fn fixture() -> Vec<(String, [Measured; 2])> {
    let path = root().join("fixtures/listen/demo.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json.as_object()
        .unwrap()
        .iter()
        .map(|(name, ears)| {
            let ear = |k: usize| {
                let numbers = ears[k].as_array().unwrap().iter();
                let mut numbers = numbers.map(|x| x.as_f64().unwrap());
                Measured {
                    rms: numbers.next().unwrap(),
                    bands: numbers.collect(),
                }
            };
            (name.clone(), [ear(0), ear(1)])
        })
        .collect()
}

/// Writes the fixture from the renders in `dir`: a line a sound, each ear its level and then its bands.
fn write_fixture(fourier: &Fourier, dir: &str, names: &[&str]) {
    let mut rows = Vec::new();
    for name in names {
        let bytes = std::fs::read(format!("{dir}/{name}.f32")).unwrap();
        let samples: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        let mut frames: Frames = samples.chunks_exact(2).map(|x| [x[0], x[1]]).collect();
        if name.starts_with("voice_") {
            frames.truncate(VOICE);
        }
        let ears = both(fourier, &frames).map(|m| {
            let all = std::iter::once(m.rms).chain(m.bands);
            let all: Vec<String> = all.map(|x| format!("{x:.3}")).collect();
            format!("[{}]", all.join(", "))
        });
        rows.push(format!("  \"{name}\": [{}, {}]", ears[0], ears[1]));
    }
    let path = root().join("fixtures/listen/demo.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("{{\n{}\n}}\n", rows.join(",\n"))).unwrap();
}

#[test]
fn listen_demo() {
    let fourier = Fourier::new(SEGMENT);
    let sounds = sounds();
    if let Ok(dir) = std::env::var("LISTEN_DEMO_RENDERS") {
        let names: Vec<&str> = sounds.iter().map(|s| s.0.as_str()).collect();
        write_fixture(&fourier, &dir, &names);
    }
    let demo = fixture();
    assert_eq!((demo.len(), sounds.len()), (50, 50));
    let of = |name: &str| &demo.iter().find(|d| d.0 == name).unwrap().1;
    let mine: Vec<(&str, [Measured; 2])> = sounds
        .iter()
        .map(|(name, x)| (name.as_str(), both(&fourier, x)))
        .collect();
    for (name, measured) in &mine {
        check_sound(name, measured, of(name));
    }
    rejects_with("another instrument's sound", "off by", || {
        let saw = mine.iter().find(|m| m.0 == "voice_saw").unwrap();
        check_sound("voice_harp", &saw.1, of("voice_harp"))
    });
    rejects_with("a filter a third too high", "spectrum is off", || {
        let brass = instrument("brass").recipe();
        let bright: &'static Recipe = Box::leak(Box::new(Recipe {
            lp: brass.lp.map(|x| x * 4.0 / 3.0),
            ..*brass
        }));
        let x = both(&fourier, &voice(&mut Graph::new(RATE), bright));
        check_sound("voice_brass", &x, of("voice_brass"))
    });
}

// --- listen_graph -----------------------------------------------------------------------------------------------

/// The scene both the callback and the offline render sound: a chord through every effect, and an event.
fn scene() -> Scene {
    Scene {
        instrument: instrument("choir"),
        effects: Effects {
            wet: 0.5,
            cents: 40.0,
            bits: 8,
            width: 1.4,
        },
        ..chord(1, 0.8, &[(220.0, 1.0)], &[(330.0, 1.0)])
    }
}

/// The callback's samples, in `buffers` of frames over and over, against the graph's own.
fn check_callback(buffers: &[usize], told_twice: bool) {
    let shot = [(Shot::Close([0, 1], 0.5), 0.8)];
    let shared = Arc::new(Shared::default());
    let mut voicer = Voicer::new(RATE, shared.clone());
    shared.tell(&scene(), false, shot);
    let mut heard = Vec::new();
    for n in buffers.iter().cycle().take(40) {
        let mut out = vec![0.0; 2 * n];
        voicer.fill(&mut out, 2);
        heard.extend(out);
        if told_twice && heard.len() < 2 * n + 1 {
            shared.tell(&scene(), false, shot);
        }
    }
    let mut graph = Graph::new(RATE);
    graph.fire(shot[0].0, shot[0].1);
    graph.play(&scene());
    let offline: Vec<f32> = (0..heard.len() / 2).flat_map(|_| graph.frame()).collect();
    assert!(offline.iter().any(|x| x.abs() > 0.01));
    let same = heard
        .iter()
        .zip(&offline)
        .all(|(a, b)| a.to_bits() == b.to_bits());
    assert!(same, "the callback's samples are not the graph's");
}

/// What a part of a recipe taken out changes: an instrument that has it, and the same without.
type Without = (&'static str, &'static str, fn(&mut Recipe));

/// Every field of a recipe the demo reads, by its name there.
const PARTS: [Without; 26] = [
    ("a", "warm", |r| r.a = Wave::Sine),
    ("b", "sub", |r| r.b = None),
    ("mix", "pad", |r| r.mix = 0.0),
    ("ratio", "sub", |r| r.ratio = 1.0),
    ("det", "pad", |r| r.det = 0.0),
    ("fm", "epiano", |r| r.fm = Some(0.0)),
    ("fmenv", "fmbass", |r| r.fmenv = None),
    ("lp", "brass", |r| r.lp = None),
    ("q", "acid", |r| r.q = 0.7),
    ("formant", "choir", |r| r.formant = &[]),
    ("fenv", "anabass", |r| r.fenv = None),
    ("fsweep", "tanpura", |r| r.fsweep = None),
    ("vib", "organ", |r| r.vib = None),
    ("bvib", "pwm", |r| r.bvib = None),
    ("trem", "vibes", |r| r.trem = None),
    ("unison", "supersaw", |r| r.unison = &[]),
    ("umix", "supersaw", |r| r.umix = 0.5),
    ("breath", "flute", |r| r.breath = None),
    ("breathQ", "whistle", |r| r.breath_q = 6.0),
    ("oscOff", "wind", |r| r.osc_off = false),
    ("att", "pad", |r| r.att = 0.0),
    ("glide", "theremin", |r| r.glide = 0.0),
    ("oct", "cello", |r| r.oct = 0),
    ("lvl", "saw", |r| r.lvl = 1.0),
    ("strike", "marimba", |r| r.strike = None),
    ("sus", "marimba", |r| r.sus = 0.25),
];

/// 0.4 s of a voice that glides and has a beat.
fn phrase(graph: &mut Graph, recipe: &'static Recipe) -> Vec<f32> {
    graph.rewind();
    let mut voice = graph.voice(recipe);
    voice.begin(220.0, DT);
    voice.strike(0.2, DT);
    let mut out = Vec::new();
    for i in 0..1200 {
        if i == 400 {
            voice.glide(233.0, 0.035, DT);
        }
        if i == 800 {
            voice.beat(DT);
        }
        out.extend(graph.alone(&mut voice)[0]);
    }
    out
}

fn check_part(graph: &mut Graph, name: &str, id: &str, without: fn(&mut Recipe)) {
    let recipe = instrument(id).recipe();
    let mut other = *recipe;
    without(&mut other);
    let a = phrase(graph, recipe);
    let b = phrase(graph, Box::leak(Box::new(other)));
    let power = |x: &mut dyn Iterator<Item = f32>| x.map(|x| f64::from(x).powi(2)).sum::<f64>();
    let gone = power(&mut a.iter().zip(&b).map(|(a, b)| a - b));
    let heard = power(&mut a.iter().copied());
    assert!(gone > 1e-6 * heard, "the graph has no node for {name}");
}

/// The fields `makeVoice` and the rest of the demo's audio read of an instrument `I`.
fn fields(html: &str) -> std::collections::BTreeSet<&str> {
    let from = html.find("function makeVoice").unwrap();
    let to = html.find("// loudness: follows").unwrap();
    let voice = &html[from..to];
    voice
        .match_indices("I.")
        .filter(|(i, _)| !voice[..*i].ends_with(|c: char| c.is_ascii_alphanumeric()))
        .map(|(i, _)| {
            let word = &voice[i + 2..];
            let end = word.find(|c: char| !c.is_ascii_alphanumeric()).unwrap();
            &word[..end]
        })
        .collect()
}

/// The source files of the app under `dir`, its tests aside.
fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path.ends_with("tests") {
                sources(&path, out);
            }
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            out.push((path.display().to_string(), text));
        }
    }
}

/// One output stream, filled by the graph's voicer, and no sound made anywhere else.
fn check_one_synthesis(sources: &[(String, String)]) {
    let with = |what: &str| -> Vec<&str> {
        let has = sources.iter().filter(|s| s.1.contains(what));
        has.map(|s| s.0.as_str()).collect()
    };
    for other in [
        "createOscillator",
        "AudioWorklet",
        "createBufferSource",
        "createScriptProcessor",
    ] {
        let found = with(other);
        assert!(found.is_empty(), "another synthesis in {found:?}: {other}");
    }
    let streams: usize = sources
        .iter()
        .map(|s| s.1.matches("build_output_stream").count())
        .sum();
    assert_eq!(streams, 1, "another output stream");
    assert_eq!(
        with("build_output_stream"),
        with("voicer.fill(data, channels)")
    );
}

#[test]
fn listen_graph() {
    check_callback(&[512], false);
    check_callback(&[441, 1, 128, 1024, 17], false);
    rejects_with("an event sounded again", "are not the graph's", || {
        check_callback(&[512], true)
    });

    // The audio's thread never waits for the frame loop's.
    let shared = Arc::new(Shared::default());
    let mut voicer = Voicer::new(RATE, shared.clone());
    shared.tell(&scene(), false, []);
    shared.holding(|| {
        let (done, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            voicer.fill(&mut [0.0; 256], 2);
            let _ = done.send(());
        });
        let answered = answer.recv_timeout(std::time::Duration::from_secs(20));
        assert!(answered.is_ok(), "the callback waits for the frame loop");
    });

    let mut graph = Graph::new(8_000.0);
    for (name, id, without) in PARTS {
        check_part(&mut graph, name, id, without);
    }
    // A note event's own flag: only a beat or a moved line reads it.
    check_part(&mut graph, "retrig", "anabass", |r| r.retrig = false);
    rejects_with(
        "a part the graph would leave out",
        "has no node for",
        || check_part(&mut Graph::new(8_000.0), "nothing", "sine", |_| {}),
    );
    let html =
        std::fs::read_to_string(root().join("docs/gui/reference/trace/trace_sound.html")).unwrap();
    let known = |field: &str| field == "retrig" || PARTS.iter().any(|p| p.0 == field);
    let read = fields(&html);
    assert!(read.len() > 20, "{read:?}");
    let missing: Vec<_> = read.iter().filter(|f| !known(f)).collect();
    assert!(missing.is_empty(), "no part for the demo's {missing:?}");

    let mut app = Vec::new();
    sources(&root().join("crates/gui/src"), &mut app);
    // The page's own scripts, not the runners beside them, whose dependencies are installed there.
    let page = std::fs::read_dir(root().join("web/skeleton")).unwrap();
    let mut scripts = 0;
    for path in page.map(|e| e.unwrap().path()).filter(|p| p.is_file()) {
        app.push((
            path.display().to_string(),
            std::fs::read_to_string(&path).unwrap(),
        ));
        scripts += 1;
    }
    assert!(app.len() > 50 && scripts > 5);
    check_one_synthesis(&app);
    rejects_with(
        "a second synthesis for the browser",
        "another synthesis",
        || {
            let mut two = app.clone();
            two.push(("page.js".into(), "ctx.createOscillator()".into()));
            check_one_synthesis(&two);
        },
    );
}

// --- listen_not_finite and listen_device_range -------------------------------------------------------------------

fn loud(volume: f32) -> Scene {
    let mut lines = Lines::NONE;
    for i in 0..32 {
        lines.push(110.0 * libm::powf(2.0, i as f32 / 8.0), 0.03, 0.0);
    }
    Scene {
        instrument: Instrument::named("supersaw").unwrap(),
        play: Play::Follow,
        lines,
        fade: 0.1,
        volume,
        effects: Effects {
            wet: 1.6,
            cents: 0.0,
            bits: 16,
            width: 2.0,
        },
    }
}

/// The last tenth of the second after `scene` is told and then a good one, `tell` telling it.
fn after(scene: &Scene, tell: impl Fn(&Arc<Shared>, &mut Voicer, &Scene)) -> Vec<f32> {
    let shared = Arc::new(Shared::default());
    let mut voicer = Voicer::new(RATE, shared.clone());
    let mut out = vec![0.0; 9_600];
    tell(&shared, &mut voicer, scene);
    voicer.fill(&mut out, 2);
    shared.tell(&loud(0.6), false, []);
    for _ in 0..9 {
        voicer.fill(&mut out, 2);
    }
    out
}

fn check_sounds(out: &[f32]) {
    assert!(out.iter().all(|x| x.is_finite()), "the sound is lost");
    assert!(out.iter().any(|x| x.abs() > 0.01), "nothing sounds");
}

/// Criterion, fixed before the run: a scene with NaN or infinity in any one number leaves the sound after it finite and
/// above 0.01.
#[test]
fn listen_not_finite() {
    let spoil: [fn(&mut Scene, f32); 9] = [
        |s, x| s.lines.hz[3] = x,
        |s, x| s.lines.level[3] = x,
        |s, x| s.lines.pan[3] = x,
        |s, x| s.fade = x,
        |s, x| s.volume = x,
        |s, x| s.effects.wet = x,
        |s, x| s.effects.cents = x,
        |s, x| s.effects.width = x,
        |s, x| s.play = Play::Chord { serial: 1, loud: x },
    ];
    let told = |shared: &Arc<Shared>, _: &mut Voicer, scene: &Scene| {
        shared.tell(scene, false, [(Shot::Close([0, 1], f32::NAN), 0.8)]);
        shared.tell(scene, false, [(Shot::Escape(None), f32::NAN)]);
    };
    for x in [f32::NAN, f32::INFINITY] {
        for spoil in spoil {
            let mut scene = loud(0.6);
            spoil(&mut scene, x);
            check_sounds(&after(&scene, told));
        }
    }
    rejects_with("a scene let past", "the sound is lost", || {
        let mut scene = loud(0.6);
        scene.volume = f32::NAN;
        check_sounds(&after(&scene, |_, voicer, scene| voicer.graph.play(scene)));
    });
}

/// Criterion, fixed before the run: with 40 events at once at 150 % over 32 lines in the widest, wettest hall, the
/// graph's own peak passes 1, and no sample given to the device does.
#[test]
fn listen_device_range() {
    let graph = || {
        let mut graph = Graph::settled(RATE, loud(1.0).effects);
        graph.play(&loud(1.0));
        for _ in 0..4_800 {
            graph.frame();
        }
        for _ in 0..40 {
            graph.fire(Shot::Collision(None), 1.5);
        }
        graph
    };
    let peak = |x: &[f32]| x.iter().fold(0.0, |most: f32, x| most.max(x.abs()));
    let check = |peak: f32| assert!(peak <= 1.0, "a sample of {peak} for the device");
    let mut out = vec![0.0; 48_000];
    graph().fill(&mut out, 2);
    check(peak(&out));
    let mut whole = graph();
    let own: Vec<f32> = (0..24_000).flat_map(|_| whole.frame()).collect();
    println!("the graph's own peak {}", peak(&own));
    rejects_with("the graph's own samples", "for the device", || {
        check(peak(&own))
    });
}

// --- listen_output_thread ---------------------------------------------------------------------------------------

/// The app's own output on ALSA's null device, which every Linux machine has: elsewhere there may be no device to open.
///
/// Run by hand: `PRIN_TEST_AUDIO_DEVICE=1 cargo test -p gui --lib listen_output_thread -- --ignored`.
#[cfg(all(target_os = "linux", feature = "audio"))]
#[test]
#[ignore = "opens an audio device"]
fn listen_output_thread() {
    use cpal::traits::{DeviceTrait, HostTrait};
    let elsewhere = |shared: &Shared| {
        let begun = std::time::Instant::now();
        loop {
            let on = *shared.heard_on.lock().unwrap();
            if let Some(on) = on {
                let here = std::thread::current().id();
                assert!(on != here, "the frame loop's thread computes the audio");
                return;
            }
            assert!(begun.elapsed().as_secs() < 20, "the output never called");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let null = cpal::default_host()
        .output_devices()
        .unwrap()
        .find(|d| d.id().is_ok_and(|id| id.to_string() == "alsa:null"))
        .expect("ALSA's null device");
    let shared = Arc::new(Shared::default());
    shared.tell(&scene(), false, []);
    let output = crate::listen::output::Output::on(&null, shared.clone()).unwrap();
    elsewhere(&shared);
    drop(output);
    rejects_with("audio computed here", "the frame loop's thread", || {
        let shared = Arc::new(Shared::default());
        Voicer::new(RATE, shared.clone()).fill(&mut [0.0; 64], 2);
        elsewhere(&shared);
    });
}

// --- listen_room ------------------------------------------------------------------------------------------------

/// Noise of a second and a silence through the whole impulse at 4 kHz, by the room `late` samples late, against the sum.
fn check_room(late: usize) {
    let rate = 4000.0;
    let impulse = impulse(rate, &mut Random::seeded(3));
    let mut random = Random::seeded(7);
    let input: Vec<f32> = (0..20_000)
        .map(|i| if i < 4000 { random.noise() as f32 } else { 0.0 })
        .collect();
    let mut room = Room::new(rate, &mut Random::seeded(3));
    let mut out = Vec::new();
    for x in input.chunks(BLOCK) {
        let mut block = [0.0; BLOCK];
        block[..x.len()].copy_from_slice(x);
        out.extend(room.run(&[block, block], true)[1]);
    }
    let (mut most, mut off) = (0.0f64, 0.0f64);
    for i in (0..input.len()).step_by(97) {
        let want: f64 = (0..=i.min(impulse[1].len() - 1))
            .map(|k| f64::from(impulse[1][k]) * f64::from(input[i - k]))
            .sum();
        most = most.max(want.abs());
        off = off.max((f64::from(out[i.saturating_sub(late)]) - want).abs());
    }
    let off = off / most;
    println!("the room is off by {off:.1e} of its largest value");
    assert!(off < 1e-5, "the room is not the convolution: {off:e}");
}

#[test]
fn listen_room() {
    check_room(0);
    rejects_with("a room a sample late", "is not the convolution", || {
        check_room(1)
    });
}
