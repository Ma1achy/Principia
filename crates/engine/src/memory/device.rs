//! The memory free on this device, watched all session.
//!
//! On the desktop it is the operating system's own reading, taken once a second on a thread of its own: don't read it on
//! the frame's, since on macOS and Windows it is a system call into another process's lock. In the browser there is no
//! such reading: the page may be told the machine's memory (`navigator.deviceMemory`, Chromium's alone, at most 8 GiB),
//! which is read once, and otherwise [`MEMORY_ASSUMED_BYTES`] is taken. That is all the machine has and not what is free,
//! so [`MEMORY_PAGE_SHARE`] of it is taken: don't take it whole, or a phone's browser ends the page before the cap is
//! reached. A page addresses 4 GiB whatever the machine has.
//!
//! [`AVAILABLE_VAR`] names a figure to take instead, in MiB: a way to run the app as on a smaller device.

use ledger::constants::{MEMORY_ASSUMED_BYTES, MEMORY_PAGE_SHARE};

/// The variable that stands in for the device's reading, in MiB.
pub const AVAILABLE_VAR: &str = "PRIN_MEMORY_MIB";

/// Where a figure comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The operating system's: what is free beside everything held, this process's own included.
    Free,
    /// A whole: the page's share of the machine's memory, or a figure named.
    Whole,
    /// The device says nothing: a whole, assumed.
    Assumed,
}

/// The memory a device has for this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Available {
    /// The bytes.
    pub bytes: u64,
    /// Where they come from.
    pub kind: Kind,
}

impl Available {
    /// The figure for a device that reports nothing.
    pub fn assumed() -> Self {
        Self {
            bytes: MEMORY_ASSUMED_BYTES.number() as u64,
            kind: Kind::Assumed,
        }
    }

    /// `bytes` as `kind` has them; [`Available::assumed`] where there are none.
    pub fn of(bytes: Option<u64>, kind: Kind) -> Self {
        bytes
            .filter(|&b| b > 0)
            .map_or_else(Self::assumed, |bytes| Self { bytes, kind })
    }

    /// What there is for quads that already hold `held` bytes: free memory does not count those, a whole does.
    pub fn with_held(&self, held: usize) -> u64 {
        match self.kind {
            Kind::Free => self.bytes.saturating_add(held as u64),
            Kind::Whole | Kind::Assumed => self.bytes,
        }
    }

    /// A page's memory from `navigator.deviceMemory`, in GiB: its share of the machine's, at most what a page addresses.
    pub fn of_page(gib: Option<f64>) -> Self {
        let bytes = gib
            .filter(|g| g.is_finite() && *g > 0.0)
            .map(|g| (g * MEMORY_PAGE_SHARE.number() * f64::from(1u32 << 30)) as u64);
        // A 32-bit page addresses no more than 4 GiB.
        Self::of(bytes.map(|b| b.min(1 << 32)), Kind::Whole)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;
    use std::time::Duration;

    use super::{Available, Kind, AVAILABLE_VAR};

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
            return Available::of(Some(bytes), Kind::Whole);
        }
        static LAST: OnceLock<&'static AtomicU64> = OnceLock::new();
        let last = LAST.get_or_init(|| {
            let mut system = sysinfo::System::new().ok();
            let last: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(read(&mut system))));
            // With no thread to spare the first reading stands.
            let _ = std::thread::Builder::new()
                .name("memory watch".to_owned())
                .spawn(move || loop {
                    std::thread::sleep(Duration::from_secs(1));
                    last.store(read(&mut system), Ordering::Relaxed);
                });
            last
        });
        Available::of(Some(last.load(Ordering::Relaxed)), Kind::Free)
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

    /// The memory taken as free to the page: its share of the machine's, read once.
    pub fn available() -> Available {
        static READ: OnceLock<Available> = OnceLock::new();
        *READ.get_or_init(|| Available::of_page(device_memory()))
    }

    /// The bytes the page has taken from the browser: the most it has held at once, since they are never given back.
    pub fn page() -> Option<u64> {
        // Counted in wasm's own pages, of 64 KiB.
        Some(core::arch::wasm32::memory_size::<0>() as u64 * (1 << 16))
    }
}

pub use platform::{available, page};
