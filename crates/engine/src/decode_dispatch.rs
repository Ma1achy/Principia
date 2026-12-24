//! The decode stage's native dispatch and its CPU counterpart (parity_contract §1; dd_decoder §5 test 12;
//! `kernel::stage::decode`):
//! - [`DecodeStage`]: the decode-only GPU dispatch of one [`DecodeVariant`], a chart and link set, over a list of
//!   `(u, v)` points, for tests and the gates. Its pipeline is created once, by [`DecodeStage::new`], through the compute
//!   entry point (R-297); each [`DecodeStage::run_with`] writes the uniform, the chart's parameters, the quad's
//!   `DECODE_MODE` and `η_E`'s target, an `Option` (dd_decoder §3.7, R-25), and dispatches, creating no pipeline
//!   (REQ-DEC-007); [`DecodeStage::run`] is it with `η_E` off. It reads back the `(m, r, p)`, the `DEGENERATE` tag and
//!   the `ICDescriptor` of every point.
//! - [`describe_gpu`]: the stage's descriptor writer alone, on given `(m, r, p)`, for the pole inputs the f32 decode
//!   need not reach (R-436).
//! - [`canonicalise_gpu`]: canonicalisation `C` on given `(m, r, p)`, `kernel::stage::canon::canonicalise`, for the
//!   cross-backend checks of its branches (REQ-DEC-017, REQ-ENC-015, REQ-ENC-016).
//! - [`encode_gpu`] and [`beta_gpu`]: encode `E` on given `(m, r, p)`, `kernel::stage::encode::encode`, and its `β` on
//!   given operands, `kernel::stage::encode::beta`, for the cross-backend checks of their selects and notices at the
//!   poles and on the `−x` half-axis (REQ-ENC-007, REQ-DEC-014).
//! - [`BranchReadCanon`] and [`BranchReadStage`]: the read-back of canon's and each decode variant's branches,
//!   `kernel::stage::branch_read`, for the cross-backend check (R-690; TASK-M4-27).
//! - [`decode_only_with`]: parity_contract §1's `decodeOnly(chart, uv, simKey) → (m, r, p, ICDescriptor)`, the CPU-f64
//!   instantiation of the same source, `kernel::stage::decode::sample_with` at f64 (R-118, R-265), with the same
//!   `Option` target as the dispatch; [`decode_only`] is it with `η_E` off.
//!
//! **Domain** (pitfalls §10): a decode, its inputs fixed; no trajectory.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use kernel::canon::Canonical;
use kernel::chart::ChartDecode;
use kernel::decode::Ic;
use kernel::generated::links::Selection;
use kernel::payload::ICDescriptor;
use kernel::stage::branch_read::{self, BranchVariant};
use kernel::stage::canon as canon_stage;
use kernel::stage::decode::{
    self as stage, DecodeMode, DecodeOut, DecodeUniforms, DecodeVariant, UniformChart,
};
use kernel::stage::encode::{self as encode_stage, EncodeOut};

use crate::chart_validate::validate_holds;
use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::{FastMath, StageMode};
use crate::contract::sim_config::{KernelVariant, SimConfig};

/// The word a tag is filled with before the dispatch: no tag [`stage::tag`] writes, so a sample the kernel did not
/// write reads back as an error, never as an untagged decode.
pub const UNWRITTEN: u32 = u32::MAX;

/// The WGSL entry point naga names for `kernel::stage::decode::describe` (rust-gpu names it by its module path).
pub const DESCRIBE_ENTRY: &str = "stage_decode_describe";

/// The WGSL entry point naga names for `kernel::stage::canon::canonicalise`.
pub const CANONICALISE_ENTRY: &str = "stage_canon_canonicalise";

/// The WGSL entry point naga names for `kernel::stage::branch_read::canon`.
pub const BRANCH_READ_CANON_ENTRY: &str = "stage_branch_read_canon";

/// The WGSL entry point naga names for `kernel::stage::encode::encode`.
pub const ENCODE_ENTRY: &str = "stage_encode_encode";

/// The WGSL entry point naga names for `kernel::stage::encode::beta`.
pub const BETA_ENTRY: &str = "stage_encode_beta";

/// The WGSL entry point naga names for `kernel::stage::encode::arctangent`.
pub const ARCTANGENT_ENTRY: &str = "stage_encode_arctangent";

/// The WGSL entry point naga names for `kernel::stage::decode::sine_cosine`.
pub const SINE_COSINE_ENTRY: &str = "stage_decode_sine_cosine";

/// The decode-only readback of one dispatch, as words: the integrator's input buffer, the tags and the descriptors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// `(m, r, p)`, `kernel::stage::decode::ic_words()` per sample.
    pub ic: Vec<u32>,
    /// One tag word per sample.
    pub tags: Vec<u32>,
    /// `ICDescriptor`, `kernel::stage::decode::descriptor_words()` per sample.
    pub descriptors: Vec<u32>,
}

