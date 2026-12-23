//! The browser build's membrane, natively: the messages as text, the two sides over them, the input's two transports and
//! the inspector's answer. Pass criteria, written before the runs; every comparison is exact.
//!
//! - **The wire loses nothing.** The contract's conformance suite passes on the GUI's side of the membrane with every call
//!   and every snapshot sent as text; each variant of an edit, and a snapshot with every part filled, NaN and infinity
//!   among its numbers, read back with the bits they had.
//! - **The snapshot's rate.** Over ten seconds of 60 Hz frames no two snapshots are under 100 ms apart, and the GUI reads
//!   one every frame. At least 80 are sent, so a host that sends none fails too.
//! - **A drag keeps its motion.** 60 frames of read, add 1, write end at exactly 60 on both sides.
//! - **A horizon carries its playhead at once.** Before the engine answers, the GUI shows the state the engine will.
//! - **The transports agree.** One script of gestures and edits, delivered through shared memory read at arbitrary moments
//!   and by messages, gives the engine the same edits with the same motion before each.
//! - **A snapshot is GUI-sized.** One with a legend past the limit goes without it, under the limit, and says so.
//! - **The inspector's answer is the trace.** Every field equal, bit for bit; a request no longer wanted ends incomplete.

use std::cell::RefCell;
use std::rc::Rc;

use engine::contract::conformance;
use engine::contract::interface::EngineInterface;
use engine::contract::legend::{
    ChartMark, ChartPicture, ChartShape, Legend, LegendEntry, LegendKey, SwatchStyle,
};
use engine::contract::log::{LogEntry, Severity, Source as LogSource};
use engine::contract::render_state::{
    Hover, Overlays, Palette, Playhead, RenderState, StainGraph, TimeAxisSpec,
};
use engine::contract::sample::{Sample, Start};
use engine::contract::set_field::{Edit, HistoryKey, RenderField, SetField, SimField};
use engine::contract::sim_config::{Collision, Horizon, Plane, SimConfig};
use engine::contract::snapshot::{LiveMemory, Snapshot};
use engine::contract::store::StateStore;
use engine::hover::{orbit_key, trace, HoverKey};
use engine::wasm::input::{Cell, Cells, Input, Motion, Posted, Shared, Source, SCALE};
use engine::wasm::inspector_entry::{answer, Answer, Inspected, Request};
use engine::wasm::membrane::{decode, encode, Call, Host, Remote, Update, SNAPSHOT_MAX_BYTES};
use validation::negative_control;

use crate::path_support;

fn sim() -> SimConfig {
    let unit = |k: usize| std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 });
    path_support::sim(Plane {
        z0: [0.1; 8],
        q1: unit(0),
        q2: unit(1),
    })
}

fn render() -> RenderState {
    RenderState {
        stain_graph: StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

fn store() -> StateStore {
    StateStore::new(sim(), render())
}

fn playhead(t: f64) -> SetField {
    SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t })),
        no_history: false,
    }
}

/// The cells of an edit numbered `n` with nothing else in them.
fn stamp(n: i32) -> Cells {
    let mut cells = Cells::default();
    cells[Cell::Version as usize] = 2 * n;
    cells[Cell::Edits as usize] = n;
    cells
}

/// Both sides of the membrane in one thread. Each call crosses as text, changed by `on_call`; a snapshot is posted and
/// taken in whenever the GUI's side reads one.
struct Loopback {
    host: Host<StateStore>,
    remote: Remote,
    sent: Rc<RefCell<Vec<String>>>,
    calls: i32,
    now: f64,
    on_call: fn(Call) -> Call,
}

impl Loopback {
    fn new(on_call: fn(Call) -> Call) -> Self {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let post = sent.clone();
        let mut engine = store();
        let first = engine.snapshot();
        Self {
            host: Host::new(engine, Posted::default()),
            remote: Remote::new(first, move |text| post.borrow_mut().push(text)),
            sent,
            calls: 0,
            now: 0.0,
            on_call,
        }
    }

    fn deliver(&mut self) {
        for text in self.sent.take() {
            self.calls += 1;
            let call = (self.on_call)(decode(&text).expect("a call"));
            let text = encode(&call).expect("a call");
            self.host
                .receive(stamp(self.calls), &text, |_, _| {})
                .expect("a call the engine takes");
        }
    }
}

