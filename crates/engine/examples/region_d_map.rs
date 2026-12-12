//! Lifetime maps of region D: the free-fall (exact rest, equal masses) third-body plane, each pixel's time to escape.
//!
//! `region_d_map NAME XMIN XMAX YMIN YMAX W H HORIZON OUTDIR RULE [RCOLL [f32|f64]]` renders the window `[XMIN, XMAX] x [YMIN, YMAX]` in the
//! book's coordinates (twice the plane's `(xi, eta)`, so the lens `(|xi| + 1/2)^2 + eta^2 <= 1` spans x in [-1, 1],
//! y in [-1.73, 1.73]) at `W x H` pixels, and writes `NAME.png` and `NAME.raw` into `OUTDIR`.
//!
//! Each pixel is decoded through `kernel::chart::third_body::ThirdBody` and marched as the CPU field marches
//! (`engine::field::record::sample`: Heggie x RK4 at f32 under the wrapper's cadence) on the engine's worker pool, with
//! the escape rule's stop option on: the first escape label ends the march, so the lifetime is the time of the escape
//! decision, read from the march's end time. `HORIZON` is in initial crossing times (`crossing_unit`), so each pixel runs
//! to its own canonical time. A march that reaches the horizon is bound at the horizon, lifetime = horizon.
//! Collisions and failures keep their own classes. `RULE` is `anosova` (Lehto et al. 2008, section 2: the
//! escaper's distance from the binary over the binary's `a` is at least 100 with its orbit hyperbolic and receding, or
//! at least 2000), or one of the kernel's rules `fewbody`, `closure`, `energy`, `distance`, `chazy`. `RCOLL` is the collision
//! radius (default the production 1e-3; 0 turns collisions off).
//!
//! `.raw`: `w`, `h` as u32 little-endian, then per pixel row by row from the bottom left: a class byte (0 outside the
//! lens, 1 escape, 2 bound at the horizon, 3 collision, 4 failure or undetermined), the lifetime as f64, the least
//! pair separation met as f32 and `unit` (crossing times per canonical time) as f32, a byte for why a failure failed (1 non-finite state, 2 step
//! budget spent, 3 failure latch, 4 not marched, 5 other) and all
//! little-endian (18 bytes a pixel).
//!
//! Colour: `NAME.png` is the book's scale (`BOOK_BANDS`, lifetime in initial crossing times, red under 1 to the darkest
//! over 13), `NAME_inverted.png` the same bands reversed (dark blue shortest; inferred from the match with the book, not
//! read from it) and `NAME_ramp.png` the ramp: escape lifetimes, in crossing times, run from blue #2f5a9a at `T_LO` to pale yellow #f3e3a0 at the horizon on log time; bound at
//! the horizon is the yellow end; collision and failure are grey; outside the lens is the background.

use std::io::Write;
use std::time::Instant;

use kernel::detect::collision::CollisionRadius;
use kernel::detect::escape::{is_mark, Verdict};
use kernel::detect::escape_rule::{
    Chazy, Closure, DistanceFloor, EnergyFloor, EscapeRule, Fewbody,
};
use kernel::detect::t0::t0;
use kernel::driver::cadence::WrapperCadence;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::State;
use kernel::payload::STATE_RUNNING;
use kernel::regularisation::az::{End, ExplicitTest};
use kernel::regularisation::heggie::{march, HgParams};

use engine::chart_authoring::region_d::{in_lens, RegionD, Velocities};
use engine::field::heggie_params;
use engine::first_slice::{narrow, uniforms};
use kernel::chart::third_body::ThirdBody;
use kernel::chart::Chart;
use kernel::decode::{Degenerate, Ic};
use kernel::detect::escape::EscapeReal;
use kernel::driver::wrapper::WrapperReal;
use kernel::generated::links::Defaults;
use kernel::regularisation::sync::boundary_at_or_before;

/// The book's axes are this many times the plane's `(xi, eta)`.
const BOOK_SCALE: f64 = 2.0;
/// The lifetime at the blue end of the ramp.
const T_LO: f64 = 1.0;
const BLUE: [f64; 3] = [47.0, 90.0, 154.0];
const YELLOW: [f64; 3] = [243.0, 227.0, 160.0];
const GREY: [u8; 3] = [120, 120, 120];
const BACKGROUND: [u8; 3] = [255, 255, 255];

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Outside = 0,
    Escape = 1,
    Bound = 2,
    Collision = 3,
    Failure = 4,
}