/// The number of samples `n` a dispatch covers on a device with `limits`, or why it can't: one invocation per sample
/// at the workgroup size 64, so `⌈n/64⌉` workgroups, at most `max_compute_workgroups_per_dimension`; and each output
/// buffer within `max_storage_buffer_binding_size`, the descriptors' the largest.
pub fn check_samples(n: usize, limits: &wgpu::Limits) -> Result<u32, ComputeError> {
    let groups = n.div_ceil(64);
    if groups > limits.max_compute_workgroups_per_dimension as usize {
        return Err(ComputeError(format!(
            "{n} samples need {groups} workgroups of 64, over the device's {}",
            limits.max_compute_workgroups_per_dimension
        )));
    }
    let bytes = (n * stage::descriptor_words() * 4) as u64;
    if bytes > limits.max_storage_buffer_binding_size {
        return Err(ComputeError(format!(
            "{n} samples need a {bytes} B descriptor buffer, over the device's {} B",
            limits.max_storage_buffer_binding_size
        )));
    }
    u32::try_from(n).map_err(|_| ComputeError(format!("{n} samples: over u32")))
}

/// The uniform's words: the chart's six rows, then the flags word and its padding, then the energy row.
pub fn uniform_words(u: &DecodeUniforms) -> Vec<u32> {
    u.chart
        .iter()
        .flat_map(|r| r.to_array())
        .map(f32::to_bits)
        .chain(u.flags.to_array())
        .chain(u.energy.to_array())
        .collect()
}

/// A buffer holding `words`, little-endian, for `usage`.
fn buffer(
    device: &wgpu::Device,
    label: &str,
    words: &[u32],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: &bytes,
        usage,
    })
}

/// An output buffer of `count` words, each `word` before the dispatch.
fn output(device: &wgpu::Device, label: &str, word: u32, count: usize) -> wgpu::Buffer {
    let usage = wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC);
    buffer(device, label, &vec![word; count], usage)
}

/// Dispatches `kernel` once with `inputs` then `outputs` bound in that order in group 0, `⌈n/64⌉` workgroups of the
/// entry points' 64, and reads each output back as its words.
fn dispatch_and_read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    kernel: &ComputeKernel,
    inputs: &[&wgpu::Buffer],
    outputs: &[wgpu::Buffer],
    n: u32,
) -> Result<Vec<Vec<u32>>, ComputeError> {
    let sizes: Vec<u64> = outputs.iter().map(wgpu::Buffer::size).collect();
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("decode readback"),
        size: sizes.iter().sum(),
        usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
        mapped_at_creation: false,
    });
    let bound: Vec<&wgpu::Buffer> = inputs.iter().copied().chain(outputs).collect();
    let bindings = kernel.bind(device, &[&bound])?;
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        kernel.set(&mut pass, &bindings);
        pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
    }
    let mut offset = 0;
    for (b, &size) in outputs.iter().zip(&sizes) {
        encoder.copy_buffer_to_buffer(b, 0, &readback, offset, size);
        offset += size;
    }
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map failed"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| ComputeError(format!("device poll failed: {e}")))?;
    let view = slice
        .get_mapped_range()
        .map_err(|e| ComputeError(format!("readback range: {e:?}")))?;
    let words: Vec<u32> = view
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    drop(view);
    readback.unmap();
    let mut rest = words.as_slice();
    Ok(sizes
        .iter()
        .map(|&size| {
            let (head, tail) = rest.split_at(size as usize / 4);
            rest = tail;
            head.to_vec()
        })
        .collect())
}

/// The decode-only dispatch of the variant `V`: its pipeline, created once.
pub struct DecodeStage<V: DecodeVariant> {
    kernel: ComputeKernel,
    variant: PhantomData<V>,
}

/// A variant's stage, once created, behind the lock its creation holds.
type Made = Arc<Mutex<Option<Arc<dyn Any + Send + Sync>>>>;

/// The decode stages of one device and module, each variant's created on its first use and then shared: a pipeline is a
/// shader compile (minutes on a software driver), so a caller that runs a variant more than once, or from several
/// threads, takes its stage from here and compiles it once. Variants compile concurrently; a thread that wants a
/// variant another is compiling waits for it.
pub struct DecodeStages {
    device: wgpu::Device,
    wgsl: String,
    setting: FastMath,
    made: Mutex<HashMap<TypeId, Made>>,
}

