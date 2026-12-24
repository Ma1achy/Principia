//! The contour sets of the starting state over the figure: evaluated on the chart's decode off the frame's thread
//! ([`engine::contours`]), and drawn from the last evaluation every frame.
//!
//! **While the view moves** a pass over the grid at one node per [`MOTION`] points runs to its end, and the next starts
//! on the view as it then is; at rest the grid of a node a point follows, and is dropped for the next motion pass if the
//! view moves again. Don't drop a motion pass: a steady drag would then never finish one. The lines between passes are
//! the last pass's on the plane the view pans and zooms over, so under a pan or a zoom they are where they belong, and
//! only the part of the figure that has just come into view waits for a pass.
//!
//! **In the browser**, which has no other thread, the rows are evaluated and the lines solved on the frame's own, a few
//! milliseconds a frame.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui::{self, Rect};
use engine::contours::{ChartSource, Evaluation, SetLines};
use engine::contract::sim_config::SimConfig;
use engine::pool::{Pool, PoolConfig};
use engine::quadtree::ViewMap;
use engine::render::lines::model::{ContourSet, Levels, ReadAt};
use engine::render::lines::polyline::Pt;

use crate::clock::time::Instant;
use crate::real::quadtree::span_rect;
use crate::side::FigurePlane;

/// Points of the figure to a node of the grid while the view moves.
///
/// Half the resting grid's resolution. A line's vertices are solved on the decode whatever the grid, so a coarser grid
/// misses small features and moves no line.
const MOTION: f32 = 2.0;

/// The browser's share of a frame.
const STEP: Duration = Duration::from_millis(4);

/// The rows evaluated between two looks at whether the pass is still wanted.
const ROWS: usize = 16;

/// The most nodes the browser evaluates between two looks at the time. Don't take a row at a time: a wide figure's is
/// half of [`STEP`].
const NODES: usize = 64;

/// The nodes to evaluate between two looks at the time for `sets` sets. Every set's expression is evaluated at each node,
/// so past four sets the nodes are fewer and the evaluations as many.
fn nodes_a_look(sets: usize) -> usize {
    (4 * NODES / sets.max(1)).clamp(1, NODES)
}

/// What a set's lines depend on, its style and name aside.
#[derive(Clone, Debug, PartialEq)]
struct Traced {
    expr: String,
    levels: Levels,
    log_spacing: bool,
    follow_view: bool,
}

impl Traced {
    fn of(set: &ContourSet) -> Self {
        Self {
            expr: set.expr.clone(),
            levels: set.levels.clone(),
            log_spacing: set.log_spacing,
            follow_view: set.follow_view,
        }
    }
}

/// What a pass is of.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    plane: FigurePlane,
    rect: [f64; 4],
    size: [usize; 2],
    sets: Vec<Traced>,
}

/// The ranges the sets' levels are held to, each with its set and the chart it is of.
#[derive(Clone, Debug, Default)]
pub(crate) struct HeldRanges(Vec<(Traced, SimConfig, Option<[f64; 2]>)>);

impl HeldRanges {
    /// The range held for `set` on `anchor`'s chart.
    fn of(&self, set: &Traced, anchor: &SimConfig) -> Option<[f64; 2]> {
        self.0
            .iter()
            .find(|(s, a, _)| s == set && same_chart(a, anchor))
            .and_then(|(_, _, range)| *range)
    }

    /// [`HeldRanges::of`] each of `sets`, in order.
    pub(crate) fn of_sets(&self, sets: &[ContourSet], anchor: &SimConfig) -> Vec<Option<[f64; 2]>> {
        sets.iter()
            .map(|set| self.of(&Traced::of(set), anchor))
            .collect()
    }

    /// Holds `ranges`, one a set, on `anchor`'s chart, in place of what was held.
    pub(crate) fn hold(
        &mut self,
        sets: &[ContourSet],
        anchor: &SimConfig,
        ranges: Vec<Option<[f64; 2]>>,
    ) {
        self.0 = sets
            .iter()
            .zip(ranges)
            .map(|(set, range)| (Traced::of(set), anchor.clone(), range))
            .collect();
    }
}

