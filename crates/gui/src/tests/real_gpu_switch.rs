//! The Run window's CPU/GPU switch re-sources the field's quads without mixing them. The GPU's source here is the
//! survey's quad source over its host lanes (`engine::quadtree::gpu::OnCpu`), keyed on a GPU's identity: the side
//! cannot tell it from a device's, which is the point. gui's tests have no route to `negative_control!` (`support`'s
//! note), so the control runs through `rejects_with`, which also checks the failure's message.
//!
//! Pass criteria, written before the run:
//! - On the CPU, once the quads are in, every quad the view draws is keyed on the CPU and held, and the GPU's source
//!   was asked for nothing.
//! - Switched to the GPU, every quad the view draws is keyed on the GPU and held, the GPU's source computed them (it
//!   was asked for at least one quad), and the CPU's quads are still in the cache beside them.
//! - Switched back, every quad the view draws is keyed on the CPU and held, served from the cache: neither source is
//!   asked for a quad.
//! - By default the quads are the GPU's where the device check finds it capable and the CPU's where it does not. Control:
//!   the check's answer crossed.
//! - An escape rule the survey does not march moves the view to the CPU with no job asked of the GPU, the switch still at
//!   GPU and the reason given; the default rule moves it back. Control: a source that keeps to itself what it can't march.
//! - A GPU whose jobs fail leaves the view to the CPU, whole, with the reason given. Control: with no GPU asked for there is
//!   no reason to give.
//! - Control: a GPU source that reports the CPU as its device (its identity forgotten) is never asked for a quad after
//!   the switch, as the CPU's cached quads are drawn as its own: the check rejects it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{EscapeRule, SimConfig};
use engine::field::{Cpu, Field, FieldBackend, FieldError};
use engine::quadtree::cache::Source;
use engine::quadtree::device::{Device, Gpu, ModuleHash};
use engine::quadtree::gpu::{gpu_source, OnCpu, SurveyField};
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request};

use super::support::rejects_with;
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};

/// A source that counts the quads it is asked for.
struct Counted {
    inner: Threaded,
    asked: Arc<AtomicUsize>,
    /// Whether it says what it can't march, before it is asked.
    says: bool,
}

impl QuadSource for Counted {
    fn submit(&mut self, request: &Request) -> JobId {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.inner.submit(request)
    }
    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.inner.poll(budget)
    }
    fn cancel(&mut self, job: JobId) {
        self.inner.cancel(job);
    }
    fn busy(&self) -> bool {
        self.inner.busy()
    }
    fn device(&self) -> Device {
        self.inner.device()
    }
    fn refuses(&self, sim: &SimConfig) -> Option<String> {
        self.inner.refuses(sim).filter(|_| self.says)
    }
}

/// A backend whose every march fails, as a device lost or a module that does not compile.
struct Failing;

impl FieldBackend for Failing {
    fn field(&self, _: &SimConfig, _: [usize; 2]) -> Result<Field, FieldError> {
        Err(FieldError::Pipeline("the device is lost".into()))
    }
}

fn gpu() -> Device {
    Gpu::web("test", "host-lanes", ModuleHash::of("fn main() {}"))
}

/// The horizon: short, so the host's lanes march the start view's quads in moments.
const HORIZON: f64 = 2.0;

/// A side following the CPU's march, with the GPU's source keyed on `gpu_device`, over a small figure; the count of
/// quads asked of each.
fn side(gpu_device: Device) -> (RealSide, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    side_with(gpu_source(SurveyField::new(OnCpu), gpu_device), true)
}

/// [`side`] with `inner` for the GPU's source, which `says` what it can't march or keeps it to itself.
fn side_with(inner: Threaded, says: bool) -> (RealSide, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let (mut sim, render) = start();
    sim.horizon.t = HORIZON;
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let (cpu_asked, gpu_asked) = (Arc::default(), Arc::default());
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(Counted {
            inner: Threaded::with_workers(Arc::new(Cpu), 2),
            asked: Arc::clone(&cpu_asked),
            says: true,
        })
        .with_gpu(Ok(Counted {
            inner,
            asked: Arc::clone(&gpu_asked),
            says,
        }));
    side.set_quad_resolution(4);
    side.figure_view(FigureView {
        size: [48, 32],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 32],
        background: [0, 0, 0],
    });
    (side, cpu_asked, gpu_asked)
}

/// How long the view's quads may take: the host's lanes share the machine with the other tests.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(600);