impl DecodeStages {
    /// An empty set over `wgsl` (`target/spirv/kernel.wgsl`) on `device` under the fast-math `setting`.
    pub fn new(device: &wgpu::Device, wgsl: &str, setting: FastMath) -> Self {
        DecodeStages {
            device: device.clone(),
            wgsl: wgsl.to_owned(),
            setting,
            made: Mutex::new(HashMap::new()),
        }
    }

    /// `V`'s stage, created if no thread has.
    pub fn stage<V>(&self) -> Result<Arc<DecodeStage<V>>, ComputeError>
    where
        V: DecodeVariant + Send + Sync + 'static,
    {
        // The map's lock is held for the lookup only: the cell's lock is the one held across the compile.
        let cell = Arc::clone(
            self.made
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entry(TypeId::of::<V>())
                .or_default(),
        );
        let mut slot = cell.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            let stage = DecodeStage::<V>::new(&self.device, &self.wgsl, self.setting)?;
            *slot = Some(Arc::new(stage));
        }
        let made = Arc::clone(slot.as_ref().unwrap_or_else(|| unreachable!()));
        drop(slot);
        made.downcast::<DecodeStage<V>>().map_err(|_| {
            ComputeError("decode stages: a stage of another type under this variant".into())
        })
    }
}

impl<V: DecodeVariant> DecodeStage<V> {
    /// The pipeline of `V`'s entry point in `wgsl` (`target/spirv/kernel.wgsl`), created on `device` under the
    /// fast-math `setting`: the one pipeline creation the stage makes.
    pub fn new(device: &wgpu::Device, wgsl: &str, setting: FastMath) -> Result<Self, ComputeError> {
        let kernel = pipeline(
            device,
            &ComputeShader {
                label: V::ENTRY,
                wgsl,
                entry: V::ENTRY,
            },
            setting,
        )?;
        Ok(Self {
            kernel,
            variant: PhantomData,
        })
    }

    /// The compute stage's fast-math mode as compiled.
    pub fn mode(&self) -> StageMode {
        self.kernel.mode()
    }