/// Whether `b` is a pan and a zoom of `a`: the same chart, over which a held level keeps its meaning.
fn same_chart(a: &SimConfig, b: &SimConfig) -> bool {
    let on_a = SimConfig {
        plane: a.plane.clone(),
        ..b.clone()
    };
    *a == on_a && (a.plane == b.plane || ViewMap::between(&a.plane, &b.plane).is_some())
}

/// A pass's lines, a set's in `[0, 1]²` of the rectangle `key.rect`.
#[derive(Debug)]
struct Done {
    key: Key,
    rest: bool,
    lines: Vec<SetLines>,
    held: Vec<Option<[f64; 2]>>,
}

/// A pass part done.
struct Pass {
    key: Key,
    rest: bool,
    sets: Vec<ContourSet>,
    held: Vec<Option<[f64; 2]>>,
    /// `None` where the chart does not build: the pass then has no lines.
    source: Option<ChartSource>,
    evaluation: Evaluation,
    /// Whether [`Pass::step`] has every line.
    solved: bool,
}

impl Pass {
    fn new(key: Key, rest: bool, sets: Vec<ContourSet>, held: Vec<Option<[f64; 2]>>) -> Self {
        let size = if rest {
            key.size
        } else {
            key.size.map(|n| (n as f32 / MOTION) as usize)
        };
        Self {
            evaluation: Evaluation::new(&sets, size),
            source: ChartSource::new(&key.plane.anchor, key.rect).ok(),
            key,
            rest,
            sets,
            held,
            solved: false,
        }
    }

    /// The browser's share of a frame: [`Pass::run`], and in the frame after its last whether to [`Pass::finish`]. Don't
    /// finish in the frame that solves the last line: freeing the grid can take as long again.
    fn step(&mut self, nodes: usize, more: &(dyn Fn() -> bool + Sync)) -> bool {
        if self.solved {
            return true;
        }
        self.solved = self.run(None, nodes, more);
        false
    }

    /// Evaluates the grid, `nodes` at a time, and then solves the lines while `more` says so; whether the pass is done.
    fn run(&mut self, pool: Option<&Pool>, nodes: usize, more: &(dyn Fn() -> bool + Sync)) -> bool {
        let Some(source) = &self.source else {
            return true;
        };
        while !self.evaluation.is_done() {
            if !more() {
                return false;
            }
            self.evaluation.advance(source, nodes, pool);
        }
        self.evaluation
            .solve(source, &self.sets, &mut self.held, pool, more)
    }

    /// The lines of a pass that is done.
    fn finish(self) -> Done {
        let lines = match &self.source {
            Some(_) => self.evaluation.into_lines(),
            None => vec![SetLines::default(); self.sets.len()],
        };
        Done {
            key: self.key,
            rest: self.rest,
            lines,
            held: self.held,
        }
    }
}

/// The pass in hand.
enum Running {
    /// On its own thread, which leaves its lines in the slot; `stop` drops it.
    Thread {
        key: Box<Key>,
        rest: bool,
        stop: Arc<AtomicBool>,
        slot: Arc<Mutex<Option<Done>>>,
        thread: JoinHandle<()>,
    },
    /// On the frame's thread, a step a frame.
    Stepped(Box<Pass>),
}

/// The contour sets' passes over the figure.
#[derive(Default)]
pub struct Contours {
    wanted: Option<Key>,
    done: Option<Done>,
    running: Option<Running>,
    held: HeldRanges,
}

impl std::fmt::Debug for Contours {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Contours")
            .field("done", &self.done)
            .field("running", &self.running.is_some())
            .finish_non_exhaustive()
    }
}

