//! The chart-domain skip (`engine::quadtree::domain`): the march's worker labels a quad wholly outside its chart's domain
//! and gives every other to the backend. Pass criteria, written before the runs:
//!
//! - **The rule on `(L_z, E)`.** With the `L_z` axis linear and `γ_K = 1` a point is feasible iff `v ≥ (2u − 1)²`. Over
//!   the level-3 cells of `[−⅛, 9/8]²` at 8 texels, the quads skipped are exactly those with no feasible texel; the
//!   cells hold at least one quad wholly outside, one wholly inside and one partly inside. Control: a quad judged by its
//!   middle texel.
//! - **A skipped quad's pixels carry the march's labels.** For quads outside the parabola on the start chart and at
//!   `γ_K = 1.5` (where a row below 0 has no real `K`), and outside `ν₀ ∈ (0, 1)` on the simplex leaned 60°, copies 0 and
//!   2, at landings 0, 3 and the horizon: the skipped body's outcomes, record bytes and read-side values are those the
//!   CPU's march and the survey's lanes deliver for the same request, and every outcome is `decode_failed`. Control: one
//!   texel's label over the whole quad.
//! - **A skipped quad's body holds no march's uniforms**, where the CPU's own march of it holds them. Control: the march's
//!   body for the skipped one.
//! - **A skip removes no system.** On every outcome preset, and on the first two criteria's charts, over the level-1
//!   cells of `[−1, 2]²` at 8 texels: no texel of a skipped quad decodes to a system, some quad is skipped, and some
//!   texel that `validate` refuses is a system all the same (else the control shows nothing). Control: a quad skipped
//!   wherever `validate` refuses all its texels.
//! - **A source never gives a skipped quad to its backend.** The second criterion's quads and one partly inside, copies 0
//!   and 2, through a threaded source at landings 0, 3, 5 on the checkerboard, 1 and the horizon in turn: the backend is
//!   asked for the partly inside quad and for no other, the source counts every other job skipped with no landing and
//!   no texel marched, and every delivery is bit for bit the CPU's march of that quad. Control: a source that gives its
//!   backend every quad.
//! - **A skipped quad costs its labels at every landing.** Each of the second criterion's quads through a threaded source
//!   and a stepped one, landings 1 and 2: both count it skipped, landing 1 has nothing before it and a time above 0,
//!   and landing 2's `before_ms` is at least landing 1's `rebuild_ms`. Control: sources that take a march standing
//!   nowhere as one begun now.
//! - **A backend that cannot be skipped is asked.** A quad outside the key's chart, through a threaded source: the survey
//!   under an escape rule it refuses delivers the refusal, and the backend that decodes the area and perimeter chart
//!   whatever the key names delivers its own field, not labels. Control: the same backends answering that they may be
//!   skipped.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::chart_batch::Backend;
use engine::checkerboard::Checker;
use engine::contract::sim_config::{
    ChartId, ChartTilt, EscapeRule, Horizon, Mapping, SimConfig, TiltMap,
};
use engine::field::{
    chart::Held, Cancel, Cpu, Field, FieldBackend, FieldError, Kept, Marcher, Stored,
};
use engine::field_service::Body;
use engine::outcome_presets::Preset;
use engine::quadtree::cache::{Cost, QuadKey, Source};
use engine::quadtree::gpu::{OnCpu, SurveyField};
#[cfg(feature = "controls")]
use engine::quadtree::march::Fault;
use engine::quadtree::march::{Stepped, Threaded};
use engine::quadtree::planner::{QuadSource, Request};
use engine::quadtree::{domain, Quad, QuadAddress};
use kernel::chart::construction::NU0;
use kernel::chart::ValidationResult;
use kernel::payload::STATE_DECODE_FAILED;
use validation::negative_control;

const N: usize = 8;

/// `(L_z, E)` with the `L_z` axis linear, at `gamma_k`.
fn linear_lz(gamma: f64) -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.mapping = [Mapping::Linear, Mapping::Warped];
    sim.horizon = Horizon::at(1.0);
    let ChartId::InvariantLe { gamma_k, .. } = &mut sim.chart.id else {
        panic!("not (L_z, E)")
    };
    *gamma_k = gamma;
    sim
}

