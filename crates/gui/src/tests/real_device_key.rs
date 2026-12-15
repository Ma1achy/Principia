//! The real side keys its quads on the device its source computes on, and the quad lines overlay names it. gui's tests
//! have no route to `negative_control!` (`support`'s note), so the check also runs on an input it must reject, through
//! `rejects`.
//!
//! Pass criteria, written before the run: a side following a source that reports a GPU device holds, once its quads are
//! in, at least one quad, and every quad it holds is keyed on exactly that device; the overlay's device is that device
//! and its summary line ends with `keyed on <the device>`. Control: the same check expecting the CPU fails.

use std::sync::Arc;

use engine::contract::fast_math::FastMath;
use engine::field::Field;
use engine::quadtree::cache::Source;
use engine::quadtree::device::{Device, Gpu, ModuleHash};
use engine::quadtree::planner::{Delivery, JobId, QuadSource, Request, StandIn};

use super::support::rejects;
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, RealSide};

/// The stand-in's quads, reported as computed on `device`: the side keys them as real quads of that device.
struct OnDevice {
    inner: StandIn,
    device: Device,
}

impl QuadSource for OnDevice {
    fn submit(&mut self, request: &Request) -> JobId {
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
        self.device.clone()
    }
}

/// A browser adapter running a module: any GPU identity will do.
fn gpu() -> Device {
    Gpu::web(
        "apple",
        "metal-3",
        ModuleHash::of("fn main() {}", FastMath::Off),
    )
}

/// The side following `device`'s source, its quads all in.
fn settled_side(device: Device) -> RealSide {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas).following(OnDevice {
        inner: StandIn::new(0, 1),
        device,
    });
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
    for _ in 0..1000 {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if !side.computing() && !side.cache_sources().is_empty() {
            return side;
        }
    }
    panic!("the source never finished");
}

fn check_keyed_on(side: &RealSide, expected: &Device) {
    let held = side.cache_sources();
    assert!(!held.is_empty(), "no quad held");
    for source in &held {
        assert_eq!(
            *source,
            Source::Real(expected.clone()),
            "a quad keyed on another device"
        );
    }
    let overlay = side.quad_overlay().expect("an overlay");
    assert_eq!(overlay.device, *expected, "the overlay's device");
    let summary = crate::explore::quad_overlay::summary(&overlay, 10.0, 1.0);
    assert!(
        summary.ends_with(&format!("keyed on {expected}")),
        "the summary {summary:?}"
    );
}

#[test]
fn the_side_keys_its_quads_on_its_sources_device() {
    let side = settled_side(gpu());
    check_keyed_on(&side, &gpu());
    rejects("a side checked against the CPU", || {
        check_keyed_on(&side, &Device::Cpu)
    });
}