impl EngineInterface for Loopback {
    fn set_field(&mut self, edit: SetField) {
        self.remote.set_field(edit);
    }
    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        self.remote.set_field_under(edit, key);
    }
    fn end_key(&mut self, key: HistoryKey) {
        self.remote.end_key(key);
    }
    fn snapshot(&mut self) -> Snapshot {
        self.deliver();
        self.now += 1000.0;
        let text = self.host.post(self.now).expect("a snapshot").expect("due");
        self.remote
            .receive(&text)
            .expect("a snapshot the GUI takes");
        self.remote.snapshot()
    }
    fn undo(&mut self) {
        self.remote.undo();
    }
    fn redo(&mut self) {
        self.remote.redo();
    }
}

fn check_conformance(on_call: fn(Call) -> Call) {
    let ran = conformance::run(|| Loopback::new(on_call)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ran.len(), conformance::CASES.len());
}

#[test]
fn membrane_passes_the_conformance_suite() {
    check_conformance(|c| c);
}

negative_control!(
    membrane_passes_the_conformance_suite,
    "a membrane that loses the history key of an edit",
    expected = "conformance case `edits_under_one_key_are_one_entry` failed",
    check_conformance(|c| match c {
        Call::SetFieldUnder { edit, .. } => Call::SetField(edit),
        other => other,
    })
);

/// One edit of every variant. A new variant does not compile here until it is added.
fn every_edit() -> Vec<Edit> {
    let s = sim();
    let sims = [
        SimField::Z0([0.1, -0.2, 1e-300, 1.0 / 3.0, 5e-324, f64::MAX, -1.0, 7.0]),
        SimField::Basis {
            q1: [1.0 / 7.0; 8],
            q2: [-1.0 / 9.0; 8],
        },
        SimField::Lock(s.lock.clone()),
        SimField::Chart(s.chart.clone()),
        SimField::Window(s.chart.window),
        SimField::Horizon(s.horizon.clone()),
        SimField::Collision(Collision {
            r_coll: 1.0 / 700.0,
        }),
        SimField::Escape(s.escape.clone()),
        SimField::Integrator(s.integrator),
        SimField::Quality(s.quality.clone()),
        SimField::SliceFrame {
            frame: s.slice.frame,
            basis: Some(([0.25; 8], [0.5; 8])),
        },
        SimField::Links(s.links.clone()),
    ];
    let renders = [
        RenderField::Playhead(Playhead { t: 1.0 / 3.0 }),
        RenderField::Overlays(Overlays::off()),
        RenderField::Hover(Hover {
            at: Some([0.3, 0.7]),
        }),
        RenderField::StainGraph(StainGraph::new()),
        RenderField::DebugView(true),
        RenderField::TimeAxis(None),
        RenderField::TimeAxis(Some(TimeAxisSpec {
            time_vertical: true,
            ic_axis: "z_α".into(),
            t_lo: 0.1,
            t_hi: 40.0,
            log: true,
            rows: 64,
        })),
    ];
    for f in &sims {
        match f {
            SimField::Z0(_)
            | SimField::Basis { .. }
            | SimField::Lock(_)
            | SimField::Chart(_)
            | SimField::Window(_)
            | SimField::Horizon(_)
            | SimField::Collision(_)
            | SimField::Escape(_)
            | SimField::Integrator(_)
            | SimField::Quality(_)
            | SimField::SliceFrame { .. }
            | SimField::Links(_) => {}
        }
    }
    for f in &renders {
        match f {
            RenderField::Playhead(_)
            | RenderField::Overlays(_)
            | RenderField::Hover(_)
            | RenderField::StainGraph(_)
            | RenderField::DebugView(_)
            | RenderField::TimeAxis(_) => {}
        }
    }
    let sims = sims.into_iter().map(Edit::Sim);
    sims.chain(renders.into_iter().map(Edit::Render)).collect()
}

/// Each edit through text, `on_text` in between, equal to what was sent. Compared by its debug form, which writes a float
/// to its shortest exact digits.
fn check_edits(on_text: fn(String) -> String) {
    for (k, edit) in every_edit().into_iter().enumerate() {
        let call = Call::SetFieldUnder {
            edit: SetField {
                edit,
                no_history: k % 2 == 0,
            },
            key: HistoryKey(u64::MAX - k as u64),
        };
        let text = on_text(encode(&call).expect("an edit"));
        let back: Call = decode(&text).expect("an edit");
        assert_eq!(
            format!("{back:?}"),
            format!("{call:?}"),
            "an edit changed on the way"
        );
    }
}