/// Frames until the view's quads are all held.
fn settle(side: &mut RealSide) {
    let end = std::time::Instant::now() + SETTLE;
    while std::time::Instant::now() < end {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        let wanted = side.wanted_sources();
        if !side.computing() && !wanted.is_empty() && wanted.iter().all(|(_, held)| *held) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the view's quads never came in");
}

/// Every quad the view draws is keyed on `device` and held.
fn check_drawn_on(side: &RealSide, device: &Device, when: &str) {
    let wanted = side.wanted_sources();
    assert!(!wanted.is_empty(), "{when}: the view draws no quad");
    for (source, held) in &wanted {
        assert_eq!(
            *source,
            Source::Real(device.clone()),
            "{when}: a quad drawn from another device's key"
        );
        assert!(held, "{when}: a quad the view draws is not held");
    }
}

fn check_switch(gpu_device: Device) {
    let (mut side, cpu_asked, gpu_asked) = side(gpu_device.clone());
    settle(&mut side);
    check_drawn_on(&side, &Device::Cpu, "on the CPU");
    assert_eq!(gpu_asked.load(Ordering::SeqCst), 0, "the GPU was asked");
    let on_cpu = cpu_asked.load(Ordering::SeqCst);
    println!("on the CPU: {on_cpu} quads computed");

    side.set_gpu(true);
    assert!(side.on_gpu(), "the switch did not take");
    settle(&mut side);
    let computed = gpu_asked.load(Ordering::SeqCst);
    println!("switched to the GPU: {computed} quads computed by its source");
    assert!(computed > 0, "the GPU's source computed no quad");
    check_drawn_on(&side, &gpu(), "switched to the GPU");
    assert!(
        side.cache_sources().contains(&Source::cpu()),
        "the CPU's quads left the cache"
    );

    side.set_gpu(false);
    settle(&mut side);
    check_drawn_on(&side, &Device::Cpu, "switched back");
    let asked = (
        cpu_asked.load(Ordering::SeqCst) - on_cpu,
        gpu_asked.load(Ordering::SeqCst) - computed,
    );
    println!("switched back: {asked:?} quads asked of the CPU and the GPU");
    assert_eq!(asked, (0, 0), "a quad was computed again on the way back");
}

#[test]
fn the_switch_re_sources_the_quads_without_mixing_them() {
    check_switch(gpu());
    rejects_with(
        "a GPU source keyed as the CPU",
        "the GPU's source computed no quad",
        || check_switch(Device::Cpu),
    );
}

/// The view's quads after the device check found `found`, by default.
fn check_default(found: Option<bool>, want: &Device) {
    let facts = found.map(|capable| crate::device::AdapterFacts {
        name: "an adapter".into(),
        kind: if capable {
            wgpu::DeviceType::DiscreteGpu
        } else {
            wgpu::DeviceType::Cpu
        },
        storage_binding: u64::MAX,
    });
    let (mut side, _, _) = side(gpu());
    crate::cli::real::by_default(&mut side, &crate::device::check(facts.as_ref()));
    settle(&mut side);
    check_drawn_on(&side, want, "by default");
}

#[test]
fn the_gpu_is_the_default_where_it_is_capable() {
    check_default(Some(true), &gpu());
    check_default(Some(false), &Device::Cpu);
    check_default(None, &Device::Cpu);
    rejects_with(
        "a capable GPU taken for a software renderer",
        "a quad drawn from another device's key",
        || check_default(Some(false), &gpu()),
    );
}

fn set_rule(side: &mut RealSide, rule: EscapeRule) {
    let mut escape = side.engine().snapshot().sim.escape.clone();
    escape.rule = rule;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Escape(escape)),
        no_history: false,
    });
}

fn check_refused_rule(says: bool) {
    let (mut side, _, gpu_asked) = side_with(gpu_source(SurveyField::new(OnCpu), gpu()), says);
    side.set_gpu(true);
    settle(&mut side);
    check_drawn_on(&side, &gpu(), "on the GPU");
    let before = gpu_asked.load(Ordering::SeqCst);

    set_rule(&mut side, EscapeRule::EnergyFloor);
    settle(&mut side);
    check_drawn_on(&side, &Device::Cpu, "under a rule the GPU does not march");
    assert_eq!(
        gpu_asked.load(Ordering::SeqCst),
        before,
        "the GPU was asked for what it can't march"
    );
    assert!(side.on_gpu(), "the switch moved by itself");
    let why = side.gpu_refused().expect("no reason given");
    assert!(why.contains("escapes"), "{why}");

    set_rule(&mut side, EscapeRule::default());
    settle(&mut side);
    check_drawn_on(&side, &gpu(), "back at the default rule");
    assert_eq!(side.gpu_refused(), None);
}

#[test]
fn a_view_the_gpu_cannot_march_is_the_cpus() {
    check_refused_rule(true);
    rejects_with(
        "a source that keeps to itself what it can't march",
        "the GPU was asked for what it can't march",
        || check_refused_rule(false),
    );
}

fn check_failed_gpu(switched: bool) {
    let (mut side, cpu_asked, _) = side_with(Threaded::keyed(Arc::new(Failing), 1, gpu()), true);
    side.set_gpu(switched);
    settle(&mut side);
    check_drawn_on(&side, &Device::Cpu, "with a GPU that fails");
    assert!(cpu_asked.load(Ordering::SeqCst) > 0);
    let why = side.gpu_refused().expect("no reason given");
    assert!(why.contains("the device is lost"), "{why}");
}

#[test]
fn a_gpu_that_fails_leaves_the_view_to_the_cpu() {
    check_failed_gpu(true);
    rejects_with("no GPU asked for", "no reason given", || {
        check_failed_gpu(false)
    });
}