/// The mass simplex leaned 60° both ways into `ν₀`.
fn leaned_simplex() -> SimConfig {
    let mut sim = Preset::RotatingSimplex.sim();
    sim.horizon = Horizon::at(1.0);
    let ChartId::MassSimplex { tilt, .. } = &mut sim.chart.id else {
        panic!("not the simplex")
    };
    *tilt = Some(ChartTilt {
        tau1: 60.0,
        tau2: 60.0,
        map: TiltMap::Lean,
        x: NU0,
        y: NU0,
        pivot: [0.5, 0.5],
    });
    sim
}

fn cells(level: i32, from: i32, to: i32) -> Vec<QuadAddress> {
    (from..to)
        .flat_map(|j| (from..to).map(move |i| QuadAddress { level, i, j }))
        .collect()
}

/// The request for copy `copy` of the quad at `address`, at `landing`.
fn request(sim: &SimConfig, address: QuadAddress, copy: u32, landing: Option<u32>) -> Request {
    let quad = Quad { address, n: N };
    Request {
        quad,
        sim: quad.sim(sim),
        key: QuadKey::of_copy(sim, &quad, Source::cpu(), copy).at_landing(landing),
        checker: None,
    }
}

/// The labelled body of `r`'s quad at its landing, where it is skipped.
fn skipped(r: &Request) -> Option<Stored> {
    domain::outside(&r.sim, r.quad.size(), r.copy()).map(|mut o| {
        o.to(r.landing(), &Cancel::new())
            .expect("a landing")
            .expect("not cancelled")
    })
}

/// Which of a quad's texels are feasible, from the parabola alone.
fn feasible(address: QuadAddress) -> Vec<bool> {
    let quad = Quad { address, n: N };
    (0..N * N)
        .map(|i| {
            let [u, v] = quad.sample(i % N, i / N);
            v >= (2.0 * u - 1.0) * (2.0 * u - 1.0)
        })
        .collect()
}

fn check_rule(skips: &dyn Fn(&Request) -> bool) {
    let all = cells(3, -1, 9);
    let sim = linear_lz(1.0);
    let skipped: HashSet<_> = all
        .iter()
        .copied()
        .filter(|&a| skips(&request(&sim, a, 0, None)))
        .collect();
    let (mut outside, mut inside, mut partly) = (0, 0, 0);
    for address in all {
        let inside_at = feasible(address);
        let none = inside_at.iter().all(|f| !f);
        match (none, inside_at.iter().all(|f| *f)) {
            (true, _) => outside += 1,
            (_, true) => inside += 1,
            _ => partly += 1,
        }
        assert_eq!(
            skipped.contains(&address),
            none,
            "{address:?}: skipped is not wholly outside"
        );
    }
    println!("(L_z, E) level 3: {outside} quads outside, {inside} inside, {partly} partly");
    assert!(
        outside > 0 && inside > 0 && partly > 0,
        "the cells do not hold all three kinds"
    );
}

#[test]
fn domain_skip_follows_the_parabola() {
    check_rule(&|r| skipped(r).is_some());
}

negative_control!(
    domain_skip_follows_the_parabola,
    "a quad judged by its middle texel",
    expected = "skipped is not wholly outside",
    check_rule(&|r| !feasible(r.quad.address)[N / 2 * N + N / 2])
);