#[test]
fn membrane_carries_every_edit() {
    check_edits(|t| t);
}

negative_control!(
    membrane_carries_every_edit,
    "one digit of a coordinate changed on the way",
    expected = "an edit changed on the way",
    check_edits(|t| t.replace("0.3333333333333333", "0.3333333333333334"))
);

/// A picture `size` across and down.
fn picture(size: [usize; 2]) -> ChartPicture {
    ChartPicture {
        shape: ChartShape::Sphere,
        size,
        texels: (0..size[0] * size[1])
            .map(|k| [k as u8, (k >> 8) as u8, 255])
            .collect(),
    }
}

fn chart_key(size: [usize; 2]) -> LegendKey {
    LegendKey::Chart {
        title: "State map".into(),
        picture: picture(size),
        mark: Some(ChartMark::At {
            at: [0.25, f64::NAN],
            inside: false,
            readout: "here".into(),
        }),
    }
}

/// A start with the numbers a text loses first.
const START: Start = Start {
    m: [1.0 / 3.0, 0.1, 5e-324],
    r: [[-0.0, 0.0], [f64::MAX, f64::MIN_POSITIVE], [1e21, -1e-7]],
    p: [[f64::NAN, f64::INFINITY], [0.1 + 0.2, -1.0], [1e16, 0.7]],
    degenerate: Some(4),
};

