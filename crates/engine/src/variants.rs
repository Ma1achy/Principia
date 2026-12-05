//! The decode entries the kernel bakes, and the axis cap (composition design § 7.1, § 11; lowering contract,
//! "Composed charts").
//!
//! Each `kernel::stage::decode` entry is either one of the gallery's twelve, [`GALLERY`], the set the cap was measured
//! against, or one baked beyond it, [`BAKED`]. Only the second counts against the cap, the register's `baked_cap`
//! ([`cap`]). A registered pair (`chart_authoring::registry::PAIRS`) lowers to one of these entries
//! (`Lowering::Baked`).
//!
//! The entries are test and parity entries: every view is filled from the CPU's f64 evaluation, so no view dispatches
//! them. [`Lazy`] creates an entry's pipeline the first time a chart lowering to it is applied, and never again for
//! that entry, so a baked entry costs nothing at start-up.

use std::collections::BTreeMap;

use kernel::stage::decode::BurrauLatticeDefaults;
use kernel::stage::decode::{
    BurrauDefaults, BurrauThetaDeltaMDefaults, BurrauThetaKDefaults, BurrauThetaLzDefaults,
    DecodeVariant, EuclidPlaneDefaults, InvariantLEDefaults, InvariantLKDefaults, LatentDefaults,
    LatentStickBreaking, MassSimplexDefaults, MixedAlphaVirialDefaults, MixedMu1AlphaDefaults,
    ShapeSphereDefaults, ThirdBodyDefaults,
};
use ledger::constants::BAKED_CAP;

use crate::chart_authoring::lowering::Lowering;
use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;

/// The gallery's decode entries: the twelve the cap's criterion took as `P = 0`. Don't add an entry here to make room
/// under the cap: the cap's measurements are against exactly this set.
pub const GALLERY: [&str; 12] = [
    LatentDefaults::ENTRY,
    LatentStickBreaking::ENTRY,
    InvariantLEDefaults::ENTRY,
    InvariantLKDefaults::ENTRY,
    MassSimplexDefaults::ENTRY,
    BurrauDefaults::ENTRY,
    EuclidPlaneDefaults::ENTRY,
    MixedMu1AlphaDefaults::ENTRY,
    BurrauThetaKDefaults::ENTRY,
    BurrauThetaLzDefaults::ENTRY,
    BurrauThetaDeltaMDefaults::ENTRY,
    ShapeSphereDefaults::ENTRY,
];

/// The decode entries baked beyond the gallery, each against the cap: the virial pair `(α, Q)`, region D's
/// third-body pair `(ξ, η)` and the Burrau integer lattice.
pub const BAKED: [&str; 3] = [
    MixedAlphaVirialDefaults::ENTRY,
    ThirdBodyDefaults::ENTRY,
    BurrauLatticeDefaults::ENTRY,
];

/// The axis cap: the most entries baked beyond the gallery.
pub fn cap() -> usize {
    BAKED_CAP.number() as usize
}

/// More entries baked beyond the gallery than the cap allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverCap {
    /// The entries beyond the gallery.
    pub count: usize,
    /// The cap.
    pub cap: usize,
}

/// The entries of `entries` beyond the gallery, if there are no more than `cap` of them; a gallery entry is not
/// counted, and an entry named twice counts once.
pub fn beyond_gallery<'a>(
    entries: impl IntoIterator<Item = &'a str>,
    cap: usize,
) -> Result<Vec<&'a str>, OverCap> {
    let mut beyond: Vec<&str> = entries
        .into_iter()
        .filter(|e| !GALLERY.contains(e))
        .collect();
    beyond.sort_unstable();
    beyond.dedup();
    if beyond.len() > cap {
        return Err(OverCap {
            count: beyond.len(),
            cap,
        });
    }
    Ok(beyond)
}

/// Pipelines made on first use: each entry's the first time a chart lowering to it is applied, then kept.
// Creation is when the lowering is applied, not inside a re-integration: no integration reads a decode entry, and
// applying the lowering is where a chart switch starts that work.
pub struct Lazy<P> {
    made: BTreeMap<&'static str, P>,
}

impl<P> Default for Lazy<P> {
    fn default() -> Self {
        Self {
            made: BTreeMap::new(),
        }
    }
}

