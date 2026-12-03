//! The real side the browser's page opens on: the app's capture view (the chart `z_α × z_β` untilted over its default
//! window, every slice offset 0) and the CPU march of it, computed a share a frame on the page's one thread
//! ([`Progress`]) and drawn on the page's WebGPU device. Compiled natively too, so what the page chooses is tested
//! where CI runs. Nothing here may fall back to the mock: a page with no WebGPU refuses ([`NEEDS_WEBGPU`]).
//!
//! Left out of the browser build, which has no worker threads: the shader editor's file watching (`Shaders`) and
//! `engine::pool`'s rayon workers, which the progressive march replaces; the pipeline compile and the stain's
//! assembly run on the page's thread (`PipelineCache::inline`, the stain `Compiler`'s own no-thread path).

use std::sync::Arc;

use engine::contract::canvas::CanvasContext;
use engine::contract::render_state::RenderState;
use engine::contract::sim_config::SimConfig;

use super::progress::Progress;
use super::{capture_view, Payload, RealCanvas, FIELD_SIZE};
use crate::side::RealSide;

/// The page's whole message where WebGPU is missing.
pub const NEEDS_WEBGPU: &str = "WebGPU needed";

/// What the page opens on, before a device: the view, and the field's march with its first picture computed.
pub struct Start {
    pub sim: SimConfig,
    pub render: RenderState,
    progress: Progress,
    first: Payload,
}

impl Start {
    /// The capture view's march at [`FIELD_SIZE`], its first (coarsest) pass computed.
    pub fn new() -> Result<Self, String> {
        Self::at(FIELD_SIZE)
    }

    /// [`Start::new`] at `size` samples.
    pub fn at(size: [usize; 2]) -> Result<Self, String> {
        let (sim, render) = capture_view();
        let mut progress = Progress::new(&sim, size)?;
        let first = loop {
            let step = progress.step(std::time::Duration::MAX)?;
            if let Some(picture) = step {
                break Payload::stored(picture.stored);
            }
        };
        Ok(Self {
            sim,
            render,
            progress,
            first,
        })
    }

    /// The first picture's field: what the page draws until a later pass replaces it.
    pub fn first(&self) -> &Payload {
        &self.first
    }

    /// The real side on the device `context`, its canvas showing the first picture and the rest of the field computed
    /// by the frames that follow.
    pub fn open(self, context: CanvasContext) -> (RealSide, Arc<RealCanvas>) {
        let canvas = Arc::new(RealCanvas::on(context, self.first));
        let side =
            RealSide::with_canvas(self.sim, self.render, canvas.clone()).computing(self.progress);
        (side, canvas)
    }
}