/// A kept orbit is marched from the start its sample carries, on whichever side of the membrane it was kept: every
/// number arrives bit for bit, and the degenerate reason with it.
fn check_start(on_way: fn(Start) -> Start) {
    let back: Start = decode(&encode(&on_way(START)).expect("a start")).expect("a start");
    let bits = |s: &Start| {
        let all =
            s.m.iter()
                .chain(s.r.as_flattened())
                .chain(s.p.as_flattened());
        all.map(|x| x.to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(bits(&back), bits(&START), "a start changed on the way");
    for why in kernel::decode::degenerate::ALL {
        let sent = Start::new(&START.ic(), Some(why));
        let back: Start = decode(&encode(&sent).expect("a start")).expect("a start");
        assert_eq!(back.degenerate(), Some(why), "a reason changed on the way");
    }
}

#[test]
fn membrane_carries_a_start_bit_for_bit() {
    check_start(|s| s);
}

negative_control!(
    membrane_carries_a_start_bit_for_bit,
    "a start narrowed to f32",
    expected = "a start changed on the way",
    check_start(|mut s| {
        s.m = s.m.map(|x| f64::from(x as f32));
        s
    })
);

/// A snapshot with every part filled.
fn full() -> Snapshot {
    let mut snapshot = store().snapshot();
    snapshot.frame.frame_ms = Some(16.7);
    snapshot.frame.fps = Some(f64::INFINITY);
    snapshot.frame.quad_count = Some(u64::MAX);
    snapshot.frame.live_memory = Some(LiveMemory {
        heap_bytes: (1 << 53) + 1,
        gpu_bytes: 3,
    });
    snapshot.log = vec![LogEntry {
        severity: Severity::Warn,
        at: 1_790_000_000_123,
        source: LogSource::Stain,
        message: "a \"quoted\" line\n".into(),
    }];
    snapshot.legend = Legend {
        keys: vec![
            LegendKey::Categorical {
                title: "outcome".into(),
                entries: vec![LegendEntry {
                    label: "bounded".into(),
                    swatch: SwatchStyle::Flat([1, 2, 3]),
                    share: f64::NAN,
                    count: Some(4),
                }],
            },
            LegendKey::Number {
                title: "d_min".into(),
                range: "[0, 1]".into(),
                unit: None,
                not_set: Some("∞ not set".into()),
            },
            LegendKey::Ramp {
                title: "t_end".into(),
                lo: 0.0,
                hi: f64::INFINITY,
                lo_note: String::new(),
                hi_note: String::new(),
                samples: vec![[9, 8, 7]],
            },
            chart_key([3, 2]),
        ],
    };
    snapshot.sample = Some(Sample {
        at: [0.5, 0.25],
        ic: [1.0 / 3.0; 8],
        start: START,
        fate: Some("escape body 1".into()),
        t_end: None,
        ftle: Some(f64::NAN),
        e0: -1.0 / 7.0,
        f2_word: "ab".into(),
        substeps: 1 << 60,
        min_separation: f64::INFINITY,
        energy_drift: f64::NEG_INFINITY,
        path_t: 3.0,
        shape: vec![[f64::NAN, 1.0]],
        bodies: [vec![[1.0, 2.0]], Vec::new(), vec![[3.0, f64::NAN]]],
    });
    snapshot
}

fn check_snapshot(on_text: fn(String) -> String) {
    let update = Update {
        calls: u32::MAX,
        snapshot: full(),
    };
    let back: Update = decode(&on_text(encode(&update).expect("a snapshot"))).expect("a snapshot");
    assert_eq!(
        format!("{back:?}"),
        format!("{update:?}"),
        "a snapshot changed on the way"
    );
}

#[test]
fn membrane_carries_a_full_snapshot() {
    check_snapshot(|t| t);
}

negative_control!(
    membrane_carries_a_full_snapshot,
    "a NaN written as null, as serde_json does, which an optional number reads as none",
    expected = "a snapshot changed on the way",
    check_snapshot(|t| t.replace("\"ftle\":\"NaN\"", "\"ftle\":null"))
);

/// Ten seconds of 60 Hz frames, `now` read as `clock` gives it: when each snapshot was posted. The GUI reads the state
/// every frame.
fn check_rate(clock: fn(u32) -> f64) {
    let mut host = Host::new(store(), Posted::default());
    let first = host.engine().snapshot();
    let mut remote = Remote::new(first, |_| {});
    let mut posted = Vec::new();
    for frame in 0..600 {
        let at = f64::from(frame) * 1000.0 / 60.0;
        host.engine().set_field(playhead(at));
        if let Some(text) = host.post(clock(frame)).expect("a snapshot") {
            posted.push(at);
            remote.receive(&text).expect("a snapshot");
        }
        let shown = remote.snapshot().render.playhead.t;
        assert_eq!(Some(&shown), posted.last(), "the last snapshot is drawn");
    }
    let least = posted
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f64::INFINITY, f64::min);
    assert!(least >= 100.0 - 1e-6, "two snapshots {least} ms apart");
    assert!(posted.len() >= 80, "only {} snapshots", posted.len());
    println!(
        "{} snapshots in 10 s, {least} ms apart at least",
        posted.len()
    );
}

#[test]
fn snapshot_rate() {
    check_rate(|frame| f64::from(frame) * 1000.0 / 60.0);
}

negative_control!(
    snapshot_rate,
    "a clock that jumps a second a frame, so every frame's snapshot is due",
    expected = "two snapshots 16.6",
    check_rate(|frame| f64::from(frame) * 1000.0)
);

/// Sixty frames, each of which reads the playhead, adds 1 and writes it, the engine taking the edits in as they come and
/// posting when due. `shown` reads the GUI's state.
fn check_drag(shown: fn(&mut Remote, &Snapshot) -> f64) {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let post = sent.clone();
    let mut host = Host::new(store(), Posted::default());
    let mut last = host.engine().snapshot();
    let mut remote = Remote::new(last.clone(), move |text| post.borrow_mut().push(text));
    let mut calls = 0;
    for frame in 0..60 {
        let t = shown(&mut remote, &last);
        remote.set_field(playhead(t + 1.0));
        // The engine is one frame behind.
        let due = host
            .post(f64::from(frame) * 1000.0 / 60.0)
            .expect("a snapshot");
        if let Some(text) = due {
            last = decode::<Update>(&text).expect("a snapshot").snapshot;
            remote.receive(&text).expect("a snapshot");
        }
        for text in sent.take() {
            calls += 1;
            host.receive(stamp(calls), &text, |_, _| {})
                .expect("an edit");
        }
    }
    assert_eq!(host.engine().render().playhead.t, 60.0, "motion was lost");
    assert_eq!(remote.snapshot().render.playhead.t, 60.0);
}

#[test]
fn remote_drag_keeps_its_motion() {
    check_drag(|remote, _| remote.snapshot().render.playhead.t);
}

negative_control!(
    remote_drag_keeps_its_motion,
    "a GUI that reads only the last snapshot",
    expected = "motion was lost",
    check_drag(|_, last| last.render.playhead.t)
);

/// The state the GUI shows after a horizon is lowered or raised under a playhead at rest on it, the edit not answered,
/// against the engine's after the same edit.
fn check_shown_ahead(shown: fn(Snapshot) -> Snapshot) {
    for t in [2.0, 400.0] {
        let edit = SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
            no_history: false,
        };
        let mut engine = store();
        engine.set_field(playhead(engine.sim().horizon.t));
        let mut remote = Remote::new(engine.snapshot(), |_| {});
        remote.set_field(edit.clone());
        engine.set_field(edit);
        let ahead = shown(remote.snapshot());
        let then = engine.snapshot();
        assert_eq!(ahead.sim, then.sim);
        assert_eq!(
            ahead.render, then.render,
            "the playhead before the engine answers"
        );
    }
}

