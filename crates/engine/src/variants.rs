//! The survey's compiled entries: regularisation × stepper × FTLE shadow, `copy_index` a uniform. The chart is no part of
//! an entry: every view is decoded on the CPU into records, so a chart costs the GPU nothing to switch to.

use std::collections::BTreeMap;

use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;

// --- The survey's baked variants: regularisation × stepper × FTLE shadow, `copy_index` a uniform --------------------

use kernel::occupant::table::{default_occupant, Tier};
use kernel::occupant::Occupant;
use kernel::stage::survey_variants::{shadow_words, VariantModule, FTLE_MODULES, PLAIN_MODULES};

use crate::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper};
use crate::field::ensemble::offset;
use crate::flat_grid::{FlatGrid, Slots};

/// The stepper of the production occupant `o`.
pub fn stepper_of(o: Occupant) -> Stepper {
    match o {
        Occupant::Kdk => Stepper::Kdk,
        Occupant::Yoshida4 => Stepper::Yoshida4,
        Occupant::Yoshida6 => Stepper::Yoshida6,
        Occupant::Rk4 => Stepper::Rk4,
    }
}

/// The module of `integrator` with the shadow `ftle`, from the kernel's table of them; `None` for the default pair (its
/// entry is in the base module) and for a pair the kernel bakes no such module of.
fn module(integrator: Integrator, ftle: bool) -> Option<&'static VariantModule> {
    let (regularisation, stepper) = (integrator.regularisation.id(), integrator.stepper.id());
    let table = if ftle { FTLE_MODULES } else { PLAIN_MODULES };
    table
        .iter()
        .find(|m| m.regularisation == regularisation && m.stepper == stepper)
}

/// The entry of `integrator` with the shadow off, as naga writes its name (`stage_survey_variants_` and the kernel's
/// function), or `None` where the kernel bakes no entry. The default pair's is in the base module, every other pair's in a
/// module of its own ([`SurveyVariant::wgsl_path`]).
pub fn plain_entry(integrator: Integrator) -> Option<&'static str> {
    if integrator == Integrator::default() {
        return Some(crate::flat_grid::SURVEY_ENTRY);
    }
    module(integrator, false).map(|m| m.entry)
}

/// The entry of `integrator` with the shadow on: only the `none` pairs have one, a regularised pair's joint shadow march
/// not being built (`kernel::driver::producer`).
pub fn ftle_entry(integrator: Integrator) -> Option<&'static str> {
    module(integrator, true).map(|m| m.entry)
}

/// The host lane of `integrator`'s shadow-off entry, the CPU arm of the GPU's: the kernel's lane at the entry's own type
/// (`kernel::stage::survey_variants::PLAIN_LANES`, written by the macro that writes the entries), the default's at the
/// survey's occupant. `None` where the survey bakes no entry of the pair.
pub fn plain_lane(integrator: Integrator) -> Option<kernel::stage::survey_variants::PlainLane> {
    let entry = plain_entry(integrator)?;
    if entry == crate::flat_grid::SURVEY_ENTRY {
        return Some(
            kernel::stage::survey_variants::variant_lane::<kernel::stage::survey::SurveyOccupant>,
        );
    }
    let name = entry.strip_prefix("stage_survey_variants_")?;
    kernel::stage::survey_variants::PLAIN_LANES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|&(_, lane)| lane)
}

/// One compiled survey entry: a pair (regularisation × stepper) and the shadow on or off. Nothing else is baked: the
/// chart is decoded on the CPU into records, the links are the decode's, and the ensemble is `copy_index`, a uniform.
/// Built by [`SurveyVariant::new`] alone, so it always names an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurveyVariant {
    /// The pair.
    pub integrator: Integrator,
    /// Whether the Benettin shadow is marched beside each sample.
    pub ftle: bool,
    entry: &'static str,
}

/// A pair no entry is compiled for: the integrator and the shadow asked of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoVariant {
    /// The pair.
    pub integrator: Integrator,
    /// The shadow.
    pub ftle: bool,
}

impl SurveyVariant {
    /// The variant of `integrator` with the shadow `ftle`; `Err` for a pair the kernel bakes no such entry of: a
    /// regularised pair with the shadow, whose joint march is not built (its shadow would be the failed one and the
    /// exponent would read invalid).
    pub fn new(integrator: Integrator, ftle: bool) -> Result<Self, NoVariant> {
        let entry = if ftle {
            ftle_entry(integrator)
        } else {
            plain_entry(integrator)
        };
        entry
            .map(|entry| SurveyVariant {
                integrator,
                ftle,
                entry,
            })
            .ok_or(NoVariant { integrator, ftle })
    }