/// The workers a pass runs on: half the machine's, its own, so a figure's field, which fills the shared pool for
/// seconds, does not hold the lines back, nor they it.
fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<Pool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let all = engine::pool::size(engine::pool::available(), &PoolConfig::default());
        let half = std::num::NonZeroUsize::new(all.get() / 2)?;
        Pool::with_threads(half).ok()
    })
    .as_ref()
}

/// The part of the figure `clip`, showing `span`, that the picture's rectangle `picture` of the same coordinates is over,
/// with its own span; `None` where the picture is off it. The pane is wider than the picture where the window has room,
/// and a line belongs only where there is a field.
pub(crate) fn over_picture(
    (clip, span): (Rect, [f64; 4]),
    picture: [f64; 4],
) -> Option<(Rect, [f64; 4])> {
    let part = [
        span[0].max(picture[0]),
        span[1].max(picture[1]),
        span[2].min(picture[2]),
        span[3].min(picture[3]),
    ];
    if part[0] >= part[2] || part[1] >= part[3] {
        return None;
    }
    let x = |s: f64| {
        clip.min.x + ((s - span[0]) / (span[2] - span[0]) * f64::from(clip.width())) as f32
    };
    let y = |t: f64| {
        clip.max.y - ((t - span[1]) / (span[3] - span[1]) * f64::from(clip.height())) as f32
    };
    let rect = Rect::from_min_max(
        egui::pos2(x(part[0]), y(part[3])),
        egui::pos2(x(part[2]), y(part[1])),
    );
    Some((rect, part))
}

fn drawn_from_decode(set: &ContourSet) -> bool {
    set.visible && set.read_at == ReadAt::StartingState
}

impl Contours {
    /// Whether the lines drawn are not yet the grid's at rest of the view last asked for.
    pub fn busy(&self) -> bool {
        self.wanted.is_some()
            && self
                .done
                .as_ref()
                .is_none_or(|d| !d.rest || Some(&d.key) != self.wanted.as_ref())
    }