#[test]
fn remote_shows_a_horizon_as_the_engine_will() {
    check_shown_ahead(|shown| shown);
}

negative_control!(
    remote_shows_a_horizon_as_the_engine_will,
    "a GUI that writes the horizon alone",
    expected = "the playhead before the engine answers",
    check_shown_ahead(|mut shown| {
        shown.render.playhead.t = store().sim().horizon.t;
        shown
    })
);

/// The page's end of the cells: what `web/skeleton/input.js` writes.
#[derive(Clone, Default)]
struct Page {
    cells: Cells,
    totals: [f64; Cell::COUNT],
}

impl Page {
    fn write(&mut self, changes: &[(Cell, f64)]) {
        for (cell, by) in changes {
            let at = *cell as usize;
            self.totals[at] += by * SCALE;
            // As JavaScript's `| 0`: modulo 2^32.
            self.cells[at] = self.totals[at].round() as i64 as i32;
        }
        self.cells[Cell::Version as usize] = self.cells[Cell::Version as usize].wrapping_add(2);
    }

    fn edit(&mut self) -> Cells {
        self.cells[Cell::Edits as usize] += 1;
        self.write(&[]);
        self.cells
    }
}

/// What the engine was given, the motion summed between edits.
#[derive(Debug, Default, PartialEq)]
struct Given {
    edits: Vec<(Motion, f64)>,
    motion: Motion,
}

impl Given {
    fn moved(&mut self, m: Motion) {
        let sum = &mut self.motion;
        sum.pan = [sum.pan[0] + m.pan[0], sum.pan[1] + m.pan[1]];
        sum.tilt = [sum.tilt[0] + m.tilt[0], sum.tilt[1] + m.tilt[1]];
        sum.zoom += m.zoom;
        (sum.pointer, sum.buttons) = (m.pointer, m.buttons);
    }
}

/// A user's script: gestures with an edit every seventh step, the edits' messages arriving `lag` steps late, a frame of
/// the engine's every `every` steps. Shared memory shows the page's newest state at once; a posted state is a message in
/// line with the edits. `count_edits` false hides the edits still on their way from the reader.
fn given(shared: bool, lag: usize, every: usize, count_edits: bool) -> Given {
    enum Message {
        Edit(Cells, f64),
        State(Cells),
    }
    let memory = Rc::new(RefCell::new(Cells::default()));
    let view = memory.clone();
    let posted = Posted::default();
    let post = posted.post();
    let mut source: Box<dyn Source> = if shared {
        Box::new(Shared::new(move |i| view.borrow()[i]))
    } else {
        Box::new(posted)
    };
    let mut page = Page::default();
    let mut input = Input::default();
    let mut received = 0;
    let mut given = Given::default();
    let mut line: std::collections::VecDeque<(usize, Message)> = Default::default();
    // Past the script's end, the messages still on their way arrive.
    for step in 0..400 {
        if step < 300 {
            let d = f64::from(step as u32 % 11) - 4.5;
            // Large enough that the pan's total wraps.
            page.write(&[
                (Cell::PanX, 900.0 + d),
                (Cell::PanY, -d),
                (Cell::Zoom, d / 64.0),
                (Cell::TiltX, d),
                (Cell::TiltY, 0.5),
            ]);
            if step % 7 == 6 {
                line.push_back((step + lag, Message::Edit(page.edit(), step as f64)));
            }
            *memory.borrow_mut() = page.cells;
            if !shared {
                line.push_back((step + lag, Message::State(page.cells)));
            }
        }
        while line.front().is_some_and(|(at, _)| *at <= step) {
            match line.pop_front().map(|(_, m)| m) {
                Some(Message::Edit(cells, value)) => {
                    received = cells[Cell::Edits as usize];
                    if let Some(m) = input.advance(cells, received) {
                        given.moved(m);
                    }
                    let before = std::mem::take(&mut given.motion);
                    given.edits.push((before, value));
                }
                Some(Message::State(cells)) => post.put(cells),
                None => {}
            }
        }
        if step % every == 0 {
            let known = if count_edits { received } else { i32::MAX };
            if let Some(m) = source.newest().and_then(|c| input.advance(c, known)) {
                given.moved(m);
            }
        }
    }
    given
}

