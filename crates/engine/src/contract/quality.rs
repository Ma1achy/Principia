//! The part of the quality settings the device check fills: the device tier. The six named quality tiers and their
//! knobs are not here yet; this is the one struct they join.
//!
//! Not on the sim key (`sim_config::Quality`): the tier says where the field is computed, never what it is, so putting
//! it there would change the canonical bytes of every key.

/// Where the field is computed, from the lowest tier up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceTier {
    /// The CPU backend: the tier of a machine with no GPU and of a weak one.
    #[default]
    Cpu,
    /// A GPU capable of the app's compute path.
    Gpu,
}

/// The quality settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QualitySettings {
    /// The tier the device check chose.
    pub tier: DeviceTier,
}

impl QualitySettings {
    /// The backend the field is computed on under these settings: the CPU's in every tier until the GPU backend is
    /// wired in. Don't read `tier` for this: a capable GPU still computes on the CPU today.
    pub fn compute_tier(&self) -> DeviceTier {
        DeviceTier::Cpu
    }
}