fn colour(class: Class, t: f64, horizon: f64) -> [u8; 3] {
    match class {
        Class::Outside => BACKGROUND,
        Class::Collision | Class::Failure => GREY,
        Class::Bound => YELLOW.map(|x| x as u8),
        Class::Escape => {
            let s = ((t.max(T_LO) / T_LO).ln() / (horizon / T_LO).ln()).clamp(0.0, 1.0);
            std::array::from_fn(|i| (BLUE[i] + s * (YELLOW[i] - BLUE[i])).round() as u8)
        }
    }
}

/// The book's lifetime scale, in initial crossing times: upper edge of each band and its colour. Only "red under 1,
/// orange under 2, darkest over 13" is known of the book's legend. The plan is unclear here; chose the edges 1, 2, 4, 7,
/// 13 and the colours between because the other breakpoints are not recorded.
const BOOK_BANDS: [(f64, [u8; 3]); 5] = [
    (1.0, [192, 57, 43]),
    (2.0, [230, 126, 34]),
    (4.0, [241, 196, 15]),
    (7.0, [106, 168, 79]),
    (13.0, [93, 173, 226]),
];
const BOOK_LONGEST: [u8; 3] = [31, 58, 147];

/// The book's scale: lifetime `t` in crossing times; bound at the horizon is the darkest band.
fn colour_book(class: Class, t: f64) -> [u8; 3] {
    match class {
        Class::Outside => BACKGROUND,
        Class::Collision | Class::Failure => GREY,
        Class::Bound => BOOK_LONGEST,
        Class::Escape => BOOK_BANDS
            .iter()
            .find(|(edge, _)| t < *edge)
            .map_or(BOOK_LONGEST, |(_, c)| *c),
    }
}

/// The inverted legend: the book's bands in reverse, dark blue for the shortest lifetimes and the speckle colours (red
/// last) for the longest. Inferred from how the book's dark wedges match our shortest lifetimes, not read from the book.
fn colour_inverted(class: Class, t: f64) -> [u8; 3] {
    // Band `k` (edges 1, 2, 4, 7, 13, then beyond) takes the colour of band `5 - k` of the book scale.
    let scale: Vec<[u8; 3]> = BOOK_BANDS
        .iter()
        .map(|(_, c)| *c)
        .chain([BOOK_LONGEST])
        .collect();
    let band = BOOK_BANDS
        .iter()
        .position(|(edge, _)| t < *edge)
        .unwrap_or(5);
    match class {
        Class::Outside => BACKGROUND,
        Class::Collision | Class::Failure => GREY,
        Class::Bound => scale[0],
        Class::Escape => scale[5 - band],
    }
}

fn write_png(path: &str, w: usize, h: usize, rgb: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgb).unwrap();
}

/// `recolour IN.raw OUTBASE HORIZON`: both palettes from a raw file, with no march: `OUTBASE.png` the book's scale,
/// `OUTBASE_ramp.png` the blue to yellow ramp, `HORIZON` in crossing times.
fn recolour(raw: &str, base: &str, horizon: f64) {
    let b = std::fs::read(raw).expect("raw file");
    let w = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let classes = [
        Class::Outside,
        Class::Escape,
        Class::Bound,
        Class::Collision,
        Class::Failure,
    ];
    let (mut book, mut ramp, mut inv) = (Vec::new(), Vec::new(), Vec::new());
    for row in (0..h).rev() {
        for x in 0..w {
            let o = 8 + (row * w + x) * 18;
            let class = classes[b[o] as usize];
            let t = f64::from_le_bytes(b[o + 1..o + 9].try_into().unwrap());
            let unit = f64::from(f32::from_le_bytes(b[o + 13..o + 17].try_into().unwrap()));
            book.extend_from_slice(&colour_book(class, t * unit));
            ramp.extend_from_slice(&colour(class, t * unit, horizon));
            inv.extend_from_slice(&colour_inverted(class, t * unit));
        }
    }
    write_png(&format!("{base}.png"), w, h, &book);
    write_png(&format!("{base}_ramp.png"), w, h, &ramp);
    write_png(&format!("{base}_inverted.png"), w, h, &inv);
}

