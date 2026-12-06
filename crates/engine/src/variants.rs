//! The survey's compiled entries: integrator occupant × FTLE shadow, `copy_index` a uniform. The chart is no part of
//! an entry: every view is decoded on the CPU into records, so a chart costs the GPU nothing to switch to.

use std::collections::BTreeMap;

use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;

// --- The survey's baked variants: occupant × FTLE shadow, `copy_index` a uniform ---------------------------------------

use kernel::occupant::table::{default_occupant, Tier};
use kernel::occupant::Occupant;
use kernel::stage::survey_variants::shadow_words;

use crate::field::ensemble::offset;
use crate::flat_grid::{FlatGrid, Slots};

/// The integrator occupant a survey entry is compiled for: the default, Heggie × RK4 (the flat grid's), or one of the
/// production steppers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SurveyOccupant {
    /// Heggie × RK4 under Eq. 22, the survey's default.
    Heggie,
    /// The KDK leapfrog.
    Kdk,
    /// Yoshida's fourth-order composition.
    Yoshida4,
    /// Yoshida's sixth-order composition.
    Yoshida6,
    /// The classical fourth-order Runge–Kutta method.
    Rk4,
}

impl SurveyOccupant {
    /// Every occupant a survey entry is compiled for.
    pub const ALL: [SurveyOccupant; 5] = [
        SurveyOccupant::Heggie,
        SurveyOccupant::Kdk,
        SurveyOccupant::Yoshida4,
        SurveyOccupant::Yoshida6,
        SurveyOccupant::Rk4,
    ];

    /// The survey occupant of the production stepper `o`.
    pub fn of(o: Occupant) -> Self {
        match o {
            Occupant::Kdk => SurveyOccupant::Kdk,
            Occupant::Yoshida4 => SurveyOccupant::Yoshida4,
            Occupant::Yoshida6 => SurveyOccupant::Yoshida6,
            Occupant::Rk4 => SurveyOccupant::Rk4,
        }
    }

    /// Whether the occupant owns its time mapping, so no shadow is marched beside it (`kernel::driver::producer`).
    pub fn owns_time_mapping(self) -> bool {
        self == SurveyOccupant::Heggie
    }
}

/// One compiled survey entry: an occupant and the shadow on or off. Nothing else is baked: the chart is decoded on
/// the CPU into records, the links are the decode's, and the ensemble is `copy_index`, a uniform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurveyVariant {
    /// The occupant.
    pub occupant: SurveyOccupant,
    /// Whether the Benettin shadow is marched beside each sample.
    pub ftle: bool,
}

/// A pair no entry is compiled for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoVariant(pub SurveyVariant);

impl SurveyVariant {
    /// The variant of `occupant` with the shadow `ftle`; `Err` for the default occupant with the shadow, whose joint
    /// march is not built (its shadow would be the failed one and the exponent would read invalid).
    pub fn new(occupant: SurveyOccupant, ftle: bool) -> Result<Self, NoVariant> {
        let v = SurveyVariant { occupant, ftle };
        if ftle && occupant.owns_time_mapping() {
            return Err(NoVariant(v));
        }
        Ok(v)
    }

    /// Every compiled variant: the default occupant without the shadow, and each stepper with and without.
    pub fn all() -> Vec<SurveyVariant> {
        SurveyOccupant::ALL
            .iter()
            .flat_map(|&o| [false, true].map(|f| SurveyVariant::new(o, f)))
            .filter_map(Result::ok)
            .collect()
    }

    /// The entry's name as naga writes it, `stage_survey_` and its module's name then the function's.
    pub fn entry(self) -> &'static str {
        match (self.occupant, self.ftle) {
            (SurveyOccupant::Heggie, _) => crate::flat_grid::SURVEY_ENTRY,
            (SurveyOccupant::Kdk, false) => "stage_survey_variants_survey_kdk_plain",
            (SurveyOccupant::Kdk, true) => "stage_survey_variants_survey_kdk_ftle",
            (SurveyOccupant::Yoshida4, false) => "stage_survey_variants_survey_yoshida4_plain",
            (SurveyOccupant::Yoshida4, true) => "stage_survey_variants_survey_yoshida4_ftle",
            (SurveyOccupant::Yoshida6, false) => "stage_survey_variants_survey_yoshida6_plain",
            (SurveyOccupant::Yoshida6, true) => "stage_survey_variants_survey_yoshida6_ftle",
            (SurveyOccupant::Rk4, false) => "stage_survey_variants_survey_rk4_plain",
            (SurveyOccupant::Rk4, true) => "stage_survey_variants_survey_rk4_ftle",
        }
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

/// The trajectories one render pixel integrates: `E + 1` samples, each with its shadow where the FTLE variant is
/// bound.
pub fn trajectories_per_pixel(copies: u32, ftle: bool) -> u32 {
    (copies + 1) * if ftle { 2 } else { 1 }
}

/// What picks a variant: the bound occupant, the shadow, and the ensemble's `E`, which picks none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// The occupant.
    pub occupant: SurveyOccupant,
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
    /// A tier change: the occupant its table binds ([`default_occupant`]) and its `E`.
    // The occupant the tier binds is the one thing a tier changes that an entry is compiled for.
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
                occupant: SurveyOccupant::of(default_occupant(t)),
                copies: crate::field::ensemble::copies(t),
                ..self
            },
            Edit::Ftle(ftle) => Selection { ftle, ..self },
            Edit::Copies(copies) => Selection { copies, ..self },
        }
    }

    /// The compiled variant the selection dispatches.
    pub fn variant(self) -> Result<SurveyVariant, NoVariant> {
        SurveyVariant::new(self.occupant, self.ftle)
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
    /// The pipeline of `variant`, made by `create` from its entry the first time.
    pub fn get<E>(
        &mut self,
        variant: SurveyVariant,
        create: impl FnOnce(&'static str) -> Result<P, E>,
    ) -> Result<&P, E> {
        use std::collections::btree_map::Entry;
        Ok(match self.made.entry(variant) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(create(variant.entry())?),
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
        create: impl Fn(&'static str) -> Result<P, E> + Sync,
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
                .map(|&v| s.spawn(move || (v, create(v.entry()))))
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

/// The survey variants' compute pipelines from the survey's module `wgsl`, each created through [`pipeline`] under the
/// fast-math `setting` on first use.
pub struct SurveyVariantPipelines {
    wgsl: String,
    setting: FastMath,
    table: VariantTable<ComputeKernel>,
}

impl SurveyVariantPipelines {
    /// Pipelines from `wgsl` (`target/spirv/survey.wgsl`); none is created yet.
    pub fn new(wgsl: String, setting: FastMath) -> Self {
        Self {
            wgsl,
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
        let (wgsl, setting) = (&self.wgsl, self.setting);
        self.table.get(variant, |entry| {
            pipeline(
                device,
                &ComputeShader {
                    label: entry,
                    wgsl,
                    entry,
                },
                setting,
            )
        })
    }

    /// Creates the pipelines of `variants` not yet made, concurrently (see [`VariantTable::prepare`]).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        variants: &[SurveyVariant],
    ) -> Result<(), ComputeError> {
        let (wgsl, setting) = (&self.wgsl, self.setting);
        self.table.prepare(variants, |entry| {
            pipeline(
                device,
                &ComputeShader {
                    label: entry,
                    wgsl,
                    entry,
                },
                setting,
            )
        })
    }

    /// The variants created so far.
    pub fn made(&self) -> impl Iterator<Item = SurveyVariant> + '_ {
        self.table.made()
    }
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