fn check_transports(count_edits: bool) {
    let want = given(false, 0, 1, true);
    assert_eq!(want.edits.len(), 42);
    for lag in [0, 1, 3, 9] {
        for every in [1, 2, 5] {
            for shared in [true, false] {
                assert_eq!(
                    given(shared, lag, every, count_edits),
                    want,
                    "shared {shared}, messages {lag} late, a frame every {every}"
                );
            }
        }
    }
}

#[test]
fn transports_equal() {
    check_transports(true);
}

negative_control!(
    transports_equal,
    "input that follows an edit applied before the edit has come",
    expected = "shared true, messages 3 late",
    check_transports(false)
);

/// A state half written is not read, and what it held arrives with the next: `whole` is the version the page leaves while
/// it writes.
fn check_torn(writing: i32) {
    let memory = Rc::new(RefCell::new(Cells::default()));
    let view = memory.clone();
    let mut source = Shared::new(move |i| view.borrow()[i]);
    let mut input = Input::default();
    memory.borrow_mut()[Cell::PanX as usize] = SCALE as i32;
    memory.borrow_mut()[Cell::Version as usize] = writing;
    let read = source.newest().and_then(|c| input.advance(c, 0));
    assert_eq!(read, None, "a state half written was read");
    memory.borrow_mut()[Cell::PanY as usize] = 2 * SCALE as i32;
    memory.borrow_mut()[Cell::PointerY as usize] = -SCALE as i32;
    memory.borrow_mut()[Cell::Buttons as usize] = 0b101;
    memory.borrow_mut()[Cell::Version as usize] = 4;
    let read = source.newest().and_then(|c| input.advance(c, 0));
    let want = Motion {
        pointer: Some([0.0, -1.0]),
        buttons: 0b10,
        pan: [1.0, 2.0],
        ..Motion::default()
    };
    assert_eq!(read, Some(want));
}

#[test]
fn shared_input_is_never_torn() {
    check_torn(3);
}

negative_control!(
    shared_input_is_never_torn,
    "a page that does not mark its writing",
    expected = "a state half written was read",
    check_torn(2)
);

/// 60 Hz frames, the first snapshot's text 85 ms in the writing and the others' 1 ms: the posts are a period apart. The
/// engine is told of each post where `told`.
fn check_slow_write(told: bool) {
    let mut host = Host::new(store(), Posted::default());
    let mut posts: Vec<f64> = Vec::new();
    let mut now = 0.0;
    for _ in 0..60 {
        if host.post(now).expect("a snapshot").is_some() {
            now += if posts.is_empty() { 85.0 } else { 1.0 };
            posts.push(now);
            if told {
                host.posted(now);
            }
        }
        now += 1000.0 / 60.0;
    }
    let gaps = posts.windows(2).map(|w| w[1] - w[0]);
    let least = gaps.fold(f64::INFINITY, f64::min);
    println!("{} posts, {least:.1} ms apart at least", posts.len());
    assert!(posts.len() >= 5, "only {} posts", posts.len());
    assert!(least >= 100.0 - 1e-6, "two posts {least:.1} ms apart");
}

#[test]
fn snapshot_slow_to_write_keeps_the_period() {
    check_slow_write(true);
}

negative_control!(
    snapshot_slow_to_write_keeps_the_period,
    "the period counted from the frame's start",
    expected = "two posts",
    check_slow_write(false)
);