    /// The variant `sim` selects, with the shadow `ftle`: its sim key's integrator.
    pub fn of_sim(sim: &SimConfig, ftle: bool) -> Result<Self, NoVariant> {
        Self::new(sim.integrator, ftle)
    }

    /// Every compiled variant.
    pub fn all() -> Vec<SurveyVariant> {
        Regularisation::ALL
            .iter()
            .flat_map(|&regularisation| {
                Stepper::ALL.iter().flat_map(move |&stepper| {
                    [false, true].map(|ftle| {
                        SurveyVariant::new(
                            Integrator {
                                regularisation,
                                stepper,
                            },
                            ftle,
                        )
                    })
                })
            })
            .filter_map(Result::ok)
            .collect()
    }

    /// The entry's name as naga writes it.
    pub fn entry(self) -> &'static str {
        self.entry
    }

    /// The path of the variant's WGSL under `target/spirv` (and of its SPIR-V beside it, `.spv`): the base module's
    /// `survey.wgsl` for the default pair, else `variants/<regularisation>/<stepper>/survey[_ftle].wgsl`.
    pub fn wgsl_path(self) -> String {
        module_path(self.integrator, self.ftle, "wgsl")
    }

    /// Whether the pair owns its time mapping, so no shadow is marched beside it (`kernel::driver::producer`).
    pub fn owns_time_mapping(self) -> bool {
        self.integrator.pair().owns_time_mapping()
    }

    /// The words of shadow state a slot of this variant holds: none with the shadow off.
    pub fn shadow_words(self) -> usize {
        if self.ftle {
            shadow_words()
        } else {
            0
        }
    }

    /// The buffers the entry binds: the uniform, the thresholds, the records and the `SimState` slots, then with the
    /// shadow on its buffer and its Benettin uniform.
    pub fn bindings(self) -> usize {
        if self.ftle {
            6
        } else {
            4
        }
    }
}

/// The file of a module under `target/spirv`, with `extension` (`spv` or `wgsl`).
pub fn module_path(integrator: Integrator, ftle: bool, extension: &str) -> String {
    if !ftle && integrator == Integrator::default() {
        return format!("survey.{extension}");
    }
    let stem = if ftle { "survey_ftle" } else { "survey" };
    format!(
        "variants/{}/{}/{stem}.{extension}",
        integrator.regularisation.id(),
        integrator.stepper.id()
    )
}

/// The directory of a release archive that holds the GPU modules, beside the binary.
pub const SHIPPED_DIR: &str = "spirv";

/// The files a release ships, relative to [`SHIPPED_DIR`]: the WGSL translation of every variant's module
/// ([`SurveyVariant::wgsl_path`]), in a fixed order. The one list the archive's packer, the app's finder and the layout
/// test read: the app reads WGSL (`compute::pipeline` takes it) and nothing reads the SPIR-V beside it, so no `.spv` is
/// shipped.
pub fn shipped_files() -> Vec<String> {
    let mut files: Vec<String> = SurveyVariant::all()
        .into_iter()
        .map(SurveyVariant::wgsl_path)
        .collect();
    files.sort();
    files.dedup();
    files
}

/// The directory the app reads its GPU modules from: [`SHIPPED_DIR`] beside the binary (a release archive's layout),
/// else `target/spirv` of the working directory (where `cargo xtask build-kernel` writes them); the first that holds
/// the default pair's module. `None` where neither does: the app then has no GPU backend.
#[cfg(not(target_arch = "wasm32"))]
pub fn find_modules() -> Option<std::path::PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(SHIPPED_DIR)));
    let built = std::path::PathBuf::from("target").join("spirv");
    let default = module_path(Integrator::default(), false, "wgsl");
    beside
        .into_iter()
        .chain([built])
        .find(|dir| dir.join(&default).is_file())
}

/// One module to build: its pair, the shadow, the `kernel` feature that bakes it, and its files under `target/spirv`.
/// What `cargo xtask build-kernel` builds the variant modules from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleBuild {
    /// The feature of `kernel` that bakes the module's entry.
    pub feature: &'static str,
    /// The entry's name as naga writes it: the one entry the module holds.
    pub entry: &'static str,
    /// The module's SPIR-V, relative to the workspace root.
    pub spv: String,
    /// The module's WGSL translation, relative to the workspace root.
    pub wgsl: String,
}

/// Every variant module the kernel builds beyond the base module, in a fixed order.
pub fn module_builds() -> Vec<ModuleBuild> {
    let all = || {
        Regularisation::ALL.iter().flat_map(|&regularisation| {
            Stepper::ALL.iter().flat_map(move |&stepper| {
                [false, true].map(move |ftle| {
                    (
                        Integrator {
                            regularisation,
                            stepper,
                        },
                        ftle,
                    )
                })
            })
        })
    };
    all()
        .filter(|&(i, ftle)| module(i, ftle).is_some())
        .map(|(i, ftle)| {
            let path = |ext| format!("target/spirv/{}", module_path(i, ftle, ext));
            ModuleBuild {
                feature: module(i, ftle).map_or("", |m| m.feature),
                entry: module(i, ftle).map_or("", |m| m.entry),
                spv: path("spv"),
                wgsl: path("wgsl"),
            }
        })
        .collect()
}

