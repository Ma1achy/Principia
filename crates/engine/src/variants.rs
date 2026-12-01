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

/// The decode entries baked beyond the gallery, each against the cap: the virial pair `(α, Q)` and region D's
/// third-body pair `(ξ, η)`.
pub const BAKED: [&str; 2] = [MixedAlphaVirialDefaults::ENTRY, ThirdBodyDefaults::ENTRY];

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
// The plan is unclear here: it asks for the creation "inside the re-integration", but no integration reads a decode
// entry now; chose creation when the lowering is applied, which is where a chart switch would start that work.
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
