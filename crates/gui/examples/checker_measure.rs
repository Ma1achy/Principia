//! The checkerboard measured through the window's own path: the real side on the CPU march (marches kept), its canvas
//! on this machine's adapter, the app's start view, `Δ_sync = 1/8`, horizon 38, quads of `N = 64`. Measurements: they
//! report and never fail on a number.
//!
//! **`frames`: the win.** `E = 3` (High's four planes); the figure `--px P` pixels square (1024 the full figure). Each
//! arm, Off then Permanent, settles at landing 0 and plays one landing a frame for `--frames F` landings: the playhead
//! is put at the landing and moved on a hair every frame until the side presents it, so it advances on every frame, as
//! playback does. A landing's time splits into integration (from the playhead's arrival until the side holds every quad
//! there, less the side's own frame calls in between: the march on the workers) and presentation (the side's frame
//! call that presents the landing, taking in the quads and assembling the picture and its payload, and the figure drawn
//! and read back: upload, colour pass, place pass, readback). Reported: the p50 of each over the landings, and of
//! their sum, on over off. Criterion, written before the run: on ≤ 0.6× off for the frame.
//!
//! **`stale`: invisibility.** At each landing `k` of 8, 32, 128 and 256, Permanent: the side rests at
//! `k − 1` (the fill-in in), the playhead steps to `k` and the picture presented there is read (half its texels a
//! landing behind); then the side rests at `k` and the true frame is read. Refining off, the held pixels are half a
//! checkerboard of the picture's texels; its texel size and phase are the ones outside whose held half the same run in
//! the state map's stain (the chart position, which moves while an orbit lives) changes no pixel. Per
//! held pixel of the real stain (the outcome stain), the error is the mean over R, G, B of `|Δ|` in 8-bit codes between
//! the picture and the true frame. Arms: `E + 1 = 4`, `E + 1 = 8`, and `E = 0`. Reported per arm, over every `k`:
//! mean, p95, max, the share above one level, the histogram; beside them the held share, and the share of all pixels
//! whose true colour changes over the landing; the state map's own errors as an extra arm. Criterion, written before
//! the run: mean ≤ 2 levels.
//!
//! `cargo run --release -p gui --example checker_measure -- frames [--px P] [--frames F] [--workers W] [--refine] [--pan]`
//! `cargo run --release -p gui --example checker_measure -- stale [--px P] [--workers W]`

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::{Checkerboard, Horizon, Quality};
use engine::contract::stain::preset::{self, Section};
use engine::field::{Cpu, Field};
use engine::quadtree::march::Threaded;
use gui::explore::time::playhead_edit;
use gui::layout::Placement;
use gui::real::{start, RealCanvas};
use gui::side::{EngineSide, FigureView, PlannerControls, RealSide};

const N: usize = 64;
const HORIZON: f64 = 38.0;

fn arg(name: &str, default: u32) -> u32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The side, its figure and the figure's size.
struct Rig {
    side: RealSide,
    figure: Arc<dyn Canvas>,
    px: u32,
    planner: PlannerControls,
    /// Where `--pan`, the frames the camera has panned: the view sways a few hundredths of the plane, the side's motion
    /// on, so every frame of the play is in a gesture.
    pan: Option<u32>,
}