/// `stitch OUTBASE HORIZON STRIP.raw...`: the strips of one render (each a band of rows of the same grid, given bottom
/// strip first) joined into `OUTBASE.raw` and its three images. A strip is rendered as a window of its own whose pixel
/// centres are the full grid's, so the joined file is the full render, a march at a time; a restart loses one strip.
fn stitch(base: &str, horizon: f64, strips: &[String]) {
    let mut width = 0;
    let mut rows = 0;
    let mut body = Vec::new();
    for path in strips {
        let b = std::fs::read(path).expect("strip");
        let w = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
        let h = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        assert!(width == 0 || width == w, "strips differ in width");
        (width, rows) = (w, rows + h);
        body.extend_from_slice(&b[8..]);
    }
    let mut raw = Vec::with_capacity(8 + body.len());
    raw.extend_from_slice(&(width as u32).to_le_bytes());
    raw.extend_from_slice(&(rows as u32).to_le_bytes());
    raw.extend_from_slice(&body);
    std::fs::write(format!("{base}.raw"), &raw).unwrap();
    recolour(&format!("{base}.raw"), base, horizon);
    let mut counts = [0usize; 5];
    for i in 0..width * rows {
        counts[raw[8 + i * 18] as usize] += 1;
    }
    let inside: usize = counts[1..].iter().sum();
    println!(
        "{base}: {width}x{rows} stitched from {} strips; inside {inside}: escape {}, bound at horizon {} ({:.2}%), collision {}, failure {}",
        strips.len(), counts[1], counts[2], 100.0 * counts[2] as f64 / inside.max(1) as f64, counts[3], counts[4]
    );
}

/// One reading of the three-body state as a binary plus an outer body `k`, for Lehto et al.'s test.
#[derive(Clone, Copy, Debug)]
struct Elem {
    /// The outer body.
    k: usize,
    /// The binary's semi-major axis.
    a_bin: f64,
    /// The outer orbit's `|a|` about the binary's centre of mass (`GM / (2|E|)`).
    a_out: f64,
    /// The outer orbit's energy per reduced mass: positive is hyperbolic.
    e_out: f64,
    /// The outer body's distance from the binary's centre of mass.
    dist: f64,
    /// Whether it is moving away from the binary.
    receding: bool,
}

impl Elem {
    /// The outer body's separation from the binary over the binary's `a`. Don't use the outer `|a|` instead: for a fast
    /// hyperbolic escaper `GM / (2E)` is small whatever the distance, and the rule then never fires.
    fn ratio(&self) -> f64 {
        self.dist / self.a_bin
    }
    /// The outer orbit's `|a|` over the binary's `a`.
    fn ratio_a(&self) -> f64 {
        self.a_out / self.a_bin
    }
    /// Lehto et al. 2008, section 2: ratio at least 100 with the outer orbit hyperbolic and receding, or at least 2000.
    fn escaped(&self) -> bool {
        let q = self.ratio();
        (q >= 100.0 && self.e_out > 0.0 && self.receding) || q >= 2000.0
    }
}

/// Each body `k` as the outer body about the other two where those are bound (`G = 1`, canonical gauge). The plan is
/// unclear here; chose the outer body's separation from the binary for the paper's "semi-major axis of the escaper's
/// orbit" because a hyperbolic orbit's `|a|` shrinks with its speed.
fn elements<T: Copy + Into<f64>>(m: &[T; 3], r: &[[T; 2]; 3], p: &[[T; 2]; 3]) -> Vec<Elem> {
    let m: [f64; 3] = m.map(Into::into);
    let r: [[f64; 2]; 3] = r.map(|x| x.map(Into::into));
    let v: Vec<[f64; 2]> = (0..3)
        .map(|i| {
            let (px, py): (f64, f64) = (p[i][0].into(), p[i][1].into());
            [px / m[i], py / m[i]]
        })
        .collect();
    let mut out = Vec::new();
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
        let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
        let (rr, vv) = (sub(r[i], r[j]), sub(v[i], v[j]));
        let mu = m[i] + m[j];
        let eps = 0.5 * dot(vv, vv) - mu / dot(rr, rr).sqrt();
        if eps >= 0.0 || eps.is_nan() {
            continue;
        }
        let c = |x: [f64; 2], y: [f64; 2]| {
            std::array::from_fn::<f64, 2, _>(|d| (m[i] * x[d] + m[j] * y[d]) / mu)
        };
        let (rb, vb) = (c(r[i], r[j]), c(v[i], v[j]));
        let (rk, vk) = (sub(r[k], rb), sub(v[k], vb));
        let big = m[k] + mu;
        let dist = dot(rk, rk).sqrt();
        let e_out = 0.5 * dot(vk, vk) - big / dist;
        out.push(Elem {
            k,
            a_bin: -mu / (2.0 * eps),
            a_out: big / (2.0 * e_out.abs()),
            e_out,
            dist,
            receding: dot(rk, vk) > 0.0,
        });
    }
    out
}

