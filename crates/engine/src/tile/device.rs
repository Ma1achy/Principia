//! What computed a tile: the CPU, or a GPU adapter under one driver running one compiled module.
//!
//! GPU-against-itself agreement is exact on one device only: the same adapter, driver and module give the same bits, and
//! anything else may not. So a tile is reused only where every part of its [`Device`] is equal: a tile from another
//! adapter, a driver update or a rebuilt module would seam against its neighbours, and a CPU tile never serves a GPU view
//! nor the reverse. This is the one owner of device identity: the tile cache's key carries it, and any later cache key or
//! signature takes it from here.
//!
//! The CPU source fills [`Device::Cpu`]. A GPU source fills [`Device::Gpu`] from what it opened: natively the adapter's
//! report ([`Gpu::native`]), in the browser what WebGPU reports ([`Gpu::web`]), and either way the hash of the module it
//! compiled ([`ModuleHash::of`]).

use std::fmt;
use std::sync::Arc;

use crate::contract::fast_math::FastMath;
use crate::contract::profile::Api;

/// What computed a tile ([the module](self)). Cheap to clone: a GPU's identity is shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Device {
    /// The CPU: the f64 reference, reproducible across machines, so it carries no adapter.
    Cpu,
    /// A GPU adapter, its driver and the module it ran.
    Gpu(Arc<Gpu>),
}

/// A GPU's identity: every part of it is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    /// The graphics API the adapter was opened on.
    pub api: Api,
    /// The adapter's name; in the browser, WebGPU's architecture.
    pub adapter: String,
    /// The adapter's vendor: natively its PCI vendor id, in the browser WebGPU's vendor.
    pub vendor: String,
    /// The driver's version.
    pub driver: Driver,
    /// The compiled module.
    pub module: ModuleHash,
}

/// A driver's version, or that it is not known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Driver {
    /// The version as the adapter (or, on Metal, the system) reports it.
    Version(String),
    /// Not known: WebGPU reports no driver. Two unknown drivers are equal, so a browser's driver update is not seen.
    Unknown,
}

/// The 64-bit FNV-1a of a module's WGSL and the fast-math setting it is compiled under: the same text compiles to other
/// code under the other setting, so the setting is part of the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModuleHash(pub u64);

impl ModuleHash {
    /// The hash of the module `wgsl` compiled under `setting`.
    pub fn of(wgsl: &str, setting: FastMath) -> Self {
        let mut bytes = Vec::with_capacity(wgsl.len() + 2);
        bytes.extend_from_slice(wgsl.as_bytes());
        // A separator no WGSL text holds, then the setting: don't append the setting's name, which a text could end with.
        bytes.push(0);
        bytes.push(match setting {
            FastMath::Off => 0,
            FastMath::On => 1,
        });
        Self(ledger::version::fnv1a64(&bytes))
    }
}

/// The driver `info` reports, its name and its version joined; empty where it reports none, as Metal does.
pub fn reported_driver(info: &wgpu::AdapterInfo) -> String {
    format!("{} {}", info.driver, info.driver_info)
        .trim()
        .to_owned()
}

impl Gpu {
    /// A native adapter's identity: its API, name and PCI vendor from `info`, the driver's version `driver` and the
    /// module `module`. `driver` is [`reported_driver`] where that is not empty; on Metal, which reports none, the
    /// caller passes the system's version, as the session header does. An empty `driver` is refused: a key with no
    /// driver would serve a tile across a driver update. So is a backend that is not native.
    pub fn native(
        info: &wgpu::AdapterInfo,
        driver: &str,
        module: ModuleHash,
    ) -> Result<Device, String> {
        let api = match info.backend {
            wgpu::Backend::Metal => Api::Metal,
            wgpu::Backend::Vulkan => Api::Vulkan,
            wgpu::Backend::Dx12 => Api::Dx12,
            other => {
                return Err(format!(
                    "{other:?} is not a native backend a tile is keyed on"
                ))
            }
        };
        let driver = driver.trim();
        if driver.is_empty() {
            return Err(format!(
                "the adapter {} reports no driver version for the tile key",
                info.name
            ));
        }
        Ok(Device::Gpu(Arc::new(Gpu {
            api,
            adapter: info.name.clone(),
            vendor: format!("{:#06x}", info.vendor),
            driver: Driver::Version(driver.to_owned()),
            module,
        })))
    }

    /// A browser adapter's identity: WebGPU's vendor and architecture and the module's hash; the driver is unknown.
    // The plan is unclear here; chose to take the vendor and architecture as strings because wgpu's adapter info in the
    // browser carries only the description (vendor 0, no architecture), so the browser's GPU source reads them itself.
    pub fn web(vendor: &str, architecture: &str, module: ModuleHash) -> Device {
        Device::Gpu(Arc::new(Gpu {
            api: Api::Webgpu,
            adapter: architecture.to_owned(),
            vendor: vendor.to_owned(),
            driver: Driver::Unknown,
            module,
        }))
    }
}

impl fmt::Display for Device {
    /// `CPU`, or the API, adapter, vendor, driver and module.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Device::Cpu => f.write_str("CPU"),
            Device::Gpu(g) => {
                let driver = match &g.driver {
                    Driver::Version(v) => v.as_str(),
                    Driver::Unknown => "unknown",
                };
                write!(
                    f,
                    "{:?} · {} · vendor {} · driver {driver} · module {:016x}",
                    g.api, g.adapter, g.vendor, g.module.0
                )
            }
        }
    }
}