    /// [`DecodeStage::dispatch_with`] with `η_E` off.
    pub fn dispatch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        flags: u32,
        uv: &[[f32; 2]],
    ) -> Result<Words, ComputeError> {
        self.dispatch_with(device, queue, chart, flags, None, uv)
    }

    /// Dispatches the stage once over `uv`, one invocation per point, with `chart`'s parameters, the flags word `flags`
    /// and the energy target `e_star` (`None` off, R-25; `kernel::stage::decode::energy`) as the uniform, and reads
    /// every buffer back: the `(m, r, p)` and descriptors filled with NaN and the tags with [`UNWRITTEN`] before the
    /// dispatch, so what the kernel did not write stays visible. No pipeline is created. An empty `uv` dispatches
    /// nothing.
    pub fn dispatch_with(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        flags: u32,
        e_star: Option<f32>,
        uv: &[[f32; 2]],
    ) -> Result<Words, ComputeError> {
        self.dispatch_held(device, queue, chart, flags, e_star, None, uv)
    }

    /// [`DecodeStage::dispatch_with`] with `L_z` held at `lz_star` too (`None` off): the holds' row is
    /// `kernel::stage::decode::hold`'s, so the target the CPU's [`decode_held_with`] reads is the one the kernel reads,
    /// as the same f32 bits.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_held(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        flags: u32,
        e_star: Option<f32>,
        lz_star: Option<f32>,
        uv: &[[f32; 2]],
    ) -> Result<Words, ComputeError> {
        let uniforms = held_uniforms(chart, flags, e_star, lz_star);
        self.dispatch_uniforms(device, queue, &uniforms, uv)
    }

    /// [`DecodeStage::dispatch`] with the uniform given word for word, `uniforms`, so that a test can write what the
    /// chart's layout leaves unread (REQ-DEC-006: no uniform mass reaches the decode). No pipeline is created.
    pub fn dispatch_uniforms(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &DecodeUniforms,
        uv: &[[f32; 2]],
    ) -> Result<Words, ComputeError> {
        if uv.is_empty() {
            return Ok(Words {
                ic: Vec::new(),
                tags: Vec::new(),
                descriptors: Vec::new(),
            });
        }
        let n = check_samples(uv.len(), &device.limits())?;
        let uniform = buffer(
            device,
            "decode uniforms",
            &uniform_words(uniforms),
            wgpu::BufferUsages::UNIFORM,
        );
        let points: Vec<u32> = uv.iter().flatten().map(|x| x.to_bits()).collect();
        let points = buffer(device, "decode uv", &points, wgpu::BufferUsages::STORAGE);
        let samples = n as usize;
        let nan = f32::NAN.to_bits();
        let outputs = [
            output(device, "decode ic", nan, samples * stage::ic_words()),
            output(device, "decode tags", UNWRITTEN, samples),
            output(
                device,
                "decode descriptors",
                nan,
                samples * stage::descriptor_words(),
            ),
        ];
        let read = dispatch_and_read(
            device,
            queue,
            &self.kernel,
            &[&uniform, &points],
            &outputs,
            n,
        )?;
        let [ic, tags, descriptors]: [Vec<u32>; 3] = read
            .try_into()
            .map_err(|_| ComputeError("the readback is not three buffers".to_owned()))?;
        Ok(Words {
            ic,
            tags,
            descriptors,
        })
    }

    /// The wall time of `repeats` dispatches over `uv` under `uniforms`, submitted together and waited on, after one
    /// untimed dispatch: the decode's own time, the buffers made and bound before the clock starts and nothing read
    /// back. No pipeline is created.
    pub fn time_uniforms(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &DecodeUniforms,
        uv: &[[f32; 2]],
        repeats: u32,
    ) -> Result<std::time::Duration, ComputeError> {
        let n = check_samples(uv.len(), &device.limits())?;
        let uniform = buffer(
            device,
            "decode uniforms",
            &uniform_words(uniforms),
            wgpu::BufferUsages::UNIFORM,
        );
        let points: Vec<u32> = uv.iter().flatten().map(|x| x.to_bits()).collect();
        let points = buffer(device, "decode uv", &points, wgpu::BufferUsages::STORAGE);
        let samples = n as usize;
        let nan = f32::NAN.to_bits();
        let outputs = [
            output(device, "decode ic", nan, samples * stage::ic_words()),
            output(device, "decode tags", UNWRITTEN, samples),
            output(
                device,
                "decode descriptors",
                nan,
                samples * stage::descriptor_words(),
            ),
        ];
        let bound: Vec<&wgpu::Buffer> = [&uniform, &points].into_iter().chain(&outputs).collect();
        let bindings = self.kernel.bind(device, &[&bound])?;
        let run = |count: u32| -> Result<std::time::Duration, ComputeError> {
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                self.kernel.set(&mut pass, &bindings);
                for _ in 0..count {
                    pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
                }
            }
            let commands = encoder.finish();
            let start = std::time::Instant::now();
            queue.submit([commands]);
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|e| ComputeError(format!("device poll failed: {e}")))?;
            Ok(start.elapsed())
        };
        run(1)?;
        run(repeats)
    }

    /// [`DecodeStage::run_with`] with `η_E` off.
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        mode: DecodeMode,
        uv: &[[f32; 2]],
    ) -> Result<Vec<DecodeOut<f32>>, ComputeError> {
        self.run_with(device, queue, chart, mode, None, uv)
    }

    /// Decodes `uv` with `chart` under `mode` toward the energy target `e_star` (`None` off, R-25), on the GPU: each
    /// point's `(m, r, p)`, `ICDescriptor` and `DEGENERATE` tag, in order. No GPU stage
    /// expands a patch ([`crate::deep`] does, on the CPU), so `DecodeMode::Linearised` is refused; a tag word the kernel never writes, a sample it left
    /// unwritten among them, is an error.
    pub fn run_with(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        mode: DecodeMode,
        e_star: Option<f32>,
        uv: &[[f32; 2]],
    ) -> Result<Vec<DecodeOut<f32>>, ComputeError> {
        self.run_held(device, queue, chart, mode, e_star, None, uv)
    }

    /// [`DecodeStage::run_with`] with `L_z` held at `lz_star` too (`None` off).
    #[allow(clippy::too_many_arguments)]
    pub fn run_held(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        mode: DecodeMode,
        e_star: Option<f32>,
        lz_star: Option<f32>,
        uv: &[[f32; 2]],
    ) -> Result<Vec<DecodeOut<f32>>, ComputeError> {
        if mode != DecodeMode::Full {
            return Err(ComputeError(
                "DECODE_MODE linearised: a patch is expanded on the CPU, never by the GPU's decode"
                    .to_owned(),
            ));
        }
        let words = self.dispatch_held(
            device,
            queue,
            chart,
            stage::flags(mode),
            e_star,
            lz_star,
            uv,
        )?;
        (0..uv.len())
            .map(|i| {
                let degenerate = stage::untag(words.tags[i]).map_err(|w| {
                    ComputeError(format!(
                        "sample {i}: tag word {w:#x} is no DEGENERATE reason (unwritten: {UNWRITTEN:#x})"
                    ))
                })?;
                Ok(DecodeOut {
                    ic: stage::read_ic(&words.ic, i),
                    descriptor: stage::read_descriptor(&words.descriptors, i),
                    degenerate,
                })
            })
            .collect()
    }
}