/// The trajectories one render pixel integrates: `E + 1` samples, each with its shadow where the FTLE variant is
/// bound.
pub fn trajectories_per_pixel(copies: u32, ftle: bool) -> u32 {
    (copies + 1) * if ftle { 2 } else { 1 }
}

/// What picks a variant: the sim key's integrator, the shadow, and the ensemble's `E`, which picks none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// The integrator pair.
    pub integrator: Integrator,
    /// The shadow.
    pub ftle: bool,
    /// The copies beside copy 0.
    pub copies: u32,
}

/// An edit of the view's state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// Pan, zoom or tilt: new records and uniforms, never a new pipeline.
    Navigation,
    /// A tier change: the stepper its table binds ([`default_occupant`]), unregularised, and its `E`.
    // The stepper the tier binds is the one thing a tier changes that an entry is compiled for.
    Tier(Tier),
    /// The shadow switched.
    Ftle(bool),
    /// The ensemble's `E` set.
    Copies(u32),
}

impl Selection {
    /// The selection after `edit`.
    pub fn apply(self, edit: Edit) -> Selection {
        match edit {
            Edit::Navigation => self,
            Edit::Tier(t) => Selection {
                integrator: Integrator {
                    regularisation: Regularisation::None,
                    stepper: stepper_of(default_occupant(t)),
                },
                copies: crate::field::ensemble::copies(t),
                ..self
            },
            Edit::Ftle(ftle) => Selection { ftle, ..self },
            Edit::Copies(copies) => Selection { copies, ..self },
        }
    }

    /// The compiled variant the selection dispatches.
    pub fn variant(self) -> Result<SurveyVariant, NoVariant> {
        SurveyVariant::new(self.integrator, self.ftle)
    }

    /// The trajectories per pixel ([`trajectories_per_pixel`]).
    pub fn trajectories(self) -> u32 {
        trajectories_per_pixel(self.copies, self.ftle)
    }
}

/// Pipelines of the survey's variants, each made on its first use and kept: a selection's variant is a lookup, and an
/// edit that selects a variant already made creates nothing.
pub struct VariantTable<P> {
    made: BTreeMap<SurveyVariant, P>,
}

impl<P> Default for VariantTable<P> {
    fn default() -> Self {
        Self {
            made: BTreeMap::new(),
        }
    }
}