impl Rig {
    fn new(setting: Checkerboard, e: u32, px: u32, workers: usize, stain: Option<&str>) -> Self {
        let (sim, render) = start();
        let canvas = Arc::new(
            RealCanvas::open(&Field {
                size: [2, 2],
                outcomes: vec![Default::default(); 4],
            })
            .expect("a GPU adapter for the real canvas"),
        );
        let mut side = RealSide::with_canvas(sim, render, canvas)
            .following(Threaded::with_workers(Arc::new(Cpu), workers));
        side.set_quad_resolution(N);
        side.set_copies(e);
        let planner = PlannerControls {
            foveation: false,
            focus_weight: 1.0,
            stand_in: false,
            gpu: false,
            time: 0.0,
            motion: false,
            refine: std::env::args().any(|a| a == "--refine"),
            max_rel_depth: gui::windows::quality::tier_settings(gui::windows::quality::AUTO_TIER)
                .max_rel_depth,
            frame_budget_ms: None,
        };
        side.set_planner(planner);
        let view = FigureView {
            size: [px, px],
            placement: Placement {
                centre: [0.0, 0.0],
                half: [0.5, 0.5],
            },
            clip: [0, 0, px, px],
            background: [0, 0, 0],
        };
        side.figure_view(view);
        side.engine().set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(HORIZON))),
            no_history: false,
        });
        if let Some(id) = stain {
            let g = preset::graph(Section::Production, id).expect("the stain");
            side.engine().set_field(SetField {
                edit: Edit::Render(RenderField::StainGraph(g)),
                no_history: false,
            });
        }
        let quality = side.engine().snapshot().sim.quality.clone();
        side.engine().set_field(SetField {
            edit: Edit::Sim(SimField::Quality(Quality {
                checkerboard: setting,
                ..quality
            })),
            no_history: false,
        });
        let figure = side.figure(view.placement).expect("the figure");
        Self {
            side,
            figure,
            px,
            planner,
            pan: None,
        }
    }

    fn settled(&self) -> bool {
        !self.side.computing() && self.side.at_playhead()
    }

    /// One frame at `t`.
    fn frame(&mut self, t: f64) -> Duration {
        self.side.engine().set_field(playhead_edit(t));
        let span = match &mut self.pan {
            None => [0.0, 0.0, 1.0, 1.0],
            Some(f) => {
                *f += 1;
                self.side.set_planner(PlannerControls {
                    time: f64::from(*f) / 60.0,
                    motion: true,
                    ..self.planner
                });
                let shift = 0.02 * (f64::from(*f) / 50.0).sin();
                [shift, 0.0, 1.0 + shift, 1.0]
            }
        };
        let before = Instant::now();
        self.side.show_span(span);
        before.elapsed()
    }

    /// Frames at `t`, the playhead still, until the side has settled there.
    fn rest(&mut self, t: f64) {
        let end = Instant::now() + Duration::from_secs(3600);
        loop {
            self.frame(t);
            if self.settled() {
                // One more: a picture settled in play asks for its fill-in on the next still frame.
                self.frame(t);
                if self.settled() {
                    return;
                }
            }
            assert!(Instant::now() < end, "the side never settled at {t}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The figure drawn and read back, RGBA rows.
    fn draw(&self) -> Vec<u8> {
        let px = self.px;
        gui::share::read_figure(
            self.figure.as_ref(),
            gui::capture::FORMAT,
            gui::share::Frame {
                window: [px, px],
                clip: [0, 0, px, px],
            },
            1,
            [0, 0, 0, 255],
            &Default::default(),
        )
        .expect("the figure read back")
        .bytes
    }
}

/// One landing's times, in milliseconds.
#[derive(Clone, Copy, Debug)]
struct Landing {
    integration: f64,
    /// The side's frame call that presents the landing, and the figure drawn and read back.
    call: f64,
    draw: f64,
}

fn play(setting: Checkerboard, px: u32, frames: u32, workers: usize, pan: bool) -> Vec<Landing> {
    let mut rig = Rig::new(setting, 3, px, workers, None);
    rig.rest(0.0);
    rig.draw();
    // In a pan the view's own quads wait for the camera to stop, so the side never settles: a landing is done once its
    // picture is drawn whole.
    if pan {
        rig.pan = Some(0);
    }
    let done = |rig: &Rig, k: u32| match pan {
        false => rig.settled(),
        true => rig.side.drawn_landing() == Some(Some(k)) && rig.side.lag() == Some(0),
    };
    if let Some(r) = rig.side.refinement() {
        println!("{}: the view's quads {} a plane", setting.label(), r.quads);
    }
    let mut out = Vec::new();
    // What the source marched over the run: a kept march that begins again from 0 shows here, not in the times.
    let (mut from_zero, mut continued, mut landings, mut texels) = (0, 0, 0, 0);
    // The playhead goes on a landing once the side has presented the last whole: the pace of a source that bounds
    // the play. A frame is one schedule step the side asks: a half of a landing while checkering, a whole landing off.
    let started = Instant::now();
    let mut pictures = 0;
    for k in 1..=frames {
        let mut t = f64::from(k) / 8.0;
        let arrived = Instant::now();
        let first = rig.side.asks();
        let mut calls = Duration::ZERO;
        loop {
            let call = rig.frame(t);
            if let Some(m) = rig.side.marched() {
                from_zero += m.from_zero;
                continued += m.continued;
                landings += m.landings;
                texels += m.texels_marched;
            }
            if done(&rig, k) {
                let integration = arrived.elapsed() - calls - call;
                let drawn = Instant::now();
                rig.draw();
                let halves = (rig.side.asks() - first).max(1) as f64;
                pictures += halves as u64;
                out.push(Landing {
                    integration: ms(integration) / halves,
                    call: ms(calls + call) / halves,
                    draw: ms(drawn.elapsed()),
                });
                if k % 5 == 0 {
                    let l = out.last().expect("a landing");
                    eprintln!(
                        "{}: landing {k}: {halves} frames; a frame's wall time outside the side call {:.1} ms, side calls {:.1} ms, draw {:.1} ms",
                        setting.label(),
                        l.integration,
                        l.call,
                        l.draw
                    );
                }
                break;
            }
            calls += call;
            t += 1e-9;
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "{}: jobs from 0 {from_zero}, continued {continued}; landings marched {landings}; texels marched {texels}; \
         frames {pictures}; texels marched a frame {:.0}; landings a second {:.2}",
        setting.label(),
        texels as f64 / pictures.max(1) as f64,
        f64::from(frames) / seconds
    );
    out
}

fn report(name: &str, l: &[Landing]) -> (f64, f64, f64) {
    let i = p50(l.iter().map(|x| x.integration).collect());
    let c = p50(l.iter().map(|x| x.call).collect());
    let d = p50(l.iter().map(|x| x.draw).collect());
    let p = p50(l.iter().map(|x| x.call + x.draw).collect());
    let f = p50(l.iter().map(|x| x.integration + x.call + x.draw).collect());
    println!(
        "{name:>4}: waiting on the march p50 {i:9.2} ms · presentation p50 {p:8.2} ms (side call {c:8.2}, draw {d:8.2}) · frame p50 {f:9.2} ms"
    );
    (i, p, f)
}

fn frames() {
    let px = arg("--px", 256);
    let frames = arg("--frames", 300);
    let workers = arg("--workers", 4) as usize;
    let pan = std::env::args().any(|a| a == "--pan");
    // In a pan the on arm is Motion only: a gesture is when it acts.
    let on_setting = if pan {
        Checkerboard::MotionOnly
    } else {
        Checkerboard::Permanent
    };
    println!(
        "frames: figure {px}² px · N {N} · E 3 · {frames} landings · {workers} workers{}",
        if pan { " · panning" } else { "" }
    );
    // The arms interleaved, so a drift in the machine's load falls on both.
    for run in 1..=arg("--runs", 3) {
        println!("run {run}");
        let off = play(Checkerboard::Off, px, frames, workers, pan);
        let on = play(on_setting, px, frames, workers, pan);
        let (i0, p0, f0) = report("off", &off);
        let (i1, p1, f1) = report("on", &on);
        println!(
            "on / off: waiting on the march {:.3}× · presentation {:.3}× · frame {:.3}× (criterion ≤ 0.6×: {})",
            i1 / i0,
            p1 / p0,
            f1 / f0,
            if f1 <= 0.6 * f0 { "met" } else { "not met" }
        );
    }
}

/// At landing `k`: the picture presented on the step from `k − 1` to `k`, and the true frame at `k` and at `k − 1`.
fn step(rig: &mut Rig, k: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let before = f64::from(k - 1) / 8.0;
    rig.rest(before);
    let then = rig.draw();
    let mut t = f64::from(k) / 8.0;
    let end = Instant::now() + Duration::from_secs(3600);
    // The first picture presented at `k`: while checkering, its first half, the other a landing behind.
    loop {
        rig.frame(t);
        if rig.side.drawn_landing() == Some(Some(k)) {
            break;
        }
        assert!(Instant::now() < end, "the step to {k} never presented");
        t += 1e-9;
        std::thread::sleep(Duration::from_micros(200));
    }
    let stepped = rig.draw();
    rig.rest(t);
    (stepped, rig.draw(), then)
}

/// The mean over R, G, B of `|a − b|` at each pixel, in 8-bit codes.
fn errors(a: &[u8], b: &[u8]) -> Vec<f64> {
    a.chunks(4)
        .zip(b.chunks(4))
        .map(|(p, q)| (0..3).map(|c| f64::from(p[c].abs_diff(q[c]))).sum::<f64>() / 3.0)
        .collect()
}

/// The figure's pixels a checkered picture holds a landing behind: half a checkerboard of the picture's texels, each
/// `t × t` pixels, texel `(x, y)` held where `x + y + c` is odd. The texel's size and the phase `c` are read from the
/// moving stain's run: the pair under which no pixel it shows changed lies outside the held half (a fresh texel shows
/// the true frame's colour). The pair, and how many changed pixels lie outside its half.
fn held_mask(px: u32, moved: &[bool]) -> (Vec<bool>, (usize, usize, usize)) {
    let px = px as usize;
    let mask = |t: usize, c: usize| -> Vec<bool> {
        (0..px * px)
            .map(|i| (i % px / t + i / px / t + c) % 2 == 1)
            .collect()
    };
    let outside = |m: &[bool]| m.iter().zip(moved).filter(|(h, mv)| !**h && **mv).count();
    let (t, c, off) = [1usize, 2, 4, 8, 16]
        .into_iter()
        .filter(|t| px.is_multiple_of(*t))
        .flat_map(|t| [(t, 0), (t, 1)])
        .map(|(t, c)| (t, c, outside(&mask(t, c))))
        .min_by_key(|&(_, _, off)| off)
        .expect("a texel size");
    (mask(t, c), (t, c, off))
}

/// Mean, p95, max, the share above one level and the histogram of `errors`, one line.
fn summary(mut errors: Vec<f64>) -> (f64, String) {
    errors.sort_by(f64::total_cmp);
    let n = errors.len().max(1);
    let mean = errors.iter().sum::<f64>() / n as f64;
    let p95 = errors.get(n * 95 / 100).copied().unwrap_or(0.0);
    let max = errors.last().copied().unwrap_or(0.0);
    let above = errors.iter().filter(|&&x| x > 1.0).count() as f64 / n as f64;
    let mut histogram = [0usize; 8];
    for x in &errors {
        // The bins' upper edges; an error of exactly 0 has its own.
        let bin = if *x == 0.0 {
            0
        } else {
            1 + [1.0, 2.0, 4.0, 8.0, 16.0, 64.0]
                .iter()
                .position(|&edge| *x <= edge)
                .unwrap_or(6)
        };
        histogram[bin] += 1;
    }
    (
        mean,
        format!(
            "mean {mean:.3}, p95 {p95:.3}, max {max:.3}, above one level {above:.4}; histogram (0 | ≤1 | ≤2 | ≤4 | ≤8 | ≤16 | ≤64 | >64) {histogram:?}"
        ),
    )
}

fn stale() {
    let px = arg("--px", 256);
    let workers = arg("--workers", 4) as usize;
    let at: Vec<u32> = vec![8, 32, 128, 256];
    println!("stale: figure {px}² px · N {N} · landings {at:?} · {workers} workers · real stain: outcome; extra: the state map");
    for e in [3u32, 7, 0] {
        let mut real = Rig::new(Checkerboard::Permanent, e, px, workers, None);
        let mut moving = Rig::new(Checkerboard::Permanent, e, px, workers, Some("state_map"));
        let (mut real_err, mut moving_err) = (Vec::new(), Vec::new());
        let (mut held, mut changed, mut moved_all, mut pixels) = (0usize, 0usize, 0usize, 0usize);
        for &k in &at {
            let (shown, truth, then) = step(&mut real, k);
            let (m_shown, m_truth, m_then) = step(&mut moving, k);
            let moved: Vec<bool> = m_shown
                .chunks(4)
                .zip(m_truth.chunks(4))
                .map(|(a, b)| a != b)
                .collect();
            if let Ok(dir) = std::env::var("CHECKER_DUMP") {
                let pgm: Vec<u8> = moved.iter().map(|&m| if m { 255 } else { 0 }).collect();
                let mut file = format!("P5 {px} {px} 255\n").into_bytes();
                file.extend(pgm);
                std::fs::write(format!("{dir}/moved_{}_{k}.pgm", e + 1), file).expect("the dump");
            }
            let (mask, counts) = held_mask(px, &moved);
            let err = errors(&shown, &truth);
            let fresh_off = err
                .iter()
                .zip(&mask)
                .filter(|(e, m)| !**m && **e > 0.0)
                .count();
            println!(
                "  E+1 = {}: landing {k}: texel {} px, phase {}, state-map pixels changed outside the held half {} of {}; outcome pixels outside it that differ {fresh_off}",
                e + 1,
                counts.0,
                counts.1,
                counts.2,
                moved.iter().filter(|&&m| m).count()
            );
            held += mask.iter().filter(|&&m| m).count();
            pixels += mask.len();
            let differs = |a: &[u8], b: &[u8]| {
                a.chunks(4)
                    .zip(b.chunks(4))
                    .filter(|(p, q)| p[..3] != q[..3])
                    .count()
            };
            changed += differs(&truth, &then);
            moved_all += differs(&m_truth, &m_then);
            real_err.extend(err.iter().zip(&mask).filter(|(_, m)| **m).map(|(e, _)| *e));
            let m_err = errors(&m_shown, &m_truth);
            moving_err.extend(
                m_err
                    .iter()
                    .zip(&mask)
                    .filter(|(_, m)| **m)
                    .map(|(e, _)| *e),
            );
        }
        let (mean, line) = summary(real_err);
        println!(
            "E+1 = {}: held {:.3} of the pixels; true colour changes over the landing at {:.4} of all pixels (outcome), {:.4} (state map)",
            e + 1,
            held as f64 / pixels as f64,
            changed as f64 / pixels as f64,
            moved_all as f64 / pixels as f64,
        );
        println!(
            "  outcome (criterion mean ≤ 2: {}): {line}",
            if mean <= 2.0 { "met" } else { "not met" }
        );
        println!(
            "  state map (extra, no criterion): {}",
            summary(moving_err).1
        );
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("frames") => frames(),
        Some("stale") => stale(),
        _ => eprintln!("checker_measure frames | stale [--px P] [--frames F] [--workers W]"),
    }
}
