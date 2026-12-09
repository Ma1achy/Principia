//! The budget, from the detected device, and the fit of a configuration against it before anything is allocated
//! (dd_telemetry_and_tiers §6.2a). The cap is a fraction of the memory the device reports available, never a byte
//! count. A misfit lowers the rung and says so; a forced rung whose allocation fails does the same. A configuration is
//! never allocated to find out.
//!
//! The device's available memory is a snapshot, not a contract: a discrete adapter's VRAM is taken as its size, since
//! wgpu reports no free figure, and a unified adapter's memory as the host's available RAM.

use ledger::constants::MEMORY_CAP_FRACTION;

use super::estimate::{estimate, Estimate, Residence, Shape};
use crate::telemetry::session::{Adapter, AdapterMemory, Host};

/// The adapter limits a buffer must fit: the greatest buffer, and the greatest storage binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// `max_buffer_size`.
    pub max_buffer: u64,
    /// `max_storage_buffer_binding_size`.
    pub max_storage_binding: u64,
}

impl Limits {
    /// The limits of an adapter or device.
    pub fn from_wgpu(limits: &wgpu::Limits) -> Self {
        Limits {
            max_buffer: limits.max_buffer_size,
            max_storage_binding: limits.max_storage_buffer_binding_size,
        }
    }

    /// The greatest one buffer may be: it has to be created and bound.
    fn largest_buffer(&self) -> u64 {
        self.max_buffer.min(self.max_storage_binding)
    }
}

/// What the app may hold, from the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The memory the device reports available, in bytes.
    pub available: u64,
    /// The hard cap: `available` times the cap fraction.
    pub cap: u64,
    /// The adapter's limits.
    pub limits: Limits,
}

impl Budget {
    /// A budget of `fraction` of `available` bytes.
    pub fn new(available: u64, fraction: f64, limits: Limits) -> Self {
        Budget {
            available,
            cap: (available as f64 * fraction) as u64,
            limits,
        }
    }

    /// The budget of the device the session opened, at the register's cap fraction: a discrete adapter's VRAM, else
    /// the host's available RAM (`available_ram`, else its total). `None` when neither is reported: a budget is never
    /// a constant.
    pub fn detect(
        adapter: Option<&Adapter>,
        host: &Host,
        available_ram: Option<u64>,
        limits: Limits,
    ) -> Option<Self> {
        let ram = available_ram.or(host.ram_bytes);
        let available = match adapter.map(|a| a.memory) {
            Some(AdapterMemory::Discrete { vram_bytes }) => Some(vram_bytes),
            _ => ram,
        }?;
        Some(Budget::new(available, MEMORY_CAP_FRACTION.number(), limits))
    }

    /// What a cache may hold with `resident` bytes already counted against the cap.
    pub fn cache_bytes(&self, resident: u64) -> u64 {
        self.cap.saturating_sub(resident)
    }
}

/// `MemAvailable` from /proc/meminfo's text, in bytes.
pub fn available_ram_from(meminfo: &str) -> Option<u64> {
    let kb: u64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .trim()
        .strip_suffix("kB")?
        .trim()
        .parse()
        .ok()?;
    kb.checked_mul(1024)
}

/// Why a configuration does not fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The counted bytes with the margin exceed the cap.
    Cap {
        /// The estimate's total.
        needed: u64,
        /// The cap.
        cap: u64,
    },
    /// One buffer exceeds the adapter's limit.
    Buffer {
        /// The buffer.
        name: &'static str,
        /// Its size.
        bytes: u64,
        /// The limit.
        limit: u64,
    },
    /// The allocation itself failed, whatever the estimate said.
    Allocation(String),
}

/// What keeps `est` from fitting `budget`, if anything: the buffers against the limits first, then the total against
/// the cap.
pub fn refusal(est: &Estimate, budget: &Budget) -> Option<Refusal> {
    let limit = budget.limits.largest_buffer();
    let buffers = [
        ("SimState", est.payload),
        ("word", est.word),
        ("descriptors", est.descriptors),
        ("QuadReduction", est.reduction),
    ];
    if let Some((name, bytes)) = buffers.into_iter().find(|(_, b)| *b > limit) {
        return Some(Refusal::Buffer { name, bytes, limit });
    }
    (est.total > budget.cap).then_some(Refusal::Cap {
        needed: est.total,
        cap: budget.cap,
    })
}

/// The rung a fit chose, and why it is not the one asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    /// The rung's index in the ladder.
    pub rung: usize,
    /// Its estimate.
    pub estimate: Estimate,
    /// The rung asked for and what refused it, when the fit chose a lower one.
    pub lowered: Option<(usize, Refusal)>,
}

impl Fit {
    /// The message that reports a lowered rung, in plain words; `None` when the rung asked for stands.
    pub fn message(&self) -> Option<String> {
        let (from, why) = self.lowered.as_ref()?;
        let mb = |b: u64| b as f64 / 1_048_576.0;
        let why = match why {
            Refusal::Cap { needed, cap } => format!(
                "it needs {:.0} MiB against a cap of {:.0} MiB",
                mb(*needed),
                mb(*cap)
            ),
            Refusal::Buffer { name, bytes, limit } => format!(
                "its {name} buffer is {:.0} MiB and the adapter allows {:.0} MiB",
                mb(*bytes),
                mb(*limit)
            ),
            Refusal::Allocation(why) => format!("it failed to allocate ({why})"),
        };
        Some(format!(
            "Quality lowered from level {from} to level {}: {why}.",
            self.rung
        ))
    }
}

/// No rung of the ladder fits: the lightest one's refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoFit(pub Refusal);

/// The highest rung at or below `start` that fits `budget`; `ladder` runs from the lightest rung (index 0) up. The
/// first refusal is the one reported.
pub fn fit(
    ladder: &[Shape],
    start: usize,
    residence: Residence,
    fixed: u64,
    budget: &Budget,
) -> Result<Fit, NoFit> {
    allocate(ladder, start, residence, fixed, budget, |_, _| Ok(()))
}

/// As [`fit`], and each rung that fits is then allocated by `try_allocate`; one that fails is lowered from like one that
/// did not fit, so a forced rung that cannot be allocated drops to a working one.
pub fn allocate(
    ladder: &[Shape],
    start: usize,
    residence: Residence,
    fixed: u64,
    budget: &Budget,
    mut try_allocate: impl FnMut(&Shape, &Estimate) -> Result<(), String>,
) -> Result<Fit, NoFit> {
    let mut lowered = None;
    let mut last = Refusal::Cap { needed: 0, cap: 0 };
    for rung in (0..=start.min(ladder.len().saturating_sub(1))).rev() {
        let est = estimate(&ladder[rung], residence, fixed);
        let refused = refusal(&est, budget).or_else(|| {
            try_allocate(&ladder[rung], &est)
                .err()
                .map(Refusal::Allocation)
        });
        match refused {
            None => {
                return Ok(Fit {
                    rung,
                    estimate: est,
                    lowered,
                })
            }
            Some(why) => {
                lowered.get_or_insert((rung, why.clone()));
                last = why;
            }
        }
    }
    Err(NoFit(last))
}