impl<P> Lazy<P> {
    /// Applies a chart's lowering: a baked one's pipeline, made by `create` from its entry if this is the entry's
    /// first use; `None` for any other lowering, which has no entry. `create` is called at most once per entry.
    pub fn apply<E>(
        &mut self,
        lowering: &Lowering,
        create: impl FnOnce(&'static str) -> Result<P, E>,
    ) -> Result<Option<&P>, E> {
        let Lowering::Baked { entry, .. } = *lowering else {
            return Ok(None);
        };
        if !self.made.contains_key(entry) {
            let made = create(entry)?;
            self.made.insert(entry, made);
        }
        Ok(self.made.get(entry))
    }

    /// The entries made so far.
    pub fn made(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.made.keys().copied()
    }
}

/// The decode entries' compute pipelines, each created through [`pipeline`] on first use.
pub struct DecodePipelines {
    wgsl: String,
    setting: FastMath,
    lazy: Lazy<ComputeKernel>,
}

impl DecodePipelines {
    /// Pipelines from `wgsl` (`target/spirv/kernel.wgsl`) under the fast-math `setting`; none is created yet.
    pub fn new(wgsl: String, setting: FastMath) -> Self {
        Self {
            wgsl,
            setting,
            lazy: Lazy::default(),
        }
    }

    /// Applies a chart's lowering on `device`: a baked one's pipeline, created on its entry's first use.
    pub fn apply(
        &mut self,
        device: &wgpu::Device,
        lowering: &Lowering,
    ) -> Result<Option<&ComputeKernel>, ComputeError> {
        let (wgsl, setting) = (&self.wgsl, self.setting);
        self.lazy.apply(lowering, |entry| {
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

    /// The entries created so far.
    pub fn made(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.lazy.made()
    }
}

// --- The survey's baked variants: regularisation × stepper × FTLE shadow, `copy_index` a uniform --------------------

use kernel::occupant::table::{default_occupant, Tier};
use kernel::occupant::Occupant;
use kernel::stage::survey_variants::shadow_words;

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

/// The entry of `integrator` with the shadow off, as naga writes its name (`stage_survey_variants_` and the kernel's
/// function), or `None` where the kernel bakes no entry. The one table the variants, the GPU's refusal and the pipeline
/// choice all read: a pair that fails to lower is one arm here, and `None` is its typed refusal.
pub fn plain_entry(integrator: Integrator) -> Option<&'static str> {
    use Regularisation as G;
    use Stepper as S;
    Some(match (integrator.regularisation, integrator.stepper) {
        (G::Heggie, S::Rk4) => crate::flat_grid::SURVEY_ENTRY,
        (G::None, S::Kdk) => "stage_survey_variants_survey_none_kdk_plain",
        (G::None, S::Yoshida4) => "stage_survey_variants_survey_none_yoshida4_plain",
        (G::None, S::Yoshida6) => "stage_survey_variants_survey_none_yoshida6_plain",
        (G::None, S::Rk4) => "stage_survey_variants_survey_none_rk4_plain",
        (G::AarsethZare, S::Kdk) => "stage_survey_variants_survey_az_kdk_plain",
        (G::AarsethZare, S::Yoshida4) => "stage_survey_variants_survey_az_yoshida4_plain",
        (G::AarsethZare, S::Yoshida6) => "stage_survey_variants_survey_az_yoshida6_plain",
        (G::AarsethZare, S::Rk4) => "stage_survey_variants_survey_az_rk4_plain",
        (G::Heggie, S::Kdk) => "stage_survey_variants_survey_heggie_kdk_plain",
        (G::Heggie, S::Yoshida4) => "stage_survey_variants_survey_heggie_yoshida4_plain",
        (G::Heggie, S::Yoshida6) => "stage_survey_variants_survey_heggie_yoshida6_plain",
        (G::LogH, S::Kdk) => "stage_survey_variants_survey_logh_kdk_plain",
        (G::LogH, S::Yoshida4) => "stage_survey_variants_survey_logh_yoshida4_plain",
        (G::LogH, S::Yoshida6) => "stage_survey_variants_survey_logh_yoshida6_plain",
        (G::LogH, S::Rk4) => "stage_survey_variants_survey_logh_rk4_plain",
    })
}

/// The entry of `integrator` with the shadow on: only the `none` pairs have one, a regularised pair's joint shadow march
/// not being built (`kernel::driver::producer`).
pub fn ftle_entry(integrator: Integrator) -> Option<&'static str> {
    match (integrator.regularisation, integrator.stepper) {
        (Regularisation::None, Stepper::Kdk) => Some("stage_survey_variants_survey_none_kdk_ftle"),
        (Regularisation::None, Stepper::Yoshida4) => {
            Some("stage_survey_variants_survey_none_yoshida4_ftle")
        }
        (Regularisation::None, Stepper::Yoshida6) => {
            Some("stage_survey_variants_survey_none_yoshida6_ftle")
        }
        (Regularisation::None, Stepper::Rk4) => Some("stage_survey_variants_survey_none_rk4_ftle"),
        _ => None,
    }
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