/// Quads wholly outside their charts' domains.
fn outside_quads() -> [(&'static str, SimConfig, QuadAddress); 4] {
    let at = |level, i, j| QuadAddress { level, i, j };
    [
        ("(L_z, E)", linear_lz(1.0), at(3, 0, 0)),
        ("(L_z, E) below 0", linear_lz(1.5), at(3, 4, -1)),
        ("(L_z, E) warped γ", linear_lz(1.5), at(3, 7, 0)),
        ("leaned simplex", leaned_simplex(), at(1, 2, 2)),
    ]
}

fn check_labels(of: &dyn Fn(&Request) -> Option<Stored>) {
    for (name, sim, address) in outside_quads() {
        for copy in [0, 2] {
            for landing in [Some(0), Some(3), None] {
                let r = request(&sim, address, copy, landing);
                let skipped =
                    of(&r).unwrap_or_else(|| panic!("{name} at {address:?}: not skipped"));
                assert!(
                    skipped
                        .field
                        .outcomes
                        .iter()
                        .all(|o| o.state == STATE_DECODE_FAILED),
                    "{name}: a skipped texel is not decode_failed"
                );
                let survey = SurveyField::new(OnCpu);
                let backends: [(&str, &dyn FieldBackend); 2] =
                    [("the CPU's march", &Cpu), ("the survey", &survey)];
                for (who, backend) in backends {
                    let marched = backend
                        .stored_at(&r.sim, r.quad.size(), copy, landing, &Cancel::new())
                        .expect("a field")
                        .expect("not cancelled");
                    let what = format!("{name} copy {copy} landing {landing:?} against {who}");
                    assert_eq!(skipped.field, marched.field, "{what}: the labels differ");
                    assert_eq!(
                        skipped.bytes(),
                        marched.bytes(),
                        "{what}: the labels differ"
                    );
                    assert_eq!(skipped.read, marched.read, "{what}: the read side differs");
                }
            }
        }
    }
}

#[test]
fn domain_skip_body_is_the_marchs() {
    check_labels(&skipped);
}

negative_control!(
    domain_skip_body_is_the_marchs,
    "one texel's label over the whole quad",
    expected = "the labels differ",
    check_labels(&|r| {
        skipped(r).map(|mut s| {
            let (outcome, record) = (s.field.outcomes[0], s.records[0]);
            s.field.outcomes.fill(outcome);
            s.records.fill(record);
            s
        })
    })
);

fn check_unmarched(of: &dyn Fn(&Request) -> Option<Stored>) {
    for (name, sim, address) in outside_quads() {
        let r = request(&sim, address, 0, Some(3));
        assert!(marched(&r).echo.is_some(), "{name}: the march's are lost");
        let skipped = of(&r).unwrap_or_else(|| panic!("{name}: not skipped"));
        assert!(skipped.echo.is_none(), "{name}: uniforms no march received");
    }
}

/// The CPU's own march of `r`'s quad.
fn marched(r: &Request) -> Stored {
    Cpu.stored_at(&r.sim, r.quad.size(), r.copy(), r.landing(), &Cancel::new())
        .expect("a field")
        .expect("not cancelled")
}

#[test]
fn domain_skip_holds_no_uniforms() {
    check_unmarched(&skipped);
}

negative_control!(
    domain_skip_holds_no_uniforms,
    "the march's body for the skipped one",
    expected = "uniforms no march received",
    check_unmarched(&|r| Some(marched(r)))
);

/// What a quad's texels are: how many `validate` refuses, how many decode to a system, and how many are both.
#[derive(Clone, Copy, Debug, Default)]
struct Texels {
    refused: usize,
    systems: usize,
    refused_systems: usize,
    unrefused_labels: usize,
}

fn texels(r: &Request) -> Texels {
    let held = Held::of(&r.sim).expect("a chart");
    let marcher = Marcher::new(&r.sim, r.quad.size(), true).expect("a march");
    let mut out = Texels::default();
    for i in 0..marcher.len() {
        let refused =
            held.validate(marcher.uv(i), &r.sim).expect("a check") != ValidationResult::Valid;
        let d = marcher.decoded(i).expect("a decode");
        let finite = d.ic.r.iter().chain(&d.ic.p).flatten().chain(&d.ic.m);
        let system = d.degenerate.is_none() && finite.into_iter().all(|x| (*x as f32).is_finite());
        out.refused += usize::from(refused);
        out.systems += usize::from(system);
        out.refused_systems += usize::from(refused && system);
        out.unrefused_labels += usize::from(!refused && !system);
    }
    out
}

fn check_no_system_lost(skips: &dyn Fn(&Request) -> bool) {
    let mut charts: Vec<(String, SimConfig)> = Preset::ALL
        .iter()
        .map(|p| (p.id().to_owned(), p.sim()))
        .collect();
    charts.push(("(L_z, E), L_z linear".to_owned(), linear_lz(1.0)));
    charts.push(("(L_z, E), L_z linear, γ 1.5".to_owned(), linear_lz(1.5)));
    charts.push(("leaned simplex".to_owned(), leaned_simplex()));
    let (mut skipped, mut refused_systems) = (0, 0);
    let mut lost = Vec::new();
    for (name, sim) in charts {
        let (mut total, mut quads) = (Texels::default(), 0);
        for address in cells(1, -2, 4) {
            let r = request(&sim, address, 0, None);
            let t = texels(&r);
            total.refused += t.refused;
            total.systems += t.systems;
            total.refused_systems += t.refused_systems;
            total.unrefused_labels += t.unrefused_labels;
            if skips(&r) {
                quads += 1;
                if t.systems > 0 {
                    lost.push((name.clone(), address));
                }
            }
        }
        println!(
            "{name}: {quads} of 36 quads skipped; of {} texels {total:?}",
            36 * N * N
        );
        skipped += quads;
        refused_systems += total.refused_systems;
    }
    assert!(lost.is_empty(), "a skipped quad holds a system: {lost:?}");
    assert!(skipped > 0, "no quad is skipped");
    assert!(refused_systems > 0, "validate refuses no system");
}

#[test]
fn domain_skip_removes_no_system() {
    check_no_system_lost(&|r| skipped(r).is_some());
}

negative_control!(
    domain_skip_removes_no_system,
    "a quad skipped wherever validate refuses all its texels",
    expected = "a skipped quad holds a system",
    check_no_system_lost(&|r| texels(r).refused == N * N)
);

/// The CPU backend, recording the sim key of every quad it is asked for.
#[derive(Default)]
struct Recording(Mutex<Vec<SimConfig>>);

impl Recording {
    fn asked(&self, sim: &SimConfig) {
        self.0.lock().expect("the record").push(sim.clone());
    }
}

impl FieldBackend for Recording {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        self.asked(sim);
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.asked(sim);
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        self.asked(sim);
        Cpu.kept(sim, size, copy)
    }
}