/// The decode stage's descriptor writer, `kernel::stage::decode::describe`, dispatched on `device` over `ics`, one
/// invocation each, under the fast-math `setting`: each one's `ICDescriptor` as the GPU stores it. Its pipeline is made
/// per call: a test's, never on a navigation path.
pub fn describe_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    ics: &[Ic<f32>],
    setting: FastMath,
) -> Result<Vec<ICDescriptor>, ComputeError> {
    if ics.is_empty() {
        return Ok(Vec::new());
    }
    let n = check_samples(ics.len(), &device.limits())?;
    let kernel = pipeline(
        device,
        &ComputeShader {
            label: DESCRIBE_ENTRY,
            wgsl,
            entry: DESCRIBE_ENTRY,
        },
        setting,
    )?;
    let mut words = vec![0; ics.len() * stage::ic_words()];
    for (i, ic) in ics.iter().enumerate() {
        stage::write_ic(&mut words, i, ic);
    }
    let input = buffer(device, "describe ic", &words, wgpu::BufferUsages::STORAGE);
    let count = ics.len() * stage::descriptor_words();
    let outputs = [output(
        device,
        "describe descriptors",
        f32::NAN.to_bits(),
        count,
    )];
    let read = dispatch_and_read(device, queue, &kernel, &[&input], &outputs, n)?;
    Ok((0..ics.len())
        .map(|i| stage::read_descriptor(&read[0], i))
        .collect())
}

/// The number of states `n` a [`canonicalise_gpu`] dispatch covers on a device with `limits`, or why it can't:
/// [`check_samples`]' workgroup count, and the output buffer, `kernel::stage::canon::canon_words()` per state, within
/// `max_storage_buffer_binding_size`.
pub fn check_canon_samples(n: usize, limits: &wgpu::Limits) -> Result<u32, ComputeError> {
    let checked = check_samples(n, limits)?;
    let bytes = (n * canon_stage::canon_words() * 4) as u64;
    if bytes > limits.max_storage_buffer_binding_size {
        return Err(ComputeError(format!(
            "{n} states need a {bytes} B output buffer, over the device's {} B",
            limits.max_storage_buffer_binding_size
        )));
    }
    Ok(checked)
}

/// Canonicalisation `C`, `kernel::stage::canon::canonicalise`: its pipeline, created once.
pub struct CanonStage {
    kernel: ComputeKernel,
}

impl CanonStage {
    /// The pipeline of `C`'s entry point in `wgsl`, created on `device` under the fast-math `setting`.
    pub fn new(device: &wgpu::Device, wgsl: &str, setting: FastMath) -> Result<Self, ComputeError> {
        let shader = ComputeShader {
            label: CANONICALISE_ENTRY,
            wgsl,
            entry: CANONICALISE_ENTRY,
        };
        let kernel = pipeline(device, &shader, setting)?;
        Ok(Self { kernel })
    }

    /// The compute stage's fast-math mode as compiled.
    pub fn mode(&self) -> StageMode {
        self.kernel.mode()
    }

    /// `C` dispatched over `ics`, one invocation each: each one's [`Canonical`] as the GPU computes it, its output words
    /// filled with NaN before the dispatch. No pipeline is created.
    pub fn dispatch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ics: &[Ic<f32>],
    ) -> Result<Vec<Canonical<f32>>, ComputeError> {
        if ics.is_empty() {
            return Ok(Vec::new());
        }
        let n = check_canon_samples(ics.len(), &device.limits())?;
        let count = ics.len() * canon_stage::canon_words();
        let mut words = vec![0; ics.len() * stage::ic_words()];
        for (i, ic) in ics.iter().enumerate() {
            stage::write_ic(&mut words, i, ic);
        }
        let input = buffer(
            device,
            "canonicalise ic",
            &words,
            wgpu::BufferUsages::STORAGE,
        );
        let outputs = [output(
            device,
            "canonicalise out",
            f32::NAN.to_bits(),
            count,
        )];
        let read = dispatch_and_read(device, queue, &self.kernel, &[&input], &outputs, n)?;
        Ok((0..ics.len())
            .map(|i| canon_stage::read_canonical(&read[0], i))
            .collect())
    }
}

/// [`CanonStage::dispatch`] with its pipeline made per call: a test's, never on a navigation path. No pipeline is made
/// for an empty `ics`.
pub fn canonicalise_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    ics: &[Ic<f32>],
    setting: FastMath,
) -> Result<Vec<Canonical<f32>>, ComputeError> {
    if ics.is_empty() {
        return Ok(Vec::new());
    }
    CanonStage::new(device, wgsl, setting)?.dispatch(device, queue, ics)
}

/// Canon's read-back, `kernel::stage::branch_read::canon`: its pipeline, created once.
pub struct BranchReadCanon {
    kernel: ComputeKernel,
}