/// Lehto et al. 2008's escape test on one state: the reading with the greatest ratio among those that escape.
fn anosova_test<T: Copy + Into<f64>>(m: &[T; 3], r: &[[T; 2]; 3], p: &[[T; 2]; 3]) -> Verdict {
    let best = elements(m, r, p)
        .into_iter()
        .filter(Elem::escaped)
        .max_by(|a, b| a.ratio().total_cmp(&b.ratio()));
    match best {
        Some(e) => Verdict {
            fired: true,
            escaper: e.k as u32,
            detail: e.k as u32,
        },
        None => Verdict {
            fired: false,
            escaper: 0,
            detail: 0,
        },
    }
}

/// Lehto et al. 2008's breakup (their p. 2): the outer body's energy about the other two's centre of mass is not
/// negative and it is at least `scale` from each of them, `scale` the start's separation of bodies 0 and 1 (1 in the
/// frame the paper uses; the canonical gauge divides lengths by `ell`).
fn breakup_test<T: Copy + Into<f64>>(
    m: &[T; 3],
    r: &[[T; 2]; 3],
    p: &[[T; 2]; 3],
    scale: f64,
) -> Verdict {
    let rr: [[f64; 2]; 3] = r.map(|x| x.map(Into::into));
    let far = |k: usize, a: usize| (rr[k][0] - rr[a][0]).hypot(rr[k][1] - rr[a][1]) >= scale;
    let hit = elements(m, r, p)
        .into_iter()
        .find(|e| e.e_out >= 0.0 && far(e.k, (e.k + 1) % 3) && far(e.k, (e.k + 2) % 3));
    match hit {
        Some(e) => Verdict {
            fired: true,
            escaper: e.k as u32,
            detail: e.k as u32,
        },
        None => Verdict {
            fired: false,
            escaper: 0,
            detail: 0,
        },
    }
}

/// The breakup test as an escape rule, tested at the escape window's marks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Breakup {
    verdict: Verdict,
    scale: f64,
}

macro_rules! breakup_at {
    ($t:ty) => {
        impl EscapeRule<$t> for Breakup {
            fn start(_m: &[$t; 3], r: &[[$t; 2]; 3], _p: &[[$t; 2]; 3], _e_0: $t) -> Self {
                let d: [f64; 2] = [
                    f64::from(r[0][0]) - f64::from(r[1][0]),
                    f64::from(r[0][1]) - f64::from(r[1][1]),
                ];
                Breakup {
                    verdict: Verdict {
                        fired: false,
                        escaper: 0,
                        detail: 0,
                    },
                    scale: d[0].hypot(d[1]),
                }
            }
            fn resume(&mut self, _n_lag: [$t; 3], _e_0: $t) {}
            fn sample(
                &mut self,
                m: &[$t; 3],
                r: &[[$t; 2]; 3],
                p: &[[$t; 2]; 3],
                index: u32,
                quantum: $t,
                _i_max: $t,
            ) {
                if is_mark(index, quantum) {
                    self.verdict = breakup_test(m, r, p, self.scale);
                }
            }
            fn hold(&mut self, _detail: u32) {}
            fn fired(&self) -> bool {
                self.verdict.fired
            }
            fn verdict(&self) -> Verdict {
                self.verdict
            }
            fn lagged(&self) -> [$t; 3] {
                [0.0; 3]
            }
        }
    };
}
breakup_at!(f32);
breakup_at!(f64);