    /// Takes a finished pass and starts the next one the view wants: `span` of the view on `plane`, over `clip`.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        sets: &[ContourSet],
        plane: Option<&FigurePlane>,
        (clip, span): (Rect, [f64; 4]),
    ) {
        self.step(ctx, cfg!(target_arch = "wasm32"), sets, plane, (clip, span));
        // A pass on its own thread asks for the frame that takes its lines. Don't ask here for it too: the app would
        // redraw at full rate for as long as the pass runs.
        if matches!(self.running, Some(Running::Stepped(_))) {
            ctx.request_repaint();
        }
    }

    fn step(
        &mut self,
        ctx: &egui::Context,
        stepped: bool,
        sets: &[ContourSet],
        plane: Option<&FigurePlane>,
        (clip, span): (Rect, [f64; 4]),
    ) {
        if plane.is_some() {
            self.held
                .0
                .retain(|(held, ..)| sets.iter().any(|s| Traced::of(s) == *held));
        }
        let sets: Vec<ContourSet> = sets
            .iter()
            .filter(|s| drawn_from_decode(s))
            .cloned()
            .collect();
        self.wanted = plane.filter(|_| !sets.is_empty()).map(|plane| Key {
            plane: plane.clone(),
            rect: span_rect(&plane.map, span),
            size: [clip.width(), clip.height()].map(|x| (x.round() as usize).max(2)),
            sets: sets.iter().map(Traced::of).collect(),
        });
        self.collect();
        let Some(wanted) = self.wanted.clone() else {
            self.stop();
            return;
        };
        if self.running.is_some() {
            return;
        }
        let rest = match &self.done {
            Some(d) if d.key == wanted && d.rest => return,
            Some(d) => d.key == wanted,
            None => false,
        };
        let held = self.held.of_sets(&sets, &wanted.plane.anchor);
        let pass = Pass::new(wanted.clone(), rest, sets, held);
        self.running = Some(if stepped {
            Running::Stepped(Box::new(pass))
        } else {
            spawn(ctx, pass)
        });
    }

    fn stop(&mut self) {
        if let Some(Running::Thread { stop, .. }) = &self.running {
            stop.store(true, Ordering::Relaxed);
        }
        self.running = None;
    }

    /// Moves the pass in hand on: takes its lines if it is done, and drops a pass at rest that the view has left.
    fn collect(&mut self) {
        let done = match &mut self.running {
            None => return,
            Some(Running::Thread {
                key,
                rest,
                stop,
                slot,
                thread,
            }) => {
                // Read before the slot: a thread that ended and left no lines there has panicked, and its view draws none.
                let ended = thread.is_finished();
                let mut done = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                if done.is_none() && ended {
                    done = Some(Done {
                        lines: vec![SetLines::default(); key.sets.len()],
                        held: vec![None; key.sets.len()],
                        key: Key::clone(key),
                        rest: *rest,
                    });
                }
                if done.is_none() && *rest && Some(&**key) != self.wanted.as_ref() {
                    stop.store(true, Ordering::Relaxed);
                    self.running = None;
                    return;
                }
                done
            }
            Some(Running::Stepped(pass)) => {
                if pass.rest && Some(&pass.key) != self.wanted.as_ref() {
                    self.running = None;
                    return;
                }
                let begun = Instant::now();
                let nodes = nodes_a_look(pass.sets.len());
                if pass.step(nodes, &|| begun.elapsed() < STEP) {
                    let Some(Running::Stepped(pass)) = self.running.take() else {
                        return;
                    };
                    Some(pass.finish())
                } else {
                    None
                }
            }
        };
        let Some(done) = done else {
            return;
        };
        self.running = None;
        let anchor = &done.key.plane.anchor;
        // A set hidden for a while keeps the levels it had on this chart.
        self.held
            .0
            .retain(|(set, on, _)| !done.key.sets.contains(set) && same_chart(on, anchor));
        self.held.0.extend(
            done.key
                .sets
                .iter()
                .zip(&done.held)
                .map(|(set, range)| (set.clone(), anchor.clone(), *range)),
        );
        self.done = Some(done);
    }

    /// The lines of `set` as the figure `clip` showing `span` of the view on `plane` has them, each with its level and
    /// whether it closes: the last pass's, moved with the plane where the view is a pan and a zoom of that pass's, and
    /// where they stood on the figure otherwise.
    pub fn lines(
        &self,
        set: &ContourSet,
        plane: Option<&FigurePlane>,
        (clip, span): (Rect, [f64; 4]),
    ) -> Vec<(f64, Vec<Pt>, bool)> {
        let Some(done) = self.done.as_ref().filter(|_| drawn_from_decode(set)) else {
            return Vec::new();
        };
        let traced = Traced::of(set);
        let Some(k) = done.key.sets.iter().position(|s| *s == traced) else {
            return Vec::new();
        };
        let map = match plane {
            Some(p) if p.anchor == done.key.plane.anchor => p.map,
            _ => done.key.plane.map,
        };
        let r = done.key.rect;
        let to_screen = |p: &Pt| -> Pt {
            let view = map.plane_to_view([0, 1].map(|k| r[k] + p[k] * (r[k + 2] - r[k])));
            let f = [0, 1].map(|k| (view[k] - span[k]) / (span[k + 2] - span[k]));
            [
                f64::from(clip.min.x) + f[0] * f64::from(clip.width()),
                f64::from(clip.max.y) - f[1] * f64::from(clip.height()),
            ]
        };
        done.lines[k]
            .lines
            .iter()
            .map(|l| (l.level, l.points.iter().map(to_screen).collect(), l.closed))
            .collect()
    }
}