impl BranchReadCanon {
    /// The pipeline of the read-back's canon entry in `wgsl`, created on `device` under the fast-math `setting`.
    pub fn new(device: &wgpu::Device, wgsl: &str, setting: FastMath) -> Result<Self, ComputeError> {
        let shader = ComputeShader {
            label: BRANCH_READ_CANON_ENTRY,
            wgsl,
            entry: BRANCH_READ_CANON_ENTRY,
        };
        let kernel = pipeline(device, &shader, setting)?;
        Ok(Self { kernel })
    }

    /// The compute stage's fast-math mode as compiled.
    pub fn mode(&self) -> StageMode {
        self.kernel.mode()
    }

    /// The read-back dispatched over `ics`, one invocation each: `kernel::stage::branch_read::CANON_WORDS` words per
    /// state, filled with NaN before the dispatch. No pipeline is created.
    pub fn dispatch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ics: &[Ic<f32>],
    ) -> Result<Vec<u32>, ComputeError> {
        if ics.is_empty() {
            return Ok(Vec::new());
        }
        let mut words = vec![0; ics.len() * stage::ic_words()];
        for (i, ic) in ics.iter().enumerate() {
            stage::write_ic(&mut words, i, ic);
        }
        run_kernel(
            device,
            queue,
            (&self.kernel, BRANCH_READ_CANON_ENTRY),
            &words,
            (ics.len(), branch_read::CANON_WORDS),
        )
    }
}

/// The read-back of the decode variant `V`'s branches (`kernel::stage::branch_read`): its pipeline, created once.
pub struct BranchReadStage<V: BranchVariant> {
    kernel: ComputeKernel,
    variant: PhantomData<V>,
}

impl<V: BranchVariant> BranchReadStage<V> {
    /// The pipeline of `V`'s read-back entry point in `wgsl`, created on `device` under the fast-math `setting`.
    pub fn new(device: &wgpu::Device, wgsl: &str, setting: FastMath) -> Result<Self, ComputeError> {
        let kernel = pipeline(
            device,
            &ComputeShader {
                label: V::READ_ENTRY,
                wgsl,
                entry: V::READ_ENTRY,
            },
            setting,
        )?;
        Ok(Self {
            kernel,
            variant: PhantomData,
        })
    }

    /// The compute stage's fast-math mode as compiled.
    pub fn mode(&self) -> StageMode {
        self.kernel.mode()
    }

    /// Dispatches the read-back once over `uv`, one invocation per point, with `chart`'s parameters and the energy target
    /// `e_star` as the uniform: `kernel::stage::branch_read::DECODE_WORDS` words per point, zero before the dispatch, so a
    /// sample the kernel did not write reads as no branch present. No pipeline is created.
    pub fn dispatch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chart: &V::Chart,
        e_star: Option<f32>,
        uv: &[[f32; 2]],
    ) -> Result<Vec<u32>, ComputeError> {
        if uv.is_empty() {
            return Ok(Vec::new());
        }
        let per = branch_read::DECODE_WORDS;
        let n = check_output_words(uv.len(), per, &device.limits())?;
        let uniforms = DecodeUniforms {
            chart: chart.uniform(),
            flags: [0, 0, 0, 0].into(),
            energy: stage::energy(e_star),
        };
        let uniform = buffer(
            device,
            "branch read uniforms",
            &uniform_words(&uniforms),
            wgpu::BufferUsages::UNIFORM,
        );
        let points: Vec<u32> = uv.iter().flatten().map(|x| x.to_bits()).collect();
        let points = buffer(
            device,
            "branch read uv",
            &points,
            wgpu::BufferUsages::STORAGE,
        );
        let outputs = [output(device, "branch read out", 0, uv.len() * per)];
        let mut read = dispatch_and_read(
            device,
            queue,
            &self.kernel,
            &[&uniform, &points],
            &outputs,
            n,
        )?;
        Ok(read.remove(0))
    }
}

/// The number of samples `n` a dispatch writing `words` words per sample, and no descriptors, covers on a device with
/// `limits`, or why it can't: one invocation per sample at the workgroup size 64, so `⌈n/64⌉` workgroups, at most
/// `max_compute_workgroups_per_dimension`; and the output buffer within `max_storage_buffer_binding_size`.
pub fn check_output_words(
    n: usize,
    words: usize,
    limits: &wgpu::Limits,
) -> Result<u32, ComputeError> {
    let groups = n.div_ceil(64);
    if groups > limits.max_compute_workgroups_per_dimension as usize {
        return Err(ComputeError(format!(
            "{n} samples need {groups} workgroups of 64, over the device's {}",
            limits.max_compute_workgroups_per_dimension
        )));
    }
    let bytes = (n * words * 4) as u64;
    if bytes > limits.max_storage_buffer_binding_size {
        return Err(ComputeError(format!(
            "{n} samples need a {bytes} B output buffer, over the device's {} B",
            limits.max_storage_buffer_binding_size
        )));
    }
    u32::try_from(n).map_err(|_| ComputeError(format!("{n} samples: over u32")))
}