/// `r`'s delivered records from `source`, which has no other job.
fn delivered(source: &mut Threaded, r: &Request) -> Stored {
    match delivery(source, r).expect("a quad") {
        Body::Stored(s) => s,
        Body::Outcomes { .. } => panic!("a quad with no records"),
    }
}

/// `r`'s delivery from `source`, which has no other job.
fn delivery(source: &mut Threaded, r: &Request) -> Result<Body, String> {
    let job = source.submit(r);
    let start = Instant::now();
    loop {
        if let Some(d) = source.poll(1).pop() {
            assert!(d.job == job, "another job's delivery");
            return d.result;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "no delivery");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// `r`'s cost in `source`, which has no other job, the quad counted skipped.
fn skipped_cost(source: &mut dyn QuadSource, r: &Request) -> Cost {
    let job = source.submit(r);
    let start = Instant::now();
    let done = loop {
        if let Some(d) = source.poll(1).pop() {
            break d;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "no delivery");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(
        done.job == job && done.result.is_ok(),
        "not the quad's body"
    );
    assert_eq!(source.marched().skipped, 1, "not counted skipped");
    done.cost
}

fn check_skipped_cost(source: impl Fn() -> Box<dyn QuadSource>) {
    for (name, sim, address) in outside_quads() {
        let mut source = source();
        let [first, second] =
            [1, 2].map(|k| skipped_cost(source.as_mut(), &request(&sim, address, 0, Some(k))));
        assert!(
            first.before_ms == 0.0 && first.job_ms > 0.0,
            "{name}: {first:?}"
        );
        assert!(
            second.before_ms >= first.rebuild_ms(),
            "{name}: landing 2 leaves out landing 1's time: {first:?}, then {second:?}"
        );
    }
}

#[test]
fn domain_skip_costs_its_labels_at_every_landing() {
    check_skipped_cost(|| Box::new(Threaded::with_workers(Arc::new(Cpu), 1)));
    check_skipped_cost(|| Box::new(Stepped::new(37)));
}

negative_control!(
    domain_skip_costs_its_labels_at_every_landing,
    "a threaded source that takes a march standing nowhere as one begun now",
    expected = "landing 2 leaves out landing 1's time",
    check_skipped_cost(|| Box::new(Threaded::faulty(Arc::new(Cpu), 1, Fault::NowhereBegins)))
);

#[cfg(feature = "controls")]
mod stepped_cost {
    use super::*;
    negative_control!(
        domain_skip_costs_its_labels_at_every_landing,
        "a stepped source that takes a march standing nowhere as one begun now",
        expected = "landing 2 leaves out landing 1's time",
        check_skipped_cost(|| Box::new(Stepped::faulty(Arc::new(Cpu), 37, Fault::NowhereBegins)))
    );
}

fn check_source(source: impl Fn(Arc<dyn FieldBackend>) -> Threaded) {
    let backend = Arc::new(Recording::default());
    let mut skips = source(backend.clone());
    let partly = QuadAddress {
        level: 3,
        i: 2,
        j: 0,
    };
    let mut quads = outside_quads().to_vec();
    quads.push(("partly inside", linear_lz(1.0), partly));
    for (name, sim, address) in quads {
        let outside = name != "partly inside";
        for copy in [0, 2] {
            let steps = [Some(0), Some(3), Some(5), Some(1), None];
            for landing in steps {
                let mut r = request(&sim, address, copy, landing);
                if landing == Some(5) {
                    r.checker = Some(Checker::at(address, r.quad.size(), 5));
                    r.key = r.key.checkered_if(true);
                }
                let what = format!("{name} copy {copy} landing {landing:?}");
                let got = delivered(&mut skips, &r);
                let want = Cpu
                    .kept(&r.sim, r.quad.size(), copy)
                    .expect("a kept march")
                    .expect("a march")
                    .to_checkered(landing, r.checker, &Cancel::new())
                    .expect("a field")
                    .expect("not cancelled");
                assert_eq!(got.field, want.field, "{what}: the deliveries differ");
                assert_eq!(got.bytes(), want.bytes(), "{what}: the deliveries differ");
                assert_eq!(got.read, want.read, "{what}: the deliveries differ");
                let asked = std::mem::take(&mut *backend.0.lock().expect("the record"));
                let count = skips.marched();
                if outside {
                    assert!(asked.is_empty(), "{what}: the backend was asked for it");
                    assert_eq!(
                        (count.skipped, count.landings, count.texels_marched),
                        (1, 0, 0),
                        "{what}: not counted skipped"
                    );
                } else {
                    // Landing 0 and the scrub back to 1 each begin a march; the others go on with it.
                    let begins = matches!(landing, Some(0 | 1));
                    assert_eq!(!asked.is_empty(), begins, "{what}: the backend's asks");
                    assert_eq!(count.skipped, 0, "{what}: counted skipped");
                }
            }
        }
    }
}

#[test]
fn domain_skip_never_reaches_the_backend() {
    check_source(|b| Threaded::with_workers(b, 1));
}

negative_control!(
    domain_skip_never_reaches_the_backend,
    "a source that gives its backend every quad",
    expected = "the backend was asked for it",
    check_source(|b| Threaded::faulty(b, 1, Fault::MarchOutside))
);

/// A backend that answers that every key may be skipped, whatever its own answer: a control's.
#[cfg(feature = "controls")]
struct AlwaysSkips(Arc<dyn FieldBackend>);

#[cfg(feature = "controls")]
impl FieldBackend for AlwaysSkips {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        self.0.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.0.stored_at(sim, size, copy, landing, cancel)
    }
}

fn check_asked(wrap: impl Fn(Arc<dyn FieldBackend>) -> Arc<dyn FieldBackend>) {
    let mut wrong = Vec::new();
    let (_, mut sim, address) = outside_quads()[0].clone();
    let own = Backend::area_perimeter();
    let r = request(&sim, address, 0, Some(3));
    let want = own
        .stored_at(&r.sim, r.quad.size(), 0, Some(3), &Cancel::new())
        .expect("a field")
        .expect("not cancelled");
    let labelled = |s: &Stored| {
        let mut outcomes = s.field.outcomes.iter();
        outcomes.all(|o| o.state == STATE_DECODE_FAILED)
    };
    assert!(!labelled(&want), "the backend's own field is all labels");
    let got = delivered(&mut Threaded::with_workers(wrap(Arc::new(own)), 1), &r);
    if got.field != want.field {
        wrong.push("the backend's own chart");
    }
    sim.escape.rule = EscapeRule::Closure;
    let r = request(&sim, address, 0, Some(3));
    let survey = wrap(Arc::new(SurveyField::new(OnCpu)));
    match delivery(&mut Threaded::with_workers(survey, 1), &r) {
        Err(why) => assert!(why.contains("escapes"), "another refusal: {why}"),
        Ok(_) => wrong.push("the refused key"),
    }
    assert!(wrong.is_empty(), "labelled without asking: {wrong:?}");
}

#[test]
fn domain_skip_asks_a_backend_that_cannot_be_skipped() {
    check_asked(|b| b);
}

negative_control!(
    domain_skip_asks_a_backend_that_cannot_be_skipped,
    "backends that answer that they may be skipped",
    expected = r#"labelled without asking: ["the backend's own chart", "the refused key"]"#,
    check_asked(|b| Arc::new(AlwaysSkips(b)))
);
