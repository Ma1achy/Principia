//! The uniform echo: a march's uniforms as its device received them, beside the CPU's own values, so that one sent
//! wrong, at the wrong offset or late is seen (render contract Part 6, "Uniform echo"; `render::uniform_echo` draws it).
//!
//! **Received.** On a GPU a pass of one thread binds the buffers the survey's entries bind, reads each value through its
//! member and writes it out ([`DEVICE_WGSL`]); its words come back with the landing's records, in the same readback
//! ([`crate::flat_grid::Survey::landing`]). A march on the CPU has no buffer between: what its lanes are handed is what
//! it received ([`Words::of_survey`] for the survey's lanes, [`Words::of_loop`] for the field's).
//!
//! **Sent.** [`Words::of_key`], the march's key at its landing, never read back from the uniform's own packing: two
//! values swapped in the packing would else agree with themselves.
//!
//! **What is echoed**: the values the simulation reads, [`MARCH`], and the `N_sub` thresholds. The dispatch's
//! bookkeeping (the slots, the tile, the chunk) moves no sample and differs from backend to backend, so it is left out.
// The plan is unclear here; chose the bound thresholds (r_coll, its square and the N_sub table) because `tau`, the escape
// window, `r_close` and the drift floors are baked into the kernel and have no binding to echo.

use std::sync::{Arc, OnceLock};

use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::LoopUniforms;
use kernel::driver::substep::NsubThresholds;
use kernel::driver::ticks::Ticks;
use kernel::generated::nsub_thresholds::NSUB_TABLE_MAX;
use kernel::stage::survey::SurveyUniforms;

use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;
use crate::first_slice::MarchKey;

pub use render::uniform_echo::{Swatch, MARCH, READ};

/// The pass that writes a survey's uniforms out as [`Words`], its entry [`DEVICE_ENTRY`].
pub const DEVICE_WGSL: &str = include_str!("uniform_echo/device.wgsl");

/// [`DEVICE_WGSL`]'s entry.
pub const DEVICE_ENTRY: &str = "uniform_echo";

/// How many words [`Words`] is.
pub const WORDS: usize = MARCH.len() + NSUB_TABLE_MAX;

/// The echo's pass, its pipeline created on first use and kept.
#[derive(Default)]
pub struct Pass(OnceLock<Result<ComputeKernel, ComputeError>>);

impl Pass {
    /// Records the pass over the survey's `uniform` and `thresholds` into `encoder`: the buffer it writes [`Words`] to.
    pub fn record(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        uniform: &wgpu::Buffer,
        thresholds: &wgpu::Buffer,
    ) -> Result<wgpu::Buffer, ComputeError> {
        let shader = ComputeShader {
            label: "uniform echo",
            wgsl: DEVICE_WGSL,
            entry: DEVICE_ENTRY,
        };
        // It copies bits and does no arithmetic, so the math mode is wgpu's own.
        let kernel = self
            .0
            .get_or_init(|| pipeline(device, &shader, FastMath::On))
            .as_ref()
            .map_err(Clone::clone)?;
        let words = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniform echo"),
            size: (WORDS * size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC),
            mapped_at_creation: false,
        });
        let bound = kernel.bind(device, &[&[uniform, thresholds, &words]])?;
        let mut pass = encoder.begin_compute_pass(&Default::default());
        kernel.set(&mut pass, &bound);
        pass.dispatch_workgroups(1, 1, 1);
        Ok(words)
    }
}

/// A march's uniforms, each value's bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Words {
    /// The values [`MARCH`] names, in its order.
    pub march: [u32; MARCH.len()],
    /// The thresholds `THR[1] … THR[L_max]`.
    pub thresholds: [u32; NSUB_TABLE_MAX],
}

fn table(t: &NsubThresholds) -> [u32; NSUB_TABLE_MAX] {
    std::array::from_fn(|i| t.rows[i / 4].to_array()[i % 4])
}