/// `pass` on a thread of its own.
fn spawn(ctx: &egui::Context, mut pass: Pass) -> Running {
    let (stop, slot) = (Arc::new(AtomicBool::new(false)), Arc::default());
    let (key, rest, ctx) = (Box::new(pass.key.clone()), pass.rest, ctx.clone());
    let (stopped, out): (Arc<AtomicBool>, Arc<Mutex<Option<Done>>>) =
        (Arc::clone(&stop), Arc::clone(&slot));
    let thread = std::thread::spawn(move || {
        let pool = pool();
        let nodes = ROWS * pass.evaluation.size()[0];
        if pass.run(pool, nodes, &|| !stopped.load(Ordering::Relaxed)) {
            let done = pass.finish();
            *out.lock().expect("the contours' slot") = Some(done);
            ctx.request_repaint();
        }
    });
    Running::Thread {
        key,
        rest,
        stop,
        slot,
        thread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explore::lines::default_sets;
    use crate::tests::support::rejects;
    use eframe::egui::{pos2, Rect};
    use engine::contract::sim_config::Plane;
    use engine::outcome_presets::Preset;
    use std::sync::atomic::AtomicUsize;

    fn clip() -> Rect {
        Rect::from_min_max(pos2(10.0, 20.0), pos2(210.0, 140.0))
    }

    const SPAN: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

    /// The view `[u₀, v₀] + scale·(s, t)` of the `(L_z, E)` chart's plane.
    fn view(origin: [f64; 2], scale: f64) -> FigurePlane {
        FigurePlane {
            anchor: Preset::LzEnergy.sim().keyed(),
            map: ViewMap {
                origin,
                scale: [scale; 2],
            },
        }
    }

    fn sets() -> Vec<ContourSet> {
        let mut sets = default_sets();
        sets[0].levels = Levels::List(vec![-0.15, -0.1]);
        sets[1].expr = "E".to_owned();
        sets[1].levels = Levels::Count(3);
        sets
    }

    /// Steps `contours` until the lines are the view's at rest.
    fn settle(contours: &mut Contours, stepped: bool, sets: &[ContourSet], plane: &FigurePlane) {
        let ctx = egui::Context::default();
        let begun = Instant::now();
        loop {
            contours.step(&ctx, stepped, sets, Some(plane), (clip(), SPAN));
            if !contours.busy() {
                return;
            }
            assert!(begun.elapsed() < Duration::from_secs(60), "never at rest");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn levels_of(lines: &[(f64, Vec<Pt>, bool)]) -> Vec<f64> {
        let mut out: Vec<f64> = lines.iter().map(|l| l.0).collect();
        out.dedup();
        out
    }

    /// Pass criterion: every point drawn of the set at `E = −0.15, −0.1` stands where the chart's own energy has the
    /// level, within a thousandth of a point of the figure, on its thread and stepped alike.
    /// Control: the figure drawn upside down.
    fn check_drawn(stepped: bool, flip: bool) {
        let (sets, plane) = (sets(), view([0.25, 0.125], 0.5));
        let mut contours = Contours::default();
        settle(&mut contours, stepped, &sets, &plane);
        let lines = contours.lines(&sets[0], Some(&plane), (clip(), SPAN));
        assert_eq!(levels_of(&lines), [-0.15, -0.1]);
        // On this chart `E` is the vertical axis alone.
        let axes = engine::computed_axes::chart::ChartAxes::of(&plane.anchor).unwrap();
        for (level, points, _) in &lines {
            for p in points {
                let up = (140.0 - p[1]) / 120.0;
                let t = 0.125 + 0.5 * if flip { 1.0 - up } else { up };
                let e = axes.value(1, [0.5, t]);
                let slope = (axes.value(1, [0.5, t + 1e-6]) - e) / 1e-6 * 0.5 / 120.0;
                let off = ((e - level) / slope).abs();
                assert!(off < 1e-3, "a line {off} points off its level");
            }
        }
    }

    #[test]
    fn a_line_is_drawn_where_the_chart_has_its_level() {
        check_drawn(false, false);
        check_drawn(true, false);
        rejects("the figure upside down", || check_drawn(false, true));
    }

    /// Pass criterion: panned by a quarter of the figure before any new pass, the drawn points move by exactly that
    /// quarter, within a millionth of a point; and the levels of the counted set, held, are the same after the new pass
    /// at rest, where `follow_view` has them move.
    /// Control: a set that follows the view.
    fn check_pan(follow: bool) {
        let mut sets = sets();
        sets[1].follow_view = follow;
        let (from, to) = (view([0.0, 0.25], 0.5), view([0.0, 0.375], 0.5));
        let mut contours = Contours::default();
        settle(&mut contours, false, &sets, &from);
        let before = contours.lines(&sets[1], Some(&from), (clip(), SPAN));
        let moved = contours.lines(&sets[1], Some(&to), (clip(), SPAN));
        assert!(!before.is_empty());
        for (a, b) in before.iter().zip(&moved) {
            for (p, q) in a.1.iter().zip(&b.1) {
                assert!((q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1] - 30.0).abs() < 1e-6);
            }
        }
        settle(&mut contours, false, &sets, &to);
        let after = levels_of(&contours.lines(&sets[1], Some(&to), (clip(), SPAN)));
        for level in &after {
            assert!(
                levels_of(&before).contains(level),
                "a pan moved the levels to {after:?}"
            );
        }
    }

    #[test]
    fn a_pan_moves_the_lines_and_not_their_levels() {
        check_pan(false);
        rejects("a set that follows the view", || check_pan(true));
    }

    /// Pass criterion: on a pane half as wide again as the picture, the lines reach both sides of the picture within a
    /// point and pass neither by more than a thousandth of one. Control: a pass over the whole pane.
    fn check_on_picture(whole_pane: bool) {
        let (sets, plane) = (sets(), view([0.25, 0.125], 0.5));
        let pane = (
            Rect::from_min_max(pos2(0.0, 20.0), pos2(300.0, 140.0)),
            [-0.25, 0.0, 1.25, 1.0],
        );
        let part = if whole_pane {
            pane
        } else {
            over_picture(pane, [0.0, 0.0, 1.0, 2.0]).unwrap()
        };
        let ctx = egui::Context::default();
        let mut contours = Contours::default();
        let begun = Instant::now();
        loop {
            contours.step(&ctx, true, &sets, Some(&plane), part);
            if !contours.busy() {
                break;
            }
            assert!(begun.elapsed() < Duration::from_secs(60), "never at rest");
        }
        let lines = contours.lines(&sets[0], Some(&plane), pane);
        let xs = || lines.iter().flat_map(|l| &l.1).map(|p| p[0]);
        let (low, high) = (
            xs().fold(f64::INFINITY, f64::min),
            xs().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(
            low < 51.0 && high > 249.0,
            "the lines stop at {low} and {high}"
        );
        assert!(
            low > 50.0 - 1e-3 && high < 250.0 + 1e-3,
            "the lines run past the picture, to {low} and {high}"
        );
    }

    #[test]
    fn lines_stop_where_the_picture_does() {
        check_on_picture(false);
        rejects("a pass over the whole pane", || check_on_picture(true));
        let pane = (clip(), SPAN);
        assert_eq!(over_picture(pane, SPAN), Some(pane));
        assert_eq!(over_picture(pane, [1.0, 0.0, 2.0, 1.0]), None);
    }

    /// Pass criterion: a counted set hidden, the view panned with the other set drawn, and the set shown again has the
    /// range it had, exactly. Control: the held ranges dropped while it is hidden.
    fn check_hide_and_show(forget: bool) {
        let mut sets = sets();
        let (from, to) = (view([0.0, 0.25], 0.5), view([0.0, 0.375], 0.5));
        let mut contours = Contours::default();
        settle(&mut contours, false, &sets, &from);
        let held = contours.held.of_sets(&sets, &from.anchor)[1];
        assert!(held.is_some());
        sets[1].visible = false;
        settle(&mut contours, false, &sets, &to);
        if forget {
            contours.held.0.clear();
        }
        sets[1].visible = true;
        settle(&mut contours, false, &sets, &to);
        assert_eq!(contours.held.of_sets(&sets, &to.anchor)[1], held);
    }

    #[test]
    fn a_set_hidden_and_shown_keeps_its_levels() {
        check_hide_and_show(false);
        rejects("the held ranges dropped", || check_hide_and_show(true));
    }

    /// Pass criterion: over 40 frames that each move the view, some pass finishes and draws lines; and the view at rest
    /// then settles. Control: every pass dropped when the view moves.
    fn check_drag(drop: bool) {
        let sets = sets();
        let ctx = egui::Context::default();
        let mut contours = Contours::default();
        let mut finished = 0;
        for k in 0..40 {
            let plane = view([0.0, 0.25 + 1e-3 * f64::from(k)], 0.5);
            if drop {
                contours.stop();
            }
            contours.step(&ctx, false, &sets, Some(&plane), (clip(), SPAN));
            finished += usize::from(contours.done.as_ref().is_some_and(|d| !d.rest));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(finished > 0, "no lines while the view moves");
        settle(&mut contours, false, &sets, &view([0.0, 0.3], 0.5));
    }

    #[test]
    fn a_steady_drag_still_draws_lines() {
        check_drag(false);
        rejects("a pass dropped at every move", || check_drag(true));
    }

    /// Pass criterion: frames run only when one is asked for bring the lines of a still view to rest, in at most eight.
    /// Control: the passes wake another context.
    fn check_wakes(woken: bool) {
        let ctx = egui::Context::default();
        let (asked, asks) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            let _ = asked.send(());
        });
        let (sets, plane) = (sets(), view([0.0, 0.0], 1.0));
        let waker = if woken {
            ctx.clone()
        } else {
            egui::Context::default()
        };
        let frame = || {
            ctx.run_ui(Default::default(), |_| {})
                .textures_delta
                .clear()
        };
        // The context's own first frames ask for another whatever is drawn.
        for _ in 0..3 {
            frame();
        }
        while asks.try_recv().is_ok() {}
        let mut contours = Contours::default();
        for _ in 0..8 {
            contours.update(&waker, &sets, Some(&plane), (clip(), SPAN));
            if !contours.busy() {
                return;
            }
            asks.recv_timeout(Duration::from_secs(10))
                .expect("no frame is asked for");
            frame();
        }
        panic!("eight frames and not at rest");
    }

    #[test]
    fn a_finished_pass_asks_for_its_frame() {
        check_wakes(true);
        rejects("another context woken", || check_wakes(false));
    }

    /// Pass criterion: with every set hidden, and with no chart, nothing is waited for and nothing is drawn.
    /// Control: the sets shown.
    fn check_hidden(shown: bool) {
        let mut sets = sets();
        for set in &mut sets {
            set.visible = shown;
        }
        let ctx = egui::Context::default();
        let plane = view([0.0, 0.0], 1.0);
        let mut contours = Contours::default();
        contours.step(&ctx, false, &sets, Some(&plane), (clip(), SPAN));
        assert!(!contours.busy(), "a hidden set is waited for");
        contours.step(&ctx, false, &sets, None, (clip(), SPAN));
        assert!(!contours.busy(), "a side with no chart is waited for");
        assert!(contours.lines(&sets[0], None, (clip(), SPAN)).is_empty());
    }

    #[test]
    fn hidden_sets_are_not_waited_for() {
        check_hidden(false);
        rejects("the sets shown", || check_hidden(true));
    }

    /// Pass criterion: a pan and a zoom of the plane is the same chart; a tilt and another chart are not.
    /// Control: any two keys taken as one chart.
    fn check_same(same: &dyn Fn(&SimConfig, &SimConfig) -> bool) {
        let mut a = Preset::LzEnergy.sim();
        a.plane = Plane {
            z0: [0.0; 8],
            q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        let mut panned = a.clone();
        panned.plane.z0[0] = 0.25;
        panned.plane.q1[0] = 0.5;
        panned.plane.q2[1] = 0.5;
        assert!(same(&a, &panned), "a pan is the same chart");
        let mut tilted = a.clone();
        tilted.plane.q1[2] = 0.5;
        assert!(!same(&a, &tilted), "a tilt is another chart");
        let mut other = Preset::FreeFall.sim();
        other.plane = a.plane.clone();
        assert!(!same(&a, &other), "another chart");
    }

    #[test]
    fn a_held_level_belongs_to_its_chart() {
        check_same(&same_chart);
        rejects("any two keys", || check_same(&|_, _| true));
    }

    /// Pass criterion: a stepped pass whose time is up at every look still ends, in at least ten times as many frames as
    /// its grid has rows once its set has many levels, so the solving is shared out too; with the lines of a pass run
    /// at once. Control: the solving done in the frame the grid is.
    fn check_shared_out(at_once: bool) {
        let mut sets = vec![sets().remove(1)];
        sets[0].levels = Levels::Count(60);
        let plane = view([0.0, 0.0], 1.0);
        let key = Key {
            rect: span_rect(&plane.map, SPAN),
            plane,
            size: [40, 24],
            sets: sets.iter().map(Traced::of).collect(),
        };
        let pass = || Pass::new(key.clone(), true, sets.clone(), vec![None]);
        let mut whole = pass();
        assert!(whole.run(None, NODES, &|| true));
        let mut stepped = pass();
        let mut frames = 0;
        loop {
            frames += 1;
            let looks = AtomicUsize::new(0);
            let grid_done = stepped.evaluation.is_done();
            // One look answered yes, as the first of a frame is.
            let more = || (at_once && grid_done) || looks.fetch_add(1, Ordering::Relaxed) == 0;
            if stepped.run(None, NODES, &more) {
                break;
            }
        }
        assert_eq!(whole.finish().lines, stepped.finish().lines);
        assert!(frames >= 10 * 24, "the pass took {frames} frames");
    }

    #[test]
    fn the_lines_are_solved_a_share_a_frame() {
        check_shared_out(false);
        rejects("the lines solved in one frame", || check_shared_out(true));
    }

    /// Pass criterion: however many sets are drawn, one to every primitive's, a look at the time comes at least every
    /// `4 * NODES` evaluations of an expression, and some node is evaluated between two. Control: the same nodes for any
    /// number of sets.
    fn check_nodes_a_look(nodes: &dyn Fn(usize) -> usize) {
        for sets in 1..=2 * engine::contours::primitives().count() {
            let n = nodes(sets);
            assert!(n >= 1, "{sets} sets never get on");
            assert!(n * sets <= 4 * NODES, "{sets} sets read {n} nodes a look");
        }
        assert_eq!(nodes(1), NODES);
    }

    #[test]
    fn many_sets_share_out_the_nodes_of_a_look() {
        check_nodes_a_look(&nodes_a_look);
        rejects("the same nodes for any number of sets", || {
            check_nodes_a_look(&|_| NODES)
        });
    }

    /// Pass criterion: a pass with all the time it wants has its lines after one frame and is finished in the next, not in
    /// the same one. Control: finished as soon as it is solved.
    fn check_finished_apart(step: &dyn Fn(&mut Pass) -> bool) {
        let sets = sets();
        let plane = view([0.0, 0.0], 1.0);
        let key = Key {
            rect: span_rect(&plane.map, SPAN),
            plane,
            size: [40, 24],
            sets: sets.iter().map(Traced::of).collect(),
        };
        let held = vec![None; sets.len()];
        let mut pass = Pass::new(key, true, sets, held);
        assert!(!step(&mut pass), "finished in the frame that solved it");
        assert!(step(&mut pass), "never finished");
        assert!(pass.finish().lines.iter().any(|l| !l.lines.is_empty()));
    }

    #[test]
    fn a_solved_pass_is_finished_in_a_frame_of_its_own() {
        check_finished_apart(&|pass| pass.step(NODES, &|| true));
        rejects("finished as soon as it is solved", || {
            check_finished_apart(&|pass| pass.run(None, NODES, &|| true))
        });
    }
}