/// Dispatches the entry point `entry` of `wgsl` over `n` samples, `input` bound first and an output of `per` words per
/// sample, filled with NaN before the dispatch, second, under the fast-math `setting`, and reads the output back.
fn run_entry(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (wgsl, entry): (&str, &'static str),
    input: &[u32],
    (n, per): (usize, usize),
    setting: FastMath,
) -> Result<Vec<u32>, ComputeError> {
    check_output_words(n, per, &device.limits())?;
    let kernel = pipeline(
        device,
        &ComputeShader {
            label: entry,
            wgsl,
            entry,
        },
        setting,
    )?;
    run_kernel(device, queue, (&kernel, entry), input, (n, per))
}

/// `kernel` dispatched over `n` samples of `input`, `per` words each, its output filled with NaN first.
fn run_kernel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (kernel, entry): (&ComputeKernel, &str),
    input: &[u32],
    (n, per): (usize, usize),
) -> Result<Vec<u32>, ComputeError> {
    let samples = check_output_words(n, per, &device.limits())?;
    let input = buffer(device, entry, input, wgpu::BufferUsages::STORAGE);
    let outputs = [output(device, entry, f32::NAN.to_bits(), n * per)];
    let mut read = dispatch_and_read(device, queue, kernel, &[&input], &outputs, samples)?;
    Ok(read.remove(0))
}

/// Encode `E` under the default links, `kernel::stage::encode::encode`, dispatched on `device` over `ics`, one
/// invocation each, under the fast-math `setting`: each one's `z`, `α`, `β` and report as the GPU computes them, its
/// output words filled with NaN before the dispatch. Its pipeline is made per call: a test's, never on a navigation
/// path.
pub fn encode_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    ics: &[Ic<f32>],
    setting: FastMath,
) -> Result<Vec<EncodeOut>, ComputeError> {
    if ics.is_empty() {
        return Ok(Vec::new());
    }
    let mut words = vec![0; ics.len() * stage::ic_words()];
    for (i, ic) in ics.iter().enumerate() {
        stage::write_ic(&mut words, i, ic);
    }
    let read = run_entry(
        device,
        queue,
        (wgsl, ENCODE_ENTRY),
        &words,
        (ics.len(), encode_stage::encode_words()),
        setting,
    )?;
    Ok((0..ics.len())
        .map(|i| encode_stage::read_encoded(&read, i))
        .collect())
}

/// The encode's `β`, `kernel::stage::encode::beta`, dispatched on `device` over the operands `lambda_t`, each
/// `(λ̃_x, λ̃_y)` passed by its bits, `±0` kept, under the fast-math `setting`: each one's `β` as the GPU computes it.
/// Its pipeline is made per call: a test's.
pub fn beta_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    lambda_t: &[[f32; 2]],
    setting: FastMath,
) -> Result<Vec<f32>, ComputeError> {
    if lambda_t.is_empty() {
        return Ok(Vec::new());
    }
    let words: Vec<u32> = lambda_t
        .as_flattened()
        .iter()
        .map(|x| x.to_bits())
        .collect();
    let read = run_entry(
        device,
        queue,
        (wgsl, BETA_ENTRY),
        &words,
        (lambda_t.len(), 1),
        setting,
    )?;
    Ok(read.into_iter().map(f32::from_bits).collect())
}

/// The kernel's own f32 `atan2` (`kernel::arctan`; RQ-628), `kernel::stage::encode::arctangent`, dispatched on `device`
/// over the operands `yx`, each `(y, x)` passed by its bits, `±0` kept, under the fast-math `setting`: each one's
/// `atan2(y, x)` as the GPU computes it. Its pipeline is made per call: a test's.
pub fn arctan2_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    yx: &[[f32; 2]],
    setting: FastMath,
) -> Result<Vec<f32>, ComputeError> {
    if yx.is_empty() {
        return Ok(Vec::new());
    }
    let words: Vec<u32> = yx.as_flattened().iter().map(|x| x.to_bits()).collect();
    let read = run_entry(
        device,
        queue,
        (wgsl, ARCTANGENT_ENTRY),
        &words,
        (yx.len(), 1),
        setting,
    )?;
    Ok(read.into_iter().map(f32::from_bits).collect())
}