/// Shared memory that arrives after an edit and a post: the edit stands, and the next post is a period after. The engine
/// is kept, or opened again.
fn check_late_memory(kept: bool) {
    let mut host = Host::new(store(), Posted::default());
    host.engine().set_field(playhead(3.0));
    assert!(host.post(0.0).expect("a snapshot").is_some());
    host.posted(0.0);
    if !kept {
        host = Host::new(store(), Posted::default());
    }
    host.read_from(Shared::new(|i| stamp(0)[i]));
    let early = host.post(50.0).expect("a snapshot");
    assert!(early.is_none(), "posted 50 ms after the last");
    let text = host.post(100.0).expect("a snapshot").expect("due");
    let Update { snapshot, .. } = decode(&text).expect("a snapshot");
    assert_eq!(snapshot.render.playhead.t, 3.0);
}

#[test]
fn shared_memory_arriving_late_keeps_the_engine() {
    check_late_memory(true);
}

negative_control!(
    shared_memory_arriving_late_keeps_the_engine,
    "a new engine for the shared memory",
    expected = "posted 50 ms after the last",
    check_late_memory(false)
);

/// A snapshot whose legend is a picture `side` square: whether it is kept.
fn check_size(side: usize) {
    let mut engine = store();
    engine.set_legend(Legend {
        keys: vec![chart_key([side, side])],
    });
    let mut host = Host::new(engine, Posted::default());
    let text = host.post(0.0).expect("a snapshot").expect("due");
    println!("a legend {side} square: {} bytes", text.len());
    assert!(text.len() <= SNAPSHOT_MAX_BYTES);
    let update: Update = decode(&text).expect("a snapshot");
    assert!(
        update.snapshot.legend.keys.is_empty(),
        "the legend was kept"
    );
    let line = update.snapshot.log.last().expect("a line that says so");
    assert_eq!(line.severity, Severity::Error);
}

#[test]
fn snapshot_past_its_size_goes_without_the_legend() {
    check_size(400);
}

negative_control!(
    snapshot_past_its_size_goes_without_the_legend,
    "the legend the app draws, 96 square, which fits",
    expected = "the legend was kept",
    check_size(96)
);

/// A snapshot with no legend and no sample whose log is `entries` lines of 1,000 bytes. Past the limit it is still
/// within it when posted, with the whole state, the newest lines in order and one that says how many are gone.
fn check_long_log(entries: usize) {
    let mut store = store();
    for n in 0..entries {
        store.log(Severity::Info, LogSource::App, format!("{n:01000}"));
    }
    let mut host = Host::new(store, Posted::default());
    let text = host.post(0.0).expect("a snapshot").expect("one is due");
    println!("a log of {entries} lines: {} bytes", text.len());
    assert!(text.len() <= SNAPSHOT_MAX_BYTES, "{} bytes", text.len());
    let Update { snapshot, .. } = decode(&text).expect("a snapshot");
    assert_eq!((snapshot.sim, snapshot.render), (sim(), render()));
    let mut log = snapshot.log;
    let said = log.pop().expect("a line that says so");
    assert_eq!(said.severity, Severity::Error, "nothing was left out");
    let gone = entries - log.len();
    assert!(gone > 0 && !log.is_empty(), "{gone} of {entries} gone");
    assert!(
        said.message.contains(&format!("{gone} log entries")),
        "{}",
        said.message
    );
    for (n, entry) in log.iter().enumerate() {
        assert_eq!(entry.message, format!("{:01000}", gone + n));
    }
}

#[test]
fn snapshot_past_its_size_drops_the_oldest_log_entries() {
    check_long_log(2000);
}

negative_control!(
    snapshot_past_its_size_drops_the_oldest_log_entries,
    "a log that fits",
    expected = "nothing was left out",
    check_long_log(100)
);

/// A state that alone is past the limit, one name in it `bytes` long, is refused and not posted.
fn check_state_size(bytes: usize) {
    let mut render = render();
    render.time_axis = Some(TimeAxisSpec {
        time_vertical: true,
        ic_axis: "x".repeat(bytes),
        t_lo: 0.0,
        t_hi: 1.0,
        log: false,
        rows: 1,
    });
    let mut host = Host::new(StateStore::new(sim(), render), Posted::default());
    let Err(refused) = host.post(0.0) else {
        panic!("the state was posted");
    };
    assert!(refused.0.contains("bytes"), "{refused}");
}