/// The Anosova criterion as an escape rule at f32, tested at the escape window's marks like the kernel's rules.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Anosova {
    verdict: Verdict,
}

macro_rules! anosova_at {
    ($t:ty) => {
        impl EscapeRule<$t> for Anosova {
            fn start(_m: &[$t; 3], _r: &[[$t; 2]; 3], _p: &[[$t; 2]; 3], _e_0: $t) -> Self {
                Anosova {
                    verdict: Verdict {
                        fired: false,
                        escaper: 0,
                        detail: 0,
                    },
                }
            }
            fn resume(&mut self, _n_lag: [$t; 3], _e_0: $t) {}
            fn sample(
                &mut self,
                m: &[$t; 3],
                r: &[[$t; 2]; 3],
                p: &[[$t; 2]; 3],
                index: u32,
                quantum: $t,
                _i_max: $t,
            ) {
                if is_mark(index, quantum) {
                    self.verdict = anosova_test(m, r, p);
                }
            }
            fn hold(&mut self, _detail: u32) {}
            fn fired(&self) -> bool {
                self.verdict.fired
            }
            fn verdict(&self) -> Verdict {
                self.verdict
            }
            fn lagged(&self) -> [$t; 3] {
                [0.0; 3]
            }
        }
    };
}
anosova_at!(f32);
anosova_at!(f64);

/// One pixel's result: its class, lifetime (the stop time, canonical units), the least pair separation the march met,
/// and `unit`, the factor from canonical time to the pixel's initial crossing times.
#[derive(Clone, Copy)]
struct Px {
    class: Class,
    t: f64,
    dmin: f32,
    unit: f32,
    /// Why a failure failed: 1 non-finite state, 2 step budget spent, 3 failure latch, 4 not marched; 0 otherwise.
    why: u8,
}

/// Crossing times per canonical time unit at the plane point `(xi, eta)`. Lehto et al.'s frame has `G = 1`, equal masses
/// 1 and the pair at unit separation, so the canonical gauge (`M = 1`, `I = 1`) differs by length `ell` (time scales
/// as `ell^(3/2)`) and by total mass 3 (time as `1/sqrt(3)`); their crossing time is `R^(3/2)` with `R` the longest side
/// of the initial triangle. The plan is unclear here; chose `R^(3/2)` (G = m = 1) for the crossing time because the
/// paper's definition was not available to check; a different `R^1.5` convention rescales every lifetime by one constant, an energy-based one by a factor that varies with the pixel.
fn crossing_unit(xi: f64, eta: f64) -> f32 {
    let m = kernel::decode::mass::from_masses([1.0 / 3.0; 3]);
    let ell = kernel::chart::third_body::ell(&m, xi, eta);
    let side = |x: f64| (x * x + eta * eta).sqrt();
    let r = 1.0f64.max(side(xi + 0.5)).max(side(xi - 0.5));
    (ell.powf(1.5) / (3f64.sqrt() * r.powf(1.5))) as f32
}

/// The march width: f32 as the CPU field marches, or f64.
trait Width: WrapperReal + EscapeReal + Into<f64> {
    fn ic(ic: &Ic<f64>) -> Ic<Self>;
    fn params() -> HgParams<Self>;
}

impl Width for f32 {
    fn ic(ic: &Ic<f64>) -> Ic<f32> {
        narrow(ic)
    }
    fn params() -> HgParams<f32> {
        heggie_params()
    }
}

impl Width for f64 {
    fn ic(ic: &Ic<f64>) -> Ic<f64> {
        *ic
    }
    // The f32 values at f64 width, with the step floor `tiny` at f64's, so the floor never limits an f64 march.
    fn params() -> HgParams<f64> {
        let p = heggie_params();
        HgParams {
            eta: f64::from(p.eta),
            delta_sync: f64::from(p.delta_sync),
            delta_ref: f64::from(p.delta_ref),
            tiny: 1e-300,
            predictive_f: f64::from(p.predictive_f),
            step_budget_rate: f64::from(p.step_budget_rate),
            n_min: p.n_min,
            clamp: p.clamp,
            secant_tries: p.secant_tries,
            bisect_tries: p.bisect_tries,
            time: p.time,
        }
    }
}