impl Words {
    /// The loop's values `v`, the collision threshold and the stop option.
    pub fn of_loop(v: &LoopUniforms<f32>, radius: CollisionRadius, stop_on_escape: bool) -> Self {
        Words {
            march: [
                v.tick.to_bits(),
                v.landings,
                Ticks::new(v.delta_sync, v.tick).landing(v.landings),
                v.delta_sync.to_bits(),
                v.eta.to_bits(),
                v.dt_step.to_bits(),
                v.blocks,
                v.n_max,
                radius.root().to_bits(),
                radius.squared().to_bits(),
                u32::from(stop_on_escape),
            ],
            thresholds: table(&v.thresholds),
        }
    }

    /// The march key's values.
    pub fn of_key(key: &MarchKey) -> Self {
        Self::of_loop(&key.loop_uniforms(), key.radius, key.stop_on_escape)
    }

    /// What a survey lane handed `u` and `thresholds` reads, through the kernel's own accessors.
    pub fn of_survey(u: &SurveyUniforms, thresholds: &NsubThresholds) -> Self {
        let mut words = Self::of_loop(&u.loop_values(thresholds), u.radius(), u.stop_on_escape());
        words.march[2] = u.horizon_tick();
        words
    }

    /// The words [`DEVICE_WGSL`] wrote; `None` for another number of them.
    pub fn of_device(words: &[u32]) -> Option<Self> {
        let (march, thresholds) = words.split_at_checked(MARCH.len())?;
        Some(Words {
            march: march.try_into().ok()?,
            thresholds: thresholds.try_into().ok()?,
        })
    }
}

/// A march's uniforms at a landing: the CPU's values and what the device received of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Echo {
    /// The CPU's.
    pub sent: Words,
    /// The device's.
    pub received: Words,
}

impl Echo {
    /// Whether the device received every value bit for bit.
    pub fn agrees(&self) -> bool {
        self.sent == self.received
    }

    /// How many of the thresholds the device received as they are.
    pub fn thresholds_agreeing(&self) -> usize {
        let pairs = self.sent.thresholds.iter().zip(&self.received.thresholds);
        pairs.filter(|(a, b)| a == b).count()
    }

    /// One echo for a picture of several marches: the first's, and in its place, value by value, the first that a
    /// device received otherwise than it was sent, so no quad's fault is hidden by another's. `None` for no march.
    pub fn over<'a>(echoes: impl IntoIterator<Item = &'a Arc<Echo>>) -> Option<Arc<Echo>> {
        let mut echoes = echoes.into_iter();
        let first = echoes.next()?;
        let mut out = **first;
        for e in echoes {
            let Echo { sent, received } = &mut out;
            take_faults(
                &mut sent.march,
                &mut received.march,
                &e.sent.march,
                &e.received.march,
            );
            take_faults(
                &mut sent.thresholds,
                &mut received.thresholds,
                &e.sent.thresholds,
                &e.received.thresholds,
            );
        }
        Some(Arc::new(out))
    }

    /// The echo as the stain's lane takes it ([`render::uniform_echo::Values`]).
    pub fn values(&self) -> render::uniform_echo::Values {
        render::uniform_echo::Values {
            march: std::array::from_fn(|k| [self.sent.march[k], self.received.march[k]]),
            thresholds: Box::new(std::array::from_fn(|k| {
                [self.sent.thresholds[k], self.received.thresholds[k]]
            })),
        }
    }
}

/// Each value of the first pair that agrees, replaced by the second pair's where that disagrees.
fn take_faults(sent: &mut [u32], received: &mut [u32], s: &[u32], r: &[u32]) {
    for (k, (a, b)) in s.iter().zip(r).enumerate() {
        if sent[k] == received[k] && a != b {
            (sent[k], received[k]) = (*a, *b);
        }
    }
}

#[cfg(test)]
mod tests;
