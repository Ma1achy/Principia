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
use super::stepped::Stepped;
use super::{capture_view, Payload, RealCanvas, FIELD_SIZE};
use crate::side::RealSide;

/// The page's whole message where WebGPU is missing.
pub const NEEDS_WEBGPU: &str = "WebGPU needed";

/// What the page opens on, before a device: the view and its first picture computed.
pub struct Start {
    pub sim: SimConfig,
    pub render: RenderState,
    first: Payload,
}

impl Start {
    /// The capture view's march at [`FIELD_SIZE`], its first picture computed.
    pub fn new() -> Result<Self, String> {
        Self::at(FIELD_SIZE)
    }

    /// [`Start::new`] at `size` samples.
    pub fn at(size: [usize; 2]) -> Result<Self, String> {
        let (sim, render) = capture_view();
        let mut progress = Progress::new(&sim, size).map_err(|e| e.to_string())?;
        let first = loop {
            let step = progress
                .step(std::time::Duration::MAX)
                .map_err(|e| e.to_string())?;
            if let Some(picture) = step {
                break Payload::stored(picture.stored);
            }
        };
        Ok(Self { sim, render, first })
    }

    /// The page's start with nothing computed: the capture view over a blank first picture, so that no march starts
    /// before the device prompt's OK. The tile's pass is marched by the frames that follow it.
    pub fn opening() -> Self {
        let (sim, render) = capture_view();
        Self {
            sim,
            render,
            first: super::blank(),
        }
    }

    /// The first picture's field: what the page draws until a later pass replaces it.
    pub fn first(&self) -> &Payload {
        &self.first
    }

    /// The real side on the device `context`, its canvas showing the first picture and the field service's browser
    /// backend following the view: the tile at its texel resolution is marched by the frames that follow, behind the same
    /// trigger as the desktop's.
    pub fn open(self, context: CanvasContext) -> (RealSide, Arc<RealCanvas>) {
        let canvas = Arc::new(RealCanvas::on(context, self.first));
        let side = RealSide::with_canvas(self.sim, self.render, canvas.clone())
            .following_stepped(Stepped::new());
        (side, canvas)
    }
}