#[test]
fn snapshot_whose_state_is_past_its_size_is_refused() {
    check_state_size(SNAPSHOT_MAX_BYTES);
}

negative_control!(
    snapshot_whose_state_is_past_its_size_is_refused,
    "a state that fits",
    expected = "the state was posted",
    check_state_size(1000)
);

/// A snapshot refused for a time axis past the limit, then the axis cleared: the next is posted, with the line logged
/// before the refusal where `logs`.
fn check_after_refusal(logs: bool) {
    let axis = TimeAxisSpec {
        time_vertical: true,
        ic_axis: "x".repeat(SNAPSHOT_MAX_BYTES),
        t_lo: 0.0,
        t_hi: 1.0,
        log: false,
        rows: 1,
    };
    let mut start = render();
    start.time_axis = Some(axis);
    let mut engine = StateStore::new(sim(), start);
    if logs {
        engine.log(Severity::Warn, LogSource::App, "before".to_owned());
    }
    let mut host = Host::new(engine, Posted::default());
    assert!(host.post(0.0).is_err(), "the state was posted");
    // Not by an edit: the line it logs would hold the axis's name, and be dropped for its size.
    *host.engine() = store();
    let text = host.post(100.0).expect("a snapshot").expect("due");
    let Update { snapshot, .. } = decode(&text).expect("a snapshot");
    assert_eq!(snapshot.render, render());
    assert!(
        snapshot.log.iter().any(|e| e.message == "before"),
        "the line was lost"
    );
}

#[test]
fn snapshot_after_a_refusal_carries_its_log() {
    check_after_refusal(true);
}

negative_control!(
    snapshot_after_a_refusal_carries_its_log,
    "nothing logged before the refusal",
    expected = "the line was lost",
    check_after_refusal(false)
);

fn hover_key() -> HoverKey {
    let mut sim = sim();
    sim.horizon.t = 5.0;
    HoverKey {
        sim,
        size: [16, 16],
        texel: [5, 9],
        budget: None,
        gap: 0.002,
        view: [0.0, 0.0, 1.0, 1.0],
        start: None,
    }
}

/// The inspector asked for a kept orbit marches the orbit kept.
fn check_orbit_answer(on_way: fn(Request) -> Request) {
    let start = Start::new(&trace(&hover_key(), &|| false).expect("a trace").ic64, None);
    let mut key = orbit_key(&hover_key().sim, &start).expect("a key");
    key.budget = Some(1);
    let text = encode(&on_way(Request::new(1, &key))).expect("a request");
    let reply = answer(&text, &|| Some(1)).expect("an answer");
    let got = decode::<Answer>(&reply).expect("an answer").result;
    let want = Inspected::from(&trace(&key, &|| false).expect("a trace"));
    assert_eq!(got.expect("a trace").ic64, want.ic64, "another orbit");
}

#[test]
fn inspector_marches_a_kept_orbit_from_its_start() {
    check_orbit_answer(|r| r);
}

negative_control!(
    inspector_marches_a_kept_orbit_from_its_start,
    "a request without the start",
    expected = "another orbit",
    check_orbit_answer(|r| Request { start: None, ..r })
);

/// The request for [`hover_key`] answered while the page wants `wanted`, against the trace made here.
fn check_answer(id: u32, wanted: u32) {
    let key = hover_key();
    let text = encode(&Request::new(id, &key)).expect("a request");
    let reply = answer(&text, &|| Some(wanted)).expect("an answer");
    println!("the answer is {} bytes", reply.len());
    let reply: Answer = decode(&reply).expect("an answer");
    let want = Inspected::from(&trace(&key, &|| false).expect("a trace"));
    assert_eq!(reply.id, id);
    let got = reply.result.expect("a trace");
    assert!(got.complete, "the march was stopped");
    assert_eq!(format!("{got:?}"), format!("{want:?}"));
}

#[test]
fn inspector_answers_with_the_trace() {
    check_answer(7, 7);
}

negative_control!(
    inspector_answers_with_the_trace,
    "a request the page no longer wants",
    expected = "the march was stopped",
    check_answer(7, 8)
);
