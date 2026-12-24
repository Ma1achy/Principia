//! The real side the browser's page opens on: the app's capture view (the chart `z_α × z_β` untilted over its default
//! window, every slice offset 0) and the CPU march of it, computed a share a frame on the page's one thread
//! ([`Paced`]) and drawn on the page's WebGPU device. Compiled natively too, so what the page chooses is tested
//! where CI runs. Nothing here may fall back to the mock: a page with no WebGPU refuses ([`NEEDS_WEBGPU`]).
//!
//! Left out of the browser build, which has no worker threads: the shader editor's file watching (`Shaders`) and
//! `engine::pool`'s rayon workers, which the paced march replaces; the pipeline compile and the stain's
//! assembly run on the page's thread (`PipelineCache::inline`, the stain `Compiler`'s own no-thread path).

use std::sync::Arc;

use engine::contract::canvas::CanvasContext;
use engine::contract::render_state::RenderState;
use engine::contract::sim_config::SimConfig;

use super::paced::Paced;
use super::{capture_view, RealCanvas};
use crate::side::RealSide;

/// The page's whole message where WebGPU is missing.
pub const NEEDS_WEBGPU: &str = "Needs WebGPU";

/// What the page opens on, before a device: the view.
pub struct Start {
    pub sim: SimConfig,
    pub render: RenderState,
}

impl Start {
    /// The page's start with nothing computed: the capture view over a blank first picture, so that no march starts
    /// before the device prompt's OK. The quad's pass is marched by the frames that follow it.
    pub fn opening() -> Self {
        let (sim, render) = capture_view();
        Self { sim, render }
    }

    /// The real side on the device `context`, its canvas blank and the paced march following the view: the quad at its
    /// texel resolution is marched by the frames that follow, under the same planner as the desktop's.
    pub fn open(self, context: CanvasContext) -> (RealSide, Arc<RealCanvas>) {
        let canvas = Arc::new(RealCanvas::on(context, super::blank()));
        let side = page_side(RealSide::with_canvas(self.sim, self.render, canvas.clone()));
        (side, canvas)
    }
}

/// `side` as the page runs it, on its one thread: the march paced across frames, the hover traced inline, and no CPU /
/// GPU comparison, whose service needs a worker thread (`std::thread::spawn` panics on `wasm32`).
pub fn page_side(side: RealSide) -> RealSide {
    side.following(Paced::new())
        .tracing_hover_inline()
        .without_comparisons()
}