/// A pixel march, one per escape rule.
type Runner = fn(&Ic<f64>, Option<Degenerate>, CollisionRadius, f64, f32) -> Px;

/// One pixel's march at width `R` under escape rule `E`, as `record::sample` marches, stopping at the first escape
/// label, to `horizon` canonical time units.
fn run<R: Width, E: EscapeRule<R>>(
    ic64: &Ic<f64>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    horizon: f64,
    unit: f32,
) -> Px {
    run_full::<R, E>(ic64, degenerate, radius, horizon, unit).0
}

/// What a march ended on, for the inspector: the step count and the last state.
struct Detail {
    steps: u32,
    state: State<f64>,
    t: f64,
}

fn run_full<R: Width, E: EscapeRule<R>>(
    ic64: &Ic<f64>,
    degenerate: Option<Degenerate>,
    radius: CollisionRadius,
    horizon: f64,
    unit: f32,
) -> (Px, Detail) {
    let ic = &R::ic(ic64);
    let params = &R::params();
    let k_target = boundary_at_or_before(horizon, params.delta_sync.into());
    let start = t0(ic, degenerate, &radius);
    if start.state != STATE_RUNNING {
        let class = if start.state == kernel::payload::STATE_COLLISION {
            Class::Collision
        } else {
            Class::Failure
        };
        let px = Px {
            class,
            t: 0.0,
            dmin: 0.0,
            unit,
            why: if class == Class::Failure { 4 } else { 0 },
        };
        let state = State {
            m: ic64.m,
            r: ic64.r,
            p: ic64.p,
        };
        return (
            px,
            Detail {
                steps: 0,
                state,
                t: 0.0,
            },
        );
    }
    let mut cadence =
        WrapperCadence::<R, E>::with_rule(&ic.m, &ic.r, &ic.p, radius).stopping_on_escape(true);
    let state = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let out = march::<Rk4, R, _, _>(&state, k_target, params, &mut cadence, &mut ExplicitTest);
    let t: f64 = out.t.into();
    let ev = cadence.events();
    let why = match (class_end(&out.count.end), ev.failed.fired) {
        (1, _) => 1,
        (2, _) => 2,
        (_, true) => 3,
        _ => 0,
    };
    let (class, t) = if out.count.end == End::NonFinite || ev.failed.fired {
        (Class::Failure, t)
    } else if ev.collision.fired {
        (Class::Collision, t)
    } else if ev.escape.fired {
        (Class::Escape, t)
    } else if out.boundary >= k_target {
        (Class::Bound, horizon)
    } else {
        (Class::Failure, t)
    };
    let px = Px {
        class,
        t,
        dmin: cadence.detector().latch().d2().sqrt(),
        unit,
        why: if class == Class::Failure && why == 0 {
            5
        } else {
            why
        },
    };
    let w = |v: [[R; 2]; 3]| v.map(|x| x.map(Into::into));
    let detail = Detail {
        steps: out.count.accepted,
        state: State {
            m: ic64.m,
            r: w(out.state.r),
            p: w(out.state.p),
        },
        t: out.t.into(),
    };
    (px, detail)
}

fn class_end(e: &End) -> u8 {
    match e {
        End::NonFinite => 1,
        End::Exhausted => 2,
        _ => 0,
    }
}

