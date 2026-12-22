//! The memory free on this device, watched all session.
//!
//! On the desktop it is the operating system's own reading, taken once a second on a thread of its own: don't read it on
//! the frame's, since on macOS and Windows it is a system call into another process's lock. In the browser there is no
//! such reading: the page may be told the machine's memory (`navigator.deviceMemory`, Chromium's alone, at most 8 GiB),
//! which is read once, and otherwise [`MEMORY_ASSUMED_BYTES`] is taken. A page addresses 4 GiB whatever the machine has.
//!
//! [`AVAILABLE_VAR`] names a figure to take instead, in MiB: a way to run the app as on a smaller device.

use ledger::constants::MEMORY_ASSUMED_BYTES;

/// The variable that stands in for the device's reading, in MiB.
pub const AVAILABLE_VAR: &str = "PRIN_MEMORY_MIB";

/// The bytes a 32-bit page addresses.
pub const PAGE_BYTES: u64 = 1 << 32;

/// What the device says is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Available {
    /// The bytes.
    pub bytes: u64,
    /// Whether the device said so; `false` where the figure is assumed.
    pub read: bool,
}

impl Available {
    /// The figure for a device that reports nothing.
    pub fn assumed() -> Self {
        Self {
            bytes: MEMORY_ASSUMED_BYTES.number() as u64,
            read: false,
        }
    }

    /// `bytes`, as the device reports them; [`Available::assumed`] where it reports none.
    pub fn of(bytes: Option<u64>) -> Self {
        bytes
            .filter(|&b| b > 0)
            .map_or_else(Self::assumed, |bytes| Self { bytes, read: true })
    }

    /// A page's memory from `navigator.deviceMemory`, in GiB: at most what a page addresses.
    pub fn of_page(gib: Option<f64>) -> Self {
        let bytes = gib
            .filter(|g| g.is_finite() && *g > 0.0)
            .map(|g| (g * f64::from(1u32 << 30)) as u64);
        Self::of(bytes.map(|b| b.min(PAGE_BYTES)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;
    use std::time::Duration;

    use super::{Available, AVAILABLE_VAR};

    /// How often the reading is taken.
    const EVERY: Duration = Duration::from_secs(1);

    /// The operating system's reading, 0 where it gives none.
    fn read(system: &mut Option<sysinfo::System>) -> u64 {
        system.as_mut().map_or(0, |s| {
            s.refresh_memory();
            s.available_memory()
        })
    }

    fn named() -> Option<u64> {
        let mib: u64 = std::env::var(AVAILABLE_VAR).ok()?.trim().parse().ok()?;
        mib.checked_mul(1 << 20)
    }

    /// The memory free now, to the second. The first call starts the watch.
    pub fn available() -> Available {
        static NAMED: OnceLock<Option<u64>> = OnceLock::new();
        if let Some(bytes) = *NAMED.get_or_init(named) {
            return Available::of(Some(bytes));
        }
        static LAST: OnceLock<&'static AtomicU64> = OnceLock::new();
        let last = LAST.get_or_init(|| {
            let mut system = sysinfo::System::new().ok();
            let last: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(read(&mut system))));
            // With no thread to spare the first reading stands.
            let _ = std::thread::Builder::new()
                .name("memory watch".to_owned())
                .spawn(move || loop {
                    std::thread::sleep(EVERY);
                    last.store(read(&mut system), Ordering::Relaxed);
                });
            last
        });
        Available::of(Some(last.load(Ordering::Relaxed)))
    }

    /// The bytes the page has taken from the browser: none here, where a process gives memory back.
    pub fn page() -> Option<u64> {
        None
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::sync::OnceLock;

    use js_sys::Reflect;

    use super::Available;

    /// `navigator.deviceMemory`, in GiB, where the browser has it.
    fn device_memory() -> Option<f64> {
        let navigator = Reflect::get(&js_sys::global(), &"navigator".into()).ok()?;
        Reflect::get(&navigator, &"deviceMemory".into())
            .ok()?
            .as_f64()
    }

    /// The memory taken as free to the page: the machine's, read once.
    pub fn available() -> Available {
        static READ: OnceLock<Available> = OnceLock::new();
        *READ.get_or_init(|| Available::of_page(device_memory()))
    }

    /// The bytes the page has taken from the browser: the most it has held at once, since they are never given back.
    pub fn page() -> Option<u64> {
        const PAGE: u64 = 1 << 16;
        Some(core::arch::wasm32::memory_size::<0>() as u64 * PAGE)
    }
}

pub use platform::{available, page};