/// The kernel's own f32 sine and cosine (`kernel::trig`), `kernel::stage::decode::sine_cosine`, dispatched on `device`
/// over the arguments `xs`, each passed by its bits, under the fast-math `setting`: each one's `(sin x, cos x)` as the
/// GPU computes them. Its pipeline is made per call: a test's.
pub fn sine_cosine_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wgsl: &str,
    xs: &[f32],
    setting: FastMath,
) -> Result<Vec<(f32, f32)>, ComputeError> {
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let words: Vec<u32> = xs.iter().map(|x| x.to_bits()).collect();
    let read = run_entry(
        device,
        queue,
        (wgsl, SINE_COSINE_ENTRY),
        &words,
        (xs.len(), 2),
        setting,
    )?;
    Ok(read
        .chunks_exact(2)
        .map(|w| (f32::from_bits(w[0]), f32::from_bits(w[1])))
        .collect())
}

/// [`decode_only_with`] with `η_E` off.
pub fn decode_only<C, S>(
    chart: &C,
    uv: [f64; 2],
    sim_key: &SimConfig,
) -> Result<DecodeOut<f64>, ComputeError>
where
    C: ChartDecode,
    S: Selection,
    f64: From<C::Param>,
{
    decode_only_with::<C, S>(chart, uv, sim_key, None)
}

/// parity_contract §1's `decodeOnly(chart, uv, simKey)`: the decode stage's source at f64, `chart` under the selection
/// `S` at `uv` toward the energy target `e_star` (`None` off, R-25), giving the `(m, r, p)`, the `ICDescriptor` and the
/// `DEGENERATE` tag. `chart`'s parameters are widened to f64, never narrowed, so a chart held at f32, the GPU's, decodes
/// here from exactly the parameters the kernel reads; `uv` and `e_star` are f64, as the CPU path's own values are, and
/// the dispatch's f32 point and target, widened, decode here from exactly the values the kernel reads. The `Option` is
/// the dispatch's: `None` off, `Some(0)` a real target (R-25).
///
/// From the sim key it reads what binds a decode: the kernel variant, which must be the physics kernel, since the
/// bring-up mode writes a pattern and decodes nothing (R-75). The chart and the plane are `chart` itself (for the
/// latent chart, `sim_key.plane`'s `z₀, q₁, q₂`), and the link set is `S`: the sim key's chart and links groups are empty
/// until the requirements that fill them (R-133). `E*` changes the decoded IC, so it is on the sim key, among the
/// chart's params (gui_state_contract §2); it is passed here as the chart is, `e_star`, for the same reason.
pub fn decode_only_with<C, S>(
    chart: &C,
    uv: [f64; 2],
    sim_key: &SimConfig,
    e_star: Option<f64>,
) -> Result<DecodeOut<f64>, ComputeError>
where
    C: ChartDecode,
    S: Selection,
    f64: From<C::Param>,
{
    if sim_key.kernel_variant != KernelVariant::Physics {
        return Err(ComputeError(format!(
            "kernel variant {:?}: only the physics kernel decodes",
            sim_key.kernel_variant
        )));
    }
    Ok(stage::sample_with::<C, S, f64>(chart, uv[0], uv[1], e_star))
}

/// [`decode_only_with`] with `L_z` held at `lz_star` too (`None` off), where the chart leaves it free
/// (`kernel::chart::Chart::lz_hold`): `kernel::stage::decode::sample_held`, which is `η_E`'s result bit for bit where
/// `lz_star` is `None`. The view is validated first ([`crate::chart_validate::validate_holds`]), so a chart with `L_z` as
/// an axis refuses a hold and the decode never silently ignores one. `lz_star` is the dispatch's value widened:
/// [`DecodeStage::dispatch_held`] reads its f32 bits.
pub fn decode_held_with<C, S>(
    chart: &C,
    uv: [f64; 2],
    sim_key: &SimConfig,
    e_star: Option<f64>,
    lz_star: Option<f64>,
) -> Result<DecodeOut<f64>, ComputeError>
where
    C: ChartDecode,
    S: Selection,
    f64: From<C::Param>,
{
    if sim_key.kernel_variant != KernelVariant::Physics {
        return Err(ComputeError(format!(
            "kernel variant {:?}: only the physics kernel decodes",
            sim_key.kernel_variant
        )));
    }
    validate_holds(chart, e_star, lz_star).map_err(|r| ComputeError(r.to_string()))?;
    Ok(stage::sample_held::<C, S, f64>(
        chart, uv[0], uv[1], e_star, lz_star,
    ))
}

/// The decode stage's uniform for `chart` under `flags` and the holds `e_star`, `lz_star`: the row
/// `kernel::stage::decode::hold` writes, the one place the engine builds it.
pub fn held_uniforms<C: UniformChart>(
    chart: &C,
    flags: u32,
    e_star: Option<f32>,
    lz_star: Option<f32>,
) -> DecodeUniforms {
    DecodeUniforms {
        chart: chart.uniform(),
        flags: [flags, 0, 0, 0].into(),
        energy: stage::hold(e_star, lz_star),
    }
}