/// The inspector (`REGION_D_PIXELS="x:y,..."`, pixel columns and rows of the grid, `y` up from the bottom): each listed
/// pixel marched at f32 and at f64 under the Anosova rule, with the elements of the last state, and, with
/// `REGION_D_RK45` set, the same rule read on a plain f64 Dormand-Prince march.
fn inspect(
    chart: &ThirdBody<f64>,
    list: &str,
    (w, h): (usize, usize),
    horizon: f64,
    radius: CollisionRadius,
) {
    let describe = |d: &Detail| {
        let e = elements(&d.state.m, &d.state.r, &d.state.p)
            .into_iter()
            .max_by(|a, b| a.ratio().total_cmp(&b.ratio()));
        match e {
            Some(e) => format!(
                "outer body {} a_bin {:.3e} |a_out| {:.3e} a-ratio {:.1} sep-ratio {:.1} E_out {:+.3e} dist {:.3e} receding {}",
                e.k, e.a_bin, e.a_out, e.ratio_a(), e.ratio(), e.e_out, e.dist, e.receding
            ),
            None => "no bound pair".to_owned(),
        }
    };
    for item in list.split(',') {
        let (x, y) = item.split_once(':').expect("x:y");
        let (x, y): (usize, usize) = (x.parse().unwrap(), y.parse().unwrap());
        let (u, v) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
        let [xi, eta] = chart.point::<f64>(u, v);
        let d = chart.decode::<Defaults, f64>(u, v);
        let unit = crossing_unit(xi, eta);
        let hc = horizon / f64::from(unit);
        println!("pixel {x}:{y} xi {xi:.5} eta {eta:.5} book ({:.4}, {:.4}) unit {unit:.5} cr/canon, horizon {hc:.1} canon", 2.0 * xi, 2.0 * eta);
        for (name, (px, det)) in [
            (
                "f32",
                run_full::<f32, Anosova>(&d.ic, d.degenerate, radius, hc, unit),
            ),
            (
                "f64",
                run_full::<f64, Anosova>(&d.ic, d.degenerate, radius, hc, unit),
            ),
        ] {
            let class = ["outside", "escape", "bound", "collision", "failure"][px.class as usize];
            println!(
                "  {name}: {class} t {:.4} canon = {:.4} cr, d_min {:.3e}, steps {}, failure why {}, ended at t {:.4}; {}",
                px.t, px.t * f64::from(unit), px.dmin, det.steps, px.why, det.t, describe(&det)
            );
        }
        if std::env::var_os("REGION_D_RK45").is_some() {
            let start = State {
                m: d.ic.m,
                r: d.ic.r,
                p: d.ic.p,
            };
            let times: Vec<f64> = (1..)
                .map(|k| 0.4 * f64::from(k))
                .take_while(|&t| t <= hc)
                .collect();
            let params = engine::precision::rk45::Rk45Params {
                rtol: 1e-12,
                atol: 1e-14,
                max_steps: 50_000_000,
            };
            let run = engine::precision::rk45::integrate(&start, &times, &params);
            let hit = run
                .states
                .iter()
                .position(|s| anosova_test(&s.m, &s.r, &s.p).fired);
            let stop = |k: usize| format!("{:.1}", times[k]);
            println!(
                "  rk45: {:?} after {} samples ({} accepted steps); first escape sample {}",
                run.end,
                run.states.len(),
                run.accepted,
                hit.map_or("none".to_owned(), |k| format!(
                    "t {} canon = {:.4} cr",
                    stop(k),
                    times[k] * f64::from(unit)
                ))
            );
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).is_some_and(|x| x == "stitch") {
        stitch(&a[2], a[3].parse().expect("horizon"), &a[4..]);
        return;
    }
    if a.get(1).is_some_and(|x| x == "recolour") {
        recolour(&a[2], &a[3], a[4].parse().expect("horizon"));
        return;
    }
    assert!(
        a.len() >= 11,
        "usage: region_d_map NAME XMIN XMAX YMIN YMAX W H HORIZON OUTDIR RULE [RCOLL [f32|f64]]"
    );
    let f = |i: usize| a[i].parse::<f64>().expect("a number");
    let (name, out_dir, rule) = (&a[1], &a[9], a[10].as_str());
    let (x0, x1, y0, y1) = (f(2), f(3), f(4), f(5));
    let (w, h) = (f(6) as usize, f(7) as usize);
    let horizon = f(8);

    let chart = RegionD::equal(Velocities::Rest).book_window([x0, x1], [y0, y1], BOOK_SCALE);

    let key = uniforms(1.0).expect("horizon");
    let radius = match a.get(11).map(|x| x.parse::<f64>().expect("RCOLL")) {
        None => key.radius,
        Some(0.0) => CollisionRadius::none(),
        Some(r) => CollisionRadius::from_squared((r * r) as f32),
    };
    let wide = a.get(12).is_some_and(|x| x == "f64");
    if let Ok(list) = std::env::var("REGION_D_PIXELS") {
        inspect(&chart, &list, (w, h), horizon, radius);
        return;
    }
    // All the session's cores, not the default's one-core reserve.
    engine::pool::configure(&engine::pool::PoolConfig {
        threads: Some(engine::pool::available()),
    })
    .expect("pool");
    let pool = engine::pool::shared().expect("pool");
    let start = Instant::now();
    let px = pool
        .map(w * h, |i| -> Result<Px, ()> {
            let (x, y) = (i % w, i / w);
            let (u, v) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let [xi, eta] = chart.point::<f64>(u, v);
            if !in_lens(xi, eta) {
                return Ok(Px {
                    class: Class::Outside,
                    t: 0.0,
                    dmin: 0.0,
                    unit: 0.0,
                    why: 0,
                });
            }
            let d = chart.decode::<Defaults, f64>(u, v);
            let deg = d.degenerate;
            let unit = crossing_unit(xi, eta);
            let horizon_c = horizon / f64::from(unit);
            let go = |f: Runner, g: Runner| {
                if wide {
                    g(&d.ic, deg, radius, horizon_c, unit)
                } else {
                    f(&d.ic, deg, radius, horizon_c, unit)
                }
            };
            Ok(match rule {
                "anosova" => go(run::<f32, Anosova>, run::<f64, Anosova>),
                "breakup" => go(run::<f32, Breakup>, run::<f64, Breakup>),
                "fewbody" => go(run::<f32, Fewbody<f32>>, run::<f64, Fewbody<f64>>),
                "closure" => go(run::<f32, Closure<f32>>, run::<f64, Closure<f64>>),
                "energy" => go(run::<f32, EnergyFloor<f32>>, run::<f64, EnergyFloor<f64>>),
                "distance" => go(
                    run::<f32, DistanceFloor<f32>>,
                    run::<f64, DistanceFloor<f64>>,
                ),
                "chazy" => go(run::<f32, Chazy<f32>>, run::<f64, Chazy<f64>>),
                _ => panic!("unknown rule {rule}"),
            })
        })
        .expect("map");
    let secs = start.elapsed().as_secs_f64();

    let mut counts = [0usize; 5];
    let (mut rgb, mut book, mut inv) = (
        Vec::with_capacity(w * h * 3),
        Vec::with_capacity(w * h * 3),
        Vec::with_capacity(w * h * 3),
    );
    for row in (0..h).rev() {
        for x in 0..w {
            let q = px[row * w + x];
            counts[q.class as usize] += 1;
            rgb.extend_from_slice(&colour(q.class, q.t * f64::from(q.unit), horizon));
            book.extend_from_slice(&colour_book(q.class, q.t * f64::from(q.unit)));
            inv.extend_from_slice(&colour_inverted(q.class, q.t * f64::from(q.unit)));
        }
    }
    std::fs::create_dir_all(out_dir).unwrap();
    write_png(&format!("{out_dir}/{name}.png"), w, h, &book);
    write_png(&format!("{out_dir}/{name}_ramp.png"), w, h, &rgb);
    write_png(&format!("{out_dir}/{name}_inverted.png"), w, h, &inv);

    let mut raw = Vec::with_capacity(8 + w * h * 18);
    raw.extend_from_slice(&(w as u32).to_le_bytes());
    raw.extend_from_slice(&(h as u32).to_le_bytes());
    for q in &px {
        raw.push(q.class as u8);
        raw.extend_from_slice(&q.t.to_le_bytes());
        raw.extend_from_slice(&q.dmin.to_le_bytes());
        raw.extend_from_slice(&q.unit.to_le_bytes());
        raw.push(q.why);
    }
    std::fs::File::create(format!("{out_dir}/{name}.raw"))
        .unwrap()
        .write_all(&raw)
        .unwrap();

    let inside = counts[1..].iter().sum::<usize>();
    println!(
        "{name}: {w}x{h} book x [{x0}, {x1}] y [{y0}, {y1}] horizon {horizon}: {} s on {} workers; inside {inside}: escape {}, bound at horizon {} ({:.2}%), collision {}, failure {}",
        secs, pool.threads(), counts[1], counts[2], 100.0 * counts[2] as f64 / inside.max(1) as f64, counts[3], counts[4]
    );
}
