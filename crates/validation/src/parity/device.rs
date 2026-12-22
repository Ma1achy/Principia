//! The survey on the session's adapter, for whole marches read back as ends.

use std::path::Path;

use engine::contract::fast_math::FastMath;
use engine::field::CHUNK_WORK;
use engine::flat_grid::{Chunk, FlatGrid, Slots, Survey, SurveyPipelines};
use engine::variants::ModuleLoader;

use crate::gpu::GpuHarness;
use crate::three_arm::{ends, Case, End};

/// The adapter and the survey's pipelines on it.
pub struct Device {
    /// The adapter.
    pub gpu: GpuHarness,
    pipelines: SurveyPipelines,
}

impl Device {
    /// Opens the session's adapter on the kernel built under the workspace `root`.
    pub fn open(root: &Path) -> Result<Device, String> {
        let built = root.join("target/spirv");
        let path = built.join("survey.wgsl");
        let wgsl = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "{}: {e}; run `cargo xtask build-kernel` first",
                path.display()
            )
        })?;
        let gpu = GpuHarness::new().map_err(|e| e.to_string())?;
        let loader = ModuleLoader::from_dir(&built);
        let pipelines = SurveyPipelines::new(gpu.device(), &wgsl, loader, FastMath::default())
            .map_err(|e| e.0)?;
        Ok(Device { gpu, pipelines })
    }

    /// The ends of `slots`, a flat grid's count of them, marched as `case` says.
    pub fn march(&self, case: &Case, slots: &Slots) -> Result<Vec<End>, String> {
        let (device, queue) = (self.gpu.device(), self.gpu.queue());
        let grid = FlatGrid::new((slots.len() / 64).trailing_zeros() / 2);
        if grid.samples() != slots.len() {
            return Err(format!("{} slots are not a flat grid's count", slots.len()));
        }
        let survey = Survey::new(device, &grid, &case.key(), 0, slots, false)
            .map_err(|e| e.0)?
            .marching(case.integrator());
        let chunk = Chunk::work(CHUNK_WORK).map_err(|e| e.0)?;
        survey
            .run_chunked(device, queue, &self.pipelines, chunk, |_, _| true)
            .map_err(|e| e.0)?;
        Ok(ends(&survey.states(device, queue).map_err(|e| e.0)?))
    }
}