impl<P> VariantTable<P> {
    /// The pipeline of `variant`, made by `create` the first time.
    pub fn get<E>(
        &mut self,
        variant: SurveyVariant,
        create: impl FnOnce(SurveyVariant) -> Result<P, E>,
    ) -> Result<&P, E> {
        use std::collections::btree_map::Entry;
        Ok(match self.made.entry(variant) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(create(variant)?),
        })
    }

    /// The variants made so far.
    pub fn made(&self) -> impl Iterator<Item = SurveyVariant> + '_ {
        self.made.keys().copied()
    }

    /// Makes every variant of `wanted` not yet made, each on its own thread, and keeps the ones that succeed; the
    /// first error is returned. Pipeline creation is the cost of a variant (a software driver compiles each entry
    /// for minutes), and entries do not depend on one another.
    pub fn prepare<E: Send>(
        &mut self,
        wanted: &[SurveyVariant],
        create: impl Fn(SurveyVariant) -> Result<P, E> + Sync,
    ) -> Result<(), E>
    where
        P: Send,
    {
        let mut missing: Vec<SurveyVariant> = wanted
            .iter()
            .copied()
            .filter(|v| !self.made.contains_key(v))
            .collect();
        missing.sort();
        missing.dedup();
        let create = &create;
        let results: Vec<(SurveyVariant, Result<P, E>)> = std::thread::scope(|s| {
            let handles: Vec<_> = missing
                .iter()
                .map(|&v| s.spawn(move || (v, create(v))))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                .collect()
        });
        let mut first = None;
        for (v, r) in results {
            match r {
                Ok(p) => {
                    self.made.insert(v, p);
                }
                Err(e) => {
                    first.get_or_insert(e);
                }
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// Where a variant's WGSL comes from: read when the variant is first made, never before.
pub struct ModuleLoader(Box<dyn Fn(SurveyVariant) -> Result<String, ComputeError> + Send + Sync>);

impl ModuleLoader {
    /// A loader that calls `load`.
    pub fn new(
        load: impl Fn(SurveyVariant) -> Result<String, ComputeError> + Send + Sync + 'static,
    ) -> Self {
        Self(Box::new(load))
    }

    /// A loader that reads each variant's file ([`SurveyVariant::wgsl_path`]) under `dir`, `target/spirv` as
    /// `cargo xtask build-kernel` writes it.
    pub fn from_dir(dir: impl Into<std::path::PathBuf>) -> Self {
        let dir = dir.into();
        Self::new(move |v| {
            let path = dir.join(v.wgsl_path());
            std::fs::read_to_string(&path).map_err(|e| {
                ComputeError(format!(
                    "{}: {e}; run `cargo xtask build-kernel` first",
                    path.display()
                ))
            })
        })
    }

    /// The WGSL of `variant`'s module.
    pub fn load(&self, variant: SurveyVariant) -> Result<String, ComputeError> {
        (self.0)(variant)
    }
}

/// The survey variants' compute pipelines, each made on first use from its own module ([`ModuleLoader`]) through
/// [`pipeline`] under the fast-math `setting`.
pub struct SurveyVariantPipelines {
    modules: ModuleLoader,
    setting: FastMath,
    table: VariantTable<ComputeKernel>,
}

impl SurveyVariantPipelines {
    /// Pipelines from `modules`; no module is read and no pipeline created yet.
    pub fn new(modules: ModuleLoader, setting: FastMath) -> Self {
        Self {
            modules,
            setting,
            table: VariantTable::default(),
        }
    }

    /// The pipeline of `variant` on `device`.
    pub fn get(
        &mut self,
        device: &wgpu::Device,
        variant: SurveyVariant,
    ) -> Result<&ComputeKernel, ComputeError> {
        let (modules, setting) = (&self.modules, self.setting);
        self.table
            .get(variant, |v| make(device, modules, setting, v))
    }

    /// Creates the pipelines of `variants` not yet made, concurrently (see [`VariantTable::prepare`]).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        variants: &[SurveyVariant],
    ) -> Result<(), ComputeError> {
        let (modules, setting) = (&self.modules, self.setting);
        self.table
            .prepare(variants, |v| make(device, modules, setting, v))
    }

    /// The variants created so far.
    pub fn made(&self) -> impl Iterator<Item = SurveyVariant> + '_ {
        self.table.made()
    }
}

/// `variant`'s pipeline: its module's WGSL read, then compiled.
fn make(
    device: &wgpu::Device,
    modules: &ModuleLoader,
    setting: FastMath,
    variant: SurveyVariant,
) -> Result<ComputeKernel, ComputeError> {
    let wgsl = modules.load(variant)?;
    pipeline(
        device,
        &ComputeShader {
            label: variant.entry(),
            wgsl: &wgsl,
            entry: variant.entry(),
        },
        setting,
    )
}

impl FlatGrid {
    /// The window point of copy `k` of sample `i`: the texel's centre moved by Halton (2,3) point `k` minus ½ of a
    /// texel along each axis, `((x + ½ + oₓ)/W, (y + ½ + o_y)/W)`. Copy 0 is [`FlatGrid::point`] as it is, the
    /// un-jittered centre, never the centre plus a zero offset.
    pub fn copy_point(&self, i: usize, k: u32) -> [f64; 2] {
        if k == 0 {
            return self.point(i);
        }
        let [x, y] = self.texel(i);
        let w = self.width() as f64;
        let [ox, oy] = offset(k);
        [(x as f64 + 0.5 + ox) / w, (y as f64 + 0.5 + oy) / w]
    }

    /// The records and slots of copy 0 and `copies` more, copy-major, each copy's sample decoded at its
    /// [`FlatGrid::copy_point`]: [`FlatGrid::latent_records`] for copy 0, and for the others the same decode at the
    /// jittered point.
    pub fn latent_copies(
        &self,
        chart: &kernel::chart::Latent<f32>,
        window: crate::contract::sim_config::Window,
        sim: &crate::contract::sim_config::SimConfig,
        radius: kernel::detect::collision::CollisionRadius,
        k_stop: u32,
        copies: u32,
    ) -> Result<Slots, ComputeError> {
        let mut out = Slots::with_capacity(self.samples() * (copies as usize + 1));
        for k in 0..=copies {
            for i in 0..self.samples() {
                let [s, t] = self.copy_point(i, k);
                let decoded = crate::decode_dispatch::decode_only_with::<
                    kernel::chart::Latent<f32>,
                    kernel::generated::links::Defaults,
                >(chart, window.at(s, t), sim, None)?;
                out.push(
                    &crate::first_slice::narrow(&decoded.ic),
                    decoded.degenerate,
                    radius,
                    k_stop,
                );
            }
        }
        Ok(out)
    }
}
